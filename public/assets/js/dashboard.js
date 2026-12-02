/* ACB Market dashboard — vanilla ES module, no dependencies. */

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];

const INDEX_ORDER = ['^NSEI', '^NSEBANK', '^CNXMIDCAP', '^CNXFIN', '^BSESN', 'USDINR=X', 'BTC-USD', '^DJI', 'GC=F', 'CL=F'];
const CHAIN_SYMBOLS = ['NIFTY', 'BANKNIFTY', 'FINNIFTY', 'MIDCPNIFTY', 'SENSEX'];

const state = {
  markets: new Map(),
  upstreamAt: null,
  sse: 'connecting',
  chain: null,
  chainMeta: null,
  symbol: 'NIFTY',
  expiry: '',
  range: 20,
  tab: 'markets',
  oi: null,
  timers: [],
};

/* ------------------------------------------------------------------ format */
const nf = (v, d = 2) => (v === null || v === undefined || Number.isNaN(v) ? '—' : Number(v).toLocaleString('en-IN', {minimumFractionDigits: d, maximumFractionDigits: d}));
const inr = (v) => (v === null || v === undefined ? '—' : Number(v).toLocaleString('en-IN', {maximumFractionDigits: 2}));
const signed = (v, d = 2) => (v > 0 ? '+' : '') + nf(v, d);
const signedCompact = (v) => (v > 0 ? '+' : '') + compact(v);
const cls = (v) => (v > 0 ? 'up' : v < 0 ? 'down' : 'flat');
const compact = (v) => {
  const n = Number(v) || 0;
  const a = Math.abs(n);
  if (a >= 1e7) return (n / 1e7).toFixed(2) + ' Cr';
  if (a >= 1e5) return (n / 1e5).toFixed(2) + ' L';
  if (a >= 1e3) return (n / 1e3).toFixed(1) + ' K';
  return String(Math.round(n));
};
const shortNum = (v) => {
  const n = Number(v) || 0, a = Math.abs(n);
  if (a >= 1e7) return (n / 1e7).toFixed(1) + 'Cr';
  if (a >= 1e5) return (n / 1e5).toFixed(1) + 'L';
  if (a >= 1e3) return (n / 1e3).toFixed(0) + 'K';
  return String(Math.round(n));
};
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'}[c]));

function istDate() {
  return new Date(new Date().toLocaleString('en-US', {timeZone: 'Asia/Kolkata'}));
}
function istClock() {
  return istDate().toLocaleTimeString('en-GB', {hour: '2-digit', minute: '2-digit', second: '2-digit'});
}
function marketStatus() {
  const d = istDate(), day = d.getDay(), m = d.getHours() * 60 + d.getMinutes();
  if (day === 0 || day === 6) return ['closed', 'Weekend — market closed'];
  if (m < 540) return ['closed', 'Pre-market — opens 09:15'];
  if (m < 555) return ['pre', 'Pre-open session'];
  if (m < 915) return ['open', 'Market open'];
  if (m < 930) return ['open', 'Closing auction'];
  if (m < 940) return ['open', 'Derivatives open till 15:40'];
  return ['closed', 'Market closed — reopens 09:15'];
}

async function json(url) {
  const r = await fetch(url, {headers: {accept: 'application/json'}});
  if (!r.ok) throw new Error(`${r.status} ${url}`);
  return r.json();
}

/* ------------------------------------------------------------------ header */
function paintStatus() {
  const [st, label] = marketStatus();
  const dot = $('#mkt-dot'), status = $('#mkt-status'), time = $('#mkt-time');
  if (!dot || !status || !time) return;
  dot.className = 'dot ' + (st === 'open' ? 'open' : st === 'pre' ? 'pre' : 'closed');
  status.textContent = label;
  time.textContent = istClock() + ' IST';
}
setInterval(paintStatus, 1000);
paintStatus();

function paintSse() {
  const dot = $('#sse-dot'), txt = $('#sse-txt');
  dot.className = state.sse === 'live' ? 'live' : 'dead';
  txt.textContent = state.sse === 'live' ? 'live' : state.sse === 'connecting' ? 'connecting' : 'offline';
  txt.style.color = state.sse === 'live' ? 'var(--green)' : 'var(--dim2)';
}
paintSse();

