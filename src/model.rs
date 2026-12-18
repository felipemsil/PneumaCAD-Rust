//! Modelo independente da interface. Todas as coordenadas são em metros.
//!
//! O arquivo `.pnm` (e o formato anterior `.pneuma`) é o mesmo JSON da versão em Python:
//! `{"format": "pneumacad", "version": 1, "units": "m", "title", "network_type", "settings", "elements"}`.
//! Propriedades e configurações que esta versão ainda não usa (memorial de cálculo, fluxograma,
//! referência DXF, tabelas de exportação...) são guardadas como vieram e gravadas de volta sem perda.
use serde_json::{Map, Value};
use std::path::Path;

pub type Point = [f64; 2];
pub type Props = Map<String, Value>;

pub const MAX_PROJECT_BYTES: u64 = 20_000_000;
pub const MAX_ELEMENTS: usize = 20_000;
pub const WALL_THICKNESS: f64 = 0.20;

/// Camadas na ordem de desenho, com o nome mostrado.
pub const LAYERS: [(&str, &str); 6] = [
    ("building", "Planta baixa"),
    ("main", "Linha principal"),
    ("branch", "Linhas secundárias"),
    ("equipment", "Equipamentos"),
    ("dimensions", "Cotas"),
    ("annotations", "Anotações"),
];

pub const KINDS: [(&str, &str); 26] = [
    ("wall", "Parede"),
    ("room", "Ambiente"),
    ("pipe", "Linha principal"),
    ("branch", "Linha secundária"),
    ("dimension", "Cota"),
    ("text", "Texto"),
    ("compressor", "Compressor"),
    ("receiver", "Reservatório"),
    ("dryer", "Secador"),
    ("filter", "Filtro"),
    ("regulator", "Regulador"),
    ("lubricator", "Lubrificador"),
    ("drain", "Purgador"),
    ("valve", "Válvula de bloqueio"),
    ("consumer", "Ponto de consumo"),
    ("aftercooler", "Resfriador posterior"),
    ("separator", "Separador de condensados"),
    ("oil_separator", "Separador água/óleo"),
    ("gauge", "Manômetro"),
    ("frl", "Unidade de conservação"),
    ("line", "Linha auxiliar"),
    ("polyline", "Polilinha"),
    ("circle", "Círculo"),
    ("arc", "Arco"),
    ("ellipse", "Elipse"),
    ("rect", "Retângulo"),
];

pub const LINE_KINDS: [&str; 6] = ["wall", "room", "pipe", "branch", "dimension", "line"];
pub const SHAPE_KINDS: [&str; 5] = ["polyline", "arc", "circle", "ellipse", "rect"];
pub const LINETYPES: [&str; 5] = ["continuous", "dashed", "hidden", "dashdot", "dotted"];
pub const HATCHES: [&str; 3] = ["diagonal", "cross", "solid"];
pub const NETWORK_TYPES: [&str; 3] = ["open", "ring", "combined"];

pub fn kind_name(kind: &str) -> &'static str {
    KINDS.iter().find(|(k, _)| *k == kind).map(|(_, n)| *n).unwrap_or("Elemento")
}

pub fn layer_name(layer: &str) -> &'static str {
    LAYERS.iter().find(|(k, _)| *k == layer).map(|(_, n)| *n).unwrap_or("Camada")
}

pub fn is_known_kind(kind: &str) -> bool {
    KINDS.iter().any(|(k, _)| *k == kind)
}

pub fn is_known_layer(layer: &str) -> bool {
    LAYERS.iter().any(|(k, _)| *k == layer)
}

pub fn is_line_kind(kind: &str) -> bool {
    LINE_KINDS.contains(&kind)
}

pub fn is_shape_kind(kind: &str) -> bool {
    SHAPE_KINDS.contains(&kind)
}

/// Quantidade de pontos aceita por tipo: (mínimo, máximo).
pub fn point_rule(kind: &str) -> (usize, usize) {
    match kind {
        "polyline" => (2, 2000),
        "arc" => (3, 3),
        "circle" | "ellipse" | "rect" => (2, 2),
        k if is_line_kind(k) => (2, 2),
        _ => (1, 1),
    }
}

