use eframe::egui::{self, Color32, RichText, Vec2};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::Ordering;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::thread;

use crate::classifier::{all_category_names, matches_model_filters};
use crate::config::{
    AppConfig, CustomModelRule, OverwriteMode, PathSeparator, CONFIG_FILENAME,
    DEFAULT_CLIP_WEIGHT, DEFAULT_LORA_WEIGHT, DEFAULT_OUTPUT_TEMPLATE,
};
use crate::scanner::{
    export_wildcards, matches_filename_filters, parse_filename_filters, run_scan_job,
    ExportJobConfig, ExportOutput, ScanJobConfig, ScanOutput, ScanProgress,
};
use crate::tags::sanitize_output_stem;
use crate::ui::icons::{draw_inline_icon, icon_button, small_icon_button, Icon};
use crate::ui::theme::{
    accent_color, apply_theme, badge_color, card_frame, danger_color, install_themes, setup_fonts,
    success_color,
};

#[derive(PartialEq, Eq, Clone, Copy)]
enum WorkspaceTab {
    Items,
    Distribution,
    ExportPreview,
}

#[derive(Clone, Copy)]
enum DialogTarget {
    TargetFolder,
    OutputFolder,
}

struct LoadedPreview {
    path: PathBuf,
    texture: Option<egui::TextureHandle>,
    error: Option<String>,
}

const TEMPLATE_PRESETS: &[(&str, &str)] = &[
    ("기본", "<lora:{name}:{weight}>"),
    ("CLIP 분리", "<lora:{name}:{weight}:{clip_weight}>"),
    ("이름만", "{name}"),
    ("태그만", "{tags}"),
];

pub struct LoraWildcardApp {
    config: AppConfig,
    lora_weight_slider: f32,
    clip_weight_slider: f32,
    theme_initialized: bool,
    settings_expanded: bool,

    // 스캔/내보내기 상태 (매 프레임 clone 없음)
    is_scanning: bool,
    scan_progress: Arc<ScanProgress>,
    scan_rx: Option<Receiver<ScanOutput>>,
    dialog_rx: Option<Receiver<(DialogTarget, PathBuf)>>,
    scan_output: Option<ScanOutput>,
    export_output: Option<ExportOutput>,
    status_text: String,

    // 워크스페이스 UI 상태
    active_tab: WorkspaceTab,
    search_query: String,
    category_filter: String,
    selected_item_id: Option<usize>,
    selected_preview_idx: usize,
    cached_preview_text: String,
    cached_preview_idx: usize,
    cached_preview_len: usize,
    loaded_preview: Option<LoadedPreview>,

    // 모달 상태
    show_rules_modal: bool,
    new_rule_name: String,
    new_rule_keywords: String,
    extra_noise_text: String,

    show_save_profile_modal: bool,
    new_profile_name: String,
}

