//! Conectividade geométrica da rede, sem distribuição hidráulica de vazão (porta de network.py).
//!
//! Uma ponta ou um equipamento cria um nó nos trechos que toca. Cruzamentos entre interiores,
//! sozinhos, não criam ligação. Elevações inicial/final explícitas separam níveis; altura genérica
//! e inclinação não são inferidas.
use crate::model::{Element, Point, Project, dist};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

pub fn is_pipe(e: &Element) -> bool {
    matches!(e.kind.as_str(), "pipe" | "branch") && e.points.len() == 2
}

/// Elevação no parâmetro t do trecho, quando as duas pontas foram declaradas.
pub fn elevation_at(e: &Element, t: f64) -> Option<f64> {
    let (a, b) = (e.num("start_elevation_m")?, e.num("end_elevation_m")?);
    Some(a + t * (b - a))
}

/// Parâmetro (0 a 1) do ponto sobre o segmento, ou None se estiver fora dele.
pub fn parameter(p: Point, seg: (Point, Point), tolerance: f64) -> Option<f64> {
    let ((ax, ay), (bx, by)) = ((seg.0[0], seg.0[1]), (seg.1[0], seg.1[1]));
    let (dx, dy) = (bx - ax, by - ay);
    let length2 = dx * dx + dy * dy;
    if length2 == 0.0 {
        return None;
    }
    let t = ((p[0] - ax) * dx + (p[1] - ay) * dy) / length2;
    let slack = tolerance / length2.sqrt();
    if t < -slack || t > 1.0 + slack {
        return None;
    }
    let t = t.clamp(0.0, 1.0);
    (dist(p, [ax + t * dx, ay + t * dy]) <= tolerance).then_some(t)
}

/// Percurso mais curto (geométrico) de um compressor até um ponto de consumo.
#[derive(Clone, Debug)]
pub struct Route {
    pub source_id: String,
    pub consumer_id: String,
    /// Compressor, trechos (sem repetir) e consumo, na ordem.
    pub element_ids: Vec<String>,
    pub length_m: f64,
}

#[derive(Debug, Default)]
pub struct Network {
    /// Nó: (x, y, elevação conhecida).
    pub nodes: Vec<(f64, f64, Option<f64>)>,
    /// Nó → (vizinho, comprimento, id do trecho).
    pub adjacency: HashMap<usize, Vec<(usize, f64, String)>>,
    pub equipment_nodes: HashMap<String, usize>,
    pub consumers: Vec<String>,
    pub compressors: Vec<String>,
    pub ambiguous_equipment: Vec<String>,
}

#[derive(PartialEq)]
struct Item(f64, usize);
impl Eq for Item {}
impl Ord for Item {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0).then(o.1.cmp(&self.1))
    }
}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

pub struct Paths {
    distances: HashMap<usize, f64>,
    previous: HashMap<usize, (usize, String)>,
    source: HashMap<usize, String>,
}

impl Network {
    /// Dijkstra a partir de todos os compressores.
    pub fn paths(&self) -> Paths {
        let mut p = Paths { distances: HashMap::new(), previous: HashMap::new(), source: HashMap::new() };
        let mut queue = BinaryHeap::new();
        let mut compressors = self.compressors.clone();
        compressors.sort();
        for id in compressors {
            if let Some(&node) = self.equipment_nodes.get(&id)
                && !p.distances.contains_key(&node)
            {
                p.distances.insert(node, 0.0);
                p.source.insert(node, id);
                queue.push(Item(0.0, node));
            }
        }
        while let Some(Item(d, node)) = queue.pop() {
            if d != p.distances[&node] {
                continue;
            }
            for (target, length, id) in self.adjacency.get(&node).into_iter().flatten() {
                let candidate = d + length;
                if candidate + 1e-12 < p.distances.get(target).copied().unwrap_or(f64::INFINITY) {
                    p.distances.insert(*target, candidate);
                    p.previous.insert(*target, (node, id.clone()));
                    let s = p.source[&node].clone();
                    p.source.insert(*target, s);
                    queue.push(Item(candidate, *target));
                }
            }
        }
        p
    }

    /// Menor percurso disponível até o consumo, nunca um balanceamento de anel.
    pub fn route_to(&self, paths: &Paths, consumer_id: &str) -> Option<Route> {
        if !self.consumers.iter().any(|c| c == consumer_id) {
            return None;
        }
        let mut node = *self.equipment_nodes.get(consumer_id)?;
        let length = *paths.distances.get(&node)?;
        let source_id = paths.source[&node].clone();
        let mut edges = vec![];
        while let Some((prev, id)) = paths.previous.get(&node) {
            edges.push(id.clone());
            node = *prev;
        }
        edges.reverse();
        let mut ids = vec![source_id.clone()];
        for id in edges.into_iter().chain([consumer_id.to_string()]) {
            if !ids.contains(&id) {
                ids.push(id);
            }
        }
        Some(Route { source_id, consumer_id: consumer_id.to_string(), element_ids: ids, length_m: length })
    }

    pub fn disconnected_consumers(&self, paths: &Paths) -> Vec<String> {
        self.consumers
            .iter()
            .filter(|c| self.equipment_nodes.get(*c).is_none_or(|n| !paths.distances.contains_key(n)))
            .cloned()
            .collect()
    }
}

