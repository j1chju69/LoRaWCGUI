use eframe::egui;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::Sender;
use std::sync::Arc;
use walkdir::WalkDir;

use crate::classifier::{classify_model_category, matches_model_filters};
use crate::config::{CustomModelRule, FilterOptions, OverwriteMode, PathSeparator};
use crate::metadata::{
    find_preview_image, get_embedded_trigger_words, get_raw_base_model, read_safetensors_metadata,
    read_sidecar_data,
};
use crate::tags::{
    filter_raw_tags, format_wildcard_line, group_into_wildcards, sanitize_output_stem,
    sanitize_unsafe_filename_chars, TagDicts,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerSource {
    Sidecar,
    Embedded,
    None,
}

impl TriggerSource {
    pub fn label(self) -> &'static str {
        match self {
            TriggerSource::Sidecar => "사이드카",
            TriggerSource::Embedded => "내장 메타",
            TriggerSource::None => "없음",
        }
    }
}

#[derive(Debug, Clone)]
pub struct ScannedLora {
    pub id: usize,
    pub file_path: PathBuf,
    pub preview_path: Option<PathBuf>,
    pub lora_name: String,
    pub raw_base_model: String,
    pub category: String,
    pub wildcard_line: String,
    pub default_wildcard_line: String,
    pub custom_edited: bool,
    pub included: bool,
    pub trigger_source: TriggerSource,
}

