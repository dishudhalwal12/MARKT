/*
 * Paper-trading engine. Cash-equity only (NSE/BSE MIS and CNC).
 *
 * Accounting model (deliberately one-way):
 *   cash        free cash after delivery purchases and realized intraday PnL
 *   holdings    delivery quantity, valued at the last quote
 *   unrealized  open MIS PnL
 *   equity      cash + holdings value + unrealized
 *   available   cash - margin used by open MIS positions and pending orders
 *
 * MIS opens never debit cash; they consume margin. MIS closes credit realized
 * PnL. CNC buys debit cash and add a holding; CNC sells credit proceeds.
 * Every movement is also written to cash_ledger, so the balance is auditable.
 */

import crypto from 'node:crypto';
import {computeCharges, CHARGES_VERSION} from './charges.mjs';
import {
  dayKey, sessionState, squareOffDue, dayExpired, roundTick, round2, timeLabel,
} from './clock.mjs';
import {openStore} from './store.mjs';

const LEVERAGE = 5;
const SLIPPAGE_BPS = 2;
const DEFAULT_CAPITAL = 1_000_000;
const STALE_QUOTE_MS = 5 * 60 * 1000;
const MAX_BODY = 64 * 1024;
const LEVELS = [0, 100, 250, 500, 900, 1400, 2000, 2800, 3800, 5000, 7000];

const MISSION_DEFS = [
  {id: 'first_trade', title: 'Place your first trade', hint: 'One fill starts the day.', target: 1, xp: 20},
  {id: 'three_trades', title: 'Trade with a plan', hint: 'Three fills, not thirty.', target: 3, xp: 30},
  {id: 'green_close', title: 'Close a trade in profit', hint: 'Book one green trade.', target: 1, xp: 25},
  {id: 'overtrade_guard', title: 'Stay under 6 fills', hint: 'Discipline pays more than volume.', target: 1, xp: 15},
  {id: 'session_review', title: 'Review your session', hint: 'Open the session report once.', target: 1, xp: 10},
];

const isNum = (v) => Number.isFinite(+v);
const nowMs = () => Date.now();
const uid = (prefix) => `${prefix}_${Date.now().toString(36)}_${crypto.randomBytes(3).toString('hex')}`;
const json = (res, status, body) => {
  const buf = Buffer.from(JSON.stringify(body));
  res.writeHead(status, {'content-type': 'application/json; charset=utf-8', 'cache-control': 'no-store', 'content-length': buf.length});
  res.end(buf);
};

function symbolInfo(symbolId) {
  const m = /^upstox:(NSE_EQ|BSE_EQ)\|(.+)$/.exec(String(symbolId ?? ''));
  if (!m) return null;
  return {exchange: m[1] === 'BSE_EQ' ? 'BSE' : 'NSE', key: m[2]};
}

function readBody(req) {
  return new Promise((resolve, reject) => {
    const chunks = [];
    let size = 0;
    req.on('data', (c) => {
      size += c.length;
      if (size > MAX_BODY) { reject(Object.assign(new Error('request too large'), {status: 413})); req.destroy(); return; }
      chunks.push(c);
    });
    req.on('end', () => {
      if (!chunks.length) return resolve({});
      try { resolve(JSON.parse(Buffer.concat(chunks).toString('utf8'))); }
      catch { reject(Object.assign(new Error('invalid JSON body'), {status: 400})); }
    });
    req.on('error', reject);
  });
}

function levelInfo(xp) {
  let level = 1;
  for (let i = 0; i < LEVELS.length; i++) if (xp >= LEVELS[i]) level = i + 1;
  const base = LEVELS[level - 1] ?? 0;
  const next = LEVELS[level] ?? null;
  return {
    level, xp, base, next,
    pct: next ? Math.round(((xp - base) / (next - base)) * 100) : 100,
  };
}

