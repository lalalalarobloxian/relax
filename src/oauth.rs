//! Provider OAuth 2.0 setup: authorization-code flows (PKCE where required/supported),
//! local-only client credentials + token storage, and refresh-token handling.
//!
//! Honesty/security notes:
//! - Tokens and client secrets are stored ONLY under the Relax data dir (`secrets/oauth/`)
//!   on this device; they are never synced to the cloud account and never returned by the API.
//! - Spotify/SoundCloud use PKCE (S256). Google uses the confidential web-server flow
//!   (offline access -> refresh token). Amazon uses Login with Amazon (profile sign-in).
//! - OAuth sign-in does NOT bypass provider rules: Spotify still cannot stream raw audio via
//!   the Web API, YouTube playback stays on the official embed, SoundCloud streams depend on
//!   track permissions, and Amazon Music has no public catalog/playback API for third-party
//!   players (LWA only proves the Amazon account sign-in).

use crate::json;
use crate::sha256::{constant_time_eq, sha256};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Debug, Default)]
pub struct TokenSet {
    pub access_token: String,
    pub refresh_token: String,
    pub expires_at: i64,
    pub scope: String,
    pub token_type: String,
}

#[derive(Clone, Debug, Default)]
pub struct ClientConfig {
    pub client_id: String,
    pub client_secret: String,
    pub api_key: String,
    pub redirect_uri: String,
}

#[derive(Clone, Debug)]
struct Pending {
    state: String,
    verifier: String,
    created: i64,
}

static RAND_COUNTER: AtomicU64 = AtomicU64::new(0);
const OAUTH_PROVIDERS: [&str; 4] = ["spotify", "soundcloud", "ytmusic", "amazon"];

pub fn normalize_provider(raw: &str) -> Option<&'static str> {
    let key: String = raw.trim().to_lowercase().chars().filter(|c| c.is_ascii_alphanumeric()).collect();
    match key.as_str() {
        "spotify" => Some("spotify"),
        "soundcloud" | "sc" => Some("soundcloud"),
        "ytmusic" | "youtube" | "youtubemusic" | "google" | "yt" => Some("ytmusic"),
        "amazon" | "amazonmusic" | "lwa" => Some("amazon"),
        _ => None,
    }
}

fn safe_key(raw: &str) -> String {
    let mut out = String::new();
    for c in raw.trim().to_lowercase().chars() {
        if c.is_ascii_alphanumeric() || c == '-' || c == '_' { out.push(c); }
        if out.len() >= 40 { break; }
    }
    let out = out.trim_matches('-').to_string();
    if out.is_empty() { "provider".into() } else { out }
}

fn provider_key(provider: &str) -> String {
    normalize_provider(provider).map(|s| s.to_string()).unwrap_or_else(|| safe_key(provider))
}

pub fn display_name(provider: &str) -> String {
    match normalize_provider(provider) {
        Some("spotify") => "Spotify".into(),
        Some("soundcloud") => "SoundCloud".into(),
        Some("ytmusic") => "YouTube Music".into(),
        Some("amazon") => "Amazon".into(),
        _ => {
            let p = provider.trim();
            if p.is_empty() { "Provider".into() } else { p.to_string() }
        }
    }
}

pub fn login_supported(provider: &str) -> bool { normalize_provider(provider).is_some() }
pub fn needs_pkce(provider: &str) -> bool { matches!(normalize_provider(provider), Some("spotify") | Some("soundcloud") | Some("ytmusic")) }

// ── One-click login for end users ──────────────────────────────────────────────
// Register each provider's developer app ONCE (owner task, see Settings → Connections
// setup steps for the exact redirect URIs) and paste its Client ID here. Spotify and
// Google use PKCE, so a Client ID alone is enough for the click-Login-and-approve flow
// (no secret needed, nothing sensitive to leak). SoundCloud OAuth 2.1 requires its
// Client Secret at token exchange — do NOT commit a real secret to a public repo;
// supply it via env (SOUNDCLOUD_CLIENT_SECRET) or the in-app saved config instead.
// Amazon Login with Amazon likewise expects the owner's security-profile secret via
// env/saved config. Empty = users see the one-time setup panel instead.
const DEFAULT_SPOTIFY_CLIENT_ID: &str = "";
const DEFAULT_GOOGLE_CLIENT_ID: &str = "";
const DEFAULT_SOUNDCLOUD_CLIENT_ID: &str = "";
const DEFAULT_AMAZON_CLIENT_ID: &str = "";

fn default_client_id(provider: &str) -> &'static str {
    match provider {
        "spotify" => DEFAULT_SPOTIFY_CLIENT_ID,
        "ytmusic" => DEFAULT_GOOGLE_CLIENT_ID,
        "soundcloud" => DEFAULT_SOUNDCLOUD_CLIENT_ID,
        "amazon" => DEFAULT_AMAZON_CLIENT_ID,
        _ => "",
    }
}

pub fn scopes(provider: &str) -> &'static str {
    match normalize_provider(provider) {
        Some("spotify") => "user-read-private user-read-email user-library-read user-top-read user-read-recently-played playlist-read-private playlist-read-collaborative",
        Some("ytmusic") => "https://www.googleapis.com/auth/youtube.readonly",
        Some("amazon") => "profile",
        _ => "",
    }
}

pub fn data_dir() -> PathBuf {
    if let Ok(v) = std::env::var("RELAX_DATA") {
        if !v.trim().is_empty() { return PathBuf::from(v); }
    }
    if let Ok(la) = std::env::var("LOCALAPPDATA") {
        if !la.trim().is_empty() { return PathBuf::from(la).join("Relax"); }
    }
    if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
        if !xdg.trim().is_empty() { return PathBuf::from(xdg).join("relax"); }
    }
    PathBuf::from("data")
}

fn server_port() -> u16 {
    std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(8787)
}

