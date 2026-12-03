# Direct market data for MARKT: Yahoo, Upstox, and how to scale it

**Status:** research + design proposal. No application code changed.
**Branch:** `agent/lead/full-audit-market-data`
**Date:** 2026-12-03 (IST)
**Companion:** [Full application audit](../audit/2026-12-03-full-app-audit.md)

---

## TL;DR

1. **MARKT today is a thin, per-client reverse proxy** in front of
   `marketseasy.in`. Every browser opens its own upstream SSE connection and
   polls upstream REST endpoints (see §1). That is the opposite of the
   single-ingest/fan-out model in the production plan, and it is the first thing
   to fix regardless of which data source wins.
2. **Direct Upstox is technically easy and legally allowed only for private,
   single-user use.** Upstox's own API Usage Policy explicitly forbids showing
   Upstox market data to other users, redistribution, and educational/paper
   platforms, and says to use an exchange-authorised data vendor for that.
   Business API onboarding is currently on hold.
3. **Direct Yahoo is not an official API.** It works (we fetched NSE OHLC), but
   Yahoo's Terms of Service prohibit automated collection and redistribution,
   `query1.finance.yahoo.com/robots.txt` is `Disallow: /`, and our probes hit
   HTTP 429 within seconds. Yahoo is usable for private global-index/EOD
   context, never as the public primary feed.
4. **"Like Moneyis" cannot be verified from here.** I could not find a live
   product by that name (DNS, archive, GitHub and search checks in §2.4). If it
   redistributes broker data publicly, it is either licensed or exposed to
   termination; either way it is not a compliance model to copy.
5. **Scaling is a licensing decision before it is an engineering decision.**
   The engineering blueprint (one ingestor → `DashMap` → broadcast → SSE) is
   sound and should be built, but public real-time NSE/BSE requires either an
   exchange-authorised vendor (e.g. TrueData, from ₹1,699/month with per-user
   exchange fees) or a broker Business API with redistribution rights. The
   honest $0/month claim only holds for a private instance or a small delayed-data
   beta.

---

## 1. What MARKT actually does today

### 1.1 Runtime shape

```text
browser (Rust/WASM)
  ├─ GET /api/markets, /api/charts/*, /api/option-chain, /api/news, /api/fii-dii
  ├─ EventSource /api/live                 (charts + dashboard)
  ├─ EventSource /api/paper/stream         (paper dock)
  └─ poll /api/paper/bootstrap + orders    (~0.9–1.2 s while the dock is open)
        │
        ▼
Rust axum server (single process, SQLite)
  ├─ /api/{*rest}  ── 1 reqwest request per browser request ──▶ marketseasy.in
  │                     (SSE body is streamed straight through)
  ├─ /api/paper/*  ── SQLite + upstream quote calls
  └─ /api/health
```

Evidence in this checkout:

| Fact | Where |
|---|---|
| Default upstream is `https://marketseasy.in` | `server/rust/src/main.rs:36` |
| `/api/{*rest}` proxies every other API request, including SSE | `server/rust/src/main.rs:103-113`, `:177-254` |
| SSE is passed through unbuffered | `server/rust/src/main.rs:218-229` |
| Charts page opens `/api/live` per browser | `frontend/src/charts.rs:465` |
| Dashboard opens its own `/api/live` | `frontend/src/dashboard.rs:276` |
| Paper engine refreshes upstream quotes every 1.5 s when orders are open | `server/rust/src/main.rs:84-94`; `server/rust/src/paper/engine.rs:1200-1258` |
| Paper account fetch can itself trigger an upstream quote call, cached 1.2 s | `server/rust/src/paper/engine.rs:303-349`, `:409-428` |
| Charts poll latest bars every 1.5 s (1 s in tick mode) | `frontend/src/charts.rs:276-311` |
| Paper dock refreshes about every 0.9 s while positions are visible | `frontend/src/trade.rs:1247-1274` |
| Option chain polls every 3 s while the market is open | `frontend/src/dashboard.rs:101-107` |
| Symbol IDs already encode sources: `upstox:NSE_EQ\|ISIN` and `yahoo:^GSPC` | `frontend/src/state.rs` |

**Consequence.** Upstream load is **O(users)**, not O(1). One chart user with
four panes generates roughly one SSE connection plus several REST calls per
second; a paper dock adds more. At 1,000 concurrent chart users this is on the
order of thousands of upstream requests per second, plus 1,000 upstream SSE
connections. The upstream has no SLA and rate-limits/abuse-detects; the site
will degrade before the VPS does.

