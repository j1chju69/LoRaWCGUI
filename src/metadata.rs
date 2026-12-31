use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

#[derive(Debug, Default, Clone)]
pub struct SidecarData {
    pub trained_words: Vec<String>,
    pub base_model: String,
    /// Civitai 설명글(description)을 제외한 구조화된 모델 식별 힌트만 저장
    pub model_hints: Vec<String>,
    pub preferred_weight: Option<String>,
}

/// safetensors 파일 앞 8바이트 헤더 길이 + JSON 헤더의 `__metadata__`만 초고속으로 읽습니다.
pub fn read_safetensors_metadata(filepath: &Path) -> HashMap<String, Value> {
    let mut file = match File::open(filepath) {
        Ok(f) => f,
        Err(_) => return HashMap::new(),
    };

    let mut len_buf = [0u8; 8];
    if file.read_exact(&mut len_buf).is_err() {
        return HashMap::new();
    }

    let header_len = u64::from_le_bytes(len_buf) as usize;
    if header_len == 0 || header_len > 50 * 1024 * 1024 {
        return HashMap::new();
    }

    let mut header_buf = vec![0u8; header_len];
    if file.read_exact(&mut header_buf).is_err() {
        return HashMap::new();
    }

    let parsed: Value = match serde_json::from_slice(&header_buf) {
        Ok(v) => v,
        Err(_) => return HashMap::new(),
    };

    if let Some(meta_obj) = parsed.get("__metadata__").and_then(|v| v.as_object()) {
        meta_obj
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    } else {
        HashMap::new()
    }
}

fn push_unique_word(target: &mut Vec<String>, raw: &str) {
    let cleaned = raw.trim();
    if !cleaned.is_empty() && !target.iter().any(|x| x.eq_ignore_ascii_case(cleaned)) {
        target.push(cleaned.to_string());
    }
}

fn extract_weight_value(val: &Value) -> Option<String> {
    if let Some(n) = val.as_f64() {
        if n.is_finite() && n > 0.0 && n <= 4.0 {
            let s = format!("{:.2}", n);
            let trimmed = s.trim_end_matches('0').trim_end_matches('.').to_string();
            return Some(trimmed);
        }
    } else if let Some(s) = val.as_str() {
        let t = s.trim();
        if !t.is_empty() {
            return Some(t.to_string());
        }
    }
    None
}

/// `.metadata.json`, `.json`, `.civitai.info`, `.txt` 사이드카에서 트리거/모델 정보를 읽습니다.
pub fn read_sidecar_data(safetensors_path: &Path) -> SidecarData {
    let parent = safetensors_path.parent().unwrap_or_else(|| Path::new(""));
    let stem = safetensors_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let json_candidates = [
        parent.join(format!("{}.metadata.json", stem)),
        parent.join(format!("{}.json", stem)),
        parent.join(format!("{}.civitai.info", stem)),
    ];

    let mut out = SidecarData::default();

    for path in &json_candidates {
        if !path.is_file() {
            continue;
        }
        let content = match fs::read_to_string(path) {
            Ok(c) => c,
            Err(_) => continue,
        };

        let data: Value = match serde_json::from_str(&content) {
            Ok(v) => v,
            Err(_) => continue,
        };

        let words_val = data
            .get("trainedWords")
            .or_else(|| data.get("civitai").and_then(|c| c.get("trainedWords")));

        if let Some(arr) = words_val.and_then(|v| v.as_array()) {
            for item in arr {
                if let Some(s) = item.as_str() {
                    for sub in s.split(|c| matches!(c, ',' | ';' | '\n')) {
                        push_unique_word(&mut out.trained_words, sub);
                    }
                }
            }
        }

        if out.base_model.is_empty() {
            let bm_val = data
                .get("base_model")
                .or_else(|| data.get("baseModel"))
                .or_else(|| data.get("civitai").and_then(|c| c.get("baseModel")));

            if let Some(bm_str) = bm_val.and_then(|v| v.as_str()) {
                let trimmed = bm_str.trim();
                if !trimmed.is_empty() {
                    out.base_model = trimmed.to_string();
                }
            }
        }

        if out.preferred_weight.is_none() {
            let w_val = data
                .get("preferredWeight")
                .or_else(|| data.get("weight"))
                .or_else(|| data.get("civitai").and_then(|c| c.get("preferredWeight")));
            if let Some(v) = w_val {
                out.preferred_weight = extract_weight_value(v);
            }
        }

        // 구조화된 식별 필드만 수집 (description 본문 등 오탐 유발 텍스트는 절대 포함하지 않음)
        let hint_candidates = [
            data.get("base_model"),
            data.get("baseModel"),
            data.get("model_name"),
            data.get("name"),
            data.get("model").and_then(|m| m.get("name")),
            data.get("civitai").and_then(|c| c.get("baseModel")),
            data.get("civitai")
                .and_then(|c| c.get("model"))
                .and_then(|m| m.get("name")),
            data.get("civitai").and_then(|c| c.get("name")),
        ];
        for h in hint_candidates.into_iter().flatten() {
            if let Some(s) = h.as_str() {
                push_unique_word(&mut out.model_hints, s);
            }
        }

        if !out.trained_words.is_empty() && !out.base_model.is_empty() {
            break;
        }
    }

    // JSON 사이드카에 트리거가 없으면 동명의 .txt 사이드카 확인
    if out.trained_words.is_empty() {
        let txt_path = parent.join(format!("{}.txt", stem));
        if txt_path.is_file() {
            if let Ok(content) = fs::read_to_string(&txt_path) {
                for line in content.lines() {
                    for part in line.split(|c| matches!(c, ',' | ';' | '\n')) {
                        push_unique_word(&mut out.trained_words, part);
                    }
                }
            }
        }
    }

    out
}

