use std::{
    collections::{HashMap, HashSet},
    env,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use futures_util::{SinkExt, StreamExt};
use prost::Message as ProstMessage;
use reqwest::header;
use serde_json::json;
use tokio::sync::mpsc;
use tokio_tungstenite::{connect_async, tungstenite::Message};

use super::provider::{
    BoxFuture, FeedState, NormalizedTick, OrderFlowProvider, ProviderCommand, ProviderEvent,
    RawDepthLevel,
};

pub mod proto {
    include!(concat!(
        env!("OUT_DIR"),
        "/com.upstox.marketdatafeederv3udapi.rpc.proto.rs"
    ));
}

const DEFAULT_AUTHORIZE_URL: &str =
    "https://api.upstox.com/v3/feed/market-data-feed/authorize";
static GUID_SEQ: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DepthMode {
    Full5,
    Full30,
}

impl DepthMode {
    pub fn from_env() -> Self {
        match env::var("UPSTOX_DEPTH_MODE")
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase()
            .as_str()
        {
            "full_d30" | "30" | "d30" => Self::Full30,
            _ => Self::Full5,
        }
    }

    pub fn wire_mode(self) -> &'static str {
        match self {
            Self::Full5 => "full",
            Self::Full30 => "full_d30",
        }
    }

    pub fn levels(self) -> usize {
        match self {
            Self::Full5 => 5,
            Self::Full30 => 30,
        }
    }
}

pub struct UpstoxV3Provider {
    client: reqwest::Client,
    token: Option<String>,
    mode: DepthMode,
    authorize_url: String,
}

impl UpstoxV3Provider {
    pub fn from_env(client: reqwest::Client) -> Self {
        let token = env::var("UPSTOX_ACCESS_TOKEN")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty());
        let authorize_url = env::var("UPSTOX_AUTHORIZE_URL")
            .ok()
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .unwrap_or_else(|| DEFAULT_AUTHORIZE_URL.to_string());
        Self {
            client,
            token,
            mode: DepthMode::from_env(),
            authorize_url,
        }
    }

    async fn fetch_authorized_uri(&self, token: &str) -> Result<String, AuthError> {
        let response = self
            .client
            .get(&self.authorize_url)
            .header(header::AUTHORIZATION, format!("Bearer {token}"))
            .header(header::ACCEPT, "application/json")
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .map_err(|err| AuthError::Transient(format!("authorize request failed: {err}")))?;

        let status = response.status();
        if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
            return Err(AuthError::Expired);
        }
        if !status.is_success() {
            let text = response.text().await.unwrap_or_default();
            return Err(AuthError::Transient(format!(
                "authorize HTTP {}: {}",
                status.as_u16(),
                text.chars().take(180).collect::<String>()
            )));
        }
        let body: serde_json::Value = response
            .json()
            .await
            .map_err(|err| AuthError::Transient(format!("invalid authorize JSON: {err}")))?;
        let uri = body
            .pointer("/data/authorized_redirect_uri")
            .or_else(|| body.pointer("/data/authorizedRedirectUri"))
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                AuthError::Transient("missing data.authorized_redirect_uri in response".into())
            })?;
        Ok(uri.to_string())
    }
}

enum AuthError {
    Expired,
    Transient(String),
}

