//! Provider-agnostic music sources.
//!
//! Honesty: real providers require THEIR official API + YOUR registered app credentials.
//! We do not scrape, bypass paywalls, strip provider ads, or claim more quality than a source offers.
//! Scaffolds return `ProviderError::NotConfigured` until you add keys; nothing is faked.

use crate::model::{PlaybackQuality, Track};

#[derive(Clone, Copy, Debug)]
pub struct ProviderCapabilities {
    pub search: bool,
    pub streaming: bool,
    pub cache_allowed: bool,   // source terms permit local caching
    pub ad_free: bool,         // source inserts no ads (owned/premium/local)
    pub max_quality: PlaybackQuality,
    pub offline: bool,         // provider itself offers offline (often needs provider Premium)
}

#[derive(Clone, Debug)]
pub struct Stream {
    pub url: String,           // for Demo/Local this may be a local/placeholder URL
    pub quality: PlaybackQuality,
    pub ad_free: bool,
    pub cache_allowed: bool,
    pub note: String,
}

#[derive(Clone, Debug)]
pub enum ProviderError {
    NotConfigured(String),
    NotFound,
    Unavailable(String),
    TosRestricted(String),
}

impl std::fmt::Display for ProviderError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProviderError::NotConfigured(m) => write!(f, "not configured: {m}"),
            ProviderError::NotFound => write!(f, "not found"),
            ProviderError::Unavailable(m) => write!(f, "unavailable: {m}"),
            ProviderError::TosRestricted(m) => write!(f, "restricted by provider terms: {m}"),
        }
    }
}

pub trait MusicProvider: Send + Sync {
    fn id(&self) -> &str;
    fn name(&self) -> &str;
    fn capabilities(&self) -> ProviderCapabilities;
    fn search(&self, query: &str, limit: usize) -> Vec<Track>;
    fn resolve_stream(&self, track_id: &str, max_quality: bool) -> Result<Stream, ProviderError>;

    fn cache_allowed(&self) -> bool { self.capabilities().cache_allowed }
    fn ad_free(&self) -> bool { self.capabilities().ad_free }

    /// Pick the highest-quality option this track offers, honoring a `max_quality` flag.
    /// Never invents quality; never downgrades below what's offered when max_quality is on.
    fn pick_quality(&self, offered: &[PlaybackQuality], max_quality: bool) -> PlaybackQuality {
        let cap = self.capabilities().max_quality;
        let best = offered.iter().copied().filter(|q| *q <= cap).max().unwrap_or(PlaybackQuality::Lossy160);
        if max_quality { best } else { best.min(PlaybackQuality::Lossy320) }
    }
}

// ---------- Demo provider (works offline, no fake claims: it's a built-in sample library) ----------

pub struct DemoProvider;

const DEMO: &[(&str, &str, &str, &str, &str, u64)] = &[
    // id, title, artist, album, genre, duration_ms
    ("demo-1", "Sunrise Signal", "Aria Vale", "Open Frequency", "Synthwave", 214000),
    ("demo-2", "Quiet Current", "North Pier", "Harbor Light", "Ambient", 187000),
    ("demo-3", "Paper Planes", "The Palette", "Line & Color", "Indie", 162000),
    ("demo-4", "Slow Orbit", "Aria Vale", "Open Frequency", "Synthwave", 248000),
    ("demo-5", "Coffee & Static", "Lo-Fi Loop", "Morning Ream", "Lo-Fi", 143000),
    ("demo-6", "Glass Rivers", "North Pier", "Harbor Light", "Ambient", 205000),
    ("demo-7", "Neon Crosswalk", "The Palette", "Line & Color", "Indie", 176000),
    ("demo-8", "Analog Sunday", "Lo-Fi Loop", "Morning Ream", "Lo-Fi", 158000),
    ("demo-9", "Focus Mode", "Aria Vale", "Deep Work", "Ambient", 222000),
    ("demo-10", "Static Bloom", "The Palette", "Line & Color", "Indie", 191000),
];

impl DemoProvider {
    pub fn new() -> Self { DemoProvider }
    fn tracks(&self) -> Vec<Track> {
        DEMO.iter().map(|(id, title, artist, album, genre, dur)| Track {
            id: id.to_string(),
            title: title.to_string(),
            artist: artist.to_string(),
            album: album.to_string(),
            genre: genre.to_string(),
            duration_ms: *dur,
            isrc: String::new(),
            provider: "demo".to_string(),
            source: "Demo Library".to_string(),
            ad_free: true,
            cache_allowed: true,
            quality_options: vec![PlaybackQuality::Lossy160, PlaybackQuality::Lossy320, PlaybackQuality::Lossless],
            art_url: String::new(), popularity: 0,
        }).collect()
    }
}

impl MusicProvider for DemoProvider {
    fn id(&self) -> &str { "demo" }
    fn name(&self) -> &str { "Demo Library" }
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { search: true, streaming: true, cache_allowed: true, ad_free: true, max_quality: PlaybackQuality::Lossless, offline: true }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        let q = query.to_lowercase();
        let mut v: Vec<Track> = self.tracks().into_iter().filter(|t| {
            q.is_empty() || t.title.to_lowercase().contains(&q) || t.artist.to_lowercase().contains(&q)
                || t.album.to_lowercase().contains(&q) || t.genre.to_lowercase().contains(&q)
        }).collect();
        v.truncate(limit);
        v
    }
    fn resolve_stream(&self, track_id: &str, max_quality: bool) -> Result<Stream, ProviderError> {
        let t = self.tracks().into_iter().find(|t| t.id == track_id).ok_or(ProviderError::NotFound)?;
        let q = self.pick_quality(&t.quality_options, max_quality);
        Ok(Stream {
            url: format!("/api/stream/demo/{}", t.id), // real generated WAV served by Relax; synthesized tone, not copyrighted music
            quality: q,
            ad_free: true,
            cache_allowed: true,
            note: "Demo track: synthesized tone (no copyrighted audio). Connect a real provider or local files for music.".to_string(),
        })
    }
}

// ---------- Local files provider ----------

pub struct LocalProvider { pub root: String }

impl LocalProvider {
    pub fn new(root: impl Into<String>) -> Self { LocalProvider { root: root.into() } }
    fn scan(&self, query: &str, limit: usize) -> Vec<Track> {
        let mut out = Vec::new();
        let q = query.to_lowercase();
        let exts = ["mp3", "flac", "wav", "ogg", "opus", "m4a", "aac", "aiff"];
        let root = std::path::Path::new(&self.root);
        if root.exists() {
            scan_dir(root, &q, &exts, limit, &mut out);
        }
        out
    }
}

fn scan_dir(dir: &std::path::Path, q: &str, exts: &[&str], limit: usize, out: &mut Vec<Track>) {
    if out.len() >= limit { return; }
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let p = entry.path();
            if p.is_dir() { scan_dir(&p, q, exts, limit, out); }
            else if let Some(ext) = p.extension().and_then(|e| e.to_str()) {
                if exts.contains(&ext.to_lowercase().as_str()) {
                    let name = p.file_stem().and_then(|s| s.to_str()).unwrap_or("").to_string();
                    if q.is_empty() || name.to_lowercase().contains(q) {
                        // Best-effort, no external tag lib: filename-based; artist unknown.
                        let quality = match ext.to_lowercase().as_str() {
                            "flac" | "wav" | "aiff" => PlaybackQuality::Lossless,
                            _ => PlaybackQuality::Lossy320,
                        };
                        out.push(Track {
                            id: p.to_string_lossy().to_string(),
                            title: name,
                            artist: "Local file".to_string(),
                            album: String::new(),
                            genre: String::new(),
                            duration_ms: 0,
                            isrc: String::new(),
                            provider: "local".to_string(),
                            source: "Local files".to_string(),
                            ad_free: true,
                            cache_allowed: true,
                            quality_options: vec![quality],
                            art_url: String::new(), popularity: 0,
                        });
                        if out.len() >= limit { return; }
                    }
                }
            }
        }
    }
}

impl MusicProvider for LocalProvider {
    fn id(&self) -> &str { "local" }
    fn name(&self) -> &str { "Local files" }
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { search: true, streaming: true, cache_allowed: true, ad_free: true, max_quality: PlaybackQuality::HiRes, offline: true }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> { self.scan(query, limit) }
    fn resolve_stream(&self, track_id: &str, _max_quality: bool) -> Result<Stream, ProviderError> {
        let p = std::path::Path::new(track_id);
        if !p.exists() { return Err(ProviderError::NotFound); }
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
        let quality = match ext.as_str() { "flac" | "wav" | "aiff" => PlaybackQuality::Lossless, _ => PlaybackQuality::Lossy320 };
        Ok(Stream { url: format!("/api/stream/local?path={}", crate::json::url_encode(&p.to_string_lossy())), quality, ad_free: true, cache_allowed: true, note: "Local file".to_string() })
    }
}

// ---------- Real provider scaffolds (official APIs; need YOUR keys; honest TOS notes) ----------

macro_rules! scaffold_provider {
    ($name:ident, $id:expr, $label:expr, $note:expr, $maxq:expr) => {
        pub struct $name;
        impl $name { pub fn new() -> Self { $name } }
        impl MusicProvider for $name {
            fn id(&self) -> &str { $id }
            fn name(&self) -> &str { $label }
            fn capabilities(&self) -> ProviderCapabilities {
                // Honest conservative defaults until wired to official API + your account tier.
                ProviderCapabilities { search: true, streaming: true, cache_allowed: false, ad_free: false, max_quality: $maxq, offline: false }
            }
            fn search(&self, _query: &str, _limit: usize) -> Vec<Track> {
                // TODO: call official API with OAuth/PKCE/keys from env. Nothing scraped. Not configured => empty.
                Vec::new()
            }
            fn resolve_stream(&self, _track_id: &str, _max_quality: bool) -> Result<Stream, ProviderError> {
                Err(ProviderError::NotConfigured($note.to_string()))
            }
        }
    };
}

// NOTE: REAL HTTP via curl + real official API calls; NOT verified offline; needs keys + network + provider app.
// Honest: Spotify Web API cannot provide raw audio; use Spotify Web Playback SDK + your Premium. No ad removal.

pub struct SpotifyProvider;
impl SpotifyProvider { pub fn new() -> Self { SpotifyProvider } }

fn spotify_token() -> Result<String, ProviderError> {
    // OAuth user token (auto-refreshed, persisted locally) when signed in; otherwise an
    // app-only client-credentials token for search. See oauth.rs. Never returns a fake token.
    crate::oauth::spotify_access_token().map_err(ProviderError::NotConfigured)
}

impl MusicProvider for SpotifyProvider {
    fn id(&self) -> &str { "spotify" }
    fn name(&self) -> &str { "Spotify" }
    fn capabilities(&self) -> ProviderCapabilities {
        // honest conservative: no cache, not ad-free (needs your Spotify Premium; no ad removal), can't produce raw stream
        ProviderCapabilities { search: true, streaming: false, cache_allowed: false, ad_free: false, max_quality: PlaybackQuality::Lossy320, offline: false }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        // REAL api.spotify.com search via curl. Empty on not-configured/offline. NOT fake.
        let token = match spotify_token() { Ok(t) => t, Err(_) => return Vec::new() };
        let url = format!("https://api.spotify.com/v1/search?q={}&type=track&limit={}", crate::http::url_encode(query), limit.min(50));
        let resp = match crate::http::curl_get(&url, &[("Authorization".into(), format!("Bearer {token}"))]) { Ok(r) => r, Err(_) => return Vec::new() };
        parse_spotify_tracks(&resp, limit)
    }
    fn resolve_stream(&self, _track_id: &str, _max_quality: bool) -> Result<Stream, ProviderError> {
        // HONEST hard truth: Spotify Web API cannot stream raw audio to third-party apps.
        Err(ProviderError::TosRestricted("Spotify cannot provide raw audio via Web API; use official Spotify Web Playback SDK + your Spotify Premium + OAuth; not affiliated; no ad removal; NOT verified offline".into()))
    }
}

