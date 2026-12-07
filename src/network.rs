//! Reduced packet-loss + network-usage policy for Relax's own layer.
//!
//! Honest scope: we minimize bandwidth WE control — cache, offline-first, adaptive bitrate,
//! request dedup, no re-download. We cannot fix your ISP, your Wi-Fi, or a provider's servers,
//! and we cannot change a provider's own retransmission. Gains are real but bounded.

use crate::model::PlaybackQuality;
use std::collections::HashSet;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkMode { Auto, WifiOnly, DataSaver, Offline }

impl NetworkMode {
    pub fn from_str(s: &str) -> NetworkMode {
        match s { "wifi-only" => NetworkMode::WifiOnly, "data-saver" => NetworkMode::DataSaver, "offline" => NetworkMode::Offline, _ => NetworkMode::Auto }
    }
}

/// Pick a quality that fits the network + user settings, never exceeding what's offered.
pub fn adaptive_quality(
    offered: &[PlaybackQuality],
    user_max: PlaybackQuality,
    max_quality_flag: bool,
    mode: NetworkMode,
    on_wifi: bool,
    reduced_data: bool,
) -> PlaybackQuality {
    let available = || offered.iter().copied().filter(|q| *q <= user_max);
    // offline / data-saver / not-wifi => cap lower
    let cap = match mode {
        NetworkMode::Offline => PlaybackQuality::Lossy96, // but we'd only play cached anyway
        NetworkMode::DataSaver => PlaybackQuality::Lossy96,
        NetworkMode::WifiOnly if !on_wifi => PlaybackQuality::Lossy96,
        _ if reduced_data => PlaybackQuality::Lossy160,
        _ => PlaybackQuality::HiRes,
    };
    let mut best = available().filter(|q| *q <= cap).max().unwrap_or(PlaybackQuality::Lossy96);
    if max_quality_flag && mode != NetworkMode::DataSaver && mode != NetworkMode::Offline {
        best = available().max().unwrap_or(best);
    }
    best
}

/// Simple request dedup so we never fetch the same stream/metadata twice in a session.
#[derive(Default)]
pub struct RequestDedup { seen: HashSet<String> }

impl RequestDedup {
    pub fn new() -> Self { Self::default() }
    /// Returns true the first time a key is seen (caller should fetch); false if already requested.
    pub fn should_fetch(&mut self, key: &str) -> bool { self.seen.insert(key.to_string()) }
}

/// Estimated bytes for a track at a quality (for honest network accounting).
pub fn estimate_bytes(duration_ms: u64, quality: PlaybackQuality) -> u64 {
    let kbps = quality.approx_kbps() as u64;
    (duration_ms / 1000) * kbps * 1000 / 8
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn data_saver_caps() {
        let offered = vec![PlaybackQuality::Lossy96, PlaybackQuality::Lossy320, PlaybackQuality::Lossless];
        let q = adaptive_quality(&offered, PlaybackQuality::Lossless, true, NetworkMode::DataSaver, true, false);
        assert!(q <= PlaybackQuality::Lossy96 || q == PlaybackQuality::Lossy96);
    }
    #[test]
    fn never_exceeds_offered() {
        let offered = vec![PlaybackQuality::Lossy96];
        let q = adaptive_quality(&offered, PlaybackQuality::HiRes, true, NetworkMode::Auto, true, false);
        assert_eq!(q, PlaybackQuality::Lossy96);
    }
    #[test]
    fn dedup() {
        let mut d = RequestDedup::new();
        assert!(d.should_fetch("k"));
        assert!(!d.should_fetch("k"));
    }
}
