//! Approximate Indian cash-equity charges. Educational simulator, not a broker
//! contract note. Rates are configurable constants with an effective date so a
//! later change is a visible decision rather than a silent edit.
//!
//! Intraday (MIS): brokerage min(0.03%, ₹20), STT 0.025% on sell, stamp 0.003%
//! on buy, exchange txn + SEBI both sides, 18% GST on brokerage+txn+SEBI.
//! Delivery (CNC): brokerage ₹0, STT 0.1% both sides, stamp 0.015% on buy,
//! DP ₹13.50+GST on sell, 18% GST on txn+SEBI+DP.

use serde_json::{json, Map, Value};

use super::clock::round2;

pub const CHARGES_VERSION: &str = "2026-12-01";

struct ExchangeRates {
    txn: f64,
    stamp_intraday: f64,
    stamp_delivery: f64,
    dp_per_scrip: f64,
}

const NSE: ExchangeRates = ExchangeRates {
    txn: 0.0000297,
    stamp_intraday: 0.00003,
    stamp_delivery: 0.00015,
    dp_per_scrip: 13.5,
};

const BSE: ExchangeRates = ExchangeRates {
    txn: 0.0000375,
    stamp_intraday: 0.00003,
    stamp_delivery: 0.00015,
    dp_per_scrip: 13.5,
};

const BROKERAGE_PCT: f64 = 0.0003;
const BROKERAGE_MAX: f64 = 20.0;
const STT_INTRADAY_SELL: f64 = 0.00025;
const STT_DELIVERY: f64 = 0.001;
const SEBI: f64 = 0.000001;
const GST: f64 = 0.18;

fn rates(exchange: &str) -> &'static ExchangeRates {
    match exchange {
        "BSE" => &BSE,
        _ => &NSE,
    }
}

/// Returns `{total, breakdown, version}` exactly like the Node engine.
pub fn compute_charges(side: &str, product: &str, notional: f64, exchange: &str) -> Value {
    let r = rates(exchange);
    let n = if notional.is_finite() { notional.max(0.0) } else { 0.0 };
    let intraday = product == "MIS";
    let buy = side == "BUY";

    let brokerage = if intraday { (n * BROKERAGE_PCT).min(BROKERAGE_MAX) } else { 0.0 };
    let stt = if intraday {
        if buy { 0.0 } else { n * STT_INTRADAY_SELL }
    } else {
        n * STT_DELIVERY
    };
    let txn = n * r.txn;
    let sebi = n * SEBI;
    let stamp = if buy { n * if intraday { r.stamp_intraday } else { r.stamp_delivery } } else { 0.0 };
    let dp = if !intraday && !buy { r.dp_per_scrip } else { 0.0 };
    let gst = (brokerage + txn + sebi + dp) * GST;

    let brokerage = round2(brokerage);
    let stt = round2(stt);
    let txn = round2(txn);
    let sebi = round2(sebi);
    let stamp = round2(stamp);
    let dp = round2(dp);
    let gst = round2(gst);
    let total = round2(brokerage + stt + txn + sebi + stamp + dp + gst);

    let mut breakdown = Map::new();
    breakdown.insert("brokerage".into(), json!(brokerage));
    breakdown.insert("stt".into(), json!(stt));
    breakdown.insert("txn".into(), json!(txn));
    breakdown.insert("sebi".into(), json!(sebi));
    breakdown.insert("stamp".into(), json!(stamp));
    breakdown.insert("dp".into(), json!(dp));
    breakdown.insert("gst".into(), json!(gst));

    json!({
        "total": total,
        "breakdown": Value::Object(breakdown),
        "version": CHARGES_VERSION,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_reference_rates() {
        let c = compute_charges("BUY", "MIS", 100_000.0, "NSE");
        assert_eq!(c["total"], json!(30.22));
        assert_eq!(c["breakdown"]["brokerage"], json!(20.0));
        assert_eq!(c["breakdown"]["stt"], json!(0.0));
        assert_eq!(c["breakdown"]["gst"], json!(4.15));
    }

    #[test]
    fn delivery_sell_has_dp() {
        let c = compute_charges("SELL", "CNC", 100_000.0, "NSE");
        assert_eq!(c["breakdown"]["dp"], json!(13.5));
        assert!(c["total"].as_f64().unwrap() > 100.0);
    }
}
