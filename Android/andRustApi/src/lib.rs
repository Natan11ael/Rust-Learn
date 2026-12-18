use eframe::egui;

// Estrutura da sua interface (compartilhada entre Windows e Android)
#[derive(Default)]
pub struct MeuApp;

impl eframe::App for MeuApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(60.0); // Espaço no topo para não bater na barra de status do celular
                ui.heading("hello world");
                ui.label("Rodando no Android com Rust!");
            });
        });
    }
}

// Ponto de entrada exclusivo quando compilado para Android
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
fn android_main(app: winit::platform::android::activity::AndroidApp) {
    let options = eframe::NativeOptions {
        android_app: Some(app),
        ..Default::default()
    };

    eframe::run_native(
        "Hello Android",
        options,
        Box::new(|_cc| Ok(Box::new(MeuApp::default()))),
    )
    .unwrap();
}