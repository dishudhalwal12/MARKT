#!/usr/bin/env bash
# Start, stop, and inspect the local ACB Market Rust server.
#
#   ./start.sh [port]
#   ./start.sh status
#   ./start.sh stop
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
port="${PORT:-5173}"
if [[ "${1:-}" =~ ^[0-9]+$ ]]; then
  port="$1"
fi
data="$here/data"
# Optional local overrides (gitignored), e.g. ACB_RUST_BIN for a path that is
# allow-listed by an outbound firewall.
if [ -f "$data/launcher.env" ]; then
  # shellcheck disable=SC1091
  . "$data/launcher.env"
fi
pidfile="$data/server.pid"
logfile="$data/server.log"
base="http://127.0.0.1:$port"
binary="${ACB_RUST_BIN:-$here/server/rust/target/release/acb-market-server}"

lan_ip() {
  local candidate ip
  for candidate in en0 en1 en2; do
    ip="$(ipconfig getifaddr "$candidate" 2>/dev/null || true)"
    if [ -n "$ip" ]; then
      printf '%s\n' "$ip"
      return 0
    fi
  done
  ifconfig | awk '/inet / && $2 != "127.0.0.1" { print $2; exit }'
}

is_running() {
  [ -f "$pidfile" ] || return 1
  local pid
  pid="$(cat "$pidfile" 2>/dev/null || true)"
  [ -n "$pid" ] && kill -0 "$pid" 2>/dev/null
}

print_links() {
  printf '  Charts:    %s/\n' "$base"
  printf '  Dashboard: %s/dashboard.html\n' "$base"
  printf '  Paper:     %s/?trade=1\n' "$base"
  if [ "${HOST:-127.0.0.1}" = "0.0.0.0" ]; then
    local ip
    ip="$(lan_ip)"
    if [ -n "$ip" ]; then
      printf '  Network:   http://%s:%s/\n' "$ip" "$port"
    fi
  fi
}

start() {
  mkdir -p "$data"

  if is_running; then
    printf 'ACB Market is already running.\n'
    print_links
    return 0
  fi

  if lsof -nP -iTCP:"$port" -sTCP:LISTEN >/dev/null 2>&1; then
    printf 'Port %s is already in use. Try PORT=5180 %s\n' "$port" "$0" >&2
    return 1
  fi

  if [ -f "$HOME/.cargo/env" ]; then
    # shellcheck disable=SC1091
    . "$HOME/.cargo/env"
  fi
  local built="$here/server/rust/target/release/acb-market-server"
  if command -v cargo >/dev/null 2>&1; then
    (cd "$here" && cargo build --release --quiet --manifest-path server/rust/Cargo.toml)
    if [ -n "${ACB_RUST_BIN:-}" ] && [ "$binary" != "$built" ]; then
      cp "$built" "$binary"
      if command -v codesign >/dev/null 2>&1; then
        codesign --force --sign - --timestamp=none "$binary" >/dev/null 2>&1 || true
      fi
    fi
  elif [ ! -x "$binary" ]; then
    printf 'cargo not found and no built Rust server at %s\n' "$binary" >&2
    return 1
  fi

  (
    cd "$here"
    ACB_PUBLIC_DIR="$here/public" \
      ACB_DATA_DIR="$data" \
      PORT="$port" \
      HOST="${HOST:-127.0.0.1}" \
      nohup "$binary" "$port" >>"$logfile" 2>&1 &
    printf '%s\n' "$!" >"$pidfile"
  )

  local attempt
  for attempt in $(seq 1 80); do
    if curl -fsS "$base/api/health" >/dev/null 2>&1; then
      printf 'ACB Market is live.\n'
      print_links
      printf '  Log:       %s\n' "$logfile"
      if ! curl -fsS -m 6 "$base/api/markets" >/dev/null 2>&1; then
        printf 'Warning: the server is up but the upstream API check failed.\n' >&2
        printf 'If you use an outbound firewall (LuLu, Little Snitch), allow:\n  %s\n' "$binary" >&2
      fi
      open -a Firefox "$base/" >/dev/null 2>&1 || open "$base/" >/dev/null 2>&1 || true
      return 0
    fi
    sleep 0.25
  done

  printf 'The server did not become healthy. Recent log output:\n' >&2
  tail -40 "$logfile" >&2 || true
  return 1
}

stop() {
  if ! is_running; then
    rm -f "$pidfile"
    printf 'ACB Market is not running.\n'
    return 0
  fi
  local pid attempt
  pid="$(cat "$pidfile")"
  kill "$pid" 2>/dev/null || true
  for attempt in $(seq 1 20); do
    kill -0 "$pid" 2>/dev/null || break
    sleep 0.1
  done
  kill -9 "$pid" 2>/dev/null || true
  rm -f "$pidfile"
  printf 'ACB Market stopped.\n'
}

action="${1:-start}"
case "$action" in
  start | stop | restart | status | logs) ;;
  *)
    if [[ "$action" =~ ^[0-9]+$ ]]; then
      port="$action"
      action="start"
    else
      printf 'usage: %s [port] | status | stop | restart | logs\n' "$0" >&2
      exit 2
    fi
    ;;
esac

case "$action" in
  start) start ;;
  stop) stop ;;
  restart)
    stop
    start
    ;;
  status)
    if is_running; then
      printf 'ACB Market is running (pid %s).\n' "$(cat "$pidfile")"
      print_links
    else
      printf 'ACB Market is not running.\n'
    fi
    ;;
  logs) tail -f "$logfile" ;;
esac