impl LoraWildcardApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let config = AppConfig::load();
        setup_fonts(&cc.egui_ctx);
        install_themes(&cc.egui_ctx);
        apply_theme(&cc.egui_ctx, config.dark_mode);

        let lora_weight_slider = config
            .lora_weight_str
            .trim()
            .parse::<f32>()
            .unwrap_or(1.0)
            .clamp(0.1, 2.0);
        let clip_weight_slider = config
            .clip_weight_str
            .trim()
            .parse::<f32>()
            .unwrap_or(1.0)
            .clamp(0.1, 2.0);
        let extra_noise_text = config.extra_noise_tags.join(", ");

        Self {
            config,
            lora_weight_slider,
            clip_weight_slider,
            theme_initialized: false,
            settings_expanded: true,
            is_scanning: false,
            scan_progress: Arc::new(ScanProgress::default()),
            scan_rx: None,
            dialog_rx: None,
            scan_output: None,
            export_output: None,
            status_text: format!(
                "준비 완료 · 포터블 설정: {}",
                AppConfig::config_path().display()
            ),
            active_tab: WorkspaceTab::Items,
            search_query: String::new(),
            category_filter: String::new(),
            selected_item_id: None,
            selected_preview_idx: 0,
            cached_preview_text: String::new(),
            cached_preview_idx: usize::MAX,
            cached_preview_len: 0,
            loaded_preview: None,
            show_rules_modal: false,
            new_rule_name: String::new(),
            new_rule_keywords: String::new(),
            extra_noise_text,
            show_save_profile_modal: false,
            new_profile_name: String::new(),
        }
    }

    fn save_config_silent(&self) {
        let _ = self.config.save();
    }

    fn active_filter_lists(&self) -> (Vec<String>, Vec<String>) {
        let mut exact_filters: Vec<String> = Vec::new();
        for (cat, &checked) in &self.config.selected_models {
            if checked {
                exact_filters.push(cat.to_lowercase());
            }
        }
        let mut keyword_filters: Vec<String> = Vec::new();
        for kw in self.config.custom_model_filter.split(',') {
            let clean = kw.trim().to_lowercase();
            if !clean.is_empty() && !keyword_filters.contains(&clean) {
                keyword_filters.push(clean);
            }
        }
        (exact_filters, keyword_filters)
    }

    fn active_filename_filters(&self) -> Vec<String> {
        parse_filename_filters(&self.config.filename_filter)
    }

    fn count_exportable(&self) -> usize {
        let Some(scan) = &self.scan_output else {
            return 0;
        };
        let (exact, kws) = self.active_filter_lists();
        let fname_filters = self.active_filename_filters();
        scan.items
            .iter()
            .filter(|item| {
                let stem = item
                    .file_path
                    .file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or("");
                let name_ok = fname_filters.is_empty()
                    || matches_filename_filters(&item.lora_name, &fname_filters)
                    || matches_filename_filters(stem, &fname_filters);
                item.included
                    && name_ok
                    && matches_model_filters(&item.category, &exact, &kws, self.config.save_unknown)
            })
            .count()
    }

    fn pick_folder_async(&mut self, target: DialogTarget, ctx: &egui::Context) {
        if self.dialog_rx.is_some() {
            return;
        }
        let title = match target {
            DialogTarget::TargetFolder => "ComfyUI LoRA 폴더 선택",
            DialogTarget::OutputFolder => "와일드카드 저장 폴더 선택",
        };
        let initial = match target {
            DialogTarget::TargetFolder => PathBuf::from(&self.config.target_folder),
            DialogTarget::OutputFolder => PathBuf::from(&self.config.output_dir),
        };
        let (tx, rx) = mpsc::channel();
        let ctx_clone = ctx.clone();
        self.dialog_rx = Some(rx);

        thread::spawn(move || {
            let mut dialog = rfd::FileDialog::new().set_title(title);
            if initial.exists() {
                dialog = dialog.set_directory(initial);
            }
            if let Some(path) = dialog.pick_folder() {
                let _ = tx.send((target, path));
                ctx_clone.request_repaint();
            }
        });
    }

    fn open_output_in_explorer(&self) {
        let path = PathBuf::from(&self.config.output_dir);
        if path.exists() {
            let _ = Command::new("explorer").arg(path).spawn();
        }
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        if self.is_scanning {
            return;
        }
        self.save_config_silent();

        let lora_weight = if self.config.lora_weight_str.trim().is_empty() {
            DEFAULT_LORA_WEIGHT.to_string()
        } else {
            self.config.lora_weight_str.trim().to_string()
        };
        let clip_weight = if self.config.clip_weight_str.trim().is_empty() {
            DEFAULT_CLIP_WEIGHT.to_string()
        } else {
            self.config.clip_weight_str.trim().to_string()
        };
        let template = if self.config.output_template.trim().is_empty() {
            DEFAULT_OUTPUT_TEMPLATE.to_string()
        } else {
            self.config.output_template.clone()
        };

        let cfg = ScanJobConfig {
            target_folder: PathBuf::from(self.config.target_folder.trim()),
            filename_filters: self.active_filename_filters(),
            include_subfolder: self.config.include_subfolder,
            path_separator: self.config.path_separator,
            lora_weight,
            clip_weight,
            output_template: template,
            filter_opts: self.config.filter_opts.clone(),
            custom_model_rules: self.config.custom_model_rules.clone(),
            extra_noise_tags: self.config.extra_noise_tags.clone(),
        };

        let progress = Arc::new(ScanProgress::default());
        let (tx, rx) = mpsc::channel();
        self.scan_progress = Arc::clone(&progress);
        self.scan_rx = Some(rx);
        self.is_scanning = true;
        self.status_text = "LoRA 파일 목록 탐색 및 병렬 분석 중...".to_string();

        let ctx_clone = ctx.clone();
        thread::spawn(move || {
            run_scan_job(cfg, progress, tx, ctx_clone);
        });
    }

    fn cancel_scan(&mut self) {
        if self.is_scanning {
            self.scan_progress.cancel.store(true, Ordering::Relaxed);
            self.status_text = "스캔 취소 요청됨...".to_string();
        }
    }

    fn run_export(&mut self) {
        let Some(scan) = &self.scan_output else {
            return;
        };
        self.save_config_silent();
        let (exact_filters, keyword_filters) = self.active_filter_lists();
        let cfg = ExportJobConfig {
            output_dir: PathBuf::from(self.config.output_dir.trim()),
            output_filename: self.config.output_filename.clone(),
            append_model_name: self.config.append_model_name,
            overwrite_mode: self.config.overwrite_mode,
            filename_filters: self.active_filename_filters(),
            exact_filters,
            keyword_filters,
            save_unknown: self.config.save_unknown,
        };

        let exp = export_wildcards(&scan.items, &cfg);
        self.selected_preview_idx = 0;
        self.cached_preview_idx = usize::MAX;
        self.cached_preview_len = 0;

        if let Some(err) = &exp.error_message {
            self.status_text = format!("저장 오류: {}", err);
        } else {
            self.status_text = format!(
                "저장 완료! {}개 파일 ({}개 LoRA 항목 내보냄)",
                exp.saved_files_count, exp.exported_items_count
            );
        }
        self.export_output = Some(exp);
        self.rebuild_preview_cache();
        self.active_tab = WorkspaceTab::ExportPreview;
    }

    fn rebuild_preview_cache(&mut self) {
        let Some(exp) = &self.export_output else {
            self.cached_preview_text.clear();
            self.cached_preview_idx = usize::MAX;
            self.cached_preview_len = 0;
            return;
        };
        if exp.previews.is_empty() {
            self.cached_preview_text.clear();
            self.cached_preview_idx = usize::MAX;
            self.cached_preview_len = 0;
            return;
        }
        if self.selected_preview_idx >= exp.previews.len() {
            self.selected_preview_idx = 0;
        }
        let lines = &exp.previews[self.selected_preview_idx].1;
        if self.cached_preview_idx != self.selected_preview_idx
            || self.cached_preview_len != lines.len()
        {
            self.cached_preview_text = lines
                .iter()
                .take(200)
                .cloned()
                .collect::<Vec<_>>()
                .join("\n");
            self.cached_preview_idx = self.selected_preview_idx;
            self.cached_preview_len = lines.len();
        }
    }

    fn reset_defaults(&mut self, ctx: &egui::Context) {
        let keep_dark = self.config.dark_mode;
        let keep_profiles = self.config.profiles.clone();
        let keep_rules = self.config.custom_model_rules.clone();
        self.config = AppConfig::default();
        self.config.dark_mode = keep_dark;
        self.config.profiles = keep_profiles;
        self.config.custom_model_rules = keep_rules;
        self.config.sync_model_keys();
        self.lora_weight_slider = 1.0;
        self.clip_weight_slider = 1.0;
        self.extra_noise_text = self.config.extra_noise_tags.join(", ");
        apply_theme(ctx, self.config.dark_mode);
        self.save_config_silent();
        self.status_text = "기본 설정으로 복원했습니다 (프리셋 및 커스텀 규칙 유지).".to_string();
    }

    fn ensure_preview_loaded(&mut self, ctx: &egui::Context, path: &PathBuf) {
        if let Some(loaded) = &self.loaded_preview {
            if &loaded.path == path {
                return;
            }
        }
        let result = (|| -> Result<egui::ColorImage, String> {
            let img = image::open(path).map_err(|e| format!("이미지 로드 실패: {}", e))?;
            let thumb = img.thumbnail(300, 380).to_rgba8();
            let size = [thumb.width() as usize, thumb.height() as usize];
            Ok(egui::ColorImage::from_rgba_unmultiplied(size, &thumb))
        })();

        let entry = match result {
            Ok(color_img) => {
                let tex = ctx.load_texture(
                    format!("lora_preview_{}", path.display()),
                    color_img,
                    egui::TextureOptions::LINEAR,
                );
                LoadedPreview {
                    path: path.clone(),
                    texture: Some(tex),
                    error: None,
                }
            }
            Err(e) => LoadedPreview {
                path: path.clone(),
                texture: None,
                error: Some(e),
            },
        };
        self.loaded_preview = Some(entry);
    }

    fn poll_background_tasks(&mut self) {
        // 비동기 폴더 다이얼로그 수신
        let dialog_result = self.dialog_rx.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(v) => Some(Ok(v)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
        });
        if let Some(res) = dialog_result {
            self.dialog_rx = None;
            if let Ok((target, path)) = res {
                let s = path.to_string_lossy().to_string();
                match target {
                    DialogTarget::TargetFolder => self.config.target_folder = s,
                    DialogTarget::OutputFolder => self.config.output_dir = s,
                }
                self.save_config_silent();
            }
        }

        // 백그라운드 스캔 결과 수신
        let scan_result = self.scan_rx.as_ref().and_then(|rx| match rx.try_recv() {
            Ok(v) => Some(Ok(v)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err(())),
        });
        if let Some(res) = scan_result {
            self.scan_rx = None;
            self.is_scanning = false;
            match res {
                Ok(out) => {
                    if let Some(err) = &out.error_message {
                        self.status_text = format!("오류: {}", err);
                    } else if out.cancelled {
                        self.status_text = "스캔이 취소되었습니다.".to_string();
                    } else {
                        let count = out.items.len();
                        let filter_note = if !self.active_filename_filters().is_empty() {
                            format!(" (전체 {}개 중 필터링됨)", out.total_files_in_folder)
                        } else {
                            String::new()
                        };
                        self.status_text = format!(
                            "스캔 완료! {}개 LoRA 분석됨{} · 검토 후 [와일드카드 저장]을 누르세요.",
                            count, filter_note
                        );
                        self.selected_item_id = out.items.first().map(|i| i.id);
                        self.loaded_preview = None;
                        self.scan_output = Some(out);
                        self.active_tab = WorkspaceTab::Items;
                        if self.config.auto_export_after_scan && count > 0 {
                            self.run_export();
                        }
                        return;
                    }
                    self.scan_output = Some(out);
                }
                Err(_) => {
                    self.status_text = "스캔 작업 스레드가 예기치 않게 종료되었습니다.".to_string();
                }
            }
        }
    }

    fn handle_drag_and_drop(&mut self, ctx: &egui::Context) {
        let dropped = ctx.input(|i| i.raw.dropped_files.clone());
        if let Some(file) = dropped.into_iter().next() {
            if let Some(path) = file.path {
                let target_dir = if path.is_dir() {
                    Some(path)
                } else {
                    path.parent().map(|p| p.to_path_buf())
                };
                if let Some(dir) = target_dir {
                    self.config.target_folder = dir.to_string_lossy().to_string();
                    self.save_config_silent();
                    self.status_text =
                        format!("드래그 앤 드롭으로 폴더 지정됨: {}", dir.display());
                }
            }
        }

        let is_hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if is_hovering {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("drop_overlay"),
            ));
            painter.rect_filled(
                screen,
                egui::Rounding::ZERO,
                Color32::from_rgba_unmultiplied(79, 70, 229, 75),
            );
            painter.rect_stroke(
                screen.shrink(12.0),
                egui::Rounding::same(14.0),
                egui::Stroke::new(3.0_f32, Color32::WHITE),
            );
            painter.text(
                screen.center(),
                egui::Align2::CENTER_CENTER,
                "여기에 LoRA 폴더를 놓아 대상 경로로 지정하세요",
                egui::FontId::proportional(20.0),
                Color32::WHITE,
            );
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let (f5, ctrl_enter, ctrl_s, ctrl_o, esc) = ctx.input(|i| {
            let cmd = i.modifiers.command || i.modifiers.ctrl;
            (
                i.key_pressed(egui::Key::F5),
                cmd && i.key_pressed(egui::Key::Enter),
                cmd && i.key_pressed(egui::Key::S),
                cmd && i.key_pressed(egui::Key::O),
                i.key_pressed(egui::Key::Escape),
            )
        });

        if esc {
            if self.show_rules_modal {
                self.show_rules_modal = false;
            } else if self.show_save_profile_modal {
                self.show_save_profile_modal = false;
            } else if self.is_scanning {
                self.cancel_scan();
            }
        }
        if (f5 || ctrl_enter) && !self.is_scanning {
            self.start_scan(ctx);
        }
        if ctrl_s && !self.is_scanning && self.scan_output.is_some() {
            self.run_export();
        }
        if ctrl_o {
            self.pick_folder_async(DialogTarget::TargetFolder, ctx);
        }
    }

    fn draw_menu_bar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("top_menu_bar").show(ctx, |ui| {
            egui::menu::bar(ui, |ui| {
                ui.menu_button("파일", |ui| {
                    if ui.button("LoRA 폴더 선택... (Ctrl+O)").clicked() {
                        self.pick_folder_async(DialogTarget::TargetFolder, ctx);
                        ui.close_menu();
                    }
                    if ui.button("출력 폴더 선택...").clicked() {
                        self.pick_folder_async(DialogTarget::OutputFolder, ctx);
                        ui.close_menu();
                    }
                    if ui.button("출력 폴더 열기").clicked() {
                        self.open_output_in_explorer();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("현재 설정 지금 저장").clicked() {
                        self.status_text = match self.config.save() {
                            Ok(_) => format!("설정이 {} 에 저장되었습니다.", CONFIG_FILENAME),
                            Err(e) => e,
                        };
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("종료").clicked() {
                        self.save_config_silent();
                        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    }
                });

                ui.menu_button("프리셋", |ui| {
                    if ui.button("현재 설정을 프리셋으로 저장...").clicked() {
                        self.new_profile_name.clear();
                        self.show_save_profile_modal = true;
                        ui.close_menu();
                    }
                    if !self.config.profiles.is_empty() {
                        ui.separator();
                        let mut apply_idx: Option<usize> = None;
                        let mut delete_idx: Option<usize> = None;
                        for (idx, p) in self.config.profiles.iter().enumerate() {
                            ui.horizontal(|ui| {
                                if ui.button(&p.name).clicked() {
                                    apply_idx = Some(idx);
                                }
                                if ui.small_button("삭제").clicked() {
                                    delete_idx = Some(idx);
                                }
                            });
                        }
                        if let Some(idx) = apply_idx {
                            let prof = self.config.profiles[idx].clone();
                            self.config.apply_profile(&prof);
                            self.lora_weight_slider = self
                                .config
                                .lora_weight_str
                                .trim()
                                .parse::<f32>()
                                .unwrap_or(1.0)
                                .clamp(0.1, 2.0);
                            self.clip_weight_slider = self
                                .config
                                .clip_weight_str
                                .trim()
                                .parse::<f32>()
                                .unwrap_or(1.0)
                                .clamp(0.1, 2.0);
                            self.save_config_silent();
                            self.status_text = format!("프리셋 '{}' 적용됨.", prof.name);
                            ui.close_menu();
                        } else if let Some(idx) = delete_idx {
                            let removed = self.config.profiles.remove(idx);
                            self.save_config_silent();
                            self.status_text = format!("프리셋 '{}' 삭제됨.", removed.name);
                        }
                    }
                });

                ui.menu_button("규칙", |ui| {
                    if ui.button("커스텀 모델 규칙 / 무시 태그 편집...").clicked() {
                        self.extra_noise_text = self.config.extra_noise_tags.join(", ");
                        self.show_rules_modal = true;
                        ui.close_menu();
                    }
                });

                ui.menu_button("보기", |ui| {
                    let theme_lbl = if self.config.dark_mode {
                        "라이트 모드로 전환"
                    } else {
                        "다크 모드로 전환"
                    };
                    if ui.button(theme_lbl).clicked() {
                        self.config.dark_mode = !self.config.dark_mode;
                        apply_theme(ctx, self.config.dark_mode);
                        self.save_config_silent();
                        ui.close_menu();
                    }
                    let panel_lbl = if self.settings_expanded {
                        "설정 패널 접기"
                    } else {
                        "설정 패널 펼치기"
                    };
                    if ui.button(panel_lbl).clicked() {
                        self.settings_expanded = !self.settings_expanded;
                        ui.close_menu();
                    }
                });

                ui.menu_button("도구", |ui| {
                    if ui.button("모델 필터 전체 선택").clicked() {
                        for val in self.config.selected_models.values_mut() {
                            *val = true;
                        }
                        self.save_config_silent();
                        ui.close_menu();
                    }
                    if ui.button("모델 필터 전체 해제 (전체 추출)").clicked() {
                        for val in self.config.selected_models.values_mut() {
                            *val = false;
                        }
                        self.config.custom_model_filter.clear();
                        self.save_config_silent();
                        ui.close_menu();
                    }
                    ui.separator();
                    if ui.button("설정 기본값 복원").clicked() {
                        self.reset_defaults(ctx);
                        ui.close_menu();
                    }
                });

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (icon, lbl) = if self.config.dark_mode {
                        (Icon::Sun, "라이트")
                    } else {
                        (Icon::Moon, "다크")
                    };
                    if small_icon_button(ui, icon, lbl).clicked() {
                        self.config.dark_mode = !self.config.dark_mode;
                        apply_theme(ctx, self.config.dark_mode);
                        self.save_config_silent();
                    }
                    let toggle_lbl = if self.settings_expanded {
                        "설정 접기"
                    } else {
                        "설정 펼치기"
                    };
                    if small_icon_button(ui, Icon::Sliders, toggle_lbl).clicked() {
                        self.settings_expanded = !self.settings_expanded;
                    }
                });
            });
        });
    }

    fn draw_status_bar(&self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status_bar")
            .resizable(false)
            .exact_height(28.0)
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            RichText::new("LoRaWCGUI v1.0 · Produced by Chun Jong-Un")
                                .size(11.5)
                                .weak(),
                        );
                        ui.separator();
                        ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                            if self.is_scanning {
                                ui.spinner();
                            }
                            ui.add(
                                egui::Label::new(RichText::new(&self.status_text).size(12.0))
                                    .truncate(),
                            );
                        });
                    });
                });
            });
    }

    fn draw_header(&self, ui: &mut egui::Ui) {
        let accent = accent_color(self.config.dark_mode);
        ui.horizontal(|ui| {
            // 4-point sparkle accent emblem (procedural vector, 0 KB font overhead)
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
            if ui.is_rect_visible(rect) {
                let c = rect.center();
                let r_outer = rect.width() * 0.44;
                let r_mid = rect.width() * 0.14;
                let vertical_diamond = vec![
                    egui::Pos2::new(c.x, c.y - r_outer),
                    egui::Pos2::new(c.x + r_mid, c.y),
                    egui::Pos2::new(c.x, c.y + r_outer),
                    egui::Pos2::new(c.x - r_mid, c.y),
                ];
                let horizontal_diamond = vec![
                    egui::Pos2::new(c.x - r_outer, c.y),
                    egui::Pos2::new(c.x, c.y - r_mid),
                    egui::Pos2::new(c.x + r_outer, c.y),
                    egui::Pos2::new(c.x, c.y + r_mid),
                ];
                ui.painter().add(egui::Shape::convex_polygon(
                    vertical_diamond,
                    accent,
                    egui::Stroke::NONE,
                ));
                ui.painter().add(egui::Shape::convex_polygon(
                    horizontal_diamond,
                    accent,
                    egui::Stroke::NONE,
                ));
            }
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 1.0;
                ui.label(
                    RichText::new("Comfy UI LoRA Wildcard Studio")
                        .size(20.0)
                        .strong(),
                );
                ui.label(
                    RichText::new(
                        "LoRA 폴더를 scan하여 모델별 Dynamic Prompts 와일드카드(.txt)를 자동 생성합니다",
                    )
                    .size(12.5)
                    .weak(),
                );
            });
        });
    }

    fn draw_settings_card(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let dark = self.config.dark_mode;
        let accent = accent_color(dark);

        card_frame(dark).show(ui, |ui| {
            ui.set_width(ui.available_width());

            // 반응형 경로 입력 행 (우측 버튼 우선 배치 후 남은 폭 전체를 TextEdit에 할당)
            ui.horizontal(|ui| {
                ui.add_sized([104.0, 22.0], egui::Label::new("LoRA 대상 폴더"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_icon_button(ui, Icon::Folder, "찾아보기").clicked() {
                        self.pick_folder_async(DialogTarget::TargetFolder, ctx);
                    }
                    let edit_w = ui.available_width().max(120.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.config.target_folder)
                            .desired_width(edit_w)
                            .hint_text(r"C:\ComfyUI\models\loras (드래그 앤 드롭 가능)"),
                    );
                });
            });

            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.add_sized([104.0, 22.0], egui::Label::new("파일명 필터"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if !self.config.filename_filter.is_empty()
                        && ui.small_button("지우기").clicked()
                    {
                        self.config.filename_filter.clear();
                    }
                    ui.label(
                        RichText::new("(대소문자 무시 · 쉼표로 여러 개 · 비우면 전체)")
                            .size(11.5)
                            .weak(),
                    );
                    let edit_w = ui.available_width().max(120.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.config.filename_filter)
                            .desired_width(edit_w)
                            .hint_text("예: 90sInspiredCollegeGirl, MisterMR"),
                    );
                });
            });

            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.add_sized([104.0, 22.0], egui::Label::new("출력 저장 폴더"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if small_icon_button(ui, Icon::OpenExternal, "열기").clicked() {
                        self.open_output_in_explorer();
                    }
                    if small_icon_button(ui, Icon::Folder, "찾아보기").clicked() {
                        self.pick_folder_async(DialogTarget::OutputFolder, ctx);
                    }
                    let edit_w = ui.available_width().max(120.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.config.output_dir)
                            .desired_width(edit_w),
                    );
                });
            });

            ui.add_space(6.0);

            // 출력 파일명 및 덮어쓰기 모드
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                ui.add_sized([104.0, 22.0], egui::Label::new("출력 파일명"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.config.output_filename)
                        .desired_width(180.0)
                        .hint_text("lora_wildcard"),
                );
                let stem = sanitize_output_stem(&self.config.output_filename);
                let preview_name = if self.config.append_model_name {
                    format!("→ {}_<모델명>.txt", stem)
                } else {
                    format!("→ {}.txt", stem)
                };
                ui.label(RichText::new(preview_name).size(12.0).weak());
                ui.checkbox(
                    &mut self.config.append_model_name,
                    "모델별 파일 분리",
                );
                egui::ComboBox::from_id_salt("overwrite_mode_combo")
                    .selected_text(self.config.overwrite_mode.label())
                    .show_ui(ui, |ui| {
                        for mode in [
                            OverwriteMode::Overwrite,
                            OverwriteMode::BackupThenOverwrite,
                            OverwriteMode::Append,
                        ] {
                            ui.selectable_value(
                                &mut self.config.overwrite_mode,
                                mode,
                                mode.label(),
                            );
                        }
                    });
            });

            ui.add_space(6.0);

            // 템플릿 & 가중치
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                ui.add_sized([104.0, 22.0], egui::Label::new("출력 템플릿"));
                ui.add(
                    egui::TextEdit::singleline(&mut self.config.output_template)
                        .desired_width(210.0)
                        .font(egui::TextStyle::Monospace),
                );
                for (label, tpl) in TEMPLATE_PRESETS {
                    if ui.small_button(*label).clicked() {
                        self.config.output_template = (*tpl).to_string();
                    }
                }
                ui.separator();
                ui.label("Weight:");
                let w_resp = ui.add(
                    egui::TextEdit::singleline(&mut self.config.lora_weight_str)
                        .desired_width(58.0)
                        .hint_text("1"),
                );
                if w_resp.changed() {
                    if let Ok(v) = self.config.lora_weight_str.trim().parse::<f32>() {
                        self.lora_weight_slider = v.clamp(0.1, 2.0);
                    }
                }
                if ui
                    .add(
                        egui::Slider::new(&mut self.lora_weight_slider, 0.1..=2.0)
                            .step_by(0.05)
                            .show_value(false),
                    )
                    .changed()
                {
                    self.config.lora_weight_str = format_trimmed_f32(self.lora_weight_slider);
                }
                if self.config.output_template.contains("{clip_weight}") {
                    ui.label("CLIP:");
                    let cw_resp = ui.add(
                        egui::TextEdit::singleline(&mut self.config.clip_weight_str)
                            .desired_width(50.0)
                            .hint_text("1"),
                    );
                    if cw_resp.changed() {
                        if let Ok(v) = self.config.clip_weight_str.trim().parse::<f32>() {
                            self.clip_weight_slider = v.clamp(0.1, 2.0);
                        }
                    }
                }
            });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(4.0);

            // 모델 종류 필터 칩
            ui.horizontal(|ui| {
                ui.label(RichText::new("모델 필터").strong());
                ui.label(
                    RichText::new("(미선택 시 전체 · 칩은 정확 일치 / 키워드는 부분 일치)")
                        .size(11.5)
                        .weak(),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("전체 해제").clicked() {
                        for val in self.config.selected_models.values_mut() {
                            *val = false;
                        }
                        self.config.custom_model_filter.clear();
                    }
                    if ui.small_button("전체 선택").clicked() {
                        for val in self.config.selected_models.values_mut() {
                            *val = true;
                        }
                    }
                });
            });

            ui.add_space(4.0);

            let categories = all_category_names(&self.config.custom_model_rules);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(6.0, 6.0);
                for cat in &categories {
                    let is_selected = self
                        .config
                        .selected_models
                        .get(cat)
                        .copied()
                        .unwrap_or(false);
                    let mut btn = egui::Button::new(RichText::new(cat).size(12.0).color(
                        if is_selected {
                            Color32::WHITE
                        } else {
                            ui.visuals().text_color()
                        },
                    ))
                    .rounding(egui::Rounding::same(14.0))
                    .min_size(Vec2::new(62.0, 24.0));
                    if is_selected {
                        btn = btn.fill(accent);
                    }
                    if ui.add(btn).clicked() {
                        self.config
                            .selected_models
                            .insert(cat.clone(), !is_selected);
                    }
                }
            });

            ui.add_space(6.0);

            // 추가 키워드 & 세부 옵션
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = Vec2::new(10.0, 6.0);
                ui.label("키워드:");
                ui.add(
                    egui::TextEdit::singleline(&mut self.config.custom_model_filter)
                        .desired_width(150.0)
                        .hint_text("예: lumina, chroma"),
                );
                ui.checkbox(&mut self.config.save_unknown, "Unknown 포함");
                ui.separator();
                ui.checkbox(&mut self.config.include_subfolder, "하위 폴더 포함");
                if self.config.include_subfolder {
                    egui::ComboBox::from_id_salt("path_sep_combo")
                        .selected_text(self.config.path_separator.label())
                        .show_ui(ui, |ui| {
                            ui.selectable_value(
                                &mut self.config.path_separator,
                                PathSeparator::Backslash,
                                PathSeparator::Backslash.label(),
                            );
                            ui.selectable_value(
                                &mut self.config.path_separator,
                                PathSeparator::ForwardSlash,
                                PathSeparator::ForwardSlash.label(),
                            );
                        });
                }
                ui.checkbox(&mut self.config.filter_opts.keep_face_hair, "얼굴/헤어");
                ui.checkbox(&mut self.config.filter_opts.keep_dress, "의상");
                ui.checkbox(&mut self.config.filter_opts.keep_nationality, "국적");
                ui.checkbox(
                    &mut self.config.filter_opts.keep_unique_triggers,
                    "고유 트리거",
                );
                ui.checkbox(&mut self.config.auto_export_after_scan, "스캔 후 즉시 저장");
            });
        });
    }

    fn draw_action_bar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let dark = self.config.dark_mode;
        let accent = accent_color(dark);
        let exportable_count = self.count_exportable();

        ui.horizontal(|ui| {
            if self.is_scanning {
                if icon_button(
                    ui,
                    Icon::Stop,
                    "스캔 취소 (Esc)",
                    Vec2::new(150.0, 36.0),
                    Some(danger_color(dark)),
                    Color32::WHITE,
                )
                .clicked()
                {
                    self.cancel_scan();
                }

                let processed = self.scan_progress.processed.load(Ordering::Relaxed);
                let total = self.scan_progress.total.load(Ordering::Relaxed);
                if total > 0 {
                    let ratio = (processed as f32 / total as f32).clamp(0.0, 1.0);
                    ui.add(
                        egui::ProgressBar::new(ratio)
                            .desired_width((ui.available_width() - 210.0).max(120.0))
                            .text(format!("{} / {} 파일 분석 중", processed, total))
                            .animate(true),
                    );
                }
            } else {
                if icon_button(
                    ui,
                    Icon::Play,
                    "LoRA 폴더 스캔 (F5)",
                    Vec2::new(180.0, 36.0),
                    Some(accent),
                    Color32::WHITE,
                )
                .clicked()
                {
                    self.start_scan(ctx);
                }

                let can_export = self.scan_output.is_some() && exportable_count > 0;
                let export_label = format!("와일드카드 저장 ({}개 · Ctrl+S)", exportable_count);
                let fill = if can_export {
                    success_color(dark)
                } else {
                    Color32::from_rgb(90, 95, 110)
                };
                if ui
                    .add_enabled_ui(can_export, |ui| {
                        icon_button(
                            ui,
                            Icon::Save,
                            &export_label,
                            Vec2::new(210.0, 36.0),
                            Some(fill),
                            Color32::WHITE,
                        )
                    })
                    .inner
                    .clicked()
                {
                    self.run_export();
                }

                if let Some(scan) = &self.scan_output {
                    ui.label(
                        RichText::new(format!(
                            "총 {}개 스캔됨 · 선택 {}개",
                            scan.items.len(),
                            exportable_count
                        ))
                        .size(12.0)
                        .weak(),
                    );
                }
            }
        });
    }

    fn draw_workspace(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let dark = self.config.dark_mode;

        // LoRA 목록 탭에서 선택된 항목이 있을 때만 우측 인스펙터 패널 표시
        let show_inspector = self.active_tab == WorkspaceTab::Items
            && self.selected_item_id.is_some()
            && self
                .scan_output
                .as_ref()
                .map(|s| !s.items.is_empty())
                .unwrap_or(false);

        if show_inspector {
            let selected_id = self.selected_item_id.unwrap();
            egui::SidePanel::right("lora_inspector_panel")
                .resizable(true)
                .default_width(330.0)
                .min_width(260.0)
                .max_width(480.0)
                .frame(card_frame(dark))
                .show_inside(ui, |ui| {
                    self.draw_inspector(ui, ctx, selected_id);
                });
        }

        // 중앙 메인 패널
        card_frame(dark).show(ui, |ui| {
            ui.set_min_size(Vec2::new(
                ui.available_width(),
                (ui.available_height() - 4.0).max(120.0),
            ));
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.active_tab, WorkspaceTab::Items, "LoRA 목록");
                ui.selectable_value(
                    &mut self.active_tab,
                    WorkspaceTab::Distribution,
                    "베이스 모델 분포",
                );
                ui.selectable_value(
                    &mut self.active_tab,
                    WorkspaceTab::ExportPreview,
                    "생성 로그 / 미리보기",
                );
            });
            ui.separator();
            ui.add_space(4.0);

            match self.active_tab {
                WorkspaceTab::Items => self.draw_items_tab(ui),
                WorkspaceTab::Distribution => self.draw_distribution_tab(ui),
                WorkspaceTab::ExportPreview => self.draw_export_preview_tab(ui),
            }
        });
    }

    fn draw_items_tab(&mut self, ui: &mut egui::Ui) {
        let dark = self.config.dark_mode;
        let Some(scan) = self.scan_output.as_ref() else {
            ui.vertical_centered(|ui| {
                ui.add_space(36.0);
                ui.label(
                    RichText::new(
                        "LoRA 폴더를 선택한 뒤 [LoRA 폴더 스캔 (F5)] 버튼을 누르거나 폴더를 창 위로 드래그하세요.",
                    )
                    .weak(),
                );
            });
            return;
        };

        if let Some(err) = &scan.error_message {
            ui.horizontal(|ui| {
                draw_inline_icon(ui, Icon::Warning, 16.0, danger_color(dark));
                ui.colored_label(Color32::from_rgb(248, 113, 113), err);
            });
            return;
        }

        if scan.items.is_empty() {
            if scan.total_files_in_folder > 0 {
                ui.label(
                    RichText::new(format!(
                        "폴더 내 {}개 파일 중 파일명 필터 조건에 일치하는 LoRA가 없습니다.",
                        scan.total_files_in_folder
                    ))
                    .weak(),
                );
            } else {
                ui.label(RichText::new("지정한 폴더에 .safetensors 파일이 없습니다.").weak());
            }
            return;
        }

        // 검색/필터 바
        let mut available_cats: Vec<String> = Vec::new();
        for item in &scan.items {
            if !available_cats.contains(&item.category) {
                available_cats.push(item.category.clone());
            }
        }
        available_cats.sort();

        let mut check_all_filtered = false;
        let mut uncheck_all_filtered = false;

        ui.horizontal(|ui| {
            draw_inline_icon(ui, Icon::Search, 14.0, ui.visuals().text_color());
            ui.add(
                egui::TextEdit::singleline(&mut self.search_query)
                    .desired_width(220.0)
                    .hint_text("파일명 또는 트리거 검색..."),
            );

            let combo_label = if self.category_filter.is_empty() {
                "모든 카테고리"
            } else {
                self.category_filter.as_str()
            };
            egui::ComboBox::from_id_salt("list_cat_filter")
                .selected_text(combo_label)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut self.category_filter,
                        String::new(),
                        "모든 카테고리",
                    );
                    for cat in &available_cats {
                        ui.selectable_value(&mut self.category_filter, cat.clone(), cat);
                    }
                });

            if ui.small_button("검색 결과 선택").clicked() {
                check_all_filtered = true;
            }
            if ui.small_button("검색 결과 해제").clicked() {
                uncheck_all_filtered = true;
            }
        });

        ui.add_space(6.0);

        let query = self.search_query.trim().to_lowercase();
        let cat_filter = self.category_filter.clone();
        let mut filtered_indices: Vec<usize> = Vec::new();

        if let Some(scan_mut) = self.scan_output.as_mut() {
            for (idx, item) in scan_mut.items.iter().enumerate() {
                if !cat_filter.is_empty() && item.category != cat_filter {
                    continue;
                }
                if !query.is_empty()
                    && !item.lora_name.to_lowercase().contains(&query)
                    && !item.wildcard_line.to_lowercase().contains(&query)
                    && !item.category.to_lowercase().contains(&query)
                {
                    continue;
                }
                filtered_indices.push(idx);
            }

            if check_all_filtered {
                for &idx in &filtered_indices {
                    scan_mut.items[idx].included = true;
                }
            }
            if uncheck_all_filtered {
                for &idx in &filtered_indices {
                    scan_mut.items[idx].included = false;
                }
            }

            let row_h = 28.0;
            let total_rows = filtered_indices.len();
            egui::ScrollArea::vertical()
                .id_salt("lora_items_virtual_scroll")
                .auto_shrink([false, false])
                .show_rows(ui, row_h, total_rows, |ui, row_range| {
                    for r in row_range {
                        let idx = filtered_indices[r];
                        let item = &mut scan_mut.items[idx];
                        let is_selected = self.selected_item_id == Some(item.id);

                        let row_bg = if is_selected {
                            Color32::from_rgba_unmultiplied(
                                accent_color(dark).r(),
                                accent_color(dark).g(),
                                accent_color(dark).b(),
                                50,
                            )
                        } else if r % 2 == 1 {
                            if dark {
                                Color32::from_rgba_unmultiplied(255, 255, 255, 8)
                            } else {
                                Color32::from_rgba_unmultiplied(0, 0, 0, 6)
                            }
                        } else {
                            Color32::TRANSPARENT
                        };

                        let resp = egui::Frame::none()
                            .fill(row_bg)
                            .rounding(egui::Rounding::same(4.0))
                            .inner_margin(egui::Margin::symmetric(6.0, 2.0))
                            .show(ui, |ui| {
                                ui.set_min_height(row_h - 4.0);
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut item.included, "");

                                    let cat_bg = badge_color(dark, &item.category);
                                    egui::Frame::none()
                                        .fill(cat_bg)
                                        .rounding(egui::Rounding::same(4.0))
                                        .inner_margin(egui::Margin::symmetric(6.0, 1.0))
                                        .show(ui, |ui| {
                                            ui.label(RichText::new(&item.category).size(11.0));
                                        });

                                    let name_text = if item.custom_edited {
                                        format!("* {}", item.lora_name)
                                    } else {
                                        item.lora_name.clone()
                                    };
                                    let click_resp = ui.add(
                                        egui::SelectableLabel::new(
                                            is_selected,
                                            RichText::new(name_text).size(12.5),
                                        ),
                                    );
                                    if click_resp.clicked() {
                                        self.selected_item_id = Some(item.id);
                                    }

                                    ui.label(
                                        RichText::new(format!("[{}]", item.trigger_source.label()))
                                            .size(10.5)
                                            .weak(),
                                    );

                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(&item.wildcard_line)
                                                .monospace()
                                                .size(11.5)
                                                .weak(),
                                        )
                                        .truncate(),
                                    );
                                });
                            });
                        if resp.response.interact(egui::Sense::click()).clicked() {
                            self.selected_item_id = Some(item.id);
                        }
                    }
                });
        }
    }

    fn draw_inspector(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, selected_id: usize) {
        let preview_path_opt = self
            .scan_output
            .as_ref()
            .and_then(|s| s.items.iter().find(|i| i.id == selected_id))
            .and_then(|i| i.preview_path.clone());

        if let Some(ref p) = preview_path_opt {
            self.ensure_preview_loaded(ctx, p);
        }

        let categories = all_category_names(&self.config.custom_model_rules);
        let Some(scan) = self.scan_output.as_mut() else {
            return;
        };
        let Some(item) = scan.items.iter_mut().find(|i| i.id == selected_id) else {
            return;
        };

        egui::ScrollArea::vertical()
            .id_salt("inspector_scroll")
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new("LoRA 인스펙터").size(14.5).strong());
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("닫기").clicked() {
                            self.selected_item_id = None;
                        }
                    });
                });
                ui.separator();

                // 미리보기 썸네일 (선택된 1개만 lazy-load)
                if let Some(ref p) = preview_path_opt {
                    if let Some(loaded) = &self.loaded_preview {
                        if &loaded.path == p {
                            if let Some(tex) = &loaded.texture {
                                let avail = ui.available_width().max(120.0);
                                let sz = tex.size_vec2();
                                let scale = (avail / sz.x).min(240.0 / sz.y).min(1.0);
                                ui.centered_and_justified(|ui| {
                                    ui.image((tex.id(), sz * scale));
                                });
                            } else if let Some(err) = &loaded.error {
                                ui.label(RichText::new(err).weak().size(11.5));
                            }
                        }
                    }
                    ui.add_space(6.0);
                } else {
                    ui.horizontal(|ui| {
                        draw_inline_icon(ui, Icon::Image, 14.0, ui.visuals().weak_text_color());
                        ui.label(
                            RichText::new("미리보기 이미지 없음 (.preview.png / .webp / .jpg)")
                                .size(11.0)
                                .weak(),
                        );
                    });
                    ui.add_space(4.0);
                }

                ui.checkbox(&mut item.included, "내보내기 목록에 포함");
                ui.add_space(4.0);

                ui.label(RichText::new("파일명").size(11.5).weak());
                ui.label(RichText::new(&item.lora_name).strong());
                ui.add_space(4.0);

                ui.label(RichText::new("경로").size(11.5).weak());
                ui.label(RichText::new(item.file_path.display().to_string()).size(11.0));
                ui.add_space(4.0);

                ui.label(
                    RichText::new(format!(
                        "원본 Base Model: {} · 태그 출처: {}",
                        item.raw_base_model,
                        item.trigger_source.label()
                    ))
                    .size(11.5)
                    .weak(),
                );
                ui.add_space(6.0);

                ui.horizontal(|ui| {
                    ui.label("분류 카테고리:");
                    egui::ComboBox::from_id_salt("inspector_cat_combo")
                        .selected_text(&item.category)
                        .show_ui(ui, |ui| {
                            for cat in &categories {
                                ui.selectable_value(&mut item.category, cat.clone(), cat);
                            }
                            ui.selectable_value(
                                &mut item.category,
                                "Unknown".to_string(),
                                "Unknown",
                            );
                        });
                });

                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("생성될 와일드카드 줄 (편집 가능)").strong());
                });
                let edit_resp = ui.add(
                    egui::TextEdit::multiline(&mut item.wildcard_line)
                        .font(egui::TextStyle::Monospace)
                        .desired_rows(5)
                        .desired_width(f32::INFINITY),
                );
                if edit_resp.changed() {
                    item.custom_edited = item.wildcard_line != item.default_wildcard_line;
                }

                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if small_icon_button(ui, Icon::Copy, "한 줄 복사").clicked() {
                        ui.ctx().copy_text(item.wildcard_line.clone());
                    }
                    if item.custom_edited
                        && small_icon_button(ui, Icon::Refresh, "기본값 복원").clicked()
                    {
                        item.wildcard_line = item.default_wildcard_line.clone();
                        item.custom_edited = false;
                    }
                });
            });
    }

    fn draw_distribution_tab(&self, ui: &mut egui::Ui) {
        let Some(scan) = &self.scan_output else {
            ui.label(RichText::new("먼저 LoRA 폴더를 스캔하세요.").weak());
            return;
        };
        if scan.distribution.is_empty() {
            ui.label(RichText::new("분포 데이터가 없습니다.").weak());
            return;
        }
        let max_cnt = scan
            .distribution
            .first()
            .map(|(_, c)| *c)
            .unwrap_or(1)
            .max(1);

        egui::ScrollArea::vertical()
            .id_salt("dist_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                for (bm, cnt) in &scan.distribution {
                    ui.horizontal(|ui| {
                        ui.add_sized([280.0, 18.0], egui::Label::new(bm).truncate());
                        let ratio = *cnt as f32 / max_cnt as f32;
                        ui.add(
                            egui::ProgressBar::new(ratio)
                                .desired_width((ui.available_width() - 16.0).max(120.0))
                                .text(format!("{}개", cnt)),
                        );
                    });
                }
            });
    }

    fn draw_export_preview_tab(&mut self, ui: &mut egui::Ui) {
        let dark = self.config.dark_mode;
        if self.export_output.is_none() {
            ui.label(
                RichText::new("아직 저장된 결과가 없습니다. [와일드카드 저장] 버튼을 눌러주세요.")
                    .weak(),
            );
            return;
        }

        let err_opt = self
            .export_output
            .as_ref()
            .and_then(|e| e.error_message.clone());
        if let Some(err) = err_opt {
            ui.horizontal(|ui| {
                draw_inline_icon(ui, Icon::Warning, 16.0, danger_color(dark));
                ui.colored_label(Color32::from_rgb(248, 113, 113), err);
            });
            return;
        }

        if let Some(exp) = &self.export_output {
            ui.label(RichText::new("저장 로그").strong());
            egui::ScrollArea::vertical()
                .id_salt("export_logs_scroll")
                .max_height(100.0)
                .show(ui, |ui| {
                    for line in &exp.logs {
                        ui.label(RichText::new(line).size(12.0));
                    }
                });
        }

        ui.separator();
        ui.add_space(4.0);

        let previews_meta: Vec<(String, usize)> = self
            .export_output
            .as_ref()
            .map(|e| e.previews.iter().map(|(f, l)| (f.clone(), l.len())).collect())
            .unwrap_or_default();

        if previews_meta.is_empty() {
            ui.label(RichText::new("미리볼 수 있는 생성된 파일이 없습니다.").weak());
            return;
        }

        if self.selected_preview_idx >= previews_meta.len() {
            self.selected_preview_idx = 0;
        }

        let mut selection_changed = false;
        let mut copy_clicked = false;
        ui.horizontal(|ui| {
            ui.label("파일 선택:");
            egui::ComboBox::from_id_salt("preview_file_combo")
                .selected_text(&previews_meta[self.selected_preview_idx].0)
                .show_ui(ui, |ui| {
                    for (idx, (fname, len)) in previews_meta.iter().enumerate() {
                        if ui
                            .selectable_value(
                                &mut self.selected_preview_idx,
                                idx,
                                format!("{} ({}줄)", fname, len),
                            )
                            .changed()
                        {
                            selection_changed = true;
                        }
                    }
                });

            if small_icon_button(ui, Icon::Copy, "전체 복사").clicked() {
                copy_clicked = true;
            }
            if small_icon_button(ui, Icon::OpenExternal, "폴더 열기").clicked() {
                self.open_output_in_explorer();
            }
        });

        if selection_changed {
            self.rebuild_preview_cache();
        }
        if copy_clicked {
            if let Some(exp) = &self.export_output {
                let all_text = exp.previews[self.selected_preview_idx].1.join("\n");
                ui.ctx().copy_text(all_text);
                self.status_text = "클립보드에 전체 내용을 복사했습니다.".to_string();
            }
        }

        ui.add_space(4.0);
        let total_lines = previews_meta[self.selected_preview_idx].1;
        egui::ScrollArea::vertical()
            .id_salt("preview_text_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add(
                    egui::TextEdit::multiline(&mut self.cached_preview_text.as_str())
                        .font(egui::TextStyle::Monospace)
                        .desired_width(f32::INFINITY),
                );
                if total_lines > 200 {
                    ui.label(
                        RichText::new(format!(
                            "... 외 {}줄 더 있음 (파일에서 전체 확인 가능)",
                            total_lines - 200
                        ))
                        .weak(),
                    );
                }
            });
    }

    fn draw_modals(&mut self, ctx: &egui::Context) {
        // 커스텀 모델 규칙 & 추가 무시 태그 모달
        if self.show_rules_modal {
            let mut open = true;
            egui::Window::new("커스텀 모델 규칙 / 추가 무시 태그")
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_width(500.0)
                .show(ctx, |ui| {
                    ui.label(
                        RichText::new("모든 규칙은 LoRaWCGUI.json 단일 파일 안에 함께 저장됩니다.")
                            .size(11.5)
                            .weak(),
                    );
                    ui.add_space(6.0);
                    ui.label(RichText::new("커스텀 모델 분류 규칙").strong());

                    let mut remove_idx: Option<usize> = None;
                    for (idx, rule) in self.config.custom_model_rules.iter().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(&rule.name).strong());
                            ui.label(RichText::new(rule.keywords.join(", ")).weak());
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    if small_icon_button(ui, Icon::Trash, "삭제").clicked() {
                                        remove_idx = Some(idx);
                                    }
                                },
                            );
                        });
                    }
                    if let Some(idx) = remove_idx {
                        self.config.custom_model_rules.remove(idx);
                        self.config.sync_model_keys();
                        self.save_config_silent();
                    }

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_rule_name)
                                .desired_width(130.0)
                                .hint_text("카테고리명 (예: Chroma)"),
                        );
                        ui.add(
                            egui::TextEdit::singleline(&mut self.new_rule_keywords)
                                .desired_width(220.0)
                                .hint_text("키워드 (쉼표 구분: chroma, cr)"),
                        );
                        if ui.button("추가").clicked() {
                            let name = self.new_rule_name.trim().to_string();
                            let kws: Vec<String> = self
                                .new_rule_keywords
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                            if !name.is_empty() && !kws.is_empty() {
                                self.config
                                    .custom_model_rules
                                    .push(CustomModelRule { name, keywords: kws });
                                self.config.sync_model_keys();
                                self.save_config_silent();
                                self.new_rule_name.clear();
                                self.new_rule_keywords.clear();
                            }
                        }
                    });

                    ui.separator();
                    ui.label(RichText::new("추가 무시 태그 (쉼표 구분)").strong());
                    ui.add(
                        egui::TextEdit::multiline(&mut self.extra_noise_text)
                            .desired_rows(3)
                            .desired_width(f32::INFINITY)
                            .hint_text("예: bad anatomy, watermark, lowres"),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("규칙 저장").clicked() {
                            self.config.extra_noise_tags = self
                                .extra_noise_text
                                .split(',')
                                .map(|s| s.trim().to_string())
                                .filter(|s| !s.is_empty())
                                .collect();
                            self.save_config_silent();
                            self.status_text =
                                "커스텀 규칙이 LoRaWCGUI.json 에 저장되었습니다.".to_string();
                            self.show_rules_modal = false;
                        }
                        if ui.button("닫기").clicked() {
                            self.show_rules_modal = false;
                        }
                    });
                });
            if !open {
                self.show_rules_modal = false;
            }
        }

        // 프리셋 저장 모달
        if self.show_save_profile_modal {
            let mut open = true;
            egui::Window::new("프리셋 저장")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_width(340.0)
                .show(ctx, |ui| {
                    ui.label("현재 폴더/필터/템플릿 설정을 저장할 이름을 입력하세요.");
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_profile_name)
                            .desired_width(f32::INFINITY)
                            .hint_text("예: Flux 캐릭터용"),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button("저장").clicked() {
                            let name = self.new_profile_name.trim().to_string();
                            if !name.is_empty() {
                                let profile = self.config.capture_profile(name.clone());
                                if let Some(existing) = self
                                    .config
                                    .profiles
                                    .iter_mut()
                                    .find(|p| p.name.eq_ignore_ascii_case(&name))
                                {
                                    *existing = profile;
                                } else {
                                    self.config.profiles.push(profile);
                                }
                                self.save_config_silent();
                                self.status_text = format!("프리셋 '{}' 저장됨.", name);
                                self.show_save_profile_modal = false;
                            }
                        }
                        if ui.button("취소").clicked() {
                            self.show_save_profile_modal = false;
                        }
                    });
                });
            if !open {
                self.show_save_profile_modal = false;
            }
        }
    }
}

