# Relax™ - source code notes

> Full read-through of the repository (Rust server, provider/engine modules, SPA frontend,
> build scripts, Tauri shell, docs). **No source code was modified.** Per the project
> owner's instruction, bug fixes need the developer's approval, so this document reports
> issues with suggested fixes instead of patching them.

**Version:** 0.1.4 · **License:** app code MIT OR Apache-2.0 · **Stack:** Rust (std only,
zero crates) + vanilla HTML/CSS/JS PWA, optional Tauri 2 shell.

---

## 1. What it is

Relax™ is a local-first, multi-provider music player. A single Rust binary runs a tiny HTTP
server on `127.0.0.1:8787`, serves the embedded SPA, and exposes a JSON/form API for search,
playback, recommendations, accounts, playlists, downloads, caching, provider OAuth and sync.
The UI is a hand-written SPA (no framework, no bundler) with a PWA service worker. The same
web assets are wrapped by Tauri for desktop and Android.

**Brand pillars implemented in code:** zero ads served by Relax, explainable SmartRank,
honest No-Ad mode, legal cache/downloads only, user-owned provider keys, local accounts,
free/open-source storage options.

---

## 2. Architecture at a glance

```
src/web (HTML/CSS/JS)  ──served by──┐
                                   ▼
main.rs ── HTTP server (std TcpListener) ── router ── API handlers
   │                                                 │
   ├── provider.rs  (10 music providers)              ├── smartrank.rs (recommendations)
   ├── oauth.rs     (PKCE OAuth for 4 providers)      ├── account.rs   (local accounts)
   ├── settings.rs  (settings.txt)                    ├── cache.rs     (legal cache)
   ├── storage.rs   (local / PocketBase scaffold)     ├── adblock.rs / network.rs
   ├── http.rs      (outbound HTTPS via system curl)  ├── json.rs / sha256.rs / wav.rs / zip.rs
   └── data dir: %LOCALAPPDATA%\Relax (or RELAX_DATA)
```

Zero dependencies means: hand-rolled HTTP parsing, JSON extraction, SHA-256, ZIP writer and
WAV synthesis; all outbound HTTPS shells out to the system `curl`.

---

## 3. Module notes

### 3.1 Server core (`src/main.rs`, ~3,283 lines)
- `App` holds the provider registry, data paths, cache and `Mutex<Settings>`.
- Startup: resolves `PORT` / `RELAX_DATA` / `RELAX_MUSIC`, migrates legacy `./data`,
  loads secrets into env, prewarms the SoundCloud client id, optionally starts the
  auto-updater thread, binds loopback only, spawns one thread per connection.
- HTTP: header cap 1 MB, 30 s read / 300 s write timeouts, Range support for binary
  responses; **no body size cap**.
- Embedded SPA served by exact path match (no static directory, so no traversal there).
- Search: server-side 2-minute cache, query cleaning, multilingual variants + optional
  MyMemory translation, fuzzy relevance, parallel provider fan-out with deadlines,
  consensus boost, duplicate capping.
- Recommendations: history-derived query plan, bounded 8-worker fetch pool, MusicBrainz
  genre enrichment, then SmartRank.
- Self-update: GitHub Releases check, download, PowerShell silent install.
- Download ZIP streaming (`zip.rs`, STORE only) and single-file download.

### 3.2 Networking helper (`src/http.rs`)
Wraps the system `curl` for every outbound request (`curl_get`, `curl_post`, ranged and
parallel downloads, SMTP send). Also provides `base64` and `url_encode`. Errors are
returned rather than faked. Secrets are passed on curl's command line (see risks).

### 3.3 Domain model (`src/model.rs`)
`PlaybackQuality` (ordered 96 → 160 → 320 → lossless → Hi-Res), `Track` with
`dedup_key` (ISRC, else normalized title|artist), normalization, Jaccard + Levenshtein
similarity. All provider metadata is provider-agnostic.

