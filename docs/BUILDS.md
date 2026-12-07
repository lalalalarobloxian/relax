# Builds — web + desktop + APK

Single Rust binary + embedded PWA. Zero external crates. Builds offline.

## Web / PWA  (VERIFIED shape)
```
scripts/build-web            # -> dist/ + manifest.webmanifest + sw.js
cargo run --release          # serves embedded SPA at http://127.0.0.1:8787
```
Installable PWA. `sw.js` caches **app shell only** — not provider audio, not ads. Pure-web hosting
also works from `dist/`. Honest: web build can't add provider offline; legal cache handled by app.

## Desktop  (VERIFIED locally)
```
scripts/build-desktop       # cargo build --release
RELAX_OPEN=1 ./target/release/relax     # opens browser
```
Native binary + clean UI. **Optional Tauri native shell (scaffold, not verified):**
`cargo create-tauri-app`, point `frontendDist` at the web build, keep this binary's logic; Tauri
(MIT/Apache-2.0). Tauri mobile can also produce Android; we keep APK via Capacitor for simplicity.

## APK (Android)  (SCAFFOLDED, NOT verified here)
```
scripts/build-apk
```
Produces `dist/`, then **(needs network + Android SDK + Node):**
- **Capacitor:** `npm i -g @capacitor/cli @capacitor/core @capacitor/android`;
  `npx cap init Relax com.relax.app --web-dir=dist`; `npx cap add android`; `npx cap copy android`;
  `npx cap open android`; or `cd android && ./gradlew assembleDebug` → `app-debug.apk`.
- **PWA→APK Bubblewrap:** `npx @bubblewrap/cli init` from the PWA manifest → `build`.
Not verified in this offline sandbox. No provider offline guarantee inside a WebView wrapper.
Remember `rust-std-aarch64-linux-android` is installed; a **native** Tauri-mobile/Rust APK is a
larger build and also not verified here.

## Verification status (honest)
- Verified here: `cargo build`, `cargo test` (26), server boot, `/`, `/api/*` smoke tests, PWA files.
- Not verified: real provider OAuth/streaming, cloud storage network adapters, payments, Tauri, APK.

## Rust-native desktop + APK (Tauri)
- **Desktop standalone (verified):** cargo build --release -> elax.exe + RELAX_OPEN=1; also serves web. **Verified.**
- **Native Rust desktop (Tauri 2, scaffold src-tauri/, NOT verified offline):** cargo install tauri-cli; cargo tauri build. Needs network + webview (WebView2/WebKitGTK). scripts/build-desktop-native.
- **APK in Rust (Tauri Mobile Android, scaffold src-tauri/, NOT verified offline):** cargo tauri android init; cargo tauri android build. **Needs Android SDK + NDK + network.** ust-std-aarch64-linux-android installed; SDK not. scripts/build-apk-rust. **NOT a Capacitor web wrapper; NOT produced here.**
- **Honest:** cannot emit a verified .apk in this sandbox. No Android SDK/NDK, no cargo-tauri, no network. No fake build.
