//! SmartRank — Relax's custom recommendation algorithm (pure Rust, explainable, customizable).
//!
//! Honest scope: a transparent local scoring model over YOUR listening history + the catalog
//! available from connected providers. It is NOT trained on other users, NOT a black box,
//! and NOT a promise of any particular accuracy. Every recommendation returns `reasons`.
//!
//! score = recency*w1 + frequency*w2 + like*w3 - skip*w4 + artist_aff*w5 + genre_aff*w6
//!         + time_of_day*w7 + session_momentum*w8  (+ no-ad/quality bonus when enabled)
//! then diversity re-ranking + cross-provider dedup.

use crate::model::{similarity, Track};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action { Play, Complete, Like, Queue, Skip }

#[derive(Clone, Debug)]
pub struct HistoryEntry {
    pub track: Track,
    pub action: Action,
    pub at_unix: i64,
}

/// Fully customizable weights — exposed in Settings.
#[derive(Clone, Copy, Debug)]
pub struct Weights {
    pub recency: f64,
    pub frequency: f64,
    pub like: f64,
    pub skip: f64,
    pub artist_affinity: f64,
    pub genre_affinity: f64,
    pub time_of_day: f64,
    pub session_momentum: f64,
    pub no_ad_bonus: f64,      // Premium ad-free routing nudge
    pub quality_bonus: f64,    // prefer higher-quality sources
    pub diversity_penalty: f64,// re-rank to avoid artist clumping
    pub max_per_artist_window: usize,
    pub half_life_secs: f64,   // recency decay
}

impl Default for Weights {
    fn default() -> Self {
        Weights {
            recency: 1.0,
            frequency: 0.6,
            like: 1.5,
            skip: 1.2,
            artist_affinity: 1.0,
            genre_affinity: 0.7,
            time_of_day: 0.5,
            session_momentum: 0.8,
            no_ad_bonus: 0.6,
            quality_bonus: 0.3,
            diversity_penalty: 0.8,
            max_per_artist_window: 2,
            half_life_secs: 60.0 * 60.0 * 24.0 * 7.0, // 1 week
        }
    }
}

#[derive(Clone, Debug)]
pub struct RankedTrack {
    pub track: Track,
    pub score: f64,
    pub reasons: Vec<String>,
    pub source_pick: Option<String>, // chosen provider for cross-provider routing
}

struct Affinity { artist: f64, genre: f64 }

pub fn recommend(
    candidates: &[Track],
    history: &[HistoryEntry],
    now_unix: i64,
    limit: usize,
    weights: &Weights,
    no_ad_only: bool,
    auto_routing: bool,
    registry_search: &dyn Fn(&str, usize) -> Vec<Track>, // find same track on other providers
) -> Vec<RankedTrack> {
    recommend_with_knowledge_and_quiz(candidates, history, now_unix, limit, weights, no_ad_only, auto_routing, registry_search, &HashMap::new(), &[])
}

/// Like `recommend`, plus open-data genre knowledge (e.g. MusicBrainz tags per artist):
/// an artist you love lends affinity to the genres they belong to, even on tracks whose
/// own genre field is empty.
pub fn recommend_with_knowledge(
    candidates: &[Track],
    history: &[HistoryEntry],
    now_unix: i64,
    limit: usize,
    weights: &Weights,
    no_ad_only: bool,
    auto_routing: bool,
    registry_search: &dyn Fn(&str, usize) -> Vec<Track>,
    artist_genres: &HashMap<String, Vec<String>>,
) -> Vec<RankedTrack> {
    recommend_with_knowledge_and_quiz(candidates, history, now_unix, limit, weights, no_ad_only, auto_routing, registry_search, artist_genres, &[])
}

