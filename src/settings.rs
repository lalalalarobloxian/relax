//! Persisted settings (simple `key=value` lines; zero-dep). All customizable.

use crate::smartrank::Weights;
use std::path::{Path, PathBuf};

#[derive(Clone, Debug)]
pub struct Settings {
    pub theme: String,             // "light" | "dark" | "system"
    pub max_quality: bool,         // prefer highest available (Premium amplifies; can't exceed source)
    pub no_ad_mode: bool,          // honest ad-free mode (see adblock.rs honesty)
    pub auto_routing: bool,        // automatic cross-provider routing (Premium amplifies; free = manual)
    pub cache_enabled: bool,       // legal local cache (free)
    pub reduced_data: bool,        // reduced packet-loss / network usage
    pub network_mode: String,      // "auto" | "wifi-only" | "data-saver" | "offline"
    pub preferred_quality: String, // lossy96|lossy160|lossy320|lossless|hires
    pub onboarding_done: bool,
    pub premium: bool,             // $0.10 lifetime (our app); set after payment scaffold
    pub weights: Weights,
    pub local_music_dir: String,
    pub supabase_id: String,       // owner's Supabase Project ID/ref (the only setup value users' owner enters)
    pub supabase_url: String,      // derived from supabase_id (kept for compat): https://<id>.supabase.co
    pub supabase_anon_key: String, // owner-only: from RELAX_SUPABASE_ANON_KEY env (or legacy settings file); never shown in UI
    pub github_repo: String,       // owner/repo for GitHub-release self-update checks (Settings → Updates)
    pub discord_rpc: bool,         // publish Now Playing to the local Discord desktop app (opt-in)
    pub discord_client_id: String, // Discord application Client ID (owner's app, or env RELAX_DISCORD_CLIENT_ID)
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            theme: "light".into(),
            max_quality: false,
            no_ad_mode: false,
            auto_routing: false,
            cache_enabled: true,
            reduced_data: false,
            network_mode: "auto".into(),
            preferred_quality: "lossy320".into(),
            onboarding_done: false,
            premium: false,
            weights: Weights::default(),
            local_music_dir: "music".into(),
            supabase_id: String::new(),
            supabase_url: String::new(),
            supabase_anon_key: String::new(),
            github_repo: String::new(),
            discord_rpc: false,
            discord_client_id: String::new(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Settings {
        let mut s = Settings::default();
        if let Ok(text) = std::fs::read_to_string(path) {
            for line in text.lines() {
                let line = line.trim();
                if line.is_empty() || line.starts_with('#') { continue; }
                if let Some((k, v)) = line.split_once('=') { s.apply(k.trim(), v.trim()); }
            }
        }
        s
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() { std::fs::create_dir_all(parent)?; }
        std::fs::write(path, self.to_lines())
    }

    fn to_lines(&self) -> String {
        let w = &self.weights;
        format!(
            "theme={}\nmax_quality={}\nno_ad_mode={}\nauto_routing={}\ncache_enabled={}\nreduced_data={}\nnetwork_mode={}\npreferred_quality={}\nonboarding_done={}\npremium={}\nlocal_music_dir={}\nsupabase_id={}\nsupabase_url={}\nsupabase_anon_key={}\ngithub_repo={}\ndiscord_rpc={}\ndiscord_client_id={}\nw_recency={}\nw_frequency={}\nw_like={}\nw_skip={}\nw_artist_affinity={}\nw_genre_affinity={}\nw_time_of_day={}\nw_session_momentum={}\nw_no_ad_bonus={}\nw_quality_bonus={}\nw_diversity_penalty={}\nw_max_per_artist_window={}\nw_half_life_secs={}\n",
            self.theme, self.max_quality, self.no_ad_mode, self.auto_routing, self.cache_enabled, self.reduced_data,
            self.network_mode, self.preferred_quality, self.onboarding_done, self.premium, self.local_music_dir,
            self.supabase_id, self.supabase_url, self.supabase_anon_key, self.github_repo,
            self.discord_rpc, self.discord_client_id,
            w.recency, w.frequency, w.like, w.skip, w.artist_affinity, w.genre_affinity, w.time_of_day, w.session_momentum,
            w.no_ad_bonus, w.quality_bonus, w.diversity_penalty, w.max_per_artist_window, w.half_life_secs,
        )
    }

    fn apply(&mut self, k: &str, v: &str) {
        let b = |v: &str| v == "true" || v == "1";
        let f = |v: &str| v.parse::<f64>().unwrap_or(0.0);
        match k {
            "theme" => self.theme = v.into(),
            "max_quality" => self.max_quality = b(v),
            "no_ad_mode" => self.no_ad_mode = b(v),
            "auto_routing" => self.auto_routing = b(v),
            "cache_enabled" => self.cache_enabled = b(v),
            "reduced_data" => self.reduced_data = b(v),
            "network_mode" => self.network_mode = v.into(),
            "preferred_quality" => self.preferred_quality = v.into(),
            "onboarding_done" => self.onboarding_done = b(v),
            "premium" => self.premium = b(v),
            "local_music_dir" => self.local_music_dir = v.into(),
            "supabase_id" => self.supabase_id = v.into(),
            "supabase_url" => self.supabase_url = v.into(),
            "supabase_anon_key" => self.supabase_anon_key = v.into(),
            "github_repo" => self.github_repo = v.into(),
            "discord_rpc" => self.discord_rpc = b(v),
            "discord_client_id" => self.discord_client_id = v.trim().into(),
            "w_recency" => self.weights.recency = f(v),
            "w_frequency" => self.weights.frequency = f(v),
            "w_like" => self.weights.like = f(v),
            "w_skip" => self.weights.skip = f(v),
            "w_artist_affinity" => self.weights.artist_affinity = f(v),
            "w_genre_affinity" => self.weights.genre_affinity = f(v),
            "w_time_of_day" => self.weights.time_of_day = f(v),
            "w_session_momentum" => self.weights.session_momentum = f(v),
            "w_no_ad_bonus" => self.weights.no_ad_bonus = f(v),
            "w_quality_bonus" => self.weights.quality_bonus = f(v),
            "w_diversity_penalty" => self.weights.diversity_penalty = f(v),
            "w_max_per_artist_window" => self.weights.max_per_artist_window = v.parse().unwrap_or(2),
            "w_half_life_secs" => self.weights.half_life_secs = f(v),
            _ => {}
        }
    }

    pub fn to_json(&self) -> String {
        let w = &self.weights;
        let num = |k: &str, v: f64| format!("\"{k}\":{v}");
        let discord_id = std::env::var("RELAX_DISCORD_CLIENT_ID").ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| self.discord_client_id.clone());
        format!(
            "{{{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},{},\"weights\":{{{},{},{},{},{},{},{},{},{},{},{},{},{}}}}}",
            crate::json::kv("theme", &self.theme),
            crate::json::kb("max_quality", self.max_quality),
            crate::json::kb("no_ad_mode", self.no_ad_mode),
            crate::json::kb("auto_routing", self.auto_routing),
            crate::json::kb("cache_enabled", self.cache_enabled),
            crate::json::kb("reduced_data", self.reduced_data),
            crate::json::kv("network_mode", &self.network_mode),
            crate::json::kv("preferred_quality", &self.preferred_quality),
            crate::json::kb("onboarding_done", self.onboarding_done),
            crate::json::kb("premium", self.premium),
            crate::json::kv("local_music_dir", &self.local_music_dir),
            crate::json::kv("app", "Relax"),
            crate::json::kv("supabase_id", &self.supabase_id),
            crate::json::kv("supabase_url", &self.supabase_url),
            crate::json::kv("supabase_anon_key", &self.supabase_anon_key),
            crate::json::kv("github_repo", &self.github_repo),
            crate::json::kb("discord_rpc", self.discord_rpc),
            crate::json::kv("discord_client_id", &discord_id),
            crate::json::kb("discord_env_client_id", std::env::var("RELAX_DISCORD_CLIENT_ID").map(|v| !v.trim().is_empty()).unwrap_or(false)),
            crate::json::kv("share_base", &crate::share::share_base()),
            num("recency", w.recency), num("frequency", w.frequency), num("like", w.like), num("skip", w.skip),
            num("artist_affinity", w.artist_affinity), num("genre_affinity", w.genre_affinity),
            num("time_of_day", w.time_of_day), num("session_momentum", w.session_momentum),
            num("no_ad_bonus", w.no_ad_bonus), num("quality_bonus", w.quality_bonus),
            num("diversity_penalty", w.diversity_penalty),
            format!("\"max_per_artist_window\":{}", w.max_per_artist_window), num("half_life_secs", w.half_life_secs),
        )
    }
}

pub fn settings_path(data_dir: &Path) -> PathBuf { data_dir.join("settings.txt") }

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let dir = std::env::temp_dir().join("relax_settings_test");
        let _ = std::fs::create_dir_all(&dir);
        let p = settings_path(&dir);
        let mut s = Settings::default();
        s.theme = "dark".into();
        s.no_ad_mode = true;
        s.weights.like = 2.5;
        s.premium = true;
        s.save(&p).unwrap();
        let loaded = Settings::load(&p);
        assert_eq!(loaded.theme, "dark");
        assert!(loaded.no_ad_mode);
        assert!(loaded.premium);
        assert!((loaded.weights.like - 2.5).abs() < 1e-9);
    }
}