function applyPositionFill(pos, side, qty, price) {
  const delta = side === 'BUY' ? qty : -qty;
  if (!pos || pos.qty === 0) return {qty: delta, avg: price, realized: 0, opened: true};
  const oldQty = pos.qty;
  const oldAvg = pos.avg;
  if (Math.sign(oldQty) === Math.sign(delta)) {
    const newQty = oldQty + delta;
    const avg = (oldAvg * Math.abs(oldQty) + price * Math.abs(delta)) / Math.abs(newQty);
    return {qty: newQty, avg: round2(avg), realized: 0, opened: false};
  }
  const closing = Math.min(Math.abs(oldQty), Math.abs(delta));
  const realized = round2((price - oldAvg) * closing * Math.sign(oldQty));
  const remainder = Math.abs(oldQty) - closing;
  if (remainder === 0 && Math.abs(delta) === closing) return {qty: 0, avg: 0, realized, opened: false};
  if (Math.abs(delta) <= closing) return {qty: Math.sign(oldQty) * remainder, avg: oldAvg, realized, opened: false};
  return {qty: Math.sign(delta) * (Math.abs(delta) - closing), avg: price, realized, opened: true};
}

export function createPaper({dbPath, quoteSource, now = nowMs, capital = DEFAULT_CAPITAL, leverage = LEVERAGE, slippageBps = SLIPPAGE_BPS} = {}) {
  if (typeof quoteSource !== 'function') throw new Error('quoteSource is required');
  const store = openStore(dbPath);
  const clients = new Set();
  const quoteCache = new Map(); // id -> {q, ts}
  const inFlight = new Map();
  let ticking = false;

  if (store.metaGet('capital') == null) store.metaSet('capital', capital);
  if (store.cash() === 0 && store.trades({limit: 1}).length === 0 && store.orders({limit: 1}).length === 0) {
    store.ledger('deposit', store.metaGet('capital', capital), 'account', 'Initial paper capital');
  }

  const capitalNow = () => +store.metaGet('capital', capital);
  const slippage = () => (+store.metaGet('slippageBps', slippageBps)) / 10_000;
  const practiceWhenClosed = () => store.metaGet('practiceWhenClosed', true) !== false;

  async function fetchQuotes(ids) {
    const uniq = [...new Set(ids.filter(Boolean))];
    const out = [];
    for (const id of uniq) {
      const hit = quoteCache.get(id);
      if (hit && now() - hit.ts < 1200) out.push(hit.q);
    }
    const missing = uniq.filter((id) => !out.some((q) => q.id === id));
    if (missing.length) {
      const key = missing.sort().join(',');
      let p = inFlight.get(key);
      if (!p) {
        p = Promise.resolve(quoteSource(missing))
          .then((rows) => {
            for (const q of rows ?? []) {
              if (q && q.id && isNum(q.price)) quoteCache.set(q.id, {q, ts: now()});
            }
            return rows ?? [];
          })
          .finally(() => inFlight.delete(key));
        inFlight.set(key, p);
      }
      const rows = await p;
      for (const q of rows) if (!out.some((x) => x.id === q.id)) out.push(q);
    }
    return out;
  }

  async function quote(id, {fresh = false} = {}) {
    if (fresh) quoteCache.delete(id);
    const rows = await fetchQuotes([id]);
    return rows.find((q) => q.id === id) ?? null;
  }

  function accountNumbers() {
    const cash = store.cash();
    const pending = store.openOrders();
    const pendingMargin = round2(pending.reduce((s, o) => s + (+o.margin_est || 0), 0));
    return {cash, pending, pendingMargin};
  }

  function positionMargin(quotes) {
    let m = 0;
    for (const p of store.positions()) {
      const q = quotes.get(p.symbol_id);
      const ltp = q?.price ?? p.avg;
      m += Math.abs(p.qty) * ltp / leverage;
    }
    return round2(m);
  }

  function dayStart(equity) {
    const day = dayKey(now());
    const start = store.metaGet('equity_start');
    if (!start || start.day !== day) {
      store.metaSet('equity_start', {day, value: round2(equity)});
      return round2(equity);
    }
    return round2(+start.value);
  }

  async function computeAccount() {
    const pos = store.positions();
    const holds = store.holdings();
    const ids = [...new Set([...pos.map((p) => p.symbol_id), ...holds.map((h) => h.symbol_id)])];
    const rows = ids.length ? await fetchQuotes(ids) : [];
    const qmap = new Map(rows.map((q) => [q.id, q]));

    let holdingsValue = 0;
    let unrealized = 0;
    let posMargin = 0;
    const positions = pos.map((p) => {
      const q = qmap.get(p.symbol_id);
      const ltp = q?.price ?? p.avg;
      const u = round2((ltp - p.avg) * p.qty);
      unrealized += u;
      posMargin += Math.abs(p.qty) * ltp / leverage;
      return {...p, ltp: round2(ltp), unrealized: u, margin: round2(Math.abs(p.qty) * ltp / leverage)};
    });
    const holdings = holds.map((h) => {
      const q = qmap.get(h.symbol_id);
      const ltp = q?.price ?? h.avg;
      const value = round2(ltp * h.qty);
      holdingsValue += value;
      return {...h, ltp: round2(ltp), value, unrealized: round2((ltp - h.avg) * h.qty)};
    });

    const {cash, pending, pendingMargin} = accountNumbers();
    const equity = round2(cash + holdingsValue + unrealized);
    const start = dayStart(equity);
    const capitalValue = capitalNow();
    const marginUsed = round2(pendingMargin + posMargin);

    return {
      cash: round2(cash),
      holdingsValue: round2(holdingsValue),
      unrealized: round2(unrealized),
      equity,
      marginUsed,
      pendingMargin,
      positionMargin: round2(posMargin),
      available: round2(cash - marginUsed),
      dayPnl: round2(equity - start),
      totalPnl: round2(equity - capitalValue),
      startEquity: start,
      capital: capitalValue,
      realizedToday: round2(store.trades({day: dayKey(now()), limit: 1000}).reduce((s, t) => s + (+t.realized || 0), 0)),
      chargesToday: round2(store.trades({day: dayKey(now()), limit: 1000}).reduce((s, t) => s + (+t.charges || 0), 0)),
      marginRule: `${leverage}x MIS · 1x CNC`,
      positions,
      holdings,
      pending,
    };
  }

  function missionsToday() {
    const day = dayKey(now());
    const trades = store.trades({day, limit: 500});
    const filled = trades.length;
    const awarded = new Set(store.xpToday(day).map((x) => x.mission));
    const progress = {
      first_trade: filled > 0 ? 1 : 0,
      three_trades: Math.min(3, filled),
      green_close: trades.some((t) => +t.realized > 0) ? 1 : 0,
      overtrade_guard: filled > 0 && filled <= 6 ? 1 : 0,
      session_review: store.metaGet('review_day') === day ? 1 : 0,
    };
    return MISSION_DEFS.map((m) => ({
      ...m,
      progress: progress[m.id] ?? 0,
      done: awarded.has(m.id),
    }));
  }

  function awardMissions() {
    const day = dayKey(now());
    let changed = false;
    for (const m of missionsToday()) {
      if (m.progress >= m.target && !m.done) {
        if (store.addXp(m.id, day, m.xp, {title: m.title})) changed = true;
      }
    }
    return changed;
  }

  function streakInfo() {
    const days = [...new Set(store.tradeDays(90).map((d) => d.day))];
    if (!days.length) return {streak: 0, best: 0, days};
    const today = dayKey(now());
    const yesterday = dayKey(now() - 86_400_000);
    let streak = 0;
    let cursor = days[0];
    if (cursor !== today && cursor !== yesterday) return {streak: 0, best: 0, days};
    for (let i = 0; i < days.length; i++) {
      if (i === 0) { streak = 1; cursor = days[0]; continue; }
      const expected = dayKey(new Date(`${cursor}T12:00:00+05:30`).getTime() - 86_400_000);
      if (days[i] === expected) { streak++; cursor = days[i]; } else break;
    }
    let best = 1, run = 1;
    for (let i = 1; i < days.length; i++) {
      const expected = dayKey(new Date(`${days[i - 1]}T12:00:00+05:30`).getTime() - 86_400_000);
      if (days[i] === expected) { run++; best = Math.max(best, run); } else run = 1;
    }
    return {streak, best, days};
  }

  function badges() {
    const all = store.trades({limit: 5000});
    const total = all.length;
    const realized = all.reduce((s, t) => s + (+t.realized || 0), 0);
    const greenDays = new Set(all.filter((t) => +t.realized > 0).map((t) => t.day));
    const {best} = streakInfo();
    return {
      first_trade: total > 0,
      ten_trades: total >= 10,
      green_day: greenDays.size > 0,
      three_day_streak: best >= 3,
      profit_10k: realized >= 10_000,
      realized_total: round2(realized),
      total_trades: total,
    };
  }

  async function snapshot() {
    const account = await computeAccount();
    const day = dayKey(now());
    const orders = store.orders({day, limit: 100});
    for (const o of store.openOrders()) if (!orders.some((x) => x.id === o.id)) orders.push(o);
    const xp = store.xpTotal();
    return {
      ts: now(),
      market: {...sessionState(now()), ist: timeLabel(now()), day},
      settings: {
        capital: capitalNow(), leverage, slippageBps: +store.metaGet('slippageBps', slippageBps),
        practiceWhenClosed: practiceWhenClosed(), chargesVersion: CHARGES_VERSION,
        tradable: 'NSE/BSE cash equity · MIS + CNC',
      },
      account,
      orders: orders.sort((a, b) => b.ts - a.ts),
      trades: store.trades({day, limit: 200}),
      missions: missionsToday(),
      xp: {...levelInfo(xp), badges: badges(), streak: streakInfo()},
    };
  }

  function broadcast(reason) {
    const payload = `event: paper\ndata: ${JSON.stringify({reason, ts: now()})}\n\n`;
    for (const res of clients) {
      try { res.write(payload); } catch {}
    }
  }

  function reject(reason, status = 400) {
    return {error: 'order_rejected', message: reason, status};
  }

  async function placeOrder(input = {}) {
    const info = symbolInfo(input.symbolId);
    if (!info) return reject('Paper trading supports NSE/BSE cash equity only (MIS/CNC). Indices and F&O are not tradable in v1.');
    const side = String(input.side ?? '').toUpperCase();
    const product = String(input.product ?? '').toUpperCase();
    const type = String(input.type ?? '').toUpperCase();
    const qty = Number(input.qty);
    if (!['BUY', 'SELL'].includes(side)) return reject('side must be BUY or SELL');
    if (!['MIS', 'CNC'].includes(product)) return reject('product must be MIS or CNC');
    if (!['MARKET', 'LIMIT', 'SL', 'SL-M'].includes(type)) return reject('type must be MARKET, LIMIT, SL or SL-M');
    if (!Number.isInteger(qty) || qty <= 0 || qty > 100_000) return reject('qty must be a whole number between 1 and 100000');
    const price = isNum(input.price) && +input.price > 0 ? roundTick(+input.price) : null;
    const trigger = isNum(input.trigger) && +input.trigger > 0 ? roundTick(+input.trigger) : null;
    if (type === 'LIMIT' && !price) return reject('limit orders need a price');
    if ((type === 'SL' || type === 'SL-M') && !trigger) return reject('stop orders need a trigger');
    if (type === 'SL' && !price) return reject('SL orders need a limit price');

    const q = await quote(input.symbolId, {fresh: true});
    if (!q || !isNum(q.price) || q.price <= 0) return reject('No live quote for this symbol yet.');

    const sess = sessionState(now());
    const simulated = !sess.open;
    if (simulated && !practiceWhenClosed()) return reject('Market is closed. Enable after-hours practice to fill at the last price.');
    if (!simulated && q.at && now() - q.at > STALE_QUOTE_MS) return reject('Quote is stale; refusing to simulate a fill on old data.');
    if (product === 'MIS' && squareOffDue(now())) return reject('MIS square-off window (15:15–15:30 IST). Use CNC or wait for tomorrow.');

    const ref = type === 'MARKET' ? q.price : (price ?? trigger ?? q.price);
    const notional = round2(ref * qty);
    const chargesEst = computeCharges({side, product, notional, exchange: info.exchange}).total;
    let marginEst = 0;
    if (product === 'MIS') marginEst = round2(notional / leverage + chargesEst);
    else if (side === 'BUY') marginEst = round2(notional + chargesEst);

    const acct = await computeAccount();
    if (product === 'CNC' && side === 'SELL') {
      const held = store.holding(input.symbolId)?.qty ?? 0;
      const reserved = store.openOrders().filter((o) => o.symbol_id === input.symbolId && o.product === 'CNC' && o.side === 'SELL').reduce((s, o) => s + o.qty, 0);
      if (held - reserved < qty) return reject(`You hold ${held} share(s) of this symbol; delivery sells need existing holdings.`);
    } else if (acct.available + 1e-6 < marginEst) {
      return reject(`Insufficient funds: need ₹${marginEst.toLocaleString('en-IN')}, available ₹${acct.available.toLocaleString('en-IN')}.`);
    }

    const ts = now();
    const order = {
      id: uid('ord'), ts, updated_ts: ts, day: dayKey(ts),
      symbol_id: input.symbolId, ticker: input.ticker ?? null, name: input.name ?? null, exchange: info.exchange,
      side, qty, type, product, price, trigger,
      status: 'OPEN', reason: null, margin_est: marginEst,
      avg_fill: null, charges: 0, realized: 0, simulated,
    };
    store.insertOrder(order);

    if (type === 'MARKET') {
      const filled = await fillOrder(store.order(order.id), q);
      if (!filled) {
        store.updateOrder(order.id, {status: 'REJECTED', reason: 'No fill available', updated_ts: now()});
      }
    } else {
      await tryFill(order.id);
    }
    broadcast('order');
    return {order: store.order(order.id), paper: await snapshot()};
  }

  async function fillOrder(order, q) {
    if (!order || order.status !== 'OPEN') return false;
    if (!q || !isNum(q.price)) return false;
    const fill = orderFillPrice(order, q);
    if (fill == null) return false;
    const price = roundTick(fill);
    const ts = now();
    const day = dayKey(ts);
    const notional = round2(price * order.qty);
    const charges = computeCharges({side: order.side, product: order.product, notional, exchange: order.exchange}).total;
    let realized = 0;

    if (order.product === 'CNC' && order.side === 'BUY') {
      const acct = await computeAccount();
      const required = round2(notional + charges);
      if (acct.available + order.margin_est + 1e-6 < required) return false;
      store.ledger('trade', -notional, order.id, `CNC buy ${order.qty} ${order.ticker ?? ''} @ ${price}`, ts);
      store.ledger('charge', -charges, order.id, 'charges', ts);
      const h = store.holding(order.symbol_id);
      const oldQty = h?.qty ?? 0;
      const avg = oldQty ? (h.avg * oldQty + price * order.qty) / (oldQty + order.qty) : price;
      store.upsertHolding({
        symbol_id: order.symbol_id, ticker: order.ticker, name: order.name, exchange: order.exchange,
        qty: oldQty + order.qty, avg: round2(avg), updated_ts: ts,
      });
    } else if (order.product === 'CNC' && order.side === 'SELL') {
      const h = store.holding(order.symbol_id);
      if (!h || h.qty < order.qty) return false;
      realized = round2((price - h.avg) * order.qty);
      store.ledger('trade', notional, order.id, `CNC sell ${order.qty} ${order.ticker ?? ''} @ ${price}`, ts);
      store.ledger('charge', -charges, order.id, 'charges', ts);
      const left = h.qty - order.qty;
      if (left > 0) store.upsertHolding({...h, qty: left, updated_ts: ts});
      else store.deleteHolding(order.symbol_id);
    } else {
      const pos = store.position(order.symbol_id);
      const next = applyPositionFill(pos, order.side, order.qty, price);
      realized = next.realized;
      if (realized !== 0) store.ledger('realized', realized, order.id, `MIS ${order.side} ${order.qty} ${order.ticker ?? ''} @ ${price}`, ts);
      store.ledger('charge', -charges, order.id, 'charges', ts);
      if (next.qty === 0) store.deletePosition(order.symbol_id);
      else store.upsertPosition({
        symbol_id: order.symbol_id, ticker: order.ticker, name: order.name, exchange: order.exchange,
        qty: next.qty, avg: next.avg,
        opened_ts: next.opened ? ts : (pos?.opened_ts ?? ts), day, updated_ts: ts,
      });
    }

    store.insertTrade({
      id: uid('trd'), order_id: order.id, ts, day,
      symbol_id: order.symbol_id, ticker: order.ticker, exchange: order.exchange,
      side: order.side, qty: order.qty, price, charges, product: order.product,
      realized, simulated: order.simulated, note: null,
    });
    store.updateOrder(order.id, {
      status: 'FILLED', avg_fill: price, charges, realized, updated_ts: ts, reason: null,
    });
    awardMissions();
    broadcast('fill');
    return true;
  }

  function orderFillPrice(order, q) {
    const slip = slippage();
    const marketSide = (v) => roundTick(v * (order.side === 'BUY' ? 1 + slip : 1 - slip));
    if (order.type === 'MARKET') return marketSide(q.price);
    if (order.type === 'LIMIT') {
      if (order.side === 'BUY' && q.price <= order.price) return Math.min(q.price, order.price);
      if (order.side === 'SELL' && q.price >= order.price) return Math.max(q.price, order.price);
      return null;
    }
    if (order.type === 'SL-M') {
      const hit = order.side === 'BUY' ? q.price >= order.trigger : q.price <= order.trigger;
      return hit ? marketSide(q.price) : null;
    }
    if (order.type === 'SL') {
      const hit = order.side === 'BUY' ? q.price >= order.trigger : q.price <= order.trigger;
      if (!hit) return null;
      if (order.side === 'BUY' && q.price <= order.price) return Math.min(q.price, order.price);
      if (order.side === 'SELL' && q.price >= order.price) return Math.max(q.price, order.price);
      return null;
    }
    return null;
  }

  async function tryFill(orderId) {
    const order = store.order(orderId);
    if (!order || order.status !== 'OPEN') return false;
    const q = await quote(order.symbol_id);
    if (!q) return false;
    return fillOrder(order, q);
  }

  async function cancelOrder(id) {
    const order = store.order(id);
    if (!order) return {error: 'not_found', message: 'Order not found', status: 404};
    if (order.status !== 'OPEN') return {error: 'not_open', message: `Order is ${order.status}`, status: 409};
    store.updateOrder(id, {status: 'CANCELLED', reason: 'Cancelled by user', updated_ts: now()});
    broadcast('order');
    return {order: store.order(id), paper: await snapshot()};
  }

  async function modifyOrder(id, patch = {}) {
    const order = store.order(id);
    if (!order) return {error: 'not_found', message: 'Order not found', status: 404};
    if (order.status !== 'OPEN') return {error: 'not_open', message: `Order is ${order.status}`, status: 409};
    const price = isNum(patch.price) && +patch.price > 0 ? roundTick(+patch.price) : order.price;
    const trigger = isNum(patch.trigger) && +patch.trigger > 0 ? roundTick(+patch.trigger) : order.trigger;
    if (order.type === 'LIMIT' && !price) return {error: 'invalid', message: 'limit orders need a price', status: 400};
    if ((order.type === 'SL' || order.type === 'SL-M') && !trigger) return {error: 'invalid', message: 'stop orders need a trigger', status: 400};
    store.updateOrder(id, {price, trigger, updated_ts: now()});
    await tryFill(id);
    broadcast('order');
    return {order: store.order(id), paper: await snapshot()};
  }

  async function squareOff(reason = 'Auto square-off at 15:15 IST') {
    const day = dayKey(now());
    store.metaSet('squareoff_day', day);
    for (const o of store.openOrders()) {
      if (o.product === 'MIS') store.updateOrder(o.id, {status: 'CANCELLED', reason: 'MIS square-off', updated_ts: now()});
    }
    let closed = 0;
    for (const pos of store.positions()) {
      const q = await quote(pos.symbol_id, {fresh: true});
      if (!q || !isNum(q.price)) continue;
      const side = pos.qty > 0 ? 'SELL' : 'BUY';
      const price = roundTick(q.price * (side === 'BUY' ? 1 + slippage() : 1 - slippage()));
      const qty = Math.abs(pos.qty);
      const notional = round2(price * qty);
      const charges = computeCharges({side, product: 'MIS', notional, exchange: pos.exchange}).total;
      const realized = round2((price - pos.avg) * pos.qty);
      if (realized !== 0) store.ledger('realized', realized, 'squareoff', `${reason}: ${pos.ticker ?? pos.symbol_id}`, now());
      store.ledger('charge', -charges, 'squareoff', 'square-off charges', now());
      store.insertTrade({
        id: uid('trd'), order_id: 'squareoff', ts: now(), day: dayKey(now()),
        symbol_id: pos.symbol_id, ticker: pos.ticker, exchange: pos.exchange,
        side, qty, price, charges, product: 'MIS', realized, simulated: 1, note: reason,
      });
      store.deletePosition(pos.symbol_id);
      closed += 1;
    }
    if (closed) { awardMissions(); broadcast('squareoff'); }
    return closed;
  }

  async function tick() {
    if (ticking) return;
    ticking = true;
    try {
      const today = dayKey(now());
      const positions = store.positions();
      let changed = false;

      // Positions that should already have been squared on an earlier day.
      for (const pos of positions) {
        if (pos.day !== today) {
          await squareOff('Overnight MIS position squared at start');
          changed = true;
          break;
        }
      }

      for (const o of store.openOrders()) {
        if (!o.simulated && (o.day !== today || dayExpired(now()))) {
          store.updateOrder(o.id, {status: 'EXPIRED', reason: 'Day order expired', updated_ts: now()});
          changed = true;
        }
      }

      if (squareOffDue(now()) && store.metaGet('squareoff_day') !== today) {
        await squareOff();
        changed = true;
      }

      const open = store.openOrders();
      if (open.length) {
        const ids = [...new Set(open.map((o) => o.symbol_id))];
        await fetchQuotes(ids);
        for (const o of open) {
          if (await tryFill(o.id)) changed = true;
        }
      }
      if (awardMissions()) changed = true;
      if (changed) broadcast('tick');
    } catch (err) {
      console.error('paper tick:', err);
    } finally {
      ticking = false;
    }
  }

  async function reset(newCapital) {
    const value = Number(newCapital);
    if (!Number.isFinite(value) || value < 10_000 || value > 100_000_000) {
      return {error: 'invalid_capital', message: 'Capital must be between ₹10,000 and ₹10,00,00,000.', status: 400};
    }
    store.reset();
    store.metaSet('capital', round2(value));
    store.metaSet('practiceWhenClosed', true);
    store.ledger('deposit', round2(value), 'reset', 'Paper account reset');
    broadcast('reset');
    return {paper: await snapshot()};
  }

  async function sessionReport() {
    const day = dayKey(now());
    const trades = store.trades({day, limit: 500});
    const orders = store.orders({day, limit: 500});
    const realized = round2(trades.reduce((s, t) => s + (+t.realized || 0), 0));
    const charges = round2(trades.reduce((s, t) => s + (+t.charges || 0), 0));
    const wins = trades.filter((t) => +t.realized > 0).length;
    const losses = trades.filter((t) => +t.realized < 0).length;
    const best = trades.reduce((a, t) => (+t.realized > +(a?.realized ?? -Infinity) ? t : a), null);
    const worst = trades.reduce((a, t) => (+t.realized < +(a?.realized ?? Infinity) ? t : a), null);
    store.metaSet('review_day', day);
    awardMissions();
    return {
      day,
      fills: trades.length,
      orders: orders.length,
      realized,
      charges,
      wins,
      losses,
      winRate: trades.length ? Math.round((wins / trades.length) * 100) : 0,
      best: best ? {ticker: best.ticker, realized: best.realized} : null,
      worst: worst ? {ticker: worst.ticker, realized: worst.realized} : null,
      overtraded: trades.length > 6,
      note: 'Simulated results. Charges are approximate; fills use last traded price plus configured slippage.',
    };
  }

  async function handle(req, res, url) {
    const p = url.pathname;
    try {
      if (req.method === 'GET' && p === '/api/paper/stream') {
        res.writeHead(200, {
          'content-type': 'text/event-stream; charset=utf-8',
          'cache-control': 'no-cache, no-transform',
          connection: 'keep-alive',
          'x-accel-buffering': 'no',
        });
        res.flushHeaders?.();
        clients.add(res);
        res.write(`event: hello\ndata: ${JSON.stringify(await snapshot())}\n\n`);
        const ping = setInterval(() => { try { res.write(': ping\n\n'); } catch {} }, 15_000);
        res.on('close', () => { clearInterval(ping); clients.delete(res); });
        return;
      }

      if (req.method === 'GET' && (p === '/api/paper/bootstrap' || p === '/api/paper/account')) {
        return json(res, 200, await snapshot());
      }

      if (req.method === 'POST' && p === '/api/paper/orders') {
        const body = await readBody(req);
        const out = await placeOrder(body);
        if (out.error) return json(res, out.status ?? 400, out);
        return json(res, 200, out);
      }

      const m = /^\/api\/paper\/orders\/([\w-]+)$/.exec(p);
      if (m && req.method === 'DELETE') {
        const out = await cancelOrder(m[1]);
        return json(res, out.error ? out.status : 200, out);
      }
      if (m && (req.method === 'PATCH' || req.method === 'PUT')) {
        const body = await readBody(req);
        const out = await modifyOrder(m[1], body);
        return json(res, out.error ? out.status : 200, out);
      }

      if (req.method === 'POST' && p === '/api/paper/reset') {
        const body = await readBody(req);
        const out = await reset(body.capital ?? body.value);
        return json(res, out.error ? out.status : 200, out);
      }

      if (req.method === 'GET' && p === '/api/paper/session') {
        return json(res, 200, {report: await sessionReport()});
      }

      if (req.method === 'GET' && p === '/api/paper/charges') {
        const q = Object.fromEntries(url.searchParams);
        return json(res, 200, {
          side: q.side ?? 'BUY', product: q.product ?? 'MIS',
          notional: +q.notional || 100_000,
          charges: computeCharges({side: q.side ?? 'BUY', product: q.product ?? 'MIS', notional: +q.notional || 100_000, exchange: q.exchange ?? 'NSE'}),
        });
      }

      if (req.method === 'POST' && p === '/api/paper/tick') {
        await tick();
        return json(res, 200, {paper: await snapshot()});
      }

      return json(res, 404, {error: 'not_found', message: 'Unknown paper endpoint'});
    } catch (err) {
      console.error('paper:', err);
      return json(res, err.status ?? 500, {error: 'paper_error', message: err.message});
    }
  }

  return {
    handle, snapshot, placeOrder, cancelOrder, modifyOrder, reset, tick, sessionReport,
    squareOff, store,
    close() { store.db.close(); },
  };
}