### 3.4 Providers (`src/provider.rs`, ~1,818 lines)
`ProviderCapabilities`, `Stream`, `ProviderError`, and the `MusicProvider` trait
(`id`, `name`, `capabilities`, `search`, `resolve_stream`, `pick_quality`).

| Provider | Status | Notes |
|---|---|---|
| Demo | Real, offline | Synthesized WAV served by the server |
| Local files | Real | Recursive folder scan, streams local audio |
| Radio | Real | SomaFM presets + any public stream |
| Internet Archive | Real | Official API, free legal audio |
| Podcasts | Real | iTunes Search + public RSS enclosures |
| YouTube Music | Real metadata | Playback via official embed |
| Spotify | Search only | Deliberately refuses raw audio (`TosRestricted`) |
| SoundCloud | Real search + stream | Public client id / OAuth, signed CDN URLs |
| Amazon Music | Scaffold | LWA sign-in only, no public playback API |
| Generic | Scaffold | Returns `NotConfigured` |

This is the honest core of the product: each source advertises what it can actually do.

### 3.5 OAuth (`src/oauth.rs`, ~987 lines)
Authorization-code flow with **PKCE S256** and constant-time `state` validation for
Spotify, SoundCloud, Google/YouTube and Amazon LWA. Tokens persist under
`<data>/secrets/oauth/`, refresh when expired, can be revoked, and the status API exposes
only booleans/redirect URI - never secrets. Sign-in opens the system browser with a
loopback callback.

### 3.6 SmartRank (`src/smartrank.rs`, ~881 lines)
Taste profile from history with exponential time decay (like +1.0, complete 0.65,
queue 0.45, play 0.22, skip -0.65). Blends artist/genre/cluster affinity, followed
artists, quiz genres and MusicBrainz priors, session momentum, time of day, popularity,
junk-upload penalties (hour-long mixes, karaoke, sped-up, covers) and quality/ad-free
bonuses. Cross-provider dedup by ISRC + fuzzy match. Two-phase diversity re-rank (artist
caps, familiarity suppression, cluster caps, canonical-title dedup). Every result carries
human-readable `reasons`; all weights are user-tunable.

### 3.7 Accounts, settings, cache, storage
- `account.rs`: local accounts at `accounts/users/<name>.json`; 16-byte salt,
  `SHA-256("{salt}:{password}")`, constant-time compare, min 4-char password.
- `settings.rs`: `key=value` persisted settings incl. SmartRank weights and Supabase fields.
- `cache.rs`: SHA-256-keyed legal cache gated by `cache_allowed`.
- `adblock.rs`: honest No-Ad config + domain blocklist (suffix match).
- `network.rs`: adaptive bitrate (never exceeds offered), request dedup, byte estimates.
- `storage.rs`: `Storage` trait, working local-file backend, PocketBase scaffold.

### 3.8 Frontend (`src/web/`)
Single-page vanilla JS (~147 KB `app.js`), imperative view switching (`go(view)`), manual
`innerHTML` rendering, one `<audio>` element plus a Web Audio graph (EQ, balance, gain,
analyser), HLS via CDN hls.js, embeds for YouTube/SoundCloud/Spotify, queue/shuffle/repeat,
lyrics (LRCLIB) with translation, artist panel, library tabs, settings with 16 themes +
Liquid Glass + 3D, connections/OAuth, cloud account/sync, donate (BTC QR), premium scaffold.
No router/deep links, no reactive store; state is module globals + localStorage + server.

### 3.9 Builds, scripts, Tauri
- `scripts/build-web.ps1` copies 5 files to `dist/` (misses `icons.js` and `LICENSE.txt`).
- `build-desktop*` = `cargo build --release` + instructions; `start` / `open-web` run it.
- `build-apk*` print Capacitor/Bubblewrap or Tauri-mobile instructions.
- Tauri shell starts the server sidecar, waits for port 8787, loads
  `http://127.0.0.1:8787`; window config in `src-tauri/tauri.conf.json`.
