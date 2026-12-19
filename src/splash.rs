//! Tela de carregamento no mesmo formato da do EletroSim (janela pequena de 640 × 360, sem bordas):
//! à esquerda, numa grade de prancheta, a rede de ar (compressor, reservatório, tronco e três
//! descidas) vai sendo desenhada e, no fim, pressuriza: o tronco clareia e os consumos acendem.
//! À direita, o logo, o nome, a etapa atual e uma barra fina de progresso.
use crate::{logo, render, theme};
use eframe::egui::{self, Align2, Color32, FontId, Rect, Shape, Stroke, StrokeKind, TextureHandle, pos2, vec2};

/// Tamanho da janela enquanto a tela de carregamento aparece.
pub const SIZE: [f32; 2] = [640.0, 360.0];
/// Tempo mínimo na tela (um clique pula).
pub const MIN_SECONDS: f32 = 1.4;

const C_BACK: Color32 = theme::hex(0x1b2129);
const C_BOARD: Color32 = theme::hex(0x18202a);
const C_ACCENT: Color32 = theme::hex(0x69b2f2);
const C_TEXT: Color32 = theme::hex(0xeceff3);
const C_MUTED: Color32 = theme::hex(0x96a0ad);
const C_TRACK: Color32 = theme::hex(0x303844);
const C_MAIN: Color32 = theme::hex(0x3aa9b9);
/// Tronco com ar, no fim da animação.
const C_MAIN_ON: Color32 = theme::hex(0x4fd3e6);
const C_BRANCH: Color32 = theme::hex(0xeec463);

/// Etapas mostradas conforme o progresso avança (a última pode virar "Abrindo <arquivo>").
pub const STEPS: [&str; 5] = ["Iniciando", "Preparando os símbolos ISO 1219", "Lendo preferências", "Preparando a área de desenho", "Abrindo o projeto"];

/// Identificador da janela; o eframe guarda as preferências em uma pasta com este nome.
pub const APP_ID: &str = "PneumaCAD.Rust";

/// As primeiras versões em Rust (antes da 0.4) guardavam o tamanho da janela, maximizada. O
/// eframe sempre lê esse valor ao abrir, mesmo sem salvar mais, e ele sobrevive a desinstalar:
/// a abertura vinha na janela grande em vez dos 640 × 360. Apaga só essa chave, antes de abrir.
pub fn forget_saved_window() {
    let Some(file) = eframe::storage_dir(APP_ID).map(|d| d.join("app.ron")) else { return };
    let Ok(text) = std::fs::read_to_string(&file) else { return };
    let Ok(mut kv) = ron::from_str::<std::collections::HashMap<String, String>>(&text) else { return };
    if kv.remove("window").is_none() {
        return;
    }
    match ron::ser::to_string_pretty(&kv, Default::default()) {
        Ok(out) if std::fs::write(&file, &out).is_ok() => {
            log::info!(target: "pneumacad", "Tamanho de janela salvo por uma versão antiga apagado de {}", file.display())
        }
        _ => log::warn!(target: "pneumacad", "Não foi possível apagar o tamanho de janela salvo em {}", file.display()),
    }
}

static LAUNCH: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();

/// Marca o instante em que o processo começou (chamado no `main`, antes de abrir a janela).
pub fn mark_launch() {
    let _ = LAUNCH.set(std::time::Instant::now());
}

/// Milissegundos desde `mark_launch`, para o registro de quanto a janela levou para aparecer.
pub fn since_launch_ms() -> Option<u128> {
    LAUNCH.get().map(|t| t.elapsed().as_millis())
}

pub fn step_name(progress: f32) -> &'static str {
    STEPS[((progress * STEPS.len() as f32) as usize).min(STEPS.len() - 1)]
}

/// Textura do logo (sem fundo), para desenhar sobre a tela escura.
pub fn logo_texture(ctx: &egui::Context) -> TextureHandle {
    let side = 192;
    let image = egui::ColorImage::from_rgba_unmultiplied([side, side], &logo::rgba(side as u32));
    ctx.load_texture("logo-pneumacad", image, egui::TextureOptions::LINEAR)
}