/// Camada padrão de cada tipo de elemento novo.
pub fn default_layer(kind: &str) -> &'static str {
    match kind {
        "wall" | "room" | "rect" | "circle" | "ellipse" | "polyline" | "arc" => "building",
        "pipe" => "main",
        "branch" => "branch",
        "dimension" => "dimensions",
        "text" | "line" => "annotations",
        _ => "equipment",
    }
}

pub fn default_settings() -> Map<String, Value> {
    let mut m = Map::new();
    m.insert("grid_m".into(), Value::from(0.01));
    m.insert("pressure_kgf_cm2".into(), Value::from(9.0));
    m.insert("drop_kgf_cm2".into(), Value::from(0.3));
    m.insert("expansion_percent".into(), Value::from(60.0));
    m.insert("source_file".into(), Value::from("eca0001_-_aula_03_04.pptx"));
    m.insert("source_slides".into(), Value::from("17–28, 33–45 e 46–60"));
    m.insert("purchase_margin_percent".into(), Value::from(0.0));
    m.insert("locked_layers".into(), Value::Array(vec![]));
    m
}

#[derive(Clone, Debug, PartialEq)]
pub struct Element {
    pub id: String,
    pub kind: String,
    pub layer: String,
    pub points: Vec<Point>,
    pub props: Props,
}

pub fn dist(a: Point, b: Point) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

impl Element {
    pub fn new(kind: &str, layer: &str, points: Vec<Point>, props: Props) -> Self {
        Element { id: new_id(), kind: kind.into(), layer: layer.into(), points, props }
    }

    pub fn length_m(&self) -> f64 {
        self.points.windows(2).map(|w| dist(w[0], w[1])).sum()
    }

    /// Comprimento real quando as duas elevações foram declaradas.
    pub fn length_3d_m(&self) -> f64 {
        if matches!(self.kind.as_str(), "pipe" | "branch") {
            if let (Some(a), Some(b)) = (self.num("start_elevation_m"), self.num("end_elevation_m")) {
                return self.length_m().hypot(b - a);
            }
        }
        self.length_m()
    }

    pub fn str_prop(&self, key: &str) -> &str {
        self.props.get(key).and_then(Value::as_str).unwrap_or("")
    }

    pub fn num(&self, key: &str) -> Option<f64> {
        self.props.get(key).and_then(Value::as_f64)
    }

    pub fn bool_prop(&self, key: &str) -> bool {
        self.props.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    pub fn label(&self) -> &str {
        self.str_prop("label")
    }

    pub fn rotation(&self) -> f64 {
        self.num("rotation").unwrap_or(0.0)
    }

    pub fn is_symbol(&self) -> bool {
        self.points.len() == 1 && self.kind != "text"
    }

    fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("id".into(), Value::from(self.id.clone()));
        m.insert("kind".into(), Value::from(self.kind.clone()));
        m.insert("layer".into(), Value::from(self.layer.clone()));
        m.insert(
            "points".into(),
            Value::Array(self.points.iter().map(|p| Value::Array(vec![num_value(p[0]), num_value(p[1])])).collect()),
        );
        m.insert("props".into(), Value::Object(self.props.clone()));
        Value::Object(m)
    }
}

fn num_value(v: f64) -> Value {
    serde_json::Number::from_f64(v).map(Value::Number).unwrap_or(Value::Null)
}

pub fn new_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub title: String,
    pub network_type: String,
    pub elements: Vec<Element>,
    pub settings: Map<String, Value>,
}

impl Default for Project {
    fn default() -> Self {
        Project {
            title: "Novo projeto".into(),
            network_type: "ring".into(),
            elements: vec![],
            settings: default_settings(),
        }
    }
}

fn is_finite_number(v: &Value) -> bool {
    v.as_f64().is_some_and(f64::is_finite)
}

fn err<T>(msg: impl Into<String>) -> Result<T, String> {
    Err(msg.into())
}

impl Project {
    pub fn to_value(&self) -> Value {
        let mut m = Map::new();
        m.insert("format".into(), Value::from("pneumacad"));
        m.insert("version".into(), Value::from(1));
        m.insert("units".into(), Value::from("m"));
        m.insert("title".into(), Value::from(self.title.clone()));
        m.insert("network_type".into(), Value::from(self.network_type.clone()));
        m.insert("settings".into(), Value::Object(self.settings.clone()));
        m.insert("elements".into(), Value::Array(self.elements.iter().map(Element::to_value).collect()));
        Value::Object(m)
    }

