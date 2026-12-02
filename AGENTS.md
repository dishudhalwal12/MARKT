# ACB Market — agent guide

This repository is the ACB Market website: a local-first market terminal with
live charts, an NSE/BSE dashboard, option chain, OI tracker, news, and a
cash-equity paper-trading simulator.

## Run and verify

```bash
npm start             # Rust server: http://127.0.0.1:5173/
npm test              # Rust unit tests
npm run check         # cargo check (server and WASM frontend)
npm run build:frontend # rebuild Rust/WASM assets
./start.sh            # build + background server + Firefox
```

The server, paper engine, and browser application are Rust. The frontend is
compiled to WebAssembly into `public/assets/wasm/`; the vendored TradingView
Lightweight Charts file is the only third-party browser runtime.

## Structure

```text
public/            browser app: HTML, CSS, JS, vendored charts
public/assets/     css/, js/, and vendor/ after the tidy-up
frontend/          Rust/WASM browser application
public/assets/wasm/ compiled frontend (committed so the server runs standalone)
server/rust/       Rust server: static files, /api proxy, paper trading
server/rust/src/paper/
                   paper engine, SQLite store, charges, clock, tests
data/              runtime SQLite and logs; ignored
```

Keep the Rust server and frontend free of npm runtime dependencies. The
vendored Lightweight Charts file is the only third-party browser runtime asset;
it is called from Rust through `web-sys`/JS interop.

## Rules

- Keep runtime state in `data/`. It is gitignored.
- Do not commit `rea/`, `market-easy/`, captures, databases, logs, or build
  output. They are local reference material, not part of the site.
- Do not add secrets, private tokens, or authenticated upstream calls. The
  market feed is public.
- Preserve the upstream proxy behavior: SSE must stream through, and `/api/*`
  responses must remain same-origin for the browser.
- Keep paper trading simulated. It must never place a real order.

## Parallel agents

`main` is integration-only. Read [ORCHESTRA.md](ORCHESTRA.md) before starting,
work on `agent/<agent>/<task>`, and claim it in
`.agents/orchestra/ACTIVE.md`. Integrate only when the human explicitly asks,
with `main` authoritative in conflicts. See `ORCHESTRA.md` for commands.
