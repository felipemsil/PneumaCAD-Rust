//! Desenho da planta com o pintor do egui. Porta das regras de canvas.py (visual grafite/âmbar do PR #8):
//! grade de pontos, paredes de linha dupla, tubulações com rótulo e DN, curvas lentas e joelhos nos cantos,
//! símbolos ISO 1219-1 em tamanho de tela, cotas, textos, formas com tipo de linha e hachura, derivações
//! e pontas abertas, realce de seleção, alças e escala gráfica.
use crate::geom;
use crate::model::{Element, Point, Project};
use crate::symbols::{self, Fill, Prim, Side};
use crate::theme::{self, hex};
use eframe::egui::{self, Align2, Color32, FontId, Painter, Pos2, Rect, Shape, Stroke, Vec2, epaint::TextShape, pos2, vec2};
use std::collections::{HashMap, HashSet};

pub const LABEL_SIZE: f32 = 11.0;
pub const SMALL_LABEL_SIZE: f32 = 10.0;
pub const TEXT_SIZE: f32 = 11.5;
pub const SYMBOL_WIDTH: f32 = 1.25;
pub const MIN_SCALE: f64 = 0.00001;
/// 100.000 px/m: 1 mm ocupa 100 pontos na tela (antes parava em 250 px/m, 1 cm = 2,5 pontos).
pub const MAX_SCALE: f64 = 100_000.0;

/// Ordem de desenho das camadas (de baixo para cima).
pub const LAYER_ORDER: [&str; 6] = ["building", "main", "branch", "equipment", "dimensions", "annotations"];

pub fn line_width(kind: &str) -> f32 {
    match kind {
        "pipe" => 2.2,
        "branch" => 1.5,
        "room" => 1.2,
        "dimension" | "line" => 0.9,
        _ => 1.2,
    }
}

/// Largura na tela: a espessura escolhida (mm) ou a padrão do tipo (linestyle.weight_px).
pub fn width_of(e: &Element) -> f32 {
    match e.num("lineweight") {
        Some(mm) if mm > 0.0 => (0.8 + mm * 2.4) as f32,
        _ => line_width(&e.kind),
    }
}

/// Padrão de tracejado na tela (traço, intervalo, ...), como linestyle.SCREEN_DASH.
pub fn dash_of(e: &Element) -> Option<&'static [f32]> {
    match e.str_prop("linetype") {
        "dashed" => Some(&[10.0, 6.0]),
        "hidden" => Some(&[5.0, 4.0]),
        "dashdot" => Some(&[12.0, 4.0, 2.0, 4.0]),
        "dotted" => Some(&[2.0, 5.0]),
        _ => None,
    }
}

/// Vista: metros → pontos de tela (Y para baixo, como na versão em Python).
#[derive(Clone, Copy, Debug)]
pub struct View {
    pub scale: f64,
    pub offset: [f64; 2],
}

impl Default for View {
    fn default() -> Self {
        View { scale: 12.0, offset: [70.0, 60.0] }
    }
}

impl View {
    pub fn to_screen(&self, rect: Rect, p: Point) -> Pos2 {
        pos2(
            rect.min.x + (p[0] * self.scale + self.offset[0]) as f32,
            rect.min.y + (p[1] * self.scale + self.offset[1]) as f32,
        )
    }

    pub fn to_world(&self, rect: Rect, s: Pos2) -> Point {
        [
            ((s.x - rect.min.x) as f64 - self.offset[0]) / self.scale,
            ((s.y - rect.min.y) as f64 - self.offset[1]) / self.scale,
        ]
    }

