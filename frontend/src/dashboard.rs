use std::{cell::RefCell, collections::HashMap, rc::Rc};

use js_sys::{Array, Date};
use serde_json::{json, Value};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlCanvasElement, HtmlElement, HtmlSelectElement};

use crate::{state::Quote, util::*};

const INDEX_ORDER: [&str; 10] = [
    "^NSEI", "^NSEBANK", "^CNXMIDCAP", "^CNXFIN", "^BSESN", "USDINR=X", "BTC-USD", "^DJI", "GC=F", "CL=F",
];
const CHAIN_SYMBOLS: [&str; 5] = ["NIFTY", "BANKNIFTY", "FINNIFTY", "MIDCPNIFTY", "SENSEX"];

struct Dash {
    markets: HashMap<String, Quote>,
    sse: String,
    chain: Option<Value>,
    chain_meta: Option<Value>,
    symbol: String,
    expiry: String,
    range: i64,
    tab: String,
    oi: Option<Value>,
    scroll_key: String,
    search_sym: String,
    search_gen: u64,
    sse_source: Option<web_sys::EventSource>,
}

impl Dash {
    fn new() -> Self {
        Self {
            markets: HashMap::new(),
            sse: "connecting".into(),
            chain: None,
            chain_meta: None,
            symbol: "NIFTY".into(),
            expiry: String::new(),
            range: 20,
            tab: "markets".into(),
            oi: None,
            scroll_key: String::new(),
            search_sym: String::new(),
            search_gen: 0,
            sse_source: None,
        }
    }
}

thread_local! {
    static DASH: RefCell<Option<Rc<RefCell<Dash>>>> = const { RefCell::new(None) };
}

fn dash() -> Rc<RefCell<Dash>> {
    DASH.with(|cell| cell.borrow().clone().expect("dashboard installed"))
}

pub fn init() {
    let state = Rc::new(RefCell::new(Dash::new()));
    DASH.with(|cell| *cell.borrow_mut() = Some(state.clone()));
    paint_status();
    paint_sse(&state);
    connect_live(&state);
    load_markets(state.clone());
    route();
    paint_status();
    wire(&state);
    set_interval(1_000, move || {
        paint_status();
        paint_foot();
        if dash().borrow().tab == "chain" {
            update_stamp();
        }
    });
    set_interval(500, update_stamp);
    set_interval(15_000, {
        let state = state.clone();
        move || {
            if state.borrow().markets.is_empty() {
                load_markets(state.clone());
            }
        }
    });
    let chain_refresh = if market_status().0 == "open" { 3_000 } else { 30_000 };
    set_interval(chain_refresh, {
        let state = state.clone();
        move || {
            let active = state.borrow().tab == "chain";
            if active && !document().hidden() {
                load_chain(state.clone(), true);
            }
        }
    });
    set_interval(60_000, {
        let state = state.clone();
        move || {
            if state.borrow().tab == "markets" {
                load_movers(state.clone());
                load_flows(state.clone());
            }
        }
    });
}

fn clock_seconds() -> String {
    let now = now_ms();
    let date = chrono::DateTime::from_timestamp_millis(now).unwrap_or_default();
    let offset = chrono::FixedOffset::east_opt(19_800).unwrap();
    date.with_timezone(&offset).format("%H:%M:%S").to_string()
}

fn market_status() -> (&'static str, &'static str) {
    use chrono::{Datelike, Timelike, Weekday};
    let now = chrono::DateTime::from_timestamp_millis(now_ms())
        .unwrap_or_default()
        .with_timezone(&chrono::FixedOffset::east_opt(19_800).unwrap());
    let minutes = now.hour() * 60 + now.minute();
    if matches!(now.weekday(), Weekday::Sat | Weekday::Sun) {
        return ("closed", "Weekend — market closed");
    }
    if minutes < 540 {
        return ("closed", "Pre-market — opens 09:15");
    }
    if minutes < 555 {
        return ("pre", "Pre-open session");
    }
    if minutes < 915 {
        return ("open", "Market open");
    }
    if minutes < 930 {
        return ("open", "Closing auction");
    }
    if minutes < 940 {
        return ("open", "Derivatives open till 15:40");
    }
    ("closed", "Market closed — reopens 09:15")
}

fn paint_status() {
    let (status, label) = market_status();
    if let Some(dot) = qs("#mkt-dot") {
        let _ = dot.set_class_name(&format!(
            "dot {}",
            if status == "open" {
                "open"
            } else if status == "pre" {
                "pre"
            } else {
                "closed"
            }
        ));
    }
    set_text("#mkt-status", label);
    set_text("#mkt-time", &format!("{} IST", clock_seconds()));
}

fn paint_sse(state: &Rc<RefCell<Dash>>) {
    let state = state.borrow();
    let live = state.sse == "live";
    if let Some(dot) = qs("#sse-dot") {
        let _ = dot.set_class_name(if live { "live" } else { "dead" });
    }
    set_text(
        "#sse-txt",
        if live {
            "live"
        } else if state.sse == "connecting" {
            "connecting"
        } else {
            "offline"
        },
    );
    set_style("#sse-txt", "color", if live { "var(--green)" } else { "var(--dim2)" });
}

fn ticker_chip(quote: &Quote, key: &str) -> String {
    format!(
        r#"<div class="chip" title="{}"><b>{}</b><span class="p">{}</span><span class="c {}">{} <span style="opacity:.7">({}%)</span></span></div>"#,
        esc(key),
        esc(quote.name.as_deref().unwrap_or(&quote.id)),
        nf(Some(quote.price), 2),
        cls(Some(quote.change)),
        signed(Some(quote.change), 2),
        signed(Some(quote.change_pct), 2)
    )
}

fn paint_ticker(state: &Rc<RefCell<Dash>>) {
    let state = state.borrow();
    let mut chips = String::new();
    for key in INDEX_ORDER {
        if let Some(quote) = state.markets.get(key) {
            chips.push_str(&ticker_chip(quote, key));
        }
    }
    let (status, label) = market_status();
    set_html(
        "#ticker",
        &format!(
            r#"<div class="status"><span class="dot {}" id="mkt-dot"></span><span id="mkt-status">{}</span><span class="mono" id="mkt-time" style="color:var(--dim2)">{} IST</span></div>{}"#,
            if status == "open" { "open" } else { "closed" },
            label,
            clock_seconds(),
            chips
        ),
    );
    paint_status();
}

