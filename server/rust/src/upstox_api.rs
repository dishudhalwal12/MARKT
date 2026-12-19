use std::{
    collections::{HashMap, HashSet},
    env,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

use axum::{
    body::{to_bytes, Body},
    extract::Request,
    http::{header, Method, Response, StatusCode},
};
use dashmap::DashMap;
use futures_util::stream::{self, StreamExt};
use reqwest::header as req_header;
use serde_json::{json, Value};

use crate::paper::Paper;

const UPSTOX_REST_BASE: &str = "https://api.upstox.com/v2";
const UPSTOX_SANDBOX_BASE: &str = "https://api-sandbox.upstox.com/v3";
const IPO_CACHE_TTL: Duration = Duration::from_secs(90);
const NEWS_CACHE_TTL: Duration = Duration::from_secs(60);
const MAX_NEWS_KEYS_PER_REQ: usize = 30;

pub const DEFAULT_NEWS_PRESETS: [(&str, &str); 20] = [
    ("NSE_EQ|INE002A01018", "RELIANCE"),
    ("NSE_EQ|INE040A01034", "HDFCBANK"),
    ("NSE_EQ|INE090A01021", "ICICIBANK"),
    ("NSE_EQ|INE009A01021", "INFY"),
    ("NSE_EQ|INE467B01029", "TCS"),
    ("NSE_EQ|INE062A01020", "SBIN"),
    ("NSE_EQ|INE742F01042", "ADANIPORTS"),
    ("NSE_EQ|INE075A01022", "WIPRO"),
    ("NSE_EQ|INE018A01030", "LT"),
    ("NSE_EQ|INE397D01024", "BHARTIARTL"),
    ("NSE_EQ|INE154A01025", "ITC"),
    ("NSE_EQ|INE238A01034", "AXISBANK"),
    ("NSE_EQ|INE237A01036", "KOTAKBANK"),
    ("NSE_EQ|INE030A01027", "HINDUNILVR"),
    ("NSE_EQ|INE296A01032", "BAJFINANCE"),
    ("NSE_EQ|INE585B01010", "MARUTI"),
    ("NSE_EQ|INE081A01020", "TATASTEEL"),
    ("NSE_EQ|INE044A01036", "SUNPHARMA"),
    ("NSE_EQ|INE752E01010", "POWERGRID"),
    ("NSE_EQ|INE733E01010", "NTPC"),
];

#[derive(Clone)]
pub struct UpstoxApi {
    inner: Arc<UpstoxApiInner>,
}

struct UpstoxApiInner {
    client: reqwest::Client,
    paper: Paper,
    access_token: Option<String>,
    sandbox_token: Option<String>,
    cache: DashMap<String, CachedJson>,
}

#[derive(Clone)]
struct CachedJson {
    value: Value,
    expires_at: Instant,
}

impl UpstoxApi {
    pub fn from_env(client: reqwest::Client, paper: Paper) -> Self {
        let access_token = env::var("UPSTOX_ACCESS_TOKEN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let sandbox_token = env::var("UPSTOX_SANDBOX_TOKEN")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        Self {
            inner: Arc::new(UpstoxApiInner {
                client,
                paper,
                access_token,
                sandbox_token,
                cache: DashMap::new(),
            }),
        }
    }

    pub async fn handle_upstox(&self, req: Request) -> Response<Body> {
        let path = req.uri().path().to_string();
        let query = req.uri().query().unwrap_or("").to_string();
        if req.method() != Method::GET {
            return json_resp(
                StatusCode::METHOD_NOT_ALLOWED,
                json!({ "error": "method_not_allowed", "message": "Only GET is supported" }),
            );
        }
        if path == "/api/upstox/ipos" {
            return self.handle_ipo_list(&query).await;
        }
        if let Some(id) = path.strip_prefix("/api/upstox/ipos/") {
            let clean = id.trim_matches('/');
            if !clean.is_empty() && !clean.contains('/') {
                return self.handle_ipo_detail(clean).await;
            }
        }
        if path == "/api/upstox/news" {
            return self.handle_news(&query).await;
        }
        json_resp(
            StatusCode::NOT_FOUND,
            json!({ "error": "not_found", "message": "Unknown Upstox endpoint" }),
        )
    }

    pub async fn handle_sandbox(&self, req: Request) -> Response<Body> {
        let method = req.method().clone();
        let path = req.uri().path().to_string();

        match (method, path.as_str()) {
            (Method::GET, "/api/sandbox/status") => json_resp(
                StatusCode::OK,
                json!({
                    "configured": self.inner.sandbox_token.is_some(),
                    "base_url": UPSTOX_SANDBOX_BASE,
                }),
            ),
            (Method::POST, "/api/sandbox/orders") => match read_json_body(req).await {
                Ok(body) => self.handle_sandbox_place(&body).await,
                Err(resp) => resp,
            },
            (Method::PUT, p) | (Method::PATCH, p) if p.starts_with("/api/sandbox/orders/") => {
                let id = p.trim_start_matches("/api/sandbox/orders/").trim_matches('/');
                if id.is_empty() {
                    return json_resp(
                        StatusCode::NOT_FOUND,
                        json!({ "error": "not_found", "message": "Missing order_id" }),
                    );
                }
                match read_json_body(req).await {
                    Ok(body) => self.handle_sandbox_modify(id, &body).await,
                    Err(resp) => resp,
                }
            }
            (Method::DELETE, p) if p.starts_with("/api/sandbox/orders/") => {
                let id = p.trim_start_matches("/api/sandbox/orders/").trim_matches('/');
                if id.is_empty() {
                    return json_resp(
                        StatusCode::NOT_FOUND,
                        json!({ "error": "not_found", "message": "Missing order_id" }),
                    );
                }
                self.handle_sandbox_cancel(id).await
            }
            _ => json_resp(
                StatusCode::NOT_FOUND,
                json!({ "error": "not_found", "message": "Unknown sandbox endpoint" }),
            ),
        }
    }

    // ------------------------------------------------------------------ IPOs
    async fn handle_ipo_list(&self, query: &str) -> Response<Body> {
        let Some(token) = self.inner.access_token.as_deref() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "error": "token_missing",
                    "message": "Set UPSTOX_ACCESS_TOKEN in .env to load live Upstox IPOs."
                }),
            );
        };

        let params = parse_query(query);
        let status = match params.get("status").map(|s| s.to_ascii_lowercase()).as_deref() {
            Some("upcoming") => "upcoming",
            Some("closed") => "closed",
            Some("listed") => "listed",
            _ => "open",
        };
        let issue_type = match params
            .get("issue_type")
            .map(|s| s.to_ascii_lowercase())
            .as_deref()
        {
            Some("regular") => Some("regular"),
            Some("sme") => Some("sme"),
            _ => None,
        };
        let page_number = params
            .get("page_number")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(1, 100);
        let records = params
            .get("records")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(30)
            .clamp(1, 50);

        let cache_key = format!(
            "ipo:list:{status}:{}:{page_number}:{records}",
            issue_type.unwrap_or("all")
        );
        if let Some(cached) = self.cache_get(&cache_key) {
            return json_resp(StatusCode::OK, cached);
        }

        let mut url = format!(
            "{UPSTOX_REST_BASE}/ipos?status={status}&page_number={page_number}&records={records}"
        );
        if let Some(kind) = issue_type {
            url.push_str(&format!("&issue_type={kind}"));
        }

        let raw = match self.upstox_get_json(&url, token).await {
            Ok(v) => v,
            Err((code, body)) => return json_resp(code, body),
        };

        let items = raw
            .get("data")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();

        // Concurrently enrich each item with its cached `/v2/ipos/{id}` fields
        // (lot_size, minimum_quantity, listing_price) without fabricating values.
        let enriched: Vec<Value> = stream::iter(items.into_iter().map(|mut item| async move {
            let id = item
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if !id.is_empty() {
                if let Ok(detail_resp) = self.fetch_ipo_detail_cached(&id, token).await {
                    if let Some(detail) = detail_resp.get("data") {
                        merge_ipo_summary_fields(&mut item, detail);
                    }
                }
            }
            item
        }))
        .buffer_unordered(6)
        .collect()
        .await;

        let out = json!({
            "status": "success",
            "data": enriched,
            "meta_data": raw.get("meta_data").cloned().unwrap_or_else(|| json!({})),
            "fetched_at_ms": now_ms(),
        });
        self.cache_put(cache_key, out.clone(), IPO_CACHE_TTL);
        json_resp(StatusCode::OK, out)
    }

    async fn handle_ipo_detail(&self, id: &str) -> Response<Body> {
        let Some(token) = self.inner.access_token.as_deref() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "error": "token_missing",
                    "message": "Set UPSTOX_ACCESS_TOKEN in .env to load IPO details."
                }),
            );
        };
        match self.fetch_ipo_detail_cached(id, token).await {
            Ok(val) => json_resp(StatusCode::OK, val),
            Err((code, body)) => json_resp(code, body),
        }
    }

    async fn fetch_ipo_detail_cached(
        &self,
        id: &str,
        token: &str,
    ) -> Result<Value, (StatusCode, Value)> {
        let cache_key = format!("ipo:detail:{id}");
        if let Some(cached) = self.cache_get(&cache_key) {
            return Ok(cached);
        }
        let url = format!("{UPSTOX_REST_BASE}/ipos/{id}");
        let val = self.upstox_get_json(&url, token).await?;
        self.cache_put(cache_key, val.clone(), IPO_CACHE_TTL);
        Ok(val)
    }

    // ------------------------------------------------------------------ News
    async fn handle_news(&self, query: &str) -> Response<Body> {
        let Some(token) = self.inner.access_token.as_deref() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "error": "token_missing",
                    "message": "Set UPSTOX_ACCESS_TOKEN in .env to load live Upstox market news."
                }),
            );
        };

        let params = parse_query(query);
        let page_number = params
            .get("page_number")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(1)
            .clamp(1, 50);
        let page_size = params
            .get("page_size")
            .and_then(|s| s.parse::<u32>().ok())
            .unwrap_or(50)
            .clamp(1, 100);

        let requested_raw = params
            .get("instrument_keys")
            .map(String::as_str)
            .unwrap_or("");
        let include_defaults = params.get("include_defaults").map(String::as_str) == Some("1");
        let keys = normalize_instrument_key_list(requested_raw);
        let mut effective_keys = if keys.is_empty() || include_defaults {
            DEFAULT_NEWS_PRESETS
                .iter()
                .map(|(k, _)| (*k).to_string())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        for k in keys {
            if !effective_keys.contains(&k) {
                effective_keys.push(k);
            }
        }

        let cache_key = format!(
            "news:{}:{page_number}:{page_size}",
            effective_keys.join(",")
        );
        if let Some(cached) = self.cache_get(&cache_key) {
            return json_resp(StatusCode::OK, cached);
        }

        let chunks: Vec<Vec<String>> = effective_keys
            .chunks(MAX_NEWS_KEYS_PER_REQ)
            .map(|c| c.to_vec())
            .collect();

        let results: Vec<Result<Value, (StatusCode, Value)>> =
            stream::iter(chunks.into_iter().map(|chunk| async move {
                let joined = chunk.join(",");
                let url = format!(
                    "{UPSTOX_REST_BASE}/news?category=instrument_keys&instrument_keys={}&page_number={page_number}&page_size={page_size}",
                    url::form_urlencoded::byte_serialize(joined.as_bytes()).collect::<String>()
                );
                self.upstox_get_json(&url, token).await
            }))
            .buffer_unordered(4)
            .collect()
            .await;

        let mut payloads = Vec::new();
        for res in results {
            match res {
                Ok(val) => payloads.push(val),
                Err((code, body)) => return json_resp(code, body),
            }
        }

        let articles = merge_and_sort_news(&payloads);
        let presets: Vec<Value> = DEFAULT_NEWS_PRESETS
            .iter()
            .map(|(k, t)| json!({ "instrument_key": k, "symbol_id": format!("upstox:{k}"), "ticker": t }))
            .collect();

        let out = json!({
            "status": "success",
            "articles": articles,
            "tracked_keys": effective_keys,
            "default_presets": presets,
            "fetched_at_ms": now_ms(),
        });
        self.cache_put(cache_key, out.clone(), NEWS_CACHE_TTL);
        json_resp(StatusCode::OK, out)
    }

    // ------------------------------------------------------------------ Sandbox
    async fn handle_sandbox_place(&self, body: &Value) -> Response<Body> {
        let Some(token) = self.inner.sandbox_token.as_deref() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "error": "sandbox_token_missing",
                    "message": "Set UPSTOX_SANDBOX_TOKEN in .env to place Upstox Sandbox orders."
                }),
            );
        };

        let validated = match self.inner.paper.precheck_order(body).await {
            Ok(v) => v,
            Err(err) => return json_resp(err.status, err.body),
        };

        let payload = build_sandbox_place_payload(&validated);
        let url = format!("{UPSTOX_SANDBOX_BASE}/order/place");
        let started = Instant::now();
        let (status, raw) = match self.upstox_send_json(Method::POST, &url, token, Some(&payload)).await {
            Ok(res) => res,
            Err((code, err_body)) => return json_resp(code, err_body),
        };
        let elapsed_ms = started.elapsed().as_millis() as i64;

        let ok = status.is_success()
            && raw.get("status").and_then(Value::as_str) == Some("success");
        if !ok {
            let (err_code, err_msg) = extract_upstox_error(&raw, status);
            return json_resp(
                if status.is_client_error() || status.is_server_error() {
                    status
                } else {
                    StatusCode::BAD_REQUEST
                },
                json!({
                    "error": err_code,
                    "message": err_msg,
                    "upstox": raw,
                }),
            );
        }

        let order_id = raw
            .pointer("/data/order_ids/0")
            .or_else(|| raw.pointer("/data/order_id"))
            .and_then(Value::as_str)
            .map(str::to_string);
        let latency_ms = raw
            .pointer("/metadata/latency")
            .and_then(Value::as_i64)
            .unwrap_or(elapsed_ms);

        match self
            .inner
            .paper
            .record_external_order(validated, "upstox_sandbox", order_id.clone(), Some(latency_ms))
            .await
        {
            Ok(mut out) => {
                out["upstox"] = json!({
                    "order_id": order_id,
                    "latency_ms": latency_ms,
                    "raw": raw,
                });
                json_resp(StatusCode::OK, out)
            }
            Err(err) => json_resp(err.status, err.body),
        }
    }

    async fn handle_sandbox_modify(&self, id: &str, body: &Value) -> Response<Body> {
        let Some(token) = self.inner.sandbox_token.as_deref() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "error": "sandbox_token_missing",
                    "message": "Set UPSTOX_SANDBOX_TOKEN in .env to modify Upstox Sandbox orders."
                }),
            );
        };
        let order = match self.inner.paper.order_by_any_id(id) {
            Ok(Some(o)) => o,
            Ok(None) => {
                return json_resp(
                    StatusCode::NOT_FOUND,
                    json!({ "error": "not_found", "message": "Order not found" }),
                );
            }
            Err(err) => return json_resp(err.status, err.body),
        };
        let ext_id = order
            .external_order_id
            .clone()
            .unwrap_or_else(|| order.id.clone());

        let new_price = body
            .get("price")
            .and_then(Value::as_f64)
            .or(order.price)
            .unwrap_or(0.0);
        let new_trigger = body
            .get("trigger")
            .and_then(Value::as_f64)
            .or(order.trigger)
            .unwrap_or(0.0);
        let qty = body
            .get("qty")
            .and_then(Value::as_i64)
            .filter(|q| *q > 0)
            .unwrap_or(order.qty);
        let market_protection = if matches!(order.order_type.as_str(), "MARKET" | "SL-M") {
            -1
        } else {
            0
        };

        let payload = json!({
            "order_id": ext_id,
            "quantity": qty,
            "validity": "DAY",
            "price": new_price,
            "order_type": order.order_type,
            "disclosed_quantity": 0,
            "trigger_price": new_trigger,
            "market_protection": market_protection,
        });

        let url = format!("{UPSTOX_SANDBOX_BASE}/order/modify");
        let started = Instant::now();
        let (status, raw) = match self.upstox_send_json(Method::PUT, &url, token, Some(&payload)).await {
            Ok(res) => res,
            Err((code, err_body)) => return json_resp(code, err_body),
        };
        let elapsed_ms = started.elapsed().as_millis() as i64;
        let ok = status.is_success()
            && raw.get("status").and_then(Value::as_str) == Some("success");
        if !ok {
            let (err_code, err_msg) = extract_upstox_error(&raw, status);
            return json_resp(
                if status.is_client_error() || status.is_server_error() {
                    status
                } else {
                    StatusCode::BAD_REQUEST
                },
                json!({ "error": err_code, "message": err_msg, "upstox": raw }),
            );
        }

        match self.inner.paper.modify_order(&order.id, body).await {
            Ok(mut out) => {
                out["upstox"] = json!({
                    "order_id": ext_id,
                    "latency_ms": raw.pointer("/metadata/latency").and_then(Value::as_i64).unwrap_or(elapsed_ms),
                    "raw": raw,
                });
                json_resp(StatusCode::OK, out)
            }
            Err(err) => json_resp(err.status, err.body),
        }
    }

    async fn handle_sandbox_cancel(&self, id: &str) -> Response<Body> {
        let Some(token) = self.inner.sandbox_token.as_deref() else {
            return json_resp(
                StatusCode::SERVICE_UNAVAILABLE,
                json!({
                    "error": "sandbox_token_missing",
                    "message": "Set UPSTOX_SANDBOX_TOKEN in .env to cancel Upstox Sandbox orders."
                }),
            );
        };
        let order = match self.inner.paper.order_by_any_id(id) {
            Ok(Some(o)) => o,
            Ok(None) => {
                return json_resp(
                    StatusCode::NOT_FOUND,
                    json!({ "error": "not_found", "message": "Order not found" }),
                );
            }
            Err(err) => return json_resp(err.status, err.body),
        };
        let ext_id = order
            .external_order_id
            .clone()
            .unwrap_or_else(|| order.id.clone());

        let url = format!(
            "{UPSTOX_SANDBOX_BASE}/order/cancel?order_id={}",
            url::form_urlencoded::byte_serialize(ext_id.as_bytes()).collect::<String>()
        );
        let started = Instant::now();
        let (status, raw) = match self.upstox_send_json(Method::DELETE, &url, token, None).await {
            Ok(res) => res,
            Err((code, err_body)) => return json_resp(code, err_body),
        };
        let elapsed_ms = started.elapsed().as_millis() as i64;
        let ok = status.is_success()
            && raw.get("status").and_then(Value::as_str) == Some("success");
        if !ok {
            let (err_code, err_msg) = extract_upstox_error(&raw, status);
            return json_resp(
                if status.is_client_error() || status.is_server_error() {
                    status
                } else {
                    StatusCode::BAD_REQUEST
                },
                json!({ "error": err_code, "message": err_msg, "upstox": raw }),
            );
        }

        match self.inner.paper.cancel_order(&order.id).await {
            Ok(mut out) => {
                out["upstox"] = json!({
                    "order_id": ext_id,
                    "latency_ms": raw.pointer("/metadata/latency").and_then(Value::as_i64).unwrap_or(elapsed_ms),
                    "raw": raw,
                });
                json_resp(StatusCode::OK, out)
            }
            Err(err) => json_resp(err.status, err.body),
        }
    }

    // ------------------------------------------------------------------ HTTP & cache helpers
    fn cache_get(&self, key: &str) -> Option<Value> {
        let entry = self.inner.cache.get(key)?;
        if entry.expires_at > Instant::now() {
            Some(entry.value.clone())
        } else {
            drop(entry);
            self.inner.cache.remove(key);
            None
        }
    }

    fn cache_put(&self, key: String, value: Value, ttl: Duration) {
        self.inner.cache.insert(
            key,
            CachedJson {
                value,
                expires_at: Instant::now() + ttl,
            },
        );
    }

    async fn upstox_get_json(&self, url: &str, token: &str) -> Result<Value, (StatusCode, Value)> {
        let (status, val) = self.upstox_send_json(Method::GET, url, token, None).await?;
        if !status.is_success() {
            let (code, msg) = extract_upstox_error(&val, status);
            return Err((status, json!({ "error": code, "message": msg, "upstox": val })));
        }
        Ok(val)
    }

    async fn upstox_send_json(
        &self,
        method: Method,
        url: &str,
        token: &str,
        body: Option<&Value>,
    ) -> Result<(StatusCode, Value), (StatusCode, Value)> {
        let mut req = self
            .inner
            .client
            .request(method, url)
            .header(req_header::AUTHORIZATION, format!("Bearer {token}"))
            .header(req_header::ACCEPT, "application/json")
            .timeout(Duration::from_secs(10));
        if let Some(payload) = body {
            req = req
                .header(req_header::CONTENT_TYPE, "application/json")
                .json(payload);
        }
        let response = req.send().await.map_err(|err| {
            (
                StatusCode::BAD_GATEWAY,
                json!({ "error": "upstream_unreachable", "message": err.to_string() }),
            )
        })?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        let val = serde_json::from_str::<Value>(&text)
            .unwrap_or_else(|_| json!({ "raw": text }));
        Ok((status, val))
    }
}

