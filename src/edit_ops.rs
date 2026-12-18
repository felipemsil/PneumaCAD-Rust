//! Ferramentas de modificação no estilo dos programas de CAD: aparar, estender, deslocar paralelo,
//! espelhar, matriz, escala, concordar, quebrar e explodir. Porta de editing.py, transforms.py e
//! operations.py. Tudo em metros, sem interface; quem chama valida e grava o passo de desfazer.
use crate::geom::{self, arc_params, circle_params, ellipse_params};
use crate::model::{Element, Point, Props, dist, is_line_kind, new_id};
use serde_json::Value;

const EPS: f64 = 1e-9;

/// Tipos que aparar, estender, quebrar e concordar aceitam: segmentos de dois pontos.
pub fn is_segment(e: &Element) -> bool {
    matches!(e.kind.as_str(), "wall" | "pipe" | "branch" | "line") && e.points.len() == 2 && dist(e.points[0], e.points[1]) > EPS
}

fn cross(a: Point, b: Point) -> f64 {
    a[0] * b[1] - a[1] * b[0]
}

fn sub(a: Point, b: Point) -> Point {
    [a[0] - b[0], a[1] - b[1]]
}

fn lerp(a: Point, b: Point, t: f64) -> Point {
    [a[0] + t * (b[0] - a[0]), a[1] + t * (b[1] - a[1])]
}

/// Segmentos que servem de limite (curvas entram amostradas). Símbolos e textos não limitam.
pub fn boundary_segments(e: &Element) -> Vec<(Point, Point)> {
    if e.points.len() < 2 || e.kind == "dimension" {
        return vec![];
    }
    let mut out = vec![];
    for (pts, closed) in geom::outlines(e, None) {
        for w in pts.windows(2) {
            out.push((w[0], w[1]));
        }
        if closed && pts.len() > 2 {
            out.push((pts[pts.len() - 1], pts[0]));
        }
    }
    out
}

/// Parâmetros t sobre a reta a→b onde ela cruza cada limite finito.
fn crossing_params(a: Point, b: Point, boundaries: &[(Point, Point)]) -> Vec<f64> {
    let dir = sub(b, a);
    let mut out = vec![];
    for &(c, d) in boundaries {
        let edge = sub(d, c);
        let det = cross(dir, edge);
        if det.abs() <= (dir[0].hypot(dir[1]) * edge[0].hypot(edge[1])) * 1e-12 {
            continue;
        }
        let off = sub(c, a);
        let t = cross(off, edge) / det;
        let u = cross(off, dir) / det;
        if (-1e-10..=1.0 + 1e-10).contains(&u) {
            out.push(t);
        }
    }
    out
}

fn projection(a: Point, b: Point, p: Point) -> f64 {
    let d = sub(b, a);
    ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / (d[0] * d[0] + d[1] * d[1])
}

/// Resultado de aparar um segmento.
#[derive(Debug, PartialEq)]
pub enum Trim {
    /// Sem cruzamento: o trecho inteiro sai (modo rápido).
    Whole,
    /// O clique caiu exatamente num corte.
    OnCut,
    Pieces(Vec<[Point; 2]>),
}

/// Remove o trecho do segmento que contém o clique, entre os cruzamentos vizinhos.
pub fn trim_segment(a: Point, b: Point, boundaries: &[(Point, Point)], click: Point) -> Trim {
    let eps = 1e-10f64.max(EPS / dist(a, b));
    let mut ts = crossing_params(a, b, boundaries);
    ts.sort_by(f64::total_cmp);
    let mut cuts: Vec<f64> = vec![];
    for t in ts {
        if eps < t && t < 1.0 - eps && cuts.last().is_none_or(|c| t - c > eps) {
            cuts.push(t);
        }
    }
    if cuts.is_empty() {
        return Trim::Whole;
    }
    let clicked = projection(a, b, click).clamp(0.0, 1.0);
    if cuts.iter().any(|t| (clicked - t).abs() <= eps) {
        return Trim::OnCut;
    }
    let mut div = vec![0.0];
    div.extend(cuts);
    div.push(1.0);
    let i = (0..div.len() - 1).find(|&i| div[i] <= clicked && clicked <= div[i + 1]).unwrap_or(0);
    let (lo, hi) = (div[i], div[i + 1]);
    let mut out = vec![];
    if lo > eps {
        out.push([a, lerp(a, b, lo)]);
    }
    if hi < 1.0 - eps {
        out.push([lerp(a, b, hi), b]);
    }
    Trim::Pieces(out)
}

