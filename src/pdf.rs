//! PDF vetorial mínimo para as pranchas: linhas, polígonos, círculos e textos em Helvetica.
//!
//! Tudo em milímetros, com y para baixo (como no SVG das folhas da versão em Python). As fontes
//! são as padrão do PDF (Helvetica e Helvetica-Bold, codificação WinAnsi), que todo leitor tem e
//! que mantêm os acentos, a pesquisa e a cópia de texto. As larguras abaixo são as da Helvetica
//! (iguais às da Arial), para centralizar e alinhar textos à direita.
use flate2::{Compression, write::ZlibEncoder};
use std::fmt::Write as _;
use std::io::Write as _;

pub const PT_PER_MM: f64 = 72.0 / 25.4;

/// Largura de avanço (milésimos do corpo) dos caracteres 32 a 255 da WinAnsi.
mod widths {
pub const REGULAR: [u16; 224] = [278, 278, 355, 556, 556, 889, 667, 191, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 278, 278, 584, 584, 584, 556, 1015, 667, 667, 722, 722, 667, 611, 778, 722, 278, 500, 667, 556, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 278, 278, 278, 469, 556, 333, 556, 556, 500, 556, 556, 278, 556, 556, 222, 222, 500, 222, 833, 556, 556, 556, 556, 333, 500, 278, 556, 500, 722, 500, 500, 500, 334, 260, 334, 584, 750, 556, 0, 222, 556, 333, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0, 0, 222, 222, 333, 333, 350, 556, 1000, 333, 1000, 500, 333, 944, 0, 500, 667, 278, 333, 556, 556, 556, 556, 260, 556, 333, 737, 370, 556, 584, 0, 737, 552, 400, 549, 333, 333, 333, 576, 537, 333, 333, 333, 365, 556, 834, 834, 834, 611, 667, 667, 667, 667, 667, 667, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 500, 556, 556, 556, 556, 278, 278, 278, 278, 556, 556, 556, 556, 556, 556, 556, 549, 611, 556, 556, 556, 556, 500, 556, 500];
pub const BOLD: [u16; 224] = [278, 333, 474, 556, 556, 889, 722, 238, 333, 333, 389, 584, 278, 333, 278, 278, 556, 556, 556, 556, 556, 556, 556, 556, 556, 556, 333, 333, 584, 584, 584, 611, 975, 722, 722, 722, 722, 667, 611, 778, 722, 278, 556, 722, 611, 833, 722, 778, 667, 778, 722, 667, 611, 722, 667, 944, 667, 667, 611, 333, 278, 333, 584, 556, 333, 556, 611, 556, 611, 556, 333, 611, 611, 278, 278, 556, 278, 889, 611, 611, 611, 611, 389, 556, 333, 611, 556, 778, 556, 556, 500, 389, 280, 389, 584, 750, 556, 0, 278, 556, 500, 1000, 556, 556, 333, 1000, 667, 333, 1000, 0, 611, 0, 0, 278, 278, 500, 500, 350, 556, 1000, 333, 1000, 556, 333, 944, 0, 500, 667, 278, 333, 556, 556, 556, 556, 280, 556, 333, 737, 370, 556, 584, 0, 737, 552, 400, 549, 333, 333, 333, 576, 556, 333, 333, 333, 365, 556, 834, 834, 834, 611, 722, 722, 722, 722, 722, 722, 1000, 722, 667, 667, 667, 667, 278, 278, 278, 278, 722, 722, 778, 778, 778, 778, 778, 584, 778, 722, 722, 722, 722, 667, 667, 611, 556, 556, 556, 556, 556, 556, 889, 556, 556, 556, 556, 556, 278, 278, 278, 278, 611, 611, 611, 611, 611, 611, 611, 549, 611, 611, 611, 611, 611, 556, 611, 556];
}

pub type Rgb = [u8; 3];
pub const BLACK: Rgb = [0, 0, 0];
pub const WHITE: Rgb = [255, 255, 255];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Anchor {
    Start,
    Middle,
    End,
}

