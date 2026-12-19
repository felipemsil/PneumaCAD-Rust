//! Vista isométrica da rede de ar, como na versão em Python (pneumacad/isometric.py).
//!
//! A planta fica embaixo, só com ambientes e paredes em traço discreto, e a rede passa por cima:
//! - tronco na altura de instalação (ou na linha térrea, quando marcado assim ou quando toca
//!   equipamentos de piso), com curva lenta ou joelho nos cantos conforme a escolha da planta;
//! - ramais saindo por cima do tronco (pescoço de ganso) e seguindo acima dele;
//! - em cada ponto de consumo, uma descida simplificada com filtro e o uso na ponta;
//! - compressor, tratamento e reservatório apoiados no piso, sobre a linha térrea;
//! - drenos para baixo no ponto do tronco onde estão.
//! A vista é sem escala: as alturas são ampliadas (Z_EXAGGERATION) para as descidas ficarem legíveis.
use crate::geom;
use crate::model::{Element, Point, Project, dist};
use std::collections::{HashMap, HashSet};

const COS30: f64 = 0.866_025_403_784_438_6;
const SIN30: f64 = 0.5;
/// m: tomada superior dos ramais acima do tronco.
const RISE: f64 = 0.6;
const FEED_TOP: f64 = 0.25;
const FEED_OVER: f64 = 0.35;
const FRL_Z: f64 = 1.15;
const EQUIPMENT_Z: f64 = 1.0;
/// m: linha térrea que liga os equipamentos apoiados no piso.
const GROUND_LINE_Z: f64 = 0.6;
/// m: meia largura da base desenhada sob cada equipamento no piso.
const PAD: f64 = 0.8;
/// Unidades da vista: raio das curvas onde a tubulação sobe ou desce.
const BEND_RADIUS: f64 = 0.55;
/// m: raio aparente das curvas lentas nos cantos do tronco.
const CORNER_RADIUS: f64 = 1.2;
pub const Z_EXAGGERATION: f64 = 2.0;
/// m: trechos mais curtos que isso ficam sem etiqueta de DN, como na planta.
const TAG_MIN_LENGTH: f64 = 6.0;

const GROUND_KINDS: [&str; 7] = ["compressor", "aftercooler", "receiver", "dryer", "filter", "separator", "oil_separator"];

/// Ponto da vista (u para a direita, v para baixo, em unidades de planta).
pub type V = [f64; 2];

/// Papel de cada linha, que define cor, espessura e ordem de pintura.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Floor,
    Pad,
    Support,
    Ground,
    Main,
    Branch,
    Feed,
}

#[derive(Clone, Debug)]
pub struct Symbol {
    pub kind: String,
    pub at: V,
    /// Graus, no sentido da tela (y para baixo).
    pub angle: f64,
    /// Equipamento apoiado no piso (pintado antes da rede).
    pub ground: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub lines: Vec<(Vec<V>, Role)>,
    pub symbols: Vec<Symbol>,
    pub dots: Vec<V>,
    pub elbows: Vec<V>,
    /// (posição, texto) à esquerda do ponto: identificação dos usos.
    pub texts: Vec<(V, String)>,
    /// (posição, ângulo em graus, texto, afastar): DN escrito ao longo da linha; `afastar` quando
    /// há símbolo perto e o texto precisa ficar mais longe da linha para não cobrir o desenho.
    pub tags: Vec<(V, f64, String, bool)>,
}

impl Scene {
    pub fn bounds(&self) -> Option<[f64; 4]> {
        let mut pts: Vec<V> = self.lines.iter().flat_map(|(l, _)| l.iter().copied()).collect();
        pts.extend(self.symbols.iter().map(|s| s.at));
        let first = pts.first()?;
        let mut b = [first[0], first[1], first[0], first[1]];
        for p in &pts {
            b[0] = b[0].min(p[0]);
            b[1] = b[1].min(p[1]);
            b[2] = b[2].max(p[0]);
            b[3] = b[3].max(p[1]);
        }
        Some(b)
    }
}

/// Isometria: X da planta a 30° para a direita, Y a 30° para a esquerda, Z para cima.
pub fn project_point(x: f64, y: f64, z: f64) -> V {
    [(x - y) * COS30, (x + y) * SIN30 - z * Z_EXAGGERATION]
}

