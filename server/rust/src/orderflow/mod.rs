pub mod analytics;
pub mod provider;
pub mod upstox;

use std::{
    collections::HashMap,
    convert::Infallible,
    sync::{
        atomic::{AtomicI64, AtomicUsize, Ordering},
        Arc,
    },
    time::Duration,
};

use axum::{
    body::Body,
    extract::Request,
    http::{header, Response, StatusCode},
};
use bytes::Bytes;
use dashmap::DashMap;
use futures_util::Stream;
use serde::Serialize;
use serde_json::json;
use tokio::sync::{broadcast, mpsc, RwLock};

use analytics::{parse_iv_seconds, FootprintSnapshot, OrderBookSnapshot, OrderFlowFrame, SymbolOrderFlow};
use provider::{
    is_segment_closed, is_spot_index_key, normalize_instrument_key, segment_for_key, FeedState,
    OrderFlowProvider, ProviderCommand, ProviderEvent,
};
use upstox::UpstoxV3Provider;

#[derive(Clone)]
pub struct OrderFlowEngine {
    inner: Arc<EngineInner>,
}

struct EngineInner {
    depth_mode: &'static str,
    depth_levels: usize,
    symbols: DashMap<String, Arc<SymbolRuntime>>,
    cmd_tx: mpsc::Sender<ProviderCommand>,
    status: RwLock<FeedStatusSnapshot>,
    status_tx: broadcast::Sender<()>,
}

struct SymbolRuntime {
    instrument_key: String,
    flow: RwLock<SymbolOrderFlow>,
    tx: broadcast::Sender<Arc<String>>,
    watchers: AtomicUsize,
    candle_sec: AtomicI64,
}

#[derive(Clone, Debug, Serialize)]
pub struct FeedStatusSnapshot {
    pub provider: String,
    pub depth_mode: String,
    pub depth_levels: usize,
    pub authenticated: bool,
    pub feed_state: String,
    pub status_label: String,
    pub watched_symbols: usize,
    pub last_tick_ms: Option<i64>,
    pub segment_status: HashMap<String, String>,
    pub detail: Option<String>,
}

impl OrderFlowEngine {
    pub fn start(client: reqwest::Client) -> Self {
        let provider: Arc<dyn OrderFlowProvider> = Arc::new(UpstoxV3Provider::from_env(client));
        Self::start_with_provider(provider)
    }

    pub fn start_with_provider(provider: Arc<dyn OrderFlowProvider>) -> Self {
        let (cmd_tx, cmd_rx) = mpsc::channel::<ProviderCommand>(256);
        let (event_tx, mut event_rx) = mpsc::channel::<ProviderEvent>(2048);
        let (status_tx, _) = broadcast::channel::<()>(64);

        let initial_state = if provider.has_credentials() {
            FeedState::Connecting
        } else {
            FeedState::TokenMissing
        };

        let inner = Arc::new(EngineInner {
            depth_mode: provider.depth_mode(),
            depth_levels: provider.depth_levels(),
            symbols: DashMap::new(),
            cmd_tx,
            status: RwLock::new(FeedStatusSnapshot {
                provider: provider.name().to_string(),
                depth_mode: provider.depth_mode().to_string(),
                depth_levels: provider.depth_levels(),
                authenticated: provider.has_credentials(),
                feed_state: initial_state.as_str().to_string(),
                status_label: initial_state.label(provider.depth_levels()),
                watched_symbols: 0,
                last_tick_ms: None,
                segment_status: HashMap::new(),
                detail: None,
            }),
            status_tx,
        });

        let provider_task = provider.clone();
        tokio::spawn(async move {
            provider_task.run(cmd_rx, event_tx).await;
        });

        let engine_inner = inner.clone();
        tokio::spawn(async move {
            while let Some(event) = event_rx.recv().await {
                handle_provider_event(&engine_inner, event).await;
            }
        });

        Self { inner }
    }

