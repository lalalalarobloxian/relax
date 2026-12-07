# APK in RUST via Tauri Mobile (Android). SCAFFOLD - NOT verified offline.
# Requires: Android SDK + NDK (ANDROID_HOME + NDK), network for crates, cargo-tauri.
# NOTE: rust-std-aarch64-linux-android is installed; Android SDK/NDK is NOT in this sandbox.
$ErrorActionPreference='Stop'
Write-Host "APK in Rust (Tauri Mobile Android). Honest requirements:"
Write-Host "  - Android SDK + NDK; `$env:ANDROID_HOME; `$env:NDK_HOME"
Write-Host "  - cargo install tauri-cli --locked"
Write-Host "  - rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android"
Write-Host "`nCommands:"
Write-Host "  cargo tauri android init        # once"
Write-Host "  cargo tauri android build       # -> app-debug/app-release APK under src-tauri/gen/android"
Write-Host "  (release signing with your keystore)"
Write-Host "`nNOT produced here: no Android SDK/NDK + no network. NOT a Capacitor web wrapper. NOT verified."