fn pp(p: Point, z: f64) -> V {
    project_point(p[0], p[1], z)
}

/// Ponto da planta que, na elevação z, aparece em (u, v) na vista.
fn unproject(u: f64, v: f64, z: f64) -> Point {
    let difference = u / COS30;
    let total = 2.0 * (v + z * Z_EXAGGERATION);
    [(total + difference) / 2.0, (total - difference) / 2.0]
}

fn screen_angle(a: V, b: V) -> f64 {
    (b[1] - a[1]).atan2(b[0] - a[0]).to_degrees()
}

/// Posição (0..1) do ponto sobre o trecho, se estiver nele.
fn on_segment(p: Point, seg: &[Point]) -> Option<f64> {
    if seg.len() != 2 {
        return None;
    }
    let (a, b) = (seg[0], seg[1]);
    let length = dist(a, b);
    if length == 0.0 {
        return None;
    }
    let t = ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / (length * length);
    let cross = ((p[0] - a[0]) * (b[1] - a[1]) - (p[1] - a[1]) * (b[0] - a[0])).abs() / length;
    (cross <= 1e-6 && (-1e-9..=1.0 + 1e-9).contains(&t)).then_some(t)
}

/// Arredonda os vértices internos da polilinha com curvas tangentes (Bézier quadrática).
pub fn smooth(points: &[V], radius: f64, steps: usize) -> Vec<V> {
    if points.len() < 3 {
        return points.to_vec();
    }
    let d = |a: V, b: V| (a[0] - b[0]).hypot(a[1] - b[1]);
    let mut out = vec![points[0]];
    for w in points.windows(3) {
        let (prev, corner, next) = (w[0], w[1], w[2]);
        let (al, bl) = (d(prev, corner), d(corner, next));
        let r = radius.min(0.45 * al).min(0.45 * bl);
        if r < 1e-9 {
            out.push(corner);
            continue;
        }
        let a = [corner[0] + (prev[0] - corner[0]) / al * r, corner[1] + (prev[1] - corner[1]) / al * r];
        let b = [corner[0] + (next[0] - corner[0]) / bl * r, corner[1] + (next[1] - corner[1]) / bl * r];
        for i in 0..=steps {
            let t = i as f64 / steps as f64;
            let s = 1.0 - t;
            out.push([
                s * s * a[0] + 2.0 * s * t * corner[0] + t * t * b[0],
                s * s * a[1] + 2.0 * s * t * corner[1] + t * t * b[1],
            ]);
        }
    }
    out.push(*points.last().unwrap());
    out
}

fn is_ground_kind(kind: &str) -> bool {
    GROUND_KINDS.contains(&kind)
}

/// Altura do trecho no ponto: linha térrea, elevações inicial/final ou a altura de instalação.
fn elevation(e: &Element, point: Point) -> f64 {
    if e.str_prop("installation") == "ground" {
        return GROUND_LINE_Z;
    }
    if let (Some(z0), Some(z1)) = (e.num("start_elevation_m"), e.num("end_elevation_m")) {
        let t = on_segment(point, &e.points).unwrap_or(0.0);
        return z0 + (z1 - z0) * t;
    }
    e.num("height_m").unwrap_or(3.0)
}

/// Texto do DN ao longo da linha, como na planta: "T01 · DN 3\"".
fn diameter_text(e: &Element) -> String {
    let nominal = if e.str_prop("nominal").is_empty() { "1" } else { e.str_prop("nominal") };
    let label = e.label().trim();
    if label.is_empty() { format!("DN {nominal}\"") } else { format!("{label} · DN {nominal}\"") }
}

