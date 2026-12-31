//! Janela principal: cabeçalho com abas e caixa de comando (Ctrl+L), trilho de ferramentas à esquerda com
//! gaveta, área de desenho, propriedades à direita, barra de estado e Página Iniciar. Mesmo layout do PR #8.
use crate::commands::{self, Action, Command, Tool};
use crate::geom::{self, Grip, SnapMode};
use crate::history::History;
use crate::model::{self, Element, Point, Project};
use crate::render::{self, NetCache, Scene, View};
use crate::{checks, dxf, edit_ops, elements, engineering, fmt, isometric, logs, records, sheet, splash, symbols, theme, update};
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Key, KeyboardShortcut, Layout, Margin, Modifiers, Pos2, Rect, RichText,
    Sense, Shape, Stroke, TextEdit, Vec2, pos2, vec2,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const RECENTS_KEY: &str = "pneumacad_recentes";
const LAST_EXIT_KEY: &str = "pneumacad_ultima_saida";
const AUTO_UPDATE_KEY: &str = "pneumacad_atualizar_ao_abrir";
const LAST_CHECK_KEY: &str = "pneumacad_ultima_busca_de_versao";
const MAX_RECENTS: usize = 12;
const SNAP_PX: f32 = 9.0;
const HIT_PX: f32 = 7.0;

pub const NOMINALS: [&str; 14] = ["1/2", "3/4", "1", "1 1/4", "1 1/2", "2", "2 1/2", "3", "3 1/2", "4", "5", "6", "8", "10"];
pub const COLORS: [(&str, &str); 12] = [
    ("Por camada", ""),
    ("Branco", "#ffffff"),
    ("Cinza claro", "#c3c9d1"),
    ("Cinza", "#8a929c"),
    ("Cinza escuro", "#5b636d"),
    ("Vermelho", "#ff5c5c"),
    ("Laranja", "#f0a04b"),
    ("Amarelo", "#f2d04d"),
    ("Verde", "#5fd38d"),
    ("Ciano", "#4fd3e6"),
    ("Azul", "#5b9bf0"),
    ("Magenta", "#e070d8"),
];
pub const LINETYPE_NAMES: [(&str, &str); 5] = [
    ("continuous", "Contínua"),
    ("dashed", "Tracejada"),
    ("hidden", "Tracejada curta"),
    ("dashdot", "Traço e ponto"),
    ("dotted", "Pontilhada"),
];
pub const WEIGHTS: [f64; 10] = [0.0, 0.13, 0.18, 0.25, 0.35, 0.50, 0.70, 1.00, 1.40, 2.00];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Page {
    Start,
    Drawing,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Draw,
    Modify,
    Network,
    Annotate,
    Tools,
    View,
}

impl Group {
    const ALL: [Group; 6] = [Group::Draw, Group::Modify, Group::Network, Group::Annotate, Group::Tools, Group::View];
    fn name(self) -> &'static str {
        match self {
            Group::Draw => "Desenho",
            Group::Modify => "Modificar",
            Group::Network => "Rede de ar",
            Group::Annotate => "Anotar",
            Group::Tools => "Ferramentas",
            Group::View => "Vista",
        }
    }
}

enum Drag {
    Move { origin: Point, before: Project, original: HashMap<String, Vec<Point>> },
    Grip { id: String, grip: Grip, before: Project },
    Window { start: Pos2 },
}

/// Parâmetros das ferramentas de modificação (ficam entre um uso e outro).
pub struct ModifyParams {
    offset: f64,
    fillet: f64,
    chamfer: f64,
    keep_original: bool,
    rows: usize,
    cols: usize,
    dx: f64,
    dy: f64,
    polar_count: usize,
    polar_angle: f64,
}

impl Default for ModifyParams {
    fn default() -> Self {
        ModifyParams { offset: 0.5, fillet: 0.0, chamfer: 0.5, keep_original: true, rows: 2, cols: 3, dx: 5.0, dy: 5.0, polar_count: 6, polar_angle: 360.0 }
    }
}

/// Singularidades da janela de dimensionamento (chave sem a ligação).
const CALC_FITTINGS: [&str; 8] = ["tee_run", "tee_branch", "gate_valve", "globe_valve", "elbow_90", "bend_90_long", "bend_45", "bend_180_long"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Connection {
    Threaded,
    Flanged,
    /// As contagens do trecho, roscadas e flangeadas juntas.
    Mixed,
}

/// Cálculo feito com as entradas atuais, pronto para registrar ou aplicar.
struct CalcDone {
    inputs: engineering::RunInputs,
    counts: std::collections::BTreeMap<String, u32>,
    result: engineering::RunResult,
    target: Option<String>,
    fingerprint: Option<String>,
}

/// Janela de dimensionamento de um percurso (porta de calculator.py).
struct CalcDialog {
    base: String,
    expansion: String,
    length: String,
    pressure: String,
    drop: String,
    connection: Connection,
    counts: [String; 8],
    mixed: std::collections::BTreeMap<String, u32>,
    target: Option<String>,
    target_fp: Option<String>,
    done: Option<CalcDone>,
    output: String,
}

impl CalcDialog {
    fn example(trunk: bool) -> Self {
        let counts: [(&str, u32); 4] = if trunk {
            [("tee_branch", 10), ("tee_run", 5), ("gate_valve", 7), ("bend_90_long", 6)]
        } else {
            [("tee_branch", 3), ("gate_valve", 1), ("bend_90_long", 1), ("elbow_90", 1)]
        };
        let mut d = CalcDialog {
            base: if trunk { "300" } else { "30" }.into(),
            expansion: "60".into(),
            length: if trunk { "300" } else { "11" }.into(),
            pressure: "9".into(),
            drop: "0,3".into(),
            connection: Connection::Threaded,
            counts: Default::default(),
            mixed: Default::default(),
            target: None,
            target_fp: None,
            done: None,
            output: String::new(),
        };
        for (i, id) in CALC_FITTINGS.iter().enumerate() {
            d.counts[i] = counts.iter().find(|(k, _)| k == id).map_or(0, |c| c.1).to_string();
        }
        d
    }

    fn set_counts(&mut self, fittings: &serde_json::Map<String, serde_json::Value>) {
        let mut mixed = std::collections::BTreeMap::new();
        let mut suffixes = std::collections::HashSet::new();
        for (k, v) in fittings {
            let n = v.as_u64().unwrap_or(0) as u32;
            if n > 0 {
                mixed.insert(k.clone(), n);
                if let Some((_, suffix)) = k.rsplit_once('_') {
                    suffixes.insert(suffix.to_string());
                }
            }
        }
        self.connection = if suffixes.len() > 1 {
            Connection::Mixed
        } else if suffixes.contains("flanged") {
            Connection::Flanged
        } else {
            Connection::Threaded
        };
        for (i, id) in CALC_FITTINGS.iter().enumerate() {
            let n: u32 = ["threaded", "flanged"].iter().map(|s| mixed.get(&format!("{id}_{s}")).copied().unwrap_or(0)).sum();
            self.counts[i] = n.to_string();
        }
        self.mixed = mixed;
    }
}

fn parse_number(text: &str, name: &str) -> Result<f64, String> {
    text.trim().replace(',', ".").parse::<f64>().ok().filter(|v| v.is_finite()).ok_or(format!("{name}: informe um número (ponto ou vírgula decimal)."))
}

/// Janela de exportação das folhas em PDF: dados do carimbo e opções, como na versão em Python.
struct PdfDialog {
    info: sheet::Info,
    include_iso: bool,
    error: Option<String>,
}

/// Janela de importação de DXF: o desenho já lido e as escolhas de unidade e posição.
pub struct DxfDialog {
    path: PathBuf,
    drawing: dxf::Drawing,
    unit: &'static str,
    to_origin: bool,
    into_current: bool,
}

/// Documento aberto: projeto, arquivo, histórico, vista e estado da ferramenta.
pub struct Doc {
    project: Project,
    path: Option<PathBuf>,
    dirty: bool,
    history: History,
    view: View,
    fit_pending: bool,
    visible: HashSet<String>,
    selected: HashSet<String>,
    hover: Option<String>,
    net: NetCache,
    rev: u64,
    net_rev: u64,
    start: Option<Point>,
    shape: Vec<Point>,
    base: Option<Point>,
    cursor: Point,
    pointer: Option<Pos2>,
    snap_hit: Option<(SnapMode, Point)>,
    drag: Option<Drag>,
    insert_rotation: HashMap<&'static str, i64>,
    canvas: Rect,
    /// Objeto já apontado (deslocar paralelo, concordar), com o ponto do clique.
    pick: Option<(String, Point)>,
}

impl Doc {
    fn new(project: Project, path: Option<PathBuf>) -> Doc {
        Doc {
            project,
            path,
            dirty: false,
            history: History::default(),
            view: View::default(),
            fit_pending: true,
            visible: model::LAYERS.iter().map(|(k, _)| k.to_string()).collect(),
            selected: HashSet::new(),
            hover: None,
            net: NetCache::default(),
            rev: 1,
            net_rev: 0,
            start: None,
            shape: vec![],
            base: None,
            cursor: [0.0, 0.0],
            pointer: None,
            snap_hit: None,
            drag: None,
            insert_rotation: HashMap::new(),
            canvas: Rect::NOTHING,
            pick: None,
        }
    }

    fn title(&self) -> String {
        match &self.path {
            Some(p) => p.file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_default(),
            None => "Sem título".into(),
        }
    }

    fn locked(&self) -> Vec<String> {
        self.project.locked_layers()
    }

    fn selectable(&self, e: &Element, locked: &[String]) -> bool {
        self.visible.contains(&e.layer) && !locked.contains(&e.layer)
    }

    /// Guarda o estado anterior a uma mudança já aplicada.
    fn commit(&mut self, label: &str, before: Project) {
        self.history.record(label, before);
        self.dirty = true;
        self.rev += 1;
        log::debug!(target: "pneumacad::desenho", "{label}");
    }

    fn touched(&mut self) {
        self.rev += 1;
    }

    fn reset_tool_state(&mut self) {
        self.start = None;
        self.shape.clear();
        self.base = None;
        self.drag = None;
        self.pick = None;
    }
}

#[derive(Clone)]
enum Pending {
    New,
    Open,
    Example,
    OpenPath(PathBuf),
    /// Abrir como projeto novo o DXF da janela de importação.
    Dxf,
    /// Executar o instalador baixado e fechar o app.
    Update(PathBuf),
    Quit,
}

#[derive(Clone)]
struct DrawStyle {
    color: String,
    linetype: String,
    weight: f64,
}

pub struct PneumaApp {
    page: Page,
    doc: Option<Doc>,
    tool: Tool,
    command: String,
    cmd_history: Vec<String>,
    cmd_pos: Option<usize>,
    last_command: String,
    focus_command: bool,
    /// Vista isométrica da rede no lugar da planta (só leitura).
    iso: bool,
    iso_view: IsoView,
    iso_cache: Option<((u64, usize), isometric::Scene)>,
    message: String,
    grid_visible: bool,
    ortho: bool,
    snap: bool,
    /// Prende os cliques aos pontos da grade. Desligado: o ponto fica onde o mouse está.
    grid_snap: bool,
    props_open: bool,
    recents: Vec<PathBuf>,
    recent_filter: String,
    /// Miniaturas da tela de início, por arquivo (refeitas quando o arquivo muda).
    thumbs: HashMap<PathBuf, Thumb>,
    /// Miniaturas sendo lidas em segundo plano, para a tela não travar com arquivos grandes.
    thumbs_loading: HashSet<PathBuf>,
    thumbs_tx: std::sync::mpsc::Sender<(PathBuf, Thumb)>,
    thumbs_rx: std::sync::mpsc::Receiver<(PathBuf, Thumb)>,
    start_logo: Option<egui::TextureHandle>,
    top_logo: Option<egui::TextureHandle>,
    log_open: bool,
    log_level: log::Level,
    log_search: String,
    log_entries: Vec<logs::Entry>,
    log_seen: u64,
    toasts: Vec<(logs::Entry, Instant)>,
    confirm: Option<Pending>,
    allow_close: bool,
    help_open: bool,
    style: DrawStyle,
    wall_thickness: f64,
    modify: ModifyParams,
    dxf_dialog: Option<DxfDialog>,
    pdf_dialog: Option<PdfDialog>,
    calc: Option<CalcDialog>,
    checks_open: bool,
    crash_notice: Option<PathBuf>,
    updater: update::Updater,
    auto_update: bool,
    last_update_check: i64,
    edit_before: Option<Project>,
    startup_file: Option<PathBuf>,
    /// Tela de carregamento enquanto aparece (some e a janela abre maximizada).
    splash: Option<SplashState>,
}

/// Miniatura de um projeto recente e a data do arquivo quando ela foi feita.
struct Thumb {
    modified: Option<std::time::SystemTime>,
    mini: Option<render::Mini>,
}

/// Lê o arquivo (.pnm, .pneuma ou .dxf) só para a miniatura.
fn thumb_of(path: &Path) -> Option<render::Mini> {
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf")) {
        let d = dxf::read(path).ok()?;
        let imported = dxf::convert(&d, d.guess_units(), [0.0, 0.0], "", 0).ok()?;
        render::mini(&imported.elements)
    } else {
        render::mini(&model::load_project(path).ok()?.elements)
    }
}

/// "hoje, 14:20", "ontem", "12 dez" ou "12 dez 2025", como nos cards do EletroSim.
fn when_text(t: std::time::SystemTime) -> String {
    let t: chrono::DateTime<chrono::Local> = t.into();
    let today = chrono::Local::now().date_naive();
    let day = t.date_naive();
    const MONTHS: [&str; 12] = ["jan", "fev", "mar", "abr", "mai", "jun", "jul", "ago", "set", "out", "nov", "dez"];
    use chrono::Datelike;
    if day == today {
        format!("hoje, {}", t.format("%H:%M"))
    } else if today.pred_opt() == Some(day) {
        "ontem".into()
    } else if day.year() == today.year() {
        format!("{} {}", day.day(), MONTHS[day.month0() as usize])
    } else {
        format!("{} {} {}", day.day(), MONTHS[day.month0() as usize], day.year())
    }
}

/// Últimas duas pastas do caminho, como "Documentos\\Fábrica".
fn short_folder(path: &Path) -> String {
    let parts: Vec<String> = path.parent().map(|f| f.components().map(|c| c.as_os_str().to_string_lossy().to_string()).collect()).unwrap_or_default();
    let parts: Vec<&String> = parts.iter().filter(|p| !p.is_empty() && p.as_str() != "/" && p.as_str() != "\\").collect();
    let n = parts.len();
    let sep = if cfg!(windows) { "\\" } else { "/" };
    parts[n.saturating_sub(2)..].iter().map(|s| s.as_str()).collect::<Vec<_>>().join(sep)
}

/// Aproximação e deslocamento da vista isométrica, por cima do enquadramento automático.
#[derive(Clone, Copy)]
struct IsoView {
    zoom: f32,
    pan: Vec2,
}

impl Default for IsoView {
    fn default() -> Self {
        IsoView { zoom: 1.0, pan: Vec2::ZERO }
    }
}

struct SplashState {
    /// Começa a contar no primeiro quadro pintado, não na criação do app: no Windows a janela
    /// só aparece depois desse quadro, e uma partida lenta (driver de vídeo, antivírus) comia
    /// o tempo todo da abertura, que então pulava direto para a janela grande.
    start: Option<std::time::Instant>,
    logo: egui::TextureHandle,
}

impl PneumaApp {
    pub fn new(cc: &eframe::CreationContext<'_>, args: Vec<PathBuf>) -> Self {
        theme::apply(&cc.egui_ctx);
        let mut style = (*cc.egui_ctx.global_style()).clone();
        style.spacing.item_spacing = vec2(6.0, 5.0);
        style.spacing.button_padding = vec2(8.0, 4.0);
        cc.egui_ctx.set_global_style(style);
        let recents: Vec<PathBuf> = cc
            .storage
            .and_then(|s| s.get_string(RECENTS_KEY))
            .and_then(|t| serde_json::from_str::<Vec<String>>(&t).ok())
            .unwrap_or_default()
            .into_iter()
            .map(PathBuf::from)
            .collect();
        let last_exit: i64 = cc.storage.and_then(|s| s.get_string(LAST_EXIT_KEY)).and_then(|t| t.parse().ok()).unwrap_or(0);
        let crash_notice = newest_crash_after(last_exit);
        let auto_update = cc.storage.and_then(|s| s.get_string(AUTO_UPDATE_KEY)).is_none_or(|t| t != "0");
        let mut last_update_check: i64 = cc.storage.and_then(|s| s.get_string(LAST_CHECK_KEY)).and_then(|t| t.parse().ok()).unwrap_or(0);
        let mut updater = update::Updater::default();
        let update_result = update::after_start();
        if let Some(Err(e)) = &update_result {
            updater.show_failure(e.clone());
        }
        let now = chrono::Local::now().timestamp();
        // Só a cópia instalada no Windows procura sozinha (a portátil fica como está).
        if cfg!(windows) && auto_update && update::is_installed() && now - last_update_check > update::CHECK_INTERVAL_S {
            let ctx = cc.egui_ctx.clone();
            updater.check(false, move || ctx.request_repaint());
            last_update_check = now;
        }
        let (thumbs_tx, thumbs_rx) = std::sync::mpsc::channel();
        let mut app = PneumaApp {
            page: Page::Start,
            doc: None,
            tool: Tool::Select,
            command: String::new(),
            cmd_history: vec![],
            cmd_pos: None,
            last_command: String::new(),
            focus_command: false,
            iso: false,
            iso_view: IsoView::default(),
            iso_cache: None,
            message: "Pronto.".into(),
            grid_visible: true,
            ortho: true,
            snap: true,
            grid_snap: false,
            props_open: true,
            recents,
            recent_filter: String::new(),
            thumbs: HashMap::new(),
            thumbs_loading: HashSet::new(),
            thumbs_tx,
            thumbs_rx,
            start_logo: None,
            top_logo: None,
            log_open: false,
            log_level: log::Level::Info,
            log_search: String::new(),
            log_entries: vec![],
            log_seen: 0,
            toasts: vec![],
            confirm: None,
            allow_close: false,
            help_open: false,
            style: DrawStyle { color: String::new(), linetype: "continuous".into(), weight: 0.0 },
            wall_thickness: model::WALL_THICKNESS,
            modify: ModifyParams::default(),
            dxf_dialog: None,
            pdf_dialog: None,
            calc: None,
            checks_open: false,
            crash_notice,
            updater,
            auto_update,
            last_update_check,
            edit_before: None,
            startup_file: args.into_iter().find(|p| p.is_file()),
            splash: Some(SplashState { start: None, logo: splash::logo_texture(&cc.egui_ctx) }),
        };
        if let Some(Ok(m)) = update_result {
            app.set_message(m);
        }
        app
    }

    /// Mostra a tela de carregamento; no fim abre o arquivo pedido e passa a janela para o modo normal.
    fn splash_screen(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(state) = &mut self.splash else { return };
        let start = *state.start.get_or_insert_with(|| {
            if let Some(ms) = splash::since_launch_ms() {
                log::info!(target: "pneumacad", "Tela de carregamento à vista {ms} ms depois de abrir o programa");
            }
            std::time::Instant::now()
        });
        let state = &*state;
        let elapsed = start.elapsed().as_secs_f32();
        let progress = elapsed / splash::MIN_SECONDS;
        let step = match (&self.startup_file, splash::step_name(progress.min(1.0))) {
            (Some(p), last) if last == splash::STEPS[splash::STEPS.len() - 1] => {
                format!("Abrindo {}", p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default())
            }
            (None, last) if last == splash::STEPS[splash::STEPS.len() - 1] => "Pronto".to_owned(),
            (_, name) => name.to_owned(),
        };
        // Um clique ou Esc pula, mas só depois de a janela ter aparecido de fato.
        let skip = elapsed > 0.3 && ctx.input(|i| i.pointer.any_click() || i.key_pressed(egui::Key::Escape));
        egui::CentralPanel::default().frame(egui::Frame::new()).show(ui, |ui| {
            let rect = ui.max_rect();
            splash::paint(ui.painter(), rect, progress, &step, &state.logo);
        });
        // Segura o desenho pronto um instante, como o EletroSim (barra cheia em MIN_SECONDS).
        if progress < 1.1 && !skip {
            ctx.request_repaint();
            return;
        }
        self.splash = None;
        // A barra do app faz o papel da barra de título do Windows (sem decorações nativas).
        ctx.send_viewport_cmd(egui::ViewportCommand::Resizable(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(vec2(800.0, 500.0)));
        // No Linux (X11) o limite máximo da janelinha fica preso depois de liberar o redimensionamento,
        // o que impede maximizar e puxar as bordas; um teto bem alto desfaz isso.
        ctx.send_viewport_cmd(egui::ViewportCommand::MaxInnerSize(vec2(16384.0, 16384.0)));
        // Tamanho e posição de reserva, centralizados, para quando a janela sair do modo maximizado.
        let monitor = ctx.input(|i| i.viewport().monitor_size).filter(|m| m.x > 0.0 && m.y > 0.0);
        let size = monitor.map_or(vec2(1280.0, 800.0), |m| vec2(1280.0f32.min(m.x * 0.9), 800.0f32.min(m.y * 0.85)).max(vec2(800.0, 500.0)));
        if let Some(m) = monitor {
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition((((m - size) / 2.0).max(vec2(0.0, 0.0))).to_pos2()));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
        ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
        if let Some(p) = self.startup_file.take() {
            self.open_path(&p);
        }
        ctx.request_repaint();
    }

    // ------------------------------------------------------------------ arquivos

    fn set_message(&mut self, text: impl Into<String>) {
        self.message = text.into();
    }

    fn remember(&mut self, path: &Path) {
        self.recents.retain(|p| p != path);
        self.recents.insert(0, path.to_path_buf());
        self.recents.truncate(MAX_RECENTS);
    }

    fn is_dirty(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.dirty)
    }

    /// Pede confirmação se houver alterações não salvas; senão executa já.
    fn request(&mut self, ctx: &egui::Context, action: Pending) {
        if self.is_dirty() {
            self.confirm = Some(action);
        } else {
            self.run_pending(ctx, action);
        }
    }