/* ------------------------------------------------------------------ ticker */
function tickerChip(m) {
  return `<div class="chip" title="${esc(m.symbol)}">
    <b>${esc(m.name)}</b>
    <span class="p">${nf(m.price, m.price < 1000 ? 2 : 2)}</span>
    <span class="c ${cls(m.change)}">${signed(m.change)} <span style="opacity:.7">(${signed(m.changePercent)}%)</span></span>
  </div>`;
}
function paintTicker() {
  const items = INDEX_ORDER.map((s) => state.markets.get(s)).filter(Boolean);
  const now = istDate().toLocaleTimeString('en-GB', {hour: '2-digit', minute: '2-digit'});
  $('#ticker').innerHTML = `<div class="status"><span class="dot ${marketStatus()[0] === 'open' ? 'open' : 'closed'}" id="mkt-dot"></span>
    <span id="mkt-status">${marketStatus()[1]}</span>
    <span class="mono" id="mkt-time" style="color:var(--dim2)">${now} IST</span></div>` +
    items.map(tickerChip).join('');
  // restore live ids used by paintStatus
  paintStatus();
}

/* ------------------------------------------------------------------ indices */
function paintIndices() {
  const host = $('#indices');
  const items = INDEX_ORDER.map((s) => state.markets.get(s)).filter(Boolean);
  if (!items.length) return;
  host.innerHTML = items.map((m) => {
    const rng = m.high - m.low;
    const pos = rng > 0 ? Math.max(2, Math.min(98, ((m.price - m.low) / rng) * 100)) : 50;
    const workspace = {
      '^NSEI': 'NIFTY 50', '^NSEBANK': 'BANK NIFTY', '^CNXMIDCAP': 'MIDCAP', '^CNXFIN': 'FIN NIFTY',
      '^BSESN': 'SENSEX', 'USDINR=X': 'USD / INR', 'BTC-USD': 'BITCOIN', '^DJI': 'DOW JONES', 'GC=F': 'GOLD', 'CL=F': 'CRUDE OIL',
    }[m.symbol] ?? m.name;
    return `<div class="card big-index">
      <div class="top"><div><div class="k">${esc(workspace)}</div><div class="v">${nf(m.price)}</div></div>
        <div class="sym mono">${esc(m.symbol)}</div></div>
      <div class="d ${cls(m.change)}">${signed(m.change)} (${signed(m.changePercent)}%)</div>
      <div class="d" style="display:flex;justify-content:space-between;color:var(--dim2);font-size:11.5px;margin-top:6px">
        <span>L ${nf(m.low)}</span><span>H ${nf(m.high)}</span><span>PC ${nf(m.prevClose)}</span></div>
      <div class="bar" style="width:${pos}%"></div>
    </div>`;
  }).join('');
  $('#idx-sub').textContent = `updated ${istClock()} IST · ${items.length} instruments · SSE`;
}

/* ------------------------------------------------------------------ SSE */
function connectLive() {
  const es = new EventSource('/api/live');
  es.addEventListener('open', () => { state.sse = 'live'; paintSse(); });
  es.addEventListener('markets', (ev) => {
    try {
      const d = JSON.parse(ev.data);
      if (!Array.isArray(d.markets)) return;
      for (const m of d.markets) state.markets.set(m.symbol, m);
      state.sse = 'live'; paintSse();
      paintTicker(); paintIndices();
    } catch {}
  });
  es.addEventListener('ping', (ev) => {
    try {
      const d = JSON.parse(ev.data);
      state.upstreamAt = d.lastSuccessAt;
      state.skew = Date.now() - d.t;
    } catch {}
  });
  es.addEventListener('error', () => { state.sse = 'offline'; paintSse(); es.close(); setTimeout(connectLive, 6000); });
}

