//! Verificação da rede desenhada (porta de checks.py): leitura geométrica e recomendações do material.
//!
//! Não é um cálculo hidráulico. Aponta pontas abertas, equipamentos fora da tubulação, dados
//! faltantes, memoriais desatualizados e desvios das recomendações de projeto.
use crate::engineering;
use crate::model::{self, Element, Point, Project, dist};
use crate::network::{self, elevation_at, parameter};
use crate::records;
use std::collections::{HashMap, HashSet};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Info,
}

impl Severity {
    pub fn name(self) -> &'static str {
        match self {
            Severity::Error => "Erro",
            Severity::Warning => "Aviso",
            Severity::Info => "Sugestão",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Issue {
    pub severity: Severity,
    pub message: String,
    pub element_id: Option<String>,
    pub point: Option<Point>,
}

fn issue(severity: Severity, message: impl Into<String>, element_id: Option<&str>, point: Option<Point>) -> Issue {
    Issue { severity, message: message.into(), element_id: element_id.map(String::from), point }
}

/// Ponto de cruzamento no interior dos dois trechos, ou None.
fn crossing(s1: (Point, Point), s2: (Point, Point)) -> Option<Point> {
    let ([x1, y1], [x2, y2]) = s1;
    let ([x3, y3], [x4, y4]) = s2;
    let d = (x2 - x1) * (y4 - y3) - (y2 - y1) * (x4 - x3);
    if d.abs() < 1e-12 {
        return None;
    }
    let t = ((x3 - x1) * (y4 - y3) - (y3 - y1) * (x4 - x3)) / d;
    let u = ((x3 - x1) * (y2 - y1) - (y3 - y1) * (x2 - x1)) / d;
    (1e-6 < t && t < 1.0 - 1e-6 && 1e-6 < u && u < 1.0 - 1e-6).then(|| [x1 + t * (x2 - x1), y1 + t * (y2 - y1)])
}

fn label_or<'a>(e: &'a Element, default: &'a str) -> &'a str {
    if e.label().is_empty() { default } else { e.label() }
}

const TREATMENT_KINDS: [&str; 7] = ["compressor", "aftercooler", "receiver", "dryer", "filter", "separator", "oil_separator"];

/// Recomendação quando a central de geração e tratamento não está na metade sul da planta.
pub fn south_advice(project: &Project) -> Option<String> {
    let items: Vec<&Element> = project.elements.iter().filter(|e| TREATMENT_KINDS.contains(&e.kind.as_str()) && e.points.len() == 1).collect();
    if items.is_empty() {
        return None;
    }
    let info = crate::sheet::sheet_info(project);
    let a = crate::sheet::north_angle(&info).to_radians();
    let (sx, sy) = (-a.sin(), a.cos());
    let values: Vec<f64> = project.elements.iter().flat_map(|e| e.points.iter()).map(|p| p[0] * sx + p[1] * sy).collect();
    let (low, high) = values.iter().fold((f64::INFINITY, f64::NEG_INFINITY), |(l, h), v| (l.min(*v), h.max(*v)));
    if high - low < 1e-9 {
        return None;
    }
    let centre = items.iter().map(|e| e.points[0][0] * sx + e.points[0][1] * sy).sum::<f64>() / items.len() as f64;
    if (centre - low) / (high - low) >= 0.5 {
        return None;
    }
    let mut labels: Vec<String> = items.iter().map(|e| if e.label().is_empty() { e.kind.clone() } else { e.label().to_string() }).collect();
    labels.sort();
    Some(format!(
        "A central de geração e tratamento de ar ({}) não está na parte sul da planta, conforme a rosa dos ventos. \
         Recomenda-se posicioná-la ao sul: no hemisfério sul essa face recebe menos sol direto, e o ar de admissão mais \
         fresco melhora o rendimento do compressor e a separação de condensado.",
        labels.join(", ")
    ))
}

fn fmt2(v: f64) -> String {
    format!("{v:.2}")
}

/// Todas as verificações, dos erros às sugestões.
pub fn check(project: &Project) -> Vec<Issue> {
    let elements = &project.elements;
    let pipes: Vec<&Element> = elements.iter().filter(|e| network::is_pipe(e)).collect();
    let equipment: Vec<&Element> = elements.iter().filter(|e| e.points.len() == 1 && e.kind != "text").collect();
    let mut issues = vec![];
    for r in records::list(project) {
        if r.stale {
            let id = r.element_id.as_deref().filter(|id| project.find(id).is_some());
            issues.push(issue(Severity::Warning, format!("Dimensionamento de {} desatualizado: {}", r.label, r.reason), id, None));
        }
    }
    if pipes.is_empty() {
        issues.push(issue(Severity::Info, "Nenhuma tubulação desenhada.", None, None));
        for e in equipment.iter().filter(|e| e.kind == "consumer") {
            issues.push(issue(
                Severity::Error,
                format!("{}: sem percurso conectado até um compressor.", label_or(e, "Ponto de consumo")),
                Some(&e.id),
                Some(e.points[0]),
            ));
        }
        issues.sort_by_key(|i| i.severity);
        return issues;
    }
    let mut node_pipes: HashMap<usize, HashSet<String>> = HashMap::new();
    let mut equipment_by_pipe: HashMap<String, HashSet<String>> = HashMap::new();
    let net = match network::build(project, 1e-6) {
        Ok(net) => {
            for (node, edges) in &net.adjacency {
                node_pipes.insert(*node, edges.iter().map(|e| e.2.clone()).collect());
            }
            for e in &equipment {
                if let Some(node) = net.equipment_nodes.get(&e.id) {
                    for id in node_pipes.get(node).into_iter().flatten() {
                        equipment_by_pipe.entry(id.clone()).or_default().insert(e.kind.clone());
                    }
                }
            }
            let paths = net.paths();
            for id in net.disconnected_consumers(&paths) {
                if let Some(e) = project.find(&id) {
                    issues.push(issue(
                        Severity::Error,
                        format!("{}: sem percurso conectado até um compressor.", label_or(e, "Ponto de consumo")),
                        Some(&id),
                        Some(e.points[0]),
                    ));
                }
            }
            for id in &net.ambiguous_equipment {
                if let Some(e) = project.find(id) {
                    issues.push(issue(
                        Severity::Warning,
                        format!(
                            "{}: posição ambígua entre níveis distintos. Separe a representação para identificar a ligação.",
                            label_or(e, model::kind_name(&e.kind))
                        ),
                        Some(id),
                        Some(e.points[0]),
                    ));
                }
            }
            let occupied: HashSet<usize> = net.equipment_nodes.values().copied().collect();
            let mut open: Vec<usize> = net
                .adjacency
                .iter()
                .filter(|(node, edges)| edges.iter().map(|e| e.0).collect::<HashSet<_>>().len() == 1 && !occupied.contains(node))
                .map(|(n, _)| *n)
                .collect();
            open.sort();
            for node in open {
                let (x, y, z) = net.nodes[node];
                let level = z.map(|z| format!(", elevação {z:.2} m")).unwrap_or_default();
                issues.push(issue(
                    Severity::Warning,
                    format!("Ponta aberta em ({}; {}) m{level}: conecte, tampe ou instale purgador.", fmt2(x), fmt2(y)),
                    None,
                    Some([x, y]),
                ));
            }
            for e in &equipment {
                if !net.equipment_nodes.contains_key(&e.id) && !net.ambiguous_equipment.contains(&e.id) {
                    let severity = if e.kind == "consumer" { Severity::Error } else { Severity::Warning };
                    let text = format!("{} {} fora da tubulação.", model::kind_name(&e.kind), e.label()).replace("  ", " ");
                    issues.push(issue(severity, text, Some(&e.id), Some(e.points[0])));
                }
            }
            Some(net)
        }
        Err(err) => {
            issues.push(issue(Severity::Warning, format!("Conectividade não verificada: {err}"), None, None));
            None
        }
    };
    for p in &pipes {
        let name = format!("{} {}", model::kind_name(&p.kind), p.label()).trim().to_string();
        if !engineering::is_known_nominal(p.str_prop("nominal")) {
            issues.push(issue(Severity::Error, format!("{name}: diâmetro nominal ausente ou fora da tabela."), Some(&p.id), None));
        }
        if let Some(slope) = p.num("slope_percent")
            && !(0.5..=2.0).contains(&slope)
        {
            issues.push(issue(Severity::Warning, format!("{name}: inclinação de {}% fora de 0,5 a 2%.", if slope.fract() == 0.0 { format!("{slope:.0}") } else { format!("{slope}") }), Some(&p.id), None));
        }
    }
    if net.is_some() {
        let mains: HashSet<&str> = pipes.iter().filter(|p| p.kind == "pipe").map(|p| p.id.as_str()).collect();
        let mut connected: HashSet<String> = HashSet::new();
        for ids in node_pipes.values() {
            if ids.iter().any(|i| mains.contains(i.as_str())) {
                connected.extend(ids.iter().filter(|i| !mains.contains(i.as_str())).cloned());
            }
        }
        for b in pipes.iter().filter(|p| p.kind == "branch") {
            if !connected.contains(&b.id) {
                issues.push(issue(
                    Severity::Warning,
                    format!("Linha secundária {} não parte da linha principal.", b.label()).replace("  ", " "),
                    Some(&b.id),
                    None,
                ));
            }
        }
    }
    // Cruzamentos sem conexão: varre por x e limita casos patológicos.
    let mut ordered = pipes.clone();
    ordered.sort_by(|a, b| a.points[0][0].min(a.points[1][0]).total_cmp(&b.points[0][0].min(b.points[1][0])));
    let mut pairs = 0usize;
    'outer: for (i, a) in ordered.iter().enumerate() {
        let max_x = a.points[0][0].max(a.points[1][0]);
        for b in &ordered[i + 1..] {
            if b.points[0][0].min(b.points[1][0]) > max_x {
                break;
            }
            pairs += 1;
            if pairs > 1_000_000 {
                issues.push(issue(Severity::Warning, "Verificação de cruzamentos parcial: excesso de sobreposições. Divida a análise em setores.", None, None));
                break 'outer;
            }
            let (ay0, ay1) = (a.points[0][1].min(a.points[1][1]), a.points[0][1].max(a.points[1][1]));
            let (by0, by1) = (b.points[0][1].min(b.points[1][1]), b.points[0][1].max(b.points[1][1]));
            if ay1 < by0 || by1 < ay0 {
                continue;
            }
            let Some(point) = crossing((a.points[0], a.points[1]), (b.points[0], b.points[1])) else { continue };
            let za = parameter(point, (a.points[0], a.points[1]), 1e-6).and_then(|t| elevation_at(a, t));
            let zb = parameter(point, (b.points[0], b.points[1]), 1e-6).and_then(|t| elevation_at(b, t));
            if let (Some(za), Some(zb)) = (za, zb)
                && (za - zb).abs() > 1e-6
            {
                continue;
            }
            let joined = net.as_ref().is_some_and(|n| {
                node_pipes.iter().any(|(node, ids)| {
                    ids.contains(&a.id) && ids.contains(&b.id) && dist(point, [n.nodes[*node].0, n.nodes[*node].1]) <= 1e-6
                })
            });
            if !joined {
                issues.push(issue(
                    Severity::Warning,
                    format!(
                        "Cruzamento sem conexão em ({}; {}) m. Divida o traçado no encontro para criar uma derivação.",
                        fmt2(point[0]),
                        fmt2(point[1])
                    ),
                    Some(&a.id),
                    Some(point),
                ));
            }
        }
    }
    let mut seen: HashSet<String> = HashSet::new();
    for e in elements {
        let key = format!("{}|{:?}|{:?}|{:?}", e.kind, e.points, e.props.get("start_elevation_m"), e.props.get("end_elevation_m"));
        if !seen.insert(key) {
            issues.push(issue(Severity::Warning, format!("{} duplicado sobre outro elemento.", model::kind_name(&e.kind)), Some(&e.id), None));
        }
    }
    let kinds: HashSet<&str> = equipment.iter().map(|e| e.kind.as_str()).collect();
    if !kinds.contains("compressor") {
        issues.push(issue(Severity::Info, "Nenhum compressor representado.", None, None));
    }
    if !kinds.contains("drain") {
        issues.push(issue(Severity::Warning, "Nenhum purgador: preveja drenos nos pontos baixos da rede.", None, None));
    }
    for c in equipment.iter().filter(|e| e.kind == "consumer") {
        let touching = net.as_ref().and_then(|n| n.equipment_nodes.get(&c.id)).and_then(|node| node_pipes.get(node));
        if let Some(touching) = touching.filter(|t| !t.is_empty()) {
            let on_line: HashSet<&str> =
                touching.iter().flat_map(|id| equipment_by_pipe.get(id).into_iter().flatten()).map(String::as_str).collect();
            let name = label_or(c, "Consumo");
            if !on_line.contains("valve") {
                issues.push(issue(Severity::Info, format!("{name}: sem registro na linha."), Some(&c.id), None));
            }
            if !on_line.contains("frl") && !on_line.contains("regulator") {
                issues.push(issue(Severity::Info, format!("{name}: sem unidade de conservação junto ao ponto."), Some(&c.id), None));
            }
        }
    }
    if let Some(advice) = south_advice(project) {
        issues.push(issue(Severity::Info, advice, None, None));
    }
    issues.sort_by_key(|i| i.severity);
    issues
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn example_network_has_no_issues_like_the_python_version() {
        let p = model::example_project();
        let issues = check(&p);
        assert!(issues.iter().all(|i| i.severity != Severity::Error), "{issues:?}");
    }

    #[test]
    fn open_end_and_missing_nominal_are_reported() {
        let mut p = model::example_project();
        let pipe = p.elements.iter_mut().find(|e| e.kind == "pipe").unwrap();
        pipe.props.insert("nominal".into(), serde_json::Value::String("7/8".into()));
        let mut extra = pipe.clone();
        extra.id = model::new_id();
        let end = extra.points[1];
        extra.points = vec![end, [end[0] + 3.0, end[1] + 7.0]];
        p.elements.push(extra);
        let issues = check(&p);
        assert!(issues.iter().any(|i| i.message.contains("fora da tabela")));
        assert!(issues.iter().any(|i| i.message.starts_with("Ponta aberta")));
        let order: Vec<Severity> = issues.iter().map(|i| i.severity).collect();
        let mut sorted = order.clone();
        sorted.sort();
        assert_eq!(order, sorted);
    }
}
