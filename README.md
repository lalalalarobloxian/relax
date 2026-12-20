# Relax™ — clean, customizable, multi-provider music player

**Rust + std only. Zero external crates. Builds offline. Zero ads. Honest by design.**

> Indie / university entrepreneur project. **Not affiliated with Spotify, SoundCloud, Amazon, Apple,
> or any provider.** "Relax TM" is shown for your project; see `CREDITS.md`.

## What it is
A clean, easy app anyone can use. Unify your music across providers, with a **custom explainable
SmartRank algorithm**, **honest No-Ad mode**, **legal local cache + free offline**, **cross-provider
routing**, **reduced packet-loss / network usage**, a **local account**, **free open-source storage**,
**donations**, a **$0.10 one-time Premium**, **Settings**, **Credits**, **FAQ**, and **easy steps**.

## 60-second start (nothing to install but Rust)
```bash
# Windows PowerShell (this repo uses a toolchain that has cargo):
cargo build --release
$env:RELAX_OPEN='1'; .\target\release\relax.exe     # opens your browser
# or: cargo run --release   then open http://127.0.0.1:8787
```
A built-in **Demo Library** + **Local files** work offline immediately. No keys needed to see it work.

## Honesty (read this — it's the point)
- **Ads:** Relax serves **zero ads**. "No-Ad mode" prefers ad-free sources + blocks ads for traffic
  Relax controls. **It cannot remove ads a provider serves from its own servers; that breaks playback
  and violates provider Terms.** No "local VPN removes Spotify ads." See `docs/ADS-BRAINSTORM.md`.
- **Quality:** always picks the **highest stream a source actually offers**, never downgrades, avoids
  re-encoding, adds EQ + loudness normalization + max-quality + lossless/Hi-Res when available.
  **Cannot create quality not in the source; provider-side high quality needs your provider Premium.**
- **Providers:** official APIs + **your** keys only. No scraping, no paywall bypass. Real adapters are
  **scaffolded**; a built-in Demo + Local provider works now. Amazon Music public API is restricted.
  **Cross-provider switching** matches the same song (ISRC + fuzzy) and falls back when a source is
  unavailable — it does **not** bypass paywalls/ads.
- **Free download / cache:** cache + offline only for sources **you're licensed to keep** (owned/local/
  ad-free/your provider Premium). **No ripping, no piracy.** Free in our app. See `docs/`.
- **Reduced packet loss / network usage:** cache, offline-first, adaptive bitrate, request dedup, no
  re-download to cut bandwidth **we control**. **Can't fix your ISP/Wi-Fi or a provider's servers.**
- **Local account:** salted **SHA-256**, no plaintext, constant-time, local-only. For cloud use
  open-source **PocketBase** (recommended) / **Supabase**.
- **Free + open-source storage:** default local files; **PocketBase** (MIT, self-host, public REST
  API, own auth) or **Supabase** (Apache-2.0 + free tier). **No paid provider; you provide nothing.**
  Cloud adapters are scaffolds. See `docs/STORAGE.md`.
- **Premium ($0.10 one-time lifetime, our app; not provider Premium):** adds max-quality, automatic
  routing, strict No-Ad + ad-block, larger/faster cache, adaptive network. **No real payment processing
  in this offline build** — wire Stripe/PayPal/LemonSqueezy + server verify. **NOTE: many processors
  charge fees that exceed $0.10; verify your real margin.** Premium can't exceed source quality or
  remove provider-embedded ads.
- **Donations:** separate; wire your provider. No ads served.
- **Trademark:** "Relax TM" shown; cannot grant trademark rights; real protection needs registration;
  not affiliated with any provider.
- **SmartRank** is transparent + user-tunable; **not** trained on other users; no black box.

## SmartRank (custom algorithm) — see `src/smartrank.rs`
```
score = recency*w1 + frequency*w2 + like*w3 - skip*w4 + artist_aff*w5 + genre_aff*w6
        + time_of_day*w7 + session_momentum*w8  (+ no-ad/quality bonus when enabled)
```
then **cross-provider dedup** (ISRC + fuzzy) + **diversity re-rank** + **best-source routing**.
Every recommendation returns `reasons`. **All weights customizable** in Settings + API.
Like/skip/complete/play/queue feed it. Source: `POST /api/history`.

## Builds (web + desktop + APK) — see `docs/BUILDS.md`
- **Web / PWA:** `scripts/build-web` → `dist/` + `manifest.webmanifest` + `sw.js`. Verified shape.
- **Desktop:** `scripts/build-desktop` → native binary + `RELAX_OPEN=1`. **Verified locally.**
  Optional **Tauri** native shell scaffold noted in `docs/BUILDS.md`.
- **APK:** `scripts/build-apk` (Capacitor or Bubblewrap). **Scaffolded, NOT verified**; needs Node +
  Android SDK + network at build time.
> This sandbox verified `cargo build`, `cargo test`, the server, and API smoke tests. APK + cloud
> adapters + real payments + real provider OAuth are scaffolds, honestly marked.

