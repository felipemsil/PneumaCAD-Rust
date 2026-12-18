//! Criação de elementos com os valores padrão da interface, validação e cópias.
//! Compartilhado pela janela (app.rs) e pelo servidor MCP (mcp.rs).
use crate::model::{self, Element, Project};
use crate::symbols;
use serde_json::{Map, Value};

/// Propriedades padrão de um elemento novo do tipo `kind`, como a ferramenta de desenho cria.
/// `style` traz cor, tipo e espessura de linha já escolhidos; `rotation` vale para símbolos.
pub fn default_props(elements: &[Element], kind: &str, rotation: i64, wall_thickness: f64, style: Map<String, Value>) -> Map<String, Value> {
    let mut props = Map::new();
    if model::is_line_kind(kind) || model::is_shape_kind(kind) {
        props.insert("label".into(), Value::from(if kind == "room" { "Ambiente" } else { "" }));
        props.extend(style);
        if kind == "wall" && (wall_thickness - model::WALL_THICKNESS).abs() > 1e-9 {
            props.insert("thickness_m".into(), Value::from(wall_thickness));
        }
        if matches!(kind, "pipe" | "branch") {
            props.insert("nominal".into(), Value::from(if kind == "pipe" { "3" } else { "3/4" }));
            props.insert("material".into(), Value::from("Aço"));
            props.insert("height_m".into(), Value::from(3.0));
            props.insert("slope_percent".into(), Value::from(1.0));
            props.insert("flow_m3h".into(), Value::from(0.0));
        }
    } else {
        let label = if kind == "text" {
            "Texto".to_string()
        } else {
            symbols::next_designation(elements, kind, 0).unwrap_or_default()
        };
        props.insert("label".into(), Value::from(label));
        props.insert("rotation".into(), Value::from(if symbols::has_symbol(kind) { rotation } else { 0 }));
        if kind == "consumer" {
            props.insert("flow_m3h".into(), Value::from(30.0));
        }
    }
    props
}

/// Valida elementos com as mesmas regras de leitura de arquivo (sem tocar no projeto).
pub fn checked(project: &Project, elements: Vec<Element>) -> Result<Vec<Element>, String> {
    if elements.is_empty() {
        return Ok(elements);
    }
    let mut probe = Project::default();
    probe.settings = project.settings.clone();
    probe.elements = elements;
    Project::from_value(&probe.to_value()).map(|p| p.elements)
}

/// Junta cópias ao projeto; equipamentos copiados recebem nova designação.
pub fn add_copies(project: &mut Project, copies: Vec<Element>) {
    for mut c in copies {
        if symbols::designation_letter(&c.kind).is_some() || c.kind == "consumer" {
            if let Some(l) = symbols::next_designation(&project.elements, &c.kind, 0) {
                c.props.insert("label".into(), Value::from(l));
            }
        }
        project.elements.push(c);
    }
}
