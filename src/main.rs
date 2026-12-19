#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! PneumaCAD: projeto de redes de ar comprimido (versão em Rust).
use eframe::egui;
use std::path::PathBuf;

fn main() {
    pneumacad::splash::mark_launch();
    pneumacad::logs::setup();
    let args: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    // `pneumacad mcp`: servidor MCP por stdin/stdout, sem janela.
    if args.first().is_some_and(|a| a.as_os_str() == "mcp") {
        pneumacad::mcp::run_stdio();
        log::logger().flush();
        return;
    }
    // A janela abre pequena, sem bordas e centralizada com a tela de carregamento; depois o app
    // devolve as bordas e maximiza (ver `PneumaApp::splash_screen`).
    pneumacad::splash::forget_saved_window();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("PneumaCAD")
            .with_app_id(pneumacad::splash::APP_ID)
            .with_icon(pneumacad::logo::window_icon())
            .with_decorations(false)
            .with_resizable(false)
            .with_inner_size(pneumacad::splash::SIZE),
        centered: true,
        persist_window: false,
        ..Default::default()
    };
    let result = eframe::run_native(
        "PneumaCAD",
        options,
        Box::new(move |cc| Ok(Box::new(pneumacad::app::PneumaApp::new(cc, args)))),
    );
    if let Err(e) = result {
        log::error!(target: "pneumacad", "Não foi possível abrir a janela: {e}");
    }
    log::logger().flush();
}
