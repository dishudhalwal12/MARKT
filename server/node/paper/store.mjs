/* SQLite persistence for the paper-trading simulator (node:sqlite, no dependencies). */

import fs from 'node:fs';
import path from 'node:path';
import {DatabaseSync} from 'node:sqlite';

const SCHEMA = `
PRAGMA journal_mode = WAL;

CREATE TABLE IF NOT EXISTS meta (
  k TEXT PRIMARY KEY,
  v TEXT NOT NULL
);

CREATE TABLE IF NOT EXISTS cash_ledger (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  kind TEXT NOT NULL,
  ref TEXT,
  amount REAL NOT NULL,
  note TEXT
);

CREATE TABLE IF NOT EXISTS orders (
  id TEXT PRIMARY KEY,
  ts INTEGER NOT NULL,
  updated_ts INTEGER NOT NULL,
  day TEXT NOT NULL,
  symbol_id TEXT NOT NULL,
  ticker TEXT,
  name TEXT,
  exchange TEXT,
  side TEXT NOT NULL,
  qty INTEGER NOT NULL,
  type TEXT NOT NULL,
  product TEXT NOT NULL,
  price REAL,
  trigger REAL,
  status TEXT NOT NULL,
  reason TEXT,
  margin_est REAL NOT NULL DEFAULT 0,
  avg_fill REAL,
  charges REAL NOT NULL DEFAULT 0,
  realized REAL NOT NULL DEFAULT 0,
  simulated INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX IF NOT EXISTS idx_orders_status ON orders(status, day);
CREATE INDEX IF NOT EXISTS idx_orders_day ON orders(day);

CREATE TABLE IF NOT EXISTS trades (
  id TEXT PRIMARY KEY,
  order_id TEXT NOT NULL,
  ts INTEGER NOT NULL,
  day TEXT NOT NULL,
  symbol_id TEXT NOT NULL,
  ticker TEXT,
  exchange TEXT,
  side TEXT NOT NULL,
  qty INTEGER NOT NULL,
  price REAL NOT NULL,
  charges REAL NOT NULL DEFAULT 0,
  product TEXT NOT NULL,
  realized REAL NOT NULL DEFAULT 0,
  simulated INTEGER NOT NULL DEFAULT 0,
  note TEXT
);
CREATE INDEX IF NOT EXISTS idx_trades_day ON trades(day);

CREATE TABLE IF NOT EXISTS positions (
  symbol_id TEXT PRIMARY KEY,
  ticker TEXT,
  name TEXT,
  exchange TEXT,
  qty INTEGER NOT NULL,
  avg REAL NOT NULL,
  opened_ts INTEGER NOT NULL,
  day TEXT NOT NULL,
  updated_ts INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS holdings (
  symbol_id TEXT PRIMARY KEY,
  ticker TEXT,
  name TEXT,
  exchange TEXT,
  qty INTEGER NOT NULL,
  avg REAL NOT NULL,
  updated_ts INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS xp_events (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  ts INTEGER NOT NULL,
  day TEXT NOT NULL,
  mission TEXT NOT NULL,
  xp INTEGER NOT NULL,
  meta TEXT,
  UNIQUE(mission, day)
);
`;

