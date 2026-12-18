//! Geometria das formas, paredes, encaixes, alças e cantos da tubulação (porta de shapes.py e fittings.py).
//! Tudo em metros e sem dependência da interface.
use crate::model::{Element, Point, WALL_THICKNESS, dist};
use std::f64::consts::TAU;

pub fn wall_thickness(e: &Element) -> f64 {
    e.num("thickness_m").unwrap_or(WALL_THICKNESS)
}

pub fn circle_params(e: &Element) -> (f64, f64, f64) {
    let c = e.points[0];
    (c[0], c[1], dist(c, e.points[1]))
}

pub fn ellipse_params(e: &Element) -> (f64, f64, f64, f64) {
    let (a, b) = (e.points[0], e.points[1]);
    ((a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0, (b[0] - a[0]).abs() / 2.0, (b[1] - a[1]).abs() / 2.0)
}

/// (cx, cy, raio, ângulo inicial, varredura) do arco pelos três pontos, ou None se alinhados.
pub fn arc_params(p: &[Point]) -> Option<(f64, f64, f64, f64, f64)> {
    let ([ax, ay], [bx, by], [cx, cy]) = (p[0], p[1], p[2]);
    let d = 2.0 * (ax * (by - cy) + bx * (cy - ay) + cx * (ay - by));
    let scale = 1f64.max(dist(p[0], p[2]).powi(2));
    if d.abs() < 1e-9 * scale {
        return None;
    }
    let (a2, b2, c2) = (ax * ax + ay * ay, bx * bx + by * by, cx * cx + cy * cy);
    let ux = (a2 * (by - cy) + b2 * (cy - ay) + c2 * (ay - by)) / d;
    let uy = (a2 * (cx - bx) + b2 * (ax - cx) + c2 * (bx - ax)) / d;
    let a0 = (ay - uy).atan2(ax - ux);
    let a1 = (by - uy).atan2(bx - ux);
    let a3 = (cy - uy).atan2(cx - ux);
    let mut sweep = (a3 - a0).rem_euclid(TAU);
    let middle = (a1 - a0).rem_euclid(TAU);
    if middle > sweep {
        sweep -= TAU;
    }
    Some((ux, uy, dist([ux, uy], p[0]), a0, sweep))
}

pub fn sample_count(radius_m: f64, scale: Option<f64>, minimum: usize, maximum: usize) -> usize {
    match scale {
        None => 72,
        Some(s) => (((radius_m * s / 1.5) as usize) + minimum).clamp(minimum, maximum),
    }
}

pub fn sample_ellipse(cx: f64, cy: f64, rx: f64, ry: f64, n: usize) -> Vec<Point> {
    (0..n).map(|i| [cx + rx * (TAU * i as f64 / n as f64).cos(), cy + ry * (TAU * i as f64 / n as f64).sin()]).collect()
}

pub fn sample_arc(p: (f64, f64, f64, f64, f64), n: usize) -> Vec<Point> {
    let (cx, cy, r, a0, sweep) = p;
    (0..=n).map(|i| [cx + r * (a0 + sweep * i as f64 / n as f64).cos(), cy + r * (a0 + sweep * i as f64 / n as f64).sin()]).collect()
}

/// Polilinhas do contorno: (pontos, fechada). Símbolos de um ponto não têm contorno.
pub fn outlines(e: &Element, scale: Option<f64>) -> Vec<(Vec<Point>, bool)> {
    let pts = &e.points;
    if pts.len() == 1 {
        return vec![];
    }
    match e.kind.as_str() {
        "room" | "rect" => {
            let ([x0, y0], [x1, y1]) = (pts[0], pts[1]);
            vec![(vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]], true)]
        }
        "polyline" => vec![(pts.clone(), e.bool_prop("closed"))],
        "circle" => {
            let (cx, cy, r) = circle_params(e);
            vec![(sample_ellipse(cx, cy, r, r, sample_count(r, scale, 24, 288)), true)]
        }
        "ellipse" => {
            let (cx, cy, rx, ry) = ellipse_params(e);
            vec![(sample_ellipse(cx, cy, rx, ry, sample_count(rx.max(ry), scale, 24, 288)), true)]
        }
        "arc" => match arc_params(pts) {
            Some(p) => vec![(sample_arc(p, sample_count(p.2 * p.4.abs() / 2.0, scale, 16, 200)), false)],
            None => vec![],
        },
        _ => vec![(pts.clone(), false)],
    }
}

