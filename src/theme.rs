//! Cores do visual azul-acinzentado que a versão em Python usava antes da repaginação
//! (ribbon.py, canvas.py, app.py e start_page.py da main).
use eframe::egui;
use egui::Color32;

pub const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

// Moldura
pub const CHROME: Color32 = hex(0x222933);
pub const RIBBON: Color32 = hex(0x2a313b);
pub const RIBBON_LINE: Color32 = hex(0x3a4350);
pub const HOVER: Color32 = hex(0x4b5568);
pub const PRESSED: Color32 = hex(0x56637a);
pub const ACTIVE: Color32 = hex(0x3a5274);
pub const ACTIVE_EDGE: Color32 = hex(0x7fb4ef);
pub const TEXT: Color32 = hex(0xe6e8eb);
pub const TEXT_MUTED: Color32 = hex(0xaab2bd);
pub const DISABLED: Color32 = hex(0x727b88);
pub const FIELD: Color32 = hex(0x1c222b);
pub const BUTTON: Color32 = hex(0x4a5466);
pub const SELECTED_ROW: Color32 = hex(0x4a6283);
pub const EDGE: Color32 = hex(0x56637a);
pub const ACCENT: Color32 = hex(0x69b2f2);
pub const ACCENT_INK: Color32 = hex(0x0e1824);
pub const GROUP_TITLE: Color32 = hex(0x8f99a6);
pub const RAIL: Color32 = hex(0x1d232b);
pub const RAIL_ACTIVE: Color32 = hex(0x3b4453);
pub const DRAWER: Color32 = hex(0x2a313b);
pub const STATUS_BAR: Color32 = hex(0x1d232b);
pub const START_CENTER: Color32 = hex(0x2a313b);
pub const CARD: Color32 = hex(0x373f4e);
/// Fundo dos botões com ícone da gaveta.
pub const TILE: Color32 = hex(0x313946);
pub const CARD_HOVER: Color32 = hex(0x4f5a6e);
pub const ERROR: Color32 = hex(0xff6b6b);

// Área de desenho
pub const BACKGROUND: Color32 = hex(0x212830);
pub const GRID_MINOR: Color32 = hex(0x2a323d);
pub const GRID_MAJOR: Color32 = hex(0x3a4451);
pub const AXIS_X: Color32 = hex(0x4a3434);
pub const AXIS_Y: Color32 = hex(0x2e4636);
pub const SELECTED: Color32 = hex(0x86bdf7);
pub const HALO_SELECTED: Color32 = hex(0x1f3d5e);
pub const HALO_HOVER: Color32 = hex(0x2e3743);
pub const GRIP_FILL: Color32 = hex(0x2c73c4);
pub const GRIP_EDGE: Color32 = hex(0xcfe3fa);
pub const SNAP_MARK: Color32 = hex(0x62c97c);
pub const TEE: Color32 = hex(0x4fd3e6);
pub const OPEN_END: Color32 = hex(0xf08a62);
pub const WALL_EDGE: Color32 = hex(0xdfe3e8);
pub const WALL_SOLID: Color32 = hex(0x7f8893);
pub const OVERLAY_TEXT: Color32 = hex(0x7d8794);
pub const PREVIEW: Color32 = hex(0xf2a65a);

/// Cor padrão de cada camada.
pub fn layer_color(layer: &str) -> Color32 {
    match layer {
        "building" => hex(0xa9adb3),
        "main" => hex(0x4fd3e6),
        "branch" => hex(0xeec463),
        "equipment" => hex(0xe2e4e7),
        "dimensions" => hex(0x7fb98c),
        _ => hex(0xa9b0b8),
    }
}

/// Aplica o tema ao egui inteiro.
pub fn apply(ctx: &egui::Context) {
    let mut v = egui::Visuals::dark();
    v.panel_fill = CHROME;
    v.window_fill = RIBBON;
    v.extreme_bg_color = FIELD;
    v.faint_bg_color = RIBBON;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = SELECTED_ROW;
    v.selection.stroke = egui::Stroke::new(1.0, ACCENT);
    v.override_text_color = Some(TEXT);
    v.window_stroke = egui::Stroke::new(1.0, RIBBON_LINE);
    v.widgets.noninteractive.bg_fill = RIBBON;
    v.widgets.noninteractive.bg_stroke = egui::Stroke::new(1.0, RIBBON_LINE);
    v.widgets.noninteractive.fg_stroke = egui::Stroke::new(1.0, TEXT_MUTED);
    v.widgets.inactive.bg_fill = BUTTON;
    v.widgets.inactive.weak_bg_fill = egui::Color32::TRANSPARENT;
    v.widgets.inactive.fg_stroke = egui::Stroke::new(1.0, TEXT);
    v.widgets.hovered.bg_fill = HOVER;
    v.widgets.hovered.weak_bg_fill = HOVER;
    v.widgets.hovered.bg_stroke = egui::Stroke::new(1.0, EDGE);
    v.widgets.active.bg_fill = PRESSED;
    v.widgets.active.weak_bg_fill = PRESSED;
    v.widgets.open.weak_bg_fill = PRESSED;
    ctx.set_visuals(v);
}