fn oauth_dir(data_dir: &Path) -> PathBuf { data_dir.join("secrets").join("oauth") }
fn config_path(provider: &str) -> PathBuf { oauth_dir(&data_dir()).join(format!("{}.config.json", provider_key(provider))) }
fn token_path(provider: &str) -> PathBuf { oauth_dir(&data_dir()).join(format!("{}.token.json", provider_key(provider))) }
fn pending_path(provider: &str) -> PathBuf { oauth_dir(&data_dir()).join(format!("{}.pending.json", provider_key(provider))) }

fn env_first(names: &[&str]) -> String {
    for n in names {
        if let Ok(v) = std::env::var(n) {
            let v = v.trim().to_string();
            if !v.is_empty() { return v; }
        }
    }
    String::new()
}

fn env_set_any(names: &[&str]) -> bool { !env_first(names).is_empty() }

fn set_env_if_unset(names: &[&str], value: &str) {
    if value.trim().is_empty() || env_set_any(names) { return; }
    if let Some(first) = names.first() { std::env::set_var(first, value); }
}

fn client_id_env_names(provider: &str) -> Vec<&'static str> {
    match provider {
        "spotify" => vec!["SPOTIFY_CLIENT_ID"],
        "soundcloud" => vec!["SOUNDCLOUD_CLIENT_ID"],
        "ytmusic" => vec!["GOOGLE_CLIENT_ID", "YOUTUBE_CLIENT_ID", "YT_CLIENT_ID"],
        "amazon" => vec!["AMAZON_CLIENT_ID", "LWA_CLIENT_ID"],
        _ => vec![],
    }
}

fn client_secret_env_names(provider: &str) -> Vec<&'static str> {
    match provider {
        "spotify" => vec!["SPOTIFY_CLIENT_SECRET"],
        "soundcloud" => vec!["SOUNDCLOUD_CLIENT_SECRET"],
        "ytmusic" => vec!["GOOGLE_CLIENT_SECRET", "YOUTUBE_CLIENT_SECRET", "YT_CLIENT_SECRET"],
        "amazon" => vec!["AMAZON_CLIENT_SECRET", "LWA_CLIENT_SECRET"],
        _ => vec![],
    }
}

fn api_key_env_names(provider: &str) -> Vec<&'static str> {
    match provider {
        "ytmusic" => vec!["YOUTUBE_API_KEY", "GOOGLE_API_KEY"],
        "soundcloud" => vec!["SOUNDCLOUD_API_KEY"],
        "spotify" => vec![],
        "amazon" => vec![],
        _ => vec![],
    }
}

fn redirect_env_names(provider: &str) -> Vec<String> {
    match provider {
        "spotify" => vec!["SPOTIFY_REDIRECT_URI".into()],
        "soundcloud" => vec!["SOUNDCLOUD_REDIRECT_URI".into()],
        "ytmusic" => vec!["GOOGLE_REDIRECT_URI".into(), "YOUTUBE_REDIRECT_URI".into(), "YT_REDIRECT_URI".into()],
        "amazon" => vec!["AMAZON_REDIRECT_URI".into(), "LWA_REDIRECT_URI".into()],
        _ => vec![],
    }
}

fn token_env_names(provider: &str) -> (&'static str, &'static str, &'static str) {
    match provider {
        "spotify" => ("SPOTIFY_TOKEN", "SPOTIFY_REFRESH_TOKEN", "SPOTIFY_TOKEN_EXPIRES"),
        "soundcloud" => ("SOUNDCLOUD_TOKEN", "SOUNDCLOUD_REFRESH_TOKEN", "SOUNDCLOUD_TOKEN_EXPIRES"),
        "ytmusic" => ("YOUTUBE_ACCESS_TOKEN", "YOUTUBE_REFRESH_TOKEN", "YOUTUBE_TOKEN_EXPIRES"),
        "amazon" => ("AMAZON_ACCESS_TOKEN", "AMAZON_REFRESH_TOKEN", "AMAZON_TOKEN_EXPIRES"),
        _ => ("", "", ""),
    }
}

fn app_token_env_names(provider: &str) -> (String, String) {
    let prefix = match provider {
        "spotify" => "SPOTIFY",
        "soundcloud" => "SOUNDCLOUD",
        "ytmusic" => "YOUTUBE",
        "amazon" => "AMAZON",
        _ => "PROVIDER",
    };
    (format!("__RELAX_{prefix}_APP_TOKEN"), format!("__RELAX_{prefix}_APP_TOKEN_EXPIRES"))
}

pub fn redirect_uri(provider: &str) -> String {
    let p = provider_key(provider);
    let redirect_owned = redirect_env_names(&p);
    let redirect_names: Vec<&str> = redirect_owned.iter().map(|s| s.as_str()).collect();
    let exact = env_first(&redirect_names);
    if !exact.is_empty() { return exact; }
    let cfg = load_config_file(&p);
    if !cfg.redirect_uri.trim().is_empty() { return cfg.redirect_uri.trim().to_string(); }
    for base_var in ["RELAX_OAUTH_REDIRECT_BASE", "RELAX_PUBLIC_BASE"] {
        if let Ok(base) = std::env::var(base_var) {
            let b = base.trim().trim_end_matches('/');
            if !b.is_empty() { return format!("{b}/oauth/callback/{p}"); }
        }
    }
    format!("http://127.0.0.1:{}/oauth/callback/{}", server_port(), p)
}

fn load_config_file(provider: &str) -> ClientConfig {
    let text = std::fs::read_to_string(config_path(provider)).unwrap_or_default();
    ClientConfig {
        client_id: json::json_str(&text, "client_id").unwrap_or_default(),
        client_secret: json::json_str(&text, "client_secret").unwrap_or_default(),
        api_key: json::json_str(&text, "api_key").unwrap_or_default(),
        redirect_uri: json::json_str(&text, "redirect_uri").unwrap_or_default(),
    }
}

