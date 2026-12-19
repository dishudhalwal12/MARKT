//! MARKT Live Charts document shell.
//!
//! Generated from the former `public/index.html` static asset. This is the exact byte
//! sequence the browser receives; edit it deliberately and re-check the
//! `web::tests::golden_bytes` fingerprints.

pub const INDEX_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>MARKT — Live Charts</title>
<link rel="icon" href="/favicon.svg">
<link rel="stylesheet" href="/assets/css/styles.css">
<link rel="stylesheet" href="/assets/css/charts.css">
<link rel="stylesheet" href="/assets/css/trade.css">
</head>
<body class="charts-body">

<div class="ticker-bar">
  <div class="ticker-status"><span class="dot" id="mkt-dot"></span><span id="mkt-status">—</span><span class="mono" id="mkt-time"></span></div>
  <div class="ticker-viewport">
    <div class="ticker-track" id="tickerTrack"></div>
  </div>
</div>

<main class="charts-main">
  <div class="page-head">
    <a class="wordmark" href="/">MARKT</a>
    <h1>Live Charts</h1>
    <nav class="site-nav" aria-label="Primary">
      <a href="/" class="on">Live Charts</a>
      <a href="/dashboard.html">Markets</a>
      <a href="/ipo">IPO</a>
      <a href="/news">News</a>
    </nav>
    <div class="cat-pills" id="cats">
      <button data-cat="popular" class="on">Popular</button>
      <button data-cat="indices">Indices</button>
      <button data-cat="stocks">Indian stocks</button>
      <button data-cat="us">US stocks</button>
      <button data-cat="futures">F&amp;O</button>
      <button data-cat="commodities">Commodities</button>
      <button data-cat="forex">Forex</button>
      <button data-cat="crypto">Crypto</button>
    </div>
    <span class="grow"></span>
    <span class="sse" id="sse"><span class="dead" id="sse-dot"></span><span id="sse-txt">connecting</span></span>
  </div>

  <div class="chart-card" id="chartCard">

    <div class="toolbar">
      <div class="sym-search" id="symWrap">
        <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>
        <input id="symSearch" autocomplete="off" spellcheck="false" value="NIFTY" aria-label="Symbol">
        <div class="sym-drop hidden" id="symDrop"></div>
      </div>

      <div class="tf-group">
        <div class="pills tf" id="tf">
          <button data-iv="1s">1s</button>
          <button data-iv="5s">5s</button>
          <button data-iv="1m">1m</button>
          <button data-iv="5m">5m</button>
          <button data-iv="15m" class="on">15m</button>
        </div>
        <button class="tb iv-btn" id="ivBtn" title="Any interval — seconds, minutes, hours, days">
          <span id="ivLabel">Custom</span>
          <svg class="chev" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 9l6 6 6-6"/></svg>
        </button>
        <div class="menu iv-menu hidden" id="ivMenu">
          <div class="lbl">Custom interval</div>
          <div class="iv-form">
            <input id="ivN" type="number" min="1" max="1000" step="1" value="2" inputmode="numeric" aria-label="Interval length">
            <select id="ivUnit" aria-label="Interval unit">
              <option value="s">seconds</option>
              <option value="m" selected>minutes</option>
              <option value="h">hours</option>
              <option value="D">days</option>
              <option value="W">weeks</option>
              <option value="M">months</option>
            </select>
            <button id="ivApply" class="iv-go">Set</button>
          </div>
          <div class="iv-hint">Any length — 2m, 7m, 90m, 3h, 2D. Seconds build from live ticks.</div>
          <div class="sep"></div>
          <div class="lbl">Quick picks</div>
          <div class="iv-quick" id="ivQuick">
            <button data-iv="30s">30s</button>
            <button data-iv="2m">2m</button>
            <button data-iv="3m">3m</button>
            <button data-iv="10m">10m</button>
            <button data-iv="30m">30m</button>
            <button data-iv="45m">45m</button>
            <button data-iv="1h">1h</button>
            <button data-iv="2h">2h</button>
            <button data-iv="3h">3h</button>
            <button data-iv="4h">4h</button>
            <button data-iv="1D">1D</button>
            <button data-iv="2D">2D</button>
            <button data-iv="1W">1W</button>
            <button data-iv="1M">1M</button>
          </div>
        </div>
      </div>

      <div class="menu-wrap">
        <button class="tb" id="typeBtn">
          <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 4v16M12 7v10M18 3v18"/></svg>
          <span id="typeLabel">Candles</span>
          <svg class="chev" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 9l6 6 6-6"/></svg>
        </button>
        <div class="menu hidden" id="typeMenu"></div>
      </div>

      <div class="menu-wrap">
        <button class="tb" id="indBtn">
          <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 18l5-7 4 3 7-10"/></svg>
          Indicators
          <svg class="chev" width="10" height="10" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M6 9l6 6 6-6"/></svg>
        </button>
        <div class="menu ind-menu hidden" id="indMenu"></div>
      </div>

      <button class="tb ghost" disabled title="Upstream gates this behind a signed-in plan">✦ Analyze</button>
      <button class="tb ghost" disabled title="Needs an account upstream">Alert</button>
      <button class="tb ghost" disabled title="Not built yet">Replay</button>
      <button class="tb of-btn hidden" id="ofBtn" title="Live Order Flow &amp; DOM (Desktop only)"><span class="of-dot"></span>Order Flow</button>

      <div class="grow"></div>

      <button class="icon-btn" id="shotBtn" title="Download chart image">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 8h3l2-3h6l2 3h3v11H4z"/><circle cx="12" cy="13" r="3.5"/></svg>
      </button>
      <button class="icon-btn" id="fsBtn" title="Fullscreen">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2"><path d="M4 9V4h5M20 15v5h-5M15 4h5v5M9 20H4v-5"/></svg>
      </button>
    </div>

    <div class="quote-bar">
      <button class="star" id="starBtn" title="Add to My list">☆</button>
      <div class="qb-name">
        <b id="qbSym">—</b>
        <span class="ex" id="qbEx">NSE</span>
        <span class="live-dot" id="qbLive"></span><span class="live-txt" id="qbLiveTxt">Live</span>
      </div>
      <div class="qb-price" id="qbPrice">—</div>
      <div class="qb-chg" id="qbChg"></div>
      <div class="qb-range" id="qbRange"></div>
      <div class="grow"></div>
      <div class="qb-trade">
        <button id="quickBuy" class="buy" title="Paper buy">BUY</button>
        <button id="quickSell" class="sell" title="Paper sell">SELL</button>
      </div>
    </div>

    <div class="chart-body">
      <div class="rail" id="rail">
        <button class="rail-btn on" data-tool="cross" title="Crosshair">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M12 3v18M3 12h18"/><circle cx="12" cy="12" r="3"/></svg>
        </button>
        <button class="rail-btn" data-tool="hline" title="Horizontal line — click the chart">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M3 12h18"/><circle cx="6" cy="12" r="1.6"/><circle cx="18" cy="12" r="1.6"/></svg>
        </button>
        <button class="rail-btn" data-tool="clear" title="Remove drawings">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M4 7h16M9 7V4h6v3M6 7l1 13h10l1-13"/></svg>
        </button>
        <div class="rail-sep"></div>
        <button class="rail-btn" data-tool="zoomin" title="Zoom in">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><circle cx="11" cy="11" r="6.5"/><path d="M11 8v6M8 11h6M20 20l-3.6-3.6"/></svg>
        </button>
        <button class="rail-btn" data-tool="zoomout" title="Zoom out">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><circle cx="11" cy="11" r="6.5"/><path d="M8 11h6M20 20l-3.6-3.6"/></svg>
        </button>
        <button class="rail-btn" data-tool="reset" title="Reset view">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M4 10a8 8 0 1114 5"/><path d="M4 5v5h5"/></svg>
        </button>
        <div class="rail-sep"></div>
        <button class="rail-btn" id="layoutBtn" title="Chart layout">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><rect x="3" y="3" width="8" height="8" rx="1"/><rect x="13" y="3" width="8" height="8" rx="1"/><rect x="3" y="13" width="8" height="8" rx="1"/><rect x="13" y="13" width="8" height="8" rx="1"/></svg>
        </button>
        <div class="rail-sep"></div>
        <button class="rail-btn" id="tradeBtn" title="Paper trading">
          <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" stroke-width="1.7"><path d="M6 4v16M18 4v16"/><path d="M3 8h6M15 8h6M3 16h6M15 16h6"/></svg>
        </button>
      </div>

      <div class="stage">
        <div class="charts-grid layout-1" id="chartsGrid"></div>
        <div class="range-bar">
          <div class="pills range" id="ranges">
            <button data-r="1D">1D</button>
            <button data-r="5D" class="on">5D</button>
            <button data-r="1M">1M</button>
            <button data-r="3M">3M</button>
            <button data-r="6M">6M</button>
            <button data-r="YTD">YTD</button>
            <button data-r="1Y">1Y</button>
            <button data-r="5Y">5Y</button>
            <button data-r="Max">Max</button>
          </div>
          <span class="ind-legend" id="indLegend"></span>
          <button class="rt" id="realtime">Go to realtime</button>
        </div>
      </div>

      <aside class="watch">
        <div class="watch-head">
          <button class="on" data-tab="markets">Markets</button>
          <button data-tab="mine">My list</button>
        </div>
        <div class="watch-tabs" id="watchTabs">
          <button data-cat="popular" class="on">Popular</button>
          <button data-cat="indices">Indices</button>
          <button data-cat="stocks">India</button>
          <button data-cat="us">US</button>
          <button data-cat="futures">F&amp;O</button>
          <button data-cat="commodities">MCX</button>
          <button data-cat="crypto">Crypto</button>
        </div>
        <div class="watch-list" id="watchList"></div>
      </aside>
    </div>

    <div class="chart-foot">
      <span>Data via public feeds · information only, not investment advice.</span>
      <span class="mono" id="footClock"></span>
    </div>

    <section class="trade-dock hidden" id="tradeDock" aria-label="Paper trading">
      <div class="td-head">
        <span class="td-title">Paper</span>
        <span class="td-mode" id="tdMode">—</span>
        <div class="td-tabs" id="tdTabs">
          <button data-tab="positions" class="on">Positions</button>
          <button data-tab="orders">Orders</button>
          <button data-tab="trades">Trades</button>
          <button data-tab="holdings">Holdings</button>
          <button data-tab="missions">Missions</button>
        </div>
        <div class="td-acct" id="tdAcct">loading…</div>
        <button class="td-reset" id="tdReset" title="Reset paper account">Reset</button>
        <button class="td-close" id="tdClose" title="Close">✕</button>
      </div>
      <div class="td-body">
        <div class="td-tables" id="tdTables"></div>
        <aside class="ticket" id="ticket">
          <div class="tk-head">
            <div><div class="tk-sym" id="tkSym">—</div><div class="tk-name" id="tkName">Choose a chart symbol</div></div>
            <div class="tk-ltp" id="tkLtp">—<small>last</small></div>
          </div>
          <div class="tk-exec" id="tkExec">
            <button data-exec="paper" class="on">Local Paper</button>
            <button data-exec="sandbox">Upstox Sandbox</button>
          </div>
          <div class="tk-sbx-status hidden" id="tkSbxStatus"></div>
          <div class="tk-side" id="tkSide">
            <button data-side="BUY" class="buy on">Buy</button>
            <button data-side="SELL" class="sell">Sell</button>
          </div>
          <div class="tk-fields">
            <label>Product<select id="tkProduct"><option value="MIS">MIS · intraday</option><option value="CNC">CNC · delivery</option></select></label>
            <label>Order<select id="tkType"><option value="MARKET">Market</option><option value="LIMIT">Limit</option><option value="SL">SL</option><option value="SL-M">SL-M</option></select></label>
            <label>Qty<input id="tkQty" type="number" min="1" step="1" value="1" inputmode="numeric"></label>
            <label id="tkPriceWrap" class="hidden">Price<input id="tkPrice" type="number" step="0.05" inputmode="decimal"></label>
            <label id="tkTrigWrap" class="hidden">Trigger<input id="tkTrigger" type="number" step="0.05" inputmode="decimal"></label>
          </div>
          <div class="tk-est" id="tkEst"></div>
          <button class="tk-place buy" id="tkPlace">Buy</button>
          <div class="tk-note" id="tkNote">Simulated cash equity. No real orders are sent.</div>
        </aside>
      </div>
      <div class="td-foot">
        <span>Simulated cash equity · MIS 5x · charges approximate · not investment advice</span>
        <span class="mono" id="tdStamp"></span>
      </div>
    </section>
  </div>
</main>

<div class="menu layout-menu hidden" id="layoutMenu"></div>

<div class="paper-modal hidden" id="paperModal">
  <div class="pm-card">
    <div class="pm-head"><span>Session report</span><button id="pmClose">✕</button></div>
    <div class="pm-body" id="pmBody"></div>
  </div>
</div>

<script src="/assets/vendor/lightweight-charts.js"></script>
<script type="module">
  import init, { start } from '/assets/wasm/markt_frontend.js';
  init().then(start);
</script>
</body>
</html>
"##;
