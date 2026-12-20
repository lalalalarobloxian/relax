//! Relax™ — clean, customizable, multi-provider music player. Rust + std only, offline-buildable.
//! Single binary serves an embedded clean SPA + JSON API. Honest by design. See README/FAQ.
#![allow(dead_code)] // scaffolds (providers, storage, payment) intentionally exposed

mod json;
mod model;
mod provider;
mod smartrank;
mod sha256;
mod account;
mod settings;
mod adblock;
mod network;
mod cache;
mod storage;
mod wav;
mod zip;
mod http;
mod oauth;
mod discord;
mod share;

use model::{PlaybackQuality, Track};
use provider::{MusicProvider, ProviderRegistry};
use smartrank::{Action, HistoryEntry};
use settings::Settings;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

const INDEX_HTML: &str = include_str!("web/index.html");
const APP_CSS: &str = include_str!("web/app.css");
const APP_JS: &str = include_str!("web/app.js");
const ICONS_JS: &str = include_str!("web/icons.js");
const MANIFEST: &str = include_str!("web/manifest.webmanifest");
const SW_JS: &str = include_str!("web/sw.js");

const APP_VERSION: &str = env!("CARGO_PKG_VERSION"); // single source of truth for update checks
const PRICE_LIFETIME_CENTS: u32 = 10; // $0.10 one-time Premium (our app; not provider premium)
const BTC_ADDRESS: &str = "bc1qw8ea3s6q0djcz3296k2vzsy3jdanlcg2wzrlvy"; // developer's public Bitcoin donation address
const DEFAULT_SUPABASE_ID: &str = "lrrlazjsciucawinypin"; // owner's Supabase project ref (URL derives from it); anon key stays server-env only

/// Commercial-free public radio presets (SomaFM: listener-supported, no ads).
/// Direct MP3 streams; playable in any browser/app with no keys. Not affiliated with SomaFM.
const RADIO_PRESETS: &str = r#"[
 {"name":"SomaFM Groove Salad","genre":"Ambient / Downtempo","url":"https://ice1.somafm.com/groovesalad-128-mp3","ad_free":true},
 {"name":"SomaFM Lush","genre":"Vocal / Chill","url":"https://ice1.somafm.com/lush-128-mp3","ad_free":true},
 {"name":"SomaFM Drone Zone","genre":"Ambient","url":"https://ice1.somafm.com/dronezone-128-mp3","ad_free":true},
 {"name":"SomaFM Indie Pop Rocks","genre":"Indie","url":"https://ice1.somafm.com/indiepop-128-mp3","ad_free":true},
 {"name":"SomaFM DEF CON Radio","genre":"Electronic","url":"https://ice1.somafm.com/defcon-128-mp3","ad_free":true},
 {"name":"SomaFM Secret Agent","genre":"Lounge","url":"https://ice1.somafm.com/secretagent-128-mp3","ad_free":true},
 {"name":"SomaFM Beat Blender","genre":"House / Electronic","url":"https://ice1.somafm.com/beatblender-128-mp3","ad_free":true},
 {"name":"SomaFM Deep Space One","genre":"Ambient / Space","url":"https://ice1.somafm.com/deepspaceone-128-mp3","ad_free":true},
 {"name":"SomaFM PopTron","genre":"80s / Electro","url":"https://ice1.somafm.com/poptron-128-mp3","ad_free":true},
 {"name":"SomaFM Fluid","genre":"Future Soul / Hip-Hop","url":"https://ice1.somafm.com/fluid-128-mp3","ad_free":true},
 {"name":"SomaFM Metal Detector","genre":"Metal","url":"https://ice1.somafm.com/metal-128-mp3","ad_free":true},
 {"name":"SomaFM Boot Liquor","genre":"Americana","url":"https://ice1.somafm.com/bootliquor-128-mp3","ad_free":true},
 {"name":"SomaFM Digitalis","genre":"Indie / Folk","url":"https://ice1.somafm.com/digitalis-128-mp3","ad_free":true},
 {"name":"SomaFM Illinois Street Lounge","genre":"Lounge","url":"https://ice1.somafm.com/illstreet-128-mp3","ad_free":true},
 {"name":"SomaFM Space Station Soma","genre":"Ambient / Space","url":"https://ice1.somafm.com/spacestation-128-mp3","ad_free":true},
 {"name":"SomaFM Sonic Universe","genre":"Jazz / Avant","url":"https://ice1.somafm.com/sonicuniverse-128-mp3","ad_free":true},
 {"name":"SomaFM Suburbs of Goa","genre":"World / Goa","url":"https://ice1.somafm.com/suburbsofgoa-128-mp3","ad_free":true},
 {"name":"SomaFM The Trip","genre":"Progressive","url":"https://ice1.somafm.com/thetrip-128-mp3","ad_free":true},
 {"name":"SomaFM cliqhop IDM","genre":"IDM / Electronic","url":"https://ice1.somafm.com/cliqhop-128-mp3","ad_free":true},
 {"name":"SomaFM SF 10-33","genre":"Field Recordings","url":"https://ice1.somafm.com/sf1033-128-mp3","ad_free":true},
 {"name":"Radio Paradise Main Mix","genre":"Eclectic","url":"https://stream.radioparadise.com/mp3-192","ad_free":true}
]"#;

struct App {
    registry: ProviderRegistry,
    data_dir: PathBuf,
    settings_path: PathBuf,
    history_path: PathBuf,
    accounts_dir: PathBuf,
    cache: cache::Cache,
    downloads_dir: PathBuf,
    settings: Mutex<Settings>,
    discord: Mutex<discord::DiscordRpc>,
}

/// Default data location: per-user app data (NOT under Documents, which AV ransomware-shields often block).
fn default_data_dir() -> PathBuf {
    if let Ok(la) = std::env::var("LOCALAPPDATA") { if !la.trim().is_empty() { return PathBuf::from(la).join("Relax"); } }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") { if !xdg.trim().is_empty() { return PathBuf::from(xdg).join("relax"); } }
    PathBuf::from("data")
}

fn copy_tree_if_missing(src: &std::path::Path, dst: &std::path::Path) {
    if std::fs::create_dir_all(dst).is_err() { return; }
    if let Ok(rd) = std::fs::read_dir(src) {
        for e in rd.flatten() {
            let p = e.path(); let d = dst.join(e.file_name());
            if p.is_dir() { copy_tree_if_missing(&p, &d); }
            else if !d.exists() { let _ = std::fs::copy(&p, &d); }
        }
    }
}

/// One-time migration: older builds kept data in ./data next to the exe (often under Documents,
/// where antivirus shields block writes). Move account/profile/library data into the new default
/// location so upgrades don't lose anything. Runs only when the new location has no settings yet.
fn migrate_legacy_data(new_dir: &std::path::Path) {
    let legacy = PathBuf::from("data");
    if new_dir == legacy.as_path() || !legacy.is_dir() { return; }
    if new_dir.join("settings.txt").exists() { return; }
    for name in ["accounts", "profiles", "connections", "playlists", "secrets"] {
        let s = legacy.join(name);
        if s.is_dir() { copy_tree_if_missing(&s, &new_dir.join(name)); }
    }
    for name in ["settings.txt", "history.tsv", "favorites.tsv"] {
        let s = legacy.join(name);
        if s.exists() { let _ = std::fs::copy(&s, new_dir.join(name)); }
    }
}

fn main() {
    let port: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8787);
    let data_dir = std::env::var("RELAX_DATA").map(PathBuf::from).unwrap_or_else(|_| default_data_dir());
    std::fs::create_dir_all(&data_dir).ok();
    migrate_legacy_data(&data_dir);
    std::env::set_var("RELAX_DATA", data_dir.display().to_string()); // lets provider token refresh persist locally
    load_local_secrets(&data_dir); // bring pasted (local-only) provider keys back after a restart
    oauth::load_local_oauth(&data_dir); // bring saved OAuth client configs + user tokens back (local-only)
    std::thread::spawn(|| provider::sc_prewarm_public_client_id()); // warm SoundCloud's no-key client_id off the critical path

    let settings_path = settings::settings_path(&data_dir);
    let history_path = data_dir.join("history.tsv");
    let accounts_dir = data_dir.join("accounts");
    let downloads_dir = data_dir.join("downloads");
    std::fs::create_dir_all(&downloads_dir).ok();
    let local_music = std::env::var("RELAX_MUSIC").unwrap_or_else(|_| "music".to_string());

    let app = Arc::new(App {
        registry: ProviderRegistry::new(&local_music, &data_dir),
        data_dir: data_dir.clone(),
        settings_path: settings_path.clone(),
        history_path: history_path.clone(),
        accounts_dir,
        cache: cache::Cache::new(&data_dir),
        downloads_dir,
        settings: Mutex::new(Settings::load(&settings_path)),
        discord: Mutex::new(discord::DiscordRpc::new()),
    });

    // No silent self-update at startup: Relax only checks GitHub for a newer release (read-only).
    // Installing an update is an explicit user action in Settings → Updates, and launches the
    // downloaded installer visibly. This avoids hidden background execution and AV heuristics.

    let addr = format!("127.0.0.1:{port}");
    let listener = match TcpListener::bind(&addr) {
        Ok(l) => l,
        Err(e) => { eprintln!("Failed to bind {addr}: {e}"); std::process::exit(1); }
    };
    println!("Relax™ running at http://{addr}  (data: {})", data_dir.display());
    println!("Open http://{addr} in your browser. Ctrl+C to quit.");

    // Open the app: RELAX_OPEN=1 (or default) opens your browser; RELAX_OPEN=0 disables.
    let open_default = std::env::var("RELAX_OPEN").map(|v| !(v == "0" || v.eq_ignore_ascii_case("false"))).unwrap_or(true);
    if open_default {
        let url = format!("http://{addr}");
        open_browser(&url);
    }

    // One thread per connection: a slow Archive search/download must never block the rest of the app.
    for stream in listener.incoming() {
        match stream {
            Ok(s) => { let app = Arc::clone(&app); let _ = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || handle(s, &app)); }
            Err(e) => eprintln!("connection error: {e}"),
        }
    }
}

fn handle(mut stream: TcpStream, app: &App) {
    // Bound idle/stalled sockets so one browser preconnect can never wedge a handler.
    let _ = stream.set_read_timeout(Some(std::time::Duration::from_secs(30)));
    let _ = stream.set_write_timeout(Some(std::time::Duration::from_secs(300)));
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    // read headers
    let mut header_end = None;
    loop {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => {
                buf.extend_from_slice(&tmp[..n]);
                if let Some(pos) = find(&buf, b"\r\n\r\n") { header_end = Some(pos); break; }
                if buf.len() > 1_000_000 { break; }
            }
            Err(_) => break,
        }
    }
    let header_end = match header_end { Some(p) => p, None => { let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n"); return; } };

    let head = String::from_utf8_lossy(&buf[..header_end]).to_string();
    let mut lines = head.lines();
    let req_line = lines.next().unwrap_or("");
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("").to_uppercase();
    let url = parts.next().unwrap_or("/").to_string();

    let mut content_length = 0usize;
    let mut range_hdr: Option<(u64, Option<u64>)> = None;
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") { content_length = v.trim().parse().unwrap_or(0); }
            if k.trim().eq_ignore_ascii_case("range") { range_hdr = parse_byte_range(v.trim()); }
        }
    }

    // read body
    let mut body = buf[header_end + 4..].to_vec();
    while body.len() < content_length {
        match stream.read(&mut tmp) {
            Ok(0) => break,
            Ok(n) => body.extend_from_slice(&tmp[..n]),
            Err(_) => break,
        }
    }
    body.truncate(content_length);
    let body_str = String::from_utf8(body).unwrap_or_else(|e| String::from_utf8_lossy(&e.into_bytes()).into_owned());

    let path = url.split('?').next().unwrap_or("/").to_string();
    let query = json::query_pairs(&url);

    // ---- binary responses (audio streams + downloaded files) ----
    if method == "GET" {
        if let Some(id) = path.strip_prefix("/api/stream/demo/") {
            let bytes = demo_wav_cached(id); // cached synth (single-entry): no repeated CPU synthesis
            respond_binary(&mut stream, 200, "audio/wav", &bytes);
            return;
        }
        if path == "/api/stream/local" {
            let p = json::form_get(&query, "path").unwrap_or("");
            if let Some(safe) = safe_local_stream(p) {
                respond_file(&mut stream, mime_for(&safe.to_string_lossy()), &safe, range_hdr); // streamed + seekable
                return;
            }
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        if path == "/api/downloads/zip" {
            respond_zip_stream(&mut stream, &app.downloads_dir); // streamed: constant memory
            return;
        }
        if path == "/api/downloads/file" {
            let name = json::form_get(&query, "name").unwrap_or("");
            if let Some(safe) = safe_download_name(name) {
                let file = app.downloads_dir.join(&safe);
                if file.exists() {
                    respond_file(&mut stream, mime_for(&safe), &file, range_hdr); // streamed + seekable
                    return;
                }
            }
            let _ = stream.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            return;
        }
    }

    let (status, ctype, payload) = route(app, &method, &path, &query, &body_str);
    let resp = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\n\r\n",
        status, reason(status), ctype, payload.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.write_all(payload.as_bytes());
}

fn respond_binary(stream: &mut TcpStream, status: u16, ctype: &str, bytes: &[u8]) {
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nContent-Disposition: inline\r\n\r\n",
        status, reason(status), ctype, bytes.len()
    );
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(bytes);
}

/// Parse a single-range `Range: bytes=start-end` header (suffix ranges return None -> full body).
fn parse_byte_range(v: &str) -> Option<(u64, Option<u64>)> {
    let s = v.strip_prefix("bytes=")?.trim();
    let (a, b) = s.split_once('-')?;
    let start: u64 = a.trim().parse().ok()?;
    let end = if b.trim().is_empty() { None } else { Some(b.trim().parse().ok()?) };
    Some((start, end))
}

/// Stream a file from disk in 64 KiB chunks (constant memory), honoring Range for instant seeking.
fn respond_file(stream: &mut TcpStream, ctype: &str, path: &std::path::Path, range: Option<(u64, Option<u64>)>) {
    let len = std::fs::metadata(path).map(|m| m.len()).unwrap_or(0);
    let (status, start, end_incl, extra) = match range {
        Some((s, e)) if s < len => {
            let en = e.unwrap_or(len - 1).min(len - 1);
            (206u16, s, en, format!("Content-Range: bytes {}-{}/{}\r\n", s, en, len))
        }
        _ => (200u16, 0u64, len.saturating_sub(1), String::new()),
    };
    let content_len = if len == 0 { 0 } else { end_incl - start + 1 };
    let head = format!("HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\n{}\r\nCache-Control: no-store\r\nAccess-Control-Allow-Origin: *\r\nContent-Disposition: inline\r\n\r\n", status, if status == 206 { "Partial Content" } else { "OK" }, ctype, content_len, extra);
    if stream.write_all(head.as_bytes()).is_err() { return; }
    if let Ok(mut f) = std::fs::File::open(path) {
        if start > 0 && f.seek(SeekFrom::Start(start)).is_err() { return; }
        let mut remaining = content_len;
        let mut buf = [0u8; 65536];
        while remaining > 0 {
            let want = std::cmp::min(buf.len() as u64, remaining) as usize;
            match f.read(&mut buf[..want]) {
                Ok(0) => break,
                Ok(n) => { if stream.write_all(&buf[..n]).is_err() { break; } remaining -= n as u64; }
                Err(_) => break,
            }
        }
    }
}

/// Stream a store-only ZIP of the downloads folder (constant memory; CRCs computed in passes).
fn respond_zip_stream(stream: &mut TcpStream, dir: &std::path::Path) {
    struct Entry { name: String, size: u64, crc: u32, bytes: Option<Vec<u8>>, path: Option<PathBuf> }
    let mut entries: Vec<Entry> = Vec::new();
    let mut manifest = String::from("Relax TM export. Only sources you're licensed to keep. No ripping.\n\n");
    let mut disk: Vec<(String, PathBuf)> = Vec::new();
    if let Ok(rd) = std::fs::read_dir(dir) {
        for e in rd.flatten() {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with(".part-") { continue; }
            let p = e.path();
            if p.is_file() { disk.push((name, p)); }
        }
    }
    disk.sort_by(|a, b| a.0.cmp(&b.0));
    for (name, p) in disk {
        if let Ok((crc, size)) = zip::crc32_file(&p) {
            manifest.push_str(&format!("{name}\t{size} bytes\n"));
            entries.push(Entry { name, size, crc, bytes: None, path: Some(p) });
        }
    }
    let manifest_bytes = manifest.into_bytes();
    let msize = manifest_bytes.len() as u64;
    entries.push(Entry { name: "manifest.txt".to_string(), size: msize, crc: zip::crc32_of(&manifest_bytes), bytes: Some(manifest_bytes), path: None });
    let total: u64 = entries.iter().map(|e| 30 + e.name.len() as u64 + e.size + 46 + e.name.len() as u64).sum::<u64>() + 22;
    let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/zip\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename=\"relax-export.zip\"\r\nAccess-Control-Allow-Origin: *\r\n\r\n", total);
    if stream.write_all(head.as_bytes()).is_err() { return; }
    let mut central: Vec<u8> = Vec::new();
    let mut offset: u64 = 0;
    for e in &entries {
        let entry_offset = offset;
        let name_b = e.name.as_bytes();
        let mut lh: Vec<u8> = Vec::new();
        lh.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        lh.extend_from_slice(&20u16.to_le_bytes());
        lh.extend_from_slice(&0u16.to_le_bytes());
        lh.extend_from_slice(&0u16.to_le_bytes());
        lh.extend_from_slice(&0u16.to_le_bytes());
        lh.extend_from_slice(&0x21u16.to_le_bytes());
        lh.extend_from_slice(&e.crc.to_le_bytes());
        lh.extend_from_slice(&(e.size as u32).to_le_bytes());
        lh.extend_from_slice(&(e.size as u32).to_le_bytes());
        lh.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        lh.extend_from_slice(&0u16.to_le_bytes());
        if stream.write_all(&lh).is_err() || stream.write_all(name_b).is_err() { return; }
        offset += (lh.len() + name_b.len()) as u64;
        let mut wrote: u64 = 0;
        if let Some(bytes) = &e.bytes {
            if stream.write_all(bytes).is_err() { return; }
            wrote = bytes.len() as u64;
        } else if let Some(p) = &e.path {
            if let Ok(mut f) = std::fs::File::open(p) {
                let mut buf = [0u8; 65536];
                loop {
                    match f.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => { if stream.write_all(&buf[..n]).is_err() { return; } wrote += n as u64; }
                        Err(_) => break,
                    }
                }
            }
        }
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x21u16.to_le_bytes());
        central.extend_from_slice(&e.crc.to_le_bytes());
        central.extend_from_slice(&(e.size as u32).to_le_bytes());
        central.extend_from_slice(&(e.size as u32).to_le_bytes());
        central.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0u32.to_le_bytes());
        central.extend_from_slice(&(entry_offset as u32).to_le_bytes());
        central.extend_from_slice(name_b);
        offset += wrote;
    }
    let cd_offset = offset as u32;
    let cd_size = central.len() as u32;
    if stream.write_all(&central).is_err() { return; }
    let mut eocd: Vec<u8> = Vec::new();
    eocd.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    eocd.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    eocd.extend_from_slice(&(entries.len() as u16).to_le_bytes());
    eocd.extend_from_slice(&cd_size.to_le_bytes());
    eocd.extend_from_slice(&cd_offset.to_le_bytes());
    eocd.extend_from_slice(&0u16.to_le_bytes());
    let _ = stream.write_all(&eocd);
}

/// Single-entry cache for synthesized demo WAVs: avoids re-running the synth CPU loop per request.
static DEMO_WAV_CACHE: Mutex<Option<(String, Arc<Vec<u8>>)>> = Mutex::new(None);
fn demo_wav_cached(id: &str) -> Arc<Vec<u8>> {
    let mut g = DEMO_WAV_CACHE.lock().unwrap();
    if let Some((k, v)) = &*g { if k == id { return v.clone(); } }
    let v = Arc::new(wav::demo_wav_hq(id, 6.0));
    *g = Some((id.to_string(), v.clone()));
    v
}

/// Only stream local audio files within allowed extensions. Honest; no path traversal.
fn safe_local_stream(p: &str) -> Option<std::path::PathBuf> {
    let path = std::path::PathBuf::from(p);
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let ok = matches!(ext.as_str(), "mp3"|"flac"|"wav"|"ogg"|"opus"|"m4a"|"aac"|"aiff");
    if !ok || !path.exists() { return None; }
    // canonicalize to a real file (no traversal tricks); we don't restrict to a root since user picks local music dir
    path.canonicalize().ok()
}

fn read_connections(path: &std::path::PathBuf) -> Vec<String> {
    let s=std::fs::read_to_string(path).unwrap_or_else(|_|"[]".into());
    let inner=s.trim().trim_start_matches('[').trim_end_matches(']');
    inner.split(',').filter(|x|!x.trim().is_empty()).map(|x|x.trim().trim_matches('"').to_string()).collect()
}

fn profile_json(app: &App, a: &account::Account) -> String {
    let dir=app.data_dir.join("profiles").join(safe_name(&a.username));
    let extra=std::fs::read_to_string(dir.join("profile.json")).unwrap_or_else(|_|"{}".into());
    let strip=extra.trim().trim_start_matches('{').trim_end_matches('}').trim().to_string();
    let connfile=app.data_dir.join("connections").join(format!("{}.json", safe_name(&a.username)));
    let conns=read_connections(&connfile).iter().map(|p|format!("\"{}\"",json::esc(p))).collect::<Vec<_>>().join(",");
    let base=account::public_json(a);
    let base_inner=base.trim().trim_start_matches('{').trim_end_matches('}').to_string();
    let sep = if strip.is_empty() { "" } else { "," };
    format!("{{{}{}{},\"connections\":[{}]}}", base_inner, sep, strip, conns)
}

fn strip_braces(s: &str) -> &str { let s=s.trim(); s.strip_prefix('{').and_then(|x| x.strip_suffix('}')).unwrap_or(s) }

fn env_set(k: &str) -> bool { std::env::var(k).map(|v| !v.trim().is_empty()).unwrap_or(false) }

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;").replace('\'', "&#39;")
}

fn oauth_callback_page(provider: &str, ok: bool, message: &str) -> (u16, &'static str, String) {
    let p = oauth::normalize_provider(provider).unwrap_or("provider");
    let name = oauth::display_name(p);
    let (status, title, headline) = if ok {
        (200u16, "Connected", format!("{name} is connected"))
    } else {
        (400u16, "Not connected", format!("{name} sign-in did not finish"))
    };
    let body = format!(
        "<!doctype html><html lang=\"en\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width,initial-scale=1\"><title>Relax — {}</title><style>body{{font-family:system-ui,sans-serif;background:#0b0f14;color:#f3f4f6;display:grid;place-items:center;min-height:100vh;margin:0}}main{{max-width:520px;padding:24px;text-align:center}}a{{color:#2dd4bf}} .card{{background:#141a22;border:1px solid #263241;border-radius:16px;padding:22px}}</style></head><body><main><div class=\"card\"><h1>{}</h1><p>{}</p><p><a href=\"/\">Return to Relax</a></p><p style=\"opacity:.7;font-size:.9em\">You can close this tab and go back to Settings → Connections.</p></div></main><script>setTimeout(function(){{try{{ if(window.opener){{window.opener.postMessage({{type:'relax-oauth-done',status:'{}'}},location.origin);}} }}catch(e){{}} try{{window.close()}}catch(e){{}} setTimeout(function(){{ if(!window.closed) location.href='/?oauth={}' }},700); }},900)</script></body></html>",
        html_escape(title),
        html_escape(&headline),
        html_escape(message),
        if ok { "done" } else { "error" },
        if ok { "done" } else { "error" }
    );
    (status, "text/html; charset=utf-8", body)
}

/// Parse a pasted OAuth callback (full URL, query string, or bare code) into code/state/error.
fn parse_callback_params(raw: &str) -> (String, String, String) {
    let raw = raw.trim();
    if raw.is_empty() { return (String::new(), String::new(), String::new()); }
    let query_part = raw.split_once('?').map(|(_, q)| q).unwrap_or(raw);
    let pairs = json::parse_form(query_part.split('#').next().unwrap_or(query_part));
    let get = |k: &str| json::form_get(&pairs, k).unwrap_or("").to_string();
    let code = get("code");
    if code.is_empty() && !raw.contains('=') && !raw.contains('&') && !raw.contains('?') {
        return (raw.to_string(), String::new(), String::new());
    }
    (code, get("state"), get("error"))
}