pub fn merge_ipo_summary_fields(item: &mut Value, detail: &Value) {
    let Some(obj) = item.as_object_mut() else {
        return;
    };
    for key in [
        "lot_size",
        "minimum_quantity",
        "listing_price",
        "listing_exchange",
        "cut_off_price",
        "face_value",
    ] {
        if let Some(val) = detail.get(key) {
            obj.insert(key.to_string(), val.clone());
        }
    }
    let lot_qty = detail
        .get("lot_size")
        .and_then(Value::as_i64)
        .or_else(|| detail.get("minimum_quantity").and_then(Value::as_i64));
    let max_price = obj.get("maximum_price").and_then(Value::as_f64);
    if let (Some(qty), Some(px)) = (lot_qty, max_price) {
        if qty > 0 && px > 0.0 {
            obj.insert("min_investment".into(), json!((qty as f64) * px));
        }
    }
    if let (Some(list_px), Some(issue_px)) = (
        detail.get("listing_price").and_then(Value::as_f64),
        max_price,
    ) {
        if list_px > 0.0 && issue_px > 0.0 {
            let gain_pct = ((list_px - issue_px) / issue_px) * 100.0;
            obj.insert("listing_gain_pct".into(), json!((gain_pct * 100.0).round() / 100.0));
        }
    }
}

