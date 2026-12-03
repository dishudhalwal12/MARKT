# MARKT

Local-first market terminal for Indian markets: live charts, an NSE/BSE
dashboard, option chain, OI tracker, market news, and a cash-equity paper
trading simulator.

Everything runs from your machine. The browser talks to this server, and the
server proxies public `marketseasy.in` endpoints so the upstream's missing CORS
headers do not block the page.

> Personal analysis only. Not a licensed market-data feed. Not for order
> execution. Not affiliated with Marketseasy.

## Quick start

The server, paper-trading engine, and browser application logic are Rust. The
frontend is compiled to WebAssembly; the prebuilt assets are committed, so the
app runs without a frontend build step. Install the **Rust toolchain** (stable)
and run:

```bash
npm start
```

`npm start` runs the Rust server on <http://127.0.0.1:5173/>. The browser
application is Rust/WASM in `frontend/`, served from `public/assets/wasm/`.
HTML and CSS remain the markup/styles, and the vendored TradingView
Lightweight Charts engine remains a third-party JS library called from Rust.

To rebuild the frontend after changing Rust code:

```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.130
npm run build:frontend
```

Then open:

- **Live charts** — http://127.0.0.1:5173/
- **Market dashboard** — http://127.0.0.1:5173/dashboard.html
- **Paper trading** — open a chart, click the paper-trading button in the rail,
  or append `?trade` to the charts URL.

Or use the launcher, which starts the server if needed and opens Firefox:

```bash
./start.sh
```

Stop it with:

```bash
./start.sh stop
```

### Watch from another device on the LAN

```bash
HOST=0.0.0.0 npm start
```

Then open `http://<this-machine-ip>:5173/` from the other device. If it does
not connect, allow `markt-server` through the macOS firewall
(**System Settings → Network → Firewall**) or your outbound firewall (LuLu,
Little Snitch, etc.).

The server is read-only apart from the local paper-trading API. There is no
login; anyone who can reach it can view the dashboard and use that local paper
account. Keep it on a trusted network.

## What is included

### Live charts

- Symbol search, watchlist categories, and click-to-load rows for indices,
  Indian/US stocks, F&O, MCX, forex, and crypto.
- Timeframes `1s`, `5s`, `1m`, `5m`, `15m` on the pill row (keys `1`–`7`:
  1s, 5s, 1m, 5m, 15m, 1h, 1D).
- **Custom intervals** — the `Custom` menu takes any length and unit (seconds,
  minutes, hours, days, weeks, months), so 2m, 7m, 90m, 3h, and 2D charts all work.
  Feed-native lengths (1/2/3/5/10/15/30/45m, 1–4h, 1D, 1W, 1M, 3M) come straight
  from upstream; anything else is aggregated from the finest feed interval that
  divides it, with intraday buckets anchored to the 09:15 IST open. The choice is
  remembered in `localStorage`.
- Candles, bars, line, and area chart types.
- Volume, EMA 20/50, SMA 200, Bollinger Bands, VWAP, RSI, and MACD.
- Ranges, backward paging with `before=`, go-to-realtime, crosshair OHLC,
  horizontal price line, zoom/reset, PNG export, and fullscreen.
- Multi-chart layouts (1 / 2 / 4 / 6 / 8 panes).
- Live ticker via SSE, quotes while the market is open, and a source-delay
  label (`Live` vs `Delayed 15m`).

### Market dashboard

- NSE/BSE index quotes, top gainers, FII/DII flows, option chain, OI tracker,
  and news.
- Option-chain cache and SSE updates from the upstream.

### Paper trading

- Cash-equity only: NSE/BSE `MIS` and `CNC`.
- Market, limit, and stop orders; margin, charges, slippage, and stale-quote
  handling.
- Positions, holdings, order book, trade book, P&L, and session report.
- Automatic MIS square-off and a SQLite ledger under `data/`.
- This is a simulator. It does not place real orders.

## Mobile and Tauri v2

The web build stays the primary experience. On screens up to 768px (and short
landscape phones) MARKT switches to a mobile shell: compact chart header,
single-row timeframe strip, fixed frosted bottom navigation, slide-up
watchlist/paper/tools sheets and stacked cards for tables. Desktop above 768px
keeps the existing layout.

### Web

```bash
npm start
```

### iOS Simulator

Prerequisites: Xcode with an installed simulator runtime, Rust targets, and
Tauri CLI v2.

```bash
cargo install tauri-cli --version 2.13.0 --locked
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
cargo tauri ios init          # once, after cloning (generated project is ignored)
cargo tauri ios dev           # starts the Rust server and opens the simulator
```

Tauri starts `npm run build:frontend` and the server on `0.0.0.0:5173`, then
replaces the localhost dev URL with your Mac's LAN address. If the dev server
is already running, stop it first.

### Android Emulator

Prerequisites: JDK 17+, Android Studio, Android SDK platform/build-tools, NDK,
`ANDROID_HOME`, `NDK_HOME`, the Android Rust targets, and Tauri CLI v2.

```bash
rustup target add aarch64-linux-android armv7-linux-androideabi \
  i686-linux-android x86_64-linux-android
cargo tauri android init      # once, after the SDK/NDK are configured
cargo tauri android dev
```

Android debug builds allow cleartext HTTP for the local dev server. Release
builds require an HTTPS MARKT server.

### Packaged builds

Packaged Tauri apps load the UI from the app bundle, so `/api/*` is not the
MARKT server. Bake the reachable backend origin in at build time:

```bash
MARKT_API_BASE_URL=https://markt.example.com cargo tauri ios build
MARKT_API_BASE_URL=https://markt.example.com cargo tauri android build
MARKT_API_BASE_URL=http://127.0.0.1:5173 cargo tauri build   # desktop
```

