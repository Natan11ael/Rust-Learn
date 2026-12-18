#![windows_subsystem = "windows"]

use eframe::egui;
use and::MeuApp; // Importa o app do seu lib.rs

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([360.0, 800.0]),
        ..Default::default()
    };

    eframe::run_native(
        "Preview Android",
        options,
        Box::new(|_cc| Ok(Box::new(MeuApp::default()))),
    )
}
