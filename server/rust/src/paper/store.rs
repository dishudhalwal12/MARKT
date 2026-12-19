//! SQLite persistence for the paper-trading simulator.

use std::{
    fs,
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
};

use rusqlite::{params, params_from_iter, types::Value as SqlValue, Connection, OptionalExtension, Row};
use serde_json::{json, Value};

use super::clock::round2;

const SCHEMA: &str = r#"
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
"#;

#[derive(Clone)]
pub struct Store {
    db: Arc<Mutex<Connection>>,
}

#[derive(Debug, Clone)]
pub struct OrderRow {
    pub id: String,
    pub ts: i64,
    pub updated_ts: i64,
    pub day: String,
    pub symbol_id: String,
    pub ticker: Option<String>,
    pub name: Option<String>,
    pub exchange: Option<String>,
    pub side: String,
    pub qty: i64,
    pub order_type: String,
    pub product: String,
    pub price: Option<f64>,
    pub trigger: Option<f64>,
    pub status: String,
    pub reason: Option<String>,
    pub margin_est: f64,
    pub avg_fill: Option<f64>,
    pub charges: f64,
    pub realized: f64,
    pub simulated: bool,
    pub source: String,
    pub external_order_id: Option<String>,
    pub latency_ms: Option<i64>,
}

impl OrderRow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "ts": self.ts,
            "updated_ts": self.updated_ts,
            "day": self.day,
            "symbol_id": self.symbol_id,
            "ticker": self.ticker,
            "name": self.name,
            "exchange": self.exchange,
            "side": self.side,
            "qty": self.qty,
            "type": self.order_type,
            "product": self.product,
            "price": self.price,
            "trigger": self.trigger,
            "status": self.status,
            "reason": self.reason,
            "margin_est": self.margin_est,
            "avg_fill": self.avg_fill,
            "charges": self.charges,
            "realized": self.realized,
            "simulated": self.simulated,
            "source": self.source,
            "external_order_id": self.external_order_id,
            "latency_ms": self.latency_ms,
        })
    }
}

#[derive(Debug, Clone)]
pub struct TradeRow {
    pub id: String,
    pub order_id: String,
    pub ts: i64,
    pub day: String,
    pub symbol_id: String,
    pub ticker: Option<String>,
    pub exchange: Option<String>,
    pub side: String,
    pub qty: i64,
    pub price: f64,
    pub charges: f64,
    pub product: String,
    pub realized: f64,
    pub simulated: bool,
    pub note: Option<String>,
}

impl TradeRow {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "order_id": self.order_id,
            "ts": self.ts,
            "day": self.day,
            "symbol_id": self.symbol_id,
            "ticker": self.ticker,
            "exchange": self.exchange,
            "side": self.side,
            "qty": self.qty,
            "price": self.price,
            "charges": self.charges,
            "product": self.product,
            "realized": self.realized,
            "simulated": self.simulated,
            "note": self.note,
        })
    }
}

#[derive(Debug, Clone)]
pub struct PositionRow {
    pub symbol_id: String,
    pub ticker: Option<String>,
    pub name: Option<String>,
    pub exchange: Option<String>,
    pub qty: i64,
    pub avg: f64,
    pub opened_ts: i64,
    pub day: String,
    pub updated_ts: i64,
}