    fn run_pending(&mut self, ctx: &egui::Context, action: Pending) {
        match action {
            Pending::New => {
                self.doc = Some(Doc::new(Project::default(), None));
                self.page = Page::Drawing;
                self.tool = Tool::Select;
                log::info!(target: "pneumacad::arquivo", "Novo projeto");
                self.set_message("Projeto novo. Escolha uma ferramenta no trilho à esquerda ou digite um comando (Ctrl+L).");
            }
            Pending::Example => {
                self.doc = Some(Doc::new(model::example_project(), None));
                self.page = Page::Drawing;
                log::info!(target: "pneumacad::arquivo", "Planta de exemplo aberta");
                self.set_message("Planta de exemplo: fábrica com rede em anel, 5 pontos de consumo e central de ar.");
            }
            Pending::Open => {
                let picked = rfd::FileDialog::new()
                    .set_title("Abrir projeto")
                    .add_filter("Projetos e desenhos", &["pnm", "pneuma", "dxf"])
                    .add_filter("Projeto PneumaCAD", &["pnm", "pneuma"])
                    .add_filter("Desenho DXF", &["dxf"])
                    .add_filter("Todos os arquivos", &["*"])
                    .pick_file();
                if let Some(p) = picked {
                    self.open_path(&p);
                }
            }
            Pending::OpenPath(p) => self.open_path(&p),
            Pending::Dxf => {
                if let Some(dlg) = self.dxf_dialog.take() {
                    self.finish_dxf(dlg);
                }
            }
            Pending::Update(path) => match update::run_installer(&path) {
                Ok(()) => {
                    log::info!(target: "pneumacad::atualizacao", "Fechando para o instalador atualizar");
                    self.allow_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
                Err(e) => {
                    log::error!(target: "pneumacad::atualizacao", "{e}");
                    self.updater.reset();
                    self.set_message(e);
                }
            },
            Pending::Quit => {
                self.allow_close = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    fn open_path(&mut self, path: &Path) {
        if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("dxf")) {
            self.start_dxf(path, false);
            return;
        }
        match model::load_project(path) {
            Ok(project) => {
                let n = project.elements.len();
                // .pneuma (formato antigo) é salvo como .pnm, como na versão em Python.
                let keep = path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pnm"));
                let mut doc = Doc::new(project, keep.then(|| path.to_path_buf()));
                if !keep {
                    doc.path = None;
                    doc.dirty = true;
                }
                self.doc = Some(doc);
                self.page = Page::Drawing;
                self.tool = Tool::Select;
                self.remember(path);
                log::info!(target: "pneumacad::arquivo", "Aberto {} ({n} elementos)", path.display());
                self.set_message(format!(
                    "Aberto {} · {n} elementos{}",
                    path.file_name().unwrap_or_default().to_string_lossy(),
                    if keep { "" } else { " (formato antigo: salve como .pnm)" }
                ));
            }
            Err(e) => {
                log::error!(target: "pneumacad::arquivo", "Não foi possível abrir {}: {e}", path.display());
                self.set_message(format!("Não foi possível abrir o arquivo: {e}"));
            }
        }
    }

    // ------------------------------------------------------------------ DXF

    fn start_dxf(&mut self, path: &Path, into_current: bool) {
        let started = Instant::now();
        match dxf::read(path) {
            Ok(drawing) => {
                log::info!(
                    target: "pneumacad::dxf",
                    "Lido {} ({} objetos, unidade {:?}) em {} ms",
                    path.display(),
                    drawing.shapes.len(),
                    drawing.units,
                    started.elapsed().as_millis()
                );
                if drawing.shapes.is_empty() {
                    self.set_message("O DXF não contém geometria visível suportada no espaço Modelo.");
                    return;
                }
                let unit = drawing.guess_units();
                let to_origin = dxf::far_from_origin(&drawing, unit);
                self.dxf_dialog = Some(DxfDialog { path: path.to_path_buf(), drawing, unit, to_origin, into_current: into_current && self.doc.is_some() });
            }
            Err(e) => {
                log::error!(target: "pneumacad::dxf", "Não foi possível ler {}: {e}", path.display());
                self.set_message(format!("Não foi possível abrir o DXF: {e}"));
            }
        }
    }

    fn open_calc(&mut self) {
        if self.doc.is_none() {
            self.set_message("Abra um projeto para dimensionar.");
            return;
        }
        if self.calc.is_none() {
            let mut d = CalcDialog::example(true);
            d.output = self.run_calc(&mut d);
            self.calc = Some(d);
        }
    }

    /// Calcula com as entradas da janela; devolve o texto do resultado.
    fn run_calc(&self, d: &mut CalcDialog) -> String {
        d.done = None;
        let Some(doc) = self.doc.as_ref() else { return String::new() };
        let r: Result<CalcDone, String> = (|| {
            if let Some(t) = &d.target
                && records::fingerprint(&doc.project, t).ok() != d.target_fp
            {
                return Err("O trecho ou os parâmetros do projeto mudaram. Use \"Usar trecho selecionado\" para atualizar as entradas.".into());
            }
            let inputs = engineering::RunInputs {
                base: parse_number(&d.base, "Vazão base")?,
                expansion: parse_number(&d.expansion, "Expansão")?,
                length: parse_number(&d.length, "Comprimento real")?,
                pressure: parse_number(&d.pressure, "Pressão")?,
                drop: parse_number(&d.drop, "Perda admissível")?,
            };
            let mut counts = std::collections::BTreeMap::new();
            for (i, id) in CALC_FITTINGS.iter().enumerate() {
                let n = parse_number(&d.counts[i], "Quantidade de singularidades")?;
                if n < 0.0 || n.fract() != 0.0 || n > 1_000_000.0 {
                    return Err("Quantidades de singularidades devem ser inteiros não negativos.".into());
                }
                let n = n as u32;
                match d.connection {
                    Connection::Threaded => {
                        counts.insert(format!("{id}_threaded"), n);
                    }
                    Connection::Flanged => {
                        counts.insert(format!("{id}_flanged"), n);
                    }
                    Connection::Mixed => {
                        let total: u32 = ["threaded", "flanged"].iter().map(|s| d.mixed.get(&format!("{id}_{s}")).copied().unwrap_or(0)).sum();
                        if n != total {
                            return Err("Para alterar contagens mistas, edite as conexões no trecho ou escolha Roscada ou Flangeada.".into());
                        }
                    }
                }
            }
            if d.connection == Connection::Mixed {
                counts = d.mixed.clone();
            }
            let result = engineering::calculate_run(&inputs, &counts)?;
            Ok(CalcDone { inputs, counts, result, target: d.target.clone(), fingerprint: d.target_fp.clone() })
        })();
        match r {
            Ok(done) => {
                let (r, i) = (&done.result, &done.inputs);
                let text = format!(
                    "DN recomendado: {} pol  ·  interno {} mm\nDiâmetro calculado: {} mm\nQ de projeto: {} m³/h\nL real {} m + L equivalente {} m = {} m\nPerda estimada no DN: {} kgf/cm² (limite {})",
                    r.nominal,
                    fmt::num(r.internal_mm, 2),
                    fmt::num(r.diameter_mm, 4),
                    fmt::num(r.flow_m3h, 2),
                    fmt::num(r.length_m, 2),
                    fmt::num(r.equivalent_m, 2),
                    fmt::num(r.total_m, 2),
                    fmt::num(r.actual_drop, 4),
                    fmt::num(i.drop, 3)
                );
                d.done = Some(done);
                text
            }
            Err(e) => e,
        }
    }

    fn selected_pipe(&self) -> Option<&Element> {
        let d = self.doc.as_ref()?;
        if d.selected.len() != 1 {
            return None;
        }
        d.project.find(d.selected.iter().next()?).filter(|e| matches!(e.kind.as_str(), "pipe" | "branch"))
    }

    fn calc_window(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            return;
        }
        let Some(mut dlg) = self.calc.take() else { return };
        let mut open = true;
        #[derive(PartialEq)]
        enum Act {
            None,
            Example(bool),
            UseSelection,
            Calculate,
            Record,
            Apply,
        }
        let mut act = Act::None;
        let mut changed = false;
        egui::Window::new("Dimensionamento").open(&mut open).collapsible(false).resizable(false).default_width(560.0).show(ctx, |ui| {
            ui.label(
                RichText::new("Equação de dimensionamento, diâmetro interno dos tubos e comprimentos equivalentes (material didático da aula 03/04).")
                    .color(theme::TEXT_MUTED)
                    .size(11.5),
            );
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                if ui.button("Exemplo: tronco").clicked() {
                    act = Act::Example(true);
                }
                if ui.button("Exemplo: secundária").clicked() {
                    act = Act::Example(false);
                }
                if ui.button("Usar trecho selecionado").on_hover_text("Copia comprimento, vazão e conexões do trecho e liga o memorial a ele").clicked() {
                    act = Act::UseSelection;
                }
            });
            ui.add_space(4.0);
            egui::Grid::new("calc_entradas").num_columns(4).spacing([10.0, 6.0]).show(ui, |ui| {
                let mut field = |ui: &mut egui::Ui, label: &str, v: &mut String| {
                    ui.label(label);
                    if ui.add(TextEdit::singleline(v).desired_width(90.0)).changed() {
                        changed = true;
                    }
                };
                field(ui, "Vazão base (m³/h)", &mut dlg.base);
                field(ui, "Expansão (%)", &mut dlg.expansion);
                ui.end_row();
                field(ui, "Comprimento real (m)", &mut dlg.length);
                field(ui, "Pressão P (kgf/cm²)", &mut dlg.pressure);
                ui.end_row();
                field(ui, "Perda ΔP (kgf/cm²)", &mut dlg.drop);
                ui.label("Tipo de conexão");
                let names = [(Connection::Threaded, "Roscada"), (Connection::Flanged, "Flangeada"), (Connection::Mixed, "Mista (do trecho)")];
                egui::ComboBox::from_id_salt("calc_conexao")
                    .selected_text(names.iter().find(|n| n.0 == dlg.connection).map_or("", |n| n.1))
                    .show_ui(ui, |ui| {
                        for (c, name) in names {
                            if c == Connection::Mixed && dlg.mixed.is_empty() {
                                continue;
                            }
                            if ui.selectable_value(&mut dlg.connection, c, name).changed() {
                                changed = true;
                            }
                        }
                    });
                ui.end_row();
            });
            ui.separator();
            ui.label(RichText::new("Singularidades no percurso").strong());
            egui::Grid::new("calc_singularidades").num_columns(4).spacing([10.0, 4.0]).show(ui, |ui| {
                for (i, id) in CALC_FITTINGS.iter().enumerate() {
                    let label = engineering::fitting(&format!("{id}_threaded")).map_or(*id, |f| f.label);
                    ui.label(label);
                    if ui.add(TextEdit::singleline(&mut dlg.counts[i]).desired_width(44.0)).changed() {
                        changed = true;
                    }
                    if i % 2 == 1 {
                        ui.end_row();
                    }
                }
            });
            ui.label(RichText::new("O comprimento equivalente é refeito para cada diâmetro candidato.").color(theme::TEXT_MUTED).size(11.0));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Calcular diâmetro").color(theme::ACCENT_INK)).fill(theme::ACCENT)).clicked() {
                    act = Act::Calculate;
                }
                if ui.add_enabled(dlg.done.is_some(), egui::Button::new("Registrar no projeto")).clicked() {
                    act = Act::Record;
                }
                if ui.add_enabled(dlg.done.is_some(), egui::Button::new("Aplicar DN ao trecho")).on_hover_text("Grava o DN no trecho selecionado e registra o memorial").clicked() {
                    act = Act::Apply;
                }
            });
            ui.add_space(6.0);
            egui::Frame::new().fill(theme::FIELD).corner_radius(CornerRadius::same(6)).inner_margin(Margin::same(10)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(&dlg.output).monospace().size(12.0));
            });
            if let Some(t) = dlg.target.as_ref().and_then(|t| self.doc.as_ref()?.project.find(t)) {
                ui.label(RichText::new(format!("Vinculado ao trecho {}.", if t.label().is_empty() { "sem nome" } else { t.label() })).color(theme::TEXT_MUTED).size(11.0));
            }
            let rows = self.doc.as_ref().map(|d| records::list(&d.project)).unwrap_or_default();
            if !rows.is_empty() {
                ui.add_space(4.0);
                egui::CollapsingHeader::new(format!("Memoriais do projeto ({})", rows.len())).show(ui, |ui| {
                    for r in rows {
                        let color = if r.stale { theme::ERROR } else { theme::TEXT_MUTED };
                        ui.label(RichText::new(format!("{} · DN {} · {}", r.label, r.nominal, r.reason)).color(color).size(11.5));
                    }
                });
            }
            ui.label(
                RichText::new("Cálculo de um percurso: não distribui vazões em anéis. P e Q seguem as convenções do material.")
                    .color(theme::TEXT_MUTED)
                    .size(11.0),
            );
        });
        if changed && act == Act::None {
            dlg.done = None;
            dlg.output = "Dados alterados. Clique em Calcular diâmetro para atualizar o resultado.".into();
        }
        match act {
            Act::None => {}
            Act::Example(trunk) => {
                dlg = CalcDialog::example(trunk);
                dlg.output = self.run_calc(&mut dlg);
            }
            Act::UseSelection => match self.selected_pipe().cloned() {
                None => dlg.output = "Selecione uma linha principal ou secundária no desenho.".into(),
                Some(e) => {
                    let project = &self.doc.as_ref().unwrap().project;
                    let setting = |k: &str| project.settings.get(k).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                    dlg.target = Some(e.id.clone());
                    dlg.target_fp = records::fingerprint(project, &e.id).ok();
                    dlg.length = fmt::short(e.length_3d_m());
                    dlg.base = fmt::short(e.num("flow_m3h").unwrap_or(0.0));
                    dlg.expansion = fmt::short(setting("expansion_percent"));
                    dlg.pressure = fmt::short(setting("pressure_kgf_cm2"));
                    dlg.drop = fmt::short(setting("drop_kgf_cm2"));
                    match e.props.get("fittings") {
                        Some(serde_json::Value::Object(f)) => dlg.set_counts(f),
                        _ => dlg.set_counts(&serde_json::Map::new()),
                    }
                    dlg.done = None;
                    dlg.output = "Comprimento real, vazão e conexões copiados do trecho. Confira as singularidades do percurso inteiro \
                                  (os equipamentos desenhados não entram sozinhos) e clique em Calcular diâmetro."
                        .into();
                }
            },
            Act::Calculate => dlg.output = self.run_calc(&mut dlg),
            Act::Record | Act::Apply => {
                let apply = act == Act::Apply;
                let msg = self.store_calc(&mut dlg, apply);
                dlg.output = format!("{}\n\n{msg}", dlg.output.split("\n\n").next().unwrap_or(""));
            }
        }
        if open {
            self.calc = Some(dlg);
        }
    }

    /// Registra o memorial (e, se pedido, aplica o DN ao trecho selecionado), como uma edição desfazível.
    fn store_calc(&mut self, dlg: &mut CalcDialog, apply: bool) -> String {
        let Some(done) = dlg.done.as_ref() else { return "Calcule com os dados atuais antes de registrar.".into() };
        let target = if apply {
            let Some(e) = self.selected_pipe() else { return "Selecione no desenho o trecho que recebe o diâmetro.".into() };
            if self.doc.as_ref().is_some_and(|d| d.locked().contains(&e.layer)) {
                return "Desbloqueie a camada antes de alterar o diâmetro.".into();
            }
            if done.target.as_ref().is_some_and(|t| *t != e.id) {
                return "Este cálculo pertence a outro trecho. Use \"Usar trecho selecionado\" e recalcule.".into();
            }
            Some(e.id.clone())
        } else {
            done.target.clone()
        };
        let Some(d) = self.doc.as_mut() else { return String::new() };
        if let Some(t) = &done.target
            && records::fingerprint(&d.project, t).ok() != done.fingerprint
        {
            dlg.done = None;
            return "O trecho mudou depois do cálculo. Atualize os dados e recalcule antes de registrar ou aplicar.".into();
        }
        let before = d.project.clone();
        let mut candidate = d.project.clone();
        if apply
            && let Some(id) = &target
            && let Some(e) = candidate.find_mut(id)
        {
            e.props.insert("nominal".into(), serde_json::Value::String(done.result.nominal.into()));
        }
        if let Err(e) = records::record(&mut candidate, target.as_deref(), &done.inputs, &done.counts, &done.result) {
            return e;
        }
        d.project = candidate;
        d.commit(if apply { "Aplicar diâmetro calculado" } else { "Registrar dimensionamento" }, before);
        let nominal = done.result.nominal;
        if apply {
            dlg.target = target.clone();
            dlg.target_fp = target.as_deref().and_then(|t| records::fingerprint(&d.project, t).ok());
            if let Some(done) = dlg.done.as_mut() {
                done.target = dlg.target.clone();
                done.fingerprint = dlg.target_fp.clone();
            }
            format!("DN {nominal} pol aplicado ao trecho e memorial registrado.")
        } else {
            "Memorial registrado no projeto.".into()
        }
    }

    fn checks_window(&mut self, ctx: &egui::Context) {
        if !self.checks_open {
            return;
        }
        let Some(d) = self.doc.as_ref() else {
            self.checks_open = false;
            return;
        };
        let issues = checks::check(&d.project);
        let mut open = true;
        let mut pick: Option<(Option<String>, Option<Point>)> = None;
        egui::Window::new("Verificar a rede").open(&mut open).default_size([560.0, 420.0]).show(ctx, |ui| {
            let count = |s: checks::Severity| issues.iter().filter(|i| i.severity == s).count();
            ui.label(format!(
                "{} erro(s) · {} aviso(s) · {} sugestão(ões)",
                count(checks::Severity::Error),
                count(checks::Severity::Warning),
                count(checks::Severity::Info)
            ));
            ui.label(
                RichText::new("Leitura geométrica e recomendações do material, não um cálculo hidráulico. Clique num item para ir até ele.")
                    .color(theme::TEXT_MUTED)
                    .size(11.0),
            );
            ui.separator();
            if issues.is_empty() {
                ui.label("Nada a apontar na rede desenhada.");
            }
            egui::ScrollArea::vertical().show(ui, |ui| {
                for i in &issues {
                    let color = match i.severity {
                        checks::Severity::Error => theme::ERROR,
                        checks::Severity::Warning => theme::hex(0xf0c060),
                        checks::Severity::Info => theme::TEXT_MUTED,
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(i.severity.name()).color(color).strong());
                        let clickable = i.element_id.is_some() || i.point.is_some();
                        let r = ui.add(egui::Label::new(&i.message).sense(if clickable { Sense::click() } else { Sense::hover() }));
                        if clickable && r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                            pick = Some((i.element_id.clone(), i.point));
                        }
                    });
                    ui.add_space(2.0);
                }
            });
        });
        if !open {
            self.checks_open = false;
        }
        if let Some((id, point)) = pick
            && let Some(d) = self.doc.as_mut()
        {
            d.selected.clear();
            let mut pts: Vec<Point> = vec![];
            if let Some(id) = id
                && let Some(e) = d.project.find(&id)
            {
                d.selected.insert(id.clone());
                pts.extend(e.points.iter().copied());
            }
            if let Some(p) = point {
                pts.push(p);
            }
            if let (Some(min_x), Some(min_y)) = (pts.iter().map(|p| p[0]).reduce(f64::min), pts.iter().map(|p| p[1]).reduce(f64::min)) {
                let max_x = pts.iter().map(|p| p[0]).fold(min_x, f64::max);
                let max_y = pts.iter().map(|p| p[1]).fold(min_y, f64::max);
                let frame = [[min_x - 4.0, min_y - 4.0], [max_x + 4.0, max_y + 4.0]];
                d.view.fit(d.canvas.size(), frame.iter());
            }
            self.page = Page::Drawing;
            self.iso = false;
        }
    }

    fn open_pdf_dialog(&mut self) {
        match &self.doc {
            Some(d) => {
                let info = sheet::sheet_info(&d.project);
                let include_iso = !info.get("include_isometric").is_some_and(|v| v.eq_ignore_ascii_case("false"));
                self.pdf_dialog = Some(PdfDialog { info, include_iso, error: None });
            }
            None => self.set_message("Abra um projeto para exportar as folhas em PDF."),
        }
    }

    fn pdf_window(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            return;
        }
        let Some(dlg) = self.pdf_dialog.as_mut() else { return };
        let mut choice = None;
        egui::Window::new("Exportar PDF")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.set_width(520.0);
                ui.label(
                    RichText::new("Folhas com moldura e carimbo (base ABNT NBR 16752): planta em escala, vista isométrica e lista de materiais.")
                        .color(theme::TEXT_MUTED)
                        .size(11.5),
                );
                ui.add_space(6.0);
                egui::Grid::new("pdf_opcoes").num_columns(2).spacing([12.0, 6.0]).show(ui, |ui| {
                    ui.label("Formato da folha");
                    let fmt = dlg.info.entry("format".into()).or_insert_with(|| "A3".into());
                    egui::ComboBox::from_id_salt("pdf_formato").selected_text(fmt.clone()).show_ui(ui, |ui| {
                        for (f, w, h) in sheet::FORMATS {
                            ui.selectable_value(fmt, f.to_string(), format!("{f} ({w:.0} × {h:.0} mm)"));
                        }
                    });
                    ui.end_row();
                    ui.label("Escala da planta");
                    let scale = dlg.info.entry("scale".into()).or_insert_with(|| "auto".into());
                    ui.add(TextEdit::singleline(scale).hint_text("auto ou 1:100").desired_width(160.0))
                        .on_hover_text("auto escolhe a maior escala que cabe; ou o denominador, como 100 para 1:100");
                    ui.end_row();
                    ui.label("Norte (graus)");
                    let north = dlg.info.entry("north".into()).or_insert_with(|| "0".into());
                    ui.add(TextEdit::singleline(north).desired_width(160.0)).on_hover_text("Ângulo do norte, no sentido horário a partir do topo da folha");
                    ui.end_row();
                });
                ui.checkbox(&mut dlg.include_iso, "Incluir a vista isométrica");
                let mut materials = !dlg.info.get("include_materials").is_some_and(|v| v.eq_ignore_ascii_case("false"));
                if ui.checkbox(&mut materials, "Incluir a lista de materiais").changed() {
                    dlg.info.insert("include_materials".into(), materials.to_string());
                }
                ui.add_space(6.0);
                ui.label(RichText::new("Carimbo").strong());
                egui::ScrollArea::vertical().max_height(300.0).show(ui, |ui| {
                    egui::Grid::new("pdf_carimbo").num_columns(2).spacing([12.0, 5.0]).show(ui, |ui| {
                        for (key, label) in sheet::FIELDS {
                            ui.label(label);
                            let v = dlg.info.entry(key.into()).or_default();
                            ui.add(TextEdit::singleline(v).desired_width(300.0));
                            ui.end_row();
                        }
                        ui.label("Observações");
                        let v = dlg.info.entry("notes".into()).or_default();
                        ui.add(TextEdit::multiline(v).desired_rows(2).desired_width(300.0));
                        ui.end_row();
                    });
                });
                if let Some(e) = &dlg.error {
                    ui.add_space(4.0);
                    ui.label(RichText::new(e).color(theme::ERROR));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Exportar PDF…").color(theme::ACCENT_INK)).fill(theme::ACCENT)).clicked() {
                        choice = Some(true);
                    }
                    if ui.button("Cancelar").clicked() {
                        choice = Some(false);
                    }
                });
            });
        match choice {
            Some(true) => self.finish_pdf(),
            Some(false) => self.pdf_dialog = None,
            None => {}
        }
    }

    fn finish_pdf(&mut self) {
        let (Some(dlg), Some(doc)) = (self.pdf_dialog.as_mut(), self.doc.as_mut()) else { return };
        let mut info = dlg.info.clone();
        info.insert("include_isometric".into(), dlg.include_iso.to_string());
        // Monta as folhas antes de pedir o arquivo: erro de escala ou de carimbo aparece aqui mesmo.
        let pdf = match sheet::document(&doc.project, &info, dlg.include_iso) {
            Ok(p) => p,
            Err(e) => {
                dlg.error = Some(e);
                return;
            }
        };
        let name = format!("{}.pdf", sanitize_name(&doc.project.title));
        let mut dialog = rfd::FileDialog::new().set_title("Exportar PDF").add_filter("PDF", &["pdf"]).set_file_name(name);
        if let Some(dir) = doc.path.as_ref().and_then(|p| p.parent()) {
            dialog = dialog.set_directory(dir);
        }
        let Some(mut path) = dialog.save_file() else { return };
        if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("pdf")) {
            path.set_extension("pdf");
        }
        match sheet::write_pdf(&pdf, &path) {
            Ok(()) => {
                // Guarda os dados do carimbo no projeto, para a próxima exportação.
                if sheet::sheet_info(&doc.project) != info {
                    sheet::store_info(&mut doc.project, &info);
                    doc.dirty = true;
                }
                let n = pdf.pages.len();
                log::info!(target: "pneumacad::pdf", "PDF com {n} folha(s) em {}", path.display());
                self.pdf_dialog = None;
                self.set_message(format!("PDF exportado: {n} folha{} em {}", if n == 1 { "" } else { "s" }, path.display()));
            }
            Err(e) => {
                log::error!(target: "pneumacad::pdf", "{e}");
                dlg.error = Some(e);
            }
        }
    }

    fn dxf_window(&mut self, ctx: &egui::Context) {
        if self.confirm.is_some() {
            return;
        }
        let Some(dlg) = self.dxf_dialog.as_mut() else { return };
        let has_doc = self.doc.is_some();
        let mut choice = None;
        egui::Window::new("Importar DXF").collapsible(false).resizable(false).anchor(Align2::CENTER_CENTER, [0.0, 0.0]).show(ctx, |ui| {
            ui.set_min_width(380.0);
            let name = dlg.path.file_name().unwrap_or_default().to_string_lossy().to_string();
            ui.label(RichText::new(name).strong());
            ui.label(RichText::new(format!("{} objeto(s) visíveis no espaço Modelo", dlg.drawing.shapes.len())).color(theme::TEXT_MUTED));
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Unidade do desenho");
                egui::ComboBox::from_id_salt("dxf_unit")
                    .selected_text(dxf::UNITS.iter().find(|u| u.0 == dlg.unit).map(|u| u.1).unwrap_or(dlg.unit))
                    .show_ui(ui, |ui| {
                        for (u, name, _) in dxf::UNITS {
                            ui.selectable_value(&mut dlg.unit, u, name);
                        }
                    });
            });
            let source = match dlg.drawing.units {
                Some(u) if u == dlg.unit => "Unidade informada no próprio arquivo.".to_string(),
                Some(u) => format!("O arquivo diz {u}; você escolheu outra."),
                None => "O arquivo não informa a unidade; esta é um palpite pelo tamanho do desenho.".to_string(),
            };
            ui.label(RichText::new(source).color(theme::TEXT_MUTED).size(11.5));
            if let Some([x0, y0, x1, y1]) = dlg.drawing.extents {
                let f = dxf::unit_factor(dlg.unit).unwrap_or(1.0);
                ui.label(format!("Tamanho: {} × {} m", fmt::num((x1 - x0) * f, 2), fmt::num((y1 - y0) * f, 2)));
            }
            ui.checkbox(&mut dlg.to_origin, "Levar o desenho para perto da origem (0; 0)");
            if has_doc {
                ui.add_space(4.0);
                ui.radio_value(&mut dlg.into_current, false, "Abrir como projeto novo");
                ui.radio_value(&mut dlg.into_current, true, "Inserir no projeto aberto");
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new("Importar").color(theme::ACCENT_INK)).fill(theme::ACCENT)).clicked() {
                    choice = Some(true);
                }
                if ui.button("Cancelar").clicked() {
                    choice = Some(false);
                }
            });
        });
        match choice {
            Some(true) => {
                let dlg = self.dxf_dialog.take().unwrap();
                if !dlg.into_current && self.doc.as_ref().is_some_and(|d| d.dirty) {
                    // Abrir como novo troca o projeto aberto: confirma antes, como em Abrir.
                    self.dxf_dialog = Some(dlg);
                    self.confirm = Some(Pending::Dxf);
                    return;
                }
                self.finish_dxf(dlg);
            }
            Some(false) => self.dxf_dialog = None,
            None => {}
        }
    }

    fn finish_dxf(&mut self, dlg: DxfDialog) {
        let origin = if dlg.to_origin { dxf::origin_to_zero(&dlg.drawing, dlg.unit) } else { [0.0, 0.0] };
        let source = dlg.path.file_name().unwrap_or_default().to_string_lossy().to_string();
        let existing = if dlg.into_current { self.doc.as_ref().map_or(0, |d| d.project.elements.len()) } else { 0 };
        let imported = match dxf::convert(&dlg.drawing, dlg.unit, origin, &source, existing) {
            Ok(i) => i,
            Err(e) => {
                log::error!(target: "pneumacad::dxf", "Importação de {source} recusada: {e}");
                self.set_message(format!("Não foi possível importar: {e}"));
                return;
            }
        };
        let n = imported.elements.len();
        for note in &imported.notes {
            log::info!(target: "pneumacad::dxf", "{source}: {note}");
        }
        if dlg.into_current {
            let Some(d) = self.doc.as_mut() else { return };
            let before = d.project.clone();
            d.selected = imported.elements.iter().map(|e| e.id.clone()).collect();
            d.project.elements.extend(imported.elements);
            d.visible.insert("building".into());
            d.commit("Importar DXF", before);
            d.fit_pending = true;
        } else {
            let mut project = Project::default();
            let stem = dlg.path.file_stem().unwrap_or_default().to_string_lossy().trim().chars().take(200).collect::<String>();
            if !stem.is_empty() {
                project.title = stem;
            }
            project.elements = imported.elements;
            let mut doc = Doc::new(project, None);
            doc.dirty = true;
            self.doc = Some(doc);
            self.page = Page::Drawing;
            self.tool = Tool::Select;
            self.remember(&dlg.path);
        }
        let notes = if imported.notes.is_empty() { String::new() } else { format!(" {}", imported.notes.join(" ")) };
        self.set_message(format!("DXF importado: {n} objeto(s) na camada Planta baixa.{notes}"));
    }

    fn save(&mut self, save_as: bool) -> bool {
        let Some(doc) = self.doc.as_mut() else { return false };
        let path = match (&doc.path, save_as) {
            (Some(p), false) => p.clone(),
            _ => {
                let name = format!("{}.pnm", sanitize_name(&doc.project.title));
                let Some(mut p) = rfd::FileDialog::new()
                    .set_title("Salvar projeto")
                    .add_filter("Projeto PneumaCAD", &["pnm"])
                    .set_file_name(name)
                    .save_file()
                else {
                    return false;
                };
                if !p.extension().is_some_and(|e| e.eq_ignore_ascii_case("pnm")) {
                    p.set_extension("pnm");
                }
                p
            }
        };
        // Cópia de segurança do arquivo anterior (nome.pnm.bak).
        if path.exists() {
            let mut bak = path.clone().into_os_string();
            bak.push(".bak");
            let _ = std::fs::copy(&path, PathBuf::from(bak));
        }
        match model::save_project(&doc.project, &path) {
            Ok(()) => {
                doc.path = Some(path.clone());
                doc.dirty = false;
                log::info!(target: "pneumacad::arquivo", "Salvo {}", path.display());
                self.remember(&path);
                self.set_message(format!("Salvo em {}", path.display()));
                true
            }
            Err(e) => {
                log::error!(target: "pneumacad::arquivo", "Falha ao salvar {}: {e}", path.display());
                self.set_message(format!("Não foi possível salvar: {e}"));
                false
            }
        }
    }

    // ------------------------------------------------------------------ ferramentas

    fn set_tool(&mut self, tool: Tool) {
        // Escolher uma ferramenta volta para a planta, onde ela funciona.
        if self.iso && tool != Tool::Select {
            self.set_isometric(false);
        }
        self.tool = tool;
        if let Some(d) = self.doc.as_mut() {
            d.reset_tool_state();
        }
        let hint = match tool {
            Tool::Select => "Selecionar: clique ou arraste uma janela. Shift soma à seleção; arraste para mover; alças editam pontos.",
            Tool::Pan => "Mover vista: arraste. A roda do mouse aproxima e afasta.",
            Tool::Pipe | Tool::Branch | Tool::Wall | Tool::Line => {
                "Clique o ponto inicial e os próximos (desenho contínuo). Digite uma distância para seguir na direção do cursor. Esc encerra."
            }
            Tool::Room | Tool::Rect | Tool::Ellipse => "Clique dois cantos opostos.",
            Tool::Circle => "Clique o centro e depois um ponto do círculo (ou digite o raio).",
            Tool::Arc => "Arco: clique o início, um ponto sobre o arco e o fim.",
            Tool::Polyline => "Polilinha: clique os vértices. Enter, Esc ou botão direito terminam; C fecha.",
            Tool::Dimension => "Cota: clique os dois pontos medidos.",
            Tool::Text => "Texto: clique onde ele fica; o conteúdo se edita nas propriedades.",
            Tool::Move => "Mover: clique o ponto base e o destino (ou digite mover dx dy).",
            Tool::Copy => "Copiar: clique o ponto base e os destinos. Esc termina.",
            Tool::Measure => "Medir: clique dois pontos.",
            Tool::Fitting => "Clique num canto da tubulação para trocar curva lenta por joelho e vice-versa.",
            Tool::Insert(_) => "Clique para inserir. Espaço gira 90° antes do clique.",
            Tool::Rotate => "Girar: com a seleção feita, clique o ponto base e depois a direção (ou digite o ângulo).",
            Tool::Mirror => "Espelhar: com a seleção feita, clique dois pontos do eixo de simetria.",
            Tool::Scale => "Escala: com a seleção feita, clique o ponto base e digite o fator (ou clique a essa distância).",
            Tool::Offset => "Deslocar paralelo: digite a distância, clique o objeto e depois o lado da cópia.",
            Tool::Trim => "Aparar: clique o trecho a remover. Os outros objetos são os limites; sem cruzamento, o objeto sai inteiro.",
            Tool::Extend => "Estender: clique perto da ponta que vai crescer até o próximo objeto.",
            Tool::Fillet => "Concordar: clique dois segmentos. Raio 0 fecha o canto; digite um número para mudar o raio.",
            Tool::Chamfer => "Chanfrar: clique dois segmentos; digite um número para mudar a distância do corte.",
            Tool::Break => "Quebrar: clique o ponto do segmento onde ele se divide em dois.",
            Tool::PolarArray => "Matriz polar: com a seleção feita, clique o centro. Quantidade e ângulo ficam na gaveta.",
        };
        let msg = if hint.find(':').is_some_and(|i| i < 14) { hint.to_string() } else { format!("{}: {hint}", tool.name()) };
        self.set_message(msg);
    }

    fn cancel(&mut self) {
        let mut finished = false;
        if let Some(d) = self.doc.as_mut() {
            if self.tool == Tool::Polyline && d.shape.len() >= 2 {
                finished = true;
            } else if d.start.is_some() || !d.shape.is_empty() || d.base.is_some() || d.drag.is_some() {
                if let Some(Drag::Move { before, .. } | Drag::Grip { before, .. }) = d.drag.take() {
                    d.project = before;
                    d.touched();
                }
                d.reset_tool_state();
                self.set_message("Cancelado.");
                return;
            }
        }
        if finished {
            self.finish_shape(false);
            return;
        }
        if self.tool != Tool::Select {
            self.set_tool(Tool::Select);
        } else if let Some(d) = self.doc.as_mut() {
            d.selected.clear();
        }
    }

    fn style_props(&self, kind: &str) -> serde_json::Map<String, Value> {
        let mut m = serde_json::Map::new();
        if !matches!(kind, "line" | "room" | "rect" | "polyline" | "circle" | "arc" | "ellipse" | "wall") {
            return m;
        }
        if !self.style.color.is_empty() {
            m.insert("color".into(), Value::from(self.style.color.clone()));
        }
        if kind != "wall" {
            if self.style.linetype != "continuous" {
                m.insert("linetype".into(), Value::from(self.style.linetype.clone()));
            }
            if self.style.weight > 0.0 {
                m.insert("lineweight".into(), Value::from(self.style.weight));
            }
        }
        m
    }

    /// Cria o elemento da ferramenta com os pontos dados, valida e guarda (um passo de desfazer).
    fn create(&mut self, kind: &str, points: Vec<Point>, extra: Option<serde_json::Map<String, Value>>) -> bool {
        let style = self.style_props(kind);
        let wall_thickness = self.wall_thickness;
        let Some(d) = self.doc.as_mut() else { return false };
        let layer = model::default_layer(kind);
        if d.locked().iter().any(|l| l == layer) {
            self.message = "A camada está bloqueada. Desbloqueie-a antes de desenhar.".into();
            return false;
        }
        if d.project.elements.len() >= model::MAX_ELEMENTS {
            self.message = "O projeto não pode exceder 20.000 elementos.".into();
            return false;
        }
        let rot = if symbols::has_symbol(kind) { *d.insert_rotation.get(kind).unwrap_or(&0) } else { 0 };
        let mut props = elements::default_props(&d.project.elements, kind, rot, wall_thickness, style);
        if let Some(extra) = extra {
            props.extend(extra);
        }
        let element = Element::new(kind, layer, points, props);
        // Valida só o elemento novo (com as mesmas regras de leitura de arquivo).
        let checked = match elements::checked(&d.project, vec![element]) {
            Ok(mut v) => v.remove(0),
            Err(e) => {
                self.message = e;
                return false;
            }
        };
        let before_corners: HashSet<String> = if matches!(kind, "pipe" | "branch") {
            d.net.corners.iter().map(|c| geom::fitting_key(c.point)).collect()
        } else {
            HashSet::new()
        };
        let before = d.project.clone();
        let id = checked.id.clone();
        d.project.elements.push(checked);
        d.commit(&format!("Desenhar {}", model::kind_name(kind).to_lowercase()), before);
        if !model::is_line_kind(kind) && !model::is_shape_kind(kind) {
            d.selected = [id].into_iter().collect();
        }
        if matches!(kind, "pipe" | "branch") {
            let refs: Vec<&Element> = d.project.elements.iter().filter(|e| d.visible.contains(&e.layer)).collect();
            let fresh = geom::corners(&refs, 1.0).into_iter().filter(|c| !before_corners.contains(&geom::fitting_key(c.point))).count();
            if fresh > 0 {
                self.message = format!(
                    "{fresh} canto(s) novo(s) com curva lenta (recomendada: menos perda de carga). A ferramenta Curva/joelho troca por joelho."
                );
                return true;
            }
        }
        true
    }

    fn finish_shape(&mut self, closed: bool) {
        let Some(d) = self.doc.as_mut() else { return };
        let points = std::mem::take(&mut d.shape);
        d.start = None;
        let kind = match self.tool {
            Tool::Polyline => "polyline",
            Tool::Arc => "arc",
            _ => return,
        };
        if points.len() < if kind == "arc" { 3 } else { 2 } {
            return;
        }
        let mut extra = serde_json::Map::new();
        if closed && points.len() > 2 {
            extra.insert("closed".into(), Value::from(true));
        }
        self.create(kind, points, Some(extra));
    }

    /// Um ponto exato para a ferramenta atual (clique ou coordenada digitada).
    fn submit_point(&mut self, p: Point) {
        let tool = self.tool;
        let Some(d) = self.doc.as_mut() else { return };
        d.cursor = p;
        match tool {
            Tool::Select | Tool::Pan => {}
            Tool::Fitting => self.toggle_fitting(p),
            Tool::Polyline | Tool::Arc => {
                if d.shape.last().is_some_and(|q| model::dist(*q, p) < 1e-7) {
                    return;
                }
                d.shape.push(p);
                d.start = Some(p);
                if tool == Tool::Arc && d.shape.len() == 3 {
                    self.finish_shape(false);
                } else if tool == Tool::Arc {
                    self.message = "Arco: clique um ponto sobre o arco e depois o ponto final.".into();
                }
            }
            Tool::Move | Tool::Copy | Tool::Measure => match d.base {
                None => {
                    if tool != Tool::Measure && d.selected.is_empty() {
                        self.message = "Selecione os objetos primeiro (ferramenta Selecionar ou comando TODOS).".into();
                        return;
                    }
                    d.base = Some(p);
                    d.start = Some(p);
                    self.message = "Agora clique o destino (ou digite @dx,dy).".into();
                }
                Some(b) => {
                    let (dx, dy) = (p[0] - b[0], p[1] - b[1]);
                    match tool {
                        Tool::Measure => {
                            let dist = model::dist(b, p);
                            let angle = dy.atan2(dx).to_degrees();
                            self.message = format!(
                                "Distância {} m · ΔX {} m · ΔY {} m · ângulo {}°",
                                fmt::num(dist, 3),
                                fmt::num(dx, 3),
                                fmt::num(dy, 3),
                                fmt::num(angle, 1)
                            );
                            d.base = None;
                            d.start = None;
                        }
                        Tool::Move => {
                            self.offset_selection(dx, dy, false);
                            if let Some(d) = self.doc.as_mut() {
                                d.base = None;
                                d.start = None;
                            }
                        }
                        _ => {
                            self.offset_selection(dx, dy, true);
                        }
                    }
                }
            },
            Tool::Insert(kind) => {
                self.create(kind, vec![p], None);
            }
            Tool::Trim | Tool::Extend | Tool::Break => self.pick_edit(tool, p),
            Tool::Offset => match d.pick.take() {
                None => {
                    let Some(id) = pick_at(d, p, |e| e.points.len() > 1 && e.kind != "dimension") else {
                        self.message = "Nenhum objeto aqui. Clique uma linha, parede, tubulação ou forma.".into();
                        return;
                    };
                    d.pick = Some((id, p));
                    d.selected.clear();
                    self.message = format!("Deslocar a {} m: clique o lado da cópia.", fmt::num(self.modify.offset, 3));
                }
                Some((id, _)) => self.apply_offset(&id, p),
            },
            Tool::Fillet | Tool::Chamfer => match d.pick.take() {
                None => {
                    let Some(id) = pick_at(d, p, edit_ops::is_segment) else {
                        self.message = "Clique um segmento reto: linha, parede, tronco ou ramal.".into();
                        return;
                    };
                    d.pick = Some((id, p));
                    self.message = "Agora clique o segundo segmento.".into();
                }
                Some((first, c1)) => {
                    let Some(second) = pick_at(d, p, edit_ops::is_segment) else {
                        d.pick = Some((first, c1));
                        self.message = "Clique um segmento reto: linha, parede, tronco ou ramal.".into();
                        return;
                    };
                    self.apply_fillet(&first, &second, c1, p, tool == Tool::Chamfer);
                }
            },
            Tool::Rotate | Tool::Mirror | Tool::Scale | Tool::PolarArray => match d.base {
                None => {
                    if d.selected.is_empty() {
                        self.message = "Selecione os objetos primeiro (ferramenta Selecionar ou comando TODOS).".into();
                        return;
                    }
                    if tool == Tool::PolarArray {
                        self.apply_polar(p);
                        return;
                    }
                    d.base = Some(p);
                    d.start = Some(p);
                    self.message = match tool {
                        Tool::Rotate => "Clique a direção ou digite o ângulo em graus.",
                        Tool::Mirror => "Clique o segundo ponto do eixo.",
                        _ => "Digite o fator de escala (ou clique: a distância até a base vira o fator).",
                    }
                    .into();
                }
                Some(b) => {
                    if model::dist(b, p) < 1e-9 {
                        self.message = "O segundo ponto deve ser diferente do ponto base.".into();
                        return;
                    }
                    match tool {
                        Tool::Rotate => {
                            let angle = (p[1] - b[1]).atan2(p[0] - b[0]).to_degrees();
                            self.apply_transform(Tool::Rotate, b, p, angle);
                        }
                        Tool::Mirror => self.apply_transform(Tool::Mirror, b, p, 0.0),
                        _ => self.apply_transform(Tool::Scale, b, p, model::dist(b, p)),
                    }
                }
            },
            Tool::Text => {
                if self.create("text", vec![p], None) {
                    self.props_open = true;
                    self.message = "Texto inserido. Edite o conteúdo em Propriedades, à direita.".into();
                }
            }
            t if t.is_two_point() => {
                let Some(start) = d.start else {
                    d.start = Some(p);
                    return;
                };
                if model::dist(start, p) < 1e-7 {
                    self.message = "O próximo ponto deve ser diferente do ponto inicial.".into();
                    return;
                }
                if t.is_box() && ((start[0] - p[0]).abs() < 1e-9 || (start[1] - p[1]).abs() < 1e-9) {
                    self.message = "Largura e altura devem ser maiores que zero.".into();
                    return;
                }
                let kind = t.kind().unwrap_or("line");
                if self.create(kind, vec![start, p], None) {
                    if let Some(d) = self.doc.as_mut() {
                        d.start = if t.chains() { Some(p) } else { None };
                    }
                }
            }
            _ => {}
        }
    }

    fn offset_selection(&mut self, dx: f64, dy: f64, copy: bool) {
        let Some(d) = self.doc.as_mut() else { return };
        if d.selected.is_empty() {
            self.message = "Nada selecionado.".into();
            return;
        }
        let locked = d.locked();
        let before = d.project.clone();
        let mut new_ids = HashSet::new();
        let mut copies = vec![];
        for e in d.project.elements.iter_mut().filter(|e| d.selected.contains(&e.id) && !locked.contains(&e.layer)) {
            if copy {
                let mut c = e.clone();
                c.id = model::new_id();
                for p in c.points.iter_mut() {
                    *p = [p[0] + dx, p[1] + dy];
                }
                new_ids.insert(c.id.clone());
                copies.push(c);
            } else {
                for p in e.points.iter_mut() {
                    *p = [p[0] + dx, p[1] + dy];
                }
            }
        }
        let n = if copy { copies.len() } else { d.selected.len() };
        if copy {
            if d.project.elements.len() + copies.len() > model::MAX_ELEMENTS {
                self.message = "A cópia ultrapassaria o limite de 20.000 elementos.".into();
                return;
            }
            // Equipamentos copiados recebem nova designação automática.
            for mut c in copies {
                if symbols::designation_letter(&c.kind).is_some() || c.kind == "consumer" {
                    if let Some(l) = symbols::next_designation(&d.project.elements, &c.kind, 0) {
                        c.props.insert("label".into(), Value::from(l));
                    }
                }
                d.project.elements.push(c);
            }
            d.commit("Copiar", before);
        } else {
            d.commit("Mover", before);
        }
        self.message = format!(
            "{} {n} objeto(s) em ΔX {} m, ΔY {} m.",
            if copy { "Copiado(s)" } else { "Movido(s)" },
            fmt::num(dx, 2),
            fmt::num(dy, 2)
        );
    }

    fn rotate_selection(&mut self, angle: f64) {
        let Some(d) = self.doc.as_mut() else { return };
        let ids: Vec<String> = d.selected.iter().cloned().collect();
        if ids.is_empty() {
            self.message = "Selecione o que vai girar.".into();
            return;
        }
        let pts: Vec<Point> = d.project.elements.iter().filter(|e| d.selected.contains(&e.id)).flat_map(|e| e.points.clone()).collect();
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for p in &pts {
            x0 = x0.min(p[0]);
            y0 = y0.min(p[1]);
            x1 = x1.max(p[0]);
            y1 = y1.max(p[1]);
        }
        let c = [(x0 + x1) / 2.0, (y0 + y1) / 2.0];
        let (s, co) = angle.to_radians().sin_cos();
        let right = (angle.rem_euclid(90.0)).abs() < 1e-9;
        let before = d.project.clone();
        for e in d.project.elements.iter_mut().filter(|e| d.selected.contains(&e.id)) {
            if e.kind == "room" && !right {
                continue; // ambientes só giram em múltiplos de 90°
            }
            for p in e.points.iter_mut() {
                let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
                *p = [c[0] + dx * co - dy * s, c[1] + dx * s + dy * co];
            }
            if e.points.len() == 1 {
                let r = (e.rotation() + angle).rem_euclid(360.0);
                let v = if (r - r.round()).abs() < 1e-9 { Value::from(r.round() as i64) } else { Value::from(r) };
                e.props.insert("rotation".into(), v);
            }
        }
        d.commit("Girar", before);
        self.message = format!("Girado {}°.", fmt::short(angle).replace('.', ","));
    }

    // ------------------------------------------------------------------ modificar (estilo CAD)

    fn pick_edit(&mut self, tool: Tool, p: Point) {
        let Some(d) = self.doc.as_mut() else { return };
        let Some(id) = pick_at(d, p, edit_ops::is_segment) else {
            self.message = "Clique um segmento reto: linha, parede, tronco ou ramal.".into();
            return;
        };
        let Some(idx) = d.project.elements.iter().position(|e| e.id == id) else { return };
        let target = d.project.elements[idx].clone();
        let (a, b) = (target.points[0], target.points[1]);
        let before = d.project.clone();
        let mut replacement: Vec<Element> = vec![];
        let label;
        match tool {
            Tool::Trim | Tool::Extend => {
                let reach = if tool == Tool::Trim { geom::bounds(&target) } else { [f64::NEG_INFINITY, f64::NEG_INFINITY, f64::INFINITY, f64::INFINITY] };
                let bounds: Vec<(Point, Point)> = d
                    .project
                    .elements
                    .iter()
                    .filter(|e| e.id != id && d.visible.contains(&e.layer))
                    .filter(|e| {
                        let bb = geom::bounds(e);
                        bb[0] <= reach[2] + 1e-9 && bb[2] >= reach[0] - 1e-9 && bb[1] <= reach[3] + 1e-9 && bb[3] >= reach[1] - 1e-9
                    })
                    .flat_map(edit_ops::boundary_segments)
                    .collect();
                if tool == Tool::Trim {
                    label = "Aparar";
                    match edit_ops::trim_segment(a, b, &bounds, p) {
                        edit_ops::Trim::OnCut => {
                            self.message = "O clique caiu sobre um cruzamento; clique um pouco para o lado.".into();
                            return;
                        }
                        edit_ops::Trim::Whole => {}
                        edit_ops::Trim::Pieces(pieces) => {
                            for (i, piece) in pieces.into_iter().enumerate() {
                                let mut e = target.clone();
                                if i > 0 {
                                    e.id = model::new_id();
                                }
                                e.points = piece.to_vec();
                                replacement.push(e);
                            }
                        }
                    }
                } else {
                    label = "Estender";
                    let Some(pts) = edit_ops::extend_segment(a, b, &bounds, p) else {
                        self.message = "Nada à frente dessa ponta para estender até lá.".into();
                        return;
                    };
                    let mut e = target.clone();
                    e.points = pts.to_vec();
                    replacement.push(e);
                }
            }
            _ => {
                label = "Quebrar";
                let Some((x, y)) = edit_ops::break_at(&target, p) else {
                    self.message = "Clique longe das pontas para quebrar o segmento.".into();
                    return;
                };
                replacement = vec![x, y];
            }
        }
        let replacement = match elements::checked(&d.project, replacement) {
            Ok(v) => v,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let whole = replacement.is_empty();
        d.project.elements.splice(idx..=idx, replacement);
        d.selected.remove(&id);
        d.commit(label, before);
        self.message = match (label, whole) {
            ("Aparar", true) => "Sem cruzamentos: o objeto inteiro saiu. Ctrl+Z desfaz.".into(),
            ("Aparar", false) => "Trecho aparado. Clique o próximo ou Esc para terminar.".into(),
            ("Estender", _) => "Ponta estendida até o próximo objeto.".into(),
            _ => "Segmento dividido em dois.".into(),
        };
    }

    fn apply_offset(&mut self, id: &str, side: Point) {
        let distance = self.modify.offset;
        let Some(d) = self.doc.as_mut() else { return };
        let Some(source) = d.project.find(id).cloned() else { return };
        let Some(copy) = edit_ops::offset(&source, distance, side) else {
            self.message = "Essa distância não cabe na forma (ela sumiria). Tente uma menor.".into();
            return;
        };
        if d.locked().contains(&copy.layer) {
            self.message = "A camada está bloqueada. Desbloqueie-a antes de desenhar.".into();
            return;
        }
        if d.project.elements.len() >= model::MAX_ELEMENTS {
            self.message = "O projeto não pode exceder 20.000 elementos.".into();
            return;
        }
        let copy = match elements::checked(&d.project, vec![copy]) {
            Ok(v) => v,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let before = d.project.clone();
        elements::add_copies(&mut d.project, copy);
        d.commit("Deslocar paralelo", before);
        self.message = format!("Cópia a {} m. Clique o próximo objeto ou Esc para terminar.", fmt::num(distance, 3));
    }

    fn apply_fillet(&mut self, first: &str, second: &str, c1: Point, c2: Point, chamfer: bool) {
        let distance = if chamfer { self.modify.chamfer } else { self.modify.fillet };
        let Some(d) = self.doc.as_mut() else { return };
        if first == second {
            self.message = "Escolha dois segmentos diferentes.".into();
            return;
        }
        let (Some(a), Some(b)) = (d.project.find(first).cloned(), d.project.find(second).cloned()) else { return };
        let (pa, pb, extra) = match edit_ops::fillet(&a, &b, distance, c1, c2, chamfer) {
            Ok(r) => r,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let mut changed = vec![a.clone(), b.clone()];
        changed[0].points = pa.to_vec();
        changed[1].points = pb.to_vec();
        let curve = extra.is_some();
        changed.extend(extra);
        let changed = match elements::checked(&d.project, changed) {
            Ok(v) => v,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let before = d.project.clone();
        for e in &changed[..2] {
            if let Some(t) = d.project.find_mut(&e.id) {
                t.points = e.points.clone();
            }
        }
        d.project.elements.extend(changed.into_iter().skip(2));
        d.commit(if chamfer { "Chanfrar" } else { "Concordar" }, before);
        self.message = if curve {
            format!("{} de {} m feito.", if chamfer { "Chanfro" } else { "Concordância" }, fmt::num(distance, 3))
        } else if distance > 0.0 && (a.kind != "line" || b.kind != "line") {
            "Canto fechado. Arco e chanfro só valem para linhas auxiliares; a tubulação recebe curva lenta no canto.".into()
        } else {
            "Canto fechado.".into()
        };
    }

    /// Girar, espelhar ou escalar a seleção. `value` é o ângulo (graus) ou o fator.
    fn apply_transform(&mut self, tool: Tool, base: Point, second: Point, value: f64) {
        let keep = self.modify.keep_original;
        let Some(d) = self.doc.as_mut() else { return };
        let locked = d.locked();
        let chosen: Vec<Element> = d.project.elements.iter().filter(|e| d.selected.contains(&e.id) && !locked.contains(&e.layer)).cloned().collect();
        if chosen.is_empty() {
            self.message = "Selecione os objetos primeiro (ferramenta Selecionar ou comando TODOS).".into();
            return;
        }
        if tool == Tool::Scale && !(value.is_finite() && value > 0.0) {
            self.message = "O fator de escala deve ser maior que zero.".into();
            return;
        }
        let copy = tool == Tool::Mirror && keep;
        let mut out = vec![];
        let mut skipped = 0;
        for mut e in chosen {
            let ok = match tool {
                Tool::Rotate => edit_ops::rotate(&mut e, base, value),
                Tool::Mirror => edit_ops::mirror(&mut e, base, second),
                _ => edit_ops::scale(&mut e, base, value),
            };
            if !ok {
                skipped += 1;
                continue;
            }
            if copy {
                e.id = model::new_id();
            }
            out.push(e);
        }
        if copy && d.project.elements.len() + out.len() > model::MAX_ELEMENTS {
            self.message = "A cópia ultrapassaria o limite de 20.000 elementos.".into();
            return;
        }
        let out = match elements::checked(&d.project, out) {
            Ok(v) => v,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let before = d.project.clone();
        let n = out.len();
        if copy {
            let ids: HashSet<String> = out.iter().map(|e| e.id.clone()).collect();
            elements::add_copies(&mut d.project, out);
            d.selected = ids;
        } else {
            let by_id: HashMap<String, Element> = out.into_iter().map(|e| (e.id.clone(), e)).collect();
            for e in d.project.elements.iter_mut() {
                if let Some(n) = by_id.get(&e.id) {
                    *e = n.clone();
                }
            }
        }
        let label = match tool {
            Tool::Rotate => "Girar",
            Tool::Mirror => "Espelhar",
            _ => "Escala",
        };
        d.commit(label, before);
        d.base = None;
        d.start = None;
        let what = match tool {
            Tool::Rotate => format!("{n} objeto(s) girado(s) {}°", fmt::num(value, 1)),
            Tool::Mirror if copy => format!("{n} objeto(s) espelhado(s); os originais ficaram"),
            Tool::Mirror => format!("{n} objeto(s) espelhado(s)"),
            _ => format!("{n} objeto(s) em escala {}", fmt::num(value, 3)),
        };
        self.message = if skipped > 0 {
            format!("{what}. {skipped} ambiente(s) ou elipse(s) ficaram de fora: só giram em múltiplos de 90°.")
        } else {
            format!("{what}.")
        };
    }

    fn selection_for_copy(&mut self) -> Option<Vec<Element>> {
        let d = self.doc.as_ref()?;
        let locked = d.locked();
        let v: Vec<Element> = d.project.elements.iter().filter(|e| d.selected.contains(&e.id) && !locked.contains(&e.layer)).cloned().collect();
        if v.is_empty() {
            self.message = "Selecione os objetos primeiro (ferramenta Selecionar ou comando TODOS).".into();
            return None;
        }
        Some(v)
    }

    fn finish_copies(&mut self, copies: Vec<Element>, label: &str) {
        let Some(d) = self.doc.as_mut() else { return };
        if copies.is_empty() {
            self.message = "Nenhuma cópia a criar com esses valores.".into();
            return;
        }
        if d.project.elements.len() + copies.len() > model::MAX_ELEMENTS {
            self.message = "A matriz ultrapassaria o limite de 20.000 elementos.".into();
            return;
        }
        let copies = match elements::checked(&d.project, copies) {
            Ok(v) => v,
            Err(e) => {
                self.message = e;
                return;
            }
        };
        let before = d.project.clone();
        let n = copies.len();
        elements::add_copies(&mut d.project, copies);
        d.commit(label, before);
        d.reset_tool_state();
        self.message = format!("{label}: {n} cópia(s) criada(s). Ctrl+Z desfaz.");
    }

    fn apply_array_rect(&mut self) {
        let Some(sel) = self.selection_for_copy() else { return };
        let m = &self.modify;
        if m.rows * m.cols > 2_000 {
            self.message = "Use no máximo 2.000 posições na matriz.".into();
            return;
        }
        let copies = edit_ops::array_rect(&sel, m.rows.max(1), m.cols.max(1), m.dx, m.dy);
        self.finish_copies(copies, "Matriz");
    }

    fn apply_polar(&mut self, center: Point) {
        let Some(sel) = self.selection_for_copy() else { return };
        let copies = edit_ops::array_polar(&sel, center, self.modify.polar_count.clamp(2, 500), self.modify.polar_angle);
        self.finish_copies(copies, "Matriz polar");
    }

    fn explode_selection(&mut self) {
        let Some(d) = self.doc.as_mut() else { return };
        let locked = d.locked();
        let before = d.project.clone();
        let mut out = vec![];
        let mut count = 0;
        for e in &d.project.elements {
            if d.selected.contains(&e.id) && !locked.contains(&e.layer) {
                if let Some(parts) = edit_ops::explode(e) {
                    count += 1;
                    out.extend(parts);
                    continue;
                }
            }
            out.push(e.clone());
        }
        if count == 0 {
            self.message = "Selecione polilinhas, retângulos ou ambientes para explodir.".into();
            return;
        }
        if out.len() > model::MAX_ELEMENTS {
            self.message = "O projeto não pode exceder 20.000 elementos.".into();
            return;
        }
        d.project.elements = out;
        d.selected.clear();
        d.commit("Explodir", before);
        self.message = format!("{count} objeto(s) separado(s) em segmentos.");
    }

    fn erase(&mut self) {
        let Some(d) = self.doc.as_mut() else { return };
        let locked = d.locked();
        let doomed: HashSet<String> =
            d.project.elements.iter().filter(|e| d.selected.contains(&e.id) && !locked.contains(&e.layer)).map(|e| e.id.clone()).collect();
        if doomed.is_empty() {
            self.message = "Nada selecionado para apagar.".into();
            return;
        }
        let before = d.project.clone();
        d.project.elements.retain(|e| !doomed.contains(&e.id));
        d.selected.clear();
        d.commit("Apagar", before);
        self.message = format!("{} objeto(s) apagado(s). Ctrl+Z desfaz.", doomed.len());
    }

    fn select_all(&mut self) {
        let Some(d) = self.doc.as_mut() else { return };
        let locked = d.locked();
        d.selected = d.project.elements.iter().filter(|e| d.selectable(e, &locked)).map(|e| e.id.clone()).collect();
        self.message = format!("{} objeto(s) selecionado(s).", d.selected.len());
    }

    fn undo(&mut self) {
        let Some(d) = self.doc.as_mut() else { return };
        match d.history.undo(&mut d.project) {
            Some(l) => {
                d.dirty = true;
                d.touched();
                d.selected.retain(|id| d.project.find(id).is_some());
                self.message = format!("Desfeito: {l}");
            }
            None => self.message = "Nada para desfazer.".into(),
        }
    }

    fn redo(&mut self) {
        let Some(d) = self.doc.as_mut() else { return };
        match d.history.redo(&mut d.project) {
            Some(l) => {
                d.dirty = true;
                d.touched();
                d.selected.retain(|id| d.project.find(id).is_some());
                self.message = format!("Refeito: {l}");
            }
            None => self.message = "Nada para refazer.".into(),
        }
    }

    fn fit(&mut self) {
        if let Some(d) = self.doc.as_mut() {
            d.fit_pending = true;
        }
    }

    fn toggle_fitting(&mut self, p: Point) {
        let Some(d) = self.doc.as_mut() else { return };
        let tol = 14.0 / d.view.scale;
        let Some(corner) = d.net.corners.iter().filter(|c| model::dist(c.point, p) <= tol).min_by(|a, b| {
            model::dist(a.point, p).total_cmp(&model::dist(b.point, p))
        }) else {
            self.message = "Clique sobre um canto da tubulação (mudança de direção entre dois trechos).".into();
            return;
        };
        let point = corner.point;
        let new = if geom::fitting_at(&d.project, point) == geom::BEND { geom::ELBOW } else { geom::BEND };
        let before = d.project.clone();
        geom::set_fitting(&mut d.project, &[point], new);
        let name = if new == geom::BEND { "curva lenta" } else { "joelho rápido" };
        d.commit(&format!("Conexão no canto: {name}"), before);
        self.message = format!("Canto ({}; {}) m: {name}.", fmt::num(point[0], 2), fmt::num(point[1], 2));
    }

    fn set_all_fittings(&mut self, kind: &str) {
        let Some(d) = self.doc.as_mut() else { return };
        let points: Vec<Point> = d.net.corners.iter().map(|c| c.point).collect();
        if points.is_empty() {
            self.message = "Não há cantos de tubulação visíveis.".into();
            return;
        }
        let before = d.project.clone();
        if geom::set_fitting(&mut d.project, &points, kind) > 0 {
            d.commit("Conexões nos cantos", before);
        }
        let name = if kind == geom::BEND { "curva lenta" } else { "joelho rápido" };
        self.message = format!("{} canto(s) com {name}.", points.len());
    }

    fn set_grid(&mut self, step: f64) {
        let Some(d) = self.doc.as_mut() else { return };
        if !(0.01..=100.0).contains(&step) {
            self.message = "Passo da grade deve estar entre 0,01 e 100 m.".into();
            return;
        }
        let before = d.project.clone();
        d.project.settings.insert("grid_m".into(), Value::from(step));
        d.commit("Passo da grade", before);
        self.message = format!("Passo da grade: {} m.", fmt::short(step).replace('.', ","));
    }

    // ------------------------------------------------------------------ caixa de comando

    fn run_command(&mut self, ctx: &egui::Context, text: &str) {
        let text = text.trim().to_string();
        if text.is_empty() {
            // Enter vazio: termina a polilinha, encerra o trecho contínuo ou repete o último comando.
            if self.doc.as_ref().is_some_and(|d| !d.shape.is_empty()) {
                self.finish_shape(false);
            } else if self.doc.as_ref().is_some_and(|d| d.start.is_some() || d.base.is_some()) {
                if let Some(d) = self.doc.as_mut() {
                    d.reset_tool_state();
                }
            } else if !self.last_command.is_empty() {
                let last = self.last_command.clone();
                self.run_command(ctx, &last);
            }
            return;
        }
        if self.cmd_history.last() != Some(&text) {
            self.cmd_history.push(text.clone());
        }
        log::debug!(target: "pneumacad::comando", "{text}");
        if self.doc.is_none() && !matches!(commands::parse(&text), Command::Action(Action::Help)) {
            self.run_pending(ctx, Pending::New);
        }
        match commands::parse(&text) {
            Command::Tool(t) => {
                self.set_tool(t);
                self.last_command = text;
            }
            Command::Action(a) => self.action(ctx, a),
            Command::Point { p, relative } => {
                let base = self.doc.as_ref().and_then(|d| d.start.or(d.base));
                let p = if relative { base.map(|b| [b[0] + p[0], b[1] + p[1]]).unwrap_or(p) } else { p };
                if matches!(self.tool, Tool::Select | Tool::Pan) {
                    self.message = format!("Ponto ({}; {}) m: escolha antes uma ferramenta de desenho.", fmt::num(p[0], 2), fmt::num(p[1], 2));
                } else {
                    self.submit_point(p);
                }
            }
            Command::Distance(dist) => {
                let Some(d) = self.doc.as_ref() else { return };
                match self.tool {
                    Tool::Offset => {
                        if dist > 0.0 {
                            self.modify.offset = dist;
                            self.message = format!("Distância do deslocamento: {} m. Clique o objeto.", fmt::num(dist, 3));
                        }
                        return;
                    }
                    Tool::Fillet | Tool::Chamfer => {
                        if dist >= 0.0 {
                            if self.tool == Tool::Fillet {
                                self.modify.fillet = dist;
                            } else {
                                self.modify.chamfer = dist;
                            }
                            self.message = format!("{}: {} m. Clique os dois segmentos.", self.tool.name(), fmt::num(dist, 3));
                        }
                        return;
                    }
                    Tool::Rotate | Tool::Scale if d.base.is_some() => {
                        let b = d.base.unwrap_or_default();
                        let t = self.tool;
                        self.apply_transform(t, b, b, dist);
                        return;
                    }
                    _ => {}
                }
                if self.tool == Tool::Circle {
                    if let Some(c) = d.start {
                        self.submit_point([c[0] + dist, c[1]]);
                        return;
                    }
                }
                let Some(base) = d.start.or(d.base) else {
                    self.message = "Clique o primeiro ponto antes de digitar a distância.".into();
                    return;
                };
                let mut dir = [d.cursor[0] - base[0], d.cursor[1] - base[1]];
                if self.ortho && self.tool.ortho_by_default() {
                    dir = if dir[0].abs() >= dir[1].abs() { [dir[0], 0.0] } else { [0.0, dir[1]] };
                }
                let len = dir[0].hypot(dir[1]);
                let u = if len < 1e-12 { [1.0, 0.0] } else { [dir[0] / len, dir[1] / len] };
                self.submit_point([base[0] + u[0] * dist, base[1] + u[1] * dist]);
            }
            Command::Full { tool, numbers, text: label } => self.full_command(tool, &numbers, &label),
            Command::Offset { copy, dx, dy } => self.offset_selection(dx, dy, copy),
            Command::RotateBy(a) => self.rotate_selection(a),
            Command::ArrayRect { rows, cols, dx, dy } => {
                self.modify.rows = rows;
                self.modify.cols = cols;
                self.modify.dx = dx;
                self.modify.dy = dy;
                self.apply_array_rect();
            }
            Command::Grid(step) => self.set_grid(step),
            Command::Zoom(f) => {
                if let Some(d) = self.doc.as_mut() {
                    let r = d.canvas;
                    d.view.zoom_at(r, f, r.center());
                }
            }
            Command::Unknown(w) => {
                let head = w.split_whitespace().next().unwrap_or("").to_string();
                let sug = commands::suggestions(&head);
                self.message = if sug.is_empty() {
                    format!("Comando desconhecido: {w}. Digite AJUDA para ver a lista.")
                } else {
                    format!("Comando desconhecido: {w}. Talvez: {}.", sug.join(", ").to_uppercase())
                };
            }
        }
    }

    fn full_command(&mut self, tool: Tool, n: &[f64], label: &str) {
        let pts: Vec<Point> = n.chunks(2).filter(|c| c.len() == 2).map(|c| [c[0], c[1]]).collect();
        match tool {
            Tool::Circle if n.len() == 3 => {
                self.create("circle", vec![[n[0], n[1]], [n[0] + n[2], n[1]]], None);
            }
            Tool::Text => {
                let mut extra = serde_json::Map::new();
                extra.insert("label".into(), Value::from(label));
                if pts.len() == 1 {
                    self.create("text", pts, Some(extra));
                }
            }
            Tool::Insert(kind) if n.len() == 2 || n.len() == 3 => {
                if n.len() == 3 {
                    if let Some(d) = self.doc.as_mut() {
                        d.insert_rotation.insert(kind, n[2].round() as i64);
                    }
                }
                self.create(kind, vec![[n[0], n[1]]], None);
            }
            Tool::Polyline if pts.len() >= 2 && n.len() % 2 == 0 => {
                self.create("polyline", pts, None);
            }
            Tool::Arc if n.len() == 6 => {
                self.create("arc", pts, None);
            }
            t if t.is_two_point() && n.len() >= 4 && n.len() % 2 == 0 => {
                let kind = t.kind().unwrap_or("line");
                let count = if t.chains() { pts.len() - 1 } else { 1 };
                let mut made = 0;
                for w in pts.windows(2).take(count) {
                    if self.create(kind, vec![w[0], w[1]], None) {
                        made += 1;
                    }
                }
                if made > 1 {
                    self.message = format!("{made} trechos desenhados.");
                }
            }
            Tool::Offset if n.len() == 1 => {
                self.set_tool(Tool::Offset);
                self.modify.offset = n[0].max(1e-6);
                self.message = format!("Distância do deslocamento: {} m. Clique o objeto.", fmt::num(self.modify.offset, 3));
            }
            Tool::Fillet | Tool::Chamfer if n.len() == 1 => {
                self.set_tool(tool);
                if tool == Tool::Fillet {
                    self.modify.fillet = n[0].max(0.0);
                } else {
                    self.modify.chamfer = n[0].max(0.0);
                }
                self.message = format!("{}: {} m. Clique os dois segmentos.", tool.name(), fmt::num(n[0].max(0.0), 3));
            }
            Tool::Mirror if n.len() == 4 => self.apply_transform(Tool::Mirror, pts[0], pts[1], 0.0),
            Tool::Scale if n.len() == 3 => self.apply_transform(Tool::Scale, [n[0], n[1]], [n[0], n[1]], n[2]),
            Tool::Rotate if n.len() == 3 => self.apply_transform(Tool::Rotate, [n[0], n[1]], [n[0], n[1]], n[2]),
            Tool::PolarArray if n.len() == 2 || n.len() == 4 => {
                self.modify.polar_count = (n[0].round() as usize).clamp(2, 500);
                self.modify.polar_angle = n[1];
                if n.len() == 4 {
                    self.apply_polar([n[2], n[3]]);
                } else {
                    self.set_tool(Tool::PolarArray);
                }
            }
            Tool::Measure if n.len() == 4 => {
                self.set_tool(Tool::Measure);
                self.submit_point(pts[0]);
                self.submit_point(pts[1]);
            }
            _ => self.message = "Números a mais ou a menos para esse comando. Veja AJUDA.".into(),
        }
    }

    fn action(&mut self, ctx: &egui::Context, a: Action) {
        match a {
            Action::Undo => self.undo(),
            Action::Redo => self.redo(),
            Action::Erase => self.erase(),
            Action::SelectAll => self.select_all(),
            Action::Fit => self.fit(),
            Action::Save => {
                self.save(false);
            }
            Action::Cancel => self.cancel(),
            Action::Help => self.help_open = true,
            Action::Explode => self.explode_selection(),
            Action::Isometric => self.set_isometric(!self.iso),
            Action::ExportPdf => self.open_pdf_dialog(),
            Action::Sizing => self.open_calc(),
            Action::Check => self.checks_open = true,
            Action::BendsAll => self.set_all_fittings(geom::BEND),
            Action::ElbowsAll => self.set_all_fittings(geom::ELBOW),
        }
        let _ = ctx;
    }

    // ------------------------------------------------------------------ atalhos

    fn shortcuts(&mut self, ctx: &egui::Context) {
        let ctrl = Modifiers::COMMAND;
        let pressed = |m: Modifiers, k: Key| ctx.input_mut(|i| i.consume_shortcut(&KeyboardShortcut::new(m, k)));
        if pressed(ctrl, Key::N) {
            self.request(ctx, Pending::New);
        }
        if pressed(ctrl, Key::O) {
            self.request(ctx, Pending::Open);
        }
        if pressed(ctrl | Modifiers::SHIFT, Key::S) {
            self.save(true);
        }
        if pressed(ctrl, Key::S) {
            self.save(false);
        }
        if pressed(ctrl, Key::L) {
            self.focus_command = true;
        }
        if self.page != Page::Drawing || self.doc.is_none() {
            return;
        }
        let typing = ctx.memory(|m| m.focused().is_some());
        if typing {
            return;
        }
        if pressed(ctrl, Key::Z) {
            self.undo();
        }
        if pressed(ctrl, Key::Y) || pressed(ctrl | Modifiers::SHIFT, Key::Z) {
            self.redo();
        }
        if pressed(ctrl, Key::A) {
            self.select_all();
        }
        if pressed(ctrl, Key::Num1) {
            self.props_open = !self.props_open;
        }
        if pressed(ctrl, Key::M) {
            self.set_tool(Tool::Measure);
        }
        if pressed(Modifiers::NONE, Key::Escape) {
            self.cancel();
        }
        if pressed(Modifiers::NONE, Key::Delete) {
            self.erase();
        }
        if pressed(Modifiers::NONE, Key::Enter) {
            self.run_command(ctx, "");
        }
        if pressed(Modifiers::NONE, Key::F7) {
            self.grid_visible = !self.grid_visible;
        }
        if pressed(Modifiers::NONE, Key::F8) {
            self.ortho = !self.ortho;
        }
        if pressed(Modifiers::SHIFT, Key::F9) {
            self.grid_snap = !self.grid_snap;
            self.message = if self.grid_snap { "Pontos presos à grade." } else { "Pontos livres (fora da grade)." }.into();
        }
        if pressed(Modifiers::NONE, Key::F9) {
            self.snap = !self.snap;
        }
        if pressed(Modifiers::NONE, Key::Space) {
            if let Tool::Insert(kind) = self.tool {
                if let Some(d) = self.doc.as_mut() {
                    let r = d.insert_rotation.entry(kind).or_insert(0);
                    *r = (*r + 90).rem_euclid(360);
                    self.message = format!("Rotação de inserção: {}°", r);
                }
            } else if self.doc.as_ref().is_some_and(|d| !d.selected.is_empty()) {
                self.rotate_selection(90.0);
            }
        }
        if self.tool == Tool::Polyline && pressed(Modifiers::NONE, Key::C) {
            if self.doc.as_ref().is_some_and(|d| d.shape.len() > 2) {
                self.finish_shape(true);
            }
            return;
        }
        if self.tool == Tool::Polyline && pressed(Modifiers::NONE, Key::Backspace) {
            if let Some(d) = self.doc.as_mut() {
                d.shape.pop();
                d.start = d.shape.last().copied();
            }
            return;
        }
        for (key, tool) in [
            (Key::V, Tool::Select),
            (Key::H, Tool::Pan),
            (Key::W, Tool::Wall),
            (Key::B, Tool::Room),
            (Key::D, Tool::Dimension),
            (Key::T, Tool::Text),
            (Key::L, Tool::Pipe),
            (Key::R, Tool::Branch),
            (Key::M, Tool::Move),
        ] {
            if pressed(Modifiers::NONE, key) {
                self.set_tool(tool);
            }
        }
        // Números e coordenadas digitados no desenho vão para a caixa de comando.
        let typed: String = ctx.input(|i| {
            i.events
                .iter()
                .filter_map(|e| if let egui::Event::Text(t) = e { Some(t.clone()) } else { None })
                .collect()
        });
        if typed.chars().next().is_some_and(|c| c.is_ascii_digit() || "@#-.,".contains(c)) {
            self.command.push_str(&typed);
            self.focus_command = true;
        }
    }

    // ------------------------------------------------------------------ interface

    /// Barra única do topo, no lugar da barra de título do Windows: logo e nome (abre o menu),
    /// projeto aberto, caixa de comando no meio, desfazer/refazer, ajuda e os botões da janela.
    /// Arrastar o fundo move a janela e dois cliques maximizam ou restauram.
    fn header(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let bar = ui.max_rect();
        let bg = ui.interact(bar, egui::Id::unique("barra_janela"), Sense::click_and_drag());
        let maximized = ctx.input(|i| i.viewport().maximized).unwrap_or(false);
        if bg.double_clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
        } else if bg.drag_started_by(egui::PointerButton::Primary) {
            ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.add_space(6.0);
            self.header_left(ui);
            self.header_right(ui, maximized, bar.center().x);
        });
    }

    /// Menu principal (antes no ícone ☰): abre no logo e no nome do app.
    fn main_menu(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        ui.set_min_width(230.0);
        if ui.add_enabled(self.page != Page::Start, egui::Button::new("Início")).clicked() {
            self.page = Page::Start;
            ui.close();
        }
        ui.separator();
        ui.set_min_width(230.0);
        if ui.add(egui::Button::new("Novo projeto").shortcut_text("Ctrl+N")).clicked() {
            self.request(ctx, Pending::New);
            ui.close();
        }
        if ui.add(egui::Button::new("Abrir…").shortcut_text("Ctrl+O")).clicked() {
            self.request(ctx, Pending::Open);
            ui.close();
        }
        ui.menu_button("Ver exemplos", |ui| {
            ui.set_min_width(240.0);
            if ui.button("Fábrica com rede em anel").on_hover_text("Planta de 60 × 36 m com central de ar e 5 pontos de consumo").clicked() {
                self.request(ctx, Pending::Example);
                ui.close();
            }
        });
        if ui.button("Importar DXF…").on_hover_text("Traz a planta de um DXF para o projeto aberto (ou para um novo)").clicked() {
            ui.close();
            if let Some(p) = rfd::FileDialog::new().set_title("Importar DXF").add_filter("Desenho DXF", &["dxf"]).pick_file() {
                let into = self.doc.is_some();
                self.start_dxf(&p, into);
            }
        }
        ui.separator();
        if ui.add_enabled(self.doc.is_some(), egui::Button::new("Salvar").shortcut_text("Ctrl+S")).clicked() {
            self.save(false);
            ui.close();
        }
        if ui.add_enabled(self.doc.is_some(), egui::Button::new("Salvar como…").shortcut_text("Ctrl+Shift+S")).clicked() {
            self.save(true);
            ui.close();
        }
        if ui.add_enabled(self.doc.is_some(), egui::Button::new("Exportar PDF…")).on_hover_text("Folhas com carimbo: planta, isométrica e lista de materiais").clicked() {
            self.open_pdf_dialog();
            ui.close();
        }
        ui.separator();
        if ui.add_enabled(self.doc.is_some(), egui::Button::new("Dimensionamento…")).on_hover_text("Diâmetro de um percurso pela vazão, comprimento e singularidades").clicked() {
            self.open_calc();
            ui.close();
        }
        if ui.add_enabled(self.doc.is_some(), egui::Button::new("Verificar a rede…")).on_hover_text("Pontas abertas, equipamentos fora da linha, diâmetros e recomendações").clicked() {
            self.checks_open = true;
            ui.close();
        }
        ui.separator();
        if ui.button("Registro de eventos").clicked() {
            self.log_open = true;
            ui.close();
        }
        if ui.button("Sair").clicked() {
            self.request(ctx, Pending::Quit);
            ui.close();
        }
    }

    fn header_right(&mut self, ui: &mut egui::Ui, maximized: bool, bar_center: f32) {
        let ctx = ui.ctx().clone();
        // Direita, da borda para dentro: botões da janela, ajuda, desfazer/refazer e o comando no meio.
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if ui.add(WindowButton(WindowAction::Close)).on_hover_text("Fechar").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            let (kind, tip) = if maximized { (WindowAction::Restore, "Restaurar") } else { (WindowAction::Maximize, "Maximizar") };
            if ui.add(WindowButton(kind)).on_hover_text(tip).clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
            if ui.add(WindowButton(WindowAction::Minimize)).on_hover_text("Minimizar").clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
            }
            ui.add_space(14.0);
            ui.spacing_mut().item_spacing.x = 8.0;
            let help = ui.add(HelpButton).on_hover_text("Ajuda");
            egui::Popup::menu(&help).show(|ui| {
                ui.set_min_width(220.0);
                if ui.button("Atalhos e comandos").clicked() {
                    self.help_open = true;
                    ui.close();
                }
                if ui.button("Registro de eventos").clicked() {
                    self.log_open = true;
                    ui.close();
                }
                if ui.button("Abrir pasta de registros").clicked() {
                    logs::open_folder(&logs::folder());
                    ui.close();
                }
                ui.separator();
                if ui.add_enabled(!self.updater.busy(), egui::Button::new("Procurar atualizações")).clicked() {
                    let c = ui.ctx().clone();
                    self.updater.check(true, move || c.request_repaint());
                    self.last_update_check = chrono::Local::now().timestamp();
                    ui.close();
                }
                ui.checkbox(&mut self.auto_update, "Procurar ao abrir").on_hover_text("Na cópia instalada, consulta as versões publicadas no GitHub ao abrir (no máximo a cada 6 horas).");
                ui.separator();
                ui.label(RichText::new(format!("PneumaCAD {} · versão em Rust", env!("CARGO_PKG_VERSION"))).color(theme::TEXT_MUTED));
            });
            // Desfazer | refazer numa pílula só.
            let (can_redo, can_undo) =
                self.doc.as_ref().map(|d| (d.history.can_redo(), d.history.can_undo())).unwrap_or((false, false));
            let redo_tip = self.doc.as_ref().and_then(|d| d.history.redo_label()).map(|l| format!("Refazer: {l} (Ctrl+Y)"));
            let undo_tip = self.doc.as_ref().and_then(|d| d.history.undo_label()).map(|l| format!("Desfazer: {l} (Ctrl+Z)"));
            let (undo, redo) = ui.allocate_ui_with_layout(vec2(72.0, 30.0), Layout::right_to_left(Align::Center), |ui| egui::Frame::new()
                .fill(theme::FIELD)
                .stroke(Stroke::new(1.0, theme::EDGE))
                .corner_radius(CornerRadius::same(15))
                .inner_margin(Margin::symmetric(4, 1))
                .show(ui, |ui| {
                    // Da direita para a esquerda: refazer, divisória, desfazer.
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let redo = ui.add(IconButton(Icon::Redo, can_redo)).on_hover_text(redo_tip.unwrap_or_else(|| "Refazer (Ctrl+Y)".into()));
                    let (r, _) = ui.allocate_exact_size(vec2(9.0, 26.0), Sense::hover());
                    ui.painter().vline(r.center().x, r.shrink2(vec2(0.0, 6.0)).y_range(), Stroke::new(1.0, theme::EDGE));
                    let undo = ui.add(IconButton(Icon::Undo, can_undo)).on_hover_text(undo_tip.unwrap_or_else(|| "Desfazer (Ctrl+Z)".into()));
                    (undo, redo)
                })
                .inner)
                .inner;
            if undo.clicked() {
                self.undo();
            }
            if redo.clicked() {
                self.redo();
            }
            // Caixa de comando centrada na barra inteira, encolhendo se faltar espaço.
            let free = ui.available_rect_before_wrap();
            let center = bar_center;
            let half = (center - free.left() - 16.0).min(free.right() - center - 16.0);
            let width = (2.0 * half).min(480.0);
            if width >= 200.0 {
                let rect = Rect::from_center_size(pos2(center, free.center().y), vec2(width, 32.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(rect).layout(Layout::left_to_right(Align::Center)), |ui| {
                    self.command_box(ui, width)
                });
            } else {
                let width = (free.width() - 24.0).max(140.0);
                self.command_box(ui, width);
            }
        });
    }

    /// Esquerda da barra: logo e nome (abrem o menu) e o projeto aberto com o menu dele.
    fn header_left(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let logo = self
            .top_logo
            .get_or_insert_with(|| {
                let image = egui::ColorImage::from_rgba_unmultiplied([64, 64], &crate::logo::render(64, crate::logo::badge_small));
                ctx.load_texture("logo-topo", image, egui::TextureOptions::LINEAR)
            })
            .clone();
        let brand = ui.add(BrandButton { logo: &logo }).on_hover_text("Menu");
        egui::Popup::menu(&brand).show(|ui| self.main_menu(ui, &ctx));
        if let Some(d) = &self.doc {
            ui.add_space(4.0);
            ui.label(RichText::new("/").color(theme::DISABLED).size(16.0));
            ui.add_space(2.0);
            let title = d.title();
            let dirty = d.dirty;
            let active = self.page == Page::Drawing;
            let r = ui.add(TitleChip { title: &title, dirty, active });
            if r.clicked() && !active {
                self.page = Page::Drawing;
            }
            self.file_menu(&r, &ctx, active);
        }
    }

    /// Menu do projeto aberto: no clique quando o desenho está à vista, ou no botão direito.
    fn file_menu(&mut self, r: &egui::Response, ctx: &egui::Context, active: bool) {
        let popup = if active { egui::Popup::menu(r) } else { egui::Popup::context_menu(r) };
        popup.show(|ui| {
            ui.set_min_width(200.0);
            if ui.add(egui::Button::new("Salvar").shortcut_text("Ctrl+S")).clicked() {
                self.save(false);
                ui.close();
            }
            if ui.add(egui::Button::new("Salvar como…").shortcut_text("Ctrl+Shift+S")).clicked() {
                self.save(true);
                ui.close();
            }
            if ui.button("Exportar PDF…").clicked() {
                self.open_pdf_dialog();
                ui.close();
            }
            ui.separator();
            if ui.button("Voltar ao Início").clicked() {
                self.page = Page::Start;
                ui.close();
            }
            if ui.button("Novo projeto").clicked() {
                self.request(ctx, Pending::New);
                ui.close();
            }
        });
    }

    fn command_box(&mut self, ui: &mut egui::Ui, width: f32) {
        let ctx = ui.ctx().clone();
        let id = egui::Id::unique("command_box");
        // Antes do campo: Tab completa, ↑/↓ percorrem o histórico.
        if ctx.memory(|m| m.has_focus(id)) {
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
                if let Some(first) = commands::complete(&self.command).first() {
                    self.command = first.to_uppercase();
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) && !self.cmd_history.is_empty() {
                let pos = self.cmd_pos.map(|p| p.saturating_sub(1)).unwrap_or(self.cmd_history.len() - 1);
                self.cmd_pos = Some(pos);
                self.command = self.cmd_history[pos].clone();
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
                if let Some(p) = self.cmd_pos {
                    if p + 1 < self.cmd_history.len() {
                        self.cmd_pos = Some(p + 1);
                        self.command = self.cmd_history[p + 1].clone();
                    } else {
                        self.cmd_pos = None;
                        self.command.clear();
                    }
                }
            }
            if ctx.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
                self.command.clear();
                ctx.memory_mut(|m| m.surrender_focus(id));
                self.cancel();
            }
        }
        let prompt = self.prompt();
        let focused = ctx.memory(|m| m.has_focus(id));
        let r = egui::Frame::new()
            .fill(theme::FIELD)
            .stroke(Stroke::new(1.0, if focused { theme::ACCENT } else { theme::EDGE }))
            .corner_radius(CornerRadius::same(15))
            .inner_margin(Margin { left: 12, right: 6, top: 4, bottom: 4 })
            .show(ui, |ui| {
                ui.allocate_ui_with_layout(vec2(width - 18.0, 22.0), Layout::left_to_right(Align::Center), |ui| {
                    ui.label(RichText::new(">").color(theme::ACCENT).strong().size(13.0));
                    ui.add_space(4.0);
                    if !prompt.is_empty() {
                        ui.label(RichText::new(&prompt).color(theme::TEXT_MUTED).size(12.0));
                    }
                    let text_w = width - 92.0 - if prompt.is_empty() { 0.0 } else { 90.0 };
                    let edit = ui.add(
                        TextEdit::singleline(&mut self.command)
                            .id(id)
                            .frame(egui::Frame::NONE)
                            .hint_text("Comando, distância ou coordenada")
                            .desired_width(text_w),
                    );
                    // Atalho no canto direito, como uma tecla.
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        egui::Frame::new()
                            .fill(theme::RIBBON)
                            .stroke(Stroke::new(1.0, theme::EDGE))
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(Margin::symmetric(6, 1))
                            .show(ui, |ui| ui.label(RichText::new("Ctrl+L").monospace().size(11.0).color(theme::TEXT_MUTED)));
                    });
                    edit
                })
                .inner
            })
            .inner;
        if self.focus_command {
            r.request_focus();
            self.focus_command = false;
            if let Some(mut st) = TextEdit::load_state(&ctx, id) {
                let end = egui::text::CCursor::new(self.command.chars().count());
                st.cursor.set_char_range(Some(egui::text::CCursorRange::one(end)));
                TextEdit::store_state(&ctx, id, st);
            }
        }
        if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
            let text = std::mem::take(&mut self.command);
            self.cmd_pos = None;
            self.run_command(&ctx, &text);
            r.request_focus();
        }
    }

    /// O que a ferramenta espera agora, antes da caixa de comando.
    fn prompt(&self) -> String {
        let Some(d) = &self.doc else { return String::new() };
        match self.tool {
            Tool::Select | Tool::Pan => String::new(),
            Tool::Insert(_) | Tool::Text => "Ponto:".into(),
            Tool::Move | Tool::Copy | Tool::Measure => if d.base.is_none() { "Base:" } else { "Destino:" }.into(),
            Tool::Polyline | Tool::Arc => if d.shape.is_empty() { "Início:" } else { "Próximo:" }.into(),
            Tool::Circle => if d.start.is_none() { "Centro:" } else { "Raio:" }.into(),
            Tool::Trim | Tool::Extend | Tool::Break => "Objeto:".into(),
            Tool::Offset => if d.pick.is_none() { format!("Objeto ({} m):", fmt::num(self.modify.offset, 2)) } else { "Lado:".into() },
            Tool::Fillet => if d.pick.is_none() { format!("1º segmento (R {} m):", fmt::num(self.modify.fillet, 2)) } else { "2º segmento:".into() },
            Tool::Chamfer => if d.pick.is_none() { format!("1º segmento ({} m):", fmt::num(self.modify.chamfer, 2)) } else { "2º segmento:".into() },
            Tool::Rotate => if d.base.is_none() { "Base:" } else { "Ângulo:" }.into(),
            Tool::Mirror => if d.base.is_none() { "1º ponto do eixo:" } else { "2º ponto do eixo:" }.into(),
            Tool::Scale => if d.base.is_none() { "Base:" } else { "Fator:" }.into(),
            Tool::PolarArray => "Centro:".into(),
            _ => if d.start.is_none() { "Início:" } else { "Próximo:" }.into(),
        }
    }

    /// Faixa de ferramentas no topo, sem categorias: as ferramentas mais usadas sempre à vista e
    /// "Todas as ferramentas" abre um quadro com todos os grupos. Os valores da ferramenta ativa vêm
    /// logo depois dos ícones; Estilo e Camadas ficam à direita.
    fn strip(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add_space(6.0);
                self.strip_menus(ui);
                ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                    egui::ScrollArea::horizontal()
                        .id_salt("faixa_icones")
                        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::VisibleWhenNeeded)
                        .show(ui, |ui| {
                            ui.horizontal_centered(|ui| {
                                ui.spacing_mut().item_spacing.x = 2.0;
                                self.strip_essentials(ui);
                            });
                        });
                });
            });
        });
    }

    fn strip_tool(&mut self, ui: &mut egui::Ui, label: &str, tool: Tool, key: &str) {
        let art = match tool {
            Tool::Insert(kind) => Art::Symbol(kind),
            t => Art::Glyph(tool_glyph(t)),
        };
        let tip = if key.is_empty() { label.to_string() } else { format!("{label} ({key})") };
        if strip_button(ui, art, &tip, self.tool == tool).clicked() {
            self.set_tool(tool);
        }
    }

    fn strip_tools_of(&mut self, ui: &mut egui::Ui, items: &[(&str, Tool, &str)]) {
        for &(label, tool, key) in items {
            self.strip_tool(ui, label, tool, key);
        }
    }

    /// Botões de ação (sem ferramenta): devolve o índice do que foi clicado.
    fn strip_actions(ui: &mut egui::Ui, items: &[(&str, Glyph)]) -> Option<usize> {
        let mut hit = None;
        for (i, &(tip, g)) in items.iter().enumerate() {
            if strip_button(ui, Art::Glyph(g), tip, false).clicked() {
                hit = Some(i);
            }
        }
        hit
    }

    /// Ícones de um grupo. Com `all`, os grupos aparecem juntos e as repetições saem.
    fn strip_group(&mut self, ui: &mut egui::Ui, g: Group, all: bool) {
        match g {
            Group::Draw => {
                self.strip_tools_of(
                    ui,
                    &[
                        ("Linha", Tool::Line, ""),
                        ("Polilinha", Tool::Polyline, "PL"),
                        ("Círculo", Tool::Circle, "CI"),
                        ("Arco", Tool::Arc, "ARCO"),
                        ("Retângulo", Tool::Rect, "RECT"),
                        ("Elipse", Tool::Ellipse, "EL"),
                    ],
                );
                strip_separator(ui);
                self.strip_tools_of(ui, &[("Parede", Tool::Wall, "W"), ("Ambiente", Tool::Room, "B")]);
                if !all {
                    strip_separator(ui);
                    self.strip_tools_of(ui, &[("Tronco", Tool::Pipe, "L"), ("Ramal", Tool::Branch, "R")]);
                }
            }
            Group::Modify => {
                self.strip_tools_of(
                    ui,
                    &[
                        ("Mover", Tool::Move, "M"),
                        ("Copiar", Tool::Copy, "CO"),
                        ("Girar", Tool::Rotate, "RO"),
                        ("Espelhar", Tool::Mirror, "MI"),
                        ("Escala", Tool::Scale, "SC"),
                    ],
                );
                strip_separator(ui);
                self.strip_tools_of(
                    ui,
                    &[
                        ("Deslocar", Tool::Offset, "O"),
                        ("Aparar", Tool::Trim, "TR"),
                        ("Estender", Tool::Extend, "EX"),
                        ("Concordar", Tool::Fillet, "F"),
                        ("Chanfrar", Tool::Chamfer, "CHA"),
                        ("Quebrar", Tool::Break, "BR"),
                        ("Matriz polar", Tool::PolarArray, "MATRIZPOLAR"),
                    ],
                );
                strip_separator(ui);
                match Self::strip_actions(
                    ui,
                    &[
                        ("Girar a seleção 90° (Espaço)", Glyph::Rotate90),
                        ("Explodir: separa polilinhas, retângulos e ambientes em segmentos (X)", Glyph::Explode),
                        ("Apagar a seleção (Delete)", Glyph::Erase),
                    ],
                ) {
                    Some(0) => self.rotate_selection(90.0),
                    Some(1) => self.explode_selection(),
                    Some(2) => self.erase(),
                    _ => {}
                }
            }
            Group::Network => {
                self.strip_tools_of(ui, &[("Tronco", Tool::Pipe, "L"), ("Ramal", Tool::Branch, "R")]);
                strip_separator(ui);
                self.strip_tools_of(
                    ui,
                    &[
                        ("Válvula", Tool::Insert("valve"), ""),
                        ("Consumo", Tool::Insert("consumer"), ""),
                        ("Purgador", Tool::Insert("drain"), ""),
                        ("Manômetro", Tool::Insert("gauge"), ""),
                    ],
                );
                strip_separator(ui);
                self.strip_tools_of(
                    ui,
                    &[
                        ("Compressor", Tool::Insert("compressor"), ""),
                        ("Resfriador", Tool::Insert("aftercooler"), ""),
                        ("Reservatório", Tool::Insert("receiver"), ""),
                        ("Secador", Tool::Insert("dryer"), ""),
                        ("Filtro", Tool::Insert("filter"), ""),
                        ("Separador", Tool::Insert("separator"), ""),
                        ("Separador de água e óleo", Tool::Insert("oil_separator"), ""),
                    ],
                );
                strip_separator(ui);
                self.strip_tools_of(
                    ui,
                    &[
                        ("Lubrifil", Tool::Insert("frl"), ""),
                        ("Regulador", Tool::Insert("regulator"), ""),
                        ("Lubrificador", Tool::Insert("lubricator"), ""),
                    ],
                );
                strip_separator(ui);
                self.strip_tool(ui, "Curva/joelho num canto", Tool::Fitting, "");
                match Self::strip_actions(
                    ui,
                    &[("Curvas lentas em todos os cantos", Glyph::Bends), ("Joelhos de 90° em todos os cantos", Glyph::Elbows)],
                ) {
                    Some(0) => self.set_all_fittings(geom::BEND),
                    Some(1) => self.set_all_fittings(geom::ELBOW),
                    _ => {}
                }
            }
            Group::Annotate => {
                if all {
                    self.strip_tools_of(ui, &[("Texto", Tool::Text, "T"), ("Cota", Tool::Dimension, "D")]);
                } else {
                    self.strip_tools_of(ui, &[("Texto", Tool::Text, "T"), ("Cota", Tool::Dimension, "D"), ("Linha auxiliar", Tool::Line, "")]);
                }
            }
            Group::Tools => {
                self.strip_tool(ui, "Medir", Tool::Measure, "Ctrl+M");
                strip_separator(ui);
                match Self::strip_actions(
                    ui,
                    &[("Desfazer (Ctrl+Z)", Glyph::Undo), ("Refazer (Ctrl+Y)", Glyph::Redo), ("Selecionar tudo (Ctrl+A)", Glyph::SelectAll)],
                ) {
                    Some(0) => self.undo(),
                    Some(1) => self.redo(),
                    Some(2) => self.select_all(),
                    _ => {}
                }
                strip_separator(ui);
                match Self::strip_actions(ui, &[("Registro de eventos", Glyph::Log), ("Abrir a pasta de registros", Glyph::Folder)]) {
                    Some(0) => self.log_open = true,
                    Some(1) => {
                        logs::open_folder(&logs::folder());
                    }
                    _ => {}
                }
            }
            Group::View => {
                for (label, tip, flag) in [
                    ("Grade", "Mostrar a grade (F7)", &mut self.grid_visible),
                    ("Orto", "Ortogonal (F8)", &mut self.ortho),
                    ("Encaixe", "Encaixe nos objetos (F9)", &mut self.snap),
                    ("Na grade", "Prender os pontos à grade (Shift+F9)", &mut self.grid_snap),
                ] {
                    let text = RichText::new(label).size(12.5).color(if *flag { theme::ACCENT } else { theme::TEXT_MUTED });
                    if ui.add(egui::Button::new(text).frame(false)).on_hover_text(tip).clicked() {
                        *flag = !*flag;
                    }
                    ui.add_space(4.0);
                }
                if let Some(mut step) = self.doc.as_ref().map(|d| d.project.grid_m()) {
                    ui.label(RichText::new("Passo").size(12.5).color(theme::TEXT_MUTED));
                    let r = ui.add(
                        egui::DragValue::new(&mut step)
                            .range(0.01..=100.0)
                            .speed(0.01)
                            .max_decimals(2)
                            .suffix(" m")
                            .custom_formatter(|v, _| fmt::short(v).replace('.', ","))
                            .custom_parser(|t| fmt::parse(t)),
                    );
                    if r.on_hover_text("Passo da grade (0,01 a 100 m)").changed() {
                        self.set_grid((step * 100.0).round() / 100.0);
                    }
                }
                strip_separator(ui);
                let factor = match Self::strip_actions(
                    ui,
                    &[("Ajustar o desenho à tela", Glyph::Fit), ("Aproximar (roda do mouse)", Glyph::ZoomIn), ("Afastar (roda do mouse)", Glyph::ZoomOut)],
                ) {
                    Some(0) => {
                        self.fit();
                        None
                    }
                    Some(1) => Some(1.25),
                    Some(2) => Some(0.8),
                    _ => None,
                };
                if let (Some(f), Some(d)) = (factor, self.doc.as_mut()) {
                    let r = d.canvas;
                    d.view.zoom_at(r, f, r.center());
                }
                strip_separator(ui);
                let text = RichText::new("Propriedades").size(12.5).color(if self.props_open { theme::ACCENT } else { theme::TEXT_MUTED });
                if ui.add(egui::Button::new(text).frame(false)).on_hover_text("Painel de propriedades (Ctrl+1)").clicked() {
                    self.props_open = !self.props_open;
                }
            }
        }
    }

    /// As ferramentas mais usadas sempre à vista e "Todas as ferramentas" para o resto.
    fn strip_essentials(&mut self, ui: &mut egui::Ui) {
        self.strip_tool(ui, "Selecionar", Tool::Select, "V");
        strip_separator(ui);
        self.strip_tools_of(ui, &[("Linha", Tool::Line, ""), ("Polilinha", Tool::Polyline, "PL"), ("Retângulo", Tool::Rect, "RECT"), ("Círculo", Tool::Circle, "CI")]);
        strip_separator(ui);
        self.strip_tools_of(ui, &[("Parede", Tool::Wall, "W"), ("Tronco", Tool::Pipe, "L"), ("Ramal", Tool::Branch, "R"), ("Válvula", Tool::Insert("valve"), ""), ("Consumo", Tool::Insert("consumer"), "")]);
        strip_separator(ui);
        self.strip_tools_of(ui, &[("Mover", Tool::Move, "M"), ("Copiar", Tool::Copy, "CO"), ("Girar", Tool::Rotate, "RO"), ("Aparar", Tool::Trim, "TR")]);
        strip_separator(ui);
        self.strip_tools_of(ui, &[("Texto", Tool::Text, "T"), ("Cota", Tool::Dimension, "D")]);
        strip_separator(ui);
        let r = ui.add(egui::Button::new(RichText::new("Todas as ferramentas").size(12.5).color(theme::TEXT_MUTED)).frame(false));
        egui::Popup::menu(&r).show(|ui| {
            ui.set_min_width(560.0);
            for g in Group::ALL {
                ui.label(RichText::new(g.name()).size(11.5).color(theme::TEXT_MUTED));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let before = self.tool;
                    self.strip_group(ui, g, true);
                    if self.tool != before {
                        ui.close();
                    }
                });
                ui.add_space(4.0);
            }
        });
        self.strip_params(ui);
    }

    /// Valores da ferramenta ativa, logo depois dos ícones.
    fn strip_params(&mut self, ui: &mut egui::Ui) {
        let m = &mut self.modify;
        let label = |ui: &mut egui::Ui, t: &str| {
            ui.label(RichText::new(t).size(12.5).color(theme::TEXT_MUTED));
        };
        match self.tool {
            Tool::Offset => {
                strip_separator(ui);
                label(ui, "Distância");
                ui.add(meters(&mut m.offset, 0.001));
            }
            Tool::Fillet => {
                strip_separator(ui);
                label(ui, "Raio");
                ui.add(meters(&mut m.fillet, 0.0));
            }
            Tool::Chamfer => {
                strip_separator(ui);
                label(ui, "Distância");
                ui.add(meters(&mut m.chamfer, 0.0));
            }
            Tool::Mirror => {
                strip_separator(ui);
                ui.checkbox(&mut m.keep_original, "Manter os originais");
            }
            Tool::PolarArray => {
                strip_separator(ui);
                label(ui, "Itens");
                ui.add(egui::DragValue::new(&mut m.polar_count).range(2..=500));
                label(ui, "Ângulo");
                ui.add(egui::DragValue::new(&mut m.polar_angle).range(-360.0..=360.0).suffix("°"));
            }
            _ => {}
        }
    }

    /// Quadros que abrem da direita da faixa (estão em ordem inversa por causa do layout da direita).
    fn strip_menus(&mut self, ui: &mut egui::Ui) {
        let title = |t: &str| RichText::new(t).size(12.5).color(theme::TEXT_MUTED);
        // Planta | Isométrica (em ordem inversa por causa do layout da direita).
        for (label, iso, tip) in [
            ("Isométrica", true, "Vista isométrica da rede, com a planta embaixo (ISO)"),
            ("Planta", false, "Voltar à planta para desenhar"),
        ] {
            let on = self.iso == iso;
            let text = RichText::new(label).size(12.5).color(if on { theme::ACCENT } else { theme::TEXT_MUTED });
            if ui.add(egui::Button::new(text).frame(false)).on_hover_text(tip).clicked() && !on {
                self.set_isometric(iso);
            }
        }
        strip_separator(ui);
        ui.menu_button(title("Camadas"), |ui| {
            ui.set_min_width(240.0);
            self.layers(ui);
        });
        ui.menu_button(title("Estilo"), |ui| {
            ui.set_min_width(240.0);
            self.style_controls(ui);
        });
        // Matriz retangular: aparece quando há algo selecionado para repetir.
        if self.doc.as_ref().is_some_and(|d| !d.selected.is_empty()) {
            ui.menu_button(title("Matriz"), |ui| {
                ui.set_min_width(240.0);
                ui.label(RichText::new("Matriz retangular da seleção").color(theme::TEXT_MUTED));
                egui::Grid::new("matriz_ret").num_columns(4).spacing([4.0, 4.0]).show(ui, |ui| {
                    let m = &mut self.modify;
                    ui.label("Linhas");
                    ui.add(egui::DragValue::new(&mut m.rows).range(1..=200));
                    ui.label("Colunas");
                    ui.add(egui::DragValue::new(&mut m.cols).range(1..=200));
                    ui.end_row();
                    ui.label("ΔX");
                    ui.add(egui::DragValue::new(&mut m.dx).speed(0.1).range(-1000.0..=1000.0).suffix(" m"));
                    ui.label("ΔY");
                    ui.add(egui::DragValue::new(&mut m.dy).speed(0.1).range(-1000.0..=1000.0).suffix(" m"));
                    ui.end_row();
                });
                ui.add_space(4.0);
                if ui.button("Criar matriz").on_hover_text("Também pelo comando: matriz linhas colunas dx dy").clicked() {
                    self.apply_array_rect();
                    ui.close();
                }
            });
        }
    }

    fn style_controls(&mut self, ui: &mut egui::Ui) {
        egui::Grid::new("estilo").num_columns(2).spacing([8.0, 4.0]).show(ui, |ui| {
            ui.label("Cor");
            let name = COLORS.iter().find(|(_, v)| *v == self.style.color).map(|(n, _)| *n).unwrap_or("Por camada");
            egui::ComboBox::from_id_salt("cor").selected_text(name).width(110.0).show_ui(ui, |ui| {
                for (n, v) in COLORS {
                    ui.selectable_value(&mut self.style.color, v.to_string(), n);
                }
            });
            ui.end_row();
            ui.label("Linha");
            let lt = LINETYPE_NAMES.iter().find(|(k, _)| *k == self.style.linetype).map(|(_, n)| *n).unwrap_or("Contínua");
            egui::ComboBox::from_id_salt("tipo").selected_text(lt).width(110.0).show_ui(ui, |ui| {
                for (k, n) in LINETYPE_NAMES {
                    ui.selectable_value(&mut self.style.linetype, k.to_string(), n);
                }
            });
            ui.end_row();
            ui.label("Espessura");
            let wt = weight_name(self.style.weight);
            egui::ComboBox::from_id_salt("espessura").selected_text(wt).width(110.0).show_ui(ui, |ui| {
                for w in WEIGHTS {
                    ui.selectable_value(&mut self.style.weight, w, weight_name(w));
                }
            });
            ui.end_row();
            ui.label("Parede");
            ui.add(egui::DragValue::new(&mut self.wall_thickness).range(0.01..=5.0).speed(0.01).suffix(" m").max_decimals(2).custom_formatter(|v, _| fmt::num(v, 2)).custom_parser(|t| fmt::parse(t.trim_end_matches('m').trim())));
            ui.end_row();
        });
    }

    fn layers(&mut self, ui: &mut egui::Ui) {
        let Some(d) = self.doc.as_mut() else {
            ui.label(RichText::new("Abra um projeto.").color(theme::TEXT_MUTED));
            return;
        };
        let visible = model::LAYERS.iter().filter(|(k, _)| d.visible.contains(*k)).count();
        ui.label(RichText::new(format!("{visible} de 6 visíveis")).color(theme::TEXT_MUTED).size(12.0));
        let locked = d.locked();
        let mut lock_change = None;
        for (key, name) in model::LAYERS {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
                ui.painter().circle_filled(r.center(), 4.0, theme::layer_color(key));
                let mut on = d.visible.contains(key);
                if ui.checkbox(&mut on, name).changed() {
                    if on {
                        d.visible.insert(key.to_string());
                    } else {
                        d.visible.remove(key);
                    }
                    d.touched();
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let is_locked = locked.iter().any(|l| l == key);
                    let icon = if is_locked { Icon::Lock } else { Icon::Unlock };
                    let tip = if is_locked { "Desbloquear camada" } else { "Bloquear camada" };
                    if ui.add(IconButton(icon, true)).on_hover_text(tip).clicked() {
                        lock_change = Some((key, !is_locked));
                    }
                });
            });
        }
        if let Some((key, lock)) = lock_change {
            let before = d.project.clone();
            d.project.set_layer_locked(key, lock);
            d.selected.retain(|id| d.project.find(id).is_some_and(|e| e.layer != key || !lock));
            d.commit(if lock { "Bloquear camada" } else { "Desbloquear camada" }, before);
        }
        ui.horizontal(|ui| {
            if ui.button("Ligar todas").clicked() {
                d.visible = model::LAYERS.iter().map(|(k, _)| k.to_string()).collect();
                d.touched();
            }
            if ui.button("Só a rede").clicked() {
                d.visible = ["main", "branch", "equipment"].iter().map(|s| s.to_string()).collect();
                d.touched();
            }
        });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        ui.horizontal_centered(|ui| {
            if let Some(d) = &self.doc {
                ui.label(
                    RichText::new(format!("X {} m   Y {} m", fmt::num(d.cursor[0], 2), fmt::num(d.cursor[1], 2)))
                        .monospace()
                        .size(11.5)
                        .color(theme::TEXT_MUTED),
                );
                ui.separator();
            }
            let room = (ui.available_width() - 560.0).max(120.0);
            ui.scope(|ui| {
                ui.set_max_width(room);
                ui.add(egui::Label::new(RichText::new(&self.message).size(12.0).color(theme::TEXT)).truncate())
                    .on_hover_text(&self.message);
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let Some(d) = &self.doc else { return };
                ui.label(
                    RichText::new(format!("Passo {} m", fmt::num(d.project.grid_m(), 2))).size(11.5).color(theme::TEXT_MUTED),
                );
                for (label, flag) in [
                    ("Encaixe", &mut self.snap),
                    ("Na grade", &mut self.grid_snap),
                    ("Orto", &mut self.ortho),
                    ("Grade", &mut self.grid_visible),
                ] {
                    let text = RichText::new(label).size(11.5).color(if *flag { theme::ACCENT } else { theme::DISABLED });
                    if ui.add(egui::Button::new(text).frame(false)).clicked() {
                        *flag = !*flag;
                    }
                }
                ui.separator();
                let t = engineering::totals(&d.project);
                ui.label(
                    RichText::new(format!(
                        "Tronco {} m · Ramais {} m · Consumo {} m³/h",
                        fmt::num(t.main_m, 1),
                        fmt::num(t.branch_m, 1),
                        fmt::num(t.demand_m3h, 0)
                    ))
                    .size(11.5)
                    .color(theme::TEXT_MUTED),
                );
            });
        });
    }

    /// Tela de início em galeria de cards, igual à do EletroSim: "Novo projeto" e um card por projeto recente,
    /// com a miniatura da rede de ar. Os exemplos ficam em Menu › Ver exemplos.
    fn start_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        // Folga para a barra de rolagem não cobrir a última coluna.
        ui.set_max_width(ui.available_width() - 12.0);
        // Cabeçalho: logo, título, busca e "Abrir arquivo…".
        let logo = self.start_logo.get_or_insert_with(|| splash::logo_texture(&ctx)).clone();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 14.0;
            ui.add(egui::Image::new(&logo).fit_to_exact_size(vec2(40.0, 40.0)));
            ui.label(RichText::new("Seus projetos").size(24.0).strong().color(theme::TEXT));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let open = ui.add(
                    egui::Button::new(RichText::new("Abrir arquivo…").size(13.0))
                        .fill(theme::CARD)
                        .stroke(Stroke::new(1.0, theme::RIBBON_LINE))
                        .corner_radius(8.0)
                        .min_size(vec2(0.0, 36.0)),
                );
                if open.on_hover_text("Projetos .pnm e desenhos .dxf (Ctrl+O)").clicked() {
                    self.request(&ctx, Pending::Open);
                }
                egui::Frame::new()
                    .fill(theme::FIELD)
                    .stroke(Stroke::new(1.0, theme::RIBBON_LINE))
                    .corner_radius(8.0)
                    .inner_margin(Margin::symmetric(10, 8))
                    .show(ui, |ui| {
                        ui.set_width(278.0);
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            let (r, _) = ui.allocate_exact_size(vec2(15.0, 15.0), Sense::hover());
                            let c = r.center() - vec2(1.5, 1.5);
                            ui.painter().circle_stroke(c, 5.0, Stroke::new(1.6, theme::TEXT_MUTED));
                            ui.painter().line_segment([c + vec2(3.6, 3.6), c + vec2(7.0, 7.0)], Stroke::new(1.6, theme::TEXT_MUTED));
                            ui.add(
                                TextEdit::singleline(&mut self.recent_filter)
                                    .hint_text("Procurar projeto")
                                    .frame(egui::Frame::NONE)
                                    .desired_width(f32::INFINITY),
                            );
                        });
                    });
            });
        });
        ui.add_space(20.0);

        let filter = self.recent_filter.to_lowercase();
        let items: Vec<PathBuf> = self
            .recents
            .iter()
            .filter(|p| filter.is_empty() || p.file_name().is_some_and(|n| n.to_string_lossy().to_lowercase().contains(&filter)))
            .cloned()
            .collect();

        // Miniaturas: lidas em segundo plano uma vez por arquivo e refeitas quando o arquivo muda.
        while let Ok((p, t)) = self.thumbs_rx.try_recv() {
            self.thumbs_loading.remove(&p);
            self.thumbs.insert(p, t);
        }
        for p in &items {
            if self.thumbs_loading.contains(p) {
                continue;
            }
            let modified = std::fs::metadata(p).and_then(|m| m.modified()).ok();
            if modified.is_some() && self.thumbs.get(p).is_none_or(|t| t.modified != modified) {
                self.thumbs_loading.insert(p.clone());
                let (tx, path, c) = (self.thumbs_tx.clone(), p.clone(), ctx.clone());
                std::thread::spawn(move || {
                    let mini = thumb_of(&path);
                    let _ = tx.send((path, Thumb { modified, mini }));
                    c.request_repaint();
                });
            }
        }

        // Grade de 4 colunas (menos em janelas estreitas), cards de 196 px.
        const GAP: f32 = 18.0;
        const CARD_H: f32 = 196.0;
        let avail = ui.available_width();
        let cols = (((avail + GAP) / (210.0 + GAP)).floor() as usize).clamp(1, 4);
        let card_w = (avail - GAP * (cols as f32 - 1.0)) / cols as f32;
        let total = items.len() + 1;
        let mut open: Option<PathBuf> = None;
        let mut forget: Option<PathBuf> = None;
        for row in 0..total.div_ceil(cols) {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                for i in row * cols..((row + 1) * cols).min(total) {
                    let (rect, resp) = ui.allocate_exact_size(vec2(card_w, CARD_H), Sense::click());
                    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if i == 0 {
                        new_card(ui.painter(), rect, resp.hovered());
                        if resp.on_hover_text("Planta em branco, em metros (Ctrl+N)").clicked() {
                            self.request(&ctx, Pending::New);
                        }
                        continue;
                    }
                    let path = &items[i - 1];
                    let exists = path.exists();
                    let thumb = self.thumbs.get(path);
                    project_card(ui.painter(), rect, resp.hovered() && exists, path, thumb.map(|t| t.mini.as_ref()), thumb.and_then(|t| t.modified), exists);
                    let resp = resp.on_hover_text(path.to_string_lossy());
                    resp.context_menu(|ui| {
                        if ui.add_enabled(exists, egui::Button::new("Abrir")).clicked() {
                            open = Some(path.clone());
                            ui.close();
                        }
                        if ui.button("Tirar da lista").clicked() {
                            forget = Some(path.clone());
                            ui.close();
                        }
                    });
                    if resp.clicked() && exists {
                        open = Some(path.clone());
                    }
                }
            });
            ui.add_space(GAP);
        }
        if let Some(p) = open {
            self.request(&ctx, Pending::OpenPath(p));
        }
        if let Some(p) = forget {
            self.recents.retain(|r| *r != p);
            self.thumbs.remove(&p);
        }
        if items.is_empty() {
            let text = if self.recents.is_empty() {
                "Os projetos que você abrir ou salvar aparecem aqui. Para ver um exemplo pronto, use Menu › Ver exemplos."
            } else {
                "Nenhum projeto com esse nome."
            };
            ui.label(RichText::new(text).color(theme::TEXT_MUTED));
        }
    }

    // ------------------------------------------------------------------ desenho

    fn snap_point(&self, d: &Doc, raw: Point, base: Option<Point>, shift: bool) -> (Point, Option<(SnapMode, Point)>) {
        let rect = d.canvas;
        if self.snap {
            let tol = SNAP_PX as f64 / d.view.scale;
            let mut best: Option<(f64, SnapMode, Point)> = None;
            let mut near: Vec<&Element> = vec![];
            let consider = |mode: SnapMode, p: Point, best: &mut Option<(f64, SnapMode, Point)>| {
                let dd = model::dist(p, raw);
                if dd <= tol && best.as_ref().is_none_or(|(bd, _, _)| dd < *bd) {
                    *best = Some((dd, mode, p));
                }
            };
            for e in d.project.elements.iter().filter(|e| d.visible.contains(&e.layer)) {
                let b = geom::bounds(e);
                if raw[0] < b[0] - tol || raw[0] > b[2] + tol || raw[1] < b[1] - tol || raw[1] > b[3] + tol {
                    continue;
                }
                for (mode, p) in geom::snap_points(e) {
                    consider(mode, p, &mut best);
                }
                if e.points.len() > 1 && near.len() < 40 {
                    near.push(e);
                }
            }
            // Interseção entre objetos perto do cursor e perpendicular a partir do ponto anterior.
            if best.is_none() {
                for (i, a) in near.iter().enumerate() {
                    for b in &near[i + 1..] {
                        for p in edit_ops::intersections(a, b) {
                            consider(SnapMode::Intersection, p, &mut best);
                        }
                    }
                    if let Some(from) = base {
                        for p in edit_ops::perpendicular_feet(a, from) {
                            if model::dist(p, from) > 1e-6 {
                                consider(SnapMode::Perpendicular, p, &mut best);
                            }
                        }
                    }
                }
            }
            if let Some((_, mode, p)) = best {
                return (p, Some((mode, p)));
            }
        }
        let _ = rect;
        let mut p = raw;
        if self.grid_snap {
            let g = d.project.grid_m();
            p = [(p[0] / g).round() * g, (p[1] / g).round() * g];
            p = [round_clean(p[0]), round_clean(p[1])];
        }
        let ortho = match self.tool {
            Tool::Line | Tool::Polyline => shift,
            t if t.is_box() || matches!(t, Tool::Circle | Tool::Arc | Tool::Measure) => false,
            _ => self.ortho != shift,
        };
        if let (Some(b), true) = (base, ortho) {
            if (p[0] - b[0]).abs() >= (p[1] - b[1]).abs() {
                p[1] = b[1];
            } else {
                p[0] = b[0];
            }
        }
        (p, None)
    }

    fn hit(&self, painter: &egui::Painter, d: &Doc, s: Pos2) -> Option<String> {
        let locked = d.locked();
        let mut best: Option<(f32, &str)> = None;
        // Os de cima primeiro: equipamentos e anotações antes de linhas e paredes.
        for e in d.project.elements.iter().rev() {
            if !d.selectable(e, &locked) {
                continue;
            }
            let dist = render::screen_distance(painter, &d.view, d.canvas, e, s);
            if dist <= HIT_PX {
                let priority = if e.points.len() == 1 { dist - 4.0 } else { dist };
                if best.is_none_or(|(b, _)| priority < b) {
                    best = Some((priority, &e.id));
                }
            }
        }
        best.map(|(_, id)| id.to_string())
    }

    fn grip_at(&self, d: &Doc, s: Pos2) -> Option<(String, Grip)> {
        if d.selected.len() > 200 {
            return None;
        }
        for e in d.project.elements.iter().filter(|e| d.selected.contains(&e.id)) {
            for (g, p) in geom::grip_points(e) {
                if d.view.to_screen(d.canvas, p).distance(s) <= 7.0 {
                    return Some((e.id.clone(), g));
                }
            }
        }
        None
    }

    fn set_isometric(&mut self, on: bool) {
        self.iso = on && self.doc.is_some();
        if self.iso {
            self.iso_view = IsoView::default();
            if let Some(d) = self.doc.as_mut() {
                d.reset_tool_state();
            }
            self.tool = Tool::Select;
            self.set_message("Vista isométrica: roda do mouse aproxima, arrastar move, dois cliques enquadra. Planta volta a desenhar.");
        } else {
            self.set_message("Planta.");
        }
    }

    /// Vista isométrica: a planta embaixo, em traço discreto, e a rede inteira por cima com os símbolos.
    fn iso_canvas(&mut self, ui: &mut egui::Ui) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let Some(d) = self.doc.as_ref() else { return };
        let key = (d.rev, d.project.elements.len());
        if self.iso_cache.as_ref().is_none_or(|(k, _)| *k != key) {
            self.iso_cache = Some((key, isometric::build_scene(&d.project)));
        }
        let scene = &self.iso_cache.as_ref().unwrap().1;
        let Some(b) = scene.bounds() else {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Desenhe o tronco para ver a vista isométrica.", FontId::proportional(14.0), theme::TEXT_MUTED);
            return;
        };
        // Enquadramento: cabe na área com margem; roda do mouse e arrastar ajustam por cima disso.
        let (bw, bh) = ((b[2] - b[0]).max(1e-6) as f32, (b[3] - b[1]).max(1e-6) as f32);
        let base = ((rect.width() - 120.0) / bw).min((rect.height() - 120.0) / bh).max(0.01);
        let ctx = ui.ctx().clone();
        let (wheel, pinch) = ctx.input(|i| {
            let wheel: f32 = i
                .events
                .iter()
                .filter_map(|e| if let egui::Event::MouseWheel { delta, .. } = e { Some(delta.y) } else { None })
                .sum();
            (wheel, i.zoom_delta())
        });
        let center = rect.center() + self.iso_view.pan;
        let mid = vec2((b[0] + b[2]) as f32 / 2.0, (b[1] + b[3]) as f32 / 2.0);
        // Mesmo passo da planta: 15% por clique da roda.
        let factor = if wheel > 0.0 { 1.15 } else if wheel < 0.0 { 1.0 / 1.15 } else { pinch };
        if factor != 1.0 && resp.hovered() {
            if let Some(p) = resp.hover_pos() {
                let old = base * self.iso_view.zoom;
                let zoom = (self.iso_view.zoom * factor).clamp(0.2, 40.0);
                let new = base * zoom;
                // O ponto sob o cursor fica no lugar.
                let world = (p - center) / old;
                self.iso_view.pan = p - rect.center() - world * new;
                self.iso_view.zoom = zoom;
            }
        }
        if resp.dragged() {
            self.iso_view.pan += resp.drag_delta();
        }
        if resp.double_clicked() {
            self.iso_view = IsoView::default();
        }
        let s = base * self.iso_view.zoom;
        let center = rect.center() + self.iso_view.pan;
        let to = |v: isometric::V| center + (vec2(v[0] as f32, v[1] as f32) - mid) * s;

        let mut out: Vec<Shape> = vec![Shape::rect_filled(rect, 0.0, theme::BACKGROUND)];
        let main = theme::layer_color("main");
        let branch = theme::layer_color("branch");
        let floor = theme::WALL_SOLID.gamma_multiply(0.75);
        let style = |role: isometric::Role| -> (Color32, f32, Option<&'static [f32]>) {
            use isometric::Role::*;
            match role {
                Floor => (floor, 1.0, Some(&[7.0, 5.0])),
                Pad => (floor, 1.0, Some(&[4.0, 3.0])),
                Support => (floor, 1.0, None),
                Ground | Main => (main, 2.4, None),
                Branch => (branch, 1.7, None),
                Feed => (branch, 1.3, None),
            }
        };
        let order = [
            isometric::Role::Floor,
            isometric::Role::Pad,
            isometric::Role::Support,
            isometric::Role::Ground,
        ];
        let draw_role = |out: &mut Vec<Shape>, role: isometric::Role| {
            let (color, width, dash) = style(role);
            for (pts, r) in &scene.lines {
                if *r == role {
                    let p: Vec<Pos2> = pts.iter().map(|&q| to(q)).collect();
                    render::stroke_path(out, &p, color, width, dash);
                }
            }
        };
        for role in order {
            draw_role(&mut out, role);
        }
        let sym_color = theme::layer_color("equipment");
        for sy in scene.symbols.iter().filter(|s| s.ground) {
            render::symbol_scaled(&mut out, &sy.kind, to(sy.at), sym_color, sy.angle, false, 1.2, theme::BACKGROUND, 0.75);
        }
        for role in [isometric::Role::Main, isometric::Role::Branch, isometric::Role::Feed] {
            draw_role(&mut out, role);
        }
        for &e in &scene.elbows {
            out.push(Shape::circle_filled(to(e), 3.2, main));
        }
        for &dot in &scene.dots {
            out.push(Shape::circle_filled(to(dot), 2.6, main));
        }
        for sy in scene.symbols.iter().filter(|s| !s.ground) {
            render::symbol_scaled(&mut out, &sy.kind, to(sy.at), sym_color, sy.angle, false, 1.2, theme::BACKGROUND, 0.75);
        }
        painter.extend(out);
        // DN ao longo das linhas e nome de cada ponto de uso.
        for (at, angle, text, far) in &scene.tags {
            let galley = painter.layout_no_wrap(text.clone(), FontId::proportional(11.0), theme::TEXT_MUTED);
            let a = (*angle as f32).to_radians();
            let (dir, normal) = (vec2(a.cos(), a.sin()), vec2(a.sin(), -a.cos()));
            let gap = if *far { 17.0 } else { 4.0 };
            let pos = to(*at) - dir * galley.size().x / 2.0 + normal * (galley.size().y + gap);
            painter.add(egui::epaint::TextShape::new(pos, galley, theme::TEXT_MUTED).with_angle(a));
        }
        for (at, text) in &scene.texts {
            painter.text(to(*at) + vec2(-12.0, 0.0), egui::Align2::RIGHT_CENTER, text, FontId::proportional(11.0), theme::TEXT_MUTED);
        }
        painter.text(
            rect.left_top() + vec2(14.0, 12.0),
            egui::Align2::LEFT_TOP,
            "Vista isométrica · sem escala, alturas ampliadas",
            FontId::proportional(12.0),
            theme::TEXT_MUTED,
        );
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let (rect, resp) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        let tool = self.tool;
        let ctx = ui.ctx().clone();
        let (shift, wheel, zoom_delta) = ctx.input(|i| {
            let wheel: f32 = i
                .events
                .iter()
                .filter_map(|e| if let egui::Event::MouseWheel { delta, modifiers, .. } = e { (!modifiers.command).then_some(delta.y) } else { None })
                .sum();
            (i.modifiers.shift, wheel, i.zoom_delta())
        });
        let pointer = resp.hover_pos();
        {
            let Some(d) = self.doc.as_mut() else { return };
            d.canvas = rect;
            if d.fit_pending {
                let points: Vec<Point> =
                    d.project.elements.iter().filter(|e| d.visible.contains(&e.layer)).flat_map(|e| e.points.iter().copied()).collect();
                d.view.fit(rect.size(), points.iter());
                d.fit_pending = false;
            }
            if d.net_rev != d.rev {
                d.net = NetCache::build(&d.project, &d.visible);
                d.net_rev = d.rev;
            }
            // Zoom pela roda (15% por passo, centrado no cursor) e pelo gesto de pinça.
            if let Some(p) = pointer {
                if wheel != 0.0 {
                    d.view.zoom_at(rect, if wheel > 0.0 { 1.15 } else { 1.0 / 1.15 }, p);
                }
                if zoom_delta != 1.0 {
                    d.view.zoom_at(rect, zoom_delta as f64, p);
                }
            }
            if resp.dragged_by(egui::PointerButton::Middle) || (tool == Tool::Pan && resp.dragged_by(egui::PointerButton::Primary)) {
                let delta = resp.drag_delta();
                d.view.offset[0] += delta.x as f64;
                d.view.offset[1] += delta.y as f64;
            }
            d.pointer = pointer;
        }
        // Cursor no desenho, com encaixe e ortogonal.
        if let Some(p) = pointer {
            let d = self.doc.as_ref().unwrap();
            let raw = d.view.to_world(rect, p);
            let base = if tool == Tool::Polyline || tool == Tool::Arc { d.shape.last().copied() } else { d.start.or(d.base).or_else(|| d.shape.last().copied()) };
            let (snapped, hit) = self.snap_point(d, raw, base, shift);
            let hover = if matches!(tool, Tool::Select) && !matches!(d.drag, Some(Drag::Window { .. })) {
                self.hit(&painter, d, p)
            } else if tool.picks() && !(tool == Tool::Offset && d.pick.is_some()) {
                let filter: fn(&Element) -> bool =
                    if tool == Tool::Offset { |e| e.points.len() > 1 && e.kind != "dimension" } else { edit_ops::is_segment };
                pick_at(d, raw, filter)
            } else {
                None
            };
            let free = matches!(tool, Tool::Select | Tool::Pan) || tool.picks();
            let d = self.doc.as_mut().unwrap();
            d.cursor = if free { raw } else { snapped };
            d.snap_hit = if free { None } else { hit };
            d.hover = hover;
        } else if let Some(d) = self.doc.as_mut() {
            d.hover = None;
            d.snap_hit = None;
        }
        // Seleção, arraste e alças.
        if tool == Tool::Select {
            self.select_interaction(&painter, &resp, shift);
        } else if resp.clicked_by(egui::PointerButton::Primary) {
            let p = self.doc.as_ref().map(|d| d.cursor).unwrap_or([0.0, 0.0]);
            self.submit_point(p);
        }
        if resp.double_clicked() && tool == Tool::Polyline {
            self.finish_shape(false);
        }
        if resp.clicked_by(egui::PointerButton::Secondary) {
            if tool == Tool::Polyline && self.doc.as_ref().is_some_and(|d| d.shape.len() >= 2) {
                self.finish_shape(false);
            } else if self.doc.as_ref().is_some_and(|d| d.start.is_some() || d.base.is_some() || !d.shape.is_empty()) {
                if let Some(d) = self.doc.as_mut() {
                    d.reset_tool_state();
                }
            } else {
                self.set_tool(Tool::Select);
            }
        }
        // Desenho.
        let d = self.doc.as_ref().unwrap();
        let dragging = matches!(d.drag, Some(Drag::Move { .. } | Drag::Grip { .. }));
        let scene = Scene {
            project: &d.project,
            view: d.view,
            rect,
            visible: &d.visible,
            selected: &d.selected,
            hover: d.hover.as_deref(),
            grid_visible: self.grid_visible,
            net: &d.net,
            dragging,
        };
        render::draw(&painter, &scene);
        if tool == Tool::Select {
            let hot = pointer.and_then(|p| self.grip_at(d, p));
            render::grips(&painter, &scene, hot.as_ref().map(|(id, g)| (id.as_str(), *g)));
        }
        self.preview(&painter, d, rect, pointer);
        if pointer.is_some() {
            let icon = match tool {
                Tool::Pan => egui::CursorIcon::Grab,
                Tool::Select => egui::CursorIcon::Default,
                _ => egui::CursorIcon::Crosshair,
            };
            ctx.set_cursor_icon(icon);
        }
    }

    fn select_interaction(&mut self, painter: &egui::Painter, resp: &egui::Response, shift: bool) {
        let Some(pointer) = resp.interact_pointer_pos().or(resp.hover_pos()) else { return };
        if resp.drag_started_by(egui::PointerButton::Primary) {
            let d = self.doc.as_ref().unwrap();
            let start = resp.interact_pointer_pos().map(|p| p - resp.drag_delta()).unwrap_or(pointer);
            let drag = if let Some((id, grip)) = (!shift).then(|| self.grip_at(d, start)).flatten() {
                Some(Drag::Grip { id, grip, before: d.project.clone() })
            } else if let Some(id) = self.hit(painter, d, start) {
                let d = self.doc.as_mut().unwrap();
                if !d.selected.contains(&id) {
                    if !shift {
                        d.selected.clear();
                    }
                    d.selected.insert(id);
                }
                let origin = d.view.to_world(d.canvas, start);
                let (origin, _) = self.snap_point(self.doc.as_ref().unwrap(), origin, None, false);
                let d = self.doc.as_ref().unwrap();
                let locked = d.locked();
                let original = d
                    .project
                    .elements
                    .iter()
                    .filter(|e| d.selected.contains(&e.id) && !locked.contains(&e.layer))
                    .map(|e| (e.id.clone(), e.points.clone()))
                    .collect();
                Some(Drag::Move { origin, before: d.project.clone(), original })
            } else {
                Some(Drag::Window { start })
            };
            self.doc.as_mut().unwrap().drag = drag;
        }
        if resp.dragged_by(egui::PointerButton::Primary) {
            let raw = {
                let d = self.doc.as_ref().unwrap();
                d.view.to_world(d.canvas, pointer)
            };
            let base = match &self.doc.as_ref().unwrap().drag {
                Some(Drag::Move { origin, .. }) => Some(*origin),
                _ => None,
            };
            let (p, _) = self.snap_point(self.doc.as_ref().unwrap(), raw, base, shift);
            let d = self.doc.as_mut().unwrap();
            match &d.drag {
                Some(Drag::Move { origin, original, .. }) => {
                    let (dx, dy) = (p[0] - origin[0], p[1] - origin[1]);
                    let original = original.clone();
                    for e in d.project.elements.iter_mut() {
                        if let Some(pts) = original.get(&e.id) {
                            e.points = pts.iter().map(|q| [q[0] + dx, q[1] + dy]).collect();
                        }
                    }
                }
                Some(Drag::Grip { id, grip, .. }) => {
                    let (id, grip) = (id.clone(), *grip);
                    if let Some(e) = d.project.find(&id) {
                        if let Some(pts) = geom::move_grip(e, grip, p) {
                            if geom::valid(&e.kind, &pts) {
                                d.project.find_mut(&id).unwrap().points = pts;
                            }
                        }
                    }
                }
                _ => {}
            }
        }
        if resp.drag_stopped() {
            let d = self.doc.as_mut().unwrap();
            match d.drag.take() {
                Some(Drag::Move { before, .. }) => {
                    if before.elements != d.project.elements {
                        d.commit("Mover", before);
                        self.message = format!("{} objeto(s) movido(s).", d.selected.len());
                    }
                }
                Some(Drag::Grip { before, .. }) => {
                    if before.elements != d.project.elements {
                        d.commit("Editar pontos", before);
                    }
                }
                Some(Drag::Window { start }) => {
                    let a = d.view.to_world(d.canvas, start);
                    let b = d.view.to_world(d.canvas, pointer);
                    let crossing = pointer.x < start.x;
                    let (x0, x1) = (a[0].min(b[0]), a[0].max(b[0]));
                    let (y0, y1) = (a[1].min(b[1]), a[1].max(b[1]));
                    let locked = d.locked();
                    let found: Vec<String> = d
                        .project
                        .elements
                        .iter()
                        .filter(|e| d.selectable(e, &locked))
                        .filter(|e| {
                            let bb = geom::bounds(e);
                            if crossing {
                                bb[0] <= x1 && bb[2] >= x0 && bb[1] <= y1 && bb[3] >= y0
                            } else {
                                bb[0] >= x0 && bb[2] <= x1 && bb[1] >= y0 && bb[3] <= y1
                            }
                        })
                        .map(|e| e.id.clone())
                        .collect();
                    if !shift {
                        d.selected.clear();
                    }
                    d.selected.extend(found);
                    self.message = format!("{} objeto(s) selecionado(s).", d.selected.len());
                }
                _ => {}
            }
        }
        if resp.clicked_by(egui::PointerButton::Primary) {
            let id = self.hit(painter, self.doc.as_ref().unwrap(), pointer);
            let d = self.doc.as_mut().unwrap();
            match id {
                Some(id) if shift => {
                    if !d.selected.remove(&id) {
                        d.selected.insert(id);
                    }
                }
                Some(id) => {
                    d.selected = [id.clone()].into_iter().collect();
                    if let Some(e) = d.project.find(&id) {
                        self.message = geom::describe(e);
                    }
                }
                None if !shift => d.selected.clear(),
                None => {}
            }
        }
    }

    /// Prévias: trecho em andamento, caixa, círculo, componente fantasma, janela de seleção e marca de encaixe.
    fn preview(&self, painter: &egui::Painter, d: &Doc, rect: Rect, pointer: Option<Pos2>) {
        let to = |p: Point| d.view.to_screen(rect, p);
        let cur = to(d.cursor);
        let stroke = Stroke::new(1.2, theme::PREVIEW);
        if let Some(Drag::Window { start }) = &d.drag {
            if let Some(p) = pointer {
                let r = Rect::from_two_pos(*start, p);
                let crossing = p.x < start.x;
                let fill = if crossing { Color32::from_rgba_unmultiplied(98, 201, 124, 24) } else { Color32::from_rgba_unmultiplied(79, 211, 230, 24) };
                painter.rect_filled(r, 0.0, fill);
                let edge = if crossing { theme::SNAP_MARK } else { theme::TEE };
                if crossing {
                    let pts = [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom(), r.left_top()];
                    painter.extend(Shape::dashed_line(&pts, Stroke::new(1.0, edge), 6.0, 4.0));
                } else {
                    painter.rect_stroke(r, 0.0, Stroke::new(1.0, edge), egui::StrokeKind::Inside);
                }
            }
        }
        if pointer.is_none() {
            return;
        }
        match self.tool {
            Tool::Insert(kind) => {
                let rot = *d.insert_rotation.get(kind).unwrap_or(&0) as f64;
                let mut out = vec![];
                render::symbol(&mut out, kind, cur, theme::hex(0x9fb7cf), rot, false, 1.0, theme::BACKGROUND);
                painter.extend(out);
            }
            Tool::Polyline | Tool::Arc if !d.shape.is_empty() => {
                let mut pts: Vec<Pos2> = d.shape.iter().map(|p| to(*p)).collect();
                if self.tool == Tool::Arc && d.shape.len() == 2 {
                    if let Some(params) = geom::arc_params(&[d.shape[0], d.shape[1], d.cursor]) {
                        let arc = geom::sample_arc(params, 48);
                        painter.add(Shape::line(arc.iter().map(|p| to(*p)).collect(), stroke));
                    }
                }
                pts.push(cur);
                painter.add(Shape::line(pts, stroke));
            }
            t => {
                if let Some(s) = d.start.or(d.base) {
                    let a = to(s);
                    if t.is_box() {
                        painter.rect_stroke(Rect::from_two_pos(a, cur), 0.0, stroke, egui::StrokeKind::Middle);
                        if t == Tool::Ellipse {
                            painter.add(Shape::ellipse_stroke(Rect::from_two_pos(a, cur).center(), (cur - a).abs() / 2.0, stroke));
                        }
                    } else if t == Tool::Circle {
                        painter.circle_stroke(a, a.distance(cur), stroke);
                        painter.line_segment([a, cur], Stroke::new(1.0, theme::TEXT_MUTED));
                    } else if matches!(t, Tool::Move | Tool::Copy) {
                        painter.line_segment([a, cur], Stroke::new(1.0, theme::TEXT_MUTED));
                        let (dx, dy) = (d.cursor[0] - s[0], d.cursor[1] - s[1]);
                        for e in d.project.elements.iter().filter(|e| d.selected.contains(&e.id)).take(500) {
                            let pts: Vec<Pos2> = e.points.iter().map(|p| to([p[0] + dx, p[1] + dy])).collect();
                            if pts.len() == 1 {
                                painter.circle_stroke(pts[0], 8.0, stroke);
                            } else {
                                painter.add(Shape::line(pts, stroke));
                            }
                        }
                    } else {
                        let width = match t {
                            Tool::Pipe => 2.2,
                            Tool::Branch => 1.5,
                            _ => 1.2,
                        };
                        painter.line_segment([a, cur], Stroke::new(width, theme::PREVIEW));
                    }
                    // Comprimento do trecho em andamento.
                    let len = model::dist(s, d.cursor);
                    if len > 1e-6 {
                        let text = format!("{} m", fmt::num(len, 2));
                        let galley = painter.layout_no_wrap(text, FontId::proportional(11.0), theme::ACCENT_INK);
                        let r = Rect::from_min_size(cur + vec2(14.0, 10.0), galley.size()).expand2(vec2(5.0, 2.0));
                        painter.rect_filled(r, 4.0, theme::ACCENT);
                        painter.galley(r.min + vec2(5.0, 2.0), galley, theme::ACCENT_INK);
                    }
                }
            }
        }
        // Fantasma das ferramentas de modificação.
        let ghost_stroke = Stroke::new(1.2, theme::PREVIEW);
        let ghost = |elems: &[Element], stroke: Stroke| {
            for e in elems {
                if e.points.len() == 1 {
                    painter.circle_stroke(to(e.points[0]), 8.0, stroke);
                    continue;
                }
                for (pts, closed) in geom::outlines(e, Some(d.view.scale)) {
                    let mut v: Vec<Pos2> = pts.iter().map(|p| to(*p)).collect();
                    if closed && v.len() > 2 {
                        v.push(v[0]);
                    }
                    painter.add(Shape::line(v, stroke));
                }
            }
        };
        if let Some((id, _)) = &d.pick {
            if let Some(e) = d.project.find(id) {
                ghost(std::slice::from_ref(e), Stroke::new(2.4, theme::ACCENT));
                if self.tool == Tool::Offset {
                    if let Some(o) = edit_ops::offset(e, self.modify.offset, d.cursor) {
                        ghost(&[o], ghost_stroke);
                    }
                }
            }
        }
        if let (true, Some(b)) = (self.tool.transforms(), d.base) {
            let cur_w = d.cursor;
            if model::dist(b, cur_w) > 1e-9 {
                let mut out: Vec<Element> = d.project.elements.iter().filter(|e| d.selected.contains(&e.id)).take(400).cloned().collect();
                out.retain_mut(|e| match self.tool {
                    Tool::Rotate => edit_ops::rotate(e, b, (cur_w[1] - b[1]).atan2(cur_w[0] - b[0]).to_degrees()),
                    Tool::Mirror => edit_ops::mirror(e, b, cur_w),
                    _ => edit_ops::scale(e, b, model::dist(b, cur_w)),
                });
                ghost(&out, ghost_stroke);
            }
        }
        // Marca do encaixe (verde) com o nome do modo.
        if let Some((mode, p)) = d.snap_hit {
            let c = to(p);
            painter.rect_stroke(Rect::from_center_size(c, vec2(11.0, 11.0)), 0.0, Stroke::new(1.5, theme::SNAP_MARK), egui::StrokeKind::Middle);
            painter.text(c + vec2(10.0, -12.0), Align2::LEFT_BOTTOM, mode.name(), FontId::proportional(10.5), theme::SNAP_MARK);
        }
        // Cursor: anel na cor de destaque com mira curta, como no visual novo.
        if !matches!(self.tool, Tool::Select | Tool::Pan) {
            painter.circle_stroke(cur, 5.0, Stroke::new(1.3, theme::ACCENT));
            for v in [vec2(1.0, 0.0), vec2(-1.0, 0.0), vec2(0.0, 1.0), vec2(0.0, -1.0)] {
                painter.line_segment([cur + v * 8.0, cur + v * 14.0], Stroke::new(1.0, theme::ACCENT));
            }
        }
    }

    // ------------------------------------------------------------------ propriedades

    fn properties(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let Some(d) = self.doc.as_mut() else { return };
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Propriedades").size(15.0).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new("×").frame(false)).on_hover_text("Fechar (Ctrl+1)").clicked() {
                    self.props_open = false;
                }
            });
        });
        ui.separator();
        let ids: Vec<String> = d.project.elements.iter().filter(|e| d.selected.contains(&e.id)).map(|e| e.id.clone()).collect();
        if ids.len() != 1 {
            let mut by_kind: Vec<(String, usize)> = vec![];
            for id in &ids {
                let k = d.project.find(id).map(|e| model::kind_name(&e.kind)).unwrap_or("").to_string();
                match by_kind.iter_mut().find(|(n, _)| *n == k) {
                    Some((_, c)) => *c += 1,
                    None => by_kind.push((k, 1)),
                }
            }
            ui.label(format!("{} objetos selecionados", ids.len()));
            for (k, c) in by_kind {
                ui.label(RichText::new(format!("{c} × {k}")).color(theme::TEXT_MUTED));
            }
            return;
        }
        let id = ids[0].clone();
        let before = d.project.clone();
        let locked = d.locked();
        let Some(e) = d.project.find_mut(&id) else { return };
        let read_only = locked.contains(&e.layer);
        ui.label(RichText::new(model::kind_name(&e.kind)).color(theme::ACCENT).strong());
        ui.label(RichText::new(format!("Camada: {}", model::layer_name(&e.layer))).color(theme::TEXT_MUTED).size(12.0));
        if read_only {
            ui.label(RichText::new("Camada bloqueada: só leitura.").color(theme::OPEN_END));
        }
        let mut changed = false;
        ui.add_enabled_ui(!read_only, |ui| {
            egui::Grid::new("props").num_columns(2).spacing([8.0, 6.0]).show(ui, |ui| {
                let kind = e.kind.clone();
                ui.label(if kind == "text" { "Texto" } else { "Rótulo" });
                let mut label = e.label().to_string();
                if ui.add(TextEdit::singleline(&mut label).desired_width(150.0)).changed() {
                    e.props.insert("label".into(), Value::from(label));
                    changed = true;
                }
                ui.end_row();
                if matches!(kind.as_str(), "pipe" | "branch") {
                    ui.label("DN (pol)");
                    let mut nominal = e.str_prop("nominal").to_string();
                    egui::ComboBox::from_id_salt("dn").selected_text(format!("{nominal}\"")).width(150.0).show_ui(ui, |ui| {
                        for n in NOMINALS {
                            if ui.selectable_value(&mut nominal, n.to_string(), format!("{n}\"")).changed() {
                                changed = true;
                            }
                        }
                    });
                    e.props.insert("nominal".into(), Value::from(nominal));
                    ui.end_row();
                    ui.label("Material");
                    let mut material = e.str_prop("material").to_string();
                    if ui.add(TextEdit::singleline(&mut material).desired_width(150.0)).changed() {
                        e.props.insert("material".into(), Value::from(material));
                        changed = true;
                    }
                    ui.end_row();
                    changed |= num_field(ui, e, "Altura", "height_m", " m", 0.0..=1000.0);
                    changed |= num_field(ui, e, "Inclinação", "slope_percent", " %", 0.0..=100.0);
                    changed |= num_field(ui, e, "Vazão", "flow_m3h", " m³/h", 0.0..=1e6);
                    ui.label("Comprimento");
                    ui.label(format!("{} m", fmt::num(e.length_3d_m(), 2)));
                    ui.end_row();
                } else if kind == "consumer" {
                    changed |= num_field(ui, e, "Vazão", "flow_m3h", " m³/h", 0.0..=1e6);
                }
                if e.is_symbol() {
                    ui.label("Rotação");
                    ui.horizontal(|ui| {
                        ui.label(format!("{}°", fmt::short(e.rotation())));
                        if ui.small_button("+90°").clicked() {
                            let r = (e.rotation() + 90.0).rem_euclid(360.0);
                            e.props.insert("rotation".into(), Value::from(r.round() as i64));
                            changed = true;
                        }
                        let mut m = e.bool_prop("mirrored");
                        if ui.checkbox(&mut m, "Espelhar").changed() {
                            e.props.insert("mirrored".into(), Value::from(m));
                            changed = true;
                        }
                    });
                    ui.end_row();
                }
                if kind == "text" {
                    changed |= num_field(ui, e, "Altura (m)", "text_size", " m", 0.0..=50.0);
                    changed |= num_field(ui, e, "Rotação", "rotation", "°", -360.0..=360.0);
                }
                if kind == "wall" {
                    let mut t = geom::wall_thickness(e);
                    ui.label("Espessura");
                    if ui.add(egui::DragValue::new(&mut t).range(0.01..=5.0).speed(0.01).suffix(" m").max_decimals(2).custom_formatter(|v, _| fmt::num(v, 2)).custom_parser(|t| fmt::parse(t.trim_end_matches('m').trim()))).changed() {
                        e.props.insert("thickness_m".into(), Value::from(t));
                        changed = true;
                    }
                    ui.end_row();
                    let mut solid = e.str_prop("fill") == "solid";
                    ui.label("Preenchimento");
                    if ui.checkbox(&mut solid, "Sólido").changed() {
                        if solid {
                            e.props.insert("fill".into(), Value::from("solid"));
                        } else {
                            e.props.remove("fill");
                        }
                        changed = true;
                    }
                    ui.end_row();
                }
                if matches!(kind.as_str(), "line" | "room" | "rect" | "polyline" | "circle" | "arc" | "ellipse" | "wall") {
                    ui.label("Cor");
                    let mut color = e.str_prop("color").to_string();
                    let name = COLORS.iter().find(|(_, v)| *v == color).map(|(n, _)| n.to_string()).unwrap_or(color.clone());
                    egui::ComboBox::from_id_salt("pcor").selected_text(name).width(150.0).show_ui(ui, |ui| {
                        for (n, v) in COLORS {
                            changed |= ui.selectable_value(&mut color, v.to_string(), n).changed();
                        }
                    });
                    if color.is_empty() {
                        e.props.remove("color");
                    } else {
                        e.props.insert("color".into(), Value::from(color));
                    }
                    ui.end_row();
                    if kind != "wall" {
                        ui.label("Linha");
                        let mut lt = if e.str_prop("linetype").is_empty() { "continuous".to_string() } else { e.str_prop("linetype").to_string() };
                        let name = LINETYPE_NAMES.iter().find(|(k, _)| *k == lt).map(|(_, n)| *n).unwrap_or("Contínua");
                        egui::ComboBox::from_id_salt("plt").selected_text(name).width(150.0).show_ui(ui, |ui| {
                            for (k, n) in LINETYPE_NAMES {
                                changed |= ui.selectable_value(&mut lt, k.to_string(), n).changed();
                            }
                        });
                        if lt == "continuous" {
                            e.props.remove("linetype");
                        } else {
                            e.props.insert("linetype".into(), Value::from(lt));
                        }
                        ui.end_row();
                        ui.label("Espessura");
                        let mut w = e.num("lineweight").unwrap_or(0.0);
                        egui::ComboBox::from_id_salt("pw").selected_text(weight_name(w)).width(150.0).show_ui(ui, |ui| {
                            for v in WEIGHTS {
                                changed |= ui.selectable_value(&mut w, v, weight_name(v)).changed();
                            }
                        });
                        if w > 0.0 {
                            e.props.insert("lineweight".into(), Value::from(w));
                        } else {
                            e.props.remove("lineweight");
                        }
                        ui.end_row();
                    }
                    if matches!(kind.as_str(), "room" | "rect" | "circle" | "ellipse" | "polyline") {
                        ui.label("Hachura");
                        let mut h = e.str_prop("hatch").to_string();
                        let hn = |h: &str| match h {
                            "diagonal" => "Diagonal",
                            "cross" => "Cruzada",
                            "solid" => "Sólida",
                            _ => "Nenhuma",
                        };
                        egui::ComboBox::from_id_salt("ph").selected_text(hn(&h)).width(150.0).show_ui(ui, |ui| {
                            for v in ["", "diagonal", "cross", "solid"] {
                                changed |= ui.selectable_value(&mut h, v.to_string(), hn(v)).changed();
                            }
                        });
                        if h.is_empty() {
                            e.props.remove("hatch");
                        } else {
                            e.props.insert("hatch".into(), Value::from(h));
                        }
                        ui.end_row();
                    }
                }
                if kind == "line" {
                    let mut a = e.bool_prop("arrow");
                    ui.label("Seta");
                    if ui.checkbox(&mut a, "No fim").changed() {
                        if a {
                            e.props.insert("arrow".into(), Value::from(true));
                        } else {
                            e.props.remove("arrow");
                        }
                        changed = true;
                    }
                    ui.end_row();
                }
            });
        });
        ui.add_space(6.0);
        ui.label(RichText::new(geom::describe(e)).color(theme::TEXT_MUTED).size(12.0));
        if changed {
            if self.edit_before.is_none() {
                self.edit_before = Some(before);
            }
            d.dirty = true;
            d.touched();
        }
        // Um passo de desfazer por edição: fecha quando o campo perde o foco.
        if self.edit_before.is_some() && ctx.memory(|m| m.focused().is_none()) && !ctx.input(|i| i.pointer.any_down()) {
            let before = self.edit_before.take().unwrap();
            match Project::from_value(&d.project.to_value()) {
                Ok(_) => d.commit("Editar propriedades", before),
                Err(err) => {
                    d.project = before;
                    d.touched();
                    self.message = format!("Valor recusado: {err}");
                }
            }
        }
    }

    // ------------------------------------------------------------------ janelas

    fn log_window(&mut self, ctx: &egui::Context) {
        if !self.log_open {
            return;
        }
        let fresh = logs::snapshot(self.log_seen);
        if let Some(last) = fresh.last() {
            self.log_seen = last.index;
        }
        self.log_entries.extend(fresh);
        if self.log_entries.len() > 2000 {
            let n = self.log_entries.len() - 2000;
            self.log_entries.drain(..n);
        }
        let mut open = self.log_open;
        egui::Window::new("Registro de eventos").open(&mut open).default_size([760.0, 420.0]).show(ctx, |ui| {
            ui.horizontal(|ui| {
                let levels = [
                    (log::Level::Debug, "Tudo"),
                    (log::Level::Info, "Informações"),
                    (log::Level::Warn, "Avisos e erros"),
                    (log::Level::Error, "Só erros"),
                ];
                let cur = levels.iter().find(|(l, _)| *l == self.log_level).map(|(_, n)| *n).unwrap_or("Informações");
                egui::ComboBox::from_id_salt("nivel").selected_text(cur).show_ui(ui, |ui| {
                    for (l, n) in levels {
                        ui.selectable_value(&mut self.log_level, l, n);
                    }
                });
                ui.add(TextEdit::singleline(&mut self.log_search).hint_text("Procurar…").desired_width(180.0));
                let shown = logs::select(&self.log_entries, self.log_level, &self.log_search);
                if ui.button("Copiar").clicked() {
                    ctx.copy_text(logs::as_text(&shown));
                }
                if ui.button("Abrir pasta").clicked() {
                    logs::open_folder(&logs::folder());
                }
                let (total, errors) = logs::counts();
                ui.label(RichText::new(format!("{total} eventos · {errors} erros")).color(theme::TEXT_MUTED).size(12.0));
            });
            ui.label(RichText::new(logs::log_file().display().to_string()).color(theme::TEXT_MUTED).size(11.0));
            ui.separator();
            let shown = logs::select(&self.log_entries, self.log_level, &self.log_search);
            egui::ScrollArea::vertical().stick_to_bottom(true).auto_shrink([false, false]).show_rows(ui, 16.0, shown.len(), |ui, range| {
                for e in &shown[range] {
                    let color = match e.level {
                        log::Level::Error => theme::ERROR,
                        log::Level::Warn => theme::ACCENT,
                        log::Level::Info => theme::TEXT,
                        _ => theme::TEXT_MUTED,
                    };
                    ui.label(RichText::new(e.line()).monospace().size(11.5).color(color));
                }
            });
        });
        self.log_open = open;
    }

    fn toasts_ui(&mut self, ctx: &egui::Context) {
        for e in logs::take_toasts() {
            if !self.toasts.iter().any(|(t, _)| t.message == e.message) {
                self.toasts.push((e, Instant::now()));
            }
        }
        if self.toasts.len() > 4 {
            let n = self.toasts.len() - 4;
            self.toasts.drain(..n);
        }
        self.toasts.retain(|(_, t)| t.elapsed() < Duration::from_secs(12));
        let mut close = None;
        let mut open_log = false;
        for (i, (e, _)) in self.toasts.iter().enumerate().rev() {
            let n = self.toasts.len() - 1 - i;
            egui::Area::new(egui::Id::unique(("aviso", e.index)))
                .anchor(Align2::RIGHT_BOTTOM, [-16.0, -40.0 - n as f32 * 86.0])
                .order(egui::Order::Foreground)
                .show(ctx, |ui| {
                    egui::Frame::new()
                        .fill(theme::RIBBON)
                        .stroke(Stroke::new(1.0, theme::ERROR))
                        .corner_radius(6.0)
                        .inner_margin(Margin::same(10))
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            ui.horizontal(|ui| {
                                ui.label(RichText::new("Erro").strong().color(theme::ERROR));
                                ui.label(RichText::new(e.time.format("%H:%M:%S").to_string()).color(theme::TEXT_MUTED).size(11.0));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button("×").clicked() {
                                        close = Some(i);
                                    }
                                    if ui.small_button("Ver registro").clicked() {
                                        open_log = true;
                                        close = Some(i);
                                    }
                                });
                            });
                            let msg: String = e.message.chars().take(220).collect();
                            ui.label(msg);
                        });
                });
        }
        if let Some(i) = close {
            self.toasts.remove(i);
        }
        if open_log {
            self.log_open = true;
            self.log_level = log::Level::Warn;
        }
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(Duration::from_millis(500));
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(action) = self.confirm.clone() else { return };
        let mut choice = None;
        egui::Window::new("Salvar alterações?")
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                let title = self.doc.as_ref().map(|d| d.title()).unwrap_or_default();
                ui.label(format!("O projeto \"{title}\" tem alterações que ainda não foram salvas."));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.add(egui::Button::new(RichText::new("Salvar").color(theme::ACCENT_INK)).fill(theme::ACCENT)).clicked() {
                        choice = Some(0);
                    }
                    if ui.button("Descartar").clicked() {
                        choice = Some(1);
                    }
                    if ui.button("Cancelar").clicked() {
                        choice = Some(2);
                    }
                });
            });
        match choice {
            Some(0) => {
                self.confirm = None;
                if self.save(false) {
                    self.run_pending(ctx, action);
                }
            }
            Some(1) => {
                self.confirm = None;
                if let Some(d) = self.doc.as_mut() {
                    d.dirty = false;
                }
                self.run_pending(ctx, action);
            }
            Some(_) => self.confirm = None,
            None => {}
        }
    }

    // ------------------------------------------------------------------ atualização

    fn update_banner_visible(&self) -> bool {
        if self.updater.dismissed {
            return false;
        }
        match self.updater.state() {
            update::State::Idle => false,
            update::State::Checking | update::State::UpToDate | update::State::Failed(_) => self.updater.manual,
            _ => true,
        }
    }

    fn update_banner(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal_centered(|ui| {
            let (dot, _) = ui.allocate_exact_size(vec2(10.0, 10.0), Sense::hover());
            ui.painter().circle_filled(dot.center(), 4.0, theme::ACCENT);
            match self.updater.state() {
                update::State::Checking => {
                    ui.spinner();
                    ui.label("Procurando atualizações…");
                }
                update::State::UpToDate => {
                    ui.label(format!("Você já tem a versão mais recente ({}).", env!("CARGO_PKG_VERSION")));
                    if ui.button("Fechar").clicked() {
                        self.updater.reset();
                    }
                }
                update::State::Failed(e) => {
                    ui.label(format!("Não foi possível atualizar: {e}"));
                    if ui.button("Fechar").clicked() {
                        self.updater.reset();
                    }
                }
                update::State::Available(r) => {
                    ui.label(RichText::new(format!("PneumaCAD {} disponível", r.version)).strong());
                    ui.label(RichText::new(format!("(você tem a {})", env!("CARGO_PKG_VERSION"))).color(theme::TEXT_MUTED));
                    if cfg!(windows) {
                        if ui.button("Atualizar e reiniciar").clicked() {
                            let c = ctx.clone();
                            self.updater.download(r.clone(), move || c.request_repaint());
                        }
                    }
                    if !r.page.is_empty() && ui.button("Novidades").clicked() {
                        ctx.open_url(egui::OpenUrl::new_tab(r.page.clone()));
                    }
                    if ui.button("Depois").clicked() {
                        self.updater.dismissed = true;
                    }
                }
                update::State::Downloading { done, total } => {
                    ui.spinner();
                    let pct = if total > 0 { done as f32 / total as f32 } else { 0.0 };
                    ui.label("Baixando a atualização…");
                    ui.add(egui::ProgressBar::new(pct).desired_width(180.0).show_percentage());
                }
                update::State::Ready(path) => {
                    ui.label("Atualização baixada. O PneumaCAD vai fechar, instalar e abrir de novo.");
                    if ui.button("Instalar agora").clicked() {
                        self.request(&ctx, Pending::Update(path));
                    }
                    if ui.button("Depois").clicked() {
                        self.updater.dismissed = true;
                    }
                }
                update::State::Idle => {}
            }
        });
    }

    fn help_window(&mut self, ctx: &egui::Context) {
        let mut open = self.help_open;
        egui::Window::new("Atalhos e comandos").open(&mut open).default_size([560.0, 480.0]).show(ctx, |ui| {
            egui::ScrollArea::vertical().show(ui, |ui| {
                egui::Grid::new("atalhos").num_columns(2).striped(true).spacing([16.0, 4.0]).show(ui, |ui| {
                    for (k, v) in [
                        ("V · H", "Selecionar · mover vista"),
                        ("W · B", "Parede · ambiente"),
                        ("L · R", "Tronco (linha principal) · ramal"),
                        ("D · T", "Cota · texto"),
                        ("M · Ctrl+M", "Mover · medir"),
                        ("Espaço", "Gira 90° o componente a inserir (ou a seleção)"),
                        ("Enter", "Termina a polilinha / encerra o trecho / repete o comando"),
                        ("Esc · botão direito", "Cancela a etapa e volta a Selecionar"),
                        ("Delete", "Apaga a seleção"),
                        ("Ctrl+Z · Ctrl+Y", "Desfazer · refazer"),
                        ("Ctrl+A", "Seleciona tudo o que está visível"),
                        ("Ctrl+L", "Caixa de comando"),
                        ("Ctrl+1", "Mostra ou esconde as propriedades"),
                        ("F7 · F8 · F9", "Grade · ortogonal · encaixe nos objetos"),
                        ("Shift+F9", "Prender os pontos à grade (desligado: ponto livre)"),
                        ("Ctrl+N · O · S", "Novo · abrir · salvar (Shift: salvar como)"),
                        ("Roda · botão do meio", "Zoom no cursor · arrastar a vista"),
                        ("Encaixes", "Extremidade, meio, centro, quadrante, inserção, interseção e perpendicular"),
                        ("Abrir · Importar DXF", "Abre um DXF como projeto novo ou insere no aberto (menu principal)"),
                        ("PDF", "Exporta as folhas com carimbo: planta, isométrica e materiais (menu principal)"),
                        ("DIMENSIONAR · VERIFICAR", "Dimensionamento de um percurso · verificação da rede (menu principal)"),
                    ] {
                        ui.label(RichText::new(k).monospace().color(theme::ACCENT));
                        ui.label(v);
                        ui.end_row();
                    }
                });
                ui.add_space(10.0);
                ui.label(RichText::new("Na caixa de comando").strong());
                for line in [
                    "TRONCO 0 0 10 0 · RAMAL 2 0 2 5 · PAREDE 0 0 12 0",
                    "CIRCULO 10 10 3 · RETANGULO 0 0 4 3 · ARCO 0 0 2 2 4 0 · PL 0,0 5,0 5,3",
                    "TEXTO 2 3 Produção · VALVULA 18 10 90 (x, y e rotação)",
                    "MOVER 2 3 · COPIAR 0 5 · GIRAR 45 · APAGAR · TODOS",
                    "APARAR (TR) · ESTENDER (EX) · QUEBRAR (BR) · EXPLODIR (X)",
                    "DESLOCAR 0,5 (O) · CONCORDAR 0 (F) · CHANFRAR 0,3 (CHA)",
                    "ESPELHAR 0,0 0,10 (MI) · ESCALA 0 0 2 (SC) · GIRAR 5 5 30 (base e ângulo)",
                    "MATRIZ 2 3 5 4 (linhas, colunas, ΔX, ΔY) · MATRIZPOLAR 6 360 10 10 (itens, ângulo, centro)",
                    "PASSO 0,5 · Z E (enquadrar) · Z 2 · DESFAZER · REFAZER · SALVAR",
                    "CURVAS / JOELHOS: troca todos os cantos da tubulação",
                    "Durante um desenho: 2 3 (absoluto), @2,3 (relativo), @5<90 (distância e ângulo) ou só 5 (distância)",
                    "Tab completa o nome; ↑ e ↓ voltam aos comandos anteriores.",
                ] {
                    ui.label(RichText::new(line).monospace().size(12.0));
                }
            });
        });
        self.help_open = open;
    }

    fn crash_window(&mut self, ctx: &egui::Context) {
        let Some(path) = self.crash_notice.clone() else { return };
        let mut open = true;
        let mut done = false;
        egui::Window::new("O PneumaCAD fechou com erro da última vez")
            .min_width(460.0)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .open(&mut open)
            .show(ctx, |ui| {
                ui.label("Um relatório de falha foi gravado. Ele ajuda a corrigir o problema:");
                ui.label(RichText::new(path.display().to_string()).monospace().size(11.5).color(theme::TEXT_MUTED));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Abrir pasta").clicked() {
                        logs::open_folder(&logs::crash_folder());
                    }
                    if ui.button("Ver registro de eventos").clicked() {
                        self.log_open = true;
                        done = true;
                    }
                    if ui.button("Fechar").clicked() {
                        done = true;
                    }
                });
            });
        if !open || done {
            self.crash_notice = None;
        }
    }

    fn update_title(&self, ctx: &egui::Context) {
        let t = match (&self.doc, self.page) {
            (Some(d), Page::Drawing) => format!("{}{} — PneumaCAD", d.title(), if d.dirty { " •" } else { "" }),
            _ => "PneumaCAD".into(),
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Title(t));
    }

    fn handle_close(&mut self, ctx: &egui::Context) {
        if ctx.input(|i| i.viewport().close_requested()) && !self.allow_close && self.is_dirty() {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.confirm = Some(Pending::Quit);
        }
    }
}