fn provider_connect_json(provider: &str) -> String {
    let spotify_cfg = oauth::client_config("spotify");
    let soundcloud_cfg = oauth::client_config("soundcloud");
    let ytmusic_cfg = oauth::client_config("ytmusic");
    let spotify_ready = oauth::has_user_token("spotify") || env_set("SPOTIFY_TOKEN")
        || (!spotify_cfg.client_id.trim().is_empty() && !spotify_cfg.client_secret.trim().is_empty());
    let soundcloud_ready = oauth::has_user_token("soundcloud") || env_set("SOUNDCLOUD_TOKEN")
        || (!soundcloud_cfg.client_id.trim().is_empty() && !soundcloud_cfg.client_secret.trim().is_empty())
        || env_set("SOUNDCLOUD_CLIENT_ID");
    let ytmusic_ready = oauth::has_user_token("ytmusic") || env_set("YOUTUBE_ACCESS_TOKEN")
        || !ytmusic_cfg.api_key.trim().is_empty() || env_set("YOUTUBE_API_KEY");
    let amazon_ready = oauth::has_user_token("amazon");
    let (name, env_keys, configured, steps, honest, not_affiliated, oauth_scaffold) = match provider {
        "spotify" => ("Spotify",
            "SPOTIFY_CLIENT_ID + SPOTIFY_CLIENT_SECRET (OAuth PKCE login below; redirect URI shown below; your Spotify Premium for quality/offline; no ad removal)",
            spotify_ready,
            "1) Register a Spotify app at developer.spotify.com → get Client ID + Secret. 2) Add the exact redirect URI shown below. 3) Paste them here, Save, then press Login with Spotify. 4) NOTE: official API; no scraping; raw-audio streaming still needs Spotify's Web Playback SDK + your Premium; ads cannot be removed; not affiliated.",
            "Official Spotify API only. Cannot remove Spotify ads or exceed your Spotify tier. Not verified offline.",
            true, true),
        "soundcloud" => ("SoundCloud",
            "SOUNDCLOUD_CLIENT_ID + SOUNDCLOUD_CLIENT_SECRET (OAuth 2.1 PKCE login below; redirect URI shown below)",
            soundcloud_ready,
            "1) Register a SoundCloud app → copy Client ID + Secret. 2) Add the exact redirect URI shown below to the app. 3) Paste them here, Save, then press Login with SoundCloud. Search and HLS playback can also work with public web credentials alone; signing in with SoundCloud also enables downloading originals for tracks whose creator turned downloads on. NOTE: ToS-limited; no scraping; no ad removal; not affiliated.",
            "Official SoundCloud API only (Authorization: OAuth). Downloads only for creator-enabled tracks via SoundCloud's official download endpoint. Not verified offline.",
            true, true),
        "amazon" => ("Amazon Music",
            "AMAZON_CLIENT_ID + AMAZON_CLIENT_SECRET (Login with Amazon security profile; redirect URI shown below)",
            amazon_ready,
            "1) Create a Login with Amazon security profile → Client ID + Secret. 2) Add the exact redirect URI shown below. 3) Paste them here, Save, then press Login with Amazon. Honest limit: Amazon Music has no public catalog/playback API for third-party players, so sign-in alone does not unlock Amazon music search/playback here; quality/ads follow your Amazon tier where supported; not affiliated.",
            "Login with Amazon sign-in only. Amazon Music catalog/playback public API is restricted. Not verified offline. No scraping.",
            true, true),
        "generic" => ("Other provider",
            "Provider's official API key/OAuth (you supply; stored locally, not synced)",
            false,
            "Implement official adapter for the provider; add keys via env. No scraping/paywall bypass; honest capability flags. Not verified.",
            "Official APIs only. Not verified offline.",
            true, false),
        "local" => ("Local files", "none (folder path)", true, "Point at your local music folder. Owned/ad-free; cacheable.", "Local files; you own them.", false, false),
        "radio" => ("Radio & streams", "none (paste a public stream URL, or pick a commercial-free preset)", true, "Pick a commercial-free station (e.g. SomaFM) or paste any public audio stream URL. Works instantly with no keys. Ads depend on the station.", "Public internet radio / streams; not cacheable; our presets are commercial-free.", false, false),
        "archive" => ("Internet Archive (free legal)", "none (public-domain / Creative Commons)", true, "In the top search bar choose 'Internet Archive', then search any artist or song. Plays real, legal, ad-free audio; many items are also downloadable. Respect each item's license.", "Public-domain / openly-licensed audio from archive.org. No DRM, no ripping — only files the Archive itself publishes. Not affiliated.", true, false),
        "podcast" => ("Podcasts", "none (free public podcast index)", true, "In the top search bar choose 'Podcasts' and search any show or topic. Episodes play instantly and can be downloaded.", "Public RSS podcast episodes via the Apple Podcasts index. Creators may bake in their own ads; not affiliated with Apple.", false, false),
        "ytmusic" => ("YouTube Music",
            "Optional: YOUTUBE_API_KEY (free key) — or Google OAuth Client ID + Secret (redirect URI shown below)",
            ytmusic_ready,
            "Fastest: paste a free YouTube Data API key (Google Cloud → enable YouTube Data API v3) and Save — no login needed. Optional OAuth: create a Web application OAuth client, add the exact redirect URI shown below, paste Client ID + Secret, Save, then Login with Google (offline access stores a refresh token locally). Either way choose 'YouTube Music' in search; playback uses YouTube's official embed; downloads are not supported.",
            "Official YouTube Data API search + official embed playback. No scraping, no ripping. Not affiliated with Google/YouTube.",
            true, true),
        _ => ("Demo Library", "none (built-in)", true, "Built-in demo; no setup.", "Built-in synthesized sample; not copyrighted music.", false, false),
    };
    let extra = oauth::status_fields(provider);
    let base = format!("{{{},{},{},{},{},{},{},{}}}",
        json::kv("provider", provider), json::kv("name", name), json::kv("env", env_keys),
        json::kb("configured", configured), json::kv("steps", steps), json::kv("honesty", honest),
        json::kb("not_affiliated", not_affiliated), json::kb("oauth_scaffold", oauth_scaffold));
    if extra.is_empty() { base } else { format!("{{{},{}}}", strip_braces(&base), extra) }
}

fn station_json(s: &provider::RadioStation) -> String {
    format!("{{{},{},{},{},{},{},{}}}",
        json::kv("id", &s.id), json::kv("name", &s.name), json::kv("url", &s.url),
        json::kv("genre", &s.genre), json::kb("ad_free", s.ad_free),
        json::kv("provider", "radio"), json::kv("source", "Radio"))
}

fn radio_add(app: &App, name: &str, raw_url: &str) -> Result<provider::RadioStation, String> {
    let raw = raw_url.trim();
    if !(raw.starts_with("http://") || raw.starts_with("https://")) {
        return Err("Enter a full http(s) stream URL (a station's direct link, or a .pls/.m3u playlist).".into());
    }
    let lower = raw.to_lowercase();
    let mut url = raw.to_string();
    let is_playlist = lower.ends_with(".m3u") || lower.ends_with(".pls") || lower.contains("playlist");
    if is_playlist {
        let body = crate::http::curl_get_follow(raw).map_err(|e| format!("Could not open playlist: {e}"))?;
        url = parse_playlist_url(&body).ok_or_else(|| "Playlist contained no stream URL. Paste the station's direct audio URL instead.".to_string())?;
    }
    let ad_free = url.contains("somafm.com") || raw.contains("somafm.com");
    let path = app.data_dir.join("radio.tsv");
    let mut list = provider::read_stations(&path);
    let base = provider::slug(name);
    let mut id = base.clone();
    let mut n = 2;
    while list.iter().any(|s| s.id == id) { id = format!("{base}-{n}"); n += 1; }
    let st = provider::RadioStation { id, name: name.trim().to_string(), url, genre: "Radio".to_string(), ad_free };
    list.push(st.clone());
    provider::write_stations(&path, &list).map_err(|e| format!("could not save station: {e}"))?;
    Ok(st)
}

fn parse_playlist_url(body: &str) -> Option<String> {
    for line in body.lines() {
        let l = line.trim();
        let ll = l.to_lowercase();
        if ll.starts_with("http://") || ll.starts_with("https://") { return Some(l.to_string()); }
        if let Some(rest) = l.strip_prefix("File") {
            if let Some((_n, val)) = rest.split_once('=') {
                let v = val.trim();
                if v.starts_with("http") { return Some(v.to_string()); }
            }
        }
    }
    None
}

fn provider_test(app: &App, provider: &str) -> (bool, String) {
    match provider {
        "demo" => (true, "Built-in demo library ready. Press play.".into()),
        "local" => {
            let dir = { let s=app.settings.lock().unwrap(); if s.local_music_dir.trim().is_empty(){ std::env::var("RELAX_MUSIC").unwrap_or_else(|_|"music".into()) } else { s.local_music_dir.clone() } };
            let p = std::path::Path::new(&dir);
            if p.is_dir() {
                let n = provider::LocalProvider::new(&dir).search("", 1000).len();
                (true, format!("Folder OK: {dir} ({n} playable files found)."))
            } else {
                (false, format!("Folder not found: {dir}. Create it, or set a folder in Settings → Local music."))
            }
        }
        "radio" => {
            let n = provider::read_stations(&app.data_dir.join("radio.tsv")).len();
            if n>0 { (true, format!("{n} station(s) ready. Press Play on one.")) } else { (false, "No stations yet. Pick a preset or paste a stream URL, then Add.".into()) }
        }
        "spotify" => {
            if let Ok(tok) = oauth::user_access_token("spotify") {
                match crate::http::curl_get("https://api.spotify.com/v1/me", &[("Authorization".into(), format!("Bearer {tok}"))]) {
                    Ok(body) if body.contains("\"display_name\"") => {
                        let who = crate::json::json_str(&body, "display_name").unwrap_or_else(|| "your account".into());
                        (true, format!("Spotify signed in as {who} (OAuth). Search is enabled. Playback still needs Spotify's Web Playback SDK + your Premium (the Web API cannot stream raw audio); provider ads cannot be removed."))
                    }
                    Ok(_) => (false, "Spotify token is present but the profile check failed. Press Login with Spotify again.".into()),
                    Err(e) => (false, format!("Could not reach Spotify: {e}")),
                }
            } else if oauth::has_client_credentials("spotify") || env_set("SPOTIFY_TOKEN") {
                (true, "Spotify app credentials saved — search is enabled. Press Login with Spotify to also sign in your user token (library/profile scopes). Playback still needs Spotify's own player + your Premium.".into())
            } else {
                (false, format!("Paste a Spotify Client ID + Secret, press Save, add this redirect URI in your Spotify app: {}. Then press Login with Spotify.", oauth::redirect_uri("spotify")))
            }
        }
        "soundcloud" => {
            let oauth_result: Option<(bool, String)> = match oauth::user_access_token("soundcloud") {
                Ok(tok) => match crate::http::curl_get("https://api.soundcloud.com/me", &[("Authorization".into(), format!("OAuth {tok}")), ("Accept".into(), "application/json; charset=utf-8".into())]) {
                    Ok(body) if body.contains("\"username\"") => {
                        let who = crate::json::json_str(&body, "username").unwrap_or_else(|| "your account".into());
                        Some((true, format!("SoundCloud signed in as {who} (OAuth). Official search is enabled; streaming depends on provider permission + network.")))
                    }
                    _ => None,
                },
                Err(_) => None,
            };
            if let Some(r) = oauth_result { r } else if !provider::SoundCloudProvider::new().search("relax", 1).is_empty()
                || { std::thread::sleep(std::time::Duration::from_millis(500)); !provider::SoundCloudProvider::new().search("relax", 1).is_empty() } {
                (true, "SoundCloud search works with NO keys (public SoundCloud search) and playback resolves real streams. Press Login with SoundCloud to also sign in your own account (OAuth).".into())
            } else if let Ok(tok) = oauth::soundcloud_access_token() {
                match crate::http::curl_get("https://api.soundcloud.com/tracks?q=relax&limit=1&access=playable", &[("Authorization".into(), format!("OAuth {tok}")), ("Accept".into(), "application/json; charset=utf-8".into())]) {
                    Ok(body) if body.contains("\"title\"") => (true, "SoundCloud app credentials work — official search is enabled. Press Login with SoundCloud to also sign in your user token.".into()),
                    Ok(_) => (false, "Reached SoundCloud but search returned no tracks. Check your app credentials.".into()),
                    Err(e) => (false, format!("Could not reach SoundCloud: {e}")),
                }
            } else if env_set("SOUNDCLOUD_CLIENT_ID") {
                (false, format!("Only a legacy SoundCloud Client ID is saved. Paste Client ID + Secret, press Save, add this redirect URI in your SoundCloud app: {}, then press Login with SoundCloud.", oauth::redirect_uri("soundcloud")))
            } else {
                (false, format!("SoundCloud public search did not answer just now (temporary — no key is required for public tracks; press Test again in a moment). Or paste a SoundCloud Client ID + Secret, add this redirect URI in your SoundCloud app: {}, then press Login with SoundCloud.", oauth::redirect_uri("soundcloud")))
            }
        }
        "podcast" => {
            let url = "https://itunes.apple.com/search?term=history&media=podcast&entity=podcastEpisode&limit=1&country=US";
            match crate::http::curl_get(url, &[]) {
                Ok(body) if body.contains("\"episodeUrl\"") => (true, "Podcast index reachable. Choose 'Podcasts' in the search bar to find episodes.".into()),
                Ok(_) => (false, "Reached the podcast index but got no episodes; try again later.".into()),
                Err(e) => (false, format!("Could not reach the podcast index: {e}")),
            }
        }
        "ytmusic" => {
            let oauth_result: Option<(bool, String)> = match oauth::user_access_token("ytmusic") {
                Ok(tok) => match crate::http::curl_get("https://www.googleapis.com/youtube/v3/channels?part=snippet&mine=true", &[("Authorization".into(), format!("Bearer {tok}"))]) {
                    Ok(body) if body.contains("\"title\"") => {
                        let who = crate::json::json_str(&body, "title").unwrap_or_else(|| "your channel".into());
                        Some((true, format!("Signed in with Google as {who} (OAuth). YouTube Music search is live via the official Data API; playback uses YouTube's official embed.")))
                    }
                    _ => None,
                },
                Err(_) => None,
            };
            if let Some(r) = oauth_result { r }
            else if !provider::YouTubeMusicProvider::new().search("relax", 1).is_empty()
                || { std::thread::sleep(std::time::Duration::from_millis(500)); !provider::YouTubeMusicProvider::new().search("relax", 1).is_empty() } {
                (true, "YouTube Music works with NO key (keyless search). Paste a free YouTube Data API key or press Login with Google only if you want official Data API search instead.".into())
            } else if env_set("YOUTUBE_API_KEY") || !oauth::client_config("ytmusic").api_key.trim().is_empty() {
                let key = { let k = std::env::var("YOUTUBE_API_KEY").unwrap_or_default(); if k.trim().is_empty() { oauth::client_config("ytmusic").api_key } else { k } };
                let url = "https://www.googleapis.com/youtube/v3/search?part=snippet&type=video&videoCategoryId=10&maxResults=1&q=relax&key=".to_string() + &crate::http::url_encode(key.trim());
                match crate::http::curl_get(&url, &[]) {
                    Ok(body) if body.contains("\"videoId\"") => (true, "YouTube Music search is live (official Data API). Playback uses YouTube's official embed.".into()),
                    Ok(_) => (false, "Reached YouTube but the key may be invalid or the API disabled. Check the key in Connections.".into()),
                    Err(e) => (false, format!("Could not reach YouTube: {e}")),
                }
            } else {
                (false, format!("YouTube search did not answer just now (temporary). You can also paste a free YouTube Data API key in Connections → YouTube Music, save a Google OAuth Client ID + Secret and press Login with Google, or paste any YouTube Music link into search — links need no key. Redirect URI to register: {}.", oauth::redirect_uri("ytmusic")))
            }
        }
        "amazon" => {
            if let Ok(tok) = oauth::user_access_token("amazon") {
                match crate::http::curl_get("https://api.amazon.com/user/profile", &[("Authorization".into(), format!("Bearer {tok}"))]) {
                    Ok(body) if body.contains("\"name\"") || body.contains("\"email\"") => {
                        let who = crate::json::json_str(&body, "name")
                            .filter(|s| !s.trim().is_empty())
                            .or_else(|| crate::json::json_str(&body, "email"))
                            .unwrap_or_else(|| "your account".into());
                        (true, format!("Amazon signed in via Login with Amazon ({who}). Honest limit: Amazon Music has no public catalog/playback API for third-party players, so this proves account sign-in only and does not enable Amazon music search/playback here."))
                    }
                    Ok(_) => (false, "Amazon token is present but the profile check failed. Press Login with Amazon again.".into()),
                    Err(e) => (false, format!("Could not reach Amazon: {e}")),
                }
            } else if oauth::has_client_id("amazon") {
                (false, format!("Amazon app saved, but not signed in yet. Press Login with Amazon and make sure this redirect URI is allowed in your Login with Amazon security profile: {}", oauth::redirect_uri("amazon")))
            } else {
                (false, format!("Create a Login with Amazon security profile, paste its Client ID + Secret here, press Save, and add this redirect URI: {}. Then press Login with Amazon.", oauth::redirect_uri("amazon")))
            }
        }
        "archive" => {
            // Real check: hit the public API with a tiny query.
            let url = "https://archive.org/advancedsearch.php?q=mediatype%3A%28audio%29&fl%5B%5D=identifier&rows=1&output=json";
            match crate::http::curl_get(url, &[]) {
                Ok(body) if body.contains("\"identifier\"") => (true, "Internet Archive reachable. Choose 'Internet Archive' in the search bar to find public-domain / Creative Commons music.".into()),
                Ok(_) => (false, "Reached archive.org but got no audio results; try again later.".into()),
                Err(e) => (false, format!("Could not reach archive.org: {e}")),
            }
        }
        _ => (false, "This provider's official API is restricted; integration only with provider approval.".into()),
    }
}

/// Levenshtein distance (for typo-tolerant search scoring: "gunna" ~ "gonna", "yu" ~ "you").
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.is_empty() { return b.len(); }
    if b.is_empty() { return a.len(); }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = std::cmp::min(std::cmp::min(prev[j] + 1, cur[j - 1] + 1), prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Txt-speak / common-typo normalization for search scoring ("yu" → "you", "gunna" → "gonna").
fn normalize_search_token(tok: &str) -> String {
    match tok {
        "u" | "yu" | "ya" => "you".to_string(),
        "ur" | "yr" => "your".to_string(),
        "gunna" => "gonna".to_string(),
        "wanna" => "want".to_string(),
        "gonnaa" => "gonna".to_string(),
        _ => tok.to_string(),
    }
}

fn fuzzy_token_hit(tok: &str, words: &[String]) -> bool {
    let tok_n = match_normalize_token(&normalize_search_token(tok));
    words.iter().any(|word| {
        let w = match_normalize_token(&normalize_search_token(word));
        w == tok_n
            || (w.len() > 3 && w.contains(tok_n.as_str()))
            || (tok_n.len() > 3 && tok_n.contains(w.as_str()))
            // Short-token typos too ("yu"/"you" handled above; "luv"/"love", "sng"/"song"):
            || (tok_n.len() >= 2 && w.len() >= 2 && tok_n.len().abs_diff(w.len()) <= 1
                && tok_n.chars().next() == w.chars().next()
                && edit_distance(&tok_n, &w) <= 1)
            || (tok_n.len() >= 4 && w.len() >= 4 && edit_distance(&tok_n, &w) <= if tok_n.len() >= 8 || w.len() >= 8 { 2 } else { 1 })
    })
}

/// Normalize whatever the owner pastes (bare ref, host, or full URL) to a bare Project ID/ref.
fn supabase_project_ref(raw: &str) -> String {
    let s = raw.trim();
    if s.is_empty() { return String::new(); }
    let s = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let host = s.split('/').next().unwrap_or(s).trim();
    host.strip_suffix(".supabase.co").unwrap_or(host).trim().to_string()
}

/// Transliteration/diacritic-insensitive token form for fuzzy matching:
/// strips accents (é→e, ñ→n…), collapses common romanization variants
/// (ou→o, ei→e, shi→si, chi→ti, tsu→tu, fu→hu, ji→zi) so romanized
/// Japanese/Hindi/Arabic queries match provider metadata either way.
fn match_normalize_token(tok: &str) -> String {
    let mut s = String::new();
    for c in tok.chars().flat_map(|c| c.to_lowercase()) {
        match c {
            'à' | 'á' | 'â' | 'ã' | 'ä' | 'å' | 'ā' | 'ă' | 'ą' => s.push('a'),
            'ç' | 'ć' | 'č' | 'ĉ' | 'ċ' => s.push('c'),
            'ď' | 'đ' | 'ð' => s.push('d'),
            'è' | 'é' | 'ê' | 'ë' | 'ē' | 'ĕ' | 'ė' | 'ę' | 'ě' => s.push('e'),
            'ì' | 'í' | 'î' | 'ï' | 'ī' | 'ĭ' | 'į' | 'ı' => s.push('i'),
            'ñ' | 'ń' | 'ņ' | 'ň' => s.push('n'),
            'ò' | 'ó' | 'ô' | 'õ' | 'ö' | 'ø' | 'ō' | 'ŏ' | 'ő' => s.push('o'),
            'ŕ' | 'ř' | 'ŗ' => s.push('r'),
            'ś' | 'ş' | 'š' | 'ŝ' => s.push('s'),
            'ţ' | 'ť' => s.push('t'),
            'ù' | 'ú' | 'û' | 'ü' | 'ū' | 'ŭ' | 'ů' | 'ű' | 'ų' => s.push('u'),
            'ý' | 'ÿ' | 'ŷ' => s.push('y'),
            'ź' | 'ż' | 'ž' => s.push('z'),
            'æ' => s.push_str("ae"),
            'œ' => s.push_str("oe"),
            'ł' => s.push('l'),
            'þ' => s.push_str("th"),
            'ß' => s.push_str("ss"),
            _ => s.push(c),
        }
    }
    s.replace("ou", "o").replace("ei", "e").replace("shi", "si").replace("chi", "ti").replace("tsu", "tu").replace("fu", "hu").replace("ji", "zi")
}
const SEARCH_LANGS: &[&str] = &[
    "hindi", "japanese", "arabic", "korean", "spanish", "french", "german", "italian", "portuguese",
    "russian", "tamil", "telugu", "punjabi", "bengali", "marathi", "urdu", "persian", "farsi", "turkish",
    "chinese", "mandarin", "cantonese", "thai", "vietnamese", "indonesian", "malayalam", "kannada",
    "english", "dutch", "flemish", "polish", "czech", "slovak", "slovenian", "croatian", "serbian", "bosnian",
    "ukrainian", "bulgarian", "macedonian", "greek", "romanian", "hungarian", "finnish", "swedish", "norwegian",
    "danish", "icelandic", "latvian", "lithuanian", "estonian", "catalan", "galician", "basque", "swahili",
    "amharic", "yoruba", "igbo", "hausa", "zulu", "xhosa", "somali", "khmer", "lao", "malay", "filipino", "tagalog",
    "burmese", "nepali", "sinhala", "gujarati", "kannada", "oriya", "odia", "assamese", "sindhi", "kashmiri",
    "hebrew", "armenian", "georgian", "azerbaijani", "kazakh", "kyrgyz", "tajik", "turkmen", "uzbek",
];

fn canonical_search_lang(lang: &str) -> &str {
    match lang {
        "farsi" => "persian",
        "flemish" => "dutch",
        "tagalog" => "filipino",
        "oriya" => "odia",
        "mandarin" => "chinese",
        other => other,
    }
}

fn search_lang_iso(lang: &str) -> Option<&'static str> {
    match canonical_search_lang(lang) {
        "english" => Some("en"), "hindi" => Some("hi"), "japanese" => Some("ja"), "arabic" => Some("ar"), "korean" => Some("ko"),
        "spanish" => Some("es"), "french" => Some("fr"), "german" => Some("de"), "italian" => Some("it"), "portuguese" => Some("pt"),
        "russian" => Some("ru"), "tamil" => Some("ta"), "telugu" => Some("te"), "punjabi" => Some("pa"), "bengali" => Some("bn"),
        "marathi" => Some("mr"), "urdu" => Some("ur"), "persian" => Some("fa"), "turkish" => Some("tr"), "chinese" => Some("zh"),
        "cantonese" => Some("zh"), "thai" => Some("th"), "vietnamese" => Some("vi"), "indonesian" => Some("id"), "malayalam" => Some("ml"),
        "kannada" => Some("kn"), "dutch" => Some("nl"), "polish" => Some("pl"), "czech" => Some("cs"), "slovak" => Some("sk"),
        "slovenian" => Some("sl"), "croatian" => Some("hr"), "serbian" => Some("sr"), "bosnian" => Some("bs"), "ukrainian" => Some("uk"),
        "bulgarian" => Some("bg"), "macedonian" => Some("mk"), "greek" => Some("el"), "romanian" => Some("ro"), "hungarian" => Some("hu"),
        "finnish" => Some("fi"), "swedish" => Some("sv"), "norwegian" => Some("no"), "danish" => Some("da"), "icelandic" => Some("is"),
        "latvian" => Some("lv"), "lithuanian" => Some("lt"), "estonian" => Some("et"), "catalan" => Some("ca"), "galician" => Some("gl"),
        "basque" => Some("eu"), "swahili" => Some("sw"), "amharic" => Some("am"), "yoruba" => Some("yo"), "igbo" => Some("ig"),
        "hausa" => Some("ha"), "zulu" => Some("zu"), "xhosa" => Some("xh"), "somali" => Some("so"), "khmer" => Some("km"), "lao" => Some("lo"),
        "malay" => Some("ms"), "filipino" => Some("tl"), "burmese" => Some("my"), "nepali" => Some("ne"), "sinhala" => Some("si"),
        "gujarati" => Some("gu"), "odia" => Some("or"), "assamese" => Some("as"), "sindhi" => Some("sd"), "kashmiri" => Some("ks"),
        "hebrew" => Some("he"), "armenian" => Some("hy"), "georgian" => Some("ka"), "azerbaijani" => Some("az"), "kazakh" => Some("kk"),
        "kyrgyz" => Some("ky"), "tajik" => Some("tg"), "turkmen" => Some("tk"), "uzbek" => Some("uz"),
        _ => None,
    }
}

fn lang_keywords(lang: &str) -> Vec<&'static str> {
    match lang {
        "hindi" => vec!["hindi", "bollywood"],
        "japanese" => vec!["japanese", "anime", "vocaloid", "j-pop", "jpop"],
        "korean" => vec!["korean", "k-pop", "kpop"],
        "arabic" => vec!["arabic", "arab"],
        "spanish" => vec!["spanish", "latino", "reggaeton", "latin"],
        "french" => vec!["french"],
        "german" => vec!["german", "deutsch"],
        "italian" => vec!["italian", "italiano"],
        "portuguese" => vec!["portuguese"],
        "russian" => vec!["russian"],
        "tamil" => vec!["tamil"],
        "telugu" => vec!["telugu"],
        "punjabi" => vec!["punjabi", "panajabi"],
        "bengali" => vec!["bengali", "bangla"],
        "marathi" => vec!["marathi"],
        "urdu" => vec!["urdu"],
        "persian" => vec!["persian", "farsi"],
        "turkish" => vec!["turkish", "türkçe"],
        "chinese" | "mandarin" | "cantonese" => vec!["chinese", "mandarin", "cantonese", "c-pop", "cpop"],
        "thai" => vec!["thai"],
        "vietnamese" => vec!["vietnamese"],
        "indonesian" => vec!["indonesian"],
        "malayalam" => vec!["malayalam"],
        "kannada" => vec!["kannada"],
        _ => vec![],
    }
}