impl OrderFlowProvider for UpstoxV3Provider {
    fn name(&self) -> &'static str {
        "upstox_v3"
    }

    fn depth_mode(&self) -> &'static str {
        self.mode.wire_mode()
    }

    fn depth_levels(&self) -> usize {
        self.mode.levels()
    }

    fn has_credentials(&self) -> bool {
        self.token.is_some()
    }

    fn run(
        &self,
        mut cmd_rx: mpsc::Receiver<ProviderCommand>,
        event_tx: mpsc::Sender<ProviderEvent>,
    ) -> BoxFuture<'_, ()> {
        Box::pin(async move {
            let Some(token) = self.token.clone() else {
                let _ = event_tx
                    .send(ProviderEvent::Status {
                        state: FeedState::TokenMissing,
                        authenticated: false,
                        detail: Some("LIVE DEPTH FEED DISCONNECTED — Set UPSTOX_ACCESS_TOKEN to enable live Level-2 depth".into()),
                    })
                    .await;
                while cmd_rx.recv().await.is_some() {}
                return;
            };

            let mut watched: HashSet<String> = HashSet::new();
            let mut backoff_secs = 1u64;

            loop {
                drain_commands_into(&mut cmd_rx, &mut watched);

                let _ = event_tx
                    .send(ProviderEvent::Status {
                        state: FeedState::Connecting,
                        authenticated: true,
                        detail: Some("Authorizing Upstox V3 market data feed".into()),
                    })
                    .await;

                let ws_uri = match self.fetch_authorized_uri(&token).await {
                    Ok(uri) => {
                        backoff_secs = 1;
                        uri
                    }
                    Err(AuthError::Expired) => {
                        let _ = event_tx
                            .send(ProviderEvent::Status {
                                state: FeedState::AuthExpired,
                                authenticated: false,
                                detail: Some("Upstox access token rejected (401/403)".into()),
                            })
                            .await;
                        wait_with_commands(&mut cmd_rx, &mut watched, Duration::from_secs(60)).await;
                        continue;
                    }
                    Err(AuthError::Transient(msg)) => {
                        let _ = event_tx
                            .send(ProviderEvent::Status {
                                state: FeedState::Disconnected,
                                authenticated: true,
                                detail: Some(msg),
                            })
                            .await;
                        wait_with_commands(
                            &mut cmd_rx,
                            &mut watched,
                            Duration::from_secs(backoff_secs),
                        )
                        .await;
                        backoff_secs = (backoff_secs * 2).min(30);
                        continue;
                    }
                };

                let ws_stream = match tokio::time::timeout(
                    Duration::from_secs(12),
                    connect_async(&ws_uri),
                )
                .await
                {
                    Ok(Ok((stream, _))) => stream,
                    Ok(Err(err)) => {
                        let _ = event_tx
                            .send(ProviderEvent::Status {
                                state: FeedState::Disconnected,
                                authenticated: true,
                                detail: Some(format!("WebSocket connect failed: {err}")),
                            })
                            .await;
                        wait_with_commands(
                            &mut cmd_rx,
                            &mut watched,
                            Duration::from_secs(backoff_secs),
                        )
                        .await;
                        backoff_secs = (backoff_secs * 2).min(30);
                        continue;
                    }
                    Err(_) => {
                        let _ = event_tx
                            .send(ProviderEvent::Status {
                                state: FeedState::Disconnected,
                                authenticated: true,
                                detail: Some("WebSocket connect timed out".into()),
                            })
                            .await;
                        wait_with_commands(
                            &mut cmd_rx,
                            &mut watched,
                            Duration::from_secs(backoff_secs),
                        )
                        .await;
                        backoff_secs = (backoff_secs * 2).min(30);
                        continue;
                    }
                };

                let _ = event_tx
                    .send(ProviderEvent::Status {
                        state: FeedState::Live,
                        authenticated: true,
                        detail: Some(format!("Connected ({})", self.mode.wire_mode())),
                    })
                    .await;

                let (mut sink, mut stream) = ws_stream.split();
                if !watched.is_empty() {
                    let keys: Vec<String> = watched.iter().cloned().collect();
                    let payload = build_control_frame("sub", self.mode.wire_mode(), &keys);
                    if sink.send(Message::Binary(payload)).await.is_err() {
                        continue;
                    }
                }

                let mut ping_interval = tokio::time::interval(Duration::from_secs(25));
                ping_interval.tick().await;

                let disconnect_reason: String;
                loop {
                    tokio::select! {
                        cmd = cmd_rx.recv() => {
                            let Some(cmd) = cmd else {
                                return;
                            };
                            match cmd {
                                ProviderCommand::Subscribe(key) => {
                                    if watched.insert(key.clone()) {
                                        let payload = build_control_frame("sub", self.mode.wire_mode(), &[key]);
                                        if let Err(err) = sink.send(Message::Binary(payload)).await {
                                            disconnect_reason = format!("send sub failed: {err}");
                                            break;
                                        }
                                    }
                                }
                                ProviderCommand::Unsubscribe(key) => {
                                    if watched.remove(&key) {
                                        let payload = build_control_frame("unsub", self.mode.wire_mode(), &[key]);
                                        if let Err(err) = sink.send(Message::Binary(payload)).await {
                                            disconnect_reason = format!("send unsub failed: {err}");
                                            break;
                                        }
                                    }
                                }
                            }
                        }
                        _ = ping_interval.tick() => {
                            if let Err(err) = sink.send(Message::Ping(Vec::new())).await {
                                disconnect_reason = format!("heartbeat failed: {err}");
                                break;
                            }
                        }
                        msg = stream.next() => {
                            match msg {
                                Some(Ok(Message::Binary(bytes))) => {
                                    if let Ok(decoded) = decode_feed_response(&bytes) {
                                        if let Some(segments) = decoded.market_info {
                                            let _ = event_tx.send(ProviderEvent::MarketInfo(segments)).await;
                                        }
                                        for tick in decoded.ticks {
                                            let _ = event_tx.send(ProviderEvent::Tick(tick)).await;
                                        }
                                    }
                                }
                                Some(Ok(Message::Ping(payload))) => {
                                    let _ = sink.send(Message::Pong(payload)).await;
                                }
                                Some(Ok(Message::Close(_))) => {
                                    disconnect_reason = "upstream closed WebSocket".into();
                                    break;
                                }
                                Some(Ok(_)) => {}
                                Some(Err(err)) => {
                                    disconnect_reason = format!("WebSocket read error: {err}");
                                    break;
                                }
                                None => {
                                    disconnect_reason = "WebSocket stream ended".into();
                                    break;
                                }
                            }
                        }
                    }
                }

                let _ = event_tx
                    .send(ProviderEvent::Status {
                        state: FeedState::Disconnected,
                        authenticated: true,
                        detail: Some(disconnect_reason),
                    })
                    .await;
                wait_with_commands(
                    &mut cmd_rx,
                    &mut watched,
                    Duration::from_secs(backoff_secs),
                )
                .await;
                backoff_secs = (backoff_secs * 2).min(30);
            }
        })
    }
}

