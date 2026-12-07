#!/usr/bin/env bash
set -euo pipefail
cargo build --release
export RELAX_OPEN=1
echo "Relax™ starting... opening http://127.0.0.1:8787"
exec ./target/release/relax
