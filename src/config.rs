use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::env;
use std::fs;
use std::path::PathBuf;

use crate::classifier::MODEL_RULES;

pub const DEFAULT_TARGET_FOLDER: &str = r"C:\ComfyUI\models\loras";
pub const DEFAULT_OUTPUT_FILENAME: &str = "lora_wildcard";
pub const DEFAULT_LORA_WEIGHT: &str = "1";
pub const DEFAULT_CLIP_WEIGHT: &str = "1";
pub const DEFAULT_OUTPUT_TEMPLATE: &str = "<lora:{name}:{weight}>";
pub const CONFIG_FILENAME: &str = "LoRaWCGUI.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum PathSeparator {
    #[default]
    Backslash,
    ForwardSlash,
}

impl PathSeparator {
    pub fn label(self) -> &'static str {
        match self {
            PathSeparator::Backslash => r"백슬래시 (\)",
            PathSeparator::ForwardSlash => "슬래시 (/)",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum OverwriteMode {
    #[default]
    Overwrite,
    BackupThenOverwrite,
    Append,
}

impl OverwriteMode {
    pub fn label(self) -> &'static str {
        match self {
            OverwriteMode::Overwrite => "덮어쓰기",
            OverwriteMode::BackupThenOverwrite => "백업(.bak) 후 저장",
            OverwriteMode::Append => "이어쓰기",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct FilterOptions {
    pub keep_face_hair: bool,
    pub keep_dress: bool,
    pub keep_nationality: bool,
    pub keep_unique_triggers: bool,
}

impl Default for FilterOptions {
    fn default() -> Self {
        Self {
            keep_face_hair: true,
            keep_dress: true,
            keep_nationality: true,
            keep_unique_triggers: true,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq, Default)]
#[serde(default)]
pub struct CustomModelRule {
    pub name: String,
    pub keywords: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ScanProfile {
    pub name: String,
    pub target_folder: String,
    pub output_dir: String,
    pub output_filename: String,
    pub append_model_name: bool,
    pub lora_weight_str: String,
    pub clip_weight_str: String,
    pub output_template: String,
    pub selected_models: HashMap<String, bool>,
    pub custom_model_filter: String,
    pub filename_filter: String,
    pub include_subfolder: bool,
    pub path_separator: PathSeparator,
    pub save_unknown: bool,
    pub filter_opts: FilterOptions,
}

impl Default for ScanProfile {
    fn default() -> Self {
        Self {
            name: String::new(),
            target_folder: DEFAULT_TARGET_FOLDER.to_string(),
            output_dir: String::new(),
            output_filename: DEFAULT_OUTPUT_FILENAME.to_string(),
            append_model_name: false,
            lora_weight_str: DEFAULT_LORA_WEIGHT.to_string(),
            clip_weight_str: DEFAULT_CLIP_WEIGHT.to_string(),
            output_template: DEFAULT_OUTPUT_TEMPLATE.to_string(),
            selected_models: HashMap::new(),
            custom_model_filter: String::new(),
            filename_filter: String::new(),
            include_subfolder: false,
            path_separator: PathSeparator::Backslash,
            save_unknown: false,
            filter_opts: FilterOptions::default(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    // v0.6 호환 필드
    pub target_folder: String,
    pub output_dir: String,
    pub output_filename: String,
    pub append_model_name: bool,
    pub lora_weight_str: String,
    pub selected_models: HashMap<String, bool>,
    pub custom_model_filter: String,
    pub filename_filter: String,
    pub include_subfolder: bool,
    pub save_unknown: bool,
    pub filter_opts: FilterOptions,
    pub dark_mode: bool,

    // v1.0 확장 필드 (모두 단일 LoRaWCGUI.json에 통합 저장)
    pub clip_weight_str: String,
    pub output_template: String,
    pub path_separator: PathSeparator,
    pub overwrite_mode: OverwriteMode,
    pub auto_export_after_scan: bool,
    pub window_size: [f32; 2],
    pub custom_model_rules: Vec<CustomModelRule>,
    pub extra_noise_tags: Vec<String>,
    pub profiles: Vec<ScanProfile>,
}

impl Default for AppConfig {
    fn default() -> Self {
        let default_out = env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_string_lossy().to_string()))
            .unwrap_or_else(|| ".".to_string());

        let mut selected_models = HashMap::new();
        for (cat, _) in MODEL_RULES {
            selected_models.insert(cat.to_string(), false);
        }

        Self {
            target_folder: DEFAULT_TARGET_FOLDER.to_string(),
            output_dir: default_out,
            output_filename: DEFAULT_OUTPUT_FILENAME.to_string(),
            append_model_name: false,
            lora_weight_str: DEFAULT_LORA_WEIGHT.to_string(),
            selected_models,
            custom_model_filter: String::new(),
            filename_filter: String::new(),
            include_subfolder: false,
            save_unknown: false,
            filter_opts: FilterOptions::default(),
            dark_mode: true,

            clip_weight_str: DEFAULT_CLIP_WEIGHT.to_string(),
            output_template: DEFAULT_OUTPUT_TEMPLATE.to_string(),
            path_separator: PathSeparator::Backslash,
            overwrite_mode: OverwriteMode::Overwrite,
            auto_export_after_scan: false,
            window_size: [1120.0, 760.0],
            custom_model_rules: Vec::new(),
            extra_noise_tags: Vec::new(),
            profiles: Vec::new(),
        }
    }
}

impl AppConfig {
    /// 항상 실행 파일과 같은 폴더의 LoRaWCGUI.json 경로를 반환합니다 (완전 포터블).
    pub fn config_path() -> PathBuf {
        env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(CONFIG_FILENAME)))
            .unwrap_or_else(|| PathBuf::from(CONFIG_FILENAME))
    }

    pub fn sync_model_keys(&mut self) {
        let mut valid_keys: HashSet<String> =
            MODEL_RULES.iter().map(|(cat, _)| cat.to_string()).collect();
        for rule in &self.custom_model_rules {
            let name = rule.name.trim();
            if !name.is_empty() {
                valid_keys.insert(name.to_string());
            }
        }
        self.selected_models.retain(|k, _| valid_keys.contains(k));
        for key in valid_keys {
            self.selected_models.entry(key).or_insert(false);
        }
    }

    pub fn clamp_window_size(&mut self) {
        if !self.window_size[0].is_finite() {
            self.window_size[0] = 1120.0;
        }
        if !self.window_size[1].is_finite() {
            self.window_size[1] = 760.0;
        }
        self.window_size[0] = self.window_size[0].clamp(800.0, 3840.0);
        self.window_size[1] = self.window_size[1].clamp(580.0, 2160.0);
    }

    pub fn load() -> Self {
        let path = Self::config_path();
        if let Ok(content) = fs::read_to_string(&path) {
            let clean = content.trim_start_matches('\u{FEFF}');
            if let Ok(mut cfg) = serde_json::from_str::<AppConfig>(clean) {
                cfg.sync_model_keys();
                cfg.clamp_window_size();
                if cfg.output_template.trim().is_empty() {
                    cfg.output_template = DEFAULT_OUTPUT_TEMPLATE.to_string();
                }
                if cfg.clip_weight_str.trim().is_empty() {
                    cfg.clip_weight_str = DEFAULT_CLIP_WEIGHT.to_string();
                }
                return cfg;
            }
        }
        Self::default()
    }

    pub fn save(&self) -> Result<(), String> {
        let path = Self::config_path();
        let json = serde_json::to_string_pretty(self)
            .map_err(|e| format!("설정 직렬화 오류: {}", e))?;
        fs::write(&path, json).map_err(|e| format!("설정 파일 저장 오류: {}", e))
    }

    pub fn capture_profile(&self, name: String) -> ScanProfile {
        ScanProfile {
            name,
            target_folder: self.target_folder.clone(),
            output_dir: self.output_dir.clone(),
            output_filename: self.output_filename.clone(),
            append_model_name: self.append_model_name,
            lora_weight_str: self.lora_weight_str.clone(),
            clip_weight_str: self.clip_weight_str.clone(),
            output_template: self.output_template.clone(),
            selected_models: self.selected_models.clone(),
            custom_model_filter: self.custom_model_filter.clone(),
            filename_filter: self.filename_filter.clone(),
            include_subfolder: self.include_subfolder,
            path_separator: self.path_separator,
            save_unknown: self.save_unknown,
            filter_opts: self.filter_opts.clone(),
        }
    }

    pub fn apply_profile(&mut self, profile: &ScanProfile) {
        self.target_folder = profile.target_folder.clone();
        self.output_dir = profile.output_dir.clone();
        self.output_filename = profile.output_filename.clone();
        self.append_model_name = profile.append_model_name;
        self.lora_weight_str = profile.lora_weight_str.clone();
        self.clip_weight_str = profile.clip_weight_str.clone();
        self.output_template = if profile.output_template.trim().is_empty() {
            DEFAULT_OUTPUT_TEMPLATE.to_string()
        } else {
            profile.output_template.clone()
        };
        self.selected_models = profile.selected_models.clone();
        self.custom_model_filter = profile.custom_model_filter.clone();
        self.filename_filter = profile.filename_filter.clone();
        self.include_subfolder = profile.include_subfolder;
        self.path_separator = profile.path_separator;
        self.save_unknown = profile.save_unknown;
        self.filter_opts = profile.filter_opts.clone();
        self.sync_model_keys();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deserialize_v06_config_backward_compatible() {
        let v06_json = r#"{
            "target_folder": "D:\\Models\\loras",
            "output_dir": "D:\\Wildcards",
            "output_filename": "my_loras",
            "append_model_name": true,
            "lora_weight_str": "0.8",
            "selected_models": { "Flux": true, "Wan": true },
            "custom_model_filter": "chroma",
            "include_subfolder": true,
            "save_unknown": false,
            "filter_opts": {
                "keep_face_hair": true,
                "keep_dress": false,
                "keep_nationality": true,
                "keep_unique_triggers": true
            },
            "dark_mode": false
        }"#;

        let mut cfg: AppConfig = serde_json::from_str(v06_json).expect("v0.6 JSON should parse");
        cfg.sync_model_keys();
        cfg.clamp_window_size();

        assert_eq!(cfg.target_folder, r"D:\Models\loras");
        assert_eq!(cfg.output_filename, "my_loras");
        assert!(cfg.append_model_name);
        assert_eq!(cfg.lora_weight_str, "0.8");
        assert_eq!(cfg.selected_models.get("Flux"), Some(&true));
        assert!(!cfg.selected_models.contains_key("Wan"));
        assert!(!cfg.filter_opts.keep_dress);
        assert!(!cfg.dark_mode);
        // New fields default cleanly
        assert_eq!(cfg.output_template, DEFAULT_OUTPUT_TEMPLATE);
        assert_eq!(cfg.clip_weight_str, DEFAULT_CLIP_WEIGHT);
        assert_eq!(cfg.path_separator, PathSeparator::Backslash);
        assert_eq!(cfg.overwrite_mode, OverwriteMode::Overwrite);
        assert_eq!(cfg.window_size, [1120.0, 760.0]);
    }

    #[test]
    fn deserialize_config_with_utf8_bom() {
        let bom_json = "\u{FEFF}{\"dark_mode\": false, \"window_size\": [1000.0, 700.0]}";
        let clean = bom_json.trim_start_matches('\u{FEFF}');
        let cfg: AppConfig = serde_json::from_str(clean).expect("BOM-stripped JSON should parse");
        assert!(!cfg.dark_mode);
        assert_eq!(cfg.window_size, [1000.0, 700.0]);
    }
}
