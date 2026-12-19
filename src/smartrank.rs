//! SmartRank — Relax's custom recommendation algorithm (pure Rust, explainable, customizable).
//!
//! Honest scope: a transparent local scoring model over YOUR listening history + the catalog
//! available from connected providers. It is NOT trained on other users, NOT a black box,
//! and NOT a promise of any particular accuracy. Every recommendation returns `reasons`.
//!
//! score = recency*w1 + frequency*w2 + like*w3 - skip*w4 + artist_aff*w5 + genre_aff*w6
//!         + time_of_day*w7 + session_momentum*w8  (+ no-ad/quality bonus when enabled)
//! then diversity re-ranking + cross-provider dedup.

use crate::model::{norm, similarity, Track};
use std::collections::{HashMap, HashSet};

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

/// The track that is playing right now. When present, recommendations are
/// anchored to this seed: same artist / distinctive artist name / same genre
/// family. This is what keeps autoplay from jumping from Vocaloid to 80s pop.
#[derive(Clone, Debug, Default)]
pub struct Seed {
    pub artist: String,
    pub genre: String,
    pub title: String,
}

impl Seed {
    pub fn new(artist: &str, genre: &str, title: &str) -> Self {
        Self {
            artist: artist.trim().to_string(),
            genre: genre.trim().to_string(),
            title: title.trim().to_string(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.artist.trim().is_empty() && self.genre.trim().is_empty()
    }
}

struct TasteProfile {
    artist: HashMap<String, f64>,
    genre: HashMap<String, f64>,
    cluster: HashMap<String, f64>,
    liked_keys: HashSet<String>,
    positive_keys: HashSet<String>,
    skipped_keys: HashSet<String>,
    last_positive_at: HashMap<String, i64>,
    last_skip_at: HashMap<String, i64>,
    session_artists: HashSet<String>,
    session_clusters: HashSet<String>,
    liked_title_terms: HashSet<String>,
    likes_long_tracks: bool,
}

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
    recommend_with_knowledge_and_quiz(candidates, history, now_unix, limit, weights, no_ad_only, auto_routing, registry_search, &HashMap::new(), &[], &[], None)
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
    recommend_with_knowledge_and_quiz(candidates, history, now_unix, limit, weights, no_ad_only, auto_routing, registry_search, artist_genres, &[], &[], None)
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
    followed_artists: &[String],
    seed: Option<&Seed>,
) -> Vec<RankedTrack> {
    let hour = ((now_unix.rem_euclid(86400)) / 3600) as i32;
    let mut profile = build_taste_profile(history, now_unix, weights.half_life_secs);
    // Fold open-data artist genres into the taste profile (liked artist -> their genres).
    for (artist, genres) in artist_genres {
        let aw = map_affinity(&profile.artist, &norm(artist));
        if aw.abs() > 0.05 {
            for g in genres {
                let genre_key = g.trim().to_lowercase();
                if genre_key.is_empty() { continue; }
                *profile.genre.entry(genre_key.clone()).or_insert(0.0) += aw * 0.45;
                let cluster = genre_cluster(&genre_key);
                if !cluster.is_empty() {
                    *profile.cluster.entry(cluster.to_string()).or_insert(0.0) += aw * 0.35;
                }
            }
        }
    }
    // Taste-quiz genres are strong priors even before any listening history exists.
    for g in quiz_genres {
        let key = g.trim().to_lowercase();
        if key.is_empty() { continue; }
        *profile.genre.entry(key.clone()).or_insert(0.0) += 1.4;
        let cluster = genre_cluster(&key);
        if !cluster.is_empty() {
            *profile.cluster.entry(cluster.to_string()).or_insert(0.0) += 1.1;
        }
    }
    // Explicit follows are the strongest taste signal: a followed artist gets a
    // large affinity boost even before any plays are recorded.
    for name in followed_artists {
        let key = norm(name);
        if !key.is_empty() {
            *profile.artist.entry(key).or_insert(0.0) += 2.2;
        }
    }
    clamp_map(&mut profile.artist);
    clamp_map(&mut profile.genre);
    clamp_map(&mut profile.cluster);

    // Remember where each recording first appeared. Provider search order is a weak
    // relevance signal, kept deliberately small so it cannot outrank real taste data.
    let mut candidate_order: HashMap<String, usize> = HashMap::new();
    for (idx, t) in candidates.iter().enumerate() {
        candidate_order.entry(t.dedup_key()).or_insert(idx);
    }

    // Precompute history recording keys once. Recomputing normalized keys for
    // every history entry inside the per-candidate loop was millions of wasted
    // allocations on long histories.
    let history_keys: Vec<String> = history.iter().map(|h| h.track.dedup_key()).collect();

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
        let artist_key = norm(&track.artist);
        let genre_key = track.genre.trim().to_lowercase();
        let cluster_key = genre_cluster(&track.genre).to_string();

        // Exact-recording history, decayed so one old play cannot steer the feed forever.
        let mut weighted_positive_recency = 0.0;
        let mut weighted_likes = 0.0;
        let mut weighted_completes = 0.0;
        let mut weighted_skips = 0.0;
        let mut frequency = 0u32;
        let half_life = weights.half_life_secs.max(3600.0);
        for (h, hkey) in history.iter().zip(&history_keys) {
            if hkey != &key { continue; }
            frequency += 1;
            let age = (now_unix - h.at_unix).max(0) as f64;
            let decay = 0.5_f64.powf(age / half_life);
            match h.action {
                Action::Like => { weighted_likes += decay; weighted_positive_recency += decay; }
                Action::Complete => { weighted_completes += decay; weighted_positive_recency += decay; }
                Action::Queue => weighted_positive_recency += decay * 0.7,
                Action::Play => weighted_positive_recency += decay * 0.45,
                Action::Skip => weighted_skips += decay,
            }
        }

        // Familiarity is intentionally capped below fresh artist/genre discovery.
        // A merely played/completed recording also gets a novelty penalty when recent;
        // explicitly liked recordings are exempt from most of that penalty.
        let mut familiarity = weighted_positive_recency * weights.recency * 0.38
            + (frequency as f64).ln_1p() * weights.frequency * 0.30
            + weighted_likes * weights.like * 0.38
            + weighted_completes * weights.like * 0.20
            - weighted_skips * weights.skip * 1.15;
        if weighted_likes < 0.05 {
            if let Some(last_positive) = profile.last_positive_at.get(&key) {
                let age_days = (now_unix - *last_positive).max(0) / 86400;
                if age_days < 1 { familiarity -= 1.9; }
                else if age_days < 7 { familiarity -= 1.25; }
                else if age_days < 30 { familiarity -= 0.45; }
            }
        }
        if let Some(last_skip) = profile.last_skip_at.get(&key) {
            if now_unix - *last_skip < 30 * 86400 { familiarity -= 1.1; }
        }
        score += familiarity.clamp(-4.0, 1.8);

        if weighted_likes > 0.25 { reasons.push("you liked this before".into()); }
        else if weighted_completes > 0.25 { reasons.push("you usually finish this".into()); }

        // Taste affinity: exact artist/genre plus the more reliable genre cluster.
        let artist_affinity_raw = map_affinity(&profile.artist, &artist_key);
        let genre_affinity_raw = if genre_key.is_empty() { 0.0 } else { map_affinity(&profile.genre, &genre_key) };
        let cluster_affinity_raw = if cluster_key.is_empty() { 0.0 } else { profile.cluster.get(&cluster_key).copied().unwrap_or(0.0) };
        let mut genre_component_raw = genre_affinity_raw * 0.55 + cluster_affinity_raw * 0.65;
        let mut related_cluster = false;
        if genre_component_raw.abs() <= 0.05 && !cluster_key.is_empty() {
            let mut best: f64 = 0.0;
            for (candidate_cluster, value) in &profile.cluster {
                if clusters_related(&cluster_key, candidate_cluster) {
                    let related = *value * 0.55;
                    if related.abs() > best.abs() { best = related; }
                }
            }
            genre_component_raw = best;
            related_cluster = best > 0.05;
        }
        let artist_component = artist_affinity_raw * weights.artist_affinity;
        let genre_component = genre_component_raw * weights.genre_affinity;
        score += artist_component + genre_component;

        // Relevance gate: matching a loved artist/genre matters more than raw familiarity.
        if artist_affinity_raw > 0.25 {
            score += artist_affinity_raw.min(1.5) * 0.75;
        } else if genre_affinity_raw > 0.25 || cluster_affinity_raw > 0.25 {
            score += 0.45;
        }
        if artist_affinity_raw < -0.25 {
            score += artist_affinity_raw.max(-2.0) * 0.85;
        } else if cluster_affinity_raw < -0.5 && artist_affinity_raw <= 0.25 {
            score += cluster_affinity_raw.max(-2.0) * 0.45;
        }

        if artist_affinity_raw > 0.25 && !track.artist.trim().is_empty() {
            reasons.push(format!("because you like {}", track.artist.trim()));
        }
        if genre_component > 0.12 {
            if related_cluster {
                reasons.push(format!("similar vibe to your tastes ({})", track.genre.trim()));
            } else if !track.genre.trim().is_empty() {
                reasons.push(format!("matches your {} taste", track.genre.trim()));
            }
        }

        // Current-session momentum is useful, but deliberately weaker than durable taste.
        let session_hit = (!artist_key.is_empty() && profile.session_artists.contains(&artist_key))
            || (!cluster_key.is_empty() && profile.session_clusters.contains(&cluster_key));
        if session_hit {
            score += weights.session_momentum * 0.55;
            reasons.push("fits what you're playing now".into());
        }

        // Time-of-day is only a tie-breaker for recordings already known to the user.
        let tod = time_of_day_match(history, &history_keys, &key, hour);
        score += tod * weights.time_of_day * 0.5;
        if tod > 0.34 { reasons.push("fits your listening time".into()); }

        // Provider popularity breaks ties toward recognized recordings instead of
        // whichever obscure upload happened to match a broad genre word.
        let popularity_bonus = if track.popularity > 0 {
            ((track.popularity as f64).ln() / 21.0).clamp(0.0, 1.3)
        } else { 0.0 };
        score += popularity_bonus;
        if popularity_bonus > 0.75 { reasons.push("popular recording".into()); }

        // Seed anchoring: while a track is playing, autoplay stays in the same
        // artist / genre family instead of drifting to unrelated popular songs.
        if let Some(seed) = seed {
            let relevance = seed_relevance(&track, seed);
            if relevance <= 0.0 {
                score -= 14.0;
            } else {
                score += relevance * 5.0;
                if relevance >= 0.85 && !seed.artist.trim().is_empty() {
                    reasons.push(format!("because you're playing {}", seed.artist.trim()));
                } else if relevance >= 0.5 && !seed.genre.trim().is_empty() {
                    reasons.push(format!("same {} lane as the current song", seed.genre.trim()));
                }
            }
        }

        if let Some(idx) = candidate_order.get(&key) {
            let fraction = if candidates.len() > 1 {
                1.0 - (*idx as f64 / candidates.len() as f64)
            } else { 1.0 };
            score += fraction * 0.28;
        }

        // Junk uploads can still win when the artist match is exceptionally strong,
        // but they no longer crowd out ordinary recordings on a genre word alone.
        score -= junk_penalty(&track, &profile);

        // no-ad + quality (honest bonuses)
        if no_ad_only && track.ad_free { score += weights.no_ad_bonus; reasons.push("ad-free source".into()); }
        let q = track.best_quality() as i32;
        score += q as f64 * weights.quality_bonus * 0.18;
        if track.best_quality() >= crate::model::PlaybackQuality::Lossless { reasons.push("higher quality source".into()); }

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

    // A seed is a hard relevance boundary for autoplay: unrelated catalog items
    // are dropped entirely instead of being ranked lower and sneaking into the
    // next-track slot.
    if let Some(seed) = seed {
        scored.retain(|r| seed_relevance(&r.track, seed) > 0.0);
    }

    // Diversity re-rank. The opening slots are the most visible, so they use a
    // stricter one-per-artist rule when alternatives exist. Later slots relax to
    // the user's configured per-artist cap. Genre-cluster caps stop one broad
    // genre word from turning the whole page into near-identical results.
    let max_artist_total = weights.max_per_artist_window.max(1);
    let cluster_cap = if limit <= 12 { 4 } else if limit <= 24 { 6 } else { 8 };
    let mut artist_prefixes: Vec<String> = scored.iter()
        .map(|r| norm(&r.track.artist))
        .filter(|artist| artist.len() > 2 && artist != "unknown" && artist != "unknown artist" && artist != "various artists")
        .collect();
    artist_prefixes.sort();
    artist_prefixes.dedup();
    let mut result: Vec<RankedTrack> = Vec::new();
    let mut remaining = scored;
    let mut seen_canonical: HashSet<String> = HashSet::new();
    while !remaining.is_empty() && result.len() < limit {
        // Choose by diversity-adjusted score rather than taking the first
        // different artist regardless of quality. Variety matters, but it must
        // not promote a clearly poor/junk candidate over a strong recording.
        let best_raw = remaining.iter().map(|r| r.score).fold(f64::NEG_INFINITY, f64::max);
        let mut chosen_idx: Option<usize> = None;
        for phase in 0..2 {
        let mut best_adjusted = f64::NEG_INFINITY;
        for (i, r) in remaining.iter().enumerate() {
            let artist_key = norm(&r.track.artist);
            let artist_count = result.iter().filter(|x| norm(&x.track.artist) == artist_key).count();
            let canonical = canonical_title_key(&r.track.title, &artist_prefixes);
            if seen_canonical.contains(&canonical) { continue; }
            // Phase 0 enforces the per-artist cap, but only with an alternative
            // that is close enough in raw score to plausibly belong here. This
            // gives variety without letting weak catalog filler leapfrog a
            // strong recording merely because its artist is new.
            if phase == 0 && (artist_count >= max_artist_total || r.score < best_raw - 1.75) { continue; }

            let cluster_key = {
                let cluster = genre_cluster(&r.track.genre);
                if cluster.is_empty() { r.track.genre.trim().to_lowercase() } else { cluster.to_string() }
            };
            let cluster_count = if cluster_key.is_empty() {
                0
            } else {
                result.iter().filter(|x| {
                    let existing_cluster = genre_cluster(&x.track.genre);
                    let existing_key = if existing_cluster.is_empty() {
                        x.track.genre.trim().to_lowercase()
                    } else { existing_cluster.to_string() };
                    existing_key == cluster_key
                }).count()
            };

            let mut adjusted = r.score;
            if artist_count >= max_artist_total {
                adjusted -= 4.25;
            } else if result.len() < 6 && artist_count >= 1 {
                adjusted -= 2.2;
            } else if artist_count >= 1 {
                adjusted -= 0.65 * artist_count as f64;
            }
            // Familiar recordings are welcome, but only a couple belong in the
            // opening page. Fresh relevant tracks should not queue behind every
            // song the user has already played this week.
            if result.len() < 12 && profile.positive_keys.contains(&r.track.dedup_key()) {
                let exact_in_result = result.iter()
                    .filter(|x| profile.positive_keys.contains(&x.track.dedup_key()))
                    .count();
                if exact_in_result >= 2 { adjusted -= 2.75; }
            }
            if cluster_count >= cluster_cap {
                adjusted -= 1.5;
            } else if cluster_count >= 3 {
                adjusted -= 0.3 * (cluster_count - 2) as f64;
            }
            if adjusted > best_adjusted {
                best_adjusted = adjusted;
                chosen_idx = Some(i);
            }
        }
        if chosen_idx.is_some() { break; }
        }
        let idx = chosen_idx.unwrap_or_else(|| {
            remaining.iter().position(|r| {
                !seen_canonical.contains(&canonical_title_key(&r.track.title, &artist_prefixes))
            }).unwrap_or(0)
        });
        let r = remaining.remove(idx);
        seen_canonical.insert(canonical_title_key(&r.track.title, &artist_prefixes));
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
        // Preserve useful metadata from every copy of the same recording, even
        // when this particular copy is not the one chosen for playback.
        existing.popularity = existing.popularity.max(t.popularity);
        if existing.duration_ms == 0 { existing.duration_ms = t.duration_ms; }
        if existing.genre.trim().is_empty() { existing.genre = t.genre.clone(); }
        if existing.art_url.trim().is_empty() { existing.art_url = t.art_url.clone(); }
        if existing.album.trim().is_empty() { existing.album = t.album.clone(); }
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

fn generic_token(word: &str) -> bool {
    matches!(word,
        "the" | "and" | "with" | "feat" | "ft" | "music" | "official" | "artist" | "artists"
        | "band" | "dj" | "prod" | "remix" | "cover" | "live" | "radio" | "records" | "label"
        | "topic" | "vevo" | "audio" | "video" | "channel" | "unknown" | "various" | "tv"
        | "from" | "this" | "that" | "song" | "songs" | "new" | "full" | "best" | "top"
    )
}

/// Meaningful words in an artist name, e.g. `Hatsune Miku` -> `["hatsune", "miku"]`.
pub fn distinctive_tokens(text: &str) -> Vec<String> {
    norm(text)
        .split_whitespace()
        .filter(|word| word.chars().count() >= 3 && !generic_token(word))
        .map(|word| word.to_string())
        .collect()
}

fn artist_words(text: &str) -> Vec<String> {
    norm(text)
        .split_whitespace()
        .filter(|word| !generic_token(word))
        .map(|word| word.to_string())
        .collect()
}

fn token_subset(a: &[String], b: &[String]) -> bool {
    !a.is_empty() && a.iter().all(|token| b.iter().any(|other| other == token))
}

/// True when two artist credits refer to the same act, allowing a short alias
/// (`Miku` <-> `Hatsune Miku`) and featured/uploader suffixes, but NOT a single
/// shared first name (`Rick Astley` must not match `Rick Ross` or `MC Rick`).
pub fn artist_tokens_match(a: &str, b: &str) -> bool {
    let ta = artist_words(a);
    let tb = artist_words(b);
    if ta.is_empty() || tb.is_empty() { return false; }
    if (ta.len() == 1 && tb.iter().any(|token| token == &ta[0]))
        || (tb.len() == 1 && ta.iter().any(|token| token == &tb[0])) {
        return true;
    }
    token_subset(&ta, &tb) || token_subset(&tb, &ta)
}

/// How strongly a candidate belongs to the currently-playing seed.
/// 0.0 means "not the same artist/genre family" and is used as a hard filter
/// for autoplay. 1.0 is an exact artist match.
pub fn seed_relevance(track: &Track, seed: &Seed) -> f64 {
    if seed.is_empty() { return 1.0; }

    let seed_artist_norm = norm(&seed.artist);
    let candidate_artist_norm = norm(&track.artist);
    let mut artist_or_title = false;
    let mut best: f64 = 0.0;

    if !seed_artist_norm.is_empty() {
        if candidate_artist_norm == seed_artist_norm { return 1.0; }
        if candidate_artist_norm.starts_with(&format!("{seed_artist_norm} "))
            || (candidate_artist_norm.len() >= 4 && seed_artist_norm.starts_with(&format!("{candidate_artist_norm} "))) {
            return 0.98;
        }
        if similarity(&track.artist, &seed.artist) >= 0.82 { return 0.95; }
        if artist_tokens_match(&track.artist, &seed.artist) { return 0.93; }

        // A title mention counts only when it names the whole act ("... feat.
        // Hatsune Miku") or the act's only word is an alias. A bare shared
        // first name inside an unrelated title is not relevance.
        let seed_words = artist_words(&seed.artist);
        let title_norm = format!(" {} ", norm(&track.title));
        let title_mentions_artist = if seed_words.len() == 1 {
            title_has_word(&title_norm, &seed_words[0])
        } else if seed_words.len() > 1 && !seed_artist_norm.is_empty() {
            title_norm.contains(&format!(" {} ", seed_artist_norm))
        } else {
            false
        };
        if title_mentions_artist {
            artist_or_title = true;
            best = best.max(0.75);
        }
    }

    let seed_genre = seed.genre.trim().to_lowercase();
    let candidate_genre = track.genre.trim().to_lowercase();
    let seed_cluster = genre_cluster(&seed.genre);
    let candidate_cluster = genre_cluster(&track.genre);

    if !seed_genre.is_empty() && !candidate_genre.is_empty()
        && (candidate_genre.contains(&seed_genre) || seed_genre.contains(&candidate_genre)) {
        best = best.max(0.72);
    }
    if !seed_cluster.is_empty() && !candidate_cluster.is_empty() {
        if seed_cluster == candidate_cluster { best = best.max(0.80); }
        else if clusters_related(seed_cluster, candidate_cluster) { best = best.max(0.45); }
    }

    if !seed_artist_norm.is_empty() && !artist_or_title {
        // A named artist seed is a strict identity lane. Genre tags are often
        // missing or wrong (Vocaloid uploads routinely get tagged "Pop"), so a
        // genre match alone must never admit an unrelated artist into autoplay.
        return 0.0;
    }
    best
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

fn clamp_map(map: &mut HashMap<String, f64>) {
    for value in map.values_mut() { *value = value.clamp(-2.5, 2.5); }
}

fn map_affinity(map: &HashMap<String, f64>, key: &str) -> f64 {
    if key.is_empty() { return 0.0; }
    if let Some(value) = map.get(key) { return *value; }
    let mut best: f64 = 0.0;
    let mut best_key = String::new();
    for (candidate, value) in map.iter() {
        let sim = similarity(key, candidate);
        if sim < 0.82 { continue; }
        let weighted = *value * sim;
        let better = weighted.abs() > best.abs()
            || ((weighted.abs() - best.abs()).abs() < f64::EPSILON && !best_key.is_empty() && candidate < &best_key);
        if better {
            best = weighted;
            best_key = candidate.clone();
        }
    }
    best
}

fn build_taste_profile(history: &[HistoryEntry], now_unix: i64, half_life_secs: f64) -> TasteProfile {
    let mut profile = TasteProfile {
        artist: HashMap::new(),
        genre: HashMap::new(),
        cluster: HashMap::new(),
        liked_keys: HashSet::new(),
        positive_keys: HashSet::new(),
        skipped_keys: HashSet::new(),
        last_positive_at: HashMap::new(),
        last_skip_at: HashMap::new(),
        session_artists: HashSet::new(),
        session_clusters: HashSet::new(),
        liked_title_terms: HashSet::new(),
        likes_long_tracks: false,
    };
    let half_life = half_life_secs.max(3600.0);
    for h in history {
        let age = (now_unix - h.at_unix).max(0) as f64;
        let decay = 0.5_f64.powf(age / half_life);
        let base = match h.action {
            Action::Like => 1.0,
            Action::Complete => 0.65,
            Action::Queue => 0.45,
            Action::Play => 0.22,
            Action::Skip => -0.65,
        };
        let weight = base * decay;
        let artist_key = norm(&h.track.artist);
        let genre_key = h.track.genre.trim().to_lowercase();
        let cluster_key = genre_cluster(&h.track.genre).to_string();
        if !artist_key.is_empty() {
            *profile.artist.entry(artist_key.clone()).or_insert(0.0) += weight;
        }
        if !genre_key.is_empty() {
            *profile.genre.entry(genre_key).or_insert(0.0) += weight * 0.55;
        }
        if !cluster_key.is_empty() {
            *profile.cluster.entry(cluster_key.clone()).or_insert(0.0) += weight * 0.8;
        }

        let recording_key = h.track.dedup_key();
        match h.action {
            Action::Like => {
                profile.liked_keys.insert(recording_key.clone());
                profile.positive_keys.insert(recording_key.clone());
                for term in h.track.title.to_lowercase().split(|c: char| !c.is_alphanumeric()) {
                    if term.len() > 2 { profile.liked_title_terms.insert(term.to_string()); }
                }
                if h.track.duration_ms > 15 * 60 * 1000 { profile.likes_long_tracks = true; }
            }
            Action::Complete | Action::Queue | Action::Play => {
                profile.positive_keys.insert(recording_key.clone());
            }
            Action::Skip => {
                profile.skipped_keys.insert(recording_key.clone());
            }
        }

        if h.action == Action::Skip {
            profile.last_skip_at.entry(recording_key)
                .and_modify(|value| *value = (*value).max(h.at_unix))
                .or_insert(h.at_unix);
        } else {
            profile.last_positive_at.entry(recording_key)
                .and_modify(|value| *value = (*value).max(h.at_unix))
                .or_insert(h.at_unix);
            if now_unix.saturating_sub(h.at_unix) <= 30 * 60 {
                if !artist_key.is_empty() { profile.session_artists.insert(artist_key); }
                if !cluster_key.is_empty() { profile.session_clusters.insert(cluster_key); }
            }
        }
    }
    clamp_map(&mut profile.artist);
    clamp_map(&mut profile.genre);
    clamp_map(&mut profile.cluster);
    profile
}

fn title_has_word(title_lower: &str, word: &str) -> bool {
    title_lower.split(|c: char| !c.is_alphanumeric()).any(|part| part == word)
}

/// A deliberately coarse song identity for feed diversity. It removes bracketed
/// version notes and uploader/artist prefixes such as `Artist - Song`, so the
/// same recording cannot return repeatedly as a remix, cover, or re-upload
/// under a different uploader name.
fn canonical_title_key(title: &str, artist_prefixes: &[String]) -> String {
    let mut without_brackets = String::new();
    let mut depth = 0usize;
    for c in title.chars() {
        match c {
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth = depth.saturating_sub(1),
            _ if depth == 0 => without_brackets.push(c),
            _ => {}
        }
    }
    let segments: Vec<&str> = without_brackets.split(" - ").filter(|s| !s.trim().is_empty()).collect();
    let non_artist_segments: Vec<&str> = segments.iter().copied().filter(|segment| {
        let normalized = crate::model::norm(segment);
        !artist_prefixes.iter().any(|prefix| prefix == &normalized)
    }).collect();
    let chosen = non_artist_segments.iter().max_by_key(|segment| segment.chars().count()).copied()
        .unwrap_or(segments.first().copied().unwrap_or(&without_brackets));
    let mut cleaned = crate::model::norm(chosen);
    for prefix in artist_prefixes {
        let prefix_space = format!("{prefix} ");
        if let Some(rest) = cleaned.strip_prefix(&prefix_space) {
            if !rest.trim().is_empty() { cleaned = rest.trim().to_string(); break; }
        }
        let space_prefix = format!(" {prefix}");
        if let Some(rest) = cleaned.strip_suffix(&space_prefix) {
            if !rest.trim().is_empty() { cleaned = rest.trim().to_string(); break; }
        }
    }
    let mut words: Vec<String> = cleaned
        .split_whitespace()
        .filter(|word| !matches!(*word, "cover" | "remix" | "mashup" | "bootleg" | "karaoke" | "instrumental" | "original"))
        .map(|word| word.to_string())
        .collect();
    while words.last().map(|word| word.chars().all(|c| c.is_ascii_digit())).unwrap_or(false) {
        words.pop();
    }
    let joined = words.join(" ");
    if joined.is_empty() { crate::model::norm(title) } else { joined }
}

fn junk_penalty(track: &Track, profile: &TasteProfile) -> f64 {
    let title = track.title.to_lowercase();
    let mut penalty = 0.0;
    let mut apply = |amount: f64, waive_term: &str| {
        penalty += if profile.liked_title_terms.contains(waive_term) { amount * 0.25 } else { amount };
    };

    if title.contains("full album") || title.contains("full playlist")
        || title.contains("complete album") || title.contains("discography") {
        apply(3.0, "full");
    }
    if title.contains("1 hour") || title.contains("2 hours") || title.contains("3 hours")
        || title.contains("hour mix") || title.contains("hours long") {
        apply(2.5, "hour");
    }
    if title.contains("karaoke") { apply(2.8, "karaoke"); }
    if title.contains("instrumental") { apply(2.0, "instrumental"); }
    if title.contains("sped up") || title.contains("nightcore")
        || title.contains("bass boosted") || title.contains("slowed + reverb")
        || title.contains("slowed and reverb") || title_has_word(&title, "8d") {
        apply(1.8, "sped");
    }
    if title.contains("dj set") || title.contains("live set") || title.contains("concert") {
        apply(1.7, "live");
    }
    if title_has_word(&title, "megamix") { apply(2.0, "megamix"); }
    if title_has_word(&title, "playlist") { apply(1.5, "playlist"); }
    if title.contains("compilation") { apply(1.3, "compilation"); }
    if title_has_word(&title, "mix") { apply(1.35, "mix"); }
    if title_has_word(&title, "cover") { apply(2.0, "cover"); }
    if title_has_word(&title, "mashup") { apply(2.4, "mashup"); }
    if title_has_word(&title, "bootleg") { apply(2.4, "bootleg"); }
    if title_has_word(&title, "live") { apply(0.95, "live"); }
    if title_has_word(&title, "remix") { apply(1.6, "remix"); }

    let minutes = track.duration_ms as f64 / 60000.0;
    if track.duration_ms > 0 {
        let long_penalty = if minutes > 60.0 { 3.4 }
            else if minutes > 30.0 { 2.5 }
            else if minutes > 20.0 { 1.7 }
            else if minutes > 12.0 { 0.9 }
            else { 0.0 };
        let cluster = genre_cluster(&track.genre);
        let factor = if profile.likes_long_tracks { 0.35 }
            else if cluster == "spoken" || cluster == "classical" { 0.45 }
            else { 1.0 };
        penalty += long_penalty * factor;
        if minutes < 0.75 { penalty += 1.5; }
        else if minutes < 1.25 { penalty += 0.6; }
    }
    penalty
}

fn time_of_day_match(history: &[HistoryEntry], history_keys: &[String], key: &str, hour: i32) -> f64 {
    let mut hit = 0u32; let mut total = 0u32;
    for (h, hkey) in history.iter().zip(history_keys) {
        if hkey != key { continue; }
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
    fn fresh_relevant_track_beats_recent_repeat_and_junk() {
        let seed = track("seed", "Seed Song", "Loved", "Rock", "local", true, PlaybackQuality::Lossy320);
        let mut fresh = track("fresh", "Fresh Song", "Loved", "Rock", "ytmusic", true, PlaybackQuality::Lossy320);
        fresh.popularity = 1_000_000;
        let mut junk = track("junk", "Rock Mix 1 Hour", "Random DJ", "Rock", "soundcloud", true, PlaybackQuality::Lossy160);
        junk.duration_ms = 3 * 60 * 60 * 1000;
        let cat = vec![seed.clone(), fresh, junk];
        let hist = vec![HistoryEntry { track: seed, action: Action::Complete, at_unix: 999_000 }];
        let res = recommend(&cat, &hist, 1_000_000, 3, &Weights::default(), false, false, &|_, _| Vec::new());
        assert_eq!(res[0].track.id, "fresh");
        assert_eq!(res[2].track.id, "junk");
    }

    #[test]
    fn popular_normal_recording_beats_obscure_mix() {
        let mut popular = track("popular", "Normal Song", "Singer", "Pop", "ytmusic", true, PlaybackQuality::Lossy320);
        popular.popularity = 10_000_000;
        let obscure_mix = track("mix", "Pop Mix", "Uploader", "Pop", "soundcloud", true, PlaybackQuality::Lossy160);
        let cat = vec![obscure_mix, popular];
        let res = recommend(&cat, &[], 1_000_000, 2, &Weights::default(), false, false, &|_, _| Vec::new());
        assert_eq!(res[0].track.id, "popular");
    }

    #[test]
    fn skipped_artist_is_demoted() {
        let bad_seed = track("bad-seed", "Nope", "Bad Artist", "Pop", "local", true, PlaybackQuality::Lossy320);
        let cat = vec![
            track("bad", "Another Miss", "Bad Artist", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
            track("good", "Maybe Better", "Other Artist", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
        ];
        let hist = vec![HistoryEntry { track: bad_seed, action: Action::Skip, at_unix: 999_000 }];
        let res = recommend(&cat, &hist, 1_000_000, 2, &Weights::default(), false, false, &|_, _| Vec::new());
        assert_eq!(res[0].track.id, "good");
    }

    #[test]
    fn opening_slots_vary_artists() {
        let mut a2 = track("a2", "A Two", "A", "Pop", "ytmusic", true, PlaybackQuality::Lossy320);
        a2.popularity = 9_000_000;
        let mut a3 = track("a3", "A Three", "A", "Pop", "ytmusic", true, PlaybackQuality::Lossy320);
        a3.popularity = 8_000_000;
        let cat = vec![
            track("a1", "A One", "A", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
            a2,
            a3,
            track("b1", "B One", "B", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
            track("c1", "C One", "C", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
            track("d1", "D One", "D", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
        ];
        let res = recommend(&cat, &[], 1_000_000, 6, &Weights::default(), false, false, &|_, _| Vec::new());
        assert!(res.len() >= 4);
        assert_ne!(res[0].track.artist, res[1].track.artist);
        assert_ne!(res[0].track.artist, res[2].track.artist);
        assert_ne!(res[0].track.artist, res[3].track.artist);
    }

    #[test]
    fn followed_artist_boosted_without_history() {
        let cat = vec![
            track("other", "Other Song", "Stranger", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
            track("fav", "Followed Song", "Followed", "Pop", "ytmusic", true, PlaybackQuality::Lossy320),
        ];
        let res = recommend_with_knowledge_and_quiz(&cat, &[], 1_000_000, 2, &Weights::default(), false, false, &|_, _| Vec::new(), &HashMap::new(), &[], &["Followed".to_string()], None);
        assert_eq!(res[0].track.id, "fav");
        assert!(res[0].reasons.iter().any(|r| r.contains("Followed")));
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

    #[test]
    fn seed_keeps_autoplay_in_artist_and_genre_lane() {
        let miku = track("m1", "World is Mine", "Hatsune Miku", "Vocaloid", "ytmusic", true, PlaybackQuality::Lossy320);
        let miku2 = track("m2", "Melt", "Hatsune Miku", "Vocaloid", "soundcloud", true, PlaybackQuality::Lossy320);
        let rick = track("r1", "Never Gonna Give You Up", "Rick Astley", "Pop", "ytmusic", true, PlaybackQuality::Lossy320);
        let cat = vec![miku.clone(), miku2, rick];
        let seed = Seed::new("Hatsune Miku", "Vocaloid", "World is Mine");
        let res = recommend_with_knowledge_and_quiz(&cat, &[], 1_000_000, 5, &Weights::default(), false, false, &|_, _| Vec::new(), &HashMap::new(), &[], &[], Some(&seed));
        assert!(!res.is_empty());
        assert!(res.iter().all(|r| r.track.id != "r1"), "unrelated pop must be filtered out");
        assert!(res.iter().any(|r| r.track.id == "m2"));
    }

    #[test]
    fn seed_accepts_short_artist_alias_and_rejects_pop_catchall() {
        let alias = track("m3", "Miku", "Miku", "Vocaloid", "soundcloud", true, PlaybackQuality::Lossy320);
        let other_pop = track("p1", "Some Pop", "Someone Else", "Pop", "ytmusic", true, PlaybackQuality::Lossy320);
        let seed = Seed::new("Hatsune Miku", "", "World is Mine");
        assert!(seed_relevance(&alias, &seed) > 0.0);
        assert_eq!(seed_relevance(&other_pop, &seed), 0.0);
        // A shared first name is not the same artist.
        let rick_ross = track("r2", "Hustlin'", "Rick Ross", "Hip-Hop", "ytmusic", true, PlaybackQuality::Lossy320);
        let mc_rick = track("r3", "DONOS DA AREA", "MC Rick", "Brazilian", "ytmusic", true, PlaybackQuality::Lossy320);
        let rick = Seed::new("Rick Astley", "Pop", "Never Gonna Give You Up");
        assert_eq!(seed_relevance(&rick_ross, &rick), 0.0);
        assert_eq!(seed_relevance(&mc_rick, &rick), 0.0);
        let rick_track = track("r4", "Together Forever", "Rick Astley", "Pop", "ytmusic", true, PlaybackQuality::Lossy320);
        assert!(seed_relevance(&rick_track, &rick) > 0.9);
        // A title that only mentions a single shared word is not a feature credit.
        let title_only = track("r5", "Rick", "Some Band", "Pop", "ytmusic", true, PlaybackQuality::Lossy320);
        assert_eq!(seed_relevance(&title_only, &rick), 0.0);
    }
}
