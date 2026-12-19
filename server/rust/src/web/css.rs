//! MARKT stylesheets, served as `/assets/css/*.css`.
//!
//! Each constant is the exact byte sequence the browser receives. Edit
//! deliberately; the `web::tests::golden_bytes` fingerprints will catch
//! accidents.

/// Shared dashboard shell.
pub const STYLES_CSS: &str = r##":root{
  --bg:#0a0a0c; --bg2:#0e0e12; --panel:#131318; --panel2:#17171d; --line:#24242c;
  --txt:#f4f4f7; --dim:#9a9aa7; --dim2:#6c6c78;
  --acc:#3b82f6; --acc2:#60a5fa; --green:#22c55e; --red:#ef4444; --amber:#f59e0b;
  --radius:14px;
}
*{box-sizing:border-box}
html,body{margin:0;padding:0}
body{
  background:var(--bg); color:var(--txt);
  font:14px/1.55 -apple-system,BlinkMacSystemFont,"Segoe UI",Inter,Roboto,sans-serif;
  -webkit-font-smoothing:antialiased;
}
a{color:inherit;text-decoration:none}
button{font:inherit;color:inherit;background:none;border:none;cursor:pointer}
code,.mono{font-family:ui-monospace,SFMono-Regular,Menlo,Consolas,monospace;font-variant-numeric:tabular-nums}
.wrap{max-width:1320px;margin:0 auto;padding:0 20px}
.up{color:var(--green)} .down{color:var(--red)} .flat{color:var(--dim)}
.hidden{display:none!important}

