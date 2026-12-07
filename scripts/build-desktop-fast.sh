#!/usr/bin/env bash
set -euo pipefail
export CARGO_INCREMENTAL=0
cargo build --release
echo "High-speed desktop: target/release/relax"
echo "Run: RELAX_OPEN=1 ./target/release/relax"
