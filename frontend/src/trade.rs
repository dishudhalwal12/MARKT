use std::{cell::RefCell, collections::BTreeMap, rc::Rc};

use js_sys::Reflect;
use serde_json::{json, Value};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlElement};

use crate::{chart_api as api, state::*, util, util::*};

pub fn init(app: &Rc<RefCell<App>>) {
    wire(app);
    load_sandbox_status(app.clone());
    if util::window()
        .location()
        .search()
        .unwrap_or_default()
        .contains("trade")
    {
        open_dock(app, "positions");
    }
}

fn load_sandbox_status(app: Rc<RefCell<App>>) {
    spawn_local(async move {
        let val = api("/api/sandbox/status", "GET", None).await;
        let configured = val.get("configured").and_then(Value::as_bool).unwrap_or(false);
        app.borrow_mut().sandbox_configured = Some(configured);
        render_ticket(&app);
    });
}

fn active_meta(app: &Rc<RefCell<App>>) -> Option<Symbol> {
    let state = app.borrow();
    state.panes.get(state.active).map(|pane| pane.symbol.clone())
}

fn active_quote(app: &Rc<RefCell<App>>, meta: &Symbol) -> Option<Quote> {
    let state = app.borrow();
    state
        .panes
        .iter()
        .find(|pane| pane.symbol.id == meta.id)
        .and_then(|pane| pane.quote.clone())
        .or_else(|| state.quotes.get(&meta.id).cloned())
}

fn is_equity(id: &str) -> bool {
    id.starts_with("upstox:NSE_EQ|") || id.starts_with("upstox:BSE_EQ|")
}

fn toast(message: &str, kind: &str) {
    let wrap = if let Some(wrap) = by_id("toastWrap") {
        wrap
    } else {
        let Ok(wrap) = document().create_element("div") else { return };
        let Ok(wrap) = wrap.dyn_into::<HtmlElement>() else { return };
        wrap.set_id("toastWrap");
        let _ = wrap.set_class_name("toast-wrap");
        if let Some(body) = document().body() {
            let _ = body.append_child(&wrap);
        }
        wrap
    };
    let Ok(element) = document().create_element("div") else { return };
    let Ok(element) = element.dyn_into::<HtmlElement>() else { return };
    let _ = element.set_class_name(&format!("toast {kind}"));
    element.set_text_content(Some(message));
    let _ = wrap.append_child(&element);
    let element = element.clone();
    set_timeout(4_200, move || element.remove());
}

fn open_dock(app: &Rc<RefCell<App>>, tab: &str) {
    app.borrow_mut().paper_open = true;
    show("#tradeDock");
    set_tab(app, tab);
    sync_ticket(app, true);
    render_all(app);
    if app.borrow().paper.is_none() {
        refresh(app.clone());
    }
    connect(app);
}

fn close_dock(app: &Rc<RefCell<App>>) {
    app.borrow_mut().paper_open = false;
    hide("#tradeDock");
}

fn set_tab(app: &Rc<RefCell<App>>, tab: &str) {
    app.borrow_mut().paper_tab = tab.into();
    for button in qsa("#tdTabs button") {
        let on = dataset(&button, "tab").as_deref() == Some(tab);
        toggle_el_class(&button, "on", on);
    }
    render_tables(app);
}

fn api_request(url: &str, method: &str, body: Option<&Value>) -> js_sys::Promise {
    let init = web_sys::RequestInit::new();
    init.set_method(method);
    let headers = web_sys::Headers::new().unwrap();
    let _ = headers.set("accept", "application/json");
    if body.is_some() {
        let _ = headers.set("content-type", "application/json");
        let text = body.unwrap().to_string();
        init.set_body(&JsValue::from_str(&text));
    }
    init.set_headers(&headers);
    let request = web_sys::Request::new_with_str_and_init(url, &init).unwrap();
    window().fetch_with_request(&request)
}

async fn api(url: &str, method: &str, body: Option<&Value>) -> Value {
    let promise = api_request(url, method, body);
    let response = match wasm_bindgen_futures::JsFuture::from(promise).await {
        Ok(response) => response,
        Err(_) => return json!({"error": "network", "message": "Network request failed"}),
    };
    let Ok(response) = response.dyn_into::<web_sys::Response>() else {
        return json!({"error": "network", "message": "Network request failed"});
    };
    let ok = response.ok();
    let status = response.status();
    let json_promise = response.json().unwrap();
    let value = wasm_bindgen_futures::JsFuture::from(json_promise)
        .await
        .ok()
        .and_then(|value| serde_wasm_bindgen::from_value::<Value>(value).ok())
        .unwrap_or_else(|| json!({}));
    let mut value = value;
    if !ok && value.get("error").is_none() {
        value["error"] = json!(format!("http_{status}"));
    }
    value
}

fn refresh(app: Rc<RefCell<App>>) {
    spawn_local(async move {
        let value = api("/api/paper/bootstrap", "GET", None).await;
        if value.get("error").is_some() {
            if app.borrow().paper_open {
                toast(
                    &format!(
                        "Paper account unavailable: {}",
                        value
                            .get("message")
                            .or_else(|| value.get("error"))
                            .and_then(Value::as_str)
                            .unwrap_or("unknown")
                    ),
                    "bad",
                );
            }
            return;
        }
        app.borrow_mut().paper = Some(value);
        render_all(&app);
    });
}

fn render_all(app: &Rc<RefCell<App>>) {
    render_acct(app);
    render_tables(app);
    render_ticket(app);
    paper_marks(app);
}