- Existing artifacts: `dist-desktop/Relax-Setup.exe` (2.4 MB, NSIS, v0.1.4, self-signed
  `CN=Relax` cert), `dist-android/Relax-release.apk` (42 MB, signed, 4 ABIs),
  `Relax-release.aab` (14 MB), sidecar `relax-server-x86_64-pc-windows-msvc.exe` (921 KB).

---

## 4. HTTP API surface (summary)

**Embedded SPA:** `/`, `/app.css`, `/app.js`, `/icons.js`, `/manifest.webmanifest`, `/sw.js`,
`/favicon.ico`.

**Binary:** `/api/stream/demo/{id}`, `/api/stream/local?path=`, `/api/downloads/zip`,
`/api/downloads/file?name=`.

**JSON API (selected):** `/api/health`, `/api/providers`, `/api/search`, `/api/search/lyrics`,
`/api/recommend`, `/api/settings`, `/api/account/{register,login}`, `/api/account?user=`,
`/api/play`, `/api/resolve`, `/api/history`, `/api/favorite(s)`, `/api/playlists` +
`/api/playlist/*`, `/api/download(s)*`, `/api/cache*`, `/api/adblock`, `/api/no-ad`,
`/api/network`, `/api/feedback`, `/api/premium`, `/api/donate`, `/api/stats`, `/api/recents`,
`/api/follows*`, `/api/profile`, `/api/cloud/*`, `/api/sync/*`, `/api/provider*`,
`/api/connect*`, `/api/oauth/*`, `/api/connections*`, `/api/radio*`, `/api/storage`,
`/api/faq`, `/api/credits`, `/api/update/*`, `/oauth/callback/{provider}`.

All responses send `Access-Control-Allow-Origin: *`; there is no session/auth layer - a
few endpoints verify a password per request (`/api/sync/*`), the rest do not.

---

## 5. Data, config, environment

Data dir: `RELAX_DATA` → else `%LOCALAPPDATA%\Relax` → `$XDG_DATA_HOME/relax` → `./data`.

```
settings.txt · history.tsv · favorites.tsv · follows.tsv · radio.tsv
accounts/users/<user>.json · profiles/<user>/profile.json · connections/<user>.json
playlists/<name>.tsv · secrets/<user>/<provider>.secret · secrets/oauth/<provider>.{config,token}.json
cloud/<user>/<kind>.json · cache/ · downloads/ · feedback/ · updates/ · music/
```

Env: `PORT`, `RELAX_DATA`, `RELAX_MUSIC`, `RELAX_OPEN`, `RELAX_GITHUB_REPO`,
`RELAX_NO_AUTOUPDATE`, `RELAX_SUPABASE_ID`, `RELAX_SUPABASE_ANON_KEY`, SMTP vars and
per-provider key/token vars. Hard-coded: Supabase project id, GitHub repo, Bitcoin address
(`main.rs:39`), $0.10 Premium price.

---

## 6. Security review

**Good:** binds loopback only; no plaintext passwords; constant-time hash compare; OAuth
state checked constant-time with PKCE S256; tokens not returned by the status API; no
token logging; embedded SPA has no filesystem path; download filenames sanitized; Range
support bounded; provider keys stay on-device by design.

**Weak points (verified in code):**
1. **No API authentication or CSRF/Origin/Host checks + CORS `*`.** Any web page the user
   visits can call state-changing endpoints on localhost (settings, profile, downloads,
   update install) and read responses.
2. **Unauthenticated self-update = potential RCE.** `POST /api/update/config` can repoint
   the update repo, then `/api/update/install` downloads and silently runs its installer
   without signature verification.
3. **Arbitrary local-audio read** through `/api/stream/local` (extension allow-list only,
   no root restriction, CORS `*`).
4. **Hand-rolled fast password hash** (single salted SHA-256, 4-char minimum, no rate
   limit) and **username enumeration** in login errors.
