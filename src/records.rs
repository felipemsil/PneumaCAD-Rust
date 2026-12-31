//! Memoriais de dimensionamento vinculados aos trechos (porta de calculation_records.py).
//!
//! Cada cálculo registrado guarda as entradas, as singularidades, o resultado, um memorial legível
//! e a assinatura (SHA-256) do trecho e dos parâmetros do projeto usados: se algo muda depois, o
//! memorial aparece como desatualizado. O formato é o mesmo da versão em Python
//! (`settings.calculations` e `settings.last_calculation`).
use crate::engineering::{self, RunInputs, RunResult};
use crate::model::Project;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;

const RELEVANT_PROPS: [&str; 8] =
    ["flow_m3h", "nominal", "material", "height_m", "slope_percent", "start_elevation_m", "end_elevation_m", "fittings"];
const RELEVANT_SETTINGS: [&str; 3] = ["pressure_kgf_cm2", "drop_kgf_cm2", "expansion_percent"];

/// Números como float e chaves em ordem, como o json.dumps(sort_keys=True) do Python.
fn normalized(v: &Value) -> Value {
    match v {
        Value::Number(n) => n.as_f64().map(Value::from).unwrap_or(Value::Null),
        Value::Array(a) => Value::Array(a.iter().map(normalized).collect()),
        Value::Object(m) => {
            let sorted: BTreeMap<&String, &Value> = m.iter().collect();
            let mut out = Map::new();
            for (k, v) in sorted {
                out.insert(k.clone(), normalized(v));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

/// Assinatura do trecho e dos parâmetros do projeto que entram no cálculo.
pub fn fingerprint(project: &Project, element_id: &str) -> Result<String, String> {
    let e = project
        .find(element_id)
        .filter(|e| matches!(e.kind.as_str(), "pipe" | "branch"))
        .ok_or("O trecho vinculado ao dimensionamento não existe mais.")?;
    let mut props = Map::new();
    for key in RELEVANT_PROPS {
        props.insert(key.into(), e.props.get(key).cloned().unwrap_or(Value::Null));
    }
    let mut settings = Map::new();
    for key in RELEVANT_SETTINGS {
        settings.insert(key.into(), project.settings.get(key).cloned().unwrap_or(Value::Null));
    }
    let source = json!({
        "kind": e.kind,
        "points": e.points.iter().map(|p| json!([p[0], p[1]])).collect::<Vec<_>>(),
        "props": Value::Object(props),
        "settings": Value::Object(settings),
    });
    let text = serde_json::to_string(&normalized(&source)).map_err(|e| e.to_string())?;
    Ok(format!("{:x}", Sha256::digest(text.as_bytes())))
}

/// Memorial legível do cálculo (as mesmas chaves da versão em Python).
pub fn payload(i: &RunInputs, r: &RunResult, counts: &BTreeMap<String, u32>) -> Map<String, Value> {
    let round6 = |v: f64| (v * 1e6).round() / 1e6;
    let fittings: Vec<String> = counts
        .iter()
        .filter(|(_, n)| **n > 0)
        .filter_map(|(k, n)| engineering::fitting(k).map(|f| format!("{n} × {} ({})", f.label, f.connection)))
        .collect();
    let mut m = Map::new();
    let mut put = |k: &str, v: Value| {
        m.insert(k.into(), v);
    };
    put("Método", "Equação de dimensionamento; comprimentos equivalentes tabelados; seleção por diâmetro interno".into());
    put("Vazão base (m³/h)", i.base.into());
    put("Expansão (%)", i.expansion.into());
    put("Vazão de projeto (m³/h)", round6(r.flow_m3h).into());
    put("P (kgf/cm²)", i.pressure.into());
    put("ΔP admissível (kgf/cm²)", i.drop.into());
    put("Comprimento real (m)", r.length_m.into());
    put("Comprimento equivalente (m)", round6(r.equivalent_m).into());
    put("Comprimento total (m)", round6(r.total_m).into());
    put("Diâmetro calculado (mm)", round6(r.diameter_mm).into());
    put("DN escolhido (pol)", r.nominal.into());
    put("Diâmetro interno (mm)", r.internal_mm.into());
    put("ΔP estimada (kgf/cm²)", round6(r.actual_drop).into());
    put("Singularidades", if fittings.is_empty() { "Nenhuma informada".into() } else { fittings.join("; ").into() });
    m
}

/// Guarda o cálculo de um trecho (substitui o anterior do mesmo trecho); cálculos livres
/// (sem trecho) ficam separados.
pub fn record(project: &mut Project, element_id: Option<&str>, i: &RunInputs, counts: &BTreeMap<String, u32>, r: &RunResult) -> Result<(), String> {
    let fp = element_id.map(|id| fingerprint(project, id)).transpose()?;
    let mut list: Vec<Value> = match project.settings.get("calculations") {
        Some(Value::Array(a)) => a.clone(),
        _ => vec![],
    };
    let previous = element_id.and_then(|id| list.iter().position(|v| v.get("element_id").and_then(Value::as_str) == Some(id)));
    let id = previous.and_then(|p| list[p].get("id").and_then(Value::as_str).map(String::from)).unwrap_or_else(|| uuid::Uuid::new_v4().simple().to_string());
    if let Some(p) = previous {
        list.remove(p);
    }
    let memo = payload(i, r, counts);
    let created = chrono::Utc::now().format("%Y-%m-%dT%H:%M:%S+00:00").to_string();
    list.push(json!({
        "id": id,
        "element_id": element_id,
        "created_at": created,
        "inputs": {"base": i.base, "expansion": i.expansion, "length": i.length, "pressure": i.pressure, "drop": i.drop},
        "counts": counts.iter().filter(|(_, n)| **n > 0).map(|(k, n)| (k.clone(), json!(n))).collect::<Map<String, Value>>(),
        "result": {
            "flow_m3h": r.flow_m3h, "length_m": r.length_m, "equivalent_m": r.equivalent_m, "total_m": r.total_m,
            "diameter_mm": r.diameter_mm, "nominal": r.nominal, "internal_mm": r.internal_mm, "actual_drop": r.actual_drop,
        },
        "payload": Value::Object(memo.clone()),
        "fingerprint": fp,
    }));
    if list.len() > 20_000 {
        return Err("A lista de dimensionamentos deve conter no máximo 20.000 registros.".into());
    }
    project.settings.insert("calculations".into(), Value::Array(list));
    project.settings.insert("last_calculation".into(), Value::Object(memo));
    Ok(())
}

/// Um memorial com a situação em relação ao desenho atual.
#[derive(Clone, Debug)]
pub struct Row {
    pub element_id: Option<String>,
    pub label: String,
    pub created_at: String,
    pub nominal: String,
    pub stale: bool,
    pub reason: &'static str,
}

pub fn list(project: &Project) -> Vec<Row> {
    let Some(Value::Array(items)) = project.settings.get("calculations") else { return vec![] };
    items
        .iter()
        .map(|r| {
            let element_id = r.get("element_id").and_then(Value::as_str).map(String::from);
            let element = element_id.as_deref().and_then(|id| project.find(id));
            let nominal = r.get("result").and_then(|v| v.get("nominal")).and_then(Value::as_str).unwrap_or("").to_string();
            let created_at = r.get("created_at").and_then(Value::as_str).unwrap_or("").to_string();
            let (label, stale, reason) = match (&element_id, element) {
                (None, _) => ("Cálculo livre".to_string(), false, "Cálculo livre: parâmetros manuais, sem vínculo com a geometria."),
                (Some(_), Some(e)) if matches!(e.kind.as_str(), "pipe" | "branch") => {
                    let label = if e.label().is_empty() { e.id.clone() } else { e.label().to_string() };
                    let current = fingerprint(project, &e.id).ok();
                    if current.as_deref() == r.get("fingerprint").and_then(Value::as_str) {
                        (label, false, "Atual em relação ao trecho e aos parâmetros do projeto registrados.")
                    } else {
                        (label, true, "Geometria, vazão, propriedades do trecho ou parâmetros do projeto foram alterados. Recalcule.")
                    }
                }
                _ => ("Trecho removido".to_string(), true, "O trecho foi removido; o memorial foi preservado para consulta."),
            };
            Row { element_id, label, created_at, nominal, stale, reason }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recorded_calculation_goes_stale_when_the_pipe_changes() {
        let mut p = crate::model::example_project();
        let id = p.elements.iter().find(|e| e.kind == "pipe").unwrap().id.clone();
        let i = RunInputs { base: 300.0, expansion: 60.0, length: 50.0, pressure: 9.0, drop: 0.3 };
        let counts = BTreeMap::new();
        let r = engineering::calculate_run(&i, &counts).unwrap();
        record(&mut p, Some(&id), &i, &counts, &r).unwrap();
        assert!(!list(&p)[0].stale);
        // Registrar de novo o mesmo trecho substitui o memorial.
        record(&mut p, Some(&id), &i, &counts, &r).unwrap();
        assert_eq!(list(&p).len(), 1);
        p.find_mut(&id).unwrap().points[1][0] += 1.0;
        assert!(list(&p)[0].stale);
        assert!(p.settings.get("last_calculation").is_some_and(Value::is_object));
    }

    #[test]
    fn fingerprint_uses_python_float_normalisation() {
        let v = normalized(&json!({"b": 1, "a": [2, 0.5]}));
        assert_eq!(serde_json::to_string(&v).unwrap(), r#"{"a":[2.0,0.5],"b":1.0}"#);
    }
}
