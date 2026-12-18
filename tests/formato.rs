//! O formato .pnm da versão em Rust é o mesmo da versão em Python, byte a byte.
use pneumacad::geom;
use pneumacad::model::{self, Project};
use serde_json::Value;
use std::path::Path;

fn data(name: &str) -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(name)
}

#[test]
fn abre_e_salva_igual_ao_python() {
    let project = model::load_project(&data("tests/data/fabrica-modelo.pneuma")).expect("abre o exemplo");
    let out = std::env::temp_dir().join(format!("pneumacad-{}.pnm", model::new_id()));
    model::save_project(&project, &out).expect("salva");
    let ours = std::fs::read_to_string(&out).unwrap();
    let python = std::fs::read_to_string(data("tests/data/fabrica-python.pnm")).unwrap();
    let _ = std::fs::remove_file(&out);
    assert_eq!(ours, python, "o arquivo salvo deve ser idêntico ao da versão em Python");
    // E reabre o próprio arquivo sem perder nada.
    let again = Project::from_value(&serde_json::from_str(&ours).unwrap()).unwrap();
    assert_eq!(again.to_json().unwrap(), ours.trim_end());
}

fn without_ids(mut v: Value) -> Value {
    for e in v["elements"].as_array_mut().unwrap() {
        e["id"] = Value::from("");
    }
    v
}

#[test]
fn exemplo_igual_ao_python() {
    let ours: Value = serde_json::from_str(&model::example_project().to_json().unwrap()).unwrap();
    let mut python: Value = serde_json::from_str(&std::fs::read_to_string(data("tests/data/exemplo-python.pnm")).unwrap()).unwrap();
    // A única diferença de propósito: a versão em Rust começa com passo de grade de 0,01 m (a em Python usa 0,1 m).
    assert_eq!(python["settings"]["grid_m"], Value::from(0.1));
    python["settings"]["grid_m"] = Value::from(0.01);
    assert_eq!(without_ids(ours), without_ids(python));
}

#[test]
fn recusa_arquivos_invalidos() {
    let bad = [
        r#"[]"#,
        r#"{"elements": [{"id": "a", "kind": "foguete", "layer": "main", "points": [[0,0],[1,0]], "props": {}}]}"#,
        r#"{"elements": [{"id": "a", "kind": "pipe", "layer": "main", "points": [[0,0]], "props": {}}]}"#,
        r#"{"elements": [{"id": "a", "kind": "pipe", "layer": "main", "points": [[0,0],[1,0]], "props": {}},
                         {"id": "a", "kind": "pipe", "layer": "main", "points": [[0,0],[1,0]], "props": {}}]}"#,
        r#"{"settings": {"grid_m": -1}}"#,
    ];
    for text in bad {
        let v: Value = serde_json::from_str(text).unwrap();
        assert!(Project::from_value(&v).is_err(), "deveria recusar {text}");
    }
}

#[test]
fn rede_do_exemplo() {
    let p = model::example_project();
    let refs: Vec<&model::Element> = p.elements.iter().collect();
    let (tees, open_ends) = model::pipe_nodes(&refs, 1e-6, 5000);
    assert!(!tees.is_empty(), "o exemplo tem derivações");
    let corners = geom::corners(&refs, 1.0);
    assert!(!corners.is_empty(), "o exemplo tem cantos");
    let t = pneumacad::engineering::totals(&p);
    assert!(t.main_m > 0.0 && t.branch_m > 0.0 && t.demand_m3h > 0.0);
    let _ = open_ends;
}