5. **Secrets on curl argv / process env**, plaintext secret files with default permissions.
6. **Environment mutation from request threads** (`std::env::set_var`) is unsound with
   concurrent readers.
7. **Doc/claim mismatch:** "no scraping" while SoundCloud client-id extraction and Piped
   mirror fallbacks exist; "no network" while the UI contacts several third parties.

---

## 7. Bugs and risks (report only - not patched)

Severity: H = high, M = medium, L = low. Paths relative to the repo root.

| # | Sev | Where | Issue | Suggested fix |
|---|---|---|---|---|
| 1 | H | `src/main.rs:2277,2291` | Settings mutex self-deadlock: `lock()` twice in one expression; `/api/play` and `/api/resolve` can hang forever holding the lock. | Take one guard: `let s = app.settings.lock().unwrap(); let maxq = s.max_quality \|\| s.premium;` |
| 2 | H | `src/main.rs:1803-1815,1182-1186` | Unauthenticated update config + install = RCE via CSRF/DNS rebinding; no signature/hash verification. | Require a local session token and Origin/Host validation; pin the repo; verify a signature. |
| 3 | M | `src/main.rs:204-222` | No request-body size limit; huge `Content-Length` exhausts memory. | Cap (e.g. 16 MB) and return 413. |
| 4 | M | `src/main.rs:264` (all writers) | `Access-Control-Allow-Origin: *` with no auth lets any site drive the API. | Restrict to a known origin, add `Vary: Origin`, validate Host. |
| 5 | M | `src/main.rs:2733-2744` | Profile can be changed by anyone who knows the username (no password). | Require a credential/session. |
| 6 | M | `src/provider.rs:196-202`, `src/main.rs:235-243` | Local stream endpoint can read any audio file on disk. | Restrict to the configured music root + require a token. |
| 7 | M | `src/account.rs:26-31,49-51` | Fast single-round SHA-256 KDF, 4-char minimum, no throttling, distinct "no such user" error. | Argon2/scrypt, stronger minimum, generic error, rate limit. |
| 8 | M | `src/oauth.rs:158,283-292,365-374,445-446`; `src/main.rs:2777` | `std::env::set_var` from request threads (data race/unsound). | Keep secrets in app state; never mutate env after startup. |
| 9 | M | `src/http.rs:15-18,38-43,140-150` | Tokens/SMTP password passed in `curl` argv (visible in process list), inherited env. | Pass curl config via stdin, or use a native client. |
| 10 | M | `src/oauth.rs:318,390` | Token and client-secret files get default file permissions. | 0600 files / 0700 directory. |
| 11 | M | `src/oauth.rs:449-470` | Home-made PRNG for OAuth `state` and PKCE verifier (not a CSPRNG). | Use the OS CSPRNG. |
| 12 | M | `src/oauth.rs:492-503,690-696` | Pending login deleted before state validation; Amazon callback can skip state check. | Validate first; require state for all providers. |
| 13 | M | `src/provider.rs:151-187` | Recursive directory scan follows symlinks, no depth cap → stack overflow on 512 KiB thread stacks. | Skip symlinks, cap depth or use a queue. |
| 14 | M | `src/provider.rs:261-288` | Spotify parser scans every `"id"` in an item, producing album/artist pseudo-tracks and "Unknown" metadata. | Parse `tracks.items[]` properly. |
| 15 | M | `src/provider.rs:320,447,661,1385,1488` etc. | Byte-offset string slicing panics when the cut lands inside a multi-byte UTF-8 char. | Slice on char boundaries. |
| 16 | M | `src/provider.rs:316-371,1147-1246` vs `:4,1003-1005` | Docs claim "no scraping" but SoundCloud client-id extraction / Piped mirrors exist. | Correct the documentation or restrict to official APIs (legal/honesty risk). |
| 17 | M | `src/provider.rs:1797-1801` | `search_all` is sequential with no shared deadline; one slow provider stalls everything. | Parallelize with a shared deadline. |
| 18 | M | `src/main.rs:294-299` | Range `end < start` underflows `Content-Length` (panic in debug, huge value in release). | Validate/clamp, return 416. |
| 19 | M | `src/web/app.js:1102-1105,1120` | Cloud password kept in plaintext `localStorage` and sent in a query string. | Session token; POST body. |
| 20 | M | `src/web/app.js:495-499` | oEmbed `embed` HTML is used as iframe `src` without scheme/host validation. | Allow only https + provider allowlist. |
| 21 | M | `src/web/app.js:952` | Server-provided download URL interpolated unescaped into `href`. | Escape + validate `http(s):`. |
| 22 | M | `src/web/app.js:555-568` | HLS marked handled with no `Hls.Events.ERROR` handler → silent failure. | Handle errors, destroy, notify/fallback. |
| 23 | M | `src/web/app.js:541-578` | `actuallyPlay` has no request token; rapid clicks interleave src/HLS/state updates. | Epoch/token per play request. |
| 24 | M | `src/web/app.js:3` | `api()` never rejects; every failure looks like empty data ("No favorites yet"). | Typed errors + retry UI. |
| 25 | M | `src/web/app.js:11,580,1601` | Unguarded top-level `localStorage` access can throw and break the whole script. | Storage helper with try/catch. |
| 26 | M | `src/web/index.html:19` | hls.js loaded from a CDN without SRI/CSP. | Add SRI or vendor it locally. |
| 27 | M | `src/web/manifest.webmanifest:11` | Icon points at a nonexistent `/favicon.ico`, declared as SVG; no 192/512/maskable icons. | Ship real PNG icons. |
| 28 | M | `src/web/sw.js:25-26` | Cache write is fire-and-forget; worker can die before it completes. Also caches non-OK responses. | `e.waitUntil(...)` and check `res.ok`. |
| 29 | M | `src-tauri/tauri.conf.json:35-37` | `externalBin` points at `bin2/relax-server`, but the sidecar is in `binaries/` → installer can ship without the server (blank window). | Fix the path and fail the build if missing. |
| 30 | M | `.gitignore:1` | Only `/target` ignored: a first commit would include 1.24 GiB of `src-tauri/target`, APKs, installer, test account hashes and a `secrets/` folder. | Ignore `src-tauri/target`, `dist*`, `data*`, `*.wav`, `*.zip`, `*.exe/apk/aab/cer`, `*.secret`, `.env`. |
| 31 | M | `scripts/build-web.ps1:6-10` | Web build omits `icons.js` (referenced by `index.html:326`) and `LICENSE.txt`. | Copy the full shell. |
| 32 | L | `src/provider.rs:395-397,1304-1308` | Index can exceed string length after marker scanning → panic. | Clamp/guard indexes. |
| 33 | L | `src/provider.rs:59-63` | `pick_quality` invents `Lossy160` when nothing is offered/capable. | Return `Option`/error. |
| 34 | L | `src/provider.rs:485-495` | SoundCloud stream cache ignores `max_quality`. | Include quality in the cache key. |
| 35 | L | `src/provider.rs:668` | Operator precedence bug makes the legacy parser accept every object. | Parenthesize, require a title. |
| 36 | L | `src/smartrank.rs:37,55` vs `:394-414` | `diversity_penalty` setting is dead (hard-coded penalties). | Use the weight or remove the setting. |
| 37 | L | `src/smartrank.rs:319` | `no_ad_bonus` cannot change order (applied after filtering). | Tie-break or apply without the filter. |
| 38 | L | `src/smartrank.rs:326-335`; `src/main.rs:2094,2232` | Auto-routing toggle in recommendations is ignored (always false), and would do N+1 searches. | Wire it with caching or remove the toggle. |
| 39 | L | `src/smartrank.rs:725-733` | ISRC match still must pass fuzzy gates, and no provider fills `isrc` → ISRC path dead. | Short-circuit on ISRC; extract it where available. |
| 40 | L | `src/smartrank.rs:131,295` | "Time of day" uses UTC, not local time. | Apply the UTC offset. |
| 41 | L | `src/main.rs:357-407` | ZIP uses u32 offsets/u16 entry count → corrupt over 4 GB / 65,535 entries. | ZIP64 or a clear error. |
| 42 | L | `src/main.rs:1820-1834,2084` | `limit + offset` can overflow; unbounded limit forwarded to providers. | Clamp + saturating arithmetic. |
| 43 | L | `src/main.rs:2591-2599` | Sync password in the query string (logs/history). | POST body. |
| 44 | L | `src/settings.rs:134` | `supabase_anon_key` returned by `/api/settings` despite "never shown". | Omit from JSON. |
| 45 | L | `src/web/app.js:1203` | `esc()` values inside inline JS strings (`onclick="playRadio('...')"`) can break out after entity decoding. | Data attributes + delegated handlers. |
| 46 | L | `src/web/app.js:1531-1548` | YouTube message listener doesn't check `origin`/`source`. | Verify both. |
| 47 | L | `src/web/app.js:413-415,1578` | EQ graph isn't created for same-origin playback until a slider moves; volume may be applied twice when the graph is active. | `ensureGraph()` always; one gain stage. |
| 48 | L | `src/web/app.css:13` | Font-scale only affects `rem` sizing while components use `px`. | Move to rem. |
| 49 | L | `src/web/index.html:229` vs `app.js:848` | UI says version 0.1.3 while `APP_VERSION` is 0.1.4. | Single source of truth. |
| 50 | L | `docs/BUILDS.md:40,42`; `FAQ.md:87` | Typos (`elax.exe`, `ust-std-...`) and a mojibake replacement character. | Proofread pass. |
| 51 | L | `README.md:74-79,110-111` vs artifacts | Docs say APK/Tauri "not verified/not produced" while signed APK/AAB and an installer exist. | Reconcile docs with reality. |