impl eframe::App for PneumaApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        if self.splash.is_some() {
            self.splash_screen(ui);
            return;
        }
        resize_edges(&ctx);
        self.shortcuts(&ctx);
        self.handle_close(&ctx);
        self.update_title(&ctx);

        egui::Panel::top("cabecalho")
            .exact_size(48.0)
            .frame(egui::Frame::new().fill(theme::CHROME).inner_margin(Margin { left: 8, right: 0, top: 0, bottom: 0 }).stroke(Stroke::new(1.0, theme::RIBBON_LINE)))
            .show(ui, |ui| self.header(ui));
        if self.update_banner_visible() {
            egui::Panel::top("atualizacao")
                .exact_size(34.0)
                .frame(egui::Frame::new().fill(theme::RIBBON).inner_margin(Margin::symmetric(12, 4)).stroke(Stroke::new(1.0, theme::RIBBON_LINE)))
                .show(ui, |ui| self.update_banner(ui));
        }
        if self.page == Page::Drawing && self.doc.is_some() {
            egui::Panel::bottom("estado")
                .exact_size(26.0)
                .frame(egui::Frame::new().fill(theme::STATUS_BAR).inner_margin(Margin::symmetric(10, 2)))
                .show(ui, |ui| self.status_bar(ui));
            egui::Panel::top("faixa")
                .exact_size(42.0)
                .frame(egui::Frame::new().fill(theme::DRAWER).stroke(Stroke::new(1.0, theme::RIBBON_LINE)))
                .show(ui, |ui| self.strip(ui));
            let has_selection = self.doc.as_ref().is_some_and(|d| !d.selected.is_empty());
            if self.props_open && has_selection {
                egui::Panel::right("propriedades")
                    .default_size(270.0)
                    .resizable(true)
                    .frame(egui::Frame::new().fill(theme::DRAWER).inner_margin(Margin::symmetric(10, 4)))
                    .show(ui, |ui| {
                        egui::ScrollArea::vertical().show(ui, |ui| self.properties(ui));
                    });
            }
            egui::CentralPanel::default().frame(egui::Frame::new().fill(theme::BACKGROUND)).show(ui, |ui| if self.iso { self.iso_canvas(ui) } else { self.canvas(ui) });
        } else {
            egui::CentralPanel::default()
                .frame(egui::Frame::new().fill(theme::CHROME).inner_margin(Margin::symmetric(56, 32)))
                .show(ui, |ui| {
                    egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| self.start_page(ui));
                });
        }
        self.log_window(&ctx);
        self.help_window(&ctx);
        self.confirm_window(&ctx);
        self.dxf_window(&ctx);
        self.pdf_window(&ctx);
        self.calc_window(&ctx);
        self.checks_window(&ctx);
        self.crash_window(&ctx);
        self.toasts_ui(&ctx);
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        let list: Vec<String> = self.recents.iter().map(|p| p.to_string_lossy().to_string()).collect();
        storage.set_string(RECENTS_KEY, serde_json::to_string(&list).unwrap_or_default());
        storage.set_string(LAST_EXIT_KEY, chrono::Local::now().timestamp().to_string());
        storage.set_string(AUTO_UPDATE_KEY, if self.auto_update { "1" } else { "0" }.to_string());
        storage.set_string(LAST_CHECK_KEY, self.last_update_check.to_string());
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        log::info!(target: "pneumacad", "PneumaCAD fechado");
    }
}

