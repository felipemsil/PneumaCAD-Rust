//! Leitura de arquivos DXF (ASCII) sem bibliotecas externas: linhas, polilinhas (com arcos por
//! bulge), círculos, arcos, elipses, splines, textos e blocos (INSERT, até 16 níveis). Segue as
//! regras de imports.py da versão em Python: unidade pelo $INSUNITS, eixo Y invertido para a tela,
//! camadas desligadas ou congeladas ficam de fora, referências externas não são abertas.
//! Diferente do Python, linhas e curvas entram como linhas auxiliares, polilinhas, círculos e arcos
//! (não como paredes soltas), na camada Planta baixa.
use crate::model::{Element, Point, Project, Props, MAX_ELEMENTS};
use serde_json::Value;
use std::collections::{BTreeMap, HashMap};
use std::f64::consts::{PI, TAU};
use std::path::Path;

pub const MAX_FILE_BYTES: u64 = 60 * 1024 * 1024;
const MAX_SCANNED: usize = 400_000;
const MAX_DEPTH: usize = 16;

pub const UNITS: [(&str, &str, f64); 5] = [("m", "metros", 1.0), ("cm", "centímetros", 0.01), ("mm", "milímetros", 0.001), ("in", "polegadas", 0.0254), ("ft", "pés", 0.3048)];

pub fn unit_factor(unit: &str) -> Option<f64> {
    UNITS.iter().find(|(u, _, _)| *u == unit).map(|(_, _, f)| *f)
}

fn unit_from_insunits(code: i64) -> Option<&'static str> {
    match code {
        1 => Some("in"),
        2 => Some("ft"),
        4 => Some("mm"),
        5 => Some("cm"),
        6 => Some("m"),
        _ => None,
    }
}

/// Geometria já no sistema do DXF (sem unidade e sem inversão de Y).
#[derive(Clone, Debug, PartialEq)]
pub enum Geo {
    Poly { points: Vec<Point>, closed: bool },
    Circle { center: Point, radius: f64 },
    /// Início, ponto do meio e fim.
    Arc([Point; 3]),
    Text { at: Point, text: String, height: f64, rotation: f64 },
}

#[derive(Clone, Debug)]
pub struct Shape {
    pub geo: Geo,
    pub layer: String,
    pub color: Option<[u8; 3]>,
    pub dxf_type: &'static str,
}

#[derive(Debug, Default)]
pub struct Drawing {
    /// Unidade declarada no cabeçalho ($INSUNITS), se houver.
    pub units: Option<&'static str>,
    pub shapes: Vec<Shape>,
    pub skipped: BTreeMap<String, usize>,
    pub curved: bool,
    pub nonplanar: bool,
    /// (x0, y0, x1, y1) no sistema do DXF.
    pub extents: Option<[f64; 4]>,
}

impl Drawing {
    /// Unidade sugerida: a do cabeçalho ou, sem ela, um palpite pelo tamanho do desenho.
    pub fn guess_units(&self) -> &'static str {
        if let Some(u) = self.units {
            return u;
        }
        match self.extents {
            Some([x0, y0, x1, y1]) if (x1 - x0).max(y1 - y0) > 2_000.0 => "mm",
            Some([x0, y0, x1, y1]) if (x1 - x0).max(y1 - y0) > 400.0 => "cm",
            _ => "m",
        }
    }
}

// ------------------------------------------------------------------ leitura dos pares

#[derive(Clone, Debug)]
struct Pair {
    code: i32,
    value: String,
}

fn decode(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(s) => s.to_string(),
        // DXF antigos vêm na página de código do Windows: cada byte vira o caractere Latin-1.
        Err(_) => bytes.iter().map(|&b| b as char).collect(),
    }
}

fn pairs(text: &str) -> Result<Vec<Pair>, String> {
    let mut lines = text.lines();
    let mut out = vec![];
    while let Some(code) = lines.next() {
        let code = code.trim();
        if code.is_empty() {
            continue;
        }
        let Ok(code) = code.parse::<i32>() else {
            return Err("O arquivo não parece um DXF em texto (ASCII). Salve-o como DXF ASCII e tente de novo.".into());
        };
        let value = lines.next().unwrap_or("").trim_end_matches('\r').to_string();
        out.push(Pair { code, value: if (0..10).contains(&code) || code == 100 { value.trim().to_string() } else { value } });
    }
    Ok(out)
}

#[derive(Clone, Debug, Default)]
struct Entity {
    kind: String,
    codes: Vec<(i32, String)>,
    /// VERTEX de POLYLINE ou ATTRIB de INSERT.
    children: Vec<Entity>,
}

