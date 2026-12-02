use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use chrono::{Datelike, TimeZone, Timelike, Utc};
use js_sys::Map;
use serde_json::{json, Value};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlElement};

use crate::{chart_api as api, state::*, util::*};

#[derive(Clone)]
struct Spec {
    id: &'static str,
    kind: &'static str,
    pane: usize,
    opts: Value,
    scale: Option<Value>,
    data: Value,
    price_lines: Vec<Value>,
}

pub fn init() {
    let app = Rc::new(RefCell::new(App::new()));
    install(app.clone());
    load_mine(&app);
    load_colors(&app);
    init_menus(&app);

    if let Some(grid) = qs("#chartsGrid") {
        let _ = grid.set_class_name("charts-grid layout-1");
    }
    create_pane(&app, default_symbol());
    load_bars(app.clone(), 0, false);
    set_active(&app, 0);

    bind_timeframes(&app);
    bind_ranges(&app);
    bind_watch_tabs(&app);
    bind_categories(&app);
    bind_search(&app);
    bind_rail(&app);
    bind_star_screenshot_fullscreen(&app);
    bind_keyboard(&app);
    bind_watch_list(&app);
    crate::trade::init(&app);

    build_ticker();
    connect_live(&app);
    set_timeout_fallback_markets(&app);
    load_extra(app.clone());
    set_interval(20_000, {
        let app = app.clone();
        move || load_extra(app.clone())
    });
    load_watch(app.clone());
    refresh_quotes(app.clone());

    set_interval(1_500, {
        let app = app.clone();
        let mut tick: u32 = 0;
        move || {
            tick += 1;
            let (count, active) = {
                let state = app.borrow();
                (state.panes.len(), state.active)
            };
            for index in 0..count {
                if index == active || tick % 3 == 0 {
                    poll_latest(app.clone(), index);
                }
            }
        }
    });

    set_interval(1_000, {
        let app = app.clone();
        move || update_clock(&app)
    });
}

fn load_mine(app: &Rc<RefCell<App>>) {
    let raw = storage_get("acb.mine").or_else(|| storage_get("me.mine"));
    let Some(raw) = raw else { return };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else { return };
    let Some(rows) = value.as_array() else { return };
    let mut mine = Vec::new();
    for row in rows {
        if let Some(id) = row.as_str() {
            let key = id.split('|').last().unwrap_or(id);
            mine.push(Symbol::new(
                id,
                key,
                "",
                if id.contains("NSE_") { "NSE" } else { "" },
            ));
        } else if let Ok(symbol) = serde_json::from_value::<Symbol>(row.clone()) {
            if !symbol.id.is_empty() {
                mine.push(symbol);
            }
        }
    }
    app.borrow_mut().mine = mine;
}

fn load_colors(app: &Rc<RefCell<App>>) {
    if let Some(raw) = storage_get("acb.indColors") {
        if let Ok(colors) = serde_json::from_str::<HashMap<String, String>>(&raw) {
            app.borrow_mut().ind_colors = colors;
        }
    }
}

fn save_mine(app: &Rc<RefCell<App>>) {
    let mine = app.borrow().mine.clone();
    if let Ok(text) = serde_json::to_string(&mine) {
        storage_set("acb.mine", &text);
    }
}

fn is_mine(app: &Rc<RefCell<App>>, id: &str) -> bool {
    app.borrow().mine.iter().any(|item| item.id == id)
}

fn mine_meta(symbol: &Symbol) -> Symbol {
    let mut out = symbol.clone();
    if out.ticker.is_empty() {
        out.ticker = symbol.key();
    }
    out
}

fn build_ticker() {
    let mut items = String::new();
    for (_, key, name) in TICKER {
        items.push_str(&format!(
            r#"<div class="titem" data-k="{}"><span class="tn">{}</span><span class="tp">—</span><span class="tc flat">—</span></div>"#,
            esc(key),
            name
        ));
    }
    let html = format!(
        r#"<div class="ticker-group">{items}</div><div class="ticker-group" aria-hidden="true">{items}</div>"#
    );
    set_html("#tickerTrack", &html);
    request_animation_frame(move || {
        let Some(track) = qs("#tickerTrack").and_then(|el| el.dyn_into::<HtmlElement>().ok()) else {
            return;
        };
        let width = track
            .query_selector(".ticker-group")
            .ok()
            .flatten()
            .map(|el| el.get_bounding_client_rect().width())
            .unwrap_or(0.0);
        if width > 0.0 {
            let seconds = (width / 52.0).round().max(35.0);
            set_el_style(&track, "animation-duration", &format!("{seconds:.0}s"));
        }
    });
}

fn paint_ticker(app: &Rc<RefCell<App>>) {
    let app = app.borrow();
    for el in qsa("#tickerTrack .titem") {
        let Some(key) = dataset(&el, "k") else { continue };
        let quote = if key.starts_with("yahoo:") {
            app.extra.get(&key)
        } else {
            app.markets.get(&key)
        };
        let Some(quote) = quote else { continue };
        if let Some(price) = el.query_selector(".tp").ok().flatten() {
            price.set_text_content(Some(&nf(
                Some(quote.price),
                if quote.price < 1.0 { 4 } else { 2 },
            )));
        }
        if let Some(change) = el.query_selector(".tc").ok().flatten() {
            change.set_text_content(Some(&format!(
                "{} ({}%)",
                signed(Some(quote.change), 2),
                signed(Some(quote.change_pct), 2)
            )));
            let _ = change.set_class_name(&format!("tc {}", cls(Some(quote.change))));
        }
    }
}

fn load_extra(app: Rc<RefCell<App>>) {
    spawn_local(async move {
        let ids = extra_ids();
        let url = format!(
            "/api/charts/quotes?ids={}",
            encode(&ids.join(","))
        );
        let Ok(value) = fetch_json(&url).await else { return };
        let mut state = app.borrow_mut();
        if let Some(rows) = value.get("quotes").and_then(Value::as_array) {
            for row in rows {
                if let Ok(quote) = serde_json::from_value::<Quote>(row.clone()) {
                    state.extra.insert(quote.id.clone(), quote);
                }
            }
        }
        drop(state);
        paint_ticker(&app);
    });
}

fn set_sse(app: &Rc<RefCell<App>>, mode: &str) {
    app.borrow_mut().sse = mode.into();
    if let Some(dot) = qs("#sse-dot") {
        let _ = dot.set_class_name(if mode == "live" { "live" } else { "dead" });
    }
    set_text(
        "#sse-txt",
        if mode == "live" {
            "live"
        } else if mode == "connecting" {
            "connecting"
        } else {
            "offline"
        },
    );
}

fn connect_live(app: &Rc<RefCell<App>>) {
    let Ok(source) = web_sys::EventSource::new("/api/live") else {
        set_sse(app, "offline");
        return;
    };

    {
        let app = app.clone();
        on(&source, "open", move |_event: web_sys::Event| {
            set_sse(&app, "live");
        });
    }
    {
        let app = app.clone();
        on(&source, "markets", move |event: web_sys::MessageEvent| {
            let Some(text) = event.data().as_string() else { return };
            let Ok(value) = serde_json::from_str::<Value>(&text) else { return };
            {
                let mut app = app.borrow_mut();
                if let Some(rows) = value.get("markets").and_then(Value::as_array) {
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
                            prev_close: row
                                .get("prevClose")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0),
                            at: None,
                        };
                        app.markets.insert(quote.id.clone(), quote);
                    }
                }
            }
            set_sse(&app, "live");
            paint_ticker(&app);
        });
    }
    {
        let app = app.clone();
        on(&source, "ping", move |_event: web_sys::Event| {
            set_sse(&app, "live");
        });
    }
    {
        let app = app.clone();
        on(&source, "error", move |_event: web_sys::Event| {
            {
                let mut state = app.borrow_mut();
                if let Some(source) = state.live_source.take() {
                    source.close();
                }
            }
            set_sse(&app, "offline");
            let app = app.clone();
            set_timeout(6_000, move || connect_live(&app));
        });
    }
    app.borrow_mut().live_source = Some(source);
}

fn set_timeout_fallback_markets(app: &Rc<RefCell<App>>) {
    let app = app.clone();
    set_timeout(4_000, move || {
        if !app.borrow().markets.is_empty() {
            return;
        }
        let app = app.clone();
        spawn_local(async move {
            let Ok(value) = fetch_json("/api/markets").await else { return };
            {
                let mut app_mut = app.borrow_mut();
                if let Some(rows) = value.get("markets").and_then(Value::as_array) {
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
                            prev_close: row
                                .get("prevClose")
                                .and_then(Value::as_f64)
                                .unwrap_or(0.0),
                            at: None,
                        };
                        app_mut.markets.insert(quote.id.clone(), quote);
                    }
                }
            }
            paint_ticker(&app);
        });
    });
}

