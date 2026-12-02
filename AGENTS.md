# ACB Market — agent guide

This repository is the ACB Market website: a local-first market terminal with
live charts, an NSE/BSE dashboard, option chain, OI tracker, news, and a
cash-equity paper-trading simulator.

## Run and verify

```bash
npm start       # http://127.0.0.1:5173/
npm test        # paper-engine checks
npm run check   # syntax checks for the Node server and paper engine
./start.sh      # background server + Firefox
```

Use Node.js 24 or newer. The paper engine uses `node:sqlite`, so do not replace
it with an older runtime.

## Structure

```text
public/            browser app: HTML, CSS, JS, vendored charts
public/assets/     css/, js/, and vendor/ after the tidy-up
server/node/       main server: static files, /api proxy, paper trading
server/node/paper/ paper engine, SQLite store, charges, clock, tests
server/rust/       optional static + proxy server (no paper API)
data/              runtime SQLite and logs; ignored
```

Keep the browser app dependency-free. The Node server has no npm dependencies,
and the vendored Lightweight Charts file is the only third-party runtime asset.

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
