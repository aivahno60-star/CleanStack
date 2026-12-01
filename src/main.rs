#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod cleaner;
mod format;
mod icon;
mod rules;
mod scanner;

use app::CleanStackApp;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("CleanStack — Fast & Safe Dev Artifact Cleaner")
            .with_icon(icon::create_app_icon())
            .with_inner_size([1160.0, 740.0])
            .with_min_inner_size([900.0, 540.0]),
        ..Default::default()
    };

    eframe::run_native(
        "CleanStack",
        options,
        Box::new(|_cc| Ok(Box::new(CleanStackApp::default()))),
    )
}
