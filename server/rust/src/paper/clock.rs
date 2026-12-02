//! IST market clock. All paper-trading decisions use Asia/Kolkata, never local time.

use chrono::{DateTime, Datelike, Duration, FixedOffset, NaiveDate, Timelike, Utc, Weekday};

pub const IST_OFFSET_SECONDS: i32 = 5 * 3600 + 30 * 60;

pub fn ist_offset() -> FixedOffset {
    FixedOffset::east_opt(IST_OFFSET_SECONDS).expect("valid IST offset")
}

pub fn ist(ts: i64) -> DateTime<FixedOffset> {
    let utc = DateTime::<Utc>::from_timestamp_millis(ts).unwrap_or_else(|| DateTime::<Utc>::from_timestamp(0, 0).unwrap());
    utc.with_timezone(&ist_offset())
}

pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn day_key(ts: i64) -> String {
    ist(ts).format("%Y-%m-%d").to_string()
}

pub fn time_label(ts: i64) -> String {
    ist(ts).format("%H:%M").to_string()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionState {
    pub open: bool,
    pub phase: &'static str,
    pub label: &'static str,
}

pub fn session_state(ts: i64) -> SessionState {
    let p = ist(ts);
    let m = p.hour() * 60 + p.minute();
    let weekend = matches!(p.weekday(), Weekday::Sat | Weekday::Sun);
    if weekend {
        return SessionState { open: false, phase: "weekend", label: "Weekend" };
    }
    if m < 540 {
        return SessionState { open: false, phase: "pre_market", label: "Pre-market" };
    }
    if m < 555 {
        return SessionState { open: false, phase: "pre_open", label: "Pre-open" };
    }
    if m < 915 {
        return SessionState { open: true, phase: "open", label: "Market open" };
    }
    if m < 930 {
        return SessionState { open: true, phase: "closing", label: "Closing" };
    }
    SessionState { open: false, phase: "closed", label: "Closed" }
}

/// 15:15–15:30 IST on a weekday.
pub fn square_off_due(ts: i64) -> bool {
    let p = ist(ts);
    if matches!(p.weekday(), Weekday::Sat | Weekday::Sun) {
        return false;
    }
    let m = p.hour() * 60 + p.minute();
    (915..930).contains(&m)
}

/// After 15:30 IST, or any weekend.
pub fn day_expired(ts: i64) -> bool {
    let p = ist(ts);
    if matches!(p.weekday(), Weekday::Sat | Weekday::Sun) {
        return true;
    }
    p.hour() * 60 + p.minute() >= 930
}

/// Previous calendar day key. Used by the XP streak calculation.
pub fn previous_day(day: &str) -> Option<String> {
    let date = NaiveDate::parse_from_str(day, "%Y-%m-%d").ok()?;
    Some((date - Duration::days(1)).format("%Y-%m-%d").to_string())
}

pub fn round_tick(price: f64, tick: f64) -> Option<f64> {
    if !price.is_finite() || tick <= 0.0 {
        return None;
    }
    Some(round2((price / tick).round() * tick))
}

pub fn round2(value: f64) -> f64 {
    if !value.is_finite() {
        return 0.0;
    }
    ((value + f64::EPSILON) * 100.0).round() / 100.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    #[test]
    fn ist_day_key_is_asia_kolkata() {
        // 2026-12-02T18:30:00Z is 2026-12-03 00:00 IST.
        let ts = 1_796_245_800_000;
        assert_eq!(day_key(ts), "2026-12-03");
    }

    #[test]
    fn session_phases() {
        // 2026-12-02 is a Wednesday.
        let at = |hh: u32, mm: u32| {
            let base = NaiveDate::from_ymd_opt(2026, 12, 2)
                .unwrap()
                .and_hms_opt(hh, mm, 0)
                .unwrap();
            ist_offset()
                .from_local_datetime(&base)
                .unwrap()
                .timestamp_millis()
        };
        assert_eq!(session_state(at(9, 0)).phase, "pre_open");
        assert_eq!(session_state(at(9, 16)).phase, "open");
        assert!(session_state(at(15, 20)).open);
        assert_eq!(session_state(at(15, 20)).phase, "closing");
        assert!(!session_state(at(15, 31)).open);
    }

    #[test]
    fn tick_rounding() {
        assert_eq!(round_tick(100.03, 0.05), Some(100.05));
        assert_eq!(round_tick(100.02, 0.05), Some(100.0));
    }
}