    pub async fn status(&self) -> FeedStatusSnapshot {
        let mut snap = self.inner.status.read().await.clone();
        snap.watched_symbols = self
            .inner
            .symbols
            .iter()
            .filter(|entry| entry.watchers.load(Ordering::Relaxed) > 0)
            .count();
        snap
    }

    pub async fn handle_status(&self) -> Response<Body> {
        let snap = self.status().await;
        let body = serde_json::to_string(&snap).unwrap_or_else(|_| "{}".into());
        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-store")
            .header(header::CONTENT_LENGTH, body.len().to_string())
            .header("x-content-type-options", "nosniff")
            .body(Body::from(body))
            .expect("valid orderflow status response")
    }

    pub async fn handle_stream(&self, req: Request) -> Response<Body> {
        let query = req.uri().query().unwrap_or("");
        let params: HashMap<String, String> = url::form_urlencoded::parse(query.as_bytes())
            .into_owned()
            .collect();
        let symbol_id = params.get("id").cloned().unwrap_or_default();
        let candle_sec = parse_iv_seconds(params.get("iv").map(String::as_str));

        if symbol_id.trim().is_empty() {
            let err = json!({"error": "missing_id", "message": "Query parameter `id` is required"}).to_string();
            return Response::builder()
                .status(StatusCode::BAD_REQUEST)
                .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
                .body(Body::from(err))
                .expect("valid error response");
        }

        let Some(instrument_key) = normalize_instrument_key(&symbol_id) else {
            let frame = static_notice_frame(
                &symbol_id,
                "",
                "UNSUPPORTED_FEED",
                "NO EXCHANGE DEPTH FOR FEED",
                self.inner.depth_mode,
                self.inner.depth_levels,
                false,
                Some("Order book & order flow require an NSE/BSE Equity or Futures symbol".into()),
            );
            return single_snapshot_sse(frame);
        };

        if is_spot_index_key(&instrument_key) {
            let frame = static_notice_frame(
                &symbol_id,
                &instrument_key,
                "SPOT_INDEX",
                "NO ORDER BOOK FOR SPOT INDEX",
                self.inner.depth_mode,
                self.inner.depth_levels,
                true,
                Some("No exchange order book for spot index — switch to Futures or Equity".into()),
            );
            return single_snapshot_sse(frame);
        }

        let runtime = self
            .inner
            .symbols
            .entry(instrument_key.clone())
            .or_insert_with(|| {
                let (tx, _) = broadcast::channel::<Arc<String>>(256);
                Arc::new(SymbolRuntime {
                    instrument_key: instrument_key.clone(),
                    flow: RwLock::new(SymbolOrderFlow::new(
                        symbol_id.clone(),
                        instrument_key.clone(),
                    )),
                    tx,
                    watchers: AtomicUsize::new(0),
                    candle_sec: AtomicI64::new(candle_sec),
                })
            })
            .clone();

        runtime.candle_sec.store(candle_sec, Ordering::Relaxed);
        let prev_watchers = runtime.watchers.fetch_add(1, Ordering::SeqCst);
        if prev_watchers == 0 {
            let _ = self
                .inner
                .cmd_tx
                .send(ProviderCommand::Subscribe(instrument_key.clone()))
                .await;
        }

        let guard = WatcherGuard {
            engine: self.inner.clone(),
            runtime: runtime.clone(),
            instrument_key: instrument_key.clone(),
        };

        let rx = runtime.tx.subscribe();
        let mut status_rx = self.inner.status_tx.subscribe();
        let initial_json = build_frame_json(&self.inner, &runtime).await;

        let stream = async_stream_sse(guard, initial_json, rx, move || {
            status_rx.try_recv().ok()
        });

        Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-cache, no-transform")
            .header("x-accel-buffering", "no")
            .body(Body::from_stream(stream))
            .expect("valid orderflow SSE response")
    }
}

