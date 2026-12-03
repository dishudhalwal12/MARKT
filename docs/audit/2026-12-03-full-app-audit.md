# MARKT full application audit

**Status:** read-only audit + remediation plan. No application code changed.
**Branch:** `agent/lead/full-audit-market-data`
**Date:** 2026-12-03 (IST)
**Baseline:** `82ed14e` (`origin/main`)
**Companion:** [Direct market data: Yahoo, Upstox, and how to scale it](../market-data/2026-12-03-direct-yahoo-upstox.md)

---

## 1. Executive summary

MARKT is a genuinely impressive **local prototype**: a complete Rust server,
a Rust/WASM frontend, live charts, a dashboard, and a simulated cash-equity
desk with charges, margin, MIS square-off and a SQLite ledger. The engineering
taste is good: no npm runtime, no secrets, same-origin API, a disciplined
paper-trading domain model, and golden tests for the compiled document shells.

It is **not production-ready as a public multi-user terminal**. Five issues
dominate:

1. **The data path is O(users), not O(1).** Every browser opens its own
   upstream SSE connection and polls upstream REST endpoints; the server is a
   1:1 proxy (`server/rust/src/main.rs:177-254`). One chart tab is roughly
   1.4 upstream requests/second plus a long-lived connection; a dashboard and a
   paper dock add more. At a few hundred users the upstream will rate-limit or
   ban the server, and there is no cache, queue or fallback.
2. **Order execution is not transactional.** A fill writes the ledger, holding
   or position, trade and order status in separate autocommits, with no lock or
   conditional claim (`paper/engine.rs:867-1039`, `paper/store.rs:277-430`).
   Concurrent requests can double-fill or resurrect a cancelled order, and a
   mid-fill error leaves the books inconsistent.
3. **MIS square-off can fail silently and never retry.** The "done" marker is
   written before positions are closed, and positions without a fresh quote
   are skipped (`paper/engine.rs:1113-1133`, `:1236-1247`).
4. **Stale prices are treated as real.** Quote age is checked only at
   placement, never at fill; missing quotes mark positions at average price, so
   an upstream outage shows a flat P&L (`paper/engine.rs:753-762`,
   `:438-467`). The stale threshold is also 5 minutes, far too loose for a
   market-hours fill.
5. **The public data posture is unlicensed.** The app is a public proxy for a
   third-party feed, and the proposed direct Upstox/Yahoo routes are private-use
   only. Serving them publicly is a legal problem before it is an engineering
   problem. See the companion document for the evidence and the licensed path.

Everything else is fixable in place. The paper domain model, the UI, and the
build are worth keeping; the data plane, transaction boundaries, operations and
tests need a deliberate pass.

### Top 10 changes

| # | Change | Why |
|---|---|---|
| 1 | One upstream ingest per source, shared cache, fan-out to browsers | Removes O(users) upstream load and 429/ban risk |
| 2 | Serialize the order lifecycle; `BEGIN IMMEDIATE`; conditional status claim | Stops double fills and inconsistent books |
| 3 | Make square-off idempotent and retryable; mark done only after success | MIS risk actually works |
| 4 | Enforce quote freshness at fill; surface stale data; stop avg fallback | Honest P&L and safe fills |
| 5 | Default to loopback; token/Origin checks when exposed; CSP | A LAN device cannot reset the account |
| 6 | Proxy timeouts, size/concurrency caps, method allowlist, no debug headers | A slow/huge upstream cannot exhaust the VPS |
| 7 | Move SQLite behind a writer task/`spawn_blocking`; transactions and aggregates | Stops tokio worker stalls and poison panics |
| 8 | Frontend: one poller with timeout + generation tokens; incremental indicators | Fixes stacked requests, wrong-pane quotes and freezes |
| 9 | Track CI and gate on fmt/clippy/audit/tests/wasm rebuild | The repo currently has no CI at all |
| 10 | Licensing/entitlement layer before any public deployment | The only durable path to scale |

---

## 2. Scope and method

### 2.1 Scope

- `server/rust/src/main.rs` — routing, proxy, static assets, DNS/client setup.
- `server/rust/src/paper/*` — engine, SQLite store, charges, clock, tests.
- `server/rust/src/web/*` — compiled HTML/CSS shells and golden tests.
- `frontend/src/*` — charts, trade dock, dashboard, state, utilities, chart
  interop.
- `package.json`, `scripts/*`, `start.sh`, `README.md`, `AGENTS.md`,
  `ORCHESTRA.md`, `.gitignore`, `.github/workflows/ci.yml`, Cargo manifests.
