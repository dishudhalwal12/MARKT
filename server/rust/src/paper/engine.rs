//! Paper-trading engine. Cash-equity only (NSE/BSE MIS and CNC).
//!
//! Accounting model (deliberately one-way):
//!   cash        free cash after delivery purchases and realized intraday PnL
//!   holdings    delivery quantity, valued at the last quote
//!   unrealized  open MIS PnL
//!   equity      cash + holdings value + unrealized
//!   available   cash - margin used by open MIS positions and pending orders
//!
//! MIS opens never debit cash; they consume margin. MIS closes credit realized
//! PnL. CNC buys debit cash and add a holding; CNC sells credit proceeds.
//! Every movement is also written to cash_ledger, so the balance is auditable.

use std::{
    collections::{HashMap, HashSet},
    convert::Infallible,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::Duration,
};

use axum::{
    body::{to_bytes, Body, Bytes},
    extract::Request,
    http::{header, Response, StatusCode},
};
use rand::Rng;
use serde_json::{json, Value};
use tokio::sync::{broadcast, mpsc};
use tokio_stream::wrappers::ReceiverStream;

use super::{
    charges::{compute_charges, CHARGES_VERSION},
    clock::{
        day_expired, day_key, now_ms, previous_day, round2, round_tick, session_state,
        square_off_due, time_label,
    },
    store::{HoldingRow, OrderRow, PositionRow, Store, TradeRow},
};

const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";
const LEVERAGE: f64 = 5.0;
const SLIPPAGE_BPS: f64 = 2.0;
const DEFAULT_CAPITAL: f64 = 1_000_000.0;
const STALE_QUOTE_MS: i64 = 5 * 60 * 1000;
const MAX_BODY: usize = 64 * 1024;
const LEVELS: [i64; 11] = [0, 100, 250, 500, 900, 1400, 2000, 2800, 3800, 5000, 7000];

struct MissionDef {
    id: &'static str,
    title: &'static str,
    hint: &'static str,
    target: i64,
    xp: i64,
}

const MISSIONS: [MissionDef; 5] = [
    MissionDef { id: "first_trade", title: "Place your first trade", hint: "One fill starts the day.", target: 1, xp: 20 },
    MissionDef { id: "three_trades", title: "Trade with a plan", hint: "Three fills, not thirty.", target: 3, xp: 30 },
    MissionDef { id: "green_close", title: "Close a trade in profit", hint: "Book one green trade.", target: 1, xp: 25 },
    MissionDef { id: "overtrade_guard", title: "Stay under 6 fills", hint: "Discipline pays more than volume.", target: 1, xp: 15 },
    MissionDef { id: "session_review", title: "Review your session", hint: "Open the session report once.", target: 1, xp: 10 },
];

#[derive(Clone)]
pub struct Paper {
    inner: Arc<PaperInner>,
}

struct PaperInner {
    store: Store,
    client: reqwest::Client,
    upstream: String,
    quote_cache: tokio::sync::Mutex<HashMap<String, CachedQuote>>,
    fetch_lock: tokio::sync::Mutex<()>,
    events: broadcast::Sender<String>,
    capital: f64,
    leverage: f64,
    slippage_bps: f64,
    ticking: AtomicBool,
}

#[derive(Clone, Debug)]
struct Quote {
    id: String,
    price: f64,
    at: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct ValidatedOrder {
    pub symbol_id: String,
    pub ticker: Option<String>,
    pub name: Option<String>,
    pub exchange: String,
    pub side: String,
    pub qty: i64,
    pub order_type: String,
    pub product: String,
    pub price: Option<f64>,
    pub trigger: Option<f64>,
    pub margin_est: f64,
    pub simulated: bool,
    quote: Quote,
    now: i64,
}

struct CachedQuote {
    quote: Quote,
    ts: i64,
}

#[derive(Debug)]
pub struct ApiError {
    pub status: StatusCode,
    pub body: Value,
}

impl ApiError {
    fn new(status: u16, error: &str, message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::from_u16(status).unwrap_or(StatusCode::INTERNAL_SERVER_ERROR),
            body: json!({ "error": error, "message": message.into() }),
        }
    }

    fn order_rejected(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            status: StatusCode::BAD_REQUEST,
            body: json!({ "error": "order_rejected", "message": message, "status": 400 }),
        }
    }

    fn not_found(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            status: StatusCode::NOT_FOUND,
            body: json!({ "error": "not_found", "message": message, "status": 404 }),
        }
    }

    fn conflict(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            status: StatusCode::CONFLICT,
            body: json!({ "error": "not_open", "message": message, "status": 409 }),
        }
    }

    fn invalid(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            status: StatusCode::BAD_REQUEST,
            body: json!({ "error": "invalid", "message": message, "status": 400 }),
        }
    }

    fn reset_invalid(message: impl Into<String>) -> Self {
        let message = message.into();
        Self {
            status: StatusCode::BAD_REQUEST,
            body: json!({ "error": "invalid_capital", "message": message, "status": 400 }),
        }
    }

    fn internal(message: impl Into<String>) -> Self {
        Self {
            status: StatusCode::INTERNAL_SERVER_ERROR,
            body: json!({ "error": "paper_error", "message": message.into() }),
        }
    }
}

impl From<rusqlite::Error> for ApiError {
    fn from(error: rusqlite::Error) -> Self {
        Self::internal(error.to_string())
    }
}

impl From<serde_json::Error> for ApiError {
    fn from(error: serde_json::Error) -> Self {
        Self::internal(error.to_string())
    }
}

impl Paper {
    pub async fn new(
        db_path: PathBuf,
        upstream: String,
        client: reqwest::Client,
    ) -> Result<Self, ApiError> {
        let store = Store::open(&db_path)?;
        let (events, _receiver) = broadcast::channel(64);
        let paper = Self {
            inner: Arc::new(PaperInner {
                store,
                client,
                upstream: upstream.trim_end_matches('/').to_string(),
                quote_cache: tokio::sync::Mutex::new(HashMap::new()),
                fetch_lock: tokio::sync::Mutex::new(()),
                events,
                capital: DEFAULT_CAPITAL,
                leverage: LEVERAGE,
                slippage_bps: SLIPPAGE_BPS,
                ticking: AtomicBool::new(false),
            }),
        };
        paper.initialize()?;
        Ok(paper)
    }

    fn initialize(&self) -> Result<(), ApiError> {
        if self.inner.store.meta_get("capital").is_none() {
            self.inner.store.meta_set("capital", &json!(DEFAULT_CAPITAL))?;
        }
        if self.inner.store.cash()? == 0.0
            && self.inner.store.trades(None, 1)?.is_empty()
            && self.inner.store.orders(None, 1)?.is_empty()
        {
            self.inner.store.ledger(
                "deposit",
                self.capital_now(),
                Some("account"),
                Some("Initial paper capital"),
                now_ms(),
            )?;
        }
        Ok(())
    }

