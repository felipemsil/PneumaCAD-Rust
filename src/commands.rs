//! Caixa de comando (Ctrl+L): nomes e atalhos das ferramentas, coordenadas e comandos completos.
//! Os nomes seguem docs/comandos.md da versão em Python.
use crate::fmt;
use crate::model::Point;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Select,
    Pan,
    Wall,
    Room,
    Pipe,
    Branch,
    Line,
    Dimension,
    Text,
    Polyline,
    Circle,
    Arc,
    Rect,
    Ellipse,
    Move,
    Copy,
    Measure,
    Fitting,
    Rotate,
    Mirror,
    Scale,
    Offset,
    Trim,
    Extend,
    Fillet,
    Chamfer,
    Break,
    PolarArray,
    Insert(&'static str),
}

impl Tool {
    /// Tipo de elemento criado pela ferramenta, se houver.
    pub fn kind(self) -> Option<&'static str> {
        Some(match self {
            Tool::Wall => "wall",
            Tool::Room => "room",
            Tool::Pipe => "pipe",
            Tool::Branch => "branch",
            Tool::Line => "line",
            Tool::Dimension => "dimension",
            Tool::Text => "text",
            Tool::Polyline => "polyline",
            Tool::Circle => "circle",
            Tool::Arc => "arc",
            Tool::Rect => "rect",
            Tool::Ellipse => "ellipse",
            Tool::Insert(k) => k,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Tool::Select => "Selecionar",
            Tool::Pan => "Mover vista",
            Tool::Move => "Mover",
            Tool::Copy => "Copiar",
            Tool::Measure => "Medir",
            Tool::Fitting => "Curva/joelho",
            Tool::Rotate => "Girar",
            Tool::Mirror => "Espelhar",
            Tool::Scale => "Escala",
            Tool::Offset => "Deslocar paralelo",
            Tool::Trim => "Aparar",
            Tool::Extend => "Estender",
            Tool::Fillet => "Concordar",
            Tool::Chamfer => "Chanfrar",
            Tool::Break => "Quebrar",
            Tool::PolarArray => "Matriz polar",
            other => other.kind().map(crate::model::kind_name).unwrap_or("Ferramenta"),
        }
    }

    /// Ferramentas de dois cliques (início e fim).
    pub fn is_two_point(self) -> bool {
        matches!(
            self,
            Tool::Wall | Tool::Room | Tool::Pipe | Tool::Branch | Tool::Line | Tool::Dimension | Tool::Rect | Tool::Circle | Tool::Ellipse
        )
    }

    /// Continua a partir do ponto final (desenho contínuo).
    pub fn chains(self) -> bool {
        matches!(self, Tool::Wall | Tool::Pipe | Tool::Branch | Tool::Line)
    }

    /// Obedece ao modo ortogonal sem precisar de Shift.
    pub fn ortho_by_default(self) -> bool {
        matches!(self, Tool::Wall | Tool::Pipe | Tool::Branch | Tool::Dimension | Tool::Move | Tool::Copy | Tool::Mirror)
    }

    /// Ferramentas que apontam um objeto (o clique escolhe o objeto, sem encaixe).
    pub fn picks(self) -> bool {
        matches!(self, Tool::Trim | Tool::Extend | Tool::Break | Tool::Fillet | Tool::Chamfer | Tool::Offset)
    }

    /// Ferramentas que agem sobre a seleção a partir de um ponto base.
    pub fn transforms(self) -> bool {
        matches!(self, Tool::Rotate | Tool::Mirror | Tool::Scale | Tool::PolarArray)
    }