fn create_pane(app: &Rc<RefCell<App>>, meta: Symbol) {
    let Some(grid) = qs("#chartsGrid") else { return };
    let Ok(element) = document().create_element("div") else { return };
    let Ok(element) = element.dyn_into::<HtmlElement>() else { return };
    let _ = element.set_class_name("pane");
    element.set_inner_html(
        r#"<div class="pane-head"><span class="ps"></span><span class="pn"></span><span class="pp"></span><span class="pc"></span></div><div class="pane-ohlc"></div>"#,
    );
    let _ = grid.append_child(&element);

    let app_tick = app.clone();
    let tick = Closure::wrap(Box::new(move |time: f64, kind: i32| -> JsValue {
        let iv = app_tick.borrow().iv.clone();
        let ms = (time * 1000.0) as i64;
        let text = if is_intraday(&iv) {
            if kind >= 3 {
                fmt_time(ms)
            } else {
                fmt_date(ms)
            }
        } else if kind == 0 {
            fmt_year(ms)
        } else {
            fmt_date(ms)
        };
        JsValue::from_str(&text)
    }) as Box<dyn FnMut(f64, i32) -> JsValue>);

    let options = api::chart_options_with_formatter(tick.as_ref());
    let chart = api::create_chart(&element, &options);
    let index = app.borrow().panes.len();

    let app_cross = app.clone();
    let cross = Closure::wrap(Box::new(move |param: JsValue| {
        on_crosshair(app_cross.clone(), index, param);
    }) as Box<dyn FnMut(JsValue)>);
    api::call1(&chart, "subscribeCrosshairMove", cross.as_ref());

    let app_click = app.clone();
    let click = Closure::wrap(Box::new(move |param: JsValue| {
        on_chart_click(app_click.clone(), index, param);
    }) as Box<dyn FnMut(JsValue)>);
    api::call1(&chart, "subscribeClick", click.as_ref());

    let app_range = app.clone();
    let range = Closure::wrap(Box::new(move |value: JsValue| {
        on_visible_range(app_range.clone(), index, value);
    }) as Box<dyn FnMut(JsValue)>);
    let time_scale = api::chart_time_scale(&chart);
    api::call1(&time_scale, "subscribeVisibleLogicalRangeChange", range.as_ref());

    let mut pane = Pane {
        el: element,
        chart,
        main: None,
        overlays: HashMap::new(),
        pane_sig: String::new(),
        bars: Vec::new(),
        more: false,
        loading: false,
        symbol: meta,
        quote: None,
        hover_bar: None,
        quote_last: 0,
        lines: Vec::new(),
        paper_lines: Vec::new(),
        _tick: Some(tick),
        _crosshair: Some(cross),
        _click: Some(click),
        _range: Some(range),
    };
    let chart_type = app.borrow().chart_type.clone();
    add_main_series_to_pane(&mut pane, &chart_type);
    app.borrow_mut().panes.push(pane);
    paint_pane_head(app, index);
}

fn add_main_series_to_pane(pane: &mut Pane, chart_type: &str) {
    if let Some(main) = pane.main.take() {
        api::remove_series(&pane.chart, &main);
    }
    let common = json!({"priceLineVisible": true, "lastValueVisible": true});
    let (kind, options) = match chart_type {
        "bars" => (
            "bar",
            merge(
                common,
                json!({"upColor": "#30d158", "downColor": "#ff453a", "priceLineColor": "#f5f5f7"}),
            ),
        ),
        "line" => (
            "line",
            merge(
                common,
                json!({"color": "#f5f5f7", "lineWidth": 2, "priceLineVisible": false}),
            ),
        ),
        "area" => (
            "area",
            merge(
                common,
                json!({"lineColor": "#f5f5f7", "topColor": "rgba(245,245,247,.18)", "bottomColor": "rgba(245,245,247,.01)", "lineWidth": 2, "priceLineVisible": false}),
            ),
        ),
        _ => (
            "candles",
            merge(
                common,
                json!({"upColor": "#30d158", "downColor": "#ff453a", "borderVisible": false, "wickUpColor": "#30d158", "wickDownColor": "#ff453a", "priceLineColor": "#f5f5f7"}),
            ),
        ),
    };
    let options = api::to_js(&options);
    pane.main = Some(api::add_series(&pane.chart, kind, &options, None));
}

fn merge(mut base: Value, extra: Value) -> Value {
    if let (Some(base), Some(extra)) = (base.as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            base.insert(key.clone(), value.clone());
        }
    }
    base
}

fn destroy_pane(pane: Pane) {
    api::remove_chart(&pane.chart);
    pane.el.remove();
}

fn set_layout(app: &Rc<RefCell<App>>, n: usize) {
    if !matches!(n, 1 | 2 | 4 | 6 | 8) {
        return;
    }
    app.borrow_mut().layout = n;
    if let Some(grid) = qs("#chartsGrid") {
        let _ = grid.set_class_name(&format!("charts-grid layout-{n}"));
    }

    loop {
        let pane = {
            let mut state = app.borrow_mut();
            if state.panes.len() <= n {
                break;
            }
            state.panes.pop()
        };
        if let Some(pane) = pane {
            destroy_pane(pane);
        }
    }

    let existing: HashSet<String> = app
        .borrow()
        .panes
        .iter()
        .map(|pane| pane.symbol.id.clone())
        .collect();
    let mut used = existing;
    let mut k = 0usize;
    loop {
        let len = app.borrow().panes.len();
        if len >= n {
            break;
        }
        let (id, ticker, name, exchange) = PANE_POOL[k % PANE_POOL.len()];
        k += 1;
        let mut symbol = Symbol::new(id, ticker, name, exchange);
        if used.contains(&symbol.id) {
            let (id, ticker, name, exchange) = PANE_POOL[(k + 2) % PANE_POOL.len()];
            symbol = Symbol::new(id, ticker, name, exchange);
        }
        used.insert(symbol.id.clone());
        create_pane(app, symbol);
    }

    let active = {
        let mut state = app.borrow_mut();
        state.active = state.active.min(state.panes.len().saturating_sub(1));
        state.active
    };
    let count = app.borrow().panes.len();
    for i in 0..count {
        let is_active = i == active;
        if let Some(pane) = app.borrow().panes.get(i) {
            toggle_el_class(&pane.el, "active", is_active);
        }
        let empty = app.borrow().panes[i].bars.is_empty();
        if empty {
            load_bars(app.clone(), i, false);
        }
    }
    set_active(app, active);
    for button in qsa("#layoutMenu button") {
        let on = dataset(&button, "n")
            .and_then(|value| value.parse::<usize>().ok())
            == Some(n);
        toggle_el_class(&button, "on", on);
    }
}

fn set_active(app: &Rc<RefCell<App>>, index: usize) {
    let length = app.borrow().panes.len();
    if index >= length {
        return;
    }
    {
        let mut state = app.borrow_mut();
        state.active = index;
        state.search_target = index;
    }
    let count = app.borrow().panes.len();
    for i in 0..count {
        if let Some(pane) = app.borrow().panes.get(i) {
            toggle_el_class(&pane.el, "active", i == index);
        }
    }
    let (symbol, quote) = {
        let state = app.borrow();
        let pane = &state.panes[index];
        (
            pane.symbol.clone(),
            pane.quote
                .clone()
                .or_else(|| state.quotes.get(&pane.symbol.id).cloned()),
        )
    };
    set_input_value("#symSearch", &symbol.ticker);
    if let Some(quote) = quote {
        apply_quote(app, quote);
    } else {
        set_text("#qbPrice", "—");
        set_text("#qbChg", "");
        set_text("#qbRange", "");
    }
    paint_pane_head(app, index);

    let should_load = {
        let state = app.borrow();
        let pane = &state.panes[index];
        pane.quote_last == 0 || now_ms() - pane.quote_last > 3000
    };
    if should_load {
        load_quote(app.clone(), index);
    }
}

fn paint_pane_head(app: &Rc<RefCell<App>>, index: usize) {
    let state = app.borrow();
    let Some(pane) = state.panes.get(index) else { return };
    let quote = pane
        .quote
        .clone()
        .or_else(|| state.quotes.get(&pane.symbol.id).cloned());
    let Ok(Some(head)) = pane.el.query_selector(".pane-head") else { return };
    if let Some(el) = head.query_selector(".ps").ok().flatten() {
        el.set_text_content(Some(if pane.symbol.ticker.is_empty() {
            "—"
        } else {
            &pane.symbol.ticker
        }));
    }
    if let Some(el) = head.query_selector(".pn").ok().flatten() {
        el.set_text_content(Some(&pane.symbol.name));
    }
    if let Some(quote) = quote {
        if let Some(el) = head.query_selector(".pp").ok().flatten() {
            el.set_text_content(Some(&nf(Some(quote.price), pane.symbol.price_precision)));
            let _ = el.set_class_name(&format!("pp {}", cls(Some(quote.change))));
        }
        if let Some(el) = head.query_selector(".pc").ok().flatten() {
            el.set_text_content(Some(&format!("{}%", signed(Some(quote.change_pct), 2))));
            let _ = el.set_class_name(&format!("pc {}", cls(Some(quote.change_pct))));
        }
    } else {
        if let Some(el) = head.query_selector(".pp").ok().flatten() {
            el.set_text_content(Some("—"));
        }
        if let Some(el) = head.query_selector(".pc").ok().flatten() {
            el.set_text_content(Some(""));
        }
    }
    if pane.hover_bar.is_none() {
        if let Some(last) = pane.bars.last() {
            paint_pane_ohlc(app, index, last.clone());
        }
    }
}