pub fn normalize_instrument_key_list(raw: &str) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for part in raw.split(',') {
        let trimmed = part.trim();
        if trimmed.is_empty() {
            continue;
        }
        let key = trimmed.strip_prefix("upstox:").unwrap_or(trimmed).trim();
        if !key.is_empty() && key.contains('|') && seen.insert(key.to_string()) {
            out.push(key.to_string());
        }
    }
    out
}

fn preset_ticker_for(key: &str) -> Option<&'static str> {
    DEFAULT_NEWS_PRESETS
        .iter()
        .find(|(k, _)| *k == key)
        .map(|(_, t)| *t)
}

pub fn merge_and_sort_news(payloads: &[Value]) -> Vec<Value> {
    let mut by_dedup: HashMap<(String, i64), Value> = HashMap::new();

    for payload in payloads {
        let Some(map) = payload.get("data").and_then(Value::as_object) else {
            continue;
        };
        for (inst_key, arr) in map {
            let Some(rows) = arr.as_array() else { continue };
            for row in rows {
                let heading = row.get("heading").and_then(Value::as_str).unwrap_or("").trim();
                if heading.is_empty() {
                    continue;
                }
                let published_time = row.get("published_time").and_then(Value::as_i64).unwrap_or(0);
                let dedup_key = (heading.to_ascii_lowercase(), published_time);
                let ticker = preset_ticker_for(inst_key)
                    .map(str::to_string)
                    .unwrap_or_else(|| inst_key.split('|').last().unwrap_or(inst_key).to_string());
                let symbol_id = format!("upstox:{inst_key}");

                if let Some(existing) = by_dedup.get_mut(&dedup_key) {
                    if let Some(keys) = existing.get_mut("instrument_keys").and_then(Value::as_array_mut) {
                        if !keys.iter().any(|k| k.as_str() == Some(inst_key)) {
                            keys.push(json!(inst_key));
                        }
                    }
                    if let Some(tickers) = existing.get_mut("tickers").and_then(Value::as_array_mut) {
                        if !tickers.iter().any(|t| t.as_str() == Some(&ticker)) {
                            tickers.push(json!(ticker));
                        }
                    }
                } else {
                    by_dedup.insert(
                        dedup_key,
                        json!({
                            "heading": heading,
                            "summary": row.get("summary").and_then(Value::as_str).unwrap_or(""),
                            "thumbnail": row.get("thumbnail").cloned().unwrap_or(Value::Null),
                            "article_link": row.get("article_link").and_then(Value::as_str).unwrap_or(""),
                            "published_time": published_time,
                            "primary_key": inst_key,
                            "primary_symbol_id": symbol_id,
                            "primary_ticker": ticker,
                            "instrument_keys": [inst_key],
                            "tickers": [ticker],
                        }),
                    );
                }
            }
        }
    }

    let mut list: Vec<Value> = by_dedup.into_values().collect();
    list.sort_by(|a, b| {
        let ta = a.get("published_time").and_then(Value::as_i64).unwrap_or(0);
        let tb = b.get("published_time").and_then(Value::as_i64).unwrap_or(0);
        tb.cmp(&ta)
    });
    list
}

