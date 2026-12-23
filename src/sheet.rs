//! Pranchas em PDF, como na versão em Python (pneumacad/sheet.py e pdf_export.py).
//!
//! Folhas em paisagem (A0 a A4) com moldura, marcas de centro e legenda (carimbo) de 180 mm com
//! base na ABNT NBR 16752:2020: planta em escala com rosa dos ventos, quadro de máquinas e
//! simbologia; vista isométrica sem escala com o quadro de diâmetros; lista de materiais
//! paginada; e o fluxograma do tratamento do ar quando o projeto tem um. Isso não constitui
//! verificação integral da norma.
//!
//! Coordenadas da folha em mm, com y para baixo; o desenho em metros é levado à folha por uma
//! escala `k` (mm de papel por metro) e um deslocamento.
use crate::geom;
use crate::isometric::{self, Role};
use crate::model::{self, Element, Point, Project};
use crate::pdf::{self, Anchor, BLACK, Page, Pen, Rgb, WHITE};
use crate::symbols::{self, Fill, Prim, Side};
use serde_json::{Map, Value};
use std::collections::BTreeMap;
use std::path::Path;

/// Folhas em paisagem (largura × altura, mm), inclusive a A4.
pub const FORMATS: [(&str, f64, f64); 5] =
    [("A0", 1189.0, 841.0), ("A1", 841.0, 594.0), ("A2", 594.0, 420.0), ("A3", 420.0, 297.0), ("A4", 297.0, 210.0)];
const INK: Rgb = BLACK;

/// Campos da legenda, na ordem do formulário: (chave, rótulo do formulário).
pub const FIELDS: [(&str, &str); 17] = [
    ("institution", "Instituição / empresa"),
    ("department", "Curso / departamento / disciplina"),
    ("project", "Projeto"),
    ("title", "Título do desenho"),
    ("document_type", "Tipo de documento"),
    ("author", "Autor / desenhista"),
    ("checker", "Verificado por"),
    ("reviewer", "Responsável técnico / orientador"),
    ("approver", "Aprovado por"),
    ("registration", "Título / registro profissional"),
    ("date", "Data"),
    ("number", "Número do desenho"),
    ("revision", "Revisão"),
    ("revision_note", "Descrição da revisão"),
    ("revision_part", "Parte alterada na revisão"),
    ("revision_date", "Data da revisão"),
    ("revision_author", "Responsável pela revisão"),
];

/// Dados da folha: os campos da legenda e as opções (formato, escala, norte), como texto.
pub type Info = BTreeMap<String, String>;

pub fn default_info(project: &Project) -> Info {
    let today = chrono::Local::now().format("%d/%m/%Y").to_string();
    [
        ("institution", ""),
        ("department", ""),
        ("project", project.title.as_str()),
        ("title", "Rede de ar comprimido"),
        ("document_type", "Projeto pneumático"),
        ("author", ""),
        ("checker", ""),
        ("reviewer", ""),
        ("approver", ""),
        ("registration", ""),
        ("date", today.as_str()),
        ("number", "PC-001"),
        ("revision", "0"),
        ("revision_note", "Emissão inicial"),
        ("revision_part", ""),
        ("revision_date", ""),
        ("revision_author", ""),
        ("notes", ""),
        ("format", "A3"),
        ("scale", "auto"),
        ("north", "0"),
    ]
    .into_iter()
    .map(|(k, v)| (k.to_string(), v.to_string()))
    .collect()
}

/// Dados salvos no projeto (`settings.sheet`, o mesmo do Python) sobre os padrões.
pub fn sheet_info(project: &Project) -> Info {
    let mut info = default_info(project);
    if let Some(Value::Object(saved)) = project.settings.get("sheet") {
        for (k, v) in saved {
            if let Value::String(s) = v {
                info.insert(k.clone(), s.clone());
            }
        }
    }
    if format_size(get(&info, "format")).is_none() {
        info.insert("format".into(), "A3".into());
    }
    info
}

/// Grava os dados da folha no projeto, para a próxima exportação (e para a versão em Python).
pub fn store_info(project: &mut Project, info: &Info) {
    let mut map = match project.settings.get("sheet") {
        Some(Value::Object(m)) => m.clone(),
        _ => Map::new(),
    };
    for (k, v) in info {
        map.insert(k.clone(), Value::String(v.clone()));
    }
    project.settings.insert("sheet".into(), Value::Object(map));
}

fn get<'a>(info: &'a Info, key: &str) -> &'a str {
    info.get(key).map(String::as_str).unwrap_or("")
}

pub fn format_size(fmt: &str) -> Option<(f64, f64)> {
    FORMATS.iter().find(|(f, _, _)| *f == fmt).map(|&(_, w, h)| (w, h))
}

fn frame_width(fmt: &str) -> f64 {
    if matches!(fmt, "A0" | "A1") { 1.0 } else { 0.7 }
}

/// Quadro interno: 20 mm à esquerda (margem de arquivamento) e 10 mm nos outros lados.
fn frame(fmt: &str) -> (f64, f64, f64, f64) {
    let (w, h) = format_size(fmt).unwrap_or((420.0, 297.0));
    (20.0, 10.0, w - 10.0, h - 10.0)
}

/// Menor redução 1/2/5 × 10ⁿ (e 1:25, 1:75, 1:250, 1:750, 1:2500, usuais em plantas) que cabe.
pub fn choose_scale(size_m: (f64, f64), area_mm: (f64, f64)) -> Result<f64, String> {
    let required = (size_m.0 * 1000.0 / area_mm.0).max(size_m.1 * 1000.0 / area_mm.1);
    for exponent in 0..13 {
        for factor in [1.0, 2.0, 2.5, 5.0, 7.5] {
            if (factor == 2.5 || factor == 7.5) && exponent < 1 {
                continue;
            }
            let denominator = (factor * 10f64.powi(exponent)).round();
            if denominator >= required - 1e-9 {
                return Ok(denominator);
            }
        }
    }
    Err("Desenho muito grande para a folha. Reveja as coordenadas do projeto.".into())
}

fn tw(text: &str, size: f64) -> f64 {
    pdf::text_width(text, size, false)
}

/// Quebra o texto na largura (mm); palavras longas também quebram, sem cortar nada.
fn wrap(text: &str, width: f64, size: f64) -> Vec<String> {
    let mut lines = vec![];
    let paragraphs: Vec<&str> = if text.is_empty() { vec![""] } else { text.lines().collect() };
    for paragraph in paragraphs {
        let mut line = String::new();
        for word in paragraph.split_whitespace() {
            if !line.is_empty() && tw(&format!("{line} {word}"), size) > width {
                lines.push(line.trim_end().to_string());
                line.clear();
            }
            for ch in word.chars() {
                let mut next = line.clone();
                next.push(ch);
                if tw(&next, size) > width && !line.trim().is_empty() {
                    lines.push(line.trim_end().to_string());
                    line.clear();
                }
                line.push(ch);
            }
            line.push(' ');
        }
        lines.push(line.trim_end().to_string());
    }
    if lines.is_empty() { vec![String::new()] } else { lines }
}

fn t(page: &mut Page, x: f64, y: f64, text: &str, size: f64, anchor: Anchor, bold: bool) {
    page.text(x, y, text, size, anchor, bold, INK, 0.0, None);
}

// ------------------------------------------------------------------ legenda e moldura

struct LegendCell<'a> {
    w: f64,
    label: &'a str,
    value: String,
    size: f64,
    bold: bool,
}

fn lc<'a>(w: f64, label: &'a str, value: &str, size: f64, bold: bool) -> LegendCell<'a> {
    LegendCell { w, label, value: value.to_string(), size, bold }
}

fn row_height(cells: &[LegendCell]) -> f64 {
    cells.iter().map(|c| 5.5 + wrap(&c.value, c.w - 3.0, c.size).len() as f64 * c.size * 1.25).fold(9.0, f64::max)
}

fn cell(page: &mut Page, x: f64, y: f64, h: f64, c: &LegendCell) {
    page.rect(x, y, c.w, h, Some(WHITE), Some(Pen::new(INK, 0.25)));
    let label_size = (1.8f64).min(1.8 * (c.w - 2.4) / tw(c.label, 1.8).max(1.0));
    t(page, x + 1.2, y + 2.6, c.label, label_size, Anchor::Start, false);
    for (i, line) in wrap(&c.value, c.w - 3.0, c.size).iter().enumerate() {
        t(page, x + 1.5, y + 4.0 + c.size + i as f64 * c.size * 1.25, line, c.size, Anchor::Start, c.bold);
    }
}

const LEGEND_WIDTH: f64 = 180.0;

