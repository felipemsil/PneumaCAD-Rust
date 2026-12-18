//! Servidor MCP: protocolo e ferramentas, sem janela.
use pneumacad::mcp::Session;
use serde_json::{Value, json};

fn rpc(s: &mut Session, id: u64, method: &str, params: Value) -> Value {
    let line = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}).to_string();
    serde_json::from_str(&s.handle_line(&line).expect("resposta")).unwrap()
}

fn call(s: &mut Session, name: &str, args: Value) -> (bool, Value) {
    let r = rpc(s, 9, "tools/call", json!({"name": name, "arguments": args}));
    let res = &r["result"];
    let err = res["isError"].as_bool().unwrap();
    let body = if err { Value::from(res["content"][0]["text"].as_str().unwrap()) } else { res["structuredContent"].clone() };
    (err, body)
}

#[test]
fn handshake_and_tool_list() {
    let mut s = Session::default();
    let init = rpc(&mut s, 1, "initialize", json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "teste", "version": "1"}}));
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "pneumacad");
    let old = rpc(&mut s, 2, "initialize", json!({"protocolVersion": "1999-01-01"}));
    assert_eq!(old["result"]["protocolVersion"], "2025-06-18");
    // Notificação não tem resposta.
    assert!(s.handle_line(r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#).is_none());
    let tools = rpc(&mut s, 3, "tools/list", json!({}));
    let names: Vec<&str> = tools["result"]["tools"].as_array().unwrap().iter().map(|t| t["name"].as_str().unwrap()).collect();
    for n in ["novo_projeto", "abrir_arquivo", "importar_dxf", "salvar_projeto", "resumo", "listar_elementos", "desenhar", "inserir_componente", "transformar", "matriz", "materiais", "desfazer"] {
        assert!(names.contains(&n), "{n}");
    }
    assert_eq!(rpc(&mut s, 4, "nada", json!({}))["error"]["code"], -32601);
    assert_eq!(serde_json::from_str::<Value>(&s.handle_line("{").unwrap()).unwrap()["error"]["code"], -32700);
}

#[test]
fn draws_edits_and_saves() {
    let mut s = Session::default();
    let (err, msg) = call(&mut s, "desenhar", json!({"tipo": "pipe", "pontos": [[0, 0], [10, 0]]}));
    assert!(err && msg.as_str().unwrap().contains("Nenhum projeto"));
    assert!(!call(&mut s, "novo_projeto", json!({"titulo": "Teste MCP"})).0);
    let (err, pipe) = call(&mut s, "desenhar", json!({"tipo": "pipe", "pontos": [[0, 0], [10, 0]]}));
    assert!(!err, "{pipe}");
    assert_eq!(pipe["propriedades"]["nominal"], "3");
    let (err, c) = call(&mut s, "inserir_componente", json!({"tipo": "consumer", "x": 10, "y": 0, "vazao_m3h": 12.5}));
    assert!(!err, "{c}");
    assert_eq!(c["propriedades"]["flow_m3h"], 12.5);
    let (err, k) = call(&mut s, "inserir_componente", json!({"tipo": "compressor", "x": 0, "y": 0, "rotacao": 95}));
    assert!(!err, "{k}");
    assert_eq!(k["propriedades"]["rotation"], 90);
    assert!(call(&mut s, "desenhar", json!({"tipo": "arc", "pontos": [[0, 0], [1, 1]]})).0);
    assert!(call(&mut s, "desenhar", json!({"tipo": "pipe", "pontos": [[0, 0], [1e9, 0]]})).0);

    let id = pipe["id"].as_str().unwrap();
    let (err, t) = call(&mut s, "transformar", json!({"ids": [id], "operacao": "copiar", "dy": 5}));
    assert!(!err, "{t}");
    let (err, m) = call(&mut s, "matriz", json!({"ids": [id], "linhas": 3, "colunas": 1, "dy": 10}));
    assert!(!err, "{m}");
    assert_eq!(m["copias"], 2);
    let (_, sum) = call(&mut s, "resumo", json!({}));
    assert_eq!(sum["por_tipo"]["pipe"], 4);
    assert_eq!(sum["tronco_m"].as_f64().unwrap().round(), 40.0);
    assert_eq!(sum["consumo_m3h"], 12.5);
    assert!(!call(&mut s, "desfazer", json!({})).0);
    let (_, sum) = call(&mut s, "resumo", json!({}));
    assert_eq!(sum["por_tipo"]["pipe"], 2);

    let (_, list) = call(&mut s, "listar_elementos", json!({"tipo": "pipe"}));
    assert_eq!(list["total"], 2);
    let (err, _) = call(&mut s, "alterar_propriedades", json!({"ids": [id], "propriedades": {"nominal": "1"}}));
    assert!(!err);
    let (_, mat) = call(&mut s, "materiais", json!({}));
    assert_eq!(mat["tubos"].as_array().unwrap().len(), 2);

    let dir = std::env::temp_dir().join(format!("pneumacad-mcp-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("rede");
    let (err, saved) = call(&mut s, "salvar_projeto", json!({"caminho": path.to_str().unwrap()}));
    assert!(!err, "{saved}");
    let file = dir.join("rede.pnm");
    let loaded = pneumacad::model::load_project(&file).unwrap();
    assert_eq!(loaded.title, "Teste MCP");
    assert_eq!(loaded.elements.len(), 4);
    let mut s2 = Session::default();
    let (err, sum) = call(&mut s2, "abrir_arquivo", json!({"caminho": file.to_str().unwrap()}));
    assert!(!err, "{sum}");
    assert_eq!(sum["elementos"], 4);
    let (err, _) = call(&mut s2, "apagar", json!({"ids": [id]}));
    assert!(!err);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn opens_and_imports_dxf() {
    let dxf = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/data/planta-mm.dxf");
    let mut s = Session::default();
    let (err, sum) = call(&mut s, "abrir_arquivo", json!({"caminho": dxf}));
    assert!(!err, "{sum}");
    assert_eq!(sum["titulo"], "planta-mm");
    let n = sum["elementos"].as_u64().unwrap();
    assert!(n >= 10);
    assert_eq!(sum["limites_m"]["x1"].as_f64().unwrap().round(), 12.0);
    let (err, imp) = call(&mut s, "importar_dxf", json!({"caminho": dxf, "unidade": "cm"}));
    assert!(!err, "{imp}");
    let (_, sum) = call(&mut s, "resumo", json!({}));
    assert_eq!(sum["elementos"].as_u64().unwrap(), n + imp["importados"].as_u64().unwrap());
    assert!(call(&mut s, "importar_dxf", json!({"caminho": dxf, "unidade": "km"})).0);
}