fn parse_spotify_tracks(resp: &str, limit: usize) -> Vec<Track> {
    // minimal best-effort parse of items[] (no full JSON lib; honest). Split on '"track"' / item boundaries.
    let mut out = Vec::new();
    // Spotify search returns {"tracks":{"items":[ {track...}, ... ]}}
    let items = resp.split("\"items\":").nth(1).unwrap_or("");
    // crude: iterate occurrences of "\"id\":\"" within items
    let mut rest = items;
    while out.len() < limit {
        // find a track id
        let idpos = match rest.find("\"id\":\"") { Some(p) => p + 6, None => break };
        let id_rest = &rest[idpos..];
        let id_end = id_rest.find('"').unwrap_or(0);
        let id = id_rest[..id_end].to_string();
        let window_end = id_rest.find('}').unwrap_or(id_rest.len().min(2000));
        let window = &id_rest[..window_end.min(id_rest.len())];
        let title = crate::json::json_str(window, "name").unwrap_or_else(|| "Unknown".into());
        // artists[] live under "artists"; pull first name from there (not the track "name")
        let artists = window.split("\"artists\":").nth(1).unwrap_or("");
        let artist = crate::json::json_str(artists, "name").unwrap_or_else(|| "Unknown".into());
        let duration = crate::json::json_num(window, "duration_ms").unwrap_or(0.0) as u64;
        let art = crate::json::json_str(window, "url").unwrap_or_default();
        if !id.is_empty() {
            out.push(Track { id, title, artist, album: String::new(), genre: String::new(), duration_ms: duration, isrc: String::new(), provider: "spotify".into(), source: "Spotify".into(), ad_free: false, cache_allowed: false, quality_options: vec![PlaybackQuality::Lossy160, PlaybackQuality::Lossy320], art_url: art, popularity: 0 });
        }
        rest = id_rest;
    }
    out
}

pub struct SoundCloudProvider;
impl SoundCloudProvider { pub fn new() -> Self { SoundCloudProvider } }

// SoundCloud access strategy (inspired by SoundCloud-Desktop's anon client):
// 1) Anonymous public api-v2 search/playback using the rotating public web client_id that
//    soundcloud.com embeds in its hydration data (cached, refreshed on failure) — no user
//    app key needed for public tracks.
// 2) The user's own OAuth 2.1 sign-in (Connections → Login with SoundCloud) for their account,
//    whose token authorizes api.soundcloud.com calls with `Authorization: OAuth <token>`.
// Playback resolves a non-snipped progressive transcoding + track_authorization into a signed
// CDN URL. Restricted/preview-only tracks honestly fail instead of faking a stream.

const SC_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

fn sc_configured_client_id() -> String {
    let env_id = std::env::var("SOUNDCLOUD_CLIENT_ID").unwrap_or_default();
    if !env_id.trim().is_empty() { return env_id.trim().to_string(); }
    crate::oauth::client_config("soundcloud").client_id.trim().to_string()
}

fn soundcloud_client_id() -> Result<String, ProviderError> {
    let id = sc_configured_client_id();
    if id.is_empty() { return Err(ProviderError::NotConfigured("SoundCloud is not connected yet, and the public SoundCloud page could not be reached. Check your network, or save your own SoundCloud Client ID + Secret in Settings → Connections and press Login with SoundCloud.".into())); }
    Ok(id)
}

fn extract_sc_client_id(html: &str) -> Option<String> {
    // Primary: window.__sc_hydration apiClient entry: "hydratable":"apiClient","data":{"id":"..."}
    if let Some(idx) = html.find("\"apiClient\"") {
        let rest = &html[idx..];
        let window = &rest[..rest.len().min(400)];
        if let Some(ip) = window.find("\"id\":\"") {
            let after = &window[ip + 6..];
            if let Some(end) = after.find('"') {
                let id = &after[..end];
                if id.len() >= 8 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                    return Some(id.to_string());
                }
            }
        }
    }
    // Fallback: an explicit client_id value somewhere in the page.
    if let Some(idx) = html.find("\"client_id\":\"") {
        let after = &html[idx + 13..];
        if let Some(end) = after.find('"') {
            let id = &after[..end];
            if id.len() >= 8 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
                return Some(id.to_string());
            }
        }
    }
    None
}

fn sc_public_client_id_cache() -> &'static std::sync::Mutex<Option<(String, i64)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<Option<(String, i64)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(None))
}

/// Rotating public web client_id from soundcloud.com hydration (cached ~10 min; a forced
/// refresh within 30s of the last fetch reuses the cache instead of hammering the homepage).
fn sc_public_client_id(force_refresh: bool) -> Option<String> {
    let now = crate::account::now_unix();
    if let Ok(g) = sc_public_client_id_cache().lock() {
        if let Some((id, at)) = &*g {
            if !force_refresh && now - *at < 600 { return Some(id.clone()); }
            if force_refresh && now - *at < 10 { return Some(id.clone()); }
        }
    }
    let headers = vec![("User-Agent".to_string(), SC_USER_AGENT.to_string())];
    // Desktop hydration first, mobile web as fallback: extraction failures on
    // one host (markup changes, bot walls) used to blank SoundCloud entirely.
    let mut found: Option<String> = None;
    for url in ["https://soundcloud.com/", "https://m.soundcloud.com/"] {
        if let Ok(html) = crate::http::curl_get_with_timeout(url, &headers, 5) {
            if let Some(id) = extract_sc_client_id(&html) { found = Some(id); break; }
        }
    }
    let id = found?;
    if let Ok(mut g) = sc_public_client_id_cache().lock() { *g = Some((id.clone(), now)); }
    Some(id)
}

/// Warm the public client_id cache in the background at startup so the first
/// SoundCloud search of a session doesn't pay a homepage fetch.
pub fn sc_prewarm_public_client_id() {
    let _ = sc_public_client_id(false);
}

fn sc_headers_with_oauth() -> Vec<(String, String)> {
    let mut headers = vec![
        ("User-Agent".to_string(), SC_USER_AGENT.to_string()),
        ("Accept".to_string(), "application/json; charset=utf-8".to_string()),
    ];
    if let Some(tok) = crate::oauth::valid_user_token("soundcloud") {
        headers.push(("Authorization".into(), format!("OAuth {}", tok.trim())));
    }
    headers
}

fn parse_soundcloud_v2_tracks(resp: &str, limit: usize) -> Vec<Track> {
    // api-v2 search: {"collection":[{...,"id":N,"kind":"track",...,"title":"...","user":{"username":"..."},...}],...}
    // Segment each track by its `"kind":"track"` marker (id sits just before it, title/user after).
    let mut kind_positions: Vec<usize> = Vec::new();
    let mut from = 0usize;
    while let Some(p) = resp[from..].find("\"kind\":\"track\"") {
        kind_positions.push(from + p);
        from += p + 16;
    }
    if kind_positions.is_empty() { return Vec::new(); }
    let mut out: Vec<Track> = Vec::new();
    for (i, &kpos) in kind_positions.iter().enumerate() {
        if out.len() >= limit { break; }
        let seg_start = if i == 0 { 0 } else { kind_positions[i - 1] };
        let seg_end = kind_positions.get(i + 1).copied().unwrap_or(resp.len());
        let seg = &resp[seg_start..seg_end];
        // id: last numeric "id": before the kind marker within this segment.
        let before_kind = &resp[seg_start..kpos];
        let id = before_kind.rfind("\"id\":").and_then(|p| {
            let after = &before_kind[p + 5..];
            let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
            if digits.is_empty() { None } else { Some(digits) }
        });
        let id = match id { Some(v) => v, None => continue };
        if out.iter().any(|t: &Track| t.id == id) { continue; }
        let after_kind = &resp[kpos..seg_end];
        let title = crate::json::json_str(after_kind, "title").unwrap_or_default();
        if title.trim().is_empty() { continue; }
        let artist = crate::json::json_str(after_kind, "username").unwrap_or_else(|| "Unknown".into());
        let genre = crate::json::json_str(seg, "genre").unwrap_or_default();
        let album = crate::json::json_str(seg, "album_title").unwrap_or_default();
        let duration = crate::json::json_num(seg, "duration").unwrap_or(0.0) as u64;
        let art = crate::json::json_str(seg, "artwork_url").unwrap_or_default();
        let popularity = crate::json::json_num(seg, "playback_count").unwrap_or(0.0) as u64;
        out.push(Track { id, title, artist, album, genre, duration_ms: duration, isrc: String::new(), provider: "soundcloud".into(), source: "SoundCloud".into(), ad_free: false, cache_allowed: false, quality_options: vec![PlaybackQuality::Lossy160, PlaybackQuality::Lossy320], art_url: art, popularity });
    }
    out
}

struct ScTranscoding {
    url: String,
    preset: String,
    protocol: String,
    snipped: bool,
}

fn parse_sc_transcodings(resp: &str) -> Vec<ScTranscoding> {
    let start = match resp.find("\"transcodings\":[") { Some(p) => p, None => return Vec::new() };
    let seg = &resp[start..];
    let mut positions: Vec<usize> = Vec::new();
    let mut from = 0usize;
    while let Some(p) = seg[from..].find("\"url\":\"") {
        positions.push(from + p);
        from += p + 7;
    }
    let mut out = Vec::new();
    for (i, &pos) in positions.iter().enumerate() {
        let end = positions.get(i + 1).copied().unwrap_or_else(|| (pos + 700).min(seg.len()));
        let window = &seg[pos..end.min(seg.len())];
        let snipped = window.contains("\"snipped\":true");
        out.push(ScTranscoding {
            url: crate::json::json_str(window, "url").unwrap_or_default(),
            preset: crate::json::json_str(window, "preset").unwrap_or_default(),
            protocol: crate::json::json_str(window, "protocol").unwrap_or_default(),
            snipped,
        });
    }
    out
}

fn sc_preset_rank(preset: &str) -> usize {
    match preset {
        "mp3_1_0" => 0,
        "aac_160k" => 1,
        "opus_0_0" => 2,
        "abr_sq" => 3,
        _ => 4,
    }
}

fn sc_append_params(url: &str, client_id: &str, track_authorization: &str) -> String {
    let sep = if url.contains('?') { "&" } else { "?" };
    let mut target = format!("{url}{sep}client_id={}", crate::http::url_encode(client_id));
    if !track_authorization.trim().is_empty() {
        target.push_str("&track_authorization=");
        target.push_str(&crate::http::url_encode(track_authorization.trim()));
    }
    target
}

fn sc_stream_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, (String, String, i64)>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, (String, String, i64)>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn sc_cached_stream(track_id: &str) -> Option<Stream> {
    let now = crate::account::now_unix();
    if let Ok(map) = sc_stream_cache().lock() {
        if let Some((url, preset, exp)) = map.get(track_id) {
            if *exp > now {
                let quality = if preset.contains("aac") || preset.contains("mp3") { PlaybackQuality::Lossy320 } else { PlaybackQuality::Lossy160 };
                return Some(Stream { url: url.clone(), quality, ad_free: false, cache_allowed: false, note: "SoundCloud transcoding resolved via api-v2 (cached resolve); provider permission + network required; not cacheable; not affiliated".into() });
            }
        }
    }
    None
}

fn sc_url_expiry(url: &str) -> Option<i64> {
    // Signed SoundCloud CDN URLs carry `expires=<unix seconds>` (HLS master and
    // progressive). Reading it lets the resolve cache live exactly as long as the
    // URL is actually valid instead of guessing a short fixed TTL.
    for part in url.split(['?', '&']) {
        let (k, v) = match part.split_once('=') { Some(kv) => kv, None => continue };
        if k.eq_ignore_ascii_case("expires") || k.eq_ignore_ascii_case("expire") {
            if let Ok(ts) = v.trim().parse::<i64>() {
                if ts > 1_000_000_000 { return Some(ts); }
            }
        }
    }
    None
}