pub fn build_scene(project: &Project) -> Scene {
    let mut scene = Scene::default();
    let elements = &project.elements;
    let mains: Vec<&Element> = elements.iter().filter(|e| e.kind == "pipe" && e.points.len() == 2).collect();
    let branches: Vec<&Element> = elements.iter().filter(|e| e.kind == "branch" && e.points.len() == 2).collect();
    let equipment: Vec<&Element> = elements.iter().filter(|e| e.points.len() == 1 && e.is_symbol()).collect();

    // Piso: ambientes e paredes, como referência discreta.
    for e in elements {
        match e.kind.as_str() {
            "room" if e.points.len() == 2 => {
                let ([x0, y0], [x1, y1]) = (e.points[0], e.points[1]);
                scene.lines.push((
                    vec![project_point(x0, y0, 0.0), project_point(x1, y0, 0.0), project_point(x1, y1, 0.0), project_point(x0, y1, 0.0), project_point(x0, y0, 0.0)],
                    Role::Floor,
                ));
            }
            "wall" if e.points.len() >= 2 => {
                scene.lines.push((e.points.iter().map(|&p| pp(p, 0.0)).collect(), Role::Floor));
            }
            _ => {}
        }
    }

    // Trechos do tronco na linha térrea: marcados assim ou, sem escolha, os que tocam equipamentos de piso.
    let spots: Vec<Point> = equipment.iter().filter(|e| is_ground_kind(&e.kind)).map(|e| e.points[0]).collect();
    let ground_ids: HashSet<&str> = mains
        .iter()
        .filter(|m| {
            m.str_prop("installation") == "ground"
                || (m.str_prop("installation") != "aerial" && spots.iter().any(|&s| on_segment(s, &m.points).is_some()))
        })
        .map(|m| m.id.as_str())
        .collect();
    let elevated: Vec<&Element> = mains.iter().copied().filter(|m| !ground_ids.contains(m.id.as_str())).collect();
    let main_height = |point: Point, skip_ground: bool| -> Option<f64> {
        mains
            .iter()
            .filter(|m| !(skip_ground && ground_ids.contains(m.id.as_str())))
            .find(|m| on_segment(point, &m.points).is_some())
            .map(|m| elevation(m, point))
    };

    let corner_list: Vec<geom::Corner> = geom::corners(&elevated, 10.0);
    let corner_at: HashMap<String, &geom::Corner> = corner_list.iter().map(|c| (geom::fitting_key(c.point), c)).collect();
    for m in &elevated {
        let mut ends = vec![];
        for i in 0..2 {
            let mut point = m.points[i];
            let z = elevation(m, point);
            let other = m.points[1 - i];
            if corner_at.contains_key(&geom::fitting_key(point)) && geom::fitting_at(project, point) == geom::BEND {
                let length = dist(point, other);
                let r = CORNER_RADIUS.min(0.4 * length);
                point = [point[0] + (other[0] - point[0]) / length * r, point[1] + (other[1] - point[1]) / length * r];
            }
            ends.push(pp(point, z));
        }
        scene.lines.push((ends, Role::Main));
    }
    // Troncos em alturas diferentes que se encontram: subida vertical no encontro.
    let mut risers = HashSet::new();
    for m in &elevated {
        for &point in &m.points {
            let za = elevation(m, point);
            for other in &elevated {
                if other.id == m.id || on_segment(point, &other.points).is_none() {
                    continue;
                }
                let zb = elevation(other, point);
                let key = (geom::fitting_key(point), (za.min(zb) * 1e4).round() as i64, (za.max(zb) * 1e4).round() as i64);
                if (za - zb).abs() > 1e-6 && risers.insert(key) {
                    scene.lines.push((vec![pp(point, za.min(zb)), pp(point, za.max(zb))], Role::Main));
                    scene.dots.push(pp(point, za.min(zb)));
                }
            }
        }
    }
    // Cantos: curva lenta desenhada; joelho marcado. O que sai do canto parte do meio da curva.
    let mut bend_apex: HashMap<String, Point> = HashMap::new();
    for corner in &corner_list {
        let ids = [&corner.ids.0, &corner.ids.1];
        let z = ids
            .iter()
            .filter_map(|id| project.find(id))
            .map(|e| elevation(e, corner.point))
            .fold(f64::MIN, f64::max);
        if geom::fitting_at(project, corner.point) == geom::BEND {
            let mut legs = vec![];
            for id in ids {
                let Some(pipe) = project.find(id) else { continue };
                let other = if dist(pipe.points[0], corner.point) < 1e-6 { pipe.points[1] } else { pipe.points[0] };
                let length = dist(corner.point, other);
                let r = CORNER_RADIUS.min(0.4 * length);
                legs.push(pp([corner.point[0] + (other[0] - corner.point[0]) / length * r, corner.point[1] + (other[1] - corner.point[1]) / length * r], z));
            }
            if legs.len() == 2 {
                let curve = smooth(&[legs[0], pp(corner.point, z), legs[1]], 99.0, 8);
                let mid = curve[curve.len() / 2];
                bend_apex.insert(geom::fitting_key(corner.point), unproject(mid[0], mid[1], z));
                scene.lines.push((curve, Role::Main));
            }
        } else {
            scene.elbows.push(pp(corner.point, z));
        }
    }
    // Linha térrea: liga os equipamentos no piso e sobe, com curva suave, até o tronco.
    for m in &mains {
        if !ground_ids.contains(m.id.as_str()) {
            continue;
        }
        let mut path: Vec<V> = m.points.iter().map(|&p| pp(p, GROUND_LINE_Z)).collect();
        for i in 0..2 {
            if let Some(top) = main_height(m.points[i], true) {
                let riser = pp(m.points[i], top);
                if i == 0 { path.insert(0, riser) } else { path.push(riser) }
                scene.dots.push(riser);
            }
        }
        scene.lines.push((smooth(&path, BEND_RADIUS, 8), Role::Ground));
    }
    let attach = |p: Point| -> Point { bend_apex.get(&geom::fitting_key(p)).copied().unwrap_or(p) };

    // Ramais: pescoço de ganso por cima do tronco; os que saem de outro ramal ficam na altura dele.
    let mut branch_z: HashMap<&str, (f64, Point, Point)> = HashMap::new();
    let mut pending: Vec<&Element> = vec![];
    for b in &branches {
        let (mut start, mut end) = (b.points[0], b.points[1]);
        if b.num("start_elevation_m").is_some() && b.num("end_elevation_m").is_some() {
            let (z0, z1) = (elevation(b, start), elevation(b, end));
            branch_z.insert(&b.id, ((z0 + z1) / 2.0, start, end));
            scene.lines.push((vec![pp(start, z0), pp(end, z1)], Role::Branch));
            continue;
        }
        let mut trunk = main_height(start, false);
        if trunk.is_none() {
            if let Some(t) = main_height(end, false) {
                std::mem::swap(&mut start, &mut end);
                trunk = Some(t);
            }
        }
        let Some(trunk) = trunk else {
            pending.push(b);
            continue;
        };
        let z = trunk + RISE;
        branch_z.insert(&b.id, (z, start, end));
        let tap = attach(start);
        scene.lines.push((smooth(&[pp(tap, trunk), pp(tap, z), pp(end, z)], BEND_RADIUS, 8), Role::Branch));
        scene.dots.push(pp(tap, trunk));
    }
    let mut progress = true;
    while !pending.is_empty() && progress {
        progress = false;
        let mut left = vec![];
        for b in pending {
            let (mut start, mut end) = (b.points[0], b.points[1]);
            let find = |p: Point| branches.iter().find(|o| branch_z.contains_key(o.id.as_str()) && on_segment(p, &o.points).is_some()).map(|o| branch_z[o.id.as_str()].0);
            let mut parent = find(start);
            if parent.is_none() {
                parent = find(end);
                if parent.is_some() {
                    std::mem::swap(&mut start, &mut end);
                }
            }
            match parent {
                Some(z) => {
                    branch_z.insert(&b.id, (z, start, end));
                    scene.lines.push((vec![pp(start, z), pp(end, z)], Role::Branch));
                    scene.dots.push(pp(start, z));
                    progress = true;
                }
                None => left.push(b),
            }
        }
        pending = left;
    }
    for b in pending {
        let z = b.num("height_m").unwrap_or(3.0);
        branch_z.insert(&b.id, (z, b.points[0], b.points[1]));
        scene.lines.push((vec![pp(b.points[0], z), pp(b.points[1], z)], Role::Branch));
    }

    // Equipamentos e pontos de uso.
    let host = |point: Point| -> Option<(Role, f64, [Point; 2])> {
        for b in &branches {
            if on_segment(point, &b.points).is_some() {
                let (mut z, start, end) = branch_z[b.id.as_str()];
                if b.num("start_elevation_m").is_some() {
                    z = elevation(b, point);
                }
                return Some((Role::Branch, z, [start, end]));
            }
        }
        mains.iter().find(|m| on_segment(point, &m.points).is_some()).map(|m| (Role::Main, elevation(m, point), [m.points[0], m.points[1]]))
    };
    for item in &equipment {
        let here = item.points[0];
        let hosted = host(here);
        let [x, y] = if is_ground_kind(&item.kind) { here } else { attach(here) };
        match item.kind.as_str() {
            "consumer" => {
                let Some((_, z, segment)) = hosted else {
                    // Máquina ainda sem rede: fica no piso, sem descida pendurada no vazio.
                    let at = project_point(x, y, 0.0);
                    scene.symbols.push(Symbol { kind: "consumer".into(), at, angle: 0.0, ground: true });
                    let label = if item.label().is_empty() { "Uso" } else { item.label() };
                    scene.texts.push((at, format!("{label} · sem ligação")));
                    continue;
                };
                feed_line(&mut scene, x, y, z, Some(segment), item);
            }
            k if is_ground_kind(k) => {
                let on_ground = mains.iter().any(|m| ground_ids.contains(m.id.as_str()) && on_segment([x, y], &m.points).is_some());
                let level = if on_ground || mains.is_empty() { GROUND_LINE_Z } else { EQUIPMENT_Z };
                let pad = vec![
                    project_point(x - PAD, y - PAD, 0.0),
                    project_point(x + PAD, y - PAD, 0.0),
                    project_point(x + PAD, y + PAD, 0.0),
                    project_point(x - PAD, y + PAD, 0.0),
                    project_point(x - PAD, y - PAD, 0.0),
                ];
                scene.lines.push((pad, Role::Pad));
                scene.lines.push((vec![project_point(x, y, 0.0), project_point(x, y, level)], Role::Support));
                let segment = mains.iter().find(|m| ground_ids.contains(m.id.as_str()) && on_segment([x, y], &m.points).is_some());
                let angle = segment.map_or(90.0, |m| screen_angle(pp(m.points[0], level), pp(m.points[1], level)));
                scene.symbols.push(Symbol { kind: k.into(), at: project_point(x, y, level), angle, ground: true });
            }
            "drain" if hosted.is_some() => {
                let (role, z, _) = hosted.unwrap();
                scene.lines.push((vec![project_point(x, y, z), project_point(x, y, z - 0.9)], role));
                scene.symbols.push(Symbol { kind: "drain".into(), at: project_point(x, y, z - 0.9), angle: 0.0, ground: false });
                scene.dots.push(project_point(x, y, z));
            }
            k => {
                let (z, angle) = match hosted {
                    Some((_, z, seg)) => (z, screen_angle(pp(seg[0], z), pp(seg[1], z))),
                    None => (EQUIPMENT_Z, 0.0),
                };
                scene.symbols.push(Symbol { kind: k.into(), at: project_point(x, y, z), angle, ground: false });
            }
        }
    }

    // DN ao longo de cada trecho com comprimento suficiente, no meio dele.
    let mut runs: Vec<(&Element, [f64; 3], [f64; 3])> = vec![];
    for m in &mains {
        let (a, b) = (m.points[0], m.points[1]);
        if ground_ids.contains(m.id.as_str()) {
            runs.push((m, [a[0], a[1], GROUND_LINE_Z], [b[0], b[1], GROUND_LINE_Z]));
        } else {
            runs.push((m, [a[0], a[1], elevation(m, a)], [b[0], b[1], elevation(m, b)]));
        }
    }
    for b in &branches {
        let (z, start, end) = branch_z[b.id.as_str()];
        if b.num("start_elevation_m").is_some() && b.num("end_elevation_m").is_some() {
            runs.push((b, [start[0], start[1], elevation(b, start)], [end[0], end[1], elevation(b, end)]));
        } else {
            runs.push((b, [start[0], start[1], z], [end[0], end[1], z]));
        }
    }
    for (e, a, b) in runs {
        if e.length_m() < TAG_MIN_LENGTH {
            continue;
        }
        let (pa, pb) = (project_point(a[0], a[1], a[2]), project_point(b[0], b[1], b[2]));
        let mut angle = screen_angle(pa, pb);
        if angle > 90.0 {
            angle -= 180.0;
        } else if angle < -90.0 {
            angle += 180.0;
        }
        // No ponto do trecho mais longe dos símbolos, para o texto não cair em cima de uma válvula.
        let text = diameter_text(e);
        let len = (pb[0] - pa[0]).hypot(pb[1] - pa[1]).max(1e-9);
        let dir = [(pb[0] - pa[0]) / len, (pb[1] - pa[1]) / len];
        let half = TAG_CHAR * text.chars().count() as f64 / 2.0;
        let span = |c: V| ([c[0] - dir[0] * half, c[1] - dir[1] * half], [c[0] + dir[0] * half, c[1] + dir[1] * half]);
        let (at, free) = [0.5, 0.4, 0.6, 0.3, 0.7, 0.2, 0.8]
            .iter()
            .map(|&t| [pa[0] + (pb[0] - pa[0]) * t, pa[1] + (pb[1] - pa[1]) * t])
            .map(|p| (p, clearance(&scene, span(p))))
            .max_by(|a, b| a.1.total_cmp(&b.1))
            .unwrap();
        scene.tags.push((at, angle, text, free < 1.5));
    }
    scene
}