/// Full form: knowledge genres plus the user's taste-quiz genre picks (strong priors
/// even with little/no listening history yet).
#[allow(clippy::too_many_arguments)]
pub fn recommend_with_knowledge_and_quiz(
    candidates: &[Track],
    history: &[HistoryEntry],
    now_unix: i64,
    limit: usize,
    weights: &Weights,
    no_ad_only: bool,
    auto_routing: bool,
    registry_search: &dyn Fn(&str, usize) -> Vec<Track>,
    artist_genres: &HashMap<String, Vec<String>>,
    quiz_genres: &[String],
) -> Vec<RankedTrack> {
    let hour = ((now_unix.rem_euclid(86400)) / 3600) as i32;
    let mut affinity = build_affinity(history);
    // Fold open-data artist genres into genre affinity (liked artist -> their genres).
    for (artist, genres) in artist_genres {
        let aw = affinity.get(&artist.to_lowercase()).copied().unwrap_or(0.0);
        if aw > 0.05 {
            for g in genres {
                *affinity.entry(g.to_lowercase()).or_insert(0.0) += aw * 0.5;
            }
        }
    }
    // Taste-quiz genre picks are strong priors even before any listening history exists.
    for g in quiz_genres {
        let key = g.trim().to_lowercase();
        if !key.is_empty() { *affinity.entry(key).or_insert(0.0) += 1.5; }
    }
    for v in affinity.values_mut() { *v = v.clamp(-2.0, 2.0); }
    let session_genres = session_momentum_genres(history, now_unix);

    // Dedup candidates across providers by dedup_key, keeping highest quality + ad-free.
    let mut deduped: Vec<Track> = Vec::new();
    for t in candidates {
        if no_ad_only && !t.ad_free { continue; }
        merge_track(&mut deduped, t.clone());
    }

    let mut scored: Vec<RankedTrack> = deduped.into_iter().map(|track| {
        let mut score = 0.0;
        let mut reasons = Vec::new();
        let key = track.dedup_key();
        let artist_key = track.artist.to_lowercase();
        let genre_key = track.genre.to_lowercase();

        // recency + frequency + like/skip from history for THIS track
        let mut recency = 0.0;
        let mut frequency = 0u32;
        let mut likes = 0u32;
        let mut skips = 0u32;
        let mut completes = 0u32;
        for h in history.iter().filter(|h| h.track.dedup_key() == key) {
            frequency += 1;
            let age = (now_unix - h.at_unix).max(0) as f64;
            let decay = 0.5_f64.powf(age / weights.half_life_secs);
            recency += decay;
            match h.action {
                Action::Like => likes += 1,
                Action::Skip => skips += 1,
                Action::Complete => completes += 1,
                _ => {}
            }
        }

        // Cap exact-track history dominance: without this, your downloaded/played library
        // stacks recency+frequency+like+complete bonuses (~12+) that no fresh discovery
        // (affinity-only, ~6) can ever outrank — the feed becomes pure replays.
        let track_bonus = recency * weights.recency
            + (frequency as f64).ln_1p() * weights.frequency
            + likes as f64 * weights.like
            + completes as f64 * weights.like * 0.5
            - skips as f64 * weights.skip;
        score += track_bonus.clamp(-3.0, 4.5);

        if recency > 0.01 { reasons.push(format!("you've played this recently ({frequency}x)")); }
        if likes > 0 { reasons.push("you liked this".into()); }
        if completes > 0 { reasons.push("you usually finish it".into()); }
        if skips > 0 { reasons.push(format!("skipped {skips}x")); }

        // affinity (exact genre, else related-genre cluster at half credit)
        let a = affinity.get(&artist_key).copied().unwrap_or(0.0) * weights.artist_affinity;
        let mut g = affinity.get(&genre_key).copied().unwrap_or(0.0) * weights.genre_affinity;
        let mut cluster_note = false;
        if g <= 0.05 {
            let c = genre_cluster(&genre_key);
            if !c.is_empty() {
                let mut best = 0.0f64;
                for (k, v) in affinity.iter() {
                    if clusters_related(c, genre_cluster(k)) && *v > best { best = *v; }
                }
                if best > 0.05 {
                    g = best * 0.5 * weights.genre_affinity;
                    cluster_note = true;
                }
            }
        }
        score += a + g;
        if a > 0.05 { reasons.push(format!("you like {}", track.artist)); }
        if g > 0.05 { reasons.push(if cluster_note { format!("similar vibe to your tastes ({})", track.genre) } else { format!("matches your {} vibe", track.genre) }); }

        // time of day: boost tracks historically played this hour
        let tod = time_of_day_match(history, &key, hour);
        score += tod * weights.time_of_day;
        if tod > 0.01 { reasons.push("fits your time-of-day listening".into()); }

        // session momentum: recent session genres/artists
        if !session_genres.is_empty() {
            if session_genres.iter().any(|x| x == &genre_key) { score += weights.session_momentum; reasons.push("matches your current session".into()); }
        }

        // no-ad + quality (honest bonuses)
        if no_ad_only && track.ad_free { score += weights.no_ad_bonus; reasons.push("ad-free source".into()); }
        let q = track.best_quality() as i32;
        score += q as f64 * weights.quality_bonus * 0.25;
        if track.best_quality() >= crate::model::PlaybackQuality::Lossless { reasons.push("higher quality source".into()); }
        if track.cache_allowed { /* cacheable, offline-friendly */ }

        // cross-provider automatic routing: find same song on other providers, pick best source
        let mut source_pick = None;
        if auto_routing {
            let alt = registry_search(&format!("{} {}", track.title, track.artist), 8);
            let mut best: Option<Track> = Some(track.clone());
            for cand in alt.into_iter().filter(|c| similarity(&c.title, &track.title) > 0.6 && similarity(&c.artist, &track.artist) > 0.5) {
                merge_track_single(&mut best, cand);
            }
            if let Some(b) = &best {
                if b.provider != track.provider { source_pick = Some(format!("{} via {}", b.title, b.provider)); reasons.push(format!("routed to {} for best quality/ad-free", b.provider)); }
            }
        }

        RankedTrack { track, score, reasons, source_pick }
    }).collect();

    // base score sort
    scored.sort_by(|a, b| b.score.partial_cmp(&a.score).unwrap_or(std::cmp::Ordering::Equal));

    // diversity re-rank: penalize repeated artist within sliding window
    let mut result: Vec<RankedTrack> = Vec::new();
    let mut remaining = scored;
    while !remaining.is_empty() && result.len() < limit {
        let window_artists: Vec<String> = result.iter().rev().take(weights.max_per_artist_window.max(1)).map(|r| r.track.artist.to_lowercase()).collect();
        // pick first item whose artist isn't over-represented in window; fall back to top.
        let mut idx = 0;
        for (i, r) in remaining.iter().enumerate() {
            // Cap per artist across the WHOLE result (not just a sliding window):
            // a sliding window lets the same downloaded artist re-enter every other slot.
            let total_in_result = result.iter().filter(|x| x.track.artist.to_lowercase() == r.track.artist.to_lowercase()).count();
            if total_in_result < weights.max_per_artist_window.max(1) { idx = i; break; }
        }
        let mut r = remaining.remove(idx);
        // apply diversity penalty note
        if window_artists.iter().any(|a| *a == r.track.artist.to_lowercase()) { r.reasons.push("demoted for variety".into()); }
        result.push(r);
    }
    result
}