fn paint_pane_ohlc(app: &Rc<RefCell<App>>, index: usize, bar: Bar) {
    let state = app.borrow();
    let Some(pane) = state.panes.get(index) else { return };
    let quote = pane
        .quote
        .clone()
        .or_else(|| state.quotes.get(&pane.symbol.id).cloned());
    let change = quote
        .as_ref()
        .filter(|quote| quote.prev_close != 0.0)
        .map(|quote| bar.close - quote.prev_close);
    let pct = quote
        .as_ref()
        .filter(|quote| quote.prev_close != 0.0)
        .map(|quote| (bar.close - quote.prev_close) / quote.prev_close * 100.0);
    let mut html = format!(
        "O <b>{}</b> H <b>{}</b> L <b>{}</b> C <b>{}</b>",
        nf(Some(bar.open), 2),
        nf(Some(bar.high), 2),
        nf(Some(bar.low), 2),
        nf(Some(bar.close), 2)
    );
    if let (Some(change), Some(pct)) = (change, pct) {
        html.push_str(&format!(
            " <span class=\"{}\">{} ({}%)</span>",
            cls(Some(change)),
            signed(Some(change), 2),
            signed(Some(pct), 2)
        ));
    }
    if let Ok(Some(el)) = pane.el.query_selector(".pane-ohlc") {
        el.set_inner_html(&html);
    }
}