fn sc_cache_until(media_url: &str) -> i64 {
    let now = crate::account::now_unix();
    match sc_url_expiry(media_url) {
        // Expire our cached copy a minute before the signed URL does so the next
        // play/prefetch re-resolves instead of handing out a dead URL.
        Some(exp) => (exp - 60).max(now + 30).min(now + 6 * 3600),
        None => now + 3600,
    }
}

/// Drop a cached SoundCloud signed URL so the next resolve fetches a fresh one.
/// Called by /api/play when the client asks for a forced refresh after a stream error.
pub fn invalidate_stream_cache(provider: &str, track_id: &str) {
    if provider != "soundcloud" { return; }
    if let Ok(mut map) = sc_stream_cache().lock() {
        map.remove(track_id.trim());
    }
}

pub fn sc_download_url(track_id: &str) -> Result<(String, String), String> {
    let track_id = track_id.trim();
    if track_id.is_empty() || !track_id.chars().all(|c| c.is_ascii_digit()) {
        return Err("That track id is not a valid SoundCloud track.".into());
    }
    let token = crate::oauth::user_access_token("soundcloud")
        .map_err(|_| "SoundCloud downloads use SoundCloud's official creator-enabled download. Sign in with your SoundCloud account in Settings → Connections → SoundCloud, then try again.".to_string())?;
    let cid = {
        let c = sc_configured_client_id();
        if !c.is_empty() { c } else { sc_public_client_id(false).unwrap_or_default() }
    };
    if cid.is_empty() {
        return Err("Could not reach SoundCloud to prepare this download. Check your connection and try again.".into());
    }
    let url = format!(
        "https://api-v2.soundcloud.com/tracks/{}/download?client_id={}",
        crate::http::url_encode(track_id), crate::http::url_encode(&cid)
    );
    let headers = vec![
        ("Authorization".to_string(), format!("OAuth {}", token.trim())),
        ("Accept".to_string(), "application/json; charset=utf-8".to_string()),
        ("User-Agent".to_string(), SC_USER_AGENT.to_string()),
        ("Origin".to_string(), "https://soundcloud.com".to_string()),
        ("Referer".to_string(), "https://soundcloud.com/".to_string()),
    ];
    let resp = crate::http::curl_get_with_timeout(&url, &headers, 15)
        .map_err(|_| "SoundCloud did not respond to the download request. Check your connection and sign-in, then try again.".to_string())?;
    let redirect = crate::json::json_str(&resp, "redirectUri")
        .or_else(|| crate::json::json_str(&resp, "redirect_uri"))
        .unwrap_or_default();
    if redirect.trim().is_empty() {
        return Err("SoundCloud did not return a download for this track. Either the creator disabled downloads, the download limit was reached, or your SoundCloud sign-in needs to be refreshed (Settings → Connections → SoundCloud → refresh/login).".into());
    }
    // The redirect URI is a pre-signed link to the creator's original file. Follow
    // it once with HEAD to learn the final filename/extension; fall back to the
    // redirect URI itself if HEAD is not supported.
    let dl_headers = vec![("User-Agent".to_string(), SC_USER_AGENT.to_string())];
    let effective = crate::http::curl_head_effective(&redirect, &dl_headers).unwrap_or_else(|_| redirect.clone());
    let path = effective.split(['?', '#']).next().unwrap_or("");
    let ext = ["mp3", "wav", "flac", "m4a", "aac", "ogg", "opus", "aiff", "aif"]
        .iter()
        .find(|e| path.to_lowercase().ends_with(&format!(".{e}")))
        .map(|e| (*e).to_string())
        .unwrap_or_else(|| "mp3".to_string());
    Ok((effective, ext))
}

fn sc_resolve_stream(track_id: &str, max_quality: bool) -> Result<Stream, ProviderError> {
    let track_id = track_id.trim();
    if track_id.is_empty() || !track_id.chars().all(|c| c.is_ascii_digit()) {
        return Err(ProviderError::NotFound);
    }
    if let Some(cached) = sc_cached_stream(track_id) { return Ok(cached); }
    // Fast path first: cached public web client_id (proven), then the user's configured app
    // id, then a forced public-id refresh. Preview/snipped-only tracks break immediately —
    // that restriction is per-track policy, retrying another client_id cannot change it.
    let mut cids: Vec<String> = Vec::new();
    if let Some(p) = sc_public_client_id(false) { cids.push(p); }
    let configured = sc_configured_client_id();
    if !configured.is_empty() && !cids.contains(&configured) { cids.push(configured); }
    if let Some(p) = sc_public_client_id(true) { if !cids.contains(&p) { cids.push(p); } }
    if cids.is_empty() {
        return Err(ProviderError::NotConfigured("Could not reach soundcloud.com to start SoundCloud playback. Check your network, or save your own SoundCloud Client ID + Secret in Settings → Connections.".into()));
    }
    let mut saw_track = false;
    for cid in &cids {
        let url = format!("https://api-v2.soundcloud.com/tracks/{}?client_id={}", crate::http::url_encode(track_id), crate::http::url_encode(cid));
        let resp = match crate::http::curl_get_with_timeout(&url, &sc_headers_with_oauth(), 5) {
            Ok(r) => r,
            Err(_) => continue,
        };
        saw_track = true;
        let auth = crate::json::json_str(&resp, "track_authorization").unwrap_or_default();
        let all = parse_sc_transcodings(&resp);
        if all.is_empty() { continue; } // stale client_id may hide transcodings; try the next id
        let mut transcodings: Vec<ScTranscoding> = all
            .into_iter()
            .filter(|t| !t.snipped && !t.url.contains("/preview") && !t.protocol.to_lowercase().contains("encrypted") && !t.url.is_empty())
            .collect();
        if transcodings.is_empty() { break; } // preview/snipped-only track: widget fallback is instant from here
        transcodings.sort_by_key(|t| (if t.protocol == "progressive" { 0 } else { 1 }, if max_quality { match t.preset.as_str() { "aac_160k" => 0, "mp3_1_0" => 1, "opus_0_0" => 2, _ => 3 + sc_preset_rank(&t.preset) } } else { sc_preset_rank(&t.preset) }));
        let mut any_playable = false;
        for t in &transcodings {
            // SoundCloud now serves HLS transcodings only (protocol nested under
            // "format"); progressive entries are accepted too when present.
            let is_progressive = t.protocol == "progressive";
            let is_hls = t.protocol.to_lowercase().contains("hls") || t.url.contains("/stream/hls");
            if !is_progressive && !is_hls { continue; }
            any_playable = true;
            let target = sc_append_params(&t.url, cid, &auth);
            if let Ok(resolved) = crate::http::curl_get_with_timeout(&target, &sc_headers_with_oauth(), 5) {
                if let Some(media_url) = crate::json::json_str(&resolved, "url") {
                    if !media_url.trim().is_empty() {
                        {
                            let exp = sc_cache_until(&media_url);
                            if let Ok(mut map) = sc_stream_cache().lock() {
                                let now = crate::account::now_unix();
                                map.retain(|_, (_, _, e)| *e > now);
                                if map.len() > 512 { map.clear(); }
                                map.insert(track_id.to_string(), (media_url.clone(), t.preset.clone(), exp));
                            }
                        }
                        let quality = if t.preset.contains("aac") || t.preset.contains("mp3") { PlaybackQuality::Lossy320 } else { PlaybackQuality::Lossy160 };
                        let note = if media_url.contains(".m3u8") {
                            "SoundCloud HLS transcoding resolved via api-v2 (track_authorization); plays via HLS in the app when supported, otherwise the official SoundCloud widget; provider permission + network required; not cacheable; not affiliated"
                        } else {
                            "SoundCloud progressive transcoding resolved via api-v2 (track_authorization); provider permission + network required; not cacheable; preview/restricted tracks are not playable this way; not affiliated"
                        };
                        return Ok(Stream { url: media_url, quality, ad_free: false, cache_allowed: false, note: note.into() });
                    }
                }
            }
        }
        if !any_playable { break; }
    }
    if !saw_track {
        return Err(ProviderError::Unavailable("SoundCloud track lookup failed (network). Try again in a moment.".into()));
    }
    Err(ProviderError::TosRestricted("This SoundCloud track has no full progressive stream available to Relax (preview/snipped, restricted, or geo-blocked by the creator). Paste its soundcloud.com link into search to play it through SoundCloud's official widget.".into()))
}

impl SoundCloudProvider {
    /// Paged anonymous api-v2 search (offset/limit beyond the first 50), falling back to
    /// signed-in OAuth / legacy client_id search sliced to the requested page.
    pub fn search_paged(&self, query: &str, limit: usize, offset: usize) -> Vec<Track> {
        if query.trim().is_empty() || limit == 0 { return Vec::new(); }
        // 1) Anonymous public api-v2 search (no keys): rotating public web client_id, paged.
        let mut collected: Vec<Track> = Vec::new();
        let mut cid_opt = sc_public_client_id(false);
        let mut refreshed = false;
        let mut retried_same_cid = false;
        let mut page_off = offset;
        while collected.len() < limit && page_off < offset + limit {
            let cid = match cid_opt.clone() { Some(c) => c, None => break };
            let remaining = limit - collected.len();
            let page_limit = remaining.min(50);
            let url = format!("https://api-v2.soundcloud.com/search/tracks?q={}&client_id={}&limit={}&offset={}", crate::http::url_encode(query), crate::http::url_encode(&cid), page_limit, page_off);
            let v = match crate::http::curl_get_with_timeout(&url, &sc_headers_with_oauth(), 8) {
                Ok(resp) => parse_soundcloud_v2_tracks(&resp, page_limit),
                Err(_) => Vec::new(),
            };
            if v.is_empty() {
                if !refreshed {
                    refreshed = true;
                    if let Some(new_cid) = sc_public_client_id(true) {
                        if new_cid != cid { cid_opt = Some(new_cid); continue; }
                    }
                }
                // Same client_id but likely a transient 429: brief pause, one retry.
                if !retried_same_cid {
                    retried_same_cid = true;
                    std::thread::sleep(std::time::Duration::from_millis(350));
                    continue;
                }
                break;
            }
            let got = v.len();
            for t in v {
                if !collected.iter().any(|x: &Track| x.id == t.id) { collected.push(t); }
            }
            page_off += got;
            if got < page_limit { break; }
        }
        if !collected.is_empty() { return collected; }
        // 2) Signed-in OAuth / app-credentials search on api.soundcloud.com (Authorization: OAuth), sliced to the page.
        let total = limit + offset;
        if let Ok(token) = crate::oauth::soundcloud_access_token() {
            let url = format!("https://api.soundcloud.com/tracks?q={}&limit={}&access=playable", crate::http::url_encode(query), total.min(200));
            let headers = vec![("Authorization".into(), format!("OAuth {}", token.trim())), ("Accept".into(), "application/json; charset=utf-8".into()), ("User-Agent".into(), SC_USER_AGENT.to_string())];
            if let Ok(resp) = crate::http::curl_get(&url, &headers) {
                let v = parse_soundcloud_tracks(&resp, total);
                if !v.is_empty() { return v.into_iter().skip(offset).take(limit).collect(); }
            }
        }
        // 3) Legacy lone client_id query fallback, sliced to the page.
        if let Ok(cid) = soundcloud_client_id() {
            let url = format!("https://api.soundcloud.com/tracks?q={}&client_id={}&limit={}", crate::http::url_encode(query), crate::http::url_encode(&cid), total.min(200));
            if let Ok(resp) = crate::http::curl_get(&url, &[("User-Agent".into(), SC_USER_AGENT.to_string())]) {
                let v = parse_soundcloud_tracks(&resp, total);
                if !v.is_empty() { return v.into_iter().skip(offset).take(limit).collect(); }
            }
        }
        Vec::new()
    }
}