pub fn client_config(provider: &str) -> ClientConfig {
    let p = provider_key(provider);
    let mut cfg = load_config_file(&p);
    let id_names = client_id_env_names(&p);
    let v = env_first(&id_names);
    if !v.is_empty() { cfg.client_id = v; }
    let secret_names = client_secret_env_names(&p);
    let v = env_first(&secret_names);
    if !v.is_empty() { cfg.client_secret = v; }
    let key_names = api_key_env_names(&p);
    let v = env_first(&key_names);
    if !v.is_empty() { cfg.api_key = v; }
    if cfg.client_id.trim().is_empty() {
        let baked = default_client_id(&p);
        if !baked.is_empty() { cfg.client_id = baked.to_string(); }
    }
    if cfg.client_secret.trim().is_empty() {
        // Build-time baked secrets (owner builds the distributed exe with these env vars set;
        // never commit real values to a public repo). Spotify/Google PKCE don't need them.
        let baked_secret = match p.as_str() {
            "spotify" => option_env!("RELAX_SPOTIFY_CLIENT_SECRET").unwrap_or(""),
            "soundcloud" => option_env!("RELAX_SOUNDCLOUD_CLIENT_SECRET").unwrap_or(""),
            "ytmusic" => option_env!("RELAX_GOOGLE_CLIENT_SECRET").unwrap_or(""),
            "amazon" => option_env!("RELAX_AMAZON_CLIENT_SECRET").unwrap_or(""),
            _ => "",
        };
        if !baked_secret.is_empty() { cfg.client_secret = baked_secret.to_string(); }
    }
    cfg
}

fn set_config_env(provider: &str, cfg: &ClientConfig) {
    let p = provider_key(provider);
    if !cfg.client_id.trim().is_empty() {
        for n in client_id_env_names(&p) { std::env::set_var(n, cfg.client_id.trim()); }
    }
    if !cfg.client_secret.trim().is_empty() {
        for n in client_secret_env_names(&p) { std::env::set_var(n, cfg.client_secret.trim()); }
    }
    if !cfg.api_key.trim().is_empty() {
        for n in api_key_env_names(&p) { std::env::set_var(n, cfg.api_key.trim()); }
    }
    if !cfg.redirect_uri.trim().is_empty() {
        for n in redirect_env_names(&p) { std::env::set_var(n, cfg.redirect_uri.trim()); }
    }
}

/// Save (merge) local-only client credentials. Empty input fields keep previously saved values,
/// so clicking "Login" after keys were saved never wipes the secret. Returns the merged config.
pub fn save_client_config(provider: &str, input: &ClientConfig) -> Result<ClientConfig, String> {
    let p = normalize_provider(provider).ok_or_else(|| format!("OAuth setup is not available for '{provider}'"))?;
    let mut merged = load_config_file(p);
    if !input.client_id.trim().is_empty() { merged.client_id = input.client_id.trim().to_string(); }
    if !input.client_secret.trim().is_empty() { merged.client_secret = input.client_secret.trim().to_string(); }
    if !input.api_key.trim().is_empty() { merged.api_key = input.api_key.trim().to_string(); }
    if !input.redirect_uri.trim().is_empty() { merged.redirect_uri = input.redirect_uri.trim().to_string(); }
    if merged.client_id.is_empty() && merged.client_secret.is_empty() && merged.api_key.is_empty() && merged.redirect_uri.is_empty() {
        return Ok(client_config(p));
    }
    let dir = oauth_dir(&data_dir());
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create OAuth folder: {e}"))?;
    let body = format!(
        "{{{},{},{},{},{}}}",
        json::kv("provider", p),
        json::kv("client_id", &merged.client_id),
        json::kv("client_secret", &merged.client_secret),
        json::kv("api_key", &merged.api_key),
        json::kv("redirect_uri", &merged.redirect_uri)
    );
    std::fs::write(config_path(p), body).map_err(|e| format!("could not save OAuth config (is antivirus blocking the Relax folder?): {e}"))?;
    set_config_env(p, &merged);
    Ok(client_config(p))
}

pub fn has_client_id(provider: &str) -> bool { !client_config(provider).client_id.trim().is_empty() }
pub fn has_client_secret(provider: &str) -> bool { !client_config(provider).client_secret.trim().is_empty() }
pub fn has_api_key(provider: &str) -> bool { !client_config(provider).api_key.trim().is_empty() }
pub fn has_client_credentials(provider: &str) -> bool {
    let c = client_config(provider);
    !c.client_id.trim().is_empty() && !c.client_secret.trim().is_empty()
}

/// At startup: bring saved OAuth client configs + user tokens into this process's env.
/// Explicit environment variables win over saved files.
pub fn load_local_oauth(data_dir: &Path) {
    let _ = data_dir;
    for p in OAUTH_PROVIDERS {
        let cfg = load_config_file(p);
        set_env_if_unset(&client_id_env_names(p), &cfg.client_id);
        set_env_if_unset(&client_secret_env_names(p), &cfg.client_secret);
        set_env_if_unset(&api_key_env_names(p), &cfg.api_key);
        let rn = redirect_env_names(p);
        let rn_refs: Vec<&str> = rn.iter().map(|s| s.as_str()).collect();
        set_env_if_unset(&rn_refs, &cfg.redirect_uri);
        let tok = load_token_file(p);
        let (a, r, e) = token_env_names(p);
        set_env_if_unset(&[a], &tok.access_token);
        set_env_if_unset(&[r], &tok.refresh_token);
        if tok.expires_at > 0 { set_env_if_unset(&[e], &tok.expires_at.to_string()); }
    }
}