- The supplied production design (the "MARKT — Production System Design &
  $0/Month Infrastructure Plan") as a requirements document.

Out of scope: the Tauri/mobile branches, the REA reference checkout, and the
MarketEasy clone (not present in this checkout). External facts are cited in
the companion document.

### 2.2 Method

- Static reading of every Rust source file in scope, with line-level citations.
- Targeted greps for timers, network calls, SQL, HTML sinks, unwraps, panics
  and headers.
- `npm test` and `npm run check` on `agent/lead/full-audit-market-data`.
- Live probes of Yahoo endpoints (2026-12-03) and reading of current Upstox
  policy/limits docs; links and excerpts in the companion document.
- Arithmetic capacity estimates from the actual poll intervals; no load test
  was run. These are labelled as estimates, not measurements.

### 2.3 Baseline results

```text
npm test   -> 10 passed; 0 failed
npm run check -> server ok; frontend ok (21 warnings)
wasm       -> 1,043,514 bytes (276,482 gzip); glue 55,907; vendor 182,311
source     -> 10,499 Rust lines across server + frontend
tests      -> 10 server unit tests; 0 frontend tests
ci         -> .github/ is gitignored and untracked; GitHub runs nothing
```

The 10 tests cover charges (2), clock (3), engine formatting/accounting (2) and
shell bytes (3). There are no store, HTTP, SSE, proxy, concurrency, frontend or
end-to-end tests.

---

## 3. System snapshot

```text
                       ┌──────────────────────────────────────┐
  Browser (Rust/WASM)  │ charts · dashboard · paper dock      │
                       │ localStorage: markt.iv/.mine/.indColors│
                       └───────────────┬──────────────────────┘
                                       │ same-origin fetch + SSE
                       ┌───────────────▼──────────────────────┐
                       │ axum server (single process)          │
                       │  /api/*  ── proxy 1:1 ──┐             │
                       │  /api/paper/* ── SQLite │             │
                       │  /api/health            │             │
                       └─────────────────────────┼─────────────┘
                                                 │ HTTPS/SSE
                                       ┌─────────▼─────────┐
                                       │ marketseasy.in    │
                                       │ (Upstox keys +    │
                                       │  Yahoo tickers)   │
                                       └───────────────────┘
```

| Property | Current value |
|---|---|
| Language/runtime | Rust 2021, axum 0.8, tokio, reqwest, rusqlite; WASM frontend |
| Persistence | One SQLite file in `data/paper.db` (WAL); no migrations table |
| Auth | None; README says "There is no login" |
| Sessions | Process-local; no Redis |
| Upstreams | One: `MARKT_UPSTREAM`, default `https://marketseasy.in` |
| Symbols | 15 hard-coded (7 Upstox-style, 8 Yahoo-style) + upstream search |
| Product features | Charts, dashboard, option chain, OI, news, paper cash equity |
| Missing plan features | Auth, IPO GMP, blogs, algo/ML, workspace sync, Postgres, cloud |
| Deployment | Local only; `start.sh` + `npm start`; no container, proxy, or CI |

### 3.1 Health scorecard

| Area | Grade | Comment |
|---|---|---|
| Product breadth (local) | **A−** | Charts + dashboard + paper in one binary; unusual for a prototype |
| Paper domain model | **B** | Charges, margin, MIS, sessions, ledger — good bones, unsafe edges |
| Data architecture | **D** | 1:1 proxy, no cache, no fan-out, single origin |
| Transactional integrity | **D** | Multi-step writes without transactions or claims |
| Security posture | **D+** | Local-only by default; no auth/limits/CSP if exposed |
| Performance (frontend) | **C−** | O(n²) indicator path, stacked polls, listener leaks |
| Observability | **F** | No metrics, no structured logs, health always green |
| Testing | **D** | 10 unit tests, no integration/frontend/CI |
| Documentation | **B+** | README and AGENTS are clear; drift from new Rust shells |
| Legal readiness | **F** | Unlicensed redistribution; direct feeds are private-use only |

---

## 4. Findings

Severity: **P0** = data/accounting integrity or launch blocker; **P1** = serious
security, availability or correctness; **P2** = hardening and quality;
**P3** = polish.

### 4.1 P0 — ship blockers

#### A-01 · Per-client upstream fan-out

**Evidence.** `/api/{*rest}` proxies every request to the upstream with one
reqwest call; SSE is passed through 1:1 (`server/rust/src/main.rs:177-254`,
`:218-229`). The charts page opens its own `/api/live`
(`frontend/src/charts.rs:465`), the dashboard another
(`frontend/src/dashboard.rs:276`), and the paper dock a third
(`frontend/src/trade.rs:927`). Charts poll `/api/charts/latest` per pane every
1.5 s (1 s in tick mode) and quotes every 3 s
(`frontend/src/charts.rs:283-301`, `:1709-1775`); the dashboard polls the
option chain every 3 s while open (`frontend/src/dashboard.rs:101-107`); the
paper dock refreshes bootstrap about every 0.9–2.1 s
(`frontend/src/trade.rs:1247-1274`).

**Impact.** Upstream load scales with users, not with symbols. Ten chart tabs
are ~14 upstream requests/second plus 10 long-lived SSE connections; 1,000 tabs
are thousands of requests/second. There is no shared cache or queue, no
backoff, and no fallback. The upstream can rate-limit or block the VPS, and a
slow upstream propagates directly to every user.

**Fix.** One ingest task per source; in-memory quote map; shared cache for
slow-moving endpoints (`/markets`, `/option-chain`, news, FII/DII); server-side
SSE hub with a bounded broadcast and conflation. This is the core of the
companion document's target architecture.

**Effort.** 5–8 dev-days for a minimal hub over the existing proxy; more for a
true multi-source ingestor.

#### A-02 · Non-transactional order lifecycle and double-fill race

**Evidence.** `fill_order` writes the cash ledger, charges, holding/position,
trade, and finally the order status as separate autocommits
(`server/rust/src/paper/engine.rs:867-1039`; store inserts at
`paper/store.rs:277-291`, `:342-357`, `:404-430`). Only `reset()` uses a
transaction (`paper/store.rs:589-598`). The status check is a stale read at the
top of `fill_order` (`paper/engine.rs:873-875`); there is no per-order lock or
conditional `UPDATE ... WHERE status='OPEN'`. `tick`, `cancel_order`,
`modify_order` and `place_order` can interleave (`paper/engine.rs:1055-1066`,
`:1096-1100`, `:1249-1257`).

**Impact.** Two concurrent triggers (a tick and an SSE-triggered request, or two
API calls) can fill the same order twice; a cancel racing a fill can resurrect
it; an error halfway through leaves cash/positions/trades inconsistent with no
repair path. This is the most serious correctness bug in the product.

**Fix.** Serialize the account lifecycle (one async mutex per paper account, or
a DB actor). Claim the order atomically (`UPDATE orders SET status='FILLING'
WHERE id=? AND status='OPEN'`), then write all rows in one `BEGIN IMMEDIATE`
transaction with rollback on error. Add an idempotency key to
`POST /api/paper/orders` and a reconciliation test that hammers place/cancel.

**Effort.** 2–4 dev-days including tests.

#### A-03 · MIS square-off fails open and never retries

**Evidence.** `square_off` writes `squareoff_day` before doing any work
(`paper/engine.rs:1113-1115`); positions without a quote are skipped
(`:1128-1133`); the 15:15 trigger refuses to run again once the marker matches
today (`:1236-1247`). The overnight branch closes at whatever the last quote
was, with no freshness check (`:1215-1222`).

**Impact.** A feed hiccup at 15:15 can leave MIS positions open overnight while
the app reports square-off as done. P&L and risk rules become wrong, which is
exactly the failure a paper-trading product must not have.

**Fix.** Close each position transactionally; only set the day marker after all
positions are closed (or store per-position completion); retry with backoff;
treat a missing/stale quote as an explicit `SQUARE_OFF_FAILED` state with an
alert; never use a stale price without labelling it.

**Effort.** 1–2 dev-days.

#### A-04 · Stale quotes and silent average-price marking

**Evidence.** Placement checks `quote.at` only if present, with a 5-minute
threshold (`paper/engine.rs:48`, `:753-762`). `fill_order` never checks age
(`:867-1039`). `compute_account` falls back to `position.avg` / `holding.avg`
when no quote exists (`:438-441`, `:464-467`).

**Impact.** After an upstream outage, positions appear flat instead of stale,
and a limit/SL order can fill against an old price. The 5-minute threshold is
far too loose for an instrument that moves in seconds.

**Fix.** Enforce quote age at fill (e.g. 5 s during market hours, configurable);
distinguish `SIMULATED` (market closed) from `STALE`; stop the avg fallback or
mark it explicitly (`priced: false`); expose quote age in the snapshot and UI.

**Effort.** 1–2 dev-days.

#### A-05 · Unlicensed redistribution and no entitlement gate

**Evidence.** The server proxies a public third-party feed, and the frontend
already speaks `upstox:` and `yahoo:` symbol IDs. The forward plan is to use
those sources directly. Upstox's API Usage Policy forbids showing Upstox data
to other users and forbids paper/educational platforms; Yahoo's terms forbid
automated collection and redistribution. See the companion document §2 for
quotations and links.

**Impact.** A public deployment is exposed to account termination, takedown and
vendor claims, independent of how good the code is. The $0/month plan becomes
a legal liability if it ships before licensing.

**Fix.** Add a licence class to the symbol master (`private`, `delayed_public`,
`licensed_realtime`) and an entitlement check before any symbol is served.
Default to local/private mode. Do not enable a public source without a written
agreement. This is a product decision, not a refactor.

**Effort.** 3–5 dev-days for the gate; legal work in parallel.

### 4.2 P1 — serious issues

#### A-06 · LAN exposure without auth, Origin or Host checks

**Evidence.** `HOST=0.0.0.0` is documented (`README.md:59-66`); there is no
auth, no CSRF protection, no `Origin`/`Host` validation and no rate limit on
mutations (`server/rust/src/main.rs:103-113`; `paper/engine.rs:1342-1416`). The paper API can
reset capital, place orders and trigger ticks.

**Impact.** Anyone on the LAN (or a DNS-rebinding page, if a browser is
tricked) can wipe or manipulate the paper account. The README warns about a
trusted network, but the API itself does not enforce it.

**Fix.** Bind loopback by default; if `HOST` is not loopback, require a
one-time token (header or cookie) and validate `Origin`/`Host` on mutations;
add a CSP once the shells are stable. Document the exposed mode as
authentication-required.

**Effort.** 1–2 dev-days.

#### A-07 · Proxy has no timeouts, size caps or method allowlist

**Evidence.** `proxy()` sends a GET with no `.timeout()`, buffers non-SSE
bodies fully, has no response-size or concurrency limit, always uses GET even
for other methods, and returns `x-upstream-cache`/`x-upstream-ms` plus raw
error text (`server/rust/src/main.rs:195-264`). The paper body is capped at
64 KB (`paper/engine.rs:1697-1706`), but the proxy is not.

**Impact.** A slow or huge upstream response pins memory/FDs; many tabs can
exhaust the process; internal timing and error details leak; unsupported
methods silently become GET. On a public deployment this is a cheap DoS.

**Fix.** Allow GET/HEAD only (405 otherwise), add connect/read/total timeouts,
cap response size and concurrent upstream calls, strip debug headers, return
generic client errors with a correlation ID, and add a circuit breaker.

**Effort.** 1–2 dev-days.

#### A-08 · SQLite single mutex blocks the async runtime

**Evidence.** `Store` is `Arc<Mutex<Connection>>` (`paper/store.rs:110-111`,
`:239-246`); rusqlite calls are synchronous and run directly inside async
handlers and the 1.5 s tick (`paper/engine.rs:1200-1258`). There is no busy
timeout, no transaction around fills, `cash()` scans the full ledger, and a
poisoned mutex panics on unwrap (`store.rs:244-245`).

**Impact.** Under load, tokio worker threads block on SQLite; a panic in one
handler poisons the connection for every subsequent request. The idle tick
issues several queries every 1.5 s even with no orders.

**Fix.** Move SQLite behind a dedicated writer task/`spawn_blocking`; add
`busy_timeout`, WAL checkpointing and retention; replace full scans with
aggregates; batch tick writes; recover from poisoning with a new connection or
`parking_lot`.

**Effort.** 3–5 dev-days.

#### A-09 · Tick failure amplification

**Evidence.** The tick ignores the batch quote result and then calls
`try_fill` per open order; each `try_fill` can refetch its symbol with a 6 s
timeout, serially, up to 200 orders (`paper/engine.rs:1249-1257`, `:345-353`,
`:320`; the 200 cap is `store.rs:395-402`).

**Impact.** One upstream outage freezes the ticker for minutes and turns a
single failure into up to 200 upstream requests. This is exactly the wrong
behaviour during a market-wide network problem.

**Fix.** Pass the already-fetched quote map into `try_fill`; fail fast with a
circuit breaker; never block the whole tick on one symbol; add jittered retry.

**Effort.** 1 dev-day.

#### A-10 · Order validation gaps

**Evidence.** Price/trigger are checked `> 0` before tick rounding, so values
like 0.01–0.024 become 0.0 and are accepted; the zero reference produces a
zero-notional estimate and a permanently unfillable order
(`paper/engine.rs:716-730`, `:769-782`). MIS fills do not recheck available
margin (`:973-1017`). Client-supplied `ticker`/`name` are stored verbatim
(`:826-827`). Limit prices are not checked against LTP or circuit bands.

**Impact.** Garbage orders, misleading margin, and (if the UI later trusts
stored metadata) spoofed instrument labels. The missing fill-time margin check
can drive `available` negative when a stop gaps.

**Fix.** Reject non-positive/non-tick values *after* rounding; validate ticker
and name against the symbol master; recheck margin under the same lock as the
fill; add circuit-band sanity checks.

**Effort.** 1–2 dev-days.

#### A-11 · Frontend main-thread O(n²) indicators and full repaints

**Evidence.** Bollinger bands call `times.iter().position` inside a loop over
bars, then scan 20 closes (`frontend/src/charts.rs:1340-1352`); every full
`setData` rebuilds all indicators (`:1112-1188`). At the 5,000-tick cap this is
millions of comparisons per repaint. Each pane also polls independently with no
in-flight guard (`:283-301`), and `fetch_json` has no timeout
(`frontend/src/util.rs:295-308`).

**Impact.** 1 s charts with eight panes will freeze the main thread; a slow
upstream stacks requests and repaints out of order.

**Fix.** Precompute a time→index map (or walk in step), cache indicator arrays,
update only the last bar; one merged poll for all panes; `AbortController` with
a timeout; an in-flight flag per pane.

**Effort.** 3–5 dev-days.

#### A-12 · Async races show the wrong symbol/price

**Evidence.** `load_quote` has no generation check; a late response writes the
old quote into the current pane and the quote bar
(`frontend/src/charts.rs:1681-1706`). Paper bootstrap has no sequence guard and
can overwrite a newer order response (`frontend/src/trade.rs:129-151`,
`:1247-1275`). Bar loads use `pane.gen`, quotes do not.

**Impact.** A user who switches symbols can see the previous instrument's
price, or a fresh fill can flicker back to an old state. In a trading UI this
is a trust-breaking bug.

**Fix.** Capture `symbol_id` and an epoch at request time; discard stale
responses; use a single refresh queue/sequence number for paper state.

**Effort.** 1–2 dev-days.

#### A-13 · Duplicate orders and panics in the paper UI

**Evidence.** No client idempotency key; `paper_busy` only covers the in-flight
window (`frontend/src/trade.rs:727-810`). `Request::new...unwrap()`
(`:101`) and `response.json().unwrap()` (`:116`) can panic. Charge-estimate
failure silently renders "—" (`:701-705`); refresh errors only toast while the
dock is open.

**Impact.** A retry after a timeout can place a second order; a malformed
response crashes the WASM app; users do not see why an order failed.

**Fix.** Generate a client order ID, persist it until the response, dedupe on
the server; remove unwraps; surface a persistent error banner and retry
affordance.

**Effort.** 1–2 dev-days.

#### A-14 · `javascript:` news URL and no CSP

**Evidence.** News `url` is HTML-escaped but not scheme-checked before
`href="{}"` (`frontend/src/dashboard.rs:1023-1029`). The shells have no
Content-Security-Policy (`server/rust/src/web/shell_index.rs:1-40`,
`main.rs:289-308`).

**Impact.** If the upstream feed is compromised (or a malicious article URL is
accepted), clicking a headline executes script in the MARKT origin. CSP would
contain it; there is none.

**Fix.** Allow only `http`/`https` URLs; add a CSP with
`default-src 'self'`, `script-src 'self' 'wasm-unsafe-eval'`, `img-src 'self'
data:`, and no `unsafe-inline` (move inline scripts to files or hash them).

**Effort.** 0.5–1 dev-day.

#### A-15 · No CI, and almost no tests

**Evidence.** `.github/` is gitignored (`.gitignore:39`) and untracked; the
local `ci.yml` runs only `npm run check` and `npm test` if it were tracked.
There are 10 server tests and zero frontend tests. `npm test` does not run the
frontend. No fmt, clippy, `cargo audit`, wasm rebuild/diff, or ARM64 artifact.

**Impact.** The committed 1.04 MB WASM can drift from source; regressions in
the proxy, store, or UI ship silently. The "green" baseline proves very little.

**Fix.** Track `.github/workflows/ci.yml`; add `cargo fmt --check`, clippy `-D
warnings`, `cargo audit`, `--locked`, a frontend build + `git diff --exit-code`
gate, and an arm64 release artifact. Add store/router/frontend tests (see
§7).

**Effort.** 2–3 dev-days setup + ongoing test work.

### 4.3 P2 — hardening and quality

| ID | Finding | Evidence | Impact | Fix |
|---|---|---|---|---|
| A-16 | Holiday calendar only knows weekends; simulated orders never expire; no margin call | `paper/clock.rs:35-55`; `paper/engine.rs:1225`, `:444`, `:490` | Fills on exchange holidays; unbounded simulated losses | Holiday list; expire simulated orders; margin monitor |
| A-17 | Health check always `ok`; no metrics or structured logs | `main.rs:159-168`; only `eprintln!` | Outages invisible | Readiness reflects upstream/DB; counters; logs |
| A-18 | DNS pinned once via blocking `dig` at startup; no refresh; no scheme/private-IP validation | `main.rs:410-424`, `:476-495` | IP change = permanent outage; misconfig exposure; slow start | Validate URL; TTL refresh; `spawn_blocking`; opt-in private hosts |
| A-19 | Static assets read fully per request, no ETag/304/compression; symlinks followed | `main.rs:320-375` | 1.04 MB WASM re-downloaded; I/O waste | ETag/304, Brotli/gzip, canonicalize + prefix check |
| A-20 | Layout/range/type/watch not persisted; legacy keys; tick ring 5,000 at 1 Hz ≈ 83 min | `charts.rs:245-251`, `:316-355`, `:23`, `:144-168` | Losing workspace; morning candles vanish | Versioned schema + migration; explicit coverage/downsampling |
| A-21 | Dashboard chain poll every 3 s with no in-flight guard; rebinds listeners each pass | `dashboard.rs:463-538`; `util.rs:80` | ~120 leaked closures/min; dropdown/focus resets | Guard, diff rows, event delegation |
| A-22 | Quote cache never evicts; broadcast lag drops events; tables grow | `paper/engine.rs:77`, `:185`, `:1428-1451` | Memory growth; silently stale UI | TTL/LRU; resync snapshot on lag; retention job |
| A-23 | Shutdown only handles SIGINT; SSE streams never end | `main.rs:151-153` | Ctrl+C hangs; deploys cut connections | SIGTERM + shutdown token; close SSE |
| A-24 | Accessibility: no `aria-expanded`, no dialog role/focus trap, icon buttons title-only, toasts no live region | `shell_index.rs:62-131`, `:272-277`; `trade.rs:42-62` | Keyboard/screen-reader access poor | ARIA + focus management |
| A-25 | Mobile hides the rail (layout/trade buttons) below 760 px and the watchlist below 1180 px | `web/css.rs:347-353` | Core actions inaccessible on phones | Mobile toolbar + drawer |
| A-26 | Market status duplicated; client clock trusted; charts/dashboard disagree | `util.rs:259-279`; `dashboard.rs:128-153` | Wrong "open" badge; stale gating | Use server session/phase; add holidays |
| A-27 | Open orders hard-capped at 200 everywhere | `store.rs:395-402`; `engine.rs:362`, `:485`, `:1115`, `:1224`, `:1249` | Orders beyond 200 never process | Paginate/process all; cap only UI |
| A-28 | `equity_start` written by first snapshot, often after trades; reset is multi-step | `engine.rs:518-531`, `:1269-1295`; `store.rs:589-598` | dayPnl depends on when UI opens; crash can lose capital | Scheduled day rollover; one transaction |
| A-29 | `symbol.source` never used; `upstox:`/`yahoo:` IDs not normalized; price precision ignored | `state.rs:26`, `:42`; `charts.rs:1912`; `trade.rs:557` | Duplicate identities; wrong quote lookups/format | One symbol-normalization module |
| A-30 | Hotkeys fire while a `<select>` is focused | `util.rs:135-140`; `charts.rs:2668-2691` | Accidental actions | Check INPUT/SELECT/TEXTAREA/contenteditable |

### 4.4 P3 — polish

| ID | Finding | Evidence |
|---|---|---|
| A-31 | Streak uses calendar days, so Friday→Monday breaks it | `engine.rs:613-635`; `clock.rs:77-80` |
| A-32 | `session_report` is a GET that writes `review_day` | `engine.rs:1320` |
| A-33 | `PORT=0` accepted but health/URLs print the configured port | `main.rs:49-53`, `:132`, `:166` |
| A-34 | `tokio::fs` used without the `fs` feature (relies on feature unification) | `Cargo.toml:9`; `main.rs:330`, `:347` |
| A-35 | No `wasm-opt`; `opt-level="s"`; 1.04 MB WASM | `frontend/Cargo.toml:29-31`; `scripts/build-frontend.sh` |
| A-36 | 21 compiler warnings (unused `attr`, etc.) | `npm run check` output |
| A-37 | README says the timeframe pill row has seven entries; the shell renders five pills (1h/1D exist only as keys 6/7) | `README.md:78-80`; `shell_index.rs:49-55`; `charts.rs:2680-2681` |
| A-38 | No compression/HTTP cache for CSS/HTML; only `/vendor/` is immutable | `main.rs:355-359` |
| A-39 | No rate limiting on any endpoint (auth would need it) | `main.rs:103-113` |
| A-40 | No privacy/terms/attribution for a deployment that shows third-party data | `README.md:11-12` |

---

## 5. Deep dives

### 5.1 Data path and scale

Per chart tab (three panes, one active):

- 1 upstream SSE connection;
- active pane: 1 request/s (`charts.rs:303-313`);
- two inactive panes: 1 request each per 4.5 s (`:283-301`);
- quotes: ~0.33–1 request/s (`:1709-1775`);
- periodic markets (20 s) and search/watch calls.

That is roughly **1.4 upstream requests/second plus one long-lived upstream
connection per tab**. At 500 tabs: ~700 req/s and 500 SSE connections; at
1,000: ~1,400 req/s and 1,000 connections. The upstream is a public website
endpoint with no SLA; the companion document shows what happened when Yahoo
received a handful of requests from one IP. Any single upstream incident is a
total outage.

The fix is not a faster proxy; it is to stop proxying per user. One ingest task,
one quote map, one SSE hub. The same number of browsers then costs one upstream
stream and a bounded REST budget. Capacity then depends on egress and CPU,
which are measurable, not on the upstream's patience.

### 5.2 Paper engine

The domain model is thoughtful: charges with effective dates
(`paper/charges.rs`), a session clock (`paper/clock.rs`), margin and slippage,
MIS/CNC, stop orders, a cash ledger, and a session report. The problems are at
the transaction and data-freshness edges (A-02, A-03, A-04, A-10).

Recommended invariant set, each testable:

1. `sum(cash_ledger.amount) == account.cash` at all times.
2. A filled order has exactly one trade, and its status is terminal.
3. A cancelled order can never become filled.
4. `available = cash - margin_used` never goes below zero (except round-off).
5. Every fill has a quote timestamp no older than the configured age.
6. Square-off either closes every MIS position or records a retryable failure.
7. Restarting the process reproduces the same snapshot from SQLite.

Move these into an integration test module with a temporary database and a mock
quote source. That is the highest-value test work in the repository.

### 5.3 Security

- **Good:** no secrets in the repo; no auth tokens; same-origin API; static
  traversal is blocked (`main.rs:320-328`); upstream responses are not exposed
  as trusted HTML except through `esc`; no `eval`.
- **Bad:** if exposed, mutations are unauthenticated; proxy has no limits;
  health leaks internals; no CSP; `javascript:` news URL; no rate limiting.
- **Direct-feed future:** adding Upstox/Yahoo introduces credentials. Store
  them in the OS keychain, never in `data/`, logs, `localStorage`, or the WASM
  bundle; redact them in errors; add a `markt auth` command and a status view
  that shows only a fingerprint.

### 5.4 Frontend and UX

The UI is broad and unusually complete for a prototype: four chart types,
indicators, multi-pane, custom intervals, tick candles, PNG export, dashboard,
option chain, OI, news, paper dock, keyboard shortcuts, and localStorage
persistence. The weak points are performance (A-11), races (A-12), persistence
(A-20), listener leaks (A-21), and accessibility/mobile (A-24, A-25).

A practical sequence: (1) one data layer with timeouts, generation tokens and a
single poller; (2) incremental indicators; (3) persistence schema; (4) event
delegation and cleanup; (5) accessibility and mobile. Do not rewrite the UI.

### 5.5 Operations and CI

There is no deployment story: no container, no reverse proxy, no TLS, no
process supervisor, no metrics, no backup, no migration runner. `start.sh` is a
convenience launcher, not an operations tool. CI is local-only and untracked.

The minimum viable ops set: a Dockerfile or systemd unit, Caddy/Nginx with TLS
and compression, `/api/health` that reflects dependencies, structured logs,
Prometheus metrics or a `/metrics` endpoint, SQLite backup + restore test, and
a tracked CI workflow. This is enough for a closed beta; it is not a
multi-region platform.

---

## 6. The supplied production plan vs. this codebase

The plan is a good north star for the data plane and a poor description of the
current repository. Treat it as a target architecture, not a status report.

| Plan claim | Reality in this checkout | Verdict |
|---|---|---|
| Rust axum/tokio/reqwest/rusqlite server | True | ✅ |
| Rust/WASM frontend, vendored Lightweight Charts | True (1.04 MB WASM) | ✅ |
| Google OAuth + stateless JWT | No auth at all | ❌ missing |
| Free real-time NSE/BSE charts | Proxied third-party feed; direct sources are private-use only | ❌ legal |
| ₹10,00,000 paper trading, MIS/CNC, charges | True (`DEFAULT_CAPITAL = 1_000_000`) | ✅ |
| IPO GMP tracking | No code | ❌ missing |
| Blogs / stock analysis / ML | No code | ❌ missing |
| `DashMap` + `tokio::sync::broadcast` fan-out | No; 1:1 proxy | ❌ missing |
| 5,000-symbol in-memory universe | 15 hard-coded + search | ❌ partial |
| Cloudflare edge caching for 80% of traffic | No config; API is `no-store` | ❌ missing |
| PostgreSQL/Supabase | SQLite only | ❌ missing |
| IndexedDB + `PUT /workspace` cross-device sync | localStorage only | ❌ missing |
| Client-side WASM PnL at 60 fps | Server computes on request | ❌ missing |
| Oracle OCI + Caddy + backups + CI/CD | Local `start.sh` only | ❌ missing |
| 25k–50k concurrent users on 2 OCPU / 12 GB | Untested; current code would melt upstream first | ⚠️ unproven |
| $0/month at scale | Infra can be near-zero; licensed data is not | ❌ misleading |

**Recommendation.** Keep the plan's fan-out instinct, drop the "free public
real-time" premise, and re-baseline the capacity and cost claims after building
the ingest layer and running a load test. The companion document has the
licensing evidence and the phased path.

---

## 7. Testing gaps

Current tests (10):

- charges: reference rates, delivery DP (`paper/charges.rs:96-113`);
- clock: session phases, tick rounding, IST day key (`paper/clock.rs:97-132`);
- engine: Indian digit grouping, position fill accounting
  (`paper/engine.rs:1728-1772`);
- web: shells complete, CSS coverage, golden bytes (`web/mod.rs:39-70`).

Missing, in priority order:

1. **Store/transactions:** temp DB, WAL, concurrent fills, rollback on error,
   cash-ledger invariant, restart/replay.
2. **Order lifecycle:** place/cancel/modify/fill races, double-fill attempts,
   idempotency, stale quotes, zero-tick prices, margin at fill, MIS square-off
   retry, holiday/session edges.
3. **HTTP/proxy:** router `oneshot` tests with a mock upstream, SSE framing and
   disconnect, method allowlist, body/size caps, timeouts, error mapping.
4. **Static assets:** traversal, ETag/304, content types, compression.
5. **Frontend:** `wasm-bindgen-test` for state/normalization/tick aggregation;
   Playwright for dock flows, symbol switching, SSE reconnect, and error states.
6. **End-to-end:** a scripted market-hours session with a fake feed: no-login
   paper flow, square-off, restart, report.

CI should run all of this with `--locked`, fmt, clippy, audit, and a wasm
rebuild diff.

---

## 8. Target architecture and roadmap

### 8.1 Target shape

```text
sources (MarketEasy / Upstox / Yahoo / vendor)
        │  one ingest task per source, rate-limited, circuit-broken
        ▼
symbol master + quote map + candle builder + historical store
        │  sharded broadcast, pre-serialised frames
        ▼
SSE/WS hub  ──  paper engine (memory snapshot, writer task)  ──  SQLite
        │
        └──  static assets + delayed JSON (CDN in public mode)
```

The data plane is described in detail in the companion document (§5). The
paper engine invariants are in §5.2 above.

### 8.2 Roadmap

**Now (week 1–2): stop the bleeding**

- A-02/A-03/A-04: transactional fills, retryable square-off, freshness rules.
- A-01 minimal: one upstream SSE + shared cache in front of MarketEasy;
  collapse per-page SSE to a server hub.
- A-06/A-07: loopback default, mutation token/Origin checks, proxy timeouts
  and limits.
- Remove `unwrap` panics in the paper API client (A-13).
- Add a `/api/metrics` counter set + a readiness probe.

**Next (weeks 3–6): make it testable and honest**

- A-08 DB writer task + transactions + retention.
- A-09 tick fail-fast; A-10 validation.
- A-11/A-12 frontend data layer, incremental indicators, generation tokens.
- A-15 tracked CI: fmt, clippy, audit, tests, wasm rebuild diff, arm64 build.
- A-16 holidays, A-20 persistence, A-21 dashboard polling.
- Load test 100/1,000/5,000 simulated clients; publish the numbers.

**Later (month 2–3): direct sources and public readiness**

- Source abstraction + private Upstox/Yahoo adapters (companion §3–4).
- Historical backfill worker + partitioned store.
- Entitlement/licence gate; delayed public tier; vendor contract.
- Separate ingest/distribution; CDN; multi-region; SLOs.

**Do not do yet:** auth/JWT, Postgres, Cloudflare edge caching, IPO GMP, ML.
They are real roadmap items, but they add surface before the data plane and
transaction boundaries are stable. Build the foundation first.

---

## 9. What is already good (keep it)

- **One binary, no npm runtime.** The Rust server serves the shells, assets and
  API; the browser is Rust/WASM. This is a coherent, deployable shape.
- **Paper domain model.** Charges, margin, MIS/CNC, stop orders, session clock
  and ledger are a real simulator, not a toy.
- **Safety basics.** Same-origin API, no secrets, path traversal blocked,
  HTML escaping in the dashboard, no `eval`, vendored chart library with
  license.
- **Documentation discipline.** README, AGENTS.md and ORCHESTRA.md are clear,
  and the team log is a good practice.
- **Tests where the risk is static.** Golden shell bytes and charges/clock
  tests are the right kind of cheap regression net.

Keep these while fixing the data plane and transactions.

---

## 10. Limitations of this audit

- No load test was run; capacity numbers are arithmetic from the code's poll
  intervals, not measurements.
- The upstream (`marketseasy.in`) was not probed for its own rate limits or
  terms; the audit treats it as an untrusted third party.
- The legal analysis is an engineering reading of public policies, not legal
  advice. Get a lawyer before a public launch.
- The Tauri/mobile branches and the local MarketEasy clone were out of scope.
- "Moneyis" could not be verified; see the companion document §2.4.
- The server audit flagged a possible quote-timestamp unit mismatch
  (ms vs s); not verified against a live upstream payload, so it is not listed
  as a finding.

---

## Appendix A — commands and results

```text
$ npm test
running 10 tests ... test result: ok. 10 passed; 0 failed

$ npm run check
server: ok
frontend: ok (21 warnings: unused functions/variables)

$ wc -c public/assets/wasm/markt_frontend_bg.wasm
1043514
$ gzip -9 -c ... | wc -c
276482
```

## Appendix B — inventory

| Path | Lines | Role |
|---|---:|---|
| `server/rust/src/main.rs` | 571 | routing, proxy, static, DNS |
| `server/rust/src/paper/engine.rs` | 1,773 | orders, fills, account, SSE |
| `server/rust/src/paper/store.rs` | 671 | SQLite schema/queries |
| `server/rust/src/paper/charges.rs` | 114 | charge model |
| `server/rust/src/paper/clock.rs` | 133 | IST sessions |
| `server/rust/src/web/*` | ~1,000 | compiled shells/CSS |
| `frontend/src/charts.rs` | 2,779 | charts, panes, indicators, SSE |
| `frontend/src/trade.rs` | 1,278 | paper dock |
| `frontend/src/dashboard.rs` | 1,185 | markets/chain/OI/news |
| `frontend/src/state.rs` | 323 | state, symbols, quotes |
| `frontend/src/util.rs` | 367 | DOM/storage/fetch helpers |
| `frontend/src/chart_api.rs` | 199 | Lightweight Charts interop |

---

*Audit prepared on `agent/lead/full-audit-market-data`; no application code was
modified.*