#[derive(Debug, Clone)]
pub struct HoldingRow {
    pub symbol_id: String,
    pub ticker: Option<String>,
    pub name: Option<String>,
    pub exchange: Option<String>,
    pub qty: i64,
    pub avg: f64,
    pub updated_ts: i64,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|error| {
                rusqlite::Error::ToSqlConversionFailure(Box::new(error))
            })?;
        }
        let db = Connection::open(path)?;
        db.execute_batch(SCHEMA)?;
        ensure_order_columns(&db)?;
        Ok(Self { db: Arc::new(Mutex::new(db)) })
    }

    fn conn(&self) -> MutexGuard<'_, Connection> {
        self.db.lock().expect("paper database mutex poisoned")
    }

    pub fn meta_get(&self, key: &str) -> Option<Value> {
        let conn = self.conn();
        let raw: Option<String> = conn
            .query_row("SELECT v FROM meta WHERE k = ?", params![key], |row| row.get(0))
            .optional()
            .ok()?;
        raw.and_then(|text| serde_json::from_str(&text).ok())
    }

    pub fn meta_set(&self, key: &str, value: &Value) -> rusqlite::Result<()> {
        let conn = self.conn();
        let text = value.to_string();
        conn.execute(
            "INSERT INTO meta (k, v) VALUES (?, ?) ON CONFLICT(k) DO UPDATE SET v = excluded.v",
            params![key, text],
        )?;
        Ok(())
    }

    pub fn cash(&self) -> rusqlite::Result<f64> {
        let conn = self.conn();
        let value: f64 = conn.query_row(
            "SELECT COALESCE(SUM(amount), 0) AS v FROM cash_ledger",
            [],
            |row| row.get(0),
        )?;
        Ok(round2(value))
    }

    pub fn ledger(
        &self,
        kind: &str,
        amount: f64,
        reference: Option<&str>,
        note: Option<&str>,
        ts: i64,
    ) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO cash_ledger (ts, kind, ref, amount, note) VALUES (?, ?, ?, ?, ?)",
            params![ts, kind, reference, round2(amount), note],
        )?;
        Ok(())
    }

    pub fn insert_order(&self, order: &OrderRow) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO orders
             (id, ts, updated_ts, day, symbol_id, ticker, name, exchange, side, qty, type, product,
              price, trigger, status, reason, margin_est, avg_fill, charges, realized, simulated,
              source, external_order_id, latency_ms)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                order.id,
                order.ts,
                order.updated_ts,
                order.day,
                order.symbol_id,
                order.ticker,
                order.name,
                order.exchange,
                order.side,
                order.qty,
                order.order_type,
                order.product,
                order.price,
                order.trigger,
                order.status,
                order.reason,
                order.margin_est,
                order.avg_fill,
                order.charges,
                order.realized,
                if order.simulated { 1 } else { 0 },
                order.source,
                order.external_order_id,
                order.latency_ms,
            ],
        )?;
        Ok(())
    }

    pub fn set_order_status(
        &self,
        id: &str,
        status: &str,
        reason: Option<&str>,
        updated_ts: i64,
    ) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE orders SET status = ?, reason = ?, updated_ts = ? WHERE id = ?",
            params![status, reason, updated_ts, id],
        )?;
        Ok(())
    }

    pub fn set_order_fill(
        &self,
        id: &str,
        avg_fill: f64,
        charges: f64,
        realized: f64,
        updated_ts: i64,
    ) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE orders SET status = 'FILLED', avg_fill = ?, charges = ?, realized = ?,
             updated_ts = ?, reason = NULL WHERE id = ?",
            params![avg_fill, charges, realized, updated_ts, id],
        )?;
        Ok(())
    }

    pub fn set_order_price_trigger(
        &self,
        id: &str,
        price: Option<f64>,
        trigger: Option<f64>,
        updated_ts: i64,
    ) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "UPDATE orders SET price = ?, trigger = ?, updated_ts = ? WHERE id = ?",
            params![price, trigger, updated_ts, id],
        )?;
        Ok(())
    }

    pub fn order(&self, id: &str) -> rusqlite::Result<Option<OrderRow>> {
        let conn = self.conn();
        conn.query_row("SELECT * FROM orders WHERE id = ?", params![id], map_order)
            .optional()
    }

    pub fn order_by_any_id(&self, id: &str) -> rusqlite::Result<Option<OrderRow>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT * FROM orders WHERE id = ? OR external_order_id = ? ORDER BY ts DESC LIMIT 1",
            params![id, id],
            map_order,
        )
        .optional()
    }

    pub fn orders(&self, day: Option<&str>, limit: i64) -> rusqlite::Result<Vec<OrderRow>> {
        let conn = self.conn();
        let mut sql = String::from("SELECT * FROM orders");
        let mut args: Vec<SqlValue> = Vec::new();
        if let Some(day) = day {
            sql.push_str(" WHERE day = ?");
            args.push(SqlValue::Text(day.to_string()));
        }
        sql.push_str(" ORDER BY ts DESC LIMIT ?");
        args.push(SqlValue::Integer(limit));
        let mut stmt = conn.prepare(&sql)?;
        let rows = stmt.query_map(params_from_iter(args), map_order)?;
        rows.collect()
    }

    pub fn open_orders(&self, limit: i64) -> rusqlite::Result<Vec<OrderRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT * FROM orders WHERE status = 'OPEN' ORDER BY ts ASC LIMIT ?",
        )?;
        let rows = stmt.query_map(params![limit], map_order)?;
        rows.collect()
    }

    pub fn insert_trade(&self, trade: &TradeRow) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO trades
             (id, order_id, ts, day, symbol_id, ticker, exchange, side, qty, price, charges,
              product, realized, simulated, note)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
            params![
                trade.id,
                trade.order_id,
                trade.ts,
                trade.day,
                trade.symbol_id,
                trade.ticker,
                trade.exchange,
                trade.side,
                trade.qty,
                trade.price,
                trade.charges,
                trade.product,
                trade.realized,
                if trade.simulated { 1 } else { 0 },
                trade.note,
            ],
        )?;
        Ok(())
    }

    pub fn trades(&self, day: Option<&str>, limit: i64) -> rusqlite::Result<Vec<TradeRow>> {
        let conn = self.conn();
        let (sql, args): (&str, Vec<SqlValue>) = match day {
            Some(day) => (
                "SELECT * FROM trades WHERE day = ? ORDER BY ts DESC LIMIT ?",
                vec![SqlValue::Text(day.to_string()), SqlValue::Integer(limit)],
            ),
            None => (
                "SELECT * FROM trades ORDER BY ts DESC LIMIT ?",
                vec![SqlValue::Integer(limit)],
            ),
        };
        let mut stmt = conn.prepare(sql)?;
        let rows = stmt.query_map(params_from_iter(args), map_trade)?;
        rows.collect()
    }

    /// `[{day, n}]`, newest first.
    pub fn trade_days(&self, limit: i64) -> rusqlite::Result<Vec<Value>> {
        let conn = self.conn();
        let mut stmt = conn.prepare(
            "SELECT day, COUNT(*) AS n FROM trades GROUP BY day ORDER BY day DESC LIMIT ?",
        )?;
        let rows = stmt.query_map(params![limit], |row| {
            Ok(json!({
                "day": row.get::<_, String>(0)?,
                "n": row.get::<_, i64>(1)?,
            }))
        })?;
        rows.collect()
    }

    pub fn positions(&self) -> rusqlite::Result<Vec<PositionRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT * FROM positions ORDER BY opened_ts ASC")?;
        let rows = stmt.query_map([], map_position)?;
        rows.collect()
    }

    pub fn position(&self, symbol_id: &str) -> rusqlite::Result<Option<PositionRow>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT * FROM positions WHERE symbol_id = ?",
            params![symbol_id],
            map_position,
        )
        .optional()
    }

    pub fn upsert_position(&self, position: &PositionRow) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO positions (symbol_id, ticker, name, exchange, qty, avg, opened_ts, day, updated_ts)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(symbol_id) DO UPDATE SET
               ticker = excluded.ticker, name = excluded.name, exchange = excluded.exchange,
               qty = excluded.qty, avg = excluded.avg, day = excluded.day, updated_ts = excluded.updated_ts",
            params![
                position.symbol_id,
                position.ticker,
                position.name,
                position.exchange,
                position.qty,
                position.avg,
                position.opened_ts,
                position.day,
                position.updated_ts,
            ],
        )?;
        Ok(())
    }

    pub fn delete_position(&self, symbol_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM positions WHERE symbol_id = ?", params![symbol_id])?;
        Ok(())
    }

    pub fn holdings(&self) -> rusqlite::Result<Vec<HoldingRow>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT * FROM holdings ORDER BY ticker ASC")?;
        let rows = stmt.query_map([], map_holding)?;
        rows.collect()
    }

    pub fn holding(&self, symbol_id: &str) -> rusqlite::Result<Option<HoldingRow>> {
        let conn = self.conn();
        conn.query_row(
            "SELECT * FROM holdings WHERE symbol_id = ?",
            params![symbol_id],
            map_holding,
        )
        .optional()
    }

    pub fn upsert_holding(&self, holding: &HoldingRow) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute(
            "INSERT INTO holdings (symbol_id, ticker, name, exchange, qty, avg, updated_ts)
             VALUES (?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(symbol_id) DO UPDATE SET
               ticker = excluded.ticker, name = excluded.name, exchange = excluded.exchange,
               qty = excluded.qty, avg = excluded.avg, updated_ts = excluded.updated_ts",
            params![
                holding.symbol_id,
                holding.ticker,
                holding.name,
                holding.exchange,
                holding.qty,
                holding.avg,
                holding.updated_ts,
            ],
        )?;
        Ok(())
    }

    pub fn delete_holding(&self, symbol_id: &str) -> rusqlite::Result<()> {
        let conn = self.conn();
        conn.execute("DELETE FROM holdings WHERE symbol_id = ?", params![symbol_id])?;
        Ok(())
    }

    pub fn xp_today(&self, day: &str) -> rusqlite::Result<Vec<(String, i64)>> {
        let conn = self.conn();
        let mut stmt = conn.prepare("SELECT mission, xp FROM xp_events WHERE day = ?")?;
        let rows = stmt.query_map(params![day], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        rows.collect()
    }

    pub fn xp_total(&self) -> rusqlite::Result<i64> {
        let conn = self.conn();
        conn.query_row(
            "SELECT COALESCE(SUM(xp), 0) AS v FROM xp_events",
            [],
            |row| row.get(0),
        )
    }

    pub fn add_xp(
        &self,
        mission: &str,
        day: &str,
        xp: i64,
        meta: Option<&Value>,
        ts: i64,
    ) -> rusqlite::Result<bool> {
        let conn = self.conn();
        let meta_text = meta.map(|value| value.to_string());
        let changed = conn.execute(
            "INSERT OR IGNORE INTO xp_events (ts, day, mission, xp, meta) VALUES (?, ?, ?, ?, ?)",
            params![ts, day, mission, xp, meta_text],
        )?;
        Ok(changed > 0)
    }

    pub fn reset(&self) -> rusqlite::Result<()> {
        let mut conn = self.conn();
        let tx = conn.transaction()?;
        for table in ["orders", "trades", "positions", "holdings", "cash_ledger", "xp_events"] {
            tx.execute(&format!("DELETE FROM {table}"), [])?;
        }
        tx.execute("DELETE FROM meta WHERE k NOT IN ('schema')", [])?;
        tx.commit()?;
        Ok(())
    }
}