/* ---------- ticker strip ---------- */
.strip{background:#08080a;border-bottom:1px solid var(--line);font-size:12.5px}
.strip-in{display:flex;align-items:center;gap:0;height:38px;overflow-x:auto;scrollbar-width:none}
.strip-in::-webkit-scrollbar{display:none}
.status{display:flex;align-items:center;gap:7px;padding-right:16px;color:var(--dim);white-space:nowrap}
.dot{width:7px;height:7px;border-radius:50%;background:var(--dim2)}
.dot.open{background:var(--green);box-shadow:0 0 8px rgba(34,197,94,.8)}
.dot.closed{background:var(--red)}
.dot.pre{background:var(--amber)}
.chip{display:flex;align-items:baseline;gap:7px;padding:0 16px;border-left:1px solid var(--line);white-space:nowrap;height:100%;align-items:center}
.chip b{font-weight:600;font-size:11.5px;color:var(--dim);letter-spacing:.02em}
.chip .p{font-weight:600}
.chip .c{font-size:11.5px}

/* ---------- header ---------- */
.head{position:sticky;top:0;z-index:50;background:rgba(10,10,12,.82);backdrop-filter:blur(14px);border-bottom:1px solid var(--line)}
.head-in{display:flex;align-items:center;gap:18px;height:58px}
.burger{width:34px;height:34px;display:grid;place-items:center;border-radius:8px;color:var(--dim)}
.burger:hover{background:var(--panel2);color:var(--txt)}
.brand{display:flex;align-items:center;gap:9px;font-weight:700;font-size:16px;letter-spacing:-.01em;margin-right:auto}
.brand .mark{width:26px;height:26px;border-radius:7px;background:linear-gradient(145deg,#3b82f6,#1d4ed8);display:grid;place-items:center}
.brand .mark svg{width:15px;height:15px}
.brand .local{font-size:10px;font-weight:600;color:var(--acc2);border:1px solid #1e3a5f;background:#0d1b2e;padding:2px 7px;border-radius:99px;letter-spacing:.06em;text-transform:uppercase}
.nav{display:flex;gap:4px;align-items:center}
.nav a{padding:7px 11px;border-radius:8px;font-size:13px;color:var(--dim)}
.nav a:hover{background:var(--panel2);color:var(--txt)}
.nav a.on{color:var(--txt);background:var(--panel2)}
.search{display:flex;align-items:center;gap:7px;background:var(--panel);border:1px solid var(--line);border-radius:9px;padding:7px 11px;color:var(--dim);width:220px}
.search input{background:none;border:none;outline:none;color:var(--txt);font-size:13px;width:100%}
.pill-btn{display:flex;align-items:center;gap:7px;background:var(--acc);color:#fff;font-weight:600;font-size:13px;padding:8px 14px;border-radius:9px}
.pill-btn:hover{background:#2f76ea}
.sse{display:flex;align-items:center;gap:6px;font-size:11px;color:var(--dim2)}
.sse .live{width:6px;height:6px;border-radius:50%;background:var(--green)}
.sse .dead{width:6px;height:6px;border-radius:50%;background:var(--red)}

/* ---------- hero ---------- */
.hero{text-align:center;padding:52px 0 30px}
.hero .tile{width:62px;height:62px;margin:0 auto 22px;border-radius:18px;background:var(--panel);border:1px solid var(--line);display:grid;place-items:center}
.hero .tile svg{width:30px;height:30px;color:var(--acc)}
.hero h1{font-size:clamp(26px,3.4vw,40px);line-height:1.15;letter-spacing:-.03em;margin:0 0 14px;font-weight:800}
.hero p{max-width:640px;margin:0 auto;color:var(--dim);font-size:15px}
.hero .badges{display:flex;gap:8px;justify-content:center;margin-top:18px;flex-wrap:wrap}
.badge{font-size:11.5px;color:var(--dim);border:1px solid var(--line);background:var(--panel);padding:4px 10px;border-radius:99px}

/* ---------- sections / cards ---------- */
section{margin:34px 0}
.sec-head{display:flex;align-items:baseline;justify-content:space-between;gap:16px;margin-bottom:14px}
.sec-head h2{font-size:17px;letter-spacing:-.01em;margin:0}
.sec-head .sub{color:var(--dim2);font-size:12px}
.grid{display:grid;gap:12px}
.g4{grid-template-columns:repeat(auto-fit,minmax(220px,1fr))}
.g2{grid-template-columns:repeat(auto-fit,minmax(320px,1fr))}
.card{background:var(--panel);border:1px solid var(--line);border-radius:var(--radius);padding:16px 18px}
.card .k{color:var(--dim);font-size:11.5px;text-transform:uppercase;letter-spacing:.07em}
.card .v{font-size:26px;font-weight:700;letter-spacing:-.02em;margin-top:6px;font-variant-numeric:tabular-nums}
.card .d{font-size:12.5px;margin-top:4px;color:var(--dim)}
.big-index{position:relative;overflow:hidden}
.big-index .bar{position:absolute;left:0;bottom:0;height:2px;background:var(--acc);opacity:.5}
.big-index .top{display:flex;justify-content:space-between;align-items:flex-start;gap:8px}
.big-index .sym{font-size:11px;color:var(--dim2);letter-spacing:.04em}

table{width:100%;border-collapse:collapse}
th{font-size:10.5px;text-transform:uppercase;letter-spacing:.07em;color:var(--dim2);font-weight:600;padding:8px 10px;text-align:right;border-bottom:1px solid var(--line);white-space:nowrap}
th:first-child,td:first-child{text-align:left}
td{padding:8px 10px;border-bottom:1px solid #191920;text-align:right;font-size:13px;font-variant-numeric:tabular-nums;white-space:nowrap}
tbody tr:hover{background:#15151b}
.tbl-wrap{background:var(--panel);border:1px solid var(--line);border-radius:var(--radius);overflow:hidden}
.movers td:nth-child(2){max-width:340px;overflow:hidden;text-overflow:ellipsis}
.news{display:flex;flex-direction:column}
.news a{display:block;padding:12px 0;border-bottom:1px solid #191920}
.news a:last-child{border-bottom:none}
.news .t{font-size:13.5px;line-height:1.45}
.news .m{font-size:11.5px;color:var(--dim2);margin-top:4px}

/* ---------- chain controls ---------- */
.controls{display:flex;gap:10px;flex-wrap:wrap;align-items:center;margin:16px 0}
.pills{display:flex;background:var(--panel);border:1px solid var(--line);border-radius:10px;padding:3px;gap:2px;flex-wrap:wrap}
.pills button{padding:6px 12px;border-radius:7px;font-size:12.5px;color:var(--dim);font-weight:600}
.pills button.on{background:var(--acc);color:#fff}
.pills button:hover:not(.on){color:var(--txt);background:var(--panel2)}
select{background:var(--panel);border:1px solid var(--line);color:var(--txt);border-radius:9px;padding:8px 11px;font-size:13px;outline:none}
.field{display:flex;align-items:center;gap:8px;color:var(--dim2);font-size:12px}
.stamp{margin-left:auto;color:var(--dim2);font-size:11.5px;text-align:right;line-height:1.4}
.stamp b{color:var(--dim);font-weight:600}

.kpis{display:grid;grid-template-columns:repeat(auto-fit,minmax(150px,1fr));gap:10px;margin:14px 0 18px}
.kpi{background:var(--panel);border:1px solid var(--line);border-radius:12px;padding:12px 14px}
.kpi .k{font-size:10.5px;text-transform:uppercase;letter-spacing:.07em;color:var(--dim2)}
.kpi .v{font-size:19px;font-weight:700;margin-top:3px;font-variant-numeric:tabular-nums}
.kpi .s{font-size:11px;color:var(--dim2);margin-top:2px}

/* ---------- chain table ---------- */
.chain{border:1px solid var(--line);border-radius:var(--radius);overflow:hidden;background:var(--panel)}
.chain-scroll{max-height:min(72vh,780px);overflow:auto}
.chain table{font-size:12.5px}
.chain th{position:sticky;top:0;background:#15151b;z-index:2}
.chain thead tr:first-child th{font-size:10px;color:var(--dim2);text-align:center;padding:6px;border-bottom:1px solid var(--line)}
.chain thead tr:first-child th.ce{color:#7fb2ff;background:#101722}
.chain thead tr:first-child th.pe{color:#ffb27f;background:#1a1310}
.chain td{padding:6px 10px}
.chain .strike{font-weight:700;background:#101015;border-left:1px solid var(--line);border-right:1px solid var(--line)}
.chain tr.atm td{background:#10233d}
.chain tr.atm .strike{background:#14304f;color:#cfe6ff}
.chain tr.itm-ce td.ce-cell{background:#0e1622}
.chain tr.itm-pe td.pe-cell{background:#1a1210}
.chain .oi-bar{position:relative;z-index:1;display:inline-block;min-width:44px;padding:0 4px}
.chain .oi-bar::before{content:"";position:absolute;inset:2px 4px 2px auto;width:var(--w);background:rgba(59,130,246,.16);border-radius:3px;z-index:-1}
.chain td.pe-cell .oi-bar::before{background:rgba(249,115,22,.16)}
.chain .zero{color:#4b4b57}
.chain .atm-tag{font-size:9px;background:var(--acc);color:#fff;padding:1px 4px;border-radius:3px;margin-left:5px;vertical-align:middle}
.chain-foot{display:flex;justify-content:space-between;gap:12px;padding:10px 14px;border-top:1px solid var(--line);font-size:11.5px;color:var(--dim2);flex-wrap:wrap}

/* ---------- oi chart ---------- */
.chart-card{background:var(--panel);border:1px solid var(--line);border-radius:var(--radius);padding:14px}
canvas{width:100%;display:block}
.legend{display:flex;gap:16px;font-size:11.5px;color:var(--dim);margin-bottom:8px;flex-wrap:wrap}
.legend i{display:inline-block;width:9px;height:9px;border-radius:2px;margin-right:5px}

footer{border-top:1px solid var(--line);margin-top:50px;padding:22px 0 40px;color:var(--dim2);font-size:11.5px}
footer .row{display:flex;justify-content:space-between;gap:20px;flex-wrap:wrap}
footer a{color:var(--acc2)}

.err{background:#2a1215;border:1px solid #55202a;color:#ffb3b3;border-radius:10px;padding:12px 14px;font-size:12.5px}
.skel{background:linear-gradient(90deg,#141419,#1b1b22,#141419);background-size:200% 100%;animation:sk 1.2s infinite;border-radius:6px;height:12px}
@keyframes sk{0%{background-position:200% 0}100%{background-position:-200% 0}}
@media(max-width:820px){
  .nav,.search{display:none}
  .hero{padding:34px 0 20px}
  .stamp{margin-left:0;text-align:left;width:100%}
}

/* ---- MARKT theme override: OLED black, off-white, green, red only ---- */
:root{
  --bg:#000;--bg2:#000;--panel:#000;--panel2:rgba(255,255,255,.07);
  --line:rgba(245,245,247,.13);--txt:#f5f5f7;--dim:rgba(245,245,247,.58);--dim2:rgba(245,245,247,.34);
  --acc:#f5f5f7;--acc2:#f5f5f7;--green:#30d158;--red:#ff453a;--amber:#ff453a;
}
body{background:#000}
.brand .mark{background:#f5f5f7!important}
.brand .mark svg{stroke:#000!important}
.pill-btn{background:#f5f5f7;color:#000}
.pill-btn:hover{background:#dcdce1}
.hero .tile,.card,.kpi,.tbl-wrap,.chain,.watch-list,.chart-card{border-color:var(--line)}
.chip .p,.qb-price{color:var(--txt)}
"##;

/// Charts page and multi-pane layout.
pub const CHARTS_CSS: &str = r##"/* MARKT — OLED theme. Palette: black, off-white, Apple green, Apple red. */
:root{
  --bg:#000000; --panel:#000000; --panel2:rgba(255,255,255,.07);
  --txt:#f5f5f7; --dim:rgba(245,245,247,.58); --dim2:rgba(245,245,247,.34);
  --line:rgba(245,245,247,.13); --line2:rgba(245,245,247,.22);
  --green:#30d158; --red:#ff453a; --amber:#ff453a;
  --acc:#f5f5f7; --acc2:#f5f5f7;
  --radius:12px;
}
html,body{background:#000}
body.charts-body{
  margin:0;background:#000;color:var(--txt);height:100vh;display:flex;flex-direction:column;overflow:hidden;
  font:13px/1.5 -apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI",Inter,sans-serif;
  -webkit-font-smoothing:antialiased;
}
.charts-body *{box-sizing:border-box}
.charts-body a{color:inherit;text-decoration:none}
.charts-body button{font:inherit;color:inherit;background:none;border:none;cursor:pointer;padding:0}
.mono,.charts-body .mono{font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-variant-numeric:tabular-nums}
.up{color:var(--green)} .down{color:var(--red)} .flat{color:var(--dim)}
.hidden{display:none!important}

/* ---------------------------------------------------------------- ticker */
.ticker-bar{
  flex:0 0 auto;display:flex;align-items:stretch;height:34px;background:#000;
  border-bottom:1px solid var(--line);overflow:hidden;
}
.ticker-status{
  display:flex;align-items:center;gap:7px;padding:0 14px;border-right:1px solid var(--line);
  font-size:10.5px;letter-spacing:.09em;text-transform:uppercase;color:var(--dim);white-space:nowrap;flex:0 0 auto;
}
.ticker-status .dot{width:6px;height:6px;border-radius:50%;background:var(--dim2)}
.ticker-status .dot.open{background:var(--green);box-shadow:0 0 8px rgba(48,209,88,.9)}
.ticker-status .dot.closed{background:var(--red)}
.ticker-status .dot.pre{background:var(--red)}
.ticker-status #mkt-time{letter-spacing:.02em;text-transform:none;color:var(--dim2)}
.ticker-viewport{flex:1;min-width:0;overflow:hidden;position:relative;display:flex;align-items:center}
.ticker-viewport::before,.ticker-viewport::after{
  content:"";position:absolute;top:0;bottom:0;width:42px;pointer-events:none;z-index:2;
}
.ticker-viewport::before{left:0;background:linear-gradient(270deg,transparent,#000)}
.ticker-viewport::after{right:0;background:linear-gradient(90deg,transparent,#000)}
.ticker-track{display:flex;width:max-content;will-change:transform;animation:marquee 70s linear infinite}
.ticker-viewport:hover .ticker-track{animation-play-state:paused}
.ticker-group{display:flex;align-items:center}
.titem{display:flex;align-items:baseline;gap:8px;padding:0 22px;border-right:1px solid rgba(245,245,247,.08);white-space:nowrap}
.titem .tn{font-size:10px;letter-spacing:.09em;text-transform:uppercase;color:var(--dim2)}
.titem .tp{font-size:12px;font-weight:600;font-variant-numeric:tabular-nums}
.titem .tc{font-size:10.5px;font-variant-numeric:tabular-nums}
@keyframes marquee{from{transform:translateX(0)}to{transform:translateX(-50%)}}

/* ---------------------------------------------------------------- head */
.charts-main{flex:1;min-height:0;display:flex;flex-direction:column;padding:0 12px 10px;max-width:1780px;margin:0 auto;width:100%}
.page-head{display:flex;align-items:center;gap:16px;padding:9px 2px 8px;flex-wrap:wrap;flex:0 0 auto}
.wordmark{display:flex;align-items:baseline;gap:5px;font-weight:800;font-size:15px;letter-spacing:.04em}
.page-head h1{font-size:15px;font-weight:600;margin:0;color:var(--dim);padding-left:14px;border-left:1px solid var(--line);letter-spacing:0}
.page-head .grow{flex:1}
.sse{display:flex;align-items:center;gap:6px;font-size:10.5px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim2)}
.sse .live{width:5px;height:5px;border-radius:50%;background:var(--green)}
.sse .dead{width:5px;height:5px;border-radius:50%;background:var(--red)}

/* ---------------------------------------------------------------- pills */
.pills{display:flex;gap:2px;background:transparent;border:1px solid var(--line);border-radius:8px;padding:2px}
.pills button{padding:4px 9px;border-radius:6px;font-size:11px;color:var(--dim);font-weight:600;letter-spacing:.02em}
.pills button:hover{color:var(--txt)}
.pills button.on{background:var(--txt);color:#000}
.cat-pills{display:flex;gap:2px;border:1px solid var(--line);border-radius:8px;padding:2px;flex-wrap:wrap}
.cat-pills button{padding:4px 9px;border-radius:6px;font-size:11px;color:var(--dim)}
.cat-pills button.on{background:var(--txt);color:#000}
.cat-pills button:hover:not(.on){color:var(--txt)}

/* ---------------------------------------------------------------- card */
.chart-card{flex:1;min-height:0;display:flex;flex-direction:column;background:#000;border:1px solid var(--line);border-radius:var(--radius);overflow:hidden;position:relative}
.chart-card:fullscreen{border-radius:0;border:none}

.toolbar{display:flex;align-items:center;gap:6px;padding:6px 8px;border-bottom:1px solid var(--line);flex-wrap:nowrap;overflow-x:auto;scrollbar-width:none}
.toolbar::-webkit-scrollbar{display:none}
.toolbar .grow{flex:1}
.sym-search{display:flex;align-items:center;gap:6px;border:1px solid var(--line);border-radius:7px;padding:5px 8px;color:var(--dim);position:relative;min-width:126px}
.sym-search:focus-within{border-color:var(--line2)}
.sym-search input{background:none;border:none;outline:none;color:var(--txt);font-size:12px;font-weight:600;width:72px;text-transform:uppercase;letter-spacing:.03em}
.pills.tf button{padding:4px 7px;font-size:10.5px}
.tb{display:flex;align-items:center;gap:5px;padding:5px 9px;border-radius:7px;border:1px solid var(--line);font-size:11.5px;color:var(--dim);white-space:nowrap}
.tb:hover{color:var(--txt);border-color:var(--line2)}
.tb.ghost{opacity:.32;cursor:not-allowed}
.tb .chev{opacity:.5}
.icon-btn{width:28px;height:28px;display:grid;place-items:center;border-radius:6px;color:var(--dim);border:1px solid transparent}
.icon-btn:hover{color:var(--txt);border-color:var(--line)}

/* menus */
.menu-wrap{position:relative}
.menu{position:absolute;top:calc(100% + 6px);left:0;z-index:80;background:#000;border:1px solid var(--line2);border-radius:10px;box-shadow:0 18px 50px rgba(0,0,0,.95);min-width:200px;padding:5px}
.menu button{display:flex;width:100%;align-items:center;gap:8px;padding:6px 8px;border-radius:6px;font-size:12px;color:var(--dim);text-align:left}
.menu button:hover{background:rgba(245,245,247,.06);color:var(--txt)}
.menu button.on{color:var(--txt)}
.menu .chk{width:12px;height:12px;border:1px solid var(--line2);border-radius:3px;display:grid;place-items:center;font-size:8px;color:transparent;flex:0 0 auto}
.menu button.on .chk{background:var(--txt);border-color:var(--txt);color:#000}
.menu .sep{height:1px;background:var(--line);margin:5px 3px}
.menu .lbl{font-size:9px;text-transform:uppercase;letter-spacing:.12em;color:var(--dim2);padding:6px 8px 3px}
.menu .swatch{margin-left:auto;width:14px;height:14px;padding:0;border:1px solid var(--line2);border-radius:50%;background:none;cursor:pointer;-webkit-appearance:none;appearance:none;overflow:hidden}
.menu .swatch::-webkit-color-swatch-wrapper{padding:0}
.menu .swatch::-webkit-color-swatch{border:none;border-radius:50%}
.menu .swatch::-moz-color-swatch{border:none;border-radius:50%}

/* quote bar */
.quote-bar{display:flex;align-items:center;gap:10px;padding:6px 10px;border-bottom:1px solid var(--line);background:#000;white-space:nowrap;overflow-x:auto;scrollbar-width:none}
.quote-bar::-webkit-scrollbar{display:none}
.star{font-size:15px;color:var(--dim2);line-height:1}
.star.on{color:var(--txt)}
.qb-name{display:flex;align-items:center;gap:6px;font-size:13px}
.qb-name .ex{font-size:9px;letter-spacing:.08em;border:1px solid var(--line);border-radius:3px;padding:0 4px;color:var(--dim2)}
.live-dot{width:5px;height:5px;border-radius:50%;background:var(--green);display:inline-block}
.live-txt{font-size:10px;letter-spacing:.06em;text-transform:uppercase;color:var(--green)}
.qb-price{font-size:18px;font-weight:700;font-variant-numeric:tabular-nums;letter-spacing:-.01em}
.qb-chg{font-size:12px;font-variant-numeric:tabular-nums}
.qb-range{font-size:10.5px;color:var(--dim2);margin-left:4px}

/* body */
.chart-body{flex:1;min-height:0;display:grid;grid-template-columns:40px minmax(0,1fr) 250px;grid-template-rows:minmax(0,1fr)}
.rail{border-right:1px solid var(--line);display:flex;flex-direction:column;align-items:center;gap:1px;padding:5px 0;overflow-y:auto;scrollbar-width:none}
.rail::-webkit-scrollbar{display:none}
.rail-btn{width:28px;height:28px;display:grid;place-items:center;border-radius:6px;color:var(--dim2)}
.rail-btn:hover{color:var(--txt);background:rgba(245,245,247,.06)}
.rail-btn.on{color:var(--txt);background:rgba(245,245,247,.09)}
.rail-sep{width:16px;height:1px;background:var(--line);margin:5px 0}

.stage{position:relative;display:flex;flex-direction:column;min-width:0;background:#000}
.chart{flex:1;min-height:0}
.ohlc{position:absolute;left:9px;top:6px;z-index:5;font-size:10.5px;color:var(--dim);pointer-events:none;font-variant-numeric:tabular-nums;display:flex;gap:8px;flex-wrap:wrap;max-width:calc(100% - 18px);line-height:1.5}
.ohlc b{font-weight:600}
.ohlc .t{color:var(--dim2);letter-spacing:.02em}
.range-bar{height:30px;display:flex;align-items:center;gap:8px;border-top:1px solid var(--line);padding:0 8px;background:#000}
.pills.range{padding:1px}
.pills.range button{padding:2px 7px;font-size:10px}
.ind-legend{font-size:9.5px;letter-spacing:.06em;text-transform:uppercase;color:var(--dim2);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;max-width:34%}
.rt{margin-left:auto;font-size:10.5px;color:var(--dim);padding:3px 7px;border-radius:5px;border:1px solid var(--line)}
.rt:hover{color:var(--txt);border-color:var(--line2)}

/* watchlist */
.watch{border-left:1px solid var(--line);display:flex;flex-direction:column;min-height:0;background:#000}
.watch-head{display:flex;gap:2px;padding:5px;border-bottom:1px solid var(--line)}
.watch-head button{flex:1;padding:4px;border-radius:5px;font-size:10.5px;color:var(--dim)}
.watch-head button.on{background:var(--txt);color:#000}
.watch-tabs{display:flex;gap:1px;padding:5px;overflow-x:auto;border-bottom:1px solid var(--line);scrollbar-width:none}
.watch-tabs::-webkit-scrollbar{display:none}
.watch-tabs button{padding:2px 6px;border-radius:4px;font-size:9.5px;letter-spacing:.04em;text-transform:uppercase;color:var(--dim2);white-space:nowrap}
.watch-tabs button.on{color:var(--txt);background:rgba(245,245,247,.09)}
.watch-list{flex:1;overflow-y:auto;padding:3px}
.watch-list::-webkit-scrollbar{width:8px}
.watch-list::-webkit-scrollbar-thumb{background:rgba(245,245,247,.14);border-radius:4px}
.wrow{display:flex;align-items:center;gap:8px;padding:6px 7px;border-radius:6px;cursor:pointer;border-left:2px solid transparent}
.wrow:hover{background:rgba(245,245,247,.05)}
.wrow.on{background:rgba(245,245,247,.07);border-left-color:var(--txt)}
.wrow .info{min-width:0;flex:1}
.wrow .tk{font-size:11.5px;font-weight:600;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.wrow .nm{font-size:9.5px;color:var(--dim2);white-space:nowrap;overflow:hidden;text-overflow:ellipsis;margin-top:1px}
.wrow .px{text-align:right;font-size:11.5px;font-variant-numeric:tabular-nums}
.wrow .pc{text-align:right;font-size:9.5px;font-variant-numeric:tabular-nums}
.wrow .st{color:rgba(245,245,247,.25);font-size:11px;padding-left:2px}
.wrow .st.on{color:var(--txt)}
.sym-empty{padding:10px;color:var(--dim2);font-size:11px}

.chart-foot{display:flex;justify-content:space-between;gap:10px;padding:5px 9px;border-top:1px solid var(--line);font-size:9.5px;letter-spacing:.04em;color:var(--dim2);background:#000}

/* search dropdown */
.sym-drop{position:absolute;top:calc(100% + 6px);left:0;z-index:90;width:330px;max-height:320px;overflow:auto;background:#000;border:1px solid var(--line2);border-radius:10px;box-shadow:0 18px 50px rgba(0,0,0,.95);padding:4px}
.sym-item{display:flex;align-items:center;gap:8px;padding:6px 7px;border-radius:5px;cursor:pointer}
.sym-item:hover,.sym-item.sel{background:rgba(245,245,247,.08)}
.sym-item .tk{font-size:12px;font-weight:600}
.sym-item .nm{font-size:10px;color:var(--dim2);flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.sym-item .ex{font-size:9px;color:var(--dim2);border:1px solid var(--line);padding:0 4px;border-radius:3px}

@media(max-width:1180px){.chart-body{grid-template-columns:40px minmax(0,1fr)}.watch{display:none}}
@media(max-width:760px){
  .rail{display:none}
  .chart-body{grid-template-columns:minmax(0,1fr)}
  .qb-range{display:none}
  .page-head h1{display:none}
}

/* ---------------------------------------------------------------- multi-chart */
.charts-grid{
  --col-step:100%;--row-step:100%;
  --grid-line:rgba(220,235,255,.52);--grid-glow:rgba(120,185,255,.4);
  flex:1;min-height:0;height:100%;display:grid;gap:7px;background:#000;position:relative;
}
.layout-1{grid-template-columns:1fr;grid-template-rows:1fr}
.layout-2{--col-step:50%;grid-template-columns:1fr 1fr;grid-template-rows:1fr}
.layout-4{--col-step:50%;--row-step:50%;grid-template-columns:1fr 1fr;grid-template-rows:1fr 1fr}
.layout-6{--col-step:33.3333%;--row-step:50%;grid-template-columns:repeat(3,1fr);grid-template-rows:1fr 1fr}
.layout-8{--col-step:25%;--row-step:50%;grid-template-columns:repeat(4,1fr);grid-template-rows:1fr 1fr}
/* one continuous 1px lattice through the gutters, drawn above the charts */
.charts-grid::after{
  content:"";position:absolute;inset:0;z-index:2;pointer-events:none;
  background-image:
    repeating-linear-gradient(90deg,transparent 0,transparent calc(var(--col-step) - 1px),var(--grid-line) calc(var(--col-step) - 1px),var(--grid-line) var(--col-step)),
    repeating-linear-gradient(0deg,transparent 0,transparent calc(var(--row-step) - 1px),var(--grid-line) calc(var(--row-step) - 1px),var(--grid-line) var(--row-step));
  filter:drop-shadow(0 0 1px rgba(220,240,255,.45)) drop-shadow(0 0 8px var(--grid-glow)) drop-shadow(0 0 20px rgba(90,160,255,.16));
}
.layout-1::after{display:none}
.chart-card:fullscreen .charts-grid{gap:9px;padding:8px}
.chart-card:fullscreen .charts-grid::after{inset:8px}
.pane{position:relative;min-width:0;min-height:0;background:#000;overflow:hidden}
.pane::after{content:"";position:absolute;inset:0;z-index:6;pointer-events:none;border:1px solid transparent;border-radius:2px;transition:border-color .15s ease,box-shadow .15s ease}
.pane.active{z-index:3}
.pane.active::after{border-color:rgba(245,245,247,.55);box-shadow:inset 0 0 0 1px rgba(245,245,247,.07),0 0 10px rgba(190,220,255,.2)}
.pane-head{position:absolute;left:7px;top:4px;z-index:5;display:flex;align-items:baseline;gap:6px;font-size:9.5px;max-width:calc(100% - 14px);pointer-events:none;white-space:nowrap}
.pane-head .ps{font-weight:700;font-size:10px;color:var(--txt);pointer-events:auto;cursor:pointer;letter-spacing:.02em}
.pane-head .ps:hover{text-decoration:underline}
.pane-head .pn{color:var(--dim2);overflow:hidden;text-overflow:ellipsis;max-width:110px}
.pane-head .pp{font-weight:600;color:var(--txt);font-variant-numeric:tabular-nums}
.pane-head .pc{font-variant-numeric:tabular-nums}
.pane-ohlc{position:absolute;left:7px;top:18px;z-index:5;font-size:8.5px;color:var(--dim2);pointer-events:none;white-space:nowrap;font-variant-numeric:tabular-nums;letter-spacing:.01em}
.pane-ohlc b{font-weight:600;color:var(--dim)}
.chart-card:fullscreen .watch{display:none}
.chart-card:fullscreen .chart-body{grid-template-columns:40px minmax(0,1fr)}
.layout-menu{min-width:170px}
.layout-menu .lg{display:grid;grid-template-columns:repeat(4,7px);grid-template-rows:repeat(2,7px);gap:1.5px;margin-left:auto}
.layout-menu .lg i{background:rgba(245,245,247,.22);border-radius:1px}
.layout-menu .lg i.on{background:var(--txt)}
.layout-menu button.on{color:var(--txt)}
.layout-6 .pane-head .pn,.layout-8 .pane-head .pn{display:none}
.layout-6 .pane-ohlc,.layout-8 .pane-ohlc{display:none}
.layout-6 .pane-head,.layout-8 .pane-head{font-size:9px;gap:4px;top:3px;left:5px}
.layout-6 .pane-head .pp,.layout-8 .pane-head .pp{font-size:9.5px}
.layout-6 .pane-head .pc,.layout-8 .pane-head .pc{font-size:8.5px}

/* timeframe group + custom interval */
.tf-group{display:flex;align-items:center;gap:4px}
.tb.on{background:var(--txt);color:#000;border-color:var(--txt)}
.tb.on .chev{opacity:.7}
.iv-menu{width:252px;min-width:252px}
.iv-form{display:flex;gap:5px;align-items:center;padding:2px 6px 4px}
.iv-form input{width:56px;flex:0 0 auto;background:#0b0b0d;border:1px solid var(--line2);border-radius:6px;color:var(--txt);font-size:12px;padding:4px 6px;outline:none;font-variant-numeric:tabular-nums}
.iv-form input:focus{border-color:rgba(245,245,247,.45)}
.iv-form select{flex:1 1 0;min-width:0;background:#0b0b0d;border:1px solid var(--line2);border-radius:6px;color:var(--txt);font-size:11.5px;padding:4px 3px;outline:none}
.iv-form .iv-go{width:auto;flex:0 0 auto;padding:4px 10px;border:1px solid var(--line2);border-radius:6px;color:var(--txt);font-size:11.5px;font-weight:600}
.iv-form .iv-go:hover{background:rgba(245,245,247,.08)}
.iv-hint{padding:0 8px 5px;font-size:9px;line-height:1.45;color:var(--dim2);letter-spacing:.01em}
.iv-quick{display:flex;flex-wrap:wrap;gap:3px;padding:2px 6px 5px}
.iv-quick button{width:auto;padding:3px 7px;border:1px solid var(--line);border-radius:5px;font-size:10.5px;color:var(--dim);font-variant-numeric:tabular-nums}
.iv-quick button:hover{background:rgba(245,245,247,.08);color:var(--txt)}
.iv-quick button.on{background:var(--txt);color:#000;border-color:var(--txt)}

/* sub-minute panes have no upstream history — explain instead of showing nothing */
.pane-note{position:absolute;left:50%;top:47%;transform:translate(-50%,-50%);z-index:4;max-width:min(400px,84%);text-align:center;font-size:10.5px;line-height:1.55;color:var(--dim2);pointer-events:none;letter-spacing:.01em}
.pane-note b{color:var(--dim);font-weight:600}
.pane-note.live{left:8px;top:auto;bottom:5px;transform:none;text-align:left;font-size:8.5px;opacity:.8;max-width:calc(100% - 70px);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.layout-6 .pane-note.live,.layout-8 .pane-note.live{display:none}

/* ---------------------------------------------------------------- desktop order flow dock */
@media(max-width:768px){#ofBtn,.of-btn,#ofDock,.of-dock{display:none!important}}
.of-btn{gap:6px}
.of-btn .of-dot{width:5px;height:5px;border-radius:50%;background:var(--dim2);flex:0 0 auto}
.of-btn.on .of-dot{background:#000}
.of-btn.live .of-dot{background:var(--green)}
.chart-body.of-open{grid-template-columns:40px minmax(0,1fr) var(--of-w,368px) 250px}
@media(max-width:1180px){.chart-body.of-open{grid-template-columns:40px minmax(0,1fr) var(--of-w,348px)}}
.chart-card:fullscreen .chart-body.of-open{grid-template-columns:40px minmax(0,1fr) var(--of-w,368px)}

.of-dock{position:relative;display:flex;flex-direction:column;min-width:0;min-height:0;background:#000;border-left:1px solid var(--line);overflow:hidden;font-variant-numeric:tabular-nums}
.of-dock.hidden{display:none!important}
.of-resizer{position:absolute;left:-3px;top:0;bottom:0;width:6px;cursor:col-resize;z-index:12}
.of-resizer:hover,.of-resizer.drag{background:rgba(245,245,247,.18)}

.of-head{display:flex;align-items:center;gap:7px;padding:6px 9px;border-bottom:1px solid var(--line);flex:0 0 auto;background:#000}
.of-title{font-size:10px;font-weight:700;letter-spacing:.12em;text-transform:uppercase;color:var(--txt)}
.of-sym{font-size:10px;font-weight:600;color:var(--dim);overflow:hidden;text-overflow:ellipsis;white-space:nowrap;max-width:96px}
.of-status{margin-left:auto;font-size:8.5px;font-weight:700;letter-spacing:.07em;text-transform:uppercase;padding:2px 6px;border-radius:4px;border:1px solid var(--line);color:var(--dim);white-space:nowrap}
.of-status.live{color:var(--green);border-color:rgba(48,209,88,.4);background:rgba(48,209,88,.09)}
.of-status.warn{color:var(--red);border-color:rgba(255,69,58,.4);background:rgba(255,69,58,.08)}
.of-status.dim{color:var(--dim2);border-color:var(--line)}
.of-close{font-size:12px;color:var(--dim2);padding:2px 4px;line-height:1}
.of-close:hover{color:var(--txt)}

.of-notice{padding:10px 11px;border-bottom:1px solid var(--line);background:#050505;display:flex;flex-direction:column;gap:7px;flex:0 0 auto}
.of-notice-title{font-size:10.5px;font-weight:700;letter-spacing:.06em;text-transform:uppercase;color:var(--red)}
.of-notice-title.info{color:var(--txt)}
.of-notice-msg{font-size:10.5px;line-height:1.45;color:var(--dim)}
.of-jump{align-self:flex-start;padding:5px 10px;border-radius:6px;background:var(--txt);color:#000;font-size:10.5px;font-weight:700;letter-spacing:.03em}
.of-jump:hover{opacity:.9}

.of-stack{flex:1;min-height:0;display:grid;grid-template-rows:minmax(150px,1.05fr) minmax(136px,1fr) minmax(136px,.95fr);background:#000}
.of-mod{display:flex;flex-direction:column;min-height:0;border-bottom:1px solid var(--line);overflow:hidden}
.of-mod:last-child{border-bottom:none}
.of-mod-head{display:flex;align-items:center;justify-content:space-between;gap:6px;padding:5px 9px;border-bottom:1px solid rgba(245,245,247,.06);flex:0 0 auto;background:#030303}
.of-mod-head b{font-size:9px;font-weight:700;letter-spacing:.11em;text-transform:uppercase;color:var(--dim)}
.of-mod-meta{font-size:9.5px;color:var(--dim2)}

/* Module A: DOM */
.of-imb{padding:5px 9px 6px;border-bottom:1px solid rgba(245,245,247,.06);flex:0 0 auto;display:flex;flex-direction:column;gap:4px}
.of-imb-nums{display:flex;justify-content:space-between;align-items:center;font-size:9.5px;font-weight:600}
.of-imb-bar{height:4px;border-radius:99px;background:rgba(255,69,58,.45);overflow:hidden;display:flex}
.of-imb-bid{height:100%;background:var(--green);transition:width .12s linear}
.of-dom-cols{display:grid;grid-template-columns:1fr 1fr;border-bottom:1px solid rgba(245,245,247,.06);font-size:8.5px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim2);padding:3px 7px;flex:0 0 auto}
.of-dom-cols span{display:flex;justify-content:space-between}
.of-dom-cols span:first-child{padding-right:5px;border-right:1px solid rgba(245,245,247,.07)}
.of-dom-cols span:last-child{padding-left:5px}
.of-dom-body{flex:1;min-height:0;overflow-y:auto;scrollbar-width:thin}
.of-dom-body::-webkit-scrollbar{width:5px}
.of-dom-body::-webkit-scrollbar-thumb{background:rgba(245,245,247,.14);border-radius:3px}
.of-dom-grid{display:grid;grid-template-columns:1fr 1fr}
.of-side{display:flex;flex-direction:column}
.of-side.bids{border-right:1px solid rgba(245,245,247,.07)}
.of-lvl{position:relative;display:grid;grid-template-columns:1fr 1fr auto;align-items:center;gap:4px;padding:3px 6px;font-size:10px;line-height:1.35;border-bottom:1px solid rgba(245,245,247,.035)}
.of-side.asks .of-lvl{grid-template-columns:auto 1fr 1fr}
.of-lvl .bar{position:absolute;top:1px;bottom:1px;pointer-events:none;z-index:0}
.of-side.bids .of-lvl .bar{right:0;background:rgba(48,209,88,.14)}
.of-side.asks .of-lvl .bar{left:0;background:rgba(255,69,58,.14)}
.of-side.bids .of-lvl.wall .bar{background:rgba(48,209,88,.3);border-right:2px solid var(--green)}
.of-side.asks .of-lvl.wall .bar{background:rgba(255,69,58,.3);border-left:2px solid var(--red)}
.of-lvl span{position:relative;z-index:1}
.of-lvl .cum{color:var(--dim2);font-size:9px}
.of-lvl .qty{font-weight:600;text-align:right}
.of-side.asks .of-lvl .qty{text-align:left}
.of-lvl .px{font-weight:700}
.of-side.bids .of-lvl .px{color:var(--green);text-align:right}
.of-side.asks .of-lvl .px{color:var(--red);text-align:left}
.of-side.bids .of-lvl .qty{text-align:center}
.of-side.asks .of-lvl .qty{text-align:center}
.of-side.asks .of-lvl .cum{text-align:right}
.of-lvl.wall .qty{color:var(--txt);text-decoration:underline;text-decoration-color:rgba(245,245,247,.4)}

/* Module B: Footprint & Delta */
.of-abs{font-size:8.5px;font-weight:700;letter-spacing:.06em;text-transform:uppercase;padding:1px 6px;border-radius:4px;border:1px solid var(--line);color:var(--dim2)}
.of-abs.bid{color:var(--green);border-color:rgba(48,209,88,.55);background:rgba(48,209,88,.15)}
.of-abs.ask{color:var(--red);border-color:rgba(255,69,58,.55);background:rgba(255,69,58,.15)}
.of-delta-strip{display:grid;grid-template-columns:repeat(3,minmax(0,1fr));border-bottom:1px solid rgba(245,245,247,.06);flex:0 0 auto}
.of-kpi{padding:4px 7px;border-right:1px solid rgba(245,245,247,.06);display:flex;flex-direction:column;gap:1px}
.of-kpi:last-child{border-right:none}
.of-kpi span{font-size:8px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim2)}
.of-kpi b{font-size:10.5px;font-weight:700;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.of-fp-cols{display:grid;grid-template-columns:1fr auto 1fr;gap:6px;padding:3px 9px;font-size:8.5px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim2);border-bottom:1px solid rgba(245,245,247,.06);flex:0 0 auto}
.of-fp-cols span:last-child{text-align:right}
.of-fp-list{flex:1;min-height:0;overflow-y:auto;scrollbar-width:thin}
.of-fp-list::-webkit-scrollbar{width:5px}
.of-fp-list::-webkit-scrollbar-thumb{background:rgba(245,245,247,.14);border-radius:3px}
.of-fp-row{position:relative;display:grid;grid-template-columns:1fr auto 1fr;align-items:center;gap:6px;padding:2.5px 9px;font-size:10px;border-bottom:1px solid rgba(245,245,247,.035)}
.of-fp-row.poc{background:rgba(245,245,247,.08);box-shadow:inset 2px 0 0 var(--txt)}
.of-fp-row .bvol{color:var(--red);font-weight:600}
.of-fp-row .avol{color:var(--green);font-weight:600;text-align:right}
.of-fp-row .bvol.imb{background:rgba(255,69,58,.24);padding:0 4px;border-radius:3px;color:#fff}
.of-fp-row .avol.imb{background:rgba(48,209,88,.24);padding:0 4px;border-radius:3px;color:#fff}
.of-fp-row .px{color:var(--txt);font-weight:600;min-width:62px;text-align:center}
.of-fp-row.poc .px::after{content:" POC";font-size:7.5px;color:var(--dim);letter-spacing:.06em;vertical-align:1px}

/* Module C: Time & Sales Tape */
.of-filter{display:flex;gap:2px;border:1px solid var(--line);border-radius:5px;padding:1px}
.of-filter button{padding:1.5px 6px;border-radius:4px;font-size:8.5px;text-transform:uppercase;letter-spacing:.05em;color:var(--dim2)}
.of-filter button.on{background:var(--txt);color:#000;font-weight:700}
.of-tape-cols{display:grid;grid-template-columns:68px 1fr 64px;padding:3px 9px;font-size:8.5px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim2);border-bottom:1px solid rgba(245,245,247,.06);flex:0 0 auto}
.of-tape-cols span:nth-child(2){text-align:right}
.of-tape-cols span:nth-child(3){text-align:right}
.of-tape-list{flex:1;min-height:0;overflow-y:auto;scrollbar-width:thin}
.of-tape-list::-webkit-scrollbar{width:5px}
.of-tape-list::-webkit-scrollbar-thumb{background:rgba(245,245,247,.14);border-radius:3px}
.of-trow{display:grid;grid-template-columns:68px 1fr 64px;align-items:center;padding:2.5px 9px;font-size:10px;border-bottom:1px solid rgba(245,245,247,.035)}
.of-trow .tm{color:var(--dim2);font-size:9.5px}
.of-trow .px{text-align:right;font-weight:600}
.of-trow .qt{text-align:right;font-weight:700;display:flex;align-items:center;justify-content:flex-end;gap:4px}
.of-trow.buy .px,.of-trow.buy .qt{color:var(--green)}
.of-trow.sell .px,.of-trow.sell .qt{color:var(--red)}
.of-trow.big.buy{background:rgba(48,209,88,.12)}
.of-trow.big.sell{background:rgba(255,69,58,.12)}
.of-big-tag{font-size:7.5px;font-weight:800;letter-spacing:.06em;padding:0 3px;border-radius:3px;background:rgba(245,245,247,.18);color:var(--txt)}
.of-empty{padding:14px 10px;text-align:center;font-size:10px;color:var(--dim2)}

/* ---------------------------------------------------------------- shared top nav + IPO & News terminals */
.site-nav{display:flex;gap:2px;border:1px solid var(--line);border-radius:8px;padding:2px;flex:0 0 auto}
.site-nav a{padding:4px 9px;border-radius:6px;font-size:11px;color:var(--dim);white-space:nowrap}
.site-nav a:hover:not(.on){color:var(--txt)}
.site-nav a.on{background:var(--txt);color:#000;font-weight:600}

body.term-body{margin:0;background:#000;color:var(--txt);min-height:100vh;display:flex;flex-direction:column;font:13px/1.5 -apple-system,BlinkMacSystemFont,"SF Pro Text","Segoe UI",Inter,sans-serif;-webkit-font-smoothing:antialiased}
.term-body *{box-sizing:border-box}
.term-body a{color:inherit;text-decoration:none}
.term-body button{font:inherit;color:inherit;background:none;border:none;cursor:pointer;padding:0}
.term-main{flex:1;min-height:0;display:flex;flex-direction:column;padding:0 12px 16px;max-width:1780px;margin:0 auto;width:100%}
.term-card{flex:1;min-height:0;display:flex;flex-direction:column;background:#000;border:1px solid var(--line);border-radius:var(--radius);overflow:hidden}
.term-bar{display:flex;align-items:center;gap:8px;padding:8px 10px;border-bottom:1px solid var(--line);background:rgba(255,255,255,.03);flex-wrap:wrap}
.term-bar .grow{flex:1}
.term-meta{font-size:11px;color:var(--dim);white-space:nowrap}
.term-status-msg{padding:11px 14px;border-bottom:1px solid var(--line);background:rgba(255,255,255,.03);font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:11.5px;color:var(--dim)}
.term-status-msg.err{color:var(--red)}
.term-empty{padding:32px 16px;text-align:center;font-size:12px;color:var(--dim2)}

.term-split{flex:1;min-height:0;display:flex;align-items:stretch}
.term-table-wrap{flex:1;min-width:0;overflow:auto;scrollbar-width:thin}
.term-table{width:100%;border-collapse:collapse;font-size:12px;font-variant-numeric:tabular-nums}
.term-table th{position:sticky;top:0;z-index:2;background:#050505;text-align:left;color:var(--dim2);font-weight:600;font-size:10px;letter-spacing:.08em;text-transform:uppercase;padding:9px 12px;border-bottom:1px solid var(--line);white-space:nowrap}
.term-table th.num,.term-table td.num{text-align:right}
.term-table td{padding:9px 12px;border-bottom:1px solid rgba(245,245,247,.06);vertical-align:middle;white-space:nowrap}
.term-table tbody tr{cursor:pointer;transition:background .1s ease}
.term-table tbody tr:hover{background:rgba(255,255,255,.035)}
.term-table tbody tr.sel{background:rgba(245,245,247,.08)}
.ipo-co{font-weight:600;color:var(--txt);max-width:280px;overflow:hidden;text-overflow:ellipsis}
.ipo-sym{font-size:10.5px;color:var(--dim);margin-top:1px}
.term-tag{display:inline-block;font-size:9.5px;font-weight:600;letter-spacing:.06em;text-transform:uppercase;padding:2px 6px;border:1px solid var(--line);border-radius:4px;color:var(--dim)}
.term-tag.open{color:var(--txt);border-color:var(--line2)}
.term-tag.listed{color:var(--dim)}

.term-drawer{width:390px;flex:0 0 390px;border-left:1px solid var(--line);background:rgba(255,255,255,.025);display:flex;flex-direction:column;min-height:0}
.term-drawer.hidden{display:none!important}
.drawer-head{display:flex;align-items:flex-start;justify-content:space-between;gap:10px;padding:12px 14px;border-bottom:1px solid var(--line);background:#000}
.drawer-title{font-size:14px;font-weight:700;color:var(--txt);line-height:1.3}
.drawer-sub{font-size:11px;color:var(--dim);margin-top:2px}
.drawer-close{font-size:14px;color:var(--dim2);padding:2px 6px}
.drawer-close:hover{color:var(--txt)}
.drawer-body{flex:1;overflow:auto;padding:12px 14px;display:flex;flex-direction:column;gap:14px}
.drawer-kpis{display:grid;grid-template-columns:1fr 1fr;gap:8px}
.drawer-kpi{border:1px solid var(--line);border-radius:7px;padding:8px 10px;background:#000}
.drawer-kpi span{display:block;font-size:9.5px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim2)}
.drawer-kpi b{display:block;font-size:13px;font-weight:700;margin-top:2px;font-variant-numeric:tabular-nums}
.drawer-sec h3{margin:0 0 6px;font-size:10px;letter-spacing:.1em;text-transform:uppercase;color:var(--dim2);font-weight:700}
.drawer-kv{display:flex;justify-content:space-between;gap:10px;padding:5px 0;border-bottom:1px solid rgba(245,245,247,.06);font-size:11.5px;font-variant-numeric:tabular-nums}
.drawer-kv span{color:var(--dim)}
.drawer-kv b{color:var(--txt);font-weight:600;text-align:right}
.drawer-links{display:flex;gap:8px;flex-wrap:wrap}
.drawer-link{padding:5px 10px;border:1px solid var(--line2);border-radius:6px;font-size:11px;color:var(--txt)}
.drawer-link:hover{background:rgba(255,255,255,.07)}

/* news feed */
.news-search{min-width:220px}
.news-search input{width:170px;text-transform:none;font-weight:500}
.news-feed{display:flex;flex-direction:column}
.news-row{display:flex;gap:16px;align-items:flex-start;padding:13px 16px;border-bottom:1px solid rgba(245,245,247,.07);transition:background .1s ease}
.news-row:hover{background:rgba(255,255,255,.03)}
.news-row:last-child{border-bottom:none}
.news-main{flex:1;min-width:0;display:flex;flex-direction:column;gap:5px}
.news-meta{display:flex;align-items:center;gap:8px;flex-wrap:wrap;font-size:11px;color:var(--dim)}
.news-tk{font-size:10px;font-weight:700;letter-spacing:.05em;padding:1.5px 6px;border:1px solid var(--line2);border-radius:4px;color:var(--txt);background:#000}
.news-tk:hover{background:var(--txt);color:#000;border-color:var(--txt)}
.news-head{font-size:14px;font-weight:600;line-height:1.38;color:var(--txt)}
.news-head:hover{text-decoration:underline}
.news-sum{font-size:12px;line-height:1.5;color:rgba(245,245,247,.62);display:-webkit-box;-webkit-line-clamp:2;-webkit-box-orient:vertical;overflow:hidden}
.news-thumb{width:108px;height:66px;object-fit:cover;border-radius:6px;border:1px solid var(--line);flex:0 0 auto;background:#090909}
@media(max-width:900px){
  .term-split{flex-direction:column}
  .term-drawer{width:100%;flex:0 0 auto;border-left:none;border-top:1px solid var(--line)}
  .news-thumb{display:none}
}
@media(max-width:760px){
  .site-nav{max-width:100%;overflow-x:auto;scrollbar-width:none}
  .site-nav::-webkit-scrollbar{display:none}
}
"##;

/// Paper-trading dock.
pub const TRADE_CSS: &str = r##"/* MARKT — paper-trading dock (four-colour OLED palette). */

.quote-bar .grow{flex:1}
.qb-trade{display:flex;gap:4px;flex:0 0 auto}
.qb-trade button{padding:4px 11px;border-radius:5px;font-size:10.5px;font-weight:700;letter-spacing:.05em}
.qb-trade .buy{background:rgba(48,209,88,.16);color:var(--green)}
.qb-trade .buy:hover{background:rgba(48,209,88,.28)}
.qb-trade .sell{background:rgba(255,69,58,.14);color:var(--red)}
.qb-trade .sell:hover{background:rgba(255,69,58,.26)}

.trade-dock{flex:0 0 292px;min-height:0;display:flex;flex-direction:column;border-top:1px solid var(--line2);background:#000}
.trade-dock.hidden{display:none!important}
.td-head{display:flex;align-items:center;gap:10px;padding:6px 10px;border-bottom:1px solid var(--line);flex-wrap:wrap}
.td-title{font-size:10px;font-weight:700;letter-spacing:.14em;text-transform:uppercase;color:var(--txt)}
.td-mode{font-size:9.5px;letter-spacing:.05em;text-transform:uppercase;color:var(--dim2);border:1px solid var(--line);border-radius:3px;padding:1px 5px}
.td-mode.live{color:var(--green);border-color:rgba(48,209,88,.35)}
.td-mode.sim{color:var(--red);border-color:rgba(255,69,58,.35)}
.td-tabs{display:flex;gap:1px;flex-wrap:wrap}
.td-tabs button{padding:4px 8px;border-radius:5px;font-size:10px;letter-spacing:.04em;text-transform:uppercase;color:var(--dim2)}
.td-tabs button:hover{color:var(--txt);background:rgba(245,245,247,.06)}
.td-tabs button.on{color:#000;background:var(--txt)}
.td-acct{margin-left:auto;display:flex;gap:14px;font-size:10.5px;color:var(--dim2);white-space:nowrap;font-variant-numeric:tabular-nums}
.td-acct b{color:var(--txt);font-weight:600}
.td-acct .up,.td-acct .down{font-weight:600}
.td-reset,.td-close{font-size:10px;color:var(--dim2);padding:3px 7px;border:1px solid var(--line);border-radius:5px}
.td-reset:hover,.td-close:hover{color:var(--txt);border-color:var(--line2)}
.td-close{border-color:transparent;font-size:13px;line-height:1;padding:2px 5px}

.td-body{flex:1;min-height:0;display:grid;grid-template-columns:minmax(0,1fr) 318px}
.td-tables{min-height:0;overflow:auto;scrollbar-width:thin}
.td-tables::-webkit-scrollbar{width:8px}
.td-tables::-webkit-scrollbar-thumb{background:rgba(245,245,247,.14);border-radius:4px}
.ttable{width:100%;border-collapse:collapse;font-size:11px;font-variant-numeric:tabular-nums}
.ttable th{position:sticky;top:0;z-index:2;background:#000;text-align:left;color:var(--dim2);font-weight:500;font-size:9px;letter-spacing:.09em;text-transform:uppercase;padding:6px 8px;border-bottom:1px solid var(--line);white-space:nowrap}
.ttable td{padding:5px 8px;border-bottom:1px solid rgba(245,245,247,.055);white-space:nowrap}
.ttable tr:hover td{background:rgba(245,245,247,.025)}
.ttable .tk{font-weight:600;color:var(--txt)}
.ttable .sub{color:var(--dim2);font-size:9.5px}
.ttable .num{text-align:right}
.ttable .act{text-align:right}
.ttable .act button{font-size:9.5px;color:var(--dim);border:1px solid var(--line);border-radius:4px;padding:2px 6px}
.ttable .act button:hover{color:var(--txt);border-color:var(--line2)}
.ttable .empty{color:var(--dim2);padding:18px 10px;text-align:center;font-size:11px}
.tag{display:inline-block;font-size:8.5px;letter-spacing:.06em;text-transform:uppercase;border:1px solid var(--line);border-radius:3px;padding:0 4px;color:var(--dim2);vertical-align:1px}
.tag.buy{color:var(--green);border-color:rgba(48,209,88,.35)}
.tag.sell{color:var(--red);border-color:rgba(255,69,58,.35)}
.tag.open{color:var(--txt);border-color:var(--line2)}
.tag.filled{color:var(--green);border-color:rgba(48,209,88,.35)}
.tag.rejected,.tag.expired{color:var(--red);border-color:rgba(255,69,58,.35)}

.ticket{border-left:1px solid var(--line);padding:9px 10px;display:flex;flex-direction:column;gap:7px;overflow:auto;min-height:0}
.tk-head{display:flex;align-items:flex-start;justify-content:space-between;gap:8px}
.tk-sym{font-size:12px;font-weight:700;letter-spacing:.03em}
.tk-name{font-size:9.5px;color:var(--dim2);max-width:190px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.tk-ltp{font-size:14px;font-weight:700;font-variant-numeric:tabular-nums}
.tk-ltp small{display:block;font-size:8.5px;color:var(--dim2);font-weight:500;letter-spacing:.08em;text-transform:uppercase;text-align:right}
.tk-exec{display:grid;grid-template-columns:1fr 1fr;gap:3px;border:1px solid var(--line);border-radius:6px;padding:2px;background:#000}
.tk-exec button{padding:4px 6px;border-radius:4px;font-size:9.5px;font-weight:600;letter-spacing:.03em;color:var(--dim);text-align:center}
.tk-exec button:hover:not(.on){color:var(--txt)}
.tk-exec button.on{background:var(--txt);color:#000}
.tk-sbx-status{display:flex;align-items:center;gap:6px;font-size:9.5px;color:var(--dim);font-family:ui-monospace,SFMono-Regular,Menlo,monospace}
.tk-sbx-status.hidden{display:none!important}
.tk-sbx-status .dot{width:6px;height:6px;border-radius:50%;background:var(--green);flex:0 0 auto}
.tk-sbx-status.err .dot{background:var(--red)}
.tk-sbx-status.err{color:var(--red)}
.ttable .act-row{display:inline-flex;gap:4px;align-items:center}
.tk-side{display:grid;grid-template-columns:1fr 1fr;gap:4px}
.tk-side button{padding:6px;border-radius:5px;border:1px solid var(--line);color:var(--dim);font-size:10.5px;font-weight:700;letter-spacing:.06em;text-transform:uppercase}
.tk-side button.buy.on{background:var(--green);border-color:var(--green);color:#000}
.tk-side button.sell.on{background:var(--red);border-color:var(--red);color:#000}
.tk-fields{display:grid;grid-template-columns:1fr 1fr;gap:5px}
.tk-fields label{display:flex;flex-direction:column;gap:2px;font-size:8.5px;letter-spacing:.08em;text-transform:uppercase;color:var(--dim2);min-width:0}
.tk-fields input,.tk-fields select{width:100%;background:#0a0a0a;border:1px solid var(--line);border-radius:4px;color:var(--txt);padding:5px 6px;font-size:11.5px;outline:none;font-variant-numeric:tabular-nums}
.tk-fields input:focus,.tk-fields select:focus{border-color:var(--line2)}
.tk-fields select{appearance:none}
.tk-est{display:grid;grid-template-columns:1fr auto;gap:2px 8px;font-size:10px;color:var(--dim2);border-top:1px solid var(--line);padding-top:6px}
.tk-est b{color:var(--dim);font-weight:500;font-variant-numeric:tabular-nums;text-align:right}
.tk-place{padding:8px;border-radius:6px;font-weight:700;font-size:11.5px;letter-spacing:.05em;text-transform:uppercase;background:var(--txt);color:#000}
.tk-place.buy{background:var(--green)}
.tk-place.sell{background:var(--red)}
.tk-place:disabled{opacity:.3;cursor:not-allowed}
.tk-note{font-size:9px;line-height:1.45;color:var(--dim2)}
.tk-note.warn{color:var(--red)}

.td-foot{display:flex;justify-content:space-between;gap:8px;padding:4px 10px;border-top:1px solid var(--line);font-size:9px;color:var(--dim2);white-space:nowrap;overflow:hidden}

/* missions */
.missions{display:grid;grid-template-columns:minmax(0,1fr) minmax(0,1fr);gap:10px;padding:10px}
.xp-card{border:1px solid var(--line);border-radius:8px;padding:10px;display:flex;flex-direction:column;gap:7px}
.xp-top{display:flex;align-items:baseline;justify-content:space-between}
.xp-lvl{font-size:16px;font-weight:700}
.xp-total{font-size:10px;color:var(--dim2)}
.xp-bar{height:5px;border-radius:99px;background:rgba(245,245,247,.09);overflow:hidden}
.xp-bar i{display:block;height:100%;background:var(--txt)}
.xp-meta{display:flex;justify-content:space-between;font-size:9.5px;color:var(--dim2)}
.xp-badges{display:flex;flex-wrap:wrap;gap:4px;margin-top:2px}
.badge{font-size:8.5px;letter-spacing:.05em;text-transform:uppercase;border:1px solid var(--line);border-radius:3px;padding:2px 5px;color:var(--dim2)}
.badge.on{color:var(--txt);border-color:var(--line2)}
.mission{display:flex;align-items:center;gap:7px;padding:5px 0;border-bottom:1px solid rgba(245,245,247,.05);font-size:10.5px}
.mission:last-child{border-bottom:none}
.mission .mi{flex:1;min-width:0}
.mission .mt{font-weight:600;color:var(--txt);overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.mission .mh{font-size:9px;color:var(--dim2)}
.mission .mp{width:52px;height:4px;border-radius:99px;background:rgba(245,245,247,.09);overflow:hidden;flex:0 0 auto}
.mission .mp i{display:block;height:100%;background:var(--txt)}
.mission .mx{font-size:9px;color:var(--dim2);width:34px;text-align:right;flex:0 0 auto}
.mission.done .mt{color:var(--dim2);text-decoration:line-through}
.mission.done .mx{color:var(--green)}
.mission-head{display:flex;justify-content:space-between;align-items:center;margin-bottom:4px}
.mission-head b{font-size:10px;letter-spacing:.1em;text-transform:uppercase;color:var(--dim2);font-weight:600}
.mission-head button{font-size:9.5px;color:var(--dim);border:1px solid var(--line);border-radius:4px;padding:2px 6px}
.mission-head button:hover{color:var(--txt);border-color:var(--line2)}

/* quick order toast + modal */
.toast-wrap{position:fixed;right:14px;bottom:14px;z-index:400;display:flex;flex-direction:column;gap:6px;max-width:320px}
.toast{background:#0b0b0b;border:1px solid var(--line2);border-radius:7px;padding:8px 10px;font-size:11px;line-height:1.4;box-shadow:0 14px 40px rgba(0,0,0,.85)}
.toast.bad{border-color:rgba(255,69,58,.5)}
.toast.good{border-color:rgba(48,209,88,.4)}
.paper-modal{position:fixed;inset:0;z-index:500;display:grid;place-items:center;background:rgba(0,0,0,.72)}
.paper-modal.hidden{display:none!important}
.pm-card{width:min(440px,92vw);max-height:80vh;overflow:auto;background:#050505;border:1px solid var(--line2);border-radius:10px;padding:14px}
.pm-head{display:flex;align-items:center;justify-content:space-between;font-size:10px;letter-spacing:.12em;text-transform:uppercase;color:var(--dim2);margin-bottom:10px}
.pm-head button{font-size:14px;color:var(--dim2)}
.pm-body{display:grid;gap:6px;font-size:11.5px;color:var(--dim)}
.pm-body .row{display:flex;justify-content:space-between;gap:12px;border-bottom:1px solid rgba(245,245,247,.06);padding-bottom:4px}
.pm-body b{color:var(--txt);font-weight:600}

.chart-card:fullscreen .trade-dock{display:none!important}

@media(max-width:1180px){
  .td-acct{display:none}
  .td-body{grid-template-columns:minmax(0,1fr) 290px}
}
@media(max-width:900px){
  .trade-dock{flex:0 0 62vh}
  .td-body{grid-template-columns:minmax(0,1fr)}
  .ticket{border-left:none;border-top:1px solid var(--line);max-height:44vh}
  .missions{grid-template-columns:1fr}
  .qb-trade .buy,.qb-trade .sell{padding:4px 8px}
}
"##;