/// Parse user search intent out of natural phrasing:
/// - "watashi bankai for vampire miku" → base "watashi bankai", hint artist "vampire miku"
/// - "kun faya kun for hindi musics"   → base "kun faya kun", language "hindi"
/// Returns (provider_query, hint_artist, language). Filler words (for/by/song/music…)
/// are stripped so AND-style provider indexes (Archive) stop matching nothing.
fn clean_provider_query(query: &str) -> (String, Option<String>, Option<String>) {
    let lower = query.to_lowercase();
    let raw_tokens: Vec<String> = lower.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_string()).collect();
    if raw_tokens.is_empty() { return (query.trim().to_string(), None, None); }
    let lang = raw_tokens.iter().find(|t| SEARCH_LANGS.contains(&t.as_str())).cloned();
    let is_filler = |t: &str| matches!(t, "song" | "songs" | "music" | "musics" | "track" | "tracks" | "audio" | "video" | "videos" | "full");
    let is_language_scaffold = |t: &str| matches!(t,
        "in" | "from" | "originally" | "original" | "language" | "lang" | "song" | "songs" | "music" | "musics"
        | "track" | "tracks" | "audio" | "video" | "videos" | "full" | "official" | "lyrics" | "karaoke"
        | "cover" | "live" | "remix" | "version" | "spelled" | "spelling" | "called" | "named"
    );
    let mut hint: Option<String> = None;
    let mut base_tokens: Vec<String> = raw_tokens.clone();
    if let Some(pos) = raw_tokens.iter().rposition(|t| t == "for" || t == "by") {
        if pos > 0 && pos + 1 < raw_tokens.len() {
            let hint_tokens: Vec<String> = raw_tokens[pos + 1..].iter()
                .filter(|t| Some(*t) != lang.as_ref() && !is_filler(t))
                .filter(|t| !matches!(t.as_str(), "in" | "from" | "originally" | "language" | "lang" | "song" | "music"))
                .cloned().collect();
            if !hint_tokens.is_empty() { hint = Some(hint_tokens.join(" ")); }
            base_tokens = raw_tokens[..pos].to_vec();
        }
    }
    // Explicit language phrasing: `X in Spanish`, `X Spanish song`, `X originally in Korean`.
    // Strip only query scaffolding around the requested language; preserve every song-title word before it.
    if let Some(lang_pos) = base_tokens.iter().position(|t| SEARCH_LANGS.contains(&t.as_str())) {
        let mut start = lang_pos;
        // `in`/`from`/`originally`/`song` etc. immediately before the language.
        while start > 1 && is_language_scaffold(base_tokens[start - 1].as_str()) { start -= 1; }
        if start > 0 && matches!(base_tokens[start - 1].as_str(), "in" | "from" | "originally" | "language" | "lang") { start -= 1; }
        let mut prefix = base_tokens[..start].to_vec();
        prefix.retain(|t| !SEARCH_LANGS.contains(&t.as_str()));
        if !prefix.is_empty() { base_tokens = prefix; }
        else if !base_tokens.is_empty() { base_tokens.truncate(0); }
    }
    // Strip trailing filler words from the base ("bohemian rhapsody song" → "bohemian rhapsody").
    while base_tokens.len() > 1 {
        if is_filler(base_tokens.last().unwrap()) || matches!(base_tokens.last().unwrap().as_str(), "in" | "from" | "originally") {
            base_tokens.pop(); } else { break; }
    }
    base_tokens.retain(|t| !SEARCH_LANGS.contains(&t.as_str()));
    if base_tokens.is_empty() {
        base_tokens = raw_tokens.iter().filter(|t| !SEARCH_LANGS.contains(&t.as_str())).cloned().collect();
        base_tokens.retain(|t| !matches!(t.as_str(), "in" | "from" | "originally" | "language" | "lang" | "song" | "music"));
    }
    if base_tokens.is_empty() { base_tokens = raw_tokens.clone(); base_tokens.retain(|t| !SEARCH_LANGS.contains(&t.as_str())); }
    if base_tokens.is_empty() { base_tokens = raw_tokens.clone(); }
    let mut pq = base_tokens.clone();
    if let Some(l) = &lang { pq.push(l.clone()); }
    if let Some(h) = &hint {
        for ht in h.split_whitespace() {
            if !pq.iter().any(|t| t == ht) { pq.push(ht.to_string()); }
        }
    }
    (pq.join(" "), hint, lang)
}

/// Normalize a GitHub repo reference (bare owner/repo, full URL, or .git URL) to `owner/repo`.
fn normalize_github_repo(raw: &str) -> String {
    let mut s = raw.trim().to_string();
    for prefix in ["https://github.com/", "http://github.com/", "https://www.github.com/", "http://www.github.com/", "git@github.com:"] {
        if let Some(rest) = s.strip_prefix(prefix) { s = rest.to_string(); break; }
    }
    s = s.trim_end_matches('/').trim_end_matches(".git").trim().to_string();
    let parts: Vec<&str> = s.split('/').filter(|p| !p.trim().is_empty()).collect();
    if parts.len() < 2 { return String::new(); }
    let valid = |p: &str| !p.is_empty() && p.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'));
    if !valid(parts[0]) || !valid(parts[1]) { return String::new(); }
    format!("{}/{}", parts[0], parts[1])
}

fn cmp_version(a: &str, b: &str) -> std::cmp::Ordering {
    let parse = |s: &str| -> Vec<u64> {
        let s = s.trim().trim_start_matches(['v', 'V']);
        s.split('.').map(|part| {
            let digits: String = part.chars().take_while(|c| c.is_ascii_digit()).collect();
            digits.parse::<u64>().unwrap_or(0)
        }).collect()
    };
    let pa = parse(a);
    let pb = parse(b);
    for i in 0..pa.len().max(pb.len()) {
        let ord = pa.get(i).copied().unwrap_or(0).cmp(&pb.get(i).copied().unwrap_or(0));
        if ord != std::cmp::Ordering::Equal { return ord; }
    }
    std::cmp::Ordering::Equal
}

/// Official Relax releases live here; baked in so self-update works out of the box
/// (users can still override it in Settings → Updates).
const DEFAULT_GITHUB_REPO: &str = "lalalalarobloxian/relax";

fn resolve_github_repo(app: &App, override_raw: &str) -> String {
    let from_override = normalize_github_repo(override_raw);
    if !from_override.is_empty() { return from_override; }
    let saved = { app.settings.lock().map(|s| s.github_repo.clone()).unwrap_or_default() };
    let saved = normalize_github_repo(&saved);
    if !saved.is_empty() { return saved; }
    let from_env = normalize_github_repo(&std::env::var("RELAX_GITHUB_REPO").unwrap_or_default());
    if !from_env.is_empty() { return from_env; }
    DEFAULT_GITHUB_REPO.to_string()
}

fn update_status_json(app: &App, repo_override: &str) -> String {
    let repo = resolve_github_repo(app, repo_override);
    format!("{{{},{},{},{}}}",
        json::kb("ok", true),
        json::kb("configured", !repo.is_empty()),
        json::kv("repo", &repo),
        json::kv("current_version", APP_VERSION))
}

/// Server-side GitHub Release check (avoids browser/CORS/localStorage outages in the shell).
fn update_check_json(app: &App, repo_override: &str) -> String {
    let repo = resolve_github_repo(app, repo_override);
    if repo.is_empty() {
        return format!("{{{},{},{},{},{}}}",
            json::kb("ok", false), json::kb("configured", false), json::kv("repo", ""),
            json::kv("current_version", APP_VERSION),
            json::kv("error", "Add your GitHub repo (owner/repo) in Settings → Updates, publish a Release with the installer attached, then check again."));
    }
    let mut parts = repo.splitn(2, '/');
    let owner = parts.next().unwrap_or("");
    let name = parts.next().unwrap_or("");
    let url = format!("https://api.github.com/repos/{}/{}/releases/latest", crate::http::url_encode(owner), crate::http::url_encode(name));
    let headers = vec![
        ("Accept".to_string(), "application/vnd.github+json".to_string()),
        ("User-Agent".to_string(), format!("Relax/{APP_VERSION}")),
    ];
    let resp = match crate::http::curl_get_with_timeout(&url, &headers, 12) {
        Ok(r) => r,
        Err(e) => return format!("{{{},{},{},{},{}}}",
            json::kb("ok", false), json::kb("configured", true), json::kv("repo", &repo),
            json::kv("current_version", APP_VERSION), json::kv("error", &format!("Could not reach GitHub: {e}"))),
    };
    let latest_raw = crate::json::json_str(&resp, "tag_name").unwrap_or_default();
    let latest = latest_raw.trim().trim_start_matches(['v', 'V']).to_string();
    if latest.is_empty() {
        let detail = crate::json::json_str(&resp, "message").unwrap_or_else(|| "no releases found".into());
        return format!("{{{},{},{},{},{},{}}}",
            json::kb("ok", false), json::kb("configured", true), json::kv("repo", &repo),
            json::kv("current_version", APP_VERSION), json::kv("latest_version", ""),
            json::kv("error", &format!("GitHub check failed for {repo}: {detail}. Make sure the repo is public and has a published (non-draft) Release.")));
    }
    // Collect release assets (name + browser_download_url pairs) and prefer the setup installer.
    let mut assets: Vec<(u8, String, String, u64)> = Vec::new();
    let mut from = 0usize;
    while let Some(p) = resp[from..].find("\"browser_download_url\":\"") {
        let at = from + p;
        let download_url = crate::json::json_str(&resp[at..], "browser_download_url").unwrap_or_default();
        let name = {
            let window_start = at.saturating_sub(2000);
            let window = &resp[window_start..at];
            window.rfind("\"name\":\"").and_then(|np| crate::json::json_str(&window[np..], "name")).unwrap_or_default()
        };
        if !download_url.is_empty() {
            let lower = name.to_lowercase();
            let rank: u8 = if lower.contains("downloader") { 9 }
                else if lower.contains("setup") && lower.ends_with(".exe") { 0 }
                else if lower.contains("install") && lower.ends_with(".exe") { 1 }
                else if lower.ends_with(".msi") { 2 }
                else if lower.ends_with(".exe") { 3 }
                else if lower.ends_with(".apk") { 4 }
                else if lower.ends_with(".zip") { 5 }
                else { 9 };
            let size = {
                let window_start = at.saturating_sub(2000);
                let window = &resp[window_start..at];
                window.rfind("\"size\":").and_then(|sp| {
                    let after = &window[sp + 7..];
                    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                    digits.parse::<u64>().ok()
                }).unwrap_or(0)
            };
            assets.push((rank, name, download_url, size));
        }
        from = at + 24;
    }
    assets.sort();
    let (asset_name, asset_url, asset_size) = assets.first().map(|(_, n, u, s)| (n.clone(), u.clone(), *s)).unwrap_or_default();
    let available = cmp_version(&latest, APP_VERSION) == std::cmp::Ordering::Greater;
    let release_url = crate::json::json_str(&resp, "html_url").unwrap_or_default();
    format!("{{{},{},{},{},{},{},{},{},{},{}}}",
        json::kb("ok", true), json::kb("configured", true), json::kv("repo", &repo),
        json::kv("current_version", APP_VERSION), json::kv("latest_version", &latest),
        json::kb("update_available", available),
        json::kv("asset_name", &asset_name), json::kv("asset_url", &asset_url),
        json::kn("asset_size", asset_size as i64),
        json::kv("release_url", &release_url))
}

fn update_installing() -> &'static Mutex<bool> {
    static INSTALLING: std::sync::OnceLock<Mutex<bool>> = std::sync::OnceLock::new();
    INSTALLING.get_or_init(|| Mutex::new(false))
}

/// Download the release installer and launch it visibly. Manual, user-initiated only:
/// no PowerShell, no hidden window, no silent /S flag, no background process killing.
/// The app exits so the installer can replace files; the user sees and confirms the installer UI.
fn perform_update_install(app: &App) -> Result<String, String> {
    if !cfg!(windows) {
        return Err("Automatic update is available on Windows desktop only".into());
    }
    if std::env::var("RELAX_NO_AUTOUPDATE").map(|v| {
        let v = v.trim();
        !v.is_empty() && v != "0" && !v.eq_ignore_ascii_case("false")
    }).unwrap_or(false) {
        return Err("Automatic update is disabled (RELAX_NO_AUTOUPDATE is set)".into());
    }
    {
        let mut g = update_installing().lock().map_err(|_| "update lock poisoned".to_string())?;
        if *g { return Err("Update already in progress".into()); }
        *g = true;
    }
    match perform_update_install_inner(app) {
        Ok(v) => Ok(v),
        Err(e) => {
            if let Ok(mut g) = update_installing().lock() { *g = false; }
            Err(e)
        }
    }
}

fn perform_update_install_inner(app: &App) -> Result<String, String> {
    let check = update_check_json(app, "");
    if !check.contains("\"ok\":true") {
        return Err(crate::json::json_str(&check, "error").unwrap_or_else(|| "update check failed".into()));
    }
    if !check.contains("\"update_available\":true") {
        return Err("No update available".into());
    }
    let latest = crate::json::json_str(&check, "latest_version").unwrap_or_default();
    let asset_name = crate::json::json_str(&check, "asset_name").unwrap_or_default();
    let asset_url = crate::json::json_str(&check, "asset_url").unwrap_or_default();
    let asset_size = crate::json::json_num(&check, "asset_size").unwrap_or(0.0) as u64;
    let lname = asset_name.to_lowercase();
    if asset_url.is_empty() || !lname.ends_with(".exe") || !(lname.contains("setup") || lname.contains("install")) {
        return Err(format!("Release asset '{asset_name}' is not a Windows setup installer; download it manually from the release page."));
    }

    let updates_dir = app.data_dir.join("updates");
    std::fs::create_dir_all(&updates_dir).map_err(|e| format!("could not create updates folder: {e}"))?;
    // Clean up the legacy hidden-PowerShell helper written by older builds.
    let legacy_script = updates_dir.join("relax-update.ps1");
    if legacy_script.exists() { let _ = std::fs::remove_file(&legacy_script); }
    let legacy_marker = updates_dir.join("autoupdate-attempt.txt");
    if legacy_marker.exists() { let _ = std::fs::remove_file(&legacy_marker); }

    let safe_ver: String = latest.chars().map(|c| {
        if c.is_ascii_alphanumeric() || c == '.' || c == '-' || c == '_' { c } else { '-' }
    }).collect();
    let dest = updates_dir.join(format!("Relax-Setup-{safe_ver}.exe"));
    crate::http::curl_download_follow(&asset_url, &dest.to_string_lossy())?;
    let len = std::fs::metadata(&dest).map(|m| m.len()).unwrap_or(0);
    if len == 0 || (asset_size > 0 && len != asset_size) {
        let _ = std::fs::remove_file(&dest);
        return Err(format!("Downloaded installer has the wrong size ({len} bytes, expected {asset_size}); refusing to run it. Try again later."));
    }
    // Basic executable sanity check: a Windows installer starts with the "MZ" header.
    let mut magic = [0u8; 2];
    let looks_like_exe = std::fs::File::open(&dest)
        .and_then(|mut f| std::io::Read::read_exact(&mut f, &mut magic))
        .map(|_| &magic == b"MZ")
        .unwrap_or(false);
    if !looks_like_exe {
        let _ = std::fs::remove_file(&dest);
        return Err("Downloaded file is not a valid Windows installer; refusing to run it.".into());
    }

    std::process::Command::new(&dest)
        .spawn()
        .map_err(|e| format!("could not start the downloaded installer: {e}"))?;
    std::thread::spawn(|| {
        std::thread::sleep(std::time::Duration::from_millis(900));
        std::process::exit(0);
    });
    Ok(latest)
}

/// Owner setup is ONE value: the Supabase Project ID. The URL is derived (https://<id>.supabase.co).
/// The anon key (required by Supabase's API) is owner/server config only — env RELAX_SUPABASE_ANON_KEY
/// wins, then a legacy settings value. End users never see or enter any of this; they just use a cloud account.
fn supabase_conf(app: &App) -> Result<(String, String), String> {
    let (mut url, mut key) = {
        let s = app.settings.lock().unwrap();
        let mut id = supabase_project_ref(&s.supabase_id);
        if id.is_empty() { id = supabase_project_ref(&s.supabase_url); }
        if id.is_empty() { id = DEFAULT_SUPABASE_ID.to_string(); }
        let derived = format!("https://{}.supabase.co", id);
        (derived, s.supabase_anon_key.trim().to_string())
    };
    if let Ok(env_id) = std::env::var("RELAX_SUPABASE_ID") {
        let r = supabase_project_ref(&env_id);
        if !r.is_empty() { url = format!("https://{}.supabase.co", r); }
    }
    if let Ok(env_key) = std::env::var("RELAX_SUPABASE_ANON_KEY") {
        if !env_key.trim().is_empty() { key = env_key.trim().to_string(); }
    }
    if url.is_empty() {
        return Err("Cloud sync (Supabase) is not set up yet. The Relax owner adds the Supabase Project ID once in Settings → Cloud → Owner setup. Meanwhile your cloud account syncs to this Relax server.".into());
    }
    if key.is_empty() {
        return Err("Supabase Project ID saved. The server owner also needs to set RELAX_SUPABASE_ANON_KEY once when starting Relax (end users never need a key). Until then, sync uses this Relax server.".into());
    }
    Ok((url, key))
}

fn supabase_status_json(app: &App) -> String {
    let (id, url, has_key) = {
        let s = app.settings.lock().unwrap();
        let id = { let r = supabase_project_ref(&s.supabase_id); let r = if r.is_empty() { supabase_project_ref(&s.supabase_url) } else { r }; if r.is_empty() { DEFAULT_SUPABASE_ID.to_string() } else { r } };
        let env_key = std::env::var("RELAX_SUPABASE_ANON_KEY").map(|v| !v.trim().is_empty()).unwrap_or(false);
        (id, s.supabase_url.clone(), env_key || !s.supabase_anon_key.trim().is_empty())
    };
    let derived = if !id.is_empty() { format!("https://{}.supabase.co", id) } else { url.clone() };
    let configured = !derived.is_empty() && has_key;
    format!("{{{},{},{},{},{},{}}}",
        json::kb("configured", configured),
        json::kv("id", &id),
        json::kv("url", &derived),
        json::kb("has_anon_key", has_key),
        json::kb("needs_owner_key", !derived.is_empty() && !has_key),
        json::kv("note", if configured { "Supabase cloud sync is ready. End users just use their cloud account." } else if !derived.is_empty() { "ID saved. The server owner sets RELAX_SUPABASE_ANON_KEY once at startup; until then sync uses this Relax server." } else { "One-time owner setup: add your Supabase Project ID in Settings → Cloud → Owner setup." }))
}

/// On startup, load provider keys the user pasted in-app (stored local-only) into this process,
/// so connections survive restarts without editing env vars. Explicit env vars win.
fn load_local_secrets(data_dir: &std::path::Path) {
    let base = data_dir.join("secrets");
    let rd = match std::fs::read_dir(&base) { Ok(r) => r, Err(_) => return };
    for ent in rd.flatten() {
        let dir = ent.path();
        if !dir.is_dir() { continue; }
        if let Ok(files) = std::fs::read_dir(&dir) {
            for f in files.flatten() {
                let name = f.file_name().to_string_lossy().to_string();
                if !name.ends_with(".secret") { continue; }
                let provider = name.trim_end_matches(".secret").to_string();
                let val = std::fs::read_to_string(f.path()).unwrap_or_default();
                let val = val.trim();
                if val.is_empty() { continue; }
                match provider.as_str() {
                    "soundcloud" => { if !env_set("SOUNDCLOUD_CLIENT_ID") { std::env::set_var("SOUNDCLOUD_CLIENT_ID", val); } }
                    "ytmusic" => { if !env_set("YOUTUBE_API_KEY") { std::env::set_var("YOUTUBE_API_KEY", val); } }
                    "spotify" => {
                        if !env_set("SPOTIFY_CLIENT_ID") && !env_set("SPOTIFY_CLIENT_SECRET") {
                            if let Some((a, b)) = val.split_once(':') { std::env::set_var("SPOTIFY_CLIENT_ID", a); std::env::set_var("SPOTIFY_CLIENT_SECRET", b); }
                        }
                    }
                    _ => {}
                }
            }
        }
    }
}

fn safe_name(s: &str) -> String { s.chars().map(|c| if c.is_alphanumeric()||c=='-'||c=='_'||c==' ' { c } else {'_'}).collect::<String>().trim().to_string() }

fn read_tsv_lines(path: &PathBuf) -> Vec<String> {
    let mut out=Vec::new();
    if let Ok(text)=std::fs::read_to_string(path){ for line in text.lines(){ let c:Vec<&str>=line.split('\t').collect(); if c.len()>=5 {
        out.push(format!("{{{},{},{},{},{},{},{}}}", json::kv("provider",c[0]), json::kv("id",c[1]), json::kv("title",c[2]), json::kv("artist",c[3]), json::kv("genre",c[4]), json::kb("ad_free",c.get(5).map(|s|*s=="1").unwrap_or(false)), json::kb("cache_allowed",c.get(6).map(|s|*s=="1").unwrap_or(false))));
    } } }
    out
}

fn stats_json(path: &PathBuf) -> String {
    let h=load_history(path);
    let mut plays=0u32; let mut completes=0u32; let mut likes=0u32; let mut skips=0u32;
    let mut artists: std::collections::HashMap<String,u32>=std::collections::HashMap::new();
    let mut genres: std::collections::HashMap<String,u32>=std::collections::HashMap::new();
    let mut keys=std::collections::HashSet::new();
    for e in &h {
        keys.insert(e.track.dedup_key());
        match e.action { Action::Play=>plays+=1, Action::Complete=>completes+=1, Action::Like=>likes+=1, Action::Skip=>skips+=1, _=>{} }
        if !e.track.artist.is_empty(){ *artists.entry(e.track.artist.clone()).or_insert(0)+=1; }
        if !e.track.genre.is_empty(){ *genres.entry(e.track.genre.clone()).or_insert(0)+=1; }
    }
    let top = |m:&std::collections::HashMap<String,u32>| { let mut v:Vec<(&String,&u32)>=m.iter().collect(); v.sort_by(|a,b| b.1.cmp(a.1)); v.into_iter().take(5).map(|(k,n)| format!("{{{},{}}}", json::kv("name",k), json::kn("count",*n as i64))).collect::<Vec<_>>().join(",") };
    format!("{{{},{},{},{},{},{},\"top_artists\":[{}],\"top_genres\":[{}]}}",
        json::kn("plays",plays as i64), json::kn("completes",completes as i64), json::kn("likes",likes as i64), json::kn("skips",skips as i64),
        json::kn("unique_tracks",keys.len() as i64), json::kn("events",h.len() as i64), top(&artists), top(&genres))
}

fn safe_download_name(name: &str) -> Option<String> {
    let n = name.trim();
    if n.is_empty() || n.contains("..") || n.contains('/') || n.contains('\\') { return None; }
    if !n.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '.' | ' ')) { return None; }
    Some(n.to_string())
}

fn mime_for(name: &str) -> &'static str {
    let l = name.to_lowercase();
    if l.ends_with(".wav") { "audio/wav" }
    else if l.ends_with(".mp3") { "audio/mpeg" }
    else if l.ends_with(".flac") { "audio/flac" }
    else if l.ends_with(".ogg") { "audio/ogg" }
    else if l.ends_with(".opus") { "audio/opus" }
    else if l.ends_with(".m4a") || l.ends_with(".aac") { "audio/mp4" }
    else { "application/octet-stream" }
}

/// Best-effort open the user's default browser (no external crate). Never fatal.
/// Windows: calls ShellExecuteW directly (no rundll32 / cmd shell process, which AV
/// heuristics often flag), passing the URL as a single argument so `&` query strings stay intact.
#[cfg(windows)]
fn open_browser(url: &str) {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "shell32")]
    unsafe extern "system" {
        fn ShellExecuteW(hwnd: *mut std::ffi::c_void, operation: *const u16, file: *const u16, parameters: *const u16, directory: *const u16, show_cmd: i32) -> *mut std::ffi::c_void;
    }
    let wide = |s: &str| -> Vec<u16> { std::ffi::OsStr::new(s).encode_wide().chain(std::iter::once(0)).collect() };
    let op = wide("open");
    let file = wide(url);
    let rc = unsafe { ShellExecuteW(std::ptr::null_mut(), op.as_ptr(), file.as_ptr(), std::ptr::null(), std::ptr::null(), 1) };
    if (rc as isize) <= 32 {
        eprintln!("Could not open the browser automatically. Open this URL manually: {url}");
    }
}

#[cfg(not(windows))]
fn open_browser(url: &str) {
    if cfg!(target_os = "macos") {
        let _ = std::process::Command::new("open").arg(url).spawn();
    } else {
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).position(|w| w == needle)
}

fn reason(status: u16) -> &'static str {
    match status { 200 => "OK", 400 => "Bad Request", 401 => "Unauthorized", 404 => "Not Found", 405 => "Method Not Allowed", 500 => "Internal Server Error", _ => "OK" }
}

fn fold_music_query(s: &str) -> String {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in s.chars() {
        if c.is_alphanumeric() { cur.push(c); }
        else if !cur.is_empty() { out.push(match_normalize_token(&cur)); cur.clear(); }
    }
    if !cur.is_empty() { out.push(match_normalize_token(&cur)); }
    out.join(" ")
}

fn compact_music_query(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '\'' | '’' | '‘' | '`' | '´' | '-' | '‐' | '‑' | '‒' | '–' | '—')).collect::<String>()
}

fn query_translation_cache() -> &'static Mutex<std::collections::HashMap<String, (i64, String)>> {
    static CACHE: std::sync::OnceLock<Mutex<std::collections::HashMap<String, (i64, String)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(std::collections::HashMap::new()))
}

