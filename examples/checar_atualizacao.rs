//! Consulta manual das versões no GitHub (diagnóstico): `cargo run --example checar_atualizacao`.
fn main() {
    let mut u = pneumacad::update::Updater::default();
    u.check(true, || {});
    while u.busy() {
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    println!("{:?}", u.state());
}