// ---------------------------------------------------------------------- auxiliares


fn meters(v: &mut f64, min: f64) -> egui::DragValue<'_> {
    egui::DragValue::new(v).speed(0.05).range(min..=1000.0).suffix(" m").max_decimals(3)
}

/// Objeto mais perto do ponto (até 7 px na tela) que passa no filtro.
fn pick_at(d: &Doc, p: Point, filter: impl Fn(&Element) -> bool) -> Option<String> {
    let tol = HIT_PX as f64 / d.view.scale;
    let locked = d.locked();
    let mut best: Option<(f64, &str)> = None;
    for e in d.project.elements.iter().rev() {
        if !d.selectable(e, &locked) || !filter(e) {
            continue;
        }
        let b = geom::bounds(e);
        if p[0] < b[0] - tol || p[0] > b[2] + tol || p[1] < b[1] - tol || p[1] > b[3] + tol {
            continue;
        }
        let dd = geom::distance_to(e, p);
        if dd <= tol && best.is_none_or(|(bd, _)| dd < bd) {
            best = Some((dd, &e.id));
        }
    }
    best.map(|(_, id)| id.to_string())
}

/// Sem a moldura do Windows, a janela se redimensiona pelas bordas: perto delas o cursor
/// muda e o clique passa o arraste ao sistema. Maximizada, não há o que redimensionar.
fn resize_edges(ctx: &egui::Context) {
    use egui::{CursorIcon, ResizeDirection as D};
    const GRIP: f32 = 5.0;
    let (maximized, pos, pressed) =
        ctx.input(|i| (i.viewport().maximized.unwrap_or(false), i.pointer.hover_pos(), i.pointer.primary_pressed()));
    let Some(p) = pos else { return };
    if maximized {
        return;
    }
    let r = ctx.content_rect();
    let (l, rt, t, b) = (p.x - r.left() < GRIP, r.right() - p.x < GRIP, p.y - r.top() < GRIP, r.bottom() - p.y < GRIP);
    let dir = match (l, rt, t, b) {
        (true, _, true, _) => D::NorthWest,
        (_, true, true, _) => D::NorthEast,
        (true, _, _, true) => D::SouthWest,
        (_, true, _, true) => D::SouthEast,
        (true, ..) => D::West,
        (_, true, ..) => D::East,
        (_, _, true, _) => D::North,
        (.., true) => D::South,
        _ => return,
    };
    let cursor = match dir {
        D::North | D::South => CursorIcon::ResizeVertical,
        D::East | D::West => CursorIcon::ResizeHorizontal,
        D::NorthWest | D::SouthEast => CursorIcon::ResizeNwSe,
        D::NorthEast | D::SouthWest => CursorIcon::ResizeNeSw,
    };
    ctx.set_cursor_icon(cursor);
    if pressed {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

/// Logo e nome do app no começo da barra; o clique abre o menu principal.
struct BrandButton<'a> {
    logo: &'a egui::TextureHandle,
}

impl egui::Widget for BrandButton<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let galley = ui.painter().layout_no_wrap("PneumaCAD".into(), FontId::proportional(14.0), theme::TEXT);
        let size = vec2(galley.size().x + 44.0, 32.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, 6.0, theme::HOVER);
        }
        let icon = Rect::from_center_size(pos2(rect.left() + 17.0, rect.center().y), vec2(22.0, 22.0));
        p.image(self.logo.id(), icon, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        let color = if resp.hovered() { theme::TEXT } else { hex_mix(theme::TEXT, theme::TEXT_MUTED) };
        p.galley(pos2(rect.left() + 34.0, rect.center().y - galley.size().y / 2.0), galley, color);
        resp.on_hover_cursor(egui::CursorIcon::PointingHand)
    }
}

