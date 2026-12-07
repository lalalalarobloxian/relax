#!/usr/bin/env bash
set -euo pipefail
cargo build --release
mkdir -p dist
cp src/web/index.html src/web/app.css src/web/app.js src/web/manifest.webmanifest src/web/sw.js dist/
echo "Web build ready in ./dist (PWA installable). Also: cargo run --release serves it at /."