    pub fn zoom_at(&mut self, rect: Rect, factor: f64, center: Pos2) {
        let w = self.to_world(rect, center);
        self.scale = (self.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
        self.offset = [
            (center.x - rect.min.x) as f64 - w[0] * self.scale,
            (center.y - rect.min.y) as f64 - w[1] * self.scale,
        ];
    }

    /// Enquadra os elementos visíveis com 3 m de folga (fit_view).
    pub fn fit<'a>(&mut self, size: Vec2, points: impl Iterator<Item = &'a Point>) {
        let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
        for p in points {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
        if !b[0].is_finite() {
            b = [0.0, 0.0, 60.0, 36.0];
        }
        let (x0, y0, x1, y1) = (b[0] - 3.0, b[1] - 3.0, b[2] + 3.0, b[3] + 3.0);
        let (w, h) = (size.x.max(100.0) as f64, size.y.max(100.0) as f64);
        self.scale = (w / (x1 - x0).max(1.0)).min(h / (y1 - y0).max(1.0)).clamp(MIN_SCALE, MAX_SCALE);
        self.offset = [w / 2.0 - (x0 + x1) / 2.0 * self.scale, h / 2.0 - (y0 + y1) / 2.0 * self.scale];
    }
}

/// Dados da rede recalculados só quando o projeto muda.
#[derive(Default, Clone)]
pub struct NetCache {
    pub corners: Vec<geom::Corner>,
    pub tees: Vec<Point>,
    pub open_ends: Vec<Point>,
}

impl NetCache {
    pub fn build(project: &Project, visible: &HashSet<String>) -> NetCache {
        let pipes: Vec<&Element> = project
            .elements
            .iter()
            .filter(|e| visible.contains(&e.layer) && (matches!(e.kind.as_str(), "pipe" | "branch") || e.points.len() == 1))
            .collect();
        let (tees, open_ends) = crate::model::pipe_nodes(&pipes, 1e-6, 20_000);
        NetCache { corners: geom::corners(&pipes, 1.0), tees, open_ends }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum State {
    Selected,
    Hover,
}

pub struct Scene<'a> {
    pub project: &'a Project,
    pub view: View,
    pub rect: Rect,
    pub visible: &'a HashSet<String>,
    pub selected: &'a HashSet<String>,
    pub hover: Option<&'a str>,
    pub grid_visible: bool,
    pub net: &'a NetCache,
    /// Esconde derivações durante um arraste (como na versão em Python).
    pub dragging: bool,
}

pub fn color32(rgb: [u8; 3]) -> Color32 {
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

/// Clareia (delta > 0) ou escurece (delta < 0) a cor mudando a luminosidade HLS, como linestyle.shade.
pub fn shade(c: Color32, delta: f32) -> Color32 {
    let (r, g, b) = (c.r() as f32 / 255.0, c.g() as f32 / 255.0, c.b() as f32 / 255.0);
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let (h, s) = if (max - min).abs() < 1e-6 {
        (0.0, 0.0)
    } else {
        let d = max - min;
        let s = if l > 0.5 { d / (2.0 - max - min) } else { d / (max + min) };
        let h = if max == r {
            (g - b) / d + if g < b { 6.0 } else { 0.0 }
        } else if max == g {
            (b - r) / d + 2.0
        } else {
            (r - g) / d + 4.0
        } / 6.0;
        (h, s)
    };
    let l = (l + delta).clamp(0.08, 0.97);
    let q = if l < 0.5 { l * (1.0 + s) } else { l + s - l * s };
    let p = 2.0 * l - q;
    let f = |mut t: f32| {
        if t < 0.0 {
            t += 1.0
        }
        if t > 1.0 {
            t -= 1.0
        }
        if t < 1.0 / 6.0 {
            p + (q - p) * 6.0 * t
        } else if t < 0.5 {
            q
        } else if t < 2.0 / 3.0 {
            p + (q - p) * (2.0 / 3.0 - t) * 6.0
        } else {
            p
        }
    };
    let (r, g, b) = if s == 0.0 { (l, l, l) } else { (f(h + 1.0 / 3.0), f(h), f(h - 1.0 / 3.0)) };
    Color32::from_rgb((r * 255.0).round() as u8, (g * 255.0).round() as u8, (b * 255.0).round() as u8)
}

pub fn element_color(e: &Element, state: Option<State>) -> Color32 {
    if state == Some(State::Selected) {
        return theme::SELECTED;
    }
    crate::model::parse_hex(e.str_prop("color")).map(color32).unwrap_or_else(|| theme::layer_color(&e.layer))
}

fn halo(state: State) -> Color32 {
    match state {
        State::Selected => theme::HALO_SELECTED,
        State::Hover => theme::HALO_HOVER,
    }
}

// ------------------------------------------------------------------ primitivas

/// Linha com tracejado opcional.
pub fn stroke_path(out: &mut Vec<Shape>, pts: &[Pos2], color: Color32, width: f32, dash: Option<&[f32]>) {
    if pts.len() < 2 {
        return;
    }
    let stroke = Stroke::new(width, color);
    match dash {
        Some(pattern) => {
            let dashes: Vec<f32> = pattern.iter().step_by(2).copied().collect();
            let gaps: Vec<f32> = pattern.iter().skip(1).step_by(2).copied().collect();
            Shape::dashed_line_many_with_offset(pts, stroke, &dashes, &gaps, 0.0, out);
        }
        None => out.push(Shape::line(pts.to_vec(), stroke)),
    }
}

/// Segmento com pontas quadradas projetadas (cap="projecting" do Tk).
fn projecting(out: &mut Vec<Shape>, a: Pos2, b: Pos2, color: Color32, width: f32) {
    let d = b - a;
    let len = d.length();
    let ext = if len > 1e-6 { d / len * (width / 2.0) } else { Vec2::ZERO };
    out.push(Shape::line_segment([a - ext, b + ext], Stroke::new(width, color)));
}

/// Segmento com pontas redondas quando é grosso (cap="round").
fn round_line(out: &mut Vec<Shape>, a: Pos2, b: Pos2, color: Color32, width: f32) {
    out.push(Shape::line_segment([a, b], Stroke::new(width, color)));
    if width > 2.0 {
        out.push(Shape::circle_filled(a, width / 2.0, color));
        out.push(Shape::circle_filled(b, width / 2.0, color));
    }
}

fn polygon_area(p: &[Pos2]) -> f32 {
    let mut a = 0.0;
    for i in 0..p.len() {
        let (u, v) = (p[i], p[(i + 1) % p.len()]);
        a += u.x * v.y - v.x * u.y;
    }
    a / 2.0
}

fn is_convex(p: &[Pos2]) -> bool {
    let n = p.len();
    if n < 4 {
        return true;
    }
    let mut sign = 0.0f32;
    for i in 0..n {
        let (a, b, c) = (p[i], p[(i + 1) % n], p[(i + 2) % n]);
        let cross = (b - a).x * (c - b).y - (b - a).y * (c - b).x;
        if cross.abs() > 1e-6 {
            if sign == 0.0 {
                sign = cross.signum();
            } else if cross.signum() != sign {
                return false;
            }
        }
    }
    true
}

/// Preenche um polígono qualquer: convexo direto; côncavo por recorte de orelhas.
pub fn fill_polygon(out: &mut Vec<Shape>, pts: &[Pos2], color: Color32) {
    if pts.len() < 3 {
        return;
    }
    if is_convex(pts) {
        out.push(Shape::convex_polygon(pts.to_vec(), color, Stroke::NONE));
        return;
    }
    let mut idx: Vec<usize> = (0..pts.len()).collect();
    if polygon_area(pts) < 0.0 {
        idx.reverse();
    }
    let mut mesh = egui::Mesh::default();
    for p in pts {
        mesh.colored_vertex(*p, color);
    }
    let inside = |p: Pos2, a: Pos2, b: Pos2, c: Pos2| {
        let s = |u: Pos2, v: Pos2, w: Pos2| (v - u).x * (w - u).y - (v - u).y * (w - u).x;
        s(a, b, p) >= 0.0 && s(b, c, p) >= 0.0 && s(c, a, p) >= 0.0
    };
    let mut guard = 0;
    while idx.len() > 3 && guard < 10_000 {
        guard += 1;
        let n = idx.len();
        let mut clipped = false;
        for i in 0..n {
            let (ia, ib, ic) = (idx[(i + n - 1) % n], idx[i], idx[(i + 1) % n]);
            let (a, b, c) = (pts[ia], pts[ib], pts[ic]);
            let cross = (b - a).x * (c - b).y - (b - a).y * (c - b).x;
            if cross <= 0.0 {
                continue;
            }
            if idx.iter().any(|&j| j != ia && j != ib && j != ic && inside(pts[j], a, b, c)) {
                continue;
            }
            mesh.add_triangle(ia as u32, ib as u32, ic as u32);
            idx.remove(i);
            clipped = true;
            break;
        }
        if !clipped {
            break;
        }
    }
    if idx.len() == 3 {
        mesh.add_triangle(idx[0] as u32, idx[1] as u32, idx[2] as u32);
    }
    out.push(Shape::mesh(mesh));
}

fn arrow(out: &mut Vec<Shape>, from: Pos2, tip: Pos2, length: f32, half: f32, color: Color32) {
    let t = symbols::arrowhead(from.x as f64, from.y as f64, tip.x as f64, tip.y as f64, length as f64, half as f64);
    let pts = vec![pos2(t[0] as f32, t[1] as f32), pos2(t[2] as f32, t[3] as f32), pos2(t[4] as f32, t[5] as f32)];
    out.push(Shape::convex_polygon(pts, color, Stroke::NONE));
}

/// Texto com fundo opaco (legível sobre a grade e as linhas). `vertical` gira 90° (lê de baixo para cima).
pub fn label(
    painter: &Painter,
    out: &mut Vec<Shape>,
    pos: Pos2,
    text: &str,
    color: Color32,
    size: f32,
    vertical: bool,
    anchor: Align2,
) -> Rect {
    let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(size), color);
    let gs = galley.size();
    let (w, h) = if vertical { (gs.y, gs.x) } else { (gs.x, gs.y) };
    let bbox = anchor.anchor_size(pos, vec2(w, h));
    out.push(Shape::rect_filled(bbox.expand2(vec2(2.0, -1.0)), 0.0, theme::BACKGROUND));
    if vertical {
        let c = bbox.center();
        let top_left = c - gs / 2.0;
        out.push(Shape::Text(
            TextShape::new(top_left, galley, color).with_angle_and_anchor(-std::f32::consts::FRAC_PI_2, Align2::CENTER_CENTER),
        ));
    } else {
        out.push(Shape::galley(bbox.min, galley, color));
    }
    bbox
}

/// Símbolo ISO 1219-1 em tamanho de tela (ui = 1), girado e espelhado como na versão em Python.
pub fn symbol(out: &mut Vec<Shape>, kind: &str, at: Pos2, color: Color32, rotation: f64, mirrored: bool, width: f32, background: Color32) {
    symbol_scaled(out, kind, at, color, rotation, mirrored, width, background, 1.0);
}

/// Mesmo símbolo, ampliado ou reduzido por `k` (usado nos botões da Rede de ar).
#[allow(clippy::too_many_arguments)]
pub fn symbol_scaled(
    out: &mut Vec<Shape>,
    kind: &str,
    at: Pos2,
    color: Color32,
    rotation: f64,
    mirrored: bool,
    width: f32,
    background: Color32,
    k: f32,
) {
    let (s, c) = rotation.to_radians().sin_cos();
    let kf = k as f64;
    let tf = |a: f64, b: f64| {
        let b = if mirrored { -b } else { b };
        pos2(at.x + ((a * c - b * s) * kf) as f32, at.y + ((a * s + b * c) * kf) as f32)
    };
    let pts_of = |v: &[f64]| v.chunks(2).map(|q| tf(q[0], q[1])).collect::<Vec<_>>();
    let dash_of = |st: &symbols::Style| -> Option<&'static [f32]> {
        if st.dash {
            Some(&[3.0, 2.0])
        } else if st.chain {
            Some(&[6.0, 2.0, 1.5, 2.0])
        } else {
            None
        }
    };
    for prim in symbols::symbol(kind) {
        match prim {
            Prim::Circle { cx, cy, r, fill } => {
                let center = tf(*cx, *cy);
                let f = if *fill == Fill::Ink { color } else { background };
                out.push(Shape::circle_filled(center, *r as f32 * k, f));
                out.push(Shape::circle_stroke(center, *r as f32 * k, Stroke::new(width, color)));
            }
            Prim::Poly { pts, fill, style } => {
                let p = pts_of(pts);
                fill_polygon(out, &p, if *fill == Fill::Ink { color } else { background });
                let mut closed = p.clone();
                closed.push(p[0]);
                stroke_path(out, &closed, color, width, dash_of(style));
            }
            Prim::Line { pts, style } => {
                let p = pts_of(pts);
                stroke_path(out, &p, color, width, dash_of(style));
                let n = p.len();
                if n >= 2 && (style.arrow_last || style.arrow_both) {
                    arrow(out, p[n - 2], p[n - 1], 5.5 * k, 2.0 * k, color);
                }
                if n >= 2 && style.arrow_both {
                    arrow(out, p[1], p[0], 5.5 * k, 2.0 * k, color);
                }
            }
        }
    }
}

// ------------------------------------------------------------------ cena

const SCALE_STEPS: [f64; 24] = [
    0.01, 0.02, 0.05, 0.1, 0.2, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 50.0, 100.0, 200.0, 500.0, 1e3, 2e3, 5e3, 1e4, 2e4, 5e4, 1e5,
    2e5, 5e5,
];

pub fn draw(painter: &Painter, sc: &Scene) {
    let mut out: Vec<Shape> = Vec::with_capacity(sc.project.elements.len() * 3 + 2000);
    let rect = sc.rect;
    out.push(Shape::rect_filled(rect, 0.0, theme::BACKGROUND));
    grid(&mut out, sc);
    let corner_shapes = corner_geometry(sc);
    for layer in LAYER_ORDER {
        if !sc.visible.contains(layer) {
            continue;
        }
        if layer == "building" {
            walls(&mut out, sc);
        }
        for e in sc.project.elements.iter().filter(|e| e.layer == layer && e.kind != "wall") {
            if !on_screen(sc, e) {
                continue;
            }
            element(painter, &mut out, sc, e, &corner_shapes);
        }
        if layer == "branch" {
            corners(&mut out, sc, &corner_shapes);
        }
    }
    nodes(&mut out, sc);
    overlay(painter, &mut out, sc);
    painter.extend(out);
}

fn on_screen(sc: &Scene, e: &Element) -> bool {
    let b = geom::bounds(e);
    let a = sc.view.to_screen(sc.rect, [b[0], b[1]]);
    let c = sc.view.to_screen(sc.rect, [b[2], b[3]]);
    // Folga para símbolos e rótulos, que têm tamanho de tela.
    Rect::from_two_pos(a, c).expand(120.0).intersects(sc.rect)
}

fn state_of(sc: &Scene, e: &Element) -> Option<State> {
    if sc.selected.contains(&e.id) {
        Some(State::Selected)
    } else if sc.hover == Some(e.id.as_str()) {
        Some(State::Hover)
    } else {
        None
    }
}

fn grid(out: &mut Vec<Shape>, sc: &Scene) {
    let rect = sc.rect;
    let (ox, oy) = (sc.view.offset[0], sc.view.offset[1]);
    if sc.grid_visible {
        let mut step = sc.project.grid_m();
        while step * sc.view.scale < 16.0 {
            step *= 2.0;
        }
        // De perto, a grade se divide em 10 (até 1 mm) para continuar servindo de referência.
        while step * sc.view.scale > 400.0 && step > 0.0011 {
            step /= 10.0;
        }
        let px = step * sc.view.scale;
        let (w, h) = (rect.width() as f64, rect.height() as f64);
        let cols = ((-ox / px).ceil() as i64)..=(((w - ox) / px).floor() as i64);
        let rows = ((-oy / px).ceil() as i64)..=(((h - oy) / px).floor() as i64);
        let xs: Vec<(f32, bool)> = cols.map(|i| (rect.min.x + (ox + i as f64 * px).round() as f32, i % 5 == 0)).collect();
        let ys: Vec<(f32, bool)> = rows.map(|j| (rect.min.y + (oy + j as f64 * px).round() as f32, j % 5 == 0)).collect();
        if xs.len() * ys.len() < 200_000 {
            let mut minor = egui::Mesh::default();
            let mut major = egui::Mesh::default();
            for &(x, mx) in &xs {
                for &(y, my) in &ys {
                    if mx && my {
                        major.add_colored_rect(Rect::from_center_size(pos2(x, y), vec2(2.0, 2.0)), theme::GRID_MAJOR);
                    } else {
                        minor.add_colored_rect(Rect::from_center_size(pos2(x, y), vec2(1.0, 1.0)), theme::GRID_MINOR);
                    }
                }
            }
            out.push(Shape::mesh(minor));
            out.push(Shape::mesh(major));
        }
    }
    let x = rect.min.x + ox.round() as f32;
    let y = rect.min.y + oy.round() as f32;
    if rect.x_range().contains(x) {
        out.push(Shape::line_segment([pos2(x, rect.min.y), pos2(x, rect.max.y)], Stroke::new(1.0, theme::AXIS_Y)));
    }
    if rect.y_range().contains(y) {
        out.push(Shape::line_segment([pos2(rect.min.x, y), pos2(rect.max.x, y)], Stroke::new(1.0, theme::AXIS_X)));
    }
}

/// (largura externa, largura interna) da parede em pontos: a espessura real, com mínimo legível.
fn wall_px(e: &Element, scale: f64) -> (f32, f32) {
    let edge = 1.1f32;
    let inner = ((geom::wall_thickness(e) * scale) as f32).max(2.6);
    (inner + 2.0 * edge, inner)
}

/// Paredes de linha dupla em duas passadas: contorno claro e miolo escuro, encontros limpos.
fn walls(out: &mut Vec<Shape>, sc: &Scene) {
    let walls: Vec<&Element> = sc.project.elements.iter().filter(|e| e.kind == "wall" && e.points.len() == 2).collect();
    let seg = |e: &Element| (sc.view.to_screen(sc.rect, e.points[0]), sc.view.to_screen(sc.rect, e.points[1]));
    for e in &walls {
        if let Some(st) = state_of(sc, e) {
            let (a, b) = seg(e);
            projecting(out, a, b, halo(st), wall_px(e, sc.view.scale).0 + 6.0);
        }
    }
    for e in &walls {
        let (a, b) = seg(e);
        let edge = if state_of(sc, e) == Some(State::Selected) {
            theme::SELECTED
        } else {
            crate::model::parse_hex(e.str_prop("color")).map(color32).unwrap_or(theme::WALL_EDGE)
        };
        projecting(out, a, b, edge, wall_px(e, sc.view.scale).0);
    }
    for e in &walls {
        let (a, b) = seg(e);
        let solid = e.str_prop("fill") == "solid";
        let fill = if solid {
            if state_of(sc, e).is_some() { hex(0x4a74a0) } else { theme::WALL_SOLID }
        } else {
            theme::BACKGROUND
        };
        projecting(out, a, b, fill, wall_px(e, sc.view.scale).1);
    }
}

type CornerShapes = HashMap<String, (String, Pos2, Vec<(String, Pos2)>)>;

/// Para cada canto: tipo de conexão, ponto em tela e pontos de tangência do arco.
fn corner_geometry(sc: &Scene) -> CornerShapes {
    let mut shapes = HashMap::new();
    if !sc.visible.contains("main") && !sc.visible.contains("branch") {
        return shapes;
    }
    for corner in &sc.net.corners {
        let kind = geom::fitting_at(sc.project, corner.point).to_string();
        let c = sc.view.to_screen(sc.rect, corner.point);
        let mut tangents = vec![];
        for id in [&corner.ids.0, &corner.ids.1] {
            let Some(e) = sc.project.find(id) else { continue };
            let other = if crate::model::dist(e.points[0], corner.point) < 1e-6 { e.points[1] } else { e.points[0] };
            let o = sc.view.to_screen(sc.rect, other);
            let len = c.distance(o);
            let radius = (12.0f32).min(0.4 * len);
            tangents.push((id.clone(), if len > 1e-9 { c + (o - c) / len * radius } else { c }));
        }
        shapes.insert(geom::fitting_key(corner.point), (kind, c, tangents));
    }
    shapes
}

fn corners(out: &mut Vec<Shape>, sc: &Scene, shapes: &CornerShapes) {
    for (kind, c, tangents) in shapes.values() {
        let elements: Vec<&Element> = tangents.iter().filter_map(|(id, _)| sc.project.find(id)).collect();
        if elements.len() != 2 || elements.iter().any(|e| !sc.visible.contains(&e.layer)) {
            continue;
        }
        let layer = if elements.iter().any(|e| e.kind == "pipe") { "main" } else { "branch" };
        let selected = elements.iter().any(|e| sc.selected.contains(&e.id));
        let color = if selected { theme::SELECTED } else { theme::layer_color(layer) };
        let width = elements.iter().map(|e| line_width(&e.kind)).fold(0.0, f32::max);
        if kind == geom::BEND {
            let (a, b) = (tangents[0].1, tangents[1].1);
            let curve: Vec<Pos2> = (0..=10)
                .map(|i| {
                    let t = i as f32 / 10.0;
                    let u = 1.0 - t;
                    pos2(u * u * a.x + 2.0 * u * t * c.x + t * t * b.x, u * u * a.y + 2.0 * u * t * c.y + t * t * b.y)
                })
                .collect();
            out.push(Shape::line(curve, Stroke::new(width, color)));
        } else {
            let size = 2.6 + width / 2.0;
            out.push(Shape::rect_filled(Rect::from_center_size(*c, vec2(size * 2.0, size * 2.0)), 0.0, color));
        }
    }
}

fn nodes(out: &mut Vec<Shape>, sc: &Scene) {
    if (!sc.visible.contains("main") && !sc.visible.contains("branch")) || sc.dragging {
        return;
    }
    for p in &sc.net.tees {
        out.push(Shape::circle_filled(sc.view.to_screen(sc.rect, *p), 3.2, theme::TEE));
    }
    for p in &sc.net.open_ends {
        let c = sc.view.to_screen(sc.rect, *p);
        out.push(Shape::circle_filled(c, 3.2, theme::BACKGROUND));
        out.push(Shape::circle_stroke(c, 3.2, Stroke::new(1.3, theme::OPEN_END)));
    }
}

fn hatch(out: &mut Vec<Shape>, sc: &Scene, e: &Element, color: Color32) {
    if e.str_prop("hatch").is_empty() {
        return;
    }
    let Some(contour) = geom::closed_contour(e, Some(sc.view.scale)) else { return };
    if e.str_prop("hatch") == "solid" {
        let pts: Vec<Pos2> = contour.iter().map(|p| sc.view.to_screen(sc.rect, *p)).collect();
        fill_polygon(out, &pts, shade(color, -0.4));
        return;
    }
    let spacing = (5.0 / sc.view.scale).max(0.5);
    let faint = shade(color, -0.2);
    for (a, b) in geom::hatch_lines(e, Some(sc.view.scale), spacing) {
        out.push(Shape::line_segment(
            [sc.view.to_screen(sc.rect, a), sc.view.to_screen(sc.rect, b)],
            Stroke::new(1.0, faint),
        ));
    }
}

fn element(painter: &Painter, out: &mut Vec<Shape>, sc: &Scene, e: &Element, corners: &CornerShapes) {
    let st = state_of(sc, e);
    let color = element_color(e, st);
    let pts: Vec<Pos2> = e.points.iter().map(|p| sc.view.to_screen(sc.rect, *p)).collect();
    hatch(out, sc, e, color);
    if crate::model::is_shape_kind(&e.kind) {
        let width = width_of(e);
        for (contour, closed) in geom::outlines(e, Some(sc.view.scale)) {
            let mut p: Vec<Pos2> = contour.iter().map(|q| sc.view.to_screen(sc.rect, *q)).collect();
            if closed && !p.is_empty() {
                p.push(p[0]);
            }
            if let Some(s) = st {
                stroke_path(out, &p, halo(s), width + 6.0, None);
            }
            stroke_path(out, &p, color, width, dash_of(e));
        }
        return;
    }
    if pts.len() == 2 {
        linear(painter, out, sc, e, pts[0], pts[1], color, st, corners);
        return;
    }
    let Some(&at) = pts.first() else { return };
    let text = e.label();
    if e.kind == "text" {
        let size = match e.num("text_size") {
            Some(s) if s > 0.0 => ((s * sc.view.scale * 1.35) as f32).max(1.0),
            _ => TEXT_SIZE,
        };
        if size > 400.0 {
            return;
        }
        let anchor = if e.str_prop("anchor") == "start" { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER };
        let galley = painter.layout_no_wrap(text.to_string(), FontId::proportional(size), color);
        let bbox = anchor.anchor_size(at, galley.size());
        if let Some(s) = st {
            out.push(Shape::rect_filled(bbox.expand2(vec2(4.0, 1.0)), 0.0, halo(s)));
        }
        let angle = -(e.rotation().to_radians() as f32);
        let mut shape = TextShape::new(bbox.min, galley, color);
        if angle != 0.0 {
            shape = shape.with_angle_and_anchor(angle, anchor);
        }
        out.push(Shape::Text(shape));
        return;
    }
    if let Some(s) = st {
        out.push(Shape::circle_filled(at, symbols::symbol_radius(&e.kind) as f32 + 4.0, halo(s)));
    }
    symbol(out, &e.kind, at, color, e.rotation(), e.bool_prop("mirrored"), SYMBOL_WIDTH, theme::BACKGROUND);
    if !text.is_empty() {
        let (dx, dy, side) = symbols::label_position(&e.kind, e.rotation());
        let anchor = if side == Side::Right { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER };
        label(painter, out, at + vec2(dx as f32, dy as f32), text, color, SMALL_LABEL_SIZE, false, anchor);
    }
}

#[allow(clippy::too_many_arguments)]
fn linear(
    painter: &Painter,
    out: &mut Vec<Shape>,
    sc: &Scene,
    e: &Element,
    a: Pos2,
    b: Pos2,
    color: Color32,
    st: Option<State>,
    corners: &CornerShapes,
) {
    let kind = e.kind.as_str();
    let width = if matches!(kind, "room" | "line") { width_of(e) } else { line_width(kind) };
    let dash = dash_of(e);
    let box_pts = |a: Pos2, b: Pos2| vec![a, pos2(b.x, a.y), b, pos2(a.x, b.y), a];
    if let Some(s) = st {
        if kind == "room" {
            stroke_path(out, &box_pts(a, b), halo(s), width + 5.0, None);
        } else {
            out.push(Shape::line_segment([a, b], Stroke::new(width + 6.0, halo(s))));
        }
    }
    let (mut a2, mut b2) = (a, b);
    if matches!(kind, "pipe" | "branch") {
        // Curva lenta no canto: a reta para no início do arco.
        for (i, p) in e.points.iter().enumerate() {
            if let Some((k, _, tangents)) = corners.get(&geom::fitting_key(*p)) {
                if k == geom::BEND {
                    if let Some((_, t)) = tangents.iter().find(|(id, _)| *id == e.id) {
                        if i == 0 { a2 = *t } else { b2 = *t }
                    }
                }
            }
        }
    }
    match kind {
        "room" => stroke_path(out, &box_pts(a, b), color, width, dash),
        "dimension" => {
            dimension(painter, out, e, a, b, color);
            return;
        }
        "line" => {
            stroke_path(out, &[a, b], color, width, dash);
            if e.bool_prop("arrow") {
                arrow(out, a, b, 7.0, 2.5, color);
            }
            return;
        }
        _ => round_line(out, a2, b2, color, width),
    }
    let mut text = e.label().to_string();
    if matches!(kind, "pipe" | "branch") {
        let show = !text.is_empty() || e.length_m() * sc.view.scale >= 95.0;
        text = if show {
            let nominal = if e.str_prop("nominal").is_empty() { "1" } else { e.str_prop("nominal") };
            format!("{text}  DN {nominal}\"").trim().to_string()
        } else {
            String::new()
        };
    }
    if !text.is_empty() {
        let vertical = matches!(kind, "pipe" | "branch") && (b.y - a.y).abs() > (b.x - a.x).abs();
        let side = if kind == "pipe" { 12.0 } else { -20.0 };
        let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
        let pos = if vertical { mid + vec2(side, 0.0) } else { mid - vec2(0.0, 11.0) };
        label(painter, out, pos, &text, color, LABEL_SIZE, vertical, Align2::CENTER_CENTER);
    }
}

fn dimension(painter: &Painter, out: &mut Vec<Shape>, e: &Element, a: Pos2, b: Pos2, color: Color32) {
    let len = a.distance(b).max(1.0);
    let n = vec2(-(b.y - a.y) / len, (b.x - a.x) / len);
    let width = line_width("dimension");
    for p in [a, b] {
        out.push(Shape::line_segment([p - n * 7.0, p + n * 7.0], Stroke::new(width, color)));
    }
    out.push(Shape::line_segment([a, b], Stroke::new(width, color)));
    arrow(out, a, b, 8.0, 2.4, color);
    arrow(out, b, a, 8.0, 2.4, color);
    let vertical = (b.y - a.y).abs() > (b.x - a.x).abs();
    let mut text = format!("{:.2} m", crate::model::dist(e.points[0], e.points[1]));
    if !e.label().is_empty() {
        text = format!("{}  {text}", e.label());
    }
    let mid = pos2((a.x + b.x) / 2.0, (a.y + b.y) / 2.0);
    let pos = if vertical { mid - vec2(11.0, 0.0) } else { mid - vec2(0.0, 10.0) };
    label(painter, out, pos, &text, color, LABEL_SIZE, vertical, Align2::CENTER_CENTER);
}

fn overlay(painter: &Painter, out: &mut Vec<Shape>, sc: &Scene) {
    let rect = sc.rect;
    let text = format!(
        "grade {} m   ·   {} px/m",
        crate::fmt::short(sc.project.grid_m()).replace('.', ","),
        format!("{:.3}", sc.view.scale).trim_end_matches('0').trim_end_matches('.').replace('.', ",")
    );
    let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), theme::OVERLAY_TEXT);
    out.push(Shape::galley(pos2(rect.min.x + 14.0, rect.max.y - 14.0 - galley.size().y / 2.0), galley, theme::OVERLAY_TEXT));
    // Escala gráfica com comprimento redondo de pelo menos 80 pontos.
    let Some(length) = SCALE_STEPS.iter().copied().find(|s| s * sc.view.scale >= 80.0) else { return };
    let bar = (length * sc.view.scale) as f32;
    if bar > rect.width() / 3.0 {
        return;
    }
    let (right, base) = (rect.max.x - 28.0, rect.max.y - 24.0);
    let left = right - bar;
    let ink = hex(0x8f8f8f);
    for i in 0..4 {
        let r = Rect::from_min_max(pos2(left + i as f32 * bar / 4.0, base - 3.0), pos2(left + (i + 1) as f32 * bar / 4.0, base));
        out.push(Shape::rect_filled(r, 0.0, if i % 2 == 0 { ink } else { theme::BACKGROUND }));
        out.push(Shape::rect_stroke(r, 0.0, Stroke::new(1.0, ink), egui::StrokeKind::Inside));
    }
    for (x, t) in [
        (left, "0".to_string()),
        (left + bar / 2.0, crate::fmt::short(length / 2.0).replace('.', ",")),
        (right, format!("{} m", crate::fmt::short(length).replace('.', ","))),
    ] {
        let g = painter.layout_no_wrap(t, FontId::proportional(10.0), hex(0x7c7c7c));
        out.push(Shape::galley(pos2(x - g.size().x / 2.0, base - 12.0 - g.size().y / 2.0), g, hex(0x7c7c7c)));
    }
}