fn drain_commands_into(cmd_rx: &mut mpsc::Receiver<ProviderCommand>, watched: &mut HashSet<String>) {
    while let Ok(cmd) = cmd_rx.try_recv() {
        match cmd {
            ProviderCommand::Subscribe(key) => {
                watched.insert(key);
            }
            ProviderCommand::Unsubscribe(key) => {
                watched.remove(&key);
            }
        }
    }
}

async fn wait_with_commands(
    cmd_rx: &mut mpsc::Receiver<ProviderCommand>,
    watched: &mut HashSet<String>,
    duration: Duration,
) {
    let deadline = tokio::time::sleep(duration);
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            _ = &mut deadline => break,
            cmd = cmd_rx.recv() => {
                match cmd {
                    Some(ProviderCommand::Subscribe(key)) => { watched.insert(key); }
                    Some(ProviderCommand::Unsubscribe(key)) => { watched.remove(&key); }
                    None => break,
                }
            }
        }
    }
}

pub fn build_control_frame(method: &str, mode: &str, keys: &[String]) -> Vec<u8> {
    let seq = GUID_SEQ.fetch_add(1, Ordering::Relaxed);
    json!({
        "guid": format!("markt-of-{seq}"),
        "method": method,
        "data": {
            "mode": mode,
            "instrumentKeys": keys,
        }
    })
    .to_string()
    .into_bytes()
}

pub struct DecodedFeedResponse {
    pub market_info: Option<HashMap<String, String>>,
    pub ticks: Vec<NormalizedTick>,
}

pub fn decode_feed_response(bytes: &[u8]) -> Result<DecodedFeedResponse, prost::DecodeError> {
    let msg = proto::FeedResponse::decode(bytes)?;
    let is_initial = msg.r#type == proto::Type::InitialFeed as i32;
    let current_ts = msg.current_ts;

    let market_info = msg.market_info.map(|info| {
        info.segment_status
            .into_iter()
            .map(|(seg, code)| (seg, market_status_label(code).to_string()))
            .collect::<HashMap<String, String>>()
    });

    let mut ticks = Vec::with_capacity(msg.feeds.len());
    for (instrument_key, feed) in msg.feeds {
        if let Some(tick) = normalize_feed(&instrument_key, feed, current_ts, is_initial) {
            ticks.push(tick);
        }
    }

    Ok(DecodedFeedResponse { market_info, ticks })
}