`scripts/build-tauri-frontend.sh` builds a separate staged frontend under
`src-tauri/dist/`; the committed `public/assets/wasm/` remains a same-origin
web build. `/api/*` on the Rust server now returns CORS headers for
`tauri://localhost`, `http(s)://tauri.localhost`, and localhost development
origins, including OPTIONS preflights. SSE is not buffered or altered.

### Storage and auth check

The current workspace stores only `localStorage` keys (`markt.iv`,
`markt.mine`, `markt.indColors`, optional `markt.apiBase`). There is no
IndexedDB database, Google OAuth flow, or `HttpOnly` cookie session. Tauri
WebViews support localStorage and IndexedDB, so the existing workspace
persists. If account auth is added later, use a deep link and a bearer token
(or a same-origin proxy) rather than cross-origin HttpOnly cookies.

IPO GMP is intentionally not included: the repository has no IPO/GMP endpoint
and the navigation does not show a placeholder tab.

## Structure

```text
.
├── public/                     # Browser shell (HTML/CSS + vendored runtime)
│   ├── index.html              # Live Charts
│   ├── dashboard.html          # Markets / options / OI / news
│   ├── favicon.svg
│   └── assets/
│       ├── css/
│       │   ├── styles.css      # Shared dashboard shell
│       │   ├── charts.css      # Charts page and multi-pane layout
│       │   ├── trade.css       # Paper-trading dock
│       │   └── mobile.css      # Mobile shell, bottom nav and sheets
│       ├── js/boot.js          # WASM module loader
│       └── vendor/lightweight-charts.js
├── frontend/                   # Rust/WASM browser application
│   ├── Cargo.toml
│   ├── build.rs                # Bakes MARKT_API_BASE_URL for Tauri builds
│   └── src/
│       ├── lib.rs              # WASM entry point
│       ├── config.rs           # API/stream URL resolver + haptics hook
│       ├── charts.rs           # Charts page, panes, indicators, quotes
│       ├── trade.rs            # Paper-trading dock and order sheet
│       ├── dashboard.rs        # Markets, option chain, OI, news
│       ├── chart_api.rs        # Lightweight Charts interop + ResizeObserver
│       └── state.rs, util.rs
├── src-tauri/                  # Tauri v2 shell (desktop, iOS, Android)
│   ├── tauri.conf.json
│   ├── Cargo.toml
│   ├── capabilities/
│   └── icons/
├── public/assets/wasm/         # Compiled frontend (committed)
├── server/
│   └── rust/                   # Rust server
│       ├── Cargo.toml
│       ├── Cargo.lock
│       └── src/
│           ├── main.rs         # Static server + API proxy + CORS + paper route
│           └── paper/          # Engine, SQLite store, charges, clock
├── data/                       # Ignored: SQLite database and logs
├── licenses/
│   └── Apache-2.0.txt          # Lightweight Charts license
├── start.sh
├── package.json
└── README.md
```

## Configuration

| Variable | Default | Purpose |
|---|---|---|
| `PORT` | `5173` | HTTP port |
| `HOST` | `127.0.0.1` | Bind address; use `0.0.0.0` for LAN |
| `MARKT_UPSTREAM` | `https://marketseasy.in` | Upstream API origin |
| `MARKT_DATA_DIR` | `<repo>/data` | SQLite and runtime data directory |
| `MARKT_API_BASE_URL` | unset | Build-time backend origin for packaged Tauri builds; web falls back to same-origin relative paths |

## Scripts

```bash
npm start             # Rust server (static + proxy + paper trading)
npm test              # Rust unit tests
npm run check         # cargo check for server and WASM frontend
npm run check:tauri   # cargo check for the Tauri shell
npm run build:frontend # rebuild public/assets/wasm/
npm run build:tauri-frontend # stage a Tauri frontend (requires MARKT_API_BASE_URL)
./start.sh            # Build/start in the background, open Firefox
./start.sh status
./start.sh stop
```

The Rust server lives in `server/rust/` and is the complete implementation,
including `/api/paper/*`. The browser application lives in `frontend/` and is
compiled to `public/assets/wasm/`. See `server/rust/README.md`.

## Local-only material

The reverse-engineering checkout and any upstream reference clone are kept
outside this site. The `.gitignore` reserves these local paths:

```text
rea/          # REA reverse-engineering checkout
market-easy/  # local reference/capture workspace
```

They are intentionally not tracked, packaged, or deployed.

### macOS firewall

This is a local server that makes outbound HTTPS requests to the market feed.
If the UI loads but quotes/paper fills do not arrive, allow
`server/rust/target/release/markt-server` in your outbound firewall
(LuLu, Little Snitch, etc.). The proxy and paper engine both use that binary.

## Data and limitations

- Bars and quotes come from `marketseasy.in`'s public endpoints. History is
  limited by what the upstream returns; the chart pages backwards with
  `before=` when it can.
- Index bars carry `v: 0`, so the volume histogram is hidden for indices.
- The feed accepts only a fixed whitelist of intervals and rejects anything below
  one minute, so **`1s`/`5s` candles have no history**: they are built from live
  price samples (~3 s resolution) kept in memory, start empty, only fill while the
  market is open, and reset on reload. Short sampling gaps are held flat so the
  time axis keeps its true scale.
- Drawing tools beyond a horizontal line, alerts, replay, and the upstream AI
  analysis are not cloned; those buttons are disabled on purpose.
- The paper account is local and simulated. All prices are indicative.
- Do not use this for real order execution or investment decisions.

## Third-party software

The charts use **TradingView Lightweight Charts** 5.0.9, licensed under
Apache-2.0. See `THIRD_PARTY_NOTICES.md` and `licenses/Apache-2.0.txt`.

The MARKT application code has no runtime npm dependencies.