/// 인접한 LoRA 미리보기 이미지 경로를 찾습니다.
pub fn find_preview_image(safetensors_path: &Path) -> Option<PathBuf> {
    let parent = safetensors_path.parent().unwrap_or_else(|| Path::new(""));
    let stem = safetensors_path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("");

    let exts = [
        "preview.png",
        "preview.webp",
        "preview.jpeg",
        "preview.jpg",
        "png",
        "webp",
        "jpeg",
        "jpg",
    ];

    for ext in exts {
        let candidate = parent.join(format!("{}.{}", stem, ext));
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

pub fn get_raw_base_model(metadata: &HashMap<String, Value>, sidecar_base_model: &str) -> String {
    if !sidecar_base_model.is_empty() {
        return sidecar_base_model.to_string();
    }

    let base_keys = [
        "ss_base_model_version",
        "ss_sd_model_name",
        "modelspec.architecture",
        "modelspec.title",
    ];

    for key in base_keys {
        if let Some(val) = metadata.get(key) {
            if let Some(s) = val.as_str() {
                if !s.trim().is_empty() {
                    return s.trim().to_string();
                }
            }
        }
    }

    "Unknown".to_string()
}

pub fn get_embedded_trigger_words(metadata: &HashMap<String, Value>, top_n: usize) -> Vec<String> {
    let mut result: Vec<String> = Vec::new();

    // modelspec / ostris / ai-toolkit 계열의 명시적 트리거 필드 우선 수집
    for key in ["modelspec.trigger_phrase", "trigger_word", "trigger_words"] {
        if let Some(val) = metadata.get(key) {
            if let Some(s) = val.as_str() {
                for part in s.split(|c| matches!(c, ',' | ';' | '\n')) {
                    push_unique_word(&mut result, part);
                }
            } else if let Some(arr) = val.as_array() {
                for item in arr {
                    if let Some(s) = item.as_str() {
                        for part in s.split(|c| matches!(c, ',' | ';' | '\n')) {
                            push_unique_word(&mut result, part);
                        }
                    }
                }
            }
        }
    }

    if let Some(raw_val) = metadata.get("ss_tag_frequency") {
        let parsed_freq: Option<Value> = if let Some(s) = raw_val.as_str() {
            serde_json::from_str(s).ok()
        } else {
            Some(raw_val.clone())
        };

        if let Some(freq) = parsed_freq {
            let mut merged: HashMap<String, i64> = HashMap::new();
            if let Some(datasets) = freq.as_object() {
                for dataset_val in datasets.values() {
                    if let Some(tags_obj) = dataset_val.as_object() {
                        for (tag, count_val) in tags_obj {
                            let clean_tag = tag.trim().to_string();
                            if clean_tag.is_empty() {
                                continue;
                            }
                            let count = count_val.as_i64().unwrap_or(1);
                            *merged.entry(clean_tag).or_insert(0) += count;
                        }
                    }
                }
            }

            let mut sorted: Vec<(String, i64)> = merged.into_iter().collect();
            sorted.sort_by(|a, b| b.1.cmp(&a.1));
            for (t, _) in sorted.into_iter().take(top_n) {
                push_unique_word(&mut result, &t);
            }
        }
    }

    result.truncate(top_n);
    result
}