/// Legenda de 180 mm no canto inferior direito; a altura cresce para os dados completos.
/// Devolve (x esquerdo, topo) do bloco, já com a linha de revisão e as observações.
fn legend(page: Option<&mut Page>, info: &Info, fmt: &str, scale_text: &str, sheet_text: &str, view: &str) -> (f64, f64) {
    let (_, _, fx1, fy1) = frame(fmt);
    let rows: Vec<Vec<LegendCell>> = vec![
        vec![lc(135.0, "INSTITUIÇÃO / EMPRESA", get(info, "institution"), 3.5, true), lc(45.0, "SISTEMA", "PneumaCAD", 3.5, true)],
        vec![
            lc(120.0, "CURSO / DEPARTAMENTO", get(info, "department"), 2.5, false),
            lc(60.0, "TIPO DE DOCUMENTO", get(info, "document_type"), 2.5, false),
        ],
        vec![lc(180.0, "TÍTULO DO DESENHO", get(info, "title"), 3.0, true)],
        vec![lc(120.0, "PROJETO", get(info, "project"), 3.0, false), lc(60.0, "Nº DO DESENHO", get(info, "number"), 3.0, false)],
        vec![
            lc(60.0, "AUTOR / DESENHISTA", get(info, "author"), 2.5, false),
            lc(60.0, "VERIFICADO POR", get(info, "checker"), 2.5, false),
            lc(60.0, "RESPONSÁVEL TÉCNICO", get(info, "reviewer"), 2.5, false),
        ],
        vec![
            lc(90.0, "APROVAÇÃO", get(info, "approver"), 2.5, false),
            lc(90.0, "TÍTULO / REGISTRO PROFISSIONAL", get(info, "registration"), 2.5, false),
        ],
        vec![
            lc(30.0, "ESCALA", scale_text, 2.5, false),
            lc(15.0, "UNIDADE", "m", 2.5, false),
            lc(18.0, "FORMATO", fmt, 2.5, false),
            lc(22.0, "FOLHA", sheet_text, 2.5, false),
            lc(32.0, "DATA", get(info, "date"), 2.5, false),
            lc(15.0, "REV.", get(info, "revision"), 2.5, false),
            lc(48.0, "VISTA", view, 2.5, false),
        ],
    ];
    let heights: Vec<f64> = rows.iter().map(|r| row_height(r)).collect();
    let x0 = fx1 - LEGEND_WIDTH;
    let y0 = fy1 - heights.iter().sum::<f64>();
    let revision = vec![
        lc(12.0, "REV.", get(info, "revision"), 2.5, false),
        lc(82.0, "DESCRIÇÃO DA REVISÃO", get(info, "revision_note"), 2.5, false),
        lc(30.0, "PARTE ALTERADA", get(info, "revision_part"), 2.5, false),
        lc(26.0, "DATA", get(info, "revision_date"), 2.5, false),
        lc(30.0, "POR", get(info, "revision_author"), 2.5, false),
    ];
    let mut top = y0 - row_height(&revision);
    let notes = get(info, "notes").trim().to_string();
    let note_lines = if notes.is_empty() { vec![] } else { wrap(&format!("OBS.: {notes}"), LEGEND_WIDTH - 3.0, 2.5) };
    let revision_top = top;
    if !note_lines.is_empty() {
        top -= note_lines.len() as f64 * 3.125 + 3.0;
    }
    if let Some(page) = page {
        let mut y = y0;
        for (cells, h) in rows.iter().zip(&heights) {
            let mut x = x0;
            for c in cells {
                cell(page, x, y, *h, c);
                x += c.w;
            }
            y += h;
        }
        let mut x = x0;
        for c in &revision {
            cell(page, x, revision_top, y0 - revision_top, c);
            x += c.w;
        }
        for (i, line) in note_lines.iter().enumerate() {
            t(page, x0 + 1.5, top + 2.5 + i as f64 * 3.125, line, 2.5, Anchor::Start, false);
        }
    }
    (x0, top)
}

fn sheet_frame(page: &mut Page, fmt: &str) {
    let (w, h) = (page.width, page.height);
    let (fx0, fy0, fx1, fy1) = frame(fmt);
    page.rect(0.0, 0.0, w, h, Some(WHITE), None);
    page.rect(fx0, fy0, fx1 - fx0, fy1 - fy0, None, Some(Pen::new(INK, frame_width(fmt))));
    let (cx, cy) = (w / 2.0, h / 2.0);
    for (a, b) in [([cx, 0.0], [cx, fy0 + 10.0]), ([cx, h], [cx, fy1 - 10.0]), ([0.0, cy], [fx0 + 10.0, cy]), ([w, cy], [fx1 - 10.0, cy])] {
        page.line(a, b, Pen::new(INK, 0.7));
    }
}

fn view_title(page: &mut Page, x: f64, y: f64, title: &str, subtitle: &str, width: f64) {
    let title_size = (4.0f64).min((width - 4.0) / pdf::text_width(title, 1.0, true).max(1.0));
    let subtitle_size = (2.5f64).min((width - 4.0) / tw(subtitle, 1.0).max(1.0));
    t(page, x, y, title, title_size, Anchor::Middle, true);
    page.line([x - width / 2.0 + 3.0, y + 1.5], [x + width / 2.0 - 3.0, y + 1.5], Pen::new(INK, 0.35));
    t(page, x, y + 5.5, subtitle, subtitle_size, Anchor::Middle, false);
}

fn number_text(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{}", v.round() as i64) } else { format!("{v}") }
}

fn scale_bar(page: &mut Page, cx: f64, y: f64, denominator: f64) {
    let target = denominator * 0.035;
    let power = 10f64.powf(target.log10().floor());
    let metres = [1.0, 2.0, 5.0, 10.0].iter().map(|m| m * power).filter(|v| *v <= target + 1e-12).fold(power, f64::max);
    let length = metres * 1000.0 / denominator;
    let x = cx - length / 2.0;
    for i in 0..4 {
        let fill = if i % 2 == 0 { INK } else { WHITE };
        page.rect(x + i as f64 * length / 4.0, y, length / 4.0, 1.5, Some(fill), Some(Pen::new(INK, 0.2)));
    }
    t(page, x, y - 1.2, "0", 2.0, Anchor::Middle, false);
    t(page, x + length, y - 1.2, &format!("{} m", number_text(metres)), 2.0, Anchor::Middle, false);
}

/// Ângulo do norte (graus, horário a partir do topo) do campo da folha; 0 se ausente ou inválido.
pub fn north_angle(info: &Info) -> f64 {
    let text = get(info, "north").trim().replace(',', ".");
    let mut number = String::new();
    for ch in text.chars() {
        if ch.is_ascii_digit() || ((ch == '.' || ch == '-') && !number.contains(ch)) {
            number.push(ch);
        } else if !number.is_empty() {
            break;
        }
    }
    number.parse::<f64>().ok().filter(|v| v.is_finite()).map(|v| v.rem_euclid(360.0)).unwrap_or(0.0)
}

/// Rosa dos ventos: anéis graduados, 8 pontas (metade cheia, metade vazada) e N, L, S, O.
fn rose(page: &mut Page, cx: f64, cy: f64, radius: f64, angle: f64) {
    let a0 = angle.to_radians();
    let turn = |x: f64, y: f64| [cx + x * a0.cos() - y * a0.sin(), cy + x * a0.sin() + y * a0.cos()];
    let polar = |r: f64, deg: f64| {
        let a = deg.to_radians();
        turn(r * a.sin(), -r * a.cos())
    };
    let thin = radius * 0.012;
    page.circle([cx, cy], radius * 0.79, Some(WHITE), Some(Pen::new(INK, radius * 0.022)));
    page.circle([cx, cy], radius * 0.70, None, Some(Pen::new(INK, thin)));
    for deg in (0..360).step_by(10) {
        let inner = radius * if deg % 90 == 0 { 0.70 } else if deg % 30 == 0 { 0.73 } else { 0.755 };
        page.line(polar(inner, deg as f64), polar(radius * 0.79, deg as f64), Pen::new(INK, thin));
    }
    let points = [45.0, 135.0, 225.0, 315.0].map(|d| (d, radius * 0.56, radius * 0.085));
    let main = [0.0, 90.0, 180.0, 270.0].map(|d| (d, radius * 0.98, radius * 0.13));
    for (deg, length, half) in points.into_iter().chain(main) {
        let tip = polar(length, deg);
        let (left, right) = (polar(half, deg - 90.0), polar(half, deg + 90.0));
        let pen = Pen::new(INK, thin * 1.2).round();
        page.polygon(&[[cx, cy], left, tip], Some(INK), Some(pen));
        page.polygon(&[[cx, cy], right, tip], Some(WHITE), Some(pen));
    }
    page.circle([cx, cy], radius * 0.045, Some(WHITE), Some(Pen::new(INK, thin * 1.2)));
    let size = radius * 0.24;
    for (letter, deg) in [("N", 0.0), ("L", 90.0), ("S", 180.0), ("O", 270.0)] {
        let [x, y] = polar(radius * 1.14, deg);
        let bold = letter == "N";
        page.text_mid(x, y, letter, size * if bold { 1.3 } else { 1.0 }, Anchor::Middle, bold, INK, 0.0, None);
    }
}

// ------------------------------------------------------------------ quadros

