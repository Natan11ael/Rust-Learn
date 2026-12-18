#![windows_subsystem = "windows"]
use eframe::egui;

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions::default();
    eframe::run_native(
        "Minha Janela",
        options,
        Box::new(|_cc| Ok(Box::new(MeuApp))),
    )
}

struct MeuApp;

impl eframe::App for MeuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("hello world");
        });
    }
}