/* ------------------------------------------------------------------ movers + flows */
async function loadMovers() {
  try {
    const d = await json('/api/stock-screens?screen=top-gainers');
    const rows = (d.stocks ?? []).slice(0, 12);
    if (!rows.length) return;
    $('#movers').innerHTML = rows.map((s) => `<tr>
      <td><a href="#/option-chain" data-sym="${esc(s.symbol)}" class="sym-link mono" style="color:var(--acc2)">${esc(s.symbol)}</a></td>
      <td title="${esc(s.name)}">${esc(s.name)}</td>
      <td>${nf(s.lastPrice)}</td>
      <td class="${cls(s.pChange)}">${signed(s.pChange)}%</td>
      <td style="color:var(--dim)">${compact(s.volume)}</td></tr>`).join('');
    $$('.sym-link').forEach((a) => a.addEventListener('click', (e) => {
      e.preventDefault();
      selectSymbol(a.dataset.sym);
      location.hash = '#/option-chain';
    }));
  } catch (e) {
    $('#movers').innerHTML = `<tr><td colspan="5" class="err">movers unavailable: ${esc(e.message)}</td></tr>`;
  }
}

async function loadFlows() {
  try {
    const d = await json('/api/fii-dii');
    const card = (label, x) => x ? `<div class="card">
      <div class="k">${label} · ${esc(x.date)}</div>
      <div class="v ${cls(x.net)}">${x.net > 0 ? '+' : ''}${inr(x.net)} Cr</div>
      <div class="d">buy ${inr(x.buy)} Cr · sell ${inr(x.sell)} Cr · net ${x.isBuyer ? 'buyer' : 'seller'}</div>
    </div>` : '';
    $('#flows').innerHTML = card('FII', d.fii) + card('DII', d.dii);
  } catch {}
}

/* ------------------------------------------------------------------ chain */
function chainQuery() {
  const q = new URLSearchParams({symbol: state.symbol, near: String(state.range)});
  if (state.expiry) q.set('expiry', state.expiry);
  return q.toString();
}

async function loadChain({quiet = false} = {}) {
  try {
    const started = performance.now();
    const r = await fetch('/api/option-chain?' + chainQuery(), {headers: {accept: 'application/json'}});
    const d = await r.json();
    if (d.error) throw new Error(d.error);
    state.chain = d;
    state.chainMeta = {
      at: Date.now(),
      ms: Math.round(performance.now() - started),
      cache: r.headers.get('x-upstream-cache') || '—',
      serverMs: r.headers.get('x-upstream-ms'),
    };
    if (!state.expiry && d.currentExpiry) state.expiry = d.currentExpiry;
    renderChain();
  } catch (e) {
    if (!quiet) $('#chain-body').innerHTML = `<tr><td colspan="11" class="err">chain unavailable: ${esc(e.message)}</td></tr>`;
  }
}