struct WatcherGuard {
    engine: Arc<EngineInner>,
    runtime: Arc<SymbolRuntime>,
    instrument_key: String,
}

impl Drop for WatcherGuard {
    fn drop(&mut self) {
        let prev = self.runtime.watchers.fetch_sub(1, Ordering::SeqCst);
        if prev == 1 {
            let tx = self.engine.cmd_tx.clone();
            let key = self.instrument_key.clone();
            tokio::spawn(async move {
                let _ = tx.send(ProviderCommand::Unsubscribe(key)).await;
            });
        }
    }
}

fn async_stream_sse<F>(
    guard: WatcherGuard,
    initial_json: Arc<String>,
    mut rx: broadcast::Receiver<Arc<String>>,
    _poll_status: F,
) -> impl Stream<Item = Result<Bytes, Infallible>> + Send + 'static
where
    F: FnMut() -> Option<()> + Send + 'static,
{
    let mut status_rx = guard.engine.status_tx.subscribe();
    let (out_tx, out_rx) = mpsc::channel::<Bytes>(128);

    tokio::spawn(async move {
        let _guard = guard;
        let first = format!("event: snapshot\ndata: {}\n\n", initial_json);
        if out_tx.send(Bytes::from(first)).await.is_err() {
            return;
        }

        let mut keepalive = tokio::time::interval(Duration::from_secs(15));
        keepalive.tick().await;

        loop {
            tokio::select! {
                _ = out_tx.closed() => break,
                _ = keepalive.tick() => {
                    if out_tx.send(Bytes::from_static(b": ping\n\n")).await.is_err() {
                        break;
                    }
                }
                res = status_rx.recv() => {
                    if res.is_ok() {
                        let json = build_frame_json(&_guard.engine, &_guard.runtime).await;
                        let msg = format!("event: frame\ndata: {}\n\n", json);
                        if out_tx.send(Bytes::from(msg)).await.is_err() {
                            break;
                        }
                    }
                }
                res = rx.recv() => {
                    match res {
                        Ok(json) => {
                            let msg = format!("event: frame\ndata: {}\n\n", json);
                            if out_tx.send(Bytes::from(msg)).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Lagged(_)) => {
                            let json = build_frame_json(&_guard.engine, &_guard.runtime).await;
                            let msg = format!("event: snapshot\ndata: {}\n\n", json);
                            if out_tx.send(Bytes::from(msg)).await.is_err() {
                                break;
                            }
                        }
                        Err(broadcast::error::RecvError::Closed) => break,
                    }
                }
            }
        }
    });

    futures_util::stream::unfold(out_rx, |mut rx| async move {
        rx.recv().await.map(|chunk| (Ok(chunk), rx))
    })
}

fn single_snapshot_sse(frame: OrderFlowFrame) -> Response<Body> {
    let data = serde_json::to_string(&frame).unwrap_or_else(|_| "{}".into());
    let payload = format!("event: snapshot\ndata: {data}\n\n");
    let (tx, rx) = mpsc::channel::<Bytes>(8);
    tokio::spawn(async move {
        if tx.send(Bytes::from(payload)).await.is_err() {
            return;
        }
        let mut keepalive = tokio::time::interval(Duration::from_secs(20));
        keepalive.tick().await;
        loop {
            tokio::select! {
                _ = tx.closed() => break,
                _ = keepalive.tick() => {
                    if tx.send(Bytes::from_static(b": ping\n\n")).await.is_err() {
                        break;
                    }
                }
            }
        }
    });
    let stream = futures_util::stream::unfold(rx, |mut rx| async move {
        rx.recv().await.map(|chunk| (Ok::<Bytes, Infallible>(chunk), rx))
    });

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-cache, no-transform")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(stream))
        .expect("valid static SSE response")
}