/// Estende a ponta mais próxima do clique até o primeiro limite à frente.
pub fn extend_segment(a: Point, b: Point, boundaries: &[(Point, Point)], click: Point) -> Option<[Point; 2]> {
    let eps = 1e-10f64.max(EPS / dist(a, b));
    let at_start = projection(a, b, click) < 0.5;
    let ts = crossing_params(a, b, boundaries);
    let t = if at_start {
        ts.into_iter().filter(|t| *t < -eps).max_by(f64::total_cmp)?
    } else {
        ts.into_iter().filter(|t| *t > 1.0 + eps).min_by(f64::total_cmp)?
    };
    let end = lerp(a, b, t);
    Some(if at_start { [end, b] } else { [a, end] })
}

/// Cruzamentos entre dois elementos (para o encaixe "Interseção").
pub fn intersections(e1: &Element, e2: &Element) -> Vec<Point> {
    let (s1, s2) = (boundary_segments(e1), boundary_segments(e2));
    let mut out = vec![];
    for &(a, b) in &s1 {
        for &(c, d) in &s2 {
            if let Some(p) = segment_intersection(a, b, c, d) {
                out.push(p);
            }
        }
    }
    out
}

pub fn segment_intersection(a: Point, b: Point, c: Point, d: Point) -> Option<Point> {
    let (r, s) = (sub(b, a), sub(d, c));
    let det = cross(r, s);
    if det.abs() <= r[0].hypot(r[1]) * s[0].hypot(s[1]) * 1e-12 {
        return None;
    }
    let off = sub(c, a);
    let t = cross(off, s) / det;
    let u = cross(off, r) / det;
    ((-1e-9..=1.0 + 1e-9).contains(&t) && (-1e-9..=1.0 + 1e-9).contains(&u)).then(|| lerp(a, b, t))
}

/// Pé da perpendicular de `from` sobre o elemento, quando cai dentro de um segmento.
pub fn perpendicular_feet(e: &Element, from: Point) -> Vec<Point> {
    let mut out = vec![];
    if e.kind == "circle" {
        let (cx, cy, r) = circle_params(e);
        let d = dist([cx, cy], from);
        if d > EPS {
            out.push([cx + (from[0] - cx) / d * r, cy + (from[1] - cy) / d * r]);
        }
        return out;
    }
    for (a, b) in boundary_segments(e) {
        if dist(a, b) < EPS {
            continue;
        }
        let t = projection(a, b, from);
        if (0.0..=1.0).contains(&t) {
            out.push(lerp(a, b, t));
        }
    }
    out
}

// ------------------------------------------------------------------ transformações

