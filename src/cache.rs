//! Legal local cache + free offline download.
//!
//! Honesty: we only cache tracks whose source `cache_allowed` (owned/local/ad-free sources the
//! terms permit, or provider-granted offline). We do NOT rip/extract provider streams or enable
//! piracy. "Free download" = save a cached copy you're licensed to keep; it does NOT unlock
//! provider Premium-only offline. Cache is FREE in our app (not a Premium gate).

use std::path::{Path, PathBuf};

pub struct Cache { root: PathBuf }

impl Cache {
    pub fn new(root: impl Into<PathBuf>) -> Self { Cache { root: root.into() } }

    fn dir(&self) -> PathBuf { self.root.join("cache") }

    /// Cache key for a track. Simple, filesystem-safe.
    fn key(provider: &str, track_id: &str) -> String {
        let safe: String = format!("{provider}_{track_id}").chars().map(|c| if c.is_alphanumeric() || c=='_'||c=='-' { c } else { '_' }).collect();
        crate::sha256::sha256_hex(&safe)[..32].to_string() + "_" + &safe.chars().take(24).collect::<String>()
    }

    /// Store bytes for a track if `cache_allowed`. Returns Ok(false) if not allowed.
    pub fn store(&self, provider: &str, track_id: &str, data: &[u8], cache_allowed: bool) -> std::io::Result<bool> {
        if !cache_allowed { return Ok(false); }
        std::fs::create_dir_all(self.dir())?;
        std::fs::write(self.dir().join(Self::key(provider, track_id)), data)?;
        Ok(true)
    }

    pub fn load(&self, provider: &str, track_id: &str) -> Option<Vec<u8>> {
        std::fs::read(self.dir().join(Self::key(provider, track_id))).ok()
    }

    pub fn has(&self, provider: &str, track_id: &str) -> bool { self.dir().join(Self::key(provider, track_id)).exists() }

    pub fn clear(&self) -> std::io::Result<()> { if self.dir().exists() { std::fs::remove_dir_all(self.dir())?; } Ok(()) }

    /// Bytes used by cache on disk (honest reporting).
    pub fn used_bytes(&self) -> u64 {
        let mut total = 0;
        if let Ok(rd) = std::fs::read_dir(self.dir()) {
            for e in rd.flatten() { if let Ok(m) = e.metadata() { total += m.len(); } }
        }
        total
    }
}

/// Convenience: is caching permitted for this provider/track? (honest gate)
pub fn cache_permitted(cache_allowed_flag: bool) -> bool { cache_allowed_flag }

pub fn cache_dir(data_dir: &Path) -> PathBuf { data_dir.join("cache") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn store_load_and_gate() {
        let dir = std::env::temp_dir().join(format!("relax_cache_{}", crate::account::now_unix()));
        let _ = std::fs::remove_dir_all(&dir);
        let c = Cache::new(&dir);
        // not allowed
        assert_eq!(c.store("spotify", "x", b"data", false).unwrap(), false);
        assert!(c.load("spotify", "x").is_none());
        // allowed
        assert_eq!(c.store("local", "x", b"hello", true).unwrap(), true);
        assert_eq!(c.load("local", "x").unwrap(), b"hello");
        assert!(c.has("local", "x"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