    /// Lê e valida um projeto, com as mesmas regras da versão em Python (model.Project.from_dict).
    pub fn from_value(data: &Value) -> Result<Project, String> {
        let Some(obj) = data.as_object() else { return err("Este arquivo não é um projeto PneumaCAD.") };
        if obj.get("format").and_then(Value::as_str) != Some("pneumacad") {
            return err("Este arquivo não é um projeto PneumaCAD.");
        }
        let version_ok = obj.get("version").is_some_and(|v| v.is_i64() && v.as_i64() == Some(1));
        if !version_ok || obj.get("units").and_then(Value::as_str) != Some("m") {
            return err("Versão ou unidade do projeto não suportada.");
        }
        let title = match obj.get("title").and_then(Value::as_str) {
            Some(t) if !t.trim().is_empty() && t.chars().count() <= 200 => t.to_string(),
            _ => return err("Nome do projeto inválido (máximo de 200 caracteres)."),
        };
        let network = match obj.get("network_type") {
            None => "ring".to_string(),
            Some(v) => match v.as_str() {
                Some(s) if NETWORK_TYPES.contains(&s) => s.to_string(),
                _ => return err("Tipo de rede inválido."),
            },
        };
        let empty = vec![];
        let raw_elements = match obj.get("elements") {
            None => &empty,
            Some(Value::Array(a)) if a.len() <= MAX_ELEMENTS => a,
            _ => return err("Lista de elementos inválida ou maior que 20.000 itens."),
        };
        let mut ids = std::collections::HashSet::new();
        let mut elements = Vec::with_capacity(raw_elements.len());
        for raw in raw_elements {
            let element = parse_element(raw)?;
            if !ids.insert(element.id.clone()) {
                return err("Identificador de elemento ausente ou duplicado.");
            }
            elements.push(element);
        }
        let settings = match obj.get("settings") {
            None => Map::new(),
            Some(Value::Object(s)) => s.clone(),
            Some(_) => return err("Configurações inválidas."),
        };
        let settings = validate_settings(settings)?;
        Ok(Project { title, network_type: network, elements, settings })
    }

    pub fn find(&self, id: &str) -> Option<&Element> {
        self.elements.iter().find(|e| e.id == id)
    }

    pub fn find_mut(&mut self, id: &str) -> Option<&mut Element> {
        self.elements.iter_mut().find(|e| e.id == id)
    }

    pub fn total_length(&self, kind: &str) -> f64 {
        self.elements.iter().filter(|e| e.kind == kind).map(Element::length_m).sum()
    }

    pub fn demand_m3h(&self) -> f64 {
        self.elements.iter().filter(|e| e.kind == "consumer").filter_map(|e| e.num("flow_m3h")).sum()
    }

    pub fn grid_m(&self) -> f64 {
        self.settings.get("grid_m").and_then(Value::as_f64).unwrap_or(0.01)
    }

    pub fn locked_layers(&self) -> Vec<String> {
        self.settings
            .get("locked_layers")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default()
    }

    pub fn set_layer_locked(&mut self, layer: &str, locked: bool) {
        let mut list = self.locked_layers();
        list.retain(|l| l != layer);
        if locked {
            list.push(layer.to_string());
        }
        // Mantém a ordem das camadas, como o Python.
        let ordered: Vec<Value> =
            LAYERS.iter().filter(|(k, _)| list.iter().any(|l| l == k)).map(|(k, _)| Value::from(*k)).collect();
        self.settings.insert("locked_layers".into(), Value::Array(ordered));
    }

    /// JSON formatado como o Python grava (indentação de 2 espaços, UTF-8 sem escapes).
    pub fn to_json(&self) -> Result<String, String> {
        // Revalida antes de gravar, como save_project faz no Python.
        let checked = Project::from_value(&self.to_value())?;
        serde_json::to_string_pretty(&checked.to_value()).map_err(|e| e.to_string())
    }
}