fn load_bars(app: Rc<RefCell<App>>, index: usize, more: bool) {
    let (symbol_id, iv, first_time, loading) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (
            pane.symbol.id.clone(),
            state.iv.clone(),
            pane.bars.first().map(|bar| bar.time),
            pane.loading,
        )
    };
    if loading {
        return;
    }
    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
        pane.loading = true;
    }
    spawn_local(async move {
        let mut url = format!(
            "/api/charts/bars?id={}&iv={}",
            encode(&symbol_id),
            encode(&iv)
        );
        if more {
            if let Some(first) = first_time {
                url.push_str(&format!("&before={}", first * 1000));
            }
        }
        let result = fetch_json(&url).await;
        let mut state = app.borrow_mut();
        let Some(pane) = state.panes.get_mut(index) else { return };
        if pane.symbol.id != symbol_id {
            pane.loading = false;
            return;
        }
        match result {
            Ok(value) => {
                let mut bars: Vec<Bar> = value
                    .get("bars")
                    .and_then(Value::as_array)
                    .map(|rows| {
                        rows.iter()
                            .filter_map(|row| {
                                Some(Bar {
                                    time: row.get("t").and_then(Value::as_i64)? / 1000,
                                    open: row.get("o").and_then(Value::as_f64)?,
                                    high: row.get("h").and_then(Value::as_f64)?,
                                    low: row.get("l").and_then(Value::as_f64)?,
                                    close: row.get("c").and_then(Value::as_f64)?,
                                    volume: row.get("v").and_then(Value::as_f64).unwrap_or(0.0),
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                bars.sort_by_key(|bar| bar.time);
                if bars.is_empty() {
                    pane.loading = false;
                    return;
                }
                if more {
                    let have: HashSet<i64> = pane.bars.iter().map(|bar| bar.time).collect();
                    let older: Vec<Bar> = bars
                        .into_iter()
                        .filter(|bar| !have.contains(&bar.time))
                        .collect();
                    if older.is_empty() {
                        pane.more = false;
                        pane.loading = false;
                        return;
                    }
                    let added = older.len();
                    let mut combined = older;
                    combined.extend(pane.bars.iter().cloned());
                    pane.bars = combined;
                    pane.more = value.get("more").and_then(Value::as_bool).unwrap_or(false);
                    let chart = pane.chart.clone();
                    let range = api::visible_range(&chart);
                    let from = api::get(&range, "from").as_f64();
                    let to = api::get(&range, "to").as_f64();
                    drop(state);
                    paint_data(&app, index);
                    if let (Some(from), Some(to)) = (from, to) {
                        api::set_visible_range(&chart, from + added as f64, to + added as f64);
                    }
                } else {
                    pane.bars = bars;
                    pane.more = value.get("more").and_then(Value::as_bool).unwrap_or(false);
                    drop(state);
                    paint_data(&app, index);
                    let range = app.borrow().range.clone();
                    apply_range(&app, index, &range, false);
                }
                let mut state = app.borrow_mut();
                if let Some(pane) = state.panes.get_mut(index) {
                    pane.loading = false;
                }
                drop(state);
                paint_pane_head(&app, index);
            }
            Err(error) => {
                pane.loading = false;
                if let Ok(Some(el)) = pane.el.query_selector(".pane-ohlc") {
                    el.set_inner_html(&format!(
                        r#"<span style="color:var(--red)">{}</span>"#,
                        esc(&error)
                    ));
                }
            }
        }
    });
}

fn paint_data(app: &Rc<RefCell<App>>, index: usize) {
    let (main, chart_type, bars, chart) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (
            pane.main.clone(),
            state.chart_type.clone(),
            pane.bars.clone(),
            pane.chart.clone(),
        )
    };
    let Some(main) = main else { return };
    let data = if chart_type == "candles" || chart_type == "bars" {
        json!(bars
            .iter()
            .map(|bar| json!({"time": bar.time, "open": bar.open, "high": bar.high, "low": bar.low, "close": bar.close}))
            .collect::<Vec<_>>())
    } else {
        json!(bars
            .iter()
            .map(|bar| json!({"time": bar.time, "value": bar.close}))
            .collect::<Vec<_>>())
    };
    api::set_data(&main, &api::to_js(&data));
    paint_indicators(app, index);
    let _ = chart;
}

fn paint_indicators(app: &Rc<RefCell<App>>, index: usize) {
    let legend;
    {
        let mut state = app.borrow_mut();
        let indicators = state.indicators.clone();
        let colors = state.ind_colors.clone();
        let Some(pane) = state.panes.get_mut(index) else { return };
        if pane.main.is_none() || pane.bars.is_empty() {
            return;
        }
        let has_rsi = indicators.contains("rsi");
        let has_macd = indicators.contains("macd");
        let pane_rsi = 1;
        let pane_macd = if has_rsi { 2 } else { 1 };
        let pane_sig = format!("{}{}", u8::from(has_rsi), u8::from(has_macd));
        if pane.pane_sig != pane_sig {
            for series in pane.overlays.values() {
                api::remove_series(&pane.chart, series);
            }
            pane.overlays.clear();
            pane.pane_sig = pane_sig;
        }
        let spec = build_spec(
            &indicators,
            &colors,
            &pane.bars,
            pane_rsi,
            pane_macd,
        );
        let wanted: HashSet<&str> = spec.iter().map(|item| item.id).collect();
        let stale: Vec<String> = pane
            .overlays
            .keys()
            .filter(|key| !wanted.contains(key.as_str()))
            .cloned()
            .collect();
        for key in stale {
            if let Some(series) = pane.overlays.remove(&key) {
                api::remove_series(&pane.chart, &series);
            }
        }
        let scale = api::price_scale(&pane.chart, "right");
        let margins = if spec.iter().any(|item| item.id == "volume") {
            json!({"top": 0.08, "bottom": 0.22})
        } else {
            json!({"top": 0.08, "bottom": 0.06})
        };
        api::call1(&scale, "applyOptions", &api::to_js(&json!({"scaleMargins": margins})));

        let mut new_panes: Vec<usize> = Vec::new();
        for item in spec {
            let mut series = pane.overlays.get(item.id).cloned();
            if series.is_none() {
                let options = api::to_js(&item.opts);
                let added = api::add_series(&pane.chart, item.kind, &options, Some(item.pane));
                if let Some(scale) = item.scale.as_ref() {
                    let price_scale = api::call0(&added, "priceScale");
                    api::call1(&price_scale, "applyOptions", &api::to_js(scale));
                }
                for line in &item.price_lines {
                    let line = api::create_price_line(&added, &api::to_js(line));
                    let _ = line;
                }
                pane.overlays.insert(item.id.to_string(), added.clone());
                if item.pane > 0 && !new_panes.contains(&item.pane) {
                    new_panes.push(item.pane);
                }
                series = Some(added);
            }
            if let Some(series) = series {
                api::set_data(&series, &api::to_js(&item.data));
            }
        }
        for pane_index in new_panes {
            let chart = pane.chart.clone();
            request_animation_frame(move || {
                api::set_pane_height(&chart, pane_index, 58.0);
            });
        }
        let labels = [
            ("volume", "VOL"),
            ("ema20", "EMA 20"),
            ("ema50", "EMA 50"),
            ("sma200", "SMA 200"),
            ("bb", "BB 20"),
            ("vwap", "VWAP"),
            ("rsi", "RSI 14"),
            ("macd", "MACD"),
        ];
        legend = indicators
            .iter()
            .map(|key| {
                labels
                    .iter()
                    .find(|(id, _)| id == key)
                    .map(|(_, label)| *label)
                    .unwrap_or(key.as_str())
            })
            .collect::<Vec<_>>()
            .join(" · ");
    }
    set_text("#indLegend", &legend);
}

fn line_opts(color: &str) -> Value {
    json!({
        "color": color,
        "lineWidth": 1,
        "priceLineVisible": false,
        "lastValueVisible": false,
        "crosshairMarkerVisible": false
    })
}

fn line_opts_extra(color: &str, extra: Value) -> Value {
    merge(line_opts(color), extra)
}

fn point(time: i64, value: f64) -> Value {
    json!({"time": time, "value": value})
}

fn close_series(bars: &[Bar]) -> (Vec<f64>, Vec<i64>) {
    (
        bars.iter().map(|bar| bar.close).collect(),
        bars.iter().map(|bar| bar.time).collect(),
    )
}

fn sma(values: &[f64], times: &[i64], period: usize) -> Vec<(i64, f64)> {
    let mut out = Vec::new();
    let mut sum = 0.0;
    for index in 0..values.len() {
        sum += values[index];
        if index >= period {
            sum -= values[index - period];
        }
        if index + 1 >= period {
            out.push((times[index], sum / period as f64));
        }
    }
    out
}

fn ema(values: &[f64], times: &[i64], period: usize) -> Vec<(i64, f64)> {
    let k = 2.0 / (period as f64 + 1.0);
    let mut previous: Option<f64> = None;
    let mut out = Vec::new();
    for index in 0..values.len() {
        previous = Some(match previous {
            Some(previous) => values[index] * k + previous * (1.0 - k),
            None => values[index],
        });
        if index + 1 >= period {
            out.push((times[index], previous.unwrap()));
        }
    }
    out
}

fn build_spec(
    indicators: &HashSet<String>,
    colors: &HashMap<String, String>,
    bars: &[Bar],
    pane_rsi: usize,
    pane_macd: usize,
) -> Vec<Spec> {
    let mut spec = Vec::new();
    let (closes, times) = close_series(bars);
    let col = |id: &str| ind_color(id, colors);

    if indicators.contains("volume") && bars.iter().any(|bar| bar.volume > 0.0) {
        let data = json!(bars
            .iter()
            .map(|bar| json!({
                "time": bar.time,
                "value": bar.volume,
                "color": if bar.close >= bar.open { "rgba(48,209,88,.55)" } else { "rgba(255,69,58,.5)" }
            }))
            .collect::<Vec<_>>());
        spec.push(Spec {
            id: "volume",
            kind: "hist",
            pane: 0,
            opts: json!({"priceFormat": {"type": "volume"}, "priceScaleId": "vol", "lastValueVisible": false, "priceLineVisible": false}),
            scale: Some(json!({"scaleMargins": {"top": 0.82, "bottom": 0.02}})),
            data,
            price_lines: Vec::new(),
        });
    }
    if indicators.contains("ema20") {
        spec.push(Spec {
            id: "ema20",
            kind: "line",
            pane: 0,
            opts: line_opts(&col("ema20")),
            scale: None,
            data: json!(ema(&closes, &times, 20).into_iter().map(|(t, v)| point(t, v)).collect::<Vec<_>>()),
            price_lines: Vec::new(),
        });
    }
    if indicators.contains("ema50") {
        spec.push(Spec {
            id: "ema50",
            kind: "line",
            pane: 0,
            opts: line_opts(&col("ema50")),
            scale: None,
            data: json!(ema(&closes, &times, 50).into_iter().map(|(t, v)| point(t, v)).collect::<Vec<_>>()),
            price_lines: Vec::new(),
        });
    }
    if indicators.contains("sma200") {
        spec.push(Spec {
            id: "sma200",
            kind: "line",
            pane: 0,
            opts: line_opts(&col("sma200")),
            scale: None,
            data: json!(sma(&closes, &times, 200).into_iter().map(|(t, v)| point(t, v)).collect::<Vec<_>>()),
            price_lines: Vec::new(),
        });
    }
    if indicators.contains("bb") {
        let mid = sma(&closes, &times, 20);
        let mut up = Vec::new();
        let mut down = Vec::new();
        for (time, value) in &mid {
            let Some(index) = times.iter().position(|item| item == time) else { continue };
            let mut sum = 0.0;
            for offset in index.saturating_sub(19)..=index {
                sum += (closes[offset] - value).powi(2);
            }
            let sd = (sum / 20.0).sqrt();
            up.push(point(*time, value + 2.0 * sd));
            down.push(point(*time, value - 2.0 * sd));
        }
        spec.push(Spec {
            id: "bb-mid",
            kind: "line",
            pane: 0,
            opts: line_opts_extra(&col("bb"), json!({"lineStyle": 2})),
            scale: None,
            data: json!(mid.into_iter().map(|(t, v)| point(t, v)).collect::<Vec<_>>()),
            price_lines: Vec::new(),
        });
        spec.push(Spec { id: "bb-up", kind: "line", pane: 0, opts: line_opts(&col("bb")), scale: None, data: json!(up), price_lines: Vec::new() });
        spec.push(Spec { id: "bb-dn", kind: "line", pane: 0, opts: line_opts(&col("bb")), scale: None, data: json!(down), price_lines: Vec::new() });
    }
    if indicators.contains("vwap") {
        let mut pv = 0.0;
        let mut vv = 0.0;
        let data = json!(bars
            .iter()
            .map(|bar| {
                let typical = (bar.high + bar.low + bar.close) / 3.0;
                let volume = if bar.volume != 0.0 { bar.volume } else { 1.0 };
                pv += typical * volume;
                vv += volume;
                point(bar.time, pv / vv)
            })
            .collect::<Vec<_>>());
        spec.push(Spec { id: "vwap", kind: "line", pane: 0, opts: line_opts(&col("vwap")), scale: None, data, price_lines: Vec::new() });
    }
    if indicators.contains("rsi") {
        let mut out = Vec::new();
        let mut gain = 0.0;
        let mut loss = 0.0;
        for index in 1..closes.len() {
            let delta = closes[index] - closes[index - 1];
            let g = delta.max(0.0);
            let l = (-delta).max(0.0);
            if index <= 14 {
                gain += g / 14.0;
                loss += l / 14.0;
                if index < 14 {
                    continue;
                }
            } else {
                gain = (gain * 13.0 + g) / 14.0;
                loss = (loss * 13.0 + l) / 14.0;
            }
            out.push(point(times[index], if loss == 0.0 { 100.0 } else { 100.0 - 100.0 / (1.0 + gain / loss) }));
        }
        spec.push(Spec {
            id: "rsi",
            kind: "line",
            pane: pane_rsi,
            opts: line_opts_extra(&col("rsi"), json!({"lineWidth": 1.4, "priceFormat": {"type": "price", "precision": 1, "minMove": 0.1}})),
            scale: None,
            data: json!(out),
            price_lines: vec![
                json!({"price": 70, "color": "rgba(255,69,58,.5)", "lineWidth": 1, "lineStyle": 2, "axisLabelVisible": false, "title": ""}),
                json!({"price": 30, "color": "rgba(48,209,88,.5)", "lineWidth": 1, "lineStyle": 2, "axisLabelVisible": false, "title": ""}),
            ],
        });
    }
    if indicators.contains("macd") {
        let e12 = ema(&closes, &times, 12);
        let e26 = ema(&closes, &times, 26);
        let m12: HashMap<i64, f64> = e12.into_iter().collect();
        let macd: Vec<(i64, f64)> = e26
            .into_iter()
            .map(|(time, value)| (time, value - m12.get(&time).copied().unwrap_or(value)))
            .collect();
        let macd_values: Vec<f64> = macd.iter().map(|(_, value)| *value).collect();
        let macd_times: Vec<i64> = macd.iter().map(|(time, _)| *time).collect();
        let signal = ema(&macd_values, &macd_times, 9);
        let sm: HashMap<i64, f64> = signal.iter().cloned().collect();
        let hist: Vec<Value> = macd
            .iter()
            .filter(|(time, _)| sm.contains_key(time))
            .map(|(time, value)| {
                let diff = value - sm.get(time).copied().unwrap_or(0.0);
                json!({"time": time, "value": diff, "color": if diff >= 0.0 { "rgba(48,209,88,.6)" } else { "rgba(255,69,58,.6)" }})
            })
            .collect();
        spec.push(Spec {
            id: "macd-h",
            kind: "hist",
            pane: pane_macd,
            opts: json!({"priceLineVisible": false, "lastValueVisible": false, "priceFormat": {"type": "price", "precision": 2, "minMove": 0.01}}),
            scale: None,
            data: json!(hist),
            price_lines: Vec::new(),
        });
        spec.push(Spec {
            id: "macd",
            kind: "line",
            pane: pane_macd,
            opts: line_opts_extra(&col("macd"), json!({"lineWidth": 1.4})),
            scale: None,
            data: json!(macd.iter().map(|(t, v)| point(*t, *v)).collect::<Vec<_>>()),
            price_lines: Vec::new(),
        });
        spec.push(Spec {
            id: "macd-s",
            kind: "line",
            pane: pane_macd,
            opts: line_opts_extra(&col("macdSignal"), json!({"lineWidth": 1.2})),
            scale: None,
            data: json!(signal.iter().map(|(t, v)| point(*t, *v)).collect::<Vec<_>>()),
            price_lines: Vec::new(),
        });
    }
    spec
}

fn apply_range(app: &Rc<RefCell<App>>, index: usize, range: &str, record: bool) {
    if record {
        app.borrow_mut().range = range.into();
    }
    let (chart, bars) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (pane.chart.clone(), pane.bars.clone())
    };
    if range == "Max" {
        api::fit_content(&chart);
        return;
    }
    let Some(last) = bars.last().map(|bar| bar.time) else { return };
    let start = if range == "YTD" {
        let date = chrono::DateTime::<Utc>::from_timestamp(last, 0)
            .unwrap_or_else(|| chrono::DateTime::<Utc>::from_timestamp(0, 0).unwrap());
        Utc.with_ymd_and_hms(date.year(), 1, 1, 0, 0, 0)
            .single()
            .map(|value| value.timestamp())
            .unwrap_or(last)
    } else if range == "1D" {
        let offset = chrono::FixedOffset::east_opt(19_800).unwrap();
        let date = chrono::DateTime::from_timestamp_millis(last * 1000)
            .unwrap_or_else(|| chrono::DateTime::from_timestamp(0, 0).unwrap())
            .with_timezone(&offset);
        date.date_naive()
            .and_hms_opt(0, 0, 0)
            .map(|value| value.and_utc().timestamp() - 19_800)
            .unwrap_or(last)
    } else {
        let days = match range {
            "5D" => 5,
            "1M" => 30,
            "3M" => 90,
            "6M" => 180,
            "1Y" => 365,
            "5Y" => 1825,
            _ => 5,
        };
        last - days * 86_400
    };
    let mut idx = bars.iter().position(|bar| bar.time >= start).unwrap_or(0);
    if idx > 0 {
        idx -= 1;
    }
    api::set_visible_range(&chart, idx as f64, bars.len() as f64 + 3.0);
}

fn on_visible_range(app: Rc<RefCell<App>>, index: usize, range: JsValue) {
    let from = api::get(&range, "from").as_f64().unwrap_or(0.0);
    let to = api::get(&range, "to").as_f64().unwrap_or(0.0);
    let should_load = {
        let Ok(state) = app.try_borrow() else { return };
        let Some(pane) = state.panes.get(index) else { return };
        !pane.loading && pane.more && from <= 2.0 && to < pane.bars.len() as f64 - 2.0
    };
    if should_load {
        load_bars(app, index, true);
    }
}

fn on_crosshair(app: Rc<RefCell<App>>, index: usize, param: JsValue) {
    let time = api::get(&param, "time");
    if time.is_undefined() || time.is_null() {
        if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
            pane.hover_bar = None;
        }
        let last = app
            .borrow()
            .panes
            .get(index)
            .and_then(|pane| pane.bars.last().cloned());
        if let Some(last) = last {
            paint_pane_ohlc(&app, index, last);
        }
        return;
    }
    let (main, time_ms) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (pane.main.clone(), (time.as_f64().unwrap_or(0.0) * 1000.0) as i64)
    };
    let Some(main) = main else { return };
    let series_data = api::get(&param, "seriesData");
    let mut bar = None;
    if let Some(map) = series_data.dyn_ref::<Map>() {
        let data = map.get(&main);
        if !data.is_undefined() && !data.is_null() {
            let open = api::get(&data, "open").as_f64();
            if let Some(open) = open {
                bar = Some(Bar {
                    time: (time.as_f64().unwrap_or(0.0)) as i64,
                    open,
                    high: api::get(&data, "high").as_f64().unwrap_or(open),
                    low: api::get(&data, "low").as_f64().unwrap_or(open),
                    close: api::get(&data, "close").as_f64().unwrap_or(open),
                    volume: 0.0,
                });
            }
        }
    }
    if bar.is_none() {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        bar = pane.bars.iter().find(|bar| bar.time == time_ms / 1000).cloned();
    }
    if let Some(bar) = bar {
        if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
            pane.hover_bar = Some(bar.clone());
        }
        paint_pane_ohlc(&app, index, bar);
    }
}