/// Monta o grafo da rede desenhada.
pub fn build(project: &Project, tolerance: f64) -> Result<Network, String> {
    if !tolerance.is_finite() || tolerance <= 0.0 {
        return Err("A tolerância da rede deve ser positiva e finita.".into());
    }
    let pipes: Vec<&Element> = project.elements.iter().filter(|e| is_pipe(e)).collect();
    let equipment: Vec<&Element> = project.elements.iter().filter(|e| e.points.len() == 1 && e.kind != "text").collect();
    // Agrupa posições próximas, inclusive em lados diferentes do limite da célula.
    let mut anchors: Vec<Point> = vec![];
    let mut buckets: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    let mut anchor = |p: Point, anchors: &mut Vec<Point>| -> usize {
        let (cx, cy) = ((p[0] / tolerance).floor() as i64, (p[1] / tolerance).floor() as i64);
        for dx in -1..=1 {
            for dy in -1..=1 {
                if let Some(list) = buckets.get(&(cx + dx, cy + dy)) {
                    for &i in list {
                        if dist(anchors[i], p) <= tolerance {
                            return i;
                        }
                    }
                }
            }
        }
        anchors.push(p);
        buckets.entry((cx, cy)).or_default().push(anchors.len() - 1);
        anchors.len() - 1
    };
    for pipe in &pipes {
        for p in &pipe.points {
            anchor(*p, &mut anchors);
        }
    }
    let equipment_anchor: HashMap<String, usize> = equipment.iter().map(|e| (e.id.clone(), anchor(e.points[0], &mut anchors))).collect();
    let mut by_x: Vec<(f64, usize)> = anchors.iter().enumerate().map(|(i, p)| (p[0], i)).collect();
    by_x.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
    let xs: Vec<f64> = by_x.iter().map(|v| v.0).collect();
    // Âncora → (trecho, t, elevação).
    let mut touches: BTreeMap<usize, Vec<(&Element, f64, Option<f64>)>> = BTreeMap::new();
    let mut checks = 0usize;
    for pipe in &pipes {
        let (a, b) = (pipe.points[0], pipe.points[1]);
        let lo = xs.partition_point(|x| *x < a[0].min(b[0]) - tolerance);
        let hi = xs.partition_point(|x| *x <= a[0].max(b[0]) + tolerance);
        for &(_, index) in &by_x[lo..hi] {
            let p = anchors[index];
            if !(a[1].min(b[1]) - tolerance <= p[1] && p[1] <= a[1].max(b[1]) + tolerance) {
                continue;
            }
            checks += 1;
            if checks > 5_000_000 {
                return Err("A rede tem sobreposições demais para verificar de uma vez. Divida a análise em setores.".into());
            }
            if let Some(t) = parameter(p, (a, b), tolerance) {
                touches.entry(index).or_default().push((pipe, t, elevation_at(pipe, t)));
            }
        }
    }
    let mut net = Network::default();
    let mut cuts: HashMap<String, Vec<(f64, usize)>> = HashMap::new();
    let mut anchor_groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for (index, mut items) in touches {
        // Níveis declarados nunca se unem por um trecho de altura desconhecida.
        items.sort_by(|x, y| {
            x.2.is_none().cmp(&y.2.is_none()).then(x.2.unwrap_or(0.0).total_cmp(&y.2.unwrap_or(0.0))).then(x.0.id.cmp(&y.0.id))
        });
        let mut groups: Vec<Vec<(&Element, f64, Option<f64>)>> = vec![];
        let mut unknown = vec![];
        for it in items {
            match it.2 {
                None => unknown.push(it),
                Some(z) => {
                    if let Some(last) = groups.last_mut()
                        && (last[0].2.unwrap_or(0.0) - z).abs() <= tolerance
                    {
                        last.push(it);
                        continue;
                    }
                    groups.push(vec![it]);
                }
            }
        }
        if groups.len() == 1 {
            groups[0].extend(unknown);
        } else if !unknown.is_empty() {
            groups.push(unknown);
        }
        let list = anchor_groups.entry(index).or_default();
        for group in groups {
            let node = net.nodes.len();
            let z = group.iter().find_map(|g| g.2);
            net.nodes.push((anchors[index][0], anchors[index][1], z));
            list.push(node);
            for (pipe, t, _) in group {
                cuts.entry(pipe.id.clone()).or_default().push((t, node));
            }
        }
    }
    for pipe in &pipes {
        let mut positions = cuts.get(&pipe.id).cloned().unwrap_or_default();
        positions.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        positions.dedup();
        for w in positions.windows(2) {
            let ((a, first), (b, second)) = (w[0], w[1]);
            if first == second || b - a <= 1e-12 {
                continue;
            }
            let length = (b - a) * pipe.length_3d_m();
            net.adjacency.entry(first).or_default().push((second, length, pipe.id.clone()));
            net.adjacency.entry(second).or_default().push((first, length, pipe.id.clone()));
        }
    }
    for e in &equipment {
        let candidates = anchor_groups.get(&equipment_anchor[&e.id]).cloned().unwrap_or_default();
        match candidates.len() {
            1 => {
                net.equipment_nodes.insert(e.id.clone(), candidates[0]);
            }
            0 => {}
            _ => net.ambiguous_equipment.push(e.id.clone()),
        }
    }
    net.consumers = equipment.iter().filter(|e| e.kind == "consumer").map(|e| e.id.clone()).collect();
    net.compressors = equipment.iter().filter(|e| e.kind == "compressor").map(|e| e.id.clone()).collect();
    Ok(net)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_routes_reach_every_consumer() {
        let p = crate::model::example_project();
        let net = build(&p, 1e-6).unwrap();
        let paths = net.paths();
        assert!(net.disconnected_consumers(&paths).is_empty());
        let first = net.consumers[0].clone();
        let route = net.route_to(&paths, &first).unwrap();
        assert!(route.length_m > 0.0);
        assert_eq!(route.element_ids.first(), Some(&route.source_id));
        assert_eq!(route.element_ids.last(), Some(&first));
    }
}