function renderChain() {
  const d = state.chain;
  if (!d) return;
  const spot = Number(d.spotPrice);

  // symbol pills
  const syms = [...new Set([...CHAIN_SYMBOLS, d.symbol])];
  if (state.symbol !== d.symbol) syms.unshift(state.symbol);
  $('#symbols').innerHTML = syms.map((s) => `<button data-s="${esc(s)}" class="${s === state.symbol ? 'on' : ''}">${esc(s)}</button>`).join('');
  $$('#symbols button').forEach((b) => b.addEventListener('click', () => selectSymbol(b.dataset.s)));

  // expiry select
  const sel = $('#expiry');
  const expiries = d.expiryDates ?? [];
  sel.innerHTML = expiries.map((x) => `<option value="${esc(x)}" ${x === (state.expiry || d.currentExpiry) ? 'selected' : ''}>${esc(x)}</option>`).join('');
  if (state.expiry && !expiries.includes(state.expiry)) {
    sel.insertAdjacentHTML('afterbegin', `<option value="${esc(state.expiry)}" selected>${esc(state.expiry)} *</option>`);
  }

  const strikes = (d.strikes ?? []).filter((s) => s.call || s.put);
  const maxOI = Math.max(1, ...strikes.map((s) => Math.max(s.call?.oi ?? 0, s.put?.oi ?? 0)));

  const kpi = (k, v, s = '', c = '') => `<div class="kpi"><div class="k">${k}</div><div class="v ${c}">${v}</div><div class="s">${s}</div></div>`;
  const atm = strikes.find((s) => s.isATM) ?? strikes.reduce((a, b) => (Math.abs(b.strikePrice - spot) < Math.abs(a.strikePrice - spot) ? b : a), strikes[0]);
  const straddle = atm ? (atm.call?.ltp ?? 0) + (atm.put?.ltp ?? 0) : null;
  $('#chain-kpis').innerHTML =
    kpi('Spot', nf(spot), `${esc(d.symbol)} · ${esc(d.currentExpiry ?? '')}`) +
    kpi('PCR', nf(d.pcr, 2), `CE ${compact(d.totalCallOI)} / PE ${compact(d.totalPutOI)}`, d.pcr >= 1 ? 'up' : 'down') +
    kpi('Max pain', inr(d.maxPain), `spot ${((spot / d.maxPain - 1) * 100).toFixed(2)}% away`) +
    kpi('ATM straddle', straddle === null ? '—' : nf(straddle), atm ? `strike ${inr(atm.strikePrice)}` : '') +
    kpi('Total CE OI', compact(d.totalCallOI), `${compact(d.totalCallVolume)} vol`) +
    kpi('Total PE OI', compact(d.totalPutOI), `${compact(d.totalPutVolume)} vol`) +
    kpi('Lot size', inr(d.lotSize), `${d.gammaBlast?.daysToExpiry ?? '—'} days to expiry`) +
    kpi('Source', esc(d.source ?? '—'), `chain snapshot`);

  const cell = (side, s, field, fmt = compact) => {
    const v = s?.[field];
    const isOI = field === 'oi';
    const w = isOI ? Math.max(0, Math.min(100, ((v ?? 0) / maxOI) * 100)) : 0;
    const txt = v === null || v === undefined ? '—' : field === 'iv' || field === 'ltp' ? nf(v) : fmt(v);
    return `<td class="${side}-cell ${s ? '' : 'zero'}">${isOI ? `<span class="oi-bar" style="--w:${w}%">${txt}</span>` : txt}</td>`;
  };

  $('#chain-body').innerHTML = strikes.map((s) => {
    const itmCe = s.strikePrice < spot;
    const itmPe = s.strikePrice > spot;
    return `<tr class="${s.isATM ? 'atm' : ''}">
      ${cell('ce', s.call, 'oi')}
      <td class="${s.call ? cls(s.call.oiChange) : 'zero'}">${s.call ? signedCompact(s.call.oiChange) : '—'}</td>
      <td>${s.call ? compact(s.call.volume) : '—'}</td>
      <td>${s.call ? nf(s.call.iv) : '—'}</td>
      <td><b>${s.call ? nf(s.call.ltp) : '—'}</b></td>
      <td class="strike">${inr(s.strikePrice)}${s.isATM ? '<span class="atm-tag">ATM</span>' : ''}</td>
      <td><b>${s.put ? nf(s.put.ltp) : '—'}</b></td>
      <td>${s.put ? nf(s.put.iv) : '—'}</td>
      <td>${s.put ? compact(s.put.volume) : '—'}</td>
      <td class="${s.put ? cls(s.put.oiChange) : 'zero'}">${s.put ? signedCompact(s.put.oiChange) : '—'}</td>
      ${cell('pe', s.put, 'oi')}
    </tr>`;
  }).join('');

  const key = `${d.symbol}|${d.currentExpiry}|${state.expiry}|${state.range}`;
  if (state.scrollKey !== key) {
    state.scrollKey = key;
    requestAnimationFrame(() => {
      const box = $('.chain-scroll');
      const row = box?.querySelector('tr.atm');
      if (box && row) box.scrollTop = Math.max(0, row.offsetTop - box.clientHeight / 2 + row.offsetHeight / 2);
    });
  }

  $('#chain-foot').innerHTML = `<span>${strikes.length} strikes · ${esc(d.underlyingKey ?? '')}</span>
    <span>expiries: ${expiries.length} · current ${esc(d.currentExpiry ?? '—')}</span>
    <span class="mono">edge cache: ${esc(state.chainMeta?.cache ?? '—')} · fetch ${state.chainMeta?.ms ?? '—'} ms</span>`;
  updateStamp();
}

function updateStamp() {
  const d = state.chain;
  if (!d) return;
  const age = d.timestamp ? Math.max(0, Date.now() - Date.parse(d.timestamp)) : null;
  const cache = state.chainMeta?.cache ?? '—';
  const col = age !== null && age < 5000 ? 'var(--green)' : age !== null && age < 45000 ? 'var(--amber)' : 'var(--red)';
  $('#chain-stamp').innerHTML = `<b style="color:${col}">snapshot age ${age === null ? '—' : (age / 1000).toFixed(1) + ' s'}</b><br>
    server ${d.timestamp ? new Date(d.timestamp).toLocaleTimeString('en-GB', {timeZone: 'Asia/Kolkata'}) + ' IST' : '—'} · cache ${esc(cache)}`;
}

