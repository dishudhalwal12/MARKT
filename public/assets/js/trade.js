/* ACB Market — paper-trading dock. Talks to /api/paper/*, reuses chart state. */

const $ = (s, r = document) => r.querySelector(s);
const $$ = (s, r = document) => [...r.querySelectorAll(s)];
const nf = (v, d = 2) => (v === null || v === undefined || Number.isNaN(+v) ? '—' : (+v).toLocaleString('en-IN', {minimumFractionDigits: d, maximumFractionDigits: d}));
const money = (v) => (v === null || v === undefined || Number.isNaN(+v) ? '—' : '₹' + nf(v, 2));
const signed = (v, d = 2) => (v > 0 ? '+' : '') + nf(v, d);
const cls = (v) => (v > 0 ? 'up' : v < 0 ? 'down' : 'flat');
const esc = (s) => String(s ?? '').replace(/[&<>"']/g, (c) => ({'&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;'}[c]));
const isEquity = (id) => /^upstox:(NSE_EQ|BSE_EQ)\|/.test(String(id ?? ''));

const state = {
  paper: null,
  tab: 'positions',
  open: false,
  ticket: {symbolId: null, side: 'BUY', product: 'MIS', type: 'MARKET'},
  busy: false,
  es: null,
  refreshTimer: null,
  estimateSeq: 0,
  lastEstimateKey: '',
};

async function api(url, opts = {}) {
  const r = await fetch(url, {
    ...opts,
    headers: {accept: 'application/json', ...(opts.body ? {'content-type': 'application/json'} : {}), ...(opts.headers ?? {})},
  });
  const body = await r.json().catch(() => ({}));
  if (!r.ok && !body.error) body.error = `http_${r.status}`;
  return body;
}

function toast(message, kind = '') {
  let wrap = $('#toastWrap');
  if (!wrap) {
    wrap = document.createElement('div');
    wrap.id = 'toastWrap';
    wrap.className = 'toast-wrap';
    document.body.appendChild(wrap);
  }
  const el = document.createElement('div');
  el.className = 'toast ' + kind;
  el.textContent = message;
  wrap.appendChild(el);
  setTimeout(() => el.remove(), 4200);
}

function activeMeta() {
  const me = window.__me;
  const P = me?.panes?.[me.active];
  return P?.symbol ?? null;
}

function activeQuote(meta) {
  const me = window.__me;
  if (!meta) return null;
  return me?.panes?.find((p) => p.symbol.id === meta.id)?.quote ?? me?.quotes?.get(meta.id) ?? null;
}

function openDock(tab) {
  const dock = $('#tradeDock');
  if (!dock) return;
  state.open = true;
  dock.classList.remove('hidden');
  if (tab) setTab(tab);
  syncTicket(true);
  renderAll();
  if (!state.paper) refresh();
  connect();
}

function closeDock() {
  state.open = false;
  $('#tradeDock')?.classList.add('hidden');
}

function setTab(tab) {
  state.tab = tab;
  $$('#tdTabs button').forEach((b) => b.classList.toggle('on', b.dataset.tab === tab));
  renderTables();
}

async function refresh() {
  try {
    const snap = await api('/api/paper/bootstrap');
    if (snap.error) throw new Error(snap.message ?? snap.error);
    state.paper = snap;
    renderAll();
  } catch (err) {
    if (state.open) toast(`Paper account unavailable: ${err.message}`, 'bad');
  }
}

function renderAll() {
  renderAcct();
  renderTables();
  renderTicket();
  renderMissions();
  window.__acb?.paperMarks?.(state.paper?.trades ?? [], state.paper?.account?.positions ?? []);
}

function renderAcct() {
  const p = state.paper;
  const el = $('#tdAcct');
  if (!el) return;
  if (!p) { el.textContent = 'loading…'; return; }
  const a = p.account;
  el.innerHTML =
    `<span>Equity <b>${money(a.equity)}</b></span>` +
    `<span>Day <b class="${cls(a.dayPnl)}">${signed(a.dayPnl)}</b></span>` +
    `<span>Available <b>${money(a.available)}</b></span>` +
    `<span>Margin <b>${money(a.marginUsed)}</b></span>`;
  const mode = $('#tdMode');
  if (mode) {
    mode.textContent = p.market.open ? 'Live' : 'After-hours sim';
    mode.className = 'td-mode ' + (p.market.open ? 'live' : 'sim');
    mode.title = p.market.open ? 'Market open' : 'Fills use the last traded price';
  }
  const stamp = $('#tdStamp');
  if (stamp) stamp.textContent = `${p.market.label} · ${p.market.ist} IST · ${p.settings.chargesVersion}`;
}

function renderTables() {
  const host = $('#tdTables');
  if (!host || !state.paper) return;
  if (state.tab === 'missions') {
    host.innerHTML = missionsHTML();
    bindMissionActions(host);
    return;
  }
  if (state.tab === 'positions') { host.innerHTML = positionsHTML(); bindRowActions(host); return; }
  if (state.tab === 'orders') { host.innerHTML = ordersHTML(); bindRowActions(host); return; }
  if (state.tab === 'trades') { host.innerHTML = tradesHTML(); return; }
  if (state.tab === 'holdings') { host.innerHTML = holdingsHTML(); bindRowActions(host); return; }
}

function positionsHTML() {
  const rows = state.paper.account.positions;
  if (!rows.length) return '<div class="empty">No open intraday positions. MIS orders are squared at 15:15 IST.</div>';
  return `<table class="ttable"><thead><tr>
    <th>Symbol</th><th class="num">Qty</th><th class="num">Avg</th><th class="num">LTP</th>
    <th class="num">P&amp;L</th><th class="num">Margin</th><th class="act"></th></tr></thead><tbody>
    ${rows.map((r) => `<tr>
      <td><div class="tk">${esc(r.ticker ?? r.symbol_id)}</div><div class="sub">MIS · ${esc(r.exchange ?? '')}</div></td>
      <td class="num">${r.qty}</td><td class="num">${nf(r.avg)}</td><td class="num">${nf(r.ltp)}</td>
      <td class="num ${cls(r.unrealized)}">${signed(r.unrealized)}</td><td class="num">${money(r.margin)}</td>
      <td class="act"><button data-close="${esc(r.symbol_id)}">Close</button></td>
    </tr>`).join('')}
  </tbody></table>`;
}

function ordersHTML() {
  const rows = state.paper.orders;
  if (!rows.length) return '<div class="empty">No orders today.</div>';
  return `<table class="ttable"><thead><tr>
    <th>Time</th><th>Symbol</th><th>Side</th><th>Type</th><th class="num">Qty</th>
    <th class="num">Price</th><th>Status</th><th class="act"></th></tr></thead><tbody>
    ${rows.map((o) => `<tr>
      <td class="sub">${new Date(o.ts).toLocaleTimeString('en-GB', {timeZone: 'Asia/Kolkata', hour: '2-digit', minute: '2-digit'})}</td>
      <td><div class="tk">${esc(o.ticker ?? o.symbol_id)}</div><div class="sub">${esc(o.product)}${o.simulated ? ' · sim' : ''}</div></td>
      <td><span class="tag ${o.side === 'BUY' ? 'buy' : 'sell'}">${o.side}</span></td>
      <td>${esc(o.type)}</td><td class="num">${o.qty}</td>
      <td class="num">${o.avg_fill != null ? nf(o.avg_fill) : o.price != null ? nf(o.price) : o.trigger != null ? `@${nf(o.trigger)}` : '—'}</td>
      <td><span class="tag ${o.status.toLowerCase()}">${o.status}</span>${o.reason ? `<div class="sub">${esc(o.reason)}</div>` : ''}</td>
      <td class="act">${o.status === 'OPEN' ? `<button data-cancel="${esc(o.id)}">Cancel</button>` : ''}</td>
    </tr>`).join('')}
  </tbody></table>`;
}

function tradesHTML() {
  const rows = state.paper.trades;
  if (!rows.length) return '<div class="empty">No fills today.</div>';
  return `<table class="ttable"><thead><tr>
    <th>Time</th><th>Symbol</th><th>Side</th><th class="num">Qty</th><th class="num">Price</th>
    <th class="num">Charges</th><th class="num">Realized</th><th>Note</th></tr></thead><tbody>
    ${rows.map((t) => `<tr>
      <td class="sub">${new Date(t.ts).toLocaleTimeString('en-GB', {timeZone: 'Asia/Kolkata', hour: '2-digit', minute: '2-digit'})}</td>
      <td><div class="tk">${esc(t.ticker ?? t.symbol_id)}</div><div class="sub">${esc(t.product)}${t.simulated ? ' · sim' : ''}</div></td>
      <td><span class="tag ${t.side === 'BUY' ? 'buy' : 'sell'}">${t.side}</span></td>
      <td class="num">${t.qty}</td><td class="num">${nf(t.price)}</td>
      <td class="num">${nf(t.charges)}</td>
      <td class="num ${cls(t.realized)}">${t.realized ? signed(t.realized) : '—'}</td>
      <td class="sub">${esc(t.note ?? '')}</td>
    </tr>`).join('')}
  </tbody></table>`;
}

function holdingsHTML() {
  const rows = state.paper.account.holdings;
  if (!rows.length) return '<div class="empty">No delivery holdings. CNC buys settle here.</div>';
  return `<table class="ttable"><thead><tr>
    <th>Symbol</th><th class="num">Qty</th><th class="num">Avg</th><th class="num">LTP</th>
    <th class="num">Value</th><th class="num">P&amp;L</th><th class="act"></th></tr></thead><tbody>
    ${rows.map((h) => `<tr>
      <td><div class="tk">${esc(h.ticker ?? h.symbol_id)}</div><div class="sub">CNC · ${esc(h.exchange ?? '')}</div></td>
      <td class="num">${h.qty}</td><td class="num">${nf(h.avg)}</td><td class="num">${nf(h.ltp)}</td>
      <td class="num">${money(h.value)}</td><td class="num ${cls(h.unrealized)}">${signed(h.unrealized)}</td>
      <td class="act"><button data-sell="${esc(h.symbol_id)}">Sell</button></td>
    </tr>`).join('')}
  </tbody></table>`;
}

function missionsHTML() {
  const p = state.paper;
  const xp = p.xp;
  const badges = xp.badges;
  const badgeDefs = [
    ['first_trade', 'First fill'], ['ten_trades', '10 fills'], ['green_day', 'Green day'],
    ['three_day_streak', '3-day streak'], ['profit_10k', '₹10k realized'],
  ];
  return `<div class="missions">
    <div class="xp-card">
      <div class="xp-top"><div class="xp-lvl">Level ${xp.level}</div><div class="xp-total">${xp.xp} XP</div></div>
      <div class="xp-bar"><i style="width:${xp.pct}%"></i></div>
      <div class="xp-meta"><span>${xp.next ? `${xp.next - xp.xp} XP to level ${xp.level + 1}` : 'Max level'}</span><span>${xp.streak.streak}-day streak · best ${xp.streak.best}</span></div>
      <div class="xp-badges">${badgeDefs.map(([k, l]) => `<span class="badge ${badges[k] ? 'on' : ''}">${l}</span>`).join('')}</div>
      <div class="xp-meta"><span>${badges.total_trades} fills · realized ${money(badges.realized_total)}</span></div>
    </div>
    <div>
      <div class="mission-head"><b>Today</b><button id="sessionBtn">Session report</button></div>
      ${p.missions.map((m) => `<div class="mission ${m.done ? 'done' : ''}">
        <div class="mi"><div class="mt">${esc(m.title)}</div><div class="mh">${esc(m.hint)}</div></div>
        <div class="mp"><i style="width:${Math.round((m.progress / m.target) * 100)}%"></i></div>
        <div class="mx">+${m.xp}</div>
      </div>`).join('')}
    </div>
  </div>`;
}

function bindMissionActions(host) {
  host.querySelector('#sessionBtn')?.addEventListener('click', sessionReport);
}

function bindRowActions(host) {
  $$('[data-cancel]', host).forEach((b) => b.addEventListener('click', async () => {
    const out = await api(`/api/paper/orders/${encodeURIComponent(b.dataset.cancel)}`, {method: 'DELETE', body: '{}'});
    if (out.error) return toast(out.message ?? out.error, 'bad');
    state.paper = out.paper;
    renderAll();
    toast('Order cancelled');
  }));

  $$('[data-close]', host).forEach((b) => b.addEventListener('click', async () => {
    const row = state.paper.account.positions.find((p) => p.symbol_id === b.dataset.close);
    if (!row) return;
    const side = row.qty > 0 ? 'SELL' : 'BUY';
    const out = await api('/api/paper/orders', {
      method: 'POST',
      body: JSON.stringify({
        symbolId: row.symbol_id, ticker: row.ticker, name: row.name, exchange: row.exchange,
        side, qty: Math.abs(row.qty), type: 'MARKET', product: 'MIS',
      }),
    });
    if (out.error) return toast(out.message ?? out.error, 'bad');
    state.paper = out.paper;
    renderAll();
    toast(`${row.ticker ?? 'Position'} closed`);
  }));

  $$('[data-sell]', host).forEach((b) => b.addEventListener('click', () => {
    const h = state.paper.account.holdings.find((x) => x.symbol_id === b.dataset.sell);
    if (!h) return;
    state.ticket.symbolId = h.symbol_id;
    state.ticket.side = 'SELL';
    state.ticket.product = 'CNC';
    openDock('holdings');
    syncTicket(true);
  }));
}

function ticketRefPrice(meta, quote) {
  const t = state.ticket;
  if (t.type === 'LIMIT' || t.type === 'SL') {
    const v = +$('#tkPrice')?.value;
    if (Number.isFinite(v) && v > 0) return v;
  }
  if (t.type === 'SL' || t.type === 'SL-M') {
    const v = +$('#tkTrigger')?.value;
    if (Number.isFinite(v) && v > 0) return v;
  }
  return quote?.price ?? 0;
}

function ticketNotional() {
  const meta = activeMeta();
  const q = activeQuote(meta);
  const qty = +$('#tkQty')?.value || 0;
  return {meta, q, qty, notional: Math.round(ticketRefPrice(meta, q) * qty * 100) / 100};
}

function renderTicket() {
  const meta = activeMeta();
  const q = activeQuote(meta);
  const t = state.ticket;
  if (meta && t.symbolId !== meta.id) t.symbolId = meta.id;

  const tkSym = $('#tkSym'), tkName = $('#tkName'), tkLtp = $('#tkLtp');
  if (!meta) {
    if (tkSym) tkSym.textContent = '—';
    if (tkName) tkName.textContent = 'Choose a chart symbol';
    if (tkLtp) tkLtp.innerHTML = '—<small>last</small>';
  } else {
    if (tkSym) tkSym.textContent = meta.ticker ?? meta.id.split('|').pop();
    if (tkName) tkName.textContent = meta.name ?? '';
    if (tkLtp) tkLtp.innerHTML = `${q ? nf(q.price) : '—'}<small>last</small>`;
  }

  $$('#tkSide button').forEach((b) => b.classList.toggle('on', b.dataset.side === t.side));
  const prod = $('#tkProduct'), type = $('#tkType');
  if (prod) prod.value = t.product;
  if (type) type.value = t.type;
  $('#tkPriceWrap')?.classList.toggle('hidden', !(t.type === 'LIMIT' || t.type === 'SL'));
  $('#tkTrigWrap')?.classList.toggle('hidden', !(t.type === 'SL' || t.type === 'SL-M'));

  const priceEl = $('#tkPrice');
  if (priceEl && !priceEl.value && q) priceEl.value = (Math.round(q.price / 0.05) * 0.05).toFixed(2);
  const trigEl = $('#tkTrigger');
  if (trigEl && !trigEl.value && q) trigEl.value = (Math.round(q.price / 0.05) * 0.05).toFixed(2);

  const {notional} = ticketNotional();
  const leverage = state.paper?.settings?.leverage ?? 5;
  const margin = t.product === 'MIS' ? notional / leverage : (t.side === 'BUY' ? notional : 0);
  const avail = state.paper?.account?.available ?? 0;

  const est = $('#tkEst');
  if (est) {
    est.innerHTML = `<span>Notional</span><b>${money(notional)}</b>` +
      `<span>Est. margin</span><b>${money(margin)}</b>` +
      `<span>Available</span><b class="${avail < margin ? 'down' : ''}">${money(avail)}</b>` +
      `<span>Charges (est.)</span><b id="tkCharges">…</b>`;
  }

  const place = $('#tkPlace');
  const note = $('#tkNote');
  const equity = isEquity(meta?.id);
  const canTrade = !!meta && equity && !state.busy;
  if (place) {
    place.disabled = !canTrade;
    place.className = 'tk-place ' + t.side.toLowerCase();
    place.textContent = meta ? `${t.side === 'BUY' ? 'Buy' : 'Sell'} ${meta.ticker ?? ''}` : 'Buy';
  }
  if (note) {
    if (!meta) note.textContent = 'Open a chart symbol to trade it.';
    else if (!equity) note.textContent = 'Cash equity only in v1. Indices and F&O are not supported.';
    else if (t.product === 'CNC' && t.side === 'SELL') note.textContent = 'Delivery sell uses your holdings; shorting needs MIS.';
    else if (!state.paper?.market?.open) note.textContent = 'Market closed: this is an after-hours simulation at the last traded price.';
    else note.textContent = 'Simulated cash equity. No real orders are sent.';
  }
  if (note) note.classList.toggle('warn', !!meta && !equity);

  estimateCharges();
}

async function estimateCharges() {
  const {meta, notional} = ticketNotional();
  const t = state.ticket;
  const el = $('#tkCharges');
  if (!el) return;
  if (!meta || !notional) { el.textContent = '—'; return; }
  const qty = +$('#tkQty')?.value || 0;
  const key = `${t.side}|${t.product}|${meta.exchange}|${notional}|${qty}`;
  if (key === state.lastEstimateKey) return;
  state.lastEstimateKey = key;
  const seq = ++state.estimateSeq;
  try {
    const d = await api(`/api/paper/charges?side=${t.side}&product=${t.product}&notional=${notional}&exchange=${encodeURIComponent(meta.exchange ?? 'NSE')}`);
    if (seq !== state.estimateSeq) return;
    const e = $('#tkCharges');
    if (e) e.textContent = money(d.charges?.total ?? 0);
  } catch {}
}

function syncTicket(force = false) {
  const meta = activeMeta();
  if (!meta) return;
  if (force || state.ticket.symbolId !== meta.id) {
    state.ticket.symbolId = meta.id;
    const q = activeQuote(meta);
    const priceEl = $('#tkPrice'), trigEl = $('#tkTrigger');
    if (priceEl && q) priceEl.value = (Math.round(q.price / 0.05) * 0.05).toFixed(2);
    if (trigEl && q) trigEl.value = (Math.round(q.price / 0.05) * 0.05).toFixed(2);
    state.lastEstimateKey = '';
  }
  renderTicket();
}

async function place() {
  const meta = activeMeta();
  if (!meta) return toast('Pick a chart symbol first', 'bad');
  if (!isEquity(meta.id)) return toast('Cash equity only in v1', 'bad');
  const t = state.ticket;
  const qty = +$('#tkQty')?.value;
  const price = t.type === 'LIMIT' || t.type === 'SL' ? +$('#tkPrice')?.value : undefined;
  const trigger = t.type === 'SL' || t.type === 'SL-M' ? +$('#tkTrigger')?.value : undefined;
  if (!Number.isInteger(qty) || qty <= 0) return toast('Quantity must be a whole number', 'bad');
  if ((t.type === 'LIMIT' || t.type === 'SL') && !(price > 0)) return toast('Enter a valid price', 'bad');
  if ((t.type === 'SL' || t.type === 'SL-M') && !(trigger > 0)) return toast('Enter a valid trigger', 'bad');

  state.busy = true;
  renderTicket();
  const out = await api('/api/paper/orders', {
    method: 'POST',
    body: JSON.stringify({
      symbolId: meta.id, ticker: meta.ticker, name: meta.name, exchange: meta.exchange,
      side: t.side, qty, type: t.type, product: t.product,
      price: price || undefined, trigger: trigger || undefined,
    }),
  });
  state.busy = false;
  if (out.error) {
    toast(out.message ?? out.error, 'bad');
    renderTicket();
    return;
  }
  state.paper = out.paper;
  renderAll();
  const o = out.order;
  toast(`${o.side} ${o.qty} ${o.ticker ?? ''} · ${o.status}${o.avg_fill ? ' @ ' + nf(o.avg_fill) : ''}`, o.status === 'FILLED' ? 'good' : '');
}

async function sessionReport() {
  const d = await api('/api/paper/session');
  if (d.error) return toast(d.message ?? d.error, 'bad');
  const r = d.report;
  const body = $('#pmBody');
  if (body) {
    body.innerHTML = [
      ['Day', r.day], ['Fills', r.fills], ['Orders', r.orders],
      ['Realized', money(r.realized)], ['Charges', money(r.charges)],
      ['Wins / losses', `${r.wins} / ${r.losses} (${r.winRate}%)`],
      ['Best', r.best ? `${r.best.ticker} ${signed(r.best.realized)}` : '—'],
      ['Worst', r.worst ? `${r.worst.ticker} ${signed(r.worst.realized)}` : '—'],
      ['Overtraded', r.overtraded ? 'Yes — more than 6 fills' : 'No'],
    ].map(([k, v]) => `<div class="row"><span>${k}</span><b>${v}</b></div>`).join('') +
      `<div class="sub" style="color:var(--dim2);font-size:9.5px;line-height:1.5">${esc(r.note)}</div>`;
  }
  $('#paperModal')?.classList.remove('hidden');
  await refresh();
}

async function resetAccount() {
  const cur = state.paper?.settings?.capital ?? 1_000_000;
  const raw = window.prompt('Starting capital for the paper account (₹)', String(cur));
  if (raw == null) return;
  const capital = Number(String(raw).replace(/,/g, ''));
  if (!Number.isFinite(capital) || capital < 10_000) return toast('Enter at least ₹10,000', 'bad');
  if (!window.confirm(`Reset paper account to ₹${nf(capital, 0)}? All simulated orders, positions and XP will be cleared.`)) return;
  const out = await api('/api/paper/reset', {method: 'POST', body: JSON.stringify({capital})});
  if (out.error) return toast(out.message ?? out.error, 'bad');
  state.paper = out.paper;
  renderAll();
  toast(`Paper account reset to ₹${nf(capital, 0)}`, 'good');
}

function connect() {
  if (state.es) return;
  const es = new EventSource('/api/paper/stream');
  state.es = es;
  es.addEventListener('hello', (ev) => {
    try {
      state.paper = JSON.parse(ev.data);
      renderAll();
    } catch {}
  });
  es.addEventListener('paper', () => {
    clearTimeout(state.refreshTimer);
    state.refreshTimer = setTimeout(refresh, 350);
  });
  es.addEventListener('error', () => {
    es.close();
    state.es = null;
    setTimeout(() => { if (state.open) connect(); }, 5000);
  });
}

function wire() {
  $$('#tdTabs button').forEach((b) => b.addEventListener('click', () => setTab(b.dataset.tab)));
  $('#tradeBtn')?.addEventListener('click', () => (state.open ? closeDock() : openDock('positions')));
  $('#tdClose')?.addEventListener('click', closeDock);
  $('#tdReset')?.addEventListener('click', resetAccount);
  $('#pmClose')?.addEventListener('click', () => $('#paperModal')?.classList.add('hidden'));
  $('#paperModal')?.addEventListener('click', (e) => { if (e.target.id === 'paperModal') e.currentTarget.classList.add('hidden'); });

  $$('#tkSide button').forEach((b) => b.addEventListener('click', () => {
    state.ticket.side = b.dataset.side;
    renderTicket();
  }));
  $('#tkProduct')?.addEventListener('change', (e) => {
    state.ticket.product = e.target.value;
    renderTicket();
  });
  $('#tkType')?.addEventListener('change', (e) => {
    state.ticket.type = e.target.value;
    renderTicket();
  });
  $('#tkQty')?.addEventListener('input', () => { state.lastEstimateKey = ''; renderTicketEstimateOnly(); });
  $('#tkPrice')?.addEventListener('input', () => { state.lastEstimateKey = ''; renderTicketEstimateOnly(); });
  $('#tkTrigger')?.addEventListener('input', () => { state.lastEstimateKey = ''; renderTicketEstimateOnly(); });
  $('#tkPlace')?.addEventListener('click', place);

  $('#quickBuy')?.addEventListener('click', () => {
    state.ticket.side = 'BUY';
    openDock('positions');
    syncTicket(true);
    $('#tkQty')?.focus();
    $('#tkQty')?.select();
  });
  $('#quickSell')?.addEventListener('click', () => {
    state.ticket.side = 'SELL';
    openDock('positions');
    syncTicket(true);
    $('#tkQty')?.focus();
    $('#tkQty')?.select();
  });

  document.addEventListener('keydown', (e) => {
    if (!state.open) return;
    if (e.key === 'Escape') closeDock();
    if (e.target.matches('input,select,textarea')) return;
    if (e.key.toLowerCase() === 'b') { state.ticket.side = 'BUY'; renderTicket(); }
    if (e.key.toLowerCase() === 's') { state.ticket.side = 'SELL'; renderTicket(); }
  });

  setInterval(() => {
    if (!state.open) return;
    const meta = activeMeta();
    if (!meta) return;
    if (meta.id !== state.ticket.symbolId) {
      state.ticket.symbolId = meta.id;
      state.ticket.product = 'MIS';
      state.ticket.type = 'MARKET';
      state.ticket.side = 'BUY';
      $('#tkQty').value = '1';
      syncTicket(true);
    } else {
      const q = activeQuote(meta);
      const ltp = $('#tkLtp');
      if (ltp && q) ltp.innerHTML = `${nf(q.price)}<small>last</small>`;
      if (state.tab === 'positions' || state.tab === 'holdings') {
        // Values move with the chart quotes; refresh the account numbers without losing input focus.
        clearTimeout(state.refreshTimer);
        state.refreshTimer = setTimeout(refresh, 900);
      }
    }
  }, 1200);

  if (new URLSearchParams(location.search).has('trade')) openDock('positions');
}

function renderTicketEstimateOnly() {
  const {notional} = ticketNotional();
  const t = state.ticket;
  const leverage = state.paper?.settings?.leverage ?? 5;
  const margin = t.product === 'MIS' ? notional / leverage : (t.side === 'BUY' ? notional : 0);
  const rows = $$('#tkEst span, #tkEst b');
  if (rows.length >= 6) {
    rows[1].textContent = money(notional);
    rows[3].textContent = money(margin);
  }
  estimateCharges();
}

wire();
window.__paper = state;
