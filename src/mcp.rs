//! Servidor MCP (Model Context Protocol) do PneumaCAD: `pneumacad mcp`.
//!
//! Fala JSON-RPC 2.0 por stdin/stdout, uma mensagem por linha, sem abrir janela.
//! Um agente de IA (Claude Desktop, Claude Code, outros clientes MCP) pode criar e abrir
//! projetos, importar DXF, desenhar, editar, consultar totais e salvar o .pnm, que depois
//! abre normalmente na janela do PneumaCAD.
use crate::model::{self, Element, Point, Project};
use crate::{dxf, edit_ops, elements, engineering, geom, symbols};
use serde_json::{Map, Value, json};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

const PROTOCOLS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];
const MAX_UNDO: usize = 50;
const MAX_LIST: usize = 2000;

/// Estado do servidor: um projeto aberto por vez.
#[derive(Default)]
pub struct Session {
    project: Option<Project>,
    path: Option<PathBuf>,
    dirty: bool,
    undo: Vec<Project>,
}

/// Executa o servidor até o cliente fechar a entrada.
pub fn run_stdio() {
    log::info!(target: "pneumacad::mcp", "Servidor MCP iniciado (versão {})", env!("CARGO_PKG_VERSION"));
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let mut session = Session::default();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = session.handle_line(&line) {
            if writeln!(stdout, "{reply}").and_then(|_| stdout.flush()).is_err() {
                break;
            }
        }
    }
    log::info!(target: "pneumacad::mcp", "Servidor MCP encerrado");
}

fn rpc_error(id: Value, code: i64, message: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}})
}

impl Session {
    /// Trata uma linha recebida e devolve a resposta (ou nada, para notificações).
    pub fn handle_line(&mut self, line: &str) -> Option<String> {
        let msg: Value = match serde_json::from_str(line) {
            Ok(v) => v,
            Err(_) => return Some(rpc_error(Value::Null, -32700, "JSON inválido").to_string()),
        };
        match msg {
            Value::Array(items) => {
                let out: Vec<Value> = items.into_iter().filter_map(|m| self.handle(m)).collect();
                (!out.is_empty()).then(|| Value::Array(out).to_string())
            }
            m => self.handle(m).map(|v| v.to_string()),
        }
    }

