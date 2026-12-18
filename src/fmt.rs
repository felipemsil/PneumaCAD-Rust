//! Números no formato brasileiro (vírgula decimal), como a versão em Python.

/// `places` casas decimais, com vírgula.
pub fn num(v: f64, places: usize) -> String {
    let v = if v == 0.0 { 0.0 } else { v }; // evita "-0,00"
    format!("{v:.places$}").replace('.', ",")
}

/// Formato curto, sem zeros à direita (como o `:g` do Python): 0,5 · 12 · 1,25.
pub fn short(v: f64) -> String {
    let mut s = format!("{:.4}", v);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        s = "0".into();
    }
    s.replace('.', ",")
}

/// Lê um número com vírgula ou ponto decimal.
pub fn parse(text: &str) -> Option<f64> {
    let t = text.trim().replace(',', ".");
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn formats() {
        assert_eq!(num(1.5, 2), "1,50");
        assert_eq!(num(0.0, 2), "0,00");
        assert_eq!(short(0.5), "0,5");
        assert_eq!(short(12.0), "12");
        assert_eq!(parse("2,5"), Some(2.5));
        assert_eq!(parse("abc"), None);
    }
}