fn natural_key(text: &str) -> Vec<(u8, u64, String)> {
    let mut out = vec![];
    let mut digits = String::new();
    let mut letters = String::new();
    let flush_d = |d: &mut String, out: &mut Vec<(u8, u64, String)>| {
        if !d.is_empty() {
            out.push((0, d.parse().unwrap_or(u64::MAX), String::new()));
            d.clear();
        }
    };
    for ch in text.chars() {
        if ch.is_ascii_digit() {
            if !letters.is_empty() {
                out.push((1, 0, letters.to_lowercase()));
                letters.clear();
            }
            digits.push(ch);
        } else {
            flush_d(&mut digits, &mut out);
            letters.push(ch);
        }
    }
    flush_d(&mut digits, &mut out);
    if !letters.is_empty() {
        out.push((1, 0, letters.to_lowercase()));
    }
    out
}

fn flow_text(v: f64) -> String {
    if (v - v.round()).abs() < 1e-9 { format!("{:.0}", v) } else { format!("{v:.1}").replace('.', ",") }
}

/// (identificação, descrição, dimensões, vazão) dos pontos de consumo com vazão, em ordem natural.
/// Sem pontos de consumo, usa a lista `settings.machine_table` (máquinas desenhadas só no DXF).
pub fn machine_rows(project: &Project) -> Vec<(String, String, String, f64)> {
    let has_consumers = project.elements.iter().any(|e| e.kind == "consumer");
    let mut rows: Vec<(String, String, String, f64)> = vec![];
    if let (Some(Value::Array(table)), false) = (project.settings.get("machine_table"), has_consumers) {
        for item in table {
            let Some(flow) = item.get("flow_m3h").and_then(|v| v.as_f64().or_else(|| v.as_str().and_then(|s| s.parse().ok()))) else {
                continue;
            };
            if flow.is_finite() && flow > 0.0 {
                let s = |k: &str| item.get(k).and_then(Value::as_str).filter(|s| !s.is_empty()).unwrap_or("-").to_string();
                let id = item.get("id").and_then(Value::as_str).unwrap_or("").to_string();
                rows.push((id, s("description"), s("dimensions"), flow));
            }
        }
    } else {
        for e in project.elements.iter().filter(|e| e.kind == "consumer") {
            let flow = e.num("flow_m3h").unwrap_or(0.0);
            if flow > 0.0 {
                let desc = Some(e.str_prop("description")).filter(|s| !s.is_empty()).unwrap_or(model::kind_name(&e.kind));
                let dims = Some(e.str_prop("dimensions")).filter(|s| !s.is_empty()).unwrap_or("-");
                rows.push((e.label().to_string(), desc.to_string(), dims.to_string(), flow));
            }
        }
    }
    rows.sort_by(|a, b| natural_key(&a.0).cmp(&natural_key(&b.0)));
    rows
}

/// Quadro de máquinas com a vazão de cada uma, a quantidade e o consumo total instalado.
/// Devolve a altura ocupada (mm). Se faltar altura, mostra as primeiras e informa as demais.
fn machine_table(page: &mut Page, rows: &[(String, String, String, f64)], bx: (f64, f64, f64, f64)) -> f64 {
    let (x0, y0, x1, y1) = bx;
    let width = x1 - x0;
    let (row, size): (f64, f64) = (4.6, 2.5);
    let fit = (((y1 - y0 - 6.0 - 3.0 * row) / row).floor() as usize).max(1);
    let shown = &rows[..rows.len().min(fit)];
    let columns = [("ID", 0.09), ("DESCRIÇÃO", 0.53), ("DIMENSÕES (m)", 0.19), ("VAZÃO (m³/h)", 0.19)];
    let mut edges = vec![x0];
    for (_, share) in columns {
        edges.push(edges.last().unwrap() + share * width);
    }
    let height = 6.0 + row * (shown.len() as f64 + 3.0);
    page.rect(x0, y0, width, height, Some(WHITE), Some(Pen::new(INK, 0.35)));
    t(page, x0 + 2.0, y0 + 4.2, "QUADRO DE MÁQUINAS", 2.8, Anchor::Start, true);
    let line = |page: &mut Page, y: f64, w: f64| page.line([x0, y], [x1, y], Pen::new(INK, w));
    let cellt = |page: &mut Page, i: usize, y: f64, text: &str, bold: bool, span: usize| {
        let (left, right) = (edges[i], edges[i + span]);
        let fitted = size.min(size * (right - left - 2.0) / pdf::text_width(text, size, bold).max(1e-6));
        t(page, left + 1.0, y + row - 1.4, text, fitted.max(1.6), Anchor::Start, bold);
    };
    let mut y = y0 + 6.0;
    line(page, y, 0.25);
    for (i, (name, _)) in columns.iter().enumerate() {
        cellt(page, i, y, name, true, 1);
    }
    for (id, desc, dims, flow) in shown {
        y += row;
        line(page, y, 0.18);
        for (i, text) in [id.clone(), desc.clone(), dims.clone(), flow_text(*flow)].iter().enumerate() {
            cellt(page, i, y, text, i == 0, 1);
        }
    }
    let total: f64 = rows.iter().map(|r| r.3).sum();
    y += row;
    line(page, y, 0.25);
    if shown.len() < rows.len() {
        cellt(page, 1, y - row, &format!("+{} máquinas além destas (incluídas nos totais)", rows.len() - shown.len()), false, 1);
    }
    cellt(page, 0, y, "QUANTIDADE DE MÁQUINAS", true, 3);
    cellt(page, 3, y, &rows.len().to_string(), true, 1);
    y += row;
    line(page, y, 0.18);
    cellt(page, 0, y, "CONSUMO TOTAL INSTALADO", true, 3);
    cellt(page, 3, y, &format!("{} m³/h", flow_text(total)), true, 1);
    let body_end = y0 + 6.0 + row * (shown.len() as f64 + 1.0);
    for &edge in &edges[1..edges.len() - 1] {
        page.line([edge, y0 + 6.0], [edge, body_end], Pen::new(INK, 0.18));
    }
    page.line([edges[3], body_end], [edges[3], y0 + height], Pen::new(INK, 0.18));
    height
}

const LINE_SAMPLES: [(&str, Rgb, f64); 2] = [("pipe", [0x00, 0x86, 0xa8], 0.6), ("branch", [0xb8, 0x6e, 0x00], 0.45)];

/// Quadro "SIMBOLOGIA (ISO 1219-1)" com os símbolos usados no desenho, em colunas que cabem na caixa.
fn symbol_legend(page: &mut Page, project: &Project, bx: (f64, f64, f64, f64)) {
    let (x0, y0, mut x1, mut y1) = bx;
    let kinds: Vec<&str> = model::KINDS
        .iter()
        .map(|(k, _)| *k)
        .filter(|k| project.elements.iter().any(|e| e.kind == *k) && (LINE_SAMPLES.iter().any(|s| s.0 == *k) || symbols::has_symbol(k)))
        .collect();
    if kinds.is_empty() || x1 - x0 < 30.0 || y1 - y0 < 16.0 {
        return;
    }
    let (row, size) = (5.2, 2.2);
    let per_column = (((y1 - y0 - 7.0) / row).floor() as usize).max(1);
    let column_width = 52.0;
    let columns = (((x1 - x0) / column_width).floor() as usize).max(1);
    let shown = &kinds[..kinds.len().min(per_column * columns)];
    let used_columns = shown.len().div_ceil(per_column);
    x1 = x1.min(x0 + 4.0 + used_columns as f64 * column_width);
    y1 = y1.min(y0 + 9.5 + shown.len().min(per_column) as f64 * row);
    page.rect(x0, y0, x1 - x0, y1 - y0, Some(WHITE), Some(Pen::new(INK, 0.25)));
    t(page, x0 + 2.0, y0 + 4.0, "SIMBOLOGIA (ISO 1219-1)", 2.5, Anchor::Start, true);
    for (index, kind) in shown.iter().enumerate() {
        let (column, line) = (index / per_column, index % per_column);
        let x = x0 + 3.0 + column as f64 * column_width;
        let y = y0 + 9.5 + line as f64 * row;
        if let Some((_, color, width)) = LINE_SAMPLES.iter().find(|s| s.0 == *kind) {
            page.line([x, y], [x + 8.0, y], Pen::new(*color, *width));
        } else {
            let mut ink = Ink::new(Some(page), 1.0, [0.0, 0.0]);
            ink.symbol(kind, [x + 4.0, y], 0.0, false, color("equipment"), 0.17);
        }
        t(page, x + 11.0, y + 0.8, model::kind_name(kind), size, Anchor::Start, false);
    }
    if shown.len() < kinds.len() {
        t(page, x1 - 2.0, y1 - 1.5, &format!("+{} símbolos", kinds.len() - shown.len()), 2.0, Anchor::End, false);
    }
}

/// Diâmetro interno (mm) do nominal na tabela de tubos; None fora da tabela.
pub fn internal_mm(nominal: &str) -> Option<f64> {
    const PIPES: [(&str, f64); 16] = [
        ("1/4", 9.2),
        ("3/8", 12.6),
        ("1/2", 15.8),
        ("3/4", 21.0),
        ("1", 26.1),
        ("1 1/4", 35.1),
        ("1 1/2", 40.9),
        ("2", 52.5),
        ("2 1/2", 62.7),
        ("3", 77.9),
        ("3 1/2", 90.1),
        ("4", 102.3),
        ("5", 128.2),
        ("6", 154.1),
        ("8", 202.7),
        ("10", 254.5),
    ];
    PIPES.iter().find(|(n, _)| *n == nominal.trim()).map(|(_, v)| *v)
}

