use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

use crate::config::CustomModelRule;
use crate::metadata::SidecarData;
use crate::tags::sanitize_unsafe_filename_chars;

// 베이스 모델 자동 분류 규칙 (위에서부터 순서대로 우선 판별)
pub const MODEL_RULES: &[(&str, &[&str])] = &[
    ("KREA2", &["krea"]),
    ("Flux-Klein", &["klein", "flux-klein"]),
    ("Z-Image", &["zimage", "z-image", "z image"]),
    ("Flux", &["flux"]),
    (
        "MOSS Image",
        &[
            "moss image",
            "moss-image",
            "moss_image",
            "mossimage",
            "moss-t2i",
        ],
    ),
    (
        "LTXV2.5",
        &[
            "ltxv2.5", "ltxv 2.5", "ltxv-2.5", "ltxv_2.5", "ltx2.5", "ltx 2.5", "ltx-2.5",
        ],
    ),
    (
        "LTXV2.3",
        &[
            "ltxv2.3", "ltxv 2.3", "ltxv-2.3", "ltxv_2.3", "ltx2.3", "ltx 2.3", "ltx-2.3",
        ],
    ),
    (
        "Qwen 2.1",
        &[
            "qwen 2.1",
            "qwen2.1",
            "qwen-2.1",
            "qwen_2.1",
            "qwen-image 2.1",
            "qwen image 2.1",
        ],
    ),
    (
        "Minimax H3 Image",
        &[
            "minimax h3 image",
            "minimax-h3-image",
            "minimax_h3_image",
            "minimaxh3image",
            "h3 image",
        ],
    ),
    (
        "Minimax H3",
        &[
            "minimax h3",
            "minimax-h3",
            "minimax_h3",
            "minimaxh3",
            "minimax",
        ],
    ),
    ("Illustrious", &["illustrious", "noobai"]),
    ("Pony", &["pony"]),
    ("SDXL", &["sdxl"]),
    ("SD15", &["sd 1.5", "sd1.5", "sd15", "v1-5", "sd_v1"]),
    ("SD3", &["sd3", "sd 3"]),
];

pub fn all_category_names(custom_rules: &[CustomModelRule]) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (cat, _) in MODEL_RULES {
        names.push((*cat).to_string());
    }
    for rule in custom_rules {
        let name = rule.name.trim();
        if !name.is_empty() && !names.iter().any(|n| n.eq_ignore_ascii_case(name)) {
            names.push(name.to_string());
        }
    }
    names
}

fn match_rules(haystack_lower: &str, custom_rules: &[CustomModelRule]) -> Option<String> {
    // 사용자 커스텀 규칙을 최우선 적용
    for rule in custom_rules {
        let name = rule.name.trim();
        if name.is_empty() {
            continue;
        }
        if rule
            .keywords
            .iter()
            .map(|k| k.trim().to_lowercase())
            .filter(|k| !k.is_empty())
            .any(|kw| haystack_lower.contains(&kw))
        {
            return Some(name.to_string());
        }
    }

    for (category, keywords) in MODEL_RULES {
        if keywords.iter().any(|kw| haystack_lower.contains(kw)) {
            return Some((*category).to_string());
        }
    }
    None
}

/// 명시적 베이스 모델과 구조화된 식별 필드(사이드카 설명글 제외)로 모델 카테고리를 판별합니다.
pub fn classify_model_category(
    raw_base_model: &str,
    metadata: &HashMap<String, Value>,
    sidecar: &SidecarData,
    file_path: &Path,
    custom_rules: &[CustomModelRule],
) -> String {
    // Tier 1: 명시적 base model 우선 매칭
    let explicit_lower = raw_base_model.to_lowercase();
    if let Some(cat) = match_rules(&explicit_lower, custom_rules) {
        return cat;
    }

    // Tier 2: 구조화된 식별 필드 및 상위 폴더명만 매칭 (Civitai 설명글 등 본문 오탐 차단)
    let mut structured_parts: Vec<String> = Vec::new();
    let meta_keys = [
        "ss_base_model_version",
        "ss_sd_model_name",
        "ss_network_module",
        "modelspec.architecture",
        "modelspec.implementation",
        "modelspec.title",
        "ss_output_name",
    ];
    for key in meta_keys {
        if let Some(s) = metadata.get(key).and_then(|v| v.as_str()) {
            let t = s.trim();
            if !t.is_empty() {
                structured_parts.push(t.to_string());
            }
        }
    }
    for hint in &sidecar.model_hints {
        if !hint.trim().is_empty() {
            structured_parts.push(hint.trim().to_string());
        }
    }
    if let Some(parent_name) = file_path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|n| n.to_str())
    {
        if !parent_name.trim().is_empty() {
            structured_parts.push(parent_name.trim().to_string());
        }
    }

    let structured_lower = structured_parts.join(" ").to_lowercase();
    if let Some(cat) = match_rules(&structured_lower, custom_rules) {
        return cat;
    }

    // Tier 3: 원본 base_model 정제 문자열 또는 Unknown
    if !raw_base_model.is_empty() && raw_base_model != "Unknown" {
        let safe = sanitize_unsafe_filename_chars(raw_base_model, '-')
            .replace(' ', "-")
            .trim_matches('-')
            .to_string();
        let mut collapsed = String::with_capacity(safe.len());
        let mut prev_dash = false;
        for ch in safe.chars() {
            if ch == '-' {
                if !prev_dash {
                    collapsed.push('-');
                }
                prev_dash = true;
            } else {
                collapsed.push(ch);
                prev_dash = false;
            }
        }
        if !collapsed.is_empty() {
            return collapsed;
        }
    }

    "Unknown".to_string()
}