    /// Cantos opostos (largura e altura).
    pub fn is_box(self) -> bool {
        matches!(self, Tool::Room | Tool::Rect | Tool::Ellipse)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Undo,
    Redo,
    Erase,
    SelectAll,
    Fit,
    Save,
    Cancel,
    Help,
    BendsAll,
    ElbowsAll,
    Explode,
    /// Alterna entre a planta e a vista isométrica da rede.
    Isometric,
    /// Abre a exportação das folhas em PDF.
    ExportPdf,
    /// Abre o dimensionamento de um percurso.
    Sizing,
    /// Abre a verificação da rede.
    Check,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Command {
    Tool(Tool),
    Action(Action),
    /// Ponto absoluto (ou relativo ao último ponto, com @).
    Point { p: Point, relative: bool },
    /// Distância na direção do cursor.
    Distance(f64),
    /// Ferramenta com todos os pontos de uma vez: "tronco 0 0 10 0", "circulo 10 10 3".
    Full { tool: Tool, numbers: Vec<f64>, text: String },
    /// Deslocamento direto: "mover 2 3" ou "copiar 0 5".
    Offset { copy: bool, dx: f64, dy: f64 },
    RotateBy(f64),
    /// Matriz retangular da seleção: linhas, colunas, espaçamento em X e em Y.
    ArrayRect { rows: usize, cols: usize, dx: f64, dy: f64 },
    Grid(f64),
    Zoom(f64),
    Unknown(String),
}

/// Tira acentos e o prefixo "_." usado em scripts do AutoCAD.
pub fn normalize(word: &str) -> String {
    let w = word.trim().trim_start_matches(['_', '.', '-']).to_lowercase();
    w.chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'ê' | 'è' => 'e',
            'í' | 'î' => 'i',
            'ó' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ü' => 'u',
            'ç' => 'c',
            c => c,
        })
        .collect()
}

pub const TOOL_NAMES: &[(&str, Tool)] = &[
    ("selecionar", Tool::Select),
    ("sel", Tool::Select),
    ("pan", Tool::Pan),
    ("p", Tool::Pan),
    ("parede", Tool::Wall),
    ("wall", Tool::Wall),
    ("ambiente", Tool::Room),
    ("rectang", Tool::Room),
    ("rec", Tool::Room),
    ("tronco", Tool::Pipe),
    ("linha", Tool::Pipe),
    ("line", Tool::Pipe),
    ("l", Tool::Pipe),
    ("ramal", Tool::Branch),
    ("auxiliar", Tool::Line),
    ("linhaauxiliar", Tool::Line),
    ("cota", Tool::Dimension),
    ("dimlinear", Tool::Dimension),
    ("dli", Tool::Dimension),
    ("texto", Tool::Text),
    ("text", Tool::Text),
    ("polilinha", Tool::Polyline),
    ("pl", Tool::Polyline),
    ("pline", Tool::Polyline),
    ("circulo", Tool::Circle),
    ("ci", Tool::Circle),
    ("circle", Tool::Circle),
    ("arco", Tool::Arc),
    ("arc", Tool::Arc),
    ("retangulo", Tool::Rect),
    ("rect", Tool::Rect),
    ("elipse", Tool::Ellipse),
    ("ellipse", Tool::Ellipse),
    ("el", Tool::Ellipse),
    ("mover", Tool::Move),
    ("m", Tool::Move),
    ("move", Tool::Move),
    ("copiar", Tool::Copy),
    ("co", Tool::Copy),
    ("cp", Tool::Copy),
    ("copy", Tool::Copy),
    ("medir", Tool::Measure),
    ("di", Tool::Measure),
    ("dist", Tool::Measure),
    ("girar", Tool::Rotate),
    ("rotacionar", Tool::Rotate),
    ("ro", Tool::Rotate),
    ("rotate", Tool::Rotate),
    ("espelhar", Tool::Mirror),
    ("mi", Tool::Mirror),
    ("mirror", Tool::Mirror),
    ("escala", Tool::Scale),
    ("escalar", Tool::Scale),
    ("sc", Tool::Scale),
    ("scale", Tool::Scale),
    ("deslocar", Tool::Offset),
    ("equidistante", Tool::Offset),
    ("offset", Tool::Offset),
    ("o", Tool::Offset),
    ("aparar", Tool::Trim),
    ("cortar", Tool::Trim),
    ("tr", Tool::Trim),
    ("trim", Tool::Trim),
    ("estender", Tool::Extend),
    ("prolongar", Tool::Extend),
    ("ex", Tool::Extend),
    ("extend", Tool::Extend),
    ("concordar", Tool::Fillet),
    ("concordancia", Tool::Fillet),
    ("f", Tool::Fillet),
    ("fillet", Tool::Fillet),
    ("chanfrar", Tool::Chamfer),
    ("chanfro", Tool::Chamfer),
    ("cha", Tool::Chamfer),
    ("chamfer", Tool::Chamfer),
    ("quebrar", Tool::Break),
    ("br", Tool::Break),
    ("break", Tool::Break),
    ("matrizpolar", Tool::PolarArray),
    ("arraypolar", Tool::PolarArray),
    ("curva", Tool::Fitting),
    ("joelho", Tool::Fitting),
    ("valvula", Tool::Insert("valve")),
    ("consumo", Tool::Insert("consumer")),
    ("purgador", Tool::Insert("drain")),
    ("compressor", Tool::Insert("compressor")),
    ("resfriador", Tool::Insert("aftercooler")),
    ("reservatorio", Tool::Insert("receiver")),
    ("secador", Tool::Insert("dryer")),
    ("filtro", Tool::Insert("filter")),
    ("separador", Tool::Insert("separator")),
    ("separadoroleo", Tool::Insert("oil_separator")),
    ("lubrifil", Tool::Insert("frl")),
    ("regulador", Tool::Insert("regulator")),
    ("lubrificador", Tool::Insert("lubricator")),
    ("manometro", Tool::Insert("gauge")),
];

