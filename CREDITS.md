# Relax™ — Credits

**App:** Relax (Relax TM). Clean, customizable, multi-provider music player.
**Language:** Rust (`std` only, **zero external crates**). **UI:** vanilla HTML/CSS/JS + PWA (service worker).
**Recommendation engine:** **SmartRank** — custom, explainable, local, user-tunable (`src/smartrank.rs`).
Not trained on other users; no black box.
**Storage:** local-file default; **PocketBase** (MIT, recommended open-source, self-host, public REST
API, own auth) / **Supabase** (Apache-2.0 + free tier) recommended. Honest scaffolds.
**Crypto:** hand-rolled **SHA-256** (salted password hashing) + constant-time compare. **NOT a full
crypto library**; for production use a memory-hard KDF (argon2/scrypt). No plaintext storage.
**Ads:** Relax serves **ZERO ads**. No-Ad mode does **not** strip provider-embedded ads (see FAQ +
`docs/ADS-BRAINSTORM.md`).
**Providers:** provider-agnostic adapters. **NOT affiliated with, endorsed by, or a product of**
Spotify, SoundCloud, Amazon, Apple, or any provider. "Spotify", "SoundCloud", "Amazon Music" are
their trademarks. Provider Premium is separate. **No scraping; official APIs + your keys.**
**Licensing:** app code **MIT OR Apache-2.0**. Music/provider content remains subject to each
source's license + your ownership; cache only what you're licensed to keep. **No piracy.**
**Trademark:** "Relax TM" shown for your project; **not a granted trademark**; not affiliated with
providers. Real protection needs registration.
**Payments:** Premium $0.10 lifetime + donations are **scaffolds**; wire a real processor + server
verify. **Verify processor fees vs the $0.10 price.** Not affiliated with any payment processor.
**Builds:** web/desktop verified locally; **APK scaffolded** (Capacitor/Bubblewrap; not verified here).
**Optional third-party (if you add):** PocketBase, Supabase, Tauri (MIT/Apache-2.0), Capacitor (MIT),
Bubblewrap (Apache-2.0), Stripe/PayPal/LemonSqueezy (their terms), Android SDK. See `docs/`.
**Uni team / entrepreneur project.** Made with Rust + honesty. 🎵
