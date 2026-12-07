//! Honest No-Ad mode + local ad blocker.
//!
//! WHAT THIS IS: a local, user-editable blocklist applied to traffic Relax itself controls
//! (our own UI telemetry — which is OFF — our adapters, embeds we render, and a loopback proxy
//! for connections routed through Relax). Relax itself serves ZERO ads.
//!
//! WHAT THIS IS NOT (honesty): it CANNOT remove ads that Spotify/SoundCloud/Amazon inject from
//! their own servers inside their own apps/players, and it is NOT a "free Spotify ad remover."
//! Blocking provider ad/telemetry endpoints can break playback and violates provider Terms of
//! Service. We do not ship a blocklist that strips provider-embedded ads, and we don't claim to.
//!
//! No-Ad mode (Premium) ALSO prefers ad-free sources: owned library, local files, ad-free/no-ad
//! sources, and your existing provider Premium — via SmartRank filtering. That's the honest win.

#[derive(Clone, Debug)]
pub struct NoAdConfig {
    pub no_ad_mode: bool,         // strict ad-free source filtering
    pub blocklist_enabled: bool,  // local filter for traffic Relax controls
    pub extra_blocklist: Vec<String>, // user-added domains
}

impl Default for NoAdConfig {
    fn default() -> Self { NoAdConfig { no_ad_mode: false, blocklist_enabled: true, extra_blocklist: Vec::new() } }
}

/// Conservative default blocklist for known ad/telemetry domains. NOT provider-ad-stripping.
/// (Applied only to traffic Relax itself initiates.) Honest + editable.
pub const DEFAULT_BLOCKLIST: &[&str] = &[
    "doubleclick.net",
    "googlesyndication.com",
    "googleadservices.com",
    "googletagmanager.com",
    "google-analytics.com",
    "adservice.google.com",
    "adsystem.amazon.com",
    "aax.amazon.com",
    "amazon-adsystem.com",
    "appnexus.com",
    "adnxs.com",
    "scorecardresearch.com",
    "moatads.com",
    "taboola.com",
    "outbrain.com",
    "criteo.com",
    "quantserve.com",
];

/// Is this host blocked? Suffix match (e.g. "x.doubleclick.net" blocked by "doubleclick.net").
pub fn is_blocked(host: &str, cfg: &NoAdConfig) -> bool {
    if !cfg.blocklist_enabled { return false; }
    let host = host.trim().trim_end_matches('.').to_lowercase();
    let list = DEFAULT_BLOCKLIST.iter().map(|s| s.to_string()).chain(cfg.extra_blocklist.iter().cloned());
    for rule in list {
        let rule = rule.trim().trim_start_matches("*.").trim_start_matches('.').to_lowercase();
        if rule.is_empty() { continue; }
        if host == rule || host.ends_with(&format!(".{rule}")) { return true; }
    }
    false
}

/// Honest explanation surfaced in UI/FAQ.
pub const HONESTY_NOTE: &str =
    "No-Ad mode removes ads from Relax itself and prefers ad-free sources. It cannot strip ads a provider \
     (Spotify/SoundCloud/Amazon/etc.) serves from its own servers, and attempting that breaks playback and \
     violates provider terms. For truly ad-free listening, use your provider's Premium or ad-free/owned sources.";

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn suffix_blocking() {
        let cfg = NoAdConfig::default();
        assert!(is_blocked("x.doubleclick.net", &cfg));
        assert!(is_blocked("doubleclick.net", &cfg));
        assert!(!is_blocked("doubleclick.net.evil.com", &cfg));
        assert!(!is_blocked("open.spotify.com", &cfg));
    }
    #[test]
    fn disabled_allows_all() {
        let cfg = NoAdConfig { blocklist_enabled: false, ..NoAdConfig::default() };
        assert!(!is_blocked("doubleclick.net", &cfg));
    }
    #[test]
    fn custom_rule() {
        let cfg = NoAdConfig { extra_blocklist: vec!["ads.example.com".into()], ..NoAdConfig::default() };
        assert!(is_blocked("a.ads.example.com", &cfg));
    }
}
