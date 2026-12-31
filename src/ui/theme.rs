use eframe::egui;
use std::fs;

/// eframe의 default_fonts를 비활성화하여 실행 파일 크기를 수 MB 줄이고,
/// Windows 시스템 폰트를 직접 로드합니다.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    let prop_candidates = [
        r"C:\Windows\Fonts\malgun.ttf",
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\gulim.ttc",
        r"C:\Windows\Fonts\arial.ttf",
    ];
    let mono_candidates = [
        r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\cour.ttf",
    ];
    let sym_candidates = [r"C:\Windows\Fonts\seguisym.ttf"];

    let mut loaded_korean = false;
    for path in prop_candidates {
        if let Ok(data) = fs::read(path) {
            fonts
                .font_data
                .insert("ui_primary".to_owned(), egui::FontData::from_owned(data));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "ui_primary".to_owned());
            loaded_korean = true;
            break;
        }
    }

    let mut loaded_mono = false;
    for path in mono_candidates {
        if let Ok(data) = fs::read(path) {
            fonts
                .font_data
                .insert("ui_mono".to_owned(), egui::FontData::from_owned(data));
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .insert(0, "ui_mono".to_owned());
            loaded_mono = true;
            break;
        }
    }

    if loaded_korean {
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("ui_primary".to_owned());
    } else if loaded_mono {
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .push("ui_mono".to_owned());
    }

    for path in sym_candidates {
        if let Ok(data) = fs::read(path) {
            fonts
                .font_data
                .insert("ui_symbols".to_owned(), egui::FontData::from_owned(data));
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("ui_symbols".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("ui_symbols".to_owned());
            break;
        }
    }

    ctx.set_fonts(fonts);
}

pub fn build_visuals(dark: bool) -> egui::Visuals {
    let mut visuals = if dark {
        egui::Visuals::dark()
    } else {
        egui::Visuals::light()
    };

    if dark {
        visuals.panel_fill = egui::Color32::from_rgb(18, 20, 26);
        visuals.window_fill = egui::Color32::from_rgb(24, 27, 35);
        visuals.extreme_bg_color = egui::Color32::from_rgb(14, 16, 22);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(28, 32, 42);
        visuals.widgets.noninteractive.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(52, 58, 76));
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(36, 41, 54);
        visuals.widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(74, 82, 106));
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(50, 58, 76);
        visuals.widgets.hovered.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(108, 114, 255));
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(62, 70, 92);
        visuals.widgets.active.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(138, 144, 255));
        visuals.selection.bg_fill = egui::Color32::from_rgb(99, 102, 241);
    } else {
        visuals.panel_fill = egui::Color32::from_rgb(243, 245, 249);
        visuals.window_fill = egui::Color32::from_rgb(255, 255, 255);
        visuals.extreme_bg_color = egui::Color32::from_rgb(255, 255, 255);
        visuals.widgets.noninteractive.bg_fill = egui::Color32::from_rgb(247, 249, 252);
        visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(232, 236, 244);
        visuals.widgets.inactive.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(186, 194, 210));
        visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(218, 224, 237);
        visuals.widgets.hovered.bg_stroke =
            egui::Stroke::new(1.0_f32, egui::Color32::from_rgb(79, 70, 229));
        visuals.widgets.active.bg_fill = egui::Color32::from_rgb(202, 210, 226);
        visuals.selection.bg_fill = egui::Color32::from_rgb(79, 70, 229);
    }

    visuals.widgets.inactive.rounding = egui::Rounding::same(6.0);
    visuals.widgets.hovered.rounding = egui::Rounding::same(6.0);
    visuals.widgets.active.rounding = egui::Rounding::same(6.0);
    visuals
}

pub fn install_themes(ctx: &egui::Context) {
    ctx.set_visuals_of(egui::Theme::Dark, build_visuals(true));
    ctx.set_visuals_of(egui::Theme::Light, build_visuals(false));
}

pub fn apply_theme(ctx: &egui::Context, dark: bool) {
    let pref = if dark {
        egui::ThemePreference::Dark
    } else {
        egui::ThemePreference::Light
    };
    ctx.set_theme(pref);
    ctx.set_visuals(build_visuals(dark));
}

pub fn card_frame(dark: bool) -> egui::Frame {
    let (fill, stroke) = if dark {
        (
            egui::Color32::from_rgb(25, 29, 38),
            egui::Color32::from_rgb(44, 50, 66),
        )
    } else {
        (
            egui::Color32::from_rgb(255, 255, 255),
            egui::Color32::from_rgb(220, 225, 235),
        )
    };

    egui::Frame::none()
        .fill(fill)
        .rounding(egui::Rounding::same(10.0))
        .stroke(egui::Stroke::new(1.0_f32, stroke))
        .inner_margin(egui::Margin::same(12.0))
}

pub fn accent_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(108, 114, 255)
    } else {
        egui::Color32::from_rgb(79, 70, 229)
    }
}

pub fn danger_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(220, 76, 76)
    } else {
        egui::Color32::from_rgb(200, 56, 56)
    }
}

pub fn success_color(dark: bool) -> egui::Color32 {
    if dark {
        egui::Color32::from_rgb(34, 165, 114)
    } else {
        egui::Color32::from_rgb(22, 138, 92)
    }
}

pub fn badge_color(dark: bool, category: &str) -> egui::Color32 {
    let lower = category.to_lowercase();
    let (dr, dg, db, lr, lg, lb) = if lower.contains("flux") {
        (56, 98, 168, 212, 228, 255)
    } else if lower.contains("illustrious") || lower.contains("pony") {
        (118, 72, 166, 235, 220, 252)
    } else if lower.contains("sdxl") || lower.contains("sd15") || lower.contains("sd3") {
        (42, 122, 112, 210, 240, 236)
    } else if lower.contains("ltx") || lower.contains("minimax") || lower.contains("qwen") {
        (156, 96, 46, 252, 232, 208)
    } else if lower == "unknown" {
        (92, 62, 68, 248, 222, 225)
    } else {
        (68, 78, 98, 225, 230, 240)
    };
    if dark {
        egui::Color32::from_rgb(dr, dg, db)
    } else {
        egui::Color32::from_rgb(lr, lg, lb)
    }
}