    pub fn subscribe(&self) -> broadcast::Receiver<String> {
        self.inner.events.subscribe()
    }

    fn broadcast(&self, reason: &str) {
        let payload = format!(
            "event: paper\ndata: {}\n\n",
            json!({ "reason": reason, "ts": now_ms() })
        );
        let _ = self.inner.events.send(payload);
    }

    fn capital_now(&self) -> f64 {
        self.inner
            .store
            .meta_get("capital")
            .and_then(|value| value.as_f64())
            .unwrap_or(self.inner.capital)
    }

    fn slippage(&self) -> f64 {
        self.inner
            .store
            .meta_get("slippageBps")
            .and_then(|value| value.as_f64())
            .unwrap_or(self.inner.slippage_bps)
            / 10_000.0
    }

    fn practice_when_closed(&self) -> bool {
        !matches!(
            self.inner.store.meta_get("practiceWhenClosed"),
            Some(Value::Bool(false))
        )
    }

    // ------------------------------------------------------------------ quotes
    async fn fetch_quotes(&self, ids: &[String]) -> Vec<Quote> {
        let mut unique = Vec::new();
        let mut seen = HashSet::new();
        for id in ids.iter().filter(|id| !id.is_empty()) {
            if seen.insert(id.clone()) {
                unique.push(id.clone());
            }
        }

        let now = now_ms();
        let mut out = Vec::new();
        let mut missing = Vec::new();
        {
            let cache = self.inner.quote_cache.lock().await;
            for id in unique {
                match cache.get(&id) {
                    Some(hit) if now - hit.ts < 1200 => out.push(hit.quote.clone()),
                    _ => missing.push(id),
                }
            }
        }
        if missing.is_empty() {
            return out;
        }

        // Coalesce overlapping fetches, like the Node engine's inFlight map.
        let _guard = self.inner.fetch_lock.lock().await;
        let mut still_missing = Vec::new();
        {
            let cache = self.inner.quote_cache.lock().await;
            for id in missing {
                match cache.get(&id) {
                    Some(hit) if now_ms() - hit.ts < 1200 => out.push(hit.quote.clone()),
                    _ => still_missing.push(id),
                }
            }
        }
        if still_missing.is_empty() {
            return out;
        }

        if let Some(rows) = self.fetch_upstream(&still_missing).await {
            let mut cache = self.inner.quote_cache.lock().await;
            let ts = now_ms();
            for quote in &rows {
                cache.insert(quote.id.clone(), CachedQuote { quote: quote.clone(), ts });
            }
            for quote in rows {
                if !out.iter().any(|existing| existing.id == quote.id) {
                    out.push(quote);
                }
            }
        }
        out
    }

    async fn fetch_upstream(&self, ids: &[String]) -> Option<Vec<Quote>> {
        let response = self
            .inner
            .client
            .get(format!("{}/api/charts/quotes", self.inner.upstream))
            .query(&[("ids", ids.join(","))])
            .header(header::USER_AGENT, UA)
            .header(header::ACCEPT, "application/json")
            .header(header::ACCEPT_LANGUAGE, "en-IN,en;q=0.9")
            .header(header::REFERER, format!("{}/", self.inner.upstream))
            .timeout(Duration::from_secs(6))
            .send()
            .await
            .ok()?;
        if !response.status().is_success() {
            return Some(Vec::new());
        }
        let body: Value = response.json().await.ok()?;
        let rows = body.get("quotes")?.as_array()?;
        let mut out = Vec::new();
        for row in rows {
            let Some(id) = row.get("id").and_then(Value::as_str) else { continue };
            let Some(price) = as_number(row.get("price")) else { continue };
            if id.is_empty() || !price.is_finite() {
                continue;
            }
            out.push(Quote {
                id: id.to_string(),
                price,
                at: as_number(row.get("at")).map(|value| value as i64),
            });
        }
        Some(out)
    }

    async fn quote(&self, id: &str, fresh: bool) -> Option<Quote> {
        if fresh {
            self.inner.quote_cache.lock().await.remove(id);
        }
        self.fetch_quotes(&[id.to_string()])
            .await
            .into_iter()
            .find(|quote| quote.id == id)
    }

    // ------------------------------------------------------------------ snapshot
    pub async fn snapshot(&self) -> Result<Value, ApiError> {
        let now = now_ms();
        let account = self.compute_account(now).await?;
        let day = day_key(now);

        let mut orders = self.inner.store.orders(Some(&day), 100)?;
        for order in self.inner.store.open_orders(200)? {
            if !orders.iter().any(|existing| existing.id == order.id) {
                orders.push(order);
            }
        }
        orders.sort_by(|a, b| b.ts.cmp(&a.ts));

        let trades = self.inner.store.trades(Some(&day), 200)?;
        let session = session_state(now);
        let mut xp = self.level_info(self.inner.store.xp_total()?);
        if let Value::Object(ref mut map) = xp {
            map.insert("badges".into(), self.badges()?);
            map.insert("streak".into(), self.streak_info()?);
        }

        Ok(json!({
            "ts": now,
            "market": {
                "open": session.open,
                "phase": session.phase,
                "label": session.label,
                "ist": time_label(now),
                "day": day,
            },
            "settings": {
                "capital": self.capital_now(),
                "leverage": self.inner.leverage,
                "slippageBps": self
                    .inner
                    .store
                    .meta_get("slippageBps")
                    .and_then(|value| value.as_f64())
                    .unwrap_or(self.inner.slippage_bps),
                "practiceWhenClosed": self.practice_when_closed(),
                "chargesVersion": CHARGES_VERSION,
                "tradable": "NSE/BSE cash equity · MIS + CNC",
            },
            "account": account,
            "orders": orders.iter().map(OrderRow::to_json).collect::<Vec<_>>(),
            "trades": trades.iter().map(TradeRow::to_json).collect::<Vec<_>>(),
            "missions": self.missions_today()?.iter().map(|mission| mission.to_json()).collect::<Vec<_>>(),
            "xp": xp,
        }))
    }