/// "?" num círculo, que abre a ajuda.
struct HelpButton;

impl egui::Widget for HelpButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(30.0, 30.0), Sense::click());
        let p = ui.painter();
        let c = rect.center();
        p.circle(c, 13.0, if resp.hovered() { theme::HOVER } else { theme::FIELD }, Stroke::new(1.0, theme::EDGE));
        p.text(c, egui::Align2::CENTER_CENTER, "?", FontId::proportional(13.0), if resp.hovered() { theme::TEXT } else { theme::TEXT_MUTED });
        resp
    }
}

#[derive(Clone, Copy, PartialEq)]
enum WindowAction {
    Minimize,
    Maximize,
    Restore,
    Close,
}

/// Botões da janela no canto direito, como os do Windows: largos, sem moldura; fechar fica vermelho.
struct WindowButton(WindowAction);

impl egui::Widget for WindowButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let h = ui.available_height().max(32.0);
        let (rect, resp) = ui.allocate_exact_size(vec2(46.0, h), Sense::click());
        let p = ui.painter();
        let close = self.0 == WindowAction::Close;
        if resp.hovered() {
            p.rect_filled(rect, 0.0, if close { Color32::from_rgb(0xc4, 0x2b, 0x1c) } else { theme::HOVER });
        }
        let ink = if resp.hovered() { Color32::WHITE } else { theme::TEXT };
        let s = Stroke::new(1.0, ink);
        let c = rect.center();
        match self.0 {
            WindowAction::Minimize => {
                p.hline(c.x - 5.0..=c.x + 5.0, c.y, s);
            }
            WindowAction::Maximize => {
                p.rect_stroke(Rect::from_center_size(c, vec2(10.0, 10.0)), 1.0, s, egui::StrokeKind::Middle);
            }
            WindowAction::Restore => {
                p.rect_stroke(Rect::from_center_size(c + vec2(-1.5, 1.5), vec2(8.0, 8.0)), 1.0, s, egui::StrokeKind::Middle);
                p.line(vec![c + vec2(-2.5, -2.5), c + vec2(-2.5, -4.5), c + vec2(5.5, -4.5), c + vec2(5.5, 3.5), c + vec2(3.5, 3.5)], s);
            }
            WindowAction::Close => {
                p.line_segment([c + vec2(-5.0, -5.0), c + vec2(5.0, 5.0)], s);
                p.line_segment([c + vec2(5.0, -5.0), c + vec2(-5.0, 5.0)], s);
            }
        }
        resp
    }
}