fn render_acct(app: &Rc<RefCell<App>>) {
    let state = app.borrow();
    let Some(paper) = state.paper.as_ref() else {
        set_text("#tdAcct", "loading…");
        return;
    };
    let Some(account) = paper.get("account") else { return };
    let equity = account.get("equity").and_then(Value::as_f64);
    let day = account.get("dayPnl").and_then(Value::as_f64);
    let available = account.get("available").and_then(Value::as_f64);
    let margin = account.get("marginUsed").and_then(Value::as_f64);
    set_html(
        "#tdAcct",
        &format!(
            r#"<span>Equity <b>{}</b></span><span>Day <b class="{}">{}</b></span><span>Available <b>{}</b></span><span>Margin <b>{}</b></span>"#,
            money(equity),
            cls(day),
            signed(day, 2),
            money(available),
            money(margin)
        ),
    );
    let market = paper.get("market");
    let open = market
        .and_then(|value| value.get("open"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let label = market
        .and_then(|value| value.get("label"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let ist = market
        .and_then(|value| value.get("ist"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let charges = paper
        .get("settings")
        .and_then(|value| value.get("chargesVersion"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if let Some(mode) = by_id("tdMode") {
        mode.set_text_content(Some(if open { "Live" } else { "After-hours sim" }));
        let _ = mode.set_class_name(&format!("td-mode {}", if open { "live" } else { "sim" }));
        mode.set_title(if open {
            "Market open"
        } else {
            "Fills use the last traded price"
        });
    }
    set_text("#tdStamp", &format!("{label} · {ist} IST · {charges}"));
}

fn render_tables(app: &Rc<RefCell<App>>) {
    if app.borrow().paper.is_none() {
        return;
    }
    let html = {
        let state = app.borrow();
        match state.paper_tab.as_str() {
            "missions" => missions_html(&state),
            "positions" => positions_html(&state),
            "orders" => orders_html(&state),
            "trades" => trades_html(&state),
            "holdings" => holdings_html(&state),
            _ => String::new(),
        }
    };
    set_html("#tdTables", &html);
}

fn positions_html(state: &App) -> String {
    let Some(rows) = state
        .paper
        .as_ref()
        .and_then(|paper| paper.get("account"))
        .and_then(|account| account.get("positions"))
        .and_then(Value::as_array)
    else {
        return String::new();
    };
    if rows.is_empty() {
        return r#"<div class="empty">No open intraday positions. MIS orders are squared at 15:15 IST.</div>"#.into();
    }
    let mut html = String::from(
        r#"<table class="ttable"><thead><tr><th>Symbol</th><th class="num">Qty</th><th class="num">Avg</th><th class="num">LTP</th><th class="num">P&amp;L</th><th class="num">Margin</th><th class="act"></th></tr></thead><tbody>"#,
    );
    for row in rows {
        let symbol_id = row.get("symbol_id").and_then(Value::as_str).unwrap_or("");
        let ticker = row
            .get("ticker")
            .and_then(Value::as_str)
            .unwrap_or(symbol_id);
        let exchange = row.get("exchange").and_then(Value::as_str).unwrap_or("");
        let qty = row.get("qty").and_then(Value::as_i64).unwrap_or(0);
        let avg = row.get("avg").and_then(Value::as_f64);
        let ltp = row.get("ltp").and_then(Value::as_f64);
        let unrealized = row.get("unrealized").and_then(Value::as_f64);
        let margin = row.get("margin").and_then(Value::as_f64);
        html.push_str(&format!(
            r#"<tr><td><div class="tk">{}</div><div class="sub">MIS · {}</div></td><td class="num">{}</td><td class="num">{}</td><td class="num">{}</td><td class="num {}">{}</td><td class="num">{}</td><td class="act"><button data-close="{}">Close</button></td></tr>"#,
            esc(ticker),
            esc(exchange),
            qty,
            nf(avg, 2),
            nf(ltp, 2),
            cls(unrealized),
            signed(unrealized, 2),
            money(margin),
            esc(symbol_id)
        ));
    }
    html.push_str("</tbody></table>");
    html
}

fn orders_html(state: &App) -> String {
    let Some(rows) = state
        .paper
        .as_ref()
        .and_then(|paper| paper.get("orders"))
        .and_then(Value::as_array)
    else {
        return String::new();
    };
    if rows.is_empty() {
        return r#"<div class="empty">No orders today.</div>"#.into();
    }
    let mut html = String::from(
        r#"<table class="ttable"><thead><tr><th>Time</th><th>Symbol</th><th>Side</th><th>Type</th><th class="num">Qty</th><th class="num">Price</th><th>Status</th><th class="act"></th></tr></thead><tbody>"#,
    );
    for row in rows {
        let id = row.get("id").and_then(Value::as_str).unwrap_or("");
        let symbol_id = row.get("symbol_id").and_then(Value::as_str).unwrap_or("");
        let ticker = row
            .get("ticker")
            .and_then(Value::as_str)
            .unwrap_or(symbol_id);
        let product = row.get("product").and_then(Value::as_str).unwrap_or("");
        let side = row.get("side").and_then(Value::as_str).unwrap_or("");
        let order_type = row.get("type").and_then(Value::as_str).unwrap_or("");
        let status = row.get("status").and_then(Value::as_str).unwrap_or("");
        let reason = row.get("reason").and_then(Value::as_str).unwrap_or("");
        let qty = row.get("qty").and_then(Value::as_i64).unwrap_or(0);
        let simulated = row.get("simulated").and_then(Value::as_bool).unwrap_or(false);
        let source = row.get("source").and_then(Value::as_str).unwrap_or("local_paper");
        let ext_id = row.get("external_order_id").and_then(Value::as_str).unwrap_or("");
        let latency_ms = row.get("latency_ms").and_then(Value::as_i64);
        let ts = row.get("ts").and_then(Value::as_i64).unwrap_or(0);
        let price = row
            .get("avg_fill")
            .and_then(Value::as_f64)
            .or_else(|| row.get("price").and_then(Value::as_f64))
            .or_else(|| row.get("trigger").and_then(Value::as_f64));
        let price_text = if row.get("avg_fill").and_then(Value::as_f64).is_some() {
            nf(price, 2)
        } else if row.get("price").and_then(Value::as_f64).is_some() {
            nf(price, 2)
        } else if row.get("trigger").and_then(Value::as_f64).is_some() {
            format!("@{}", nf(price, 2))
        } else {
            "—".into()
        };
        let is_sbx = source == "upstox_sandbox";
        let sbx_sub = if is_sbx {
            let lat = latency_ms.map(|ms| format!(" · {ms} ms")).unwrap_or_default();
            let oid = if ext_id.is_empty() { String::new() } else { format!(" · #{ext_id}") };
            format!(" · SANDBOX{oid}{lat}")
        } else if simulated {
            " · sim".into()
        } else {
            String::new()
        };
        let act_html = if status == "OPEN" {
            let mod_btn = if is_sbx && (order_type == "LIMIT" || order_type == "SL") {
                format!(
                    r#"<button data-mod="{}" data-src="{}">Modify</button>"#,
                    esc(id),
                    esc(source)
                )
            } else {
                String::new()
            };
            format!(
                r#"<span class="act-row">{mod_btn}<button data-cancel="{}" data-src="{}">Cancel</button></span>"#,
                esc(id),
                esc(source)
            )
        } else {
            String::new()
        };
        html.push_str(&format!(
            r#"<tr><td class="sub">{}</td><td><div class="tk">{}</div><div class="sub">{}{}</div></td><td><span class="tag {}">{}</span></td><td>{}</td><td class="num">{}</td><td class="num">{}</td><td><span class="tag {}">{}</span>{}</td><td class="act">{}</td></tr>"#,
            fmt_time(ts),
            esc(ticker),
            esc(product),
            esc(&sbx_sub),
            if side == "BUY" { "buy" } else { "sell" },
            side,
            esc(order_type),
            qty,
            price_text,
            status.to_lowercase(),
            status,
            if reason.is_empty() { String::new() } else { format!(r#"<div class="sub">{}</div>"#, esc(reason)) },
            act_html
        ));
    }
    html.push_str("</tbody></table>");
    html
}

fn trades_html(state: &App) -> String {
    let Some(rows) = state
        .paper
        .as_ref()
        .and_then(|paper| paper.get("trades"))
        .and_then(Value::as_array)
    else {
        return String::new();
    };
    if rows.is_empty() {
        return r#"<div class="empty">No fills today.</div>"#.into();
    }
    let mut html = String::from(
        r#"<table class="ttable"><thead><tr><th>Time</th><th>Symbol</th><th>Side</th><th class="num">Qty</th><th class="num">Price</th><th class="num">Charges</th><th class="num">Realized</th><th>Note</th></tr></thead><tbody>"#,
    );
    for row in rows {
        let symbol_id = row.get("symbol_id").and_then(Value::as_str).unwrap_or("");
        let ticker = row
            .get("ticker")
            .and_then(Value::as_str)
            .unwrap_or(symbol_id);
        let product = row.get("product").and_then(Value::as_str).unwrap_or("");
        let side = row.get("side").and_then(Value::as_str).unwrap_or("");
        let qty = row.get("qty").and_then(Value::as_i64).unwrap_or(0);
        let price = row.get("price").and_then(Value::as_f64);
        let charges = row.get("charges").and_then(Value::as_f64);
        let realized = row.get("realized").and_then(Value::as_f64);
        let note = row.get("note").and_then(Value::as_str).unwrap_or("");
        let simulated = row.get("simulated").and_then(Value::as_bool).unwrap_or(false);
        let ts = row.get("ts").and_then(Value::as_i64).unwrap_or(0);
        html.push_str(&format!(
            r#"<tr><td class="sub">{}</td><td><div class="tk">{}</div><div class="sub">{}{}</div></td><td><span class="tag {}">{}</span></td><td class="num">{}</td><td class="num">{}</td><td class="num">{}</td><td class="num {}">{}</td><td class="sub">{}</td></tr>"#,
            fmt_time(ts),
            esc(ticker),
            esc(product),
            if simulated { " · sim" } else { "" },
            if side == "BUY" { "buy" } else { "sell" },
            side,
            qty,
            nf(price, 2),
            nf(charges, 2),
            cls(realized),
            if realized.map(|value| value != 0.0).unwrap_or(false) { signed(realized, 2) } else { "—".into() },
            esc(note)
        ));
    }
    html.push_str("</tbody></table>");
    html
}

fn holdings_html(state: &App) -> String {
    let Some(rows) = state
        .paper
        .as_ref()
        .and_then(|paper| paper.get("account"))
        .and_then(|account| account.get("holdings"))
        .and_then(Value::as_array)
    else {
        return String::new();
    };
    if rows.is_empty() {
        return r#"<div class="empty">No delivery holdings. CNC buys settle here.</div>"#.into();
    }
    let mut html = String::from(
        r#"<table class="ttable"><thead><tr><th>Symbol</th><th class="num">Qty</th><th class="num">Avg</th><th class="num">LTP</th><th class="num">Value</th><th class="num">P&amp;L</th><th class="act"></th></tr></thead><tbody>"#,
    );
    for row in rows {
        let symbol_id = row.get("symbol_id").and_then(Value::as_str).unwrap_or("");
        let ticker = row
            .get("ticker")
            .and_then(Value::as_str)
            .unwrap_or(symbol_id);
        let exchange = row.get("exchange").and_then(Value::as_str).unwrap_or("");
        let qty = row.get("qty").and_then(Value::as_i64).unwrap_or(0);
        let avg = row.get("avg").and_then(Value::as_f64);
        let ltp = row.get("ltp").and_then(Value::as_f64);
        let value = row.get("value").and_then(Value::as_f64);
        let unrealized = row.get("unrealized").and_then(Value::as_f64);
        html.push_str(&format!(
            r#"<tr><td><div class="tk">{}</div><div class="sub">CNC · {}</div></td><td class="num">{}</td><td class="num">{}</td><td class="num">{}</td><td class="num">{}</td><td class="num {}">{}</td><td class="act"><button data-sell="{}">Sell</button></td></tr>"#,
            esc(ticker),
            esc(exchange),
            qty,
            nf(avg, 2),
            nf(ltp, 2),
            money(value),
            cls(unrealized),
            signed(unrealized, 2),
            esc(symbol_id)
        ));
    }
    html.push_str("</tbody></table>");
    html
}

fn missions_html(state: &App) -> String {
    let Some(paper) = state.paper.as_ref() else { return String::new() };
    let xp = paper.get("xp").cloned().unwrap_or_default();
    let badges = xp.get("badges").cloned().unwrap_or_default();
    let level = xp.get("level").and_then(Value::as_i64).unwrap_or(1);
    let total_xp = xp.get("xp").and_then(Value::as_i64).unwrap_or(0);
    let next = xp.get("next").and_then(Value::as_i64);
    let pct = xp.get("pct").and_then(Value::as_i64).unwrap_or(0);
    let streak = xp
        .get("streak")
        .and_then(|value| value.get("streak"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let best = xp
        .get("streak")
        .and_then(|value| value.get("best"))
        .and_then(Value::as_i64)
        .unwrap_or(0);
    let total_trades = badges.get("total_trades").and_then(Value::as_i64).unwrap_or(0);
    let realized_total = badges.get("realized_total").and_then(Value::as_f64);
    let badge_defs = [
        ("first_trade", "First fill"),
        ("ten_trades", "10 fills"),
        ("green_day", "Green day"),
        ("three_day_streak", "3-day streak"),
        ("profit_10k", "₹10k realized"),
    ];
    let mut badges_html = String::new();
    for (key, label) in badge_defs {
        let on = badges.get(key).and_then(Value::as_bool).unwrap_or(false);
        badges_html.push_str(&format!(
            r#"<span class="badge {}">{}</span>"#,
            if on { "on" } else { "" },
            label
        ));
    }
    let mut missions = String::new();
    if let Some(rows) = paper.get("missions").and_then(Value::as_array) {
        for row in rows {
            let title = row.get("title").and_then(Value::as_str).unwrap_or("");
            let hint = row.get("hint").and_then(Value::as_str).unwrap_or("");
            let progress = row.get("progress").and_then(Value::as_i64).unwrap_or(0);
            let target = row.get("target").and_then(Value::as_i64).unwrap_or(1);
            let xp_value = row.get("xp").and_then(Value::as_i64).unwrap_or(0);
            let done = row.get("done").and_then(Value::as_bool).unwrap_or(false);
            let percent = ((progress as f64 / target.max(1) as f64) * 100.0).round() as i64;
            missions.push_str(&format!(
                r#"<div class="mission {}"><div class="mi"><div class="mt">{}</div><div class="mh">{}</div></div><div class="mp"><i style="width:{}%"></i></div><div class="mx">+{}</div></div>"#,
                if done { "done" } else { "" },
                esc(title),
                esc(hint),
                percent,
                xp_value
            ));
        }
    }
    let next_text = match next {
        Some(next) => format!("{} XP to level {}", next - total_xp, level + 1),
        None => "Max level".into(),
    };
    format!(
        r#"<div class="missions"><div class="xp-card"><div class="xp-top"><div class="xp-lvl">Level {level}</div><div class="xp-total">{total_xp} XP</div></div><div class="xp-bar"><i style="width:{pct}%"></i></div><div class="xp-meta"><span>{next_text}</span><span>{streak}-day streak · best {best}</span></div><div class="xp-badges">{badges_html}</div><div class="xp-meta"><span>{total_trades} fills · realized {}</span></div></div><div><div class="mission-head"><b>Today</b><button id="sessionBtn">Session report</button></div>{missions}</div></div>"#,
        money(realized_total)
    )
}

fn ticket_ref_price(state: &App, quote: Option<&Quote>) -> f64 {
    if state.ticket_type == "LIMIT" || state.ticket_type == "SL" {
        if let Some(value) = input_value("#tkPrice").parse::<f64>().ok().filter(|value| *value > 0.0) {
            return value;
        }
    }
    if state.ticket_type == "SL" || state.ticket_type == "SL-M" {
        if let Some(value) = input_value("#tkTrigger").parse::<f64>().ok().filter(|value| *value > 0.0) {
            return value;
        }
    }
    quote.map(|quote| quote.price).unwrap_or(0.0)
}

fn ticket_notional(app: &Rc<RefCell<App>>) -> (Option<Symbol>, Option<Quote>, f64, f64) {
    let meta = active_meta(app);
    let quote = meta.as_ref().and_then(|meta| active_quote(app, meta));
    let qty = input_value("#tkQty")
        .parse::<f64>()
        .ok()
        .filter(|value| value.is_finite())
        .unwrap_or(0.0);
    let state = app.borrow();
    let notional = ((ticket_ref_price(&state, quote.as_ref()) * qty * 100.0).round()) / 100.0;
    drop(state);
    (meta, quote, qty, notional)
}

fn tick_string(price: f64) -> String {
    let rounded = (price / 0.05).round() * 0.05;
    format!("{rounded:.2}")
}

fn render_ticket(app: &Rc<RefCell<App>>) {
    let meta = active_meta(app);
    let quote = meta.as_ref().and_then(|meta| active_quote(app, meta));
    let (ticket_symbol, side, product, order_type) = {
        let state = app.borrow();
        (
            state.ticket_symbol.clone(),
            state.ticket_side.clone(),
            state.ticket_product.clone(),
            state.ticket_type.clone(),
        )
    };
    if let Some(meta) = meta.as_ref() {
        if ticket_symbol.as_deref() != Some(meta.id.as_str()) {
            app.borrow_mut().ticket_symbol = Some(meta.id.clone());
        }
        let ticker = if meta.ticker.is_empty() { meta.key() } else { meta.ticker.clone() };
        set_text("#tkSym", &ticker);
        set_text("#tkName", &meta.name);
        set_html(
            "#tkLtp",
            &format!(
                r#"{}<small>last</small>"#,
                quote.as_ref().map(|quote| nf(Some(quote.price), 2)).unwrap_or_else(|| "—".into())
            ),
        );
    } else {
        set_text("#tkSym", "—");
        set_text("#tkName", "Choose a chart symbol");
        set_html("#tkLtp", "—<small>last</small>");
    }

    for button in qsa("#tkExec button") {
        let Some(mode) = dataset(&button, "exec") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().exec_mode = mode.clone();
            render_ticket(&app);
        });
    }
    for button in qsa("#tkSide button") {
        let on = dataset(&button, "side").as_deref() == Some(side.as_str());
        toggle_el_class(&button, "on", on);
    }
    set_select_value("#tkProduct", &product);
    set_select_value("#tkType", &order_type);
    let show_price = order_type == "LIMIT" || order_type == "SL";
    let show_trigger = order_type == "SL" || order_type == "SL-M";
    toggle_class("#tkPriceWrap", "hidden", !show_price);
    toggle_class("#tkTrigWrap", "hidden", !show_trigger);

    if input_value("#tkPrice").is_empty() {
        if let Some(quote) = quote.as_ref() {
            set_input_value("#tkPrice", &tick_string(quote.price));
        }
    }
    if input_value("#tkTrigger").is_empty() {
        if let Some(quote) = quote.as_ref() {
            set_input_value("#tkTrigger", &tick_string(quote.price));
        }
    }

    let (_, _, _, notional) = ticket_notional(app);
    let state = app.borrow();
    let leverage = state
        .paper
        .as_ref()
        .and_then(|paper| paper.get("settings"))
        .and_then(|settings| settings.get("leverage"))
        .and_then(Value::as_f64)
        .unwrap_or(5.0);
    let available = state
        .paper
        .as_ref()
        .and_then(|paper| paper.get("account"))
        .and_then(|account| account.get("available"))
        .and_then(Value::as_f64)
        .unwrap_or(0.0);
    drop(state);
    let margin = if product == "MIS" {
        notional / leverage
    } else if side == "BUY" {
        notional
    } else {
        0.0
    };
    set_html(
        "#tkEst",
        &format!(
            r#"<span>Notional</span><b>{}</b><span>Est. margin</span><b>{}</b><span>Available</span><b class="{}">{}</b><span>Charges (est.)</span><b id="tkCharges">…</b>"#,
            money(Some(notional)),
            money(Some(margin)),
            if available < margin { "down" } else { "" },
            money(Some(available))
        ),
    );

    let (exec_mode, sbx_ok) = {
        let state = app.borrow();
        (state.exec_mode.clone(), state.sandbox_configured)
    };
    let is_sandbox = exec_mode == "sandbox";
    for btn in qsa("#tkExec button") {
        let on = dataset(&btn, "exec").as_deref() == Some(exec_mode.as_str());
        toggle_el_class(&btn, "on", on);
    }
    if is_sandbox {
        show("#tkSbxStatus");
        let configured = sbx_ok.unwrap_or(false);
        if let Some(el) = by_id("tkSbxStatus") {
            let _ = el.set_class_name(if configured { "tk-sbx-status" } else { "tk-sbx-status err" });
            el.set_inner_html(if configured {
                r#"<span class="dot"></span><span>Sandbox Ready · api-sandbox.upstox.com/v3</span>"#
            } else {
                r#"<span class="dot"></span><span>Set UPSTOX_SANDBOX_TOKEN in .env</span>"#
            });
        }
    } else {
        hide("#tkSbxStatus");
    }

    let equity = meta.as_ref().map(|meta| is_equity(&meta.id)).unwrap_or(false);
    let can_trade = meta.is_some() && equity && !app.borrow().paper_busy && (!is_sandbox || sbx_ok.unwrap_or(false));
    if let Some(place) = by_id("tkPlace") {
        if can_trade {
            let _ = place.remove_attribute("disabled");
        } else {
            let _ = place.set_attribute("disabled", "");
        }
        let _ = place.set_class_name(&format!("tk-place {}", side.to_lowercase()));
        place.set_text_content(Some(
            &meta
                .as_ref()
                .map(|meta| {
                    let verb = if side == "BUY" { "Buy" } else { "Sell" };
                    if is_sandbox {
                        format!("Sandbox {verb} {}", meta.ticker)
                    } else {
                        format!("{verb} {}", meta.ticker)
                    }
                })
                .unwrap_or_else(|| "Buy".into()),
        ));
    }
    let note = if meta.is_none() {
        "Open a chart symbol to trade it.".to_string()
    } else if !equity {
        "Cash equity only in v1. Indices and F&O are not supported.".to_string()
    } else if is_sandbox && !sbx_ok.unwrap_or(false) {
        "Upstox Sandbox requires UPSTOX_SANDBOX_TOKEN in .env.".to_string()
    } else if is_sandbox {
        "Routed to Upstox Sandbox V3 + tracked in local paper portfolio. Zero real money.".to_string()
    } else if product == "CNC" && side == "SELL" {
        "Delivery sell uses your holdings; shorting needs MIS.".to_string()
    } else if !app
        .borrow()
        .paper
        .as_ref()
        .and_then(|paper| paper.get("market"))
        .and_then(|market| market.get("open"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        "Market closed: this is an after-hours simulation at the last traded price.".to_string()
    } else {
        "Simulated cash equity. No real orders are sent.".to_string()
    };
    set_text("#tkNote", &note);
    toggle_class("#tkNote", "warn", (meta.is_some() && !equity) || (is_sandbox && !sbx_ok.unwrap_or(false)));

    estimate_charges(app.clone());
}

fn estimate_charges(app: Rc<RefCell<App>>) {
    let (_, _, _, notional) = ticket_notional(&app);
    if notional == 0.0 {
        set_text("#tkCharges", "—");
        return;
    }
    let (side, product, exchange) = {
        let state = app.borrow();
        let meta = active_meta(&app);
        (
            state.ticket_side.clone(),
            state.ticket_product.clone(),
            meta.map(|meta| meta.exchange).unwrap_or_else(|| "NSE".into()),
        )
    };
    let key = format!("{side}|{product}|{exchange}|{notional}");
    {
        let mut state = app.borrow_mut();
        if state.paper_last_estimate == key {
            return;
        }
        state.paper_last_estimate = key;
        state.paper_estimate_seq += 1;
    }
    let seq = app.borrow().paper_estimate_seq;
    spawn_local(async move {
        let url = format!(
            "/api/paper/charges?side={}&product={}&notional={}&exchange={}",
            encode(&side),
            encode(&product),
            notional,
            encode(&exchange)
        );
        let value = api(&url, "GET", None).await;
        if app.borrow().paper_estimate_seq != seq {
            return;
        }
        let total = value
            .get("charges")
            .and_then(|charges| charges.get("total"))
            .and_then(Value::as_f64);
        set_text("#tkCharges", &money(total));
    });
}

fn sync_ticket(app: &Rc<RefCell<App>>, force: bool) {
    let Some(meta) = active_meta(app) else { return };
    let quote = active_quote(app, &meta);
    let changed = force || app.borrow().ticket_symbol.as_deref() != Some(meta.id.as_str());
    if changed {
        {
            let mut state = app.borrow_mut();
            state.ticket_symbol = Some(meta.id.clone());
            state.paper_last_estimate.clear();
        }
        if let Some(quote) = quote {
            set_input_value("#tkPrice", &tick_string(quote.price));
            set_input_value("#tkTrigger", &tick_string(quote.price));
        }
    }
    render_ticket(app);
}

fn place(app: Rc<RefCell<App>>) {
    let Some(meta) = active_meta(&app) else {
        toast("Pick a chart symbol first", "bad");
        return;
    };
    if !is_equity(&meta.id) {
        toast("Cash equity only in v1", "bad");
        return;
    }
    let qty = input_value("#tkQty").parse::<i64>().ok().unwrap_or(0);
    if qty <= 0 {
        toast("Quantity must be a whole number", "bad");
        return;
    }
    let (side, product, order_type) = {
        let state = app.borrow();
        (
            state.ticket_side.clone(),
            state.ticket_product.clone(),
            state.ticket_type.clone(),
        )
    };
    let price = input_value("#tkPrice").parse::<f64>().ok();
    let trigger = input_value("#tkTrigger").parse::<f64>().ok();
    if (order_type == "LIMIT" || order_type == "SL") && !price.unwrap_or(0.0).gt(&0.0) {
        toast("Enter a valid price", "bad");
        return;
    }
    if (order_type == "SL" || order_type == "SL-M") && !trigger.unwrap_or(0.0).gt(&0.0) {
        toast("Enter a valid trigger", "bad");
        return;
    }
    app.borrow_mut().paper_busy = true;
    render_ticket(&app);
    let mut body = json!({
        "symbolId": meta.id,
        "ticker": meta.ticker,
        "name": meta.name,
        "exchange": meta.exchange,
        "side": side,
        "qty": qty,
        "type": order_type,
        "product": product,
    });
    if let Some(price) = price.filter(|value| *value > 0.0) {
        body["price"] = json!(price);
    }
    if let Some(trigger) = trigger.filter(|value| *value > 0.0) {
        body["trigger"] = json!(trigger);
    }
    let endpoint = if app.borrow().exec_mode == "sandbox" {
        "/api/sandbox/orders"
    } else {
        "/api/paper/orders"
    };
    spawn_local(async move {
        let out = api(endpoint, "POST", Some(&body)).await;
        app.borrow_mut().paper_busy = false;
        if out.get("error").is_some() {
            let err_msg = out
                .get("message")
                .or_else(|| out.get("error"))
                .and_then(Value::as_str)
                .unwrap_or("Order rejected");
            set_text("#tkNote", err_msg);
            toggle_class("#tkNote", "warn", true);
            toast(err_msg, "bad");
            return;
        }
        if let Some(paper) = out.get("paper") {
            app.borrow_mut().paper = Some(paper.clone());
        }
        render_all(&app);
        if let Some(order) = out.get("order") {
            let status = order.get("status").and_then(Value::as_str).unwrap_or("");
            let side = order.get("side").and_then(Value::as_str).unwrap_or("");
            let qty = order.get("qty").and_then(Value::as_i64).unwrap_or(0);
            let ticker = order.get("ticker").and_then(Value::as_str).unwrap_or("");
            let fill = order.get("avg_fill").and_then(Value::as_f64);
            let suffix = fill
                .map(|price| format!(" @ {}", nf(Some(price), 2)))
                .unwrap_or_default();
            let sbx_tag = if let Some(upx) = out.get("upstox") {
                let oid = upx.get("order_id").and_then(Value::as_str).unwrap_or("");
                let lat = upx.get("latency_ms").and_then(Value::as_i64).map(|ms| format!(" ({ms} ms)")).unwrap_or_default();
                format!(" · SBX #{oid}{lat}")
            } else {
                String::new()
            };
            toast(
                &format!("{side} {qty} {ticker} · {status}{suffix}{sbx_tag}"),
                if status == "FILLED" { "good" } else { "" },
            );
        }
    });
}

fn session_report(app: Rc<RefCell<App>>) {
    spawn_local(async move {
        let value = api("/api/paper/session", "GET", None).await;
        if value.get("error").is_some() {
            toast(
                value
                    .get("message")
                    .or_else(|| value.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("Session report failed"),
                "bad",
            );
            return;
        }
        let Some(report) = value.get("report") else { return };
        let mut rows = Vec::new();
        rows.push(("Day", report.get("day").and_then(Value::as_str).unwrap_or("").to_string()));
        rows.push(("Fills", report.get("fills").and_then(Value::as_i64).unwrap_or(0).to_string()));
        rows.push(("Orders", report.get("orders").and_then(Value::as_i64).unwrap_or(0).to_string()));
        rows.push(("Realized", money(report.get("realized").and_then(Value::as_f64))));
        rows.push(("Charges", money(report.get("charges").and_then(Value::as_f64))));
        rows.push((
            "Wins / losses",
            format!(
                "{} / {} ({}%)",
                report.get("wins").and_then(Value::as_i64).unwrap_or(0),
                report.get("losses").and_then(Value::as_i64).unwrap_or(0),
                report.get("winRate").and_then(Value::as_i64).unwrap_or(0)
            ),
        ));
        let best = report.get("best").and_then(|best| {
            Some(format!(
                "{} {}",
                best.get("ticker").and_then(Value::as_str).unwrap_or(""),
                signed(best.get("realized").and_then(Value::as_f64), 2)
            ))
        }).unwrap_or_else(|| "—".into());
        let worst = report.get("worst").and_then(|worst| {
            Some(format!(
                "{} {}",
                worst.get("ticker").and_then(Value::as_str).unwrap_or(""),
                signed(worst.get("realized").and_then(Value::as_f64), 2)
            ))
        }).unwrap_or_else(|| "—".into());
        rows.push(("Best", best));
        rows.push(("Worst", worst));
        rows.push(("Overtraded", if report.get("overtraded").and_then(Value::as_bool).unwrap_or(false) { "Yes — more than 6 fills" } else { "No" }.into()));
        let mut html = String::new();
        for (key, value) in rows {
            html.push_str(&format!(r#"<div class="row"><span>{}</span><b>{}</b></div>"#, key, value));
        }
        html.push_str(&format!(
            r#"<div class="sub" style="color:var(--dim2);font-size:9.5px;line-height:1.5">{}</div>"#,
            esc(report.get("note").and_then(Value::as_str).unwrap_or(""))
        ));
        set_html("#pmBody", &html);
        show("#paperModal");
        refresh(app);
    });
}

fn reset_account(app: Rc<RefCell<App>>) {
    let current = app
        .borrow()
        .paper
        .as_ref()
        .and_then(|paper| paper.get("settings"))
        .and_then(|settings| settings.get("capital"))
        .and_then(Value::as_f64)
        .unwrap_or(1_000_000.0);
    let text = format!("Starting capital for the paper account (₹)");
    let current_text = current.to_string();
    let Some(raw) = window()
        .prompt_with_message_and_default(&text, &current_text)
        .ok()
        .flatten()
    else {
        return;
    };
    let capital = raw.replace(',', "").parse::<f64>().ok().unwrap_or(0.0);
    if !capital.is_finite() || capital < 10_000.0 {
        toast("Enter at least ₹10,000", "bad");
        return;
    }
    let confirm = format!(
        "Reset paper account to ₹{}? All simulated orders, positions and XP will be cleared.",
        nf(Some(capital), 0)
    );
    if !window().confirm_with_message(&confirm).ok().unwrap_or(false) {
        return;
    }
    spawn_local(async move {
        let out = api("/api/paper/reset", "POST", Some(&json!({"capital": capital}))).await;
        if out.get("error").is_some() {
            toast(
                out.get("message")
                    .or_else(|| out.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("Reset failed"),
                "bad",
            );
            return;
        }
        if let Some(paper) = out.get("paper") {
            app.borrow_mut().paper = Some(paper.clone());
        }
        render_all(&app);
        toast(&format!("Paper account reset to ₹{}", nf(Some(capital), 0)), "good");
    });
}

fn connect(app: &Rc<RefCell<App>>) {
    if app.borrow().paper_source.is_some() {
        return;
    }
    let Ok(source) = web_sys::EventSource::new("/api/paper/stream") else { return };
    {
        let app = app.clone();
        on(&source, "hello", move |event: web_sys::MessageEvent| {
            let Some(text) = event.data().as_string() else { return };
            let Ok(value) = serde_json::from_str::<Value>(&text) else { return };
            app.borrow_mut().paper = Some(value);
            render_all(&app);
        });
    }
    {
        let app = app.clone();
        on(&source, "paper", move |_event: web_sys::MessageEvent| {
            let app = app.clone();
            set_timeout(350, move || refresh(app));
        });
    }
    {
        let app = app.clone();
        on(&source, "error", move |_event: web_sys::Event| {
            {
                let mut state = app.borrow_mut();
                if let Some(source) = state.paper_source.take() {
                    source.close();
                }
            }
            let app = app.clone();
            set_timeout(5_000, move || {
                if app.borrow().paper_open {
                    connect(&app);
                }
            });
        });
    }
    app.borrow_mut().paper_source = Some(source);
}

fn paper_marks(app: &Rc<RefCell<App>>) {
    let (trades, positions) = {
        let state = app.borrow();
        let Some(paper) = state.paper.as_ref() else { return };
        (
            paper.get("trades").and_then(Value::as_array).cloned().unwrap_or_default(),
            paper
                .get("account")
                .and_then(|account| account.get("positions"))
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default(),
        )
    };
    let count = app.borrow().panes.len();
    for index in 0..count {
        let (main, bars, symbol_id) = {
            let state = app.borrow();
            let Some(pane) = state.panes.get(index) else { continue };
            (pane.main.clone(), pane.bars.clone(), pane.symbol.id.clone())
        };
        let Some(main) = main else { continue };
        let mut by_time: BTreeMap<i64, (i64, i64, String)> = BTreeMap::new();
        for trade in trades.iter().filter(|trade| trade.get("symbol_id").and_then(Value::as_str) == Some(symbol_id.as_str())).take(40) {
            let ts = trade.get("ts").and_then(Value::as_i64).unwrap_or(0) / 1000;
            let time = bars
                .iter()
                .take_while(|bar| bar.time <= ts)
                .last()
                .map(|bar| bar.time)
                .unwrap_or_else(|| bars.first().map(|bar| bar.time).unwrap_or(ts));
            let qty = trade.get("qty").and_then(Value::as_i64).unwrap_or(0);
            let side = trade.get("side").and_then(Value::as_str).unwrap_or("BUY");
            let entry = by_time.entry(time).or_insert((0, 0, "BUY".into()));
            if side == "BUY" {
                entry.0 += qty;
            } else {
                entry.1 += qty;
            }
            entry.2 = side.to_string();
        }
        let markers: Vec<Value> = by_time
            .iter()
            .map(|(time, (buy, sell, last))| {
                let text = [
                    if *buy > 0 { format!("B {buy}") } else { String::new() },
                    if *sell > 0 { format!("S {sell}") } else { String::new() },
                ]
                .into_iter()
                .filter(|value| !value.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
                json!({
                    "time": *time,
                    "position": if last == "BUY" { "belowBar" } else { "aboveBar" },
                    "color": if *sell > 0 && *buy == 0 { "#ff453a" } else if *buy > 0 && *sell == 0 { "#30d158" } else { "#f5f5f7" },
                    "shape": if last == "BUY" { "arrowUp" } else { "arrowDown" },
                    "text": text,
                })
            })
            .collect();
        api::set_markers(&main, &api::to_js(&json!(markers)));
        let old_lines = {
            let mut state = app.borrow_mut();
            state.panes.get_mut(index).map(|pane| std::mem::take(&mut pane.paper_lines)).unwrap_or_default()
        };
        for line in old_lines {
            api::remove_price_line(&main, &line);
        }
        if let Some(position) = positions.iter().find(|position| position.get("symbol_id").and_then(Value::as_str) == Some(symbol_id.as_str())) {
            let avg = position.get("avg").and_then(Value::as_f64).unwrap_or(0.0);
            let line = api::create_price_line(&main, &api::to_js(&json!({
                "price": avg,
                "color": "#f5f5f7",
                "lineWidth": 1,
                "lineStyle": 2,
                "axisLabelVisible": true,
                "title": format!("avg {}", nf(Some(avg), 2))
            })));
            if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                pane.paper_lines.push(line);
            }
        }
    }
}

fn wire(app: &Rc<RefCell<App>>) {
    for button in qsa("#tdTabs button") {
        let Some(tab) = dataset(&button, "tab") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| set_tab(&app, &tab));
    }
    if let Some(button) = by_id("tradeBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            if app.borrow().paper_open {
                close_dock(&app);
            } else {
                open_dock(&app, "positions");
            }
        });
    }
    if let Some(button) = by_id("tdClose") {
        let app = app.clone();
        on_click(&button, move |_event| close_dock(&app));
    }
    if let Some(button) = by_id("tdReset") {
        let app = app.clone();
        on_click(&button, move |_event| reset_account(app.clone()));
    }
    if let Some(button) = by_id("pmClose") {
        on_click(&button, move |_event| hide("#paperModal"));
    }
    if let Some(modal) = by_id("paperModal") {
        on_click(&modal, move |event| {
            if let Some(target) = event.target().and_then(|value| value.dyn_into::<Element>().ok()) {
                if target.id() == "paperModal" {
                    hide("#paperModal");
                }
            }
        });
    }
    for button in qsa("#tkExec button") {
        let Some(mode) = dataset(&button, "exec") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().exec_mode = mode.clone();
            render_ticket(&app);
        });
    }
    for button in qsa("#tkSide button") {
        let Some(side) = dataset(&button, "side") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().ticket_side = side.clone();
            render_ticket(&app);
        });
    }
    if let Some(select) = qs("#tkProduct") {
        let app = app.clone();
        on(&select, "change", move |event: web_sys::Event| {
            if let Some(target) = event.target().and_then(|value| value.dyn_into::<web_sys::HtmlSelectElement>().ok()) {
                app.borrow_mut().ticket_product = target.value();
                render_ticket(&app);
            }
        });
    }
    if let Some(select) = qs("#tkType") {
        let app = app.clone();
        on(&select, "change", move |event: web_sys::Event| {
            if let Some(target) = event.target().and_then(|value| value.dyn_into::<web_sys::HtmlSelectElement>().ok()) {
                app.borrow_mut().ticket_type = target.value();
                render_ticket(&app);
            }
        });
    }
    for selector in ["#tkQty", "#tkPrice", "#tkTrigger"] {
        if let Some(input) = qs(selector) {
            let app = app.clone();
            on_input(&input, move |_event| {
                app.borrow_mut().paper_last_estimate.clear();
                render_ticket(&app);
            });
        }
    }
    if let Some(button) = by_id("tkPlace") {
        let app = app.clone();
        on_click(&button, move |_event| place(app.clone()));
    }
    if let Some(button) = by_id("quickBuy") {
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().ticket_side = "BUY".into();
            open_dock(&app, "positions");
            sync_ticket(&app, true);
            focus_input("#tkQty");
        });
    }
    if let Some(button) = by_id("quickSell") {
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().ticket_side = "SELL".into();
            open_dock(&app, "positions");
            sync_ticket(&app, true);
            focus_input("#tkQty");
        });
    }
    if let Some(host) = by_id("tdTables") {
        let app = app.clone();
        on_click(&host, move |event| {
            let Some(target) = event.target().and_then(|value| value.dyn_into::<Element>().ok()) else { return };
            if let Ok(Some(button)) = target.closest("#sessionBtn") {
                let _ = button;
                session_report(app.clone());
                return;
            }
            if let Ok(Some(button)) = target.closest("[data-mod]") {
                let Some(id) = dataset(&button, "mod") else { return };
                let Some(new_price) = util::window()
                    .prompt_with_message("Enter new limit price:")
                    .ok()
                    .flatten()
                    .and_then(|s| s.trim().parse::<f64>().ok())
                    .filter(|p| *p > 0.0)
                else {
                    return;
                };
                let app = app.clone();
                spawn_local(async move {
                    let out = api(
                        &format!("/api/sandbox/orders/{}", encode(&id)),
                        "PUT",
                        Some(&json!({ "price": new_price })),
                    )
                    .await;
                    if out.get("error").is_some() {
                        toast(
                            out.get("message")
                                .or_else(|| out.get("error"))
                                .and_then(Value::as_str)
                                .unwrap_or("Modify failed"),
                            "bad",
                        );
                        return;
                    }
                    if let Some(paper) = out.get("paper") {
                        app.borrow_mut().paper = Some(paper.clone());
                    }
                    render_all(&app);
                    toast("Sandbox order modified", "good");
                });
                return;
            }
            if let Ok(Some(button)) = target.closest("[data-cancel]") {
                let Some(id) = dataset(&button, "cancel") else { return };
                let is_sbx = dataset(&button, "src").as_deref() == Some("upstox_sandbox");
                let app = app.clone();
                spawn_local(async move {
                    let url = if is_sbx {
                        format!("/api/sandbox/orders/{}", encode(&id))
                    } else {
                        format!("/api/paper/orders/{}", encode(&id))
                    };
                    let out = api(&url, "DELETE", Some(&json!({}))).await;
                    if out.get("error").is_some() {
                        toast(out.get("message").or_else(|| out.get("error")).and_then(Value::as_str).unwrap_or("Cancel failed"), "bad");
                        return;
                    }
                    if let Some(paper) = out.get("paper") {
                        app.borrow_mut().paper = Some(paper.clone());
                    }
                    render_all(&app);
                    toast(if is_sbx { "Sandbox order cancelled" } else { "Order cancelled" }, "");
                });
                return;
            }
            if let Ok(Some(button)) = target.closest("[data-close]") {
                let Some(id) = dataset(&button, "close") else { return };
                let row = app
                    .borrow()
                    .paper
                    .as_ref()
                    .and_then(|paper| paper.get("account"))
                    .and_then(|account| account.get("positions"))
                    .and_then(Value::as_array)
                    .and_then(|rows| rows.iter().find(|row| row.get("symbol_id").and_then(Value::as_str) == Some(id.as_str())).cloned());
                let Some(row) = row else { return };
                let qty = row.get("qty").and_then(Value::as_i64).unwrap_or(0).abs();
                let side = if row.get("qty").and_then(Value::as_i64).unwrap_or(0) > 0 { "SELL" } else { "BUY" };
                let body = json!({
                    "symbolId": id,
                    "ticker": row.get("ticker").cloned().unwrap_or(Value::Null),
                    "name": row.get("name").cloned().unwrap_or(Value::Null),
                    "exchange": row.get("exchange").cloned().unwrap_or(Value::Null),
                    "side": side, "qty": qty, "type": "MARKET", "product": "MIS"
                });
                let app = app.clone();
                spawn_local(async move {
                    let out = api("/api/paper/orders", "POST", Some(&body)).await;
                    if out.get("error").is_some() {
                        toast(out.get("message").or_else(|| out.get("error")).and_then(Value::as_str).unwrap_or("Close failed"), "bad");
                        return;
                    }
                    if let Some(paper) = out.get("paper") {
                        app.borrow_mut().paper = Some(paper.clone());
                    }
                    render_all(&app);
                    toast(&format!("{} closed", body.get("ticker").and_then(Value::as_str).unwrap_or("Position")), "");
                });
                return;
            }
            if let Ok(Some(button)) = target.closest("[data-sell]") {
                let Some(id) = dataset(&button, "sell") else { return };
                let holding = app
                    .borrow()
                    .paper
                    .as_ref()
                    .and_then(|paper| paper.get("account"))
                    .and_then(|account| account.get("holdings"))
                    .and_then(Value::as_array)
                    .and_then(|rows| rows.iter().find(|row| row.get("symbol_id").and_then(Value::as_str) == Some(id.as_str())).cloned());
                let Some(holding) = holding else { return };
                {
                    let mut state = app.borrow_mut();
                    state.ticket_symbol = Some(id.clone());
                    state.ticket_side = "SELL".into();
                    state.ticket_product = "CNC".into();
                }
                open_dock(&app, "holdings");
                sync_ticket(&app, true);
                let _ = holding;
            }
        });
    }
    let app_keys = app.clone();
    on_window_keydown(move |event| {
        if !app_keys.borrow().paper_open {
            return;
        }
        if event.key() == "Escape" {
            close_dock(&app_keys);
        }
        if input_focused() {
            return;
        }
        if event.key().eq_ignore_ascii_case("b") {
            app_keys.borrow_mut().ticket_side = "BUY".into();
            render_ticket(&app_keys);
        }
        if event.key().eq_ignore_ascii_case("s") {
            app_keys.borrow_mut().ticket_side = "SELL".into();
            render_ticket(&app_keys);
        }
    });
    set_interval(1_200, {
        let app = app.clone();
        move || {
            if !app.borrow().paper_open {
                return;
            }
            let Some(meta) = active_meta(&app) else { return };
            let ticket_symbol = app.borrow().ticket_symbol.clone();
            if ticket_symbol.as_deref() != Some(meta.id.as_str()) {
                {
                    let mut state = app.borrow_mut();
                    state.ticket_symbol = Some(meta.id.clone());
                    state.ticket_product = "MIS".into();
                    state.ticket_type = "MARKET".into();
                    state.ticket_side = "BUY".into();
                }
                set_input_value("#tkQty", "1");
                sync_ticket(&app, true);
            } else {
                let quote = active_quote(&app, &meta);
                if let Some(quote) = quote {
                    set_html("#tkLtp", &format!("{}<small>last</small>", nf(Some(quote.price), 2)));
                }
                let tab = app.borrow().paper_tab.clone();
                if tab == "positions" || tab == "holdings" {
                    let app = app.clone();
                    set_timeout(900, move || refresh(app));
                }
            }
        }
    });
}