pub fn build_sandbox_place_payload(validated: &crate::paper::engine::ValidatedOrder) -> Value {
    let instrument_token = validated
        .symbol_id
        .strip_prefix("upstox:")
        .unwrap_or(&validated.symbol_id);
    let product = if validated.product == "CNC" { "D" } else { "I" };
    let is_market_or_slm = matches!(validated.order_type.as_str(), "MARKET" | "SL-M");
    let price = if is_market_or_slm {
        0.0
    } else {
        validated.price.unwrap_or(0.0)
    };
    let trigger_price = validated.trigger.unwrap_or(0.0);
    let market_protection = if is_market_or_slm { -1 } else { 0 };

    json!({
        "quantity": validated.qty,
        "product": product,
        "validity": "DAY",
        "price": price,
        "tag": "markt_sandbox",
        "instrument_token": instrument_token,
        "order_type": validated.order_type,
        "transaction_type": validated.side,
        "disclosed_quantity": 0,
        "trigger_price": trigger_price,
        "is_amo": false,
        "slice": true,
        "market_protection": market_protection,
    })
}

fn extract_upstox_error(raw: &Value, status: StatusCode) -> (String, String) {
    if let Some(first) = raw.pointer("/errors/0") {
        let code = first
            .get("errorCode")
            .or_else(|| first.get("error_code"))
            .and_then(Value::as_str)
            .unwrap_or("upstox_error")
            .to_string();
        let msg = first
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or("Upstox rejected request")
            .to_string();
        return (code, msg);
    }
    let msg = raw
        .get("message")
        .or_else(|| raw.get("raw"))
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .unwrap_or_else(|| format!("Upstox HTTP {}", status.as_u16()));
    ("upstox_error".into(), msg)
}

