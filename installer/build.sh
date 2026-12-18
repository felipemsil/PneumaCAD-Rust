#!/usr/bin/env bash
# Monta o PneumaCAD.exe (Windows x64) e o instalador PneumaCAD-setup-x64.exe.
# Precisa de: rustup target add x86_64-pc-windows-gnu, mingw-w64 e nsis (makensis).
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"
crate="$(dirname "$here")"
version="$(grep -m1 '^version' "$crate/Cargo.toml" | cut -d'"' -f2)"
cargo build --release --target x86_64-pc-windows-gnu --manifest-path "$crate/Cargo.toml"
mkdir -p "$crate/target/instalador"
makensis -V2 -DVERSION="$version" \
  -DEXE="$crate/target/x86_64-pc-windows-gnu/release/pneumacad.exe" \
  -DICONS="$crate/assets" \
  -DOUTFILE="$crate/target/instalador/PneumaCAD-setup-x64.exe" \
  "$here/pneumacad.nsi"
sha256sum "$crate/target/instalador/PneumaCAD-setup-x64.exe"