impl Entity {
    fn get(&self, code: i32) -> Option<&str> {
        self.codes.iter().find(|(c, _)| *c == code).map(|(_, v)| v.as_str())
    }
    fn num(&self, code: i32) -> Option<f64> {
        self.get(code).and_then(|v| v.trim().parse::<f64>().ok()).filter(|v| v.is_finite())
    }
    fn num_or(&self, code: i32, default: f64) -> f64 {
        self.num(code).unwrap_or(default)
    }
    fn int(&self, code: i32) -> i64 {
        self.get(code).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(0)
    }
    fn all(&self, code: i32) -> impl Iterator<Item = f64> + '_ {
        self.codes.iter().filter(move |(c, _)| *c == code).filter_map(|(_, v)| v.trim().parse::<f64>().ok())
    }
    fn point(&self, x: i32) -> Point {
        [self.num_or(x, 0.0), self.num_or(x + 10, 0.0)]
    }
    fn layer(&self) -> &str {
        self.get(8).unwrap_or("0")
    }
}

/// Agrupa os pares em entidades (cada uma começa no código 0).
fn entities(pairs: &[Pair]) -> Vec<Entity> {
    let mut out: Vec<Entity> = vec![];
    for p in pairs {
        if p.code == 0 {
            out.push(Entity { kind: p.value.to_uppercase(), ..Default::default() });
        } else if let Some(e) = out.last_mut() {
            e.codes.push((p.code, p.value.clone()));
        }
    }
    // POLYLINE + VERTEX... + SEQEND e INSERT + ATTRIB... + SEQEND viram uma entidade só.
    let mut merged: Vec<Entity> = vec![];
    let mut open = false;
    for e in out {
        if open {
            match e.kind.as_str() {
                "VERTEX" | "ATTRIB" => {
                    merged.last_mut().unwrap().children.push(e);
                    continue;
                }
                "SEQEND" => {
                    open = false;
                    continue;
                }
                _ => open = false,
            }
        }
        if e.kind == "POLYLINE" || (e.kind == "INSERT" && e.int(66) == 1) {
            open = true;
        }
        merged.push(e);
    }
    merged
}

struct Layer {
    hidden: bool,
    color: Option<[u8; 3]>,
}

struct Block {
    base: Point,
    xref: bool,
    entities: Vec<Entity>,
}

// ------------------------------------------------------------------ transformações

#[derive(Clone, Copy, Debug)]
struct Affine {
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
}

impl Affine {
    const ID: Affine = Affine { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: 0.0, f: 0.0 };

    fn apply(&self, p: Point) -> Point {
        [self.a * p[0] + self.b * p[1] + self.e, self.c * p[0] + self.d * p[1] + self.f]
    }
    fn vector(&self, v: Point) -> Point {
        [self.a * v[0] + self.b * v[1], self.c * v[0] + self.d * v[1]]
    }
    /// self ∘ inner
    fn then(&self, inner: &Affine) -> Affine {
        Affine {
            a: self.a * inner.a + self.b * inner.c,
            b: self.a * inner.b + self.b * inner.d,
            c: self.c * inner.a + self.d * inner.c,
            d: self.c * inner.b + self.d * inner.d,
            e: self.a * inner.e + self.b * inner.f + self.e,
            f: self.c * inner.e + self.d * inner.f + self.f,
        }
    }
    fn translate(x: f64, y: f64) -> Affine {
        Affine { e: x, f: y, ..Affine::ID }
    }
    fn rotate(deg: f64) -> Affine {
        let (s, c) = deg.to_radians().sin_cos();
        Affine { a: c, b: -s, c: s, d: c, e: 0.0, f: 0.0 }
    }
    fn scale(x: f64, y: f64) -> Affine {
        Affine { a: x, d: y, ..Affine::ID }
    }
    /// Escala igual nos dois eixos e sem distorção (permite espelho).
    fn similar(&self) -> bool {
        let (l1, l2) = (self.a.hypot(self.c), self.b.hypot(self.d));
        let dot = self.a * self.b + self.c * self.d;
        (l1 - l2).abs() <= 1e-9 * l1.max(l2).max(1e-12) && dot.abs() <= 1e-9 * (l1 * l2).max(1e-12)
    }
    fn scale_factor(&self) -> f64 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }
}

/// Sistema de coordenadas do objeto (OCS) para extrusão ±Z: com Z negativo o eixo X se inverte.
fn ocs(e: &Entity) -> Affine {
    if e.num_or(230, 1.0) < 0.0 { Affine::scale(-1.0, 1.0) } else { Affine::ID }
}

// ------------------------------------------------------------------ curvas

fn bulge_points(a: Point, b: Point, bulge: f64, out: &mut Vec<Point>) {
    if bulge.abs() < 1e-12 {
        out.push(b);
        return;
    }
    let theta = 4.0 * bulge.atan();
    let chord = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
    if chord < 1e-12 {
        out.push(b);
        return;
    }
    let r = chord / (2.0 * (theta / 2.0).sin().abs());
    let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
    // Distância do centro ao meio da corda, do lado certo pelo sinal do bulge.
    let h = r * (theta / 2.0).cos().abs() * if theta.abs() > PI { -1.0 } else { 1.0 };
    let n = [-(b[1] - a[1]) / chord, (b[0] - a[0]) / chord];
    let s = bulge.signum();
    let center = [mid[0] + n[0] * h * s, mid[1] + n[1] * h * s];
    let a0 = (a[1] - center[1]).atan2(a[0] - center[0]);
    let steps = ((theta.abs() / (PI / 24.0)).ceil() as usize).clamp(2, 96);
    for i in 1..=steps {
        let t = a0 + theta * i as f64 / steps as f64;
        out.push([center[0] + r * t.cos(), center[1] + r * t.sin()]);
    }
    if let Some(last) = out.last_mut() {
        *last = b;
    }
}