    /// Trata uma mensagem JSON-RPC.
    pub fn handle(&mut self, msg: Value) -> Option<Value> {
        let Some(obj) = msg.as_object() else {
            return Some(rpc_error(Value::Null, -32600, "Mensagem inválida"));
        };
        let method = obj.get("method").and_then(Value::as_str).unwrap_or("");
        let id = obj.get("id").cloned();
        let params = obj.get("params").cloned().unwrap_or(Value::Null);
        let Some(id) = id else {
            // Notificação (initialized, cancelled...): nada a responder.
            return None;
        };
        if method.is_empty() {
            // Resposta a algo que não pedimos: ignora.
            return None;
        }
        let result = match method {
            "initialize" => Ok(self.initialize(&params)),
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tool_list()})),
            "tools/call" => self.call(&params),
            "resources/list" => Ok(json!({"resources": []})),
            "prompts/list" => Ok(json!({"prompts": []})),
            _ => Err((-32601, format!("Método desconhecido: {method}"))),
        };
        Some(match result {
            Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
            Err((code, m)) => rpc_error(id, code, &m),
        })
    }

    fn initialize(&self, params: &Value) -> Value {
        let asked = params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOLS[0]);
        let version = if PROTOCOLS.contains(&asked) { asked } else { PROTOCOLS[0] };
        json!({
            "protocolVersion": version,
            "capabilities": {"tools": {"listChanged": false}},
            "serverInfo": {"name": "pneumacad", "title": "PneumaCAD", "version": env!("CARGO_PKG_VERSION")},
            "instructions": "PneumaCAD: projeto de redes de ar comprimido. Coordenadas em metros, X para a direita e Y para baixo (como na tela). Abra ou crie um projeto antes de desenhar, e salve com salvar_projeto para abrir o .pnm na janela do PneumaCAD. Tipos de linha: pipe = linha principal (tronco), branch = linha secundária (ramal), wall = parede. Componentes têm um ponto só."
        })
    }

    fn call(&mut self, params: &Value) -> Result<Value, (i64, String)> {
        let name = params.get("name").and_then(Value::as_str).ok_or((-32602, "Falta o nome da ferramenta.".to_string()))?;
        if !tool_list().iter().any(|t| t["name"] == name) {
            return Err((-32602, format!("Ferramenta desconhecida: {name}")));
        }
        let empty = Map::new();
        let args = params.get("arguments").and_then(Value::as_object).unwrap_or(&empty);
        let outcome = self.run_tool(name, args);
        if let Err(e) = &outcome {
            log::warn!(target: "pneumacad::mcp", "{name}: {e}");
        } else {
            log::info!(target: "pneumacad::mcp", "{name}");
        }
        Ok(match outcome {
            Ok(v) => json!({
                "content": [{"type": "text", "text": serde_json::to_string_pretty(&v).unwrap_or_default()}],
                "structuredContent": v,
                "isError": false
            }),
            Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
        })
    }

    /// Executa uma ferramenta; o erro é uma mensagem para o agente.
    pub fn run_tool(&mut self, name: &str, a: &Map<String, Value>) -> Result<Value, String> {
        match name {
            "novo_projeto" => {
                let mut p = if a.get("exemplo").and_then(Value::as_bool).unwrap_or(false) { model::example_project() } else { Project::default() };
                if let Some(t) = opt_str(a, "titulo")? {
                    p.title = t.chars().take(200).collect();
                }
                self.replace(p, None, true);
                self.summary()
            }
            "abrir_arquivo" => {
                let path = PathBuf::from(req_str(a, "caminho")?);
                if is_dxf(&path) {
                    let (els, notes) = read_dxf(&path, a, 0)?;
                    let mut p = Project { title: stem(&path), ..Default::default() };
                    p.elements = els;
                    self.replace(p, None, true);
                    let mut s = self.summary()?;
                    s["avisos"] = json!(notes);
                    Ok(s)
                } else {
                    let p = model::load_project(&path)?;
                    self.replace(p, Some(path), false);
                    self.summary()
                }
            }
            "importar_dxf" => {
                let path = PathBuf::from(req_str(a, "caminho")?);
                let existing = self.project_ref()?.elements.len();
                let (els, notes) = read_dxf(&path, a, existing)?;
                let n = els.len();
                let ids: Vec<String> = els.iter().map(|e| e.id.clone()).collect();
                self.change(|p| {
                    p.elements.extend(els);
                    Ok(())
                })?;
                Ok(json!({"importados": n, "ids": ids, "avisos": notes}))
            }
            "salvar_projeto" => {
                let path = match opt_str(a, "caminho")? {
                    Some(c) => {
                        let mut p = PathBuf::from(c);
                        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
                        if ext != "pnm" && ext != "pneuma" {
                            p.set_extension("pnm");
                        }
                        p
                    }
                    None => self.path.clone().ok_or("Informe o caminho: o projeto ainda não foi salvo.")?,
                };
                model::save_project(self.project_ref()?, &path)?;
                self.path = Some(path.clone());
                self.dirty = false;
                Ok(json!({"salvo_em": path.display().to_string()}))
            }
            "resumo" => self.summary(),
            "listar_elementos" => {
                let p = self.project_ref()?;
                let kind = opt_str(a, "tipo")?;
                let layer = opt_str(a, "camada")?;
                let limit = a.get("limite").and_then(Value::as_u64).map(|v| v as usize).unwrap_or(200).clamp(1, MAX_LIST);
                let skip = a.get("pular").and_then(Value::as_u64).unwrap_or(0) as usize;
                let matches: Vec<&Element> = p
                    .elements
                    .iter()
                    .filter(|e| kind.as_deref().is_none_or(|k| e.kind == k))
                    .filter(|e| layer.as_deref().is_none_or(|l| e.layer == l))
                    .collect();
                let page: Vec<Value> = matches.iter().skip(skip).take(limit).map(|e| element_json(e)).collect();
                Ok(json!({"total": matches.len(), "pular": skip, "elementos": page}))
            }
            "desenhar" => {
                let kind = req_str(a, "tipo")?;
                if !model::is_line_kind(&kind) && !model::is_shape_kind(&kind) && kind != "text" {
                    return Err(format!("Tipo de desenho inválido: {kind}. Para componentes use inserir_componente."));
                }
                let points = points_arg(a, "pontos")?;
                let mut extra = a.get("propriedades").and_then(Value::as_object).cloned().unwrap_or_default();
                if kind == "text" {
                    if let Some(t) = opt_str(a, "texto")? {
                        extra.insert("label".into(), Value::from(t));
                    }
                }
                let layer = opt_str(a, "camada")?;
                let e = self.new_element(&kind, points, 0, extra, layer)?;
                self.add(e)
            }
            "inserir_componente" => {
                let kind = req_str(a, "tipo")?;
                if !symbols::has_symbol(&kind) {
                    return Err(format!("Componente desconhecido: {kind}."));
                }
                let x = req_num(a, "x")?;
                let y = req_num(a, "y")?;
                let rot = a.get("rotacao").and_then(Value::as_f64).unwrap_or(0.0);
                let rot = (((rot / 90.0).round() as i64) * 90).rem_euclid(360);
                let mut extra = a.get("propriedades").and_then(Value::as_object).cloned().unwrap_or_default();
                if let Some(l) = opt_str(a, "rotulo")? {
                    extra.insert("label".into(), Value::from(l));
                }
                if let Some(q) = a.get("vazao_m3h").and_then(Value::as_f64) {
                    extra.insert("flow_m3h".into(), Value::from(q));
                }
                let e = self.new_element(&kind, vec![[x, y]], rot, extra, None)?;
                self.add(e)
            }
            "alterar_propriedades" => {
                let ids = ids_arg(a)?;
                let props = a.get("propriedades").and_then(Value::as_object).cloned().ok_or("Falta propriedades.")?;
                if props.contains_key("id") {
                    return Err("O id não pode ser alterado.".into());
                }
                self.change(|p| {
                    let mut changed = vec![];
                    for e in p.elements.iter().filter(|e| ids.contains(&e.id)) {
                        let mut e = e.clone();
                        for (k, v) in &props {
                            if v.is_null() {
                                e.props.remove(k);
                            } else {
                                e.props.insert(k.clone(), v.clone());
                            }
                        }
                        changed.push(e);
                    }
                    let changed = elements::checked(p, changed)?;
                    for c in changed {
                        if let Some(e) = p.find_mut(&c.id) {
                            *e = c;
                        }
                    }
                    Ok(())
                })?;
                Ok(json!({"alterados": ids.len()}))
            }
            "apagar" => {
                let ids = ids_arg(a)?;
                let mut n = 0;
                self.change(|p| {
                    let before = p.elements.len();
                    p.elements.retain(|e| !ids.contains(&e.id));
                    n = before - p.elements.len();
                    Ok(())
                })?;
                Ok(json!({"apagados": n}))
            }
            "transformar" => self.transform(a),
            "matriz" => self.array(a),
            "desfazer" => {
                let prev = self.undo.pop().ok_or("Nada para desfazer.")?;
                self.project = Some(prev);
                self.dirty = true;
                self.summary()
            }
            "materiais" => self.materials(),
            _ => Err(format!("Ferramenta desconhecida: {name}")),
        }
    }

    fn project_ref(&self) -> Result<&Project, String> {
        self.project.as_ref().ok_or_else(|| "Nenhum projeto aberto. Use novo_projeto ou abrir_arquivo.".into())
    }

    fn replace(&mut self, p: Project, path: Option<PathBuf>, dirty: bool) {
        self.project = Some(p);
        self.path = path;
        self.dirty = dirty;
        self.undo.clear();
    }

    /// Aplica uma mudança com um passo de desfazer; nada muda se `f` falhar.
    fn change(&mut self, f: impl FnOnce(&mut Project) -> Result<(), String>) -> Result<(), String> {
        let current = self.project.as_ref().ok_or("Nenhum projeto aberto. Use novo_projeto ou abrir_arquivo.")?;
        let mut work = current.clone();
        f(&mut work)?;
        if work.elements.len() > model::MAX_ELEMENTS {
            return Err("O projeto não pode exceder 20.000 elementos.".into());
        }
        let before = std::mem::replace(self.project.as_mut().unwrap(), work);
        self.undo.push(before);
        if self.undo.len() > MAX_UNDO {
            self.undo.remove(0);
        }
        self.dirty = true;
        Ok(())
    }

    fn new_element(&self, kind: &str, points: Vec<Point>, rot: i64, extra: Map<String, Value>, layer: Option<String>) -> Result<Element, String> {
        let p = self.project_ref()?;
        let (min, max) = model::point_rule(kind);
        if points.len() < min || points.len() > max {
            return Err(format!("{} precisa de {} ponto(s).", model::kind_name(kind), if min == max { min.to_string() } else { format!("{min} a {max}") }));
        }
        let layer = match layer {
            Some(l) if model::is_known_layer(&l) => l,
            Some(l) => return Err(format!("Camada desconhecida: {l}.")),
            None => model::default_layer(kind).to_string(),
        };
        if p.locked_layers().contains(&layer) {
            return Err("A camada está bloqueada.".into());
        }
        let mut props = elements::default_props(&p.elements, kind, rot, model::WALL_THICKNESS, Map::new());
        props.extend(extra);
        let e = Element::new(kind, &layer, points, props);
        elements::checked(p, vec![e]).map(|mut v| v.remove(0))
    }

    fn add(&mut self, e: Element) -> Result<Value, String> {
        let out = element_json(&e);
        self.change(|p| {
            p.elements.push(e);
            Ok(())
        })?;
        Ok(out)
    }

    fn transform(&mut self, a: &Map<String, Value>) -> Result<Value, String> {
        let ids = ids_arg(a)?;
        let op = req_str(a, "operacao")?;
        let keep = a.get("manter_original").and_then(Value::as_bool).unwrap_or(op == "copiar");
        let pt = |key: &str| -> Result<Point, String> { point_value(a.get(key).ok_or(format!("Falta {key}."))?).ok_or(format!("{key} deve ser [x, y].")) };
        let dx = a.get("dx").and_then(Value::as_f64).unwrap_or(0.0);
        let dy = a.get("dy").and_then(Value::as_f64).unwrap_or(0.0);
        let f: Box<dyn Fn(&mut Element) -> bool> = match op.as_str() {
            "mover" | "copiar" => Box::new(move |e| {
                edit_ops::translate(e, dx, dy);
                true
            }),
            "girar" => {
                let c = pt("centro")?;
                let ang = req_num(a, "angulo")?;
                Box::new(move |e| edit_ops::rotate(e, c, ang))
            }
            "espelhar" => {
                let axis = points_arg(a, "eixo")?;
                if axis.len() != 2 || model::dist(axis[0], axis[1]) < 1e-9 {
                    return Err("eixo deve ter dois pontos diferentes.".into());
                }
                Box::new(move |e| edit_ops::mirror(e, axis[0], axis[1]))
            }
            "escala" => {
                let c = pt("centro")?;
                let k = req_num(a, "fator")?;
                if !(k > 1e-6 && k < 1e6) {
                    return Err("fator deve ser positivo.".into());
                }
                Box::new(move |e| edit_ops::scale(e, c, k))
            }
            _ => return Err("operacao deve ser mover, copiar, girar, espelhar ou escala.".into()),
        };
        let mut skipped = 0;
        let mut new_ids = vec![];
        self.change(|p| {
            let mut out = vec![];
            for e in p.elements.iter().filter(|e| ids.contains(&e.id)) {
                let mut c = e.clone();
                if keep {
                    c.id = model::new_id();
                }
                if f(&mut c) {
                    out.push(c);
                } else {
                    skipped += 1;
                }
            }
            if out.is_empty() {
                return Err("Nenhum elemento pôde ser transformado.".into());
            }
            let out = elements::checked(p, out)?;
            new_ids = out.iter().map(|e| e.id.clone()).collect();
            if keep {
                elements::add_copies(p, out);
            } else {
                for c in out {
                    if let Some(e) = p.find_mut(&c.id) {
                        *e = c;
                    }
                }
            }
            Ok(())
        })?;
        Ok(json!({"alterados": new_ids.len(), "ids": new_ids, "ignorados": skipped}))
    }

    fn array(&mut self, a: &Map<String, Value>) -> Result<Value, String> {
        let ids = ids_arg(a)?;
        let kind = opt_str(a, "tipo")?.unwrap_or_else(|| "retangular".into());
        let mut n = 0;
        self.change(|p| {
            let sel: Vec<Element> = p.elements.iter().filter(|e| ids.contains(&e.id)).cloned().collect();
            if sel.is_empty() {
                return Err("Nenhum elemento com esses ids.".into());
            }
            let copies = match kind.as_str() {
                "retangular" => {
                    let rows = a.get("linhas").and_then(Value::as_u64).unwrap_or(1) as usize;
                    let cols = a.get("colunas").and_then(Value::as_u64).unwrap_or(1) as usize;
                    if rows == 0 || cols == 0 || rows * cols > 1000 {
                        return Err("linhas × colunas deve ficar entre 1 e 1000.".into());
                    }
                    let dx = a.get("dx").and_then(Value::as_f64).unwrap_or(0.0);
                    let dy = a.get("dy").and_then(Value::as_f64).unwrap_or(0.0);
                    edit_ops::array_rect(&sel, rows, cols, dx, dy)
                }
                "polar" => {
                    let c = a.get("centro").and_then(point_value).ok_or("centro deve ser [x, y].")?;
                    let count = a.get("quantidade").and_then(Value::as_u64).unwrap_or(0) as usize;
                    if !(2..=1000).contains(&count) {
                        return Err("quantidade deve ficar entre 2 e 1000.".into());
                    }
                    let ang = a.get("angulo").and_then(Value::as_f64).unwrap_or(360.0);
                    edit_ops::array_polar(&sel, c, count, ang)
                }
                _ => return Err("tipo deve ser retangular ou polar.".into()),
            };
            if p.elements.len() + copies.len() > model::MAX_ELEMENTS {
                return Err("A matriz passaria do limite de 20.000 elementos.".into());
            }
            let copies = elements::checked(p, copies)?;
            n = copies.len();
            elements::add_copies(p, copies);
            Ok(())
        })?;
        Ok(json!({"copias": n}))
    }

    fn summary(&self) -> Result<Value, String> {
        let p = self.project_ref()?;
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        let mut layers: BTreeMap<&str, usize> = BTreeMap::new();
        let mut bounds: Option<[f64; 4]> = None;
        for e in &p.elements {
            *kinds.entry(e.kind.as_str()).or_default() += 1;
            *layers.entry(e.layer.as_str()).or_default() += 1;
            let b = geom::bounds(e);
            bounds = Some(match bounds {
                None => b,
                Some(o) => [o[0].min(b[0]), o[1].min(b[1]), o[2].max(b[2]), o[3].max(b[3])],
            });
        }
        let t = engineering::totals(p);
        Ok(json!({
            "titulo": p.title,
            "arquivo": self.path.as_ref().map(|p| p.display().to_string()),
            "alteracoes_nao_salvas": self.dirty,
            "elementos": p.elements.len(),
            "por_tipo": kinds,
            "por_camada": layers,
            "limites_m": bounds.map(|b| json!({"x0": round3(b[0]), "y0": round3(b[1]), "x1": round3(b[2]), "y1": round3(b[3])})),
            "tronco_m": round3(t.main_m),
            "ramais_m": round3(t.branch_m),
            "consumo_m3h": round3(t.demand_m3h),
            "pontos_de_consumo": t.consumers,
            "tipo_de_rede": p.network_type,
        }))
    }

    fn materials(&self) -> Result<Value, String> {
        let p = self.project_ref()?;
        let mut pipes: BTreeMap<(String, String, String), f64> = BTreeMap::new();
        let mut parts: BTreeMap<String, usize> = BTreeMap::new();
        for e in &p.elements {
            if matches!(e.kind.as_str(), "pipe" | "branch") {
                *pipes.entry((model::kind_name(&e.kind).to_string(), e.str_prop("nominal").to_string(), e.str_prop("material").to_string())).or_default() += e.length_3d_m();
            } else if symbols::has_symbol(&e.kind) {
                *parts.entry(model::kind_name(&e.kind).to_string()).or_default() += 1;
            }
        }
        let tubes: Vec<Value> = pipes
            .into_iter()
            .map(|((k, n, m), len)| json!({"linha": k, "diametro_nominal": n, "material": m, "comprimento_m": round3(len)}))
            .collect();
        Ok(json!({"tubos": tubes, "componentes": parts, "consumo_m3h": round3(p.demand_m3h())}))
    }
}