/// Polegadas do diâmetro nominal ("1 1/2" → 1,5); None para texto livre.
pub fn nominal_inches(nominal: &str) -> Option<f64> {
    let mut total = 0.0;
    for part in nominal.replace('-', " ").split_whitespace() {
        total += match part.split_once('/') {
            Some((a, b)) => {
                let (a, b) = (a.parse::<f64>().ok()?, b.parse::<f64>().ok()?);
                if b == 0.0 {
                    return None;
                }
                a / b
            }
            None => part.parse::<f64>().ok()?,
        };
    }
    (total != 0.0).then_some(total)
}

fn nominal_of(e: &Element) -> String {
    let n = e.str_prop("nominal").trim();
    if n.is_empty() { "1".into() } else { n.to_string() }
}

fn material_of(e: &Element) -> String {
    match e.props.get("material") {
        Some(Value::String(s)) => s.clone(),
        _ => "Aço".into(),
    }
}

/// (linha, trechos, DN, material, comprimento) do tronco e dos ramais, agrupados por DN e material.
pub fn diameter_rows(project: &Project) -> Vec<(String, String, String, String, f64)> {
    let mut groups: BTreeMap<(bool, String, String), (Vec<String>, f64)> = BTreeMap::new();
    for e in project.elements.iter().filter(|e| matches!(e.kind.as_str(), "pipe" | "branch")) {
        let g = groups.entry((e.kind != "pipe", nominal_of(e), material_of(e))).or_default();
        g.0.push(e.label().trim().to_string());
        g.1 += e.length_3d_m();
    }
    let mut items: Vec<_> = groups.into_iter().collect();
    items.sort_by(|((ba, na, ma), _), ((bb, nb, mb), _)| {
        let ia = -(nominal_inches(na).unwrap_or(-1.0));
        let ib = -(nominal_inches(nb).unwrap_or(-1.0));
        ba.cmp(bb).then(ia.total_cmp(&ib)).then(na.cmp(nb)).then(ma.cmp(mb))
    });
    items
        .into_iter()
        .map(|((branch, nominal, material), (labels, length))| {
            let mut named: Vec<String> = labels.iter().filter(|l| !l.is_empty()).cloned().collect();
            named.sort_by(|a, b| natural_key(a).cmp(&natural_key(b)));
            let unnamed = labels.len() - named.len();
            let mut ids = named.join(", ");
            if unnamed > 0 {
                let extra = format!("{unnamed} trecho{} sem identificação", if unnamed > 1 { "s" } else { "" });
                ids = if ids.is_empty() { extra } else { format!("{ids} + {extra}") };
            }
            let name = if branch { "Linha secundária (ramal)" } else { "Linha principal (tronco)" };
            (name.to_string(), ids, nominal, material, length)
        })
        .collect()
}

/// Quadro "DIÂMETROS DA REDE" da folha isométrica.
fn diameter_table(page: &mut Page, rows: &[(String, String, String, String, f64)], bx: (f64, f64, f64, f64)) {
    let (x0, y0, x1, y1) = bx;
    let width = x1 - x0;
    let (size, pitch): (f64, f64) = (2.2, 2.9);
    let columns = [("LINHA", 0.27), ("TRECHOS", 0.31), ("DN (pol)", 0.09), ("Ø INT. (mm)", 0.11), ("MATERIAL", 0.10), ("COMPR. (m)", 0.12)];
    let mut edges = vec![x0];
    for (_, share) in columns {
        edges.push(edges.last().unwrap() + share * width);
    }
    let mut used = 6.0 + 4.6;
    let mut blocks: Vec<(usize, Vec<String>, f64)> = vec![];
    for (i, r) in rows.iter().enumerate() {
        let lines = wrap(&r.1, edges[2] - edges[1] - 2.0, size);
        let height = (4.6f64).max(1.7 + lines.len() as f64 * pitch);
        let reserve = if blocks.len() + 1 < rows.len() { 4.6 } else { 0.0 };
        if used + height > y1 - y0 - reserve {
            break;
        }
        blocks.push((i, lines, height));
        used += height;
    }
    if blocks.len() < rows.len() {
        used += 4.6;
    }
    page.rect(x0, y0, width, used, Some(WHITE), Some(Pen::new(INK, 0.35)));
    t(page, x0 + 2.0, y0 + 4.2, "DIÂMETROS DA REDE (TRONCO E RAMAIS)", 2.8, Anchor::Start, true);
    let cellt = |page: &mut Page, i: usize, y: f64, text: &str, bold: bool, smallest: f64| {
        let (left, right) = (edges[i], edges[i + 1]);
        let fitted = size.min(size * (right - left - 2.0) / pdf::text_width(text, size, bold).max(1e-6));
        t(page, left + 1.0, y, text, fitted.max(smallest), Anchor::Start, bold);
    };
    let mut y = y0 + 6.0;
    page.line([x0, y], [x1, y], Pen::new(INK, 0.25));
    for (i, (name, _)) in columns.iter().enumerate() {
        cellt(page, i, y + 3.2, name, true, 0.9);
    }
    y += 4.6;
    for (n, (i, lines, height)) in blocks.iter().enumerate() {
        let (name, _, nominal, material, length) = &rows[*i];
        page.line([x0, y], [x1, y], Pen::new(INK, if n == 0 { 0.25 } else { 0.18 }));
        cellt(page, 0, y + 3.2, name, false, 1.2);
        for (k, text) in lines.iter().enumerate() {
            t(page, edges[1] + 1.0, y + 3.2 + k as f64 * pitch, text, size, Anchor::Start, false);
        }
        cellt(page, 2, y + 3.2, &format!("{nominal}\""), true, 1.2);
        let internal = internal_mm(nominal).map(|v| format!("{v:.1}").replace('.', ",")).unwrap_or("-".into());
        cellt(page, 3, y + 3.2, &internal, false, 1.2);
        cellt(page, 4, y + 3.2, material, false, 1.2);
        cellt(page, 5, y + 3.2, &format!("{length:.1}").replace('.', ","), false, 1.2);
        y += height;
    }
    if blocks.len() < rows.len() {
        page.line([x0, y], [x1, y], Pen::new(INK, 0.18));
        t(page, edges[0] + 1.0, y + 3.2, &format!("+{} grupos de diâmetro além destes", rows.len() - blocks.len()), size, Anchor::Start, false);
    }
    let bottom = y0 + 6.0 + 4.6 + blocks.iter().map(|b| b.2).sum::<f64>();
    for &edge in &edges[1..edges.len() - 1] {
        page.line([edge, y0 + 6.0], [edge, bottom], Pen::new(INK, 0.18));
    }
}

const MATERIAL_COLUMNS: [&str; 5] = ["Descrição", "Material", "DN (pol)", "Unidade", "Quantidade"];

fn fitting_label(key: &str) -> Option<(&'static str, &'static str)> {
    let (base, connection) = key.rsplit_once('_')?;
    let label = match base {
        "tee_run" => "Tê com fluxo em linha",
        "tee_branch" => "Tê com fluxo pelo ramal",
        "gate_valve" => "Válvula gaveta",
        "globe_valve" => "Válvula globo",
        "elbow_90" => "Cotovelo comum 90°",
        "bend_90_long" => "Curva 90° de raio longo",
        "bend_45" => "Curva 45°",
        "bend_180_long" => "Curva 180° de raio longo",
        _ => return None,
    };
    let connection = match connection {
        "threaded" => "roscada",
        "flanged" => "flangeada",
        _ => return None,
    };
    Some((label, connection))
}

fn largest_nominal(nominals: &[String]) -> String {
    nominals
        .iter()
        .filter(|n| nominal_inches(n).is_some())
        .max_by(|a, b| nominal_inches(a).unwrap_or(0.0).total_cmp(&nominal_inches(b).unwrap_or(0.0)))
        .cloned()
        .or_else(|| nominals.first().cloned())
        .unwrap_or_default()
}

