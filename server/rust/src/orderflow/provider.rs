use std::{collections::HashMap, future::Future, pin::Pin};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum FeedState {
    TokenMissing,
    Connecting,
    Live,
    AuthExpired,
    MarketClosed,
    Disconnected,
    Error,
}

impl FeedState {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::TokenMissing => "TOKEN_MISSING",
            Self::Connecting => "CONNECTING",
            Self::Live => "LIVE",
            Self::AuthExpired => "AUTH_EXPIRED",
            Self::MarketClosed => "MARKET_CLOSED",
            Self::Disconnected => "DISCONNECTED",
            Self::Error => "ERROR",
        }
    }

    pub fn label(&self, depth_levels: usize) -> String {
        match self {
            Self::TokenMissing => "TOKEN MISSING".into(),
            Self::Connecting => "CONNECTING".into(),
            Self::Live => format!("LIVE · {depth_levels}-DEPTH"),
            Self::AuthExpired => "FEED AUTH EXPIRED".into(),
            Self::MarketClosed => "MARKET CLOSED".into(),
            Self::Disconnected => "LIVE DEPTH FEED DISCONNECTED".into(),
            Self::Error => "FEED ERROR".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RawDepthLevel {
    pub price: f64,
    pub qty: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub orders: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct NormalizedTick {
    pub instrument_key: String,
    pub ts_ms: i64,
    pub ltp: f64,
    pub ltq: i64,
    pub vtt: Option<i64>,
    pub cp: Option<f64>,
    pub tbq: Option<f64>,
    pub tsq: Option<f64>,
    pub bids: Vec<RawDepthLevel>,
    pub asks: Vec<RawDepthLevel>,
    pub is_initial: bool,
}

#[derive(Clone, Debug)]
pub enum ProviderCommand {
    Subscribe(String),
    Unsubscribe(String),
}

#[derive(Clone, Debug)]
pub enum ProviderEvent {
    Status {
        state: FeedState,
        authenticated: bool,
        detail: Option<String>,
    },
    MarketInfo(HashMap<String, String>),
    Tick(NormalizedTick),
}

/// Pluggable real-time Level-2 + tick feed provider (e.g. Upstox V3, TrueData).
pub trait OrderFlowProvider: Send + Sync {
    fn name(&self) -> &'static str;
    fn depth_mode(&self) -> &'static str;
    fn depth_levels(&self) -> usize;
    fn has_credentials(&self) -> bool;

    fn run(
        &self,
        cmd_rx: mpsc::Receiver<ProviderCommand>,
        event_tx: mpsc::Sender<ProviderEvent>,
    ) -> BoxFuture<'_, ()>;
}

/// Convert a MARKT symbol ID (e.g. `upstox:NSE_EQ|INE002A01018`) to an Upstox
/// instrument key (`NSE_EQ|INE002A01018`).
pub fn normalize_instrument_key(symbol_id: &str) -> Option<String> {
    let trimmed = symbol_id.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(rest) = trimmed.strip_prefix("upstox:") {
        if rest.is_empty() {
            None
        } else {
            Some(rest.to_string())
        }
    } else if trimmed.contains('|') && !trimmed.contains(':') {
        Some(trimmed.to_string())
    } else {
        None
    }
}

pub fn is_spot_index_key(key: &str) -> bool {
    key.starts_with("NSE_INDEX|") || key.starts_with("BSE_INDEX|")
}

pub fn segment_for_key(key: &str) -> Option<&str> {
    key.split('|').next()
}

pub fn is_segment_closed(status: &str) -> bool {
    matches!(status, "NORMAL_CLOSE" | "CLOSING_END")
}