#[derive(Debug, Clone, Default)]
pub struct ScanOutput {
    pub items: Vec<ScannedLora>,
    pub distribution: Vec<(String, usize)>,
    pub total_files_in_folder: usize,
    pub total_files_scanned: usize,
    pub cancelled: bool,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct ExportOutput {
    pub logs: Vec<String>,
    pub previews: Vec<(String, Vec<String>)>,
    pub saved_files_count: usize,
    pub exported_items_count: usize,
    pub error_message: Option<String>,
}

#[derive(Debug, Clone)]
pub struct ScanJobConfig {
    pub target_folder: PathBuf,
    pub filename_filters: Vec<String>,
    pub include_subfolder: bool,
    pub path_separator: PathSeparator,
    pub lora_weight: String,
    pub clip_weight: String,
    pub output_template: String,
    pub filter_opts: FilterOptions,
    pub custom_model_rules: Vec<CustomModelRule>,
    pub extra_noise_tags: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct ExportJobConfig {
    pub output_dir: PathBuf,
    pub output_filename: String,
    pub append_model_name: bool,
    pub overwrite_mode: OverwriteMode,
    pub filename_filters: Vec<String>,
    pub exact_filters: Vec<String>,
    pub keyword_filters: Vec<String>,
    pub save_unknown: bool,
}

/// 쉼표로 구분된 파일명 필터 문자열을 정제(소문자/공백제거/중복제거)합니다.
pub fn parse_filename_filters(raw: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for part in raw.split(',') {
        let clean = part.trim().to_lowercase();
        if !clean.is_empty() && !out.contains(&clean) {
            out.push(clean);
        }
    }
    out
}

/// 후보 문자열(파일명 또는 상대 경로)이 파일명 필터 중 하나라도 포함하는지 검사합니다.
pub fn matches_filename_filters(candidate: &str, filters: &[String]) -> bool {
    if filters.is_empty() {
        return true;
    }
    let lower = candidate.to_lowercase();
    filters.iter().any(|f| lower.contains(f))
}

pub struct ScanProgress {
    pub processed: AtomicUsize,
    pub total: AtomicUsize,
    pub cancel: AtomicBool,
}

impl Default for ScanProgress {
    fn default() -> Self {
        Self {
            processed: AtomicUsize::new(0),
            total: AtomicUsize::new(0),
            cancel: AtomicBool::new(false),
        }
    }
}

fn format_lora_name(
    full_path: &Path,
    target_folder: &Path,
    include_subfolder: bool,
    path_separator: PathSeparator,
) -> String {
    if include_subfolder {
        let rel = full_path.strip_prefix(target_folder).unwrap_or(full_path);
        let raw = rel.with_extension("").to_string_lossy().to_string();
        match path_separator {
            PathSeparator::Backslash => raw.replace('/', r"\"),
            PathSeparator::ForwardSlash => raw.replace('\\', "/"),
        }
    } else {
        full_path
            .file_stem()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string()
    }
}

pub fn scan_directory_sync(
    cfg: &ScanJobConfig,
    progress: Option<&ScanProgress>,
    ctx: Option<&egui::Context>,
) -> ScanOutput {
    let mut out = ScanOutput::default();

    if !cfg.target_folder.exists() {
        out.error_message = Some(format!(
            "지정한 LoRA 폴더를 찾을 수 없습니다:\n{}",
            cfg.target_folder.display()
        ));
        return out;
    }

    let mut safetensors_files: Vec<PathBuf> = WalkDir::new(&cfg.target_folder)
        .into_iter()
        .filter_map(|e| e.ok())
        .filter(|e| e.file_type().is_file())
        .filter(|e| {
            e.path()
                .extension()
                .and_then(|ext| ext.to_str())
                .map(|ext| ext.eq_ignore_ascii_case("safetensors"))
                .unwrap_or(false)
        })
        .map(|e| e.path().to_path_buf())
        .collect();

    safetensors_files.sort();
    out.total_files_in_folder = safetensors_files.len();

    if !cfg.filename_filters.is_empty() {
        safetensors_files.retain(|full_path| {
            let rel = full_path
                .strip_prefix(&cfg.target_folder)
                .unwrap_or(full_path);
            let candidate = rel.with_extension("").to_string_lossy().to_string();
            matches_filename_filters(&candidate, &cfg.filename_filters)
        });
    }

    let total = safetensors_files.len();
    out.total_files_scanned = total;

    if let Some(p) = progress {
        p.total.store(total, Ordering::Relaxed);
        p.processed.store(0, Ordering::Relaxed);
    }
    if let Some(c) = ctx {
        c.request_repaint();
    }

    if total == 0 {
        return out;
    }

    let dicts = TagDicts::new(&cfg.extra_noise_tags);

    let items: Vec<Option<ScannedLora>> = safetensors_files
        .par_iter()
        .enumerate()
        .map(|(idx, full_path)| {
            if let Some(p) = progress {
                if p.cancel.load(Ordering::Relaxed) {
                    return None;
                }
            }

            let lora_name = format_lora_name(
                full_path,
                &cfg.target_folder,
                cfg.include_subfolder,
                cfg.path_separator,
            );
            let metadata = read_safetensors_metadata(full_path);
            let sidecar = read_sidecar_data(full_path);
            let preview_path = find_preview_image(full_path);
            let raw_base_model = get_raw_base_model(&metadata, &sidecar.base_model);
            let category = classify_model_category(
                &raw_base_model,
                &metadata,
                &sidecar,
                full_path,
                &cfg.custom_model_rules,
            );

            let (raw_filtered, trigger_source) = if !sidecar.trained_words.is_empty() {
                (
                    filter_raw_tags(&sidecar.trained_words, true, &dicts, &cfg.filter_opts),
                    TriggerSource::Sidecar,
                )
            } else {
                let embedded_raw = get_embedded_trigger_words(&metadata, 80);
                if embedded_raw.is_empty() {
                    (Vec::new(), TriggerSource::None)
                } else {
                    (
                        filter_raw_tags(&embedded_raw, false, &dicts, &cfg.filter_opts),
                        TriggerSource::Embedded,
                    )
                }
            };

            let grouped_triggers = group_into_wildcards(&raw_filtered, &dicts);
            let wildcard_line = format_wildcard_line(
                &cfg.output_template,
                &lora_name,
                &cfg.lora_weight,
                &cfg.clip_weight,
                &grouped_triggers,
            );

            if let Some(p) = progress {
                let done = p.processed.fetch_add(1, Ordering::Relaxed) + 1;
                if done % 15 == 0 || done == total {
                    if let Some(c) = ctx {
                        c.request_repaint();
                    }
                }
            }

            Some(ScannedLora {
                id: idx,
                file_path: full_path.clone(),
                preview_path,
                lora_name,
                raw_base_model,
                category,
                default_wildcard_line: wildcard_line.clone(),
                wildcard_line,
                custom_edited: false,
                included: true,
                trigger_source,
            })
        })
        .collect();

    if let Some(p) = progress {
        if p.cancel.load(Ordering::Relaxed) {
            out.cancelled = true;
            return out;
        }
    }

    let mut raw_dist: HashMap<String, usize> = HashMap::new();
    let mut final_items: Vec<ScannedLora> = Vec::with_capacity(items.len());
    for item in items.into_iter().flatten() {
        *raw_dist.entry(item.raw_base_model.clone()).or_insert(0) += 1;
        final_items.push(item);
    }

    let mut dist: Vec<(String, usize)> = raw_dist.into_iter().collect();
    dist.sort_by(|a, b| b.1.cmp(&a.1));

    out.items = final_items;
    out.distribution = dist;
    out
}

pub fn run_scan_job(
    cfg: ScanJobConfig,
    progress: Arc<ScanProgress>,
    tx: Sender<ScanOutput>,
    ctx: egui::Context,
) {
    let result = scan_directory_sync(&cfg, Some(&progress), Some(&ctx));
    let _ = tx.send(result);
    ctx.request_repaint();
}

fn write_lines_to_file(
    path: &Path,
    lines: &[String],
    mode: OverwriteMode,
) -> Result<Option<String>, String> {
    let mut note: Option<String> = None;

    match mode {
        OverwriteMode::Overwrite => {
            let mut file = File::create(path).map_err(|e| format!("{}", e))?;
            for line in lines {
                writeln!(file, "{}", line).map_err(|e| format!("{}", e))?;
            }
        }
        OverwriteMode::BackupThenOverwrite => {
            if path.exists() {
                let bak_name = format!(
                    "{}.bak",
                    path.file_name()
                        .and_then(|n| n.to_str())
                        .unwrap_or("wildcard.txt")
                );
                let bak_path = path.with_file_name(&bak_name);
                fs::copy(path, &bak_path).map_err(|e| format!("백업 실패: {}", e))?;
                note = Some(format!("백업: {}", bak_name));
            }
            let mut file = File::create(path).map_err(|e| format!("{}", e))?;
            for line in lines {
                writeln!(file, "{}", line).map_err(|e| format!("{}", e))?;
            }
        }
        OverwriteMode::Append => {
            let mut file = OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .map_err(|e| format!("{}", e))?;
            for line in lines {
                writeln!(file, "{}", line).map_err(|e| format!("{}", e))?;
            }
            note = Some("이어쓰기".to_string());
        }
    }

    Ok(note)
}

pub fn export_wildcards(items: &[ScannedLora], cfg: &ExportJobConfig) -> ExportOutput {
    let mut res = ExportOutput::default();

    if let Err(e) = fs::create_dir_all(&cfg.output_dir) {
        res.error_message = Some(format!(
            "출력 폴더를 생성할 수 없습니다 ({}): {}",
            cfg.output_dir.display(),
            e
        ));
        return res;
    }

    res.logs
        .push(format!("[저장 위치] {}", cfg.output_dir.display()));
    if !cfg.filename_filters.is_empty() {
        res.logs.push(format!(
            "[파일명 필터] {}",
            cfg.filename_filters.join(", ")
        ));
    }

    let mut grouped_lines: HashMap<String, Vec<String>> = HashMap::new();
    let mut skipped_unknown = 0usize;

    for item in items {
        if !item.included {
            continue;
        }
        if !cfg.filename_filters.is_empty() {
            let stem = item
                .file_path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if !matches_filename_filters(&item.lora_name, &cfg.filename_filters)
                && !matches_filename_filters(stem, &cfg.filename_filters)
            {
                continue;
            }
        }
        if !matches_model_filters(
            &item.category,
            &cfg.exact_filters,
            &cfg.keyword_filters,
            cfg.save_unknown,
        ) {
            if item.category.eq_ignore_ascii_case("unknown") && !cfg.save_unknown {
                skipped_unknown += 1;
            }
            continue;
        }
        grouped_lines
            .entry(item.category.clone())
            .or_default()
            .push(item.wildcard_line.clone());
    }

    if skipped_unknown > 0 {
        res.logs.push(format!(
            "• [건너뜀] Unknown: {}개 ('Unknown 포함' 체크 시 저장)",
            skipped_unknown
        ));
    }

    let mut categories: Vec<(String, Vec<String>)> = grouped_lines.into_iter().collect();
    categories.sort_by(|a, b| b.1.len().cmp(&a.1.len()).then_with(|| a.0.cmp(&b.0)));

    let stem = sanitize_output_stem(&cfg.output_filename);

    if !cfg.append_model_name {
        let mut merged: Vec<String> = Vec::new();
        for (_, lines) in categories {
            merged.extend(lines);
        }

        if merged.is_empty() {
            res.logs
                .push("조건에 일치하는 선택된 LoRA 항목이 없어 파일이 생성되지 않았습니다.".to_string());
            return res;
        }

        let out_filename = format!("{}.txt", stem);
        let out_path = cfg.output_dir.join(&out_filename);
        match write_lines_to_file(&out_path, &merged, cfg.overwrite_mode) {
            Ok(note) => {
                let extra = note.map(|n| format!(" ({})", n)).unwrap_or_default();
                res.saved_files_count = 1;
                res.exported_items_count = merged.len();
                res.logs.push(format!(
                    "[완료] {} → 총 {}개 항목 저장{}",
                    out_filename,
                    merged.len(),
                    extra
                ));
                res.previews.push((out_filename, merged));
            }
            Err(e) => {
                res.logs
                    .push(format!("[오류] {} 저장 실패: {}", out_filename, e));
            }
        }
    } else {
        if categories.is_empty() {
            res.logs
                .push("조건에 일치하는 선택된 LoRA 항목이 없어 파일이 생성되지 않았습니다.".to_string());
            return res;
        }
        for (category, lines) in categories {
            let safe_cat = sanitize_unsafe_filename_chars(&category.replace(' ', "_"), '_');
            let out_filename = format!("{}_{}.txt", stem, safe_cat);
            let out_path = cfg.output_dir.join(&out_filename);
            match write_lines_to_file(&out_path, &lines, cfg.overwrite_mode) {
                Ok(note) => {
                    let extra = note.map(|n| format!(" ({})", n)).unwrap_or_default();
                    res.saved_files_count += 1;
                    res.exported_items_count += lines.len();
                    res.logs.push(format!(
                        "[완료] {} → {}개 저장{}",
                        out_filename,
                        lines.len(),
                        extra
                    ));
                    res.previews.push((out_filename, lines));
                }
                Err(e) => {
                    res.logs
                        .push(format!("[오류] {} 저장 실패: {}", out_filename, e));
                }
            }
        }
    }

    res
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(prefix: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{}_{}", prefix, nanos));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn write_fake_safetensors(path: &Path, metadata_json: &str) {
        let header = format!(r#"{{"__metadata__":{}}}"#, metadata_json);
        let bytes = header.as_bytes();
        let mut file = File::create(path).unwrap();
        file.write_all(&(bytes.len() as u64).to_le_bytes()).unwrap();
        file.write_all(bytes).unwrap();
    }

    #[test]
    fn end_to_end_scan_and_export_with_korean_name_and_backup() {
        let root = make_temp_dir("lorawcgui_test");
        let sub = root.join("sub");
        let out_dir = root.join("out");
        fs::create_dir_all(&sub).unwrap();

        let st_path = sub.join("hero_flux.safetensors");
        write_fake_safetensors(&st_path, r#"{"ss_base_model_version":"flux"}"#);
        fs::write(
            sub.join("hero_flux.civitai.info"),
            r#"{"baseModel":"Flux.1 D","trainedWords":["@hero","@hero_alt","blue eyes"]}"#,
        )
        .unwrap();

        let scan_cfg = ScanJobConfig {
            target_folder: root.clone(),
            filename_filters: Vec::new(),
            include_subfolder: true,
            path_separator: PathSeparator::ForwardSlash,
            lora_weight: "0.9".to_string(),
            clip_weight: "0.8".to_string(),
            output_template: "<lora:{name}:{weight}:{clip_weight}>".to_string(),
            filter_opts: FilterOptions::default(),
            custom_model_rules: Vec::new(),
            extra_noise_tags: Vec::new(),
        };

        let scan_res = scan_directory_sync(&scan_cfg, None, None);
        assert_eq!(scan_res.total_files_scanned, 1);
        assert_eq!(scan_res.items[0].category, "Flux");
        assert_eq!(scan_res.items[0].lora_name, "sub/hero_flux");
        assert_eq!(scan_res.items[0].trigger_source, TriggerSource::Sidecar);
        assert!(scan_res.items[0]
            .wildcard_line
            .starts_with("<lora:sub/hero_flux:0.9:0.8>, {@hero|@hero_alt}"));

        let exp_cfg = ExportJobConfig {
            output_dir: out_dir.clone(),
            output_filename: "테스트".to_string(),
            append_model_name: true,
            overwrite_mode: OverwriteMode::BackupThenOverwrite,
            filename_filters: Vec::new(),
            exact_filters: vec!["flux".to_string()],
            keyword_filters: Vec::new(),
            save_unknown: false,
        };

        let exp1 = export_wildcards(&scan_res.items, &exp_cfg);
        assert_eq!(exp1.saved_files_count, 1);
        let out_file = out_dir.join("테스트_Flux.txt");
        assert!(out_file.exists());

        let exp2 = export_wildcards(&scan_res.items, &exp_cfg);
        assert_eq!(exp2.saved_files_count, 1);
        assert!(out_dir.join("테스트_Flux.txt.bak").exists());

        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn filename_filter_matches_case_insensitively_and_supports_multiple() {
        let filters = parse_filename_filters(" 90sInspiredCollegeGirl, MisterMR , , ");
        assert_eq!(filters, vec!["90sinspiredcollegegirl", "mistermr"]);
        assert!(matches_filename_filters(
            "Allison90sInspiredCollegeGirl",
            &filters
        ));
        assert!(matches_filename_filters("mistermr_alice", &filters));
        assert!(!matches_filename_filters("OtherModelKR2V1", &filters));
        assert!(matches_filename_filters("Anything", &[]));
    }

    #[test]
    fn scan_and_export_with_filename_filter_only_processes_matching_files() {
        let root = make_temp_dir("lorawcgui_fname_filter");
        let out_dir = root.join("out");
        fs::create_dir_all(&root).unwrap();

        for name in [
            "Allison90sInspiredCollegeGirl",
            "Amy90sInspiredCollegeGirl",
            "OtherModel",
        ] {
            let st_path = root.join(format!("{}.safetensors", name));
            write_fake_safetensors(&st_path, r#"{"ss_base_model_version":"krea"}"#);
        }

        let scan_cfg = ScanJobConfig {
            target_folder: root.clone(),
            filename_filters: parse_filename_filters("90sInspiredCollegeGirl"),
            include_subfolder: false,
            path_separator: PathSeparator::Backslash,
            lora_weight: "1".to_string(),
            clip_weight: "1".to_string(),
            output_template: "<lora:{name}:{weight}>".to_string(),
            filter_opts: FilterOptions::default(),
            custom_model_rules: Vec::new(),
            extra_noise_tags: Vec::new(),
        };

        let scan_res = scan_directory_sync(&scan_cfg, None, None);
        assert_eq!(scan_res.total_files_in_folder, 3);
        assert_eq!(scan_res.total_files_scanned, 2);
        assert_eq!(scan_res.items.len(), 2);

        let exp_cfg = ExportJobConfig {
            output_dir: out_dir.clone(),
            output_filename: "college_only".to_string(),
            append_model_name: false,
            overwrite_mode: OverwriteMode::Overwrite,
            filename_filters: parse_filename_filters("90sInspiredCollegeGirl"),
            exact_filters: Vec::new(),
            keyword_filters: Vec::new(),
            save_unknown: false,
        };
        let exp = export_wildcards(&scan_res.items, &exp_cfg);
        assert_eq!(exp.saved_files_count, 1);
        assert_eq!(exp.exported_items_count, 2);
        let content = fs::read_to_string(out_dir.join("college_only.txt")).unwrap();
        assert!(content.contains("Allison90sInspiredCollegeGirl"));
        assert!(content.contains("Amy90sInspiredCollegeGirl"));
        assert!(!content.contains("OtherModel"));

        let _ = fs::remove_dir_all(&root);
    }
}
