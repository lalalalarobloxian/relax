# Providers (honest)

Provider-agnostic `MusicProvider` trait (`src/provider.rs`). Official APIs only. **No scraping, no
paywall bypass, no ad removal.** Per-provider honest capability flags: `cache_allowed`, `ad_free`,
`max_quality`, `offline`.

## Works offline now
- **Demo Library** — built-in sample (ad_free, cacheable, up to lossless). No audio file (placeholder
  stream); connect a real provider/local files for audio.
- **Local files** — scans a folder for mp3/flac/wav/ogg/opus/m4a/aac/aiff. No external tag library
  (filename-based; honest). `ad_free`, `cache_allowed`, up to Hi-Res depending on file.

## Scaffolds (need YOUR official app + keys; not verified offline)
- **Spotify** — register a Spotify app; OAuth **PKCE**; `SPOTIFY_CLIENT_ID` + redirect; official SDK
  for streaming. `cache_allowed=false`; `ad_free` only if your Spotify Premium; **quality needs your
  Spotify Premium**; **ad removal NOT possible**. You still need Spotify's own rules; not affiliated.
- **SoundCloud** — register app; `SOUNDCLOUD_CLIENT_ID`; official API; ToS-limited; not affiliated.
- **Amazon Music** — **public API is restricted**; official integration only, your account; no ad
  removal; not affiliated. (May not be able to offer full library access.)
- **Other** — `GenericProvider`: implement official adapter + keys; honest capabilities.

## Cross-provider routing
`smartrank::match_across_providers` (ISRC + fuzzy title/artist) finds the same recording across
providers; picks best by quality + ad-free + cacheable; falls back when one source is unavailable.
**Automatic** routing = Premium; **manual** always available. Best-effort; not guaranteed.

## Credentials
Read from env / your config; never hardcode; never commit keys. We never send your keys anywhere
except the provider you configure. **Access is a loan; use no more than the task needs.**

## Honest limits
We cannot grant provider Premium, raise a free-tier source's quality, cache sources whose terms forbid
it, or remove provider-embedded ads. Real providers need their own API approvals.