const ACTION_NAMES: &[(&str, Action)] = &[
    ("desfazer", Action::Undo),
    ("u", Action::Undo),
    ("undo", Action::Undo),
    ("refazer", Action::Redo),
    ("redo", Action::Redo),
    ("apagar", Action::Erase),
    ("excluir", Action::Erase),
    ("e", Action::Erase),
    ("erase", Action::Erase),
    ("del", Action::Erase),
    ("todos", Action::SelectAll),
    ("tudo", Action::SelectAll),
    ("all", Action::SelectAll),
    ("ajustar", Action::Fit),
    ("enquadrar", Action::Fit),
    ("salvar", Action::Save),
    ("save", Action::Save),
    ("qsave", Action::Save),
    ("cancelar", Action::Cancel),
    ("esc", Action::Cancel),
    ("cancel", Action::Cancel),
    ("ajuda", Action::Help),
    ("help", Action::Help),
    ("?", Action::Help),
    ("curvas", Action::BendsAll),
    ("joelhos", Action::ElbowsAll),
    ("explodir", Action::Explode),
    ("x", Action::Explode),
    ("explode", Action::Explode),
    ("iso", Action::Isometric),
    ("isometrica", Action::Isometric),
    ("isometrico", Action::Isometric),
    ("pdf", Action::ExportPdf),
    ("exportarpdf", Action::ExportPdf),
    ("folhas", Action::ExportPdf),
    ("dimensionar", Action::Sizing),
    ("dimensionamento", Action::Sizing),
    ("verificar", Action::Check),
    ("verificacao", Action::Check),
];

pub fn tool_by_name(word: &str) -> Option<Tool> {
    let w = normalize(word);
    TOOL_NAMES.iter().find(|(n, _)| *n == w).map(|(_, t)| *t)
}

/// Nomes completos que começam pelo texto (para completar com Tab).
pub fn complete(prefix: &str) -> Vec<&'static str> {
    let p = normalize(prefix);
    if p.is_empty() {
        return vec![];
    }
    let mut out: Vec<&'static str> = TOOL_NAMES
        .iter()
        .map(|(n, _)| *n)
        .chain(ACTION_NAMES.iter().map(|(n, _)| *n))
        .filter(|n| n.len() > 2 && n.starts_with(&p))
        .collect();
    out.dedup();
    out
}

/// Lê números com vírgula decimal ou ponto. "1,5 2,5" são dois números; "2,3" sozinho é um ponto X,Y.
fn numbers(words: &[&str]) -> Option<Vec<f64>> {
    let mut out = vec![];
    for w in words {
        if let Some(v) = fmt::parse(w) {
            out.push(v);
        } else {
            out.extend(compact_point(w)?);
        }
    }
    Some(out)
}

/// "2,3" ou "1.5,2.5" (ponto compacto com vírgula separando X e Y).
fn compact_point(w: &str) -> Option<[f64; 2]> {
    for sep in [';', ','] {
        if let Some((a, b)) = w.split_once(sep) {
            let x: f64 = a.trim().parse().ok()?;
            let y: f64 = b.trim().parse().ok()?;
            return Some([x, y]);
        }
    }
    None
}

