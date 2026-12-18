//! Gera o logo e o ícone dos arquivos .pnm em imagens PAM (RGBA), para converter em .png/.ico com o ImageMagick:
//!
//!     cargo run --release --example logo -- pasta/de/saida
//!
//! Cria `logo-<lado>.pam` (P branco e "CAD" no quadrado azul de cantos arredondados) e `arquivo-<lado>.pam` (folha deitada dos .pnm).
use std::io::Write;

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&dir)?;
    for side in [16u32, 20, 24, 32, 40, 48, 64, 128, 256, 512] {
        for (name, pixels) in [("logo", pneumacad::logo::rgba(side)), ("arquivo", pneumacad::logo::document_rgba(side))] {
            let mut f = std::fs::File::create(dir.join(format!("{name}-{side}.pam")))?;
            write!(f, "P7\nWIDTH {side}\nHEIGHT {side}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n")?;
            f.write_all(&pixels)?;
        }
    }
    Ok(())
}
