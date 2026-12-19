//! MARKT Live Market News Terminal document shell (`/news`, `/news.html`).

pub const NEWS_HTML: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1">
<title>MARKT — Market News</title>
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
    <h1>Market News</h1>
    <nav class="site-nav" aria-label="Primary">
      <a href="/">Live Charts</a>
      <a href="/dashboard.html">Markets</a>
      <a href="/ipo">IPO</a>
      <a href="/news" class="on">News</a>
    </nav>
    <span class="grow"></span>
    <span class="sse" id="newsFeedStatus"><span class="dead" id="newsDot"></span><span id="newsStatusTxt">loading</span></span>
  </div>

  <div class="term-card">
    <div class="term-bar">
      <div class="pills" id="newsTabs">
        <button data-mode="all" class="on">All Tracked</button>
        <button data-mode="mine">My Watchlist</button>
      </div>
      <div class="sym-search news-search" id="newsSearchWrap">
        <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" stroke-width="2"><circle cx="11" cy="11" r="7"/><path d="M20 20l-3.5-3.5"/></svg>
        <input id="newsSearch" autocomplete="off" spellcheck="false" placeholder="Filter stock (e.g. RELIANCE)" aria-label="Filter stock news">
        <div class="sym-drop hidden" id="newsDrop"></div>
      </div>
      <button class="tb hidden" id="newsClearStock"></button>
      <span class="grow"></span>
      <span class="term-meta mono" id="newsCount">—</span>
      <span class="term-meta mono" id="newsStamp"></span>
      <button class="tb" id="newsRefresh">Refresh</button>
    </div>

    <div class="term-status-msg hidden" id="newsNotice"></div>

    <div class="news-feed" id="newsList">
      <div class="term-empty mono">Loading live Upstox market news…</div>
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