fn round3(v: f64) -> f64 {
    (v * 1000.0).round() / 1000.0
}

fn element_json(e: &Element) -> Value {
    json!({
        "id": e.id,
        "tipo": e.kind,
        "nome": model::kind_name(&e.kind),
        "camada": e.layer,
        "pontos": e.points.iter().map(|p| [round3(p[0]), round3(p[1])]).collect::<Vec<_>>(),
        "propriedades": e.props,
    })
}

fn is_dxf(p: &Path) -> bool {
    p.extension().and_then(|e| e.to_str()).is_some_and(|e| e.eq_ignore_ascii_case("dxf"))
}

fn stem(p: &Path) -> String {
    p.file_stem().and_then(|s| s.to_str()).unwrap_or("Desenho DXF").chars().take(200).collect()
}

fn read_dxf(path: &Path, a: &Map<String, Value>, existing: usize) -> Result<(Vec<Element>, Vec<String>), String> {
    let d = dxf::read(path)?;
    if d.shapes.is_empty() {
        return Err("O DXF não contém geometria visível suportada no espaço Modelo.".into());
    }
    let unit = match opt_str(a, "unidade")? {
        Some(u) => dxf::UNITS.iter().find(|(c, _, _)| *c == u).map(|(c, _, _)| *c).ok_or("unidade deve ser m, cm, mm, in ou ft.")?,
        None => d.guess_units(),
    };
    let to_origin = a.get("levar_para_origem").and_then(Value::as_bool).unwrap_or_else(|| dxf::far_from_origin(&d, unit));
    let origin = if to_origin { dxf::origin_to_zero(&d, unit) } else { [0.0, 0.0] };
    let source = path.file_name().and_then(|s| s.to_str()).unwrap_or("desenho.dxf");
    let imp = dxf::convert(&d, unit, origin, source, existing)?;
    let mut notes = imp.notes;
    notes.insert(0, format!("Unidade usada: {unit}."));
    Ok((imp.elements, notes))
}