### 1.2 What the symbols reveal

The browser's catalog uses **Upstox instrument keys** (`NSE_EQ|INE002A01018`)
for Indian equities and indices, and **Yahoo tickers** (`^GSPC`, `^N225`) for
global indices (`frontend/src/state.rs`). In other words, the public feed exposes the same two source families this
document is about. MarketEasy is an aggregator in front of broker/exchange
data, not a primary exchange feed; its own upstream arrangements are opaque,
and it offers no SLA.

### 1.3 What is missing for the "production plan"

The supplied production design describes `DashMap`, `tokio::sync::broadcast`,
WASM-computed PnL, PostgreSQL, Supabase auth, Cloudflare edge caching, IPO GMP,
workspace sync, Oracle deployment and a $0/month stack. None of that exists in
this repository. The gap analysis is in the companion audit; the relevant point
here is that **direct sources do not remove the need for the ingest/fan-out
layer**. They make it more important.

---

## 2. The legal gate: who is allowed to see the data?

This is the part that determines whether "scale like Moneyis" is possible. The
technical answer is straightforward; the legal answer is not.

### 2.1 Upstox: private use yes, public display no

Upstox's **API Usage Policy** is unusually explicit [S1]:

> "Show market data to other users of your website, app or platform — ❌ No —
> Not allowed, whether the platform is free or paid."

> "Redistribute raw market data to third parties — ❌ No — Not allowed under any
> arrangement."

> "Fetch market data only to serve your own end users, without order execution —
> ❌ No — Connect with an exchange-authorised data vendor."

> "Educational and paper trading platforms cannot show Upstox market data to
> their users. This applies to both free and paid platforms..."

The same page says private use is allowed, including local storage, long-term
retention, backtesting, ML research and paper trading with virtual capital. It
also says:

> "New Business API onboarding is on hold... while regulators clarify the rules
> for third-party platforms connecting to broker APIs. There is no timeline
> yet."

**Therefore:** a local, single-user MARKT can use Upstox directly and legally.
A public MARKT that shows Upstox data to visitors cannot, no matter whether it
charges money. The "Business API" route that would make it possible is paused.

### 2.2 Upstox limits that shape the design

| Limit | Standard | Source |
|---|---|---|
| REST requests | 50/s, 500/min, 2,000/30 min | [S2] |
| Instruments per quote request | 500 | [S2] |
| Live feed connections | 2 per user (5 with Upstox Plus) | [S2], [S3] |
| LTPC keys per feed | 5,000 (2,000 when combined with other modes) | [S3] |
| Full-mode keys | 2,000 | [S3] |
| Historical 1-minute data | from January 2022; max 1 month per request for 1–15 m | [S4] |
| Historical daily data | from January 2000; max one decade per request | [S4] |
| Intraday candles | current trading day only | [S5] |
| Rate-limit error | HTTP 429, `UDAPI10005` | [S2] |

The feed is a WebSocket with **Protobuf** messages and an authorised-URL step
[S3]. Authentication is OAuth 2.0 authorisation-code; the code is single-use
and exchanged server-to-server [S7]. There is also a free **Analytics Token**:
read-only, **1-year validity**, one per account, no static IP needed for market
data, and explicitly usable for WebSocket/market quote/historical data [S6].
That token is the pragmatic choice for a local install.

### 2.3 Yahoo: no official API, and the terms forbid this use

Yahoo has no public Finance market-data API in its developer programme [S10].
The endpoints that libraries use are the website's internal APIs:

- `https://query1.finance.yahoo.com/v8/finance/chart/RELIANCE.NS?interval=1m&range=1d`
- `https://query1.finance.yahoo.com/v7/finance/quote?symbols=...` (needs
  cookie + crumb; returns 429 without them in our probes)
- `https://query1.finance.yahoo.com/v1/finance/search?q=...`

What the terms say:

- Yahoo Terms of Service: you may not "access or collect data... using any
  automated means... for any purpose without our express, prior permission";
  you may not use the data "to create any database, archive, mobile
  application, data feed, widget or any other aggregated data source that
  competes with or constitutes a material substitute for the Services"; and
  unless permitted, you may not "reproduce, modify, rent, lease, sell, trade,
  distribute, transmit, broadcast, publicly perform, create derivative works
  based on, or exploit for any commercial purposes" the services [S8].