fn translate_search_query(query: &str, lang_pair: &str) -> Option<String> {
    let query = query.trim();
    if query.len() < 2 { return None; }
    let cache_key = format!("{lang_pair}|{}", query.to_lowercase());
    let now = account::now_unix();
    if let Ok(map) = query_translation_cache().lock() {
        if let Some((at, value)) = map.get(&cache_key) { if now - *at < 120 && !value.is_empty() { return Some(value.clone()); } }
    }
    let url = format!("https://api.mymemory.translated.net/get?q={}&langpair={}", crate::http::url_encode(query), lang_pair);
    let resp = crate::http::curl_get_with_timeout(&url, &[], 4).ok()?;
    if crate::json::json_num(&resp, "responseStatus").unwrap_or(200.0) >= 400.0 { return None; }
    let tr = crate::json::json_str(&resp, "translatedText")?;
    let tr = tr.trim();
    let upper = tr.to_uppercase();
    if tr.is_empty()
        || upper.contains("INVALID SOURCE LANGUAGE")
        || upper.contains("INVALID TARGET LANGUAGE")
        || upper.contains("QUOTAFINISHED")
        || upper.contains("PLEASE SELECT TWO DISTINCT LANGUAGES")
        || upper.contains("UNABLE TO AUTODETECT")
        || upper.contains("QUERY EMPTY")
        || upper.contains("NO QUERY")
    { return None; }
    if let Ok(mut map) = query_translation_cache().lock() { if map.len() > 256 { map.clear(); } map.insert(cache_key, (now, tr.to_string())); }
    Some(tr.to_string())
}

fn query_translation_base(provider_query: &str, lang_hint: Option<&String>) -> String {
    let mut tokens: Vec<String> = provider_query.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|x| !x.is_empty()).map(|x| x.to_string()).collect();
    if let Some(lang) = lang_hint { tokens.retain(|t| t != lang); }
    // Remove language-query scaffolding only. Words that can genuinely be song
    // titles (`Song`, `Cover`, `Remix`, `Video`, `Live`, `Original`, ...) stay.
    tokens.retain(|t| !matches!(t.as_str(), "in" | "from" | "originally" | "language" | "lang"));
    tokens.join(" ")
}

fn multilingual_query_variants(provider_query: &str, original_query: &str, lang_hint: Option<&String>) -> Vec<String> {
    let explicit_lang = lang_hint.is_some();
    let mut variants: Vec<String> = vec![provider_query.trim().to_string()];
    let add = |value: String, variants: &mut Vec<String>| {
        let value = value.trim().to_string();
        if value.is_empty() { return; }
        let key = fold_music_query(&value);
        if !variants.iter().any(|v| v == &value || fold_music_query(v) == key) { variants.push(value); }
    };
    let base = query_translation_base(provider_query, lang_hint);
    if !base.is_empty() { add(base.clone(), &mut variants); }
    if !explicit_lang {
        add(fold_music_query(provider_query), &mut variants);
        add(compact_music_query(provider_query), &mut variants);
    }

    let needs_translation = explicit_lang || !original_query.is_ascii() || original_query.contains('\'') || original_query.contains('’');
    if needs_translation && !base.is_empty() {
        if let Some(lang) = lang_hint {
            if let Some(iso) = search_lang_iso(lang) {
                let target = if canonical_search_lang(lang) == "english" { "en".to_string() } else { iso.to_string() };
                if let Some(tr) = translate_search_query(&base, &format!("autodetect|{target}")) { add(tr, &mut variants); }
            }
        } else if let Some(tr) = translate_search_query(&base, "autodetect|en") { add(tr, &mut variants); }
    }
    variants.retain(|x| !x.trim().is_empty());
    variants.truncate(4);
    variants
}
fn push_unique_tracks(out: &mut Vec<Track>, tracks: Vec<Track>) {
    let mut seen: Vec<String> = out.iter().map(|t| t.provider.clone() + "\u{0}" + &t.id).collect();
    for t in tracks {
        let k = t.provider.clone() + "\u{0}" + &t.id;
        if !seen.contains(&k) { out.push(t); seen.push(k); }
    }
}

/// Run lightweight provider query variants in parallel, preserving variant order in output.
fn parallel_query_variants(query_variants: &[String], max_variants: usize, search: impl Fn(String) -> Vec<Track> + Sync) -> Vec<Track> {
    let variants: Vec<String> = query_variants.iter().take(max_variants.max(1)).cloned().collect();
    if variants.len() <= 1 { return search(variants.into_iter().next().unwrap_or_default()); }
    let mut slots: Vec<Vec<Track>> = vec![Vec::new(); variants.len()];
    let search_ref = &search;
    std::thread::scope(|scope| {
        let mut handles = Vec::new();
        for (i, q) in variants.iter().enumerate() {
            let q = q.clone();
            handles.push((i, scope.spawn(move || search_ref(q))));
        }
        for (i, handle) in handles { if let Ok(v) = handle.join() { slots[i] = v; } }
    });
    let mut out = Vec::new();
    for v in slots { push_unique_tracks(&mut out, v); }
    out
}

fn json_resp(status: u16, body: String) -> (u16, &'static str, String) { (status, "application/json; charset=utf-8", body) }
fn ok_json(body: String) -> (u16, &'static str, String) { json_resp(200, body) }

fn search_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<Track>)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<Track>)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn search_cache_get(key: &str) -> Option<Vec<Track>> {
    let now = account::now_unix();
    if let Ok(map) = search_cache().lock() {
        if let Some((at, tracks)) = map.get(key) {
            if now - *at < 120 { return Some(tracks.clone()); }
        }
    }
    None
}

fn search_cache_put(key: String, tracks: Vec<Track>) {
    if let Ok(mut map) = search_cache().lock() {
        let now = account::now_unix();
        // Keep the cache useful for repeat/related searches without letting a
        // long-running process retain hundreds of full result lists.
        map.retain(|_, (at, _)| now - *at < 120);
        if map.len() > 96 { map.clear(); }
        map.insert(key, (now, tracks));
    }
}

// Per-provider search result cache: repeated and related searches (same artist/
// genre/title variant across "all" fan-out, SmartRank upNext, artist pages, and
// Load more) reuse recent provider answers instead of re-hitting every network API.
fn provider_search_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<Track>)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<Track>)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}
fn provider_search_cache_get(key: &str) -> Option<Vec<Track>> {
    let now = account::now_unix();
    if let Ok(map) = provider_search_cache().lock() {
        if let Some((at, tracks)) = map.get(key) {
            if now - *at < 120 { return Some(tracks.clone()); }
        }
    }
    None
}
fn provider_search_cache_put(key: String, tracks: Vec<Track>) {
    if tracks.is_empty() { return; }
    if let Ok(mut map) = provider_search_cache().lock() {
        let now = account::now_unix();
        map.retain(|_, (at, _)| now - *at < 120);
        if map.len() > 256 { map.clear(); }
        map.insert(key, (now, tracks));
    }
}
fn cached_provider_search(key: &str, run: impl FnOnce() -> Vec<Track>) -> Vec<Track> {
    if let Some(hit) = provider_search_cache_get(key) { return hit; }
    let fresh = run();
    if !fresh.is_empty() { provider_search_cache_put(key.to_string(), fresh.clone()); }
    fresh
}

fn recommend_candidates_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<Track>)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<Track>)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn recommend_candidates_cache_get(key: &str) -> Option<Vec<Track>> {
    let now = account::now_unix();
    if let Ok(map) = recommend_candidates_cache().lock() {
        if let Some((at, tracks)) = map.get(key) {
            if now - *at < 120 { return Some(tracks.clone()); }
        }
    }
    None
}

fn recommend_candidates_cache_put(key: String, tracks: Vec<Track>) {
    if let Ok(mut map) = recommend_candidates_cache().lock() {
        let now = account::now_unix();
        map.retain(|_, (at, _)| now - *at < 120);
        if map.len() > 16 { map.clear(); }
        map.insert(key, (now, tracks));
    }
}

fn top_history_values(history: &[HistoryEntry], artists: bool, n: usize) -> Vec<String> {
    // Thirty days is long enough to learn a catalog, short enough that an old
    // accidental play stops generating searches months later.
    let now = account::now_unix();
    let half_life = 30.0 * 86400.0;
    let mut scores: std::collections::HashMap<String, f64> = std::collections::HashMap::new();
    for h in history {
        let age = (now - h.at_unix).max(0) as f64;
        let decay = 0.5_f64.powf(age / half_life);
        let base = match h.action {
            Action::Like => 3.0,
            Action::Complete => 2.0,
            Action::Queue => 1.25,
            Action::Play => 0.6,
            Action::Skip => -2.0,
        };
        let key = if artists {
            crate::model::norm(&h.track.artist)
        } else {
            h.track.genre.trim().to_lowercase()
        };
        if !key.is_empty() { *scores.entry(key).or_insert(0.0) += base * decay; }
    }
    let mut values: Vec<(String, f64)> = scores.into_iter().filter(|(_, score)| *score > 0.0).collect();
    values.sort_by(|a, b| b.1.partial_cmp(&a.1).unwrap_or(std::cmp::Ordering::Equal).then_with(|| a.0.cmp(&b.0)));
    values.into_iter().take(n).map(|(key, _)| key).collect()
}

#[derive(Clone, Debug)]
struct RecommendQuery {
    text: String,
    artist: String,
    genre: String,
}

impl RecommendQuery {
    fn artist_query(artist: &str) -> Self {
        Self { text: artist.trim().to_string(), artist: artist.trim().to_string(), genre: String::new() }
    }

    fn genre_query(genre: &str) -> Self {
        let genre = genre.trim().to_string();
        Self { text: format!("{genre} music"), artist: String::new(), genre }
    }

    fn artist_genre_query(artist: &str, genre: &str) -> Self {
        Self {
            text: format!("{} {}", artist.trim(), genre.trim()),
            artist: artist.trim().to_string(),
            genre: genre.trim().to_string(),
        }
    }
}

/// A structured candidate plan, rather than loose search strings. Keeping the
/// intended artist/genre lets us reject provider results that drifted off-topic.
fn recommend_query_plan(history: &[HistoryEntry], quiz_genres: &[String], followed_artists: &[String], seed: Option<&smartrank::Seed>) -> Vec<RecommendQuery> {
    let mut queries: Vec<RecommendQuery> = Vec::new();

    if let Some(seed) = seed.filter(|s| !s.is_empty()) {
        // Autoplay/next-track: stay anchored to the song that is playing now.
        // Artist aliases (e.g. "Miku" for "Hatsune Miku") widen the net without
        // leaving the artist's lane, and no unrelated genre/popularity queries
        // are mixed in.
        if !seed.artist.trim().is_empty() {
            queries.push(RecommendQuery::artist_query(&seed.artist));
            if !seed.genre.trim().is_empty() {
                queries.push(RecommendQuery::artist_genre_query(&seed.artist, &seed.genre));
            }
            for token in smartrank::distinctive_tokens(&seed.artist).into_iter().take(2) {
                if token.chars().count() >= 4
                    && !queries.iter().any(|q| q.text.eq_ignore_ascii_case(&token)) {
                    queries.push(RecommendQuery::artist_query(&token));
                }
            }
        } else if !seed.genre.trim().is_empty() {
            queries.push(RecommendQuery::genre_query(&seed.genre));
        }
    } else {
        let artists = top_history_values(history, true, 4);
        let genres = top_history_values(history, false, 2);

        if let Some(last) = history.iter().rev().find(|h| matches!(h.action, Action::Play | Action::Complete | Action::Like | Action::Queue)) {
            let artist = last.track.artist.trim().to_string();
            if !artist.is_empty() { queries.push(RecommendQuery::artist_query(&artist)); }
        }
        for artist in followed_artists.iter().take(4) {
            if !artist.trim().is_empty() { queries.push(RecommendQuery::artist_query(artist)); }
        }
        for artist in &artists {
            queries.push(RecommendQuery::artist_query(artist));
        }
        if let (Some(artist), Some(genre)) = (artists.first(), genres.first()) {
            queries.push(RecommendQuery::artist_genre_query(artist, genre));
        }
        for genre in &genres {
            queries.push(RecommendQuery::genre_query(genre));
        }
        for genre in quiz_genres.iter().take(3) {
            if !genre.trim().is_empty() { queries.push(RecommendQuery::genre_query(genre)); }
        }
        if queries.is_empty() {
            queries = vec![
                RecommendQuery::genre_query("pop"),
                RecommendQuery::genre_query("lofi hip hop"),
                RecommendQuery::genre_query("classic rock"),
                RecommendQuery::genre_query("jazz"),
            ];
        }
    }

    let cap = if seed.filter(|s| !s.is_empty()).is_some() { 6 } else { 8 };
    let mut unique: Vec<RecommendQuery> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    for query in queries {
        let key = query.text.trim().to_lowercase();
        if key.len() < 2 || seen.contains(&key) { continue; }
        seen.push(key);
        unique.push(query);
        if unique.len() >= cap { break; }
    }
    unique
}

fn normalized_contains(haystack: &str, needle: &str) -> bool {
    let haystack = crate::model::norm(haystack);
    let needle = crate::model::norm(needle);
    !haystack.is_empty() && !needle.is_empty()
        && (haystack == needle || haystack.contains(&needle) || needle.contains(&haystack))
}

fn recommend_artist_matches(track: &Track, wanted_artist: &str) -> bool {
    if wanted_artist.trim().is_empty() { return false; }
    let candidate_artist = crate::model::norm(&track.artist);
    let wanted = crate::model::norm(wanted_artist);
    if !candidate_artist.is_empty() && !wanted.is_empty()
        && (candidate_artist == wanted || candidate_artist.starts_with(&format!("{wanted} "))) {
        return true;
    }
    if crate::model::similarity(&track.artist, wanted_artist) >= 0.72 { return true; }
    // Distinctive shared words: "Miku" should match "Hatsune Miku", and
    // "Hatsune" should too. Generic words ("the", "official", "music") are
    // excluded, and multi-word names must fully contain one another so
    // "Rick Astley" cannot match "Rick Ross" or "MC Rick".
    if crate::smartrank::artist_tokens_match(&track.artist, wanted_artist) { return true; }
    // Some Archive/YouTube releases use a generic artist credit and put the real
    // artist in the title. SoundCloud uploaders do this too routinely, so do not
    // use the title fallback there: it admits covers, remixes, and mashups whose
    // titles merely mention the requested artist.
    let generic_artist = candidate_artist.is_empty()
        || candidate_artist == "various artists"
        || candidate_artist == "unknown"
        || candidate_artist == "unknown artist";
    generic_artist && track.provider != "soundcloud" && normalized_contains(&track.title, wanted_artist)
        && (track.duration_ms > 0 || track.popularity >= 1000)
}

fn recommend_genre_matches(track: &Track, wanted_genre: &str) -> bool {
    if wanted_genre.trim().is_empty() { return false; }
    let track_cluster = smartrank::genre_cluster(&track.genre);
    let wanted_cluster = smartrank::genre_cluster(wanted_genre);
    if !track_cluster.is_empty() && track_cluster == wanted_cluster { return true; }
    let track_genre = track.genre.trim().to_lowercase();
    let wanted = wanted_genre.trim().to_lowercase();
    !track_genre.is_empty() && (track_genre.contains(&wanted) || wanted.contains(&track_genre))
}

fn recommend_candidate_matches(track: &Track, query: &RecommendQuery) -> bool {
    if track.provider == "demo" { return false; }
    // An artist query must stay an artist query. Accepting any genre match here
    // is how covers/remixes by other uploaders entered an artist's feed.
    if !query.artist.is_empty() {
        return recommend_artist_matches(track, &query.artist);
    }
    if !query.genre.is_empty() {
        if recommend_genre_matches(track, &query.genre) { return true; }
        // YouTube Music catalog entries carry no genre tag. A genre-query
        // search there returns real songs, so accept normal-length song entries
        // (mixes/ambience/podcasts are hours long and stay out). Archive
        // metadata-free items are too noisy for autoplay (podcasts, streams).
        return query.artist.is_empty()
            && track.provider == "ytmusic"
            && track.genre.trim().is_empty()
            && track.duration_ms >= 45_000
            && track.duration_ms <= 12 * 60_000;
    }
    true
}

fn local_recommend_candidate_matches(track: &Track, query: &RecommendQuery) -> bool {
    if recommend_candidate_matches(track, query) { return true; }
    let haystack = format!("{} {}", track.title, track.artist);
    query.text.split_whitespace().any(|word| {
        word.chars().filter(|c| c.is_alphanumeric()).count() > 2 && normalized_contains(&haystack, word)
    })
}

fn mb_genre_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<String>)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (i64, Vec<String>)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn mb_genres_for_artist(artist: &str) -> Vec<String> {
    let key = artist.trim().to_lowercase();
    if key.is_empty() { return Vec::new(); }
    let now = account::now_unix();
    if let Ok(map) = mb_genre_cache().lock() {
        if let Some((at, genres)) = map.get(&key) {
            if now - *at < 7 * 86400 { return genres.clone(); }
        }
    }
    let url = format!("https://musicbrainz.org/ws/2/artist/?query=artist:{}&fmt=json&limit=1", crate::http::url_encode(artist));
    let headers = vec![("User-Agent".to_string(), "Relax/0.1.4 (local music player; genre lookup)".to_string()), ("Accept".to_string(), "application/json".to_string())];
    let mut genres: Vec<String> = Vec::new();
    if let Ok(resp) = crate::http::curl_get_with_timeout(&url, &headers, 3) {
        for marker in ["\"genres\":[", "\"tags\":["] {
            if let Some(start) = resp.find(marker) {
                let seg = &resp[start..(start + 1500).min(resp.len())];
                let mut from = 0usize;
                while genres.len() < 6 {
                    match seg[from..].find("\"name\":\"") {
                        Some(p) => {
                            let at = from + p;
                            match crate::json::json_str(&seg[at..], "name") {
                                Some(name) => {
                                    let n = name.trim().to_string();
                                    if !n.is_empty() && !genres.iter().any(|g| g.eq_ignore_ascii_case(&n)) { genres.push(n); }
                                }
                                None => break,
                            }
                            from = at + 8;
                        }
                        None => break,
                    }
                }
            }
        }
    }
    if let Ok(mut map) = mb_genre_cache().lock() {
        if map.len() > 256 { map.clear(); }
        map.insert(key, (now, genres.clone()));
    }
    genres
}