/// Alças da seleção: quadrados âmbar nos pontos editáveis.
pub fn grips(painter: &Painter, sc: &Scene, hot: Option<(&str, geom::Grip)>) {
    let mut out = vec![];
    for e in sc.project.elements.iter().filter(|e| sc.selected.contains(&e.id)) {
        if sc.selected.len() > 200 {
            break;
        }
        for (g, p) in geom::grip_points(e) {
            let c = sc.view.to_screen(sc.rect, p);
            let is_hot = hot.is_some_and(|(id, h)| id == e.id && h == g);
            let r = Rect::from_center_size(c, vec2(8.0, 8.0));
            out.push(Shape::rect_filled(r, 1.0, if is_hot { theme::GRIP_EDGE } else { theme::GRIP_FILL }));
            out.push(Shape::rect_stroke(r, 1.0, Stroke::new(1.3, theme::GRIP_EDGE), egui::StrokeKind::Inside));
        }
    }
    painter.extend(out);
}

/// Distância em pontos de tela até o elemento (para o clique e o realce).
pub fn screen_distance(painter: &Painter, view: &View, rect: Rect, e: &Element, s: Pos2) -> f32 {
    if e.points.len() == 1 {
        let at = view.to_screen(rect, e.points[0]);
        if e.kind == "text" {
            let size = match e.num("text_size") {
                Some(v) if v > 0.0 => ((v * view.scale * 1.35) as f32).max(1.0),
                _ => TEXT_SIZE,
            };
            let galley = painter.layout_no_wrap(e.label().to_string(), FontId::proportional(size.min(400.0)), Color32::WHITE);
            let anchor = if e.str_prop("anchor") == "start" { Align2::LEFT_CENTER } else { Align2::CENTER_CENTER };
            let bbox = anchor.anchor_size(at, galley.size());
            return if bbox.contains(s) { 0.0 } else { bbox.distance_to_pos(s) };
        }
        let r = symbols::symbol_radius(&e.kind) as f32;
        return (at.distance(s) - r).max(0.0);
    }
    (geom::distance_to(e, view.to_world(rect, s)) * view.scale) as f32
}