/// Caractere na codificação WinAnsi (cp1252); o que não existe nela vira um equivalente ou "?".
fn win_ansi(c: char) -> u8 {
    let u = c as u32;
    if (0x20..0x7f).contains(&u) || (0xa0..=0xff).contains(&u) {
        return u as u8;
    }
    match c {
        '€' => 0x80,
        '‚' => 0x82,
        'ƒ' => 0x83,
        '„' => 0x84,
        '…' => 0x85,
        '†' => 0x86,
        '‡' => 0x87,
        'ˆ' => 0x88,
        '‰' => 0x89,
        'Š' => 0x8a,
        '‹' => 0x8b,
        'Œ' => 0x8c,
        'Ž' => 0x8e,
        '‘' => 0x91,
        '’' => 0x92,
        '“' => 0x93,
        '”' => 0x94,
        '•' => 0x95,
        '–' => 0x96,
        '—' => 0x97,
        '˜' => 0x98,
        '™' => 0x99,
        'š' => 0x9a,
        '›' => 0x9b,
        'œ' => 0x9c,
        'ž' => 0x9e,
        'Ÿ' => 0x9f,
        '⌀' => 0xd8,
        '−' => b'-',
        '→' => b'>',
        '\t' => b' ',
        _ => b'?',
    }
}

/// Largura do texto em mm no corpo `size` (mm).
pub fn text_width(text: &str, size: f64, bold: bool) -> f64 {
    let table = if bold { &widths::BOLD } else { &widths::REGULAR };
    let units: u32 = text
        .chars()
        .map(|c| {
            let b = win_ansi(c);
            if b < 32 { 0 } else { table[(b - 32) as usize] as u32 }
        })
        .sum();
    units as f64 / 1000.0 * size
}

fn encode(text: &str) -> String {
    let mut s = String::with_capacity(text.len() + 2);
    s.push('(');
    for c in text.chars() {
        let b = win_ansi(c);
        match b {
            b'(' | b')' | b'\\' => {
                s.push('\\');
                s.push(b as char);
            }
            32..=126 => s.push(b as char),
            _ => {
                let _ = write!(s, "\\{b:03o}");
            }
        }
    }
    s.push(')');
    s
}

fn rgb(c: Rgb) -> String {
    format!("{:.3} {:.3} {:.3}", c[0] as f64 / 255.0, c[1] as f64 / 255.0, c[2] as f64 / 255.0)
}

/// Uma folha: o conteúdo é montado em mm (y para baixo) e convertido em pontos na gravação.
pub struct Page {
    pub width: f64,
    pub height: f64,
    ops: String,
}

/// Traço de linha.
#[derive(Clone, Copy)]
pub struct Pen<'a> {
    pub color: Rgb,
    pub width: f64,
    pub dash: Option<&'a [f64]>,
    /// Pontas e junções arredondadas (as linhas da rede); senão, retas.
    pub round: bool,
}

impl<'a> Pen<'a> {
    pub fn new(color: Rgb, width: f64) -> Self {
        Pen { color, width, dash: None, round: false }
    }
    pub fn round(mut self) -> Self {
        self.round = true;
        self
    }
    pub fn dash(mut self, dash: &'a [f64]) -> Self {
        self.dash = Some(dash);
        self
    }
}

impl Page {
    pub fn new(width: f64, height: f64) -> Self {
        let mut ops = String::new();
        // mm → pt, com a origem no canto superior esquerdo e y para baixo.
        let _ = writeln!(ops, "{PT_PER_MM:.6} 0 0 {:.6} 0 {:.4} cm", -PT_PER_MM, height * PT_PER_MM);
        Page { width, height, ops }
    }

    fn pen(&mut self, p: &Pen) {
        let _ = writeln!(self.ops, "{} RG {:.4} w {} J {} j", rgb(p.color), p.width.max(0.0), if p.round { 1 } else { 0 }, if p.round { 1 } else { 0 });
        match p.dash {
            Some(d) if !d.is_empty() => {
                let parts: Vec<String> = d.iter().map(|v| format!("{v:.4}")).collect();
                let _ = writeln!(self.ops, "[{}] 0 d", parts.join(" "));
            }
            _ => self.ops.push_str("[] 0 d\n"),
        }
    }

    fn path(&mut self, pts: &[[f64; 2]], close: bool) {
        for (i, p) in pts.iter().enumerate() {
            let _ = writeln!(self.ops, "{:.4} {:.4} {}", p[0], p[1], if i == 0 { "m" } else { "l" });
        }
        if close {
            self.ops.push_str("h\n");
        }
    }

