//! Local-only account: username + password, salted SHA-256, no plaintext, constant-time compare.
//! Honest scope: LOCAL account on this device. For multi-device cloud auth use open-source
//! PocketBase/Supabase auth (see storage.rs). Salted SHA-256 is simple; for production consider
//! a memory-hard KDF (argon2/scrypt). We never store the raw password.

use crate::json;
use crate::sha256::{constant_time_eq, sha256_hex};
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Account {
    pub username: String,
    pub display_name: String,
    pub premium: bool,         // $0.10 lifetime Premium (our app); not provider premium
    pub created_unix: i64,
    pub theme: String,
    pub onboarding_done: bool,
    salt_hex: String,
    hash_hex: String,
}

pub fn register(dir: &Path, username: &str, password: &str, display_name: &str) -> Result<Account, String> {
    let username = sanitize_username(username)?;
    if password.len() < 4 { return Err("password must be at least 4 characters".into()); }
    let path = user_path(dir, &username);
    if path.exists() { return Err("username already exists".into()); }
    std::fs::create_dir_all(user_dir(dir)).map_err(|e| e.to_string())?;
    let salt = random_salt_hex(16);
    let hash = sha256_hex(&format!("{salt}:{password}"));
    let acc = Account {
        username: username.clone(),
        display_name: if display_name.is_empty() { username.clone() } else { display_name.to_string() },
        premium: false,
        created_unix: now_unix(),
        theme: "light".into(),
        onboarding_done: false,
        salt_hex: salt,
        hash_hex: hash,
    };
    save(dir, &acc)?;
    Ok(acc)
}

pub fn login(dir: &Path, username: &str, password: &str) -> Result<Account, String> {
    let username = sanitize_username(username)?;
    let path = user_path(dir, &username);
    let acc = load_path(&path).ok_or("no such user")?;
    let candidate = sha256_hex(&format!("{}:{}", acc.salt_hex, password));
    if !constant_time_eq(candidate.as_bytes(), acc.hash_hex.as_bytes()) { return Err("wrong password".into()); }
    Ok(acc)
}

pub fn set_premium(dir: &Path, username: &str, premium: bool) -> Result<Account, String> {
    let mut acc = login_dir(dir, username)?;
    acc.premium = premium;
    save(dir, &acc)?;
    Ok(acc)
}

pub fn login_dir(dir: &Path, username: &str) -> Result<Account, String> {
    let username = sanitize_username(username)?;
    load_path(&user_path(dir, &username)).ok_or_else(|| "no such user".to_string())
}

pub fn update_basic(dir: &Path, username: &str, display_name: Option<&str>, theme: Option<&str>, onboarding_done: Option<bool>) -> Result<Account, String> {
    let mut acc = login_dir(dir, username)?;
    if let Some(d) = display_name { acc.display_name = d.to_string(); }
    if let Some(t) = theme { acc.theme = t.to_string(); }
    if let Some(o) = onboarding_done { acc.onboarding_done = o; }
    save(dir, &acc)?;
    Ok(acc)
}

fn sanitize_username(u: &str) -> Result<String, String> {
    let u = u.trim();
    if u.is_empty() { return Err("username required".into()); }
    if u.len() > 64 { return Err("username too long".into()); }
    if !u.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-' || c == '.') {
        return Err("username may contain letters, numbers, _ - . only".into());
    }
    Ok(u.to_string())
}

fn save(dir: &Path, acc: &Account) -> Result<(), String> {
    let body = format!(
        "{{\n  {},\n  {},\n  {},\n  {},\n  {},\n  {},\n  {},\n  \"salt_hex\":\"{}\",\n  \"hash_hex\":\"{}\"\n}}\n",
        json::kv("username", &acc.username),
        json::kv("display_name", &acc.display_name),
        json::kb("premium", acc.premium),
        json::kn("created_unix", acc.created_unix),
        json::kv("theme", &acc.theme),
        json::kb("onboarding_done", acc.onboarding_done),
        json::kv("kdf", "salted-sha256"),
        acc.salt_hex, acc.hash_hex,
    );
    std::fs::write(user_path(dir, &acc.username), body).map_err(|e| e.to_string())
}