fn paint_indices(state: &Rc<RefCell<Dash>>) {
    let state = state.borrow();
    let mut items = Vec::new();
    for key in INDEX_ORDER {
        if let Some(quote) = state.markets.get(key) {
            items.push((key, quote));
        }
    }
    if items.is_empty() {
        return;
    }
    let labels = [
        ("^NSEI", "NIFTY 50"),
        ("^NSEBANK", "BANK NIFTY"),
        ("^CNXMIDCAP", "MIDCAP"),
        ("^CNXFIN", "FIN NIFTY"),
        ("^BSESN", "SENSEX"),
        ("USDINR=X", "USD / INR"),
        ("BTC-USD", "BITCOIN"),
        ("^DJI", "DOW JONES"),
        ("GC=F", "GOLD"),
        ("CL=F", "CRUDE OIL"),
    ];
    let mut html = String::new();
    for (key, quote) in &items {
        let label = labels.iter().find(|(id, _)| id == key).map(|(_, label)| *label).unwrap_or(&quote.id);
        let range = quote.high - quote.low;
        let pos = if range > 0.0 { (quote.price - quote.low) / range * 100.0 } else { 50.0 }.max(2.0).min(98.0);
        let range_precision = if quote.price.abs() < 1000.0 { 2 } else { 0 };
        html.push_str(&format!(
            r#"<div class="card big-index"><div class="top"><div><div class="k">{}</div><div class="v">{}</div></div><div class="sym mono">{}</div></div><div class="d {}">{} ({}%)</div><div class="d idx-range"><span>L {}</span><span>H {}</span><span>PC {}</span></div><div class="bar" style="width:{}%"></div></div>"#,
            esc(label),
            nf(Some(quote.price), 2),
            esc(key),
            cls(Some(quote.change)),
            signed(Some(quote.change), 2),
            signed(Some(quote.change_pct), 2),
            nf(Some(quote.low), range_precision),
            nf(Some(quote.high), range_precision),
            nf(Some(quote.prev_close), range_precision),
            pos
        ));
    }
    set_html("#indices", &html);
    set_text(
        "#idx-sub",
        &format!("updated {} IST · {} instruments · SSE", clock_seconds(), items.len()),
    );
}

fn load_markets(state: Rc<RefCell<Dash>>) {
    spawn_local(async move {
        let Ok(value) = fetch_json("/api/markets").await else { return };
        {
            let mut state_mut = state.borrow_mut();
            if let Some(rows) = value.get("markets").and_then(Value::as_array) {
                for row in rows {
                    if let Ok(quote) = serde_json::from_value::<Quote>(row.clone()) {
                        state_mut.markets.insert(quote.id.clone(), quote);
                    }
                }
            }
            if !state_mut.markets.is_empty() {
                state_mut.sse = "live".into();
            }
        }
        paint_sse(&state);
        paint_ticker(&state);
        paint_indices(&state);
    });
}

fn connect_live(state: &Rc<RefCell<Dash>>) {
    let live_url = crate::config::api_url("/api/live");
    let Ok(source) = web_sys::EventSource::new(&live_url) else { return };
    {
        let state = state.clone();
        on(&source, "open", move |_event: web_sys::Event| {
            state.borrow_mut().sse = "live".into();
            paint_sse(&state);
        });
    }
    {
        let state = state.clone();
        on(&source, "markets", move |event: web_sys::MessageEvent| {
            let Some(text) = event.data().as_string() else { return };
            let Ok(value) = serde_json::from_str::<Value>(&text) else { return };
            if let Some(rows) = value.get("markets").and_then(Value::as_array) {
                let mut state_mut = state.borrow_mut();
                for row in rows {
                    let Some(symbol) = row.get("symbol").and_then(Value::as_str) else { continue };
                    let quote = Quote {
                        id: symbol.to_string(),
                        name: row.get("name").and_then(Value::as_str).map(str::to_string),
                        price: row.get("price").and_then(Value::as_f64).unwrap_or(0.0),
                        change: row.get("change").and_then(Value::as_f64).unwrap_or(0.0),
                        change_pct: row
                            .get("changePct")
                            .or_else(|| row.get("changePercent"))
                            .and_then(Value::as_f64)
                            .unwrap_or(0.0),
                        high: row.get("high").and_then(Value::as_f64).unwrap_or(0.0),
                        low: row.get("low").and_then(Value::as_f64).unwrap_or(0.0),
                        prev_close: row.get("prevClose").and_then(Value::as_f64).unwrap_or(0.0),
                        at: None,
                    };
                    state_mut.markets.insert(quote.id.clone(), quote);
                }
                state_mut.sse = "live".into();
                drop(state_mut);
                paint_sse(&state);
                paint_ticker(&state);
                paint_indices(&state);
            }
        });
    }
    {
        let state = state.clone();
        on(&source, "ping", move |event: web_sys::MessageEvent| {
            let _ = event;
            state.borrow_mut().sse = "live".into();
            paint_sse(&state);
        });
    }
    {
        let state = state.clone();
        on(&source, "error", move |_event: web_sys::Event| {
            state.borrow_mut().sse = "offline".into();
            paint_sse(&state);
            if let Some(source) = state.borrow_mut().sse_source.take() {
                source.close();
            }
            let state_next = state.clone();
            set_timeout(6_000, move || connect_live(&state_next));
        });
    }
    state.borrow_mut().sse_source = Some(source);
}

fn compact(value: f64) -> String {
    let abs = value.abs();
    if abs >= 1e7 {
        format!("{:.2} Cr", value / 1e7)
    } else if abs >= 1e5 {
        format!("{:.2} L", value / 1e5)
    } else if abs >= 1e3 {
        format!("{:.1} K", value / 1e3)
    } else {
        format!("{:.0}", value.round())
    }
}

