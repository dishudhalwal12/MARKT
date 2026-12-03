#!/usr/bin/env bash
# Build the web frontend into a staged Tauri dist without touching the
# committed web/WASM assets. A production mobile build must point at a
# reachable MARKT backend.
set -euo pipefail
here="$(cd "$(dirname "$0")/.." && pwd)"
out="$here/src-tauri/dist"

if [ -z "${MARKT_API_BASE_URL:-}" ]; then
  printf 'MARKT_API_BASE_URL is required for a packaged Tauri build.\n' >&2
  printf 'Example: MARKT_API_BASE_URL=https://markt.example.com npm run build:tauri-frontend\n' >&2
  exit 2
fi

if [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi

rm -rf "$out"
mkdir -p "$out"
cp -R "$here/public/." "$out/"
rm -rf "$out/assets/wasm"

cargo build \
  --manifest-path "$here/frontend/Cargo.toml" \
  --target wasm32-unknown-unknown \
  --release

wasm-bindgen \
  --target web \
  --no-typescript \
  --out-dir "$out/assets/wasm" \
  --out-name markt_frontend \
  "$here/frontend/target/wasm32-unknown-unknown/release/markt_frontend.wasm"

printf 'staged Tauri frontend at %s (API: %s)\n' "$out" "$MARKT_API_BASE_URL"