fn load_path(path: &Path) -> Option<Account> {
    let s = std::fs::read_to_string(path).ok()?;
    // minimal field extraction (we wrote this file ourselves)
    let username = extract(&s, "username")?;
    let display_name = extract(&s, "display_name").unwrap_or_else(|| username.clone());
    let premium = extract_bool(&s, "premium");
    let created_unix = extract_i64(&s, "created_unix").unwrap_or(0);
    let theme = extract(&s, "theme").unwrap_or_else(|| "light".into());
    let onboarding_done = extract_bool(&s, "onboarding_done");
    let salt_hex = extract_raw(&s, "salt_hex")?;
    let hash_hex = extract_raw(&s, "hash_hex")?;
    Some(Account { username, display_name, premium, created_unix, theme, onboarding_done, salt_hex, hash_hex })
}

fn extract(s: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":\"");
    let start = s.find(&pat)? + pat.len();
    let rest = &s[start..];
    let end = rest.find('"')?;
    Some(json_unescape(&rest[..end]))
}

fn extract_raw(s: &str, key: &str) -> Option<String> {
    let pat = format!("\"{key}\":\"");
    let start = s.find(&pat)? + pat.len();
    let rest = &s[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_bool(s: &str, key: &str) -> bool {
    let pat = format!("\"{key}\":");
    match s.find(&pat) {
        Some(i) => s[i + pat.len()..].trim_start().starts_with("true"),
        None => false,
    }
}

fn extract_i64(s: &str, key: &str) -> Option<i64> {
    let pat = format!("\"{key}\":");
    let i = s.find(&pat)? + pat.len();
    let rest = s[i..].trim_start();
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '-').collect();
    num.parse().ok()
}

fn json_unescape(s: &str) -> String {
    // our writer escapes minimally; handle the common cases
    s.replace("\\\"", "\"").replace("\\\\", "\\").replace("\\n", "\n")
}

fn user_dir(dir: &Path) -> PathBuf { dir.join("users") }
fn user_path(dir: &Path, username: &str) -> PathBuf { user_dir(dir).join(format!("{username}.json")) }

fn random_salt_hex(nbytes: usize) -> String {
    let mut bytes = Vec::with_capacity(nbytes);
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    while bytes.len() < nbytes {
        let r = rand_u64() ^ (t as u64).wrapping_mul(0x9E3779B97F4A7C15);
        bytes.extend_from_slice(&r.to_le_bytes());
    }
    bytes.truncate(nbytes);
    crate::sha256::to_hex(&bytes)
}

fn rand_u64() -> u64 {
    // std RandomState is randomly seeded per instance by the OS; no external crate needed.
    RandomState::new().build_hasher().finish()
}

pub fn now_unix() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

pub fn public_json(acc: &Account) -> String {
    format!(
        "{{{},{},{},{},{},{}}}",
        json::kv("username", &acc.username),
        json::kv("display_name", &acc.display_name),
        json::kb("premium", acc.premium),
        json::kn("created_unix", acc.created_unix),
        json::kv("theme", &acc.theme),
        json::kb("onboarding_done", acc.onboarding_done),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn register_and_login() {
        let dir = std::env::temp_dir().join(format!("relax_test_{}", now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        let acc = register(&dir, "testuser", "secret123", "Test").expect("register");
        assert!(!acc.premium);
        // no plaintext stored
        let raw = std::fs::read_to_string(user_path(&dir, "testuser")).unwrap();
        assert!(!raw.contains("secret123"));
        // correct password
        assert!(login(&dir, "testuser", "secret123").is_ok());
        // wrong password
        assert!(login(&dir, "testuser", "wrong").is_err());
        // premium toggle persists
        let p = set_premium(&dir, "testuser", true).expect("premium");
        assert!(p.premium);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn bad_username_rejected() {
        let dir = std::env::temp_dir().join("relax_test_bad");
        assert!(register(&dir, "../evil", "secret123", "").is_err());
    }
}