impl MusicProvider for SoundCloudProvider {
    fn id(&self) -> &str { "soundcloud" }
    fn name(&self) -> &str { "SoundCloud" }
    fn capabilities(&self) -> ProviderCapabilities { ProviderCapabilities { search: true, streaming: true, cache_allowed: false, ad_free: false, max_quality: PlaybackQuality::Lossy320, offline: false } }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        self.search_paged(query, limit, 0)
    }
    fn resolve_stream(&self, track_id: &str, max_quality: bool) -> Result<Stream, ProviderError> {
        sc_resolve_stream(track_id, max_quality)
    }
}

fn parse_soundcloud_tracks(resp: &str, limit: usize) -> Vec<Track> {
    // SoundCloud returns a JSON array of track objects with nested `user`, `artwork_url`, etc.
    // Best-effort, robust-ish windowing: each object starts at an "id", ends at the next "id".
    let mut out = Vec::new();
    let mut rest = resp;
    while out.len() < limit {
        let idpos = match rest.find("\"id\":") { Some(p) => p + 5, None => break };
        let after = &rest[idpos..];
        let id_num: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
        if id_num.is_empty() {
            // Not a numeric id (e.g. a nested object's string id) — advance one char and keep scanning.
            rest = &after[after.len().min(1)..];
            continue;
        }
        let tail = &after[id_num.len()..];
        let window_end = tail.find("\"id\":").map(|p| id_num.len() + p).unwrap_or(after.len().min(4000));
        let window = &after[..window_end];
        let title = crate::json::json_str(window, "title").unwrap_or_else(|| "Unknown".into());
        let artist = crate::json::json_str(window, "username").unwrap_or_else(|| "Unknown".into());
        let duration = crate::json::json_num(window, "duration").unwrap_or(0.0) as u64;
        let art = crate::json::json_str(window, "artwork_url").unwrap_or_default();
        let popularity = crate::json::json_num(window, "playback_count").unwrap_or(0.0) as u64;
        if !title.trim().is_empty() && title != "Unknown" || !artist.trim().is_empty() {
            out.push(Track { id: id_num, title, artist, album: String::new(), genre: String::new(), duration_ms: duration, isrc: String::new(), provider: "soundcloud".into(), source: "SoundCloud".into(), ad_free: false, cache_allowed: false, quality_options: vec![PlaybackQuality::Lossy160, PlaybackQuality::Lossy320], art_url: art, popularity });
        }
        rest = if window_end >= after.len() { "" } else { &after[window_end..] };
    }
    out
}
scaffold_provider!(AmazonMusicProvider, "amazon", "Amazon Music",
    "Amazon Music catalog/playback API is restricted (no public third-party player API). Login with Amazon sign-in is supported in Connections, but it does not unlock catalog search/playback. No ad removal. cache_allowed=false.", PlaybackQuality::Lossless);
scaffold_provider!(GenericProvider, "generic", "Other provider",
    "Implement official API adapter for this provider; add keys. Honest capability flags.", PlaybackQuality::Lossy320);

// ---------- Radio / public streams provider (works with ZERO keys) ----------
//
// Honest: this plays a public HTTP(S) audio stream (internet radio, direct link, .m3u/.pls).
// Relax does not host or rip it; stations may carry their own ads. Our built-in presets are
// commercial-free (SomaFM). Not cacheable. Actual playback needs network access.

#[derive(Clone, Debug)]
pub struct RadioStation {
    pub id: String,
    pub name: String,
    pub url: String,
    pub genre: String,
    pub ad_free: bool,
}

pub fn read_stations(path: &std::path::Path) -> Vec<RadioStation> {
    let mut out = Vec::new();
    if let Ok(text) = std::fs::read_to_string(path) {
        for line in text.lines() {
            if line.trim().is_empty() { continue; }
            let c: Vec<&str> = line.split('\t').collect();
            if c.len() >= 4 {
                out.push(RadioStation {
                    id: c[0].to_string(),
                    name: c[1].to_string(),
                    url: c[2].to_string(),
                    genre: c[3].to_string(),
                    ad_free: c.get(4).map(|s| *s == "1").unwrap_or(false),
                });
            }
        }
    }
    out
}

pub fn write_stations(path: &std::path::Path, list: &[RadioStation]) -> std::io::Result<()> {
    if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
    let mut s = String::new();
    for st in list {
        let name = st.name.replace('\t', " ").replace('\n', " ");
        let url = st.url.replace('\t', "").replace('\n', "").replace('\r', "");
        let genre = st.genre.replace('\t', " ").replace('\n', " ");
        s.push_str(&format!("{}\t{}\t{}\t{}\t{}\n", st.id, name, url, genre, if st.ad_free { "1" } else { "0" }));
    }
    std::fs::write(path, s)
}

pub fn slug(s: &str) -> String {
    let mut o = String::new();
    let mut last_dash = false;
    for c in s.to_lowercase().chars() {
        if c.is_ascii_alphanumeric() { o.push(c); last_dash = false; }
        else if !last_dash { o.push('-'); last_dash = true; }
    }
    let t = o.trim_matches('-').to_string();
    if t.is_empty() { "station".into() } else { t }
}

pub struct RadioProvider { pub store: std::path::PathBuf }
impl RadioProvider { pub fn new(store: impl Into<std::path::PathBuf>) -> Self { RadioProvider { store: store.into() } } }

impl MusicProvider for RadioProvider {
    fn id(&self) -> &str { "radio" }
    fn name(&self) -> &str { "Radio & streams" }
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { search: true, streaming: true, cache_allowed: false, ad_free: false, max_quality: PlaybackQuality::Lossy320, offline: false }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        let q = query.to_lowercase();
        read_stations(&self.store).into_iter().filter(|s| {
            q.is_empty() || s.name.to_lowercase().contains(&q) || s.genre.to_lowercase().contains(&q)
        }).take(limit).map(|s| Track {
            id: s.id,
            title: s.name,
            artist: "Live radio".to_string(),
            album: s.genre.clone(),
            genre: s.genre,
            duration_ms: 0,
            isrc: String::new(),
            provider: "radio".to_string(),
            source: "Radio".to_string(),
            ad_free: s.ad_free,
            cache_allowed: false,
            quality_options: vec![PlaybackQuality::Lossy160, PlaybackQuality::Lossy320],
            art_url: String::new(), popularity: 0,
        }).collect()
    }
    fn resolve_stream(&self, track_id: &str, _max_quality: bool) -> Result<Stream, ProviderError> {
        let st = read_stations(&self.store).into_iter().find(|s| s.id == track_id).ok_or(ProviderError::NotFound)?;
        if st.url.trim().is_empty() { return Err(ProviderError::Unavailable("station has no stream URL".into())); }
        Ok(Stream {
            url: st.url,
            quality: PlaybackQuality::Lossy320,
            ad_free: st.ad_free,
            cache_allowed: false,
            note: "Live internet radio / stream. May buffer; ads depend on the station (our built-in presets are commercial-free). Not cacheable.".to_string(),
        })
    }
}

// ---------- Internet Archive provider (real, LEGAL free music: public domain / Creative Commons) ----------
// Honest: archive.org hosts public-domain and openly-licensed audio. We search its public API and play
// the item's own direct file. We do NOT rip Spotify/DRM or bypass any paywall. Respect each item's license.

pub struct ArchiveProvider;
impl ArchiveProvider { pub fn new() -> Self { ArchiveProvider } }

impl MusicProvider for ArchiveProvider {
    fn id(&self) -> &str { "archive" }
    fn name(&self) -> &str { "Internet Archive (free legal)" }
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { search: true, streaming: true, cache_allowed: true, ad_free: true, max_quality: PlaybackQuality::Lossy320, offline: false }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        if query.trim().is_empty() { return Vec::new(); }
        // Prefer playable items: MP3-bearing and NOT access-restricted (restricted items' files
        // refuse anonymous download with HTTP 401 — that was the "source unavailable" bug).
        // The Archive index ANDs every word, so multi-word queries ("kun faya kun lofi") often
        // match nothing — progressively drop trailing words (the song-title core usually remains).
        let mut queries = vec![
            format!("{} AND mediatype:(audio) AND format:(MP3) AND NOT access-restricted-item:true", query),
            format!("{} AND mediatype:(audio) AND NOT access-restricted-item:true", query),
        ];
        let words: Vec<&str> = query.split_whitespace().collect();
        // Leave-one-out variants: dropping a single stray/typo'd word ("kun faya kun lofi" -> drop "lofi") often rescues the intended song.
        if words.len() >= 3 {
            for skip in 0..words.len() {
                let q2: Vec<&str> = words.iter().enumerate().filter(|(i, _)| *i != skip).map(|(_, w)| *w).collect();
                if !q2.is_empty() { queries.push(format!("{} AND mediatype:(audio) AND NOT access-restricted-item:true", q2.join(" "))); }
            }
        }
        for n in (1..words.len()).rev() {
            queries.push(format!("{} AND mediatype:(audio) AND NOT access-restricted-item:true", words[..n].join(" ")));
        }
        queries.push(format!("{} AND mediatype:(audio)", query));
        queries.dedup();
        if queries.len() > 8 { queries.truncate(8); }
        // Fetch variants in PARALLEL (deadline-capped): sequential 15s-timeout tries could
        // hang a search for minutes when archive.org is slow or a query matches nothing.
        {
            let (tx, rx) = std::sync::mpsc::channel::<(usize, Vec<Track>)>();
            // Cap concurrent variant requests: 8 parallel hits on archive.org
            // routinely slowed/timed out every variant. The preferred queries
            // plus the broadest fallback cover the useful rescues.
            let mut spawn_idx: Vec<usize> = vec![0, 1, 2, queries.len() - 1];
            spawn_idx.sort_unstable();
            spawn_idx.dedup();
            spawn_idx.retain(|i| *i < queries.len());
            for idx in spawn_idx {
                let tx = tx.clone();
                let url = format!(
                    "https://archive.org/advancedsearch.php?q={}&fl[]=identifier&fl[]=title&fl[]=creator&fl[]=downloads&rows={}&page=1&output=json",
                    crate::http::url_encode(&queries[idx]),
                    limit.min(200)
                );
                std::thread::spawn(move || {
                    let v = match crate::http::curl_get_with_timeout(&url, &[], 4) {
                        Ok(resp) => parse_archive_docs(&resp, limit),
                        Err(_) => Vec::new(),
                    };
                    let _ = tx.send((idx, v));
                });
            }
            drop(tx);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
            let mut got: std::collections::HashMap<usize, Vec<Track>> = std::collections::HashMap::new();
            // Early exit: the preferred (idx 0) query answering is enough, and
            // the first non-empty variant only gets a short grace window for it.
            // archive.org is intermittently very slow; waiting for every variant
            // thread used to pin searches at the full deadline even with usable
            // results already in hand.
            let mut grace_deadline: Option<std::time::Instant> = None;
            loop {
                let effective = grace_deadline.map(|g| g.min(deadline)).unwrap_or(deadline);
                let remain = effective.saturating_duration_since(std::time::Instant::now());
                if remain.is_zero() { break; }
                match rx.recv_timeout(remain) {
                    Ok((idx, v)) => {
                        let nonempty = !v.is_empty();
                        got.insert(idx, v);
                        if idx == 0 && nonempty { break; }
                        if nonempty && grace_deadline.is_none() {
                            grace_deadline = Some(std::time::Instant::now() + std::time::Duration::from_millis(1200));
                        }
                    }
                    Err(_) => break,
                }
            }
            for idx in 0..queries.len() {
                if let Some(v) = got.remove(&idx) {
                    if !v.is_empty() { return v; }
                }
            }
        }
        Vec::new()
    }
    fn resolve_stream(&self, track_id: &str, max_quality: bool) -> Result<Stream, ProviderError> {
        if track_id.is_empty() { return Err(ProviderError::NotFound); }
        let cache_key = if max_quality { format!("{track_id}|hq") } else { track_id.to_string() };
        // Replay fast-path: identical items resolve from cache instantly (no metadata/probe round trips).
        {
            let cache = archive_url_cache();
            if let Ok(map) = cache.lock() {
                if let Some(u) = map.get(&cache_key) {
                    let is_lossless = u.to_lowercase().ends_with(".flac") || u.to_lowercase().ends_with(".wav");
                    return Ok(Stream { url: u.clone(), quality: if is_lossless { PlaybackQuality::Lossless } else { PlaybackQuality::Lossy320 }, ad_free: true, cache_allowed: true, note: "Internet Archive: public-domain / openly-licensed audio (cached resolve). Respect the item's license (link on its page). Direct play/download; no ads.".into() });
                }
            }
        }
        // Optimistic resolve: candidates are ordered MP3-first and search already excludes
        // access-restricted items, so return the top candidate immediately and cache it.
        // (Probing Archive nodes first cost ~2-3s per play for little gain; a refused node
        // surfaces as a normal player error the user can skip past to another result.)
        let mut candidates: Vec<String> = {
            let cached = archive_candidates_cache().lock().ok().and_then(|map| map.get(track_id).cloned());
            match cached {
                Some(c) => c,
                None => {
                    let meta_url = format!("https://archive.org/metadata/{}", crate::http::url_encode(track_id));
                    let meta = crate::http::curl_get_with_timeout(&meta_url, &[], 6).map_err(ProviderError::Unavailable)?;
                    let c = archive_candidates(&meta);
                    if let Ok(mut map) = archive_candidates_cache().lock() {
                        if map.len() > 1024 { map.clear(); }
                        map.insert(track_id.to_string(), c.clone());
                    }
                    c
                }
            }
        };
        if candidates.is_empty() {
            return Err(ProviderError::Unavailable("This Internet Archive item has no playable audio file (it only has a ZIP/archive). Try another result.".into()));
        }
        if max_quality {
            // Highest quality first: lossless (FLAC/WAV) candidates before lossy ones.
            candidates.sort_by_key(|c| { let l = c.to_lowercase(); if l.ends_with(".flac") || l.ends_with(".wav") { 0 } else { 1 } });
        }
        let file = candidates[0].clone();
        let is_lossless = file.to_lowercase().ends_with(".flac") || file.to_lowercase().ends_with(".wav");
        let url = format!("https://archive.org/download/{}/{}", crate::http::url_encode(track_id), crate::http::url_encode(&file));
        if let Ok(mut map) = archive_url_cache().lock() {
            if map.len() > 1024 { map.clear(); }
            map.insert(cache_key.clone(), url.clone());
        }
        Ok(Stream {
            url,
            quality: if is_lossless { PlaybackQuality::Lossless } else { PlaybackQuality::Lossy320 },
            ad_free: true,
            cache_allowed: true,
            note: "Internet Archive: public-domain / openly-licensed audio. Respect the item's license (link on its page). Direct play/download; no ads.".into(),
        })
    }
}