/// Nome do projeto aberto, com o ponto de "não salvo" e a setinha do menu.
struct TitleChip<'a> {
    title: &'a str,
    dirty: bool,
    active: bool,
}

impl egui::Widget for TitleChip<'_> {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let color = if self.active { theme::TEXT } else { theme::TEXT_MUTED };
        let galley = ui.painter().layout_no_wrap(self.title.to_string(), FontId::proportional(13.5), color);
        let extra = if self.dirty { 14.0 } else { 0.0 };
        let size = vec2(galley.size().x + 34.0 + extra, 28.0);
        let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(rect, 6.0, theme::HOVER);
        }
        let x = rect.left() + 9.0;
        p.galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley.clone(), color);
        let mut cx = x + galley.size().x + 8.0;
        if self.dirty {
            p.circle_filled(pos2(cx + 2.0, rect.center().y), 3.0, theme::ACCENT);
            cx += 12.0;
        }
        let c = pos2(cx + 4.0, rect.center().y);
        let s = Stroke::new(1.4, theme::TEXT_MUTED);
        p.line_segment([c + vec2(-3.5, -1.5), c + vec2(0.0, 2.0)], s);
        p.line_segment([c + vec2(0.0, 2.0), c + vec2(3.5, -1.5)], s);
        resp.on_hover_text(if self.active { "Salvar ou voltar ao Início" } else { "Voltar ao desenho" })
    }
}

