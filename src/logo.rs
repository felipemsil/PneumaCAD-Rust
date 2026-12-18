//! Logo do PneumaCAD: o "P" da imagem de referência do Felipe, branco num quadrado azul de cantos arredondados, com "CAD" embaixo. A letra tem o canto superior chanfrado,
//! uma faixa diagonal que sobe da haste até o olho e duas dobras, azul-claras sobre o branco.
//! Redesenhado por geometria a partir da imagem (coordenadas em pixels da referência, 457 × 361)
//! e rasterizado sem dependências, para o ícone da janela, a tela de carregamento e os .ico.

/// Azul da letra e azul-escuro das dobras (cores da referência).
pub const BLUE: [u8; 3] = [0x1f, 0x4e, 0xd8];
pub const FOLD: [u8; 3] = [0x1b, 0x28, 0x42];

// Dobras: logo abaixo do chanfro e no canto de baixo do olho, onde a faixa entra.
const FOLD_A: [(f32, f32); 3] = [(111.0, 128.0), (166.0, 128.0), (166.0, 142.0)];
const FOLD_B: [(f32, f32); 3] = [(166.0, 200.0), (186.0, 200.0), (168.0, 252.0)];

/// Contorno externo: haste, barra de cima com chanfro e barriga arredondada.
fn outer(x: f32, y: f32) -> bool {
    let stem = (111.0..=166.0).contains(&x) && (128.0..=323.0).contains(&y);
    let body = (111.0..=240.0).contains(&x) && (72.0..=256.0).contains(&y) && y >= 128.0 - (x - 111.0) * (56.0 / 55.0);
    let bowl = x >= 240.0 && (x - 240.0).powi(2) + (y - 164.0).powi(2) <= 92.0 * 92.0;
    stem || body || bowl
}

/// Olho da letra.
fn counter(x: f32, y: f32) -> bool {
    ((166.0..=240.0).contains(&x) && (128.0..=200.0).contains(&y)) || (x >= 240.0 && (x - 240.0).powi(2) + (y - 164.0).powi(2) <= 36.0 * 36.0)
}

/// Faixa diagonal (45°) que sai do lado esquerdo da haste e entra no olho.
fn cut(x: f32, y: f32) -> bool {
    if x > 166.0 {
        return false;
    }
    let top = 222.0 - (x - 111.0);
    (top..=top + 37.0).contains(&y)
}

fn in_triangle(p: (f32, f32), t: &[(f32, f32); 3]) -> bool {
    let s = |a: (f32, f32), b: (f32, f32), c: (f32, f32)| (a.0 - c.0) * (b.1 - c.1) - (b.0 - c.0) * (a.1 - c.1);
    let (d1, d2, d3) = (s(p, t[0], t[1]), s(p, t[1], t[2]), s(p, t[2], t[0]));
    !((d1 < 0.0 || d2 < 0.0 || d3 < 0.0) && (d1 > 0.0 || d2 > 0.0 || d3 > 0.0))
}

/// Cor do logo no ponto (x, y) da caixa de 100 × 100, ou nada fora da letra.
pub fn sample(x: f32, y: f32) -> Option<[u8; 3]> {
    // a caixa de 100 cobre 270 px da referência, centrada na letra
    let (x, y) = (221.0 + (x - 50.0) * 2.7, 197.5 + (y - 50.0) * 2.7);
    if !outer(x, y) || counter(x, y) || cut(x, y) {
        return None;
    }
    if in_triangle((x, y), &FOLD_A) || in_triangle((x, y), &FOLD_B) {
        Some(FOLD)
    } else {
        Some(BLUE)
    }
}

/// Branco da letra no logo e azul-claro das dobras sobre o azul.
pub const WHITE: [u8; 3] = [0xff, 0xff, 0xff];
pub const LIGHT_FOLD: [u8; 3] = [0xa9, 0xbd, 0xf2];

/// Letra na caixa de 100, com `k` de escala em torno de (cx, cy): branca, com dobras azul-claras.
fn white_letter(x: f32, y: f32, k: f32, cx: f32, cy: f32) -> Option<[u8; 3]> {
    sample((x - cx) / k + 50.0, (y - cy) / k + 50.0).map(|c| if c == FOLD { LIGHT_FOLD } else { WHITE })
}