fn parse_element(raw: &Value) -> Result<Element, String> {
    let Some(obj) = raw.as_object() else { return err("Elemento inválido.") };
    let id = match obj.get("id").and_then(Value::as_str) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => return err("Identificador de elemento ausente ou duplicado."),
    };
    let kind = obj.get("kind").and_then(Value::as_str).unwrap_or("");
    let layer = obj.get("layer").and_then(Value::as_str).unwrap_or("");
    if !is_known_kind(kind) || !is_known_layer(layer) {
        return err("Tipo ou camada de elemento desconhecido.");
    }
    let (low, high) = point_rule(kind);
    let raw_points = match obj.get("points").and_then(Value::as_array) {
        Some(p) if (low..=high).contains(&p.len()) => p,
        _ => return err(format!("Geometria inválida para {}.", kind_name(kind))),
    };
    let mut points = Vec::with_capacity(raw_points.len());
    for p in raw_points {
        let Some(pair) = p.as_array().filter(|a| a.len() == 2) else { return err("Coordenada inválida.") };
        let mut xy = [0.0; 2];
        for (i, v) in pair.iter().enumerate() {
            match v.as_f64() {
                Some(x) if x.is_finite() && x.abs() <= 1e6 => xy[i] = x,
                _ => return err("Coordenadas devem ser finitas e estar entre ±1.000.000 m."),
            }
        }
        points.push(xy);
    }
    if is_line_kind(kind) && dist(points[0], points[1]) < 1e-9 {
        return err("Um segmento precisa ter comprimento maior que zero.");
    }
    if matches!(kind, "room" | "rect" | "ellipse") && (points[0][0] == points[1][0] || points[0][1] == points[1][1]) {
        return err(format!("{}: largura e altura devem ser maiores que zero.", kind_name(kind)));
    }
    if kind == "circle" && dist(points[0], points[1]) < 1e-9 {
        return err("O raio do círculo deve ser maior que zero.");
    }
    if kind == "polyline" && points.windows(2).map(|w| dist(w[0], w[1])).sum::<f64>() < 1e-9 {
        return err("Uma polilinha precisa ter comprimento maior que zero.");
    }
    if kind == "arc" && !arc_points_valid(points[0], points[1], points[2]) {
        return err("Os três pontos do arco não podem estar alinhados.");
    }
    let props = match obj.get("props") {
        None => Map::new(),
        Some(Value::Object(p)) => p.clone(),
        Some(_) => return err("Propriedades inválidas."),
    };
    validate_props(kind, &props)?;
    Ok(Element { id, kind: kind.into(), layer: layer.into(), points, props })
}

pub fn arc_points_valid(a: Point, b: Point, c: Point) -> bool {
    let cross = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
    cross.abs() >= 1e-9 * 1f64.max(dist(a, c).powi(2))
}