fn merge_track(list: &mut Vec<Track>, t: Track) {
    let key = t.dedup_key();
    if let Some(existing) = list.iter_mut().find(|e| e.dedup_key() == key) {
        // keep better: ad-free, cacheable, higher quality
        let better_quality = t.best_quality() > existing.best_quality();
        let better_adfree = t.ad_free && !existing.ad_free;
        let better_cache = t.cache_allowed && !existing.cache_allowed;
        if better_quality || better_adfree || better_cache {
            // merge best attributes
            existing.quality_options = merged_quality(&existing.quality_options, &t.quality_options);
            existing.ad_free = existing.ad_free || t.ad_free;
            existing.cache_allowed = existing.cache_allowed || t.cache_allowed;
            if better_adfree || (better_quality && existing.provider != t.provider) {
                existing.provider = t.provider.clone();
                existing.source = t.source.clone();
            }
        }
    } else {
        list.push(t);
    }
}

fn merge_track_single(best: &mut Option<Track>, cand: Track) {
    let mut tmp = Vec::new();
    if let Some(b) = best.take() { tmp.push(b); }
    merge_track(&mut tmp, cand);
    *best = tmp.into_iter().next();
}

fn merged_quality(a: &[crate::model::PlaybackQuality], b: &[crate::model::PlaybackQuality]) -> Vec<crate::model::PlaybackQuality> {
    let mut v = a.to_vec();
    for q in b { if !v.contains(q) { v.push(*q); } }
    v.sort();
    v
}