fn short_num(value: f64) -> String {
    let abs = value.abs();
    if abs >= 1e7 {
        format!("{:.1}Cr", value / 1e7)
    } else if abs >= 1e5 {
        format!("{:.1}L", value / 1e5)
    } else if abs >= 1e3 {
        format!("{:.0}K", value / 1e3)
    } else {
        format!("{:.0}", value.round())
    }
}

fn signed_compact(value: f64) -> String {
    format!("{}{}", if value > 0.0 { "+" } else { "" }, compact(value))
}

fn inr(value: f64) -> String {
    nf(Some(value), 0)
}

fn load_movers(state: Rc<RefCell<Dash>>) {
    spawn_local(async move {
        let Ok(value) = fetch_json("/api/stock-screens?screen=top-gainers").await else {
            set_html("#movers", r#"<tr><td colspan="5" class="err">movers unavailable</td></tr>"#);
            return;
        };
        let rows: Vec<Value> = value
            .get("stocks")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().take(12).cloned().collect())
            .unwrap_or_default();
        if rows.is_empty() {
            return;
        }
        let mut html = String::new();
        for row in rows {
            let symbol = row.get("symbol").and_then(Value::as_str).unwrap_or("");
            let name = row.get("name").and_then(Value::as_str).unwrap_or("");
            let last = row.get("lastPrice").and_then(Value::as_f64).unwrap_or(0.0);
            let change = row.get("pChange").and_then(Value::as_f64).unwrap_or(0.0);
            let volume = row.get("volume").and_then(Value::as_f64).unwrap_or(0.0);
            html.push_str(&format!(
                r##"<tr><td data-label="Symbol"><a href="#/option-chain" data-sym="{}" class="sym-link mono" style="color:var(--acc2)">{}</a></td><td data-label="Company" title="{}">{}</td><td data-label="LTP">{}</td><td data-label="Change" class="{}">{}%</td><td data-label="Volume" style="color:var(--dim)">{}</td></tr>"##,
                esc(symbol),
                esc(symbol),
                esc(name),
                esc(name),
                nf(Some(last), 2),
                cls(Some(change)),
                signed(Some(change), 2),
                compact(volume)
            ));
        }
        set_html("#movers", &html);
        for link in qsa(".sym-link") {
            let Some(symbol) = dataset(&link, "sym") else { continue };
            let state = state.clone();
            on_click(&link, move |event| {
                event.prevent_default();
                select_symbol(&state, &symbol);
                let _ = window().location().set_hash("#/option-chain");
            });
        }
    });
}

fn load_flows(state: Rc<RefCell<Dash>>) {
    spawn_local(async move {
        let _ = state;
        let Ok(value) = fetch_json("/api/fii-dii").await else { return };
        let card = |label: &str, data: Option<&Value>| -> String {
            let Some(data) = data else { return String::new() };
            let date = data.get("date").and_then(Value::as_str).unwrap_or("");
            let net = data.get("net").and_then(Value::as_f64).unwrap_or(0.0);
            let buy = data.get("buy").and_then(Value::as_f64).unwrap_or(0.0);
            let sell = data.get("sell").and_then(Value::as_f64).unwrap_or(0.0);
            let buyer = data.get("isBuyer").and_then(Value::as_bool).unwrap_or(false);
            format!(
                r#"<div class="card"><div class="k">{} · {}</div><div class="v {}">{}{} Cr</div><div class="d">buy {} Cr · sell {} Cr · net {}</div></div>"#,
                label,
                esc(date),
                cls(Some(net)),
                if net > 0.0 { "+" } else { "" },
                inr(net),
                inr(buy),
                inr(sell),
                if buyer { "buyer" } else { "seller" }
            )
        };
        set_html(
            "#flows",
            &format!(
                "{}{}",
                card("FII", value.get("fii")),
                card("DII", value.get("dii"))
            ),
        );
    });
}

fn chain_query(state: &Dash) -> String {
    let mut query = format!("symbol={}&near={}", encode(&state.symbol), state.range);
    if !state.expiry.is_empty() {
        query.push_str(&format!("&expiry={}", encode(&state.expiry)));
    }
    query
}

