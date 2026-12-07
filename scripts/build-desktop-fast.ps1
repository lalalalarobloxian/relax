# High-speed native Rust desktop. Verified standalone binary + release optimizations.
$ErrorActionPreference='Stop'
$env:CARGO_INCREMENTAL='0'
cargo build --release
Write-Host "High-speed desktop: target\release\relax.exe"
Write-Host "Run: `$env:RELAX_OPEN='1'; .\target\release\relax.exe"
Write-Host "Release profile: opt-level=3 + LTO + codegen-units=1 + panic=abort + strip."
Write-Host "(Std-only; 'high speed' = optimized build, not benchmarked here. Native window = Tauri scaffold.)"