    async fn compute_account(&self, now: i64) -> Result<Value, ApiError> {
        let positions = self.inner.store.positions()?;
        let holdings = self.inner.store.holdings()?;

        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        for id in positions
            .iter()
            .map(|position| position.symbol_id.clone())
            .chain(holdings.iter().map(|holding| holding.symbol_id.clone()))
        {
            if seen.insert(id.clone()) {
                ids.push(id);
            }
        }
        let rows = if ids.is_empty() {
            Vec::new()
        } else {
            self.fetch_quotes(&ids).await
        };
        let quotes: HashMap<String, Quote> = rows
            .into_iter()
            .map(|quote| (quote.id.clone(), quote))
            .collect();

        let mut holdings_value = 0.0;
        let mut unrealized = 0.0;
        let mut position_margin = 0.0;

        let mut positions_json = Vec::with_capacity(positions.len());
        for position in &positions {
            let ltp = quotes
                .get(&position.symbol_id)
                .map(|quote| quote.price)
                .unwrap_or(position.avg);
            let pnl = round2((ltp - position.avg) * position.qty as f64);
            unrealized += pnl;
            let margin = round2(position.qty.abs() as f64 * ltp / self.inner.leverage);
            position_margin += margin;
            positions_json.push(json!({
                "symbol_id": position.symbol_id,
                "ticker": position.ticker,
                "name": position.name,
                "exchange": position.exchange,
                "qty": position.qty,
                "avg": position.avg,
                "opened_ts": position.opened_ts,
                "day": position.day,
                "updated_ts": position.updated_ts,
                "ltp": round2(ltp),
                "unrealized": pnl,
                "margin": margin,
            }));
        }

        let mut holdings_json = Vec::with_capacity(holdings.len());
        for holding in &holdings {
            let ltp = quotes
                .get(&holding.symbol_id)
                .map(|quote| quote.price)
                .unwrap_or(holding.avg);
            let value = round2(ltp * holding.qty as f64);
            holdings_value += value;
            holdings_json.push(json!({
                "symbol_id": holding.symbol_id,
                "ticker": holding.ticker,
                "name": holding.name,
                "exchange": holding.exchange,
                "qty": holding.qty,
                "avg": holding.avg,
                "updated_ts": holding.updated_ts,
                "ltp": round2(ltp),
                "value": value,
                "unrealized": round2((ltp - holding.avg) * holding.qty as f64),
            }));
        }

        let cash = self.inner.store.cash()?;
        let pending = self.inner.store.open_orders(200)?;
        let pending_margin = round2(pending.iter().map(|order| order.margin_est).sum());
        let equity = round2(cash + holdings_value + unrealized);
        let start = self.day_start(equity, now)?;
        let capital = self.capital_now();
        let margin_used = round2(pending_margin + position_margin);
        let day = day_key(now);
        let trades = self.inner.store.trades(Some(&day), 1000)?;
        let realized_today = round2(trades.iter().map(|trade| trade.realized).sum());
        let charges_today = round2(trades.iter().map(|trade| trade.charges).sum());

        Ok(json!({
            "cash": cash,
            "holdingsValue": round2(holdings_value),
            "unrealized": round2(unrealized),
            "equity": equity,
            "marginUsed": margin_used,
            "pendingMargin": pending_margin,
            "positionMargin": round2(position_margin),
            "available": round2(cash - margin_used),
            "dayPnl": round2(equity - start),
            "totalPnl": round2(equity - capital),
            "startEquity": start,
            "capital": capital,
            "realizedToday": realized_today,
            "chargesToday": charges_today,
            "marginRule": format!("{}x MIS · 1x CNC", self.inner.leverage),
            "positions": positions_json,
            "holdings": holdings_json,
            "pending": pending.iter().map(OrderRow::to_json).collect::<Vec<_>>(),
        }))
    }

    fn day_start(&self, equity: f64, now: i64) -> Result<f64, ApiError> {
        let day = day_key(now);
        if let Some(Value::Object(value)) = self.inner.store.meta_get("equity_start") {
            if value.get("day").and_then(Value::as_str) == Some(day.as_str()) {
                if let Some(stored) = value.get("value").and_then(Value::as_f64) {
                    return Ok(round2(stored));
                }
            }
        }
        self.inner
            .store
            .meta_set("equity_start", &json!({ "day": day, "value": round2(equity) }))?;
        Ok(round2(equity))
    }

    fn missions_today(&self) -> Result<Vec<MissionProgress>, ApiError> {
        let now = now_ms();
        let day = day_key(now);
        let trades = self.inner.store.trades(Some(&day), 500)?;
        let filled = trades.len() as i64;
        let awarded: HashSet<String> = self
            .inner
            .store
            .xp_today(&day)?
            .into_iter()
            .map(|(mission, _)| mission)
            .collect();

        let progress = |id: &str| -> i64 {
            match id {
                "first_trade" => i64::from(filled > 0),
                "three_trades" => filled.min(3),
                "green_close" => i64::from(trades.iter().any(|trade| trade.realized > 0.0)),
                "overtrade_guard" => i64::from(filled > 0 && filled <= 6),
                "session_review" => i64::from(
                    self.inner
                        .store
                        .meta_get("review_day")
                        .and_then(|value| value.as_str().map(str::to_string))
                        .as_deref()
                        == Some(day.as_str()),
                ),
                _ => 0,
            }
        };

        Ok(MISSIONS
            .iter()
            .map(|mission| MissionProgress {
                id: mission.id,
                title: mission.title,
                hint: mission.hint,
                target: mission.target,
                xp: mission.xp,
                progress: progress(mission.id),
                done: awarded.contains(mission.id),
            })
            .collect())
    }

    fn award_missions(&self) -> Result<bool, ApiError> {
        let now = now_ms();
        let day = day_key(now);
        let mut changed = false;
        for mission in self.missions_today()? {
            if mission.progress >= mission.target && !mission.done {
                if self.inner.store.add_xp(
                    mission.id,
                    &day,
                    mission.xp,
                    Some(&json!({ "title": mission.title })),
                    now,
                )? {
                    changed = true;
                }
            }
        }
        Ok(changed)
    }

    fn streak_info(&self) -> Result<Value, ApiError> {
        let days: Vec<String> = self
            .inner
            .store
            .trade_days(90)?
            .into_iter()
            .filter_map(|row| row.get("day").and_then(Value::as_str).map(str::to_string))
            .collect();
        if days.is_empty() {
            return Ok(json!({ "streak": 0, "best": 0, "days": days }));
        }

        let today = day_key(now_ms());
        let yesterday = day_key(now_ms() - 86_400_000);
        let mut streak = 0;
        if days[0] == today || days[0] == yesterday {
            streak = 1;
            let mut cursor = days[0].clone();
            for day in days.iter().skip(1) {
                let Some(expected) = previous_day(&cursor) else { break };
                if *day == expected {
                    streak += 1;
                    cursor = day.clone();
                } else {
                    break;
                }
            }
        }

        let mut best = 1;
        let mut run = 1;
        for index in 1..days.len() {
            if previous_day(&days[index - 1]).as_deref() == Some(days[index].as_str()) {
                run += 1;
                best = best.max(run);
            } else {
                run = 1;
            }
        }

        Ok(json!({ "streak": streak, "best": best, "days": days }))
    }

    fn badges(&self) -> Result<Value, ApiError> {
        let trades = self.inner.store.trades(None, 5000)?;
        let total = trades.len() as i64;
        let realized = round2(trades.iter().map(|trade| trade.realized).sum());
        let green_days: HashSet<&str> = trades
            .iter()
            .filter(|trade| trade.realized > 0.0)
            .map(|trade| trade.day.as_str())
            .collect();
        let best = self
            .streak_info()?
            .get("best")
            .and_then(Value::as_i64)
            .unwrap_or(0);

        Ok(json!({
            "first_trade": total > 0,
            "ten_trades": total >= 10,
            "green_day": !green_days.is_empty(),
            "three_day_streak": best >= 3,
            "profit_10k": realized >= 10_000.0,
            "realized_total": realized,
            "total_trades": total,
        }))
    }