impl eframe::App for LoraWildcardApp {
    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.save_config_silent();
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.theme_initialized || ctx.style().visuals.dark_mode != self.config.dark_mode {
            apply_theme(ctx, self.config.dark_mode);
            self.theme_initialized = true;
        }

        // 창 크기 변경 시 config 갱신 (on_exit 시 LoRaWCGUI.json에 저장)
        if let Some(rect) = ctx.input(|i| i.viewport().inner_rect) {
            let w = rect.width();
            let h = rect.height();
            if w.is_finite() && h.is_finite() && w >= 740.0 && h >= 540.0 {
                self.config.window_size = [w, h];
            }
        }

        self.poll_background_tasks();
        self.handle_shortcuts(ctx);
        self.handle_drag_and_drop(ctx);

        self.draw_menu_bar(ctx);
        self.draw_status_bar(ctx);

        egui::CentralPanel::default().show(ctx, |ui| {
            self.draw_header(ui);
            ui.add_space(6.0);
            if self.settings_expanded {
                self.draw_settings_card(ui, ctx);
                ui.add_space(8.0);
            }
            self.draw_action_bar(ui, ctx);
            ui.add_space(8.0);
            self.draw_workspace(ui, ctx);
        });

        self.draw_modals(ctx);
    }
}

fn format_trimmed_f32(v: f32) -> String {
    format!("{:.2}", v)
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}