/// Aplica uma transformação afim a um elemento. `angle_of` recebe a rotação atual (graus) e
/// devolve a nova, para símbolos e textos. Retângulos e ambientes só aceitam resultados
/// alinhados aos eixos; um retângulo girado vira polilinha fechada. Devolve false se o
/// elemento não pode seguir a transformação (ambiente ou elipse girados).
pub fn transform(e: &mut Element, f: &dyn Fn(Point) -> Point, angle_of: &dyn Fn(f64) -> f64) -> bool {
    match e.kind.as_str() {
        "room" | "rect" | "ellipse" => {
            let corners = rect_corners(e);
            let moved: Vec<Point> = corners.iter().map(|&p| f(p)).collect();
            let aligned = (0..4).all(|i| {
                let (p, q) = (moved[i], moved[(i + 1) % 4]);
                (p[0] - q[0]).abs() < 1e-9 || (p[1] - q[1]).abs() < 1e-9
            });
            if aligned {
                e.points = vec![moved[0], moved[2]];
                normalize_box(e);
            } else if e.kind == "rect" {
                e.kind = "polyline".into();
                e.points = moved;
                e.props.insert("closed".into(), Value::from(true));
            } else {
                return false;
            }
        }
        "circle" => {
            let c = f(e.points[0]);
            let r = circle_params(e).2;
            // A escala uniforme muda o raio; o ponto do raio é refeito à direita do centro.
            let probe = f([e.points[0][0] + r, e.points[0][1]]);
            e.points = vec![c, [c[0] + dist(c, probe), c[1]]];
        }
        _ => {
            for p in e.points.iter_mut() {
                *p = f(*p);
            }
            if e.points.len() == 1 || e.kind == "text" {
                let r = angle_of(e.rotation()).rem_euclid(360.0);
                let r = if (r - r.round()).abs() < 1e-9 { r.round() % 360.0 } else { r };
                let v = if r.fract() == 0.0 { Value::from(r as i64) } else { Value::from(r) };
                e.props.insert("rotation".into(), v);
            }
        }
    }
    true
}

fn rect_corners(e: &Element) -> [Point; 4] {
    let (a, b) = (e.points[0], e.points[1]);
    [[a[0], a[1]], [b[0], a[1]], [b[0], b[1]], [a[0], b[1]]]
}

fn normalize_box(e: &mut Element) {
    let (a, b) = (e.points[0], e.points[1]);
    e.points = vec![[a[0].min(b[0]), a[1].min(b[1])], [a[0].max(b[0]), a[1].max(b[1])]];
}

pub fn rotate_fn(center: Point, degrees: f64) -> impl Fn(Point) -> Point {
    let (s, c) = degrees.to_radians().sin_cos();
    move |p: Point| {
        let (dx, dy) = (p[0] - center[0], p[1] - center[1]);
        [center[0] + dx * c - dy * s, center[1] + dx * s + dy * c]
    }
}

/// Espelha sobre a reta a→b. Símbolos e textos recebem a rotação refletida.
pub fn mirror(e: &mut Element, a: Point, b: Point) -> bool {
    let d = sub(b, a);
    let len2 = d[0] * d[0] + d[1] * d[1];
    if len2 < EPS {
        return false;
    }
    let axis = d[1].atan2(d[0]).to_degrees();
    let f = move |p: Point| {
        let t = ((p[0] - a[0]) * d[0] + (p[1] - a[1]) * d[1]) / len2;
        let foot = [a[0] + t * d[0], a[1] + t * d[1]];
        [2.0 * foot[0] - p[0], 2.0 * foot[1] - p[1]]
    };
    let ok = transform(e, &f, &|r| 2.0 * axis - r);
    // Espelhar inverte o sentido do arco; os três pontos continuam definindo o mesmo arco.
    ok
}

/// Escala uniforme a partir de `base`.
pub fn scale(e: &mut Element, base: Point, factor: f64) -> bool {
    if !(factor.is_finite() && factor > 0.0) {
        return false;
    }
    let f = move |p: Point| [base[0] + (p[0] - base[0]) * factor, base[1] + (p[1] - base[1]) * factor];
    transform(e, &f, &|r| r)
}

pub fn rotate(e: &mut Element, center: Point, degrees: f64) -> bool {
    let f = rotate_fn(center, degrees);
    transform(e, &f, &|r| r + degrees)
}

pub fn translate(e: &mut Element, dx: f64, dy: f64) {
    for p in e.points.iter_mut() {
        *p = [p[0] + dx, p[1] + dy];
    }
}

/// Cópias em linhas e colunas (a original é a da posição 0,0).
pub fn array_rect(elements: &[Element], rows: usize, cols: usize, dx: f64, dy: f64) -> Vec<Element> {
    let mut out = vec![];
    for r in 0..rows {
        for c in 0..cols {
            if r == 0 && c == 0 {
                continue;
            }
            for e in elements {
                let mut n = e.clone();
                n.id = new_id();
                translate(&mut n, c as f64 * dx, r as f64 * dy);
                out.push(n);
            }
        }
    }
    out
}