fn load_token_file(provider: &str) -> TokenSet {
    let text = std::fs::read_to_string(token_path(provider)).unwrap_or_default();
    TokenSet {
        access_token: json::json_str(&text, "access_token").unwrap_or_default(),
        refresh_token: json::json_str(&text, "refresh_token").unwrap_or_default(),
        expires_at: json::json_num(&text, "expires_at").map(|v| v as i64).unwrap_or(0),
        scope: json::json_str(&text, "scope").unwrap_or_default(),
        token_type: json::json_str(&text, "token_type").unwrap_or_default(),
    }
}

fn set_token_env(provider: &str, tok: &TokenSet) {
    let (a, r, e) = token_env_names(provider);
    if a.is_empty() { return; }
    if !tok.access_token.is_empty() { std::env::set_var(a, &tok.access_token); }
    if !tok.refresh_token.is_empty() { std::env::set_var(r, &tok.refresh_token); }
    if tok.expires_at > 0 { std::env::set_var(e, tok.expires_at.to_string()); }
}

fn clear_token_env(provider: &str) {
    let (a, r, e) = token_env_names(provider);
    if !a.is_empty() { std::env::remove_var(a); }
    if !r.is_empty() { std::env::remove_var(r); }
    if !e.is_empty() { std::env::remove_var(e); }
}

pub fn save_tokens(provider: &str, tok: &TokenSet) -> Result<(), String> {
    let p = provider_key(provider);
    let dir = oauth_dir(&data_dir());
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create OAuth folder: {e}"))?;
    let body = format!(
        "{{{},{},{},{},{},{}}}",
        json::kv("provider", &p),
        json::kv("access_token", &tok.access_token),
        json::kv("refresh_token", &tok.refresh_token),
        json::kn("expires_at", tok.expires_at),
        json::kv("scope", &tok.scope),
        json::kv("token_type", &tok.token_type)
    );
    std::fs::write(token_path(&p), body).map_err(|e| format!("could not save {p} token (is antivirus blocking the Relax folder?): {e}"))?;
    set_token_env(&p, tok);
    Ok(())
}

/// User OAuth token from env or the local token file (env wins, matching explicit config).
pub fn stored_token(provider: &str) -> TokenSet {
    let p = provider_key(provider);
    let mut tok = load_token_file(&p);
    let (a, r, e) = token_env_names(&p);
    if !a.is_empty() {
        let v = env_first(&vec![a]);
        if !v.is_empty() { tok.access_token = v; }
        let v = env_first(&vec![r]);
        if !v.is_empty() { tok.refresh_token = v; }
        let v = env_first(&vec![e]);
        if let Ok(parsed) = v.parse::<i64>() { if parsed > 0 { tok.expires_at = parsed; } }
    }
    tok
}

pub fn has_user_token(provider: &str) -> bool {
    let t = stored_token(provider);
    !t.access_token.trim().is_empty() || !t.refresh_token.trim().is_empty()
}

pub fn token_expires_at(provider: &str) -> i64 { stored_token(provider).expires_at }

/// Already-valid user access token WITHOUT triggering a network refresh (hot paths like
/// playback headers must never stall on a refresh round-trip).
pub fn valid_user_token(provider: &str) -> Option<String> {
    let p = normalize_provider(provider)?;
    let tok = stored_token(p);
    if !tok.access_token.trim().is_empty() && !is_expired(&tok) {
        Some(tok.access_token)
    } else {
        None
    }
}

fn is_expired(tok: &TokenSet) -> bool {
    tok.expires_at > 0 && tok.expires_at <= crate::account::now_unix() + 30
}

fn cached_app_token(provider: &str) -> Option<String> {
    let (token_var, exp_var) = app_token_env_names(&provider_key(provider));
    let tok = env_first(&vec![token_var.as_str()]);
    if tok.is_empty() { return None; }
    let exp: i64 = env_first(&vec![exp_var.as_str()]).parse().unwrap_or(0);
    if exp > 0 && exp <= crate::account::now_unix() + 30 { return None; }
    Some(tok)
}

fn cache_app_token(provider: &str, tok: &TokenSet) {
    let (token_var, exp_var) = app_token_env_names(&provider_key(provider));
    if !tok.access_token.is_empty() { std::env::set_var(&token_var, &tok.access_token); }
    if tok.expires_at > 0 { std::env::set_var(&exp_var, tok.expires_at.to_string()); }
}

fn rand_u64() -> u64 {
    let c = RAND_COUNTER.fetch_add(0x9E37_79B9_7F4A_7C15, Ordering::Relaxed);
    let pid = std::process::id() as u64;
    RandomState::new().build_hasher().finish() ^ c ^ (pid << 32) ^ (pid.rotate_left(17))
}

pub fn random_hex(nbytes: usize) -> String {
    let mut bytes: Vec<u8> = Vec::with_capacity(nbytes);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut round = 0u32;
    while bytes.len() < nbytes {
        let mut x = rand_u64() ^ ((t as u64).rotate_left((round * 13 % 64) as u32)) ^ ((t >> 64) as u64).rotate_left((round * 7 % 64) as u32);
        round += 1;
        for _ in 0..8 {
            x = x.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ x.rotate_right(29);
            bytes.push((x & 0xff) as u8);
            if bytes.len() >= nbytes { break; }
        }
    }
    bytes.truncate(nbytes);
    crate::sha256::to_hex(&bytes)
}

fn base64url(data: &[u8]) -> String {
    crate::http::base64(data).replace('+', "-").replace('/', "_").trim_end_matches('=').to_string()
}

pub fn pkce_challenge(verifier: &str) -> String {
    base64url(&sha256(verifier.as_bytes()))
}

fn save_pending(provider: &str, state: &str, verifier: &str) -> Result<(), String> {
    let dir = oauth_dir(&data_dir());
    std::fs::create_dir_all(&dir).map_err(|e| format!("could not create OAuth folder: {e}"))?;
    let body = format!(
        "{{{},{},{}}}",
        json::kv("state", state),
        json::kv("verifier", verifier),
        json::kn("created", crate::account::now_unix())
    );
    std::fs::write(pending_path(provider), body).map_err(|e| format!("could not save login session: {e}"))
}

