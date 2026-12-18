//! Prévia da tela de carregamento do PneumaCAD, em loop (o programa mostra a mesma ao abrir).
//!
//!     cargo run --release --example tela_de_carregamento
//!
//! Com `PREVIA_PROGRESSO=0.6` a animação para nesse ponto (para capturas de tela).
use eframe::egui;
use pneumacad::splash;
use std::time::Instant;

fn main() -> eframe::Result {
    let fixed: Option<f32> = std::env::var("PREVIA_PROGRESSO").ok().and_then(|v| v.parse().ok());
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PneumaCAD · tela de carregamento")
            .with_icon(pneumacad::logo::window_icon())
            .with_decorations(false)
            .with_resizable(false)
            .with_inner_size(splash::SIZE),
        centered: true,
        ..Default::default()
    };
    let start = Instant::now();
    let mut logo = None;
    eframe::run_ui_native("PneumaCAD", options, move |ui, _| {
        let ctx = ui.ctx().clone();
        let logo = logo.get_or_insert_with(|| splash::logo_texture(&ctx));
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let t = start.elapsed().as_secs_f32();
            let progress = fixed.unwrap_or(((t / 3.0) % 1.0).min(1.0));
            splash::paint(ui.painter(), ui.max_rect(), progress, splash::step_name(progress), logo);
        });
        if fixed.is_none() {
            ctx.request_repaint();
        }
    })
}