/// Coarse genre families for related-genre affinity (provider genre strings are messy:
/// "Lofi Hip Hop", "Indie Pop", "Hard Rock" should still relate to your taste graph).
pub fn genre_cluster(genre: &str) -> &'static str {
    let g = genre.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| g.contains(w));
    if has(&["metal", "hardcore", "grindcore", "deathcore"]) { "metal" }
    else if has(&["lofi", "lo-fi", "chillhop", "downtempo", "ambient", "chill", "dreamy"]) { "chill" }
    else if has(&["electronic", "edm", "house music", "techno", "trance", "dubstep", "dance music", "synthwave", "electro"]) { "electronic" }
    else if has(&["jazz", "blues", "soul", "funk", "motown"]) { "soul" }
    else if has(&["classical", "orchestral", "soundtrack", "score", "piano solo"]) { "classical" }
    else if has(&["hip-hop", "hip hop", "rap", "trap", "rnb", "r&b"]) { "hiphop" }
    else if has(&["rock", "indie", "alternative", "punk", "grunge", "emo"]) { "rock" }
    else if has(&["country", "folk", "americana", "bluegrass"]) { "folk" }
    else if has(&["reggae", "dancehall", "ska"]) { "reggae" }
    else if has(&["latin", "reggaeton", "salsa", "bachata"]) { "latin" }
    else if has(&["k-pop", "kpop", "j-pop", "jpop", "anime", "vocaloid"]) { "asianpop" }
    else if has(&["pop"]) { "pop" }
    else if has(&["podcast", "spoken", "comedy", "audiobook"]) { "spoken" }
    else { "" }
}

fn clusters_related(a: &str, b: &str) -> bool {
    if a.is_empty() || b.is_empty() { return false; }
    if a == b { return true; }
    let pair = |x: &str, y: &str| (a == x && b == y) || (a == y && b == x);
    pair("rock", "metal") || pair("rock", "folk") || pair("chill", "classical")
        || pair("hiphop", "soul") || pair("hiphop", "pop") || pair("pop", "electronic")
        || pair("soul", "folk") || pair("electronic", "chill") || pair("latin", "pop")
        || pair("asianpop", "pop") || pair("asianpop", "electronic")
}

fn build_affinity(history: &[HistoryEntry]) -> HashMap<String, f64> {
    let mut m: HashMap<String, f64> = HashMap::new();
    for h in history {
        let w = match h.action { Action::Like => 1.0, Action::Complete => 0.5, Action::Play => 0.2, Action::Queue => 0.3, Action::Skip => -0.5 };
        *m.entry(h.track.artist.to_lowercase()).or_insert(0.0) += w;
        if !h.track.genre.is_empty() { *m.entry(h.track.genre.to_lowercase()).or_insert(0.0) += w * 0.5; }
    }
    // normalize artists and genres separately-ish; clamp (saturating at 2 keeps one
    // heavily-played artist/genre from permanently dominating the whole feed)
    for v in m.values_mut() { *v = v.clamp(-2.0, 2.0); }
    m
}

fn session_momentum_genres(history: &[HistoryEntry], now_unix: i64) -> Vec<String> {
    let session_window = 60 * 30; // 30 min
    let mut genres: Vec<String> = history.iter()
        .filter(|h| now_unix - h.at_unix <= session_window && h.action != Action::Skip)
        .map(|h| h.track.genre.to_lowercase())
        .filter(|g| !g.is_empty())
        .collect();
    genres.sort(); genres.dedup();
    genres
}

fn time_of_day_match(history: &[HistoryEntry], key: &str, hour: i32) -> f64 {
    let mut hit = 0u32; let mut total = 0u32;
    for h in history.iter().filter(|h| h.track.dedup_key() == key) {
        total += 1;
        if ((h.at_unix.rem_euclid(86400)) / 3600) as i32 == hour { hit += 1; }
    }
    if total == 0 { 0.0 } else { hit as f64 / total as f64 }
}

// ---------- Cross-provider matching (for automatic routing / find best source) ----------