fn take_pending(provider: &str) -> Option<Pending> {
    let path = pending_path(provider);
    let text = std::fs::read_to_string(&path).ok()?;
    let _ = std::fs::remove_file(&path);
    let created = json::json_num(&text, "created").map(|v| v as i64).unwrap_or(0);
    if created == 0 || crate::account::now_unix() - created > 900 { return None; }
    Some(Pending {
        state: json::json_str(&text, "state").unwrap_or_default(),
        verifier: json::json_str(&text, "verifier").unwrap_or_default(),
        created,
    })
}

fn form_body(pairs: &[(String, String)]) -> String {
    pairs
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(k, v)| format!("{}={}", crate::http::url_encode(k), crate::http::url_encode(v)))
        .collect::<Vec<_>>()
        .join("&")
}

fn query_string(pairs: &[(String, String)]) -> String { form_body(pairs) }

/// Start a login: save a pending state (+ PKCE verifier) and return the provider authorization URL.
pub fn begin_login(provider: &str) -> Result<(String, String), String> {
    let p = normalize_provider(provider).ok_or_else(|| format!("OAuth login is not available for '{provider}'"))?;
    let cfg = client_config(p);
    let redirect = redirect_uri(p);
    if cfg.client_id.trim().is_empty() {
        return Err(format!(
            "One-time setup needed first (2 minutes): open the {} developer page, create a free app, add this exact redirect URI: {} — then copy your Client ID{} into the boxes above, press Save keys, and press Login again. After that one-time setup, login is just: click Login → approve → done.",
            display_name(p), redirect, if p == "spotify" || p == "ytmusic" { " (Client Secret only if your app gave you one)" } else { " + Client Secret" }
        ));
    }
    let state = random_hex(16);
    let verifier = if needs_pkce(p) { random_hex(32) } else { String::new() };
    save_pending(p, &state, &verifier)?;
    let mut params: Vec<(String, String)> = Vec::new();
    let push = |params: &mut Vec<(String, String)>, k: &str, v: &str| params.push((k.to_string(), v.to_string()));
    let base = match p {
        "spotify" => {
            push(&mut params, "response_type", "code");
            push(&mut params, "client_id", cfg.client_id.trim());
            push(&mut params, "redirect_uri", &redirect);
            push(&mut params, "scope", scopes(p));
            push(&mut params, "state", &state);
            push(&mut params, "code_challenge", &pkce_challenge(&verifier));
            push(&mut params, "code_challenge_method", "S256");
            push(&mut params, "show_dialog", "false");
            "https://accounts.spotify.com/authorize"
        }
        "soundcloud" => {
            push(&mut params, "client_id", cfg.client_id.trim());
            push(&mut params, "redirect_uri", &redirect);
            push(&mut params, "response_type", "code");
            push(&mut params, "code_challenge", &pkce_challenge(&verifier));
            push(&mut params, "code_challenge_method", "S256");
            push(&mut params, "state", &state);
            "https://secure.soundcloud.com/authorize"
        }
        "ytmusic" => {
            push(&mut params, "client_id", cfg.client_id.trim());
            push(&mut params, "redirect_uri", &redirect);
            push(&mut params, "response_type", "code");
            push(&mut params, "scope", scopes(p));
            push(&mut params, "access_type", "offline");
            push(&mut params, "prompt", "consent");
            push(&mut params, "include_granted_scopes", "true");
            push(&mut params, "code_challenge", &pkce_challenge(&verifier));
            push(&mut params, "code_challenge_method", "S256");
            push(&mut params, "state", &state);
            "https://accounts.google.com/o/oauth2/v2/auth"
        }
        "amazon" => {
            push(&mut params, "client_id", cfg.client_id.trim());
            push(&mut params, "scope", scopes(p));
            push(&mut params, "response_type", "code");
            push(&mut params, "redirect_uri", &redirect);
            push(&mut params, "state", &state);
            "https://www.amazon.com/ap/oa"
        }
        _ => return Err(format!("OAuth login is not available for '{provider}'")),
    };
    Ok((format!("{base}?{}", query_string(&params)), redirect))
}

fn parse_token_response(resp: &str, fallback_refresh: &str) -> Result<TokenSet, String> {
    let access = json::json_str(resp, "access_token").unwrap_or_default();
    if access.trim().is_empty() {
        let detail = json::json_str(resp, "error_description")
            .or_else(|| json::json_str(resp, "error"))
            .or_else(|| json::json_str(resp, "message"))
            .unwrap_or_else(|| resp.chars().take(180).collect::<String>());
        return Err(format!("token endpoint returned no access_token: {}", detail.trim()));
    }
    let expires_in = json::json_num(resp, "expires_in").map(|v| v as i64).unwrap_or(0);
    let expires_at = if expires_in > 0 { crate::account::now_unix() + expires_in } else { 0 };
    let mut refresh = json::json_str(resp, "refresh_token").unwrap_or_default();
    if refresh.trim().is_empty() { refresh = fallback_refresh.to_string(); }
    Ok(TokenSet {
        access_token: access,
        refresh_token: refresh,
        expires_at,
        scope: json::json_str(resp, "scope").unwrap_or_default(),
        token_type: json::json_str(resp, "token_type").unwrap_or_default(),
    })
}

fn post_token(url: &str, headers: &[(String, String)], body: &str, provider: &str) -> Result<String, String> {
    crate::http::curl_post(url, headers, body, "application/x-www-form-urlencoded")
        .map_err(|e| format!("{} token request failed (network/curl): {e}", display_name(provider)))
}