/// Quadrado azul de cantos arredondados que ocupa a caixa de 100 × 100.
fn rounded_square(x: f32, y: f32) -> bool {
    let r = 22.0;
    let (cx, cy) = (x.clamp(r, 100.0 - r), y.clamp(r, 100.0 - r));
    (0.0..=100.0).contains(&x) && (0.0..=100.0).contains(&y) && (x - cx).powi(2) + (y - cy).powi(2) <= r * r
}

/// Letras "CAD" em traço reto, com os cantos chanfrados como o do P; `x0` é a esquerda do C.
fn cad(x: f32, y: f32) -> bool {
    let (y0, h, w, t, gap, c) = (68.5, 14.0, 12.0, 3.4, 4.0, 3.6);
    let y1 = y0 + h;
    if !(y0..=y1).contains(&y) {
        return false;
    }
    let x0 = 50.0 - (3.0 * w + 2.0 * gap) / 2.0;
    let i = ((x - x0) / (w + gap)).floor();
    if !(0.0..3.0).contains(&i) {
        return false;
    }
    let l = x0 + i * (w + gap);
    let r = l + w;
    if x > r {
        return false;
    }
    let inner_x = x > l + t && x < r - t;
    match i as u8 {
        // C: barras de cima, da esquerda e de baixo; canto de cima à esquerda chanfrado
        0 => !(x > l + t && y > y0 + t && y < y1 - t) && (x - l) + (y - y0) >= c,
        // A: as duas pernas, a barra de cima e a do meio; canto de cima à esquerda chanfrado
        1 => {
            let mid = y0 + h * 0.55;
            let open_top = inner_x && y > y0 + t && y < mid - t / 2.0;
            let open_bottom = inner_x && y > mid + t / 2.0;
            !open_top && !open_bottom && (x - l) + (y - y0) >= c
        }
        // D: contorno com os dois cantos da direita chanfrados
        _ => {
            let open = inner_x && y > y0 + t && y < y1 - t;
            !open && (r - x) + (y - y0) >= c && (r - x) + (y1 - y) >= c
        }
    }
}

/// Logo do app: quadrado azul de cantos arredondados com o P branco e "CAD" embaixo (caixa de 100 × 100).
pub fn badge(x: f32, y: f32) -> Option<[u8; 3]> {
    if !rounded_square(x, y) {
        return None;
    }
    if cad(x, y) {
        return Some(WHITE);
    }
    Some(white_letter(x, y, 0.5, 50.0, 38.0).unwrap_or(BLUE))
}

/// Logo nos ícones pequenos (até 24 px), onde "CAD" não daria para ler: só o P, maior.
pub fn badge_small(x: f32, y: f32) -> Option<[u8; 3]> {
    if !rounded_square(x, y) {
        return None;
    }
    Some(white_letter(x, y, 0.62, 50.0, 50.0).unwrap_or(BLUE))
}

/// Ícone dos arquivos .pnm: folha deitada no azul do logo, canto de cima dobrado em azul-escuro,
/// o P branco à esquerda e, à direita, um manômetro e trechos de tubo em traço reto.
pub fn document(x: f32, y: f32) -> Option<[u8; 3]> {
    let (x0, y0, x1, y1, fold) = (1.5, 17.0, 98.5, 83.0, 22.0);
    if !(x0..=x1).contains(&x) || !(y0..=y1).contains(&y) {
        return None;
    }
    // canto dobrado: corta o canto superior direito e desenha a aba em azul-escuro
    let d = (x - (x1 - fold)) + (y0 - y); // > 0 acima da diagonal do canto
    if x > x1 - fold && y < y0 + fold {
        if d > 0.0 {
            return None;
        }
        if x >= x1 - fold && y <= y0 + fold {
            return Some(FOLD);
        }
    }
    if let Some(c) = white_letter(x, y, 0.52, 27.0, 52.0) {
        return Some(c);
    }
    // manômetro: anel, ponteiro em diagonal com ponta triangular e haste até o tubo
    let (mx, my, r, w) = (69.0, 49.0, 10.5, 3.0);
    let dist = ((x - mx).powi(2) + (y - my).powi(2)).sqrt();
    if (r - w..=r).contains(&dist) {
        return Some(WHITE);
    }
    let (u, v) = ((x - mx + y - my) / 2f32.sqrt(), (x - mx - (y - my)) / 2f32.sqrt());
    // u ao longo de (1,1)/√2 é a perpendicular; v ao longo de (1,-1)/√2 é o ponteiro
    if u.abs() <= 1.1 && (-6.0..=3.0).contains(&v) {
        return Some(WHITE);
    }
    if (3.0..=7.0).contains(&v) && u.abs() <= (7.0 - v) * 0.8 {
        return Some(WHITE);
    }
    if (mx - 1.5..=mx + 1.5).contains(&x) && (my + r - 0.5..=64.0).contains(&y) {
        return Some(WHITE);
    }
    // tubo (traço grosso) e linha fina embaixo, pontas retas
    if (55.0..=92.0).contains(&x) && (62.5..=66.5).contains(&y) {
        return Some(WHITE);
    }
    if (55.0..=82.0).contains(&x) && (71.0..=73.0).contains(&y) {
        return Some(WHITE);
    }
    Some(BLUE)
}