export function openStore(dbPath) {
  fs.mkdirSync(path.dirname(dbPath), {recursive: true});
  const db = new DatabaseSync(dbPath);
  db.exec(SCHEMA);

  const cache = new Map();
  const stmt = (sql) => {
    let s = cache.get(sql);
    if (!s) { s = db.prepare(sql); cache.set(sql, s); }
    return s;
  };

  const tx = (fn) => {
    db.exec('BEGIN IMMEDIATE');
    try {
      const out = fn();
      db.exec('COMMIT');
      return out;
    } catch (err) {
      try { db.exec('ROLLBACK'); } catch {}
      throw err;
    }
  };

  return {
    db,
    tx,

    metaGet(key, fallback = null) {
      const row = stmt('SELECT v FROM meta WHERE k = ?').get(key);
      if (!row) return fallback;
      try { return JSON.parse(row.v); } catch { return fallback; }
    },
    metaSet(key, value) {
      stmt('INSERT INTO meta (k, v) VALUES (?, ?) ON CONFLICT(k) DO UPDATE SET v = excluded.v')
        .run(key, JSON.stringify(value));
    },

    cash() {
      const row = stmt('SELECT COALESCE(SUM(amount), 0) AS v FROM cash_ledger').get();
      return Math.round((+row.v + Number.EPSILON) * 100) / 100;
    },
    ledger(kind, amount, ref = null, note = null, ts = Date.now()) {
      stmt('INSERT INTO cash_ledger (ts, kind, ref, amount, note) VALUES (?, ?, ?, ?, ?)')
        .run(ts, kind, ref, Math.round((+amount + Number.EPSILON) * 100) / 100, note);
    },

    insertOrder(o) {
      stmt(`INSERT INTO orders
        (id, ts, updated_ts, day, symbol_id, ticker, name, exchange, side, qty, type, product,
         price, trigger, status, reason, margin_est, avg_fill, charges, realized, simulated)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`)
        .run(o.id, o.ts, o.updated_ts, o.day, o.symbol_id, o.ticker, o.name, o.exchange,
          o.side, o.qty, o.type, o.product, o.price, o.trigger, o.status, o.reason,
          o.margin_est ?? 0, o.avg_fill ?? null, o.charges ?? 0, o.realized ?? 0,
          o.simulated ? 1 : 0);
    },
    updateOrder(id, patch) {
      const allowed = ['updated_ts', 'status', 'reason', 'margin_est', 'avg_fill', 'charges', 'realized', 'price', 'trigger', 'qty', 'simulated'];
      const keys = Object.keys(patch).filter((k) => allowed.includes(k));
      if (!keys.length) return;
      const sql = `UPDATE orders SET ${keys.map((k) => `${k} = ?`).join(', ')} WHERE id = ?`;
      stmt(sql).run(...keys.map((k) => (k === 'simulated' ? (patch[k] ? 1 : 0) : patch[k])), id);
    },
    order(id) {
      const row = stmt('SELECT * FROM orders WHERE id = ?').get(id);
      return row ? normalizeOrder(row) : null;
    },
    orders({day = null, status = null, limit = 100} = {}) {
      const where = [];
      const args = [];
      if (day) { where.push('day = ?'); args.push(day); }
      if (status) { where.push('status = ?'); args.push(status); }
      const sql = `SELECT * FROM orders ${where.length ? 'WHERE ' + where.join(' AND ') : ''} ORDER BY ts DESC LIMIT ?`;
      args.push(limit);
      return stmt(sql).all(...args).map(normalizeOrder);
    },
    openOrders(limit = 200) {
      return stmt(`SELECT * FROM orders WHERE status = 'OPEN' ORDER BY ts ASC LIMIT ?`).all(limit).map(normalizeOrder);
    },

    insertTrade(t) {
      stmt(`INSERT INTO trades
        (id, order_id, ts, day, symbol_id, ticker, exchange, side, qty, price, charges, product, realized, simulated, note)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)`)
        .run(t.id, t.order_id, t.ts, t.day, t.symbol_id, t.ticker, t.exchange, t.side,
          t.qty, t.price, t.charges ?? 0, t.product, t.realized ?? 0, t.simulated ? 1 : 0, t.note ?? null);
    },
    trades({day = null, limit = 200} = {}) {
      const where = day ? 'WHERE day = ?' : '';
      const args = day ? [day, limit] : [limit];
      return stmt(`SELECT * FROM trades ${where} ORDER BY ts DESC LIMIT ?`).all(...args)
        .map((r) => ({...r, simulated: !!r.simulated}));
    },
    tradeDays(limit = 60) {
      return stmt('SELECT day, COUNT(*) AS n FROM trades GROUP BY day ORDER BY day DESC LIMIT ?')
        .all(limit).map((r) => ({day: r.day, n: r.n}));
    },

    positions() {
      return stmt('SELECT * FROM positions ORDER BY opened_ts ASC').all();
    },
    position(symbolId) {
      return stmt('SELECT * FROM positions WHERE symbol_id = ?').get(symbolId) ?? null;
    },
    upsertPosition(p) {
      stmt(`INSERT INTO positions (symbol_id, ticker, name, exchange, qty, avg, opened_ts, day, updated_ts)
        VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(symbol_id) DO UPDATE SET
          ticker = excluded.ticker, name = excluded.name, exchange = excluded.exchange,
          qty = excluded.qty, avg = excluded.avg, day = excluded.day, updated_ts = excluded.updated_ts`)
        .run(p.symbol_id, p.ticker, p.name, p.exchange, p.qty, p.avg, p.opened_ts, p.day, p.updated_ts);
    },
    deletePosition(symbolId) {
      stmt('DELETE FROM positions WHERE symbol_id = ?').run(symbolId);
    },

    holdings() {
      return stmt('SELECT * FROM holdings ORDER BY ticker ASC').all();
    },
    holding(symbolId) {
      return stmt('SELECT * FROM holdings WHERE symbol_id = ?').get(symbolId) ?? null;
    },
    upsertHolding(h) {
      stmt(`INSERT INTO holdings (symbol_id, ticker, name, exchange, qty, avg, updated_ts)
        VALUES (?, ?, ?, ?, ?, ?, ?)
        ON CONFLICT(symbol_id) DO UPDATE SET
          ticker = excluded.ticker, name = excluded.name, exchange = excluded.exchange,
          qty = excluded.qty, avg = excluded.avg, updated_ts = excluded.updated_ts`)
        .run(h.symbol_id, h.ticker, h.name, h.exchange, h.qty, h.avg, h.updated_ts);
    },
    deleteHolding(symbolId) {
      stmt('DELETE FROM holdings WHERE symbol_id = ?').run(symbolId);
    },

    xpToday(day) {
      return stmt('SELECT mission, xp FROM xp_events WHERE day = ?').all(day);
    },
    xpTotal() {
      return +stmt('SELECT COALESCE(SUM(xp), 0) AS v FROM xp_events').get().v;
    },
    addXp(mission, day, xp, meta = null) {
      const r = stmt('INSERT OR IGNORE INTO xp_events (ts, day, mission, xp, meta) VALUES (?, ?, ?, ?, ?)')
        .run(Date.now(), day, mission, xp, meta ? JSON.stringify(meta) : null);
      return r.changes > 0;
    },

    reset() {
      tx(() => {
        for (const t of ['orders', 'trades', 'positions', 'holdings', 'cash_ledger', 'xp_events']) {
          db.exec(`DELETE FROM ${t}`);
        }
        db.exec("DELETE FROM meta WHERE k NOT IN ('schema')");
      });
    },
  };
}

function normalizeOrder(r) {
  return {
    ...r,
    price: r.price ?? null,
    trigger: r.trigger ?? null,
    avg_fill: r.avg_fill ?? null,
    simulated: !!r.simulated,
  };
}