fn arc_three(center: Point, r: f64, a0: f64, a1: f64) -> [Point; 3] {
    let mut sweep = (a1 - a0).rem_euclid(TAU);
    if sweep < 1e-12 {
        sweep = TAU;
    }
    let at = |t: f64| [center[0] + r * t.cos(), center[1] + r * t.sin()];
    [at(a0), at(a0 + sweep / 2.0), at(a0 + sweep)]
}

fn sample_arc(center: Point, r: f64, a0: f64, sweep: f64) -> Vec<Point> {
    let n = ((sweep.abs() / (PI / 32.0)).ceil() as usize).clamp(8, 256);
    (0..=n).map(|i| a0 + sweep * i as f64 / n as f64).map(|t| [center[0] + r * t.cos(), center[1] + r * t.sin()]).collect()
}

/// Ponto de uma B-spline (racional se houver pesos) pelo algoritmo de De Boor.
fn spline_points(degree: usize, knots: &[f64], ctrl: &[Point], weights: &[f64]) -> Option<Vec<Point>> {
    let n = ctrl.len();
    if n < 2 || degree == 0 || knots.len() != n + degree + 1 {
        return None;
    }
    let w: Vec<f64> = if weights.len() == n { weights.to_vec() } else { vec![1.0; n] };
    let (t0, t1) = (knots[degree], knots[n]);
    if !(t1 > t0) {
        return None;
    }
    let samples = (n * 8).clamp(16, 2000);
    let mut out = vec![];
    for i in 0..=samples {
        let t = t0 + (t1 - t0) * i as f64 / samples as f64;
        let mut k = degree;
        while k < n - 1 && t >= knots[k + 1] {
            k += 1;
        }
        let mut d: Vec<[f64; 3]> = (0..=degree).map(|j| {
            let p = ctrl[j + k - degree];
            let wj = w[j + k - degree];
            [p[0] * wj, p[1] * wj, wj]
        }).collect();
        for r in 1..=degree {
            for j in (r..=degree).rev() {
                let i0 = j + k - degree;
                let den = knots[i0 + degree + 1 - r] - knots[i0];
                let alpha = if den.abs() < 1e-15 { 0.0 } else { (t - knots[i0]) / den };
                for c in 0..3 {
                    d[j][c] = (1.0 - alpha) * d[j - 1][c] + alpha * d[j][c];
                }
            }
        }
        let q = d[degree];
        if q[2].abs() < 1e-15 {
            return None;
        }
        out.push([q[0] / q[2], q[1] / q[2]]);
    }
    Some(out)
}

// ------------------------------------------------------------------ cores

fn aci(index: i64) -> Option<[u8; 3]> {
    Some(match index.abs() {
        1 => [255, 0, 0],
        2 => [255, 255, 0],
        3 => [0, 255, 0],
        4 => [0, 255, 255],
        5 => [0, 0, 255],
        6 => [255, 0, 255],
        8 => [128, 128, 128],
        9 => [192, 192, 192],
        _ => return None,
    })
}

fn true_color(e: &Entity) -> Option<[u8; 3]> {
    let v = e.get(420)?.trim().parse::<i64>().ok()?;
    Some([((v >> 16) & 255) as u8, ((v >> 8) & 255) as u8, (v & 255) as u8])
}

// ------------------------------------------------------------------ texto

/// Tira os códigos de formatação do MTEXT e troca os símbolos %% do AutoCAD.
pub fn plain_text(raw: &str) -> String {
    let mut out = String::new();
    let mut chars = raw.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => match chars.next() {
                Some('P') | Some('n') => out.push(' '),
                Some('~') => out.push(' '),
                Some('\\') => out.push('\\'),
                Some('{') => out.push('{'),
                Some('}') => out.push('}'),
                Some('U') if chars.peek() == Some(&'+') => {
                    chars.next();
                    let hex: String = (0..4).filter_map(|_| chars.next()).collect();
                    if let Some(ch) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                        out.push(ch);
                    }
                }
                Some('S') => {
                    // Empilhado: a^b ou a/b vira a/b.
                    for ch in chars.by_ref() {
                        if ch == ';' {
                            break;
                        }
                        out.push(if ch == '^' || ch == '#' { '/' } else { ch });
                    }
                }
                Some('L' | 'l' | 'O' | 'o' | 'K' | 'k') => {}
                Some(_) => {
                    for ch in chars.by_ref() {
                        if ch == ';' {
                            break;
                        }
                    }
                }
                None => {}
            },
            '{' | '}' => {}
            '%' if chars.peek() == Some(&'%') => {
                chars.next();
                match chars.next().map(|c| c.to_ascii_lowercase()) {
                    Some('c') => out.push('Ø'),
                    Some('d') => out.push('°'),
                    Some('p') => out.push('±'),
                    Some('%') => out.push('%'),
                    Some(d) if d.is_ascii_digit() => {
                        let mut code = d.to_string();
                        while chars.peek().is_some_and(|c| c.is_ascii_digit()) && code.len() < 3 {
                            code.push(chars.next().unwrap());
                        }
                        if let Some(ch) = code.parse::<u32>().ok().and_then(char::from_u32) {
                            out.push(ch);
                        }
                    }
                    _ => {}
                }
            }
            c => out.push(c),
        }
    }
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