fn market_status_label(code: i32) -> &'static str {
    match proto::MarketStatus::try_from(code) {
        Ok(proto::MarketStatus::PreOpenStart) => "PRE_OPEN_START",
        Ok(proto::MarketStatus::PreOpenEnd) => "PRE_OPEN_END",
        Ok(proto::MarketStatus::NormalOpen) => "NORMAL_OPEN",
        Ok(proto::MarketStatus::NormalClose) => "NORMAL_CLOSE",
        Ok(proto::MarketStatus::ClosingStart) => "CLOSING_START",
        Ok(proto::MarketStatus::ClosingEnd) => "CLOSING_END",
        Err(_) => "UNKNOWN",
    }
}

fn normalize_feed(
    instrument_key: &str,
    feed: proto::Feed,
    current_ts: i64,
    is_initial: bool,
) -> Option<NormalizedTick> {
    let union = feed.feed_union?;
    match union {
        proto::feed::FeedUnion::FullFeed(full) => match full.full_feed_union? {
            proto::full_feed::FullFeedUnion::MarketFf(mff) => {
                let ltpc = mff.ltpc?;
                let mut bids = Vec::new();
                let mut asks = Vec::new();
                if let Some(level) = mff.market_level {
                    for quote in level.bid_ask_quote {
                        if quote.bid_p > 0.0 && quote.bid_q > 0 {
                            bids.push(RawDepthLevel {
                                price: quote.bid_p,
                                qty: quote.bid_q,
                                orders: None,
                            });
                        }
                        if quote.ask_p > 0.0 && quote.ask_q > 0 {
                            asks.push(RawDepthLevel {
                                price: quote.ask_p,
                                qty: quote.ask_q,
                                orders: None,
                            });
                        }
                    }
                }
                bids.sort_by(|a, b| b.price.total_cmp(&a.price));
                asks.sort_by(|a, b| a.price.total_cmp(&b.price));

                Some(NormalizedTick {
                    instrument_key: instrument_key.to_string(),
                    ts_ms: if ltpc.ltt > 0 { ltpc.ltt } else { current_ts },
                    ltp: ltpc.ltp,
                    ltq: ltpc.ltq,
                    vtt: (mff.vtt > 0).then_some(mff.vtt),
                    cp: (ltpc.cp > 0.0).then_some(ltpc.cp),
                    tbq: (mff.tbq > 0.0).then_some(mff.tbq),
                    tsq: (mff.tsq > 0.0).then_some(mff.tsq),
                    bids,
                    asks,
                    is_initial,
                })
            }
            proto::full_feed::FullFeedUnion::IndexFf(iff) => {
                let ltpc = iff.ltpc?;
                Some(NormalizedTick {
                    instrument_key: instrument_key.to_string(),
                    ts_ms: if ltpc.ltt > 0 { ltpc.ltt } else { current_ts },
                    ltp: ltpc.ltp,
                    ltq: ltpc.ltq,
                    vtt: None,
                    cp: (ltpc.cp > 0.0).then_some(ltpc.cp),
                    tbq: None,
                    tsq: None,
                    bids: Vec::new(),
                    asks: Vec::new(),
                    is_initial,
                })
            }
        },
        proto::feed::FeedUnion::Ltpc(ltpc) => Some(NormalizedTick {
            instrument_key: instrument_key.to_string(),
            ts_ms: if ltpc.ltt > 0 { ltpc.ltt } else { current_ts },
            ltp: ltpc.ltp,
            ltq: ltpc.ltq,
            vtt: None,
            cp: (ltpc.cp > 0.0).then_some(ltpc.cp),
            tbq: None,
            tsq: None,
            bids: Vec::new(),
            asks: Vec::new(),
            is_initial,
        }),
        proto::feed::FeedUnion::FirstLevelWithGreeks(flg) => {
            let ltpc = flg.ltpc?;
            let mut bids = Vec::new();
            let mut asks = Vec::new();
            if let Some(q) = flg.first_depth {
                if q.bid_p > 0.0 && q.bid_q > 0 {
                    bids.push(RawDepthLevel {
                        price: q.bid_p,
                        qty: q.bid_q,
                        orders: None,
                    });
                }
                if q.ask_p > 0.0 && q.ask_q > 0 {
                    asks.push(RawDepthLevel {
                        price: q.ask_p,
                        qty: q.ask_q,
                        orders: None,
                    });
                }
            }
            Some(NormalizedTick {
                instrument_key: instrument_key.to_string(),
                ts_ms: if ltpc.ltt > 0 { ltpc.ltt } else { current_ts },
                ltp: ltpc.ltp,
                ltq: ltpc.ltq,
                vtt: (flg.vtt > 0).then_some(flg.vtt),
                cp: (ltpc.cp > 0.0).then_some(ltpc.cp),
                tbq: None,
                tsq: None,
                bids,
                asks,
                is_initial,
            })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_official_v3_market_full_feed_protobuf() {
        let mut feeds = HashMap::new();
        feeds.insert(
            "NSE_EQ|INE002A01018".to_string(),
            proto::Feed {
                request_mode: proto::RequestMode::FullD5 as i32,
                feed_union: Some(proto::feed::FeedUnion::FullFeed(proto::FullFeed {
                    full_feed_union: Some(proto::full_feed::FullFeedUnion::MarketFf(
                        proto::MarketFullFeed {
                            ltpc: Some(proto::Ltpc {
                                ltp: 1342.50,
                                ltt: 1796378280123,
                                ltq: 250,
                                cp: 1336.50,
                                iep: None,
                            }),
                            market_level: Some(proto::MarketLevel {
                                bid_ask_quote: vec![
                                    proto::Quote {
                                        bid_q: 1200,
                                        bid_p: 1342.45,
                                        ask_q: 800,
                                        ask_p: 1342.55,
                                    },
                                    proto::Quote {
                                        bid_q: 2400,
                                        bid_p: 1342.40,
                                        ask_q: 1500,
                                        ask_p: 1342.60,
                                    },
                                ],
                            }),
                            vtt: 4512000,
                            tbq: 320000.0,
                            tsq: 280000.0,
                            ..Default::default()
                        },
                    )),
                })),
            },
        );
        let mut segment_status = HashMap::new();
        segment_status.insert("NSE_EQ".to_string(), proto::MarketStatus::NormalOpen as i32);

        let response = proto::FeedResponse {
            r#type: proto::Type::LiveFeed as i32,
            feeds,
            current_ts: 1796378280150,
            market_info: Some(proto::MarketInfo {
                segment_status,
                ..Default::default()
            }),
        };
        let encoded = response.encode_to_vec();
        let decoded = decode_feed_response(&encoded).expect("valid protobuf");

        assert_eq!(
            decoded
                .market_info
                .as_ref()
                .and_then(|m| m.get("NSE_EQ"))
                .map(String::as_str),
            Some("NORMAL_OPEN")
        );
        assert_eq!(decoded.ticks.len(), 1);
        let tick = &decoded.ticks[0];
        assert_eq!(tick.instrument_key, "NSE_EQ|INE002A01018");
        assert_eq!(tick.ltp, 1342.50);
        assert_eq!(tick.ltq, 250);
        assert_eq!(tick.vtt, Some(4512000));
        assert_eq!(tick.bids.len(), 2);
        assert_eq!(tick.bids[0].price, 1342.45);
        assert_eq!(tick.asks[0].price, 1342.55);
        assert!(!tick.is_initial);
    }

    #[test]
    fn builds_binary_v3_subscription_frame() {
        let bytes = build_control_frame("sub", "full_d30", &["NSE_FO|58875".into()]);
        let val: serde_json::Value = serde_json::from_slice(&bytes).expect("valid JSON");
        assert_eq!(val["method"], "sub");
        assert_eq!(val["data"]["mode"], "full_d30");
        assert_eq!(val["data"]["instrumentKeys"][0], "NSE_FO|58875");
    }
}
