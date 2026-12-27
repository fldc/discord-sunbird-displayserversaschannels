#!/usr/bin/env bash
set -euo pipefail
cd -- "$(dirname -- "$0")"
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --release --target wasm32-unknown-unknown -p display-servers-as-channels
cargo run --locked --quiet -p pack