// ------------------------------------------------------------------ leitura

struct Reader<'a> {
    layers: &'a HashMap<String, Layer>,
    blocks: &'a HashMap<String, Block>,
    out: Drawing,
    scanned: usize,
}

impl Reader<'_> {
    fn skip(&mut self, why: impl Into<String>) {
        *self.out.skipped.entry(why.into()).or_insert(0) += 1;
    }

    fn push(&mut self, geo: Geo, layer: &str, color: Option<[u8; 3]>, dxf_type: &'static str) {
        self.out.shapes.push(Shape { geo, layer: layer.to_string(), color, dxf_type });
    }

    fn visit(&mut self, e: &Entity, m: &Affine, parent_layer: Option<&str>, parent_color: Option<[u8; 3]>, depth: usize) -> Result<(), String> {
        self.scanned += 1;
        if self.scanned > MAX_SCANNED {
            return Err(format!("DXF complexo demais: mais de {MAX_SCANNED} entidades visitadas."));
        }
        if depth > MAX_DEPTH {
            return Err("O DXF contém blocos aninhados além do limite de 16 níveis.".into());
        }
        if e.int(67) == 1 && depth == 0 {
            return Ok(()); // espaço Papel
        }
        let mut layer = e.layer().to_string();
        if layer == "0" {
            if let Some(p) = parent_layer {
                layer = p.to_string();
            }
        }
        let info = self.layers.get(&layer);
        if info.is_some_and(|l| l.hidden) {
            self.skip("em camada desligada ou congelada");
            return Ok(());
        }
        let color = match e.get(62).and_then(|v| v.trim().parse::<i64>().ok()) {
            _ if e.get(420).is_some() => true_color(e),
            Some(0) => parent_color,
            Some(256) | None => info.and_then(|l| l.color),
            Some(i) => aci(i),
        };
        if e.num(30).is_some_and(|z| z.abs() > 1e-8) || e.num(31).is_some_and(|z| z.abs() > 1e-8) {
            self.out.nonplanar = true;
        }
        let kind = e.kind.as_str();
        match kind {
            "LINE" => {
                let (a, b) = (m.apply(e.point(10)), m.apply(e.point(11)));
                self.push(Geo::Poly { points: vec![a, b], closed: false }, &layer, color, "LINE");
            }
            "LWPOLYLINE" => {
                let local = ocs(e);
                let mm = m.then(&local);
                // Cada vértice: 10, 20 e, opcionalmente, 42 (bulge) logo depois.
                let mut verts: Vec<(Point, f64)> = vec![];
                let mut x = None;
                for (c, v) in &e.codes {
                    let v: f64 = v.trim().parse().unwrap_or(0.0);
                    match c {
                        10 => x = Some(v),
                        20 => {
                            if let Some(x) = x.take() {
                                verts.push(([x, v], 0.0));
                            }
                        }
                        42 => {
                            if let Some(last) = verts.last_mut() {
                                last.1 = v;
                            }
                        }
                        _ => {}
                    }
                }
                self.polyline(&verts, e.int(70) & 1 == 1, &mm, &layer, color, "LWPOLYLINE");
            }
            "POLYLINE" => {
                let flags = e.int(70);
                if flags & (16 | 64) != 0 {
                    self.skip("POLYLINE de malha 3D");
                    return Ok(());
                }
                let mm = if flags & 8 != 0 { *m } else { m.then(&ocs(e)) };
                let verts: Vec<(Point, f64)> = e
                    .children
                    .iter()
                    .filter(|v| v.kind == "VERTEX" && v.int(70) & 16 == 0)
                    .map(|v| {
                        if v.num(30).is_some_and(|z| z.abs() > 1e-8) {
                            self.out.nonplanar = true;
                        }
                        (v.point(10), v.num_or(42, 0.0))
                    })
                    .collect();
                self.polyline(&verts, flags & 1 == 1, &mm, &layer, color, "POLYLINE");
            }
            "CIRCLE" => {
                let mm = m.then(&ocs(e));
                let (c, r) = (e.point(10), e.num_or(40, 0.0));
                if r <= 0.0 {
                    self.skip("círculo de raio zero");
                    return Ok(());
                }
                if mm.similar() {
                    self.push(Geo::Circle { center: mm.apply(c), radius: r * mm.scale_factor() }, &layer, color, "CIRCLE");
                } else {
                    self.out.curved = true;
                    let pts = sample_arc(c, r, 0.0, TAU).into_iter().map(|p| mm.apply(p)).collect();
                    self.push(Geo::Poly { points: pts, closed: true }, &layer, color, "CIRCLE");
                }
            }
            "ARC" => {
                let mm = m.then(&ocs(e));
                let (c, r) = (e.point(10), e.num_or(40, 0.0));
                if r <= 0.0 {
                    self.skip("arco de raio zero");
                    return Ok(());
                }
                let (a0, a1) = (e.num_or(50, 0.0).to_radians(), e.num_or(51, 360.0).to_radians());
                if mm.similar() {
                    let three = arc_three(c, r, a0, a1).map(|p| mm.apply(p));
                    self.push(Geo::Arc(three), &layer, color, "ARC");
                } else {
                    self.out.curved = true;
                    let mut sweep = (a1 - a0).rem_euclid(TAU);
                    if sweep < 1e-12 {
                        sweep = TAU;
                    }
                    let pts = sample_arc(c, r, a0, sweep).into_iter().map(|p| mm.apply(p)).collect();
                    self.push(Geo::Poly { points: pts, closed: false }, &layer, color, "ARC");
                }
            }
            "ELLIPSE" => {
                self.out.curved = true;
                let c = e.point(10);
                let major = e.point(11);
                let ratio = e.num_or(40, 1.0);
                let (t0, mut t1) = (e.num_or(41, 0.0), e.num_or(42, TAU));
                if t1 <= t0 {
                    t1 += TAU;
                }
                let minor = [-major[1] * ratio, major[0] * ratio];
                let flip = if e.num_or(230, 1.0) < 0.0 { -1.0 } else { 1.0 };
                let full = (t1 - t0 - TAU).abs() < 1e-9;
                let n = (((t1 - t0) / (PI / 36.0)).ceil() as usize).clamp(12, 288);
                let pts: Vec<Point> = (0..=n)
                    .map(|i| t0 + (t1 - t0) * i as f64 / n as f64)
                    .map(|t| {
                        let p = [c[0] + major[0] * t.cos() + minor[0] * t.sin(), c[1] + major[1] * t.cos() + minor[1] * t.sin()];
                        m.apply([p[0] * flip, p[1]])
                    })
                    .collect();
                let pts = if full { pts[..pts.len() - 1].to_vec() } else { pts };
                self.push(Geo::Poly { points: pts, closed: full }, &layer, color, "ELLIPSE");
            }
            "SPLINE" => {
                self.out.curved = true;
                let degree = e.int(71).max(1) as usize;
                let knots: Vec<f64> = e.all(40).collect();
                let weights: Vec<f64> = e.all(41).collect();
                let xs: Vec<f64> = e.all(10).collect();
                let ys: Vec<f64> = e.all(20).collect();
                let ctrl: Vec<Point> = xs.iter().zip(&ys).map(|(x, y)| [*x, *y]).collect();
                let pts = spline_points(degree, &knots, &ctrl, &weights).or_else(|| {
                    // Sem nós válidos: usa os pontos de ajuste, se houver.
                    let fx: Vec<f64> = e.all(11).collect();
                    let fy: Vec<f64> = e.all(21).collect();
                    let fit: Vec<Point> = fx.iter().zip(&fy).map(|(x, y)| [*x, *y]).collect();
                    (fit.len() >= 2).then_some(fit)
                });
                match pts {
                    Some(p) => {
                        let closed = e.int(70) & 1 == 1;
                        let pts = p.into_iter().map(|p| m.apply(p)).collect();
                        self.push(Geo::Poly { points: pts, closed }, &layer, color, "SPLINE");
                    }
                    None => self.skip("SPLINE"),
                }
            }
            "TEXT" | "ATTRIB" | "MTEXT" => {
                if kind == "ATTRIB" && e.int(70) & 1 == 1 {
                    return Ok(()); // atributo invisível
                }
                let raw = if kind == "MTEXT" {
                    let mut t: String = e.codes.iter().filter(|(c, _)| *c == 3).map(|(_, v)| v.as_str()).collect();
                    t.push_str(e.get(1).unwrap_or(""));
                    t
                } else {
                    e.get(1).unwrap_or("").to_string()
                };
                let text = plain_text(&raw);
                if text.trim().is_empty() {
                    return Ok(());
                }
                let (local, at) = if kind == "MTEXT" {
                    (Affine::ID, e.point(10))
                } else {
                    let aligned = e.int(72) != 0 || e.int(if kind == "TEXT" { 73 } else { 74 }) != 0;
                    (ocs(e), if aligned && e.get(11).is_some() { e.point(11) } else { e.point(10) })
                };
                let mm = m.then(&local);
                let angle = if kind == "MTEXT" && e.get(11).is_some() {
                    let d = e.point(11);
                    d[1].atan2(d[0])
                } else {
                    e.num_or(50, 0.0).to_radians()
                };
                let dir = mm.vector([angle.cos(), angle.sin()]);
                let mut text: String = text;
                if text.chars().count() > 500 {
                    text = text.chars().take(497).collect::<String>() + "...";
                    self.skip("texto cortado em 500 caracteres");
                }
                let height = e.num_or(40, 0.0).abs() * mm.scale_factor();
                self.push(
                    Geo::Text { at: mm.apply(at), text, height, rotation: dir[1].atan2(dir[0]).to_degrees() },
                    &layer,
                    color,
                    if kind == "MTEXT" { "MTEXT" } else if kind == "TEXT" { "TEXT" } else { "ATTRIB" },
                );
            }
            "INSERT" => {
                let name = e.get(2).unwrap_or("").to_string();
                let Some(block) = self.blocks.get(&name) else {
                    self.skip("bloco ausente");
                    return Ok(());
                };
                if block.xref {
                    self.skip("referência externa (XREF)");
                    return Ok(());
                }
                let (sx, sy) = (e.num_or(41, 1.0), e.num_or(42, 1.0));
                let rot = e.num_or(50, 0.0);
                let (cols, rows) = (e.int(70).max(1), e.int(71).max(1));
                let (cs, rs) = (e.num_or(44, 0.0), e.num_or(45, 0.0));
                if cols * rows > 10_000 {
                    return Err("Um bloco em matriz (MINSERT) tem cópias demais.".into());
                }
                let at = e.point(10);
                let local = ocs(e);
                for r in 0..rows {
                    for c in 0..cols {
                        let place = Affine::translate(at[0], at[1])
                            .then(&Affine::rotate(rot))
                            .then(&Affine::translate(c as f64 * cs, r as f64 * rs))
                            .then(&Affine::scale(sx, sy))
                            .then(&Affine::translate(-block.base[0], -block.base[1]));
                        let mm = m.then(&local).then(&place);
                        for child in &block.entities {
                            if child.kind == "ATTDEF" {
                                continue;
                            }
                            self.visit(child, &mm, Some(&layer), color, depth + 1)?;
                        }
                    }
                }
                for attrib in &e.children {
                    // Atributos já estão no sistema do desenho; só seguem a transformação do pai.
                    self.visit(attrib, m, Some(&layer), color, depth + 1)?;
                }
            }
            "VIEWPORT" | "SEQEND" | "ATTDEF" => {}
            other => self.skip(other.to_string()),
        }
        Ok(())
    }

    fn polyline(&mut self, verts: &[(Point, f64)], closed: bool, m: &Affine, layer: &str, color: Option<[u8; 3]>, kind: &'static str) {
        if verts.len() < 2 {
            self.skip(format!("{kind} sem vértices"));
            return;
        }
        let mut pts = vec![verts[0].0];
        let n = verts.len();
        let segs = if closed { n } else { n - 1 };
        for i in 0..segs {
            let (a, bulge) = verts[i];
            let b = verts[(i + 1) % n].0;
            if bulge.abs() > 1e-12 {
                self.out.curved = true;
            }
            bulge_points(a, b, bulge, &mut pts);
        }
        if closed && pts.len() > 1 {
            pts.pop(); // o último repete o primeiro
        }
        let pts = pts.into_iter().map(|p| m.apply(p)).collect();
        self.push(Geo::Poly { points: pts, closed }, layer, color, kind);
    }
}

