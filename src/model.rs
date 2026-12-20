//! Core data model. Provider-agnostic.

use std::cmp::Ordering;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PlaybackQuality {
    Lossy96 = 0,
    Lossy160 = 1,
    Lossy320 = 2,
    Lossless = 3,
    HiRes = 4,
}

impl PlaybackQuality {
    pub fn label(self) -> &'static str {
        match self {
            PlaybackQuality::Lossy96 => "96 kbps",
            PlaybackQuality::Lossy160 => "160 kbps",
            PlaybackQuality::Lossy320 => "320 kbps",
            PlaybackQuality::Lossless => "Lossless (FLAC)",
            PlaybackQuality::HiRes => "Hi-Res",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            PlaybackQuality::Lossy96 => "lossy96",
            PlaybackQuality::Lossy160 => "lossy160",
            PlaybackQuality::Lossy320 => "lossy320",
            PlaybackQuality::Lossless => "lossless",
            PlaybackQuality::HiRes => "hires",
        }
    }
    pub fn from_key(s: &str) -> PlaybackQuality {
        match s {
            "lossy96" => PlaybackQuality::Lossy96,
            "lossy160" => PlaybackQuality::Lossy160,
            "lossy320" => PlaybackQuality::Lossy320,
            "lossless" => PlaybackQuality::Lossless,
            "hires" => PlaybackQuality::HiRes,
            _ => PlaybackQuality::Lossy320,
        }
    }
    /// Approx kbps for bandwidth accounting in our network layer (honest estimate).
    pub fn approx_kbps(self) -> u32 {
        match self {
            PlaybackQuality::Lossy96 => 96,
            PlaybackQuality::Lossy160 => 160,
            PlaybackQuality::Lossy320 => 320,
            PlaybackQuality::Lossless => 1000,
            PlaybackQuality::HiRes => 2500,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Track {
    pub id: String,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub genre: String,
    pub duration_ms: u64,
    pub isrc: String,        // International Standard Recording Code (may be empty)
    pub provider: String,    // provider id
    pub source: String,      // human label
    pub ad_free: bool,       // this source inserts no ads
    pub cache_allowed: bool, // source terms allow local caching
    pub quality_options: Vec<PlaybackQuality>,
    pub art_url: String,
    pub popularity: u64, // views/plays/downloads when the provider exposes it (0 = unknown)
}

impl Track {
    pub fn best_quality(&self) -> PlaybackQuality {
        self.quality_options.iter().copied().max().unwrap_or(PlaybackQuality::Lossy160)
    }
    /// Stable dedup key: ISRC if present else normalized title|artist.
    pub fn dedup_key(&self) -> String {
        if !self.isrc.trim().is_empty() {
            format!("isrc:{}", self.isrc.trim().to_uppercase())
        } else {
            format!("ta:{}|{}", norm(&self.title), norm(&self.artist))
        }
    }
    pub fn to_json(&self) -> String {
        let qs: Vec<String> = self.quality_options.iter().map(|q| format!("\"{}\"", q.key())).collect();
        let source_url = external_url(&self.provider, &self.id);
        let out = format!(
            "{{{},{},{},{},{},{},{},{},{},{},{},{},{},\"quality_options\":[{}],{},{}}}",
            crate::json::kv("id", &self.id),
            crate::json::kv("title", &self.title),
            crate::json::kv("artist", &self.artist),
            crate::json::kv("album", &self.album),
            crate::json::kv("genre", &self.genre),
            crate::json::kn("duration_ms", self.duration_ms as i64),
            crate::json::kv("isrc", &self.isrc),
            crate::json::kv("provider", &self.provider),
            crate::json::kv("source", &self.source),
            crate::json::kb("ad_free", self.ad_free),
            crate::json::kb("cache_allowed", self.cache_allowed),
            crate::json::kv("best_quality", self.best_quality().key()),
            qs.join(","),
            crate::json::kv("art_url", &self.art_url),
            crate::json::kv("source_url", &source_url),
            crate::json::kn("popularity", self.popularity as i64),
        );
        out
    }
    /// Public provider page for this track, when one exists. Empty for local/demo/radio.
    pub fn external_url(&self) -> String { external_url(&self.provider, &self.id) }
}

/// Map a track (provider, id) to the public page where the song lives.
/// Honest: local files, built-in demo tracks and live radio streams have no public page.
pub fn external_url(provider: &str, id: &str) -> String {
    let id = id.trim();
    if id.is_empty() { return String::new(); }
    let is_http = id.starts_with("https://") || id.starts_with("http://");
    match provider {
        "ytmusic" => {
            if is_http { id.to_string() }
            else { format!("https://music.youtube.com/watch?v={}", crate::json::url_encode(id)) }
        }
        "spotify" => {
            if is_http { return id.to_string(); }
            if let Some(rest) = id.strip_prefix("spotify:") {
                let mut it = rest.splitn(2, ':');
                if let (Some(kind), Some(sid)) = (it.next(), it.next()) {
                    if matches!(kind, "track" | "album" | "playlist" | "episode" | "artist") && !sid.is_empty() && sid.chars().all(|c| c.is_ascii_alphanumeric()) {
                        return format!("https://open.spotify.com/{kind}/{sid}");
                    }
                }
                return String::new();
            }
            if id.chars().all(|c| c.is_ascii_alphanumeric()) {
                format!("https://open.spotify.com/track/{id}")
            } else {
                String::new()
            }
        }
        "soundcloud" => {
            if is_http { return id.to_string(); }
            if id.chars().all(|c| c.is_ascii_digit()) {
                // Numeric SoundCloud IDs have no permalink without an API call; the official
                // widget URL is the stable public player for that track.
                format!("https://w.soundcloud.com/player/?url={}", crate::json::url_encode(&format!("https://api.soundcloud.com/tracks/{id}")))
            } else {
                String::new()
            }
        }
        "archive" => format!("https://archive.org/details/{}", crate::json::url_encode(id)),
        "podcast" => if is_http { id.to_string() } else { String::new() },
        _ => String::new(),
    }
}

/// Normalize for matching: lowercase, strip punctuation, collapse spaces, drop common noise.
pub fn norm(s: &str) -> String {
    let mut out = String::new();
    let mut last_space = false;
    for c in s.chars().flat_map(|c| c.to_lowercase()) {
        if c.is_alphanumeric() {
            out.push(c);
            last_space = false;
        } else if !last_space {
            out.push(' ');
            last_space = true;
        }
    }
    // drop common suffix noise
    let noise = [
        "feat", "ft", "featuring", "remastered", "remaster", "version", "edit", "mix", "live",
        "radio", "explicit", "clean", "original", "deluxe", "bonus", "track",
    ];
    let words: Vec<&str> = out.split_whitespace().filter(|w| !noise.contains(w)).collect();
    words.join(" ").trim().to_string()
}

/// String similarity in [0,1] using token Jaccard + prefix bonus (cheap, no deps).
pub fn similarity(a: &str, b: &str) -> f64 {
    let na = norm(a);
    let nb = norm(b);
    if na == nb {
        return 1.0;
    }
    if na.is_empty() || nb.is_empty() {
        return 0.0;
    }
    let sa: std::collections::BTreeSet<&str> = na.split_whitespace().collect();
    let sb: std::collections::BTreeSet<&str> = nb.split_whitespace().collect();
    let inter = sa.intersection(&sb).count() as f64;
    let union = sa.union(&sb).count() as f64;
    let jaccard = if union > 0.0 { inter / union } else { 0.0 };
    let lev = levenshtein_ratio(&na, &nb);
    0.5 * jaccard + 0.5 * lev
}

/// 1 - levenshtein/maxlen in [0,1].
pub fn levenshtein_ratio(a: &str, b: &str) -> f64 {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let maxlen = a.len().max(b.len());
    if maxlen == 0 {
        return 1.0;
    }
    let d = levenshtein(&a, &b);
    1.0 - (d as f64 / maxlen as f64)
}

fn levenshtein(a: &[char], b: &[char]) -> usize {
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for (i, &ca) in a.iter().enumerate() {
        cur[0] = i + 1;
        for (j, &cb) in b.iter().enumerate() {
            let cost = if ca == cb { 0 } else { 1 };
            cur[j + 1] = (prev[j + 1] + 1).min(cur[j] + 1).min(prev[j] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Compare two tracks for ordering helpers (not used heavily).
pub fn cmp_quality(a: &Track, b: &Track) -> Ordering {
    a.best_quality().cmp(&b.best_quality())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn norm_strips_noise() {
        assert_eq!(norm("Song Title (Remastered 2011)"), "song title 2011");
    }
    #[test]
    fn similarity_identical() {
        assert!(similarity("Bohemian Rhapsody", "bohemian rhapsody") > 0.99);
    }
    #[test]
    fn similarity_different() {
        assert!(similarity("Bohemian Rhapsody", "Stairway to Heaven") < 0.5);
    }
    #[test]
    fn external_urls_are_safe_and_provider_specific() {
        assert_eq!(external_url("ytmusic", "abc_123-XYZ"), "https://music.youtube.com/watch?v=abc_123-XYZ");
        assert_eq!(external_url("spotify", "4uLU6hMCjMI75M1A2tKUQC"), "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC");
        assert_eq!(external_url("spotify", "spotify:track:4uLU6hMCjMI75M1A2tKUQC"), "https://open.spotify.com/track/4uLU6hMCjMI75M1A2tKUQC");
        assert_eq!(external_url("spotify", "https://open.spotify.com/track/x"), "https://open.spotify.com/track/x");
        assert_eq!(external_url("soundcloud", "https://soundcloud.com/a/b"), "https://soundcloud.com/a/b");
        assert!(external_url("soundcloud", "12345").starts_with("https://w.soundcloud.com/player/?url="));
        assert_eq!(external_url("archive", "my item"), "https://archive.org/details/my%20item");
        assert_eq!(external_url("podcast", "https://example.com/ep.mp3"), "https://example.com/ep.mp3");
        assert_eq!(external_url("local", "C:/music/a.mp3"), "");
        assert_eq!(external_url("radio", "somafm-groove-salad"), "");
        assert_eq!(external_url("demo", "demo-1"), "");
        assert_eq!(external_url("ytmusic", "javascript:alert(1)"), "https://music.youtube.com/watch?v=javascript%3Aalert%281%29");
    }
}