fn req_str(a: &Map<String, Value>, key: &str) -> Result<String, String> {
    opt_str(a, key)?.ok_or(format!("Falta {key}."))
}

fn opt_str(a: &Map<String, Value>, key: &str) -> Result<Option<String>, String> {
    match a.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("{key} deve ser texto.")),
    }
}

fn req_num(a: &Map<String, Value>, key: &str) -> Result<f64, String> {
    a.get(key).and_then(Value::as_f64).filter(|v| v.is_finite()).ok_or(format!("{key} deve ser um número."))
}

fn point_value(v: &Value) -> Option<Point> {
    let arr = v.as_array()?;
    if arr.len() != 2 {
        return None;
    }
    let x = arr[0].as_f64()?;
    let y = arr[1].as_f64()?;
    (x.is_finite() && y.is_finite() && x.abs() < 1e6 && y.abs() < 1e6).then_some([x, y])
}

fn points_arg(a: &Map<String, Value>, key: &str) -> Result<Vec<Point>, String> {
    let arr = a.get(key).and_then(Value::as_array).ok_or(format!("{key} deve ser uma lista de [x, y]."))?;
    arr.iter().map(|v| point_value(v).ok_or(format!("Cada item de {key} deve ser [x, y] em metros."))).collect()
}

fn ids_arg(a: &Map<String, Value>) -> Result<Vec<String>, String> {
    let arr = a.get("ids").and_then(Value::as_array).ok_or("ids deve ser uma lista.")?;
    let ids: Vec<String> = arr.iter().filter_map(|v| v.as_str().map(String::from)).collect();
    if ids.is_empty() {
        return Err("Informe ao menos um id.".into());
    }
    Ok(ids)
}