/// Lê o DXF e devolve a geometria no sistema do próprio arquivo.
pub fn read(path: &Path) -> Result<Drawing, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Não foi possível abrir o DXF: {e}"))?;
    if meta.len() > MAX_FILE_BYTES {
        return Err(format!("O DXF passa de {} MB. Reduza a planta antes de importar.", MAX_FILE_BYTES / 1024 / 1024));
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Não foi possível ler o DXF: {e}"))?;
    parse(&bytes)
}

pub fn parse(bytes: &[u8]) -> Result<Drawing, String> {
    if bytes.starts_with(b"AutoCAD Binary DXF") {
        return Err("Este é um DXF binário. Salve-o como DXF ASCII (texto) e tente de novo.".into());
    }
    if bytes.starts_with(b"AC10") {
        return Err("Este arquivo é um DWG. Salve-o como DXF no seu programa de CAD e tente de novo.".into());
    }
    let text = decode(bytes);
    let pairs = pairs(&text)?;
    // Seções
    let mut sections: HashMap<String, Vec<Pair>> = HashMap::new();
    let mut i = 0;
    while i < pairs.len() {
        if pairs[i].code == 0 && pairs[i].value == "SECTION" && i + 1 < pairs.len() && pairs[i + 1].code == 2 {
            let name = pairs[i + 1].value.to_uppercase();
            let start = i + 2;
            let mut j = start;
            while j < pairs.len() && !(pairs[j].code == 0 && pairs[j].value == "ENDSEC") {
                j += 1;
            }
            sections.insert(name, pairs[start..j].to_vec());
            i = j + 1;
        } else {
            i += 1;
        }
    }
    if !sections.contains_key("ENTITIES") {
        return Err("O arquivo não tem a seção de entidades de um DXF.".into());
    }
    let mut drawing = Drawing::default();
    // Cabeçalho: unidades e extensão.
    if let Some(h) = sections.get("HEADER") {
        let mut var = String::new();
        let (mut min, mut max) = (None::<Point>, None::<Point>);
        let mut tmp = [0.0f64; 2];
        for p in h {
            match p.code {
                9 => var = p.value.clone(),
                70 if var == "$INSUNITS" => drawing.units = p.value.trim().parse::<i64>().ok().and_then(unit_from_insunits),
                10 | 20 if var == "$EXTMIN" || var == "$EXTMAX" => {
                    let v = p.value.trim().parse::<f64>().unwrap_or(0.0);
                    if p.code == 10 {
                        tmp[0] = v;
                    } else {
                        tmp[1] = v;
                        if var == "$EXTMIN" {
                            min = Some(tmp);
                        } else {
                            max = Some(tmp);
                        }
                    }
                }
                _ => {}
            }
        }
        if let (Some(a), Some(b)) = (min, max) {
            if b[0] >= a[0] && b[1] >= a[1] && (b[0] - a[0]).abs() < 1e20 {
                drawing.extents = Some([a[0], a[1], b[0], b[1]]);
            }
        }
    }
    // Camadas
    let mut layers = HashMap::new();
    if let Some(t) = sections.get("TABLES") {
        for e in entities(t).into_iter().filter(|e| e.kind == "LAYER") {
            let Some(name) = e.get(2) else { continue };
            let color = e.get(62).and_then(|v| v.trim().parse::<i64>().ok()).unwrap_or(7);
            let hidden = color < 0 || e.int(70) & 1 == 1;
            let c = true_color(&e).or_else(|| aci(color));
            layers.insert(name.to_string(), Layer { hidden, color: c });
        }
    }
    // Blocos
    let mut blocks = HashMap::new();
    if let Some(b) = sections.get("BLOCKS") {
        let mut current: Option<(String, Block)> = None;
        for e in entities(b) {
            match e.kind.as_str() {
                "BLOCK" => {
                    let flags = e.int(70);
                    current = Some((
                        e.get(2).unwrap_or("").to_string(),
                        Block { base: e.point(10), xref: flags & (4 | 8) != 0, entities: vec![] },
                    ));
                }
                "ENDBLK" => {
                    if let Some((name, block)) = current.take() {
                        blocks.insert(name, block);
                    }
                }
                _ => {
                    if let Some((_, block)) = current.as_mut() {
                        block.entities.push(e);
                    }
                }
            }
        }
    }
    let mut reader = Reader { layers: &layers, blocks: &blocks, out: drawing, scanned: 0 };
    for e in entities(&sections["ENTITIES"]) {
        reader.visit(&e, &Affine::ID, None, None, 0)?;
    }
    let mut drawing = reader.out;
    // Extensão real da geometria lida (o cabeçalho pode estar desatualizado).
    let mut b = [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY];
    for s in &drawing.shapes {
        let pts: Vec<Point> = match &s.geo {
            Geo::Poly { points, .. } => points.clone(),
            Geo::Circle { center, radius } => vec![[center[0] - radius, center[1] - radius], [center[0] + radius, center[1] + radius]],
            Geo::Arc(p) => p.to_vec(),
            Geo::Text { at, .. } => vec![*at],
        };
        for p in pts {
            b = [b[0].min(p[0]), b[1].min(p[1]), b[2].max(p[0]), b[3].max(p[1])];
        }
    }
    drawing.extents = b[0].is_finite().then_some(b);
    Ok(drawing)
}

