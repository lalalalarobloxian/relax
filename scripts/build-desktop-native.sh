#!/usr/bin/env bash
set -euo pipefail
echo "Building verified standalone Rust binary first..."
cargo build --release
echo "Verified standalone: target/release/relax (RELAX_OPEN=1)."
echo "Native Tauri desktop (Rust) - needs network + cargo-tauri + webview:"
echo "  cargo install tauri-cli --locked"
echo "  cargo tauri build"
echo "Scaffold: src-tauri/. NOT verified in this offline sandbox."