/// Match the same recording across providers. Returns candidates sorted best-first.
/// ISRC exact match wins; else fuzzy title+artist. `honest`: best-effort, not guaranteed.
pub fn match_across_providers(title: &str, artist: &str, isrc: &str, pool: &[Track], no_ad_only: bool) -> Vec<Track> {
    let mut scored: Vec<(f64, Track)> = pool.iter().filter_map(|t| {
        if no_ad_only && !t.ad_free { return None; }
        let mut s = 0.0;
        if !isrc.is_empty() && !t.isrc.is_empty() && t.isrc.eq_ignore_ascii_case(isrc) { s += 2.0; }
        let ts = similarity(&t.title, title);
        let as_ = similarity(&t.artist, artist);
        if ts < 0.55 || as_ < 0.45 { return None; }
        s += ts + as_;
        // prefer ad-free + higher quality + cacheable
        if t.ad_free { s += 0.3; }
        if t.cache_allowed { s += 0.1; }
        s += (t.best_quality() as i32) as f64 * 0.1;
        Some((s, t.clone()))
    }).collect();
    scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
    scored.into_iter().map(|(_, t)| t).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::PlaybackQuality;

    fn track(id: &str, title: &str, artist: &str, genre: &str, provider: &str, ad_free: bool, q: PlaybackQuality) -> Track {
        Track { id: id.into(), title: title.into(), artist: artist.into(), album: "".into(), genre: genre.into(),
            duration_ms: 200000, isrc: String::new(), provider: provider.into(), source: provider.into(),
            ad_free, cache_allowed: ad_free, quality_options: vec![q], art_url: String::new(), popularity: 0 }
    }

    #[test]
    fn prefers_liked_and_adfree() {
        let cat = vec![
            track("a", "Song", "X", "Pop", "spotify", false, PlaybackQuality::Lossy320),
            track("b", "Other", "Y", "Pop", "local", true, PlaybackQuality::Lossless),
        ];
        let hist = vec![HistoryEntry { track: cat[0].clone(), action: Action::Like, at_unix: 1000 }];
        let w = Weights::default();
        let res = recommend(&cat, &hist, 2000, 5, &w, false, false, &|_, _| Vec::new());
        assert!(!res.is_empty());
        // liked track should rank first
        assert_eq!(res[0].track.id, "a");
    }

    #[test]
    fn no_ad_only_filters() {
        let cat = vec![
            track("a", "Song", "X", "Pop", "spotify", false, PlaybackQuality::Lossy320),
            track("b", "Other", "Y", "Pop", "local", true, PlaybackQuality::Lossy160),
        ];
        let res = recommend(&cat, &[], 0, 5, &Weights::default(), true, false, &|_, _| Vec::new());
        assert_eq!(res.len(), 1);
        assert_eq!(res[0].track.id, "b");
    }

    #[test]
    fn dedups_across_providers() {
        let cat = vec![
            track("a", "Song", "X", "Pop", "spotify", false, PlaybackQuality::Lossy160),
            track("b", "Song", "X", "Pop", "local", true, PlaybackQuality::Lossless),
        ];
        let res = recommend(&cat, &[], 0, 5, &Weights::default(), false, false, &|_, _| Vec::new());
        assert_eq!(res.len(), 1);
    }

    #[test]
    fn diversity_limits_artist() {
        let cat = vec![
            track("a", "S1", "X", "Pop", "local", true, PlaybackQuality::Lossy160),
            track("b", "S2", "X", "Pop", "local", true, PlaybackQuality::Lossy160),
            track("c", "S3", "X", "Pop", "local", true, PlaybackQuality::Lossy160),
            track("d", "S4", "Y", "Pop", "local", true, PlaybackQuality::Lossy160),
        ];
        let w = Weights { max_per_artist_window: 1, ..Weights::default() };
        let res = recommend(&cat, &[], 0, 4, &w, false, false, &|_, _| Vec::new());
        // second item shouldn't be same artist as first
        if res.len() >= 2 { assert_ne!(res[0].track.artist, res[1].track.artist); }
    }

    #[test]
    fn matching_isrc_and_fuzzy() {
        let mut t = track("a", "Song", "X", "Pop", "spotify", true, PlaybackQuality::Lossless);
        t.isrc = "USRC12345678".into();
        let pool = vec![t.clone(), track("b", "Totally Different", "Zed", "Rock", "local", true, PlaybackQuality::Lossy160)];
        let m = match_across_providers("Song", "X", "USRC12345678", &pool, false);
        assert!(!m.is_empty());
        assert_eq!(m[0].id, "a");
    }
}
