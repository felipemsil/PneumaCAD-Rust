//! Leitura de DXF gerados pelo ezdxf (R2010 e R12), comparando com a geometria esperada.
use pneumacad::dxf::{self, Geo};
use pneumacad::model::Point;
use std::path::Path;

fn close(a: Point, b: Point) -> bool {
    (a[0] - b[0]).abs() < 1e-6 && (a[1] - b[1]).abs() < 1e-6
}

#[test]
fn reads_r2010_plan() {
    let d = dxf::read(Path::new("tests/data/planta-mm.dxf")).unwrap();
    assert_eq!(d.units, Some("mm"));
    assert_eq!(d.guess_units(), "mm");
    assert_eq!(d.skipped.get("em camada desligada ou congelada"), Some(&1));
    let types: Vec<&str> = d.shapes.iter().map(|s| s.dxf_type).collect();
    assert_eq!(types.iter().filter(|t| **t == "LINE").count(), 3, "{types:?}");
    assert_eq!(types.iter().filter(|t| **t == "ARC").count(), 3, "{types:?}");
    assert!(types.contains(&"ELLIPSE") && types.contains(&"SPLINE") && types.contains(&"MTEXT"));
    let mtext = d.shapes.iter().find(|s| s.dxf_type == "MTEXT").unwrap();
    assert!(matches!(&mtext.geo, Geo::Text { text, .. } if text == "Sala Técnica"));

    let out = dxf::convert(&d, "mm", [0.0, 0.0], "planta-mm.dxf", 0).unwrap();
    assert_eq!(out.elements.len(), d.shapes.len());
    assert!(out.elements.iter().all(|e| e.layer == "building"));
    // Linha vermelha em X = 6 m, com Y invertido.
    let red = out.elements.iter().find(|e| e.kind == "line" && e.str_prop("color") == "#ff0000").unwrap();
    assert!(close(red.points[0], [6.0, 0.0]) && close(red.points[1], [6.0, -8.0]));
    // Bloco PORTA girado 90° em (6000, 3000): a folha vai de (6, -3) a (6, -3,9).
    assert!(out.elements.iter().any(|e| e.kind == "line" && close(e.points[0], [6.0, -3.0]) && close(e.points[1], [6.0, -3.9])));
    // Bloco espelhado (escala X = -1) em (6000, 6000): folha de (6, -6) a (5,1, -6).
    assert!(out.elements.iter().any(|e| e.kind == "line" && close(e.points[0], [6.0, -6.0]) && close(e.points[1], [5.1, -6.0])));
    let text = out.elements.iter().find(|e| e.kind == "text" && e.label() == "Produção").unwrap();
    assert_eq!(text.rotation(), 270.0);
    let circle = out.elements.iter().find(|e| e.kind == "circle").unwrap();
    assert!(close(circle.points[0], [9.0, -4.0]) && close(circle.points[1], [9.5, -4.0]));
    let outline = out.elements.iter().find(|e| e.kind == "polyline" && e.bool_prop("closed") && e.points.len() == 4).unwrap();
    assert!(close(outline.points[2], [12.0, -8.0]));
    // Polilinha com arco: meia-volta entre (1, -1) e (3, -1) passando por (2, 0) no DXF, que fica em (2, 0) depois de inverter Y.
    let bulge = out.elements.iter().find(|e| e.kind == "polyline" && !e.bool_prop("closed") && e.str_prop("dxf_type") == "LWPOLYLINE").unwrap();
    assert!(bulge.points.iter().any(|p| (p[0] - 2.0).abs() < 0.01 && p[1].abs() < 0.01), "{:?}", bulge.points);
}

#[test]
fn reads_r12_plan() {
    let d = dxf::read(Path::new("tests/data/planta-r12.dxf")).unwrap();
    assert_eq!(d.units, None);
    assert_eq!(d.guess_units(), "mm");
    let out = dxf::convert(&d, "mm", [0.0, 0.0], "planta-r12.dxf", 0).unwrap();
    let outline = out.elements.iter().find(|e| e.kind == "polyline" && e.bool_prop("closed")).unwrap();
    assert_eq!(outline.points.len(), 4);
    assert!(out.elements.iter().any(|e| e.kind == "arc"));
}

#[test]
fn rejects_binary_and_dwg() {
    assert!(dxf::parse(b"AutoCAD Binary DXF\r\n\x1a\x00").unwrap_err().contains("binário"));
    assert!(dxf::parse(b"AC1032\x00\x00").unwrap_err().contains("DWG"));
    assert!(dxf::parse(b"nada aqui").is_err());
}