setInterval(() => { if (state.tab === 'chain') updateStamp(); }, 500);

function paintFoot() {
  const n = state.chain;
  const age = n?.timestamp ? ((Date.now() - Date.parse(n.timestamp)) / 1000).toFixed(0) + 's' : '—';
  $('#foot-stat').textContent = `${state.sse === 'live' ? 'SSE live' : 'SSE ' + state.sse} · chain ${state.chain ? n.strikes.length + ' strikes, ' + age + ' old' : 'idle'} · ${state.markets.size} instruments`;
}
setInterval(paintFoot, 1000);

function selectSymbol(sym) {
  state.symbol = String(sym).toUpperCase().trim();
  state.expiry = '';
  state.chain = null;
  $('#view-chain').classList.remove('hidden');
  loadChain();
}

/* ------------------------------------------------------------------ OI */
async function loadOI() {
  const to = new Date(), from = new Date(Date.now() - 3 * 864e5);
  const iso = (d) => d.toISOString().slice(0, 10);
  try {
    $('#oi-stamp').textContent = 'loading…';
    const d = await json(`/api/oi-history?symbol=${encodeURIComponent(state.symbol)}&from=${iso(from)}&to=${iso(to)}`);
    state.oi = d;
    $('#oi-stamp').textContent = `${d.points?.length ?? 0} samples · ${esc(d.tracked ? 'tracked' : 'untracked')}`;
    renderOI();
  } catch (e) {
    $('#oi-stamp').textContent = 'unavailable: ' + e.message;
  }
}

function renderOI() {
  const pts = state.oi?.points ?? [];
  if (!pts.length) return;
  const totals = pts.map((p) => {
    let ce = 0, pe = 0;
    for (const k of Object.keys(p.strikes ?? {})) { ce += p.strikes[k].ce ?? 0; pe += p.strikes[k].pe ?? 0; }
    return {t: p.t, spot: p.spot, ce, pe};
  });
  const last = totals.at(-1), first = totals[0];
  const sum = (a, k) => a.reduce((s, x) => s + x[k], 0);
  $('#oi-kpis').innerHTML = `
    <div class="kpi"><div class="k">Spot</div><div class="v">${nf(last.spot)}</div><div class="s">${new Date(last.t).toLocaleString('en-IN', {timeZone: 'Asia/Kolkata', day: '2-digit', month: 'short', hour: '2-digit', minute: '2-digit'})}</div></div>
    <div class="kpi"><div class="k">Call OI</div><div class="v">${compact(last.ce)}</div><div class="s ${cls(last.ce - first.ce)}">${signed((last.ce - first.ce) / 1e5, 1)} L over window</div></div>
    <div class="kpi"><div class="k">Put OI</div><div class="v">${compact(last.pe)}</div><div class="s ${cls(last.pe - first.pe)}">${signed((last.pe - first.pe) / 1e5, 1)} L over window</div></div>
    <div class="kpi"><div class="k">PCR (OI)</div><div class="v ${last.pe / Math.max(1, last.ce) >= 1 ? 'up' : 'down'}">${(last.pe / Math.max(1, last.ce)).toFixed(2)}</div><div class="s">avg ${(sum(totals, 'pe') / Math.max(1, sum(totals, 'ce'))).toFixed(2)}</div></div>`;
  $('#oi-range').textContent = `${new Date(first.t).toLocaleDateString('en-IN', {day: '2-digit', month: 'short'})} → ${new Date(last.t).toLocaleDateString('en-IN', {day: '2-digit', month: 'short'})}`;
  drawOI(totals);
}

