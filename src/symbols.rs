//! Símbolos gráficos segundo as convenções da ISO 1219-1 (porta fiel de symbols.py).
//!
//! Coordenadas em unidades de símbolo (diagonal do losango = 24), x à direita e y para baixo.
//! O fluxo entra pela esquerda e sai pela direita com rotação 0.
use crate::model::Element;

pub const R: f64 = 12.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Fill {
    Bg,
    Ink,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Style {
    pub dash: bool,
    pub chain: bool,
    pub arrow_last: bool,
    pub arrow_both: bool,
}

const SOLID: Style = Style { dash: false, chain: false, arrow_last: false, arrow_both: false };
const DASH: Style = Style { dash: true, chain: false, arrow_last: false, arrow_both: false };
const CHAIN: Style = Style { dash: false, chain: true, arrow_last: false, arrow_both: false };
const ARROW: Style = Style { dash: false, chain: false, arrow_last: true, arrow_both: false };
const ARROWS: Style = Style { dash: false, chain: false, arrow_last: false, arrow_both: true };

#[derive(Clone, Debug, PartialEq)]
pub enum Prim {
    Circle { cx: f64, cy: f64, r: f64, fill: Fill },
    Poly { pts: Vec<f64>, fill: Fill, style: Style },
    Line { pts: Vec<f64>, style: Style },
}

fn diamond() -> Vec<f64> {
    vec![0.0, -R, R, 0.0, 0.0, R, -R, 0.0]
}

fn poly(pts: &[f64], fill: Fill) -> Prim {
    Prim::Poly { pts: pts.to_vec(), fill, style: SOLID }
}

fn line(pts: &[f64], style: Style) -> Prim {
    Prim::Line { pts: pts.to_vec(), style }
}

fn circle(cx: f64, cy: f64, r: f64, fill: Fill) -> Prim {
    Prim::Circle { cx, cy, r, fill }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

/// Envelope oblongo do reservatório de ar.
fn capsule(half_length: f64, radius: f64, steps: usize) -> Vec<f64> {
    let mut pts = vec![];
    for (cx, start) in [(half_length, -90.0f64), (-half_length, 90.0)] {
        for i in 0..=steps {
            let a = (start + 180.0 * i as f64 / steps as f64).to_radians();
            pts.push(round3(cx + radius * a.cos()));
            pts.push(round3(radius * a.sin()));
        }
    }
    pts
}

fn spring(x: f64, y0: f64, y1: f64, width: f64, turns: usize) -> Vec<f64> {
    let mut pts = vec![x, y0];
    for i in 1..turns * 2 {
        pts.push(x + if i % 2 == 1 { width } else { -width });
        pts.push(y0 + (y1 - y0) * i as f64 / (turns * 2) as f64);
    }
    pts.extend([x, y1]);
    pts
}

fn drain(manual: bool) -> Vec<Prim> {
    let mut v = vec![line(&[-6.0, 6.0, 6.0, 6.0], SOLID), line(&[0.0, R, 0.0, R + 5.0], SOLID)];
    if manual {
        v.push(line(&[-4.0, R + 5.0, 4.0, R + 5.0], SOLID));
    } else {
        v.push(poly(&[-3.0, 7.5, 3.0, 7.5, 0.0, 11.0], Fill::Ink));
    }
    v
}

pub const SYMBOL_KINDS: [&str; 14] = [
    "compressor",
    "aftercooler",
    "receiver",
    "dryer",
    "filter",
    "separator",
    "drain",
    "oil_separator",
    "lubricator",
    "valve",
    "regulator",
    "gauge",
    "consumer",
    "frl",
];

pub fn has_symbol(kind: &str) -> bool {
    SYMBOL_KINDS.contains(&kind)
}

/// Primitivas do símbolo. Construídas uma vez e guardadas em cache.
pub fn symbol(kind: &str) -> &'static [Prim] {
    use std::collections::HashMap;
    use std::sync::OnceLock;
    static CACHE: OnceLock<HashMap<&'static str, Vec<Prim>>> = OnceLock::new();
    let map = CACHE.get_or_init(|| SYMBOL_KINDS.iter().map(|k| (*k, build(k))).collect());
    map.get(kind).map(Vec::as_slice).unwrap_or(&[])
}

fn build(kind: &str) -> Vec<Prim> {
    use Fill::*;
    match kind {
        "compressor" => vec![circle(0.0, 0.0, R, Bg), poly(&[R, 0.0, 4.0, -5.0, 4.0, 5.0], Bg)],
        "aftercooler" => vec![poly(&diamond(), Bg), line(&[0.0, -8.0, 0.0, 8.0], ARROWS)],
        "receiver" => vec![poly(&capsule(8.0, 9.0, 8), Bg)],
        "dryer" => vec![
            poly(&diamond(), Bg),
            line(&[0.0, -R, 0.0, R], SOLID),
            poly(&[-6.0, 3.0, -2.0, 3.0, -4.0, -1.0], Ink),
            poly(&[2.0, 3.0, 6.0, 3.0, 4.0, -1.0], Ink),
        ],
        "filter" => vec![poly(&diamond(), Bg), line(&[0.0, -R, 0.0, R], DASH)],
        "separator" => {
            let mut v = vec![poly(&diamond(), Bg)];
            v.extend(drain(true));
            v
        }
        "drain" => {
            let mut v = vec![poly(&diamond(), Bg)];
            v.extend(drain(false));
            v
        }
        "oil_separator" => vec![
            poly(&diamond(), Bg),
            line(&[-6.0, 6.0, 6.0, 6.0], SOLID),
            line(&[-8.0, 2.0, 8.0, 2.0], DASH),
            line(&[0.0, R, 0.0, R + 5.0], SOLID),
        ],
        "lubricator" => vec![
            poly(&diamond(), Bg),
            line(&[0.0, -R, 0.0, 4.0], SOLID),
            poly(&[-2.5, 4.0, 2.5, 4.0, 0.0, 8.0], Bg),
        ],
        "valve" => vec![
            poly(&[-R, -7.0, 0.0, 0.0, -R, 7.0], Bg),
            poly(&[R, -7.0, 0.0, 0.0, R, 7.0], Bg),
            line(&[0.0, 0.0, 0.0, -11.0], SOLID),
            line(&[-5.0, -11.0, 5.0, -11.0], SOLID),
        ],
        "regulator" => vec![
            poly(&[-9.0, -9.0, 9.0, -9.0, 9.0, 9.0, -9.0, 9.0], Bg),
            line(&[-9.0, 0.0, 9.0, 0.0], ARROW),
            line(&spring(0.0, -9.0, -22.0, 3.5, 3), SOLID),
            line(&[-7.0, -11.0, 7.0, -21.0], ARROW),
            line(&[9.0, 0.0, 13.0, 0.0, 13.0, 13.0, 0.0, 13.0, 0.0, 9.0], DASH),
        ],
        "gauge" => vec![circle(0.0, 0.0, 9.0, Bg), line(&[-6.0, 6.0, 6.0, -6.0], ARROW)],
        "consumer" => vec![circle(0.0, 0.0, 7.0, Bg), circle(0.0, 0.0, 2.5, Ink)],
        "frl" => vec![
            Prim::Poly { pts: vec![-31.0, -17.0, 31.0, -17.0, 31.0, 15.0, -31.0, 15.0], fill: Bg, style: CHAIN },
            line(&[-31.0, 0.0, -25.0, 0.0], SOLID),
            line(&[-11.0, 0.0, -6.0, 0.0], SOLID),
            line(&[6.0, 0.0, 11.0, 0.0], SOLID),
            line(&[25.0, 0.0, 31.0, 0.0], SOLID),
            poly(&[-18.0, -7.0, -11.0, 0.0, -18.0, 7.0, -25.0, 0.0], Bg),
            line(&[-18.0, -7.0, -18.0, 7.0], DASH),
            line(&[-18.0, 7.0, -18.0, 11.0], SOLID),
            line(&[-20.0, 11.0, -16.0, 11.0], SOLID),
            poly(&[-6.0, -6.0, 6.0, -6.0, 6.0, 6.0, -6.0, 6.0], Bg),
            line(&[-6.0, 0.0, 6.0, 0.0], ARROW),
            line(&spring(0.0, 6.0, 13.0, 2.0, 3), SOLID),
            line(&[0.0, -6.0, 0.0, -8.0], SOLID),
            circle(0.0, -11.5, 3.5, Bg),
            line(&[-2.0, -9.5, 2.0, -13.5], SOLID),
            poly(&[18.0, -7.0, 25.0, 0.0, 18.0, 7.0, 11.0, 0.0], Bg),
            line(&[18.0, -7.0, 18.0, 3.0], SOLID),
        ],
        _ => vec![],
    }
}

/// Letra do componente na designação ISO 1219-2.
pub fn designation_letter(kind: &str) -> Option<char> {
    match kind {
        "compressor" => Some('P'),
        "valve" | "regulator" => Some('V'),
        "aftercooler" | "receiver" | "dryer" | "filter" | "separator" | "drain" | "oil_separator" | "lubricator"
        | "gauge" | "frl" => Some('Z'),
        _ => None,
    }
}

/// Próxima designação livre: "0P1", "0Z2"... e "PC01" para pontos de consumo.
pub fn next_designation(elements: &[Element], kind: &str, circuit: u32) -> Option<String> {
    let (prefix, width) = if kind == "consumer" {
        ("PC".to_string(), 2)
    } else {
        (format!("{circuit}{}", designation_letter(kind)?), 1)
    };
    let used: std::collections::HashSet<u64> = elements
        .iter()
        .filter_map(|e| {
            let label = e.label();
            let rest = label.strip_prefix(prefix.as_str())?;
            (!rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())).then(|| rest.parse().ok()).flatten()
        })
        .collect();
    let mut n = 1;
    while used.contains(&n) {
        n += 1;
    }
    Some(format!("{prefix}{n:0width$}"))
}