// ------------------------------------------------------------------ miniaturas

/// Desenho simplificado de um projeto para os cards da tela de início.
#[derive(Clone, Debug, Default)]
pub struct Mini {
    /// (x0, y0, x1, y1) em metros.
    pub bounds: [f64; 4],
    /// Contornos já na ordem das camadas: pontos, cor e espessura.
    pub paths: Vec<(Vec<Point>, Color32, f32)>,
    /// Símbolos ISO: tipo, posição, rotação e espelhado.
    pub symbols: Vec<(String, Point, f64, bool)>,
}

/// Monta a miniatura com as camadas na mesma ordem da área de desenho (sem textos e cotas).
pub fn mini(elements: &[Element]) -> Option<Mini> {
    let mut m = Mini { bounds: [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY], ..Default::default() };
    let grow = |b: &mut [f64; 4], e: [f64; 4]| {
        if e.iter().all(|v| v.is_finite()) {
            *b = [b[0].min(e[0]), b[1].min(e[1]), b[2].max(e[2]), b[3].max(e[3])];
        }
    };
    for layer in LAYER_ORDER {
        for e in elements.iter().filter(|e| e.layer == layer) {
            if matches!(e.kind.as_str(), "text" | "dimension") || layer == "annotations" || layer == "dimensions" {
                continue;
            }
            if e.is_symbol() {
                if symbols::has_symbol(&e.kind) {
                    let p = e.points[0];
                    grow(&mut m.bounds, [p[0], p[1], p[0], p[1]]);
                    m.symbols.push((e.kind.clone(), p, e.rotation(), e.bool_prop("mirrored")));
                }
                continue;
            }
            let (color, width) = match e.kind.as_str() {
                "pipe" => (theme::layer_color("main"), 1.8),
                "branch" => (theme::layer_color("branch"), 1.3),
                "wall" => (theme::WALL_SOLID, 1.6),
                _ => (theme::layer_color(layer).gamma_multiply(0.75), 1.0),
            };
            grow(&mut m.bounds, geom::bounds(e));
            for (mut pts, closed) in geom::outlines(e, Some(1.0)) {
                if pts.len() < 2 {
                    continue;
                }
                if closed {
                    pts.push(pts[0]);
                }
                m.paths.push((pts, color, width));
            }
        }
    }
    (m.bounds[0].is_finite() && (!m.paths.is_empty() || !m.symbols.is_empty())).then_some(m)
}

/// Desenha a miniatura centrada em `rect`, mantendo a proporção.
pub fn draw_mini(out: &mut Vec<Shape>, m: &Mini, rect: Rect, background: Color32) {
    let b = m.bounds;
    let (w, h) = ((b[2] - b[0]).max(1e-6), (b[3] - b[1]).max(1e-6));
    let inner = rect.shrink(12.0);
    let s = (inner.width() as f64 / w).min(inner.height() as f64 / h);
    let ox = inner.center().x as f64 - (b[0] + b[2]) / 2.0 * s;
    let oy = inner.center().y as f64 - (b[1] + b[3]) / 2.0 * s;
    let to = |p: Point| pos2((p[0] * s + ox) as f32, (p[1] * s + oy) as f32);
    for (pts, color, width) in &m.paths {
        let p: Vec<Pos2> = pts.iter().map(|&q| to(q)).collect();
        stroke_path(out, &p, *color, *width, None);
    }
    for (kind, p, rot, mirrored) in &m.symbols {
        symbol_scaled(out, kind, to(*p), theme::ACCENT, *rot, *mirrored, 1.1, background, 0.36);
    }
}