/// Contorno de um retângulo de cantos arredondados, como polilinha fechada.
fn rounded_outline(rect: Rect, r: f32) -> Vec<Pos2> {
    let mut pts = vec![];
    for (c, a0) in [
        (rect.right_top() + vec2(-r, r), -90.0f32),
        (rect.right_bottom() + vec2(-r, -r), 0.0),
        (rect.left_bottom() + vec2(r, -r), 90.0),
        (rect.left_top() + vec2(r, r), 180.0),
    ] {
        for i in 0..=6 {
            let a = (a0 + 15.0 * i as f32).to_radians();
            pts.push(c + vec2(a.cos(), a.sin()) * r);
        }
    }
    pts.push(pts[0]);
    pts
}

/// Primeiro card da galeria: borda tracejada azul com "+" e "Novo projeto".
fn new_card(p: &egui::Painter, rect: Rect, hovered: bool) {
    if hovered {
        p.rect_filled(rect, 12.0, theme::ACCENT.gamma_multiply(0.08));
    }
    let ink = if hovered { theme::ACTIVE_EDGE } else { theme::ACCENT };
    p.extend(Shape::dashed_line(&rounded_outline(rect.shrink(1.0), 11.0), Stroke::new(2.0, ink), 7.0, 5.0));
    let c = rect.center() - vec2(0.0, 14.0);
    p.line_segment([c - vec2(0.0, 13.0), c + vec2(0.0, 13.0)], Stroke::new(2.2, ink));
    p.line_segment([c - vec2(13.0, 0.0), c + vec2(13.0, 0.0)], Stroke::new(2.2, ink));
    p.text(rect.center() + vec2(0.0, 22.0), Align2::CENTER_CENTER, "Novo projeto", FontId::proportional(15.0), ink);
}