/// (x0, y0, x1, y1) do desenho do elemento, sem o tamanho dos símbolos.
pub fn bounds(e: &Element) -> [f64; 4] {
    let pts: Vec<Point> = match e.kind.as_str() {
        "circle" => {
            let (cx, cy, r) = circle_params(e);
            return [cx - r, cy - r, cx + r, cy + r];
        }
        "arc" => arc_params(&e.points).map(|p| sample_arc(p, 48)).unwrap_or_else(|| e.points.clone()),
        _ => e.points.clone(),
    };
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in pts {
        b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
    }
    b
}

pub fn closed_contour(e: &Element, scale: Option<f64>) -> Option<Vec<Point>> {
    if !matches!(e.kind.as_str(), "rect" | "circle" | "ellipse" | "polyline" | "room") {
        return None;
    }
    if e.kind == "polyline" && !(e.bool_prop("closed") && e.points.len() > 2) {
        return None;
    }
    outlines(e, scale).into_iter().next().map(|(p, _)| p)
}

/// Traços paralelos que preenchem o polígono (regra par-ímpar), a `angle` graus e `spacing` metros.
pub fn hatch_segments(polygon: &[Point], spacing: f64, angle: f64, limit: f64) -> Vec<(Point, Point)> {
    if spacing <= 0.0 || polygon.len() < 3 {
        return vec![];
    }
    let rad = (-angle).to_radians();
    let (c, s) = (rad.cos(), rad.sin());
    let rotated: Vec<Point> = polygon.iter().map(|&[x, y]| [x * c - y * s, x * s + y * c]).collect();
    let ymin = rotated.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let ymax = rotated.iter().map(|p| p[1]).fold(f64::NEG_INFINITY, f64::max);
    let spacing = if (ymax - ymin) / spacing > limit { (ymax - ymin) / limit } else { spacing };
    let back = |x: f64, y: f64| [x * c + y * s, -x * s + y * c];
    let mut out = vec![];
    let mut k = (ymin / spacing).floor() + 1.0;
    while k * spacing < ymax {
        let y = k * spacing + 1e-9;
        let mut xs = vec![];
        for i in 0..rotated.len() {
            let (a, b) = (rotated[i], rotated[(i + 1) % rotated.len()]);
            if (a[1] <= y && y < b[1]) || (b[1] <= y && y < a[1]) {
                xs.push(a[0] + (y - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.chunks(2) {
            if pair.len() == 2 && pair[1] - pair[0] > 1e-9 {
                out.push((back(pair[0], y), back(pair[1], y)));
            }
        }
        k += 1.0;
    }
    out
}

pub fn hatch_lines(e: &Element, scale: Option<f64>, spacing: f64) -> Vec<(Point, Point)> {
    let kind = e.str_prop("hatch");
    let Some(contour) = closed_contour(e, scale) else { return vec![] };
    let mut v = match kind {
        "diagonal" | "cross" => hatch_segments(&contour, spacing, 45.0, 1500.0),
        _ => return vec![],
    };
    if kind == "cross" {
        v.extend(hatch_segments(&contour, spacing, -45.0, 1500.0));
    }
    v
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnapMode {
    Endpoint,
    Midpoint,
    Center,
    Quadrant,
    Insertion,
    Grid,
    Nearest,
    Intersection,
    Perpendicular,
}

impl SnapMode {
    pub fn name(self) -> &'static str {
        match self {
            SnapMode::Endpoint => "Extremidade",
            SnapMode::Midpoint => "Ponto médio",
            SnapMode::Center => "Centro",
            SnapMode::Quadrant => "Quadrante",
            SnapMode::Insertion => "Inserção",
            SnapMode::Grid => "Grade",
            SnapMode::Nearest => "Próximo",
            SnapMode::Intersection => "Interseção",
            SnapMode::Perpendicular => "Perpendicular",
        }
    }
}

fn mid(a: Point, b: Point) -> Point {
    [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]
}

/// Encaixes exatos do elemento.
pub fn snap_points(e: &Element) -> Vec<(SnapMode, Point)> {
    use SnapMode::*;
    let pts = &e.points;
    if pts.len() == 1 {
        return vec![(Insertion, pts[0])];
    }
    match e.kind.as_str() {
        "room" | "rect" | "ellipse" => {
            let (x0, x1) = (pts[0][0].min(pts[1][0]), pts[0][0].max(pts[1][0]));
            let (y0, y1) = (pts[0][1].min(pts[1][1]), pts[0][1].max(pts[1][1]));
            let (mx, my) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            if e.kind == "ellipse" {
                return vec![(Center, [mx, my]), (Quadrant, [x1, my]), (Quadrant, [mx, y1]), (Quadrant, [x0, my]), (Quadrant, [mx, y0])];
            }
            let c = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
            let mut v: Vec<_> = c.iter().map(|&p| (Endpoint, p)).collect();
            v.extend((0..4).map(|i| (Midpoint, mid(c[i], c[(i + 1) % 4]))));
            v
        }
        "circle" => {
            let (cx, cy, r) = circle_params(e);
            vec![(Center, [cx, cy]), (Quadrant, [cx + r, cy]), (Quadrant, [cx, cy + r]), (Quadrant, [cx - r, cy]), (Quadrant, [cx, cy - r])]
        }
        "arc" => match arc_params(pts) {
            Some(p) => {
                let m = [p.0 + p.2 * (p.3 + p.4 / 2.0).cos(), p.1 + p.2 * (p.3 + p.4 / 2.0).sin()];
                vec![(Endpoint, pts[0]), (Endpoint, pts[2]), (Midpoint, m), (Center, [p.0, p.1])]
            }
            None => vec![],
        },
        _ => {
            let mut v: Vec<_> = pts.iter().map(|&p| (Endpoint, p)).collect();
            for w in pts.windows(2) {
                v.push((Midpoint, mid(w[0], w[1])));
            }
            if e.kind == "polyline" && e.bool_prop("closed") && pts.len() > 2 {
                v.push((Midpoint, mid(pts[pts.len() - 1], pts[0])));
            }
            v
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grip {
    Point(usize),
    Corner(usize),
    Center,
    Radius(usize),
}

/// Alças de edição. Símbolos de um ponto têm uma alça no próprio ponto.
pub fn grip_points(e: &Element) -> Vec<(Grip, Point)> {
    let pts = &e.points;
    if pts.len() == 1 {
        return vec![(Grip::Point(0), pts[0])];
    }
    match e.kind.as_str() {
        "room" | "rect" | "ellipse" => {
            let (x0, x1) = (pts[0][0].min(pts[1][0]), pts[0][0].max(pts[1][0]));
            let (y0, y1) = (pts[0][1].min(pts[1][1]), pts[0][1].max(pts[1][1]));
            [[x0, y0], [x1, y0], [x1, y1], [x0, y1]].into_iter().enumerate().map(|(i, p)| (Grip::Corner(i), p)).collect()
        }
        "circle" => {
            let (cx, cy, r) = circle_params(e);
            vec![
                (Grip::Center, [cx, cy]),
                (Grip::Radius(0), [cx + r, cy]),
                (Grip::Radius(1), [cx, cy + r]),
                (Grip::Radius(2), [cx - r, cy]),
                (Grip::Radius(3), [cx, cy - r]),
            ]
        }
        _ => pts.iter().enumerate().map(|(i, &p)| (Grip::Point(i), p)).collect(),
    }
}

/// Pontos depois de arrastar a alça para `new`, ou None se a forma degenerar.
pub fn move_grip(e: &Element, grip: Grip, new: Point) -> Option<Vec<Point>> {
    let pts = &e.points;
    let result = match grip {
        Grip::Corner(i) => {
            let corners = grip_points(e);
            let fixed = corners[(i + 2) % 4].1;
            vec![new, fixed]
        }
        Grip::Center => {
            let (dx, dy) = (new[0] - pts[0][0], new[1] - pts[0][1]);
            pts.iter().map(|p| [p[0] + dx, p[1] + dy]).collect()
        }
        Grip::Radius(_) => {
            let c = pts[0];
            vec![c, [c[0] + dist(c, new), c[1]]]
        }
        Grip::Point(i) => {
            let mut v = pts.clone();
            v[i] = new;
            v
        }
    };
    valid(&e.kind, &result).then_some(result)
}

/// Mesma regra de model.py, para recusar um arraste que degeneraria a forma.
pub fn valid(kind: &str, p: &[Point]) -> bool {
    if p.iter().flatten().any(|v| !v.is_finite() || v.abs() > 1e6) {
        return false;
    }
    match kind {
        "room" | "rect" | "ellipse" => (p[0][0] - p[1][0]).abs() > 1e-6 && (p[0][1] - p[1][1]).abs() > 1e-6,
        "circle" => dist(p[0], p[1]) > 1e-6,
        "arc" => arc_params(p).is_some(),
        "polyline" => p.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() > 1e-6,
        _ if p.len() == 2 => dist(p[0], p[1]) > 1e-7,
        _ => true,
    }
}

pub fn segment_distance(p: Point, a: Point, b: Point) -> f64 {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    dist(p, [a[0] + t * dx, a[1] + t * dy])
}

/// Ponto mais próximo de `p` sobre o segmento ab.
pub fn project_on_segment(p: Point, a: Point, b: Point) -> Point {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    let t = if l2 == 0.0 { 0.0 } else { (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0) };
    [a[0] + t * dx, a[1] + t * dy]
}

/// Distância do ponto ao traço do elemento, em metros (símbolos e textos contam pelo ponto de inserção).
pub fn distance_to(e: &Element, p: Point) -> f64 {
    if e.points.len() == 1 {
        return dist(e.points[0], p);
    }
    let mut best = f64::INFINITY;
    for (pts, closed) in outlines(e, Some(50.0)) {
        for w in pts.windows(2) {
            best = best.min(segment_distance(p, w[0], w[1]));
        }
        if closed && pts.len() > 2 {
            best = best.min(segment_distance(p, pts[pts.len() - 1], pts[0]));
        }
    }
    best
}

/// Descrição de medidas para o painel Propriedades (vírgula decimal).
pub fn describe(e: &Element) -> String {
    let fmt = |v: f64, unit: &str| format!("{} {unit}", crate::fmt::num(v, 3));
    match e.kind.as_str() {
        "room" | "rect" => {
            let (w, h) = ((e.points[1][0] - e.points[0][0]).abs(), (e.points[1][1] - e.points[0][1]).abs());
            format!("Área: {}   Perímetro: {}", fmt(w * h, "m²"), fmt(2.0 * (w + h), "m"))
        }
        "circle" => {
            let r = circle_params(e).2;
            format!("Raio: {}   Área: {}", fmt(r, "m"), fmt(std::f64::consts::PI * r * r, "m²"))
        }
        "ellipse" => {
            let (_, _, rx, ry) = ellipse_params(e);
            format!("Eixos: {} × {}", fmt(2.0 * rx, "m"), fmt(2.0 * ry, "m"))
        }
        "arc" => match arc_params(&e.points) {
            Some(p) => format!("Raio: {}   Comprimento: {}", fmt(p.2, "m"), fmt(p.2 * p.4.abs(), "m")),
            None => String::new(),
        },
        "polyline" => format!("{} vértices   Comprimento: {}", e.points.len(), fmt(e.length_m(), "m")),
        _ if e.points.len() == 1 => format!("Posição: {}; {} m", crate::fmt::num(e.points[0][0], 2), crate::fmt::num(e.points[0][1], 2)),
        _ => format!("Comprimento: {}", fmt(e.length_m(), "m")),
    }
}

// ------------------------------------------------------------------ cantos da tubulação (fittings.py)

pub const BEND: &str = "bend_90_long";
pub const ELBOW: &str = "elbow_90";

#[derive(Clone, Debug)]
pub struct Corner {
    pub point: Point,
    pub angle: f64,
    pub ids: (String, String),
}

pub fn fitting_key(p: Point) -> String {
    format!("{:.6};{:.6}", p[0], p[1])
}

fn rounded(p: Point) -> (i64, i64) {
    ((p[0] / 1e-6).round() as i64, (p[1] / 1e-6).round() as i64)
}

/// Cantos formados por exatamente dois trechos de tubulação que mudam de direção.
pub fn corners(elements: &[&Element], min_angle: f64) -> Vec<Corner> {
    use std::collections::HashMap;
    let pipes: Vec<&Element> =
        elements.iter().copied().filter(|e| matches!(e.kind.as_str(), "pipe" | "branch") && e.points.len() == 2).collect();
    let mut order = vec![];
    let mut ends: HashMap<(i64, i64), Vec<(&Element, usize)>> = HashMap::new();
    for pipe in &pipes {
        for i in 0..2 {
            let k = rounded(pipe.points[i]);
            if !ends.contains_key(&k) {
                order.push(k);
            }
            ends.entry(k).or_default().push((pipe, i));
        }
    }
    let mut out = vec![];
    for k in order {
        let items = &ends[&k];
        if items.len() != 2 {
            continue;
        }
        let (a, ia) = items[0];
        let (b, ib) = items[1];
        let corner = a.points[ia];
        let own = [a.id.as_str(), b.id.as_str()];
        let interior = pipes
            .iter()
            .any(|p| !own.contains(&p.id.as_str()) && crate::model::touches_interior(corner, p.points[0], p.points[1], 1e-6));
        if interior {
            continue;
        }
        let dir = |o: Point, t: Point| {
            let l = dist(o, t);
            (l >= 1e-12).then(|| [(t[0] - o[0]) / l, (t[1] - o[1]) / l])
        };
        let (Some(da), Some(db)) = (dir(corner, a.points[1 - ia]), dir(corner, b.points[1 - ib])) else { continue };
        let deflection = 180.0 - (da[0] * db[0] + da[1] * db[1]).clamp(-1.0, 1.0).acos().to_degrees();
        if deflection < min_angle {
            continue;
        }
        out.push(Corner { point: corner, angle: deflection, ids: (a.id.clone(), b.id.clone()) });
    }
    out
}

pub fn fitting_at(project: &crate::model::Project, p: Point) -> &'static str {
    let v = project.settings.get("corner_fittings").and_then(|m| m.get(fitting_key(p))).and_then(|v| v.as_str());
    if v == Some(ELBOW) { ELBOW } else { BEND }
}

pub fn set_fitting(project: &mut crate::model::Project, points: &[Point], kind: &str) -> usize {
    use serde_json::Value;
    let mut table = project.settings.get("corner_fittings").and_then(Value::as_object).cloned().unwrap_or_default();
    let mut changed = 0;
    for &p in points {
        let k = fitting_key(p);
        if table.get(&k).and_then(Value::as_str) != Some(kind) {
            table.insert(k, Value::from(kind));
            changed += 1;
        }
    }
    project.settings.insert("corner_fittings".into(), Value::Object(table));
    changed
}