/// Desenha a tela inteira em `rect` (pensada para 640 × 360).
pub fn paint(p: &egui::Painter, rect: Rect, progress: f32, step: &str, logo: &TextureHandle) {
    let progress = progress.clamp(0.0, 1.0);
    p.rect_filled(rect, 0.0, C_BACK);
    let left = Rect::from_min_size(rect.min, vec2(rect.width() * 0.52, rect.height()));
    p.rect_filled(left, 0.0, C_BOARD);
    // grade da prancheta, no mesmo passo de 10 px da placa do EletroSim
    let step_px = 10.0;
    let mut i = 0;
    let mut x = left.min.x;
    while x <= left.max.x {
        let c = if i % 5 == 0 { theme::hex(0x26313e) } else { theme::hex(0x1e2731) };
        p.line_segment([pos2(x, left.min.y), pos2(x, left.max.y)], Stroke::new(1.0, c));
        x += step_px;
        i += 1;
    }
    i = 0;
    let mut y = left.min.y;
    while y <= left.max.y {
        let c = if i % 5 == 0 { theme::hex(0x26313e) } else { theme::hex(0x1e2731) };
        p.line_segment([pos2(left.min.x, y), pos2(left.max.x, y)], Stroke::new(1.0, c));
        y += step_px;
        i += 1;
    }
    // rede: compressor → reservatório → tronco em anel com 3 descidas. O traçado anda até 90 %;
    // no fim a rede "pressuriza": o tronco clareia e os pontos de consumo acendem em azul.
    let o = left.min;
    let at = |x: f32, y: f32| o + vec2(x, y);
    let draw = (progress / 0.9).min(1.0);
    let on = progress >= 0.93;
    let glow = ((progress - 0.93) / 0.07).clamp(0.0, 1.0);
    let main = if on { C_MAIN_ON } else { C_MAIN };
    let trunk = [at(48.0, 96.0), at(48.0, 64.0), at(300.0, 64.0), at(300.0, 290.0), at(48.0, 290.0), at(48.0, 190.0)];
    let total: f32 = trunk.windows(2).map(|w| (w[1] - w[0]).length()).sum();
    let mut remaining = total * draw;
    let mut drawn = vec![trunk[0]];
    for w in trunk.windows(2) {
        let l = (w[1] - w[0]).length();
        if remaining >= l {
            drawn.push(w[1]);
            remaining -= l;
        } else {
            drawn.push(w[0] + (w[1] - w[0]) * (remaining / l));
            break;
        }
    }
    p.add(Shape::line(drawn, Stroke::new(2.5, main)));
    p.line_segment([at(48.0, 96.0), at(48.0, 118.0)], Stroke::new(2.5, main));
    p.line_segment([at(48.0, 146.0), at(48.0, 167.0)], Stroke::new(2.5, main));
    let mut out = Vec::new();
    render::symbol_scaled(&mut out, "compressor", at(48.0, 132.0), C_TEXT, 0.0, false, 1.3, C_BOARD, 1.25);
    render::symbol_scaled(&mut out, "receiver", at(48.0, 178.0), C_TEXT, 90.0, false, 1.3, C_BOARD, 1.1);
    for (k, x) in [110.0, 175.0, 240.0].into_iter().enumerate() {
        // cada descida aparece quando o tronco passa por ela
        let appear = 0.22 + k as f32 * 0.07;
        if draw < appear {
            continue;
        }
        let alpha = ((draw - appear) / 0.08).clamp(0.0, 1.0);
        let ink = C_TEXT.gamma_multiply(alpha);
        p.line_segment([at(x, 64.0), at(x, 150.0)], Stroke::new(2.0, C_BRANCH.gamma_multiply(alpha)));
        p.circle_filled(at(x, 64.0), 3.0, C_BRANCH.gamma_multiply(alpha));
        render::symbol_scaled(&mut out, "valve", at(x, 116.0), ink, 90.0, false, 1.2, C_BOARD, 0.9);
        render::symbol_scaled(&mut out, "consumer", at(x, 158.0), ink, 0.0, false, 1.2, C_BOARD, 0.9);
        if on {
            out.push(Shape::circle_filled(at(x, 158.0), 9.0 + 4.0 * glow, C_ACCENT.gamma_multiply(0.22 * glow)));
            out.push(Shape::circle_filled(at(x, 158.0), 3.2, C_ACCENT));
        }
    }
    p.extend(out);
    // lado direito: logo, nome, etapa e barra
    let tx = left.max.x + 34.0;
    let side = 64.0;
    p.image(
        logo.id(),
        Rect::from_min_size(pos2(tx - 4.0, rect.min.y + 34.0), vec2(side, side)),
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        Color32::WHITE,
    );
    p.text(pos2(tx, rect.min.y + 112.0), Align2::LEFT_TOP, "PneumaCAD", FontId::proportional(30.0), C_TEXT);
    p.text(pos2(tx + 1.0, rect.min.y + 152.0), Align2::LEFT_TOP, "Projeto de redes de ar comprimido", FontId::proportional(13.5), C_MUTED);
    let bar_w = rect.max.x - tx - 34.0;
    let step = elide(p, step, bar_w, 12.0);
    p.text(pos2(tx + 1.0, rect.max.y - 66.0), Align2::LEFT_TOP, step, FontId::proportional(12.0), C_TEXT);
    let bar = Rect::from_min_size(pos2(tx, rect.max.y - 42.0), vec2(bar_w, 3.0));
    p.rect_filled(bar, 1.5, C_TRACK);
    if progress > 0.0 {
        p.rect_filled(Rect::from_min_size(bar.min, vec2(bar.width() * progress, bar.height())), 1.5, C_ACCENT);
    }
    let version = format!("versão {}", env!("CARGO_PKG_VERSION"));
    p.text(pos2(rect.max.x - 34.0, rect.max.y - 22.0), Align2::RIGHT_CENTER, version, FontId::proportional(10.5), C_MUTED);
    p.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(1.0, theme::hex(0x3c4654)), StrokeKind::Inside);
}

/// Corta o texto com reticências para caber em `width` (nomes de arquivo longos).
fn elide(p: &egui::Painter, text: &str, width: f32, size: f32) -> String {
    let fits = |t: &str| p.layout_no_wrap(t.to_owned(), FontId::proportional(size), C_TEXT).size().x <= width;
    if fits(text) {
        return text.to_owned();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while chars.len() > 1 {
        chars.pop();
        let t: String = chars.iter().collect::<String>() + "…";
        if fits(&t) {
            return t;
        }
    }
    "…".to_owned()
}
