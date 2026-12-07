//! Storage base. Free + open source. Local-file default; open-source cloud adapters scaffolded.
//!
//! Recommendation: **PocketBase** (open-source, single binary, free, self-hosted, public REST
//! API, has its own auth + SQLite). Alternative: **Supabase** (open-source + free tier).
//! You do NOT need to provide anything; these are free. No paid proprietary DB required.
//!
//! Honesty: the cloud adapters here are scaffolds — not verified against a live instance in
//! this offline build. LocalFileStorage works now.

pub trait Storage {
    fn put(&mut self, collection: &str, key: &str, value: &str) -> Result<(), String>;
    fn get(&self, collection: &str, key: &str) -> Option<String>;
    fn list(&self, collection: &str) -> Vec<(String, String)>;
    fn delete(&mut self, collection: &str, key: &str) -> Result<(), String>;
}

// ---------- Local file storage (default, works offline) ----------

pub struct LocalFileStorage { root: std::path::PathBuf }

impl LocalFileStorage {
    pub fn new(root: impl Into<std::path::PathBuf>) -> Self { LocalFileStorage { root: root.into() } }
    fn col_dir(&self, collection: &str) -> std::path::PathBuf {
        let safe: String = collection.chars().map(|c| if c.is_alphanumeric() { c } else { '_' }).collect();
        self.root.join("storage").join(safe)
    }
    fn safe_key(key: &str) -> String { key.chars().map(|c| if c.is_alphanumeric()||c=='_'||c=='-' { c } else { '_' }).collect() }
}

impl Storage for LocalFileStorage {
    fn put(&mut self, collection: &str, key: &str, value: &str) -> Result<(), String> {
        let dir = self.col_dir(collection);
        std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        std::fs::write(dir.join(Self::safe_key(key)), value).map_err(|e| e.to_string())
    }
    fn get(&self, collection: &str, key: &str) -> Option<String> {
        std::fs::read_to_string(self.col_dir(collection).join(Self::safe_key(key))).ok()
    }
    fn list(&self, collection: &str) -> Vec<(String, String)> {
        let mut out = Vec::new();
        if let Ok(rd) = std::fs::read_dir(self.col_dir(collection)) {
            for e in rd.flatten() {
                if let (Some(name), Ok(val)) = (e.file_name().to_str().map(|s| s.to_string()), std::fs::read_to_string(e.path())) {
                    out.push((name, val));
                }
            }
        }
        out
    }
    fn delete(&mut self, collection: &str, key: &str) -> Result<(), String> {
        let p = self.col_dir(collection).join(Self::safe_key(key));
        if p.exists() { std::fs::remove_file(p).map_err(|e| e.to_string()) } else { Ok(()) }
    }
}

// ---------- PocketBase open-source adapter (scaffold; not verified offline) ----------

/// Point at a self-hosted PocketBase instance (free, open-source). Public REST API.
/// TODO(network): implement HTTP calls to {base}/api/collections/{collection}/records using your
/// PocketBase auth token. Scaffold returns honest NotConfigured-style errors until then.
pub struct PocketBaseStorage { pub base_url: String, pub token: String }

impl PocketBaseStorage {
    pub fn new(base_url: impl Into<String>, token: impl Into<String>) -> Self { PocketBaseStorage { base_url: base_url.into(), token: token.into() } }
    pub const SETUP_NOTE: &'static str =
        "Self-host PocketBase (free, open-source, single binary). Set base_url + auth token. See README.";
}

impl Storage for PocketBaseStorage {
    fn put(&mut self, _c: &str, _k: &str, _v: &str) -> Result<(), String> { Err("PocketBase adapter scaffold: not wired in offline build".into()) }
    fn get(&self, _c: &str, _k: &str) -> Option<String> { None }
    fn list(&self, _c: &str) -> Vec<(String, String)> { Vec::new() }
    fn delete(&mut self, _c: &str, _k: &str) -> Result<(), String> { Err("PocketBase adapter scaffold".into()) }
}

/// Honest storage recommendation string for UI/README.
pub const RECOMMENDATION: &str =
    "Free + open source: PocketBase (recommended, self-host, public REST API, own auth) or Supabase (free tier). \
     Relax uses local-file storage by default and needs no paid provider; you don't have to provide anything.";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_roundtrip() {
        let dir = std::env::temp_dir().join(format!("relax_storage_{}", crate::account::now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut s = LocalFileStorage::new(&dir);
        s.put("prefs", "theme", "dark").unwrap();
        assert_eq!(s.get("prefs", "theme").as_deref(), Some("dark"));
        assert_eq!(s.list("prefs").len(), 1);
        s.delete("prefs", "theme").unwrap();
        assert!(s.get("prefs", "theme").is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