fn on_chart_click(app: Rc<RefCell<App>>, index: usize, param: JsValue) {
    set_active(&app, index);
    let tool = app.borrow().tool.clone();
    if tool != "hline" {
        return;
    }
    let point = api::get(&param, "point");
    if point.is_undefined() || point.is_null() {
        return;
    }
    let y = api::get(&point, "y").as_f64().unwrap_or(f64::NAN);
    if !y.is_finite() {
        return;
    }
    let (main, chart) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (pane.main.clone(), pane.chart.clone())
    };
    let Some(main) = main else { return };
    let price = api::call1(&main, "coordinateToPrice", &JsValue::from_f64(y));
    let price_value = price.as_f64().unwrap_or(f64::NAN);
    if !price_value.is_finite() {
        return;
    }
    let line = api::create_price_line(
        &main,
        &api::to_js(&json!({
            "price": price_value,
            "color": "#f5f5f7",
            "lineWidth": 1,
            "lineStyle": 2,
            "axisLabelVisible": true,
            "title": nf_val(price_value, 2)
        })),
    );
    let _ = chart;
    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
        pane.lines.push(line);
    }
    set_tool(&app, "cross");
}

fn apply_quote(app: &Rc<RefCell<App>>, quote: Quote) {
    let (symbol, index) = {
        let mut state = app.borrow_mut();
        let index = state.active;
        let Some(symbol) = state.panes.get(index).map(|pane| pane.symbol.clone()) else { return };
        state.quotes.insert(quote.id.clone(), quote.clone());
        if let Some(pane) = state.panes.get_mut(index) {
            pane.quote = Some(quote.clone());
        }
        (symbol, index)
    };
    let delayed = symbol.delay_min > 0;
    set_text("#qbSym", if symbol.name.is_empty() { &symbol.ticker } else { &symbol.name });
    set_text("#qbEx", if symbol.exchange.is_empty() { "NSE" } else { &symbol.exchange });
    if let Some(el) = by_id("qbPrice") {
        el.set_text_content(Some(&nf(Some(quote.price), symbol.price_precision)));
        let _ = el.set_class_name(&format!("qb-price {}", cls(Some(quote.change))));
    }
    set_html(
        "#qbChg",
        &format!(
            r#"<span class="{}">{} ({}%)</span>"#,
            cls(Some(quote.change)),
            signed(Some(quote.change), 2),
            signed(Some(quote.change_pct), 2)
        ),
    );
    set_text(
        "#qbRange",
        &if quote.high != 0.0 && quote.low != 0.0 {
            format!(
                "Day range {} – {}",
                nf(Some(quote.low), 2),
                nf(Some(quote.high), 2)
            )
        } else {
            String::new()
        },
    );
    set_text(
        "#qbLiveTxt",
        &if delayed {
            format!("Delayed {}m", symbol.delay_min)
        } else {
            "Live".into()
        },
    );
    set_style("#qbLiveTxt", "color", if delayed { "var(--red)" } else { "var(--green)" });
    set_style("#qbLive", "background", if delayed { "var(--red)" } else { "var(--green)" });
    let starred = is_mine(app, &symbol.id);
    if let Some(el) = by_id("starBtn") {
        let _ = el.class_list().toggle_with_force("on", starred);
        el.set_text_content(Some(if starred { "★" } else { "☆" }));
    }
    paint_pane_head(app, index);
}

fn load_quote(app: Rc<RefCell<App>>, index: usize) {
    let symbol_id = {
        let mut state = app.borrow_mut();
        let Some(pane) = state.panes.get_mut(index) else { return };
        pane.quote_last = now_ms();
        pane.symbol.id.clone()
    };
    spawn_local(async move {
        let url = format!("/api/charts/quotes?ids={}", encode(&symbol_id));
        let Ok(value) = fetch_json(&url).await else { return };
        let Some(row) = value.get("quotes").and_then(Value::as_array).and_then(|rows| rows.first()) else { return };
        let Ok(quote) = serde_json::from_value::<Quote>(row.clone()) else { return };
        let active = {
            let mut state = app.borrow_mut();
            state.quotes.insert(quote.id.clone(), quote.clone());
            if let Some(pane) = state.panes.get_mut(index) {
                pane.quote = Some(quote.clone());
            }
            state.active
        };
        if active == index {
            apply_quote(&app, quote);
        } else {
            paint_pane_head(&app, index);
        }
    });
}

fn refresh_quotes(app: Rc<RefCell<App>>) {
    if document().hidden() {
        let app = app.clone();
        set_timeout(4_000, move || refresh_quotes(app));
        return;
    }
    let (ids, active) = {
        let state = app.borrow();
        let mut ids = Vec::new();
        let mut seen = HashSet::new();
        for pane in &state.panes {
            if seen.insert(pane.symbol.id.clone()) {
                ids.push(pane.symbol.id.clone());
            }
        }
        for row in &state.watch {
            if seen.insert(row.id.clone()) {
                ids.push(row.id.clone());
            }
        }
        for row in &state.mine {
            if seen.insert(row.id.clone()) {
                ids.push(row.id.clone());
            }
        }
        ids.truncate(40);
        (ids, state.active)
    };
    let app_next = app.clone();
    spawn_local(async move {
        if !ids.is_empty() {
            let url = format!("/api/charts/quotes?ids={}", encode(&ids.join(",")));
            if let Ok(value) = fetch_json(&url).await {
                let mut state = app.borrow_mut();
                if let Some(rows) = value.get("quotes").and_then(Value::as_array) {
                    for row in rows {
                        if let Ok(quote) = serde_json::from_value::<Quote>(row.clone()) {
                            state.quotes.insert(quote.id.clone(), quote);
                        }
                    }
                }
                for index in 0..state.panes.len() {
                    let id = state.panes[index].symbol.id.clone();
                    if let Some(quote) = state.quotes.get(&id).cloned() {
                        state.panes[index].quote = Some(quote);
                    }
                }
                drop(state);
                let count = app.borrow().panes.len();
                for index in 0..count {
                    paint_pane_head(&app, index);
                }
                let quote = app
                    .borrow()
                    .panes
                    .get(active)
                    .and_then(|pane| pane.quote.clone());
                if let Some(quote) = quote {
                    apply_quote(&app, quote);
                }
                paint_watch(&app);
            }
        }
        let app = app_next;
        set_timeout(3_000, move || refresh_quotes(app));
    });
}

