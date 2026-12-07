#!/usr/bin/env bash
# APK in RUST via Tauri Mobile (Android). SCAFFOLD - NOT verified offline.
echo "APK in Rust (Tauri Mobile Android). Honest requirements:"
echo "  - Android SDK + NDK; ANDROID_HOME + NDK_HOME"
echo "  - cargo install tauri-cli --locked"
echo "  - rustup target add aarch64-linux-android armv7-linux-androideabi i686-linux-android x86_64-linux-android"
echo "Commands:"
echo "  cargo tauri android init"
echo "  cargo tauri android build"
echo "NOT produced here: no Android SDK/NDK + no network. NOT a Capacitor web wrapper. NOT verified."