/// Cópias ao redor de `center`: `count` itens no total, espalhados por `angle` graus
/// (360 fecha o círculo sem repetir a primeira posição).
pub fn array_polar(elements: &[Element], center: Point, count: usize, angle: f64) -> Vec<Element> {
    let step = if (angle.abs() - 360.0).abs() < 1e-9 { angle / count as f64 } else { angle / (count.max(2) - 1) as f64 };
    let mut out = vec![];
    for i in 1..count {
        for e in elements {
            let mut n = e.clone();
            n.id = new_id();
            if rotate(&mut n, center, step * i as f64) {
                out.push(n);
            }
        }
    }
    out
}

// ------------------------------------------------------------------ deslocar paralelo

/// Cópia paralela a `distance` metros, do lado de `side`. None se a forma degenerar.
pub fn offset(e: &Element, distance: f64, side: Point) -> Option<Element> {
    if !(distance.is_finite() && distance > 0.0) {
        return None;
    }
    let mut n = e.clone();
    n.id = new_id();
    match e.kind.as_str() {
        "circle" => {
            let (cx, cy, r) = circle_params(e);
            let nr = if dist([cx, cy], side) > r { r + distance } else { r - distance };
            if nr <= 1e-6 {
                return None;
            }
            n.points = vec![[cx, cy], [cx + nr, cy]];
        }
        "arc" => {
            let (cx, cy, r, ..) = arc_params(&e.points)?;
            let nr = if dist([cx, cy], side) > r { r + distance } else { r - distance };
            if nr <= 1e-6 {
                return None;
            }
            n.points = e.points.iter().map(|p| [cx + (p[0] - cx) * nr / r, cy + (p[1] - cy) * nr / r]).collect();
        }
        "room" | "rect" | "ellipse" => {
            let (x0, y0) = (e.points[0][0].min(e.points[1][0]), e.points[0][1].min(e.points[1][1]));
            let (x1, y1) = (e.points[0][0].max(e.points[1][0]), e.points[0][1].max(e.points[1][1]));
            let inside = if e.kind == "ellipse" {
                let (cx, cy, rx, ry) = ellipse_params(e);
                ((side[0] - cx) / rx).powi(2) + ((side[1] - cy) / ry).powi(2) < 1.0
            } else {
                side[0] > x0 && side[0] < x1 && side[1] > y0 && side[1] < y1
            };
            let d = if inside { -distance } else { distance };
            if x1 - x0 + 2.0 * d <= 1e-6 || y1 - y0 + 2.0 * d <= 1e-6 {
                return None;
            }
            n.points = vec![[x0 - d, y0 - d], [x1 + d, y1 + d]];
        }
        "polyline" => {
            n.points = offset_polyline(&e.points, e.bool_prop("closed"), distance, side)?;
        }
        k if is_line_kind(k) && e.points.len() >= 2 => {
            n.points = offset_polyline(&e.points, false, distance, side)?;
        }
        _ => return None,
    }
    geom::valid(&n.kind, &n.points).then_some(n)
}

