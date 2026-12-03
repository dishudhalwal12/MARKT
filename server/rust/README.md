# Rust server

The full MARKT server: document shells and stylesheets compiled into the
binary (`src/web/`), the remaining browser assets, the `marketseasy.in` API
proxy (including SSE), and the paper-trading engine backed by SQLite. The
browser application is the Rust/WASM build in `frontend/`, served from
`public/assets/wasm/`. The repository ships no `.html` or `.css` files; the
markup and stylesheet bytes live in `src/web/` and are pinned by
`web::tests::golden_bytes`.

## Build and run

From the repository root:

```bash
cargo run --release --manifest-path server/rust/Cargo.toml
```

Or use the repository launcher:

```bash
./start.sh          # background + open Firefox
./start.sh status
./start.sh stop
```

The default address is <http://127.0.0.1:5173/>. Pass a port argument or set
`PORT`.

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `PORT` | `5173` | HTTP port |
| `HOST` | `127.0.0.1` | Bind address (`0.0.0.0` for LAN) |
| `MARKT_UPSTREAM` | `https://marketseasy.in` | Upstream API origin |
| `MARKT_PUBLIC_DIR` | `<repo>/public` | Static browser app |
| `MARKT_DATA_DIR` | `<repo>/data` | SQLite and runtime data |
| `MARKT_RUST_BIN` | built binary | Launcher-only: copy/run the fresh build at this path (useful for an allow-listed firewall path) |

The paper database is `$MARKT_DATA_DIR/paper.db`. It uses the same schema as the
original engine, so an existing account carries over.

## What is implemented

- `/`, `/index.html`, `/dashboard`, and `/dashboard.html` served from the
  `web` constants, plus `/assets/css/*.css`, with the same MIME types,
  `no-cache` revalidation, and security headers as the original server.
- The favicon, vendored Lightweight Charts, and compiled WASM from
  `public/`, with vendor assets cached immutably.
- `/api/health`.
- `/api/paper/*`: bootstrap/account, SSE stream, orders (place/cancel/modify),
  reset, session report, charges, and tick.
- `/api/*`: streaming reverse proxy to the upstream. SSE is passed through
  without buffering and `x-upstream-cache` / `x-upstream-ms` are surfaced.
- A 1.5 s paper-trading tick: day-order expiry, MIS square-off, pending-order
  fills, missions and XP.
- IST market clock, cash-equity charges, 5x MIS margin, 2 bps slippage.

## Tests

```bash
cargo test --release --manifest-path server/rust/Cargo.toml
```

The tests cover charge rounding, IST sessions, tick rounding, Indian number
grouping, and position accounting.

## Notes

- The paper engine is a simulator. It never places a real order.
- The proxy follows upstream responses; it does not add CORS headers.
- On macOS, outbound firewalls such as LuLu can block a newly built unsigned
  binary. Allow `server/rust/target/release/markt-server` (or disable the
  block for this app) if the UI loads but live data/paper quotes do not.