/// Resultado da conversão para elementos do PneumaCAD.
pub struct Imported {
    pub elements: Vec<Element>,
    pub notes: Vec<String>,
}

/// Converte para metros, inverte Y e desloca por `origin` (em metros, já invertido).
pub fn convert(d: &Drawing, unit: &str, origin: Point, source: &str, existing: usize) -> Result<Imported, String> {
    let f = unit_factor(unit).ok_or("Escolha a unidade do DXF: m, cm, mm, in ou ft.")?;
    let world = |p: Point| [p[0] * f + origin[0], -p[1] * f + origin[1]];
    let mut elements = vec![];
    let mut zero = 0;
    for s in &d.shapes {
        let mut props = Props::new();
        props.insert("label".into(), Value::from(""));
        if let Some(c) = s.color {
            props.insert("color".into(), Value::from(format!("#{:02x}{:02x}{:02x}", c[0], c[1], c[2])));
        }
        let (kind, points): (&str, Vec<Point>) = match &s.geo {
            Geo::Poly { points, closed } => {
                let mut pts: Vec<Point> = Vec::with_capacity(points.len());
                for p in points.iter().map(|p| world(*p)) {
                    if pts.last().is_none_or(|q: &Point| crate::model::dist(*q, p) >= 1e-9) {
                        pts.push(p);
                    }
                }
                if *closed && pts.len() > 2 && crate::model::dist(pts[0], pts[pts.len() - 1]) < 1e-9 {
                    pts.pop();
                }
                if pts.len() < 2 {
                    zero += 1;
                    continue;
                }
                if pts.len() == 2 {
                    ("line", pts)
                } else {
                    if *closed {
                        props.insert("closed".into(), Value::from(true));
                    }
                    ("polyline", pts)
                }
            }
            Geo::Circle { center, radius } => {
                let c = world(*center);
                ("circle", vec![c, [c[0] + radius * f, c[1]]])
            }
            Geo::Arc(p) => {
                let pts: Vec<Point> = p.iter().map(|q| world(*q)).collect();
                if crate::model::arc_points_valid(pts[0], pts[1], pts[2]) {
                    ("arc", pts)
                } else if crate::model::dist(pts[0], pts[2]) > 1e-9 {
                    ("line", vec![pts[0], pts[2]])
                } else {
                    zero += 1;
                    continue;
                }
            }
            Geo::Text { at, text, height, rotation } => {
                props.insert("label".into(), Value::from(text.clone()));
                let r = (-rotation).rem_euclid(360.0);
                let r = (r * 100.0).round() / 100.0 % 360.0;
                props.insert("rotation".into(), if r.fract() == 0.0 { Value::from(r as i64) } else { Value::from(r) });
                if *height > 0.0 {
                    props.insert("text_size".into(), Value::from(((height * f).clamp(0.01, 50.0) * 1000.0).round() / 1000.0));
                }
                ("text", vec![world(*at)])
            }
        };
        if existing + elements.len() >= MAX_ELEMENTS {
            return Err("A importação ultrapassaria 20.000 elementos. Reduza a planta antes de importar.".into());
        }
        props.insert("dxf_layer".into(), Value::from(s.layer.chars().take(500).collect::<String>()));
        props.insert("source".into(), Value::from(source.chars().take(500).collect::<String>()));
        props.insert("dxf_type".into(), Value::from(s.dxf_type));
        elements.push(Element::new(kind, "building", points, props));
    }
    if elements.is_empty() {
        return Err("O DXF não contém geometria visível suportada no espaço Modelo.".into());
    }
    if elements.iter().flat_map(|e| e.points.iter()).flatten().any(|v| v.abs() > 1e6) {
        return Err("O desenho fica fora do limite de 1.000 km depois da conversão. Confira a unidade ou use \"levar para perto da origem\".".into());
    }
    // Mesma validação da leitura de arquivo.
    let mut probe = Project::default();
    probe.elements = elements;
    let elements = Project::from_value(&probe.to_value())?.elements;
    let mut notes = vec![];
    if d.curved {
        notes.push("Elipses, splines e trechos curvos de polilinhas viraram segmentos.".to_string());
    }
    if d.nonplanar {
        notes.push("Coordenadas Z foram projetadas no plano XY; confira a planta.".to_string());
    }
    if elements.iter().any(|e| e.kind == "text") {
        notes.push("Textos usam a fonte do editor; estilos e alinhamentos do DXF não são reproduzidos.".to_string());
    }
    if zero > 0 {
        notes.push(format!("{zero} segmento(s) de comprimento zero ignorado(s)."));
    }
    notes.extend(d.skipped.iter().map(|(k, n)| format!("{n} ignorado(s): {k}.")));
    Ok(Imported { elements, notes })
}

