//! MARKT dashboard document shell.
//!
//! Generated from the former `public/dashboard.html` static asset. This is the exact byte
//! sequence the browser receives; edit it deliberately and re-check the
//! `web::tests::golden_bytes` fingerprints.

pub const DASHBOARD_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>MARKT — dashboard</title>
<meta name="description" content="MARKT — live index quotes and NSE option chain.">
<link rel="icon" href="/favicon.svg">
<link rel="stylesheet" href="/assets/css/styles.css">
</head>
<body>

<div class="strip">
  <div class="wrap strip-in" id="ticker">
    <div class="status"><span class="dot" id="mkt-dot"></span><span id="mkt-status">—</span><span id="mkt-time" class="mono" style="color:var(--dim2)"></span></div>
  </div>
</div>

<header class="head">
  <div class="wrap head-in">
    <button class="burger" id="burger" title="Menu" aria-label="Menu">
      <svg width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M3 6h18M3 12h18M3 18h18"/></svg>
    </button>
    <a class="brand" href="#/">
      <span class="mark"><svg viewBox="0 0 24 24" fill="none" stroke="#fff" stroke-width="2.4" stroke-linecap="round"><path d="M4 17l5-6 4 3 7-9"/></svg></span>
      MARKT
    </a>
    <nav class="nav" id="nav">
      <a href="/" data-tab="charts">Charts</a>
      <a href="#/" data-tab="markets">Markets</a>
      <a href="#/option-chain" data-tab="chain">Option Chain</a>
      <a href="#/oi" data-tab="oi">OI Tracker</a>
      <a href="/ipo" data-tab="ipo">IPO</a>
      <a href="/news" data-tab="news">News</a>
    </nav>
    <label class="search">
      <svg width="14" height="14" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>
      <input id="q" placeholder="Search symbol…" autocomplete="off" spellcheck="false">
    </label>
    <span class="sse" id="sse"><span class="dead" id="sse-dot"></span><span id="sse-txt">connecting</span></span>
  </div>
</header>

<main class="wrap">

  <!-- ================= markets ================= -->
  <div id="view-markets">
    <div class="hero">
      <div class="tile"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 19V9M9 19V5M14 19v-7M19 19V8"/></svg></div>
      <h1>NSE &amp; BSE market dashboard</h1>
      <p>Live index quotes, top gainers, FII/DII flows and the full option chain — the same public endpoints, served from your machine.</p>
      <div class="badges">
        <span class="badge">Yahoo Finance indices</span>
        <span class="badge">Upstox option chain</span>
        <span class="badge">SSE push + 60 s chain cache</span>
      </div>
    </div>

    <section>
      <div class="sec-head"><h2>Indices &amp; commodities</h2><span class="sub" id="idx-sub">waiting for stream…</span></div>
      <div class="grid g4" id="indices"></div>
    </section>

    <section>
      <div class="sec-head"><h2>Top gainers</h2><span class="sub">NSE cash · screen=top-gainers</span></div>
      <div class="tbl-wrap"><table class="movers"><thead><tr><th>Symbol</th><th>Company</th><th>LTP</th><th>Change</th><th>Volume</th></tr></thead><tbody id="movers"><tr><td colspan="5"><div class="skel" style="width:60%"></div></td></tr></tbody></table></div>
    </section>

    <section>
      <div class="sec-head"><h2>FII / DII activity</h2><span class="sub">provisional cash-market flows</span></div>
      <div class="grid g2" id="flows"></div>
    </section>
  </div>

  <!-- ================= chain ================= -->
  <div id="view-chain" class="hidden">
    <div class="hero" style="padding:38px 0 18px">
      <div class="tile"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 6h16M4 12h16M4 18h16"/><path d="M8 4v4M16 10v4M10 16v4"/></svg></div>
      <h1>NSE Option Chain</h1>
      <p id="chain-sub">Live chain with OI, OI change, IV, volume, bid/ask, PCR, max pain and gamma zones.</p>
    </div>

    <div class="controls">
      <div class="pills" id="symbols"></div>
      <label class="field">Expiry <select id="expiry"></select></label>
      <label class="field">Strikes <select id="range"><option value="5">±5</option><option value="10">±10</option><option value="20" selected>±20</option><option value="50">all</option></select></label>
      <div class="stamp" id="chain-stamp"></div>
    </div>

    <div class="kpis" id="chain-kpis"></div>

    <div class="chain">
      <div class="chain-scroll">
        <table>
          <thead>
            <tr><th colspan="5" class="ce">CALLS (CE)</th><th class="strike">STRIKE</th><th colspan="5" class="pe">PUTS (PE)</th></tr>
            <tr>
              <th>OI</th><th>OI chg</th><th>Vol</th><th>IV</th><th>LTP</th>
              <th class="strike">Price</th>
              <th>LTP</th><th>IV</th><th>Vol</th><th>OI chg</th><th>OI</th>
            </tr>
          </thead>
          <tbody id="chain-body"></tbody>
        </table>
      </div>
      <div class="chain-foot" id="chain-foot"></div>
    </div>
  </div>

  <!-- ================= oi ================= -->
  <div id="view-oi" class="hidden">
    <div class="hero" style="padding:38px 0 18px">
      <div class="tile"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 18l5-7 4 3 7-10"/><path d="M4 21h16"/></svg></div>
      <h1>OI Tracker</h1>
      <p>Total call and put open interest against spot, sampled by the upstream every ~15 minutes.</p>
    </div>
    <div class="controls">
      <div class="pills" id="oi-symbols"></div>
      <span class="stamp" id="oi-stamp"></span>
    </div>
    <div class="chart-card">
      <div class="legend"><span><i style="background:#3b82f6"></i>Call OI</span><span><i style="background:#f97316"></i>Put OI</span><span><i style="background:#e5e7eb"></i>Spot</span><span id="oi-range" style="margin-left:auto"></span></div>
      <canvas id="oi-canvas" height="340"></canvas>
    </div>
    <div class="kpis" id="oi-kpis" style="margin-top:14px"></div>
  </div>

  <!-- ================= news ================= -->
  <div id="view-news" class="hidden">
    <div class="hero" style="padding:38px 0 18px">
      <div class="tile"><svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round"><path d="M4 5h11v14H6a2 2 0 01-2-2z"/><path d="M15 9h5v8a2 2 0 01-2 2h-3"/><path d="M7 9h5M7 13h5M7 17h3"/></svg></div>
      <h1>Market news</h1>
      <p>Headlines as aggregated by the upstream feed.</p>
    </div>
    <div class="tbl-wrap" style="padding:6px 18px"><div class="news" id="news-list"></div></div>
  </div>

</main>

<footer>
  <div class="wrap row">
    <div>MARKT · data via public market feeds (Yahoo Finance, Upstox).
      Personal analysis only — not a licensed market-data feed, not for order execution.</div>
    <div class="mono" id="foot-stat">—</div>
  </div>
</footer>

<script type="module">
  import init, { start } from '/assets/wasm/markt_frontend.js';
  init().then(start);
</script>
</body>
</html>
"##;