fn parse_query(query: &str) -> HashMap<String, String> {
    url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect()
}

async fn read_json_body(req: Request) -> Result<Value, Response<Body>> {
    let bytes = to_bytes(req.into_body(), 256 * 1024).await.map_err(|err| {
        json_resp(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_body", "message": err.to_string() }),
        )
    })?;
    if bytes.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_slice::<Value>(&bytes).map_err(|err| {
        json_resp(
            StatusCode::BAD_REQUEST,
            json!({ "error": "invalid_json", "message": err.to_string() }),
        )
    })
}

fn json_resp(status: StatusCode, body: Value) -> Response<Body> {
    let payload = body.to_string();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_LENGTH, payload.len().to_string())
        .header("x-content-type-options", "nosniff")
        .body(Body::from(payload))
        .expect("valid JSON response")
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_deduplicates_news_keys() {
        let keys = normalize_instrument_key_list(
            "upstox:NSE_EQ|INE002A01018, NSE_EQ|INE040A01034, upstox:NSE_EQ|INE002A01018, invalid",
        );
        assert_eq!(
            keys,
            vec![
                "NSE_EQ|INE002A01018".to_string(),
                "NSE_EQ|INE040A01034".to_string()
            ]
        );
    }

    #[test]
    fn deduplicates_and_sorts_news_newest_first() {
        let p1 = json!({
            "data": {
                "NSE_EQ|INE002A01018": [
                    { "heading": "Older update", "summary": "s1", "published_time": 1000, "article_link": "https://a" },
                    { "heading": "Shared rally", "summary": "s2", "published_time": 3000, "article_link": "https://b" }
                ],
                "NSE_EQ|INE040A01034": [
                    { "heading": "Shared rally", "summary": "s2", "published_time": 3000, "article_link": "https://b" },
                    { "heading": "Newest note", "summary": "s3", "published_time": 5000, "article_link": "https://c" }
                ]
            }
        });
        let merged = merge_and_sort_news(&[p1]);
        assert_eq!(merged.len(), 3);
        assert_eq!(merged[0]["heading"], "Newest note");
        assert_eq!(merged[1]["heading"], "Shared rally");
        assert_eq!(merged[1]["instrument_keys"].as_array().unwrap().len(), 2);
        assert_eq!(merged[2]["heading"], "Older update");
    }

    #[test]
    fn computes_ipo_min_investment_and_listing_gain() {
        let mut item = json!({ "id": "x", "maximum_price": 100.0 });
        let detail = json!({ "lot_size": 150, "listing_price": 125.0 });
        merge_ipo_summary_fields(&mut item, &detail);
        assert_eq!(item["min_investment"], 15000.0);
        assert_eq!(item["listing_gain_pct"], 25.0);
    }
}
