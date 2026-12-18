//! Logo do PneumaCAD: o "P" azul da imagem de referência do Felipe, com o canto superior chanfrado,
//! uma faixa diagonal que sobe da haste até o olho da letra e duas dobras azul-escuras.
//! Redesenhado por geometria a partir da imagem (coordenadas em pixels da referência, 457 × 361)
//! e rasterizado sem dependências, para o ícone da janela, a tela de carregamento e os .ico.

/// Azul da letra e azul-escuro das dobras (cores da referência).
pub const BLUE: [u8; 3] = [0x1f, 0x4e, 0xd8];
pub const FOLD: [u8; 3] = [0x1b, 0x28, 0x42];
/// Fundo escuro do ícone do app.
pub const TILE: [u8; 3] = [0x1b, 0x21, 0x29];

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

fn in_rounded(x: f32, y: f32, r: f32) -> bool {
    let cx = x.clamp(r, 100.0 - r);
    let cy = y.clamp(r, 100.0 - r);
    (x - cx).powi(2) + (y - cy).powi(2) <= r * r && (0.0..=100.0).contains(&x) && (0.0..=100.0).contains(&y)
}

/// Imagem RGBA (alfa separado) de `size` × `size`. Com `tile`, a letra vai sobre um quadrado escuro de
/// cantos arredondados (ícone do app); sem, fica sobre fundo transparente.
pub fn rgba(size: u32, tile: bool) -> Vec<u8> {
    let n = 4; // amostras por lado em cada pixel (antisserrilhado)
    let s = size as f32;
    // No ícone a letra fica um pouco menor, com margem dentro do quadrado.
    let (scale, shift) = if tile { (0.8, 10.0) } else { (1.0, 0.0) };
    let mut out = Vec::with_capacity((size * size * 4) as usize);
    for j in 0..size {
        for i in 0..size {
            let (mut r, mut g, mut b, mut a) = (0f32, 0f32, 0f32, 0f32);
            for sj in 0..n {
                for si in 0..n {
                    let x = (i as f32 + (si as f32 + 0.5) / n as f32) / s * 100.0;
                    let y = (j as f32 + (sj as f32 + 0.5) / n as f32) / s * 100.0;
                    let color = sample((x - shift) / scale, (y - shift) / scale)
                        .or_else(|| (tile && in_rounded(x, y, 22.0)).then_some(TILE));
                    if let Some(c) = color {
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

/// Ícone da janela (barra de tarefas e Alt+Tab).
pub fn window_icon() -> eframe::egui::IconData {
    eframe::egui::IconData { rgba: rgba(128, true), width: 128, height: 128 }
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
        let img = rgba(32, true);
        assert_eq!(img.len(), 32 * 32 * 4);
        assert_eq!(img[3], 0); // canto do quadrado arredondado fica transparente
    }
}