fn rotate(a: f64, b: f64, sin: f64, cos: f64) -> (f64, f64) {
    (a * cos - b * sin, a * sin + b * cos)
}

/// Raio envolvente do símbolo, usado para halos de seleção e rótulos.
pub fn symbol_radius(kind: &str) -> f64 {
    let mut extent = R;
    for p in symbol(kind) {
        match p {
            Prim::Circle { cx, cy, r, .. } => extent = extent.max(cx.hypot(*cy) + r),
            Prim::Poly { pts, .. } | Prim::Line { pts, .. } => {
                for c in pts.chunks(2) {
                    extent = extent.max(c[0].hypot(c[1]));
                }
            }
        }
    }
    extent
}

/// Retângulo envolvente (x0, y0, x1, y1) do símbolo já girado.
pub fn symbol_bounds(kind: &str, rotation: f64) -> [f64; 4] {
    let a = rotation.to_radians();
    let (sin, cos) = (a.sin(), a.cos());
    let (mut xs, mut ys) = (vec![0.0], vec![0.0]);
    for p in symbol(kind) {
        match p {
            Prim::Circle { cx, cy, r, .. } => {
                let (x, y) = rotate(*cx, *cy, sin, cos);
                xs.extend([x - r, x + r]);
                ys.extend([y - r, y + r]);
            }
            Prim::Poly { pts, .. } | Prim::Line { pts, .. } => {
                for c in pts.chunks(2) {
                    let (x, y) = rotate(c[0], c[1], sin, cos);
                    xs.push(x);
                    ys.push(y);
                }
            }
        }
    }
    let min = |v: &[f64]| v.iter().cloned().fold(f64::INFINITY, f64::min);
    let max = |v: &[f64]| v.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
    [min(&xs), min(&ys), max(&xs), max(&ys)]
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Side {
    Right,
    Below,
}

/// Posição do rótulo em unidades de símbolo, fora do símbolo e da tubulação.
pub fn label_position(kind: &str, rotation: f64) -> (f64, f64, Side) {
    let gap = 9.0;
    let [_, _, x1, y1] = symbol_bounds(kind, rotation);
    if (rotation.round() as i64).rem_euclid(180) == 90 {
        (x1 + gap - 3.0, 0.0, Side::Right)
    } else {
        (0.0, y1 + gap, Side::Below)
    }
}

/// Triângulo da seta na extremidade (x1, y1) da reta vinda de (x0, y0).
pub fn arrowhead(x0: f64, y0: f64, x1: f64, y1: f64, length: f64, half_width: f64) -> [f64; 6] {
    let d = (x1 - x0).hypot(y1 - y0);
    let d = if d == 0.0 { 1.0 } else { d };
    let (ux, uy) = ((x1 - x0) / d, (y1 - y0) / d);
    let (bx, by) = (x1 - ux * length, y1 - uy * length);
    [x1, y1, bx - uy * half_width, by + ux * half_width, bx + uy * half_width, by - ux * half_width]
}