/// Card de um projeto recente: miniatura sobre grade de pontos, nome, data e pasta.
fn project_card(
    p: &egui::Painter,
    rect: Rect,
    hovered: bool,
    path: &Path,
    // None enquanto a miniatura ainda está sendo lida.
    mini: Option<Option<&render::Mini>>,
    modified: Option<std::time::SystemTime>,
    exists: bool,
) {
    p.rect_filled(rect, 12.0, theme::RIBBON);
    let top = Rect::from_min_max(rect.min, pos2(rect.max.x, rect.min.y + 132.0));
    p.rect_filled(top, CornerRadius { nw: 12, ne: 12, sw: 0, se: 0 }, theme::BACKGROUND);
    // Grade de pontos de 12 px, como no fundo da área de desenho.
    let clip = p.with_clip_rect(top.shrink(1.0));
    let mut dots = vec![];
    let mut y = top.min.y + 6.0;
    while y < top.max.y {
        let mut x = top.min.x + 6.0;
        while x < top.max.x {
            dots.push(Shape::circle_filled(pos2(x, y), 0.9, theme::GRID_MAJOR));
            x += 12.0;
        }
        y += 12.0;
    }
    clip.extend(dots);
    match (exists, mini) {
        (true, None) => {}
        (true, Some(Some(m))) => {
            let mut out = vec![];
            render::draw_mini(&mut out, m, top.shrink2(vec2(8.0, 6.0)), theme::BACKGROUND);
            clip.extend(out);
        }
        (true, Some(None)) => {
            clip.text(top.center(), Align2::CENTER_CENTER, "Sem desenho", FontId::proportional(12.0), theme::OVERLAY_TEXT);
        }
        (false, _) => {
            clip.text(top.center(), Align2::CENTER_CENTER, "Arquivo não encontrado", FontId::proportional(12.0), theme::ERROR.gamma_multiply(0.85));
        }
    }
    p.line_segment([pos2(rect.min.x, top.max.y), pos2(rect.max.x, top.max.y)], Stroke::new(1.0, theme::RIBBON_LINE));
    p.rect_stroke(rect, 12.0, Stroke::new(1.0, if hovered { theme::ACCENT } else { theme::RIBBON_LINE }), egui::StrokeKind::Inside);
    let name = path.file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_default();
    let ext = path.extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
    let mut info = modified.map(when_text).unwrap_or_default();
    let folder = short_folder(path);
    if !folder.is_empty() {
        info = if info.is_empty() { folder } else { format!("{info} · {folder}") };
    }
    if ext == "dxf" {
        info = format!("DXF · {info}");
    }
    let text_clip = p.with_clip_rect(rect.shrink2(vec2(14.0, 0.0)));
    text_clip.text(pos2(rect.min.x + 14.0, top.max.y + 21.0), Align2::LEFT_CENTER, name, FontId::proportional(14.0), theme::TEXT);
    text_clip.text(pos2(rect.min.x + 14.0, top.max.y + 42.0), Align2::LEFT_CENTER, info, FontId::proportional(12.0), theme::TEXT_MUTED);
}

fn num_field(ui: &mut egui::Ui, e: &mut Element, label: &str, key: &str, suffix: &str, range: std::ops::RangeInclusive<f64>) -> bool {
    ui.label(label);
    let mut v = e.num(key).unwrap_or(0.0);
    let r = ui.add(egui::DragValue::new(&mut v).range(range).speed(0.1).suffix(suffix).max_decimals(3).custom_formatter(|v, _| fmt::short(v).replace('.', ",")).custom_parser(|t| fmt::parse(t)));
    ui.end_row();
    if r.changed() {
        e.props.insert(key.into(), Value::from(v));
        true
    } else {
        false
    }
}

fn weight_name(w: f64) -> String {
    if w <= 0.0 { "Por camada".into() } else { format!("{} mm", fmt::num(w, 2)) }
}

fn round_clean(v: f64) -> f64 {
    let r = (v * 1e9).round() / 1e9;
    if r == 0.0 { 0.0 } else { r }
}

fn sanitize_name(title: &str) -> String {
    let s: String = title.chars().map(|c| if "<>:\"/\\|?*".contains(c) { '-' } else { c }).collect();
    let s = s.trim().to_string();
    if s.is_empty() { "projeto".into() } else { s }
}

/// Relatório de falha mais novo que a última saída normal do programa.
fn newest_crash_after(last_exit: i64) -> Option<PathBuf> {
    let dir = logs::crash_folder();
    let mut best: Option<(std::time::SystemTime, PathBuf)> = None;
    for e in std::fs::read_dir(dir).ok()?.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !(name.starts_with("falha-") && name.ends_with(".txt")) {
            continue;
        }
        let Ok(modified) = e.metadata().and_then(|m| m.modified()) else { continue };
        if best.as_ref().is_none_or(|(t, _)| modified > *t) {
            best = Some((modified, e.path()));
        }
    }
    let (t, p) = best?;
    let secs = t.duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    (last_exit > 0 && secs > last_exit).then_some(p)
}

// ---------------------------------------------------------------------- ícones desenhados
// Desenhados com linhas (sem depender de fontes de ícones), para ficarem iguais no Windows e no Linux.

#[derive(Clone, Copy, PartialEq, Eq)]
enum Icon {
    Undo,
    Redo,
    Lock,
    Unlock,
    Open,
}

struct IconButton(Icon, bool);

impl egui::Widget for IconButton {
    fn ui(self, ui: &mut egui::Ui) -> egui::Response {
        let (rect, resp) = ui.allocate_exact_size(vec2(26.0, 26.0), if self.1 { Sense::click() } else { Sense::hover() });
        if self.1 && resp.hovered() {
            ui.painter().rect_filled(rect, 5.0, theme::HOVER);
        }
        let color = if !self.1 {
            theme::DISABLED
        } else if resp.hovered() {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        };
        paint_icon(ui.painter(), rect.center(), self.0, color);
        resp
    }
}

fn paint_icon(p: &egui::Painter, c: Pos2, icon: Icon, color: Color32) {
    let s = Stroke::new(1.6, color);
    let line = |a: Vec2, b: Vec2| p.line_segment([c + a, c + b], s);
    let poly = |pts: &[Vec2], closed: bool| {
        let pts: Vec<Pos2> = pts.iter().map(|v| c + *v).collect();
        if closed {
            p.add(Shape::closed_line(pts, s));
        } else {
            p.add(Shape::line(pts, s));
        }
    };
    let arc = |center: Vec2, r: f32, a0: f32, a1: f32| -> Vec<Vec2> {
        (0..=16).map(|i| {
            let a = a0 + (a1 - a0) * i as f32 / 16.0;
            center + vec2(a.cos(), a.sin()) * r
        }).collect()
    };
    match icon {
        Icon::Undo | Icon::Redo => {
            let flip = if icon == Icon::Undo { 1.0 } else { -1.0 };
            let pts: Vec<Vec2> = arc(vec2(0.0, 1.0), 6.0, -2.6, 1.6).into_iter().map(|v| vec2(v.x * flip, v.y)).collect();
            let head = pts[0];
            poly(&pts, false);
            line(head, head + vec2(0.5 * flip, -5.0));
            line(head, head + vec2(5.0 * flip, 0.5));
        }
        Icon::Lock | Icon::Unlock => {
            let s1 = Stroke::new(1.3, color);
            p.rect_stroke(Rect::from_center_size(c + vec2(0.0, 2.5), vec2(11.0, 8.0)), 1.5, s1, egui::StrokeKind::Middle);
            let shackle = if icon == Icon::Lock { arc(vec2(0.0, -2.0), 3.5, std::f32::consts::PI, 2.0 * std::f32::consts::PI) } else { arc(vec2(4.0, -2.0), 3.5, std::f32::consts::PI, 2.0 * std::f32::consts::PI) };
            let mut pts = vec![shackle[0] + vec2(0.0, 3.5)];
            pts.extend(shackle.iter().copied());
            if icon == Icon::Lock {
                pts.push(*shackle.last().unwrap() + vec2(0.0, 3.5));
            }
            p.add(Shape::line(pts.iter().map(|v| c + *v).collect(), s1));
        }
        Icon::Open => {
            poly(&[vec2(-9.0, 7.0), vec2(-9.0, -6.0), vec2(-3.0, -6.0), vec2(-1.0, -4.0), vec2(8.0, -4.0), vec2(8.0, 7.0)], true);
            line(vec2(-9.0, -1.0), vec2(8.0, -1.0));
        }
    }
}

// ---------------------------------------------------------------------- botões com ícone da gaveta

/// Ícones das ferramentas e ações da gaveta, desenhados em linhas numa caixa de ±10 px.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Glyph {
    Select,
    Wall,
    Line,
    Polyline,
    Circle,
    Arc,
    Rect,
    Ellipse,
    Room,
    Pipe,
    Branch,
    Text,
    Dimension,
    Move,
    Copy,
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
    Rotate90,
    Explode,
    Erase,
    Measure,
    Fitting,
    Bends,
    Elbows,
    Undo,
    Redo,
    SelectAll,
    Log,
    Folder,
    Fit,
    ZoomIn,
    ZoomOut,
}

fn tool_glyph(tool: Tool) -> Glyph {
    match tool {
        Tool::Select | Tool::Pan | Tool::Insert(_) => Glyph::Select,
        Tool::Wall => Glyph::Wall,
        Tool::Room => Glyph::Room,
        Tool::Pipe => Glyph::Pipe,
        Tool::Branch => Glyph::Branch,
        Tool::Line => Glyph::Line,
        Tool::Dimension => Glyph::Dimension,
        Tool::Text => Glyph::Text,
        Tool::Polyline => Glyph::Polyline,
        Tool::Circle => Glyph::Circle,
        Tool::Arc => Glyph::Arc,
        Tool::Rect => Glyph::Rect,
        Tool::Ellipse => Glyph::Ellipse,
        Tool::Move => Glyph::Move,
        Tool::Copy => Glyph::Copy,
        Tool::Measure => Glyph::Measure,
        Tool::Fitting => Glyph::Fitting,
        Tool::Rotate => Glyph::Rotate,
        Tool::Mirror => Glyph::Mirror,
        Tool::Scale => Glyph::Scale,
        Tool::Offset => Glyph::Offset,
        Tool::Trim => Glyph::Trim,
        Tool::Extend => Glyph::Extend,
        Tool::Fillet => Glyph::Fillet,
        Tool::Chamfer => Glyph::Chamfer,
        Tool::Break => Glyph::Break,
        Tool::PolarArray => Glyph::PolarArray,
    }
}

/// Caneta que desenha em coordenadas de ícone (±10) ampliadas por `k` em volta de `c`.
struct Pen<'a> {
    p: &'a egui::Painter,
    c: Pos2,
    k: f32,
    color: Color32,
    w: f32,
}

impl Pen<'_> {
    fn at(&self, x: f32, y: f32) -> Pos2 {
        self.c + vec2(x, y) * self.k
    }
    fn stroke(&self) -> Stroke {
        Stroke::new(self.w, self.color)
    }
    fn line(&self, a: (f32, f32), b: (f32, f32)) {
        self.p.line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], self.stroke());
    }
    fn line_with(&self, a: (f32, f32), b: (f32, f32), w: f32, color: Color32) {
        self.p.line_segment([self.at(a.0, a.1), self.at(b.0, b.1)], Stroke::new(w, color));
    }
    fn path(&self, pts: &[(f32, f32)], closed: bool) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.at(q.0, q.1)).collect();
        if closed {
            self.p.add(Shape::closed_line(v, self.stroke()));
        } else {
            self.p.add(Shape::line(v, self.stroke()));
        }
    }
    fn path_with(&self, pts: &[(f32, f32)], w: f32, color: Color32) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.at(q.0, q.1)).collect();
        self.p.add(Shape::line(v, Stroke::new(w, color)));
    }
    fn dashed(&self, pts: &[(f32, f32)]) {
        let v: Vec<Pos2> = pts.iter().map(|q| self.at(q.0, q.1)).collect();
        self.p.extend(Shape::dashed_line(&v, Stroke::new(self.w * 0.8, self.color), 2.2 * self.k, 1.8 * self.k));
    }
    fn rect(&self, x0: f32, y0: f32, x1: f32, y1: f32) {
        self.path(&[(x0, y0), (x1, y0), (x1, y1), (x0, y1)], true);
    }
    fn circle(&self, x: f32, y: f32, r: f32) {
        self.p.circle_stroke(self.at(x, y), r * self.k, self.stroke());
    }
    fn dot(&self, x: f32, y: f32, r: f32) {
        self.p.circle_filled(self.at(x, y), r * self.k, self.color);
    }
    fn arc(&self, cx: f32, cy: f32, r: f32, a0: f32, a1: f32) -> Vec<(f32, f32)> {
        (0..=20)
            .map(|i| {
                let a = a0 + (a1 - a0) * i as f32 / 20.0;
                (cx + a.cos() * r, cy + a.sin() * r)
            })
            .collect()
    }
    /// Ponta de seta cheia em `tip`, apontando na direção de `from` → `tip`.
    fn head(&self, from: (f32, f32), tip: (f32, f32), len: f32) {
        let d = vec2(tip.0 - from.0, tip.1 - from.1).normalized();
        let n = vec2(-d.y, d.x);
        let t = vec2(tip.0, tip.1);
        let b = t - d * len;
        let a = b + n * len * 0.45;
        let c = b - n * len * 0.45;
        self.p.add(Shape::convex_polygon(vec![self.at(t.x, t.y), self.at(a.x, a.y), self.at(c.x, c.y)], self.color, Stroke::NONE));
    }
    fn text(&self, x: f32, y: f32, t: &str, size: f32) {
        self.p.text(self.at(x, y), Align2::CENTER_CENTER, t, FontId::proportional(size * self.k), self.color);
    }
}

fn paint_glyph(p: &egui::Painter, c: Pos2, k: f32, g: Glyph, color: Color32) {
    use std::f32::consts::{FRAC_PI_2, PI};
    let pen = Pen { p, c, k, color, w: 1.5 };
    let main = theme::layer_color("main");
    let branch = theme::layer_color("branch");
    match g {
        Glyph::Select => {
            pen.path(&[(-4.0, -9.0), (-4.0, 6.0), (-0.5, 2.8), (2.2, 8.8), (4.8, 7.6), (2.1, 1.7), (6.8, 1.7)], true);
        }
        Glyph::Wall => {
            pen.path(&[(-10.0, -8.0), (8.0, -8.0), (8.0, 10.0)], false);
            pen.path(&[(-10.0, -3.0), (3.0, -3.0), (3.0, 10.0)], false);
            pen.line((-10.0, -8.0), (-10.0, -3.0));
            pen.line((3.0, 10.0), (8.0, 10.0));
            for x in [-8.0, -3.5] {
                pen.line_with((x, -3.0), (x + 4.0, -8.0), 1.0, color);
            }
            for y in [8.0, 3.5] {
                pen.line_with((3.0, y), (8.0, y - 4.0), 1.0, color);
            }
        }
        Glyph::Line => {
            pen.line((-8.0, 7.0), (8.0, -7.0));
            pen.dot(-8.0, 7.0, 2.0);
            pen.dot(8.0, -7.0, 2.0);
        }
        Glyph::Polyline => {
            let v = [(-9.0, 7.0), (-4.0, -5.0), (3.0, 4.0), (9.0, -7.0)];
            pen.path(&v, false);
            for q in v {
                pen.dot(q.0, q.1, 1.7);
            }
        }
        Glyph::Circle => {
            pen.circle(0.0, 0.0, 8.5);
            pen.dot(0.0, 0.0, 1.6);
            pen.line_with((0.0, 0.0), (6.0, -6.0), 1.0, color);
        }
        Glyph::Arc => {
            let a = pen.arc(0.0, 5.0, 9.5, PI + 0.25, 2.0 * PI - 0.25);
            pen.path(&a, false);
            pen.dot(a[0].0, a[0].1, 1.8);
            pen.dot(a[20].0, a[20].1, 1.8);
            pen.line_with((-1.5, 5.0), (1.5, 5.0), 1.0, color);
            pen.line_with((0.0, 3.5), (0.0, 6.5), 1.0, color);
        }
        Glyph::Rect => {
            pen.rect(-9.0, -6.5, 9.0, 6.5);
            pen.dot(-9.0, 6.5, 1.8);
            pen.dot(9.0, -6.5, 1.8);
        }
        Glyph::Ellipse => {
            let v: Vec<(f32, f32)> = (0..32).map(|i| {
                let a = i as f32 / 32.0 * 2.0 * PI;
                (a.cos() * 9.5, a.sin() * 5.5)
            }).collect();
            pen.path(&v, true);
            pen.dot(0.0, 0.0, 1.4);
        }
        Glyph::Room => {
            pen.path(&[(-9.0, -8.0), (9.0, -8.0), (9.0, 8.0), (-3.0, 8.0)], false);
            pen.path(&[(-9.0, 2.0), (-9.0, -8.0)], false);
            // porta: folha e giro
            pen.line_with((-9.0, 8.0), (-9.0, 2.0), 1.0, color);
            let a = pen.arc(-9.0, 8.0, 6.0, -FRAC_PI_2, 0.0);
            pen.dashed(&a);
            pen.text(2.0, 0.5, "m²", 8.5);
        }
        Glyph::Pipe => {
            pen.line_with((-10.0, 0.0), (10.0, 0.0), 3.2, main);
            pen.line_with((-6.0, -4.0), (-6.0, 4.0), 1.2, main);
            pen.line_with((6.0, -4.0), (6.0, 4.0), 1.2, main);
        }
        Glyph::Branch => {
            pen.line_with((-10.0, -5.0), (10.0, -5.0), 3.0, main);
            pen.path_with(&[(0.0, -5.0), (0.0, 9.0)], 2.0, branch);
            pen.p.circle_filled(pen.at(0.0, -5.0), 2.6 * k, branch);
            pen.p.circle_stroke(pen.at(0.0, 9.0), 1.8 * k, Stroke::new(1.4, branch));
        }
        Glyph::Text => {
            pen.text(0.0, 0.0, "Aa", 15.0);
        }
        Glyph::Dimension => {
            pen.line((-9.0, -8.0), (-9.0, 6.0));
            pen.line((9.0, -8.0), (9.0, 6.0));
            pen.line((-6.0, 2.0), (6.0, 2.0));
            pen.head((0.0, 2.0), (-9.0, 2.0), 4.0);
            pen.head((0.0, 2.0), (9.0, 2.0), 4.0);
            pen.text(0.0, -4.0, "2,5", 7.5);
        }
        Glyph::Move => {
            pen.line((-6.0, 0.0), (6.0, 0.0));
            pen.line((0.0, -6.0), (0.0, 6.0));
            for t in [(-10.0, 0.0), (10.0, 0.0), (0.0, -10.0), (0.0, 10.0)] {
                pen.head((0.0, 0.0), t, 4.5);
            }
        }
        Glyph::Copy => {
            pen.dashed(&[(-9.0, -9.0), (2.0, -9.0), (2.0, 2.0), (-9.0, 2.0), (-9.0, -9.0)]);
            pen.rect(-3.0, -3.0, 9.0, 9.0);
            pen.line_with((3.0, 0.5), (3.0, 5.5), 1.2, color);
            pen.line_with((0.5, 3.0), (5.5, 3.0), 1.2, color);
        }
        Glyph::Rotate => {
            let a = pen.arc(0.0, 0.0, 8.0, -PI * 0.85, PI * 0.55);
            pen.path(&a[..19], false);
            pen.head(a[17], a[20], 4.5);
            pen.dot(0.0, 0.0, 1.6);
        }
        Glyph::Mirror => {
            pen.dashed(&[(0.0, -10.0), (0.0, 10.0)]);
            pen.p.add(Shape::convex_polygon(
                vec![pen.at(-2.5, -6.0), pen.at(-2.5, 7.0), pen.at(-9.5, 7.0)],
                color.gamma_multiply(0.35),
                Stroke::new(1.5, color),
            ));
            pen.path(&[(2.5, -6.0), (2.5, 7.0), (9.5, 7.0)], true);
        }
        Glyph::Scale => {
            pen.dashed(&[(-9.0, -9.0), (9.0, -9.0), (9.0, 9.0), (-9.0, 9.0), (-9.0, -9.0)]);
            pen.rect(-9.0, 2.0, -2.0, 9.0);
            pen.line((-2.0, 2.0), (4.0, -4.0));
            pen.head((-2.0, 2.0), (7.0, -7.0), 4.5);
        }
        Glyph::Offset => {
            let a = pen.arc(9.0, 9.0, 17.0, PI, 1.5 * PI);
            let b = pen.arc(9.0, 9.0, 10.0, PI, 1.5 * PI);
            pen.path(&a, false);
            pen.dashed(&b);
            pen.head((-2.4, -2.4), (2.0, 2.0), 3.8);
        }
        Glyph::Trim => {
            pen.line((2.0, -10.0), (2.0, 10.0));
            pen.line((-10.0, 0.0), (2.0, 0.0));
            pen.dashed(&[(2.0, 0.0), (10.0, 0.0)]);
            pen.line_with((4.5, -7.5), (8.5, -3.5), 1.4, theme::ERROR);
            pen.line_with((8.5, -7.5), (4.5, -3.5), 1.4, theme::ERROR);
        }
        Glyph::Extend => {
            pen.line_with((8.0, -10.0), (8.0, 10.0), 2.2, color);
            pen.line((-10.0, 2.0), (-1.0, 2.0));
            pen.dashed(&[(-1.0, 2.0), (4.0, 2.0)]);
            pen.head((0.0, 2.0), (7.0, 2.0), 4.0);
        }
        Glyph::Fillet => {
            pen.dashed(&[(-8.0, -1.0), (-8.0, -8.0), (-1.0, -8.0)]);
            let mut v = vec![(-8.0, 9.0)];
            v.extend(pen.arc(-1.0, -1.0, 7.0, PI, 1.5 * PI));
            v.push((9.0, -8.0));
            pen.path(&v, false);
        }
        Glyph::Chamfer => {
            pen.dashed(&[(-8.0, -1.0), (-8.0, -8.0), (-1.0, -8.0)]);
            pen.path(&[(-8.0, 9.0), (-8.0, -1.0), (-1.0, -8.0), (9.0, -8.0)], false);
        }
        Glyph::Break => {
            pen.line((-10.0, 0.0), (-3.5, 0.0));
            pen.line((3.5, 0.0), (10.0, 0.0));
            pen.line_with((-3.5, -4.5), (-3.5, 4.5), 1.2, color);
            pen.line_with((3.5, -4.5), (3.5, 4.5), 1.2, color);
            pen.dot(-3.5, 0.0, 1.7);
            pen.dot(3.5, 0.0, 1.7);
        }
        Glyph::PolarArray => {
            let ring: Vec<(f32, f32)> = pen.arc(0.0, 0.0, 7.0, 0.0, 2.0 * PI);
            pen.dashed(&ring);
            for i in 0..6 {
                let a = i as f32 / 6.0 * 2.0 * PI - FRAC_PI_2;
                pen.p.circle_filled(pen.at(a.cos() * 7.0, a.sin() * 7.0), 2.3 * k, color);
            }
            pen.dot(0.0, 0.0, 1.3);
        }
        Glyph::Rotate90 => {
            let a = pen.arc(0.0, 0.0, 8.0, -PI, -FRAC_PI_2 + 0.1);
            pen.path(&a[..18], false);
            pen.head(a[16], a[20], 4.0);
            pen.path(&[(-8.0, 9.0), (-8.0, 2.0)], false);
            pen.text(3.0, 4.5, "90°", 7.5);
        }
        Glyph::Explode => {
            pen.line((-5.0, -9.5), (5.0, -9.5));
            pen.line((-5.0, 9.5), (5.0, 9.5));
            pen.line((-9.5, -5.0), (-9.5, 5.0));
            pen.line((9.5, -5.0), (9.5, 5.0));
            for (a, b) in [((-2.0, -2.0), (-5.5, -5.5)), ((2.0, -2.0), (5.5, -5.5)), ((-2.0, 2.0), (-5.5, 5.5)), ((2.0, 2.0), (5.5, 5.5))] {
                pen.line_with(a, b, 1.1, color);
            }
        }
        Glyph::Erase => {
            pen.line((-8.0, -6.0), (8.0, -6.0));
            pen.path(&[(-3.0, -6.0), (-3.0, -9.0), (3.0, -9.0), (3.0, -6.0)], false);
            pen.path(&[(-6.0, -6.0), (-5.0, 9.0), (5.0, 9.0), (6.0, -6.0)], false);
            pen.line_with((-2.0, -2.0), (-2.0, 6.0), 1.1, color);
            pen.line_with((2.0, -2.0), (2.0, 6.0), 1.1, color);
        }
        Glyph::Measure => {
            pen.rect(-10.0, -4.0, 10.0, 4.0);
            for i in 0..7 {
                let x = -7.5 + i as f32 * 2.5;
                let h = if i % 2 == 0 { 0.0 } else { -1.8 };
                pen.line_with((x, -4.0), (x, h), 1.0, color);
            }
        }
        Glyph::Fitting | Glyph::Bends => {
            let mut v = vec![(-10.0, -4.0), (-2.0, -4.0)];
            v.extend(pen.arc(-2.0, 4.0, 8.0, -FRAC_PI_2, 0.0));
            v.push((6.0, 10.0));
            pen.path_with(&v, 3.0, main);
            if g == Glyph::Bends {
                pen.text(-4.0, 6.0, "R", 8.0);
            }
        }
        Glyph::Elbows => {
            pen.path_with(&[(-10.0, -4.0), (6.0, -4.0), (6.0, 10.0)], 3.0, main);
            pen.p.rect_filled(Rect::from_center_size(pen.at(6.0, -4.0), vec2(6.0, 6.0) * k), 1.0, main);
            pen.text(-4.0, 6.0, "90", 7.5);
        }
        Glyph::Undo => paint_icon(p, c, Icon::Undo, color),
        Glyph::Redo => paint_icon(p, c, Icon::Redo, color),
        Glyph::SelectAll => {
            pen.dashed(&[(-10.0, -10.0), (10.0, -10.0), (10.0, 10.0), (-10.0, 10.0), (-10.0, -10.0)]);
            pen.circle(-3.0, -2.0, 4.0);
            pen.line((0.0, 6.0), (6.5, -5.0));
        }
        Glyph::Log => {
            pen.path(&[(-7.0, -9.0), (3.0, -9.0), (7.0, -5.0), (7.0, 9.0), (-7.0, 9.0)], true);
            for y in [-3.0, 1.0, 5.0] {
                pen.line_with((-4.0, y), (4.0, y), 1.1, color);
            }
        }
        Glyph::Folder => paint_icon(p, c, Icon::Open, color),
        Glyph::Fit => {
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                pen.path(&[(sx * 10.0, sy * 5.0), (sx * 10.0, sy * 10.0), (sx * 5.0, sy * 10.0)], false);
            }
            pen.rect(-4.5, -3.5, 4.5, 3.5);
        }
        Glyph::ZoomIn | Glyph::ZoomOut => {
            pen.circle(-2.0, -2.0, 6.5);
            pen.line_with((2.8, 2.8), (9.0, 9.0), 2.4, color);
            pen.line((-5.0, -2.0), (1.0, -2.0));
            if g == Glyph::ZoomIn {
                pen.line((-2.0, -5.0), (-2.0, 1.0));
            }
        }
    }
}

/// O que um botão da gaveta mostra: um ícone desenhado ou um símbolo ISO da biblioteca.
#[derive(Clone, Copy)]
enum Art {
    Glyph(Glyph),
    Symbol(&'static str),
}

fn paint_art(p: &egui::Painter, area: Rect, art: Art, color: Color32, background: Color32) {
    match art {
        Art::Glyph(g) => paint_glyph(p, area.center(), (area.height() / 24.0).clamp(0.8, 1.3), g, color),
        Art::Symbol(kind) => {
            // Encaixa o símbolo na área do botão, do mesmo jeito que aparece na planta.
            let b = symbols::symbol_bounds(kind, 0.0);
            let (w, h) = ((b[2] - b[0]).max(1.0) as f32, (b[3] - b[1]).max(1.0) as f32);
            let k = ((area.width() - 8.0) / w).min((area.height() - 4.0) / h).min(1.5);
            let mid = vec2((b[0] + b[2]) as f32 / 2.0, (b[1] + b[3]) as f32 / 2.0) * k;
            let mut out = Vec::new();
            render::symbol_scaled(&mut out, kind, area.center() - mid, color, 0.0, false, 1.3, background, k);
            p.extend(out);
        }
    }
}

/// Botão quadrado com o ícone em cima e o nome embaixo.
/// Botão da faixa: só o ícone, sem fundo nem borda; a ferramenta ativa fica azul.
fn strip_button(ui: &mut egui::Ui, art: Art, tip: &str, active: bool) -> egui::Response {
    let size = match art {
        Art::Symbol(_) => vec2(38.0, 34.0),
        Art::Glyph(_) => vec2(34.0, 34.0),
    };
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let ink = if active {
            theme::ACCENT
        } else if resp.hovered() {
            theme::TEXT
        } else {
            hex_mix(theme::TEXT, theme::TEXT_MUTED)
        };
        paint_art(ui.painter(), rect.shrink(3.0), art, ink, theme::DRAWER);
    }
    resp.on_hover_text(tip).on_hover_cursor(egui::CursorIcon::PointingHand)
}

fn strip_separator(ui: &mut egui::Ui) {
    let (rect, _) = ui.allocate_exact_size(vec2(13.0, 24.0), Sense::hover());
    ui.painter().vline(rect.center().x, rect.y_range(), Stroke::new(1.0, theme::RIBBON_LINE));
}

fn hex_mix(a: Color32, b: Color32) -> Color32 {
    Color32::from_rgb(
        ((a.r() as u16 + b.r() as u16) / 2) as u8,
        ((a.g() as u16 + b.g() as u16) / 2) as u8,
        ((a.b() as u16 + b.b() as u16) / 2) as u8,
    )
}