fn validate_props(kind: &str, props: &Props) -> Result<(), String> {
    for key in ["label", "nominal", "material", "description", "dimensions"] {
        if let Some(v) = props.get(key) {
            if !v.as_str().is_some_and(|s| s.chars().count() <= 500) {
                return err(format!("Propriedade {key} inválida."));
            }
        }
    }
    for key in ["flow_m3h", "height_m", "slope_percent", "rotation", "text_size", "lineweight", "thickness_m"] {
        if let Some(v) = props.get(key) {
            if !is_finite_number(v) {
                return err(format!("Propriedade numérica {key} inválida."));
            }
            if key != "rotation" && v.as_f64().unwrap_or(0.0) < 0.0 {
                return err(format!("Propriedade {key} não pode ser negativa."));
            }
        }
    }
    let n = |k: &str| props.get(k).and_then(Value::as_f64);
    if n("text_size").is_some_and(|v| v > 50.0) {
        return err("A altura do texto deve ficar entre 0,01 e 50 m.");
    }
    if n("lineweight").is_some_and(|v| v > 10.0) {
        return err("A espessura de linha deve ficar entre 0 e 10 mm.");
    }
    if n("thickness_m").is_some_and(|v| !(0.01..=5.0).contains(&v)) {
        return err("A espessura da parede deve ficar entre 0,01 e 5 m.");
    }
    let in_list = |k: &str, list: &[&str]| props.get(k).is_none_or(|v| v.as_str().is_some_and(|s| list.contains(&s)));
    if !in_list("linetype", &LINETYPES) {
        return err("Tipo de linha desconhecido.");
    }
    if !in_list("hatch", &HATCHES) {
        return err("Hachura desconhecida.");
    }
    if !in_list("fill", &["none", "solid"]) {
        return err("Preenchimento desconhecido.");
    }
    if let Some(c) = props.get("color") {
        if !c.as_str().is_some_and(|s| s.is_empty() || parse_hex(s).is_some()) {
            return err("A cor deve ser um valor #rrggbb.");
        }
    }
    if !in_list("installation", &["aerial", "ground"]) {
        return err("Instalação do tronco desconhecida (use aérea ou térrea).");
    }
    if !in_list("weight", &["bold", "normal"]) {
        return err("Estilo de texto desconhecido.");
    }
    if props.get("closed").is_some_and(|v| !v.is_boolean()) {
        return err("Propriedade closed inválida.");
    }
    if props.get("mirrored").is_some_and(|v| !v.is_boolean()) {
        return err("Estado de espelhamento inválido.");
    }
    let has_a = props.contains_key("start_elevation_m");
    let has_b = props.contains_key("end_elevation_m");
    if has_a || has_b {
        if !matches!(kind, "pipe" | "branch") || !(has_a && has_b) {
            return err("Informe as elevações inicial e final juntas, em um trecho de tubulação.");
        }
        for key in ["start_elevation_m", "end_elevation_m"] {
            if !props[key].as_f64().is_some_and(|v| v.is_finite() && v.abs() <= 1e6) {
                return err("Elevações devem ser finitas e estar entre ±1.000.000 m.");
            }
        }
    }
    if let Some(f) = props.get("fittings") {
        let ok = matches!(kind, "pipe" | "branch")
            && f.as_object().is_some_and(|m| {
                m.iter().all(|(k, v)| {
                    crate::engineering::is_fitting(k) && v.is_u64() && v.as_u64().is_some_and(|n| n <= 1_000_000)
                })
            });
        if !ok {
            return err("Conexões adicionais devem usar o catálogo e quantidades inteiras de 0 a 1.000.000.");
        }
    }
    Ok(())
}

fn validate_settings(raw: Map<String, Value>) -> Result<Map<String, Value>, String> {
    if raw.get("last_calculation").is_some_and(|v| !v.is_object()) {
        return err("O memorial de cálculo deve ser um objeto de propriedades.");
    }
    if let Some(locked) = raw.get("locked_layers") {
        let Some(list) = locked.as_array() else {
            return err("Camadas bloqueadas devem ser uma lista de camadas conhecidas.");
        };
        let mut seen = std::collections::HashSet::new();
        for v in list {
            match v.as_str() {
                Some(s) if is_known_layer(s) => {
                    if !seen.insert(s) {
                        return err("A lista de camadas bloqueadas não pode ter repetições.");
                    }
                }
                _ => return err("Camadas bloqueadas devem ser uma lista de camadas conhecidas."),
            }
        }
    }
    if let Some(m) = raw.get("purchase_margin_percent") {
        if !m.as_f64().is_some_and(|v| v.is_finite() && (0.0..=1000.0).contains(&v)) {
            return err("Margem de compra deve estar entre 0 e 1.000%.");
        }
    }
    if let Some(sheet) = raw.get("sheet") {
        let ok = sheet.as_object().is_some_and(|s| {
            s.len() <= 40
                && s.iter().all(|(k, v)| k.chars().count() <= 40 && v.as_str().is_some_and(|t| t.chars().count() <= 300))
        });
        if !ok {
            return err("Dados da folha ABNT inválidos (textos de até 300 caracteres).");
        }
    }
    if let Some(flow) = raw.get("treatment_flow") {
        if !flow.is_null() {
            let nested = flow.get("settings").is_some_and(|s| s.get("treatment_flow").is_some());
            if !flow.is_object() || nested {
                return err("Fluxograma do tratamento do ar inválido.");
            }
            Project::from_value(flow)?;
        }
    }
    for key in ["corner_fittings", "image_underlay", "export_tables"] {
        if raw.get(key).is_some_and(|v| !v.is_object()) {
            return err(format!("Configuração {key} inválida."));
        }
    }
    let mut merged = default_settings();
    for (k, v) in raw {
        merged.insert(k, v);
    }
    for key in ["grid_m", "pressure_kgf_cm2", "drop_kgf_cm2", "expansion_percent"] {
        if !merged[key].as_f64().is_some_and(|v| v.is_finite() && v >= 0.0) {
            return err(format!("Configuração {key} inválida."));
        }
    }
    let grid = merged["grid_m"].as_f64().unwrap_or(0.01);
    if !(0.01..=100.0).contains(&grid) {
        return err("Passo da grade deve estar entre 0,01 e 100 m.");
    }
    if merged["pressure_kgf_cm2"].as_f64().unwrap_or(0.0) <= 0.0 || merged["drop_kgf_cm2"].as_f64().unwrap_or(0.0) <= 0.0 {
        return err("Pressões devem ser positivas.");
    }
    Ok(merged)
}

