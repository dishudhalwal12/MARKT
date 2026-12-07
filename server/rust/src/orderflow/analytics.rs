use std::collections::{BTreeMap, VecDeque};

use serde::{Deserialize, Serialize};

use super::provider::{NormalizedTick, RawDepthLevel};

const MAX_TAPE_TRADES: usize = 200;
const MAX_FOOTPRINT_TRADES: usize = 4000;
const ABSORPTION_WINDOW_MS: i64 = 45_000;
const SESSION_ANCHOR_SEC: i64 = 13_500; // 03:45 UTC = 09:15 IST

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TradeSide {
    Buy,
    Sell,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct BookLevel {
    pub price: f64,
    pub qty: i64,
    pub cum_qty: i64,
    pub is_wall: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orders: Option<i64>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OrderBookSnapshot {
    pub bids: Vec<BookLevel>,
    pub asks: Vec<BookLevel>,
    pub total_bid_qty: f64,
    pub total_ask_qty: f64,
    pub spread: f64,
    pub imbalance_ratio: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TapeTrade {
    pub ts_ms: i64,
    pub price: f64,
    pub qty: i64,
    pub side: TradeSide,
    pub is_large_lot: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FootprintLevel {
    pub price: f64,
    pub bid_vol: i64,
    pub ask_vol: i64,
    pub total_vol: i64,
    pub delta: i64,
    pub is_poc: bool,
    pub bid_imbalance: bool,
    pub ask_imbalance: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct FootprintSnapshot {
    pub candle_ts_sec: i64,
    pub candle_sec: i64,
    pub buy_vol: i64,
    pub sell_vol: i64,
    pub net_delta: i64,
    pub delta_pct: f64,
    pub poc_price: Option<f64>,
    pub levels: Vec<FootprintLevel>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum AbsorptionKind {
    BidAbsorption,
    AskAbsorption,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct AbsorptionSignal {
    pub kind: AbsorptionKind,
    pub price: f64,
    pub absorbed_vol: i64,
    pub window_delta: i64,
    pub window_ms: i64,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct OrderFlowFrame {
    pub symbol_id: String,
    pub instrument_key: String,
    pub feed_state: String,
    pub status_label: String,
    pub depth_mode: String,
    pub depth_levels: usize,
    pub is_spot_index: bool,
    pub ltp: Option<f64>,
    pub prev_close: Option<f64>,
    pub last_tick_ms: Option<i64>,
    pub book: OrderBookSnapshot,
    pub tape: Vec<TapeTrade>,
    pub rolling_avg_qty: f64,
    pub session_cvd: i64,
    pub footprint: FootprintSnapshot,
    pub absorption: Option<AbsorptionSignal>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub segment_status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Debug)]
pub struct SymbolOrderFlow {
    pub symbol_id: String,
    pub instrument_key: String,
    pub ltp: Option<f64>,
    pub prev_close: Option<f64>,
    pub last_tick_ms: Option<i64>,
    prev_vtt: Option<i64>,
    prev_ltp: Option<f64>,
    prev_ltt: Option<i64>,
    prev_side: Option<TradeSide>,
    prev_bb: Option<f64>,
    prev_ba: Option<f64>,
    pub book: OrderBookSnapshot,
    tape: VecDeque<TapeTrade>,
    session_trades: VecDeque<TapeTrade>,
    pub session_cvd: i64,
    pub absorption: Option<AbsorptionSignal>,
}

impl SymbolOrderFlow {
    pub fn new(symbol_id: String, instrument_key: String) -> Self {
        Self {
            symbol_id,
            instrument_key,
            ltp: None,
            prev_close: None,
            last_tick_ms: None,
            prev_vtt: None,
            prev_ltp: None,
            prev_ltt: None,
            prev_side: None,
            prev_bb: None,
            prev_ba: None,
            book: OrderBookSnapshot {
                imbalance_ratio: 0.5,
                ..Default::default()
            },
            tape: VecDeque::with_capacity(MAX_TAPE_TRADES),
            session_trades: VecDeque::with_capacity(MAX_FOOTPRINT_TRADES),
            session_cvd: 0,
            absorption: None,
        }
    }

    pub fn rolling_avg_qty(&self) -> f64 {
        if self.tape.is_empty() {
            return 0.0;
        }
        let sum: i64 = self.tape.iter().map(|t| t.qty).sum();
        sum as f64 / self.tape.len() as f64
    }

    /// Process a live or initial normalized tick from `OrderFlowProvider`.
    /// Returns `true` if state changed meaningfully and should fan out to clients.
    pub fn apply_tick(&mut self, tick: &NormalizedTick, depth_levels: usize) -> bool {
        if tick.ltp.is_finite() && tick.ltp > 0.0 {
            self.ltp = Some(tick.ltp);
        }
        if let Some(cp) = tick.cp {
            if cp.is_finite() && cp > 0.0 {
                self.prev_close = Some(cp);
            }
        }
        if tick.ts_ms > 0 {
            self.last_tick_ms = Some(tick.ts_ms);
        }

        // Capture BBO right before this execution so Quote Rule evaluates against live resting BBO.
        let ref_bb = self
            .prev_bb
            .filter(|p| *p > 0.0)
            .or_else(|| tick.bids.first().map(|l| l.price));
        let ref_ba = self
            .prev_ba
            .filter(|p| *p > 0.0)
            .or_else(|| tick.asks.first().map(|l| l.price));

        // Update Order Book ladder from real feed levels (never fabricated).
        self.book = build_order_book(
            &tick.bids,
            &tick.asks,
            tick.tbq,
            tick.tsq,
            depth_levels,
        );

        let curr_bb = self.book.bids.first().map(|l| l.price);
        let curr_ba = self.book.asks.first().map(|l| l.price);

        // Compute real trade size strictly from LTQ / VTT delta.
        let trade_qty = self.extract_trade_qty(tick);

        if let Some(qty) = trade_qty {
            if qty > 0 && tick.ltp.is_finite() && tick.ltp > 0.0 {
                let side = classify_trade(
                    tick.ltp,
                    ref_bb,
                    ref_ba,
                    self.prev_ltp,
                    self.prev_side,
                );
                let is_large_lot = self.tape.len() >= 20 && {
                    let avg = self.rolling_avg_qty();
                    avg > 0.0 && (qty as f64) >= 5.0 * avg
                };
                let trade = TapeTrade {
                    ts_ms: tick.ts_ms,
                    price: tick.ltp,
                    qty,
                    side,
                    is_large_lot,
                };
                if self.tape.len() >= MAX_TAPE_TRADES {
                    self.tape.pop_back();
                }
                self.tape.push_front(trade.clone());

                if self.session_trades.len() >= MAX_FOOTPRINT_TRADES {
                    self.session_trades.pop_front();
                }
                self.session_trades.push_back(trade);

                match side {
                    TradeSide::Buy => self.session_cvd += qty,
                    TradeSide::Sell => self.session_cvd -= qty,
                }
                self.prev_side = Some(side);
                self.prev_ltp = Some(tick.ltp);
                self.prev_ltt = Some(tick.ts_ms);
                self.absorption = detect_absorption(&self.session_trades, self.rolling_avg_qty());
            }
        } else if self.prev_ltp.is_none() && tick.ltp.is_finite() && tick.ltp > 0.0 {
            self.prev_ltp = Some(tick.ltp);
            self.prev_ltt = Some(tick.ts_ms);
        }

        if let Some(vtt) = tick.vtt {
            self.prev_vtt = Some(vtt);
        }
        if let Some(bb) = curr_bb {
            self.prev_bb = Some(bb);
        }
        if let Some(ba) = curr_ba {
            self.prev_ba = Some(ba);
        }

        true
    }

    fn extract_trade_qty(&self, tick: &NormalizedTick) -> Option<i64> {
        if tick.is_initial {
            return None;
        }
        if let Some(curr_vtt) = tick.vtt {
            return match self.prev_vtt {
                Some(prev_vtt) => {
                    let delta = curr_vtt - prev_vtt;
                    if delta > 0 {
                        Some(delta)
                    } else {
                        // Zero-volume quote-only update: ignore for tape/footprint/CVD.
                        None
                    }
                }
                None => {
                    // First live packet after stream start: if LTQ is strictly smaller
                    // than cumulative day volume and LTT advanced, accept LTQ as the tick.
                    if tick.ltq > 0 && tick.ltq < curr_vtt && self.prev_ltt.is_some() {
                        Some(tick.ltq)
                    } else {
                        None
                    }
                }
            };
        }

        // Fallback when provider does not supply cumulative VTT: require non-zero LTQ
        // and either a new timestamp or price change after initialization.
        if tick.ltq > 0
            && (self.prev_ltt.is_some() || self.prev_ltp.is_some())
            && (self.prev_ltt != Some(tick.ts_ms) || self.prev_ltp != Some(tick.ltp))
        {
            Some(tick.ltq)
        } else {
            None
        }
    }

    pub fn footprint(&self, candle_sec: i64) -> FootprintSnapshot {
        let sec = candle_sec.max(1);
        build_footprint(&self.session_trades, sec)
    }

    #[allow(clippy::too_many_arguments)]
    pub fn to_frame(
        &self,
        feed_state: &str,
        status_label: &str,
        depth_mode: &str,
        depth_levels: usize,
        candle_sec: i64,
        segment_status: Option<String>,
        detail: Option<String>,
    ) -> OrderFlowFrame {
        OrderFlowFrame {
            symbol_id: self.symbol_id.clone(),
            instrument_key: self.instrument_key.clone(),
            feed_state: feed_state.to_string(),
            status_label: status_label.to_string(),
            depth_mode: depth_mode.to_string(),
            depth_levels,
            is_spot_index: false,
            ltp: self.ltp,
            prev_close: self.prev_close,
            last_tick_ms: self.last_tick_ms,
            book: self.book.clone(),
            tape: self.tape.iter().cloned().collect(),
            rolling_avg_qty: self.rolling_avg_qty(),
            session_cvd: self.session_cvd,
            footprint: self.footprint(candle_sec),
            absorption: self.absorption.clone(),
            segment_status,
            detail,
        }
    }
}

/// Lee-Ready / Quote Rule classification with Tick Rule fallback inside spread.
pub fn classify_trade(
    ltp: f64,
    best_bid: Option<f64>,
    best_ask: Option<f64>,
    prev_ltp: Option<f64>,
    prev_side: Option<TradeSide>,
) -> TradeSide {
    if let Some(ba) = best_ask.filter(|p| *p > 0.0) {
        if ltp >= ba {
            return TradeSide::Buy;
        }
    }
    if let Some(bb) = best_bid.filter(|p| *p > 0.0) {
        if ltp <= bb {
            return TradeSide::Sell;
        }
    }
    if let Some(prev) = prev_ltp {
        if ltp > prev {
            return TradeSide::Buy;
        }
        if ltp < prev {
            return TradeSide::Sell;
        }
    }
    prev_side.unwrap_or(TradeSide::Buy)
}

pub fn build_order_book(
    raw_bids: &[RawDepthLevel],
    raw_asks: &[RawDepthLevel],
    tbq: Option<f64>,
    tsq: Option<f64>,
    max_levels: usize,
) -> OrderBookSnapshot {
    let mut bids_sorted: Vec<RawDepthLevel> = raw_bids
        .iter()
        .filter(|l| l.price.is_finite() && l.price > 0.0 && l.qty > 0)
        .cloned()
        .collect();
    bids_sorted.sort_by(|a, b| b.price.total_cmp(&a.price));
    bids_sorted.truncate(max_levels);

    let mut asks_sorted: Vec<RawDepthLevel> = raw_asks
        .iter()
        .filter(|l| l.price.is_finite() && l.price > 0.0 && l.qty > 0)
        .cloned()
        .collect();
    asks_sorted.sort_by(|a, b| a.price.total_cmp(&b.price));
    asks_sorted.truncate(max_levels);

    let bids = decorate_levels(&bids_sorted);
    let asks = decorate_levels(&asks_sorted);

    let bid_ladder_sum: i64 = bids.iter().map(|l| l.qty).sum();
    let ask_ladder_sum: i64 = asks.iter().map(|l| l.qty).sum();

    let total_bid_qty = tbq.filter(|v| *v > 0.0).unwrap_or(bid_ladder_sum as f64);
    let total_ask_qty = tsq.filter(|v| *v > 0.0).unwrap_or(ask_ladder_sum as f64);

    let best_bid = bids.first().map(|l| l.price).unwrap_or(0.0);
    let best_ask = asks.first().map(|l| l.price).unwrap_or(0.0);
    let spread = if best_bid > 0.0 && best_ask > 0.0 && best_ask >= best_bid {
        ((best_ask - best_bid) * 10_000.0).round() / 10_000.0
    } else {
        0.0
    };
    let denom = total_bid_qty + total_ask_qty;
    let imbalance_ratio = if denom > 0.0 {
        total_bid_qty / denom
    } else {
        0.5
    };

    OrderBookSnapshot {
        bids,
        asks,
        total_bid_qty,
        total_ask_qty,
        spread,
        imbalance_ratio,
    }
}

fn decorate_levels(levels: &[RawDepthLevel]) -> Vec<BookLevel> {
    let total: i64 = levels.iter().map(|l| l.qty).sum();
    let count = levels.len();

    let mut cum = 0i64;
    levels
        .iter()
        .map(|l| {
            cum += l.qty;
            let is_wall = if count >= 3 {
                let other_avg = (total - l.qty) as f64 / (count - 1) as f64;
                other_avg > 0.0 && (l.qty as f64) >= 3.0 * other_avg
            } else {
                false
            };
            BookLevel {
                price: l.price,
                qty: l.qty,
                cum_qty: cum,
                is_wall,
                orders: l.orders.filter(|c| *c > 0),
            }
        })
        .collect()
}

pub fn candle_bucket_start(ts_ms: i64, candle_sec: i64) -> i64 {
    let ts_sec = ts_ms.div_euclid(1000);
    if candle_sec >= 86_400 {
        return (ts_sec / 86_400) * 86_400;
    }
    let day = (ts_sec / 86_400) * 86_400;
    day + SESSION_ANCHOR_SEC + ((ts_sec - day - SESSION_ANCHOR_SEC).div_euclid(candle_sec)) * candle_sec
}

pub fn build_footprint(trades: &VecDeque<TapeTrade>, candle_sec: i64) -> FootprintSnapshot {
    let Some(latest) = trades.back() else {
        return FootprintSnapshot {
            candle_sec,
            ..Default::default()
        };
    };
    let bucket = candle_bucket_start(latest.ts_ms, candle_sec);

    // Key by integer paise (0.01 INR) for exact price grouping without float drift.
    let mut map: BTreeMap<i64, (i64, i64)> = BTreeMap::new();
    let mut buy_vol = 0i64;
    let mut sell_vol = 0i64;

    for trade in trades.iter().rev() {
        if candle_bucket_start(trade.ts_ms, candle_sec) != bucket {
            break;
        }
        let price_key = (trade.price * 100.0).round() as i64;
        let entry = map.entry(price_key).or_insert((0, 0));
        match trade.side {
            TradeSide::Buy => {
                entry.1 += trade.qty; // ask_vol (lifted ask)
                buy_vol += trade.qty;
            }
            TradeSide::Sell => {
                entry.0 += trade.qty; // bid_vol (hit bid)
                sell_vol += trade.qty;
            }
        }
    }

    let mut asc: Vec<FootprintLevel> = map
        .into_iter()
        .map(|(paise, (bid_vol, ask_vol))| FootprintLevel {
            price: paise as f64 / 100.0,
            bid_vol,
            ask_vol,
            total_vol: bid_vol + ask_vol,
            delta: ask_vol - bid_vol,
            is_poc: false,
            bid_imbalance: false,
            ask_imbalance: false,
        })
        .collect();

    let mut max_vol = 0i64;
    let mut poc_idx = None;
    for (idx, lvl) in asc.iter().enumerate() {
        if lvl.total_vol > max_vol {
            max_vol = lvl.total_vol;
            poc_idx = Some(idx);
        }
    }
    let poc_price = poc_idx.map(|idx| {
        asc[idx].is_poc = true;
        asc[idx].price
    });

    // Diagonal >= 3:1 footprint imbalance check in ascending price order.
    let len = asc.len();
    for i in 0..len {
        if i > 0 {
            let below_bid = asc[i - 1].bid_vol;
            if below_bid > 0 && asc[i].ask_vol >= 3 * below_bid {
                asc[i].ask_imbalance = true;
            }
        }
        if i + 1 < len {
            let above_ask = asc[i + 1].ask_vol;
            if above_ask > 0 && asc[i].bid_vol >= 3 * above_ask {
                asc[i].bid_imbalance = true;
            }
        }
    }

    asc.reverse(); // Highest price at top for ladder UI.
    let net_delta = buy_vol - sell_vol;
    let total = buy_vol + sell_vol;
    let delta_pct = if total > 0 {
        (net_delta as f64 / total as f64) * 100.0
    } else {
        0.0
    };

    FootprintSnapshot {
        candle_ts_sec: bucket,
        candle_sec,
        buy_vol,
        sell_vol,
        net_delta,
        delta_pct,
        poc_price,
        levels: asc,
    }
}

pub fn detect_absorption(
    trades: &VecDeque<TapeTrade>,
    rolling_avg_qty: f64,
) -> Option<AbsorptionSignal> {
    let latest = trades.back()?;
    let now_ms = latest.ts_ms;
    let cutoff = now_ms - ABSORPTION_WINDOW_MS;

    let mut count = 0usize;
    let mut window_vol = 0i64;
    let mut buy_vol = 0i64;
    let mut sell_vol = 0i64;
    let mut start_price = 0.0f64;
    let mut low = f64::INFINITY;
    let mut high = f64::NEG_INFINITY;
    let mut by_price: BTreeMap<i64, (i64, i64)> = BTreeMap::new();

    for trade in trades.iter() {
        if trade.ts_ms < cutoff {
            continue;
        }
        if count == 0 {
            start_price = trade.price;
        }
        count += 1;
        window_vol += trade.qty;
        if trade.price < low {
            low = trade.price;
        }
        if trade.price > high {
            high = trade.price;
        }
        let pk = (trade.price * 100.0).round() as i64;
        let entry = by_price.entry(pk).or_insert((0, 0));
        match trade.side {
            TradeSide::Buy => {
                buy_vol += trade.qty;
                entry.1 += trade.qty;
            }
            TradeSide::Sell => {
                sell_vol += trade.qty;
                entry.0 += trade.qty;
            }
        }
    }

    let min_vol = (rolling_avg_qty * 10.0).max(500.0) as i64;
    if count < 15 || window_vol < min_vol || !low.is_finite() || low <= 0.0 {
        return None;
    }

    let window_delta = buy_vol - sell_vol;
    let delta_ratio = (window_delta.abs() as f64) / (window_vol as f64);
    if delta_ratio < 0.25 {
        return None;
    }

    let last_price = latest.price;
    let span = (high - low).max(0.0);

    // Bid absorption: heavy aggressive selling (negative delta) absorbed at a floor.
    if window_delta < 0
        && (last_price >= start_price || (last_price - low) / low <= 0.0005)
    {
        let floor_cap = low + span * 0.35;
        let best = by_price
            .iter()
            .filter(|(pk, _)| (**pk as f64 / 100.0) <= floor_cap + 1e-6)
            .max_by_key(|(_, (bid_v, _))| *bid_v);
        if let Some((pk, (bid_v, _))) = best {
            if *bid_v > 0 {
                return Some(AbsorptionSignal {
                    kind: AbsorptionKind::BidAbsorption,
                    price: *pk as f64 / 100.0,
                    absorbed_vol: *bid_v,
                    window_delta,
                    window_ms: ABSORPTION_WINDOW_MS,
                });
            }
        }
    }

    // Ask absorption: heavy aggressive buying (positive delta) absorbed at a ceiling.
    if window_delta > 0
        && (last_price <= start_price || (high - last_price) / high <= 0.0005)
    {
        let ceil_floor = high - span * 0.35;
        let best = by_price
            .iter()
            .filter(|(pk, _)| (**pk as f64 / 100.0) >= ceil_floor - 1e-6)
            .max_by_key(|(_, (_, ask_v))| *ask_v);
        if let Some((pk, (_, ask_v))) = best {
            if *ask_v > 0 {
                return Some(AbsorptionSignal {
                    kind: AbsorptionKind::AskAbsorption,
                    price: *pk as f64 / 100.0,
                    absorbed_vol: *ask_v,
                    window_delta,
                    window_ms: ABSORPTION_WINDOW_MS,
                });
            }
        }
    }

    None
}

pub fn parse_iv_seconds(iv: Option<&str>) -> i64 {
    let Some(raw) = iv.map(str::trim).filter(|s| !s.is_empty()) else {
        return 60;
    };
    let Some(split) = raw.find(|c: char| !c.is_ascii_digit()) else {
        return 60;
    };
    let Ok(n) = raw[..split].parse::<i64>() else {
        return 60;
    };
    if n <= 0 || split + 1 != raw.len() {
        return 60;
    }
    let unit = raw.chars().last().unwrap_or('m');
    let mult = match unit {
        's' => 1,
        'm' => 60,
        'h' => 3600,
        'D' => 86_400,
        _ => 60,
    };
    (n * mult).clamp(1, 86_400)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mk_tick(
        ts_ms: i64,
        ltp: f64,
        ltq: i64,
        vtt: i64,
        bid: f64,
        ask: f64,
        is_initial: bool,
    ) -> NormalizedTick {
        NormalizedTick {
            instrument_key: "NSE_EQ|INE002A01018".into(),
            ts_ms,
            ltp,
            ltq,
            vtt: Some(vtt),
            cp: Some(1335.0),
            tbq: Some(50_000.0),
            tsq: Some(40_000.0),
            bids: vec![
                RawDepthLevel { price: bid, qty: 500, orders: None },
                RawDepthLevel { price: bid - 0.05, qty: 400, orders: None },
                RawDepthLevel { price: bid - 0.10, qty: 2000, orders: None },
            ],
            asks: vec![
                RawDepthLevel { price: ask, qty: 450, orders: None },
                RawDepthLevel { price: ask + 0.05, qty: 600, orders: None },
                RawDepthLevel { price: ask + 0.10, qty: 300, orders: None },
            ],
            is_initial,
        }
    }

    #[test]
    fn quote_rule_and_tick_rule_classify_accurately() {
        // At or above Best Ask -> Aggressive Buy
        assert_eq!(
            classify_trade(1340.55, Some(1340.50), Some(1340.55), Some(1340.50), Some(TradeSide::Sell)),
            TradeSide::Buy
        );
        // At or below Best Bid -> Aggressive Sell
        assert_eq!(
            classify_trade(1340.50, Some(1340.50), Some(1340.60), Some(1340.55), Some(TradeSide::Buy)),
            TradeSide::Sell
        );
        // Inside spread: tick up -> Buy
        assert_eq!(
            classify_trade(1340.55, Some(1340.50), Some(1340.60), Some(1340.52), Some(TradeSide::Sell)),
            TradeSide::Buy
        );
        // Inside spread: tick down -> Sell
        assert_eq!(
            classify_trade(1340.53, Some(1340.50), Some(1340.60), Some(1340.55), Some(TradeSide::Buy)),
            TradeSide::Sell
        );
        // Inside spread: unchanged -> retain previous side
        assert_eq!(
            classify_trade(1340.55, Some(1340.50), Some(1340.60), Some(1340.55), Some(TradeSide::Sell)),
            TradeSide::Sell
        );
    }

    #[test]
    fn quote_only_updates_are_ignored_and_delta_cvd_footprint_accurate() {
        let mut flow = SymbolOrderFlow::new(
            "upstox:NSE_EQ|INE002A01018".into(),
            "NSE_EQ|INE002A01018".into(),
        );
        let base_ts = 1_796_378_280_000i64; // aligned intraday minute

        // Initial snapshot populates book only, zero fake tape trades
        flow.apply_tick(&mk_tick(base_ts, 1340.50, 100, 10_000, 1340.45, 1340.55, true), 5);
        assert_eq!(flow.tape.len(), 0);
        assert_eq!(flow.session_cvd, 0);
        assert_eq!(flow.book.bids.len(), 3);
        assert!((flow.book.spread - 0.10).abs() < 1e-6);

        // Zero-volume quote-only update (vtt unchanged at 10_000) -> ignored for tape/CVD
        flow.apply_tick(&mk_tick(base_ts + 200, 1340.50, 100, 10_000, 1340.45, 1340.55, false), 5);
        assert_eq!(flow.tape.len(), 0);
        assert_eq!(flow.session_cvd, 0);

        // Real buy trade lifting the ask at 1340.55 (vtt +250)
        flow.apply_tick(&mk_tick(base_ts + 500, 1340.55, 250, 10_250, 1340.50, 1340.60, false), 5);
        // Real buy trade lifting the ask at 1340.60 (vtt +500)
        flow.apply_tick(&mk_tick(base_ts + 900, 1340.60, 500, 10_750, 1340.55, 1340.65, false), 5);
        // Real sell trade hitting the bid at 1340.55 (vtt +150)
        flow.apply_tick(&mk_tick(base_ts + 1400, 1340.55, 150, 10_900, 1340.50, 1340.60, false), 5);

        assert_eq!(flow.tape.len(), 3);
        assert_eq!(flow.session_cvd, 250 + 500 - 150);

        let fp = flow.footprint(60);
        assert_eq!(fp.buy_vol, 750);
        assert_eq!(fp.sell_vol, 150);
        assert_eq!(fp.net_delta, 600);
        assert_eq!(fp.poc_price, Some(1340.60));
    }

    #[test]
    fn large_lot_and_bid_absorption_trigger_only_on_real_thresholds() {
        let mut flow = SymbolOrderFlow::new(
            "upstox:NSE_FO|58875".into(),
            "NSE_FO|58875".into(),
        );
        let base_ts = 1_796_378_280_000i64;
        flow.apply_tick(&mk_tick(base_ts, 25700.0, 50, 50_000, 25700.0, 25700.10, true), 5);

        // 19 aggressive sell trades hitting the bid at 25700.00 while price holds/recovers
        let mut vtt = 50_000i64;
        for i in 1..=22i64 {
            vtt += 100;
            let p = if i < 20 { 25700.0 } else { 25700.05 };
            let (bb, ba) = if i <= 20 { (25700.0, 25700.10) } else { (25700.0, 25700.05) };
            flow.apply_tick(&mk_tick(base_ts + i * 1000, p, 100, vtt, bb, ba, false), 5);
        }

        let abs = flow.absorption.clone().expect("bid absorption should trigger");
        assert_eq!(abs.kind, AbsorptionKind::BidAbsorption);
        assert_eq!(abs.price, 25700.0);
        assert_eq!(abs.absorbed_vol, 1900);

        // Now send a genuine institutional print (>= 5x rolling avg of 100)
        vtt += 1000;
        flow.apply_tick(&mk_tick(base_ts + 23_000, 25700.10, 1000, vtt, 25700.05, 25700.10, false), 5);
        assert!(flow.tape.front().unwrap().is_large_lot);
    }
}