    fn level_info(&self, xp: i64) -> Value {
        let mut level = 1usize;
        for (index, threshold) in LEVELS.iter().enumerate() {
            if xp >= *threshold {
                level = index + 1;
            }
        }
        let base = LEVELS.get(level - 1).copied().unwrap_or(0);
        let next = LEVELS.get(level).copied();
        let pct = match next {
            Some(next) => {
                (((xp - base) as f64 / (next - base) as f64) * 100.0).round() as i64
            }
            None => 100,
        };
        json!({ "level": level, "xp": xp, "base": base, "next": next, "pct": pct })
    }

    pub fn order_by_any_id(&self, id: &str) -> Result<Option<OrderRow>, ApiError> {
        Ok(self.inner.store.order_by_any_id(id)?)
    }

    pub async fn precheck_order(&self, input: &Value) -> Result<ValidatedOrder, ApiError> {
        self.validate_order(input).await
    }

    pub async fn record_external_order(
        &self,
        validated: ValidatedOrder,
        source: &str,
        external_order_id: Option<String>,
        latency_ms: Option<i64>,
    ) -> Result<Value, ApiError> {
        self.execute_validated_order(validated, source, external_order_id, latency_ms)
            .await
    }

    // ------------------------------------------------------------------ orders
    pub async fn place_order(&self, input: &Value) -> Result<Value, ApiError> {
        let validated = self.validate_order(input).await?;
        self.execute_validated_order(validated, "local_paper", None, None)
            .await
    }