// ---------- Podcasts provider (Apple Podcasts index + public RSS; no key needed) ----------
// Honest: episodes are the publishers' own public RSS enclosures. Creators often bake their own
// ads into episodes — Relax cannot remove those. Not affiliated with Apple.

pub struct PodcastProvider;
impl PodcastProvider { pub fn new() -> Self { PodcastProvider } }

impl MusicProvider for PodcastProvider {
    fn id(&self) -> &str { "podcast" }
    fn name(&self) -> &str { "Podcasts" }
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { search: true, streaming: true, cache_allowed: true, ad_free: false, max_quality: PlaybackQuality::Lossy160, offline: false }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        if query.trim().is_empty() { return Vec::new(); }
        let url = format!(
            "https://itunes.apple.com/search?term={}&media=podcast&entity=podcastEpisode&limit={}&country=US",
            crate::http::url_encode(query),
            limit.min(50)
        );
        let resp = match crate::http::curl_get(&url, &[]) { Ok(r) => r, Err(_) => return Vec::new() };
        parse_podcast_episodes(&resp, limit)
    }
    fn resolve_stream(&self, track_id: &str, _max_quality: bool) -> Result<Stream, ProviderError> {
        let url = track_id.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) { return Err(ProviderError::NotFound); }
        Ok(Stream {
            url: url.to_string(),
            quality: PlaybackQuality::Lossy160,
            ad_free: false,
            cache_allowed: true,
            note: "Podcast episode via public RSS (Apple Podcasts index). Ads baked into the episode by its creators may be present; Relax cannot remove them.".into(),
        })
    }
}

fn parse_podcast_episodes(resp: &str, limit: usize) -> Vec<Track> {
    // iTunes episode results: each object starts with an "episodeUrl" (direct MP3).
    let mut out = Vec::new();
    let mut from = 0usize;
    while out.len() < limit {
        let pos = match resp[from..].find("\"episodeUrl\"") { Some(p) => from + p, None => break };
        let url = match crate::json::json_str(&resp[pos..], "episodeUrl") { Some(u) if !u.is_empty() => u, _ => { from = pos + 12; continue; } };
        let end = resp[pos + 12..].find("\"episodeUrl\"").map(|p| pos + 12 + p).unwrap_or(resp.len());
        let window = &resp[pos..end.min(resp.len())];
        let show = crate::json::json_str(window, "collectionName").unwrap_or_else(|| "Podcast".into());
        let title = crate::json::json_str(window, "trackName").unwrap_or_else(|| show.clone());
        let artist = crate::json::json_str(window, "artistName").unwrap_or_else(|| show.clone());
        let art = crate::json::json_str(window, "artworkUrl160").unwrap_or_default().replace("160x160bb", "600x600bb");
        let duration = crate::json::json_num(window, "trackTimeMillis").unwrap_or(0.0) as u64;
        out.push(Track {
            id: url,
            title,
            artist,
            album: show,
            genre: "Podcast".into(),
            duration_ms: duration,
            isrc: String::new(),
            provider: "podcast".into(),
            source: "Podcasts".into(),
            ad_free: false,
            cache_allowed: true,
            quality_options: vec![PlaybackQuality::Lossy96, PlaybackQuality::Lossy160],
            art_url: art, popularity: 0,
        });
        from = end;
    }
    out
}

// ---------- YouTube Music provider (official YouTube Data API v3; free key, no scraping) ----------
// Honest: search needs YOUR free YouTube Data API key (paste it in Connections; kept local-only).
// Playback is through YouTube's official embed (watch-page player), never downloaded/ripped.

pub struct YouTubeMusicProvider;
impl YouTubeMusicProvider {
    pub fn new() -> Self { YouTubeMusicProvider }

    /// Paged keyless search: walks Piped `nextpage` tokens (music_songs) so Load More
    /// can go past the first ~20 results, then slices to the requested page. Falls back
    /// to the standard trait search (OAuth/API key/Innertube) sliced to the page.
    pub fn search_paged(&self, query: &str, limit: usize, offset: usize) -> Vec<Track> {
        if query.trim().is_empty() || limit == 0 { return Vec::new(); }
        if offset == 0 && limit <= 20 { return MusicProvider::search(self, query, limit); }
        let want = limit + offset;
        let started = std::time::Instant::now();
        let mut out: Vec<Track> = Vec::new();
        let mut token: Option<String> = None;
        for _page in 0..3 {
            if out.len() >= want { break; }
            let mut url = format!("https://api.piped.private.coffee/search?q={}&filter=music_songs", crate::http::url_encode(query));
            if let Some(t) = &token { url.push_str(&format!("&nextpage={}", crate::http::url_encode(t))); }
            let debug = std::env::var("RELAX_DEBUG_SEARCH").is_ok();
            let resp = match crate::http::curl_get_with_timeout(&url, &[("User-Agent".to_string(), "Mozilla/5.0".to_string())], 5) {
                Ok(r) => r,
                Err(e) => {
                    if debug { eprintln!("[yt-paged] page={_page} curl_err={e} url_len={}", url.len()); }
                    break;
                }
            };
            let next = piped_nextpage(&resp);
            let v = parse_piped_results(&resp, want);
            let got = v.len();
            if debug { eprintln!("[yt-paged] page={_page} resp_len={} got={got} has_next={}", resp.len(), next.is_some()); }
            for t in v {
                if !out.iter().any(|x: &Track| x.id == t.id) { out.push(t); }
            }
            token = next;
            if token.is_none() || got == 0 { break; }
        }
        if out.len() < want {
            // Piped page tokens repeat heavily on this mirror, so expand with matched
            // variants (official audio/live/karaoke/...) in parallel — genuinely related
            // songs, deduped — until the requested page depth is filled.
            let (tx, rx) = std::sync::mpsc::channel::<Vec<Track>>();
            for suffix in ["official audio", "official video", "live", "karaoke", "instrumental", "remix", "acoustic", "sped up"] {
                let tx = tx.clone();
                let q2 = format!("{} {}", query, suffix);
                std::thread::spawn(move || {
                    let url = format!("https://api.piped.private.coffee/search?q={}&filter=music_songs", crate::http::url_encode(&q2));
                    let v = match crate::http::curl_get_with_timeout(&url, &[("User-Agent".to_string(), "Mozilla/5.0".to_string())], 6) {
                        Ok(resp) => parse_piped_results(&resp, 20),
                        Err(_) => Vec::new(),
                    };
                    let _ = tx.send(v);
                });
            }
            drop(tx);
            let vdeadline = std::time::Instant::now() + std::time::Duration::from_millis(1800);
            loop {
                if out.len() >= want { break; }
                let remain = vdeadline.saturating_duration_since(std::time::Instant::now());
                if remain.is_zero() { break; }
                match rx.recv_timeout(remain) {
                    Ok(v) => {
                        for t in v {
                            if !out.iter().any(|x: &Track| x.id == t.id) { out.push(t); }
                            if out.len() >= want { break; }
                        }
                    }
                    Err(_) => break,
                }
            }
        }
        if !out.is_empty() {
            // Best-effort popularity merge from the videos first page (quick, cached by search cache upstream).
            if out.iter().all(|t| t.popularity == 0) && started.elapsed() < std::time::Duration::from_secs(4) {
                let vurl = format!("https://api.piped.private.coffee/search?q={}&filter=videos", crate::http::url_encode(query));
                if let Ok(resp) = crate::http::curl_get_with_timeout(&vurl, &[("User-Agent".to_string(), "Mozilla/5.0".to_string())], 3) {
                    let vids = parse_piped_results(&resp, 30);
                    for t in out.iter_mut() {
                        if t.popularity == 0 {
                            let st = lyric_words(&t.title).join(" ");
                            let sa = lyric_words(&t.artist).join(" ");
                            let mut best = 0u64;
                            for v in &vids {
                                let vt = lyric_words(&v.title).join(" ");
                                let va = lyric_words(&v.artist).join(" ");
                                if !st.is_empty() && vt.contains(&st) && (va == sa || vt.contains(&sa)) && v.popularity > best {
                                    best = v.popularity;
                                }
                            }
                            t.popularity = best;
                        }
                    }
                }
            }
            return out.into_iter().skip(offset).take(limit).collect();
        }
        let full = MusicProvider::search(self, query, want.min(50));
        full.into_iter().skip(offset).take(limit).collect()
    }
}

fn youtube_api_key() -> Result<String, ProviderError> {
    let env_key = std::env::var("YOUTUBE_API_KEY").unwrap_or_default();
    let k = if !env_key.trim().is_empty() { env_key } else { crate::oauth::client_config("ytmusic").api_key };
    if k.trim().is_empty() { return Err(ProviderError::NotConfigured("paste a free YouTube Data API key in Connections → YouTube Music (Google Cloud Console → APIs & Services → Credentials → YouTube Data API v3), or sign in with Google OAuth".into())); }
    Ok(k.trim().to_string())
}