    /// Linha aberta de vários pontos.
    pub fn polyline(&mut self, pts: &[[f64; 2]], pen: Pen) {
        if pts.len() < 2 {
            return;
        }
        self.pen(&pen);
        self.path(pts, false);
        self.ops.push_str("S\n");
    }

    pub fn line(&mut self, a: [f64; 2], b: [f64; 2], pen: Pen) {
        self.polyline(&[a, b], pen);
    }

    /// Polígono fechado com preenchimento e/ou contorno.
    pub fn polygon(&mut self, pts: &[[f64; 2]], fill: Option<Rgb>, stroke: Option<Pen>) {
        if pts.len() < 3 || (fill.is_none() && stroke.is_none()) {
            return;
        }
        if let Some(f) = fill {
            let _ = writeln!(self.ops, "{} rg", rgb(f));
        }
        if let Some(p) = &stroke {
            self.pen(p);
        }
        self.path(pts, true);
        self.ops.push_str(match (fill.is_some(), stroke.is_some()) {
            (true, true) => "B\n",
            (true, false) => "f\n",
            _ => "S\n",
        });
    }

    pub fn rect(&mut self, x: f64, y: f64, w: f64, h: f64, fill: Option<Rgb>, stroke: Option<Pen>) {
        self.polygon(&[[x, y], [x + w, y], [x + w, y + h], [x, y + h]], fill, stroke);
    }

    pub fn circle(&mut self, c: [f64; 2], r: f64, fill: Option<Rgb>, stroke: Option<Pen>) {
        if r <= 0.0 || (fill.is_none() && stroke.is_none()) {
            return;
        }
        if let Some(f) = fill {
            let _ = writeln!(self.ops, "{} rg", rgb(f));
        }
        if let Some(p) = &stroke {
            self.pen(p);
        }
        // Quatro curvas de Bézier.
        let k = 0.552_284_75 * r;
        let [x, y] = c;
        let _ = writeln!(self.ops, "{:.4} {:.4} m", x + r, y);
        let _ = writeln!(self.ops, "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c", x + r, y + k, x + k, y + r, x, y + r);
        let _ = writeln!(self.ops, "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c", x - k, y + r, x - r, y + k, x - r, y);
        let _ = writeln!(self.ops, "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c", x - r, y - k, x - k, y - r, x, y - r);
        let _ = writeln!(self.ops, "{:.4} {:.4} {:.4} {:.4} {:.4} {:.4} c", x + k, y - r, x + r, y - k, x + r, y);
        self.ops.push_str(match (fill.is_some(), stroke.is_some()) {
            (true, true) => "b\n",
            (true, false) => "f\n",
            _ => "s\n",
        });
    }

    /// Texto com a linha de base em (x, y). `angle` em graus no sentido da folha (horário).
    /// `halo`: contorno branco atrás das letras, para ler sobre as linhas do desenho.
    #[allow(clippy::too_many_arguments)]
    pub fn text(&mut self, x: f64, y: f64, text: &str, size: f64, anchor: Anchor, bold: bool, color: Rgb, angle: f64, halo: Option<f64>) {
        if text.trim().is_empty() || size <= 0.0 {
            return;
        }
        let w = text_width(text, size, bold);
        let dx = match anchor {
            Anchor::Start => 0.0,
            Anchor::Middle => -w / 2.0,
            Anchor::End => -w,
        };
        let (s, c) = angle.to_radians().sin_cos();
        // Linha de base girada e com o y desvirado para as letras ficarem em pé.
        let (ox, oy) = (x + dx * c, y + dx * s);
        let font = if bold { "F2" } else { "F1" };
        let body = encode(text);
        if let Some(hw) = halo {
            let _ = writeln!(
                self.ops,
                "q BT /{font} {size:.4} Tf 1 Tr {} RG {hw:.4} w 1 j {c:.6} {s:.6} {s:.6} {:.6} {ox:.4} {oy:.4} Tm {body} Tj ET Q",
                rgb(WHITE),
                -c
            );
        }
        let _ = writeln!(
            self.ops,
            "q BT /{font} {size:.4} Tf 0 Tr {} rg {c:.6} {s:.6} {s:.6} {:.6} {ox:.4} {oy:.4} Tm {body} Tj ET Q",
            rgb(color),
            -c
        );
    }