fn point_text(text: &str) -> Option<Command> {
    let t = text.trim();
    let (relative, body) = if let Some(r) = t.strip_prefix('@') {
        (true, r)
    } else if let Some(r) = t.strip_prefix('#') {
        (false, r)
    } else {
        (false, t)
    };
    // @5<90: distância e ângulo
    if let Some((d, a)) = body.split_once('<') {
        let d = fmt::parse(d)?;
        let a = fmt::parse(a)?.to_radians();
        return Some(Command::Point { p: [d * a.cos(), d * a.sin()], relative: true });
    }
    let words: Vec<&str> = body.split_whitespace().collect();
    match words.len() {
        1 => {
            if let Some(p) = compact_point(words[0]) {
                return Some(Command::Point { p, relative });
            }
            if !relative {
                return fmt::parse(words[0]).map(Command::Distance);
            }
            None
        }
        2 => {
            let x = fmt::parse(words[0])?;
            let y = fmt::parse(words[1])?;
            Some(Command::Point { p: [x, y], relative })
        }
        _ => None,
    }
}

pub fn parse(text: &str) -> Command {
    let text = text.trim();
    if text.is_empty() {
        return Command::Unknown(String::new());
    }
    if let Some(c) = point_text(text) {
        return c;
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let head = normalize(words[0]);
    let rest = &words[1..];
    if head == "z" || head == "zoom" {
        return match rest.first().map(|w| normalize(w)) {
            None => Command::Action(Action::Fit),
            Some(w) if w == "e" || w == "ajustar" => Command::Action(Action::Fit),
            Some(w) => fmt::parse(&w).filter(|v| *v > 0.0).map(Command::Zoom).unwrap_or(Command::Unknown(text.into())),
        };
    }
    if matches!(head.as_str(), "passo" | "espacamento" | "snapunit") {
        return rest
            .first()
            .and_then(|w| fmt::parse(w))
            .filter(|v| *v > 0.0)
            .map(Command::Grid)
            .unwrap_or(Command::Unknown(text.into()));
    }
    if let Some((_, a)) = ACTION_NAMES.iter().find(|(n, _)| *n == head) {
        return Command::Action(*a);
    }
    if matches!(head.as_str(), "matriz" | "array" | "ar" | "arrayrect") {
        return match numbers(rest).as_deref() {
            None | Some([]) => Command::Unknown(text.into()),
            Some([r, c, dx, dy]) if *r >= 1.0 && *c >= 1.0 && r.fract() == 0.0 && c.fract() == 0.0 => {
                Command::ArrayRect { rows: *r as usize, cols: *c as usize, dx: *dx, dy: *dy }
            }
            _ => Command::Unknown(text.into()),
        };
    }
    if let Some(tool) = tool_by_name(&head) {
        if rest.is_empty() {
            return Command::Tool(tool);
        }
        if tool == Tool::Rotate && rest.len() == 1 {
            if let Some(v) = fmt::parse(rest[0]) {
                return Command::RotateBy(v);
            }
        }
        if matches!(tool, Tool::Move | Tool::Copy) {
            // "copy 0,0 @0,5" ou "move #0,0 12,8": base e destino compactos.
            if rest.len() == 2 && (rest[0].starts_with(['#', '@']) || rest[1].starts_with(['#', '@'])) {
                let a = compact_point(rest[0].trim_start_matches(['#', '@']));
                let b = compact_point(rest[1].trim_start_matches(['#', '@']));
                if let (Some(a), Some(b)) = (a, b) {
                    let (dx, dy) = if rest[1].starts_with('@') { (b[0], b[1]) } else { (b[0] - a[0], b[1] - a[1]) };
                    return Command::Offset { copy: tool == Tool::Copy, dx, dy };
                }
            }
            if let Some(n) = numbers(rest) {
                let copy = tool == Tool::Copy;
                return match n.as_slice() {
                    [dx, dy] => Command::Offset { copy, dx: *dx, dy: *dy },
                    [x0, y0, x1, y1] => Command::Offset { copy, dx: x1 - x0, dy: y1 - y0 },
                    _ => Command::Unknown(text.into()),
                };
            }
        }
        if tool == Tool::Text {
            // texto 2 3 Produção
            if rest.len() >= 3 {
                if let (Some(x), Some(y)) = (fmt::parse(rest[0]), fmt::parse(rest[1])) {
                    return Command::Full { tool, numbers: vec![x, y], text: rest[2..].join(" ") };
                }
            }
            return Command::Unknown(text.into());
        }
        // "pl 0,0 5,0 5,3": todos os números em pares compactos (vírgula separa X e Y).
        if rest.len() >= 2 && rest.iter().all(|w| w.matches(',').count() == 1 && !w.contains('.')) {
            if let Some(n) = rest.iter().map(|w| compact_point(w)).collect::<Option<Vec<_>>>() {
                return Command::Full { tool, numbers: n.concat(), text: String::new() };
            }
        }
        if let Some(n) = numbers(rest) {
            return Command::Full { tool, numbers: n, text: String::new() };
        }
    }
    Command::Unknown(text.into())
}

/// Sugestões para um comando desconhecido (nomes parecidos).
pub fn suggestions(word: &str) -> Vec<&'static str> {
    let w = normalize(word);
    let mut scored: Vec<(usize, &'static str)> = TOOL_NAMES
        .iter()
        .map(|(n, _)| *n)
        .chain(ACTION_NAMES.iter().map(|(n, _)| *n))
        .filter(|n| n.len() > 2)
        .map(|n| (distance(&w, n), n))
        .filter(|(d, _)| *d <= 2)
        .collect();
    scored.sort();
    scored.into_iter().map(|(_, n)| n).take(3).collect()
}

fn distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.iter().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push((prev[j] + usize::from(ca != cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands() {
        assert_eq!(parse("tronco"), Command::Tool(Tool::Pipe));
        assert_eq!(parse("Válvula"), Command::Tool(Tool::Insert("valve")));
        assert_eq!(parse("2 3"), Command::Point { p: [2.0, 3.0], relative: false });
        assert_eq!(parse("1,5 2,5"), Command::Point { p: [1.5, 2.5], relative: false });
        assert_eq!(parse("2,3"), Command::Point { p: [2.0, 3.0], relative: false });
        assert_eq!(parse("@2,3"), Command::Point { p: [2.0, 3.0], relative: true });
        assert_eq!(parse("5"), Command::Distance(5.0));
        match parse("@5<90") {
            Command::Point { p, relative: true } => assert!(p[0].abs() < 1e-9 && (p[1] - 5.0).abs() < 1e-9),
            other => panic!("{other:?}"),
        }
        assert_eq!(parse("mover 2 3"), Command::Offset { copy: false, dx: 2.0, dy: 3.0 });
        assert_eq!(parse("copy 0,0 @0,5"), Command::Offset { copy: true, dx: 0.0, dy: 5.0 });
        assert_eq!(parse("move #0,0 12,8"), Command::Offset { copy: false, dx: 12.0, dy: 8.0 });
        assert_eq!(parse("move 0 0 12 8"), Command::Offset { copy: false, dx: 12.0, dy: 8.0 });
        assert_eq!(parse("circulo 10 10 3"), Command::Full { tool: Tool::Circle, numbers: vec![10.0, 10.0, 3.0], text: String::new() });
        assert_eq!(parse("pl 0,0 5,0 5,3").clone(), Command::Full { tool: Tool::Polyline, numbers: vec![0.0, 0.0, 5.0, 0.0, 5.0, 3.0], text: String::new() });
        assert_eq!(parse("texto 2 3 Produção"), Command::Full { tool: Tool::Text, numbers: vec![2.0, 3.0], text: "Produção".into() });
        assert_eq!(parse("passo 0,1"), Command::Grid(0.1));
        assert_eq!(parse("z e"), Command::Action(Action::Fit));
        assert_eq!(parse("girar 45"), Command::RotateBy(45.0));
        assert_eq!(parse("girar"), Command::Tool(Tool::Rotate));
        assert_eq!(parse("TRIM"), Command::Tool(Tool::Trim));
        assert_eq!(parse("matriz 2 3 5 4"), Command::ArrayRect { rows: 2, cols: 3, dx: 5.0, dy: 4.0 });
        assert_eq!(parse("espelhar 0,0 0,5"), Command::Full { tool: Tool::Mirror, numbers: vec![0.0, 0.0, 0.0, 5.0], text: String::new() });
        assert_eq!(parse("deslocar 0,5"), Command::Full { tool: Tool::Offset, numbers: vec![0.5], text: String::new() });
        assert_eq!(parse("x"), Command::Action(Action::Explode));
        assert_eq!(parse("Isométrica"), Command::Action(Action::Isometric));
        assert_eq!(parse("pdf"), Command::Action(Action::ExportPdf));
        assert_eq!(parse("Dimensionar"), Command::Action(Action::Sizing));
        assert_eq!(parse("verificação"), Command::Action(Action::Check));
        assert_eq!(parse("_.ERASE"), Command::Action(Action::Erase));
        assert!(suggestions("tronko").contains(&"tronco"));
        assert!(complete("cir").contains(&"circulo"));
    }
}
