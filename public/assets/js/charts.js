/* MARKT — live charts, multi-pane. Data: /api/charts/* and /api/live. */

const LWC = window.LightweightCharts;
const {createChart, CandlestickSeries, BarSeries, LineSeries, AreaSeries, HistogramSeries} = LWC;

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];

/* --------------------------------------------------------------- intervals */
/* The feed serves a fixed whitelist of intervals (probed, see NATIVE_IV). Any other
   length is assembled here from the finest feed interval that divides it. Seconds
   have no upstream history at all: 1s/5s candles are built from live price samples
   and therefore start empty. */
const UNIT_SECONDS = {s: 1, m: 60, h: 3600, D: 86400, W: 604800, M: 2592000};
const NATIVE_IV = new Set(['1m', '2m', '3m', '5m', '10m', '15m', '30m', '45m', '1h', '2h', '3h', '4h', '1D', '1W', '1M', '3M']);
const TF_PRESETS = ['1s', '5s', '1m', '5m', '15m'];
const BASE_IVS = ['45m', '30m', '15m', '10m', '5m', '3m', '2m', '1m', '4h', '3h', '2h', '1h'];
const SESSION_ANCHOR = 13500; // 09:15 IST, counted from UTC midnight
const TICK_KEEP = 6 * 3600; // seconds of price samples kept per symbol
const TICKS = new Map(); // symbol id -> [{t: unix seconds, p: price}]
const LAYOUTS = {1: [1, 1], 2: [2, 1], 4: [2, 2], 6: [3, 2], 8: [4, 2]};
const DEFAULT_SYMBOL = {id: 'upstox:NSE_INDEX|Nifty 50', ticker: 'NIFTY', name: 'Nifty 50', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'};
const PANE_POOL = [
  {id: 'upstox:NSE_INDEX|Nifty Bank', ticker: 'BANKNIFTY', name: 'Nifty Bank', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
  {id: 'upstox:NSE_EQ|INE002A01018', ticker: 'RELIANCE', name: 'Reliance Industries', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
  {id: 'upstox:NSE_EQ|INE040A01034', ticker: 'HDFCBANK', name: 'HDFC Bank', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
  {id: 'upstox:NSE_EQ|INE009A01021', ticker: 'INFY', name: 'Infosys', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
  {id: 'upstox:NSE_INDEX|Nifty Fin Service', ticker: 'FINNIFTY', name: 'Nifty Fin Service', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
  {id: 'upstox:BSE_INDEX|SENSEX', ticker: 'SENSEX', name: 'BSE SENSEX', exchange: 'BSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
  {id: 'upstox:NSE_EQ|INE467B01029', ticker: 'TCS', name: 'Tata Consultancy', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
  {id: 'upstox:NSE_EQ|INE154A01025', ticker: 'ITC', name: 'ITC', exchange: 'NSE', pricePrecision: 2, delayMin: 0, source: 'upstox'},
];

const state = {
  symbol: DEFAULT_SYMBOL,
  iv: '15m',
  range: '5D',
  type: 'candles',
  layout: 1,
  panes: [],
  active: 0,
  indicators: new Set(['volume']),
  indColors: {},
  markets: new Map(),
  extra: new Map(),
  quotes: new Map(),
  watch: [],
  mine: [],
  watchCat: 'popular',
  watchTab: 'markets',
  sse: 'connecting',
  searchTarget: 0,
  tool: 'cross',
};

/* ------------------------------------------------------------------ utils */
const nf = (v, d = 2) => (v === null || v === undefined || Number.isNaN(+v) ? '—' : (+v).toLocaleString('en-IN', {minimumFractionDigits: d, maximumFractionDigits: d}));
const signed = (v, d = 2) => (v > 0 ? '+' : '') + nf(v, d);
const cls = (v) => (v > 0 ? 'up' : v < 0 ? 'down' : 'flat');
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'}[c]));

function istNow() { return new Date(new Date().toLocaleString('en-US', {timeZone: 'Asia/Kolkata'})); }
function marketState() {
  const d = istNow(), day = d.getDay(), m = d.getHours() * 60 + d.getMinutes();
  if (day === 0 || day === 6) return ['closed', 'Closed'];
  if (m < 540) return ['closed', 'Pre-market'];
  if (m < 555) return ['pre', 'Pre-open'];
  if (m < 915) return ['open', 'Market open'];
  if (m < 940) return ['open', 'Closing'];
  return ['closed', 'Closed'];
}
async function json(url) {
  const r = await fetch(url, {headers: {accept: 'application/json'}});
  if (!r.ok) throw new Error(r.status + ' ' + url);
  return r.json();
}
const fmtTime = (u, sec = false) => new Date(u * 1000).toLocaleTimeString('en-GB', {timeZone: 'Asia/Kolkata', hour: '2-digit', minute: '2-digit', ...(sec ? {second: '2-digit'} : {})});
const fmtDate = (u) => new Date(u * 1000).toLocaleDateString('en-IN', {timeZone: 'Asia/Kolkata', day: '2-digit', month: 'short'});
const fmtDateTime = (u) => new Date(u * 1000).toLocaleString('en-IN', {timeZone: 'Asia/Kolkata', day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit'});
const rawBar = (b) => ({time: Math.floor(b.t / 1000), open: +b.o, high: +b.h, low: +b.l, close: +b.c, volume: +b.v});

/* ---- interval maths: parse, bucket, aggregate, sample ---- */
function parseIv(raw) {
  const m = /^(\d+)\s*([smhDWM])$/.exec(String(raw ?? '').trim());
  if (!m) return null;
  const n = Number(m[1]);
  if (!(n > 0) || n > 1000) return null;
  const unit = m[2];
  return {label: `${n}${unit}`, n, unit, sec: n * UNIT_SECONDS[unit]};
}
function ivToSeconds(iv) { return parseIv(iv)?.sec ?? 0; }

/** Bucket start for a bar time: intraday buckets are anchored to the 09:15 IST open, so
 *  custom lengths (7m, 90m…) start on the session instead of mid-candle. */
function bucketStart(t, spec) {
  const {n, unit, sec} = spec;
  if (unit === 'M') {
    const d = new Date(t * 1000);
    const mi = d.getUTCFullYear() * 12 + d.getUTCMonth();
    const k = Math.floor(mi / n) * n;
    return Date.UTC(Math.floor(k / 12), k % 12, 1) / 1000;
  }
  if (unit === 'D') return Math.floor(t / 86400) * 86400;
  if (unit === 'W') return Math.floor((t + 345600) / 604800) * 604800 - 345600; // Monday 00:00 UTC
  const day = Math.floor(t / 86400) * 86400;
  return day + SESSION_ANCHOR + Math.floor((t - day - SESSION_ANCHOR) / sec) * sec;
}

/** Finest feed interval that divides the wanted length exactly. */
function baseIvFor(spec) {
  if (spec.unit === 'M') return '1M';
  if (spec.unit === 'W') return '1W';
  if (spec.unit === 'D') return '1D';
  const fit = BASE_IVS.filter((iv) => spec.sec % ivToSeconds(iv) === 0).sort((a, b) => ivToSeconds(b) - ivToSeconds(a));
  return fit[0] ?? '1m';
}

function intervalPlan() {
  const spec = state.ivSpec ?? parseIv(state.iv) ?? parseIv('15m');
  const exact = spec.sec % 60 === 0;
  if (spec.unit === 's' && spec.sec < 60) return {kind: 'ticks', spec, srcIv: '1m', exact};
  if (NATIVE_IV.has(spec.label)) return {kind: 'native', spec, srcIv: spec.label, exact};
  return {kind: 'agg', spec, srcIv: baseIvFor(spec), exact};
}

function aggregateBars(base, spec) {
  const out = [];
  for (const b of base) {
    const k = bucketStart(b.time, spec);
    const last = out[out.length - 1];
    if (last && k === last.time) {
      if (b.high > last.high) last.high = b.high;
      if (b.low < last.low) last.low = b.low;
      last.close = b.close;
      last.volume += b.volume || 0;
    } else if (!last || k > last.time) {
      out.push({time: k, open: b.open, high: b.high, low: b.low, close: b.close, volume: b.volume || 0});
    }
  }
  return out;
}

function recordTick(id, t, p) {
  if (!id || !Number.isFinite(p) || !Number.isFinite(t) || p <= 0) return false;
  let a = TICKS.get(id);
  if (!a) TICKS.set(id, (a = []));
  const last = a[a.length - 1];
  if (last && t < last.t) return false;
  if (last && last.p === p && t - last.t < 1) return false;
  a.push({t: Math.floor(t), p});
  const cut = t - TICK_KEEP;
  let drop = 0;
  while (drop < a.length && a[drop].t < cut) drop++;
  if (drop) a.splice(0, drop);
  if (a.length > 5000) a.splice(0, a.length - 5000);
  return true;
}

/** Seconds/minutes/hours candles out of recorded price samples. Holes shorter than ten
 *  buckets are held flat at the last price so the time axis keeps its true scale. */
function barsFromTicks(id, spec) {
  const ticks = TICKS.get(id);
  if (!ticks?.length) return [];
  const out = [];
  for (const {t, p} of ticks) {
    const k = bucketStart(t, spec);
    const last = out[out.length - 1];
    if (last && k === last.time) {
      if (p > last.high) last.high = p;
      if (p < last.low) last.low = p;
      last.close = p;
      continue;
    }
    if (last && k > last.time) {
      const gap = (k - last.time) / spec.sec;
      if (gap > 1 && gap <= 10) {
        for (let g = 1; g < gap; g++) {
          const tt = last.time + g * spec.sec;
          out.push({time: tt, open: last.close, high: last.close, low: last.close, close: last.close, volume: 0});
        }
      }
    }
    out.push({time: k, open: p, high: p, low: p, close: p, volume: 0});
  }
  return out;
}

/* ------------------------------------------------------------------ ticker */
const TICKER = [
  ['live', '^NSEI', 'NIFTY 50'], ['live', '^NSEBANK', 'BANK NIFTY'], ['live', '^CNXMIDCAP', 'MIDCAP'],
  ['live', '^CNXFIN', 'FIN NIFTY'], ['live', '^BSESN', 'SENSEX'],
  ['yahoo', 'yahoo:^GSPC', 'S&P 500'], ['yahoo', 'yahoo:^IXIC', 'NASDAQ'], ['live', '^DJI', 'DOW JONES'],
  ['yahoo', 'yahoo:^HSI', 'HANG SENG'], ['yahoo', 'yahoo:000001.SS', 'SHANGHAI'],
  ['yahoo', 'yahoo:^N225', 'NIKKEI 225'], ['yahoo', 'yahoo:^FTSE', 'FTSE 100'], ['yahoo', 'yahoo:^GDAXI', 'DAX'],
  ['live', 'USDINR=X', 'USD/INR'], ['yahoo', 'yahoo:^VIX', 'VIX'],
  ['live', 'BTC-USD', 'BITCOIN'], ['live', 'GC=F', 'GOLD'], ['live', 'CL=F', 'CRUDE OIL'],
];
const EXTRA_IDS = TICKER.filter((t) => t[0] === 'yahoo').map((t) => t[1]);

function buildTicker() {
  const items = TICKER.map(([, key, name]) =>
    `<div class="titem" data-k="${esc(key)}"><span class="tn">${name}</span><span class="tp">—</span><span class="tc flat">—</span></div>`).join('');
  const track = $('#tickerTrack');
  track.innerHTML = `<div class="ticker-group">${items}</div><div class="ticker-group" aria-hidden="true">${items}</div>`;
  requestAnimationFrame(() => {
    const g = track.querySelector('.ticker-group');
    const w = g?.getBoundingClientRect().width ?? 0;
    if (w) track.style.animationDuration = Math.max(35, Math.round(w / 52)) + 's';
  });
}

function paintTicker() {
  for (const el of document.querySelectorAll('#tickerTrack .titem')) {
    const k = el.dataset.k;
    const q = k.startsWith('yahoo:') ? state.extra.get(k) : state.markets.get(k);
    if (!q) continue;
    const pct = q.changePct ?? q.changePercent;
    el.querySelector('.tp').textContent = nf(q.price, q.price < 1 ? 4 : 2);
    const c = el.querySelector('.tc');
    c.textContent = `${signed(q.change, 2)} (${signed(pct, 2)}%)`;
    c.className = 'tc ' + cls(q.change);
  }
}

async function loadExtra() {
  try {
    const d = await json('/api/charts/quotes?ids=' + encodeURIComponent(EXTRA_IDS.join(',')));
    for (const q of d.quotes ?? []) state.extra.set(q.id, q);
    paintTicker();
  } catch {}
}

function setSse(mode) {
  state.sse = mode;
  const dot = $('#sse-dot'), txt = $('#sse-txt');
  if (!dot || !txt) return;
  dot.className = mode === 'live' ? 'live' : 'dead';
  txt.textContent = mode === 'live' ? 'live' : mode === 'connecting' ? 'connecting' : 'offline';
}

function connectLive() {
  const es = new EventSource('/api/live');
  es.addEventListener('open', () => setSse('live'));
  es.addEventListener('markets', (ev) => {
    try {
      const d = JSON.parse(ev.data);
      for (const m of d.markets ?? []) state.markets.set(m.symbol, m);
      setSse('live');
      paintTicker();
    } catch {}
  });
  es.addEventListener('ping', () => setSse('live'));
  es.addEventListener('error', () => { setSse('offline'); es.close(); setTimeout(connectLive, 6000); });
  setTimeout(async () => {
    if (state.markets.size) return;
    try {
      const d = await json('/api/markets');
      for (const m of d.markets ?? []) state.markets.set(m.symbol, m);
      paintTicker();
    } catch {}
  }, 4000);
}

/* ------------------------------------------------------------------ palette / series */
const IND_DEF = {ema20: '#f5f5f7', ema50: '#b9b9c0', sma200: '#8a8a92', bb: '#6f6f77', vwap: '#d4d4da', rsi: '#f5f5f7', macd: '#f5f5f7', macdSignal: '#9a9aa0'};
const col = (id) => state.indColors[id] ?? IND_DEF[id] ?? '#f5f5f7';
const lineOpts = (color, extra = {}) => ({color, lineWidth: 1, priceLineVisible: false, lastValueVisible: false, crosshairMarkerVisible: false, ...extra});

function chartOptions() {
  return {
    autoSize: true,
    layout: {background: {type: 'solid', color: '#000000'}, textColor: 'rgba(245,245,247,.55)', fontSize: 9.5, fontFamily: 'ui-monospace, SFMono-Regular, Menlo, monospace', attributionLogo: false},
    grid: {vertLines: {color: 'rgba(245,245,247,.05)'}, horzLines: {color: 'rgba(245,245,247,.05)'}},
    rightPriceScale: {borderColor: 'rgba(245,245,247,.14)', scaleMargins: {top: 0.08, bottom: 0.22}, entireTextOnly: false},
    timeScale: {borderColor: 'rgba(245,245,247,.14)', timeVisible: true, secondsVisible: false, rightOffset: 4, barSpacing: 5, lockVisibleTimeRangeOnResize: true},
    crosshair: {
      mode: 0,
      vertLine: {color: 'rgba(245,245,247,.32)', width: 1, style: 2, labelBackgroundColor: '#1a1a1a'},
      horLine: {color: 'rgba(245,245,247,.32)', width: 1, style: 2, labelBackgroundColor: '#1a1a1a'},
    },
  };
}

/* ------------------------------------------------------------------ panes */
function applyTimeScale(P) {
  const spec = state.ivSpec ?? parseIv(state.iv) ?? parseIv('15m');
  const intraday = spec.unit === 's' || spec.unit === 'm' || spec.unit === 'h';
  const withSeconds = spec.sec < 60;
  P.chart.timeScale().applyOptions({
    timeVisible: intraday,
    secondsVisible: withSeconds,
    tickMarkFormatter: (time, type) => {
      if (intraday) return type >= 3 ? fmtTime(time, withSeconds) : fmtDate(time);
      return type === 0 ? new Date(time * 1000).toLocaleDateString('en-IN', {timeZone: 'Asia/Kolkata', year: 'numeric'}) : fmtDate(time);
    },
  });
}

function createPane(meta) {
  const grid = $('#chartsGrid');
  const el = document.createElement('div');
  el.className = 'pane';
  el.innerHTML = `<div class="pane-head"><span class="ps"></span><span class="pn"></span><span class="pp"></span><span class="pc"></span></div><div class="pane-ohlc"></div><div class="pane-note hidden"></div>`;
  grid.appendChild(el);

  const chart = createChart(el, chartOptions());
  const P = {
    el, chart, main: null, overlays: new Map(), paneSig: null,
    bars: [], base: [], more: false, loading: false, symbol: meta, quote: null, scrollKey: '', lines: [],
  };
  state.panes.push(P);

  applyTimeScale(P);
  chart.subscribeCrosshairMove((p) => onCrosshair(P, p));
  chart.subscribeClick((p) => onChartClick(P, p));
  chart.timeScale().subscribeVisibleLogicalRangeChange((r) => onVisibleRange(P, r));

  el.addEventListener('pointerdown', () => setActive(state.panes.indexOf(P)));
  el.querySelector('.ps').addEventListener('click', (e) => {
    e.stopPropagation();
    setActive(state.panes.indexOf(P));
    const inp = $('#symSearch');
    inp.focus();
    inp.select();
    state.searchTarget = state.panes.indexOf(P);
  });

  addMainSeries(P);
  paintPaneHead(P);
  return P;
}

function addMainSeries(P) {
  if (P.main) { try { P.chart.removeSeries(P.main); } catch {} P.main = null; }
  const common = {priceLineVisible: true, lastValueVisible: true};
  if (state.type === 'candles') {
    P.main = P.chart.addSeries(CandlestickSeries, {...common, upColor: '#30d158', downColor: '#ff453a', borderVisible: false, wickUpColor: '#30d158', wickDownColor: '#ff453a', priceLineColor: '#f5f5f7'});
  } else if (state.type === 'bars') {
    P.main = P.chart.addSeries(BarSeries, {...common, upColor: '#30d158', downColor: '#ff453a', priceLineColor: '#f5f5f7'});
  } else if (state.type === 'line') {
    P.main = P.chart.addSeries(LineSeries, {...common, color: '#f5f5f7', lineWidth: 2, priceLineVisible: false});
  } else {
    P.main = P.chart.addSeries(AreaSeries, {...common, lineColor: '#f5f5f7', topColor: 'rgba(245,245,247,.18)', bottomColor: 'rgba(245,245,247,.01)', lineWidth: 2, priceLineVisible: false});
  }
}

function destroyPane(P) {
  try { P.chart.remove(); } catch {}
  P.el.remove();
}

function setLayout(n) {
  if (!LAYOUTS[n]) return;
  state.layout = n;
  const grid = $('#chartsGrid');
  grid.className = 'charts-grid layout-' + n;

  while (state.panes.length > n) {
    const P = state.panes.pop();
    destroyPane(P);
  }
  const used = new Set(state.panes.map((p) => p.symbol.id));
  let k = 0;
  while (state.panes.length < n) {
    let meta = PANE_POOL[k++ % PANE_POOL.length];
    if (used.has(meta.id)) meta = PANE_POOL[(k + 2) % PANE_POOL.length];
    used.add(meta.id);
    createPane({...meta});
  }
  state.active = Math.min(state.active, state.panes.length - 1);
  for (const [i, P] of state.panes.entries()) {
    P.el.classList.toggle('active', i === state.active);
    if (!P.bars.length) loadBars(P);
  }
  setActive(state.active);
  $$('#layoutMenu button').forEach((b) => b.classList.toggle('on', +b.dataset.n === n));
}

function setActive(i) {
  if (i < 0 || i >= state.panes.length) return;
  state.active = i;
  state.searchTarget = i;
  state.panes.forEach((P, j) => P.el.classList.toggle('active', j === i));
  const P = state.panes[i];
  state.symbol = P.symbol;
  $('#symSearch').value = P.symbol.ticker ?? '';
  const q = P.quote ?? state.quotes.get(P.symbol.id);
  if (q) applyQuote(q);
  else {
    $('#qbPrice').textContent = '—';
    $('#qbChg').textContent = '';
    $('#qbRange').textContent = '';
  }
  paintPaneHead(P);
  if (!P.quoteLast || Date.now() - P.quoteLast > 3000) { P.quoteLast = Date.now(); loadQuote(P); }
}

function paintPaneHead(P) {
  const h = P.el.querySelector('.pane-head');
  const q = P.quote ?? state.quotes.get(P.symbol.id);
  h.querySelector('.ps').textContent = P.symbol.ticker ?? '—';
  h.querySelector('.pn').textContent = P.symbol.name ?? '';
  if (q) {
    h.querySelector('.pp').textContent = nf(q.price, P.symbol.pricePrecision ?? 2);
    h.querySelector('.pp').className = 'pp ' + cls(q.change);
    h.querySelector('.pc').textContent = `${signed(q.changePct)}%`;
    h.querySelector('.pc').className = 'pc ' + cls(q.changePct);
  } else {
    h.querySelector('.pp').textContent = '—';
    h.querySelector('.pc').textContent = '';
  }
  const last = P.bars.at(-1);
  if (last && !P.hoverBar) paintPaneOhlc(P, last);
}
function paintPaneOhlc(P, b) {
  const q = P.quote ?? state.quotes.get(P.symbol.id);
  const chg = q?.prevClose ? b.close - q.prevClose : null;
  const pct = q?.prevClose ? (chg / q.prevClose) * 100 : null;
  P.el.querySelector('.pane-ohlc').innerHTML =
    `O <b>${nf(b.open)}</b> H <b>${nf(b.high)}</b> L <b>${nf(b.low)}</b> C <b>${nf(b.close)}</b>` +
    (chg !== null ? ` <span class="${cls(chg)}">${signed(chg)} (${signed(pct)}%)</span>` : '');
}

/* ------------------------------------------------------------------ data */
async function loadBars(P, {more = false} = {}) {
  const gen = P.gen ?? 0;
  if (more && P.loading) return;
  P.loading = true;
  const plan = intervalPlan();
  try {
    if (plan.kind === 'ticks') {
      P.base = [];
      P.bars = barsFromTicks(P.symbol.id, plan.spec);
      P.more = false;
      paintData(P);
      applyRange(P, state.range, false);
      paintPaneHead(P);
      paintPaneNote(P);
      return;
    }
    const q = new URLSearchParams({id: P.symbol.id, iv: plan.srcIv});
    if (more && P.base.length) q.set('before', String(P.base[0].time * 1000));
    const d = await json('/api/charts/bars?' + q);
    if (gen !== (P.gen ?? 0)) return; // the timeframe changed while this was in flight
    if (d.error) throw new Error(`feed: ${d.error}${d.message ? ' — ' + d.message : ''}`);
    const raw = (d.bars ?? []).map(rawBar).sort((a, b) => a.time - b.time);
    const derive = (src) => (plan.kind === 'agg' ? aggregateBars(src, plan.spec) : src);
    if (!raw.length) { P.base = []; P.bars = []; paintData(P); paintPaneHead(P); paintPaneNote(P); return; }
    if (more) {
      const have = new Set(P.base.map((b) => b.time));
      const older = raw.filter((b) => !have.has(b.time));
      if (!older.length) { P.more = false; return; }
      const prevLen = P.bars.length;
      P.base = [...older, ...P.base];
      P.bars = derive(P.base);
      P.more = !!d.more;
      paintData(P);
      const added = P.bars.length - prevLen;
      const r = P.chart.timeScale().getVisibleLogicalRange();
      if (r && added > 0) P.chart.timeScale().setVisibleLogicalRange({from: r.from + added, to: r.to + added});
    } else {
      P.base = raw;
      P.bars = derive(raw);
      P.more = !!d.more;
      paintData(P);
      applyRange(P, state.range, false);
    }
    paintPaneHead(P);
    paintPaneNote(P);
  } catch (e) {
    if (gen !== (P.gen ?? 0)) return;
    P.el.querySelector('.pane-ohlc').innerHTML = `<span style="color:var(--red)">${esc(e.message)}</span>`;
    paintPaneNote(P);
  } finally {
    if (gen === (P.gen ?? 0)) P.loading = false;
  }
}

function paintData(P) {
  if (!P.main) return;
  if (!P.bars.length) {
    P.el.querySelector('.pane-ohlc').textContent = '';
    P.main.setData([]);
    for (const s of P.overlays.values()) { try { s.setData([]); } catch {} }
    $('#indLegend').textContent = '';
    return;
  }
  const data = P.bars.map((b) => state.type === 'candles' || state.type === 'bars'
    ? {time: b.time, open: b.open, high: b.high, low: b.low, close: b.close}
    : {time: b.time, value: b.close});
  P.main.setData(data);
  paintIndicators(P);
}

/* ------------------------------------------------------------------ indicators */
function closeSeries(bars) {
  const a = bars.map((b) => b.close);
  a._t = bars.map((b) => b.time);
  return a;
}
function sma(values, p) {
  const out = []; let sum = 0;
  for (let i = 0; i < values.length; i++) {
    sum += values[i];
    if (i >= p) sum -= values[i - p];
    if (i >= p - 1) out.push({time: values._t[i], value: sum / p});
  }
  return out;
}
function ema(values, p) {
  const k = 2 / (p + 1); let prev = null; const out = [];
  for (let i = 0; i < values.length; i++) {
    prev = prev === null ? values[i] : values[i] * k + prev * (1 - k);
    if (i >= p - 1) out.push({time: values._t[i], value: prev});
  }
  return out;
}

function buildSpec(P, paneRsi, paneMacd) {
  const spec = new Map();
  const bars = P.bars;
  const c = closeSeries(bars);

  if (state.indicators.has('volume') && bars.some((b) => b.volume > 0)) {
    spec.set('volume', {
      kind: 'hist', pane: 0,
      opts: {priceFormat: {type: 'volume'}, priceScaleId: 'vol', lastValueVisible: false, priceLineVisible: false},
      scale: {scaleMargins: {top: 0.82, bottom: 0.02}},
      data: bars.map((b) => ({time: b.time, value: b.volume || 0, color: b.close >= b.open ? 'rgba(48,209,88,.55)' : 'rgba(255,69,58,.5)'})),
    });
  }
  if (state.indicators.has('ema20')) spec.set('ema20', {kind: 'line', pane: 0, opts: lineOpts(col('ema20')), data: ema(c, 20)});
  if (state.indicators.has('ema50')) spec.set('ema50', {kind: 'line', pane: 0, opts: lineOpts(col('ema50')), data: ema(c, 50)});
  if (state.indicators.has('sma200')) spec.set('sma200', {kind: 'line', pane: 0, opts: lineOpts(col('sma200')), data: sma(c, 200)});
  if (state.indicators.has('bb')) {
    const mid = sma(c, 20), up = [], dn = [];
    for (const m of mid) {
      const idx = c._t.indexOf(m.time);
      let s2 = 0;
      for (let j = idx - 19; j <= idx; j++) s2 += (c[j] - m.value) ** 2;
      const sd = Math.sqrt(s2 / 20);
      up.push({time: m.time, value: m.value + 2 * sd});
      dn.push({time: m.time, value: m.value - 2 * sd});
    }
    spec.set('bb-mid', {kind: 'line', pane: 0, opts: lineOpts(col('bb'), {lineStyle: 2}), data: mid});
    spec.set('bb-up', {kind: 'line', pane: 0, opts: lineOpts(col('bb')), data: up});
    spec.set('bb-dn', {kind: 'line', pane: 0, opts: lineOpts(col('bb')), data: dn});
  }
  if (state.indicators.has('vwap')) {
    let pv = 0, vv = 0;
    const out = bars.map((b) => {
      const tp = (b.high + b.low + b.close) / 3;
      const v = b.volume || 1;
      pv += tp * v; vv += v;
      return {time: b.time, value: pv / vv};
    });
    spec.set('vwap', {kind: 'line', pane: 0, opts: lineOpts(col('vwap')), data: out});
  }
  if (state.indicators.has('rsi')) {
    const out = []; let gain = 0, loss = 0;
    for (let i = 1; i < c.length; i++) {
      const d = c[i] - c[i - 1];
      const g = Math.max(0, d), l = Math.max(0, -d);
      if (i <= 14) { gain += g / 14; loss += l / 14; if (i < 14) continue; }
      else { gain = (gain * 13 + g) / 14; loss = (loss * 13 + l) / 14; }
      out.push({time: c._t[i], value: loss === 0 ? 100 : 100 - 100 / (1 + gain / loss)});
    }
    spec.set('rsi', {kind: 'line', pane: paneRsi, opts: {...lineOpts(col('rsi'), {lineWidth: 1.4}), priceFormat: {type: 'price', precision: 1, minMove: 0.1}}, data: out});
  }
  if (state.indicators.has('macd')) {
    const e12 = ema(c, 12), e26 = ema(c, 26);
    const m12 = new Map(e12.map((p) => [p.time, p.value]));
    const macd = e26.map((p) => ({time: p.time, value: p.value - (m12.get(p.time) ?? p.value)}));
    const mv = macd.map((p) => p.value); mv._t = macd.map((p) => p.time);
    const sig = ema(mv, 9);
    const sm = new Map(sig.map((p) => [p.time, p.value]));
    const hist = macd.filter((p) => sm.has(p.time)).map((p) => ({time: p.time, value: p.value - sm.get(p.time), color: p.value - sm.get(p.time) >= 0 ? 'rgba(48,209,88,.6)' : 'rgba(255,69,58,.6)'}));
    spec.set('macd-h', {kind: 'hist', pane: paneMacd, opts: {priceLineVisible: false, lastValueVisible: false, priceFormat: {type: 'price', precision: 2, minMove: 0.01}}, data: hist});
    spec.set('macd', {kind: 'line', pane: paneMacd, opts: lineOpts(col('macd'), {lineWidth: 1.4}), data: macd});
    spec.set('macd-s', {kind: 'line', pane: paneMacd, opts: lineOpts(col('macdSignal'), {lineWidth: 1.2}), data: sig});
  }
  return spec;
}

function paintIndicators(P) {
  const labels = {volume: 'VOL', ema20: 'EMA 20', ema50: 'EMA 50', sma200: 'SMA 200', bb: 'BB 20', vwap: 'VWAP', rsi: 'RSI 14', macd: 'MACD'};
  if (!P.main || !P.bars.length) { $('#indLegend').textContent = ''; return; }
  const hasRsi = state.indicators.has('rsi'), hasMacd = state.indicators.has('macd');
  const paneRsi = 1;
  const paneMacd = hasRsi ? 2 : 1;
  const paneSig = `${hasRsi ? 1 : 0}${hasMacd ? 1 : 0}`;
  if (P.paneSig !== paneSig) {
    for (const s of P.overlays.values()) { try { P.chart.removeSeries(s); } catch {} }
    P.overlays.clear();
    P.paneSig = paneSig;
  }
  const spec = buildSpec(P, paneRsi, paneMacd);
  for (const [id, s] of [...P.overlays]) {
    if (!spec.has(id)) { try { P.chart.removeSeries(s); } catch {} P.overlays.delete(id); }
  }
  P.chart.priceScale('right').applyOptions({scaleMargins: {top: 0.08, bottom: spec.has('volume') ? 0.22 : 0.06}});
  const newPanes = new Set();
  for (const [id, cfg] of spec) {
    let s = P.overlays.get(id);
    if (!s) {
      s = P.chart.addSeries(cfg.kind === 'hist' ? HistogramSeries : LineSeries, cfg.opts, cfg.pane ?? 0);
      if (cfg.scale) s.priceScale().applyOptions(cfg.scale);
      if (id === 'rsi') {
        s.createPriceLine({price: 70, color: 'rgba(255,69,58,.5)', lineWidth: 1, lineStyle: 2, axisLabelVisible: false, title: ''});
        s.createPriceLine({price: 30, color: 'rgba(48,209,88,.5)', lineWidth: 1, lineStyle: 2, axisLabelVisible: false, title: ''});
      }
      P.overlays.set(id, s);
      if (cfg.pane) newPanes.add(cfg.pane);
    }
    s.setData(cfg.data);
  }
  for (const p of newPanes) requestAnimationFrame(() => P.chart.panes()[p]?.setHeight(58));

  const hasVol = P.bars.some((b) => b.volume > 0);
  $('#indLegend').textContent = [...state.indicators].filter((k) => k !== 'volume' || hasVol).map((k) => labels[k] ?? k).join(' · ');
}

/* ------------------------------------------------------------------ ranges */
function applyRange(P, r, record = true) {
  if (record) state.range = r;
  const ts = P.chart.timeScale();
  if (r === 'Max') { ts.fitContent(); return; }
  const last = P.bars.at(-1)?.time;
  if (!last) return;
  let start;
  if (r === 'YTD') {
    const d = new Date(last * 1000);
    start = Date.UTC(d.getUTCFullYear(), 0, 1) / 1000;
  } else if (r === '1D') {
    const ist = new Date(new Date(last * 1000).toLocaleString('en-US', {timeZone: 'Asia/Kolkata'}));
    start = Date.UTC(ist.getFullYear(), ist.getMonth(), ist.getDate()) / 1000 - 5.5 * 3600;
  } else {
    const days = {'5D': 5, '1M': 30, '3M': 90, '6M': 180, '1Y': 365, '5Y': 1825}[r] ?? 5;
    start = last - days * 86400;
  }
  let idx = P.bars.findIndex((b) => b.time >= start);
  if (idx < 0) idx = 0;
  ts.setVisibleLogicalRange({from: Math.max(0, idx - 1), to: P.bars.length + 3});
}

function onVisibleRange(P, range) {
  if (!range || P.loading || !P.more) return;
  if (range.from <= 2 && range.to < P.bars.length - 2) loadBars(P, {more: true});
}

/* ------------------------------------------------------------------ crosshair / click */
function onCrosshair(P, param) {
  if (!param?.time || !P.main) { P.hoverBar = null; const last = P.bars.at(-1); if (last) paintPaneOhlc(P, last); return; }
  const d = param.seriesData?.get(P.main);
  if (d && d.open !== undefined) { P.hoverBar = {open: d.open, high: d.high, low: d.low, close: d.close}; paintPaneOhlc(P, P.hoverBar); }
  else {
    const bar = P.bars.find((b) => b.time === param.time);
    if (bar) { P.hoverBar = bar; paintPaneOhlc(P, bar); }
  }
}

function onChartClick(P, param) {
  setActive(state.panes.indexOf(P));
  if (state.tool !== 'hline' || !param.point || !P.main) return;
  const price = P.main.coordinateToPrice(param.point.y);
  if (price === null) return;
  P.lines.push(P.main.createPriceLine({price, color: '#f5f5f7', lineWidth: 1, lineStyle: 2, axisLabelVisible: true, title: nf(price)}));
  setTool('cross');
}

/* ------------------------------------------------------------------ quote bar */
function applyQuote(q) {
  if (!q) return;
  const P = state.panes[state.active];
  if (!P) return;
  P.quote = q;
  state.quotes.set(q.id, q);
  const meta = P.symbol;
  $('#qbSym').textContent = meta.name || meta.ticker;
  $('#qbEx').textContent = meta.exchange || 'NSE';
  $('#qbPrice').textContent = nf(q.price, meta.pricePrecision ?? 2);
  $('#qbPrice').className = 'qb-price ' + cls(q.change);
  $('#qbChg').innerHTML = `<span class="${cls(q.change)}">${signed(q.change)} (${signed(q.changePct)}%)</span>`;
  $('#qbRange').textContent = q.high && q.low ? `Day range ${nf(q.low)} – ${nf(q.high)}` : '';
  const delayed = (meta.delayMin ?? 0) > 0;
  $('#qbLiveTxt').textContent = delayed ? `Delayed ${meta.delayMin}m` : 'Live';
  $('#qbLiveTxt').style.color = delayed ? 'var(--red)' : 'var(--green)';
  $('#qbLive').style.background = delayed ? 'var(--red)' : 'var(--green)';
  $('#starBtn').classList.toggle('on', isMine(meta.id));
  $('#starBtn').textContent = isMine(meta.id) ? '★' : '☆';
  paintPaneHead(P);
}

async function loadQuote(P) {
  P.quoteLast = Date.now();
  try {
    const d = await json('/api/charts/quotes?ids=' + encodeURIComponent(P.symbol.id));
    const q = d.quotes?.[0];
    if (!q) return;
    state.quotes.set(q.id, q);
    P.quote = q;
    if (state.panes[state.active] === P) applyQuote(q); else paintPaneHead(P);
  } catch {}
}

async function refreshQuotes() {
  if (document.hidden) { setTimeout(refreshQuotes, 4000); return; }
  const ids = [...new Set([...state.panes.map((p) => p.symbol.id), ...state.watch.map((r) => r.id), ...state.mine.map((m) => m.id)])].filter(Boolean).slice(0, 40);
  if (ids.length) {
    try {
      const d = await json('/api/charts/quotes?ids=' + encodeURIComponent(ids.join(',')));
      for (const q of d.quotes ?? []) state.quotes.set(q.id, q);
      for (const P of state.panes) P.quote = state.quotes.get(P.symbol.id) ?? P.quote;
      paintAllPaneHeads();
      const aq = state.quotes.get(state.panes[state.active]?.symbol.id);
      if (aq) applyQuote(aq);
      paintWatch();
    } catch {}
  }
  setTimeout(refreshQuotes, 3000);
}

async function pollLatest(P) {
  if (document.hidden) return;
  const plan = intervalPlan();
  const gen = P.gen ?? 0;
  try {
    const d = await json(`/api/charts/latest?id=${encodeURIComponent(P.symbol.id)}&iv=${plan.srcIv}`);
    if (gen !== (P.gen ?? 0)) return;
    const raw = (d.bars ?? []).map(rawBar);
    if (plan.kind === 'ticks') {
      const last = raw[raw.length - 1];
      // only fresh prices become samples, otherwise a closed session would paint a flat line
      if (last && Date.now() / 1000 - last.time < 300 && recordTick(P.symbol.id, Date.now() / 1000, last.close)) {
        P.bars = barsFromTicks(P.symbol.id, plan.spec);
        paintData(P);
        paintPaneHead(P);
        paintPaneNote(P);
      }
      return;
    }
    let changed = false;
    for (const bar of raw) {
      const i = P.base.findIndex((x) => x.time === bar.time);
      if (i === -1) { P.base.push(bar); changed = true; }
      else if (P.base[i].close !== bar.close || P.base[i].high !== bar.high || P.base[i].low !== bar.low) { P.base[i] = bar; changed = true; }
    }
    if (!changed) return;
    P.base.sort((a, b) => a.time - b.time);
    P.bars = plan.kind === 'agg' ? aggregateBars(P.base, plan.spec) : P.base;
    paintData(P);
    paintPaneHead(P);
    paintPaneNote(P);
  } catch {}
}

function paintAllPaneHeads() { for (const P of state.panes) paintPaneHead(P); }

/** Sub-minute candles exist only locally, so say so plainly instead of showing a blank pane. */
function paintPaneNote(P) {
  const note = P.el.querySelector('.pane-note');
  if (!note) return;
  const plan = intervalPlan();
  if (plan.kind !== 'ticks') { note.className = 'pane-note hidden'; note.textContent = ''; return; }
  const [ms] = marketState();
  const label = plan.spec.label;
  if (P.bars.length) {
    const n = TICKS.get(P.symbol.id)?.length ?? 0;
    note.className = 'pane-note live';
    note.textContent = `${label} candles from ${n} live price samples · feed has no ${label} history`;
    return;
  }
  note.className = 'pane-note';
  note.innerHTML = `<b>${esc(label)} candles have no history in the feed</b><br>` +
    (ms === 'open'
      ? `They build from live price samples as ticks arrive — the feed refreshes about every 3 s.`
      : `Markets are closed, so nothing is arriving. ${esc(label)} candles will build from live ticks at the next open; the feed's finest history is 1 minute.`);
}

/* ------------------------------------------------------------------ watchlist */
function loadMine() {
  try {
    const raw = JSON.parse(localStorage.getItem('markt.mine') ?? localStorage.getItem('me.mine') ?? '[]');
    state.mine = (Array.isArray(raw) ? raw : []).map((x) => typeof x === 'string'
      ? {id: x, ticker: (x.split('|').pop() || x).replace(/\.(NS|BO)$/, ''), name: '', exchange: x.includes('NSE_') ? 'NSE' : ''}
      : x).filter((x) => x && x.id);
  } catch { state.mine = []; }
}
function saveMine() { localStorage.setItem('markt.mine', JSON.stringify(state.mine)); }
function isMine(id) { return state.mine.some((x) => x.id === id); }
function mineMeta(meta) {
  return {id: meta.id, ticker: meta.ticker ?? (meta.id.split('|').pop() || ''), name: meta.name ?? '', exchange: meta.exchange ?? '', pricePrecision: meta.pricePrecision ?? 2, delayMin: meta.delayMin ?? 0};
}

async function loadWatch() {
  if (state.watchTab === 'mine') {
    state.watch = state.mine.map((m) => ({...m, ...(state.quotes.get(m.id) ?? {})}));
    paintWatch();
    return;
  }
  try {
    const d = await json(`/api/charts/symbol?popular=${state.watchCat}`);
    state.watch = d.results ?? [];
    const ids = state.watch.map((r) => r.id);
    if (ids.length) {
      const q = await json('/api/charts/quotes?ids=' + encodeURIComponent(ids.join(',')));
      for (const x of q.quotes ?? []) state.quotes.set(x.id, {...(state.quotes.get(x.id) ?? {}), ...x});
    }
    paintWatch();
  } catch {}
}

function paintWatch() {
  const rows = state.watchTab === 'mine' ? state.mine.map((m) => ({...m, ...(state.quotes.get(m.id) ?? {})})) : state.watch;
  const activeId = state.panes[state.active]?.symbol.id;
  $('#watchList').innerHTML = rows.map((r) => {
    const q = state.quotes.get(r.id) ?? {};
    const starred = isMine(r.id);
    return `<div class="wrow ${r.id === activeId ? 'on' : ''}" data-id="${esc(r.id)}">
      <div class="info"><div class="tk">${esc(r.ticker ?? '')}</div><div class="nm">${esc(r.name ?? '')}</div></div>
      <div><div class="px">${q.price ? nf(q.price) : '—'}</div><div class="pc ${cls(q.changePct)}">${q.changePct !== undefined ? signed(q.changePct) + '%' : ''}</div></div>
      <div class="st ${starred ? 'on' : ''}" data-star="${esc(r.id)}">${starred ? '★' : '☆'}</div>
    </div>`;
  }).join('') || '<div class="sym-empty">No symbols</div>';

  $$('#watchList .wrow').forEach((el) => el.addEventListener('click', (e) => {
    if (e.target.dataset.star) return;
    const id = el.dataset.id;
    const meta = state.watch.find((x) => x.id === id) ?? state.quotes.get(id) ?? {id, ticker: id.split('|').pop()};
    if (!meta.name) meta.name = meta.ticker;
    setPaneSymbol(state.active, meta);
  }));
  $$('#watchList .st').forEach((el) => el.addEventListener('click', (e) => {
    e.stopPropagation();
    const id = el.dataset.star;
    if (isMine(id)) state.mine = state.mine.filter((x) => x.id !== id);
    else {
      const row = state.watch.find((x) => x.id === id) ?? state.quotes.get(id) ?? {id, ticker: id.split('|').pop(), name: ''};
      state.mine.push(mineMeta({...row, id}));
    }
    saveMine();
    paintWatch();
    if (id === state.panes[state.active]?.symbol.id) applyQuote(state.quotes.get(id));
  }));
}

/* ------------------------------------------------------------------ search */
let searchTimer = null, searchSel = -1, searchRows = [];
function floatMenu(menu, anchor, minWidth = 190) {
  const root = document.fullscreenElement ?? document.body;
  if (menu.parentElement !== root) root.appendChild(menu);
  const r = anchor.getBoundingClientRect();
  menu.style.position = 'fixed';
  menu.style.left = Math.max(8, Math.min(r.left, window.innerWidth - minWidth - 12)) + 'px';
  menu.style.top = (r.bottom + 6) + 'px';
  menu.style.minWidth = Math.max(minWidth, r.width) + 'px';
}
function openSearch(rows) {
  searchRows = rows;
  searchSel = -1;
  const box = $('#symDrop');
  floatMenu(box, $('#symWrap'), 330);
  if (!rows.length) { box.innerHTML = '<div class="sym-empty">no matches</div>'; box.classList.remove('hidden'); return; }
  box.innerHTML = rows.map((r, i) => `<div class="sym-item" data-i="${i}">
    <span class="tk">${esc(r.ticker)}</span><span class="nm">${esc(r.name)}</span><span class="ex">${esc(r.exchange ?? '')}</span></div>`).join('');
  box.classList.remove('hidden');
  $$('#symDrop .sym-item').forEach((el) => el.addEventListener('mousedown', (e) => { e.preventDefault(); pickSearch(rows[+el.dataset.i]); }));
}
function closeSearch() { $('#symDrop').classList.add('hidden'); searchSel = -1; }
function pickSearch(meta) {
  closeSearch();
  setPaneSymbol(state.searchTarget ?? state.active, meta);
}
async function doSearch(q) {
  if (!q) return closeSearch();
  try {
    const d = await json('/api/charts/search?q=' + encodeURIComponent(q) + '&cat=all');
    openSearch((d.results ?? []).slice(0, 14));
  } catch { closeSearch(); }
}

function setPaneSymbol(i, meta) {
  const P = state.panes[i];
  if (!P) return;
  P.symbol = {...meta};
  P.bars = [];
  P.base = [];
  P.gen = (P.gen ?? 0) + 1;
  P.quote = null;
  P.lines = [];
  P.scrollKey = '';
  state.quotes.set(meta.id, state.quotes.get(meta.id) ?? {});
  setActive(i);
  paintPaneHead(P);
  loadBars(P);
  loadQuote(P);
  paintWatch();
}

/* ------------------------------------------------------------------ tools */
function setTool(t) {
  state.tool = t;
  $$('#rail .rail-btn').forEach((b) => b.classList.toggle('on', b.dataset.tool === t));
  $('#chartsGrid').style.cursor = t === 'hline' ? 'crosshair' : 'default';
  const P = state.panes[state.active];
  if (!P) return;
  if (t === 'zoomin' || t === 'zoomout') {
    const r = P.chart.timeScale().getVisibleLogicalRange();
    if (r) {
      const mid = (r.from + r.to) / 2, half = Math.max(5, ((r.to - r.from) / 2) * (t === 'zoomin' ? 0.75 : 1.35));
      P.chart.timeScale().setVisibleLogicalRange({from: mid - half, to: mid + half});
    }
    setTool('cross');
  } else if (t === 'reset') {
    applyRange(P, state.range);
    setTool('cross');
  } else if (t === 'clear') {
    for (const Q of state.panes) {
      for (const l of Q.lines) { try { Q.main?.removePriceLine(l); } catch {} }
      Q.lines = [];
    }
    setTool('cross');
  }
}

/* ------------------------------------------------------------------ menus */
function initMenus() {
  const types = [['candles', 'Candles'], ['bars', 'Bars'], ['line', 'Line'], ['area', 'Area']];
  $('#typeMenu').innerHTML = types.map(([v, l]) => `<button data-v="${v}" class="${state.type === v ? 'on' : ''}">${l}</button>`).join('');
  $$('#typeMenu button').forEach((b) => b.addEventListener('click', () => {
    $('#typeMenu').classList.add('hidden');
    $('#typeLabel').textContent = types.find((t) => t[0] === b.dataset.v)[1];
    setType(b.dataset.v);
  }));

  const inds = [['volume', 'Volume'], ['ema20', 'EMA 20'], ['ema50', 'EMA 50'], ['sma200', 'SMA 200'], ['bb', 'Bollinger'], ['vwap', 'VWAP'], ['rsi', 'RSI (14)'], ['macd', 'MACD']];
  const row = ([v, l]) => `<button data-v="${v}" class="${state.indicators.has(v) ? 'on' : ''}">
      <span class="chk">✓</span><span>${l}</span>
      ${v === 'volume' ? '' : `<input class="swatch" type="color" data-c="${v}" value="${col(v)}" title="Line colour">`}
    </button>`;
  $('#indMenu').innerHTML = `<div class="lbl">Overlays</div>` + inds.slice(0, 6).map(row).join('') +
    `<div class="sep"></div><div class="lbl">Panes</div>` + inds.slice(6).map(row).join('');
  $$('#indMenu button').forEach((b) => b.addEventListener('click', (e) => {
    if (e.target.classList.contains('swatch')) return;
    const v = b.dataset.v;
    if (state.indicators.has(v)) state.indicators.delete(v); else state.indicators.add(v);
    b.classList.toggle('on');
    state.panes.forEach((P) => paintIndicators(P));
    b.blur();
  }));
  $$('#indMenu .swatch').forEach((inp) => {
    inp.addEventListener('input', () => {
      state.indColors[inp.dataset.c] = inp.value;
      localStorage.setItem('markt.indColors', JSON.stringify(state.indColors));
      state.panes.forEach((P) => paintIndicators(P));
    });
    inp.addEventListener('click', (e) => e.stopPropagation());
  });

  // layout menu
  const glyph = (n) => {
    const [cols, rows] = LAYOUTS[n];
    const cells = Array.from({length: cols * rows}, () => '<i class="on"></i>').join('');
    return `<span class="lg" style="grid-template-columns:repeat(${cols},6px);grid-template-rows:repeat(${rows},6px)">${cells}</span>`;
  };
  $('#layoutMenu').innerHTML = `<div class="lbl">Chart layout</div>` +
    [1, 2, 4, 6, 8].map((n) => `<button data-n="${n}" class="${state.layout === n ? 'on' : ''}">${n} ${n === 1 ? 'chart' : 'charts'}${glyph(n)}</button>`).join('');
  $$('#layoutMenu button').forEach((b) => b.addEventListener('click', () => {
    $('#layoutMenu').classList.add('hidden');
    setLayout(+b.dataset.n);
  }));

  const close = (e) => {
    if (!e.target.closest('#typeMenu, #indMenu, #typeBtn, #indBtn')) {
      $('#typeMenu').classList.add('hidden');
      $('#indMenu').classList.add('hidden');
    }
    if (!e.target.closest('#layoutMenu, #layoutBtn')) $('#layoutMenu').classList.add('hidden');
    if (!e.target.closest('#ivMenu, #ivBtn')) $('#ivMenu').classList.add('hidden');
  };
  document.addEventListener('pointerdown', close, true);
  $('#typeBtn').addEventListener('click', () => { $('#indMenu').classList.add('hidden'); floatMenu($('#typeMenu'), $('#typeBtn'), 150); $('#typeMenu').classList.toggle('hidden'); });
  $('#indBtn').addEventListener('click', () => { $('#typeMenu').classList.add('hidden'); floatMenu($('#indMenu'), $('#indBtn'), 200); $('#indMenu').classList.toggle('hidden'); });
  $('#layoutBtn').addEventListener('click', () => { floatMenu($('#layoutMenu'), $('#layoutBtn'), 170); $('#layoutMenu').classList.toggle('hidden'); });
}

function setType(type) {
  state.type = type;
  for (const P of state.panes) { addMainSeries(P); paintData(P); }
}

/* ------------------------------------------------------------------ wiring */
function paintIvButtons() {
  const preset = TF_PRESETS.includes(state.iv);
  $$('#tf button').forEach((x) => x.classList.toggle('on', x.dataset.iv === state.iv));
  const btn = $('#ivBtn');
  if (!btn) return;
  btn.classList.toggle('on', !preset);
  $('#ivLabel').textContent = preset ? 'Custom' : state.iv;
  $$('#ivQuick button').forEach((x) => x.classList.toggle('on', x.dataset.iv === state.iv));
  if (!preset && state.ivSpec) { $('#ivN').value = state.ivSpec.n; $('#ivUnit').value = state.ivSpec.unit; }
}
function closeIvMenu() { $('#ivMenu')?.classList.add('hidden'); }
function applyIvForm() {
  const n = Math.floor(Number($('#ivN').value));
  if (!(n > 0)) { $('#ivN').focus(); return; }
  setIv(`${n}${$('#ivUnit').value}`, true);
}
function setIv(iv, fromMenu = false) {
  const spec = parseIv(iv);
  if (!spec) return;
  state.iv = spec.label;
  state.ivSpec = spec;
  try { localStorage.setItem('markt.iv', spec.label); } catch {}
  paintIvButtons();
  for (const P of state.panes) { P.base = []; P.bars = []; P.more = false; P.gen = (P.gen ?? 0) + 1; }
  for (const P of state.panes) applyTimeScale(P);
  for (const P of state.panes) loadBars(P);
  if (fromMenu) closeIvMenu();
}

function init() {
  loadMine();
  try { state.indColors = JSON.parse(localStorage.getItem('markt.indColors') ?? '{}'); } catch { state.indColors = {}; }
  try { const saved = parseIv(localStorage.getItem('markt.iv')); if (saved) { state.iv = saved.label; state.ivSpec = saved; } } catch {}
  state.ivSpec ??= parseIv(state.iv) ?? parseIv('15m');
  initMenus();
  $('#chartsGrid').className = 'charts-grid layout-1';
  createPane({...DEFAULT_SYMBOL});
  loadBars(state.panes[0]);
  setActive(0);

  // timeframes — presets, the custom form and quick picks all funnel into setIv()
  $$('#tf button').forEach((b) => b.addEventListener('click', () => setIv(b.dataset.iv)));
  $$('#ivQuick button').forEach((b) => b.addEventListener('click', () => setIv(b.dataset.iv, true)));
  $('#ivApply').addEventListener('click', applyIvForm);
  $('#ivN').addEventListener('keydown', (e) => { if (e.key === 'Enter') { e.preventDefault(); applyIvForm(); } });
  $('#ivBtn').addEventListener('click', () => {
    $('#typeMenu').classList.add('hidden');
    $('#indMenu').classList.add('hidden');
    floatMenu($('#ivMenu'), $('#ivBtn'), 236);
    $('#ivMenu').classList.toggle('hidden');
    if (!$('#ivMenu').classList.contains('hidden')) { $('#ivN').focus(); $('#ivN').select(); }
  });
  paintIvButtons();

  // ranges
  $$('#ranges button').forEach((b) => b.addEventListener('click', () => {
    $$('#ranges button').forEach((x) => x.classList.toggle('on', x === b));
    state.range = b.dataset.r;
    for (const P of state.panes) applyRange(P, state.range, false);
  }));
  $('#realtime').addEventListener('click', () => state.panes[state.active]?.chart.timeScale().scrollToRealTime());

  // watch tabs
  $$('#watchTabs button').forEach((b) => b.addEventListener('click', () => {
    state.watchCat = b.dataset.cat;
    state.watchTab = 'markets';
    $$('#watchTabs button').forEach((x) => x.classList.toggle('on', x === b));
    $$('.watch-head button').forEach((x) => x.classList.toggle('on', x.dataset.tab === 'markets'));
    loadWatch();
  }));
  $$('.watch-head button').forEach((b) => b.addEventListener('click', () => {
    state.watchTab = b.dataset.tab;
    $$('.watch-head button').forEach((x) => x.classList.toggle('on', x === b));
    loadWatch();
  }));

  // category pills
  $$('#cats button').forEach((b) => b.addEventListener('click', () => {
    state.watchCat = b.dataset.cat;
    $$('#cats button').forEach((x) => x.classList.toggle('on', x === b));
    $$('#watchTabs button').forEach((x) => x.classList.toggle('on', x.dataset.cat === b.dataset.cat));
    loadWatch();
  }));

  // search
  const input = $('#symSearch');
  input.addEventListener('focus', () => { state.searchTarget = state.active; input.select(); });
  input.addEventListener('input', () => {
    clearTimeout(searchTimer);
    const q = input.value.trim();
    if (!q) return closeSearch();
    searchTimer = setTimeout(() => doSearch(q), 180);
  });
  input.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') return closeSearch();
    if (!$('#symDrop').classList.contains('hidden')) {
      if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
        e.preventDefault();
        searchSel = Math.max(0, Math.min(searchRows.length - 1, searchSel + (e.key === 'ArrowDown' ? 1 : -1)));
        $$('#symDrop .sym-item').forEach((el, i) => el.classList.toggle('sel', i === searchSel));
      } else if (e.key === 'Enter' && searchSel >= 0) {
        e.preventDefault();
        pickSearch(searchRows[searchSel]);
      }
    } else if (e.key === 'Enter') {
      const q = input.value.trim();
      if (q) doSearch(q).then(() => { if (searchRows[0]) pickSearch(searchRows[0]); });
    }
  });
  document.addEventListener('pointerdown', (e) => { if (!e.target.closest('#symWrap')) closeSearch(); }, true);

  // rail
  $$('#rail .rail-btn[data-tool]').forEach((b) => b.addEventListener('click', () => setTool(b.dataset.tool)));

  // star / screenshot / fullscreen
  $('#starBtn').addEventListener('click', () => {
    const P = state.panes[state.active];
    if (!P) return;
    const meta = mineMeta(P.symbol);
    if (isMine(meta.id)) state.mine = state.mine.filter((x) => x.id !== meta.id);
    else state.mine.push(meta);
    saveMine();
    const on = isMine(meta.id);
    $('#starBtn').classList.toggle('on', on);
    $('#starBtn').textContent = on ? '★' : '☆';
    if (state.watchTab === 'mine') loadWatch();
  });
  $('#shotBtn').addEventListener('click', () => {
    try {
      const P = state.panes[state.active];
      const c = P.chart.takeScreenshot();
      const a = document.createElement('a');
      a.href = c.toDataURL('image/png');
      a.download = `${P.symbol.ticker || 'chart'}-${state.iv}.png`;
      a.click();
    } catch {}
  });
  $('#fsBtn').addEventListener('click', () => {
    const el = $('#chartCard');
    if (!document.fullscreenElement) el.requestFullscreen?.();
    else document.exitFullscreen?.();
  });

  // keyboard
  document.addEventListener('keydown', (e) => {
    if (e.target.tagName === 'INPUT') return;
    const map = {'1': '1s', '2': '5s', '3': '1m', '4': '5m', '5': '15m', '6': '1h', '7': '1D'};
    if (map[e.key]) setIv(map[e.key]);
    if (e.key.toLowerCase() === 'f') $('#fsBtn').click();
  });

  // boot
  buildTicker();
  connectLive();
  loadExtra();
  setInterval(loadExtra, 20000);
  loadWatch();
  refreshQuotes();

  // live bars: active pane every 1.5 s, the rest every 4.5 s; second-based charts sample every 1 s
  let tick = 0;
  setInterval(() => {
    tick++;
    const ticksMode = intervalPlan().kind === 'ticks';
    state.panes.forEach((P, i) => {
      if (ticksMode && i === state.active) return;
      if (i === state.active || tick % 3 === 0) pollLatest(P);
    });
  }, 1500);
  setInterval(() => {
    const P = state.panes[state.active];
    if (P && !document.hidden && intervalPlan().kind === 'ticks') pollLatest(P);
  }, 1000);

  setInterval(() => {
    const [ms, label] = marketState();
    const t = $('#footClock');
    if (t) t.textContent = `${label} · ${istNow().toLocaleTimeString('en-GB', {hour: '2-digit', minute: '2-digit'})} IST`;
    const dot = $('#mkt-dot');
    if (dot) dot.className = 'dot ' + ms;
    const st = $('#mkt-status'), tm = $('#mkt-time');
    if (st) st.textContent = label;
    if (tm) tm.textContent = istNow().toLocaleTimeString('en-GB', {hour: '2-digit', minute: '2-digit'}) + ' IST';
  }, 1000);
}

window.__markt = {
  paperMarks(trades = [], positions = []) {
    for (const P of state.panes) {
      if (!P.main) continue;
      const mine = trades.filter((t) => t.symbol_id === P.symbol.id).slice(0, 40);
      const timeFor = (ts) => {
        const s = Math.floor(ts / 1000);
        let best = P.bars[0]?.time ?? s;
        for (const b of P.bars) { if (b.time <= s) best = b.time; else break; }
        return best;
      };
      const byTime = new Map();
      for (const t of mine) {
        const time = timeFor(t.ts);
        const cur = byTime.get(time) ?? {buy: 0, sell: 0, last: 'BUY'};
        if (t.side === 'BUY') cur.buy += t.qty; else cur.sell += t.qty;
        cur.last = t.side;
        byTime.set(time, cur);
      }
      const marks = [...byTime.entries()].sort((a, b) => a[0] - b[0]).map(([time, v]) => ({
        time,
        position: v.last === 'BUY' ? 'belowBar' : 'aboveBar',
        color: v.sell && !v.buy ? '#ff453a' : v.buy && !v.sell ? '#30d158' : '#f5f5f7',
        shape: v.last === 'BUY' ? 'arrowUp' : 'arrowDown',
        text: [v.buy ? `B ${v.buy}` : '', v.sell ? `S ${v.sell}` : ''].filter(Boolean).join(' · '),
      }));
      try { P.main.setMarkers(marks); } catch {}
      for (const l of P.paperLines ?? []) { try { P.main.removePriceLine(l); } catch {} }
      P.paperLines = [];
      const pos = positions.find((p) => p.symbol_id === P.symbol.id);
      if (pos) {
        try {
          P.paperLines.push(P.main.createPriceLine({
            price: pos.avg, color: '#f5f5f7', lineWidth: 1, lineStyle: 2,
            axisLabelVisible: true, title: `avg ${nf(pos.avg)}`,
          }));
        } catch {}
      }
    }
  },
};

init();
window.__me = state;