pub fn parse_hex(s: &str) -> Option<[u8; 3]> {
    if s.len() != 7 || !s.starts_with('#') || !s[1..].chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let h = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).ok();
    Some([h(1)?, h(3)?, h(5)?])
}

/// Grava atomicamente: arquivo temporário na mesma pasta, fsync e troca.
pub fn save_project(project: &Project, path: &Path) -> Result<(), String> {
    let content = project.to_json()?;
    if content.len() as u64 > MAX_PROJECT_BYTES {
        return err("O projeto excede o limite de 20 MB.");
    }
    let dir = path.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let temp = dir.join(format!(".{}.tmp", new_id()));
    let result = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = std::fs::File::create(&temp)?;
        f.write_all(content.as_bytes())?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result.map_err(|e| format!("Não foi possível gravar {}: {e}", path.display()))
}

pub fn load_project(path: &Path) -> Result<Project, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("Não foi possível abrir {}: {e}", path.display()))?;
    if meta.len() > MAX_PROJECT_BYTES {
        return err("O projeto excede o limite de 20 MB.");
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Não foi possível abrir {}: {e}", path.display()))?;
    let text = std::str::from_utf8(&bytes).map_err(|_| "Não foi possível ler o arquivo de projeto.".to_string())?;
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let value: Value =
        serde_json::from_str(text).map_err(|_| "Não foi possível ler o arquivo de projeto.".to_string())?;
    Project::from_value(&value)
}