#[allow(clippy::too_many_arguments)]
fn static_notice_frame(
    symbol_id: &str,
    instrument_key: &str,
    feed_state: &str,
    status_label: &str,
    depth_mode: &str,
    depth_levels: usize,
    is_spot_index: bool,
    detail: Option<String>,
) -> OrderFlowFrame {
    OrderFlowFrame {
        symbol_id: symbol_id.to_string(),
        instrument_key: instrument_key.to_string(),
        feed_state: feed_state.to_string(),
        status_label: status_label.to_string(),
        depth_mode: depth_mode.to_string(),
        depth_levels,
        is_spot_index,
        ltp: None,
        prev_close: None,
        last_tick_ms: None,
        book: OrderBookSnapshot {
            imbalance_ratio: 0.5,
            ..Default::default()
        },
        tape: Vec::new(),
        rolling_avg_qty: 0.0,
        session_cvd: 0,
        footprint: FootprintSnapshot {
            candle_sec: 60,
            ..Default::default()
        },
        absorption: None,
        segment_status: None,
        detail,
    }
}

async fn handle_provider_event(inner: &Arc<EngineInner>, event: ProviderEvent) {
    match event {
        ProviderEvent::Status {
            state,
            authenticated,
            detail,
        } => {
            {
                let mut status = inner.status.write().await;
                status.authenticated = authenticated;
                status.feed_state = state.as_str().to_string();
                status.status_label = state.label(inner.depth_levels);
                status.detail = detail;
            }
            let _ = inner.status_tx.send(());
        }
        ProviderEvent::MarketInfo(segments) => {
            {
                let mut status = inner.status.write().await;
                status.segment_status = segments.clone();
                if !segments.is_empty()
                    && segments.values().all(|s| is_segment_closed(s.as_str()))
                {
                    status.feed_state = FeedState::MarketClosed.as_str().to_string();
                    status.status_label = FeedState::MarketClosed.label(inner.depth_levels);
                }
            }
            let _ = inner.status_tx.send(());
        }
        ProviderEvent::Tick(tick) => {
            if tick.ts_ms > 0 {
                let mut status = inner.status.write().await;
                status.last_tick_ms = Some(tick.ts_ms);
            }
            if let Some(runtime) = inner.symbols.get(&tick.instrument_key) {
                let changed = {
                    let mut flow = runtime.flow.write().await;
                    flow.apply_tick(&tick, inner.depth_levels)
                };
                if changed && runtime.tx.receiver_count() > 0 {
                    let json = build_frame_json(inner, &runtime).await;
                    let _ = runtime.tx.send(json);
                }
            }
        }
    }
}

async fn build_frame_json(inner: &EngineInner, runtime: &SymbolRuntime) -> Arc<String> {
    let status = inner.status.read().await.clone();
    let seg_key = segment_for_key(&runtime.instrument_key);
    let seg_status = seg_key.and_then(|s| status.segment_status.get(s).cloned());

    let (effective_state, effective_label) = match seg_status.as_deref() {
        Some(s)
            if matches!(
                status.feed_state.as_str(),
                "LIVE" | "MARKET_CLOSED"
            ) && is_segment_closed(s) =>
        {
            (
                FeedState::MarketClosed.as_str().to_string(),
                FeedState::MarketClosed.label(inner.depth_levels),
            )
        }
        Some(s)
            if matches!(
                status.feed_state.as_str(),
                "LIVE" | "MARKET_CLOSED"
            ) && !is_segment_closed(s) =>
        {
            (
                FeedState::Live.as_str().to_string(),
                FeedState::Live.label(inner.depth_levels),
            )
        }
        _ => (status.feed_state.clone(), status.status_label.clone()),
    };

    let candle_sec = runtime.candle_sec.load(Ordering::Relaxed);
    let flow = runtime.flow.read().await;
    let frame = flow.to_frame(
        &effective_state,
        &effective_label,
        inner.depth_mode,
        inner.depth_levels,
        candle_sec,
        seg_status,
        status.detail.clone(),
    );
    Arc::new(serde_json::to_string(&frame).unwrap_or_else(|_| "{}".into()))
}