/// Quantitativos: tubos em metros, componentes e conexões dos cantos em unidades (como material_rows
/// do Python). Cada canto conta uma curva lenta ou um joelho, conforme a escolha feita na planta.
pub fn material_rows(project: &Project) -> Vec<[String; 5]> {
    let mut grouped: BTreeMap<(String, String, String, String), f64> = BTreeMap::new();
    for e in &project.elements {
        if matches!(e.kind.as_str(), "pipe" | "branch") {
            let material = material_of(e);
            let nominal = nominal_of(e);
            *grouped.entry((model::kind_name(&e.kind).into(), material.clone(), nominal.clone(), "m".into())).or_default() += e.length_3d_m();
            if let Some(Value::Object(fittings)) = e.props.get("fittings") {
                for (key, count) in fittings {
                    let count = count.as_f64().unwrap_or(0.0);
                    if count > 0.0
                        && let Some((label, connection)) = fitting_label(key)
                    {
                        *grouped.entry((format!("{label} ({connection}) — adicional"), material.clone(), nominal.clone(), "un".into())).or_default() +=
                            count;
                    }
                }
            }
        } else if !matches!(e.kind.as_str(), "wall" | "room" | "dimension" | "text" | "line") && !model::is_shape_kind(&e.kind) {
            *grouped.entry((model::kind_name(&e.kind).into(), String::new(), String::new(), "un".into())).or_default() += 1.0;
        }
    }
    let refs: Vec<&Element> = project.elements.iter().collect();
    for corner in geom::corners(&refs, 10.0) {
        let pipes: Vec<&Element> = [&corner.ids.0, &corner.ids.1].iter().filter_map(|id| project.find(id)).collect();
        let material = pipes.first().map(|p| material_of(p)).unwrap_or_else(|| "Aço".into());
        let nominals: Vec<String> = pipes.iter().map(|p| p.str_prop("nominal").trim().to_string()).filter(|n| !n.is_empty()).collect();
        let name = if geom::fitting_at(project, corner.point) == geom::ELBOW { "Cotovelo 90° (joelho)" } else { "Curva 90° de raio longo (curva lenta)" };
        *grouped.entry((name.into(), material, largest_nominal(&nominals), "un".into())).or_default() += 1.0;
    }
    grouped
        .into_iter()
        .map(|((name, material, nominal, unit), amount)| {
            let mut q = format!("{amount:.3}");
            while q.contains('.') && (q.ends_with('0') || q.ends_with('.')) {
                q.pop();
            }
            [name, material, nominal, unit, q.replace('.', ",")]
        })
        .collect()
}

/// Linhas da lista de materiais: as editadas na versão em Python (`settings.export_tables.materials`),
/// se houver, ou as calculadas do desenho.
fn material_table(project: &Project) -> Vec<[String; 5]> {
    if let Some(Value::Array(rows)) = project.settings.get("export_tables").and_then(|t| t.get("materials")) {
        let parsed: Vec<[String; 5]> = rows
            .iter()
            .filter_map(|r| {
                let a = r.as_array()?;
                (a.len() == 5).then(|| std::array::from_fn(|i| a[i].as_str().unwrap_or("").to_string()))
            })
            .collect();
        if parsed.len() == rows.len() {
            return parsed;
        }
    }
    material_rows(project)
}

const MATERIAL_SHARES: [f64; 5] = [0.46, 0.20, 0.12, 0.10, 0.12];

fn material_widths(fmt: &str) -> [f64; 5] {
    let (x0, _, x1, _) = frame(fmt);
    MATERIAL_SHARES.map(|s| (x1 - x0 - 24.0) * s)
}

/// Páginas da lista: cada linha com as células já quebradas e a altura.
type MaterialPage = Vec<(Vec<Vec<String>>, f64)>;

fn material_pages(project: &Project, info: &Info) -> Result<Vec<MaterialPage>, String> {
    let fmt = get(info, "format");
    let (_, y0, _, _) = frame(fmt);
    let (_, ly) = legend(None, info, fmt, "SEM ESCALA", "00/00", "LISTA DE MATERIAIS");
    let widths = material_widths(fmt);
    let capacity = ly - 24.0 - (y0 + 10.0) - 10.0;
    let mut pages = vec![];
    let (mut page, mut used): (MaterialPage, f64) = (vec![], 0.0);
    for row in material_table(project) {
        let wrapped: Vec<Vec<String>> = row.iter().zip(widths).map(|(c, w)| wrap(c, w - 4.0, 3.0)).collect();
        let height = (8.0f64).max(3.0 + wrapped.iter().map(Vec::len).max().unwrap_or(1) as f64 * 3.8);
        if height > capacity {
            return Err("Descrição de material muito longa para a folha. Use papel maior ou reduza o texto.".into());
        }
        if !page.is_empty() && used + height > capacity {
            pages.push(std::mem::take(&mut page));
            used = 0.0;
        }
        page.push((wrapped, height));
        used += height;
    }
    if !page.is_empty() || pages.is_empty() {
        pages.push(page);
    }
    Ok(pages)
}

// ------------------------------------------------------------------ desenho em metros

fn hex(s: &str) -> Rgb {
    model::parse_hex(s).unwrap_or([0x1e, 0x2b, 0x3c])
}

/// Cores das camadas no papel.
fn color(layer: &str) -> Rgb {
    hex(match layer {
        "building" => "#475569",
        "main" => "#0086a8",
        "branch" => "#b86e00",
        "equipment" => "#1e2b3c",
        "dimensions" => "#3f7f52",
        _ => "#334155",
    })
}

/// Cor própria do elemento no papel: claras demais (feitas para o fundo escuro) viram grafite.
fn paper_color(e: &Element, default: Rgb) -> Rgb {
    let Some(c) = model::parse_hex(e.str_prop("color")) else { return default };
    let l = (0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64) / 255.0;
    if l > 0.78 { [0x1e, 0x2b, 0x3c] } else { c }
}

fn tint(c: Rgb, amount: f64) -> Rgb {
    c.map(|v| (v as f64 + (255.0 - v as f64) * amount).round() as u8)
}

fn paper_dash(e: &Element) -> Option<&'static [f64]> {
    match e.str_prop("linetype") {
        "dashed" => Some(&[0.8, 0.4]),
        "hidden" => Some(&[0.4, 0.25]),
        "dashdot" => Some(&[0.8, 0.25, 0.1, 0.25]),
        "dotted" => Some(&[0.1, 0.22]),
        _ => None,
    }
}

/// Espessura do traço (m no desenho; vira mm na escala da folha).
fn stroke_width(e: &Element) -> f64 {
    if let Some(lw) = e.num("lineweight").filter(|v| *v > 0.0) {
        return (lw * 0.2 * 10000.0).round() / 10000.0;
    }
    match e.kind.as_str() {
        "room" => match e.layer.as_str() {
            "equipment" => 0.05,
            "annotations" => 0.035,
            _ => 0.1,
        },
        "line" if e.bool_prop("arrow") => 0.07,
        "wall" => 0.18,
        "pipe" => 0.15,
        "branch" => 0.1,
        "dimension" => 0.03,
        "line" => 0.035,
        _ => 0.07,
    }
}

/// m por unidade de símbolo na planta: raio de referência 12 ≈ 0,66 m.
const SYMBOL_SCALE: f64 = 0.055;

/// Pincel do desenho: recebe coordenadas em metros, leva à folha (mm) e acumula os limites.
/// Sem folha, só mede (para enquadrar o desenho antes de escolher a escala).
struct Ink<'a> {
    page: Option<&'a mut Page>,
    k: f64,
    t: [f64; 2],
    b: [f64; 4],
}

impl<'a> Ink<'a> {
    fn new(page: Option<&'a mut Page>, k: f64, t: [f64; 2]) -> Self {
        Ink { page, k, t, b: [f64::INFINITY, f64::INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY] }
    }

    fn map(&self, p: Point) -> [f64; 2] {
        [p[0] * self.k + self.t[0], p[1] * self.k + self.t[1]]
    }

    fn grow(&mut self, p: Point, pad: f64) {
        self.b = [self.b[0].min(p[0] - pad), self.b[1].min(p[1] - pad), self.b[2].max(p[0] + pad), self.b[3].max(p[1] + pad)];
    }

    fn dash(&self, d: Option<&[f64]>) -> Option<Vec<f64>> {
        d.map(|d| d.iter().map(|v| v * self.k).collect())
    }

    fn polyline(&mut self, pts: &[Point], c: Rgb, w: f64, dash: Option<&[f64]>, round: bool) {
        for p in pts {
            self.grow(*p, w / 2.0 + 0.25);
        }
        let mapped: Vec<[f64; 2]> = pts.iter().map(|p| self.map(*p)).collect();
        let d = self.dash(dash);
        let k = self.k;
        if let Some(page) = self.page.as_deref_mut() {
            let mut pen = Pen::new(c, w * k);
            pen.round = round;
            pen.dash = d.as_deref();
            page.polyline(&mapped, pen);
        }
    }

    fn polygon(&mut self, pts: &[Point], fill: Option<Rgb>, stroke: Option<(Rgb, f64, Option<&[f64]>)>) {
        let pad = stroke.map_or(0.0, |s| s.1 / 2.0) + 0.25;
        for p in pts {
            self.grow(*p, pad);
        }
        let mapped: Vec<[f64; 2]> = pts.iter().map(|p| self.map(*p)).collect();
        let d = stroke.and_then(|s| self.dash(s.2));
        let k = self.k;
        if let Some(page) = self.page.as_deref_mut() {
            let pen = stroke.map(|(c, w, _)| {
                let mut p = Pen::new(c, w * k).round();
                p.dash = d.as_deref();
                p
            });
            page.polygon(&mapped, fill, pen);
        }
    }

    fn circle(&mut self, c: Point, r: f64, fill: Option<Rgb>, stroke: Option<(Rgb, f64)>) {
        self.grow(c, r + stroke.map_or(0.0, |s| s.1 / 2.0) + 0.25);
        let at = self.map(c);
        let k = self.k;
        if let Some(page) = self.page.as_deref_mut() {
            page.circle(at, r * k, fill, stroke.map(|(c, w)| Pen::new(c, w * k)));
        }
    }

