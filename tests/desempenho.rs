//! Mede o tempo de abrir, salvar e montar a rede de um projeto grande (5.000 trechos e 1.000 componentes).
use pneumacad::model::{Element, Project};
use pneumacad::render::NetCache;
use std::collections::HashSet;
use std::time::Instant;

#[test]
fn projeto_grande() {
    let mut p = Project::default();
    for i in 0..5000 {
        let (x, y) = ((i % 100) as f64 * 2.0, (i / 100) as f64 * 3.0);
        let mut props = serde_json::Map::new();
        props.insert("label".into(), "".into());
        p.elements.push(Element::new("pipe", "main", vec![[x, y], [x + 2.0, y]], props));
    }
    for i in 0..1000 {
        let mut props = serde_json::Map::new();
        props.insert("label".into(), format!("V{i}").into());
        props.insert("rotation".into(), 0.into());
        p.elements.push(Element::new("valve", "equipment", vec![[(i % 100) as f64 * 2.0 + 1.0, (i / 100) as f64 * 3.0]], props));
    }
    let dir = std::env::temp_dir().join("pneumacad-desempenho");
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("grande.pnm");
    let t = Instant::now();
    pneumacad::model::save_project(&p, &path).unwrap();
    let salvar = t.elapsed();
    let t = Instant::now();
    let q = pneumacad::model::load_project(&path).unwrap();
    let abrir = t.elapsed();
    let visible: HashSet<String> = ["main", "branch", "equipment"].iter().map(|s| s.to_string()).collect();
    let t = Instant::now();
    let net = NetCache::build(&q, &visible);
    let rede = t.elapsed();
    println!("6.000 elementos: salvar {salvar:?}, abrir {abrir:?}, rede {rede:?} ({} cantos)", net.corners.len());
    assert_eq!(q.elements.len(), 6000);
}
