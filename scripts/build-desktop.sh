#!/usr/bin/env bash
set -euo pipefail
cargo build --release
echo "Desktop binary: target/release/relax"
echo "Run:  RELAX_OPEN=1 ./target/release/relax"