    /// Texto centrado na vertical (dominant-baseline="middle"), com contorno branco opcional.
    #[allow(clippy::too_many_arguments)]
    fn text(&mut self, at: Point, text: &str, size: f64, anchor: Anchor, bold: bool, c: Rgb, angle: f64, halo: Option<f64>) {
        if text.trim().is_empty() {
            return;
        }
        let w = pdf::text_width(text, size, bold);
        let x0 = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => -w / 2.0,
            Anchor::End => -w,
        };
        let (s, co) = angle.to_radians().sin_cos();
        for (dx, dy) in [(x0, -size * 0.5), (x0 + w, -size * 0.5), (x0, size * 0.85), (x0 + w, size * 0.85)] {
            self.grow([at[0] + dx * co - dy * s, at[1] + dx * s + dy * co], 0.25);
        }
        let p = self.map(at);
        let k = self.k;
        if let Some(page) = self.page.as_deref_mut() {
            page.text_mid(p[0], p[1], text, size * k, anchor, bold, c, angle, halo.map(|h| h * k));
        }
    }

    /// Símbolo ISO 1219-1 em (x, y) metros, girado e espelhado como no desenho.
    fn symbol(&mut self, kind: &str, at: Point, rotation: f64, mirrored: bool, c: Rgb, scale: f64) {
        let (s, co) = rotation.to_radians().sin_cos();
        let tf = |a: f64, b: f64| -> Point {
            let b = if mirrored { -b } else { b };
            [at[0] + (a * co - b * s) * scale, at[1] + (a * s + b * co) * scale]
        };
        let pts_of = |v: &[f64]| -> Vec<Point> { v.chunks(2).map(|q| tf(q[0], q[1])).collect() };
        let dash_of = |st: &symbols::Style| -> Option<Vec<f64>> {
            if st.dash {
                Some(vec![3.0 * scale, 2.0 * scale])
            } else if st.chain {
                Some(vec![7.0 * scale, 2.0 * scale, scale, 2.0 * scale])
            } else {
                None
            }
        };
        for prim in symbols::symbol(kind) {
            match prim {
                Prim::Circle { cx, cy, r, fill } => {
                    let f = if *fill == Fill::Ink { c } else { WHITE };
                    self.circle(tf(*cx, *cy), r * scale, Some(f), Some((c, scale)));
                }
                Prim::Poly { pts, fill, style } => {
                    let f = if *fill == Fill::Ink { c } else { WHITE };
                    let d = dash_of(style);
                    self.polygon(&pts_of(pts), Some(f), Some((c, scale, d.as_deref())));
                }
                Prim::Line { pts, style } => {
                    let p = pts_of(pts);
                    let d = dash_of(style);
                    self.polyline(&p, c, scale, d.as_deref(), true);
                    let n = p.len();
                    if n >= 2 && (style.arrow_last || style.arrow_both) {
                        self.arrow(p[n - 2], p[n - 1], 5.0 * scale, 2.5 * scale, c);
                    }
                    if n >= 2 && style.arrow_both {
                        self.arrow(p[1], p[0], 5.0 * scale, 2.5 * scale, c);
                    }
                }
            }
        }
    }

    fn arrow(&mut self, from: Point, tip: Point, length: f64, half: f64, c: Rgb) {
        let h = symbols::arrowhead(from[0], from[1], tip[0], tip[1], length, half);
        self.polygon(&[[h[0], h[1]], [h[2], h[3]], [h[4], h[5]]], Some(c), None);
    }
}

/// Paredes de linha dupla: contorno e miolo em duas passadas, que deixam as junções limpas.
fn walls(ink: &mut Ink, project: &Project) {
    let walls: Vec<&Element> = project.elements.iter().filter(|e| e.kind == "wall" && e.points.len() == 2).collect();
    for pass in 0..2 {
        for e in &walls {
            let th = geom::wall_thickness(e);
            let (c, w) = if pass == 0 {
                (paper_color(e, [0x1e, 0x2b, 0x3c]), th + 0.06)
            } else {
                (if e.str_prop("fill") == "solid" { [0xc9, 0xce, 0xd6] } else { WHITE }, th)
            };
            // Ponta quadrada: estende meia espessura em cada lado.
            let (a, b) = (e.points[0], e.points[1]);
            let len = model::dist(a, b).max(1e-9);
            let (ux, uy) = ((b[0] - a[0]) / len * w / 2.0, (b[1] - a[1]) / len * w / 2.0);
            ink.polyline(&[[a[0] - ux, a[1] - uy], [b[0] + ux, b[1] + uy]], c, w, None, false);
        }
    }
}

/// Elementos da planta (porta de plan_svg_body), em metros.
fn plan_body(ink: &mut Ink, project: &Project) {
    walls(ink, project);
    let order = |layer: &str| model::LAYERS.iter().position(|(l, _)| *l == layer).unwrap_or(99);
    let mut items: Vec<&Element> = project.elements.iter().filter(|e| e.kind != "wall").collect();
    items.sort_by_key(|e| order(&e.layer));
    for e in items {
        let c = paper_color(e, color(&e.layer));
        // Hachura: traços finos ou preenchimento claro.
        match e.str_prop("hatch") {
            "" => {}
            "solid" => {
                if let Some(contour) = geom::closed_contour(e, None) {
                    ink.polygon(&contour, Some(tint(c, 0.7)), None);
                }
            }
            _ => {
                if geom::closed_contour(e, None).is_some() {
                    for (a, b) in geom::hatch_lines(e, None, 0.4) {
                        ink.polyline(&[a, b], c, 0.025, None, false);
                    }
                }
            }
        }
        let w = stroke_width(e);
        if model::is_shape_kind(&e.kind) {
            let dash = paper_dash(e);
            for (pts, closed) in geom::outlines(e, None) {
                if closed {
                    ink.polygon(&pts, None, Some((c, w, dash)));
                } else {
                    ink.polyline(&pts, c, w, dash, true);
                }
            }
            continue;
        }
        if e.points.len() == 2 {
            let (a, b) = (e.points[0], e.points[1]);
            let mid = [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0];
            let vertical = (b[1] - a[1]).abs() > (b[0] - a[0]).abs();
            let mut label = e.label().to_string();
            match e.kind.as_str() {
                "line" => {
                    ink.polyline(&[a, b], c, w, paper_dash(e), true);
                    if e.bool_prop("arrow") {
                        ink.arrow(a, b, 5.0 * w, 2.5 * w, c);
                    }
                    continue;
                }
                "room" => {
                    let pts = [a, [b[0], a[1]], b, [a[0], b[1]]];
                    ink.polygon(&pts, None, Some((c, w, paper_dash(e))));
                }
                "dimension" => {
                    let length = model::dist(a, b).max(1e-9);
                    let (nx, ny) = (-(b[1] - a[1]) / length * 0.4, (b[0] - a[0]) / length * 0.4);
                    ink.polyline(&[a, b], c, w, None, false);
                    let dim = color("dimensions");
                    ink.arrow(b, a, 0.5, 0.2, dim);
                    ink.arrow(a, b, 0.5, 0.2, dim);
                    for p in [a, b] {
                        ink.polyline(&[[p[0] - nx, p[1] - ny], [p[0] + nx, p[1] + ny]], c, w, None, false);
                    }
                    label = format!("{label}  {length:.2} m").trim().to_string();
                }
                _ => ink.polyline(&[a, b], c, w, None, true),
            }
            if matches!(e.kind.as_str(), "pipe" | "branch") && (!label.is_empty() || e.length_m() >= 6.0) {
                label = format!("{label}  DN {}\"", nominal_of(e)).trim().to_string();
            }
            if !label.is_empty() {
                let pipe = matches!(e.kind.as_str(), "pipe" | "branch");
                let size = if pipe { 0.55 } else { 0.65 };
                let rotated = vertical && matches!(e.kind.as_str(), "pipe" | "branch" | "dimension");
                let side = match e.kind.as_str() {
                    "pipe" => 0.7,
                    "branch" => -1.2,
                    _ => -0.7,
                };
                let at = if rotated { [mid[0] + side, mid[1]] } else { [mid[0], mid[1] - 0.6] };
                ink.text(at, &label, size, Anchor::Middle, false, c, if rotated { -90.0 } else { 0.0 }, Some(size * 0.35));
            }
        } else if let Some(&at) = e.points.first() {
            let label = e.label();
            if e.kind == "text" {
                let size = e.num("text_size").filter(|v| *v > 0.0).unwrap_or(0.7);
                let bold = !matches!(e.str_prop("weight"), "normal" | "400");
                let anchor = if e.str_prop("anchor") == "start" { Anchor::Start } else { Anchor::Middle };
                ink.text(at, label, size, anchor, bold, c, e.rotation(), Some(size * 0.35));
            } else if symbols::has_symbol(&e.kind) {
                ink.symbol(&e.kind, at, e.rotation(), e.bool_prop("mirrored"), c, SYMBOL_SCALE);
                if !label.is_empty() {
                    let (dx, dy, side) = symbols::label_position(&e.kind, e.rotation());
                    let anchor = if side == Side::Right { Anchor::Start } else { Anchor::Middle };
                    ink.text([at[0] + dx * SYMBOL_SCALE, at[1] + dy * SYMBOL_SCALE], label, 0.5, anchor, false, c, 0.0, Some(0.5 * 0.35));
                }
            }
        }
    }
    let pipes: Vec<&Element> = project.elements.iter().filter(|e| matches!(e.kind.as_str(), "pipe" | "branch") && e.points.len() == 2).collect();
    let (tees, open_ends) = model::pipe_nodes(&pipes, 1e-6, 20_000);
    for p in tees {
        ink.circle(p, 0.22, Some(color("main")), Some((WHITE, 0.06)));
    }
    for p in open_ends {
        ink.circle(p, 0.22, Some(WHITE), Some(([0xd9, 0x48, 0x0f], 0.08)));
    }
}

