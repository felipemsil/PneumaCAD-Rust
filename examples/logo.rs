//! Gera o logo do PneumaCAD em imagens PAM (RGBA), para converter em .png/.ico com o ImageMagick:
//!
//!     cargo run --release --example logo -- pasta/de/saida
//!
//! Cria `logo-<lado>.pam` (letra sem fundo) e `icone-<lado>.pam` (letra sobre o quadrado claro).
use std::io::Write;

fn main() -> std::io::Result<()> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).unwrap_or_else(|| ".".into()));
    std::fs::create_dir_all(&dir)?;
    for side in [16u32, 24, 32, 48, 64, 128, 256, 512] {
        for (name, tile) in [("logo", false), ("icone", true)] {
            let mut f = std::fs::File::create(dir.join(format!("{name}-{side}.pam")))?;
            write!(f, "P7\nWIDTH {side}\nHEIGHT {side}\nDEPTH 4\nMAXVAL 255\nTUPLTYPE RGB_ALPHA\nENDHDR\n")?;
            f.write_all(&pneumacad::logo::rgba(side, tile))?;
        }
    }
    Ok(())
}