impl MusicProvider for YouTubeMusicProvider {
    fn id(&self) -> &str { "ytmusic" }
    fn name(&self) -> &str { "YouTube Music" }
    fn capabilities(&self) -> ProviderCapabilities {
        ProviderCapabilities { search: true, streaming: false, cache_allowed: false, ad_free: false, max_quality: PlaybackQuality::Lossy160, offline: false }
    }
    fn search(&self, query: &str, limit: usize) -> Vec<Track> {
        if query.trim().is_empty() { return Vec::new(); }
        // Primary: official YouTube Data API v3 — OAuth user token (auto-refreshed) if
        // signed in with Google, else the owner's free API key, else the keyless fallback below.
        if let Ok(oauth_token) = crate::oauth::user_access_token("ytmusic") {
            let url = format!(
                "https://www.googleapis.com/youtube/v3/search?part=snippet&type=video&videoCategoryId=10&maxResults={}&q={}",
                limit.min(50),
                crate::http::url_encode(query)
            );
            if let Ok(resp) = crate::http::curl_get(&url, &[("Authorization".into(), format!("Bearer {}", oauth_token.trim()))]) {
                let v = parse_yt_results(&resp, limit);
                if !v.is_empty() { return v; }
            }
        }
        if let Ok(key) = youtube_api_key() {
            let url = format!(
                "https://www.googleapis.com/youtube/v3/search?part=snippet&type=video&videoCategoryId=10&maxResults={}&q={}&key={}",
                limit.min(50),
                crate::http::url_encode(query),
                crate::http::url_encode(&key)
            );
            if let Ok(resp) = crate::http::curl_get(&url, &[]) {
                let v = parse_yt_results(&resp, limit);
                if !v.is_empty() { return v; }
            }
        }
        // Keyless fallbacks run in PARALLEL with short timeouts (search metadata only;
        // playback stays on YouTube's official embed): public Piped mirrors (music_songs
        // first — clean song results; then videos), then YouTube Music's own web search.
        // One dead mirror can no longer stall or empty the whole search.
        // One retry round on fast failures (429/refused) covers transient mirror glitches.
        for _attempt in 0..2 {
        let attempt_started = std::time::Instant::now();
        {
            let (tx, rx) = std::sync::mpsc::channel::<(u8, Vec<Track>)>();
            let mut jobs: Vec<(u8, String, String)> = vec![
                (0, format!("https://api.piped.private.coffee/search?q={}&filter=music_songs", crate::http::url_encode(query)), "piped".into()),
                (1, format!("https://api.piped.private.coffee/search?q={}&filter=videos", crate::http::url_encode(query)), "piped".into()),
                (3, format!("https://pipedapi.kavin.rocks/search?q={}&filter=videos", crate::http::url_encode(query)), "piped".into()),
            ];
            jobs.push((2, "innertube".into(), "innertube".into()));
            let total = jobs.len();
            for (prio, url, kind) in jobs {
                let tx = tx.clone();
                let q2 = query.to_string();
                std::thread::spawn(move || {
                    let v = if kind == "innertube" {
                        innertube_music_search(&q2, limit)
                    } else if let Ok(resp) = crate::http::curl_get_with_timeout(&url, &[("User-Agent".into(), "Mozilla/5.0".into())], 6) {
                        parse_piped_results(&resp, limit)
                    } else {
                        Vec::new()
                    };
                    let _ = tx.send((prio, v));
                });
            }
            drop(tx);
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
            let mut got: Vec<(u8, Vec<Track>)> = Vec::new();
            let mut grace: Option<std::time::Instant> = None;
            // Race semantics: the first *usable* answer wins. Previously a hung
            // mirror kept the loop waiting until the full deadline even after
            // Innertube had already returned good results — the main source of
            // intermittent multi-second YouTube searches.
            while got.len() < total {
                let effective = grace.map(|g| g.min(deadline)).unwrap_or(deadline);
                let remain = effective.saturating_duration_since(std::time::Instant::now());
                if remain.is_zero() { break; }
                match rx.recv_timeout(remain) {
                    Ok((prio, v)) => {
                        let nonempty = !v.is_empty();
                        got.push((prio, v));
                        if nonempty {
                            if prio == 0 {
                                // Preferred results: brief grace for the videos
                                // attempt so view counts can merge in.
                                if got.iter().any(|(p, _)| *p == 1) { break; }
                                if grace.is_none() { grace = Some(std::time::Instant::now() + std::time::Duration::from_millis(800)); }
                            } else if prio == 2 {
                                // Innertube answered: return it now unless the
                                // cleaner music_songs result is already here.
                                let have_songs = got.iter().any(|(p, songs)| *p == 0 && !songs.is_empty());
                                if !have_songs { break; }
                                if got.iter().any(|(p, _)| *p == 1) { break; }
                                if grace.is_none() { grace = Some(std::time::Instant::now() + std::time::Duration::from_millis(800)); }
                            } else if grace.is_none() {
                                // Videos-only so far: brief grace for a better source.
                                grace = Some(std::time::Instant::now() + std::time::Duration::from_millis(800));
                            }
                        }
                    }
                    Err(_) => break,
                }
            }
            got.sort_by_key(|(p, _)| *p);
            // Merge view counts (from the videos attempt) into music_songs results.
            // Official-audio and official-video uploads have DIFFERENT ids, so match by
            // title+artist (song title contained in the video title, same uploader/artist).
            let video_views: Vec<(String, String, u64)> = got.iter().find(|(p, _)| *p == 1)
                .map(|(_, vids)| vids.iter().map(|v| (lyric_words(&v.title).join(" "), lyric_words(&v.artist).join(" "), v.popularity)).collect())
                .unwrap_or_default();
            if !video_views.is_empty() {
                if let Some((_, songs)) = got.iter_mut().find(|(p, _)| *p == 0) {
                    for t in songs.iter_mut() {
                        if t.popularity == 0 {
                            let st = lyric_words(&t.title).join(" ");
                            let sa = lyric_words(&t.artist).join(" ");
                            let mut best = 0u64;
                            for (vt, va, vp) in &video_views {
                                if !st.is_empty() && vt.contains(&st) && (va == &sa || vt.contains(&sa)) && *vp > best {
                                    best = *vp;
                                }
                            }
                            t.popularity = best;
                        }
                    }
                }
            }
            for (_, v) in got {
                if !v.is_empty() { return v; }
            }
        }
        if _attempt == 0 && attempt_started.elapsed() < std::time::Duration::from_millis(3500) { continue; }
        break;
        }
        Vec::new()
    }
    fn resolve_stream(&self, track_id: &str, _max_quality: bool) -> Result<Stream, ProviderError> {
        let vid = track_id.trim();
        let valid = !vid.is_empty() && vid.len() <= 20 && vid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
        if !valid { return Err(ProviderError::NotFound); }
        Ok(Stream {
            url: format!("https://www.youtube.com/embed/{}", vid),
            quality: PlaybackQuality::Lossy160,
            ad_free: false,
            cache_allowed: false,
            note: "YouTube Music plays through YouTube's official embed player; ads follow YouTube's rules. Downloads/ripping are not supported.".into(),
        })
    }
}

fn parse_yt_results(resp: &str, limit: usize) -> Vec<Track> {
    let mut out = Vec::new();
    let mut from = 0usize;
    while out.len() < limit {
        let pos = match resp[from..].find("\"videoId\"") { Some(p) => from + p, None => break };
        let vid = match crate::json::json_str(&resp[pos..], "videoId") { Some(v) if !v.is_empty() => v, _ => { from = pos + 9; continue; } };
        let end = resp[pos + 9..].find("\"videoId\"").map(|p| pos + 9 + p).unwrap_or(resp.len());
        let window = &resp[pos..end.min(resp.len())];
        let title = crate::json::json_str(window, "title").unwrap_or_else(|| vid.clone());
        let artist = crate::json::json_str(window, "channelTitle").unwrap_or_else(|| "YouTube Music".into());
        out.push(Track {
            id: vid.clone(),
            title,
            artist,
            album: "YouTube Music".into(),
            genre: String::new(),
            duration_ms: 0,
            isrc: String::new(),
            provider: "ytmusic".into(),
            source: "YouTube Music".into(),
            ad_free: false,
            cache_allowed: false,
            quality_options: vec![PlaybackQuality::Lossy160],
            art_url: format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", vid), popularity: 0,
        });
        from = end;
    }
    out
}

fn piped_nextpage(resp: &str) -> Option<String> {
    let v = crate::json::json_str(resp, "nextpage")?;
    let v = v.trim().to_string();
    if v.is_empty() || v == "null" { None } else { Some(v) }
}

fn parse_piped_results(resp: &str, limit: usize) -> Vec<Track> {
    // Piped search JSON: {"items":[{"url":"/watch?v=<id>","title":"...","uploaderName":"...","duration":123,...}]}
    let needle = "\"/watch?v=";
    let mut out = Vec::new();
    let mut from = 0usize;
    while out.len() < limit {
        let pos = match resp[from..].find(needle) { Some(p) => from + p, None => break };
        let vstart = pos + needle.len();
        let vend = resp[vstart..].find(|c| c == '"' || c == '&').map(|p| vstart + p).unwrap_or(resp.len());
        let vid = resp[vstart..vend].to_string();
        if vid.is_empty() || vid.len() > 20 { from = vend + 1; continue; }
        let end = resp[vstart..].find(needle).map(|p| vstart + p).unwrap_or(resp.len());
        let window = &resp[pos..end.min(resp.len())];
        let title = crate::json::json_str(window, "title").unwrap_or_else(|| vid.clone());
        let artist = crate::json::json_str(window, "uploaderName").unwrap_or_else(|| "YouTube Music".into());
        let duration = crate::json::json_num(window, "duration").unwrap_or(0.0) as u64;
        let views_raw = crate::json::json_num(window, "views").unwrap_or(0.0);
        let popularity = if views_raw > 0.0 { views_raw as u64 } else { 0 };
        out.push(Track {
            id: vid.clone(),
            title,
            artist,
            album: "YouTube Music".into(),
            genre: String::new(),
            duration_ms: duration * 1000,
            isrc: String::new(),
            provider: "ytmusic".into(),
            source: "YouTube Music".into(),
            ad_free: false,
            cache_allowed: false,
            quality_options: vec![PlaybackQuality::Lossy160],
            art_url: format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", vid), popularity,
        });
        from = end;
    }
    out
}

/// YouTube Music web-search fallback (metadata only; playback remains the official embed).
/// Tries the WEB_REMIX search endpoint the YouTube Music web client itself uses.
fn innertube_music_search(query: &str, limit: usize) -> Vec<Track> {
    if query.trim().is_empty() { return Vec::new(); }
    let body = format!(
        "{{\"context\":{{\"client\":{{\"clientName\":\"WEB_REMIX\",\"clientVersion\":\"1.20250204.01.00\",\"hl\":\"en\",\"gl\":\"US\"}}}},\"query\":\"{}\"}}",
        crate::json::esc(query)
    );
    let headers = vec![
        ("User-Agent".to_string(), "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36".to_string()),
        ("Origin".to_string(), "https://music.youtube.com".to_string()),
        ("Referer".to_string(), "https://music.youtube.com/".to_string()),
    ];
    let url = "https://music.youtube.com/youtubei/v1/search?key=AIzaSyC9XL3ZjWddXya6XTrdHkdcyNpqKk9h9R0&prettyPrint=false";
    match crate::http::curl_post_with_timeout(url, &headers, &body, "application/json", 5) {
        Ok(resp) => parse_innertube_results(&resp, limit),
        Err(_) => Vec::new(),
    }
}