    /// Texto centrado verticalmente no ponto (como dominant-baseline="middle").
    #[allow(clippy::too_many_arguments)]
    pub fn text_mid(&mut self, x: f64, y: f64, text: &str, size: f64, anchor: Anchor, bold: bool, color: Rgb, angle: f64, halo: Option<f64>) {
        let (s, c) = angle.to_radians().sin_cos();
        let drop = size * 0.35;
        self.text(x - s * drop, y + c * drop, text, size, anchor, bold, color, angle, halo);
    }
}

/// Documento com várias folhas.
pub struct Document {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub pages: Vec<Page>,
}

fn pdf_string(text: &str) -> String {
    // Texto de metadados em UTF-16BE com BOM, que aceita qualquer caractere.
    let mut s = String::from("<FEFF");
    for unit in text.encode_utf16() {
        let _ = write!(s, "{unit:04X}");
    }
    s.push('>');
    s
}

impl Document {
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out: Vec<u8> = b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n".to_vec();
        let mut offsets: Vec<usize> = vec![];
        let n = self.pages.len();
        // 1 catálogo, 2 árvore de páginas, 3 e 4 fontes, 5 informações, depois página e conteúdo.
        let page_id = |i: usize| 6 + 2 * i;
        let mut objects: Vec<Vec<u8>> = vec![];
        objects.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
        let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", page_id(i))).collect();
        objects.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>".to_vec());
        objects.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>".to_vec());
        let date = chrono::Local::now().format("D:%Y%m%d%H%M%S").to_string();
        objects.push(
            format!(
                "<< /Title {} /Author {} /Subject {} /Creator (PneumaCAD) /Producer (PneumaCAD {}) /CreationDate ({date}) >>",
                pdf_string(&self.title),
                pdf_string(&self.author),
                pdf_string(&self.subject),
                env!("CARGO_PKG_VERSION")
            )
            .into_bytes(),
        );
        for (i, page) in self.pages.iter().enumerate() {
            objects.push(
                format!(
                    "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.3} {:.3}] /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {} 0 R >>",
                    page.width * PT_PER_MM,
                    page.height * PT_PER_MM,
                    page_id(i) + 1
                )
                .into_bytes(),
            );
            let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
            let _ = z.write_all(page.ops.as_bytes());
            let data = z.finish().unwrap_or_default();
            let mut obj = format!("<< /Length {} /Filter /FlateDecode >>\nstream\n", data.len()).into_bytes();
            obj.extend_from_slice(&data);
            obj.extend_from_slice(b"\nendstream");
            objects.push(obj);
        }
        for (i, obj) in objects.iter().enumerate() {
            offsets.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(obj);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let mut tail = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for o in &offsets {
            let _ = writeln!(tail, "{o:010} 00000 n ");
        }
        let _ = write!(tail, "trailer\n<< /Size {} /Root 1 0 R /Info 5 0 R >>\nstartxref\n{xref}\n%%EOF\n", objects.len() + 1);
        out.extend_from_slice(tail.as_bytes());
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths_match_helvetica() {
        assert!((text_width("A", 1000.0, false) - 667.0).abs() < 1e-9);
        assert!((text_width("ção", 10.0, false) - (5.0 + 5.56 + 5.56)).abs() < 1e-6);
        assert!(text_width("M", 10.0, true) > text_width("M", 10.0, false) - 1e-9);
    }

    #[test]
    fn accents_are_encoded_in_win_ansi() {
        assert_eq!(encode("Ação (1)"), "(A\\347\\343o \\(1\\))");
        assert_eq!(win_ansi('•'), 0x95);
        assert_eq!(win_ansi('·'), 0xb7);
        assert_eq!(win_ansi('³'), 0xb3);
    }

    #[test]
    fn document_has_one_page_per_sheet() {
        let mut p = Page::new(420.0, 297.0);
        p.rect(20.0, 10.0, 390.0, 277.0, None, Some(Pen::new(BLACK, 0.7)));
        p.text(30.0, 30.0, "Planta", 4.0, Anchor::Middle, true, BLACK, 0.0, None);
        let d = Document { title: "Teste".into(), author: String::new(), subject: String::new(), pages: vec![p, Page::new(420.0, 297.0)] };
        let bytes = d.to_bytes();
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("/Count 2"));
        assert!(text.trim_end().ends_with("%%EOF"));
    }
}