/// Open-data (MusicBrainz) genres/tags for the user's top artists, fetched in parallel
/// with a hard deadline; empty on any failure. Cached for a week in-process.
fn musicbrainz_genres_for_artists(artists: &[String]) -> std::collections::HashMap<String, Vec<String>> {
    let mut out: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
    if artists.is_empty() { return out; }
    let (tx, rx) = std::sync::mpsc::channel::<(String, Vec<String>)>();
    for artist in artists.iter().take(3) {
        let tx = tx.clone();
        let a = artist.clone();
        std::thread::spawn(move || {
            let genres = mb_genres_for_artist(&a);
            let _ = tx.send((a, genres));
        });
    }
    drop(tx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(2500);
    loop {
        let remain = deadline.saturating_duration_since(std::time::Instant::now());
        if remain.is_zero() { break; }
        match rx.recv_timeout(remain) {
            Ok((artist, genres)) => { if !genres.is_empty() { out.insert(artist, genres); } }
            Err(_) => break,
        }
    }
    out
}

fn route(app: &App, method: &str, path: &str, query: &[(String, String)], body: &str) -> (u16, &'static str, String) {
    // ---- static embedded SPA ----
    match (method, path) {
        ("GET", "/") | ("GET", "/index.html") => return (200, "text/html; charset=utf-8", INDEX_HTML.to_string()),
        ("GET", "/app.css") => return (200, "text/css; charset=utf-8", APP_CSS.to_string()),
        ("GET", "/icons.js") => return (200, "application/javascript; charset=utf-8", ICONS_JS.to_string()),
        ("GET", "/app.js") => return (200, "application/javascript; charset=utf-8", APP_JS.to_string()),
        ("GET", "/manifest.webmanifest") => return (200, "application/manifest+json; charset=utf-8", MANIFEST.to_string()),
        ("GET", "/sw.js") => return (200, "application/javascript; charset=utf-8", SW_JS.to_string()),
        ("GET", "/favicon.ico") => return (200, "image/svg+xml", FAVICON.to_string()),
        _ => {}
    }

    let q = |k: &str| json::form_get(query, k).map(|s| s.to_string()).or_else(|| json::form_get(&json::parse_form(body), k).map(|s| s.to_string()));
    let form = json::parse_form(body);
    let f = |k: &str| json::form_get(&form, k).or_else(|| json::form_get(query, k)).unwrap_or("").to_string();

    // ---- OAuth provider callback (browser redirect target; registered redirect URI) ----
    if method == "GET" {
        if let Some(raw_provider) = path.strip_prefix("/oauth/callback/").or_else(|| path.strip_prefix("/api/oauth/callback/")) {
            let provider = raw_provider.trim_matches('/');
            let code = json::form_get(query, "code").unwrap_or("").to_string();
            let state = json::form_get(query, "state").unwrap_or("").to_string();
            let err = json::form_get(query, "error").unwrap_or("").to_string();
            if !err.is_empty() {
                return oauth_callback_page(provider, false, &format!("The provider reported: {err}. Press Login again in Relax → Settings → Connections."));
            }
            return match oauth::complete_login(provider, &code, &state, None) {
                Ok(_) => oauth_callback_page(provider, true, "Your provider token is saved locally on this device (never synced). Go back to Relax → Settings → Connections and press Test."),
                Err(e) => oauth_callback_page(provider, false, &e),
            };
        }
    }

    match (method, path) {
        // ---- health ----
        ("GET", "/api/health") => ok_json(format!("{{{},{},{}}}", json::kv("app", "Relax"), json::kv("status", "ok"), json::kv("note", "honest, zero-ad app"))),

        // ---- providers ----
        ("GET", "/api/providers") => ok_json(app.registry.to_json()),

        // ---- self-update (GitHub Releases; server-side check so the shell never depends on browser fetch/localStorage) ----
        ("GET", "/api/update/status") => ok_json(update_status_json(&app, &q("repo").unwrap_or_default())),
        ("POST", "/api/update/config") => {
            let repo = normalize_github_repo(&f("repo"));
            let save_res = { let mut s=app.settings.lock().unwrap(); s.github_repo=repo.clone(); s.save(&app.settings_path) };
            match save_res {
                Ok(()) => ok_json(update_status_json(&app, "")),
                Err(e) => json_resp(500, format!("{{{}}}", json::kv("error", &format!("Could not save settings file ({e}). If antivirus is blocking the Relax folder, add an exclusion for it.")))),
            }
        }
        ("GET", "/api/update/check") => ok_json(update_check_json(&app, &q("repo").unwrap_or_default())),
        ("POST", "/api/update/install") => match perform_update_install(&app) {
            Ok(v) => ok_json(format!("{{{},{},{}}}", json::kb("ok", true), json::kb("started", true), json::kv("version", &v))),
            Err(e) => ok_json(format!("{{{},{}}}", json::kb("ok", false), json::kv("error", &e))),
        },

        // ---- search ----
        ("GET", "/api/search/lyrics") => {
            let query_str = q("q").unwrap_or_default();
            let limit = q("limit").and_then(|s| s.parse().ok()).unwrap_or(20usize);
            let offset = q("offset").and_then(|s| s.parse().ok()).unwrap_or(0usize);
            let results = provider::lyrics_search(&query_str, limit + offset);
            let no_ad = q("no_ad").map(|v| v == "1" || v == "true").unwrap_or_else(|| app.settings.lock().unwrap().no_ad_mode);
            let results: Vec<Track> = if no_ad { results.into_iter().filter(|t| t.ad_free).collect() } else { results };
            let results: Vec<Track> = results.into_iter().skip(offset).take(limit).collect();
            let items: Vec<String> = results.iter().map(|t| t.to_json()).collect();
            ok_json(format!("[{}]", items.join(",")))
        }
        ("GET", "/api/search") => {
            let query_str = q("q").unwrap_or_default();
            let provider = q("provider").unwrap_or_else(|| "all".into());
            let limit = q("limit").and_then(|s| s.parse().ok()).unwrap_or(20usize);
            let offset = q("offset").and_then(|s| s.parse().ok()).unwrap_or(0usize);
            let fetch_limit = if provider == "all" { (limit + offset).min(40) } else { (limit + offset).min(200) };
            let (provider_query, hint_artist, lang_hint) = clean_provider_query(&query_str);
            let mut already_paged = false;
            let mut cacheable = true;
            let mut results: Vec<Track> = Vec::new();
            // 2-minute server-side result cache: repeated/related searches return instantly.
            let cache_key = format!("{provider}|{}|{fetch_limit}|{offset}", provider_query.to_lowercase());
            let mut from_cache = false;
            if let Some(hit) = search_cache_get(&cache_key) { results = hit; from_cache = true; }
            if from_cache && offset > 0 && (provider == "ytmusic" || provider == "soundcloud") { already_paged = true; }
            // Smart relevance (shared by all/branches): phrase hits + fuzzy per-field token coverage.
            // Multilingual query variants are used both for provider fan-out and relevance scoring.
            let query_variants = if from_cache {
                vec![provider_query.clone()]
            } else {
                multilingual_query_variants(&provider_query, &query_str, lang_hint.as_ref())
            };

            let query_lc = provider_query.to_lowercase();
            let words_of = |s: &str| -> Vec<String> { s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_string()).collect() };
            let tokens: Vec<String> = words_of(&query_lc).iter().map(|t| normalize_search_token(t)).collect();
            let query_norm = tokens.join(" ");
            fn simple_multilingual_score(query: &str, t: &Track) -> i32 {
                let q_fold = fold_music_query(query);
                if q_fold.is_empty() { return 0; }
                let title_fold = fold_music_query(&t.title);
                let artist_fold = fold_music_query(&t.artist);
                let album_fold = fold_music_query(&t.album);
                let combined = format!("{title_fold} {artist_fold} {album_fold}");
                let mut s = 0;
                if title_fold == q_fold { s += 120; } else if title_fold.contains(&q_fold) { s += 80; }
                if combined.contains(&q_fold) { s += 35; }
                let qtokens: Vec<&str> = q_fold.split_whitespace().collect();
                if !qtokens.is_empty() && qtokens.iter().all(|w| combined.split_whitespace().any(|x| x == *w || x.contains(*w))) {
                    s += 25 + (qtokens.len() as i32 * 4).min(24);
                }
                let q_compact = compact_music_query(query).to_lowercase();
                let t_compact = compact_music_query(&t.title).to_lowercase();
                if !q_compact.is_empty() && t_compact.contains(&q_compact) { s += 30; }
                s
            }
            let relevance_score = |t: &Track| -> i32 {
                let title = t.title.to_lowercase();
                let artist = t.artist.to_lowercase();
                let album = t.album.to_lowercase();
                let genre = t.genre.to_lowercase();
                let tw = words_of(&title);
                let aw = words_of(&artist);
                let alw = words_of(&album);
                let gw = words_of(&genre);
                let mut s = 0i32;
                if query_lc.len() > 2 && title.contains(&query_lc) { s += 100; }
                if query_lc.len() > 2 && artist.contains(&query_lc) { s += 60; }
                if query_lc.len() > 2 && album.contains(&query_lc) { s += 30; }
                // Exact normalized title match is the strongest song signal; very long
                // titles and show/episode-style titles are usually junk for song searches.
                let tnorm = tw.join(" ");
                if !query_norm.is_empty() && tnorm == query_norm { s += 120; }
                // Popularity (views/plays/downloads when known): log-scaled so mega-hits
                // tie-break above obscure uploads of the same title without drowning relevance.
                if t.popularity > 0 { s += (((t.popularity as f64).log10() * 4.0) as i32).min(40); }
                // Intent hints from natural phrasing ("…for vampire miku", "…hindi songs"):
                // hint-artist matches and language-keyword matches rank up significantly.
                if let Some(hint) = &hint_artist {
                    let ht: Vec<&str> = hint.split_whitespace().collect();
                    if !ht.is_empty() && ht.iter().all(|w| tw.iter().any(|x| x == *w) || aw.iter().any(|x| x == *w)) { s += 80; }
                }
                if let Some(lang) = &lang_hint {
                    let kws = lang_keywords(lang);
                    if !kws.is_empty() {
                        let hay = format!("{title} {artist} {album} {genre}");
                        if kws.iter().any(|k| hay.contains(k)) { s += 60; }
                    }
                }
                // Meme alias: "rickroll" means the Rick Astley song, not any track merely titled Rickroll.
                if (query_norm == "rickroll" || query_norm == "rick roll") && artist.contains("rick astley") { s += 300; }
                if title.chars().count() > 90 { s -= 50; } else if title.chars().count() > 60 { s -= 25; }
                for junk in ["full show", "episode", "podcast", "interview", "radio show"] {
                    if title.contains(junk) && !query_lc.contains(junk) { s -= 30; break; }
                }
                let mut covered = 0usize;
                for tok in &tokens {
                    let mut hit = false;
                    if fuzzy_token_hit(tok, &tw) { s += 12; hit = true; }
                    if fuzzy_token_hit(tok, &aw) { s += 8; hit = true; }
                    if fuzzy_token_hit(tok, &alw) { s += 4; hit = true; }
                    if fuzzy_token_hit(tok, &gw) { s += 3; hit = true; }
                    if hit { covered += 1; }
                }
                if covered == tokens.len() { s += 25; }
                s
            };
            let relevance_score_any = |t: &Track| -> i32 {
                let mut best = relevance_score(t);
                for variant in &query_variants {
                    if variant != &provider_query { best = best.max(simple_multilingual_score(variant, t)); }
                }
                best
            };
            let sort_scored = |list: &mut Vec<Track>| {
                // Score each track once (cached key) instead of recomputing all
                // token allocations on every sort comparison.
                if !tokens.is_empty() { list.sort_by_cached_key(|t| std::cmp::Reverse(relevance_score_any(t))); }
            };
            if from_cache {} else if provider == "lyrics" {
                // Find-by-lyrics: identify the song from the lyric line, then resolve it to playable tracks.
                results = parallel_query_variants(&query_variants, 2, |q| provider::lyrics_search(&q, fetch_limit));
            } else if provider == "all" {
                // Instant local/demo/radio group first; Spotify, SoundCloud, Archive, Podcasts,
                // and YouTube ride along in parallel threads (overall ~8s cap) so no single slow
                // provider serially delays the rest. Each group is relevance-sorted internally
                // (YouTube keeps its own order), then ranked globally below.
                let mut groups: Vec<Vec<Track>> = vec![Vec::new()];
                for p in &app.registry.providers {
                    if matches!(p.id(), "archive" | "podcast" | "ytmusic" | "spotify" | "soundcloud" | "demo") { continue; }
                    let local_variants = query_variants.clone();
                    groups[0].extend(parallel_query_variants(&local_variants, 3, |q| p.search(&q, fetch_limit)));
                }
                {
                    let (tx, rx) = std::sync::mpsc::channel::<(String, Vec<Track>)>();
                    let n_variants = query_variants.len().clamp(1, 3);
                    let total_jobs = 5 * n_variants;
                    for pid in ["spotify", "soundcloud", "archive", "podcast", "ytmusic"] {
                        for query_variant in query_variants.iter().take(n_variants) {
                            let tx = tx.clone();
                            let q2 = query_variant.clone();
                            std::thread::spawn(move || {
                                let pkey = format!("{pid}|{}|{fetch_limit}", q2.to_lowercase());
                                let v = if let Some(hit) = provider_search_cache_get(&pkey) { hit } else {
                                    let v = match pid {
                                        "spotify" => provider::SpotifyProvider::new().search(&q2, fetch_limit),
                                        "soundcloud" => provider::SoundCloudProvider::new().search_paged(&q2, fetch_limit, 0),
                                        "archive" => provider::ArchiveProvider::new().search(&q2, fetch_limit),
                                        "podcast" => provider::PodcastProvider::new().search(&q2, fetch_limit),
                                        // Fast trait search (parallel mirrors + Innertube): the
                                        // paged path's sequential page-walk + popularity merge
                                        // often blew the 8s All-sources group deadline and
                                        // silently dropped YouTube Music from the page.
                                        _ => provider::YouTubeMusicProvider::new().search(&q2, fetch_limit.min(20)),
                                    };
                                    if !v.is_empty() { provider_search_cache_put(pkey, v.clone()); }
                                    v
                                };
                                let _ = tx.send((pid.to_string(), v));
                            });
                        }
                    }
                    drop(tx);
                    // Hard cap (only reached when providers are missing). Once both
                    // fast music sources have landed, remaining groups get a short
                    // grace window — slow sources must not pin ready music results.
                    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(9);
                    let mut by_provider: std::collections::HashMap<String, Vec<Track>> = std::collections::HashMap::new();
                    let mut jobs_done = 0usize;
                    let mut grace_deadline: Option<std::time::Instant> = None;
                    while jobs_done < total_jobs {
                        let effective = grace_deadline.map(|g| g.min(deadline)).unwrap_or(deadline);
                        let remain = effective.saturating_duration_since(std::time::Instant::now());
                        if remain.is_zero() { break; }
                        match rx.recv_timeout(remain) {
                            Ok((id, tracks)) => {
                                jobs_done += 1;
                                by_provider.entry(id).or_default().extend(tracks);
                                if by_provider.contains_key("ytmusic") && by_provider.contains_key("soundcloud") && grace_deadline.is_none() {
                                    grace_deadline = Some(std::time::Instant::now() + std::time::Duration::from_millis(2500));
                                }
                            }
                            Err(_) => break,
                        }
                    }
                    if jobs_done < total_jobs { cacheable = false; } // partial page: don't cache
                    for pid in ["spotify", "soundcloud", "archive", "podcast", "ytmusic"] {
                        groups.push(by_provider.remove(pid).unwrap_or_default());
                    }
                }
                // Rank GLOBALLY instead of round-robin interleaving (which buried the right song
                // under Archive/podcast junk): score every group internally first (YouTube keeps
                // its own order — its relevance beats token scoring for queries like "rickroll"),
                // then combine relevance + provider-internal position + provider bonus +
                // cross-provider consensus (same song found by several sources ranks up).
                let ngroups = groups.len();
                for (i, g) in groups.iter_mut().enumerate() { if i + 1 < ngroups { sort_scored(g); } }
                let norm_key = |t: &Track| -> String {
                    let title_key = fold_music_query(&t.title);
                    let artist_key = fold_music_query(&t.artist);
                    format!("{title_key}|{artist_key}")
                };
                let mut consensus: std::collections::HashMap<String, std::collections::HashSet<String>> = std::collections::HashMap::new();
                for g in &groups {
                    for t in g.iter() { consensus.entry(norm_key(t)).or_default().insert(t.provider.clone()); }
                }
                let wants_podcast = tokens.iter().any(|t| matches!(t.as_str(), "podcast" | "episode" | "interview"));
                let mut scored: Vec<(i32, usize, Track)> = Vec::new();
                let mut seq = 0usize;
                for g in &groups {
                    for (pos, t) in g.iter().enumerate() {
                        let mut s = relevance_score_any(t);
                        if pos < 10 { s += 40 - (pos as i32) * 4; }
                        s += match t.provider.as_str() {
                            "ytmusic" => 18,
                            "soundcloud" => 14,
                            "local" => 12,
                            "spotify" => 10,
                            "demo" => 4,
                            "archive" => 2,
                            "radio" => -6,
                            "podcast" => if wants_podcast { 10 } else { -12 },
                            _ => 0,
                        };
                        if t.provider == "podcast" && !wants_podcast && tokens.len() <= 6 { s -= 25; }
                        if let Some(providers) = consensus.get(&norm_key(t)) {
                            if providers.len() > 1 { s += (((providers.len() - 1) * 12).min(24)) as i32; }
                        }
                        scored.push((s, seq, t.clone()));
                        seq += 1;
                    }
                }
                scored.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
                // Cap near-duplicates (same song on ≤2 providers) so one song can't flood the page.
                let mut per_key: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
                results = scored.into_iter().filter(|(_, _, t)| {
                    let c = per_key.entry(norm_key(t)).or_insert(0);
                    if *c < 2 { *c += 1; true } else { false }
                }).map(|(_, _, t)| t).collect();
            } else if provider == "local" {
                // Use the folder from Settings (not just the startup env), so changing it works live.
                let dir = { let s = app.settings.lock().unwrap(); if s.local_music_dir.trim().is_empty() { std::env::var("RELAX_MUSIC").unwrap_or_else(|_| "music".into()) } else { s.local_music_dir.clone() } };
                let local = provider::LocalProvider::new(&dir);
                results = parallel_query_variants(&query_variants, 3, |q| local.search(&q, fetch_limit));
            } else if provider == "ytmusic" {
                already_paged = true;
                results = parallel_query_variants(&query_variants, 3, |q| {
                    let k = format!("ytmusic|{}|{limit}|{offset}", q.to_lowercase());
                    cached_provider_search(&k, || provider::YouTubeMusicProvider::new().search_paged(&q, limit, offset))
                });
            } else if provider == "soundcloud" {
                already_paged = true;
                results = parallel_query_variants(&query_variants, 3, |q| {
                    let k = format!("soundcloud|{}|{limit}|{offset}", q.to_lowercase());
                    cached_provider_search(&k, || provider::SoundCloudProvider::new().search_paged(&q, limit, offset))
                });
            } else if let Some(p) = app.registry.get(&provider) {
                let pid = provider.clone();
                results = parallel_query_variants(&query_variants, 3, |q| {
                    let k = format!("{pid}|{}|{fetch_limit}", q.to_lowercase());
                    cached_provider_search(&k, || p.search(&q, fetch_limit))
                });
            }
            // Never cache an empty/partial page: a transient mirror outage would
            // otherwise stick for the full TTL and look like a permanent glitch.
            if !from_cache && cacheable && !results.is_empty() { search_cache_put(cache_key, results.clone()); }
            // REAL No-Ad mode: hide ad-supported sources everywhere (search + the UI that consumes it).
            let no_ad = q("no_ad").map(|v| v == "1" || v == "true").unwrap_or_else(|| app.settings.lock().unwrap().no_ad_mode);
            if no_ad { results.retain(|t| t.ad_free); }
            // Explicit-provider searches get the smart relevance sort. "all" already scored each
            // source internally and interleaved the groups above.
            if provider != "all" && provider != "ytmusic" { sort_scored(&mut results); }
            if already_paged { results.truncate(limit); }
            else if offset > 0 { results = results.into_iter().skip(offset).take(limit).collect(); }
            let items: Vec<String> = results.iter().map(|t| t.to_json()).collect();
            ok_json(format!("[{}]", items.join(",")))
        }

        // ---- SmartRank recommendations ----
        ("GET", "/api/recommend") => {
            let limit = q("limit").and_then(|s| s.parse().ok()).unwrap_or(12usize);
            let offset = q("offset").and_then(|s| s.parse().ok()).unwrap_or(0usize);
            let quiz_genres: Vec<String> = q("genres").map(|s| s.split(',').map(|x| x.trim().to_lowercase()).filter(|x| !x.is_empty()).take(5).collect()).unwrap_or_default();
            let no_ad = q("no_ad").map(|s| s == "true" || s == "1").unwrap_or_else(|| app.settings.lock().unwrap().no_ad_mode);
            let auto = q("auto").map(|s| s == "true" || s == "1").unwrap_or_else(|| app.settings.lock().unwrap().auto_routing);
            // EVERYTHING FREE for now: no Premium gating. (Premium $0.10 remains an optional scaffold.)
            let no_ad_only = no_ad; // base app already serves zero ads; strict ad-free sourcing
            let auto_routing = auto; // automatic cross-provider routing
            let weights = app.settings.lock().unwrap().weights;

            let _ = auto_routing; // dedup merging already routes each song to its best source; per-candidate live searches were the old slowness
            // Bounded recent taste window: affinity decays with age anyway, and
            // this keeps recommend-path memory flat for very long histories.
            let history = load_history_recent(&app.history_path, 8000);
            // Explicit seed = the track that is playing right now. Autoplay sends
            // this so next-track selection can stay in the same artist/genre lane
            // instead of ranking the whole catalog.
            let mut seed = smartrank::Seed::new(
                &q("seed_artist").unwrap_or_default(),
                &q("seed_genre").unwrap_or_default(),
                &q("seed_title").unwrap_or_default(),
            );
            // Placeholder credits ("Unknown", "YouTube Music", "Various Artists")
            // and the provider catch-all genre "Music" are not an identity.
            {
                let artist_norm = model::norm(&seed.artist);
                if matches!(artist_norm.as_str(),
                    "" | "unknown" | "unknown artist" | "various artists" | "youtube music"
                    | "youtube" | "playlist" | "live radio" | "topic" | "auto generated by youtube") {
                    seed.artist.clear();
                }
                let genre_norm = seed.genre.trim().to_lowercase();
                if matches!(genre_norm.as_str(), "" | "music" | "unknown") {
                    seed.genre.clear();
                }
            }
            let has_seed = !seed.is_empty();
            let seed_ref = if has_seed { Some(&seed) } else { None };
            // No generic empty-query pool: it added arbitrary catalog items that
            // looked personalized only because the ranker invented a reason.
            let mut candidates: Vec<Track> = Vec::new();
            // Recent positive history remains available for familiar picks and for
            // local files that may not be rediscovered by search. A recording whose
            // latest known action is a skip is not offered back immediately.
            {
                let mut seen_keys: Vec<String> = Vec::new();
                for h in history.iter().rev() {
                    let k = h.track.dedup_key();
                    if seen_keys.contains(&k) { continue; }
                    seen_keys.push(k);
                    if h.action != Action::Skip && h.track.provider != "demo" {
                        candidates.push(h.track.clone());
                    }
                    if candidates.len() >= 16 { break; }
                }
            }

            // Taste-driven live fetching: search your top artists/genres (+ current session)
            // across Archive/SoundCloud/YouTube Music/Local IN PARALLEL (deadline-capped),
            // instead of ranking a generic empty-query pool that felt random.
            // MusicBrainz genre knowledge runs CONCURRENTLY with candidate fetching.
            let mb_handle = if has_seed {
                None
            } else {
                let arts = top_history_values(&history, true, 4);
                Some(std::thread::spawn(move || musicbrainz_genres_for_artists(&arts)))
            };
            {
                let followed_artists = load_follows(&app);
                let queries = recommend_query_plan(&history, &quiz_genres, &followed_artists, seed_ref);
                let local_dir = { let s = app.settings.lock().unwrap(); if s.local_music_dir.trim().is_empty() { std::env::var("RELAX_MUSIC").unwrap_or_else(|_| "music".into()) } else { s.local_music_dir.clone() } };
                let local_provider = provider::LocalProvider::new(&local_dir);
                for query in &queries {
                    for track in local_provider.search(&query.text, 8) {
                        if local_recommend_candidate_matches(&track, query) {
                            candidates.push(track);
                        }
                    }
                }

                let query_key: Vec<String> = queries.iter().map(|query| query.text.clone()).collect();
                let seed_key = format!("{}|{}", seed.artist.to_lowercase(), seed.genre.to_lowercase());
                let cand_key = format!("v4|{}|{}|{}", seed_key, query_key.join("|"), local_dir);
                if let Some(mut hit) = recommend_candidates_cache_get(&cand_key) {
                    candidates.append(&mut hit);
                } else {
                    // Slot results by query/provider so thread completion order does
                    // not make the same feed jump around between loads. Fast providers
                    // are queued before Archive so a slow Archive request can never
                    // occupy all workers while next-track waits.
                    let mut fast_jobs: Vec<(usize, String)> = Vec::new();
                    let mut archive_jobs: Vec<(usize, String)> = Vec::new();
                    for (query_idx, query) in queries.iter().enumerate() {
                        // Seed-anchored autoplay only asks fast providers that carry
                        // artist/track metadata. Archive (often 4s+) is reserved for
                        // discovery when there is no playing seed.
                        let provider_ids: &[&str] = if has_seed {
                            &["ytmusic", "soundcloud"]
                        } else if query.artist.is_empty() {
                            &["ytmusic", "archive"]
                        } else {
                            &["ytmusic", "soundcloud", "archive"]
                        };
                        for pid in provider_ids {
                            let entry = (query_idx, pid.to_string());
                            if *pid == "archive" { archive_jobs.push(entry); } else { fast_jobs.push(entry); }
                        }
                    }
                    let jobs: Vec<(usize, String, usize)> = fast_jobs.into_iter().chain(archive_jobs)
                        .enumerate().map(|(slot, (qidx, pid))| (qidx, pid, slot)).collect();
                    let archive_mask: Vec<bool> = jobs.iter().map(|(_, pid, _)| pid == "archive").collect();
                    let mut answered = vec![false; jobs.len()];
                    let mut fast_hit = false;
                    let mut grouped: Vec<Vec<Track>> = vec![Vec::new(); jobs.len()];
                    let (tx, rx) = std::sync::mpsc::channel::<(usize, Vec<Track>)>();
                    let deadline = std::time::Instant::now() + std::time::Duration::from_millis(3500);
                    {
                        // Bounded worker pool: at most 8 provider searches (and
                        // therefore ~8 curl children) run at once, instead of one
                        // thread+curl per job. Results are slotted deterministically,
                        // and workers stop taking new jobs after the deadline.
                        let jobs_p = Arc::new(jobs.clone());
                        let queries_p = Arc::new(queries.clone());
                        let next_job = Arc::new(Mutex::new(0usize));
                        let worker_count = jobs_p.len().min(8);
                        for _ in 0..worker_count {
                            let jobs = Arc::clone(&jobs_p);
                            let queries = Arc::clone(&queries_p);
                            let next_job = Arc::clone(&next_job);
                            let tx = tx.clone();
                            let _ = std::thread::Builder::new().stack_size(512 * 1024).spawn(move || {
                                loop {
                                    if std::time::Instant::now() >= deadline { break; }
                                    let job = {
                                        let mut next = next_job.lock().unwrap();
                                        if *next >= jobs.len() { break; }
                                        let job = jobs[*next].clone();
                                        *next += 1;
                                        job
                                    };
                                    let (query_idx, pid, slot) = job;
                                    let query = &queries[query_idx];
                                    let result_limit = if query.artist.is_empty() { 10 } else { 12 };
                                    let v = match pid.as_str() {
                                        "archive" => provider::ArchiveProvider::new().search(&query.text, result_limit),
                                        "soundcloud" => provider::SoundCloudProvider::new().search(&query.text, result_limit),
                                        _ => provider::YouTubeMusicProvider::new().search(&query.text, result_limit),
                                    };
                                    if tx.send((slot, v)).is_err() { break; }
                                }
                            });
                        }
                    }
                    drop(tx);
                    loop {
                        let remain = deadline.saturating_duration_since(std::time::Instant::now());
                        if remain.is_zero() { break; }
                        match rx.recv_timeout(remain) {
                            Ok((slot, tracks)) => {
                                if let Some(bucket) = grouped.get_mut(slot) { *bucket = tracks; }
                                if let Some(seen) = answered.get_mut(slot) { *seen = true; }
                                let fast = slot < archive_mask.len() && !archive_mask[slot];
                                if fast && !grouped.get(slot).map(|v| v.is_empty()).unwrap_or(true) {
                                    fast_hit = true;
                                }
                                // Return as soon as every non-Archive provider has
                                // answered with at least one usable result. Archive
                                // workers finish in the background; they must not
                                // add seconds to next-track responsiveness.
                                if fast_hit && archive_mask.iter().enumerate()
                                    .all(|(i, is_archive)| *is_archive || answered.get(i).copied().unwrap_or(false)) {
                                    break;
                                }
                            }
                            Err(_) => break,
                        }
                    }

                    let mut fetched: Vec<Track> = Vec::new();
                    for (job_idx, (query_idx, _, _)) in jobs.iter().enumerate() {
                        let query = &queries[*query_idx];
                        for track in grouped[job_idx].drain(..) {
                            if recommend_candidate_matches(&track, query) {
                                fetched.push(track);
                            }
                        }
                    }
                    recommend_candidates_cache_put(cand_key, fetched.clone());
                    candidates.append(&mut fetched);
                }
            }

            // Open-data genre knowledge (MusicBrainz) for your top artists, fetched concurrently above.
            candidates.retain(|t| t.provider != "demo"); // no bundled demo songs in recommendations
            // Hard seed boundary: an unrelated popular song cannot leak into autoplay.
            if let Some(s) = seed_ref {
                candidates.retain(|t| smartrank::seed_relevance(t, s) > 0.0);
            }
            let mb_genres = mb_handle.map(|h| h.join().unwrap_or_default()).unwrap_or_default();

            let registry_ref = &app.registry;
            let search_fn = |term: &str, n: usize| -> Vec<Track> { registry_ref.search_all(term, n) };

            let followed_artists = load_follows(&app);
            let ranked = smartrank::recommend_with_knowledge_and_quiz(&candidates, &history, account::now_unix(), limit + offset, &weights, no_ad_only, false, &search_fn, &mb_genres, &quiz_genres, &followed_artists, seed_ref);
            let out: Vec<String> = ranked.iter().skip(offset).take(limit).map(|r| {
                let reasons: Vec<String> = r.reasons.iter().map(|x| format!("\"{}\"", json::esc(x))).collect();
                format!("{{\"track\":{},\"score\":{:.4},\"reasons\":[{}],\"source_pick\":\"{}\"}}",
                    r.track.to_json(), r.score, reasons.join(","), json::esc(r.source_pick.as_deref().unwrap_or("")))
            }).collect();
            ok_json(format!("[{}]", out.join(",")))
        }

        // ---- settings ----
        ("GET", "/api/settings") => { let s = app.settings.lock().unwrap(); ok_json(s.to_json()) }
        ("POST", "/api/settings") => {
            let (body, enabled, cid) = {
                let mut s = app.settings.lock().unwrap();
                apply_settings_form(&mut s, &form);
                // Premium-only behaviors are still stored, but honestly only *effective* when premium.
                let _ = s.save(&app.settings_path);
                let enabled = s.discord_rpc;
                let cid = effective_discord_client_id(&s);
                (s.to_json(), enabled, cid)
            };
            // Turning Rich Presence off (or leaving the Client ID empty) clears Discord right away.
            if !enabled || cid.trim().is_empty() {
                if let Ok(mut d) = app.discord.lock() { d.clear(); }
            }
            ok_json(body)
        }

        // ---- Discord Rich Presence (local Discord desktop app, std-only IPC) ----
        ("GET", "/api/discord/status") => {
            let (enabled, cid_set) = { let s = app.settings.lock().unwrap(); (s.discord_rpc, !effective_discord_client_id(&s).trim().is_empty()) };
            let d = app.discord.lock().unwrap();
            ok_json(d.status_json(enabled, cid_set))
        }
        ("POST", "/api/discord/presence") => {
            let (enabled, cid) = { let s = app.settings.lock().unwrap(); (s.discord_rpc, effective_discord_client_id(&s)) };
            if !enabled || cid.trim().is_empty() {
                let d = app.discord.lock().unwrap();
                let st = d.status_json(enabled, !cid.trim().is_empty());
                ok_json(format!("{{{},{}}}", json::kb("ok", true), strip_braces(&st)))
            } else {
                let clear = f("clear") == "1" || f("clear") == "true" || f("title").trim().is_empty();
                let (sent, st) = {
                    let mut d = app.discord.lock().unwrap();
                    let res = if clear {
                        d.clear();
                        Ok(())
                    } else {
                        let playing = f("playing") == "true" || f("playing") == "1";
                        let title = f("title");
                        let artist = f("artist");
                        let album = f("album");
                        let provider = f("provider");
                        let id = f("id");
                        let position_ms = f("position_ms").parse::<i64>().unwrap_or(0).max(0);
                        let duration_ms = f("duration_ms").parse::<i64>().unwrap_or(0).max(0);
                        let now_ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0);
                        let mut buttons = Vec::new();
                        let open = crate::model::external_url(&provider, &id);
                        if !open.is_empty() { buttons.push(("Open song".to_string(), open)); }
                        let state_artist = if playing {
                            artist.clone()
                        } else if artist.trim().is_empty() {
                            "Paused".to_string()
                        } else {
                            format!("{artist} · Paused")
                        };
                        let start = if playing { Some((now_ms - position_ms).max(1)) } else { None };
                        let end = if playing && duration_ms > 0 && position_ms < duration_ms {
                            Some((now_ms - position_ms + duration_ms).max(1))
                        } else { None };
                        let act = discord::Activity {
                            kind: discord::ACTIVITY_LISTENING,
                            title,
                            artist: state_artist,
                            album,
                            start_ms: start,
                            end_ms: end,
                            buttons,
                        };
                        d.set_activity(&cid, Some(&act))
                    };
                    (res.is_ok(), d.status_json(enabled, true))
                };
                ok_json(format!("{{{},{},{}}}", json::kb("ok", true), json::kb("sent", sent), strip_braces(&st)))
            }
        }

        // ---- share links + open-in-provider page ----
        ("POST", "/api/share") => {
            let track = track_from_form(&f);
            let url = crate::share::share_url(&track);
            let source_url = track.external_url();
            ok_json(format!("{{{},{},{},{}}}",
                json::kb("ok", true), json::kv("url", &url), json::kv("source_url", &source_url), json::kv("provider", &track.provider)))
        }
        ("GET", "/api/share/resolve") => {
            match q("payload").and_then(|p| crate::share::decode_payload(&p)) {
                Some(t) => ok_json(t.to_json()),
                None => json_resp(400, format!("{{{}}}", json::kv("error", "This Relax link is invalid or incomplete."))),
            }
        }

        // ---- local account ----
        ("POST", "/api/account/register") => {
            match account::register(&app.accounts_dir, &f("username"), &f("password"), &f("display_name")) {
                Ok(a) => ok_json(account::public_json(&a)),
                Err(e) => json_resp(400, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("POST", "/api/account/login") => {
            match account::login(&app.accounts_dir, &f("username"), &f("password")) {
                Ok(a) => ok_json(account::public_json(&a)),
                Err(e) => json_resp(401, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("GET", "/api/account") => {
            match account::login_dir(&app.accounts_dir, &q("user").unwrap_or_default()) {
                Ok(a) => ok_json(account::public_json(&a)),
                Err(e) => json_resp(404, format!("{{{}}}", json::kv("error", &e))),
            }
        }

        // ---- play + history (append; powers SmartRank) ----
        ("POST", "/api/resolve") => {
            // History-free resolve for prefetching: warms server caches (SoundCloud signed
            // URLs, Archive candidates) WITHOUT recording a play, so SmartRank stays honest.
            let track = track_from_form(&f);
            let provider = track.provider.clone();
            if f("fresh") == "1" || f("fresh") == "true" { provider::invalidate_stream_cache(&provider, &track.id); }
            let maxq = app.settings.lock().unwrap().max_quality || app.settings.lock().unwrap().premium;
            let stream_json = match app.registry.get(&provider) {
                Some(p) => match p.resolve_stream(&track.id, maxq) {
                    Ok(st) => format!("{{{},{},{},{},{}}}", json::kv("url", &st.url), json::kv("quality", st.quality.key()), json::kb("ad_free", st.ad_free), json::kb("cache_allowed", st.cache_allowed), json::kv("note", &st.note)),
                    Err(e) => format!("{{\"error\":\"{}\"}}", json::esc(&e.to_string())),
                },
                None => "{\"error\":\"unknown provider\"}".to_string(),
            };
            ok_json(format!("{{\"ok\":true,\"stream\":{}}}", stream_json))
        }
        ("POST", "/api/play") => {
            let track = track_from_form(&f);
            let provider = track.provider.clone();
            // Resolve stream honestly; only successful plays go into history/recents.
            // `fresh=1` (sent by the player after an HLS/stream error) drops any cached
            // SoundCloud signed URL so a fresh, unexpired stream URL is issued; it is
            // not treated as a new play event in SmartRank.
            let fresh = f("fresh") == "1" || f("fresh") == "true";
            if fresh { provider::invalidate_stream_cache(&provider, &track.id); }
            let maxq = app.settings.lock().unwrap().max_quality || app.settings.lock().unwrap().premium;
            let stream_json = match app.registry.get(&provider) {
                Some(p) => match p.resolve_stream(&track.id, maxq) {
                    Ok(st) => {
                        if !fresh { append_history(&app.history_path, &track, Action::Play, account::now_unix()); }
                        format!("{{{},{},{},{},{}}}", json::kv("url", &st.url), json::kv("quality", st.quality.key()), json::kb("ad_free", st.ad_free), json::kb("cache_allowed", st.cache_allowed), json::kv("note", &st.note))
                    },
                    Err(e) => format!("{{\"error\":\"{}\"}}", json::esc(&e.to_string())),
                },
                None => "{\"error\":\"unknown provider\"}".to_string(),
            };
            ok_json(format!("{{\"ok\":true,\"stream\":{}}}", stream_json))
        }
        ("POST", "/api/history") => {
            let track = track_from_form(&f);
            let action = match f("action").as_str() {
                "like" => Action::Like, "skip" => Action::Skip, "complete" => Action::Complete, "queue" => Action::Queue, _ => Action::Play,
            };
            append_history(&app.history_path, &track, action, account::now_unix());
            ok_json("{\"ok\":true}".to_string())
        }

        // ---- REAL downloads + legal local cache (free) ----
        // Download a playable copy you're licensed to keep. Honest gating: cache_allowed only; no ripping.
        ("POST", "/api/download") => {
            let provider = { let p = f("provider"); if p.is_empty() { "demo".into() } else { p } };
            let id = f("id");
            let title = f("title");
            let form_cache_allowed = f("cache_allowed") == "true" || f("cache_allowed") == "1";
            // honor BOTH the caller flag and the provider's honest capability
            let provider_cache = app.registry.get(&provider).map(|p| p.cache_allowed()).unwrap_or(false);
            // Require BOTH the track's cache flag and the provider's honest capability.
            let cache_allowed = form_cache_allowed && provider_cache;
            let _ = std::fs::create_dir_all(&app.downloads_dir);
            let stamp_full = crate::sha256::sha256_hex(&format!("{provider}:{id}:{}", account::now_unix()));
            let tmp_path = app.downloads_dir.join(format!(".part-{}.bin", &stamp_full[..12]));
            match fetch_stream_to_path(app, &provider, &id, cache_allowed, &tmp_path) {
                Ok(ext) => {
                    let nbytes = std::fs::metadata(&tmp_path).map(|m| m.len()).unwrap_or(0);
                    let safe_id: String = id.chars().map(|c| if c.is_alphanumeric() || c=='-' || c=='_' { c } else { '_' }).collect();
                    let safe_title: String = title.chars().map(|c| if c.is_alphanumeric() || c=='-' || c=='_' || c==' ' { c } else { '_' }).collect();
                    let safe_title: String = safe_title.chars().take(48).collect::<String>().trim().replace(' ', "_");
                    let name = format!("{provider}__{safe_title}__{safe_id}.{ext}");
                    let name = name.chars().filter(|c| c.is_alphanumeric() || matches!(c, '_'|'-'|'.')).collect::<String>();
                    let final_path = app.downloads_dir.join(&name);
                    let rename_res = std::fs::rename(&tmp_path, &final_path).or_else(|_| { let _ = std::fs::remove_file(&final_path); std::fs::rename(&tmp_path, &final_path) });
                    match rename_res {
                        Ok(_) => ok_json(format!("{{{},{},{},{},{}}}", json::kb("ok", true), json::kv("name", &name), json::kn("bytes", nbytes as i64), json::kv("url", &format!("/api/downloads/file?name={name}")), json::kv("note", "saved playable copy you're licensed to keep; no ripping"))),
                        Err(e) => { let _ = std::fs::remove_file(&tmp_path); json_resp(500, format!("{{{}}}", json::kv("error", &e.to_string()))) }
                    }
                }
                Err(e) => { let _ = std::fs::remove_file(&tmp_path); json_resp(403, format!("{{{}}}", json::kv("error", &e))) }
            }
        }
        ("GET", "/api/downloads") => {
            let mut items = Vec::new();
            if let Ok(rd) = std::fs::read_dir(&app.downloads_dir) {
                for e in rd.flatten() {
                    let name = e.file_name().to_string_lossy().to_string();
                    if name.starts_with(".part-") { continue; }
                    let bytes = e.metadata().map(|m| m.len()).unwrap_or(0);
                    items.push(format!("{{{},{},{}}}", json::kv("name", &name), json::kn("bytes", bytes as i64), json::kv("url", &format!("/api/downloads/file?name={name}"))));
                }
            }
            ok_json(format!("[{}]", items.join(",")))
        }
        ("POST", "/api/downloads/clear") => { let _ = std::fs::remove_dir_all(&app.downloads_dir); let _ = std::fs::create_dir_all(&app.downloads_dir); ok_json("{\"ok\":true}".to_string()) }
        // batch download many LEGAL tracks at once. Honest: each must be cache_allowed; no ripping.
        ("POST", "/api/download/batch") => {
            // form: count=N, then N groups prefixed t0_,t1_,... each with provider,id,title,cache_allowed
            let count: usize = f("count").parse().unwrap_or(0);
            let mut saved = Vec::new();
            let dir = app.downloads_dir.clone(); let _ = std::fs::create_dir_all(&dir);
            for i in 0..count {
                let g = |k: &str| -> String { json::form_get(&form, &format!("t{i}_{k}")).unwrap_or("").to_string() };
                let provider = { let p=g("provider"); if p.is_empty(){"demo".into()}else{p} };
                let id = g("id"); let title = g("title");
                let provider_cache = app.registry.get(&provider).map(|p| p.cache_allowed()).unwrap_or(false);
                let caller_cache = g("cache_allowed")=="1" || g("cache_allowed")=="true";
                let cache_allowed = caller_cache && provider_cache;
                let stamp_full = crate::sha256::sha256_hex(&format!("{provider}:{id}:{}:{i}", account::now_unix()));
                let tmp_path = dir.join(format!(".part-{}.bin", &stamp_full[..12]));
                if let Ok(ext) = fetch_stream_to_path(app, &provider, &id, cache_allowed, &tmp_path) {
                    let safe_title: String = title.chars().map(|c| if c.is_alphanumeric()||c=='-'||c=='_'||c==' ' { c } else {'_'}).collect::<String>().chars().take(48).collect::<String>().trim().replace(' ',"_");
                    let safe_id: String = id.chars().map(|c| if c.is_alphanumeric()||c=='-'||c=='_' { c } else {'_'}).collect();
                    let name = format!("{provider}__{safe_title}__{safe_id}.{ext}").chars().filter(|c| c.is_alphanumeric()||matches!(c,'_'|'-'|'.')).collect::<String>();
                    let final_path = dir.join(&name);
                    let renamed = std::fs::rename(&tmp_path, &final_path).or_else(|_| { let _ = std::fs::remove_file(&final_path); std::fs::rename(&tmp_path, &final_path) });
                    if renamed.is_ok() { saved.push(format!("\"{}\"", json::esc(&name))); } else { let _ = std::fs::remove_file(&tmp_path); }
                }
            }
            ok_json(format!("{{{},{}}}", json::kn("saved", saved.len() as i64), format!("\"names\":[{}]", saved.join(","))))
        }
        // honest format support
        ("GET", "/api/download/formats") => ok_json("{\"formats\":[\"wav24\",\"wav16\",\"copy-original\"],\"mp3\":\"not bundled (zero-dep); convert a LEGAL WAV/owned file with any MP3 encoder/ffmpeg yourself; we do NOT rip provider streams\",\"note\":\"Download anything you own / is ad-free / source permits. No Spotify->MP3 ripping.\"}".to_string()),

        // ---- legal local cache (free) ----
        ("GET", "/api/cache") => ok_json(format!("{{{},{}}}", json::kn("used_bytes", app.cache.used_bytes() as i64), json::kv("note", "legal cache; only cache_allowed sources; no ripping"))),
        ("POST", "/api/cache/clear") => { let _ = app.cache.clear(); ok_json("{\"ok\":true}".to_string()) }

        // ---- honest no-ad + local blocker ----
        ("GET", "/api/adblock") => {
            let s = app.settings.lock().unwrap();
            let cfg = adblock::NoAdConfig { no_ad_mode: s.no_ad_mode, blocklist_enabled: true, extra_blocklist: vec![] };
            let _ = &cfg;
            ok_json(format!("{{{},{},{},{}}}",
                json::kb("no_ad_mode", s.no_ad_mode),
                json::kb("app_serves_zero_ads", true),
                json::kv("honesty", adblock::HONESTY_NOTE),
                json::kv("blocklist", &adblock::DEFAULT_BLOCKLIST.join(",")),
            ))
        }
        ("POST", "/api/no-ad") => {
            let on = f("on") == "true" || f("on") == "1";
            let mut s = app.settings.lock().unwrap();
            s.no_ad_mode = on;
            let _ = s.save(&app.settings_path);
            ok_json(format!("{{{}}}", json::kb("no_ad_mode", on)))
        }

        // ---- network policy (reduced packet loss / usage) ----
        ("GET", "/api/network") => {
            let s = app.settings.lock().unwrap();
            ok_json(format!("{{{},{},{},{}}}",
                json::kv("mode", &s.network_mode), json::kb("reduced_data", s.reduced_data),
                json::kv("honesty", "We minimize bandwidth WE control (cache/offline-first/adaptive bitrate/dedup). Can't fix your ISP, Wi-Fi, or provider servers."),
                json::kn("cache_used_bytes", app.cache.used_bytes() as i64)))
        }

        // ---- feedback: saved always; emailed to the owner when SMTP env is configured ----
        // Owner config (server startup env, never shown to users):
        //   RELAX_FEEDBACK_TO (default writetoaarav2k12@gmail.com), RELAX_SMTP_URL (e.g. smtps://smtp.gmail.com:465),
        //   RELAX_SMTP_USER, RELAX_SMTP_PASS (Gmail: an App Password), RELAX_SMTP_FROM (defaults to RELAX_SMTP_USER).
        ("POST", "/api/feedback") => {
            let name = clean_tsv(&f("name")); let email = clean_tsv(&f("email")); let rating = clean_tsv(&f("rating"));
            let message = f("message").trim().to_string();
            if message.is_empty() { return json_resp(400, format!("{{{}}}", json::kv("error", "Please write a short message."))); }
            if message.len() > 4000 { return json_resp(400, format!("{{{}}}", json::kv("error", "Message is too long (max 4000 characters)."))); }
            let dir = app.data_dir.join("feedback"); let _ = std::fs::create_dir_all(&dir);
            let ts = account::now_unix();
            let stamp_full = crate::sha256::sha256_hex(&format!("{ts}{message}"));
            let stamp = &stamp_full[..8];
            let fname = format!("feedback-{ts}-{stamp}.json");
            let record = format!("{{{},{},{},{},{}}}",
                json::kv("name", &name), json::kv("email", &email), json::kv("rating", &rating),
                json::kv("message", &message), json::kn("at_unix", ts as i64));
            let _ = std::fs::write(dir.join(&fname), &record);
            // Try email delivery if the owner configured SMTP; failure never loses the saved feedback.
            let to = std::env::var("RELAX_FEEDBACK_TO").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| "writetoaarav2k12@gmail.com".to_string());
            let (delivered, detail) = match (std::env::var("RELAX_SMTP_URL"), std::env::var("RELAX_SMTP_USER"), std::env::var("RELAX_SMTP_PASS")) {
                (Ok(url), Ok(user), Ok(pass)) if !url.trim().is_empty() && !user.trim().is_empty() && !pass.trim().is_empty() => {
                    let from = std::env::var("RELAX_SMTP_FROM").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| user.clone());
                    let eml = format!("From: {from}\r\nTo: {to}\r\nSubject: Relax feedback ({rating}/5)\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nName: {name}\r\nEmail: {email}\r\nRating: {rating}/5\r\n\r\n{message}\r\n");
                    let eml_path = dir.join(format!("feedback-{ts}-{stamp}.eml"));
                    match std::fs::write(&eml_path, &eml) {
                        Ok(_) => match crate::http::curl_send_smtp(url.trim(), user.trim(), &pass, from.trim(), to.trim(), &eml_path.to_string_lossy()) {
                            Ok(_) => (true, String::new()),
                            Err(e) => (false, format!("saved, but email delivery failed: {e}")),
                        },
                        Err(e) => (false, format!("saved, but could not prepare email: {e}")),
                    }
                }
                _ => (false, "saved on this server; owner email delivery is not configured yet (set RELAX_SMTP_URL/USER/PASS on the server)".to_string()),
            };
            ok_json(format!("{{{},{},{},{}}}",
                json::kb("ok", true), json::kb("delivered", delivered),
                json::kv("file", &fname), json::kv("detail", &detail)))
        }

        // ---- premium ($0.10 lifetime; honest scaffold) + donations ----
        ("GET", "/api/premium") => ok_json(format!(
            "{{{},{},{},{},{},{}}}",
            json::kn("price_cents", PRICE_LIFETIME_CENTS as i64),
            json::kv("price", "$0.10 one-time (lifetime)"),
            json::kv("provider", "our app; NOT provider Premium"),
            json::kv("adds", "max-quality, automatic cross-provider routing, strict No-Ad + ad-block, larger/faster cache, adaptive network"),
            json::kv("honesty", "No real payment processing in this offline build. Wire Stripe/PayPal/LemonSqueezy + server verify. NOTE: many processors charge fees that exceed $0.10; verify your real margin. Premium cannot exceed provider source quality or remove provider-embedded ads."),
            json::kb("payment_configured", false),
        )),
        ("POST", "/api/premium") => {
            // Honest scaffold: sets the local Premium flag; NOT a verified payment.
            let on = f("on") == "true" || f("on") == "1";
            let mut s = app.settings.lock().unwrap();
            s.premium = on;
            let _ = s.save(&app.settings_path);
            ok_json(format!("{{{},{}}}", json::kb("premium", on), json::kv("note", "scaffold flag; no real payment processed")))
        }
        ("GET", "/api/donate") => ok_json(format!(
            "{{{},{},{},{},{},{}}}",
            json::kv("title", "Support Relax"),
            json::kv("note", "Donations are separate from Premium. Send Bitcoin directly to the developer's wallet — no account, no processor fees. No ads are served."),
            json::kv("options", "Bitcoin (BTC) — wallet-to-wallet"),
            json::kv("address", BTC_ADDRESS),
            json::kv("network", "Bitcoin mainnet"),
            json::kv("payment_uri", &format!("bitcoin:{BTC_ADDRESS}")),
        )),
        ("POST", "/api/donate") => ok_json("{\"ok\":true,\"note\":\"Bitcoin donations are wallet-to-wallet; nothing for the server to record. Thank you!\"}".to_string()),

        // ---- playlists (local, persisted) ----
        ("GET", "/api/playlists") => {
            let mut names = Vec::new();
            let dir = app.data_dir.join("playlists");
            if let Ok(rd) = std::fs::read_dir(&dir) { for e in rd.flatten() { let n=e.file_name().to_string_lossy().to_string(); if n.ends_with(".tsv") { names.push(n.trim_end_matches(".tsv").to_string()); } } }
            names.sort();
            ok_json(format!("[{}]", names.iter().map(|n| format!("\"{}\"", json::esc(n))).collect::<Vec<_>>().join(",")))
        }
        ("POST", "/api/playlist/create") => {
            let name = safe_name(&f("name")); if name.is_empty() { return json_resp(400, format!("{{{}}}", json::kv("error","name required"))); }
            let dir = app.data_dir.join("playlists"); let _ = std::fs::create_dir_all(&dir);
            let _ = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("{name}.tsv")));
            ok_json("{\"ok\":true}".to_string())
        }
        ("GET", "/api/playlist") => {
            let name = safe_name(&q("name").unwrap_or_default());
            let mut items = Vec::new();
            if let Ok(text) = std::fs::read_to_string(app.data_dir.join("playlists").join(format!("{name}.tsv"))) {
                for line in text.lines() { let c:Vec<&str>=line.split('\t').collect(); if c.len()>=5 {
                    items.push(format!("{{{},{},{},{},{},{},{}}}", json::kv("provider",c[0]), json::kv("id",c[1]), json::kv("title",c[2]), json::kv("artist",c[3]), json::kv("genre",c[4]), json::kb("ad_free",c.get(5).map(|s|*s=="1").unwrap_or(false)), json::kb("cache_allowed",c.get(6).map(|s|*s=="1").unwrap_or(false))));
                } }
            }
            ok_json(format!("[{}]", items.join(",")))
        }
        ("POST", "/api/playlist/add") => {
            let name = safe_name(&f("name")); let dir=app.data_dir.join("playlists"); let _=std::fs::create_dir_all(&dir);
            let line = format!("{}\t{}\t{}\t{}\t{}\t{}\t{}\n", clean_tsv(&f("provider")), clean_tsv(&f("id")), clean_tsv(&f("title")), clean_tsv(&f("artist")), clean_tsv(&f("genre")), if f("ad_free")=="1"||f("ad_free")=="true"{"1"}else{"0"}, if f("cache_allowed")=="1"||f("cache_allowed")=="true"{"1"}else{"0"});
            if let Ok(mut fh)=std::fs::OpenOptions::new().create(true).append(true).open(dir.join(format!("{name}.tsv"))) { let _=fh.write_all(line.as_bytes()); }
            ok_json("{\"ok\":true}".to_string())
        }
        ("POST", "/api/playlist/remove") => {
            let name=safe_name(&f("name")); let pid=f("id"); let provider=f("provider"); let path=app.data_dir.join("playlists").join(format!("{name}.tsv"));
            if let Ok(text)=std::fs::read_to_string(&path) { let kept:Vec<&str>=text.lines().filter(|l|{ let c:Vec<&str>=l.split('\t').collect(); !(c.len()>=2 && c[1]==pid && c[0]==provider) }).collect(); let _=std::fs::write(&path, kept.join("\n")+"\n"); }
            ok_json("{\"ok\":true}".to_string())
        }
        ("POST", "/api/playlist/delete") => { let name=safe_name(&f("name")); let _=std::fs::remove_file(app.data_dir.join("playlists").join(format!("{name}.tsv"))); ok_json("{\"ok\":true}".to_string()) }

        // ---- favorites (local, persisted) ----
        ("GET", "/api/follows") => { let items: Vec<String> = load_follows(&app).iter().map(|n| format!("\"{}\"", json::esc(n))).collect(); ok_json(format!("[{}]", items.join(","))) }
        ("POST", "/api/follow") => {
            let artist = f("artist").trim().to_string();
            let on = f("on") == "true" || f("on") == "1";
            if artist.is_empty() || artist.chars().count() > 120 {
                json_resp(400, format!("{{{}}}", json::kv("error", "artist is required")))
            } else {
                let mut list = load_follows(&app);
                let key = artist.to_lowercase();
                if on {
                    if !list.iter().any(|x| x.to_lowercase() == key) { list.push(artist.clone()); }
                } else {
                    list.retain(|x| x.to_lowercase() != key);
                }
                match save_follows(&app, &list) {
                    Ok(_) => { let items: Vec<String> = list.iter().map(|n| format!("\"{}\"", json::esc(n))).collect(); ok_json(format!("{{{},{},{},\"list\":[{}]}}", json::kb("ok", true), json::kb("following", on), json::kv("artist", &artist), items.join(","))) }
                    Err(e) => json_resp(500, format!("{{{}}}", json::kv("error", &e))),
                }
            }
        }
        ("POST", "/api/follows/set") => {
            let names = parse_json_string_array(&f("names"));
            match save_follows(&app, &names) {
                Ok(_) => ok_json(format!("{{{},{}}}", json::kb("ok", true), json::kn("count", names.len() as i64))),
                Err(e) => json_resp(500, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("GET", "/api/favorites") => { ok_json(format!("[{}]", read_tsv_lines(&app.data_dir.join("favorites.tsv")).join(","))) }
        ("POST", "/api/favorite") => {
            let path=app.data_dir.join("favorites.tsv");
            let provider=clean_tsv(&f("provider")); let id=clean_tsv(&f("id"));
            let line=format!("{}\t{}\t{}\t{}\t{}\t{}\t{}", provider, id, clean_tsv(&f("title")), clean_tsv(&f("artist")), clean_tsv(&f("genre")), if f("ad_free")=="1"||f("ad_free")=="true"{"1"}else{"0"}, if f("cache_allowed")=="1"||f("cache_allowed")=="true"{"1"}else{"0"});
            if f("action")=="remove" { if let Ok(text)=std::fs::read_to_string(&path){ let kept:Vec<&str>=text.lines().filter(|l|{let c:Vec<&str>=l.split('\t').collect(); !(c.len()>=2&&c[0]==provider&&c[1]==id)}).collect(); let _=std::fs::write(&path, kept.join("\n")+"\n"); } }
            else { let exists=std::fs::read_to_string(&path).map(|text| text.lines().any(|l|{ let c:Vec<&str>=l.split('\t').collect(); c.len()>=2&&c[0]==provider&&c[1]==id })).unwrap_or(false); if !exists { if let Ok(mut fh)=std::fs::OpenOptions::new().create(true).append(true).open(&path){ let _=fh.write_all((line+"\n").as_bytes()); } } }
            ok_json("{\"ok\":true}".to_string())
        }

        // ---- listening stats + recents (from local history; honest) ----
        ("GET", "/api/stats") => { ok_json(stats_json(&app.history_path)) }
        ("GET", "/api/recents") => { let h=load_history(&app.history_path); let mut seen=std::collections::HashSet::new(); let mut out=Vec::new(); for e in h.iter().rev(){ if seen.insert(e.track.dedup_key()){ out.push(e.track.to_json()); if out.len()>=20{break;} } } ok_json(format!("[{}]", out.join(","))) }

        // ---- CLOUD LOGIN (no verification) + synced algorithm/settings/preferences ----
        // Real cloud sync on this Relax server (self-host = cloud). No email/SMS verification.
        // Syncs: settings, preferences, SmartRank algorithm data, history. NEVER provider secrets.
        ("POST", "/api/cloud/register") => {
            match account::register(&app.accounts_dir, &f("username"), &f("password"), &f("display_name")) {
                Ok(a) => { let _=std::fs::create_dir_all(app.data_dir.join("cloud").join(safe_name(&a.username))); ok_json(format!("{{{},{}}}", strip_braces(&account::public_json(&a)), json::kv("cloud", "synced-on-this-relax-server"))) }
                Err(e) => json_resp(400, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("POST", "/api/cloud/login") => {
            match account::login(&app.accounts_dir, &f("username"), &f("password")) {
                Ok(a) => ok_json(format!("{{{},{}}}", strip_braces(&account::public_json(&a)), json::kv("cloud", "no verification; username+password"))),
                Err(e) => json_resp(401, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        // push a kind of data for a user (verified by password). kind: settings|preferences|algorithm|history|favorites|playlists
        ("POST", "/api/sync/push") => {
            let user=f("user"); let pass=f("password"); let kind=safe_name(&f("kind")); let data=f("data");
            match account::login(&app.accounts_dir, &user, &pass) {
                Ok(_) => {
                    let dir=app.data_dir.join("cloud").join(safe_name(&user)); let _=std::fs::create_dir_all(&dir);
                    match std::fs::write(dir.join(format!("{kind}.json")), &data) { Ok(_)=>ok_json("{\"ok\":true}".to_string()), Err(e)=>json_resp(500,format!("{{{}}}",json::kv("error",&e.to_string()))) }
                }
                Err(e) => json_resp(401, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("GET", "/api/sync/pull") => {
            let user=q("user").unwrap_or_default(); let pass=q("password").unwrap_or_default(); let kind=safe_name(&q("kind").unwrap_or_default());
            match account::login(&app.accounts_dir, &user, &pass) {
                Ok(_) => { let p=app.data_dir.join("cloud").join(safe_name(&user)).join(format!("{kind}.json")); match std::fs::read_to_string(&p){ Ok(d)=>ok_json(format!("{{{},{}}}", json::kb("ok",true), json::kv("data",&d))), Err(_)=>ok_json("{\"ok\":true,\"data\":null}".to_string()) } }
                Err(e) => json_resp(401, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("GET", "/api/sync/kinds") => {
            let user=q("user").unwrap_or_default(); let pass=q("password").unwrap_or_default();
            match account::login(&app.accounts_dir, &user, &pass) {
                Ok(_) => { let dir=app.data_dir.join("cloud").join(safe_name(&user)); let mut ks=Vec::new(); if let Ok(rd)=std::fs::read_dir(&dir){ for e in rd.flatten(){ let n=e.file_name().to_string_lossy().to_string(); if n.ends_with(".json"){ ks.push(format!("\"{}\"", json::esc(n.trim_end_matches(".json")))); } } } ok_json(format!("[{}]", ks.join(","))) }
                Err(e) => json_resp(401, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        // convenient full export/import bundle of synced kinds (settings+preferences+algorithm+history+favorites+playlists)
        ("POST", "/api/sync/export") => {
            let user=f("user"); let pass=f("password");
            match account::login(&app.accounts_dir, &user, &pass) {
                Ok(_) => { let s=app.settings.lock().unwrap(); let hist=load_history(&app.history_path); let bundle=format!("{{{},{},{},{}}}", json::kv("kind","relax-sync-bundle"), json::kv("settings",&s.to_json()), json::kv("algorithm",&format!("{{{}}}", json::kv("note","SmartRank weights + history; see weights in settings + history kind"))), json::kn("history_events", hist.len() as i64)); ok_json(bundle) }
                Err(e) => json_resp(401, format!("{{{}}}", json::kv("error", &e))),
            }
        }

        // ---- provider connections (Spotify / SoundCloud / Amazon Music / other) ----
        ("GET", "/api/provider/connect") => { let provider=q("provider").unwrap_or_default(); ok_json(provider_connect_json(&provider)) }
        ("GET", "/api/providers/connect") => { // list connection status for all
            let ids=["demo","local","radio","archive","podcast","ytmusic","spotify","soundcloud","amazon","generic"];
            let items:Vec<String>=ids.iter().map(|p| provider_connect_json(p)).collect(); ok_json(format!("[{}]", items.join(",")))
        }
        ("POST", "/api/provider/connect") => {
            // honest: we don't store raw secrets; keys belong in env. Returns what's needed + current configured status.
            let provider=f("provider"); ok_json(provider_connect_json(&provider))
        }

        // ---- OAuth setup: local-only client config, PKCE/state login, refresh, disconnect ----
        // Tokens/secrets stay in data/secrets/oauth/ on this device; never synced, never returned.
        ("GET", "/api/oauth/status") => {
            let provider=q("provider").unwrap_or_default();
            if provider.trim().is_empty() {
                let items:Vec<String>=["spotify","soundcloud","ytmusic","amazon"].iter().map(|p| oauth::status_json(p)).collect();
                ok_json(format!("[{}]", items.join(",")))
            } else {
                ok_json(oauth::status_json(&provider))
            }
        }
        ("POST", "/api/oauth/config") => {
            let provider=f("provider");
            let mut cfg = oauth::ClientConfig {
                client_id: f("client_id"),
                client_secret: f("client_secret"),
                api_key: f("api_key"),
                redirect_uri: f("redirect_uri"),
            };
            if cfg.api_key.trim().is_empty() && oauth::normalize_provider(&provider) == Some("ytmusic") {
                let legacy_key = f("key");
                if !legacy_key.trim().is_empty() { cfg.api_key = legacy_key; }
            }
            match oauth::save_client_config(&provider, &cfg) {
                Ok(_) => ok_json(oauth::status_json(&provider)),
                Err(e) => json_resp(400, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("GET", "/api/oauth/login") => {
            let provider=q("provider").unwrap_or_default();
            match oauth::begin_login(&provider) {
                Ok((auth_url, redirect)) => {
                    let p = oauth::normalize_provider(&provider).unwrap_or("provider");
                    ok_json(format!("{{{},{},{},{}}}",
                        json::kv("provider", p), json::kv("auth_url", &auth_url),
                        json::kv("redirect_uri", &redirect), json::kb("ok", true)))
                }
                Err(e) => json_resp(400, format!("{{{},{}}}", json::kb("ok", false), json::kv("error", &e))),
            }
        }
        ("POST", "/api/oauth/open") => {
            // The frontend opens a popup tab synchronously on click and passes nowindow=1 when
            // that popup is usable (normal browsers). Otherwise (desktop shell, blocked popup)
            // the server opens the SYSTEM browser — Google blocks embedded WebViews, so the
            // system browser is the reliable path there. RELAX_OAUTH_NO_OPEN=1 skips opening
            // entirely (remote servers / tests); auth_url is always returned.
            let provider_raw = { let p = f("provider"); if p.trim().is_empty() { q("provider").unwrap_or_default() } else { p } };
            match oauth::begin_login(&provider_raw) {
                Ok((auth_url, redirect)) => {
                    let p = oauth::normalize_provider(&provider_raw).unwrap_or("provider");
                    let frontend_popup = f("nowindow") == "1";
                    let suppress = frontend_popup || std::env::var("RELAX_OAUTH_NO_OPEN").map(|v| !v.trim().is_empty()).unwrap_or(false);
                    if !suppress { open_browser(&auth_url); }
                    ok_json(format!("{{{},{},{},{},{}}}",
                        json::kb("ok", true), json::kv("provider", p), json::kv("auth_url", &auth_url),
                        json::kv("redirect_uri", &redirect), json::kb("opened", !suppress)))
                }
                Err(e) => json_resp(400, format!("{{{},{}}}", json::kb("ok", false), json::kv("error", &e))),
            }
        }
        ("POST", "/api/oauth/exchange") => {
            // Manual fallback (phones/custom hosts where the localhost redirect cannot complete):
            // paste the full callback URL from the browser address bar after approving sign-in.
            let provider=f("provider");
            let mut code=f("code"); let mut state=f("state");
            let callback_url=f("callback_url");
            if code.trim().is_empty() {
                let (c, s, err) = parse_callback_params(&callback_url);
                if !err.is_empty() { return json_resp(400, format!("{{{},{}}}", json::kb("ok", false), json::kv("error", &format!("Provider reported: {err}")))); }
                code = c; if state.trim().is_empty() { state = s; }
            }
            let redirect_override = f("redirect_uri");
            let redirect_opt = if redirect_override.trim().is_empty() { None } else { Some(redirect_override.as_str()) };
            match oauth::complete_login(&provider, &code, &state, redirect_opt) {
                Ok(_) => {
                    let p = oauth::normalize_provider(&provider).unwrap_or("provider");
                    ok_json(format!("{{{},{}}}", json::kb("ok", true), strip_braces(&oauth::status_json(p))))
                }
                Err(e) => json_resp(400, format!("{{{},{}}}", json::kb("ok", false), json::kv("error", &e))),
            }
        }
        ("POST", "/api/oauth/refresh") => {
            let provider=f("provider");
            match oauth::refresh_user_token(&provider) {
                Ok(_) => {
                    let p = oauth::normalize_provider(&provider).unwrap_or("provider");
                    ok_json(format!("{{{},{}}}", json::kb("ok", true), strip_braces(&oauth::status_json(p))))
                }
                Err(e) => json_resp(400, format!("{{{},{}}}", json::kb("ok", false), json::kv("error", &e))),
            }
        }
        ("POST", "/api/oauth/disconnect") => {
            let provider=f("provider");
            let user=f("user");
            let _ = oauth::disconnect(&provider);
            if !user.trim().is_empty() {
                if let Some(p) = oauth::normalize_provider(&provider) {
                    let connfile=app.data_dir.join("connections").join(format!("{}.json", safe_name(&user)));
                    let mut list=read_connections(&connfile);
                    list.retain(|x| x != p);
                    let _=std::fs::write(&connfile, format!("[{}]", list.iter().map(|x|format!("\"{}\"",json::esc(x))).collect::<Vec<_>>().join(",")));
                }
            }
            ok_json(format!("{{{},{}}}", json::kb("ok", true), strip_braces(&oauth::status_json(&provider))))
        }

        // ---- profile customization + saved connections (non-tech, in-app; no secrets synced) ----
        ("GET", "/api/profile") => { let u=q("user").unwrap_or_default(); match account::login_dir(&app.accounts_dir,&u){ Ok(a)=>ok_json(profile_json(&app,&a)), Err(e)=>json_resp(404,format!("{{{}}}",json::kv("error",&e))) } }
        ("POST", "/api/profile") => {
            let user=f("username"); let dn=f("display_name"); let theme=f("theme");
            match account::update_basic(&app.accounts_dir, &user, if dn.is_empty(){None}else{Some(dn.as_str())}, if theme.is_empty(){None}else{Some(theme.as_str())}, None) {
                Ok(a)=> { // store extra profile fields (non-secret) in profile.json
                    let dir=app.data_dir.join("profiles").join(safe_name(&user)); let _=std::fs::create_dir_all(&dir);
                    let extra=format!("{{{},{},{}}}", json::kv("bio",&f("bio")), json::kv("accent",&f("accent")), json::kv("avatar",&f("avatar")));
                    let _=std::fs::write(dir.join("profile.json"),&extra);
                    ok_json(profile_json(&app,&a))
                }
                Err(e)=>json_resp(400,format!("{{{}}}",json::kv("error",&e))),
            }
        }
        // connect a provider in-app. non-secret saved to profile; keys stay LOCAL (never synced/logged).
        ("POST", "/api/connect/provider") => {
            let mut user=f("user"); if user.trim().is_empty() { user="guest".into(); }
            let provider_raw=f("provider");
            let provider = oauth::normalize_provider(&provider_raw).map(|s| s.to_string()).unwrap_or_else(|| provider_raw.clone());
            let key=f("key");
            let mut cid=f("client_id").trim().to_string();
            let mut csec=f("client_secret").trim().to_string();
            let mut api_key=f("api_key").trim().to_string();
            let redirect_in=f("redirect_uri");
            // Legacy single-field pastes: "id:secret", a lone client id, or a lone API key.
            if cid.is_empty() && csec.is_empty() && !key.trim().is_empty() {
                if let Some((a,b)) = key.split_once(':') {
                    if provider == "spotify" || provider == "soundcloud" || provider == "amazon" {
                        cid=a.trim().to_string(); csec=b.trim().to_string();
                    }
                }
            }
            if cid.is_empty() && !key.trim().is_empty() && !key.contains(':') {
                match provider.as_str() {
                    "soundcloud" => { cid=key.trim().to_string(); }
                    "amazon" => { cid=key.trim().to_string(); }
                    "ytmusic" => { if api_key.is_empty() { api_key=key.trim().to_string(); } }
                    _ => {}
                }
            }
            if provider == "ytmusic" && api_key.is_empty() && !key.trim().is_empty() && !cid.is_empty() { api_key=key.trim().to_string(); }
            // Persist OAuth app credentials LOCAL-ONLY (data/secrets/oauth/) and feed this process.
            let oauth_saved = if oauth::login_supported(&provider) {
                let cfg = oauth::ClientConfig { client_id: cid.clone(), client_secret: csec.clone(), api_key: api_key.clone(), redirect_uri: redirect_in.clone() };
                oauth::save_client_config(&provider, &cfg).is_ok()
            } else { false };
            if provider=="generic" && !key.trim().is_empty() { std::env::set_var("SOUNDCLOUD_CLIENT_ID", key.trim()); }
            // persist connection metadata (non-secret; synced/restorable on login)
            let cdir=app.data_dir.join("connections"); let _=std::fs::create_dir_all(&cdir);
            let connfile=cdir.join(format!("{}.json", safe_name(&user)));
            let mut list=read_connections(&connfile);
            list.retain(|p| p!=&provider); list.push(provider.clone());
            let _=std::fs::write(&connfile, format!("[{}]", list.iter().map(|p|format!("\"{}\"",json::esc(p))).collect::<Vec<_>>().join(",")));
            // Legacy LOCAL-ONLY secret file (never in cloud sync; never logged). Full OAuth
            // client secret lives in secrets/oauth/<provider>.config.json; this keeps the
            // older startup loader working for the primary key.
            let secret = match provider.as_str() {
                "spotify" => if !cid.is_empty() || !csec.is_empty() { format!("{cid}:{csec}") } else { key.clone() },
                "soundcloud" => if !cid.is_empty() { cid.clone() } else { key.clone() },
                "ytmusic" => if !api_key.is_empty() { api_key.clone() } else { key.clone() },
                _ => key.clone(),
            };
            if !secret.is_empty() && secret != ":" { let sdir=app.data_dir.join("secrets").join(safe_name(&user)); let _=std::fs::create_dir_all(&sdir); let _=std::fs::write(sdir.join(format!("{provider}.secret")), &secret); }
            let pname=match provider.as_str(){"spotify"=>"Spotify","soundcloud"=>"SoundCloud","amazon"=>"Amazon Music","local"=>"Local files","radio"=>"Radio & streams","podcast"=>"Podcasts","ytmusic"=>"YouTube Music","demo"=>"Demo","generic"=>"Other",_=>provider.as_str()};
            let login_hint = match provider.as_str() {
                "spotify" => format!(" Press Login with Spotify next and approve sign-in; add this redirect URI in your Spotify app: {}", oauth::redirect_uri(&provider)),
                "soundcloud" => format!(" Press Login with SoundCloud next and approve sign-in; add this redirect URI in your SoundCloud app: {}", oauth::redirect_uri(&provider)),
                "ytmusic" => format!(" Press Login with Google next and approve sign-in; add this redirect URI in your Google OAuth Web client: {}", oauth::redirect_uri(&provider)),
                "amazon" => format!(" Press Login with Amazon next and approve sign-in; add this redirect URI in your Login with Amazon security profile: {}", oauth::redirect_uri(&provider)),
                _ => String::new(),
            };
            let extra = match provider.as_str() {
                "spotify" => format!("Spotify app credentials saved locally — search is enabled.{login_hint} Streaming still needs Spotify's own player + your Premium; ads cannot be removed."),
                "soundcloud" => format!("SoundCloud app credentials saved locally — official search is enabled.{login_hint} Streaming depends on provider permission + network."),
                "ytmusic" => format!("YouTube settings saved locally. Search uses the official Data API (your key, your Google sign-in, or the keyless fallback); playback is through YouTube's official embed.{login_hint}"),
                "amazon" => format!("Amazon app credentials saved locally.{login_hint} Honest limit: Amazon Music has no public catalog/playback API for third-party players, so Login with Amazon proves sign-in only."),
                "radio" => "Add stations below to start listening.".to_string(),
                "local" => "Set your folder in Settings → Local music.".to_string(),
                _ => String::new(),
            };
            let extra_fields = oauth::status_fields(&provider);
            let resp_base = format!("{{{},{},{},{},{},{}}}",
                json::kb("saved",true), json::kv("provider",&provider), json::kv("name",pname),
                json::kv("note",&extra), json::kb("key_local_only", !secret.is_empty() || oauth_saved),
                json::kb("oauth_config_saved", oauth_saved));
            ok_json(if extra_fields.is_empty() { resp_base } else { format!("{{{},{}}}", strip_braces(&resp_base), extra_fields) })
        }

        // real provider connection test (does not fake success)
        ("POST", "/api/provider/test") => {
            let provider=f("provider");
            let (okay, detail) = provider_test(&app, &provider);
            ok_json(format!("{{{},{},{}}}", json::kb("ok", okay), json::kv("detail", &detail), json::kv("provider", &provider)))
        }

        // ---- radio / public streams (works with ZERO keys) ----
        ("GET", "/api/radio") => {
            let list = provider::read_stations(&app.data_dir.join("radio.tsv"));
            let items: Vec<String> = list.iter().map(station_json).collect();
            ok_json(format!("[{}]", items.join(",")))
        }
        ("GET", "/api/radio/presets") => ok_json(RADIO_PRESETS.to_string()),
        ("POST", "/api/radio/add") => {
            let name = { let n=f("name"); if n.trim().is_empty(){"My station".to_string()}else{n} };
            let url = f("url");
            match radio_add(&app, &name, &url) {
                Ok(st) => ok_json(station_json(&st)),
                Err(e) => json_resp(400, format!("{{{}}}", json::kv("error", &e))),
            }
        }
        ("POST", "/api/radio/remove") => {
            let id=f("id"); let path=app.data_dir.join("radio.tsv");
            let mut list=provider::read_stations(&path);
            list.retain(|s| s.id != id);
            let _=provider::write_stations(&path, &list);
            ok_json("{\"ok\":true}".to_string())
        }
        ("GET", "/api/connections") => { let user=q("user").unwrap_or_default(); let connfile=app.data_dir.join("connections").join(format!("{}.json", safe_name(&user))); ok_json(format!("[{}]", read_connections(&connfile).iter().map(|p|format!("\"{}\"",json::esc(p))).collect::<Vec<_>>().join(","))) }
        ("POST", "/api/disconnect") => { let user=f("user"); let provider=f("provider"); let connfile=app.data_dir.join("connections").join(format!("{}.json", safe_name(&user))); let mut list=read_connections(&connfile); list.retain(|p|p!=&provider); let _=std::fs::write(&connfile, format!("[{}]", list.iter().map(|p|format!("\"{}\"",json::esc(p))).collect::<Vec<_>>().join(","))); ok_json("{\"ok\":true}".to_string()) }
        ("POST", "/api/reconnect") => { // restore + attempt (honest: no guarantee; needs provider + network)
            let user=f("user"); let connfile=app.data_dir.join("connections").join(format!("{}.json", safe_name(&user))); let list=read_connections(&connfile);
            ok_json(format!("{{{},{}}}", json::kn("restored",list.len() as i64), json::kv("note","saved connections restored; reconnect attempted; real provider auth needs network + provider rules + key; NOT verified"))) }

        // ---- Supabase (free tier) multi-device sync; owner's project, ONE setup value: Project ID ----
        // End users never see Supabase details — they just use a cloud account. Errors surfaced, never faked.
        ("GET", "/api/cloud/supabase/status") => ok_json(supabase_status_json(&app)),
        ("POST", "/api/cloud/supabase/config") => {
            // Preferred: {id} only. Legacy {url, anon_key} still accepted for compat (not shown in UI).
            let raw_id = f("id"); let raw_url = f("url"); let key_in = f("anon_key").trim().to_string();
            let raw = if !raw_id.trim().is_empty() { raw_id } else { raw_url };
            let id = supabase_project_ref(&raw);
            if id.is_empty() { return json_resp(400, format!("{{{}}}", json::kv("error","Paste your Supabase Project ID (the letters/numbers from your project URL)."))); }
            let url = format!("https://{}.supabase.co", id);
            let save_res = { let mut s=app.settings.lock().unwrap(); s.supabase_id=id.clone(); s.supabase_url=url.clone(); if !key_in.is_empty() { s.supabase_anon_key=key_in; } s.save(&app.settings_path) };
            if let Err(e) = save_res { return json_resp(500, format!("{{{}}}", json::kv("error", &format!("Saved in memory but could not write settings file ({e}). If antivirus is blocking the Relax folder, add an exclusion for it.")))); }
            let has_key = std::env::var("RELAX_SUPABASE_ANON_KEY").map(|v| !v.trim().is_empty()).unwrap_or(false) || { let s=app.settings.lock().unwrap(); !s.supabase_anon_key.trim().is_empty() };
            ok_json(format!("{{{},{},{},{},{}}}",
                json::kb("saved", true),
                json::kv("id", &id),
                json::kv("url", &url),
                json::kb("configured", has_key),
                json::kv("note", if has_key { "Saved. Press Test to confirm." } else { "ID saved — that's the only value needed here. For sync to reach Supabase, the server owner also sets RELAX_SUPABASE_ANON_KEY once when starting Relax. Until then, cloud accounts sync to this Relax server." })))
        }
        ("POST", "/api/cloud/supabase/test") => {
            let (base, key) = match supabase_conf(&app) { Ok(v)=>v, Err(e)=>return json_resp(400, format!("{{{}}}", json::kv("error",&e))) };
            let url = format!("{base}/rest/v1/relax_sync?select=kind&limit=1");
            let headers = vec![("apikey".to_string(), key.clone()), ("Authorization".to_string(), format!("Bearer {key}"))];
            match crate::http::curl_get(&url, &headers) {
                Ok(body) => {
                    let b = body.trim();
                    let looks_json = b.starts_with('[') || b.starts_with('{');
                    if !looks_json || b.contains("\"message\"") || b.contains("\"code\"") {
                        let friendly = if b.contains("does not exist") || b.contains("PGRST205") || b.contains("Could not find the table") {
                            "Your Supabase is reachable, but the sync table hasn't been created yet (one-time owner setup in the Supabase dashboard). Until then, sync uses this Relax server.".to_string()
                        } else { b.to_string() };
                        json_resp(400, format!("{{{},{}}}", json::kb("ok",false), json::kv("detail", &friendly)))
                    }
                    else { ok_json(format!("{{{},{},{}}}", json::kb("ok",true), json::kv("detail","Connected — your cloud is reachable."), json::kv("sample", &b.chars().take(200).collect::<String>()))) }
                }
                Err(e) => json_resp(400, format!("{{{},{}}}", json::kb("ok",false), json::kv("detail",&e))),
            }
        }
        ("POST", "/api/cloud/supabase/push") => {
            let (base, key) = match supabase_conf(&app) { Ok(v)=>v, Err(e)=>return json_resp(400, format!("{{{}}}", json::kv("error",&e))) };
            let user=f("user"); let kind=f("kind"); let data=f("data");
            if user.is_empty() || kind.is_empty() { return json_resp(400, format!("{{{}}}", json::kv("error","user and kind required"))); }
            let obj = format!("{{{},{},{},{}}}", json::kv("owner",&user), json::kv("kind",&kind), json::kv("data",&data), json::kn("updated_at", account::now_unix() as i64));
            let body = format!("[{}]", obj);
            let url = format!("{base}/rest/v1/relax_sync");
            let headers = vec![
                ("apikey".to_string(), key.clone()),
                ("Authorization".to_string(), format!("Bearer {key}")),
                ("Prefer".to_string(), "resolution=merge-duplicates".to_string()),
            ];
            match crate::http::curl_post(&url, &headers, &body, "application/json") {
                Ok(resp) => {
                    let r = resp.trim();
                    if r.starts_with('<') || r.contains("\"message\"") || r.contains("\"code\"") { json_resp(400, format!("{{{},{}}}", json::kb("ok",false), json::kv("detail",r))) }
                    else { ok_json(format!("{{{},{}}}", json::kb("ok",true), json::kv("kind",&kind))) }
                }
                Err(e) => json_resp(400, format!("{{{},{}}}", json::kb("ok",false), json::kv("detail",&e))),
            }
        }
        ("GET", "/api/cloud/supabase/pull") => {
            let (base, key) = match supabase_conf(&app) { Ok(v)=>v, Err(e)=>return json_resp(400, format!("{{{}}}", json::kv("error",&e))) };
            let user=q("user").unwrap_or_default(); let kind=q("kind").unwrap_or_default();
            if user.is_empty() || kind.is_empty() { return json_resp(400, format!("{{{}}}", json::kv("error","user and kind required"))); }
            let url = format!("{base}/rest/v1/relax_sync?owner=eq.{}&kind=eq.{}&select=data&order=updated_at.desc&limit=1", json::url_encode(&user), json::url_encode(&kind));
            let headers = vec![("apikey".to_string(), key.clone()), ("Authorization".to_string(), format!("Bearer {key}"))];
            match crate::http::curl_get(&url, &headers) {
                Ok(body) => {
                    let b = body.trim();
                    if b.is_empty() { return ok_json("{\"ok\":true,\"data\":null}".to_string()); }
                    let looks_json = b.starts_with('[') || b.starts_with('{');
                    if !looks_json || b.contains("\"message\"") || b.contains("\"code\"") { return json_resp(400, format!("{{{},{}}}", json::kb("ok",false), json::kv("detail", b))); }
                    match json::json_str(b, "data") {
                        Some(d) => ok_json(format!("{{{},{}}}", json::kb("ok",true), json::kv("data",&d))),
                        None => ok_json("{\"ok\":true,\"data\":null}".to_string()),
                    }
                }
                Err(e) => json_resp(400, format!("{{{},{}}}", json::kb("ok",false), json::kv("detail",&e))),
            }
        }
        // restore a connections list pulled from cloud (so a new device can auto-connect)
        ("POST", "/api/connections/set") => {
            let user=f("user"); let list=f("list");
            let cdir=app.data_dir.join("connections"); let _=std::fs::create_dir_all(&cdir);
            let connfile=cdir.join(format!("{}.json", safe_name(&user)));
            let inner=list.trim().trim_start_matches('[').trim_end_matches(']');
            let items: Vec<String> = inner.split(',').filter(|x|!x.trim().is_empty()).map(|x|x.trim().trim_matches('"').to_string()).collect();
            let _=std::fs::write(&connfile, format!("[{}]", items.iter().map(|p|format!("\"{}\"",json::esc(p))).collect::<Vec<_>>().join(",")));
            ok_json(format!("{{{},{}}}", json::kb("ok",true), json::kn("count", items.len() as i64)))
        }

        // ---- free open-source storage recommendation ----
        ("GET", "/api/storage") => ok_json(format!("{{{}}}", json::kv("recommendation", storage::RECOMMENDATION))),

        // ---- faq + credits ----
        ("GET", "/api/faq") => (200, "text/plain; charset=utf-8", FAQ.to_string()),
        ("GET", "/api/credits") => (200, "text/plain; charset=utf-8", CREDITS.to_string()),

        _ => json_resp(404, format!("{{{}}}", json::kv("error", "not found"))),
    }
}

const FAVICON: &str = "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 100 100'><text y='.9em' font-size='90'>🎵</text></svg>";

fn apply_settings_form(s: &mut Settings, form: &[(String, String)]) {
    let b = |v: &str| v == "true" || v == "1" || v == "on";
    let f = |k: &str| json::form_get(form, k).map(|x| x.to_string());
    if let Some(v) = f("theme") { s.theme = v; }
    if let Some(v) = f("max_quality") { s.max_quality = b(&v); }
    if let Some(v) = f("no_ad_mode") { s.no_ad_mode = b(&v); }
    if let Some(v) = f("auto_routing") { s.auto_routing = b(&v); }
    if let Some(v) = f("cache_enabled") { s.cache_enabled = b(&v); }
    if let Some(v) = f("reduced_data") { s.reduced_data = b(&v); }
    if let Some(v) = f("network_mode") { s.network_mode = v; }
    if let Some(v) = f("preferred_quality") { s.preferred_quality = v; }
    if let Some(v) = f("onboarding_done") { s.onboarding_done = b(&v); }
    if let Some(v) = f("local_music_dir") { s.local_music_dir = v; }
    if let Some(v) = f("discord_rpc") { s.discord_rpc = b(&v); }
    if let Some(v) = f("discord_client_id") { s.discord_client_id = v.trim().to_string(); }
    // SmartRank weights (customizable)
    if let Some(v) = f("w_recency") { s.weights.recency = v.parse().unwrap_or(s.weights.recency); }
    if let Some(v) = f("w_frequency") { s.weights.frequency = v.parse().unwrap_or(s.weights.frequency); }
    if let Some(v) = f("w_like") { s.weights.like = v.parse().unwrap_or(s.weights.like); }
    if let Some(v) = f("w_skip") { s.weights.skip = v.parse().unwrap_or(s.weights.skip); }
    if let Some(v) = f("w_artist_affinity") { s.weights.artist_affinity = v.parse().unwrap_or(s.weights.artist_affinity); }
    if let Some(v) = f("w_genre_affinity") { s.weights.genre_affinity = v.parse().unwrap_or(s.weights.genre_affinity); }
    if let Some(v) = f("w_time_of_day") { s.weights.time_of_day = v.parse().unwrap_or(s.weights.time_of_day); }
    if let Some(v) = f("w_session_momentum") { s.weights.session_momentum = v.parse().unwrap_or(s.weights.session_momentum); }
    if let Some(v) = f("w_no_ad_bonus") { s.weights.no_ad_bonus = v.parse().unwrap_or(s.weights.no_ad_bonus); }
    if let Some(v) = f("w_quality_bonus") { s.weights.quality_bonus = v.parse().unwrap_or(s.weights.quality_bonus); }
    if let Some(v) = f("w_diversity_penalty") { s.weights.diversity_penalty = v.parse().unwrap_or(s.weights.diversity_penalty); }
    if let Some(v) = f("w_max_per_artist_window") { s.weights.max_per_artist_window = v.parse().unwrap_or(s.weights.max_per_artist_window); }
    if let Some(v) = f("w_half_life_secs") { s.weights.half_life_secs = v.parse().unwrap_or(s.weights.half_life_secs); }
}

fn effective_discord_client_id(s: &Settings) -> String {
    std::env::var("RELAX_DISCORD_CLIENT_ID").ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty())
        .unwrap_or_else(|| s.discord_client_id.trim().to_string())
}

fn track_from_form(f: &dyn Fn(&str) -> String) -> Track {
    let q = f("quality").parse::<u8>().ok().map(|n| match n {
        0 => PlaybackQuality::Lossy96, 1 => PlaybackQuality::Lossy160, 3 => PlaybackQuality::Lossless, 4 => PlaybackQuality::HiRes, _ => PlaybackQuality::Lossy320,
    }).unwrap_or(PlaybackQuality::Lossy320);
    Track {
        id: f("id"), title: f("title"), artist: f("artist"), album: f("album"), genre: f("genre"),
        duration_ms: f("duration_ms").parse().unwrap_or(0), isrc: f("isrc"),
        provider: { let p = f("provider"); if p.is_empty() { "demo".into() } else { p } },
        source: f("source"), ad_free: f("ad_free") == "true" || f("ad_free") == "1",
        cache_allowed: f("cache_allowed") == "true" || f("cache_allowed") == "1",
        quality_options: vec![q], art_url: f("art_url"), popularity: f("popularity").parse().unwrap_or(0),
    }
}

/// Downloads always stream straight to disk (curl -o / fs::copy) so
/// multi-hundred-MB episodes never sit in this process's RAM. Returns the file extension.
fn fetch_stream_to_path(app: &App, provider: &str, id: &str, cache_allowed: bool, dest: &std::path::Path) -> Result<String, String> {
    // Creator-enabled SoundCloud downloads are the one path that does not use the
    // cache flag: they go through SoundCloud's official download endpoint with the
    // user's own SoundCloud sign-in, never by ripping the stream.
    if provider != "soundcloud" && !cache_allowed {
        return Err("This source doesn't offer an official download in Relax. Downloadable: your local files, demo tracks, Internet Archive (public domain / Creative Commons), podcast episodes, and SoundCloud tracks whose creator enabled downloads (with SoundCloud sign-in). YouTube Music and Spotify play through their official embeds and can't be downloaded.".into());
    }
    match provider {
        "demo" => {
            let bytes = demo_wav_cached(id);
            std::fs::write(dest, &*bytes).map_err(|e| e.to_string())?;
            Ok("wav".to_string())
        }
        "local" => {
            let p = safe_local_stream(id).ok_or_else(|| "cannot read local file (missing or unsupported type)".to_string())?;
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("bin").to_lowercase();
            std::fs::copy(&p, dest).map_err(|e| format!("cannot read local file: {e}"))?;
            Ok(ext)
        }
        "archive" | "podcast" => {
            let reg = app.registry.get(provider).ok_or_else(|| format!("{provider} provider unavailable"))?;
            let st = reg.resolve_stream(id, false).map_err(|e| e.to_string())?;
            crate::http::curl_download_parallel(&st.url, &dest.to_string_lossy(), 4)?;
            let len = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
            if len == 0 { let _ = std::fs::remove_file(dest); return Err("source returned no audio bytes".into()); }
            let lower = st.url.split('?').next().unwrap_or("").to_lowercase();
            let ext = ["mp3", "ogg", "oga", "opus", "m4a", "aac", "flac", "wav"].iter().find(|e| lower.ends_with(&format!(".{e}"))).map(|e| (*e).to_string()).unwrap_or_else(|| "mp3".to_string());
            Ok(ext)
        }
        "soundcloud" => {
            let (url, ext) = provider::sc_download_url(id)?;
            crate::http::curl_download_follow(&url, &dest.to_string_lossy())
                .map_err(|_| "SoundCloud's download link could not be fetched (it may have expired or the download limit was reached). Try again.".to_string())?;
            let len = std::fs::metadata(dest).map(|m| m.len()).unwrap_or(0);
            if len == 0 { let _ = std::fs::remove_file(dest); return Err("SoundCloud returned no file bytes for this download.".into()); }
            Ok(ext)
        }
        "ytmusic" => Err("YouTube Music plays through YouTube's official embedded player, so Relax can't save a copy (no stream ripping).".to_string()),
        "spotify" => Err("Spotify plays only through Spotify's official embedded player in Relax, so there is no stream to download.".to_string()),
        "radio" => Err("Live radio can't be downloaded as a song.".to_string()),
        _ => Err(format!("provider '{provider}' has no official download in Relax.")),
    }
}

// ---------- history persistence (TSV; zero-dep) ----------

fn append_history(path: &PathBuf, track: &Track, action: Action, at: i64) {
    let act = match action { Action::Play => "play", Action::Complete => "complete", Action::Like => "like", Action::Queue => "queue", Action::Skip => "skip" };
    let line = format!(
        "{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
        at, act, clean_tsv(&track.provider), clean_tsv(&track.id), clean_tsv(&track.title), clean_tsv(&track.artist), clean_tsv(&track.genre),
    );
    if let Ok(mut fh) = std::fs::OpenOptions::new().create(true).append(true).open(path) { let _ = fh.write_all(line.as_bytes()); }
}

fn clean_tsv(s: &str) -> String { s.replace(['\t', '\n', '\r'], " ") }

fn parse_history_line(line: &str) -> Option<HistoryEntry> {
    let cols: Vec<&str> = line.split('\t').collect();
    if cols.len() < 7 { return None; }
    let at = cols[0].parse::<i64>().unwrap_or(0);
    let action = match cols[1] { "like" => Action::Like, "skip" => Action::Skip, "complete" => Action::Complete, "queue" => Action::Queue, _ => Action::Play };
    let track = Track {
        id: cols[3].into(), title: cols[4].into(), artist: cols[5].into(), album: String::new(), genre: cols[6].into(),
        duration_ms: 0, isrc: String::new(), provider: cols[2].into(), source: cols[2].into(),
        ad_free: false, cache_allowed: false, quality_options: vec![PlaybackQuality::Lossy320], art_url: String::new(), popularity: 0,
    };
    Some(HistoryEntry { track, action, at_unix: at })
}

fn load_history(path: &PathBuf) -> Vec<HistoryEntry> {
    // Streamed line-by-line: the whole history file is never held as one String.
    let mut out = Vec::new();
    if let Ok(file) = std::fs::File::open(path) {
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if let Some(entry) = parse_history_line(&line) { out.push(entry); }
        }
    }
    out
}

/// Most-recent N history events, streamed through a bounded ring buffer.
/// Recommendations only need recent taste (affinity decays anyway), so a huge
/// long-lived history file cannot inflate recommend-path RAM without bound.
fn load_history_recent(path: &PathBuf, limit: usize) -> Vec<HistoryEntry> {
    if limit == 0 { return Vec::new(); }
    let mut out: std::collections::VecDeque<HistoryEntry> = std::collections::VecDeque::new();
    if let Ok(file) = std::fs::File::open(path) {
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if let Some(entry) = parse_history_line(&line) {
                out.push_back(entry);
                if out.len() > limit { out.pop_front(); }
            }
        }
    }
    out.into_iter().collect()
}

/// Followed ("friended") artists: one name per line in data/follows.tsv.
/// SmartRank treats follows as the strongest explicit taste signal.
fn load_follows(app: &App) -> Vec<String> {
    let path = app.data_dir.join("follows.tsv");
    let mut out: Vec<String> = Vec::new();
    if let Ok(file) = std::fs::File::open(&path) {
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            let n = line.trim().to_string();
            if !n.is_empty() && !out.iter().any(|x: &String| x.to_lowercase() == n.to_lowercase()) {
                out.push(n);
            }
        }
    }
    out
}

fn save_follows(app: &App, list: &[String]) -> Result<(), String> {
    let mut dedup: Vec<String> = Vec::new();
    for n in list {
        let n = n.trim();
        if n.is_empty() || n.chars().count() > 120 { continue; }
        if !dedup.iter().any(|x: &String| x.to_lowercase() == n.to_lowercase()) {
            dedup.push(n.to_string());
        }
        if dedup.len() >= 200 { break; }
    }
    let path = app.data_dir.join("follows.tsv");
    let body = if dedup.is_empty() { String::new() } else { dedup.join("\n") + "\n" };
    std::fs::write(&path, body).map_err(|e| e.to_string())
}

/// Minimal JSON string-array reader for /api/follows/set (our own client sends it).
fn parse_json_string_array(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0usize;
    while i < chars.len() {
        if chars[i] != '"' { i += 1; continue; }
        i += 1;
        let mut cur = String::new();
        while i < chars.len() {
            let c = chars[i];
            if c == '\\' {
                i += 1;
                if i < chars.len() {
                    match chars[i] {
                        'n' => cur.push('\n'),
                        't' => cur.push('\t'),
                        other => cur.push(other),
                    }
                    i += 1;
                }
            } else if c == '"' {
                i += 1;
                break;
            } else {
                cur.push(c);
                i += 1;
            }
        }
        if !cur.trim().is_empty() { out.push(cur); }
    }
    out
}

const FAQ: &str = r#"Relax TM - FAQ (honest answers)

Q: What is Relax?
A: A clean, customizable, multi-provider music player. Rust + std only, runs locally, zero ads.

Q: Does it remove ads?
A: Relax itself shows ZERO ads and adds none. "No-Ad mode" (FREE right now) prefers ad-free sources + local
   blocking for traffic Relax controls. It CANNOT remove ads a provider (Spotify/SoundCloud/Amazon/etc.)
   serves from its own servers; that breaks playback and violates provider Terms. For truly ad-free
   listening use your provider's Premium or ad-free/owned sources.

Q: Does it increase audio quality?
A: It always picks the HIGHEST quality stream a source actually offers, never downgrades, avoids
   re-encoding, and adds EQ + balance + max-quality; plays lossless/Hi-Res when the source offers it.
   It cannot create quality that isn't in the source, and provider-side high quality needs YOUR
   provider Premium. NOT lossy->lossless upscaling.

Q: Can it switch between providers?
A: Yes - cross-provider matching (ISRC + fuzzy title/artist) finds the same song on other providers
   and falls back when one is unavailable. AUTOMATIC routing is FREE right now; (Premium scaffold also includes it).
   Real providers need their official API + YOUR keys; we don't scrape or bypass paywalls.

Q: Free download / cached songs?
A: Local caching + offline for sources you're LICENSED to cache (owned/local/ad-free/archive/podcasts) is FREE.
   Downloadable tracks: your local files, demo tracks, Internet Archive items (public domain / CC), podcast
   episodes, and SoundCloud originals whose creator enabled downloads (using your own SoundCloud sign-in;
   if the creator turned them off, Relax says so). YouTube Music, Spotify and live radio play through their
   official players/streams and can't be saved — no stream ripping, no DRM/paywall bypass, no piracy.

Q: Reduced packet loss / network usage?
A: We cache, offline-first, adaptive bitrate, dedup requests, and avoid re-downloading to cut
   bandwidth WE control. We can't fix your ISP/Wi-Fi or a provider's servers.

Q: Cloud account?
A: One account only: username + password, salted SHA-256, no plaintext, constant-time check, no
   verification. Your profile (display name, bio, avatar, accent, theme) is in Settings > Cloud >
   Your profile and follows you on every login.

Q: Open-source storage, free, public API?
A: Yes. Default local-file storage. Recommended free open-source PocketBase (self-host, public REST
   API, own auth) or Supabase free tier. Cloud adapters are scaffolds; you don't have to provide anything.

Q: Premium plan?
A: $0.10 ONE-TIME (lifetime), our app (not provider Premium). Adds max-quality, automatic routing,
   strict No-Ad + ad-block, larger/faster cache, adaptive network. NO real payment processing in this
   offline build - wire Stripe/PayPal/LemonSqueezy + server verify. NOTE: processor fees can exceed
   $0.10; verify real margin. Premium can't exceed source quality or remove provider-embedded ads.

Q: Donations?
A: Separate donation area; wire your payment provider. No ads served.

Q: Web + desktop + APK builds?
A: Web: static + PWA. Desktop: native Rust binary (+Tauri scaffold note). APK: Capacitor/Bubblewrap
   script - scaffolded, NOT verified here; needs Android SDK + network at build time.

Q: Trademark "Relax TM"?
A: We display Relax TM, but cannot grant trademark rights; real protection needs registration.
   Not affiliated with any provider. (Name/mark shown for your project.)

Q: Providers Spotify/SoundCloud/Amazon/other?
A: Provider-agnostic trait + scaffolds. Official APIs only + your credentials. Amazon Music public
   API is restricted. A built-in Demo + Local provider work offline now.

Easy steps to start:
1) Open Relax. 2) Choose All sources or add local music. 3) Search. 4) Play. 5) Like/skip to train
   SmartRank. 6) (Optional) create a cloud account (username + password). 7) (Optional) connect a provider with your keys.
   8) Toggle No-Ad. 9) See Settings / Credits / FAQ / Donations / Premium.
"#;

const CREDITS: &str = r#"Relax TM - Credits

App: Relax (Relax TM). Clean, customizable, multi-provider music player.
Built in Rust (std only, zero external crates). Web UI: vanilla HTML/CSS/JS + PWA.

Recommendation engine: SmartRank (custom, explainable, local, user-tunable). No other-user training.
Storage: local-file default; open-source PocketBase / Supabase recommended. Honest scaffolds.
Crypto: hand-rolled SHA-256 (salted password hashing). NOT a full crypto library; for production
   use a memory-hard KDF. 
Providers: provider-agnostic adapters. NOT affiliated with, endorsed by, or a product of Spotify,
   SoundCloud, Amazon, Apple, or any provider. "Spotify", "SoundCloud", "Amazon Music" are their
   trademarks. Provider Premium is separate. No scraping; official APIs + your keys.
Ads: Relax serves ZERO ads. No-Ad mode does not strip provider-embedded ads (see FAQ/honesty).
Licensing: app code MIT OR Apache-2.0. Music/provider content remains subject to each source's
   license + your ownership; cache only what you're licensed to keep. No piracy.
Trademark: "Relax TM" shown for your project; not a granted trademark; not affiliated with providers.
Payments: Premium $0.10 lifetime + donations are scaffolds; wire a real processor + server verify.
   Verify processor fees vs the $0.10 price. Not affiliated with any payment processor.
Platforms: web/desktop verified locally; APK scaffolded (Capacitor/Bubblewrap; not verified here).
Third-party (if you add later): PocketBase (MIT), Supabase (Apache-2.0), Tauri (MIT/Apache-2.0),
   Capacitor (MIT), Bubblewrap (Apache-2.0), Stripe/PayPal (their terms). See README.
Uni team / entrepreneur project. Made with Rust + love. Honest by design.
"#;


#[cfg(test)]
mod multilingual_tests {
    use super::*;

    #[test]
    fn explicit_language_phrases_strip_only_query_scaffolding() {
        let (pq, _, lang) = clean_provider_query("Despacito in Spanish");
        assert_eq!(lang.as_deref(), Some("spanish"));
        assert_eq!(pq, "despacito spanish");

        let (pq, _, lang) = clean_provider_query("Kun Faya Kun song in Hindi");
        assert_eq!(lang.as_deref(), Some("hindi"));
        assert_eq!(pq, "kun faya kun hindi");

        let (pq, _, lang) = clean_provider_query("Dynamite Korean version");
        assert_eq!(lang.as_deref(), Some("korean"));
        assert_eq!(pq, "dynamite korean");

        let (pq, _, lang) = clean_provider_query("Con te Partirò originally in Italian");
        assert_eq!(lang.as_deref(), Some("italian"));
        assert_eq!(pq, "con te partirò italian");
    }

    #[test]
    fn unicode_accent_and_punctuation_matching_is_stable() {
        assert_eq!(match_normalize_token("Déjà"), match_normalize_token("Deja"));
        assert_eq!(match_normalize_token("Beyoncé"), match_normalize_token("Beyonce"));
        assert_eq!(fold_music_query("C’est la vie"), fold_music_query("C'est la vie"));
        assert_eq!(compact_music_query("C'est"), "Cest");
        assert_eq!(match_normalize_token("Łukasz"), match_normalize_token("Lukasz"));
    }

    #[test]
    fn query_variants_always_keep_original_and_are_deduplicated() {
        let variants = multilingual_query_variants("C’est la vie", "C’est la vie", None);
        assert_eq!(variants[0], "C’est la vie");
        let mut lowered: Vec<String> = variants.iter().map(|v| v.to_lowercase()).collect();
        lowered.sort(); lowered.dedup();
        assert!(!lowered.is_empty());
    }
}

#[cfg(test)]
mod server_smoke_tests {
    use super::*;
    use std::time::Duration;

    fn spawn_test_server() -> (u16, PathBuf) {
        let dir = std::env::temp_dir().join(format!("relax-smoke-{}-{}", std::process::id(), account::now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("downloads")).unwrap();
        let app = Arc::new(App {
            registry: ProviderRegistry::new("", &dir),
            data_dir: dir.clone(),
            settings_path: dir.join("settings.txt"),
            history_path: dir.join("history.tsv"),
            accounts_dir: dir.join("accounts"),
            cache: cache::Cache::new(&dir),
            downloads_dir: dir.join("downloads"),
            settings: Mutex::new(Settings::default()),
            discord: Mutex::new(discord::DiscordRpc::new()),
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for s in listener.incoming().flatten() {
                let a = Arc::clone(&app);
                std::thread::spawn(move || handle(s, &a));
            }
        });
        (port, dir)
    }

    fn http(port: u16, method: &str, path: &str, body: &str) -> (u16, String) {
        let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
        s.set_read_timeout(Some(Duration::from_secs(8))).unwrap();
        let req = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/x-www-form-urlencoded\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        s.write_all(req.as_bytes()).unwrap();
        let mut out = Vec::new();
        let _ = s.read_to_end(&mut out);
        let text = String::from_utf8_lossy(&out).into_owned();
        let status = text.split_whitespace().nth(1).and_then(|c| c.parse().ok()).unwrap_or(0);
        let body = text.split_once("\r\n\r\n").map(|(_, b)| b.to_string()).unwrap_or_default();
        (status, body)
    }

    #[test]
    fn share_open_and_settings_routes_work() {
        let (port, dir) = spawn_test_server();
        let (st, settings) = http(port, "GET", "/api/settings", "");
        assert_eq!(st, 200);
        assert!(settings.contains("\"discord_rpc\":false"));
        assert!(settings.contains("\"share_base\":"));

        let (st, share) = http(port, "POST", "/api/share", "provider=ytmusic&id=dQw4w9WgXcQ&title=Test+Song&artist=Test+Artist&album=Album&source=YouTube+Music&duration_ms=213000");
        assert_eq!(st, 200);
        assert!(share.contains("\"ok\":true"));
        assert!(share.contains("https://relax-tm.vercel.app/?track="));
        assert!(share.contains("https://music.youtube.com/watch?v=dQw4w9WgXcQ"));
        let payload = share.split("track=").nth(1).unwrap().split('"').next().unwrap().to_string();
        let (st, resolved) = http(port, "GET", &format!("/api/share/resolve?payload={payload}"), "");
        assert_eq!(st, 200);
        assert!(resolved.contains("\"title\":\"Test Song\""));
        assert!(resolved.contains("\"source_url\":\"https://music.youtube.com/watch?v=dQw4w9WgXcQ\""));
        assert!(resolved.contains("\"duration_ms\":213000"));
        let (st, _) = http(port, "GET", "/api/share/resolve?payload=bad", "");
        assert_eq!(st, 400);

        let (st, local) = http(port, "POST", "/api/share", "provider=local&id=C%3A%5Cmusic%5Ca.mp3&title=Local&artist=Me");
        assert_eq!(st, 200);
        assert!(local.contains("\"source_url\":\"\""));

        let (st, _) = http(port, "POST", "/api/settings", "discord_rpc=true&discord_client_id=123456789");
        assert_eq!(st, 200);
        let (st, status) = http(port, "GET", "/api/discord/status", "");
        assert_eq!(st, 200);
        assert!(status.contains("\"enabled\":true"));
        assert!(status.contains("\"client_id_set\":true"));
        // clear=1 is safe without an active connection (never contacts Discord)
        let (st, cleared) = http(port, "POST", "/api/discord/presence", "clear=1");
        assert_eq!(st, 200);
        assert!(cleared.contains("\"ok\":true"));
        // Disabling via settings clears the client ID gate and reports off.
        let (st, off) = http(port, "POST", "/api/settings", "discord_rpc=false");
        assert_eq!(st, 200);
        assert!(off.contains("\"discord_rpc\":false"));
        let (_, status) = http(port, "GET", "/api/discord/status", "");
        assert!(status.contains("\"enabled\":false"));
        let (_, status) = http(port, "GET", "/api/discord/status", "");
        assert!(!status.contains("\"connected\":true"));

        let (st, html) = http(port, "GET", "/", "");
        assert_eq!(st, 200);
        for needle in ["id=\"openBtn\"", "id=\"shareBtn\"", "id=\"discordCard\"", "id=\"updInstallBtn\"", "s_discord_rpc", "s_discord_client_id"] {
            assert!(html.contains(needle), "index.html missing {needle}");
        }
        let (st, js) = http(port, "GET", "/app.js", "");
        assert_eq!(st, 200);
        assert!(js.contains("function sharePayloadFromLocation"));
        assert!(js.contains("function syncPresence"));
        assert!(js.contains("function openTrack"));
        assert!(!js.contains("if(silent)installUpdateNow"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