/// Planta ilustrativa; não representa dimensões do exercício dos slides (igual a model.example_project).
pub fn example_project() -> Project {
    let mut p = Project { title: "Fábrica modelo • Rede de distribuição".into(), ..Default::default() };
    let mut add = |kind: &str, layer: &str, pts: Vec<Point>, props: Vec<(&str, Value)>| {
        let props: Props = props.into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        p.elements.push(Element::new(kind, layer, pts, props));
    };
    let s = |v: &str| Value::from(v);
    let f = |v: f64| Value::from(v);
    add("room", "building", vec![[0.0, 0.0], [60.0, 36.0]], vec![("label", s(""))]);
    for (a, b) in [([12., 0.], [12., 11.]), ([12., 15.], [12., 36.]), ([46., 0.], [46., 13.]), ([46., 17.], [46., 36.])] {
        add("wall", "building", vec![a, b], vec![("label", s(""))]);
    }
    for (pos, label) in [
        ([6., 3.], "CENTRAL DE AR"),
        ([29., 3.], "PRODUÇÃO"),
        ([53., 3.], "EXPEDIÇÃO"),
        ([6., 31.], "TRATAMENTO"),
        ([30., 33.], "PLANTA ILUSTRATIVA  •  60 × 36 m"),
    ] {
        add("text", "annotations", vec![pos], vec![("label", s(label))]);
    }
    let pipe_props = |label: String| {
        vec![
            ("label", Value::from(label)),
            ("nominal", s("3")),
            ("material", s("Aço")),
            ("height_m", f(3.0)),
            ("slope_percent", f(1.0)),
            ("flow_m3h", f(0.0)),
        ]
    };
    let main_pts = [[8., 8.], [54., 8.], [54., 27.], [8., 27.], [8., 8.]];
    for (i, w) in main_pts.windows(2).enumerate() {
        add("pipe", "main", vec![w[0], w[1]], pipe_props(format!("T{:02}", i + 1)));
    }
    for (kind, pos, label, rot) in [
        ("compressor", [3., 20.], "0P1", 90),
        ("receiver", [3., 24.], "0Z1", 90),
        ("dryer", [3., 27.], "0Z2", 0),
        ("filter", [6., 27.], "0Z3", 0),
    ] {
        add(kind, "equipment", vec![pos], vec![("label", s(label)), ("rotation", Value::from(rot))]);
    }
    for (a, b) in [([3., 20.], [3., 24.]), ([3., 24.], [3., 27.]), ([3., 27.], [8., 27.])] {
        add("pipe", "main", vec![a, b], pipe_props(String::new()));
    }
    for (i, x) in [18., 26., 34., 42., 52.].into_iter().enumerate() {
        let i = i + 1;
        add(
            "branch",
            "branch",
            vec![[x, 8.], [x, 17.]],
            vec![
                ("label", Value::from(format!("L{i:02}"))),
                ("nominal", s("3/4")),
                ("material", s("Aço")),
                ("height_m", f(3.0)),
                ("slope_percent", f(1.0)),
                ("flow_m3h", f(60.0)),
            ],
        );
        add("valve", "equipment", vec![[x, 10.]], vec![("label", Value::from(format!("{i}V1"))), ("rotation", Value::from(90))]);
        add(
            "regulator",
            "equipment",
            vec![[x, 14.]],
            vec![("label", Value::from(format!("{i}V2"))), ("rotation", Value::from(90))],
        );
        add(
            "consumer",
            "equipment",
            vec![[x, 17.]],
            vec![("label", Value::from(format!("PC{i:02}"))), ("flow_m3h", f(60.0)), ("rotation", Value::from(0))],
        );
    }
    add("drain", "equipment", vec![[54., 27.]], vec![("label", s("0Z4")), ("rotation", Value::from(0))]);
    add("dimension", "dimensions", vec![[0., 39.], [60., 39.]], vec![("label", s(""))]);
    add("dimension", "dimensions", vec![[-3., 0.], [-3., 36.]], vec![("label", s(""))]);
    p
}

/// Nós gráficos da tubulação: (derivações, pontas abertas). Igual a model.pipe_nodes.
pub fn pipe_nodes(elements: &[&Element], tolerance: f64, max_segments: usize) -> (Vec<Point>, Vec<Point>) {
    use std::collections::{HashMap, HashSet};
    let pipes: Vec<&Element> =
        elements.iter().copied().filter(|e| matches!(e.kind.as_str(), "pipe" | "branch") && e.points.len() == 2).collect();
    let key = |p: Point| ((p[0] / tolerance).round() as i64, (p[1] / tolerance).round() as i64);
    let mut ends: Vec<((i64, i64), Point, usize)> = Vec::new();
    let mut index: HashMap<(i64, i64), usize> = HashMap::new();
    for pipe in &pipes {
        for &pt in &pipe.points {
            let k = key(pt);
            if let Some(&i) = index.get(&k) {
                ends[i].2 += 1;
            } else {
                index.insert(k, ends.len());
                ends.push((k, pt, 1));
            }
        }
    }
    let equipment: HashSet<(i64, i64)> =
        elements.iter().filter(|e| e.points.len() == 1 && e.kind != "text").map(|e| key(e.points[0])).collect();
    let check_interior = pipes.len() <= max_segments;
    let (mut tees, mut open) = (vec![], vec![]);
    for (k, pt, count) in ends {
        let on_segment =
            check_interior && pipes.iter().any(|p| touches_interior(pt, p.points[0], p.points[1], tolerance));
        if count >= 3 || on_segment {
            tees.push(pt);
        } else if count == 1 && !equipment.contains(&k) {
            open.push(pt);
        }
    }
    (tees, open)
}

pub fn touches_interior(p: Point, a: Point, b: Point, tolerance: f64) -> bool {
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let l2 = dx * dx + dy * dy;
    if l2 == 0.0 {
        return false;
    }
    let t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / l2;
    if t <= 1e-9 || t >= 1.0 - 1e-9 {
        return false;
    }
    dist(p, [a[0] + t * dx, a[1] + t * dy]) <= tolerance * 10.0
}