fn poll_latest(app: Rc<RefCell<App>>, index: usize) {
    if document().hidden() {
        return;
    }
    let (symbol_id, iv) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (pane.symbol.id.clone(), state.iv.clone())
    };
    spawn_local(async move {
        let url = format!(
            "/api/charts/latest?id={}&iv={}",
            encode(&symbol_id),
            encode(&iv)
        );
        let Ok(value) = fetch_json(&url).await else { return };
        let Some(rows) = value.get("bars").and_then(Value::as_array) else { return };
        let mut changed = false;
        {
            let mut state = app.borrow_mut();
            let Some(pane) = state.panes.get_mut(index) else { return };
            for row in rows {
                let Some(bar) = parse_bar(row) else { continue };
                if let Some(existing) = pane.bars.iter_mut().find(|item| item.time == bar.time) {
                    if existing.close != bar.close || existing.high != bar.high || existing.low != bar.low {
                        *existing = bar;
                        changed = true;
                    }
                } else {
                    pane.bars.push(bar);
                    changed = true;
                }
            }
            if changed {
                pane.bars.sort_by_key(|bar| bar.time);
            }
        }
        if changed {
            paint_data(&app, index);
            paint_pane_head(&app, index);
        }
    });
}

fn parse_bar(row: &Value) -> Option<Bar> {
    Some(Bar {
        time: row.get("t").and_then(Value::as_i64)? / 1000,
        open: row.get("o").and_then(Value::as_f64)?,
        high: row.get("h").and_then(Value::as_f64)?,
        low: row.get("l").and_then(Value::as_f64)?,
        close: row.get("c").and_then(Value::as_f64)?,
        volume: row.get("v").and_then(Value::as_f64).unwrap_or(0.0),
    })
}

fn paint_watch(app: &Rc<RefCell<App>>) {
    let state = app.borrow();
    let rows = if state.watch_tab == "mine" {
        state.mine.clone()
    } else {
        state.watch.clone()
    };
    let active_id = state
        .panes
        .get(state.active)
        .map(|pane| pane.symbol.id.clone())
        .unwrap_or_default();
    let mut html = String::new();
    for row in rows {
        let quote = state.quotes.get(&row.id).cloned().unwrap_or_default();
        let starred = state.mine.iter().any(|item| item.id == row.id);
        html.push_str(&format!(
            r#"<div class="wrow {}" data-id="{}">
              <div class="info"><div class="tk">{}</div><div class="nm">{}</div></div>
              <div><div class="px">{}</div><div class="pc {}">{}</div></div>
              <div class="st {}" data-star="{}">{}</div>
            </div>"#,
            if row.id == active_id { "on" } else { "" },
            esc(&row.id),
            esc(&row.ticker),
            esc(&row.name),
            if quote.price != 0.0 {
                nf(Some(quote.price), 2)
            } else {
                "—".into()
            },
            cls(Some(quote.change_pct)),
            if quote.change_pct != 0.0 {
                format!("{}%", signed(Some(quote.change_pct), 2))
            } else {
                String::new()
            },
            if starred { "on" } else { "" },
            esc(&row.id),
            if starred { "★" } else { "☆" }
        ));
    }
    if html.is_empty() {
        html = r#"<div class="sym-empty">No symbols</div>"#.into();
    }
    set_html("#watchList", &html);
}

fn bind_watch_list(app: &Rc<RefCell<App>>) {
    let Some(list) = qs("#watchList") else { return };
    let app_click = app.clone();
    on_click(&list, move |event| {
        let Some(target) = event.target().and_then(|value| value.dyn_into::<Element>().ok()) else {
            return;
        };
        if let Ok(Some(star)) = target.closest(".st") {
            event.stop_propagation();
            let Some(id) = dataset(&star, "star") else { return };
            toggle_mine(&app_click, &id);
            return;
        }
        let Some(row) = target.closest(".wrow").ok().flatten() else { return };
        let Some(id) = dataset(&row, "id") else { return };
        let meta = app_click
            .borrow()
            .watch
            .iter()
            .find(|item| item.id == id)
            .cloned()
            .or_else(|| app_click.borrow().quotes.get(&id).map(|quote| Symbol {
                id: quote.id.clone(),
                ticker: quote.id.split('|').last().unwrap_or(&quote.id).to_string(),
                name: String::new(),
                exchange: String::new(),
                price_precision: 2,
                delay_min: 0,
                source: String::new(),
            }))
            .unwrap_or_else(|| Symbol::new(&id, id.split('|').last().unwrap_or(&id), "", ""));
        let active = app_click.borrow().active;
        set_pane_symbol(&app_click, active, meta);
    });
}

fn toggle_mine(app: &Rc<RefCell<App>>, id: &str) {
    let starred = app.borrow().mine.iter().any(|item| item.id == id);
    if starred {
        app.borrow_mut().mine.retain(|item| item.id != id);
    } else if let Some(row) = app.borrow().watch.iter().find(|item| item.id == id).cloned() {
        app.borrow_mut().mine.push(mine_meta(&row));
    }
    save_mine(app);
    paint_watch(app);
    let active_id = app.borrow().active_pane().map(|pane| pane.symbol.id.clone());
    if active_id.as_deref() == Some(id) {
        let quote = app.borrow().quotes.get(id).cloned();
        if let Some(quote) = quote {
            apply_quote(app, quote);
        }
    }
}

fn set_pane_symbol(app: &Rc<RefCell<App>>, index: usize, meta: Symbol) {
    {
        let mut state = app.borrow_mut();
        let Some(pane) = state.panes.get_mut(index) else { return };
        pane.symbol = meta.clone();
        pane.bars.clear();
        pane.quote = None;
        pane.lines.clear();
        pane.paper_lines.clear();
        pane.quote_last = 0;
        let entry = state.quotes.entry(meta.id.clone()).or_default();
        entry.id = meta.id.clone();
    }
    set_active(app, index);
    paint_pane_head(app, index);
    load_bars(app.clone(), index, false);
    load_quote(app.clone(), index);
    paint_watch(app);
}

fn float_menu(menu_selector: &str, anchor_selector: &str, min_width: f64) {
    let Some(menu) = qs(menu_selector) else { return };
    let Some(anchor) = qs(anchor_selector) else { return };
    let root: Element = document()
        .fullscreen_element()
        .unwrap_or_else(|| document().body().unwrap().into());
    if menu.parent_element().as_ref() != Some(&root) {
        let _ = root.append_child(&menu);
    }
    let rect = anchor.get_bounding_client_rect();
    if let Some(menu) = menu.dyn_into::<HtmlElement>().ok() {
        set_el_style(&menu, "position", "fixed");
        let viewport = window()
            .inner_width()
            .ok()
            .and_then(|value| value.as_f64())
            .unwrap_or(1200.0);
        let left = rect.left().max(8.0).min(viewport - min_width - 12.0);
        set_el_style(&menu, "left", &format!("{left}px"));
        set_el_style(&menu, "top", &format!("{}px", rect.bottom() + 6.0));
        set_el_style(&menu, "min-width", &format!("{}px", min_width.max(rect.width())));
    }
}