/// Rasteriza `f` (caixa de 100 × 100) em RGBA de `size` × `size`, com antisserrilhado 4 × 4.
pub fn render(size: u32, f: impl Fn(f32, f32) -> Option<[u8; 3]>) -> Vec<u8> {
    let n = 4;
    let s = size as f32;
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for j in 0..size {
        for i in 0..size {
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for sj in 0..n {
                for si in 0..n {
                    let x = (i as f32 + (si as f32 + 0.5) / n as f32) / s * 100.0;
                    let y = (j as f32 + (sj as f32 + 0.5) / n as f32) / s * 100.0;
                    if let Some(c) = f(x, y) {
                        r += c[0] as f32;
                        g += c[1] as f32;
                        b += c[2] as f32;
                        a += 1.0;
                    }
                }
            }
            if a > 0.0 {
                out.extend([(r / a) as u8, (g / a) as u8, (b / a) as u8, (a / (n * n) as f32 * 255.0).round() as u8]);
            } else {
                out.extend([0, 0, 0, 0]);
            }
        }
    }
    out
}

/// Logo do app em RGBA (sem "CAD" abaixo de 32 px).
pub fn rgba(size: u32) -> Vec<u8> {
    if size < 32 { render(size, badge_small) } else { render(size, badge) }
}

/// Ícone dos arquivos .pnm em RGBA.
pub fn document_rgba(size: u32) -> Vec<u8> {
    render(size, document)
}

/// Ícone da janela (barra de tarefas e Alt+Tab).
pub fn window_icon() -> eframe::egui::IconData {
    eframe::egui::IconData { rgba: rgba(128), width: 128, height: 128 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn letra_tem_corte_e_dobras() {
        let at = |x: f32, y: f32| sample(50.0 + (x - 221.0) / 2.7, 50.0 + (y - 197.5) / 2.7);
        assert_eq!(at(140.0, 300.0), Some(BLUE)); // haste
        assert_eq!(at(130.0, 222.0), None); // faixa diagonal
        assert_eq!(at(220.0, 160.0), None); // olho do P
        assert_eq!(at(160.0, 131.0), Some(FOLD)); // dobra de cima
        assert_eq!(at(170.0, 210.0), Some(FOLD)); // dobra de baixo
        assert_eq!(at(115.0, 80.0), None); // chanfro
        assert_eq!(at(320.0, 164.0), Some(BLUE)); // barriga
        let img = rgba(32);
        assert_eq!(img.len(), 32 * 32 * 4);
        assert_eq!(img[3], 0); // canto arredondado fica transparente
        assert_eq!(badge(50.0, 1.0), Some(BLUE)); // borda do quadrado
        assert_eq!(badge(2.0, 2.0), None);
        assert_eq!(badge(29.5, 75.0), Some(WHITE)); // haste do C
        assert_eq!(badge(32.0, 75.0), Some(BLUE)); // abertura do C
        assert_eq!(document(97.0, 18.0), None); // canto dobrado
        assert_eq!(document(80.0, 30.0), Some(FOLD)); // aba
        assert_eq!(document(5.0, 80.0), Some(BLUE)); // folha
        assert_eq!(document(69.0 + 9.0, 49.0), Some(WHITE)); // anel do manômetro
    }
}