/// Vista isométrica (porta de scene_svg_group), em unidades da vista.
fn iso_body(ink: &mut Ink, scene: &isometric::Scene) {
    let dark = hex("#1f2933");
    let style = |role: Role| -> (Rgb, f64, Option<&'static [f64]>) {
        match role {
            Role::Floor => (hex("#b8c0c8"), 0.06, Some(&[0.4, 0.25])),
            Role::Pad => (hex("#8a95a3"), 0.05, Some(&[0.4, 0.25])),
            Role::Support => (hex("#8a95a3"), 0.05, None),
            Role::Main | Role::Ground => (dark, 0.16, None),
            Role::Branch => (dark, 0.11, None),
            Role::Feed => (dark, 0.09, None),
        }
    };
    // Pontas das linhas da rede: ali as ligações ficam sem o intervalo branco.
    let joints: Vec<isometric::V> = scene
        .lines
        .iter()
        .filter(|(l, r)| matches!(r, Role::Ground | Role::Main | Role::Branch | Role::Feed) && !l.is_empty())
        .flat_map(|(l, _)| [l[0], l[l.len() - 1]])
        .collect();
    let draw = |ink: &mut Ink, role: Role| {
        let (c, w, dash) = style(role);
        for (pts, _) in scene.lines.iter().filter(|(_, r)| *r == role) {
            if matches!(role, Role::Ground | Role::Main | Role::Branch | Role::Feed) {
                for halo in halo_paths(pts, &joints) {
                    ink.polyline(&halo, WHITE, w * 2.6, None, false);
                }
            }
            ink.polyline(pts, c, w, dash, true);
        }
    };
    for role in [Role::Floor, Role::Pad, Role::Support, Role::Ground] {
        draw(ink, role);
    }
    for s in scene.symbols.iter().filter(|s| s.ground) {
        ink.symbol(&s.kind, s.at, s.angle, false, dark, 0.05);
    }
    for role in [Role::Main, Role::Branch, Role::Feed] {
        draw(ink, role);
    }
    for s in scene.symbols.iter().filter(|s| !s.ground) {
        ink.symbol(&s.kind, s.at, s.angle, false, dark, 0.05);
    }
    for &d in &scene.dots {
        ink.circle(d, 0.14, Some(dark), None);
    }
    for &e in &scene.elbows {
        ink.polygon(&[[e[0] - 0.17, e[1] - 0.17], [e[0] + 0.17, e[1] - 0.17], [e[0] + 0.17, e[1] + 0.17], [e[0] - 0.17, e[1] + 0.17]], Some(dark), None);
    }
    let size = 0.75 * 0.8;
    for (at, text) in &scene.texts {
        ink.text([at[0] - 0.5, at[1]], text, size, Anchor::End, false, dark, 0.0, Some(size * 0.3));
    }
    for (at, angle, text, far) in &scene.tags {
        let a = angle.to_radians();
        let normal = [a.sin(), -a.cos()];
        let gap = size * 0.9 + if *far { 1.1 } else { 0.2 };
        ink.text([at[0] + normal[0] * gap, at[1] + normal[1] * gap], text, size, Anchor::Middle, false, dark, *angle, Some(size * 0.3));
    }
}

/// Trechos da linha onde vai o intervalo branco (cruzamentos por trás), sem os 0,9 junto às ligações.
fn halo_paths(pts: &[isometric::V], joints: &[isometric::V]) -> Vec<Vec<isometric::V>> {
    const CLEARANCE: f64 = 0.9;
    let near = |p: isometric::V| joints.iter().any(|j| model::dist(*j, p) < 1e-6);
    if pts.len() < 2 {
        return vec![];
    }
    let mut path = pts.to_vec();
    let trim = |path: &mut Vec<isometric::V>, from_start: bool| {
        let mut left = CLEARANCE;
        while path.len() >= 2 && left > 0.0 {
            let (a, b) = if from_start { (path[0], path[1]) } else { (path[path.len() - 1], path[path.len() - 2]) };
            let d = model::dist(a, b);
            if d <= left {
                left -= d;
                if from_start { path.remove(0) } else { path.pop().unwrap() };
            } else {
                let f = left / d;
                let p = [a[0] + (b[0] - a[0]) * f, a[1] + (b[1] - a[1]) * f];
                if from_start {
                    path[0] = p;
                } else {
                    let n = path.len();
                    path[n - 1] = p;
                }
                left = 0.0;
            }
        }
    };
    if near(pts[0]) {
        trim(&mut path, true);
    }
    if near(pts[pts.len() - 1]) {
        trim(&mut path, false);
    }
    if path.len() >= 2 { vec![path] } else { vec![] }
}

// ------------------------------------------------------------------ folhas

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum View {
    Plan,
    Iso,
    Materials(usize),
    Flow,
}

impl View {
    fn name(self) -> &'static str {
        match self {
            View::Plan => "PLANTA",
            View::Iso => "ISOMÉTRICA",
            View::Materials(_) => "LISTA DE MATERIAIS",
            View::Flow => "TRATAMENTO DO AR",
        }
    }
}

fn treatment_project(project: &Project) -> Option<Project> {
    project.settings.get("treatment_flow").and_then(|v| Project::from_value(v).ok()).filter(|p| !p.elements.is_empty())
}

fn flag(info: &Info, key: &str) -> bool {
    !get(info, key).eq_ignore_ascii_case("false")
}

/// Planta, isométrica, lista paginada de materiais e fluxograma do tratamento (quando existe).
pub fn views(project: &Project, info: &Info, include_isometric: bool) -> Result<Vec<View>, String> {
    let mut v = vec![View::Plan];
    if include_isometric {
        v.push(View::Iso);
    }
    if flag(info, "include_materials") {
        v.extend((0..material_pages(project, info)?.len()).map(View::Materials));
    }
    if flag(info, "include_flow") && treatment_project(project).is_some() {
        v.push(View::Flow);
    }
    Ok(v)
}

fn plan_title(project: &Project) -> &'static str {
    if project.elements.iter().any(|e| matches!(e.kind.as_str(), "pipe" | "branch")) {
        "PLANTA BAIXA - REDE DE AR COMPRIMIDO"
    } else if project.elements.iter().any(|e| e.kind == "consumer") || project.settings.contains_key("machine_table") {
        "PLANTA BAIXA - LAYOUT DAS MÁQUINAS"
    } else {
        "PLANTA BAIXA"
    }
}

fn measure(body: impl Fn(&mut Ink)) -> [f64; 4] {
    let mut ink = Ink::new(None, 1.0, [0.0, 0.0]);
    body(&mut ink);
    if ink.b[0].is_finite() { [ink.b[0] - 1.0, ink.b[1] - 1.0, ink.b[2] + 1.0, ink.b[3] + 1.0] } else { [0.0, 0.0, 60.0, 36.0] }
}