    async fn validate_order(&self, input: &Value) -> Result<ValidatedOrder, ApiError> {
        let Some((exchange, _key)) = symbol_info(input.get("symbolId").and_then(Value::as_str).unwrap_or(""))
        else {
            return Err(ApiError::order_rejected(
                "Paper trading supports NSE/BSE cash equity only (MIS/CNC). Indices and F&O are not tradable in v1.",
            ));
        };

        let side = upper(input.get("side"));
        let product = upper(input.get("product"));
        let order_type = upper(input.get("type"));

        if side != "BUY" && side != "SELL" {
            return Err(ApiError::order_rejected("side must be BUY or SELL"));
        }
        if product != "MIS" && product != "CNC" {
            return Err(ApiError::order_rejected("product must be MIS or CNC"));
        }
        if !matches!(order_type.as_str(), "MARKET" | "LIMIT" | "SL" | "SL-M") {
            return Err(ApiError::order_rejected("type must be MARKET, LIMIT, SL or SL-M"));
        }

        let Some(qty_value) = as_number(input.get("qty")) else {
            return Err(ApiError::order_rejected("qty must be a whole number between 1 and 100000"));
        };
        if qty_value.fract() != 0.0 || qty_value < 1.0 || qty_value > 100_000.0 {
            return Err(ApiError::order_rejected("qty must be a whole number between 1 and 100000"));
        }
        let qty = qty_value as i64;

        let price = as_number(input.get("price"))
            .filter(|value| *value > 0.0)
            .and_then(|value| round_tick(value, 0.05));
        let trigger = as_number(input.get("trigger"))
            .filter(|value| *value > 0.0)
            .and_then(|value| round_tick(value, 0.05));
        if order_type == "LIMIT" && price.is_none() {
            return Err(ApiError::order_rejected("limit orders need a price"));
        }
        if (order_type == "SL" || order_type == "SL-M") && trigger.is_none() {
            return Err(ApiError::order_rejected("stop orders need a trigger"));
        }
        if order_type == "SL" && price.is_none() {
            return Err(ApiError::order_rejected("SL orders need a limit price"));
        }

        let symbol_id = input
            .get("symbolId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let quote = self.quote(&symbol_id, true).await;
        let Some(quote) = quote else {
            return Err(ApiError::order_rejected("No live quote for this symbol yet."));
        };
        if quote.price <= 0.0 {
            return Err(ApiError::order_rejected("No live quote for this symbol yet."));
        }

        let now = now_ms();
        let session = session_state(now);
        let simulated = !session.open;
        if simulated && !self.practice_when_closed() {
            return Err(ApiError::order_rejected(
                "Market is closed. Enable after-hours practice to fill at the last price.",
            ));
        }
        if !simulated
            && quote
                .at
                .map(|at| now - at > STALE_QUOTE_MS)
                .unwrap_or(false)
        {
            return Err(ApiError::order_rejected(
                "Quote is stale; refusing to simulate a fill on old data.",
            ));
        }
        if product == "MIS" && square_off_due(now) {
            return Err(ApiError::order_rejected(
                "MIS square-off window (15:15–15:30 IST). Use CNC or wait for tomorrow.",
            ));
        }

        let reference = if order_type == "MARKET" {
            quote.price
        } else {
            price.or(trigger).unwrap_or(quote.price)
        };
        let notional = round2(reference * qty as f64);
        let charges_est = charge_total(&side, &product, notional, &exchange);
        let margin_est = if product == "MIS" {
            round2(notional / self.inner.leverage + charges_est)
        } else if side == "BUY" {
            round2(notional + charges_est)
        } else {
            0.0
        };

        let account = self.compute_account(now).await?;
        if product == "CNC" && side == "SELL" {
            let held = self
                .inner
                .store
                .holding(&symbol_id)?
                .map(|holding| holding.qty)
                .unwrap_or(0);
            let reserved: i64 = self
                .inner
                .store
                .open_orders(200)?
                .into_iter()
                .filter(|order| {
                    order.symbol_id == symbol_id
                        && order.product == "CNC"
                        && order.side == "SELL"
                })
                .map(|order| order.qty)
                .sum();
            if held - reserved < qty {
                return Err(ApiError::order_rejected(format!(
                    "You hold {held} share(s) of this symbol; delivery sells need existing holdings."
                )));
            }
        } else if account.get("available").and_then(Value::as_f64).unwrap_or(0.0) + 1e-6
            < margin_est
        {
            let available = account.get("available").and_then(Value::as_f64).unwrap_or(0.0);
            return Err(ApiError::order_rejected(format!(
                "Insufficient funds: need ₹{}, available ₹{}.",
                inr(margin_est),
                inr(available)
            )));
        }

        Ok(ValidatedOrder {
            symbol_id,
            ticker: input.get("ticker").and_then(Value::as_str).map(str::to_string),
            name: input.get("name").and_then(Value::as_str).map(str::to_string),
            exchange,
            side,
            qty,
            order_type,
            product,
            price,
            trigger,
            margin_est,
            simulated,
            quote,
            now,
        })
    }

    async fn execute_validated_order(
        &self,
        validated: ValidatedOrder,
        source: &str,
        external_order_id: Option<String>,
        latency_ms: Option<i64>,
    ) -> Result<Value, ApiError> {
        let order = OrderRow {
            id: uid("ord"),
            ts: validated.now,
            updated_ts: validated.now,
            day: day_key(validated.now),
            symbol_id: validated.symbol_id,
            ticker: validated.ticker,
            name: validated.name,
            exchange: Some(validated.exchange),
            side: validated.side,
            qty: validated.qty,
            order_type: validated.order_type.clone(),
            product: validated.product,
            price: validated.price,
            trigger: validated.trigger,
            status: "OPEN".into(),
            reason: None,
            margin_est: validated.margin_est,
            avg_fill: None,
            charges: 0.0,
            realized: 0.0,
            simulated: validated.simulated,
            source: source.to_string(),
            external_order_id,
            latency_ms,
        };
        self.inner.store.insert_order(&order)?;

        if validated.order_type == "MARKET" {
            if !self.fill_order(&order, Some(&validated.quote), validated.now).await? {
                self.inner.store.set_order_status(
                    &order.id,
                    "REJECTED",
                    Some("No fill available"),
                    validated.now,
                )?;
            }
        } else {
            self.try_fill(&order.id, validated.now).await?;
        }

        self.broadcast("order");
        let saved = self
            .inner
            .store
            .order(&order.id)?
            .ok_or_else(|| ApiError::internal("order disappeared"))?;
        Ok(json!({ "order": saved.to_json(), "paper": self.snapshot().await? }))
    }

    async fn fill_order(
        &self,
        order: &OrderRow,
        quote: Option<&Quote>,
        now: i64,
    ) -> Result<bool, ApiError> {
        if order.status != "OPEN" {
            return Ok(false);
        }
        let Some(quote) = quote else { return Ok(false) };
        if !quote.price.is_finite() {
            return Ok(false);
        }
        let Some(fill) = order_fill_price(order, quote, self.slippage()) else {
            return Ok(false);
        };
        let Some(price) = round_tick(fill, 0.05) else {
            return Ok(false);
        };

        let notional = round2(price * order.qty as f64);
        let exchange = order.exchange.as_deref().unwrap_or("NSE");
        let charges = charge_total(&order.side, &order.product, notional, exchange);
        let mut realized = 0.0;

        if order.product == "CNC" && order.side == "BUY" {
            let account = self.compute_account(now).await?;
            let required = round2(notional + charges);
            let available = account.get("available").and_then(Value::as_f64).unwrap_or(0.0);
            if available + order.margin_est + 1e-6 < required {
                return Ok(false);
            }
            self.inner.store.ledger(
                "trade",
                -notional,
                Some(&order.id),
                Some(&format!(
                    "CNC buy {} {} @ {}",
                    order.qty,
                    order.ticker.as_deref().unwrap_or(""),
                    price
                )),
                now,
            )?;
            self.inner.store.ledger(
                "charge",
                -charges,
                Some(&order.id),
                Some("charges"),
                now,
            )?;
            let existing = self.inner.store.holding(&order.symbol_id)?;
            let old_qty = existing.as_ref().map(|holding| holding.qty).unwrap_or(0);
            let old_avg = existing.as_ref().map(|holding| holding.avg).unwrap_or(0.0);
            let avg = if old_qty > 0 {
                (old_avg * old_qty as f64 + price * order.qty as f64)
                    / (old_qty + order.qty) as f64
            } else {
                price
            };
            self.inner.store.upsert_holding(&HoldingRow {
                symbol_id: order.symbol_id.clone(),
                ticker: order.ticker.clone(),
                name: order.name.clone(),
                exchange: order.exchange.clone(),
                qty: old_qty + order.qty,
                avg: round2(avg),
                updated_ts: now,
            })?;
        } else if order.product == "CNC" && order.side == "SELL" {
            let Some(holding) = self.inner.store.holding(&order.symbol_id)? else {
                return Ok(false);
            };
            if holding.qty < order.qty {
                return Ok(false);
            }
            realized = round2((price - holding.avg) * order.qty as f64);
            self.inner.store.ledger(
                "trade",
                notional,
                Some(&order.id),
                Some(&format!(
                    "CNC sell {} {} @ {}",
                    order.qty,
                    order.ticker.as_deref().unwrap_or(""),
                    price
                )),
                now,
            )?;
            self.inner.store.ledger(
                "charge",
                -charges,
                Some(&order.id),
                Some("charges"),
                now,
            )?;
            let left = holding.qty - order.qty;
            if left > 0 {
                self.inner.store.upsert_holding(&HoldingRow {
                    qty: left,
                    updated_ts: now,
                    ..holding
                })?;
            } else {
                self.inner.store.delete_holding(&order.symbol_id)?;
            }
        } else {
            let position = self.inner.store.position(&order.symbol_id)?;
            let next = apply_position_fill(position.as_ref(), &order.side, order.qty, price);
            realized = next.realized;
            if realized != 0.0 {
                self.inner.store.ledger(
                    "realized",
                    realized,
                    Some(&order.id),
                    Some(&format!(
                        "MIS {} {} {} @ {}",
                        order.side,
                        order.qty,
                        order.ticker.as_deref().unwrap_or(""),
                        price
                    )),
                    now,
                )?;
            }
            self.inner.store.ledger(
                "charge",
                -charges,
                Some(&order.id),
                Some("charges"),
                now,
            )?;
            if next.qty == 0 {
                self.inner.store.delete_position(&order.symbol_id)?;
            } else {
                self.inner.store.upsert_position(&PositionRow {
                    symbol_id: order.symbol_id.clone(),
                    ticker: order.ticker.clone(),
                    name: order.name.clone(),
                    exchange: order.exchange.clone(),
                    qty: next.qty,
                    avg: next.avg,
                    opened_ts: if next.opened {
                        now
                    } else {
                        position.as_ref().map(|value| value.opened_ts).unwrap_or(now)
                    },
                    day: day_key(now),
                    updated_ts: now,
                })?;
            }
        }

        self.inner.store.insert_trade(&TradeRow {
            id: uid("trd"),
            order_id: order.id.clone(),
            ts: now,
            day: day_key(now),
            symbol_id: order.symbol_id.clone(),
            ticker: order.ticker.clone(),
            exchange: order.exchange.clone(),
            side: order.side.clone(),
            qty: order.qty,
            price,
            charges,
            product: order.product.clone(),
            realized,
            simulated: order.simulated,
            note: None,
        })?;
        self.inner
            .store
            .set_order_fill(&order.id, price, charges, realized, now)?;
        self.award_missions()?;
        self.broadcast("fill");
        Ok(true)
    }

    async fn try_fill(&self, order_id: &str, now: i64) -> Result<bool, ApiError> {
        let Some(order) = self.inner.store.order(order_id)? else {
            return Ok(false);
        };
        if order.status != "OPEN" {
            return Ok(false);
        }
        let quote = self.quote(&order.symbol_id, false).await;
        self.fill_order(&order, quote.as_ref(), now).await
    }

    pub async fn cancel_order(&self, id: &str) -> Result<Value, ApiError> {
        let Some(order) = self.inner.store.order(id)? else {
            return Err(ApiError::not_found("Order not found"));
        };
        if order.status != "OPEN" {
            return Err(ApiError::conflict(format!("Order is {}", order.status)));
        }
        self.inner
            .store
            .set_order_status(id, "CANCELLED", Some("Cancelled by user"), now_ms())?;
        self.broadcast("order");
        let saved = self
            .inner
            .store
            .order(id)?
            .ok_or_else(|| ApiError::internal("order disappeared"))?;
        Ok(json!({ "order": saved.to_json(), "paper": self.snapshot().await? }))
    }

    pub async fn modify_order(&self, id: &str, patch: &Value) -> Result<Value, ApiError> {
        let Some(order) = self.inner.store.order(id)? else {
            return Err(ApiError::not_found("Order not found"));
        };
        if order.status != "OPEN" {
            return Err(ApiError::conflict(format!("Order is {}", order.status)));
        }
        let price = as_number(patch.get("price"))
            .filter(|value| *value > 0.0)
            .and_then(|value| round_tick(value, 0.05))
            .or(order.price);
        let trigger = as_number(patch.get("trigger"))
            .filter(|value| *value > 0.0)
            .and_then(|value| round_tick(value, 0.05))
            .or(order.trigger);
        if order.order_type == "LIMIT" && price.is_none() {
            return Err(ApiError::invalid("limit orders need a price"));
        }
        if (order.order_type == "SL" || order.order_type == "SL-M") && trigger.is_none() {
            return Err(ApiError::invalid("stop orders need a trigger"));
        }
        let now = now_ms();
        self.inner
            .store
            .set_order_price_trigger(id, price, trigger, now)?;
        self.try_fill(id, now).await?;
        self.broadcast("order");
        let saved = self
            .inner
            .store
            .order(id)?
            .ok_or_else(|| ApiError::internal("order disappeared"))?;
        Ok(json!({ "order": saved.to_json(), "paper": self.snapshot().await? }))
    }

    // ------------------------------------------------------------------ sessions
    async fn square_off(&self, reason: &str, now: i64) -> Result<usize, ApiError> {
        let day = day_key(now);
        self.inner.store.meta_set("squareoff_day", &json!(day))?;

        for order in self.inner.store.open_orders(200)? {
            if order.product == "MIS" {
                self.inner.store.set_order_status(
                    &order.id,
                    "CANCELLED",
                    Some("MIS square-off"),
                    now,
                )?;
            }
        }

        let mut closed = 0;
        for position in self.inner.store.positions()? {
            let Some(quote) = self.quote(&position.symbol_id, true).await else {
                continue;
            };
            if !quote.price.is_finite() {
                continue;
            }
            let side = if position.qty > 0 { "SELL" } else { "BUY" };
            let Some(price) = round_tick(
                quote.price
                    * if side == "BUY" {
                        1.0 + self.slippage()
                    } else {
                        1.0 - self.slippage()
                    },
                0.05,
            ) else {
                continue;
            };
            let qty = position.qty.abs();
            let notional = round2(price * qty as f64);
            let exchange = position.exchange.as_deref().unwrap_or("NSE");
            let charges = charge_total(side, "MIS", notional, exchange);
            let realized = round2((price - position.avg) * position.qty as f64);
            if realized != 0.0 {
                self.inner.store.ledger(
                    "realized",
                    realized,
                    Some("squareoff"),
                    Some(&format!(
                        "{reason}: {}",
                        position
                            .ticker
                            .as_deref()
                            .unwrap_or(position.symbol_id.as_str())
                    )),
                    now,
                )?;
            }
            self.inner.store.ledger(
                "charge",
                -charges,
                Some("squareoff"),
                Some("square-off charges"),
                now,
            )?;
            self.inner.store.insert_trade(&TradeRow {
                id: uid("trd"),
                order_id: "squareoff".into(),
                ts: now,
                day: day_key(now),
                symbol_id: position.symbol_id.clone(),
                ticker: position.ticker.clone(),
                exchange: position.exchange.clone(),
                side: side.into(),
                qty,
                price,
                charges,
                product: "MIS".into(),
                realized,
                simulated: true,
                note: Some(reason.to_string()),
            })?;
            self.inner.store.delete_position(&position.symbol_id)?;
            closed += 1;
        }
        if closed > 0 {
            self.award_missions()?;
            self.broadcast("squareoff");
        }
        Ok(closed)
    }

    pub async fn tick(&self) {
        if self.inner.ticking.swap(true, Ordering::SeqCst) {
            return;
        }
        if let Err(error) = self.tick_inner().await {
            eprintln!("paper tick: {}", error.body);
        }
        self.inner.ticking.store(false, Ordering::SeqCst);
    }

    async fn tick_inner(&self) -> Result<(), ApiError> {
        let now = now_ms();
        let today = day_key(now);
        let mut changed = false;

        for position in self.inner.store.positions()? {
            if position.day != today {
                self.square_off("Overnight MIS position squared at start", now)
                    .await?;
                changed = true;
                break;
            }
        }

        for order in self.inner.store.open_orders(200)? {
            if !order.simulated && (order.day != today || day_expired(now)) {
                self.inner.store.set_order_status(
                    &order.id,
                    "EXPIRED",
                    Some("Day order expired"),
                    now,
                )?;
                changed = true;
            }
        }

        if square_off_due(now)
            && self
                .inner
                .store
                .meta_get("squareoff_day")
                .and_then(|value| value.as_str().map(str::to_string))
                .as_deref()
                != Some(today.as_str())
        {
            self.square_off("Auto square-off at 15:15 IST", now).await?;
            changed = true;
        }

        let open = self.inner.store.open_orders(200)?;
        if !open.is_empty() {
            let ids: Vec<String> = open.iter().map(|order| order.symbol_id.clone()).collect();
            self.fetch_quotes(&ids).await;
            for order in open {
                if self.try_fill(&order.id, now).await? {
                    changed = true;
                }
            }
        }

        if self.award_missions()? {
            changed = true;
        }
        if changed {
            self.broadcast("tick");
        }
        Ok(())
    }

    pub async fn reset(&self, new_capital: Option<f64>) -> Result<Value, ApiError> {
        let Some(capital) = new_capital else {
            return Err(ApiError::reset_invalid(
                "Capital must be between ₹10,000 and ₹10,00,00,000.",
            ));
        };
        if !capital.is_finite() || !(10_000.0..=100_000_000.0).contains(&capital) {
            return Err(ApiError::reset_invalid(
                "Capital must be between ₹10,000 and ₹10,00,00,000.",
            ));
        }
        let now = now_ms();
        self.inner.store.reset()?;
        self.inner
            .store
            .meta_set("capital", &json!(round2(capital)))?;
        self.inner
            .store
            .meta_set("practiceWhenClosed", &json!(true))?;
        self.inner.store.ledger(
            "deposit",
            round2(capital),
            Some("reset"),
            Some("Paper account reset"),
            now,
        )?;
        self.broadcast("reset");
        Ok(json!({ "paper": self.snapshot().await? }))
    }

    pub async fn session_report(&self) -> Result<Value, ApiError> {
        let now = now_ms();
        let day = day_key(now);
        let trades = self.inner.store.trades(Some(&day), 500)?;
        let orders = self.inner.store.orders(Some(&day), 500)?;
        let realized = round2(trades.iter().map(|trade| trade.realized).sum());
        let charges = round2(trades.iter().map(|trade| trade.charges).sum());
        let wins = trades.iter().filter(|trade| trade.realized > 0.0).count();
        let losses = trades.iter().filter(|trade| trade.realized < 0.0).count();
        let win_rate = if trades.is_empty() {
            0
        } else {
            ((wins as f64 / trades.len() as f64) * 100.0).round() as i64
        };
        let best = trades
            .iter()
            .reduce(|best, trade| if trade.realized > best.realized { trade } else { best });
        let worst = trades
            .iter()
            .reduce(|worst, trade| if trade.realized < worst.realized { trade } else { worst });

        self.inner.store.meta_set("review_day", &json!(day))?;
        self.award_missions()?;

        Ok(json!({
            "report": {
                "day": day,
                "fills": trades.len(),
                "orders": orders.len(),
                "realized": realized,
                "charges": charges,
                "wins": wins,
                "losses": losses,
                "winRate": win_rate,
                "best": best.map(|trade| json!({ "ticker": trade.ticker, "realized": trade.realized })),
                "worst": worst.map(|trade| json!({ "ticker": trade.ticker, "realized": trade.realized })),
                "overtraded": trades.len() > 6,
                "note": "Simulated results. Charges are approximate; fills use last traded price plus configured slippage.",
            }
        }))
    }

    // ------------------------------------------------------------------ HTTP
    pub async fn handle(&self, req: Request) -> Response<Body> {
        let method = req.method().clone();
        let path = req.uri().path().to_string();
        let query = req.uri().query().unwrap_or("").to_string();

        match (method.as_str(), path.as_str()) {
            ("GET", "/api/paper/stream") => self.stream_response().await,
            ("GET", "/api/paper/bootstrap") | ("GET", "/api/paper/account") => {
                respond(self.snapshot().await)
            }
            ("POST", "/api/paper/orders") => match read_body(req).await {
                Ok(body) => respond(self.place_order(&body).await),
                Err(error) => respond(Err(error)),
            },
            ("DELETE", path) if path.starts_with("/api/paper/orders/") => {
                match order_id(path) {
                    Some(id) => respond(self.cancel_order(&id).await),
                    None => respond(Err(ApiError::not_found("Unknown paper endpoint"))),
                }
            }
            ("PATCH", path) | ("PUT", path) if path.starts_with("/api/paper/orders/") => {
                match order_id(path) {
                    Some(id) => match read_body(req).await {
                        Ok(body) => respond(self.modify_order(&id, &body).await),
                        Err(error) => respond(Err(error)),
                    },
                    None => respond(Err(ApiError::not_found("Unknown paper endpoint"))),
                }
            }
            ("POST", "/api/paper/reset") => match read_body(req).await {
                Ok(body) => {
                    let capital = body
                        .get("capital")
                        .or_else(|| body.get("value"))
                        .and_then(|value| as_number(Some(value)));
                    respond(self.reset(capital).await)
                }
                Err(error) => respond(Err(error)),
            },
            ("GET", "/api/paper/session") => respond(self.session_report().await),
            ("GET", "/api/paper/charges") => {
                let params: HashMap<String, String> =
                    url::form_urlencoded::parse(query.as_bytes())
                        .into_owned()
                        .collect();
                let side = params.get("side").cloned().unwrap_or_else(|| "BUY".into());
                let product = params
                    .get("product")
                    .cloned()
                    .unwrap_or_else(|| "MIS".into());
                let notional = params
                    .get("notional")
                    .and_then(|value| value.parse::<f64>().ok())
                    .filter(|value| value.is_finite() && *value != 0.0)
                    .unwrap_or(100_000.0);
                let exchange = params
                    .get("exchange")
                    .cloned()
                    .unwrap_or_else(|| "NSE".into());
                respond(Ok(json!({
                    "side": side,
                    "product": product,
                    "notional": notional,
                    "charges": compute_charges(&side, &product, notional, &exchange),
                })))
            }
            ("POST", "/api/paper/tick") => {
                self.tick().await;
                respond(self.snapshot().await)
            }
            _ => json_response(
                StatusCode::NOT_FOUND,
                json!({ "error": "not_found", "message": "Unknown paper endpoint" }),
            ),
        }
    }

    async fn stream_response(&self) -> Response<Body> {
        let mut events = self.subscribe();
        let snapshot = match self.snapshot().await {
            Ok(snapshot) => snapshot,
            Err(error) => return json_response(error.status, error.body),
        };

        let (tx, rx) = mpsc::channel::<Result<Bytes, Infallible>>(32);
        let hello = format!("event: hello\ndata: {snapshot}\n\n");
        tokio::spawn(async move {
            if tx.send(Ok(Bytes::from(hello))).await.is_err() {
                return;
            }
            let mut ping = tokio::time::interval(Duration::from_secs(15));
            ping.tick().await;
            loop {
                tokio::select! {
                    changed = events.recv() => match changed {
                        Ok(frame) => {
                            if tx.send(Ok(Bytes::from(frame))).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => continue,
                        Err(_) => break,
                    },
                    _ = ping.tick() => {
                        if tx.send(Ok(Bytes::from_static(b": ping\n\n"))).await.is_err() {
                            break;
                        }
                    }
                }
            }
        });

        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-cache, no-transform")
            .header(header::CONNECTION, "keep-alive")
            .header("x-accel-buffering", "no")
            .body(Body::from_stream(ReceiverStream::new(rx)))
            .expect("valid SSE response")
    }
}

struct MissionProgress {
    id: &'static str,
    title: &'static str,
    hint: &'static str,
    target: i64,
    xp: i64,
    progress: i64,
    done: bool,
}

impl MissionProgress {
    fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "title": self.title,
            "hint": self.hint,
            "target": self.target,
            "xp": self.xp,
            "progress": self.progress,
            "done": self.done,
        })
    }
}