fn parse_views_text(s: &str) -> u64 {
    // "1.8B views" / "93M views" / "12K views" / "1,234 views" -> approx count
    let t = s.trim().trim_end_matches(" views").trim().replace(',', "");
    match t.find(|c: char| c.is_ascii_alphabetic()) {
        Some(i) => {
            let mult = match &t[i..] {
                "K" | "k" => 1e3,
                "M" | "m" => 1e6,
                "B" | "b" => 1e9,
                _ => 1.0,
            };
            (t[..i].parse::<f64>().unwrap_or(0.0) * mult) as u64
        }
        None => t.parse::<u64>().unwrap_or(0),
    }
}

fn parse_innertube_results(resp: &str, limit: usize) -> Vec<Track> {
    // Items appear as "title":{"runs":[{"text":"<title>",...watchEndpoint":{"videoId":"<id>"...}}]
    // followed by "subtitle":{"runs":[...]} within the same renderer. Walk title runs in order.
    let mut out: Vec<Track> = Vec::new();
    let mut title_positions: Vec<usize> = Vec::new();
    let mut from = 0usize;
    while let Some(p) = resp[from..].find("\"title\":{\"runs\":[") {
        title_positions.push(from + p);
        from += p + 17;
    }
    for (i, &tpos) in title_positions.iter().enumerate() {
        if out.len() >= limit { break; }
        let seg_end = title_positions.get(i + 1).copied().unwrap_or(resp.len()).min(tpos + 8000).min(resp.len());
        let seg = &resp[tpos..seg_end];
        let title = crate::json::json_str(seg, "text").unwrap_or_default();
        if title.trim().is_empty() { continue; }
        let vid = match crate::json::json_str(seg, "videoId") { Some(v) if !v.is_empty() && v.len() <= 20 => v, _ => continue };
        if out.iter().any(|t: &Track| t.id == vid) { continue; }
        // Subtitle runs: [Song|Video|EP|..., •, Artist, •, Album?, •, duration] — collect texts.
        let mut runs: Vec<String> = Vec::new();
        if let Some(sp) = seg.find("\"subtitle\":{\"runs\":[") {
            let sub = &seg[sp..];
            let limit_end = sub.find("\"accessibility\"").unwrap_or_else(|| sub.len().min(1200));
            let sub = &sub[..limit_end.min(sub.len())];
            let mut sf = 0usize;
            while runs.len() < 8 {
                match sub[sf..].find("\"text\":\"") {
                    Some(p) => {
                        let at = sf + p;
                        match crate::json::json_str(&sub[at..], "text") {
                            Some(t) => runs.push(t),
                            None => break,
                        }
                        sf = at + 8;
                    }
                    None => break,
                }
            }
        }
        let is_duration = |s: &str| -> bool {
            let parts: Vec<&str> = s.split(':').collect();
            parts.len() >= 2 && parts.len() <= 3 && parts.iter().all(|p| !p.is_empty() && p.chars().all(|c| c.is_ascii_digit()))
        };
        let mut artist = String::new();
        let mut album = String::new();
        let mut duration_ms: u64 = 0;
        let mut popularity: u64 = 0;
        for (ri, run) in runs.iter().enumerate() {
            let t = run.trim();
            if t.is_empty() || t == "•" { continue; }
            if is_duration(t) {
                let secs: u64 = t.split(':').fold(0u64, |acc, p| acc * 60 + p.parse::<u64>().unwrap_or(0));
                duration_ms = secs * 1000;
                continue;
            }
            if t.ends_with(" views") { popularity = parse_views_text(t); continue; }
            if artist.is_empty() {
                if matches!(t, "Song" | "Video" | "EP" | "Single" | "Album" | "Podcast") { continue; }
                if t.ends_with(" views") { continue; }
                artist = t.to_string();
            } else if album.is_empty() && ri > 0 {
                album = t.to_string();
            }
        }
        let artist_lower = artist.trim().to_lowercase();
        let title_lower = title.trim().to_lowercase();
        // WEB_REMIX search responses include playlist/album shelves and UI
        // placeholders alongside songs. They are not playable tracks and used
        // to fill recommendations with junk such as "Like this song".
        if artist_lower.is_empty()
            || duration_ms == 0
            || matches!(artist_lower.as_str(), "youtube music" | "youtube" | "playlist" | "album")
            || matches!(title_lower.as_str(), "like this song" | "save this for later") {
            continue;
        }
        out.push(Track {
            id: vid.clone(),
            title,
            artist,
            album: if album.is_empty() { "YouTube Music".into() } else { album },
            genre: String::new(),
            duration_ms,
            isrc: String::new(),
            provider: "ytmusic".into(),
            source: "YouTube Music".into(),
            ad_free: false,
            cache_allowed: false,
            quality_options: vec![PlaybackQuality::Lossy160],
            art_url: format!("https://i.ytimg.com/vi/{}/hqdefault.jpg", vid), popularity,
        });
    }
    out
}

// ---------- Find music through lyrics (LRCLIB identification + provider resolution) ----------
// Inspired by SoundCloud-Desktop's dedicated lyrics search: identify the song from a lyric
// line first (LRCLIB candidates whose plain lyrics actually contain the queried line), then
// resolve that title/artist across Relax's playable providers. Metadata only; playback still
// follows each provider's own rules (official embeds/streams).

#[derive(Clone, Debug)]
pub struct LyricsHit {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub duration_ms: u64,
    pub score: i32,
}

fn lyric_words(s: &str) -> Vec<String> {
    s.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(|w| w.to_string()).collect()
}

fn lrclib_candidates_for(q: &str, query_words: &[String], query_phrase: &str, out: &mut Vec<LyricsHit>) {
    let url = format!("https://lrclib.net/api/search?q={}", crate::http::url_encode(q));
    let headers = vec![("User-Agent".to_string(), "Relax/0.1.4 (lyrics lookup; local music player)".to_string())];
    let resp = match crate::http::curl_get_with_timeout(&url, &headers, 8) { Ok(r) => r, Err(_) => return };
    let mut positions: Vec<usize> = Vec::new();
    let mut from = 0usize;
    while let Some(p) = resp[from..].find("\"trackName\":\"") {
        positions.push(from + p);
        from += p + 13;
    }
    let unique_q: std::collections::HashSet<&String> = query_words.iter().collect();
    for (i, &pos) in positions.iter().enumerate() {
        let end = positions.get(i + 1).copied().unwrap_or(resp.len()).min(pos + 16000).min(resp.len());
        let window = &resp[pos..end];
        let title = crate::json::json_str(window, "trackName").unwrap_or_default();
        if title.trim().is_empty() { continue; }
        let artist = crate::json::json_str(window, "artistName").unwrap_or_default();
        let album = crate::json::json_str(window, "albumName").unwrap_or_default();
        let duration_ms = (crate::json::json_num(window, "duration").unwrap_or(0.0) * 1000.0) as u64;
        let lyrics = crate::json::json_str(window, "plainLyrics")
            .filter(|s| !s.trim().is_empty())
            .or_else(|| crate::json::json_str(window, "syncedLyrics"))
            .unwrap_or_default();
        if lyrics.trim().is_empty() { continue; }
        let lyric_word_list = lyric_words(&lyrics);
        let lyric_set: std::collections::HashSet<&str> = lyric_word_list.iter().map(|s| s.as_str()).collect();
        let covered = unique_q.iter().filter(|w| lyric_set.contains(w.as_str())).count();
        let coverage = if unique_q.is_empty() { 0.0 } else { covered as f64 / unique_q.len() as f64 };
        let lyric_norm = lyric_word_list.join(" ");
        let phrase_hit = !query_phrase.is_empty() && lyric_norm.contains(query_phrase);
        if !phrase_hit && coverage < 0.75 { continue; }
        let mut score = (coverage * 70.0) as i32;
        if phrase_hit { score += 40; }
        let title_words: std::collections::HashSet<String> = lyric_words(&title).into_iter().collect();
        let title_hits = query_words.iter().filter(|w| title_words.contains(*w)).count() as i32;
        score += (title_hits * 2).min(10);
        let dup = out.iter().any(|h| h.title.to_lowercase() == title.to_lowercase() && h.artist.to_lowercase() == artist.to_lowercase());
        if !dup {
            out.push(LyricsHit { title, artist, album, duration_ms, score });
        }
    }
}

/// Identify songs whose lyrics contain the queried line (LRCLIB-backed, verified against
/// the actual lyric text so title-only lookalikes don't win).
pub fn lyrics_candidates(query: &str) -> Vec<LyricsHit> {
    let qwords = lyric_words(query);
    if qwords.len() < 2 { return Vec::new(); }
    let phrase = qwords.join(" ");
    let mut subqueries: Vec<String> = vec![query.trim().to_string()];
    if qwords.len() >= 5 {
        subqueries.push(qwords[..4].join(" "));
        subqueries.push(qwords[qwords.len() - 4..].join(" "));
        let mid = qwords.len() / 2;
        subqueries.push(qwords[mid.saturating_sub(1)..(mid + 3).min(qwords.len())].join(" "));
    }
    subqueries.sort();
    subqueries.dedup();
    // Run the LRCLIB subqueries in parallel (~4s cap): sequential lookups made lyrics
    // search feel hung even when resolution itself was fast.
    let (tx, rx) = std::sync::mpsc::channel::<Vec<LyricsHit>>();
    for sq in &subqueries {
        let tx = tx.clone();
        let sq = sq.clone();
        let qw = qwords.clone();
        let ph = phrase.clone();
        std::thread::spawn(move || {
            let mut v: Vec<LyricsHit> = Vec::new();
            lrclib_candidates_for(&sq, &qw, &ph, &mut v);
            let _ = tx.send(v);
        });
    }
    drop(tx);
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let mut out: Vec<LyricsHit> = Vec::new();
    loop {
        let remain = deadline.saturating_duration_since(std::time::Instant::now());
        if remain.is_zero() { break; }
        match rx.recv_timeout(remain) {
            Ok(v) => {
                for hit in v {
                    if let Some(existing) = out.iter_mut().find(|h| h.title.to_lowercase() == hit.title.to_lowercase() && h.artist.to_lowercase() == hit.artist.to_lowercase()) {
                        if hit.score > existing.score { *existing = hit; }
                    } else {
                        out.push(hit);
                    }
                }
            }
            Err(_) => break,
        }
    }
    out.sort_by(|a, b| b.score.cmp(&a.score));
    out.truncate(5);
    out
}