fn open_search(app: &Rc<RefCell<App>>, rows: Vec<Symbol>) {
    app.borrow_mut().search_rows = rows.clone();
    app.borrow_mut().search_sel = -1;
    float_menu("#symDrop", "#symWrap", 330.0);
    if rows.is_empty() {
        set_html("#symDrop", r#"<div class="sym-empty">no matches</div>"#);
        show("#symDrop");
        return;
    }
    let mut html = String::new();
    for (index, row) in rows.iter().enumerate() {
        html.push_str(&format!(
            r#"<div class="sym-item" data-i="{}"><span class="tk">{}</span><span class="nm">{}</span><span class="ex">{}</span></div>"#,
            index,
            esc(&row.ticker),
            esc(&row.name),
            esc(&row.exchange)
        ));
    }
    set_html("#symDrop", &html);
    show("#symDrop");
    for item in qsa("#symDrop .sym-item") {
        let Some(index) = dataset(&item, "i").and_then(|value| value.parse::<usize>().ok()) else { continue };
        let rows = rows.clone();
        let app = app.clone();
        crate::util::on::<web_sys::MouseEvent>(&item, "mousedown", move |event| {
            event.prevent_default();
            if let Some(meta) = rows.get(index).cloned() {
                pick_search(&app, meta);
            }
        });
    }
}

fn close_search(app: &Rc<RefCell<App>>) {
    hide("#symDrop");
    app.borrow_mut().search_sel = -1;
}

fn pick_search(app: &Rc<RefCell<App>>, meta: Symbol) {
    close_search(app);
    let target = app.borrow().search_target;
    set_pane_symbol(app, target, meta);
}

fn do_search(app: Rc<RefCell<App>>, query: String, generation: u64) {
    spawn_local(async move {
        let url = format!("/api/charts/search?q={}&cat=all", encode(&query));
        let Ok(value) = fetch_json(&url).await else { return };
        if app.borrow().search_gen != generation {
            return;
        }
        let rows: Vec<Symbol> = value
            .get("results")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .take(14)
                    .filter_map(|row| serde_json::from_value::<Symbol>(row.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        open_search(&app, rows);
    });
}

fn bind_search(app: &Rc<RefCell<App>>) {
    let Some(input) = qs("#symSearch") else { return };
    {
        let app = app.clone();
        on(&input, "focus", move |_event: web_sys::Event| {
            let active = app.borrow().active;
            app.borrow_mut().search_target = active;
            focus_input("#symSearch");
        });
    }
    {
        let app = app.clone();
        on_input(&input, move |_event| {
            let query = input_value("#symSearch").trim().to_string();
            let generation = {
                let mut state = app.borrow_mut();
                state.search_gen += 1;
                state.search_gen
            };
            if query.is_empty() {
                close_search(&app);
                return;
            }
            let app_next = app.clone();
            set_timeout(180, move || do_search(app_next, query, generation));
        });
    }
    {
        let app = app.clone();
        on_keydown(&input, move |event| {
            if event.key() == "Escape" {
                close_search(&app);
                return;
            }
            if !is_hidden("#symDrop") {
                if event.key() == "ArrowDown" || event.key() == "ArrowUp" {
                    event.prevent_default();
                    let (rows, current) = {
                        let state = app.borrow();
                        (state.search_rows.len(), state.search_sel)
                    };
                    let next = (current + if event.key() == "ArrowDown" { 1 } else { -1 })
                        .max(0)
                        .min(rows as i32 - 1);
                    app.borrow_mut().search_sel = next;
                    for (index, item) in qsa("#symDrop .sym-item").iter().enumerate() {
                        toggle_el_class(item, "sel", index as i32 == next);
                    }
                } else if event.key() == "Enter" {
                    event.prevent_default();
                    let selected = app.borrow().search_sel;
                    if selected >= 0 {
                        if let Some(meta) = app.borrow().search_rows.get(selected as usize).cloned() {
                            pick_search(&app, meta);
                        }
                    }
                }
            } else if event.key() == "Enter" {
                let query = input_value("#symSearch").trim().to_string();
                if !query.is_empty() {
                    let app_next = app.clone();
                    let generation = {
                        let mut state = app.borrow_mut();
                        state.search_gen += 1;
                        state.search_gen
                    };
                    spawn_local(async move {
                        let url = format!("/api/charts/search?q={}&cat=all", encode(&query));
                        if let Ok(value) = fetch_json(&url).await {
                            if app_next.borrow().search_gen != generation {
                                return;
                            }
                            let rows: Vec<Symbol> = value
                                .get("results")
                                .and_then(Value::as_array)
                                .map(|rows| rows.iter().take(14).filter_map(|row| serde_json::from_value::<Symbol>(row.clone()).ok()).collect())
                                .unwrap_or_default();
                            if let Some(first) = rows.first().cloned() {
                                pick_search(&app_next, first);
                            }
                        }
                    });
                }
            }
        });
    }
    let app_doc = app.clone();
    on_pointerdown(&document(), move |event| {
        if let Some(target) = event.target() {
            if !crate::util::closest(&target, "#symWrap") {
                close_search(&app_doc);
            }
        }
    });
}

fn set_tool(app: &Rc<RefCell<App>>, tool: &str) {
    app.borrow_mut().tool = tool.into();
    for button in qsa("#rail .rail-btn") {
        let is_on = dataset(&button, "tool").as_deref() == Some(tool);
        toggle_el_class(&button, "on", is_on);
    }
    if let Some(grid) = qs("#chartsGrid").and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        set_el_style(&grid, "cursor", if tool == "hline" { "crosshair" } else { "default" });
    }
    let active = app.borrow().active;
    let (chart, _) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(active) else { return };
        (pane.chart.clone(), ())
    };
    match tool {
        "zoomin" | "zoomout" => {
            let range = api::visible_range(&chart);
            let from = api::get(&range, "from").as_f64();
            let to = api::get(&range, "to").as_f64();
            if let (Some(from), Some(to)) = (from, to) {
                let mid = (from + to) / 2.0;
                let half = ((to - from) / 2.0 * if tool == "zoomin" { 0.75 } else { 1.35 }).max(5.0);
                api::set_visible_range(&chart, mid - half, mid + half);
            }
            set_tool(app, "cross");
        }
        "reset" => {
            let range = app.borrow().range.clone();
            apply_range(app, active, &range, false);
            set_tool(app, "cross");
        }
        "clear" => {
            let count = app.borrow().panes.len();
            for index in 0..count {
                let (main, lines) = {
                    let mut state = app.borrow_mut();
                    let Some(pane) = state.panes.get_mut(index) else { continue };
                    (pane.main.clone(), std::mem::take(&mut pane.lines))
                };
                if let Some(main) = main {
                    for line in lines {
                        api::remove_price_line(&main, &line);
                    }
                }
            }
            set_tool(app, "cross");
        }
        _ => {}
    }
}

fn init_menus(app: &Rc<RefCell<App>>) {
    let types = [
        ("candles", "Candles"),
        ("bars", "Bars"),
        ("line", "Line"),
        ("area", "Area"),
    ];
    let mut type_html = String::new();
    for (value, label) in types {
        let on = if app.borrow().chart_type == value { "on" } else { "" };
        type_html.push_str(&format!(r#"<button data-v="{value}" class="{on}">{label}</button>"#));
    }
    set_html("#typeMenu", &type_html);
    for button in qsa("#typeMenu button") {
        let Some(value) = dataset(&button, "v") else { continue };
        let app = app.clone();
        let label = types.iter().find(|(id, _)| *id == value).map(|(_, label)| *label).unwrap_or("");
        on_click(&button, move |_event| {
            hide("#typeMenu");
            set_text("#typeLabel", label);
            set_type(&app, &value);
        });
    }

    let indicators = [
        ("volume", "Volume"),
        ("ema20", "EMA 20"),
        ("ema50", "EMA 50"),
        ("sma200", "SMA 200"),
        ("bb", "Bollinger"),
        ("vwap", "VWAP"),
        ("rsi", "RSI (14)"),
        ("macd", "MACD"),
    ];
    let row = |(value, label): (&str, &str)| {
        let on = if app.borrow().indicators.contains(value) { "on" } else { "" };
        let color = if value == "volume" {
            String::new()
        } else {
            format!(
                r#"<input class="swatch" type="color" data-c="{}" value="{}" title="Line colour">"#,
                value,
                ind_color(value, &app.borrow().ind_colors)
            )
        };
        format!(
            r#"<button data-v="{value}" class="{on}"><span class="chk">✓</span><span>{label}</span>{color}</button>"#
        )
    };
    let mut ind_html = String::from(r#"<div class="lbl">Overlays</div>"#);
    for item in indicators.iter().take(6) {
        ind_html.push_str(&row(*item));
    }
    ind_html.push_str(r#"<div class="sep"></div><div class="lbl">Panes</div>"#);
    for item in indicators.iter().skip(6) {
        ind_html.push_str(&row(*item));
    }
    set_html("#indMenu", &ind_html);
    for button in qsa("#indMenu button") {
        let Some(value) = dataset(&button, "v") else { continue };
        let app = app.clone();
        let button_el = button.clone();
        on_click(&button, move |event| {
            if let Some(target) = event.target().and_then(|target| target.dyn_into::<Element>().ok()) {
                if target.class_list().contains("swatch") {
                    return;
                }
            }
            let mut state = app.borrow_mut();
            if state.indicators.contains(&value) {
                state.indicators.remove(&value);
            } else {
                state.indicators.insert(value.clone());
            }
            let on = state.indicators.contains(&value);
            drop(state);
            toggle_el_class(&button_el, "on", on);
            let count = app.borrow().panes.len();
            for index in 0..count {
                paint_indicators(&app, index);
            }
            if let Some(button) = button_el.dyn_ref::<HtmlElement>() {
                let _ = button.blur();
            }
        });
    }
    for swatch in qsa("#indMenu .swatch") {
        let Some(value) = dataset(&swatch, "c") else { continue };
        let app_input = app.clone();
        crate::util::on_input(&swatch, move |event| {
            let Some(target) = event.target().and_then(|target| target.dyn_into::<web_sys::HtmlInputElement>().ok()) else { return };
            {
                let mut state = app_input.borrow_mut();
                state.ind_colors.insert(value.clone(), target.value());
                if let Ok(text) = serde_json::to_string(&state.ind_colors) {
                    storage_set("acb.indColors", &text);
                }
            }
            let count = app_input.borrow().panes.len();
            for index in 0..count {
                paint_indicators(&app_input, index);
            }
        });
        on_click(&swatch, move |event| {
            event.stop_propagation();
        });
    }

    let glyph = |n: usize| {
        let (cols, rows) = layout_dims(n);
        let cells = "<i class=\"on\"></i>".repeat(cols * rows);
        format!(
            r#"<span class="lg" style="grid-template-columns:repeat({cols},6px);grid-template-rows:repeat({rows},6px)">{cells}</span>"#
        )
    };
    let mut layout_html = String::from(r#"<div class="lbl">Chart layout</div>"#);
    for n in [1usize, 2, 4, 6, 8] {
        let label = if n == 1 { "chart" } else { "charts" };
        let on = if app.borrow().layout == n { "on" } else { "" };
        layout_html.push_str(&format!(
            r#"<button data-n="{n}" class="{on}">{n} {label}{}</button>"#,
            glyph(n)
        ));
    }
    set_html("#layoutMenu", &layout_html);
    for button in qsa("#layoutMenu button") {
        let Some(n) = dataset(&button, "n").and_then(|value| value.parse::<usize>().ok()) else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            hide("#layoutMenu");
            set_layout(&app, n);
        });
    }

    let app_doc = app.clone();
    on_pointerdown(&document(), move |event| {
        let Some(target) = event.target() else { return };
        if !crate::util::closest(&target, "#typeMenu, #indMenu, #typeBtn, #indBtn") {
            hide("#typeMenu");
            hide("#indMenu");
        }
        if !crate::util::closest(&target, "#layoutMenu, #layoutBtn") {
            hide("#layoutMenu");
        }
    });
    if let Some(button) = by_id("typeBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            hide("#indMenu");
            float_menu("#typeMenu", "#typeBtn", 150.0);
            toggle_class("#typeMenu", "hidden", is_hidden("#typeMenu"));
        });
    }
    if let Some(button) = by_id("indBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            hide("#typeMenu");
            float_menu("#indMenu", "#indBtn", 200.0);
            toggle_class("#indMenu", "hidden", is_hidden("#indMenu"));
        });
    }
    if let Some(button) = by_id("layoutBtn") {
        let _ = app;
        on_click(&button, move |_event| {
            float_menu("#layoutMenu", "#layoutBtn", 170.0);
            toggle_class("#layoutMenu", "hidden", is_hidden("#layoutMenu"));
        });
    }
}