fn map_order(row: &Row<'_>) -> rusqlite::Result<OrderRow> {
    Ok(OrderRow {
        id: row.get("id")?,
        ts: row.get("ts")?,
        updated_ts: row.get("updated_ts")?,
        day: row.get("day")?,
        symbol_id: row.get("symbol_id")?,
        ticker: row.get("ticker")?,
        name: row.get("name")?,
        exchange: row.get("exchange")?,
        side: row.get("side")?,
        qty: row.get("qty")?,
        order_type: row.get("type")?,
        product: row.get("product")?,
        price: row.get("price")?,
        trigger: row.get("trigger")?,
        status: row.get("status")?,
        reason: row.get("reason")?,
        margin_est: row.get("margin_est")?,
        avg_fill: row.get("avg_fill")?,
        charges: row.get("charges")?,
        realized: row.get("realized")?,
        simulated: row.get::<_, i64>("simulated")? != 0,
        source: row
            .get::<_, Option<String>>("source")
            .ok()
            .flatten()
            .unwrap_or_else(|| "local_paper".into()),
        external_order_id: row
            .get::<_, Option<String>>("external_order_id")
            .ok()
            .flatten(),
        latency_ms: row.get::<_, Option<i64>>("latency_ms").ok().flatten(),
    })
}

fn ensure_order_columns(db: &Connection) -> rusqlite::Result<()> {
    let mut existing = Vec::new();
    let mut stmt = db.prepare("PRAGMA table_info(orders)")?;
    let cols = stmt.query_map([], |row| row.get::<_, String>(1))?;
    for col in cols {
        existing.push(col?);
    }
    drop(stmt);
    for (name, ddl) in [
        ("source", "ALTER TABLE orders ADD COLUMN source TEXT NOT NULL DEFAULT 'local_paper'"),
        ("external_order_id", "ALTER TABLE orders ADD COLUMN external_order_id TEXT"),
        ("latency_ms", "ALTER TABLE orders ADD COLUMN latency_ms INTEGER"),
    ] {
        if !existing.iter().any(|col| col == name) {
            db.execute(ddl, [])?;
        }
    }
    Ok(())
}