fn offset_polyline(pts: &[Point], closed: bool, distance: f64, side: Point) -> Option<Vec<Point>> {
    if pts.len() < 2 {
        return None;
    }
    // Lado: o do segmento mais próximo do clique.
    let mut nearest = (f64::MAX, 1.0);
    let n = pts.len();
    let segs = if closed { n } else { n - 1 };
    for i in 0..segs {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let dd = geom::segment_distance(side, a, b);
        if dd < nearest.0 {
            nearest = (dd, cross(sub(b, a), sub(side, a)).signum());
        }
    }
    let sign = if nearest.1 == 0.0 { 1.0 } else { nearest.1 };
    let lines: Vec<(Point, Point)> = (0..segs)
        .filter_map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % n]);
            let l = dist(a, b);
            if l < EPS {
                return None;
            }
            // Normal à esquerda de a→b (cross > 0) multiplicada pelo lado escolhido.
            let nv = [-(b[1] - a[1]) / l * sign * distance, (b[0] - a[0]) / l * sign * distance];
            Some(([a[0] + nv[0], a[1] + nv[1]], [b[0] + nv[0], b[1] + nv[1]]))
        })
        .collect();
    if lines.is_empty() {
        return None;
    }
    let join = |l1: (Point, Point), l2: (Point, Point)| -> Point {
        let (r, s) = (sub(l1.1, l1.0), sub(l2.1, l2.0));
        let det = cross(r, s);
        if det.abs() < 1e-12 {
            return l1.1;
        }
        let t = cross(sub(l2.0, l1.0), s) / det;
        lerp(l1.0, l1.1, t)
    };
    let mut out = vec![];
    if closed {
        for i in 0..lines.len() {
            let prev = lines[(i + lines.len() - 1) % lines.len()];
            out.push(join(prev, lines[i]));
        }
    } else {
        out.push(lines[0].0);
        for w in lines.windows(2) {
            out.push(join(w[0], w[1]));
        }
        out.push(lines[lines.len() - 1].1);
    }
    Some(out)
}

// ------------------------------------------------------------------ concordar, quebrar, explodir

/// CONCORDAR (raio) ou CHANFRAR entre dois segmentos, do lado dos cliques.
/// Devolve os novos pontos dos dois e, com distância > 0 em linhas auxiliares, o arco ou o chanfro.
pub fn fillet(
    first: &Element,
    second: &Element,
    distance: f64,
    click1: Point,
    click2: Point,
    chamfer: bool,
) -> Result<([Point; 2], [Point; 2], Option<Element>), String> {
    if !is_segment(first) || !is_segment(second) {
        return Err("Escolha dois segmentos retos (linha, parede, tronco ou ramal).".into());
    }
    if !(distance.is_finite() && distance >= 0.0) {
        return Err("A distância não pode ser negativa.".into());
    }
    let ([x1, y1], [x2, y2]) = (first.points[0], first.points[1]);
    let ([x3, y3], [x4, y4]) = (second.points[0], second.points[1]);
    let den = (x1 - x2) * (y3 - y4) - (y1 - y2) * (x3 - x4);
    if den.abs() < 1e-12 * 1f64.max(dist(first.points[0], first.points[1]) * dist(second.points[0], second.points[1])) {
        return Err("Os segmentos são paralelos e não formam canto.".into());
    }
    let t = ((x1 - x3) * (y3 - y4) - (y1 - y3) * (x3 - x4)) / den;
    let corner = [x1 + t * (x2 - x1), y1 + t * (y2 - y1)];
    let direction = |e: &Element, click: Point| -> (Point, usize) {
        let (a, b) = (e.points[0], e.points[1]);
        let l = dist(a, b);
        let u = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        let keep_b = (click[0] - corner[0]) * u[0] + (click[1] - corner[1]) * u[1] >= 0.0;
        if keep_b { (u, 1) } else { ([-u[0], -u[1]], 0) }
    };
    let (u1, end1) = direction(first, click1);
    let (u2, end2) = direction(second, click2);
    let theta = (u1[0] * u2[0] + u1[1] * u2[1]).clamp(-1.0, 1.0).acos();
    if !(1e-6..=std::f64::consts::PI - 1e-6).contains(&theta) {
        return Err("Os segmentos são paralelos e não formam canto.".into());
    }
    let curve = distance > 0.0 && first.kind == "line" && second.kind == "line";
    let d = if !curve { 0.0 } else if chamfer { distance } else { distance / (theta / 2.0).tan() };
    let t1 = [corner[0] + u1[0] * d, corner[1] + u1[1] * d];
    let t2 = [corner[0] + u2[0] * d, corner[1] + u2[1] * d];
    let mut result = vec![];
    for (e, end, tangent) in [(first, end1, t1), (second, end2, t2)] {
        let far = e.points[end];
        if dist(far, tangent) < EPS || (far[0] - tangent[0]) * (far[0] - corner[0]) + (far[1] - tangent[1]) * (far[1] - corner[1]) < 0.0 {
            return Err("Um dos segmentos é curto demais para essa distância.".into());
        }
        let mut p = [e.points[0], e.points[1]];
        p[1 - end] = tangent;
        result.push(p);
    }
    let extra = if curve {
        let style: Props = first.props.iter().filter(|(k, _)| matches!(k.as_str(), "color" | "linetype" | "lineweight")).map(|(k, v)| (k.clone(), v.clone())).collect();
        let mut props = style;
        props.insert("label".into(), Value::from(""));
        if chamfer {
            Some(Element::new("line", &first.layer, vec![t1, t2], props))
        } else {
            let bis = [u1[0] + u2[0], u1[1] + u2[1]];
            let norm = bis[0].hypot(bis[1]);
            let k = distance / (theta / 2.0).sin() / norm;
            let center = [corner[0] + bis[0] * k, corner[1] + bis[1] * k];
            let away = sub(corner, center);
            let s = distance / away[0].hypot(away[1]);
            let middle = [center[0] + away[0] * s, center[1] + away[1] * s];
            Some(Element::new("arc", &first.layer, vec![t1, middle, t2], props))
        }
    } else {
        None
    };
    Ok((result[0], result[1], extra))
}