fn schema(props: Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required})
}

/// Lista das ferramentas com seus esquemas de entrada.
pub fn tool_list() -> Vec<Value> {
    let point = json!({"type": "array", "items": {"type": "number"}, "minItems": 2, "maxItems": 2});
    let points = json!({"type": "array", "items": point});
    let ids = json!({"type": "array", "items": {"type": "string"}, "description": "ids dos elementos (veja listar_elementos)"});
    let draw_kinds: Vec<&str> = model::LINE_KINDS.iter().chain(model::SHAPE_KINDS.iter()).copied().chain(["text"]).collect();
    let components: Vec<&str> = model::KINDS.iter().map(|(k, _)| *k).filter(|k| symbols::has_symbol(k)).collect();
    let layers: Vec<&str> = model::LAYERS.iter().map(|(k, _)| *k).collect();
    let units: Vec<&str> = dxf::UNITS.iter().map(|(c, _, _)| *c).collect();
    let dxf_opts = json!({
        "caminho": {"type": "string", "description": "caminho do arquivo"},
        "unidade": {"type": "string", "enum": units, "description": "unidade do DXF; sem ela usa a do arquivo ou um palpite"},
        "levar_para_origem": {"type": "boolean", "description": "desloca o desenho para perto de (0; 0)"}
    });
    let tool = |name: &str, title: &str, desc: &str, input: Value, read_only: bool| {
        json!({"name": name, "title": title, "description": desc, "inputSchema": input,
               "annotations": {"readOnlyHint": read_only, "destructiveHint": false, "openWorldHint": false}})
    };
    vec![
        tool("novo_projeto", "Novo projeto", "Cria um projeto vazio (ou o exemplo da fábrica modelo) e o deixa aberto.",
            schema(json!({"titulo": {"type": "string"}, "exemplo": {"type": "boolean"}}), &[]), false),
        tool("abrir_arquivo", "Abrir arquivo", "Abre um projeto .pnm ou um desenho .dxf (o DXF vira um projeto novo, na camada Planta baixa).",
            schema(dxf_opts.clone(), &["caminho"]), true),
        tool("importar_dxf", "Importar DXF", "Insere um desenho .dxf no projeto aberto, na camada Planta baixa.",
            schema(dxf_opts, &["caminho"]), false),
        tool("salvar_projeto", "Salvar projeto", "Salva o projeto aberto como .pnm. Sem caminho, salva no arquivo de onde veio.",
            schema(json!({"caminho": {"type": "string"}}), &[]), false),
        tool("resumo", "Resumo do projeto", "Título, contagem por tipo e camada, limites do desenho e totais da rede (tronco, ramais, consumo).",
            schema(json!({}), &[]), true),
        tool("listar_elementos", "Listar elementos", "Lista elementos com id, tipo, camada, pontos (m) e propriedades.",
            schema(json!({"tipo": {"type": "string"}, "camada": {"type": "string", "enum": layers}, "limite": {"type": "integer", "minimum": 1, "maximum": MAX_LIST}, "pular": {"type": "integer", "minimum": 0}}), &[]), true),
        tool("desenhar", "Desenhar", "Desenha um elemento de linha ou forma. pipe e branch são a rede de ar (2 pontos, com nominal, material, height_m, flow_m3h nas propriedades); wall, line, dimension, room, rect, circle e ellipse usam 2 pontos; arc usa 3; polyline de 2 a 2000; text usa 1 ponto e o campo texto.",
            schema(json!({"tipo": {"type": "string", "enum": draw_kinds}, "pontos": points, "texto": {"type": "string"}, "camada": {"type": "string", "enum": layers}, "propriedades": {"type": "object"}}), &["tipo", "pontos"]), false),
        tool("inserir_componente", "Inserir componente", "Insere um componente pneumático ISO 1219 num ponto. A designação (C1, F2...) é automática.",
            schema(json!({"tipo": {"type": "string", "enum": components}, "x": {"type": "number"}, "y": {"type": "number"}, "rotacao": {"type": "number", "description": "graus, múltiplo de 90"}, "rotulo": {"type": "string"}, "vazao_m3h": {"type": "number"}, "propriedades": {"type": "object"}}), &["tipo", "x", "y"]), false),
        tool("alterar_propriedades", "Alterar propriedades", "Muda propriedades de elementos (null remove a propriedade).",
            schema(json!({"ids": ids, "propriedades": {"type": "object"}}), &["ids", "propriedades"]), false),
        tool("apagar", "Apagar", "Apaga elementos pelo id. Desfaça com desfazer.",
            schema(json!({"ids": ids}), &["ids"]), false),
        tool("transformar", "Mover, copiar, girar, espelhar ou escalar", "mover/copiar usam dx e dy; girar usa centro e angulo (graus); espelhar usa eixo (dois pontos); escala usa centro e fator. manter_original cria cópias.",
            schema(json!({"ids": ids, "operacao": {"type": "string", "enum": ["mover", "copiar", "girar", "espelhar", "escala"]}, "dx": {"type": "number"}, "dy": {"type": "number"}, "centro": point, "angulo": {"type": "number"}, "eixo": points, "fator": {"type": "number"}, "manter_original": {"type": "boolean"}}), &["ids", "operacao"]), false),
        tool("matriz", "Matriz", "Copia elementos em matriz retangular (linhas, colunas, dx, dy) ou polar (centro, quantidade, angulo).",
            schema(json!({"ids": ids, "tipo": {"type": "string", "enum": ["retangular", "polar"]}, "linhas": {"type": "integer"}, "colunas": {"type": "integer"}, "dx": {"type": "number"}, "dy": {"type": "number"}, "centro": point, "quantidade": {"type": "integer"}, "angulo": {"type": "number"}}), &["ids"]), false),
        tool("desfazer", "Desfazer", "Desfaz a última alteração feita por este servidor.", schema(json!({}), &[]), false),
        tool("materiais", "Lista de materiais", "Comprimento de tubo por linha, diâmetro nominal e material, contagem de componentes e consumo total.",
            schema(json!({}), &[]), true),
    ]
}
