# Native Rust desktop (Tauri) - SCAFFOLD, not verified offline. Requires network + webview + cargo-tauri.
$ErrorActionPreference='Stop'
Write-Host "Building verified standalone Rust binary first..."
cargo build --release
Write-Host "`nVerified standalone: target\release\relax.exe (opens browser; RELAX_OPEN=1)."
Write-Host "`nNative Tauri desktop (Rust) - needs network + cargo-tauri + webview:"
Write-Host "  cargo install tauri-cli --locked"
Write-Host "  cargo tauri build            # -> target\release\bundle\..."
Write-Host "  (Windows: WebView2; Linux: webkit2gtk; macOS: system webview)"
Write-Host "Scaffold: src-tauri\. NOT verified in this offline sandbox."