/// Deslocamento que leva o canto do desenho para (0, 0), em metros já com Y invertido.
pub fn origin_to_zero(d: &Drawing, unit: &str) -> Point {
    let f = unit_factor(unit).unwrap_or(1.0);
    match d.extents {
        Some([x0, _, _, y1]) => [-x0 * f, y1 * f],
        None => [0.0, 0.0],
    }
}

/// Se o desenho está longe da origem (coordenadas de mapa, por exemplo).
pub fn far_from_origin(d: &Drawing, unit: &str) -> bool {
    let f = unit_factor(unit).unwrap_or(1.0);
    d.extents.is_some_and(|b| b.iter().any(|v| (v * f).abs() > 10_000.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plain_text_strips_codes() {
        assert_eq!(plain_text("{\\fArial|b1;Sala}\\PTécnica %%c50"), "Sala Técnica Ø50");
        assert_eq!(plain_text("\\A1;1\\S1^2;"), "1 1/2".replace(' ', ""));
    }

    #[test]
    fn bulge_half_circle() {
        let mut pts = vec![[0.0, 0.0]];
        bulge_points([0.0, 0.0], [2.0, 0.0], 1.0, &mut pts);
        let last = *pts.last().unwrap();
        assert_eq!(last, [2.0, 0.0]);
        // Bulge positivo: arco no sentido anti-horário, passando por (1, -1).
        assert!(pts.iter().any(|p| (p[0] - 1.0).abs() < 0.05 && (p[1] + 1.0).abs() < 0.05));
    }

    #[test]
    fn spline_is_bezier() {
        let pts = spline_points(3, &[0.0, 0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 1.0], &[[0.0, 0.0], [1.0, 2.0], [3.0, 2.0], [4.0, 0.0]], &[]).unwrap();
        assert_eq!(pts[0], [0.0, 0.0]);
        assert_eq!(*pts.last().unwrap(), [4.0, 0.0]);
        let mid = pts[pts.len() / 2];
        assert!((mid[0] - 2.0).abs() < 1e-9 && (mid[1] - 1.5).abs() < 1e-9);
    }
}
