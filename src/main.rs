#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod covers;
mod fonts;
mod formats;
mod icons;
mod model;
mod theme;
mod ui;
mod util;
mod widgets;
mod worker;

use std::path::PathBuf;

use eframe::egui;

fn main() -> eframe::Result<()> {
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Reders")
            .with_app_id("reders")
            .with_inner_size([1320.0, 860.0])
            .with_min_inner_size([760.0, 520.0])
            .with_icon(eframe::icon_data::from_png_bytes(include_bytes!("../assets/logo-256.png")).unwrap_or_default()),
        // VSync keeps animation locked to the display (144 Hz on a 144 Hz panel).
        // REDERS_NO_VSYNC=1 disables it; App::update then caps frames at ~144 fps.
        vsync: std::env::var_os("REDERS_NO_VSYNC").is_none(),
        ..Default::default()
    };
    eframe::run_native(
        "Reders",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, args)))),
    )
}
