# Relax™ FAQ (honest answers)

**What is Relax?** A clean, customizable, multi-provider music player. Rust + std only, runs locally,
**zero ads**.

**Does it remove ads?** Relax itself shows **zero ads** and adds none. "No-Ad mode" (free right now) prefers
ad-free sources + blocks ads for traffic Relax controls. It **cannot** remove ads a provider
(Spotify/SoundCloud/Amazon/etc.) serves from its own servers; that breaks playback + violates provider
Terms. For truly ad-free listening use your provider's Premium or ad-free/owned sources. See
`docs/ADS-BRAINSTORM.md`.

**Does it increase audio quality?** Picks **highest quality a source actually offers**, never
downgrades, avoids re-encoding, + EQ + loudness normalization + max-quality + lossless/Hi-Res when
available. **Cannot create quality not in source; provider high-quality needs your provider Premium.**
Not lossy→lossless upscaling.

**Switch between providers?** Cross-provider matching (ISRC + fuzzy title/artist) finds the same song
+ falls back when a source is unavailable. **Automatic routing = free right now** (Premium scaffold also includes it). Real
providers need official API + your keys; no scraping/paywall bypass.

**Free download / cached songs?** Local cache + offline for sources you're **licensed** to keep
(owned/local/ad-free/your provider Premium) is **free**. **No ripping/piracy.** Provider offline still
depends on provider rules.

**Reduced packet loss / network usage?** Cache, offline-first, adaptive bitrate, request dedup, no
re-download to cut bandwidth we control. **Can't fix ISP/Wi-Fi/provider servers.**

**Local account?** Username + password, local-only, salted SHA-256, no plaintext, constant-time,
saves basic stuff. Nothing leaves your device.

**Open-source storage, free, public API?** Yes. Local-file default. Recommended **PocketBase**
(open-source, self-host, free, public REST API, own auth) or **Supabase** free tier. You provide
nothing. See `docs/STORAGE.md`.

**Premium plan?** **$0.10 one-time (lifetime), our app (not provider Premium).** Adds max-quality,
automatic routing, strict No-Ad + ad-block, larger/faster cache, adaptive network. **No real payment
processing in this offline build;** wire Stripe/PayPal/LemonSqueezy + server verify. **NOTE: processor
fees can exceed $0.10; verify real margin.** Can't exceed source quality or remove provider-embedded
ads.

**Donations?** Separate; wire your provider. No ads served.

**Web + desktop + APK?** Web + PWA; native desktop; APK scaffold. See `docs/BUILDS.md`. APK not
verified here; needs Android SDK + network.

**"Relax TM"?** Shown for your project; cannot grant trademark; real protection needs registration;
not affiliated with providers.

**Easy steps?** `docs/EASY-STEPS.md`.

**Providers?** Spotify/SoundCloud/Amazon/other via official APIs + your keys; Demo + Local work
offline. `docs/PROVIDERS.md`.

**Is everything free?** **Yes � everything is free right now.** The $0.10 Premium is an optional scaffold; no feature is currently gated. No ads. (Payments aren't wired in this offline build.)