struct PositionFill {
    qty: i64,
    avg: f64,
    realized: f64,
    opened: bool,
}

fn apply_position_fill(
    position: Option<&PositionRow>,
    side: &str,
    qty: i64,
    price: f64,
) -> PositionFill {
    let delta = if side == "BUY" { qty } else { -qty };
    let Some(position) = position else {
        return PositionFill { qty: delta, avg: price, realized: 0.0, opened: true };
    };
    if position.qty == 0 {
        return PositionFill { qty: delta, avg: price, realized: 0.0, opened: true };
    }

    let old_qty = position.qty;
    let old_avg = position.avg;
    if old_qty.signum() == delta.signum() {
        let new_qty = old_qty + delta;
        let avg = (old_avg * old_qty.abs() as f64 + price * delta.abs() as f64)
            / new_qty.abs() as f64;
        return PositionFill {
            qty: new_qty,
            avg: round2(avg),
            realized: 0.0,
            opened: false,
        };
    }

    let closing = old_qty.abs().min(delta.abs());
    let realized = round2(
        (price - old_avg) * closing as f64 * if old_qty >= 0 { 1.0 } else { -1.0 },
    );
    let remainder = old_qty.abs() - closing;
    if remainder == 0 && delta.abs() == closing {
        return PositionFill { qty: 0, avg: 0.0, realized, opened: false };
    }
    if delta.abs() <= closing {
        return PositionFill {
            qty: old_qty.signum() * remainder,
            avg: old_avg,
            realized,
            opened: false,
        };
    }
    PositionFill {
        qty: delta.signum() * (delta.abs() - closing),
        avg: price,
        realized,
        opened: true,
    }
}