/// Unidades da vista por caractere das etiquetas de DN (estimativa folgada no enquadramento normal).
const TAG_CHAR: f64 = 0.45;

/// Distância (até 3 unidades) do trecho de texto ao símbolo mais próximo da cena.
fn clearance(scene: &Scene, (a, b): (V, V)) -> f64 {
    let seg = |p: V| {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let l2 = (dx * dx + dy * dy).max(1e-12);
        let t = (((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2).clamp(0.0, 1.0);
        (p[0] - a[0] - dx * t).hypot(p[1] - a[1] - dy * t)
    };
    scene.symbols.iter().map(|s| seg(s.at)).fold(3.0, f64::min)
}

/// Descida simplificada até o ponto de uso: tomada superior, filtro e o uso na ponta.
fn feed_line(scene: &mut Scene, x: f64, y: f64, z: f64, segment: Option<[Point; 2]>, item: &Element) {
    let (ux, uy) = match segment {
        Some([a, b]) => {
            let length = dist(a, b).max(1e-9);
            ((b[0] - a[0]) / length, (b[1] - a[1]) / length)
        }
        None => (1.0, 0.0),
    };
    let (ox, oy) = (x + ux * FEED_OVER, y + uy * FEED_OVER);
    let path = [project_point(x, y, z), project_point(x, y, z + FEED_TOP), project_point(ox, oy, z + FEED_TOP), project_point(ox, oy, FRL_Z)];
    scene.lines.push((smooth(&path, BEND_RADIUS * 0.6, 8), Role::Feed));
    scene.dots.push(project_point(x, y, z));
    scene.symbols.push(Symbol { kind: "filter".into(), at: project_point(ox, oy, FRL_Z), angle: 90.0, ground: false });
    // Ligação ao equipamento, perpendicular à linha, com o ponto de uso na ponta.
    let (px, py) = (-uy, ux);
    let tip = project_point(ox + px * 1.2, oy + py * 1.2, FRL_Z);
    scene.lines.push((vec![project_point(ox, oy, FRL_Z), tip], Role::Feed));
    scene.symbols.push(Symbol { kind: "consumer".into(), at: tip, angle: 0.0, ground: false });
    let label = if item.label().is_empty() { "Uso" } else { item.label() };
    scene.texts.push((tip, label.to_string()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn projection_matches_python() {
        let p = project_point(10.0, 0.0, 0.0);
        assert!((p[0] - 8.660254).abs() < 1e-5 && (p[1] - 5.0).abs() < 1e-9);
        let q = project_point(0.0, 0.0, 3.0);
        assert!((q[1] + 6.0).abs() < 1e-9);
        let back = unproject(p[0], p[1], 0.0);
        assert!((back[0] - 10.0).abs() < 1e-9 && back[1].abs() < 1e-9);
    }

    #[test]
    fn example_plant_has_network_and_symbols() {
        let project = crate::model::example_project();
        let scene = build_scene(&project);
        assert!(scene.lines.iter().any(|(_, r)| *r == Role::Main));
        assert!(scene.lines.iter().any(|(_, r)| *r == Role::Floor));
        assert!(scene.symbols.iter().any(|s| s.kind == "consumer"));
        assert!(scene.bounds().is_some());
    }
}
