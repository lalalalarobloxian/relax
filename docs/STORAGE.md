# Free + open-source storage base with public API

Relax needs **no paid provider** and **you provide nothing**. Default **local-file** storage works now.

## Recommended (free + open source)
- **PocketBase** (MIT) — single binary, self-host, **public REST API**, own auth, SQLite. **Recommended.**
  `PocketBaseStorage` adapter scaffold in `src/storage.rs`. `base_url` + token from env.
- **Supabase** (Apache-2.0 + free tier) — Postgres + REST/GraphQL + auth. Note scaffold; adapter TODO.

## Interface
`Storage { put, get, list, delete }`. `LocalFileStorage` (default, verified). `PocketBaseStorage`
(scaffold; network not verified in offline build).

## Local account + data
Local account = salted SHA-256 file (`data/accounts/users/<u>.json`); settings `data/settings.txt`;
history `data/history.tsv`; cache `data/cache/`. No plaintext. For cloud, back these collections with
PocketBase/Supabase + their auth; Relax's local-only guarantee changes — be honest in UI.

No paid proprietary DB required. No secrets committed.
