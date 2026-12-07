# Desktop build: native Rust binary + open browser. (Tauri native shell = optional, see docs/BUILDS.md.)
$ErrorActionPreference = 'Stop'
cargo build --release
Write-Host "Desktop binary: target\release\relax.exe"
Write-Host "Run:  `$env:RELAX_OPEN='1'; .\target\release\relax.exe"