fn load_chain(state: Rc<RefCell<Dash>>, quiet: bool) {
    let query = chain_query(&state.borrow());
    spawn_local(async move {
        let started = Date::now();
        let chain_url = crate::config::api_url(&format!("/api/option-chain?{query}"));
        let Ok(response) = gloo_net::http::Request::get(&chain_url)
            .header("accept", "application/json")
            .send()
            .await
        else {
            if !quiet {
                set_html("#chain-body", r#"<tr><td colspan="11" class="err">chain unavailable</td></tr>"#);
            }
            return;
        };
        let cache = response
            .headers()
            .get("x-upstream-cache")
            .unwrap_or_else(|| "—".into());
        let server_ms = response
            .headers()
            .get("x-upstream-ms")
            .unwrap_or_else(|| "—".into());
        let Ok(value) = response.json::<Value>().await else { return };
        if value.get("error").is_some() {
            if !quiet {
                set_html("#chain-body", r#"<tr><td colspan="11" class="err">chain unavailable</td></tr>"#);
            }
            return;
        }
        let expiry = value.get("currentExpiry").and_then(Value::as_str).unwrap_or("").to_string();
        {
            let mut state = state.borrow_mut();
            state.chain = Some(value);
            state.chain_meta = Some(json!({
                "cache": cache,
                "ms": (Date::now() - started).round(),
                "at": Date::now(),
                "serverMs": server_ms,
            }));
            if state.expiry.is_empty() && !expiry.is_empty() {
                state.expiry = expiry;
            }
        }
        render_chain(&state);
    });
}

fn render_chain(state: &Rc<RefCell<Dash>>) {
    let dash = state.borrow();
    let Some(chain) = dash.chain.as_ref() else { return };
    let spot = chain.get("spotPrice").and_then(Value::as_f64).unwrap_or(0.0);
    let chain_symbol = chain.get("symbol").and_then(Value::as_str).unwrap_or("");
    let current_expiry = chain.get("currentExpiry").and_then(Value::as_str).unwrap_or("");

    let mut symbols: Vec<String> = CHAIN_SYMBOLS.iter().map(|symbol| (*symbol).to_string()).collect();
    if !symbols.contains(&dash.symbol) {
        symbols.insert(0, dash.symbol.clone());
    }
    if chain_symbol != dash.symbol && !symbols.is_empty() {
        symbols.insert(0, chain_symbol.to_string());
    }
    let mut symbols_html = String::new();
    for symbol in symbols {
        symbols_html.push_str(&format!(
            r#"<button data-s="{}" class="{}">{}</button>"#,
            esc(&symbol),
            if symbol == dash.symbol { "on" } else { "" },
            esc(&symbol)
        ));
    }
    set_html("#symbols", &symbols_html);
    for button in qsa("#symbols button") {
        let Some(symbol) = dataset(&button, "s") else { continue };
        let state = state.clone();
        on_click(&button, move |_event| select_symbol(&state, &symbol));
    }

    let expiries: Vec<String> = chain
        .get("expiryDates")
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter_map(|value| value.as_str().map(str::to_string)).collect())
        .unwrap_or_default();
    let selected_expiry = if dash.expiry.is_empty() { current_expiry } else { dash.expiry.as_str() };
    let mut expiry_html = String::new();
    for expiry in &expiries {
        expiry_html.push_str(&format!(
            r#"<option value="{}" {}>{}</option>"#,
            esc(expiry),
            if expiry == selected_expiry { "selected" } else { "" },
            esc(expiry)
        ));
    }
    if !dash.expiry.is_empty() && !expiries.iter().any(|expiry| expiry == &dash.expiry) {
        expiry_html.insert_str(
            0,
            &format!(
                r#"<option value="{}" selected>{} *</option>"#,
                esc(&dash.expiry),
                esc(&dash.expiry)
            ),
        );
    }
    set_html("#expiry", &expiry_html);

    let strikes: Vec<&Value> = chain
        .get("strikes")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter(|row| row.get("call").is_some() || row.get("put").is_some())
                .collect()
        })
        .unwrap_or_default();
    let max_oi = strikes
        .iter()
        .map(|strike| {
            let call = strike.get("call").and_then(|call| call.get("oi")).and_then(Value::as_f64).unwrap_or(0.0);
            let put = strike.get("put").and_then(|put| put.get("oi")).and_then(Value::as_f64).unwrap_or(0.0);
            call.max(put)
        })
        .fold(1.0, f64::max);

    let atm = strikes
        .iter()
        .find(|strike| strike.get("isATM").and_then(Value::as_bool).unwrap_or(false))
        .copied()
        .or_else(|| {
            strikes.iter().copied().min_by(|a, b| {
                let a = a.get("strikePrice").and_then(Value::as_f64).unwrap_or(0.0);
                let b = b.get("strikePrice").and_then(Value::as_f64).unwrap_or(0.0);
                (a - spot).abs().partial_cmp(&(b - spot).abs()).unwrap_or(std::cmp::Ordering::Equal)
            })
        });
    let straddle = atm.map(|strike| {
        strike.get("call").and_then(|call| call.get("ltp")).and_then(Value::as_f64).unwrap_or(0.0)
            + strike.get("put").and_then(|put| put.get("ltp")).and_then(Value::as_f64).unwrap_or(0.0)
    });
    let pcr = chain.get("pcr").and_then(Value::as_f64).unwrap_or(0.0);
    let max_pain = chain.get("maxPain").and_then(Value::as_f64).unwrap_or(0.0);
    let total_call_oi = chain.get("totalCallOI").and_then(Value::as_f64).unwrap_or(0.0);
    let total_put_oi = chain.get("totalPutOI").and_then(Value::as_f64).unwrap_or(0.0);
    let kpi = |key: &str, value: String, sub: String, class: &str| {
        format!(r#"<div class="kpi"><div class="k">{key}</div><div class="v {class}">{value}</div><div class="s">{sub}</div></div>"#)
    };
    let mut kpis = String::new();
    kpis.push_str(&kpi("Spot", nf(Some(spot), 2), format!("{} · {}", esc(chain_symbol), esc(current_expiry)), ""));
    kpis.push_str(&kpi("PCR", nf(Some(pcr), 2), format!("CE {} / PE {}", compact(total_call_oi), compact(total_put_oi)), if pcr >= 1.0 { "up" } else { "down" }));
    kpis.push_str(&kpi("Max pain", inr(max_pain), format!("spot {:.2}% away", (spot / max_pain.max(1.0) - 1.0) * 100.0), ""));
    kpis.push_str(&kpi("ATM straddle", straddle.map(|value| nf(Some(value), 2)).unwrap_or_else(|| "—".into()), atm.map(|strike| format!("strike {}", inr(strike.get("strikePrice").and_then(Value::as_f64).unwrap_or(0.0)))).unwrap_or_default(), ""));
    kpis.push_str(&kpi("Total CE OI", compact(total_call_oi), format!("{} vol", compact(chain.get("totalCallVolume").and_then(Value::as_f64).unwrap_or(0.0))), ""));
    kpis.push_str(&kpi("Total PE OI", compact(total_put_oi), format!("{} vol", compact(chain.get("totalPutVolume").and_then(Value::as_f64).unwrap_or(0.0))), ""));
    kpis.push_str(&kpi("Lot size", inr(chain.get("lotSize").and_then(Value::as_f64).unwrap_or(0.0)), format!("{} days to expiry", chain.get("gammaBlast").and_then(|value| value.get("daysToExpiry")).and_then(Value::as_i64).unwrap_or(0)), ""));
    kpis.push_str(&kpi("Source", esc(chain.get("source").and_then(Value::as_str).unwrap_or("—")), "chain snapshot".into(), ""));
    set_html("#chain-kpis", &kpis);

    let mut rows_html = String::new();
    let mut mobile_html = String::new();
    for strike in &strikes {
        let strike_price = strike.get("strikePrice").and_then(Value::as_f64).unwrap_or(0.0);
        let is_atm = strike.get("isATM").and_then(Value::as_bool).unwrap_or(false);
        let call = strike.get("call");
        let put = strike.get("put");
        let cell = |side: &str, data: Option<&Value>, field: &str, oi: bool| -> String {
            let value = data.and_then(|data| data.get(field));
            let num = value.and_then(Value::as_f64);
            let text = if oi {
                compact(num.unwrap_or(0.0))
            } else if field == "iv" || field == "ltp" {
                nf(num, 2)
            } else {
                compact(num.unwrap_or(0.0))
            };
            let width = if oi {
                ((num.unwrap_or(0.0) / max_oi) * 100.0).max(0.0).min(100.0)
            } else {
                0.0
            };
            if oi {
                format!(r#"<td class="{}-cell {}"><span class="oi-bar" style="--w:{}%">{}</span></td>"#, side, if data.is_some() { "" } else { "zero" }, width, text)
            } else {
                format!(r#"<td class="{}-cell {}">{}</td>"#, side, if data.is_some() { "" } else { "zero" }, text)
            }
        };
        let oi_change = |data: Option<&Value>| -> String {
            let Some(data) = data else { return r#"<td class="zero">—</td>"#.into() };
            let change = data.get("oiChange").and_then(Value::as_f64).unwrap_or(0.0);
            format!(r#"<td class="{}">{}</td>"#, cls(Some(change)), signed_compact(change))
        };
        rows_html.push_str(&format!(
            r#"<tr class="{}">{}{}<td>{}</td><td>{}</td><td><b>{}</b></td><td class="strike">{}{}</td><td><b>{}</b></td><td>{}</td><td>{}</td>{}{}</tr>"#,
            if is_atm { "atm" } else { "" },
            cell("ce", call, "oi", true),
            oi_change(call),
            call.map(|value| compact(value.get("volume").and_then(Value::as_f64).unwrap_or(0.0))).unwrap_or_else(|| "—".into()),
            call.map(|value| nf(value.get("iv").and_then(Value::as_f64), 2)).unwrap_or_else(|| "—".into()),
            call.map(|value| nf(value.get("ltp").and_then(Value::as_f64), 2)).unwrap_or_else(|| "—".into()),
            inr(strike_price),
            if is_atm { r#"<span class="atm-tag">ATM</span>"# } else { "" },
            put.map(|value| nf(value.get("ltp").and_then(Value::as_f64), 2)).unwrap_or_else(|| "—".into()),
            put.map(|value| nf(value.get("iv").and_then(Value::as_f64), 2)).unwrap_or_else(|| "—".into()),
            put.map(|value| compact(value.get("volume").and_then(Value::as_f64).unwrap_or(0.0))).unwrap_or_else(|| "—".into()),
            oi_change(put),
            cell("pe", put, "oi", true)
        ));

        let mobile_side = |label: &str, side: &str, data: Option<&Value>| -> String {
            let ltp = data
                .and_then(|value| value.get("ltp"))
                .and_then(Value::as_f64);
            let oi = data
                .and_then(|value| value.get("oi"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let oi_change = data
                .and_then(|value| value.get("oiChange"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let volume = data
                .and_then(|value| value.get("volume"))
                .and_then(Value::as_f64)
                .unwrap_or(0.0);
            let iv = data.and_then(|value| value.get("iv")).and_then(Value::as_f64);
            format!(
                r#"<div class="cm-side {}"><div class="cm-side-head">{label} <span>{}</span></div><div class="cm-ltp">{}</div><div class="cm-metrics"><div><span>OI</span><b>{}</b></div><div><span>Chg</span><b class="{}">{}</b></div><div><span>Vol</span><b>{}</b></div><div><span>IV</span><b>{}</b></div></div></div>"#,
                side,
                if side == "ce" { "CE" } else { "PE" },
                nf(ltp, 2),
                compact(oi),
                cls(Some(oi_change)),
                signed_compact(oi_change),
                compact(volume),
                nf(iv, 2)
            )
        };
        mobile_html.push_str(&format!(
            r#"<div class="chain-mcard {}"><div class="cm-strike"><span>Strike</span><b>{}</b>{}</div><div class="cm-sides">{}{}</div></div>"#,
            if is_atm { "atm" } else { "" },
            inr(strike_price),
            if is_atm { r#"<span class="cm-atm">ATM</span>"# } else { "" },
            mobile_side("Calls", "ce", call),
            mobile_side("Puts", "pe", put)
        ));
    }
    set_html("#chain-body", &rows_html);
    set_html("#chain-mobile", &mobile_html);

    let meta = dash.chain_meta.clone().unwrap_or_default();
    set_html(
        "#chain-foot",
        &format!(
            r#"<span>{} strikes · {}</span><span>expiries: {} · current {}</span><span class="mono">edge cache: {} · fetch {} ms</span>"#,
            strikes.len(),
            esc(chain.get("underlyingKey").and_then(Value::as_str).unwrap_or("")),
            expiries.len(),
            esc(current_expiry),
            esc(meta.get("cache").and_then(Value::as_str).unwrap_or("—")),
            meta.get("ms").and_then(Value::as_i64).unwrap_or(0)
        ),
    );
    let key = format!("{}|{}|{}|{}", chain_symbol, current_expiry, dash.expiry, dash.range);
    drop(dash);
    if state.borrow().scroll_key != key {
        state.borrow_mut().scroll_key = key;
        request_animation_frame(|| {
            if let Some(box_el) = qs(".chain-scroll").and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
                if let Ok(Some(row)) = box_el.query_selector("tr.atm") {
                    if let Some(row) = row.dyn_into::<HtmlElement>().ok() {
                        let top = row.offset_top() as f64 - box_el.client_height() as f64 / 2.0 + row.offset_height() as f64 / 2.0;
                        box_el.set_scroll_top(top.max(0.0) as i32);
                    }
                }
            }
        });
    }
    update_stamp();
}

fn update_stamp() {
    let state = dash();
    let dash = state.borrow();
    let Some(chain) = dash.chain.as_ref() else { return };
    let age = chain
        .get("timestamp")
        .and_then(Value::as_str)
        .map(|timestamp| (Date::now() - Date::parse(timestamp)).max(0.0));
    let cache = dash
        .chain_meta
        .as_ref()
        .and_then(|meta| meta.get("cache"))
        .and_then(Value::as_str)
        .unwrap_or("—");
    let color = match age {
        Some(age) if age < 5_000.0 => "var(--green)",
        Some(age) if age < 45_000.0 => "var(--amber)",
        _ => "var(--red)",
    };
    let server = chain
        .get("timestamp")
        .and_then(Value::as_str)
        .map(|timestamp| {
            chrono::DateTime::from_timestamp_millis(Date::parse(timestamp) as i64)
                .unwrap_or_default()
                .with_timezone(&chrono::FixedOffset::east_opt(19_800).unwrap())
                .format("%H:%M:%S")
                .to_string()
        })
        .unwrap_or_else(|| "—".into());
    set_html(
        "#chain-stamp",
        &format!(
            r#"<b style="color:{}">snapshot age {}</b><br>server {} IST · cache {}"#,
            color,
            age.map(|age| format!("{:.1} s", age / 1000.0))
                .unwrap_or_else(|| "—".into()),
            server,
            esc(cache)
        ),
    );
}

fn paint_foot() {
    let state = dash();
    let dash = state.borrow();
    let chain = dash.chain.as_ref();
    let age = chain
        .and_then(|chain| chain.get("timestamp"))
        .and_then(Value::as_str)
        .map(|timestamp| ((Date::now() - Date::parse(timestamp)) / 1000.0).round() as i64)
        .map(|seconds| format!("{seconds}s"))
        .unwrap_or_else(|| "—".into());
    let strikes = chain
        .and_then(|chain| chain.get("strikes"))
        .and_then(Value::as_array)
        .map(|rows| rows.len())
        .unwrap_or(0);
    set_text(
        "#foot-stat",
        &format!(
            "{} · chain {} · {} instruments",
            if dash.sse == "live" {
                "SSE live".into()
            } else {
                format!("SSE {}", dash.sse)
            },
            if chain.is_some() {
                format!("{strikes} strikes, {age} old")
            } else {
                "idle".into()
            },
            dash.markets.len()
        ),
    );
}

fn select_symbol(state: &Rc<RefCell<Dash>>, symbol: &str) {
    {
        let mut dash = state.borrow_mut();
        dash.symbol = symbol.trim().to_uppercase();
        dash.expiry.clear();
        dash.chain = None;
    }
    remove_class("#view-chain", "hidden");
    load_chain(state.clone(), false);
}

fn load_oi(state: Rc<RefCell<Dash>>) {
    let symbol = state.borrow().symbol.clone();
    spawn_local(async move {
        set_text("#oi-stamp", "loading…");
        let now = chrono::DateTime::from_timestamp_millis(Date::now() as i64).unwrap_or_default();
        let from = (now - chrono::Duration::days(3)).format("%Y-%m-%d");
        let to = now.format("%Y-%m-%d");
        let url = format!(
            "/api/oi-history?symbol={}&from={}&to={}",
            encode(&symbol),
            from,
            to
        );
        let Ok(value) = fetch_json(&url).await else {
            set_text("#oi-stamp", "unavailable");
            return;
        };
        let points = value
            .get("points")
            .and_then(Value::as_array)
            .map(|points| points.len())
            .unwrap_or(0);
        set_text(
            "#oi-stamp",
            &format!(
                "{} samples · {}",
                points,
                if value.get("tracked").and_then(Value::as_bool).unwrap_or(false) {
                    "tracked"
                } else {
                    "untracked"
                }
            ),
        );
        state.borrow_mut().oi = Some(value);
        render_oi(&state);
    });
}

fn render_oi(state: &Rc<RefCell<Dash>>) {
    let dash = state.borrow();
    let Some(oi) = dash.oi.as_ref() else { return };
    let points = match oi.get("points").and_then(Value::as_array) {
        Some(points) if !points.is_empty() => points,
        _ => return,
    };
    let mut totals = Vec::new();
    for point in points {
        let mut call = 0.0;
        let mut put = 0.0;
        if let Some(strikes) = point.get("strikes").and_then(Value::as_object) {
            for strike in strikes.values() {
                call += strike.get("ce").and_then(Value::as_f64).unwrap_or(0.0);
                put += strike.get("pe").and_then(Value::as_f64).unwrap_or(0.0);
            }
        }
        totals.push((
            point.get("t").and_then(Value::as_i64).unwrap_or(0),
            point.get("spot").and_then(Value::as_f64).unwrap_or(0.0),
            call,
            put,
        ));
    }
    if totals.is_empty() {
        return;
    }
    let last = totals.last().unwrap();
    let first = totals.first().unwrap();
    let sum_call: f64 = totals.iter().map(|row| row.2).sum();
    let sum_put: f64 = totals.iter().map(|row| row.3).sum();
    let kpis = format!(
        r#"<div class="kpi"><div class="k">Spot</div><div class="v">{}</div><div class="s">{}</div></div><div class="kpi"><div class="k">Call OI</div><div class="v">{}</div><div class="s {}">{} L over window</div></div><div class="kpi"><div class="k">Put OI</div><div class="v">{}</div><div class="s {}">{} L over window</div></div><div class="kpi"><div class="k">PCR (OI)</div><div class="v {}">{:.2}</div><div class="s">avg {:.2}</div></div>"#,
        nf(Some(last.1), 2),
        fmt_datetime(last.0),
        compact(last.2),
        cls(Some(last.2 - first.2)),
        signed(Some((last.2 - first.2) / 1e5), 1),
        compact(last.3),
        cls(Some(last.3 - first.3)),
        signed(Some((last.3 - first.3) / 1e5), 1),
        if last.3 / last.2.max(1.0) >= 1.0 { "up" } else { "down" },
        last.3 / last.2.max(1.0),
        sum_put / sum_call.max(1.0)
    );
    set_html("#oi-kpis", &kpis);
    set_text(
        "#oi-range",
        &format!("{} → {}", fmt_date(first.0), fmt_date(last.0)),
    );
    drop(dash);
    draw_oi(&totals);
}

fn draw_oi(rows: &[(i64, f64, f64, f64)]) {
    let Some(canvas) = qs("#oi-canvas").and_then(|el| el.dyn_into::<HtmlCanvasElement>().ok()) else { return };
    let dpr = window().device_pixel_ratio().max(1.0);
    let width = canvas.client_width().max(900) as f64;
    let height = 340.0;
    canvas.set_width((width * dpr) as u32);
    canvas.set_height((height * dpr) as u32);
    let Ok(context) = canvas.get_context("2d") else { return };
    let Some(context) = context.and_then(|value| value.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()) else { return };
    let _ = context.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    context.clear_rect(0.0, 0.0, width, height);
    let pad = (58.0, 58.0, 16.0, 26.0);
    let inner_width = width - pad.0 - pad.1;
    let inner_height = height - pad.2 - pad.3;
    let max_oi = rows.iter().map(|row| row.2.max(row.3)).fold(0.0, f64::max) * 1.08;
    let max_oi = if max_oi > 0.0 { max_oi } else { 1.0 };
    let min_spot = rows.iter().map(|row| row.1).fold(f64::INFINITY, f64::min);
    let max_spot = rows.iter().map(|row| row.1).fold(f64::NEG_INFINITY, f64::max);
    let spot_pad = if (max_spot - min_spot).abs() > 0.0 { (max_spot - min_spot) * 0.25 } else { max_spot.abs().max(1.0) * 0.01 };
    let x = |index: usize| pad.0 + if rows.len() == 1 { inner_width / 2.0 } else { index as f64 / (rows.len() - 1) as f64 * inner_width };
    let y_oi = |value: f64| pad.2 + inner_height - value / max_oi * inner_height;
    let y_spot = |value: f64| pad.2 + inner_height - (value - (min_spot - spot_pad)) / ((max_spot + spot_pad) - (min_spot - spot_pad)) * inner_height;
    context.set_font("10px ui-monospace,Menlo,monospace");
    context.set_stroke_style(&JsValue::from_str("#1e1e26"));
    context.set_fill_style(&JsValue::from_str("#6c6c78"));
    context.set_line_width(1.0);
    for index in 0..=4 {
        let y = pad.2 + inner_height / 4.0 * index as f64;
        context.begin_path();
        context.move_to(pad.0, y);
        context.line_to(width - pad.1, y);
        let _ = context.stroke();
        let value = max_oi * (1.0 - index as f64 / 4.0);
        context.set_text_align("right");
        let _ = context.fill_text(&short_num(value), pad.0 - 8.0, y + 3.0);
        let spot_value = (max_spot + spot_pad) - ((max_spot + spot_pad) - (min_spot - spot_pad)) * (index as f64 / 4.0);
        context.set_text_align("left");
        context.set_fill_style(&JsValue::from_str("#4b4b57"));
        let _ = context.fill_text(&nf(Some(spot_value), 0), width - pad.1 + 8.0, y + 3.0);
        context.set_fill_style(&JsValue::from_str("#6c6c78"));
    }
    context.set_text_align("center");
    let mut seen = std::collections::HashSet::new();
    for (index, row) in rows.iter().enumerate() {
        let date = fmt_date(row.0);
        if seen.insert(date.clone()) {
            let _ = context.fill_text(&date, x(index), height - 8.0);
        }
    }
    let line = |get: &dyn Fn(&(i64, f64, f64, f64)) -> f64, y: &dyn Fn(f64) -> f64, color: &str, width: f64, dash: &[f64]| {
        context.begin_path();
        context.set_line_width(width);
        context.set_stroke_style(&JsValue::from_str(color));
        let array = Array::new();
        for value in dash {
            array.push(&JsValue::from_f64(*value));
        }
        context.set_line_dash(&array).ok();
        for (index, row) in rows.iter().enumerate() {
            let px = x(index);
            let py = y(get(row));
            if index == 0 {
                context.move_to(px, py);
            } else {
                context.line_to(px, py);
            }
        }
        let _ = context.stroke();
        context.set_line_dash(&Array::new()).ok();
    };
    let area = |get: &dyn Fn(&(i64, f64, f64, f64)) -> f64, y: &dyn Fn(f64) -> f64, color: &str| {
        context.begin_path();
        for (index, row) in rows.iter().enumerate() {
            let px = x(index);
            let py = y(get(row));
            if index == 0 {
                context.move_to(px, py);
            } else {
                context.line_to(px, py);
            }
        }
        context.line_to(x(rows.len() - 1), pad.2 + inner_height);
        context.line_to(x(0), pad.2 + inner_height);
        context.close_path();
        context.set_fill_style(&JsValue::from_str(color));
        let _ = context.fill();
    };
    area(&|row| row.2, &y_oi, "rgba(59,130,246,.16)");
    area(&|row| row.3, &y_oi, "rgba(249,115,22,.16)");
    line(&|row| row.2, &y_oi, "#3b82f6", 1.8, &[]);
    line(&|row| row.3, &y_oi, "#f97316", 1.8, &[]);
    line(&|row| row.1, &y_spot, "#e5e7eb", 1.4, &[4.0, 3.0]);
    if let Some(last) = rows.last() {
        context.set_text_align("left");
        context.set_font("11px ui-monospace,Menlo,monospace");
        context.set_fill_style(&JsValue::from_str("#3b82f6"));
        let _ = context.fill_text(&short_num(last.2), pad.0 + 4.0, y_oi(last.2) - 6.0);
        context.set_fill_style(&JsValue::from_str("#f97316"));
        let _ = context.fill_text(&short_num(last.3), pad.0 + 4.0, y_oi(last.3) + 14.0);
    }
}

fn load_news(state: Rc<RefCell<Dash>>) {
    let _ = state;
    spawn_local(async move {
        let Ok(value) = fetch_json("/api/news?category=markets").await else {
            set_html("#news-list", r#"<div class="err">news unavailable</div>"#);
            return;
        };
        let rows: Vec<Value> = value
            .get("articles")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().take(16).cloned().collect())
            .unwrap_or_default();
        if rows.is_empty() {
            set_html("#news-list", r#"<div class="m" style="padding:14px 0">no articles</div>"#);
            return;
        }
        let mut html = String::new();
        for article in rows {
            let title = article.get("title").and_then(Value::as_str).unwrap_or("");
            let url = article.get("url").and_then(Value::as_str).unwrap_or("#");
            let source = article
                .get("source")
                .and_then(|source| source.get("name"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let published = article.get("publishedAt").and_then(Value::as_str).unwrap_or("");
            let relative = if published.is_empty() {
                String::new()
            } else {
                let seconds = ((Date::now() - Date::parse(published)) / 1000.0).round() as i64;
                if seconds < 60 {
                    "just now".into()
                } else if seconds < 3600 {
                    format!("{}m ago", seconds / 60)
                } else if seconds < 86400 {
                    format!("{}h ago", seconds / 3600)
                } else {
                    format!("{}d ago", seconds / 86400)
                }
            };
            html.push_str(&format!(
                r#"<a href="{}" target="_blank" rel="noopener"><div class="t">{}</div><div class="m">{} · {}</div></a>"#,
                esc(url),
                esc(title),
                esc(source),
                relative
            ));
        }
        set_html("#news-list", &html);
    });
}

fn show(state: &Rc<RefCell<Dash>>, tab: &str) {
    state.borrow_mut().tab = tab.into();
    for name in ["markets", "chain", "oi", "news"] {
        if name == tab {
            remove_class(&format!("#view-{name}"), "hidden");
        } else {
            add_class(&format!("#view-{name}"), "hidden");
        }
    }
    for link in qsa("#nav a") {
        let on = dataset(&link, "tab").as_deref() == Some(tab);
        toggle_el_class(&link, "on", on);
    }
    if tab == "chain" && state.borrow().chain.is_none() {
        load_chain(state.clone(), false);
    }
    if tab == "oi" {
        load_oi(state.clone());
    }
    if tab == "news" {
        load_news(state.clone());
    }
    if tab == "markets" {
        load_movers(state.clone());
        load_flows(state.clone());
    }
}

fn route() {
    let hash = window().location().hash().unwrap_or_default();
    let hash = hash.trim_start_matches('#').trim_start_matches('/');
    let tab = match hash {
        "option-chain" => "chain",
        "oi" => "oi",
        "news" => "news",
        _ => "markets",
    };
    show(&dash(), tab);
    let _ = window().scroll_to_with_x_and_y(0.0, 0.0);
}

fn wire(state: &Rc<RefCell<Dash>>) {
    if let Some(expiry) = qs("#expiry") {
        let state = state.clone();
        on(&expiry, "change", move |event: web_sys::Event| {
            if let Some(select) = event.target().and_then(|value| value.dyn_into::<HtmlSelectElement>().ok()) {
                state.borrow_mut().expiry = select.value();
                load_chain(state.clone(), false);
            }
        });
    }
    if let Some(range) = qs("#range") {
        let state = state.clone();
        on(&range, "change", move |event: web_sys::Event| {
            if let Some(select) = event.target().and_then(|value| value.dyn_into::<HtmlSelectElement>().ok()) {
                state.borrow_mut().range = select.value().parse().unwrap_or(20);
                load_chain(state.clone(), false);
            }
        });
    }
    set_html(
        "#oi-symbols",
        &CHAIN_SYMBOLS
            .iter()
            .map(|symbol| format!(r#"<button data-s="{symbol}" class="{}">{symbol}</button>"#, if *symbol == "NIFTY" { "on" } else { "" }))
            .collect::<Vec<_>>()
            .join(""),
    );
    if let Some(symbols) = qs("#oi-symbols") {
        let state = state.clone();
        on_click(&symbols, move |event| {
            let Some(target) = event.target().and_then(|value| value.dyn_into::<Element>().ok()) else { return };
            let Ok(Some(button)) = target.closest("button[data-s]") else { return };
            let Some(symbol) = dataset(&button, "s") else { return };
            state.borrow_mut().symbol = symbol;
            for item in qsa("#oi-symbols button") {
                toggle_el_class(&item, "on", item == button);
            }
            load_oi(state.clone());
        });
    }
    if let Some(input) = qs("#q") {
        let state_input = state.clone();
        on_input(&input, move |event| {
            let Some(target) = event.target().and_then(|value| value.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
            let query = target.value().trim().to_string();
            if query.len() < 2 {
                return;
            }
            let state = state_input.clone();
            let generation = {
                let mut dash = state.borrow_mut();
                dash.search_gen += 1;
                dash.search_gen
            };
            set_timeout(300, move || {
                spawn_local(async move {
                    let url = format!("/api/stock-search?q={}", encode(&query));
                    let Ok(value) = fetch_json(&url).await else { return };
                    if state.borrow().search_gen != generation {
                        return;
                    }
                    let symbol = value
                        .get("results")
                        .and_then(Value::as_array)
                        .and_then(|rows| rows.iter().find(|row| row.get("exchange").and_then(Value::as_str) == Some("NSE")))
                        .and_then(|row| row.get("symbol"))
                        .and_then(Value::as_str)
                        .map(|symbol| symbol.trim_end_matches(".NS").trim_end_matches(".BO").to_string());
                    if let Some(symbol) = symbol {
                        state.borrow_mut().search_sym = symbol.clone();
                        if let Some(input) = by_id("q") {
                            input.set_title(&format!("Enter: open {symbol}"));
                        }
                    }
                });
            });
        });
        let state_key = state.clone();
        on_keydown(&input, move |event| {
            if event.key() != "Enter" {
                return;
            }
            let symbol = if state_key.borrow().search_sym.is_empty() {
                input_value("#q").trim().to_uppercase()
            } else {
                state_key.borrow().search_sym.clone()
            };
            if symbol.is_empty() {
                return;
            }
            select_symbol(&state_key, &symbol);
            let _ = window().location().set_hash("#/option-chain");
            if let Some(input) = by_id("q") {
                let _ = input.blur();
            }
        });
    }
    on_window_keydown(move |event| {
        if event.key() == "/" && !input_focused() {
            event.prevent_default();
            focus_input("#q");
        }
    });
    if let Some(burger) = by_id("burger") {
        on_click(&burger, move |_event| toggle_class("#nav", "hidden", !is_hidden("#nav")));
    }
    let hash_closure = Closure::wrap(Box::new(|| route()) as Box<dyn FnMut()>);
    let _ = window().add_event_listener_with_callback("hashchange", hash_closure.as_ref().unchecked_ref());
    hash_closure.forget();
}
