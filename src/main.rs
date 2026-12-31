#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod classifier;
mod config;
mod metadata;
mod scanner;
mod tags;
mod ui;

use config::AppConfig;
use eframe::egui;
use ui::app::LoraWildcardApp;

const APP_ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

fn load_window_icon() -> Option<egui::IconData> {
    let img = image::load_from_memory(APP_ICON_PNG).ok()?.into_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result<()> {
    let cfg = AppConfig::load();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Comfy UI LoRA Wildcard Studio")
        .with_inner_size(cfg.window_size)
        .with_min_inner_size([800.0, 580.0])
        .with_drag_and_drop(true);

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Comfy UI LoRA Wildcard Studio",
        options,
        Box::new(|cc| Ok(Box::new(LoraWildcardApp::new(cc)))),
    )
}
