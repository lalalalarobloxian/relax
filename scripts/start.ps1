# One-command start: build + run + OPEN. Web auto-opens; APK/web also built separately.
$ErrorActionPreference = 'Stop'
cargo build --release
$env:RELAX_OPEN = '1'   # make it open your browser (set '0' to disable)
Write-Host "Relax™ starting... opening http://127.0.0.1:8787"
.\target\release\relax.exe