fn basic_header(cfg: &ClientConfig) -> Vec<(String, String)> {
    vec![("Authorization".into(), format!("Basic {}", crate::http::base64(format!("{}:{}", cfg.client_id.trim(), cfg.client_secret.trim()).as_bytes())))]
}

fn exchange_code(provider: &str, code: &str, redirect: &str, verifier: &str) -> Result<TokenSet, String> {
    let p = normalize_provider(provider).ok_or_else(|| format!("unsupported provider '{provider}'"))?;
    let cfg = client_config(p);
    let (url, headers, pairs): (&str, Vec<(String, String)>, Vec<(String, String)>) = match p {
        "spotify" => {
            let mut pairs = vec![
                ("grant_type".into(), "authorization_code".into()),
                ("code".into(), code.to_string()),
                ("redirect_uri".into(), redirect.to_string()),
                ("code_verifier".into(), verifier.to_string()),
            ];
            let headers = if cfg.client_secret.trim().is_empty() {
                let _ = &mut pairs;
                pairs.push(("client_id".into(), cfg.client_id.trim().to_string()));
                Vec::new()
            } else {
                basic_header(&cfg)
            };
            ("https://accounts.spotify.com/api/token", headers, pairs)
        }
        "soundcloud" => (
            "https://secure.soundcloud.com/oauth/token",
            vec![("Accept".into(), "application/json; charset=utf-8".into())],
            vec![
                ("grant_type".into(), "authorization_code".into()),
                ("client_id".into(), cfg.client_id.trim().to_string()),
                ("client_secret".into(), cfg.client_secret.trim().to_string()),
                ("redirect_uri".into(), redirect.to_string()),
                ("code_verifier".into(), verifier.to_string()),
                ("code".into(), code.to_string()),
            ],
        ),
        "ytmusic" => (
            "https://oauth2.googleapis.com/token",
            Vec::new(),
            vec![
                ("grant_type".into(), "authorization_code".into()),
                ("code".into(), code.to_string()),
                ("redirect_uri".into(), redirect.to_string()),
                ("client_id".into(), cfg.client_id.trim().to_string()),
                ("client_secret".into(), cfg.client_secret.trim().to_string()),
                ("code_verifier".into(), verifier.to_string()),
            ],
        ),
        "amazon" => (
            "https://api.amazon.com/auth/o2/token",
            Vec::new(),
            vec![
                ("grant_type".into(), "authorization_code".into()),
                ("code".into(), code.to_string()),
                ("redirect_uri".into(), redirect.to_string()),
                ("client_id".into(), cfg.client_id.trim().to_string()),
                ("client_secret".into(), cfg.client_secret.trim().to_string()),
            ],
        ),
        _ => return Err(format!("unsupported provider '{provider}'")),
    };
    let resp = post_token(url, &headers, &form_body(&pairs), p)?;
    let tok = parse_token_response(&resp, "")?;
    save_tokens(p, &tok)?;
    Ok(tok)
}

/// Finish a login from the provider callback (code + state). `redirect_override` is used only by the
/// manual "paste the callback URL" fallback; normally the registered redirect URI is reused exactly.
pub fn complete_login(provider: &str, code: &str, state: &str, redirect_override: Option<&str>) -> Result<TokenSet, String> {
    let p = normalize_provider(provider).ok_or_else(|| format!("OAuth login is not available for '{provider}'"))?;
    let code = code.trim();
    if code.is_empty() { return Err("missing authorization code. Press Login and approve sign-in first.".into()); }
    let redirect = redirect_override
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.trim().to_string())
        .unwrap_or_else(|| redirect_uri(p));
    match take_pending(p) {
        Some(pd) => {
            if state.trim().is_empty() || !constant_time_eq(state.trim().as_bytes(), pd.state.as_bytes()) {
                return Err("state mismatch (login session does not match). Start Login again, then paste the FULL callback URL from your browser address bar.".into());
            }
            exchange_code(p, code, &redirect, &pd.verifier)
        }
        None => {
            if needs_pkce(p) {
                Err(format!("{} login session expired (15 min). Press Login again and approve sign-in.", display_name(p)))
            } else {
                exchange_code(p, code, &redirect, "")
            }
        }
    }
}

pub fn refresh_user_token(provider: &str) -> Result<TokenSet, String> {
    let p = normalize_provider(provider).ok_or_else(|| format!("unsupported provider '{provider}'"))?;
    let stored = stored_token(p);
    let old_refresh = stored.refresh_token.clone();
    if old_refresh.trim().is_empty() {
        return Err(format!("{} is not signed in. Press Login {} and approve sign-in first.", display_name(p), display_name(p)));
    }
    let cfg = client_config(p);
    let (url, headers, pairs): (&str, Vec<(String, String)>, Vec<(String, String)>) = match p {
        "spotify" => {
            let mut pairs = vec![
                ("grant_type".into(), "refresh_token".into()),
                ("refresh_token".into(), old_refresh.clone()),
            ];
            let headers = if cfg.client_secret.trim().is_empty() {
                pairs.push(("client_id".into(), cfg.client_id.trim().to_string()));
                Vec::new()
            } else {
                basic_header(&cfg)
            };
            ("https://accounts.spotify.com/api/token", headers, pairs)
        }
        "soundcloud" => (
            "https://secure.soundcloud.com/oauth/token",
            vec![("Accept".into(), "application/json; charset=utf-8".into())],
            vec![
                ("grant_type".into(), "refresh_token".into()),
                ("client_id".into(), cfg.client_id.trim().to_string()),
                ("client_secret".into(), cfg.client_secret.trim().to_string()),
                ("refresh_token".into(), old_refresh.clone()),
            ],
        ),
        "ytmusic" => (
            "https://oauth2.googleapis.com/token",
            Vec::new(),
            vec![
                ("grant_type".into(), "refresh_token".into()),
                ("refresh_token".into(), old_refresh.clone()),
                ("client_id".into(), cfg.client_id.trim().to_string()),
                ("client_secret".into(), cfg.client_secret.trim().to_string()),
            ],
        ),
        "amazon" => (
            "https://api.amazon.com/auth/o2/token",
            Vec::new(),
            vec![
                ("grant_type".into(), "refresh_token".into()),
                ("refresh_token".into(), old_refresh.clone()),
                ("client_id".into(), cfg.client_id.trim().to_string()),
                ("client_secret".into(), cfg.client_secret.trim().to_string()),
            ],
        ),
        _ => return Err(format!("unsupported provider '{provider}'")),
    };
    let resp = post_token(url, &headers, &form_body(&pairs), p)?;
    let tok = parse_token_response(&resp, &old_refresh)?;
    save_tokens(p, &tok)?;
    Ok(tok)
}