fn order_fill_price(order: &OrderRow, quote: &Quote, slippage: f64) -> Option<f64> {
    let market_side = |value: f64| {
        round_tick(
            value
                * if order.side == "BUY" {
                    1.0 + slippage
                } else {
                    1.0 - slippage
                },
            0.05,
        )
    };

    match order.order_type.as_str() {
        "MARKET" => market_side(quote.price),
        "LIMIT" => {
            let price = order.price?;
            if order.side == "BUY" && quote.price <= price {
                Some(quote.price.min(price))
            } else if order.side == "SELL" && quote.price >= price {
                Some(quote.price.max(price))
            } else {
                None
            }
        }
        "SL-M" => {
            let trigger = order.trigger?;
            let hit = if order.side == "BUY" {
                quote.price >= trigger
            } else {
                quote.price <= trigger
            };
            if hit {
                market_side(quote.price)
            } else {
                None
            }
        }
        "SL" => {
            let trigger = order.trigger?;
            let price = order.price?;
            let hit = if order.side == "BUY" {
                quote.price >= trigger
            } else {
                quote.price <= trigger
            };
            if !hit {
                return None;
            }
            if order.side == "BUY" && quote.price <= price {
                Some(quote.price.min(price))
            } else if order.side == "SELL" && quote.price >= price {
                Some(quote.price.max(price))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn charge_total(side: &str, product: &str, notional: f64, exchange: &str) -> f64 {
    compute_charges(side, product, notional, exchange)["total"]
        .as_f64()
        .unwrap_or(0.0)
}

fn symbol_info(symbol_id: &str) -> Option<(String, String)> {
    let rest = symbol_id.strip_prefix("upstox:")?;
    let (exchange, key) = rest.split_once('|')?;
    if exchange != "NSE_EQ" && exchange != "BSE_EQ" {
        return None;
    }
    if key.is_empty() {
        return None;
    }
    Some((
        if exchange == "BSE_EQ" { "BSE".into() } else { "NSE".into() },
        key.to_string(),
    ))
}

fn upper(value: Option<&Value>) -> String {
    value
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_uppercase()
}

fn as_number(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

/// Indian digit grouping, matching `Number.toLocaleString('en-IN')` closely.
fn inr(value: f64) -> String {
    let rounded = round2(value);
    let negative = rounded < 0.0;
    let abs = rounded.abs();
    let text = if abs.fract() == 0.0 {
        format!("{abs:.0}")
    } else {
        format!("{abs:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string()
    };
    let (integer, fraction) = text.split_once('.').unwrap_or((text.as_str(), ""));
    let digits: Vec<char> = integer.chars().collect();
    let mut grouped = String::new();
    for (index, digit) in digits.iter().enumerate() {
        let remaining = digits.len() - index;
        if index > 0 && (remaining == 3 || (remaining > 3 && (remaining - 3) % 2 == 0)) {
            grouped.push(',');
        }
        grouped.push(*digit);
    }
    if !fraction.is_empty() {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    if negative {
        format!("-{grouped}")
    } else {
        grouped
    }
}

fn uid(prefix: &str) -> String {
    let millis = now_ms();
    let random: u32 = rand::thread_rng().gen();
    format!("{prefix}_{millis:x}_{:06x}", random & 0x00ff_ffff)
}

fn order_id(path: &str) -> Option<String> {
    let id = path.strip_prefix("/api/paper/orders/")?;
    if id.is_empty()
        || !id
            .chars()
            .all(|character| character.is_ascii_alphanumeric() || character == '_' || character == '-')
    {
        return None;
    }
    Some(id.to_string())
}

async fn read_body(req: Request) -> Result<Value, ApiError> {
    let bytes = to_bytes(req.into_body(), MAX_BODY)
        .await
        .map_err(|_| ApiError::new(413, "paper_error", "request too large"))?;
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice(&bytes)
        .map_err(|_| ApiError::new(400, "paper_error", "invalid JSON body"))
}

fn respond(result: Result<Value, ApiError>) -> Response<Body> {
    match result {
        Ok(value) => json_response(StatusCode::OK, value),
        Err(error) => json_response(error.status, error.body),
    }
}

pub fn json_response(status: StatusCode, body: Value) -> Response<Body> {
    let text = body.to_string();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_LENGTH, text.len().to_string())
        .header("x-content-type-options", "nosniff")
        .body(Body::from(text))
        .expect("valid JSON response")
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indian_number_grouping() {
        assert_eq!(inr(100.0), "100");
        assert_eq!(inr(1_234.5), "1,234.5");
        assert_eq!(inr(100_000.0), "1,00,000");
        assert_eq!(inr(100_000.55), "1,00,000.55");
        assert_eq!(inr(12_345_678.0), "1,23,45,678");
        assert_eq!(inr(-100_000.0), "-1,00,000");
    }

    #[test]
    fn position_fill_accounting() {
        let position = PositionRow {
            symbol_id: "upstox:NSE_EQ|X".into(),
            ticker: Some("X".into()),
            name: None,
            exchange: Some("NSE".into()),
            qty: 10,
            avg: 100.0,
            opened_ts: 1,
            day: "2026-12-02".into(),
            updated_ts: 1,
        };
        let add = apply_position_fill(Some(&position), "BUY", 10, 110.0);
        assert_eq!(add.qty, 20);
        assert_eq!(add.avg, 105.0);
        assert_eq!(add.realized, 0.0);
        assert!(!add.opened);

        let close = apply_position_fill(Some(&position), "SELL", 15, 110.0);
        assert_eq!(close.qty, -5);
        assert_eq!(close.avg, 110.0);
        assert_eq!(close.realized, 100.0);
        assert!(close.opened);

        let flip = apply_position_fill(Some(&position), "SELL", 25, 90.0);
        assert_eq!(flip.qty, -15);
        assert_eq!(flip.avg, 90.0);
        assert_eq!(flip.realized, -100.0);
        assert!(flip.opened);
    }
}
