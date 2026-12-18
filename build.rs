//! Embute o ícone do PneumaCAD no .exe do Windows (Explorer, atalhos, barra de tarefas).
fn main() {
    println!("cargo:rerun-if-changed=assets/pneumacad.ico");
    println!("cargo:rerun-if-changed=assets/pneumacad.rc");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        embed_resource::compile("assets/pneumacad.rc", embed_resource::NONE).manifest_optional().unwrap();
    }
}