function drawOI(rows) {
  const c = $('#oi-canvas');
  const dpr = window.devicePixelRatio || 1;
  const W = c.clientWidth || 900, H = 340;
  c.width = W * dpr; c.height = H * dpr;
  const ctx = c.getContext('2d');
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  ctx.clearRect(0, 0, W, H);
  const pad = {l: 58, r: 58, t: 16, b: 26};
  const iw = W - pad.l - pad.r, ih = H - pad.t - pad.b;
  const maxOi = Math.max(...rows.map((r) => Math.max(r.ce, r.pe))) * 1.08 || 1;
  const minS = Math.min(...rows.map((r) => r.spot)), maxS = Math.max(...rows.map((r) => r.spot));
  const sPad = (maxS - minS) * 0.25 || Math.abs(maxS || 1) * 0.01;
  const x = (i) => pad.l + (rows.length === 1 ? iw / 2 : (i / (rows.length - 1)) * iw);
  const yOi = (v) => pad.t + ih - (v / maxOi) * ih;
  const yS = (v) => pad.t + ih - ((v - (minS - sPad)) / ((maxS + sPad) - (minS - sPad))) * ih;

  ctx.font = '10px ui-monospace,Menlo,monospace';
  ctx.strokeStyle = '#1e1e26'; ctx.fillStyle = '#6c6c78'; ctx.lineWidth = 1;
  for (let i = 0; i <= 4; i++) {
    const y = pad.t + (ih / 4) * i;
    ctx.beginPath(); ctx.moveTo(pad.l, y); ctx.lineTo(W - pad.r, y); ctx.stroke();
    const val = maxOi * (1 - i / 4);
    ctx.textAlign = 'right'; ctx.fillText(shortNum(val), pad.l - 8, y + 3);
    const sv = (maxS + sPad) - ((maxS + sPad) - (minS - sPad)) * (i / 4);
    ctx.textAlign = 'left'; ctx.fillStyle = '#4b4b57'; ctx.fillText(Math.round(sv).toLocaleString('en-IN'), W - pad.r + 8, y + 3);
    ctx.fillStyle = '#6c6c78';
  }
  // x labels (dates)
  ctx.textAlign = 'center';
  const seen = new Set();
  rows.forEach((r, i) => {
    const d = new Date(r.t).toLocaleDateString('en-IN', {day: '2-digit', month: 'short', timeZone: 'Asia/Kolkata'});
    if (seen.has(d)) return;
    seen.add(d);
    ctx.fillText(d, x(i), H - 8);
  });

  const line = (get, y, color, width = 1.6, dash = []) => {
    ctx.beginPath(); ctx.lineWidth = width; ctx.strokeStyle = color; ctx.setLineDash(dash);
    rows.forEach((r, i) => (i ? ctx.lineTo(x(i), y(get(r))) : ctx.moveTo(x(i), y(get(r)))));
    ctx.stroke(); ctx.setLineDash([]);
  };
  const area = (get, y, color) => {
    ctx.beginPath();
    rows.forEach((r, i) => (i ? ctx.lineTo(x(i), y(get(r))) : ctx.moveTo(x(i), y(get(r)))));
    ctx.lineTo(x(rows.length - 1), pad.t + ih); ctx.lineTo(x(0), pad.t + ih); ctx.closePath();
    ctx.fillStyle = color; ctx.fill();
  };
  area((r) => r.ce, yOi, 'rgba(59,130,246,.16)');
  area((r) => r.pe, yOi, 'rgba(249,115,22,.16)');
  line((r) => r.ce, yOi, '#3b82f6', 1.8);
  line((r) => r.pe, yOi, '#f97316', 1.8);
  line((r) => r.spot, yS, '#e5e7eb', 1.4, [4, 3]);

  // last values
  const last = rows.at(-1);
  ctx.textAlign = 'left'; ctx.font = '11px ui-monospace,Menlo,monospace';
  ctx.fillStyle = '#3b82f6'; ctx.fillText(shortNum(last.ce), pad.l + 4, yOi(last.ce) - 6);
  ctx.fillStyle = '#f97316'; ctx.fillText(shortNum(last.pe), pad.l + 4, yOi(last.pe) + 14);
}

