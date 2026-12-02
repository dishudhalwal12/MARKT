#!/usr/bin/env bash
# Build the Rust/WASM frontend into public/assets/wasm/.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi
cargo build --manifest-path "$here/frontend/Cargo.toml" --target wasm32-unknown-unknown --release
wasm-bindgen \
  --target web \
  --no-typescript \
  --out-dir "$here/public/assets/wasm" \
  --out-name markt_frontend \
  "$here/frontend/target/wasm32-unknown-unknown/release/markt_frontend.wasm"
echo "wrote public/assets/wasm/"