## HTTP API (tiny std server; CORS `*`; form-encoded POST)
```
GET  /                          embedded clean SPA
GET  /app.css /app.js /manifest.webmanifest /sw.js
GET  /api/health
GET  /api/providers
GET  /api/search?q=&provider=&limit=
GET  /api/recommend?limit=&no_ad=&auto=
GET  /api/settings           POST /api/settings
POST /api/account/register   POST /api/account/login   GET /api/account?user=
POST /api/play               POST /api/history
GET  /api/cache              POST /api/cache/clear
GET  /api/adblock            POST /api/no-ad
GET  /api/network
GET  /api/premium            POST /api/premium
GET  /api/donate             POST /api/donate
GET  /api/storage
GET  /api/faq                GET  /api/credits
GET  /api/discord/status     POST /api/discord/presence
POST /api/share              GET  /api/share/resolve?payload=
GET  /api/update/status      POST /api/update/install
```
Env: `PORT` (8787), `RELAX_DATA`, `RELAX_MUSIC`, `RELAX_OPEN`, `RELAX_SHARE_BASE`,
`RELAX_DISCORD_CLIENT_ID`, provider keys (see `docs/PROVIDERS.md`).

## Updates, Discord Rich Presence, sharing and antivirus flags
- **Updates are manual and visible.** Relax checks GitHub Releases once at startup (read-only) and
  tells you when a newer version exists. Pressing **Install update** downloads the installer, checks
  its size and `MZ` header, then launches it normally so you confirm it in the installer UI. Relax
  never runs hidden PowerShell scripts, never installs silently with `/S`, and never kills processes
  in the background. Legacy `relax-update.ps1` files from older builds are removed.
- **Browser opening uses `ShellExecuteW`** directly instead of `rundll32` / `cmd /C start`.
- **Discord Rich Presence** (`Settings → Sources & connections`) uses Discord's local IPC pipe with
  no external crates. You need a free Discord application **Client ID** (Developer Portal → New
  Application → copy Application ID), or set `RELAX_DISCORD_CLIENT_ID`. The activity shows song,
  artist, live progress and an **Open song** button. It degrades honestly when Discord is closed or
  no Client ID is set. No Discord login or password is ever requested.
- **Open song** opens the public provider page for YouTube Music, Spotify, SoundCloud, Internet
  Archive and podcasts. Local files, demo tracks and radio streams have no public page and say so.
- **Share song** creates a self-contained Relax link (`https://relax-tm.vercel.app/?track=…`,
  override with `RELAX_SHARE_BASE`). The marketing site renders a song card and an **Open in Relax**
  button that hands the link to the local app at `http://127.0.0.1:8787/?track=…`. Local files
  cannot travel in a link and are rejected honestly.
- **Antivirus / SmartScreen honesty:** these changes remove common heuristic triggers, but Relax
  binaries are not signed by a publicly trusted certificate. SmartScreen may still show
  “Unknown publisher” and some AV engines may still flag unsigned Rust executables. A fully clean
  reputation requires code signing with a trusted certificate and/or submitting the binary to
  Microsoft. Relax never asks you to disable your antivirus.

## Easy steps (for non-tech users) — see `docs/EASY-STEPS.md`
1. Open Relax. 2. Pick Demo or add local music. 3. Search. 4. Press **Play**. 5. 👍 like / 👎 skip.
6. (Optional) local account. 7. (Optional) connect a provider with your keys. 8. Toggle **No-Ad**.
9. See **Settings / Credits / FAQ / Donations / Premium**.

## Honest verification status
- **Verified here:** `cargo build`, `cargo test` (26 tests incl. SHA-256 vectors, SmartRank,
  account, adblock, cache, storage, network), server boot, embedded UI `/`, and API smoke tests.
- **Scaffolded (not verified):** real provider OAuth/streaming, PocketBase/Supabase network adapters,
  payments, Tauri, **APK**.
- Note: in this sandbox a fresh `CARGO_TARGET_DIR` avoided a Windows file-lock on `target\`; no
  external crates are used.

## Layout
```
src/main.rs        std HTTP server + JSON API + embedded SPA + honest FAQ/Credits
src/model.rs       Track / PlaybackQuality / similarity
src/provider.rs    MusicProvider trait + Demo + Local + Spotify/SoundCloud/Amazon/Generic scaffolds
src/smartrank.rs   custom explainable recommender + cross-provider matching + tests
src/sha256.rs      pure-Rust SHA-256 + constant-time + tests
src/account.rs     local salted account
src/settings.rs    persisted customizable settings + SmartRank weights
src/adblock.rs     honest No-Ad + local blocklist (honesty in code)
src/network.rs     adaptive bitrate + reduced-usage + dedup (honesty in code)
src/cache.rs       legal local cache + free offline
src/storage.rs     Storage trait + LocalFile + PocketBase scaffold + recommendation
src/web/*          clean SPA + PWA
scripts/*          build-web / build-desktop / build-apk
docs/*             ADS-BRAINSTORM / BUILDS / PROVIDERS / STORAGE / EASY-STEPS
```

## License
App code **MIT OR Apache-2.0**. Music/provider content stays subject to each source's license +
your ownership; cache only what you're licensed to keep. See `CREDITS.md`.