/* ------------------------------------------------------------------ news */
async function loadNews() {
  try {
    const d = await json('/api/news?category=markets');
    const rows = (d.articles ?? []).slice(0, 16);
    $('#news-list').innerHTML = rows.map((a) => {
      const t = a.publishedAt ? new Date(a.publishedAt) : null;
      const rel = t ? relTime(t) : '';
      return `<a href="${esc(a.url)}" target="_blank" rel="noopener">
        <div class="t">${esc(a.title)}</div>
        <div class="m">${esc(a.source?.name ?? '')} · ${rel}</div></a>`;
    }).join('') || '<div class="m" style="padding:14px 0">no articles</div>';
  } catch (e) {
    $('#news-list').innerHTML = `<div class="err">news unavailable: ${esc(e.message)}</div>`;
  }
}
function relTime(d) {
  const s = Math.round((Date.now() - d.getTime()) / 1000);
  if (s < 60) return 'just now';
  if (s < 3600) return Math.round(s / 60) + 'm ago';
  if (s < 86400) return Math.round(s / 3600) + 'h ago';
  return Math.round(s / 86400) + 'd ago';
}

/* ------------------------------------------------------------------ router */
function show(tab) {
  state.tab = tab;
  for (const t of ['markets', 'chain', 'oi', 'news']) $('#view-' + t).classList.toggle('hidden', t !== tab);
  $$('#nav a').forEach((a) => a.classList.toggle('on', a.dataset.tab === tab));
  if (tab === 'chain' && !state.chain) loadChain();
  if (tab === 'oi') loadOI();
  if (tab === 'news') loadNews();
  if (tab === 'markets') { loadMovers(); loadFlows(); }
}
function route() {
  const h = location.hash.replace(/^#\/?/, '');
  const tab = h === 'option-chain' ? 'chain' : h === 'oi' ? 'oi' : h === 'news' ? 'news' : 'markets';
  show(tab);
  window.scrollTo({top: 0, behavior: 'instant'});
}
window.addEventListener('hashchange', route);

/* ------------------------------------------------------------------ events */
$('#expiry').addEventListener('change', (e) => { state.expiry = e.target.value; loadChain(); });
$('#range').addEventListener('change', (e) => { state.range = Number(e.target.value); loadChain(); });
$('#oi-symbols').addEventListener('click', (e) => {
  const b = e.target.closest('button[data-s]');
  if (!b) return;
  state.symbol = b.dataset.s;
  $$('#oi-symbols button').forEach((x) => x.classList.toggle('on', x === b));
  loadOI();
});
$('#oi-symbols').innerHTML = CHAIN_SYMBOLS.map((s) => `<button data-s="${s}" class="${s === state.symbol ? 'on' : ''}">${s}</button>`).join('');

let qTimer = null;
$('#q').addEventListener('input', (e) => {
  clearTimeout(qTimer);
  const q = e.target.value.trim();
  if (q.length < 2) return;
  qTimer = setTimeout(async () => {
    try {
      const d = await json('/api/stock-search?q=' + encodeURIComponent(q));
      const hit = (d.results ?? []).find((r) => r.exchange === 'NSE');
      if (hit) {
        const sym = hit.symbol.replace(/\.(NS|BO)$/, '');
        $('#q').title = `Enter: open ${sym}`;
        $('#q').dataset.sym = sym;
      }
    } catch {}
  }, 300);
});
$('#q').addEventListener('keydown', (e) => {
  if (e.key !== 'Enter') return;
  const sym = $('#q').dataset.sym || e.target.value.trim().toUpperCase();
  if (!sym) return;
  selectSymbol(sym);
  location.hash = '#/option-chain';
  e.target.blur();
});
document.addEventListener('keydown', (e) => {
  if (e.key === '/' && document.activeElement.tagName !== 'INPUT') { e.preventDefault(); $('#q').focus(); }
});
$('#burger').addEventListener('click', () => $('#nav').classList.toggle('hidden'));

/* ------------------------------------------------------------------ boot */
connectLive();
route();
paintStatus();

// chain auto-refresh: 3 s while the market is open, 30 s otherwise (mirrors the upstream client)
setInterval(() => {
  if (state.tab === 'chain' && !document.hidden) loadChain({quiet: true});
}, marketStatus()[0] === 'open' ? 3000 : 30000);

// fallback: if SSE never delivered, poll the cached snapshot
setInterval(async () => {
  if (state.markets.size) return;
  try {
    const d = await json('/api/markets');
    for (const m of d.markets ?? []) state.markets.set(m.symbol, m);
    paintTicker(); paintIndices();
  } catch {}
}, 15000);
setInterval(() => { if (state.tab === 'markets') loadMovers(); }, 60000);