/// Uma folha pronta.
pub fn sheet(project: &Project, info: &Info, view: View, number: usize, total: usize) -> Result<Page, String> {
    let fmt = get(info, "format");
    let (width, height) = format_size(fmt).ok_or("Formato de folha inválido. Escolha A0, A1, A2, A3 ou A4.")?;
    let (fx0, fy0, fx1, fy1) = frame(fmt);
    let sheet_text = format!("{number:02}/{total:02}");
    let mut page = Page::new(width, height);
    sheet_frame(&mut page, fmt);
    let (_, ly) = legend(None, info, fmt, if view == View::Plan { "1:100000" } else { "SEM ESCALA" }, &sheet_text, view.name());
    let inset = if matches!(view, View::Materials(_)) { 12.0 } else { 6.0 };
    let area = (fx0 + inset, fy0 + 10.0, fx1 - inset, ly - 24.0);
    let area_size = (area.2 - area.0, area.3 - area.1);
    if area_size.0.min(area_size.1) < 30.0 {
        return Err("Os textos do carimbo ocupam a área do desenho. Escolha uma folha maior ou reduza os textos.".into());
    }
    let (cx, cy) = ((area.0 + area.2) / 2.0, (area.1 + area.3) / 2.0);
    let scale_text;
    let mut bar = None;
    match view {
        View::Plan | View::Flow => {
            let flow = (view == View::Flow).then(|| treatment_project(project)).flatten();
            let drawn = flow.as_ref().unwrap_or(project);
            let b = measure(|ink| plan_body(ink, drawn));
            let size = (b[2] - b[0], b[3] - b[1]);
            let (k, title, subtitle) = if view == View::Plan {
                let scale = get(info, "scale").trim().to_lowercase();
                let n = if matches!(scale.as_str(), "" | "auto" | "automática" | "automatica") {
                    choose_scale(size, area_size)?
                } else {
                    let n: f64 = scale.trim_start_matches("1:").replace(',', ".").parse().map_err(|_| {
                        "Escala inválida. Use auto ou o denominador, por exemplo 100 para 1:100.".to_string()
                    })?;
                    if !n.is_finite() || n <= 0.0 {
                        return Err("O denominador da escala deve ser positivo e finito.".into());
                    }
                    if size.0 * 1000.0 / n > area_size.0 + 1e-6 || size.1 * 1000.0 / n > area_size.1 + 1e-6 {
                        let suggested = choose_scale(size, area_size)?;
                        return Err(format!(
                            "A planta não cabe em {fmt} na escala 1:{}. Use 1:{}, escala automática ou uma folha maior.",
                            number_text(n),
                            number_text(suggested)
                        ));
                    }
                    n
                };
                scale_text = format!("1:{}", number_text(n));
                bar = Some(n);
                (1000.0 / n, plan_title(project).to_string(), format!("ESCALA {scale_text}"))
            } else {
                scale_text = "SEM ESCALA".into();
                let k = (area_size.0 / size.0.max(0.01)).min(area_size.1 / size.1.max(0.01));
                (k, "FLUXOGRAMA DO TRATAMENTO DO AR".to_string(), String::new())
            };
            let t = [cx - (b[0] + b[2]) / 2.0 * k, cy - (b[1] + b[3]) / 2.0 * k];
            let mut ink = Ink::new(Some(&mut page), k, t);
            plan_body(&mut ink, drawn);
            view_title(&mut page, cx, area.3 + 6.0, &title, &subtitle, area_size.0);
        }
        View::Iso => {
            let scene = isometric::build_scene(project);
            let b = measure(|ink| iso_body(ink, &scene));
            let size = (b[2] - b[0], b[3] - b[1]);
            let k = (area_size.0 / size.0.max(0.01)).min(area_size.1 / size.1.max(0.01));
            let t = [cx - (b[0] + b[2]) / 2.0 * k, cy - (b[1] + b[3]) / 2.0 * k];
            let mut ink = Ink::new(Some(&mut page), k, t);
            iso_body(&mut ink, &scene);
            scale_text = "SEM ESCALA".into();
            let subtitle = format!("SEM ESCALA | ALTURAS AMPLIADAS {}x", number_text(isometric::Z_EXAGGERATION));
            view_title(&mut page, cx, area.3 + 6.0, "VISTA ISOMÉTRICA - REDE DE AR COMPRIMIDO", &subtitle, area_size.0);
        }
        View::Materials(index) => {
            scale_text = "SEM ESCALA".into();
            let pages = material_pages(project, info)?;
            let rows = pages.get(index).cloned().unwrap_or_default();
            let widths = material_widths(fmt);
            let header: Vec<Vec<String>> = MATERIAL_COLUMNS.iter().map(|c| vec![c.to_string()]).collect();
            let all: Vec<(Vec<Vec<String>>, f64)> = std::iter::once((header, 10.0)).chain(rows).collect();
            let total_h: f64 = all.iter().map(|r| r.1).sum();
            let total_w: f64 = widths.iter().sum();
            let (ox, oy) = (cx - total_w / 2.0, cy - total_h / 2.0);
            let mut y = oy;
            for (i, (cells, h)) in all.iter().enumerate() {
                let mut x = ox;
                for (lines, w) in cells.iter().zip(widths) {
                    page.rect(x, y, w, *h, Some(WHITE), Some(Pen::new(INK, 0.25)));
                    for (n, text) in lines.iter().enumerate() {
                        t(&mut page, x + 2.0, y + 5.0 + n as f64 * 3.8, text, 3.0, Anchor::Start, i == 0);
                    }
                    x += w;
                }
                y += h;
            }
            view_title(&mut page, cx, area.3 + 6.0, "LISTA DE MATERIAIS", "", area_size.0);
        }
    }
    if let Some(n) = bar {
        scale_bar(&mut page, cx, area.3 + 18.0, n);
    }
    let (legend_x, legend_top) = legend(Some(&mut page), info, fmt, &scale_text, &sheet_text, view.name());
    if view == View::Plan {
        // Rosa dos ventos, quadro de máquinas e simbologia à esquerda da legenda.
        let mut radius = (6.0f64).max(14.0f64.min((fy1 - legend_top) / 2.0 - 6.0).min((legend_x - fx0) / 2.0 - 8.0));
        if legend_x - fx0 < 120.0 {
            radius = radius.min(8.0);
        }
        let machines = machine_rows(project);
        if !machines.is_empty() {
            radius = radius.min(9.0);
        }
        let rose_cx = fx0 + 8.0 + radius * 1.3;
        rose(&mut page, rose_cx, (legend_top + fy1) / 2.0, radius, north_angle(info));
        let mut bx = (rose_cx + radius * 1.5 + 6.0, legend_top + 2.0, legend_x - 4.0, fy1 - 2.0);
        if !machines.is_empty() {
            let used = machine_table(&mut page, &machines, bx);
            bx.1 += used + 3.0;
        }
        symbol_legend(&mut page, project, bx);
    }
    if view == View::Iso {
        let rows = diameter_rows(project);
        if !rows.is_empty() && legend_x - fx0 >= 70.0 {
            diameter_table(&mut page, &rows, (fx0 + 4.0, legend_top + 2.0, (legend_x - 4.0).min(fx0 + 4.0 + 190.0), fy1 - 2.0));
        }
    }
    Ok(page)
}

/// Todas as folhas num documento PDF.
pub fn document(project: &Project, info: &Info, include_isometric: bool) -> Result<pdf::Document, String> {
    let views = views(project, info, include_isometric)?;
    let total = views.len();
    let pages = views.iter().enumerate().map(|(i, v)| sheet(project, info, *v, i + 1, total)).collect::<Result<Vec<_>, _>>()?;
    Ok(pdf::Document {
        title: get(info, "title").to_string(),
        author: get(info, "author").to_string(),
        subject: Some(get(info, "project")).filter(|s| !s.is_empty()).unwrap_or(&project.title).to_string(),
        pages,
    })
}

/// Grava o PDF; o destino só é substituído no fim, já completo. Devolve o número de folhas.
pub fn export_pdf(project: &Project, info: &Info, include_isometric: bool, path: &Path) -> Result<usize, String> {
    let doc = document(project, info, include_isometric)?;
    write_pdf(&doc, path)?;
    Ok(doc.pages.len())
}

/// Grava um documento já montado, num arquivo temporário ao lado e trocado no fim.
pub fn write_pdf(doc: &pdf::Document, path: &Path) -> Result<(), String> {
    let bytes = doc.to_bytes();
    let dir = path.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("folhas");
    let tmp = dir.join(format!(".{stem}-{}.tmp", std::process::id()));
    std::fs::write(&tmp, &bytes).map_err(|e| format!("Não foi possível gravar o PDF: {e}"))?;
    if let Err(e) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Não foi possível gravar o PDF (o arquivo está aberto em outro programa?): {e}"));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn automatic_scale_follows_the_python_series() {
        assert_eq!(choose_scale((60.0, 36.0), (378.0, 200.0)).unwrap(), 200.0);
        assert_eq!(choose_scale((1.0, 1.0), (300.0, 200.0)).unwrap(), 5.0);
        assert_eq!(choose_scale((70.0, 10.0), (300.0, 200.0)).unwrap(), 250.0);
    }

    #[test]
    fn example_exports_plan_iso_and_materials() {
        let p = model::example_project();
        let info = sheet_info(&p);
        let v = views(&p, &info, true).unwrap();
        assert_eq!(&v[..2], &[View::Plan, View::Iso]);
        assert!(v.iter().any(|x| matches!(x, View::Materials(0))));
        let doc = document(&p, &info, true).unwrap();
        assert_eq!(doc.pages.len(), v.len());
        assert!(doc.to_bytes().len() > 5000);
    }

    #[test]
    fn fixed_scale_that_does_not_fit_is_refused() {
        let p = model::example_project();
        let mut info = sheet_info(&p);
        info.insert("scale".into(), "10".into());
        let err = sheet(&p, &info, View::Plan, 1, 1).err().unwrap();
        assert!(err.contains("não cabe"), "{err}");
    }

    #[test]
    fn materials_count_pipes_parts_and_corners() {
        let p = model::example_project();
        let rows = material_rows(&p);
        assert!(rows.iter().any(|r| r[0] == "Linha principal" && r[3] == "m"));
        assert!(rows.iter().any(|r| r[0].starts_with("Curva 90°") && r[3] == "un"));
        assert!(rows.iter().any(|r| r[0] == "Compressor" && r[4] == "1"));
    }

    #[test]
    fn north_and_nominal_parsing() {
        let mut info = Info::new();
        info.insert("north".into(), "30,5°".into());
        assert!((north_angle(&info) - 30.5).abs() < 1e-9);
        assert_eq!(nominal_inches("1 1/2"), Some(1.5));
        assert_eq!(nominal_inches("abc"), None);
        assert_eq!(internal_mm("3"), Some(77.9));
    }
}