/// Valid user access token, refreshing automatically when expired.
pub fn user_access_token(provider: &str) -> Result<String, String> {
    let p = normalize_provider(provider).ok_or_else(|| format!("unsupported provider '{provider}'"))?;
    let stored = stored_token(p);
    if !stored.access_token.trim().is_empty() && !is_expired(&stored) {
        return Ok(stored.access_token);
    }
    if !stored.refresh_token.trim().is_empty() {
        let tok = refresh_user_token(p)?;
        return Ok(tok.access_token);
    }
    if !stored.access_token.trim().is_empty() {
        return Err(format!("{} token expired. Press Login {} again to sign in.", display_name(p), display_name(p)));
    }
    Err(format!("{} not signed in. Save your app keys, then press Login {}.", display_name(p), display_name(p)))
}

fn client_credentials_token(provider: &str) -> Result<TokenSet, String> {
    let p = normalize_provider(provider).ok_or_else(|| format!("unsupported provider '{provider}'"))?;
    let cfg = client_config(p);
    let (url, headers) = match p {
        "spotify" => ("https://accounts.spotify.com/api/token", basic_header(&cfg)),
        "soundcloud" => {
            let mut h = basic_header(&cfg);
            h.push(("Accept".into(), "application/json; charset=utf-8".into()));
            ("https://secure.soundcloud.com/oauth/token", h)
        }
        _ => return Err(format!("{} does not use client-credentials tokens", display_name(p))),
    };
    let body = form_body(&[("grant_type".into(), "client_credentials".into())]);
    let resp = post_token(url, &headers, &body, p)?;
    let tok = parse_token_response(&resp, "")?;
    cache_app_token(p, &tok);
    Ok(tok)
}

/// Spotify search token: signed-in user token when available, otherwise an app-only
/// client-credentials token (search only; it is NOT treated as a user login).
pub fn spotify_access_token() -> Result<String, String> {
    if let Ok(t) = user_access_token("spotify") { return Ok(t); }
    if let Some(t) = cached_app_token("spotify") { return Ok(t); }
    if has_client_credentials("spotify") {
        let tok = client_credentials_token("spotify")?;
        return Ok(tok.access_token);
    }
    if env_set_any(&["SPOTIFY_TOKEN"]) { return Ok(env_first(&["SPOTIFY_TOKEN"])); }
    Err("Spotify not connected. Paste your Spotify Client ID + Secret, press Save, then Login with Spotify (search also works with app credentials alone).".into())
}

/// SoundCloud token: signed-in user token when available, otherwise an app-only
/// client-credentials token (public search/playback; cached in-process to respect rate limits).
pub fn soundcloud_access_token() -> Result<String, String> {
    if let Ok(t) = user_access_token("soundcloud") { return Ok(t); }
    if let Some(t) = cached_app_token("soundcloud") { return Ok(t); }
    if has_client_credentials("soundcloud") {
        let tok = client_credentials_token("soundcloud")?;
        return Ok(tok.access_token);
    }
    if env_set_any(&["SOUNDCLOUD_TOKEN"]) { return Ok(env_first(&["SOUNDCLOUD_TOKEN"])); }
    Err("SoundCloud not connected. Paste your SoundCloud Client ID + Secret, press Save, then Login with SoundCloud.".into())
}

/// Best-effort provider-side revoke/disconnect, then delete the local token.
pub fn disconnect(provider: &str) -> Result<(), String> {
    let p = provider_key(provider);
    if let Some(norm) = normalize_provider(&p) {
        let stored = stored_token(norm);
        let cfg = client_config(norm);
        let access = stored.access_token.trim().to_string();
        if !access.is_empty() {
            match norm {
                "spotify" => {
                    let mut pairs = vec![("token".into(), access.clone())];
                    let headers = if cfg.client_secret.trim().is_empty() {
                        pairs.push(("client_id".into(), cfg.client_id.trim().to_string()));
                        Vec::new()
                    } else {
                        basic_header(&cfg)
                    };
                    let _ = crate::http::curl_post("https://accounts.spotify.com/api/revoke", &headers, &form_body(&pairs), "application/x-www-form-urlencoded");
                }
                "ytmusic" => {
                    let body = form_body(&[("token".into(), access.clone())]);
                    let _ = crate::http::curl_post("https://oauth2.googleapis.com/revoke", &[], &body, "application/x-www-form-urlencoded");
                }
                "soundcloud" => {
                    let headers = vec![("Authorization".into(), format!("OAuth {access}")), ("Accept".into(), "application/json; charset=utf-8".into())];
                    let _ = crate::http::curl_post("https://api.soundcloud.com/disconnect", &headers, "", "application/x-www-form-urlencoded");
                }
                "amazon" => {
                    let body = form_body(&[("token".into(), access.clone())]);
                    let _ = crate::http::curl_post("https://api.amazon.com/auth/o2/revoke", &[], &body, "application/x-www-form-urlencoded");
                }
                _ => {}
            }
        }
        let _ = std::fs::remove_file(token_path(norm));
        let _ = std::fs::remove_file(pending_path(norm));
        clear_token_env(norm);
    }
    Ok(())
}

