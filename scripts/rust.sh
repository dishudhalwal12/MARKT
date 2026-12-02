#!/usr/bin/env bash
# Run cargo, loading rustup's environment when the shell has not done so.
set -euo pipefail
if ! command -v cargo >/dev/null 2>&1 && [ -f "$HOME/.cargo/env" ]; then
  # shellcheck disable=SC1091
  . "$HOME/.cargo/env"
fi
exec cargo "$@"