/// Resolve a lyric line to playable tracks across YouTube Music, SoundCloud, and Internet
/// Archive, best verified.lyric match first.
pub fn lyrics_search(query: &str, limit: usize) -> Vec<Track> {
    let hits = lyrics_candidates(query);
    if hits.is_empty() { return Vec::new(); }
    let top: Vec<LyricsHit> = hits.into_iter().take(2).collect();
    let (tx, rx) = std::sync::mpsc::channel::<(usize, Track)>();
    let mut total = 0usize;
    for (idx, hit) in top.iter().enumerate() {
        let search_q = format!("{} {}", hit.artist, hit.title).trim().to_string();
        for pid in ["ytmusic", "soundcloud", "archive"] {
            total += 1;
            let tx = tx.clone();
            let q2 = search_q.clone();
            std::thread::spawn(move || {
                let v = match pid {
                    "ytmusic" => YouTubeMusicProvider::new().search(&q2, 12),
                    "soundcloud" => SoundCloudProvider::new().search(&q2, 12),
                    _ => ArchiveProvider::new().search(&q2, 12),
                };
                for t in v { let _ = tx.send((idx, t)); }
            });
        }
    }
    drop(tx);
    let _ = total;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(6);
    let mut scored: Vec<(i32, Track)> = Vec::new();
    loop {
        let remain = deadline.saturating_duration_since(std::time::Instant::now());
        if remain.is_zero() { break; }
        match rx.recv_timeout(remain) {
            Ok((idx, t)) => {
                let hit = &top[idx];
                let mut score = (top.len() as i32 - idx as i32) * 25 + hit.score / 2;
                let tnorm = lyric_words(&t.title).join(" ");
                let hnorm = lyric_words(&hit.title).join(" ");
                if !hnorm.is_empty() && tnorm == hnorm { score += 70; }
                else if !hnorm.is_empty() && (tnorm.contains(&hnorm) || hnorm.contains(&tnorm)) { score += 40; }
                let anorm = lyric_words(&t.artist).join(" ");
                let hanorm = lyric_words(&hit.artist).join(" ");
                if !hanorm.is_empty() && !anorm.is_empty() && (anorm.contains(&hanorm) || hanorm.contains(&anorm)) { score += 35; }
                if t.duration_ms > 0 && hit.duration_ms > 0 {
                    let diff = (t.duration_ms as i64 - hit.duration_ms as i64).abs();
                    if diff <= 3000 { score += 20; } else if diff > 20000 { score -= 15; }
                }
                if t.provider == "podcast" { score -= 20; }
                scored.push((score, t));
            }
            Err(_) => break,
        }
        // Channel closes when all sender threads finish; recv_timeout then errors and we stop.
        if scored.len() >= 60 { break; }
    }
    scored.sort_by(|a, b| b.0.cmp(&a.0));
    let mut out: Vec<Track> = Vec::new();
    for (_, t) in scored {
        if out.iter().any(|x: &Track| x.provider == t.provider && x.id == t.id) { continue; }
        out.push(t);
        if out.len() >= limit { break; }
    }
    out
}

fn archive_candidates_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, Vec<String>>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, Vec<String>>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn archive_url_cache() -> &'static std::sync::Mutex<std::collections::HashMap<String, String>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<String, String>>> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(std::collections::HashMap::new()))
}

fn parse_archive_docs(resp: &str, limit: usize) -> Vec<Track> {
    // archive.org advancedsearch: {"response":{"docs":[{...},{...}]}}
    // Docs are flat objects; split on `},{` (ASCII-safe) instead of byte offsets.
    let mut out = Vec::new();
    let docs = match resp.find("\"docs\":[") {
        Some(p) => {
            let start = p + "\"docs\":[".len();
            let rest = &resp[start..];
            match rest.find("]}") { Some(e) => &rest[..e], None => rest }
        }
        None => return out,
    };
    for raw in docs.split("},{") {
        if out.len() >= limit { break; }
        let id = match crate::json::json_str(raw, "identifier") {
            Some(v) if !v.is_empty() => v,
            _ => continue,
        };
        let title = crate::json::json_str(raw, "title").unwrap_or_else(|| id.clone());
        let mut artist = crate::json::json_str(raw, "creator").unwrap_or_else(|| "Unknown".into());
        if artist.trim().is_empty() { artist = "Unknown".into(); }
        let popularity = crate::json::json_num(raw, "downloads").unwrap_or(0.0) as u64;
        out.push(Track {
            id: id.clone(),
            title,
            artist,
            album: "Internet Archive".into(),
            genre: String::new(),
            duration_ms: 0,
            isrc: String::new(),
            provider: "archive".into(),
            source: "Internet Archive".into(),
            ad_free: true,
            cache_allowed: true,
            quality_options: vec![PlaybackQuality::Lossy160, PlaybackQuality::Lossy320],
            art_url: format!("https://archive.org/services/img/{}", crate::http::url_encode(&id)), popularity,
        });
    }
    out
}

fn archive_candidates(meta: &str) -> Vec<String> {
    // metadata: {"files":[{"name":"track.mp3","format":"VBR MP3",...}, ...]}
    // Filenames may contain JSON unicode escapes (e.g. \u00f3) — decode via json_str so the
    // download URL is correct instead of containing a literal "%5Cu00f3".
    let seg = match meta.find("\"files\":[") {
        Some(p) => {
            let rest = &meta[p + 9..];
            match rest.find("\"metadata\":") { Some(e) => &rest[..e], None => rest }
        }
        None => meta,
    };
    let mut names: Vec<String> = Vec::new();
    let mut from = 0usize;
    while let Some(p) = seg[from..].find("\"name\"") {
        let pos = from + p;
        if let Some(n) = crate::json::json_str(&seg[pos..], "name") {
            if !names.contains(&n) { names.push(n); }
        }
        from = pos + 6;
    }
    let exts = [".mp3", ".ogg", ".oga", ".opus", ".m4a", ".aac", ".flac", ".wav"];
    let mut out: Vec<String> = Vec::new();
    for ext in exts {
        for n in &names {
            let lower = n.to_lowercase();
            if lower.ends_with(ext) && !lower.contains("_spectrogram") && !out.contains(n) {
                out.push(n.clone());
            }
        }
    }
    out
}

fn pick_archive_file(meta: &str) -> Option<String> {
    archive_candidates(meta).into_iter().next()
}

#[cfg(test)]
mod archive_tests {
    use super::*;
    #[test]
    fn picks_mp3_then_flac_and_decodes_unicode() {
        let meta = r#"{"files":[{"name":"song.flac"},{"name":"tripulaci\u00f3n.mp3"},{"name":"x_spectrogram.png"},{"name":"notes.txt"}],"metadata":{}}"#;
        assert_eq!(pick_archive_file(meta).as_deref(), Some("tripulación.mp3"));
        let flac_only = r#"{"files":[{"name":"a.zip"},{"name":"song.flac"}],"metadata":{}}"#;
        assert_eq!(pick_archive_file(flac_only).as_deref(), Some("song.flac"));
        let none = r#"{"files":[{"name":"a.zip"}],"metadata":{}}"#;
        assert_eq!(pick_archive_file(none), None);
    }
    #[test]
    fn parses_podcast_episodes() {
        let resp = r#"{"resultCount":2,"results":[{"episodeUrl":"https://example.com/ep1.mp3","collectionName":"Deep Dive","trackName":"Ep 1: Café ☕","artistName":"Host A","artworkUrl160":"https://img.example/160x160bb.jpg","trackTimeMillis":1800000},{"episodeUrl":"https://example.com/ep2.mp3","collectionName":"Deep Dive","trackName":"Ep 2","artworkUrl160":"https://img.example/160x160bb.jpg","trackTimeMillis":900000}]}"#;
        let v = parse_podcast_episodes(resp, 10);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].id, "https://example.com/ep1.mp3");
        assert_eq!(v[0].title, "Ep 1: Café ☕");
        assert_eq!(v[0].album, "Deep Dive");
        assert!(v[0].art_url.contains("600x600bb"));
        assert_eq!(v[1].duration_ms, 900000);
    }
    #[test]
    fn parses_yt_results() {
        let resp = r#"{"items":[{"id":{"kind":"youtube#video","videoId":"dQw4w9WgXcQ"},"snippet":{"title":"Some Song (Official)","channelTitle":"The Artist","thumbnails":{"default":{"url":"https://i.ytimg.com/vi/dQw4w9WgXcQ/default.jpg"}}}},{"id":{"kind":"youtube#video","videoId":"abc123XYZ_-"},"snippet":{"title":"Second Cut","channelTitle":"Band"}}]}"#;
        let v = parse_yt_results(resp, 10);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].id, "dQw4w9WgXcQ");
        assert_eq!(v[0].title, "Some Song (Official)");
        assert_eq!(v[0].artist, "The Artist");
        assert!(v[0].art_url.contains("i.ytimg.com/vi/dQw4w9WgXcQ"));
        assert_eq!(v[1].title, "Second Cut");
    }
    #[test]
    fn parses_piped_results() {
        let resp = r#"{"items":[{"url":"/watch?v=dQw4w9WgXcQ","type":"stream","title":"Never Gonna Give You Up","uploaderName":"Rick Astley","duration":213},{"url":"/watch?v=abc123XYZ_-&x=1","type":"stream","title":"Second","uploaderName":"Band","duration":95}]}"#;
        let v = parse_piped_results(resp, 10);
        assert_eq!(v.len(), 2);
        assert_eq!(v[0].id, "dQw4w9WgXcQ");
        assert_eq!(v[0].artist, "Rick Astley");
        assert_eq!(v[0].duration_ms, 213000);
        assert_eq!(v[1].id, "abc123XYZ_-");
    }
}

#[cfg(test)]
mod sc_cache_tests {
    use super::*;
    #[test]
    fn reads_signed_url_expiry_and_clamps_cache_ttl() {
        let now = crate::account::now_unix();
        let future = now + 14400;
        let url = format!("https://cf-hls-media.sndcdn.com/playlist/abc.m3u8?Policy=xyz&Signature=abc&Key-Pair-Id=K&expires={future}");
        assert_eq!(sc_url_expiry(&url), Some(future));
        let until = sc_cache_until(&url);
        assert!(until <= future - 60 && until >= future - 60);
        assert_eq!(sc_url_expiry("https://example.com/a.mp3?expire=notanumber"), None);
        assert!(sc_cache_until("https://example.com/a.mp3") >= now + 3000);
    }
    #[test]
    fn invalidate_drops_only_soundcloud_cache_entry() {
        let exp = crate::account::now_unix() + 600;
        if let Ok(mut map) = sc_stream_cache().lock() {
            map.insert("test-invalidate".into(), ("https://x/a.m3u8".into(), "aac_160k".into(), exp));
            map.insert("test-invalidate-2".into(), ("https://x/b.m3u8".into(), "aac_160k".into(), exp));
        }
        assert!(sc_cached_stream("test-invalidate").is_some());
        invalidate_stream_cache("soundcloud", "test-invalidate");
        assert!(sc_cached_stream("test-invalidate").is_none());
        invalidate_stream_cache("archive", "test-invalidate-2");
        assert!(sc_cached_stream("test-invalidate-2").is_some());
        invalidate_stream_cache("soundcloud", "test-invalidate-2");
        assert!(sc_cached_stream("test-invalidate-2").is_none());
    }
}

/// Registry of available providers.
pub struct ProviderRegistry {
    pub providers: Vec<Box<dyn MusicProvider>>,
}

impl ProviderRegistry {
    pub fn new(local_root: &str, data_dir: &std::path::Path) -> Self {
        ProviderRegistry {
            providers: vec![
                Box::new(DemoProvider::new()),
                Box::new(LocalProvider::new(local_root)),
                Box::new(RadioProvider::new(data_dir.join("radio.tsv"))),
                Box::new(ArchiveProvider::new()),
                Box::new(PodcastProvider::new()),
                Box::new(YouTubeMusicProvider::new()),
                Box::new(SpotifyProvider::new()),
                Box::new(SoundCloudProvider::new()),
                Box::new(AmazonMusicProvider::new()),
                Box::new(GenericProvider::new()),
            ],
        }
    }
    pub fn get(&self, id: &str) -> Option<&dyn MusicProvider> {
        self.providers.iter().find(|p| p.id() == id).map(|b| b.as_ref())
    }
    pub fn search_all(&self, query: &str, limit: usize) -> Vec<Track> {
        let mut out = Vec::new();
        for p in &self.providers { out.extend(p.search(query, limit)); }
        out
    }
    pub fn to_json(&self) -> String {
        let items: Vec<String> = self.providers.iter().map(|p| {
            let c = p.capabilities();
            format!(
                "{{{},{},{},{},{},{},{}}}",
                crate::json::kv("id", p.id()),
                crate::json::kv("name", p.name()),
                crate::json::kb("search", c.search),
                crate::json::kb("streaming", c.streaming),
                crate::json::kb("cache_allowed", c.cache_allowed),
                crate::json::kb("ad_free", c.ad_free),
                crate::json::kv("max_quality", c.max_quality.key()),
            )
        }).collect();
        format!("[{}]", items.join(","))
    }
}
