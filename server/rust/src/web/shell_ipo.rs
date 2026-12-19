//! MARKT IPO Terminal document shell (`/ipo`, `/ipo.html`).

pub const IPO_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>MARKT — IPO Terminal</title>
<link rel="icon" href="/favicon.svg">
<link rel="stylesheet" href="/assets/css/styles.css">
<link rel="stylesheet" href="/assets/css/charts.css">
</head>
<body class="term-body">

<div class="ticker-bar">
  <div class="ticker-status"><span class="dot" id="mkt-dot"></span><span id="mkt-status">—</span><span class="mono" id="mkt-time"></span></div>
  <div class="ticker-viewport">
    <div class="ticker-track" id="tickerTrack"></div>
  </div>
</div>

<main class="term-main">
  <div class="page-head">
    <a class="wordmark" href="/">MARKT</a>
    <h1>IPO Terminal</h1>
    <nav class="site-nav" aria-label="Primary">
      <a href="/">Live Charts</a>
      <a href="/dashboard.html">Markets</a>
      <a href="/ipo" class="on">IPO</a>
      <a href="/news">News</a>
    </nav>
    <span class="grow"></span>
    <span class="sse" id="ipoFeedStatus"><span class="dead" id="ipoDot"></span><span id="ipoStatusTxt">loading</span></span>
  </div>

  <div class="term-card">
    <div class="term-bar">
      <div class="pills" id="ipoTabs">
        <button data-status="open" class="on">Open</button>
        <button data-status="upcoming">Upcoming</button>
        <button data-status="closed">Closed</button>
        <button data-status="listed">Listed</button>
      </div>
      <div class="pills" id="ipoSegs">
        <button data-seg="" class="on">All</button>
        <button data-seg="regular">Mainboard</button>
        <button data-seg="sme">SME</button>
      </div>
      <span class="grow"></span>
      <span class="term-meta mono" id="ipoCount">—</span>
      <span class="term-meta mono" id="ipoStamp"></span>
      <button class="tb" id="ipoRefresh">Refresh</button>
    </div>

    <div class="term-status-msg hidden" id="ipoNotice"></div>

    <div class="term-split" id="ipoSplit">
      <div class="term-table-wrap">
        <table class="term-table">
          <thead>
            <tr>
              <th>Company / Symbol</th>
              <th>Segment</th>
              <th class="num">Price Band</th>
              <th class="num">Lot &amp; Min Inv.</th>
              <th>Issue Dates</th>
              <th class="num">Sub.</th>
              <th>Status</th>
              <th class="num">Listing / Gain</th>
            </tr>
          </thead>
          <tbody id="ipoRows">
            <tr><td colspan="8" class="term-empty mono">Loading Upstox IPOs…</td></tr>
          </tbody>
        </table>
      </div>

      <aside class="term-drawer hidden" id="ipoDrawer" aria-label="IPO Details">
        <div class="drawer-head">
          <div>
            <div class="drawer-title" id="drawerTitle">—</div>
            <div class="drawer-sub mono" id="drawerSub">—</div>
          </div>
          <button class="drawer-close" id="drawerClose" title="Close">✕</button>
        </div>
        <div class="drawer-body" id="drawerBody"></div>
      </aside>
    </div>
  </div>
</main>

<script type="module">
  import init, { start } from '/assets/wasm/markt_frontend.js';
  init().then(start);
</script>
</body>
</html>
"##;