- Yahoo Developer API Terms: no selling, leasing, sharing, transfer or
  sublicensing of the APIs or access codes, and no deriving income from them
  without permission; rate limits are at Yahoo's sole discretion [S12].
- `https://query1.finance.yahoo.com/robots.txt` returns `User-agent: *` /
  `Disallow: /` [S11].
- Yahoo's own coverage page lists **NSE as real-time** and **BSE as 15-minute**
  via ICE Data Services, and carries an LSEG notice: "Any copying,
  republication or redistribution of LSEG content... is expressly prohibited
  without the prior written consent of LSEG" [S9].
- yfinance, the most common client, states plainly that it is "not affiliated,
  endorsed, or vetted by Yahoo" and that "the Yahoo! finance API is intended
  for personal use only" [S13].

**Live probe (2026-12-03, from this machine):**

```text
GET v8/finance/chart/RELIANCE.NS?interval=1m&range=1d  -> 200, 375 bars
GET v7/finance/quote?symbols=RELIANCE.NS               -> 429 Too Many Requests
GET v1/finance/search?q=reliance                       -> 429 (seconds later)
GET v8/...range=1mo&interval=1m                        -> 429 (seconds later)
```

The 429s may be partly IP reputation, but the lesson stands: there is no SLA,
no key, no quota contract, and the terms do not permit public redistribution.
Yahoo is a **private convenience source**, not a production data contract.

### 2.4 The "Moneyis" question

I could not verify a public product named Moneyis:

- `moneyis.in`, `moneyis.app`, `moneyis.co.in`, `moneyis.io` do not resolve
  from here; `moneyis.com` resolves to a parking range.
- The Wayback CDX API has no captures for `moneyis.in`.
- GitHub repository search returns only unrelated personal-finance projects.
- Search engines available from this environment were bot-challenged or
  returned poisoned results.

So I cannot assert how Moneyis sources its data. There are only three
possibilities for a site that shows broker-grade Indian data to third parties:

1. It has an exchange-authorised vendor/data-redistribution agreement.
2. It has a broker Business API/data-partner agreement (Upstox's is on hold).
3. It is operating outside the broker/exchange terms and is exposed to account
   termination, takedown, or worse.

If you have the Moneyis URL or a capture, I can inspect its network calls and
tell you which one it looks like. **Do not copy an unverified posture.** The
rest of this document assumes you want a product that can survive scrutiny.

### 2.5 The legal path to public real-time

The only durable route to public NSE/BSE real-time is an **exchange-authorised
market-data vendor** or a **broker Business API with redistribution rights**.

TrueData, for example, describes itself as "an authorised market data vendor
for NSE, BSE and MCX under standing vendor agreements" and says "per-user
exchange fees are levied as per the prevailing exchange tariff and are included
in the subscription price"; plans start at **₹1,699/month** [S14]. That is the
shape of the cost model: licensed data is priced per user, not per server.

### 2.6 Decision matrix

| Deployment | Upstox direct | Yahoo direct | MarketEasy proxy | Authorised vendor |
|---|---|---|---|---|
| **Private local terminal** (1 user, your own account) | ✅ legal, best freshness | ✅ private, with rate limits | ⚠️ prototype only; no SLA | ✅ but unnecessary |
| **LAN / family use** (a few known people) | ❌ redistribution (policy) | ❌ redistribution (ToS) | ❌ no redistribution right | ✅ with per-user licence |
| **Public free site** | ❌ | ❌ | ❌ | ✅ (contract + fees) |
| **Public paid site / paper platform** | ❌ (policy names paper platforms) | ❌ | ❌ | ✅ (contract + fees; legal review) |
| **Closed beta with delayed/EOD data** | ⚠️ only if each tester uses their own Upstox login and sees only their own data | ⚠️ terms still prohibit redistribution | ⚠️ no SLA/rights | ✅ safest |

**Verdict:** build the direct integrations and the fan-out architecture now,
but gate them behind a **licence/entitlement layer**. Local mode may use
Upstox + Yahoo. Hosted mode must refuse to serve private-source data until a
vendor/Business-API agreement exists.

---

## 3. Direct Yahoo integration (private mode)

### 3.1 What it is good for

- Global indices (`^GSPC`, `^IXIC`, `^N225`, `^FTSE`, `^GDAXI`, `^VIX`) and
  ADRs/US stocks for context.
- Daily/weekly/monthly candles for long history.
- EOD snapshots and fallback when Upstox is down.
- **Not** for NSE/BSE intraday public display, not for depth, OI, option chain,
  corporate actions, or anything needing an SLA.

### 3.2 Endpoint mapping

| MARKT need | Yahoo endpoint | Caveats |
|---|---|---|
| Quote snapshot | `/v7/finance/quote?symbols=...` | Needs cookie + crumb; 429 without; unofficial |
| Chart / OHLC | `/v8/finance/chart/{symbol}?interval=1m&range=1d` | Works anonymously in our probe; per-interval range caps; adjusted prices |
| Symbol search | `/v1/finance/search?q=...` | Unofficial; 429-prone |
| News | Yahoo Finance RSS / page scrape | Not a stable contract; avoid |
| Live stream | none official | yfinance has an unofficial WebSocket; do not depend on it |

### 3.3 Auth/crumb

The `v7/quote` endpoint expects a Yahoo cookie and a `crumb` token. yfinance
obtains a cookie from Yahoo, then the crumb, and caches both. If we implement
this, it must be a single process-wide session (not per user), with:

- one cookie jar, refreshed on 401/429;
- a global rate limiter (e.g. 1 request/s burst 5, 1,000/day hard cap);
- a single-flight cache keyed by symbol+interval+range;
- exponential backoff with jitter on 429, and a circuit breaker that stops
  calling Yahoo for 15 minutes;
- a clear "unofficial source" label in the UI.

### 3.4 Symbol mapping

Yahoo suffixes: `.NS` = NSE, `.BO` = BSE. Map from the canonical ISIN key:
`NSE_EQ|INE002A01018` → `RELIANCE.NS`; `BSE_EQ|INE002A01018` → `RELIANCE.BO`.
Keep this in the symbol master (§5.2), not in UI code. Verify every mapping
against a quote and reject mismatches (price sanity, currency, exchange).

### 3.5 What to build

```rust
// docs only — proposed shape, not implemented
pub struct YahooSource { client: reqwest::Client, limiter: RateLimiter, cache: SingleFlight }

impl MarketSource for YahooSource {
    fn caps(&self) -> Caps { Caps { realtime: false, depth: false, oi: false, history: true, delay: Some(0) } }
    async fn quote(&self, syms: &[SymbolId]) -> Result<Vec<Quote>>;
    async fn candles(&self, sym: &SymbolId, tf: Timeframe, range: Range) -> Result<Vec<Bar>>;
}
```

Use it only for symbols whose canonical source is `yahoo` or whose entitlement
says `delayed_public`.

---

## 4. Direct Upstox integration (private mode)

### 4.1 Auth choices

| Flow | Use | Trade-off |
|---|---|---|
| **Analytics Token** (read-only, 1 year, no static IP for market data) | Local MARKT install | Simplest; one per account; no orders; still private-use only [S6] |
| **OAuth 2.0 authorisation code** | A hosted app where each user links their own account | Requires login, redirect URI, token storage per user; still cannot show one user's data to another [S7] |
| **TOTP/PIN token** | Headless personal automation | Stores credentials; avoid unless necessary |

For the local terminal, use the Analytics Token. Store it in the OS keychain
(macOS Keychain, libsecret/Secret Service on Linux, Windows Credential
Manager), never in `data/`, never in `localStorage`, never in Git. Provide a
`markt auth upstox` flow that writes the keychain item and a redacted status
command.

### 4.2 Endpoint mapping

| MARKT need | Upstox v3 endpoint | Notes |
|---|---|---|
| LTP snapshots | `GET /v3/market-quote/ltp?instrument_key=...` | 500 keys/request [S2] |
| OHLC snapshots | `GET /v3/market-quote/ohlc?instrument_key=...&interval=1d` | 500 keys |
| Full quotes/depth | `GET /v3/market-quote/quotes?instrument_key=...` | 500 keys; depth |
| Historical candles | `GET /v3/historical-candle/{key}/{unit}/{interval}/{to}/{from}` | 1 m from 2022; ranges per request [S4] |
| Intraday candles | `GET /v3/historical-candle/intraday/{key}/{unit}/{interval}` | Current day [S5] |
| Live feed auth | `GET /v3/feed/market-data-feed/authorize` (authorised URL) | Required before WS [S3] |
| Live feed | `wss://...` with Protobuf `sub` messages | 2 connections, 5,000 LTPC keys [S3] |
| Option chain | `GET /v2/option/chain` | Expiry/strike data |
| OI | `GET /v2/market/oi` | Per strike |
| FII/DII | `GET /v2/market/fii`, `GET /v2/market/dii` | Analytics APIs |
| News | `GET /v2/news` | Instrument/portfolio news |
| Search | `GET /v2/instruments/search` | Paginated |
| Instruments master | BOD JSON / Search API | Cache daily |

> Exact query-parameter names and response schemas must be taken from the
> current Upstox docs at implementation time; the paths above were extracted
> from the live docs on 2026-12-03.

### 4.3 The live feed is the only thing that should stream

One process-wide feed task:

1. Load the instrument master (daily), resolve canonical symbols to Upstox
   instrument keys.
2. Request the authorised WebSocket URL with the access token.
3. Connect, send one `sub` message for `ltpc` mode with up to 5,000 keys (or
   `full` for the visible set, max 2,000).
4. Decode Protobuf, validate sequence/timestamp, normalise to a `Tick`.
5. Update the in-memory quote map and broadcast one pre-serialised frame.
6. Reconnect with exponential backoff + jitter; re-subscribe; request a
   snapshot on reconnect; alert if stale > 10 s during market hours.
7. Never open a second connection until the first is exhausted; Upstox allows
   only two.

### 4.4 Backfill plan

The 2,000 requests/30 min cap is the real constraint, not 50/s. Plan:

- **Daily bars:** one request per symbol per decade; 2,000 symbols ≈ 2,000
  requests ≈ 30 minutes. Run once, then nightly incremental (1 request/symbol).
- **1-minute bars:** one request per symbol per month (1–15 m intervals); a
  5-year backfill for 2,000 symbols is 120,000 requests ≈ 30 hours at the
  2,000/30 min cap. Do it in resumable chunks, prioritised by watchlist
  popularity, into partitioned SQLite/Parquet files; never during market hours.
- **Intraday:** one request per symbol at startup/reconnect; then the WS feed.

The backfill must be a separate worker with a token bucket and a persistent
cursor. It must not share the live quote budget.

---

## 5. Scaling it: the corrected O(1) architecture

The production plan's instinct is right: ingest once, fan out many times. Its
numbers are not. Here is the version that matches this codebase and the real
limits.

### 5.1 The core rule

> **One upstream subscription per source per process, never per user.**
> Upstream connections are a licensed, rate-limited resource. Browser
> connections are cheap; upstream connections are not.

Today the proxy does the opposite (`main.rs:177-254`). The first refactor is to
move ingestion into a long-lived task and make `/api/*` read from memory.

### 5.2 Components

```text
                 ┌─────────────────────────────────────────────┐
                 │                ingest (single)              │
  Upstox WS ────▶│  decode → validate → normalise → seq stamp  │
  Upstox REST ──▶│  rate limiter → single-flight cache         │
  Yahoo REST ───▶│  (private / delayed symbols only)           │
  Vendor feed ──▶│                                             │
                 └───────────────┬─────────────────────────────┘
                                 │ Arc<Tick> / Arc<Bytes>
                     ┌───────────▼───────────┐
                     │  quote map (sharded)  │  DashMap<SymbolId, QuoteState>
                     │  + candle builder     │  per-symbol ring buffer
                     └───────────┬───────────┘
                                 │ broadcast (sharded by symbol hash)
        ┌────────────────────────┼────────────────────────┐
        ▼                        ▼                        ▼
   SSE /ws clients          paper engine             EOD writer
   (filter watchlist,       (validate fills,         (batch candles,
    conflate 250 ms)         margin, risk)            Parquet/SQLite)
```

**Symbol master.** Canonical ID = exchange + ISIN (or index code). Store:
ticker, name, exchange, Upstox key, Yahoo symbol, vendor token, lot/tick size,
source, licence class. Refresh daily; validate new mappings; never let the UI
invent IDs.

**Quote map.** `DashMap<SymbolId, Quote>` is fine for 5,000–20,000 symbols
(a few MB). Store LTP, change, OHLC, volume, source timestamp, receive
timestamp, sequence, and a `stale` flag. Candle aggregation should be a
separate per-symbol ring buffer keyed by timeframe.

**Fan-out.** `tokio::sync::broadcast` works for small fan-out, but a single
broadcast channel with thousands of SSE clients and a slow consumer will
either lag or force cloning. Prefer:

- shard the broadcast by `hash(symbol) % N` (e.g. 64), so a client only
  subscribes to shards it watches;
- send `Arc<Bytes>` (pre-serialised JSON or Protobuf) once per tick;
- per-client outbound `mpsc` with a bounded queue; on overflow, drop
  intermediate ticks and send the latest snapshot (conflation), then close
  persistently slow clients;
- heartbeat every 15 s; `Last-Event-ID` support for resume;
- server-side watchlist: the client sends `sub`/`unsub` messages over a
  WebSocket, or the SSE endpoint accepts `?ids=` and re-subscribes on change.

**Conflation is mandatory for egress.** Tick-per-tick fan-out to 10,000 users
watching 20 symbols at 5 ticks/s is 1,000,000 messages/s. Even at 100 bytes
that is 100 MB/s (800 Mbps). Coalescing to 4 Hz per client reduces this by an
order of magnitude and is indistinguishable on a retail chart.

### 5.3 Multi-node

- **Phase 1:** one OCI Ampere node runs ingest + fan-out + SQLite. Measure.
- **Phase 2:** separate ingest from distribution. Ingest publishes to
  NATS/Redis Streams; N stateless SSE nodes subscribe. Sticky sessions are not
  required if each node can serve any symbol; a client's watchlist is just a
  filter.
- **Phase 3:** regional edge. Cloudflare can proxy WebSockets, but it does not
  cache ticks and origin egress still exists. Use it for static assets and
  delayed JSON, not as a tick CDN.

### 5.4 Capacity: what the free VPS can actually do

Do not trust the "180,000 concurrent sockets" figure without a benchmark. The
binding constraints are:

| Resource | Reality check |
|---|---|
| **Egress** | OCI Always Free includes 10 TB/month outbound. That is ~30 Mbps average, ~250 Mbps if burned in a day. A naive tick fan-out exhausts it at a few thousand users. |
| **CPU** | 2 Ampere cores can serialise maybe 50–150 MB/s of JSON and run a few thousand SSE connections; Protobuf + conflation cuts this several-fold. Benchmark with `oha`/`k6` before promising numbers. |
| **Memory** | 100k sessions × 20–50 KB of buffers is 2–5 GB. 12 GB is enough if bounded queues are enforced; unbounded queues are an OOM waiting to happen. |
| **Upstream** | Upstox: 2 WS connections, 5,000 LTPC keys, 2,000 REST/30 min. Yahoo: effectively a few requests/second before 429. These are the real ceilings. |
| **SQLite** | One writer, WAL; fine for paper orders and candle batches. Not fine for per-tick writes. Batch 500 ms–1 s. |

A realistic first target for one 2-OCPU node with conflation is **a few
thousand concurrent chart clients**, not 50,000. Measure before marketing.

### 5.5 Paper engine changes

The current engine calls upstream quotes from request handlers and from the
1.5 s tick, and runs blocking `rusqlite` under a `std::sync::Mutex` on the
async runtime (`store.rs:110-111`, `:239-246`). Under the new architecture:

- Read LTP from the in-memory quote map; never call upstream from an order or
  account path.
- Validate order price against the quote's source timestamp; reject stale
  (e.g. > 5 s during market hours, not the current 5 min).
- Move all SQLite access to a dedicated writer thread (`spawn_blocking` or a
  `tokio::mpsc` writer task); batch order/trade writes every 500 ms–1 s.
- Compute account/PnL from an in-memory snapshot, reconciled from SQLite at
  startup and on EOD.
- Add a risk loop for MIS stop-loss/square-off that reads only in-memory
  positions.
- Keep the 15:15 IST square-off, but drive it from a single clock task, not a
  per-request check.

### 5.6 Observability

Minimum metrics: upstream connection state, last tick age per source, 429/5xx
counts, subscribe/unsubscribe counts, broadcast lag, SSE client count, dropped
ticks per client, fan-out bytes/s, SQLite write latency, order reject reasons.
Expose `/api/metrics` or Prometheus text; alert on stale feed during market
hours and on 429 spikes. Without this, a silent feed outage looks like a flat
market.

---

## 6. Phased delivery plan (docs now, code later)

Each phase is a separate PR; no phase should be mixed with feature work.

### Phase 0 — harden what exists (1–2 weeks)

- Fix the audit's P0 items (per-client upstream SSE is the headline).
- Add an in-process cache/fan-out even for MarketEasy: one upstream SSE, many
  browser SSE clients; cache `/api/markets`, `/api/option-chain` for 1–3 s.
- Add rate limiting/allowlist to `/api/*`; add security headers; add metrics.
- Acceptance: 100 simulated browser clients produce one upstream SSE and a
  bounded upstream request rate; no 429s; p95 page API latency < 200 ms.

### Phase 1 — source abstraction + private Upstox/Yahoo (2–3 weeks)

- Introduce `MarketSource` trait and adapters; keep MarketEasy as the default.
- Upstox adapter: Analytics Token from keychain, REST quotes/candles, WS feed.
- Yahoo adapter: chart + quote, cookie/crumb, limiter, circuit breaker.
- Symbol master with ISIN↔Upstox↔Yahoo mapping; validation.
- Feature flag `MARKT_SOURCE=marketseasy|upstox|yahoo|hybrid`; local mode only.
- Acceptance: with `MARKT_SOURCE=hybrid`, the chart shows Upstox NSE quotes and
  Yahoo global indices; no per-user upstream calls; token never appears in
  logs, `data/`, or the browser.

### Phase 2 — central ingest + fan-out (3–4 weeks)

- Move ingest to a supervisor task; quote map; sharded broadcast; SSE/WS
  conflation.
- Historical store (partitioned SQLite/Parquet) + resumable backfill worker.
- Paper engine reads memory; writer task; stale-quote rules.
- Load test with 1k/5k/10k simulated clients; publish a capacity report.
- Acceptance: 5k simulated clients on one 2-OCPU node with p95 tick latency
  < 1 s, bounded memory, zero upstream requests per client.

### Phase 3 — licensed public beta (commercial/legal work, 4–8 weeks)

- Contract with an exchange-authorised vendor (or Business API when available).
- Entitlement service: licence class per symbol/source; refuse unlicensed
  distribution; audit log.
- Delayed public tier (15 min) if the contract allows; real-time only for
  entitled users.
- Terms, privacy, attribution, grievance officer, data-retention policy.
- Acceptance: legal sign-off; entitlement tests; no private-source symbol can
  be served to an unentitled session.

### Phase 4 — scale (ongoing)

- Separate ingest/distribution; NATS/Redis; multi-region; CDN for static and
  delayed JSON.
- Cost monitoring per user; capacity planning; SLOs and on-call.

### What not to do

- Do not point a public site at a personal Upstox token.
- Do not scrape Yahoo per user.
- Do not claim "real-time free data" in marketing before a licence exists.
- Do not build the $0/month story around licensed data; it is not $0.

---

## 7. Cost model: the honest version

| Item | Private/local | Public beta (delayed) | Public real-time |
|---|---|---|---|
| Compute | $0 (OCI free) or own machine | $0–20/mo | $20–200/mo |
| Object storage/backups | $0 (20 GB free) | $0–5 | $5–50 |
| CDN | $0 (Cloudflare free) | $0 | $0–20+ (enterprise features) |
| Auth | none or free | $0 (Supabase free) | $25+/mo |
| Market data | $0 (own Upstox account) | $0–1,699/mo per vendor plan | Vendor contract + per-user exchange fees |
| Monitoring | free tier | $0–20 | $20–100 |
| **Total** | **~$0** | **$0–1,700/mo** | **vendor quote + infra** |

TrueData's public page says plans start at ₹1,699/month and that per-user
exchange fees are included in the subscription price [S14]. Upstox's policy
points to an exchange-authorised vendor for serving end users [S1]. Those two
facts alone make a blanket "$0/month at 1M users" claim untenable for
real-time public data. The free stack is real for **infrastructure**; it is not
real for **licensed data**.

---

## 8. Risks and kill criteria

| Risk | Mitigation | Kill criterion |
|---|---|---|
| Upstox terminates the account for redistribution | Private-only mode; entitlement gate; legal review | Any public session receives Upstox data |
| Yahoo blocks the IP / changes endpoints | Single-flight, limiter, circuit breaker, fallback to delayed/EOD | 429 rate > 5% for 15 min → disable Yahoo, alert |
| Vendor contract forbids caching/derived data | Contract review before build; store only what is allowed | No written redistribution right → do not launch |
| Upstream (MarketEasy) disappears | Source abstraction + vendor path | 24 h outage → switch to delayed/static |
| Egress blow-up | Conflation, deltas, compression, per-client caps | > 8 TB/month on free tier |
| SQLite contention | Writer task + batching | p99 write > 50 ms under load |
| Feed gaps | Sequence checks, snapshot on reconnect, stale flags | Tick age > 10 s during market hours |

---

## 9. Open questions

1. **Moneyis**: what is the URL/capture? I can inspect its network calls and
   say whether it is licensed or exposed.
2. **Upstox Business API**: when does onboarding resume? Until then, public
   redistribution has no broker route.
3. **Vendor quotes**: TrueData/GlobalDatafeeds redistribution terms, per-user
   fees, cache/derived-data rights, and whether a paper-trading display is
   allowed. Get this in writing before building Phase 3.
4. **Scope**: is MARKT a private tool, a paid product, or a free public site?
   The answer changes the legal path, the architecture, and the cost model.

---

## 10. Sources

All URLs retrieved 2026-12-03 IST. Quotes are short excerpts for evidence; read
the full documents before making a decision.

- **[S1]** Upstox, *API Usage Policy* —
  <https://upstox.com/developer/api-documentation/api-usage-policy>
- **[S2]** Upstox, *Rate Limits* —
  <https://upstox.com/developer/api-documentation/rate-limiting>
- **[S3]** Upstox, *Market Data Feed V3* —
  <https://upstox.com/developer/api-documentation/v3/get-market-data-feed>
- **[S4]** Upstox, *Historical Candle Data V3* —
  <https://upstox.com/developer/api-documentation/v3/get-historical-candle-data>
- **[S5]** Upstox, *Intraday Candle Data V3* —
  <https://upstox.com/developer/api-documentation/v3/get-intra-day-candle-data>
- **[S6]** Upstox, *Analytics Token* —
  <https://upstox.com/developer/api-documentation/analytics-token>
- **[S7]** Upstox, *Authentication* —
  <https://upstox.com/developer/api-documentation/authentication>
- **[S8]** Yahoo, *Terms of Service* —
  <https://legal.yahoo.com/us/en/yahoo/terms/otos/index.html>
- **[S9]** Yahoo Help, *Market coverage and data delays* —
  <https://help.yahoo.com/kb/finance-for-web/SLN2310.html>
- **[S10]** Yahoo Developer Network (no Finance market-data API listed) —
  <https://developer.yahoo.com/>
- **[S11]** `https://query1.finance.yahoo.com/robots.txt` (`Disallow: /`)
- **[S12]** Yahoo, *Developer API Terms of Use* —
  <https://policies.yahoo.com/us/en/yahoo/terms/product-atos/apiforydn/index.htm>
- **[S13]** yfinance README —
  <https://github.com/ranaroussi/yfinance>
- **[S14]** TrueData, *Pricing* — <https://www.truedata.in/price>; and
  *Terms* — <https://www.truedata.in/terms>
- **[S15]** This repository's code, cited inline by `path:line`.

### Appendix A — probe log

```text
$ curl -s -o /dev/null -w '%{http_code}\n' \
  'https://query1.finance.yahoo.com/v8/finance/chart/RELIANCE.NS?interval=1m&range=1d'
200

$ curl ... /v7/finance/quote?symbols=RELIANCE.NS
429 Too Many Requests

$ curl ... /v1/finance/search?q=reliance
429 Too Many Requests

$ curl ... /v8/finance/chart/RELIANCE.NS?interval=1m&range=1mo
429 Too Many Requests
```

The successful response contained 375 one-minute bars and
`regularMarketPrice: 1335.7`, `chartPreviousClose: 1349.1`, timezone
`Asia/Kolkata`, which confirms the endpoint returns usable NSE data — and that
it is a website API, not a contract.

### Appendix B — mapping the existing UI to direct sources

| UI feature (current endpoint) | Direct Upstox (private) | Direct Yahoo (private) |
|---|---|---|
| Ticker / quotes (`/api/charts/quotes`) | `/v3/market-quote/ltp` (500 keys) | `/v7/finance/quote` (crumb) |
| Chart bars (`/api/charts/bars`) | `/v3/historical-candle/...` + intraday | `/v8/finance/chart/...` |
| Live SSE (`/api/live`) | WS V3 (Protobuf) | none official |
| Option chain (`/api/option-chain`) | `/v2/option/chain` | ✗ |
| OI history (`/api/oi-history`) | `/v2/market/oi` | ✗ |
| News (`/api/news`) | `/v2/news` | RSS/page scrape (avoid) |
| FII/DII (`/api/fii-dii`) | `/v2/market/fii`, `/v2/market/dii` | ✗ |
| Search (`/api/charts/search`) | `/v2/instruments/search` | `/v1/finance/search` |
| Paper prices | same quote map | global indices only |

---

*This document is research, not legal advice. Get a lawyer and a written vendor
contract before serving licensed market data to third parties.*