fn map_trade(row: &Row<'_>) -> rusqlite::Result<TradeRow> {
    Ok(TradeRow {
        id: row.get("id")?,
        order_id: row.get("order_id")?,
        ts: row.get("ts")?,
        day: row.get("day")?,
        symbol_id: row.get("symbol_id")?,
        ticker: row.get("ticker")?,
        exchange: row.get("exchange")?,
        side: row.get("side")?,
        qty: row.get("qty")?,
        price: row.get("price")?,
        charges: row.get("charges")?,
        product: row.get("product")?,
        realized: row.get("realized")?,
        simulated: row.get::<_, i64>("simulated")? != 0,
        note: row.get("note")?,
    })
}

fn map_position(row: &Row<'_>) -> rusqlite::Result<PositionRow> {
    Ok(PositionRow {
        symbol_id: row.get("symbol_id")?,
        ticker: row.get("ticker")?,
        name: row.get("name")?,
        exchange: row.get("exchange")?,
        qty: row.get("qty")?,
        avg: row.get("avg")?,
        opened_ts: row.get("opened_ts")?,
        day: row.get("day")?,
        updated_ts: row.get("updated_ts")?,
    })
}

fn map_holding(row: &Row<'_>) -> rusqlite::Result<HoldingRow> {
    Ok(HoldingRow {
        symbol_id: row.get("symbol_id")?,
        ticker: row.get("ticker")?,
        name: row.get("name")?,
        exchange: row.get("exchange")?,
        qty: row.get("qty")?,
        avg: row.get("avg")?,
        updated_ts: row.get("updated_ts")?,
    })
}