/// Divide o segmento no ponto (projetado sobre ele). None se o ponto cai numa ponta.
pub fn break_at(e: &Element, p: Point) -> Option<(Element, Element)> {
    if !is_segment(e) {
        return None;
    }
    let (a, b) = (e.points[0], e.points[1]);
    let t = projection(a, b, p);
    let eps = 1e-6 / dist(a, b);
    if t <= eps || t >= 1.0 - eps {
        return None;
    }
    let m = lerp(a, b, t);
    let mut first = e.clone();
    first.points = vec![a, m];
    let mut second = e.clone();
    second.id = new_id();
    second.points = vec![m, b];
    Some((first, second))
}

/// Polilinhas, retângulos e ambientes viram linhas soltas (paredes, no caso dos ambientes).
pub fn explode(e: &Element) -> Option<Vec<Element>> {
    let (pts, closed) = match e.kind.as_str() {
        "polyline" => (e.points.clone(), e.bool_prop("closed")),
        "rect" | "room" => (rect_corners(e).to_vec(), true),
        _ => return None,
    };
    if pts.len() < 2 {
        return None;
    }
    let kind = if e.kind == "room" { "wall" } else { "line" };
    let mut props: Props = e.props.iter().filter(|(k, _)| matches!(k.as_str(), "color" | "linetype" | "lineweight")).map(|(k, v)| (k.clone(), v.clone())).collect();
    if kind == "wall" {
        props.remove("linetype");
        props.remove("lineweight");
    }
    props.insert("label".into(), Value::from(""));
    let n = pts.len();
    let segs = if closed && n > 2 { n } else { n - 1 };
    let layer = if kind == "wall" { "building" } else { e.layer.as_str() };
    let out: Vec<Element> = (0..segs)
        .map(|i| (pts[i], pts[(i + 1) % n]))
        .filter(|(a, b)| dist(*a, *b) > EPS)
        .map(|(a, b)| Element::new(kind, layer, vec![a, b], props.clone()))
        .collect();
    (!out.is_empty()).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(a: Point, b: Point) -> Element {
        Element::new("line", "annotations", vec![a, b], Props::new())
    }

    #[test]
    fn trims_and_extends() {
        let bounds = vec![([2.0, -1.0], [2.0, 1.0]), ([6.0, -1.0], [6.0, 1.0])];
        assert_eq!(
            trim_segment([0.0, 0.0], [10.0, 0.0], &bounds, [4.0, 0.0]),
            Trim::Pieces(vec![[[0.0, 0.0], [2.0, 0.0]], [[6.0, 0.0], [10.0, 0.0]]])
        );
        assert_eq!(trim_segment([0.0, 0.0], [10.0, 0.0], &bounds, [8.0, 0.0]), Trim::Pieces(vec![[[0.0, 0.0], [6.0, 0.0]]]));
        assert_eq!(trim_segment([0.0, 5.0], [10.0, 5.0], &bounds, [8.0, 5.0]), Trim::Whole);
        let ext = extend_segment([3.0, 0.0], [4.0, 0.0], &bounds, [3.9, 0.0]).unwrap();
        assert_eq!(ext, [[3.0, 0.0], [6.0, 0.0]]);
        let ext = extend_segment([3.0, 0.0], [4.0, 0.0], &bounds, [3.1, 0.0]).unwrap();
        assert_eq!(ext, [[2.0, 0.0], [4.0, 0.0]]);
    }

    #[test]
    fn offsets_mirrors_and_arrays() {
        let l = line([0.0, 0.0], [10.0, 0.0]);
        let o = offset(&l, 2.0, [5.0, 3.0]).unwrap();
        assert_eq!(o.points, vec![[0.0, 2.0], [10.0, 2.0]]);
        let o = offset(&l, 2.0, [5.0, -3.0]).unwrap();
        assert_eq!(o.points, vec![[0.0, -2.0], [10.0, -2.0]]);
        let mut pl = Element::new("polyline", "annotations", vec![[0.0, 0.0], [4.0, 0.0], [4.0, 4.0]], Props::new());
        pl.props.insert("label".into(), Value::from(""));
        let o = offset(&pl, 1.0, [1.0, 1.0]).unwrap();
        assert_eq!(o.points, vec![[0.0, 1.0], [3.0, 1.0], [3.0, 4.0]]);

        let mut sym = Element::new("valve", "equipment", vec![[1.0, 0.0]], Props::new());
        sym.props.insert("rotation".into(), Value::from(0));
        assert!(mirror(&mut sym, [0.0, 0.0], [0.0, 1.0]));
        assert_eq!(sym.points, vec![[-1.0, 0.0]]);
        assert_eq!(sym.rotation(), 180.0);

        let copies = array_rect(&[l.clone()], 2, 3, 12.0, 5.0);
        assert_eq!(copies.len(), 5);
        let polar = array_polar(&[sym.clone()], [0.0, 0.0], 4, 360.0);
        assert_eq!(polar.len(), 3);
        assert!((polar[0].points[0][1] + 1.0).abs() < 1e-9);

        let mut r = Element::new("rect", "building", vec![[0.0, 0.0], [2.0, 1.0]], Props::new());
        assert!(rotate(&mut r, [0.0, 0.0], 45.0));
        assert_eq!(r.kind, "polyline");
        let mut c = Element::new("circle", "building", vec![[0.0, 0.0], [1.0, 0.0]], Props::new());
        assert!(scale(&mut c, [0.0, 0.0], 3.0));
        assert_eq!(c.points, vec![[0.0, 0.0], [3.0, 0.0]]);
    }

    #[test]
    fn fillets_breaks_explodes() {
        let a = line([0.0, 0.0], [4.0, 0.0]);
        let b = line([5.0, 1.0], [5.0, 5.0]);
        let (p1, p2, extra) = fillet(&a, &b, 0.0, [1.0, 0.0], [5.0, 4.0], false).unwrap();
        assert_eq!(p1, [[0.0, 0.0], [5.0, 0.0]]);
        assert_eq!(p2, [[5.0, 0.0], [5.0, 5.0]]);
        assert!(extra.is_none());
        let (_, _, arc) = fillet(&a, &b, 1.0, [1.0, 0.0], [5.0, 4.0], false).unwrap();
        assert_eq!(arc.unwrap().kind, "arc");
        let (x, y) = break_at(&a, [1.0, 0.3]).unwrap();
        assert_eq!(x.points[1], [1.0, 0.0]);
        assert_eq!(y.points[0], [1.0, 0.0]);
        let r = Element::new("room", "building", vec![[0.0, 0.0], [3.0, 2.0]], Props::new());
        let walls = explode(&r).unwrap();
        assert_eq!(walls.len(), 4);
        assert!(walls.iter().all(|w| w.kind == "wall"));
        let pts = intersections(&a, &line([2.0, -1.0], [2.0, 1.0]));
        assert_eq!(pts, vec![[2.0, 0.0]]);
    }
}