/// Friendly name of the OS default browser for https links (Windows URL association).
/// Sign-in always opens there via the shell handler — never an embedded WebView (Google blocks those).
pub fn default_browser_name() -> String {
    static CACHE: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CACHE.get_or_init(|| {
        if cfg!(target_os = "windows") {
            if let Ok(out) = std::process::Command::new("reg")
                .args(["query", r"HKCU\Software\Microsoft\Windows\Shell\Associations\UrlAssociations\https\UserChoice", "/v", "ProgId"])
                .output()
            {
                let text = String::from_utf8_lossy(&out.stdout);
                for line in text.lines() {
                    if line.contains("ProgId") {
                        if let Some(pos) = line.rfind("REG_SZ") {
                            let progid = line[pos + 6..].trim();
                            return match progid {
                                "ChromeHTML" => "Google Chrome".into(),
                                "MSEdgeHTM" => "Microsoft Edge".into(),
                                "FirefoxURL" => "Mozilla Firefox".into(),
                                "BraveHTML" => "Brave".into(),
                                "OperaHTML" | "OperaGXHTML" => "Opera GX".into(),
                                "VivaldiHTML" => "Vivaldi".into(),
                                _ if progid.contains("Chrome") => "Google Chrome".into(),
                                _ if progid.contains("Edge") => "Microsoft Edge".into(),
                                _ if progid.contains("Firefox") => "Mozilla Firefox".into(),
                                _ if progid.contains("Opera") => "Opera".into(),
                                _ if !progid.is_empty() => progid.trim_end_matches("HTML").trim_end_matches("URL").to_string(),
                                _ => "your default browser".into(),
                            };
                        }
                    }
                }
            }
        }
        "your default browser".into()
    }).clone()
}

fn oauth_note(provider: &str) -> &'static str {
    match normalize_provider(provider) {
        Some("spotify") => "OAuth login stores a refresh token locally so search/library scopes keep working. Spotify still cannot stream raw audio through the Web API — playback uses official embeds/the Web Playback SDK with your Premium.",
        Some("soundcloud") => "OAuth login (PKCE) stores a locally refreshed token. Search uses Authorization: OAuth; streaming still depends on each track's SoundCloud permissions.",
        Some("ytmusic") => "Google OAuth (offline) stores a refresh token locally for YouTube Data API search. Playback stays on YouTube's official embed; no downloads.",
        Some("amazon") => "Login with Amazon proves your Amazon account sign-in locally. Amazon Music has no public catalog/playback API for third-party players, so music search/playback stays restricted.",
        _ => "OAuth setup is available for Spotify, SoundCloud, YouTube Music (Google), and Amazon.",
    }
}

/// JSON fields describing OAuth readiness for one provider (no secrets, no tokens).
pub fn status_fields(provider: &str) -> String {
    let p = provider_key(provider);
    let supported = normalize_provider(&p).is_some();
    let cfg = client_config(&p);
    let stored = stored_token(&p);
    let connected = supported && (!stored.access_token.trim().is_empty() || !stored.refresh_token.trim().is_empty());
    let expired = connected && !stored.access_token.trim().is_empty() && is_expired(&stored);
    format!(
        "{},{},{},{},{},{},{},{},{},{}",
        json::kb("oauth_login", supported),
        json::kb("oauth_connected", connected),
        json::kb("oauth_token_expired", expired),
        json::kn("oauth_expires_at", stored.expires_at),
        json::kb("has_client_id", supported && !cfg.client_id.trim().is_empty()),
        json::kb("has_client_secret", supported && !cfg.client_secret.trim().is_empty()),
        json::kb("has_api_key", supported && !cfg.api_key.trim().is_empty()),
        json::kv("redirect_uri", &redirect_uri(&p)),
        json::kv("default_browser", &default_browser_name()),
        json::kv("oauth_note", oauth_note(&p))
    )
}

pub fn status_json(provider: &str) -> String {
    let p = provider_key(provider);
    format!(
        "{{{},{},{}}}",
        json::kv("provider", &p),
        json::kv("name", &display_name(&p)),
        status_fields(&p)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_aliases() {
        assert_eq!(normalize_provider("YouTube Music"), Some("ytmusic"));
        assert_eq!(normalize_provider("google"), Some("ytmusic"));
        assert_eq!(normalize_provider("amazon-music"), Some("amazon"));
        assert_eq!(normalize_provider("sc"), Some("soundcloud"));
        assert_eq!(normalize_provider("unknown"), None);
    }

    #[test]
    fn pkce_rfc7636_vector() {
        assert_eq!(
            pkce_challenge("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk"),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn redirect_uri_uses_base_env() {
        std::env::set_var("RELAX_OAUTH_REDIRECT_BASE", "http://127.0.0.1:8787/");
        let uri = redirect_uri("spotify");
        std::env::remove_var("RELAX_OAUTH_REDIRECT_BASE");
        assert_eq!(uri, "http://127.0.0.1:8787/oauth/callback/spotify");
    }

    #[test]
    fn parses_token_response_and_keeps_refresh() {
        let resp = r#"{"access_token":"abc","token_type":"Bearer","expires_in":3600,"scope":"x"}"#;
        let tok = parse_token_response(resp, "old-refresh").unwrap();
        assert_eq!(tok.access_token, "abc");
        assert_eq!(tok.refresh_token, "old-refresh");
        assert!(tok.expires_at > crate::account::now_unix());
    }

    #[test]
    fn form_body_skips_empty_values() {
        let body = form_body(&[("a".into(), "1".into()), ("b".into(), "".into()), ("c".into(), "x y".into())]);
        assert_eq!(body, "a=1&c=x%20y");
    }
}