/// 모델 필터 일치 여부 검사:
/// - 칩 선택(`exact_filters`)은 정확히 일치하는 카테고리만 허용 (`Flux`가 `Flux-Klein`을 포함하지 않음)
/// - 사용자 키워드(`keyword_filters`)는 부분 일치 허용
/// - `save_unknown` 옵션은 필터 선택 여부와 무관하게 일관되게 존중
pub fn matches_model_filters(
    category: &str,
    exact_filters: &[String],
    keyword_filters: &[String],
    save_unknown: bool,
) -> bool {
    let cat_lower = category.to_lowercase();
    let is_unknown = cat_lower == "unknown";

    if is_unknown {
        return save_unknown;
    }

    if exact_filters.is_empty() && keyword_filters.is_empty() {
        return true;
    }

    if exact_filters.iter().any(|f| cat_lower == *f) {
        return true;
    }

    keyword_filters.iter().any(|kw| cat_lower.contains(kw))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_filter_does_not_leak_flux_klein_or_minimax_image() {
        let exact = vec!["flux".to_string()];
        assert!(matches_model_filters("Flux", &exact, &[], false));
        assert!(!matches_model_filters("Flux-Klein", &exact, &[], false));

        let exact_mm = vec!["minimax h3".to_string()];
        assert!(matches_model_filters("Minimax H3", &exact_mm, &[], false));
        assert!(!matches_model_filters(
            "Minimax H3 Image",
            &exact_mm,
            &[],
            false
        ));
    }

    #[test]
    fn save_unknown_respected_with_and_without_filters() {
        let exact = vec!["flux".to_string()];
        assert!(!matches_model_filters("Unknown", &exact, &[], false));
        assert!(matches_model_filters("Unknown", &exact, &[], true));
        assert!(!matches_model_filters("Unknown", &[], &[], false));
        assert!(matches_model_filters("Unknown", &[], &[], true));
    }

    #[test]
    fn keyword_filter_uses_substring_matching() {
        let kws = vec!["klein".to_string()];
        assert!(matches_model_filters("Flux-Klein", &[], &kws, false));
        assert!(!matches_model_filters("Flux", &[], &kws, false));
    }

    #[test]
    fn classify_ignores_civitai_description_prose() {
        let mut meta = HashMap::new();
        meta.insert(
            "ss_sd_model_name".to_string(),
            Value::String("my_sdxl_base.safetensors".to_string()),
        );
        // description에 "Flux version soon"이 있어도 model_hints에는 없으므로 SDXL로 분류되어야 함
        let sidecar = SidecarData {
            base_model: String::new(),
            model_hints: vec!["Cool Character Style".to_string()],
            ..Default::default()
        };
        let cat = classify_model_category(
            "Unknown",
            &meta,
            &sidecar,
            Path::new(r"C:\loras\style.safetensors"),
            &[],
        );
        assert_eq!(cat, "SDXL");
    }

    #[test]
    fn custom_rule_overrides_builtin() {
        let custom = vec![CustomModelRule {
            name: "Flux-Custom".to_string(),
            keywords: vec!["flux-dev-fp8".to_string()],
        }];
        let meta = HashMap::new();
        let sidecar = SidecarData::default();
        let cat = classify_model_category(
            "flux-dev-fp8",
            &meta,
            &sidecar,
            Path::new(r"C:\loras\test.safetensors"),
            &custom,
        );
        assert_eq!(cat, "Flux-Custom");
    }
}
