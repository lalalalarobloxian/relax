//! Share links for Relax tracks. Zero-crate: base64url + compact JSON payload in `?track=`.
//! A link is self-contained (provider, id, title, artist, art) so it can be rendered
//! even before any provider API is contacted. The app resolves and plays it.

use crate::json;
use crate::model::{PlaybackQuality, Track};

/// Default public landing page for shared links (the Relax marketing site).
pub const DEFAULT_SHARE_BASE: &str = "https://relax-tm.vercel.app/";

/// Base URL for share links. Override with RELAX_SHARE_BASE (e.g. a self-hosted site).
pub fn share_base() -> String {
    match std::env::var("RELAX_SHARE_BASE") {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => DEFAULT_SHARE_BASE.to_string(),
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// base64url without padding (URL-safe, compact).
pub fn b64url_encode(bytes: &[u8]) -> String {
    let mut out = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(B64[((n >> 18) & 63) as usize] as char);
        out.push(B64[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 { out.push(B64[((n >> 6) & 63) as usize] as char); }
        if chunk.len() > 2 { out.push(B64[(n & 63) as usize] as char); }
    }
    out
}

fn b64_val(c: u8) -> Option<u32> {
    match c {
        b'A'..=b'Z' => Some((c - b'A') as u32),
        b'a'..=b'z' => Some((c - b'a' + 26) as u32),
        b'0'..=b'9' => Some((c - b'0' + 52) as u32),
        b'-' | b'+' => Some(62),
        b'_' | b'/' => Some(63),
        _ => None,
    }
}

/// Decode base64url (padding optional, URL-safe or standard alphabet).
pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let clean: Vec<u8> = s.trim().bytes().filter(|b| *b != b'=' && !b.is_ascii_whitespace()).collect();
    if clean.len() % 4 == 1 { return None; }
    let mut out = Vec::with_capacity(clean.len() / 4 * 3 + 2);
    let mut i = 0;
    while i < clean.len() {
        let c0 = b64_val(clean[i])?;
        let c1 = if i + 1 < clean.len() { b64_val(clean[i + 1])? } else { 0 };
        let c2 = if i + 2 < clean.len() { b64_val(clean[i + 2])? } else { 0 };
        let c3 = if i + 3 < clean.len() { b64_val(clean[i + 3])? } else { 0 };
        let n = (c0 << 18) | (c1 << 12) | (c2 << 6) | c3;
        out.push(((n >> 16) & 0xff) as u8);
        if i + 2 < clean.len() { out.push(((n >> 8) & 0xff) as u8); }
        if i + 3 < clean.len() { out.push((n & 0xff) as u8); }
        i += 4;
    }
    Some(out)
}

fn clip(s: &str, max: usize) -> String {
    s.chars().take(max).collect()
}

fn json_bool(s: &str, key: &str) -> bool {
    let pat = format!("\"{key}\"");
    if let Some(p) = s.find(&pat) {
        let rest = s[p + pat.len()..].trim_start();
        if let Some(rest) = rest.strip_prefix(':') {
            return rest.trim_start().starts_with("true");
        }
    }
    false
}

/// Compact, self-contained track payload (JSON, then base64url for the URL).
pub fn payload_for(track: &Track) -> String {
    let json = format!(
        "{{{},{},{},{},{},{},{},{},{},{},{},{},{}}}",
        crate::json::kn("v", 1),
        crate::json::kv("provider", &track.provider),
        crate::json::kv("id", &track.id),
        crate::json::kv("title", &track.title),
        crate::json::kv("artist", &track.artist),
        crate::json::kv("album", &track.album),
        crate::json::kv("genre", &track.genre),
        crate::json::kv("source", &track.source),
        crate::json::kn("duration_ms", track.duration_ms as i64),
        crate::json::kb("ad_free", track.ad_free),
        crate::json::kb("cache_allowed", track.cache_allowed),
        crate::json::kv("isrc", &track.isrc),
        crate::json::kv("art_url", &track.art_url),
    );
    b64url_encode(json.as_bytes())
}

/// Parse a payload produced by `payload_for`. Returns None for malformed or unsafe data.
pub fn decode_payload(payload: &str) -> Option<Track> {
    let bytes = b64url_decode(payload)?;
    let body = String::from_utf8(bytes).ok()?;
    if !body.trim_start().starts_with('{') { return None; }
    let provider = clip(json::json_str(&body, "provider")?.trim(), 32).to_lowercase();
    let id = clip(&json::json_str(&body, "id").unwrap_or_default(), 2048);
    let title = clip(&json::json_str(&body, "title").unwrap_or_default(), 300);
    if provider.is_empty() || (id.trim().is_empty() && title.trim().is_empty()) { return None; }
    if !matches!(provider.as_str(), "ytmusic" | "spotify" | "soundcloud" | "archive" | "podcast" | "radio" | "local" | "demo" | "amazon" | "generic") {
        return None;
    }
    let artist = clip(&json::json_str(&body, "artist").unwrap_or_default(), 300);
    let album = clip(&json::json_str(&body, "album").unwrap_or_default(), 300);
    let genre = clip(&json::json_str(&body, "genre").unwrap_or_default(), 120);
    let source = clip(&json::json_str(&body, "source").unwrap_or_default(), 120);
    let isrc = clip(&json::json_str(&body, "isrc").unwrap_or_default(), 32);
    let mut art_url = clip(&json::json_str(&body, "art_url").unwrap_or_default(), 2048);
    if !(art_url.starts_with("https://") || art_url.starts_with("http://")) { art_url.clear(); }
    let duration_ms = json::json_num(&body, "duration_ms").unwrap_or(0.0).max(0.0).min(86_400_000.0) as u64;
    Some(Track {
        id,
        title,
        artist,
        album,
        genre,
        duration_ms,
        isrc,
        provider: provider.clone(),
        source: if source.is_empty() { provider } else { source },
        ad_free: json_bool(&body, "ad_free"),
        cache_allowed: json_bool(&body, "cache_allowed"),
        quality_options: vec![PlaybackQuality::Lossy160, PlaybackQuality::Lossy320],
        art_url,
        popularity: 0,
    })
}

/// Public Relax link for a track: `<share_base>?track=<payload>`.
pub fn share_url(track: &Track) -> String {
    let base = share_base();
    let sep = if base.contains('?') {
        if base.ends_with('?') || base.ends_with('&') { "" } else { "&" }
    } else {
        "?"
    };
    format!("{base}{sep}track={}", payload_for(track))
}

/// Extract the `track` payload from a Relax URL (query or hash) or a bare payload.
pub fn payload_from_url(url: &str) -> Option<String> {
    let (_, query) = url.split_once('?').unwrap_or(("", ""));
    let hash = url.split_once('#').map(|(_, h)| h).unwrap_or("");
    for part in [query, hash] {
        let part = part.split_once('?').map(|(_, q)| q).unwrap_or(part);
        for pair in part.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "track" && !v.is_empty() { return Some(v.to_string()); }
            }
        }
    }
    if !url.contains('/') && !url.contains('?') && !url.is_empty() { Some(url.to_string()) } else { None }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Track {
        Track {
            id: "dQw4w9WgXcQ".into(),
            title: "Café 😀 Song".into(),
            artist: "Artist".into(),
            album: "Album".into(),
            genre: "Pop".into(),
            duration_ms: 213000,
            isrc: String::new(),
            provider: "ytmusic".into(),
            source: "YouTube Music".into(),
            ad_free: false,
            cache_allowed: false,
            quality_options: vec![PlaybackQuality::Lossy320],
            art_url: "https://i.ytimg.com/vi/dQw4w9WgXcQ/hqdefault.jpg".into(),
            popularity: 0,
        }
    }

    #[test]
    fn b64_roundtrip() {
        for data in [b"".as_slice(), b"a", b"ab", b"abc", b"hello world!!", &[0u8, 255, 128, 1, 2]] {
            let enc = b64url_encode(data);
            assert!(!enc.contains('=') && !enc.contains('+') && !enc.contains('/'));
            assert_eq!(b64url_decode(&enc).unwrap(), data);
        }
    }

    #[test]
    fn payload_roundtrip() {
        let t = sample();
        let p = payload_for(&t);
        let back = decode_payload(&p).expect("decode");
        assert_eq!(back.id, t.id);
        assert_eq!(back.title, t.title);
        assert_eq!(back.artist, t.artist);
        assert_eq!(back.provider, t.provider);
        assert_eq!(back.art_url, t.art_url);
        assert_eq!(back.duration_ms, t.duration_ms);
        assert_eq!(back.source, t.source);
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_payload("").is_none());
        assert!(decode_payload("not base64!!!").is_none());
        let evil = b64url_encode(br#"{"provider":"javascript","id":"x","title":"y"}"#);
        assert!(decode_payload(&evil).is_none());
        let bad_art = b64url_encode(br#"{"provider":"ytmusic","id":"x","title":"y","art_url":"javascript:alert(1)"}"#);
        assert_eq!(decode_payload(&bad_art).unwrap().art_url, "");
    }

    #[test]
    fn extracts_payload_from_url() {
        let t = sample();
        let url = format!("https://relax-tm.vercel.app/?track={}", payload_for(&t));
        let p = payload_from_url(&url).expect("payload");
        assert_eq!(decode_payload(&p).unwrap().id, t.id);
        let hash = format!("http://127.0.0.1:8787/#track={}", payload_for(&t));
        assert_eq!(payload_from_url(&hash), Some(payload_for(&t)));
        assert_eq!(payload_from_url("https://relax-tm.vercel.app/"), None);
    }
}