Not bugs (documented trade-offs): no TLS on loopback, form-encoded API instead of JSON,
plaintext local-only secret files, No-Ad not stripping provider-embedded ads, and
provider adapters that are honest scaffolds.

---

## 8. Verification status

- **Read and cross-checked:** all `src/*.rs`, `src/web/*`, `src-tauri/*`, `scripts/*`,
  `docs/*`, root docs and the artifact inventory.
- **Not independently executed in this pass:** `cargo build`, `cargo test`, the server,
  APK/installer signing checks. The README claims 26 passing tests; treat that as a
  project claim until CI proves it.
- **Artifacts present:** Windows NSIS installer (v0.1.4), signed multi-ABI Android APK
  and AAB. No macOS/Linux native build.

---

## 9. Marketing summary (what a marketer should know)

**Strongest story:** honesty + privacy + explainable personalization. Zero ads served,
no trackers in the app itself, recommendations computed locally with visible reasons and
tunable weights, keys kept on-device, legal-only downloads, and a wide set of real music
sources (demo, local, radio, Internet Archive, podcasts, SoundCloud, YouTube embeds,
Spotify search). It is also unusually customizable (16 themes, liquid glass, 3D, EQ, speed,
sleep timer) and packs a serious feature set into a zero-dependency single binary.

**Claims to avoid:** "removes Spotify ads", "creates lossless quality", "fully offline /
no network" (the UI loads hls.js from a CDN and calls archive.org, LRCLIB, MyMemory,
qrserver, CoinGecko), "signed and trusted" for the Windows installer (self-signed cert),
and "available on the Play Store" (only an AAB exists).

**Caveats worth knowing:** Premium and payments are scaffolds; the APK is 40 MB because it
bundles four ABIs; the web/PWA shell depends on the local server for functionality; the
docs need a consistency pass before launch; and no macOS/Linux build exists yet.