fn set_type(app: &Rc<RefCell<App>>, kind: &str) {
    app.borrow_mut().chart_type = kind.into();
    let count = app.borrow().panes.len();
    for index in 0..count {
        let chart_type = app.borrow().chart_type.clone();
        if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
            add_main_series_to_pane(pane, &chart_type);
        }
        paint_data(app, index);
    }
}

fn bind_timeframes(app: &Rc<RefCell<App>>) {
    for button in qsa("#tf button") {
        let Some(iv) = dataset(&button, "iv") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().iv = iv.clone();
            for item in qsa("#tf button") {
                toggle_el_class(&item, "on", dataset(&item, "iv").as_deref() == Some(iv.as_str()));
            }
            let count = app.borrow().panes.len();
            for index in 0..count {
                if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                    pane.bars.clear();
                    pane.more = false;
                }
            }
            for index in 0..count {
                load_bars(app.clone(), index, false);
            }
        });
    }
}

fn bind_ranges(app: &Rc<RefCell<App>>) {
    for button in qsa("#ranges button") {
        let Some(range) = dataset(&button, "r") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            for item in qsa("#ranges button") {
                toggle_el_class(&item, "on", dataset(&item, "r").as_deref() == Some(range.as_str()));
            }
            app.borrow_mut().range = range.clone();
            let count = app.borrow().panes.len();
            for index in 0..count {
                apply_range(&app, index, &range, false);
            }
        });
    }
    if let Some(button) = by_id("realtime") {
        let app = app.clone();
        on_click(&button, move |_event| {
            let active = app.borrow().active;
            if let Some(pane) = app.borrow().panes.get(active) {
                api::scroll_to_realtime(&pane.chart);
            }
        });
    }
}

fn bind_watch_tabs(app: &Rc<RefCell<App>>) {
    for button in qsa("#watchTabs button") {
        let Some(cat) = dataset(&button, "cat") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().watch_cat = cat.clone();
            app.borrow_mut().watch_tab = "markets".into();
            for item in qsa("#watchTabs button") {
                toggle_el_class(&item, "on", dataset(&item, "cat").as_deref() == Some(cat.as_str()));
            }
            for item in qsa(".watch-head button") {
                toggle_el_class(&item, "on", dataset(&item, "tab").as_deref() == Some("markets"));
            }
            load_watch(app.clone());
        });
    }
    for button in qsa(".watch-head button") {
        let Some(tab) = dataset(&button, "tab") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().watch_tab = tab.clone();
            for item in qsa(".watch-head button") {
                toggle_el_class(&item, "on", dataset(&item, "tab").as_deref() == Some(tab.as_str()));
            }
            load_watch(app.clone());
        });
    }
}

fn bind_categories(app: &Rc<RefCell<App>>) {
    for button in qsa("#cats button") {
        let Some(cat) = dataset(&button, "cat") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            app.borrow_mut().watch_cat = cat.clone();
            for item in qsa("#cats button") {
                toggle_el_class(&item, "on", dataset(&item, "cat").as_deref() == Some(cat.as_str()));
            }
            for item in qsa("#watchTabs button") {
                toggle_el_class(&item, "on", dataset(&item, "cat").as_deref() == Some(cat.as_str()));
            }
            load_watch(app.clone());
        });
    }
}

fn bind_rail(app: &Rc<RefCell<App>>) {
    for button in qsa("#rail .rail-btn[data-tool]") {
        let Some(tool) = dataset(&button, "tool") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| set_tool(&app, &tool));
    }
}

fn bind_star_screenshot_fullscreen(app: &Rc<RefCell<App>>) {
    if let Some(button) = by_id("starBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            let active = app.borrow().active;
            let Some(symbol) = app.borrow().panes.get(active).map(|pane| mine_meta(&pane.symbol)) else { return };
            if is_mine(&app, &symbol.id) {
                app.borrow_mut().mine.retain(|item| item.id != symbol.id);
            } else {
                app.borrow_mut().mine.push(symbol.clone());
            }
            save_mine(&app);
            let starred = is_mine(&app, &symbol.id);
            if let Some(button) = by_id("starBtn") {
                let _ = button.class_list().toggle_with_force("on", starred);
                button.set_text_content(Some(if starred { "★" } else { "☆" }));
            }
            let watch_tab = app.borrow().watch_tab.clone();
            if watch_tab == "mine" {
                load_watch(app.clone());
            }
        });
    }
    if let Some(button) = by_id("shotBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            let active = app.borrow().active;
            let (chart, ticker) = {
                let state = app.borrow();
                let Some(pane) = state.panes.get(active) else { return };
                (pane.chart.clone(), pane.symbol.ticker.clone())
            };
            let canvas = api::take_screenshot(&chart);
            let Ok(canvas) = canvas.dyn_into::<web_sys::HtmlCanvasElement>() else { return };
            let Ok(data) = canvas.to_data_url_with_type("image/png") else { return };
            let Ok(anchor) = document().create_element("a") else { return };
            let Ok(anchor) = anchor.dyn_into::<web_sys::HtmlAnchorElement>() else { return };
            anchor.set_href(&data);
            anchor.set_download(&format!("{} - {}.png", ticker, app.borrow().iv));
            anchor.click();
        });
    }
    if let Some(button) = by_id("fsBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            let _ = &app;
            if document().fullscreen_element().is_some() {
                let _ = document().exit_fullscreen();
            } else if let Some(card) = by_id("chartCard") {
                let _ = card.request_fullscreen();
            }
        });
    }
}

fn bind_keyboard(app: &Rc<RefCell<App>>) {
    let app = app.clone();
    on_window_keydown(move |event| {
        if input_focused() {
            return;
        }
        let map = [
            ("1", "1m"),
            ("2", "5m"),
            ("3", "15m"),
            ("4", "30m"),
            ("5", "1h"),
            ("6", "1D"),
            ("7", "1W"),
        ];
        if let Some((_, iv)) = map.iter().find(|(key, _)| *key == event.key()) {
            app.borrow_mut().iv = (*iv).into();
            for item in qsa("#tf button") {
                toggle_el_class(&item, "on", dataset(&item, "iv").as_deref() == Some(*iv));
            }
            let count = app.borrow().panes.len();
            for index in 0..count {
                if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                    pane.bars.clear();
                }
                load_bars(app.clone(), index, false);
            }
        }
        if event.key().eq_ignore_ascii_case("f") {
            if let Some(button) = by_id("fsBtn") {
                button.click();
            }
        }
    });
}

fn update_clock(app: &Rc<RefCell<App>>) {
    let (state, label) = market_state();
    let clock = ist_clock();
    set_text("#footClock", &format!("{label} · {clock} IST"));
    if let Some(dot) = by_id("mkt-dot") {
        let _ = dot.set_class_name(&format!("dot {state}"));
    }
    set_text("#mkt-status", label);
    set_text("#mkt-time", &format!("{clock} IST"));
    let _ = app;
}

fn load_watch(app: Rc<RefCell<App>>) {
    let watch_tab = app.borrow().watch_tab.clone();
    if watch_tab == "mine" {
        paint_watch(&app);
        return;
    }
    let cat = app.borrow().watch_cat.clone();
    spawn_local(async move {
        let url = format!("/api/charts/symbol?popular={}", encode(&cat));
        let Ok(value) = fetch_json(&url).await else { return };
        let rows: Vec<Symbol> = value
            .get("results")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| serde_json::from_value::<Symbol>(row.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
        if !ids.is_empty() {
            let url = format!("/api/charts/quotes?ids={}", encode(&ids.join(",")));
            if let Ok(value) = fetch_json(&url).await {
                let mut state = app.borrow_mut();
                if let Some(rows) = value.get("quotes").and_then(Value::as_array) {
                    for row in rows {
                        if let Ok(quote) = serde_json::from_value::<Quote>(row.clone()) {
                            let entry = state.quotes.entry(quote.id.clone()).or_default();
                            *entry = quote;
                        }
                    }
                }
            }
        }
        app.borrow_mut().watch = rows;
        paint_watch(&app);
    });
}
