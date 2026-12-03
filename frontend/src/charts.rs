use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
};

use chrono::{Datelike, TimeZone, Timelike, Utc};
use js_sys::{Map, Reflect};
use serde_json::{json, Value};
use wasm_bindgen::{prelude::*, JsCast};
use wasm_bindgen_futures::spawn_local;
use web_sys::{Element, HtmlCanvasElement, HtmlElement};

use crate::{chart_api as api, state::*, util::*};

const UNIT_SECONDS: [(char, i64); 6] = [
    ('s', 1), ('m', 60), ('h', 3600), ('D', 86400), ('W', 604800), ('M', 2592000),
];
const NATIVE_IV: [&str; 16] = ["1m", "2m", "3m", "5m", "10m", "15m", "30m", "45m", "1h", "2h", "3h", "4h", "1D", "1W", "1M", "3M"];
const TF_PRESETS: [&str; 7] = ["1s", "5s", "1m", "5m", "15m", "1h", "1D"];
const BASE_IVS: [&str; 12] = ["45m", "30m", "15m", "10m", "5m", "3m", "2m", "1m", "4h", "3h", "2h", "1h"];
const SESSION_ANCHOR: i64 = 13500;
const TICK_KEEP: i64 = 6 * 3600;
const RULER_TIME_SCALE_HEIGHT: f64 = 24.0;
const RULER_TICK_STEP: f64 = 8.0;
const RULER_WAVE_RADIUS: f64 = 34.0;
const RULER_WAVE_SIGMA: f64 = 10.5;

#[derive(Clone)]
struct IntervalPlan {
    kind: &'static str,
    spec: IvSpec,
    src_iv: String,
}

fn parse_iv(raw: &str) -> Option<IvSpec> {
    let text = raw.trim();
    let split = text.find(|character: char| !character.is_ascii_digit())?;
    let n = text[..split].parse::<i64>().ok()?;
    if n <= 0 || n > 1000 || split + 1 != text.len() {
        return None;
    }
    let unit = text.chars().last()?;
    let unit_seconds = UNIT_SECONDS.iter().find(|(id, _)| *id == unit)?.1;
    Some(IvSpec {
        label: format!("{n}{unit}"),
        n,
        unit,
        sec: n * unit_seconds,
    })
}

fn iv_seconds(iv: &str) -> i64 {
    parse_iv(iv).map(|spec| spec.sec).unwrap_or(0)
}

fn bucket_start(t: i64, spec: &IvSpec) -> i64 {
    if spec.unit == 'M' {
        let offset = chrono::FixedOffset::east_opt(0).unwrap();
        let date = chrono::DateTime::from_timestamp(t, 0)
            .unwrap_or_default()
            .with_timezone(&offset);
        let months = date.year() as i64 * 12 + date.month0() as i64;
        let k = (months / spec.n) * spec.n;
        return chrono::Utc
            .with_ymd_and_hms((k / 12) as i32, (k % 12) as u32 + 1, 1, 0, 0, 0)
            .single()
            .map(|value| value.timestamp())
            .unwrap_or(t);
    }
    if spec.unit == 'D' {
        return (t / 86400) * 86400;
    }
    if spec.unit == 'W' {
        return ((t + 345600) / 604800) * 604800 - 345600;
    }
    let day = (t / 86400) * 86400;
    day + SESSION_ANCHOR + ((t - day - SESSION_ANCHOR) / spec.sec) * spec.sec
}

fn base_iv_for(spec: &IvSpec) -> String {
    if spec.unit == 'M' {
        return "1M".into();
    }
    if spec.unit == 'W' {
        return "1W".into();
    }
    if spec.unit == 'D' {
        return "1D".into();
    }
    let mut fits: Vec<&str> = BASE_IVS
        .iter()
        .copied()
        .filter(|iv| spec.sec % iv_seconds(iv) == 0)
        .collect();
    fits.sort_by_key(|iv| -iv_seconds(iv));
    fits.first().copied().unwrap_or("1m").to_string()
}

fn interval_plan(app: &App) -> IntervalPlan {
    let spec = app
        .iv_spec
        .clone()
        .or_else(|| parse_iv(&app.iv))
        .unwrap_or_else(|| parse_iv("15m").unwrap());
    if spec.unit == 's' && spec.sec < 60 {
        return IntervalPlan { kind: "ticks", spec, src_iv: "1m".into() };
    }
    if NATIVE_IV.contains(&spec.label.as_str()) {
        return IntervalPlan { kind: "native", src_iv: spec.label.clone(), spec };
    }
    let src_iv = base_iv_for(&spec);
    IntervalPlan { kind: "agg", spec, src_iv }
}

fn aggregate_bars(base: &[Bar], spec: &IvSpec) -> Vec<Bar> {
    let mut out: Vec<Bar> = Vec::new();
    for bar in base {
        let key = bucket_start(bar.time, spec);
        if let Some(last) = out.last_mut() {
            if key == last.time {
                if bar.high > last.high {
                    last.high = bar.high;
                }
                if bar.low < last.low {
                    last.low = bar.low;
                }
                last.close = bar.close;
                last.volume += bar.volume;
                continue;
            }
            if key < last.time {
                continue;
            }
        }
        out.push(Bar {
            time: key,
            open: bar.open,
            high: bar.high,
            low: bar.low,
            close: bar.close,
            volume: bar.volume,
        });
    }
    out
}

fn record_tick(app: &Rc<RefCell<App>>, id: &str, t: i64, price: f64) -> bool {
    if id.is_empty() || !price.is_finite() || price <= 0.0 {
        return false;
    }
    let mut state = app.borrow_mut();
    let ticks = state.ticks.entry(id.to_string()).or_default();
    if let Some(last) = ticks.last() {
        if t < last.t {
            return false;
        }
        if last.p == price && t - last.t < 1 {
            return false;
        }
    }
    ticks.push(Tick { t, p: price });
    let cut = t - TICK_KEEP;
    let drop = ticks.iter().position(|tick| tick.t >= cut).unwrap_or(ticks.len());
    if drop > 0 {
        ticks.drain(0..drop);
    }
    if ticks.len() > 5000 {
        let excess = ticks.len() - 5000;
        ticks.drain(0..excess);
    }
    true
}

fn bars_from_ticks(app: &App, id: &str, spec: &IvSpec) -> Vec<Bar> {
    let Some(ticks) = app.ticks.get(id) else { return Vec::new() };
    if ticks.is_empty() {
        return Vec::new();
    }
    let mut out: Vec<Bar> = Vec::new();
    for tick in ticks {
        let key = bucket_start(tick.t, spec);
        if let Some(last) = out.last_mut() {
            if key == last.time {
                if tick.p > last.high {
                    last.high = tick.p;
                }
                if tick.p < last.low {
                    last.low = tick.p;
                }
                last.close = tick.p;
                continue;
            }
            if key > last.time {
                let gap = (key - last.time) / spec.sec;
                if gap > 1 && gap <= 10 {
                    let mut fills = Vec::new();
                    for step in 1..gap {
                        let time = last.time + step * spec.sec;
                        let close = last.close;
                        fills.push(Bar { time, open: close, high: close, low: close, close, volume: 0.0 });
                    }
                    out.extend(fills);
                }
            }
        }
        out.push(Bar { time: key, open: tick.p, high: tick.p, low: tick.p, close: tick.p, volume: 0.0 });
    }
    out
}

fn apply_time_scale(app: &Rc<RefCell<App>>, chart: &JsValue) {
    let spec = app
        .borrow()
        .iv_spec
        .clone()
        .or_else(|| parse_iv(&app.borrow().iv))
        .unwrap_or_else(|| parse_iv("15m").unwrap());
    let intraday = matches!(spec.unit, 's' | 'm' | 'h');
    let seconds = spec.sec < 60;
    let options = json!({"timeVisible": intraday, "secondsVisible": seconds});
    api::call1(&api::chart_time_scale(chart), "applyOptions", &api::to_js(&options));
}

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
    let saved_iv = storage_get("markt.iv").or_else(|| storage_get("acb.iv"));
    if let Some(spec) = saved_iv.as_deref().and_then(parse_iv) {
        app.borrow_mut().iv = spec.label.clone();
        app.borrow_mut().iv_spec = Some(spec);
    } else {
        app.borrow_mut().iv_spec = parse_iv("15m");
    }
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
    bind_watch_search(&app);
    relocate_sheets(crate::config::is_mobile_viewport());
    crate::trade::init(&app);
    bind_mobile_shell(&app);
    bind_android_back(&app);
    sync_mobile_tools(&app);
    if query_flag("watch") {
        let app_open = app.clone();
        set_timeout(80, move || open_watch_sheet(&app_open));
    }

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
            let (count, active, ticks_mode) = {
                let state = app.borrow();
                (state.panes.len(), state.active, interval_plan(&state).kind == "ticks")
            };
            for index in 0..count {
                if ticks_mode && index == active {
                    continue;
                }
                if index == active || tick % 3 == 0 {
                    poll_latest(app.clone(), index);
                }
            }
        }
    });

    set_interval(1_000, {
        let app = app.clone();
        move || {
            let active = app.borrow().active;
            let ticks_mode = { interval_plan(&app.borrow()).kind == "ticks" };
            if ticks_mode && !document().hidden() {
                poll_latest(app.clone(), active);
            }
            update_clock(&app);
        }
    });
}

fn load_mine(app: &Rc<RefCell<App>>) {
    let raw = storage_get("markt.mine")
        .or_else(|| storage_get("acb.mine"))
        .or_else(|| storage_get("me.mine"));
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
    if let Some(raw) = storage_get("markt.indColors").or_else(|| storage_get("acb.indColors")) {
        if let Ok(colors) = serde_json::from_str::<HashMap<String, String>>(&raw) {
            app.borrow_mut().ind_colors = colors;
        }
    }
}

fn save_mine(app: &Rc<RefCell<App>>) {
    let mine = app.borrow().mine.clone();
    if let Ok(text) = serde_json::to_string(&mine) {
        storage_set("markt.mine", &text);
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

fn query_flag(key: &str) -> bool {
    window()
        .location()
        .search()
        .unwrap_or_default()
        .trim_start_matches('?')
        .split('&')
        .any(|part| part == format!("{key}=1") || part == key)
}

fn relocate_sheets(mobile: bool) {
    if mobile {
        let Some(body) = document().body() else { return };
        for id in ["watchSheet", "tradeDock"] {
            let Some(sheet) = by_id(id) else { continue };
            let already_on_body = sheet
                .parent_element()
                .map(|parent| parent.tag_name() == "BODY")
                .unwrap_or(false);
            if !already_on_body {
                let _ = body.append_child(&sheet);
            }
        }
    } else {
        if let (Some(chart_body), Some(watch)) = (qs(".chart-body"), by_id("watchSheet")) {
            let already_placed = watch
                .parent_element()
                .map(|parent| parent.class_list().contains("chart-body"))
                .unwrap_or(false);
            if !already_placed {
                let _ = chart_body.append_child(&watch);
            }
        }
        if let (Some(card), Some(dock)) = (by_id("chartCard"), by_id("tradeDock")) {
            let already_placed = dock
                .parent_element()
                .map(|parent| parent.id() == "chartCard")
                .unwrap_or(false);
            if !already_placed {
                let _ = card.append_child(&dock);
            }
        }
    }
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
    sync_ticker_shift();
}

fn sync_ticker_shift() {
    request_animation_frame(|| {
        let Some(track) = qs("#tickerTrack").and_then(|el| el.dyn_into::<HtmlElement>().ok()) else {
            return;
        };
        let width = track
            .query_selector(".ticker-group")
            .ok()
            .flatten()
            .map(|el| el.get_bounding_client_rect().width())
            .unwrap_or(0.0);
        if width < 1.0 {
            return;
        }
        set_el_style(&track, "--ticker-shift", &format!("-{width:.3}px"));
        let seconds = (width / 52.0).round().max(35.0);
        set_el_style(&track, "animation-duration", &format!("{seconds:.0}s"));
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
    drop(app);
    sync_ticker_shift();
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
    if let Some(dot) = by_id("mSseDot") {
        let _ = dot.class_list().toggle_with_force("live", mode == "live");
    }
}

fn connect_live(app: &Rc<RefCell<App>>) {
    let live_url = crate::config::api_url("/api/live");
    let Ok(source) = web_sys::EventSource::new(&live_url) else {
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
        r#"<div class="pane-head"><span class="ps"></span><span class="pn"></span><span class="pp"></span><span class="pc"></span></div><div class="pane-ohlc"></div><div class="pane-note hidden"></div><canvas class="pane-ruler"></canvas>"#,
    );
    let _ = grid.append_child(&element);

    let app_tick = app.clone();
    let tick = Closure::wrap(Box::new(move |time: f64, kind: i32| -> JsValue {
        let spec = app_tick
            .borrow()
            .iv_spec
            .clone()
            .or_else(|| parse_iv(&app_tick.borrow().iv))
            .unwrap_or_else(|| parse_iv("15m").unwrap());
        let ms = (time * 1000.0) as i64;
        let intraday = matches!(spec.unit, 's' | 'm' | 'h');
        let seconds = spec.sec < 60;
        let text = if intraday {
            if kind >= 3 {
                fmt_time_sec(ms, seconds)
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

    let mobile = crate::config::is_mobile_viewport();
    let options = api::chart_options_with_formatter(tick.as_ref(), mobile);
    let chart = api::create_chart(&element, &options);
    apply_time_scale(app, &chart);
    let index = app.borrow().panes.len();
    add_zoom_pill(&element, app, index);
    let ruler = element
        .query_selector(".pane-ruler")
        .ok()
        .flatten()
        .and_then(|node| node.dyn_into::<HtmlCanvasElement>().ok())
        .map(|canvas| Ruler::new(canvas, mobile));

    // LWC's autoSize only works while the parent has a real height. An explicit
    // observer keeps portrait/landscape rotation, iOS dynamic toolbars, and the
    // mobile drawer transitions in sync with the actual pane box.
    let resize_chart = chart.clone();
    let resize_el = element.clone();
    let resize_app = app.clone();
    let resize_cb = Closure::wrap(Box::new(move |_entries: js_sys::Array, _observer: JsValue| {
        let width = resize_el.client_width() as f64;
        let height = resize_el.client_height() as f64;
        api::resize_chart(&resize_chart, width, height);
        kick_ruler(&resize_app, index);
    }) as Box<dyn FnMut(js_sys::Array, JsValue)>);
    let resize = web_sys::ResizeObserver::new(resize_cb.as_ref().unchecked_ref()).ok();
    if let Some(observer) = resize.as_ref() {
        observer.observe(&element);
    }
    let initial_chart = chart.clone();
    let initial_el = element.clone();
    request_animation_frame(move || {
        api::resize_chart(
            &initial_chart,
            initial_el.client_width() as f64,
            initial_el.client_height() as f64,
        );
    });

    let app_cross = app.clone();
    let cross = Closure::wrap(Box::new(move |param: JsValue| {
        on_crosshair(app_cross.clone(), index, param);
    }) as Box<dyn FnMut(JsValue)>);
    api::call1(&chart, "subscribeCrosshairMove", cross.as_ref());

    // A click synthesized after a long-press, drag or double-tap must not
    // re-pin/clear the inspection crosshair. The deadline is time-based, so
    // there is no timer to race with the next tap.
    let suppress_click_until = Rc::new(Cell::new(0.0_f64));
    // Snapshot the active inspection at pointer-down. LWC's OnNextTap can
    // clear its crosshair before the click arrives, so the click alone cannot
    // tell whether this tap should dismiss an existing inspection.
    let active_at_down = Rc::new(Cell::new(None::<(f64, i64)>));
    let app_click = app.clone();
    let click_suppress = suppress_click_until.clone();
    let click_down = active_at_down.clone();
    let click = Closure::wrap(Box::new(move |param: JsValue| {
        let down = click_down.take();
        if js_sys::Date::now() < click_suppress.get() {
            // Consume the synthetic click so the suppression cannot swallow
            // the user's next deliberate tap.
            click_suppress.set(0.0);
            return;
        }
        on_chart_click(app_click.clone(), index, param, down);
    }) as Box<dyn FnMut(JsValue)>);
    api::call1(&chart, "subscribeClick", click.as_ref());

    // Double-tap auto-fit. This observes taps only; it never prevents default,
    // so LWC keeps ownership of panning, pinch and crosshair tracking.
    let tap_start = Rc::new(Cell::new(None::<(f64, f64, f64)>));
    let last_tap = Rc::new(Cell::new(None::<(f64, f64, f64)>));
    let down_start = tap_start.clone();
    let down_suppress = suppress_click_until.clone();
    let down_active = active_at_down.clone();
    let down_app = app.clone();
    on(&element, "pointerdown", move |event: web_sys::PointerEvent| {
        if !event.is_primary() {
            if event.pointer_type() == "touch" {
                // A second finger starts a pinch. Never let its synthetic click
                // pin a crosshair when the pinch ends.
                suppress_chart_click_for(&down_suppress, 700.0);
            }
            down_start.set(None);
            down_active.set(None);
            return;
        }
        if chart_tap_ignored(&event) {
            down_start.set(None);
            down_active.set(None);
            return;
        }
        let active = {
            let state = down_app.borrow();
            state
                .panes
                .get(index)
                .and_then(|pane| {
                    let y = pane.ruler.as_ref().and_then(|ruler| ruler.cursor_y)?;
                    let time = pane.hover_bar.as_ref().map(|bar| bar.time)?;
                    Some((y, time))
                })
        };
        down_active.set(active);
        down_start.set(Some((
            event.time_stamp(),
            event.client_x() as f64,
            event.client_y() as f64,
        )));
    });
    let up_start = tap_start.clone();
    let up_last = last_tap.clone();
    let up_active = active_at_down.clone();
    let tap_app = app.clone();
    let tap_suppress = suppress_click_until.clone();
    on(&element, "pointerup", move |event: web_sys::PointerEvent| {
        if !event.is_primary() {
            if event.pointer_type() == "touch" {
                suppress_chart_click_for(&tap_suppress, 700.0);
            }
            up_start.set(None);
            up_last.set(None);
            return;
        }
        if chart_tap_ignored(&event) {
            up_start.set(None);
            up_last.set(None);
            up_active.set(None);
            return;
        }
        let Some((started, start_x, start_y)) = up_start.take() else { return };
        let now = event.time_stamp();
        let x = event.client_x() as f64;
        let y = event.client_y() as f64;
        let moved = ((x - start_x).powi(2) + (y - start_y).powi(2)).sqrt();
        // LWC enters touch tracking after ~240ms. Its eventual synthetic click
        // must not dismiss the crosshair the user is still inspecting.
        if now - started > 240.0 || moved > 14.0 {
            suppress_chart_click(&tap_suppress);
            up_active.set(None);
            up_last.set(None);
            return;
        }
        if let Some((last_time, last_x, last_y)) = up_last.get() {
            let gap = now - last_time;
            let distance = ((x - last_x).powi(2) + (y - last_y).powi(2)).sqrt();
            if gap <= 340.0 && distance <= 28.0 {
                suppress_chart_click(&tap_suppress);
                up_active.set(None);
                up_last.set(None);
                reset_chart(&tap_app, index);
                return;
            }
        }
        up_last.set(Some((now, x, y)));
    });
    let cancel_start = tap_start.clone();
    let cancel_last = last_tap.clone();
    let cancel_active = active_at_down.clone();
    let cancel_suppress = suppress_click_until.clone();
    on(&element, "pointercancel", move |event: web_sys::PointerEvent| {
        if event.pointer_type() == "touch" {
            suppress_chart_click_for(&cancel_suppress, 700.0);
        }
        cancel_start.set(None);
        cancel_last.set(None);
        cancel_active.set(None);
    });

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
        base: Vec::new(),
        gen: 0,
        more: false,
        loading: false,
        symbol: meta,
        quote: None,
        hover_bar: None,
        quote_last: 0,
        ruler,
        lines: Vec::new(),
        paper_lines: Vec::new(),
        _tick: Some(tick),
        _crosshair: Some(cross),
        _click: Some(click),
        _range: Some(range),
        _resize: resize,
        _resize_cb: Some(resize_cb),
    };
    let chart_type = app.borrow().chart_type.clone();
    add_main_series_to_pane(&mut pane, &chart_type);
    app.borrow_mut().panes.push(pane);
    paint_pane_head(app, index);
    kick_ruler(app, index);
}

fn suppress_chart_click_for(until: &Rc<Cell<f64>>, window_ms: f64) {
    let deadline = js_sys::Date::now() + window_ms;
    if deadline > until.get() {
        until.set(deadline);
    }
}

fn suppress_chart_click(until: &Rc<Cell<f64>>) {
    suppress_chart_click_for(until, 180.0);
}

fn chart_tap_ignored(event: &web_sys::PointerEvent) -> bool {
    if event.pointer_type() != "touch" {
        return true;
    }
    let Some(target) = event.target() else { return false };
    let Some(element) = target.dyn_into::<Element>().ok() else { return false };
    element
        .closest(".m-zoom-pill, .pane-head, button, a")
        .ok()
        .flatten()
        .is_some()
}

fn add_zoom_pill(element: &HtmlElement, app: &Rc<RefCell<App>>, index: usize) {
    let Some(template) = qs("#mZoomPillTemplate")
        .and_then(|node| node.dyn_into::<web_sys::HtmlTemplateElement>().ok())
    else {
        return;
    };
    let Some(source) = template.content().first_element_child() else { return };
    let Ok(node) = source.clone_node_with_deep(true) else { return };
    let Ok(pill) = node.dyn_into::<HtmlElement>() else { return };
    if element.append_child(&pill).is_err() {
        return;
    }
    let Ok(buttons) = pill.query_selector_all("button") else { return };
    for offset in 0..buttons.length() {
        let Some(button) = buttons.item(offset).and_then(|node| node.dyn_into::<HtmlElement>().ok()) else {
            continue;
        };
        let Some(action) = dataset(&button, "mzoom") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            if app.borrow().active != index {
                set_active(&app, index);
            }
            crate::config::haptic("light");
            match action.as_str() {
                "in" => zoom_chart(&app, index, "zoomin"),
                "out" => zoom_chart(&app, index, "zoomout"),
                "reset" => reset_chart(&app, index),
                _ => {}
            }
        });
    }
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

fn ruler_live_price(pane: &Pane) -> Option<f64> {
    // The chart's price line sits at the last plotted close, so use the same
    // value here. A quote can be a few seconds ahead of the candle poll and
    // would detach the ruler from the line it is meant to anchor.
    pane.bars
        .last()
        .map(|bar| bar.close)
        .filter(|price| price.is_finite() && *price > 0.0)
        .or_else(|| {
            pane.quote
                .as_ref()
                .map(|quote| quote.price)
                .filter(|price| price.is_finite() && *price > 0.0)
        })
}

fn kick_ruler(app: &Rc<RefCell<App>>, index: usize) {
    let start = {
        let mut state = app.borrow_mut();
        let Some(pane) = state.panes.get_mut(index) else { return };
        let Some(ruler) = pane.ruler.as_mut() else { return };
        if !ruler.mobile {
            return;
        }
        ruler.dirty = true;
        if ruler.looping {
            return;
        }
        ruler.looping = true;
        true
    };
    if start {
        let app = app.clone();
        request_animation_frame(move || ruler_frame(app, index));
    }
}

fn ruler_frame(app: Rc<RefCell<App>>, index: usize) {
    let mut again = false;
    {
        let Ok(mut state) = app.try_borrow_mut() else {
            let app = app.clone();
            request_animation_frame(move || ruler_frame(app, index));
            return;
        };
        let Some(pane) = state.panes.get_mut(index) else { return };
        let main = pane.main.clone();
        let live_price = ruler_live_price(pane);
        let Some(ruler) = pane.ruler.as_mut() else { return };
        if !crate::config::is_mobile_viewport() || !ruler.mobile {
            ruler.looping = false;
            ruler.dirty = false;
            return;
        }

        let live_y = main
            .as_ref()
            .and_then(|main| live_price.and_then(|price| api::price_to_coordinate(main, price)));
        if let Some(live_y) = live_y {
            if ruler
                .live_y
                .map_or(true, |previous| (previous - live_y).abs() > 0.02)
            {
                ruler.live_y = Some(live_y);
                ruler.dirty = true;
            }
        }

        let cursor_y = ruler.cursor_y;
        // Re-derive the scrubbed price every frame. Pinch, autoscale and
        // momentum panning move the price scale under a stationary crosshair.
        let cursor_price = cursor_y.and_then(|y| {
            main.as_ref()
                .and_then(|main| api::coordinate_to_price(main, y))
        });
        if cursor_price != ruler.cursor_price {
            ruler.cursor_price = cursor_price;
            ruler.dirty = true;
        }
        let Some(target) = cursor_y.or(live_y) else {
            ruler.looping = false;
            return;
        };
        let previous = ruler.display_y;
        let display = match previous {
            Some(previous) if cursor_y.is_some() => previous + (target - previous) * 0.65,
            Some(previous) => previous + (target - previous) * 0.30,
            None => target,
        };
        ruler.display_y = Some(display);
        let moved = previous.map_or(true, |previous| (previous - display).abs() > 0.01);
        let label_price = if cursor_y.is_some() {
            cursor_price.or(live_price)
        } else {
            live_price
        };
        if ruler.dirty || moved {
            draw_pane_ruler(&ruler.canvas, display, label_price);
            ruler.dirty = false;
        }
        if (target - display).abs() < 0.2 {
            ruler.looping = false;
        } else {
            again = true;
        }
    }
    if again {
        let app = app.clone();
        request_animation_frame(move || ruler_frame(app, index));
    }
}

fn draw_pane_ruler(canvas: &HtmlCanvasElement, focus_y: f64, price: Option<f64>) {
    let width = canvas.client_width() as f64;
    let height = canvas.client_height() as f64;
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    let dpr = window().device_pixel_ratio().max(1.0);
    let pixel_width = (width * dpr).round() as u32;
    let pixel_height = (height * dpr).round() as u32;
    if canvas.width() != pixel_width {
        canvas.set_width(pixel_width);
    }
    if canvas.height() != pixel_height {
        canvas.set_height(pixel_height);
    }
    let Ok(context) = canvas.get_context("2d") else { return };
    let Some(context) = context.and_then(|value| value.dyn_into::<web_sys::CanvasRenderingContext2d>().ok()) else {
        return;
    };
    let _ = context.set_transform(dpr, 0.0, 0.0, dpr, 0.0, 0.0);
    context.clear_rect(0.0, 0.0, width, height);

    let focus = focus_y.clamp(8.0, (height - 8.0).max(8.0));
    let snap = |value: f64| ((value * dpr).floor() + 0.5) / dpr;
    let edge = |value: f64| {
        let distance = value.min(height - value).max(0.0) / 16.0;
        let t = distance.min(1.0);
        t * t * (3.0 - 2.0 * t)
    };

    let mut tick_y = 0.0;
    while tick_y <= height + 0.01 {
        let dy = (tick_y - focus).abs();
        if dy >= 2.0 {
            let falloff = if dy <= RULER_WAVE_RADIUS {
                (-(dy * dy) / (2.0 * RULER_WAVE_SIGMA * RULER_WAVE_SIGMA)).exp()
            } else {
                0.0
            };
            let length = 6.0 + 20.0 * falloff;
            let opacity = (0.22 + 0.73 * falloff) * edge(tick_y);
            let line_width = 1.0 + 0.75 * falloff * falloff;
            stroke_ruler_tick(&context, width, snap(tick_y), length, line_width, opacity);
        }
        tick_y += RULER_TICK_STEP;
    }

    let focus = snap(focus);
    stroke_ruler_tick(&context, width, focus, 26.0, 1.75, 0.95 * (0.65 + 0.35 * edge(focus)));

    let Some(price) = price.filter(|price| price.is_finite()) else { return };
    let label = nf(Some(price), 2);
    context.set_global_alpha(1.0);
    context.set_font("600 11px ui-monospace, SFMono-Regular, Menlo, monospace");
    context.set_text_align("right");
    context.set_text_baseline("alphabetic");
    let text_width = context
        .measure_text(&label)
        .map(|metrics| metrics.width())
        .unwrap_or(label.chars().count() as f64 * 6.6);
    let text_right = width - 6.0;
    let baseline = (focus - 6.0).max(16.0);
    let pill_left = (text_right - text_width - 8.0).max(1.0);
    let pill_width = (width - 2.0 - pill_left).max(1.0);
    let pill_top = (baseline - 12.0).max(1.0);
    rounded_rect(&context, pill_left, pill_top, pill_width, 16.0, 4.0);
    context.set_fill_style(&JsValue::from_str("rgba(0,0,0,.72)"));
    let _ = context.fill();
    context.set_fill_style(&JsValue::from_str("#f5f5f7"));
    let _ = context.fill_text(&label, text_right, baseline);
}

fn stroke_ruler_tick(
    context: &web_sys::CanvasRenderingContext2d,
    right: f64,
    y: f64,
    length: f64,
    width: f64,
    opacity: f64,
) {
    context.set_global_alpha(opacity.clamp(0.0, 1.0));
    context.set_stroke_style(&JsValue::from_str("#f5f5f7"));
    context.set_line_width(width);
    context.begin_path();
    context.move_to(right - length, y);
    context.line_to(right, y);
    let _ = context.stroke();
}

fn rounded_rect(
    context: &web_sys::CanvasRenderingContext2d,
    x: f64,
    y: f64,
    width: f64,
    height: f64,
    radius: f64,
) {
    let radius = radius.min(width / 2.0).min(height / 2.0);
    context.begin_path();
    context.move_to(x + radius, y);
    context.line_to(x + width - radius, y);
    context.quadratic_curve_to(x + width, y, x + width, y + radius);
    context.line_to(x + width, y + height - radius);
    context.quadratic_curve_to(x + width, y + height, x + width - radius, y + height);
    context.line_to(x + radius, y + height);
    context.quadratic_curve_to(x, y + height, x, y + height - radius);
    context.line_to(x, y + radius);
    context.quadratic_curve_to(x, y, x + radius, y);
    context.close_path();
}

fn sync_price_scale_mode(app: &Rc<RefCell<App>>) {
    let mobile = crate::config::is_mobile_viewport();
    let count = app.borrow().panes.len();
    for index in 0..count {
        let chart = {
            let mut state = app.borrow_mut();
            let Some(pane) = state.panes.get_mut(index) else { continue };
            let Some(ruler) = pane.ruler.as_mut() else { continue };
            if ruler.mobile == mobile {
                continue;
            }
            ruler.mobile = mobile;
            ruler.cursor_y = None;
            ruler.cursor_price = None;
            ruler.display_y = None;
            ruler.live_y = None;
            ruler.dirty = true;
            if !mobile {
                ruler.looping = false;
            }
            pane.chart.clone()
        };
        api::apply_chart_mode(&chart, mobile);
        if mobile {
            kick_ruler(app, index);
        }
    }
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
    let n = if crate::config::is_mobile_viewport() && n > 2 { 2 } else { n };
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
    sync_mobile_tools(app);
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
        set_text("#mPrice", "—");
        set_text("#mChg", "");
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
        let fallback = pane.bars.last().map(|bar| bar.close);
        if let Some(el) = head.query_selector(".pp").ok().flatten() {
            el.set_text_content(Some(&fallback.map(|price| nf(Some(price), pane.symbol.price_precision)).unwrap_or_else(|| "—".into())));
            let _ = el.set_class_name("pp flat");
        }
        if let Some(el) = head.query_selector(".pc").ok().flatten() {
            el.set_text_content(Some(""));
        }
        if index == state.active {
            if let Some(price) = fallback {
                if let Some(el) = by_id("mPrice") {
                    el.set_text_content(Some(&nf(Some(price), pane.symbol.price_precision)));
                    let _ = el.set_class_name("m-price flat");
                }
            }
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
    let (symbol_id, plan, gen, loading, base_first) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (
            pane.symbol.id.clone(),
            interval_plan(&state),
            pane.gen,
            pane.loading,
            pane.base.first().map(|bar| bar.time),
        )
    };
    if more && loading {
        return;
    }
    if plan.kind == "ticks" {
        let bars = {
            let state = app.borrow();
            bars_from_ticks(&state, &symbol_id, &plan.spec)
        };
        if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
            if pane.gen != gen {
                return;
            }
            pane.base.clear();
            pane.bars = bars;
            pane.more = false;
            pane.loading = false;
        }
        paint_data(&app, index);
        let range = app.borrow().range.clone();
        apply_range(&app, index, &range, false);
        paint_pane_head(&app, index);
        paint_pane_note(&app, index);
        return;
    }
    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
        pane.loading = true;
    }
    spawn_local(async move {
        let mut url = format!(
            "/api/charts/bars?id={}&iv={}",
            encode(&symbol_id),
            encode(&plan.src_iv)
        );
        if more {
            if let Some(first) = base_first {
                url.push_str(&format!("&before={}", first * 1000));
            }
        }
        let result = fetch_json(&url).await;
        let current_gen = {
            let state = app.borrow();
            state.panes.get(index).map(|pane| pane.gen).unwrap_or(u64::MAX)
        };
        if current_gen != gen {
            return;
        }
        match result {
            Ok(value) => {
                if let Some(error) = value.get("error").and_then(Value::as_str) {
                    let message = value
                        .get("message")
                        .and_then(Value::as_str)
                        .map(|message| format!("feed: {error} — {message}"))
                        .unwrap_or_else(|| format!("feed: {error}"));
                    set_pane_error(&app, index, &message);
                    paint_pane_note(&app, index);
                    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                        pane.loading = false;
                    }
                    return;
                }
                let mut raw: Vec<Bar> = value
                    .get("bars")
                    .and_then(Value::as_array)
                    .map(|rows| rows.iter().filter_map(parse_bar).collect())
                    .unwrap_or_default();
                raw.sort_by_key(|bar| bar.time);
                let derive = |base: &[Bar]| {
                    if plan.kind == "agg" {
                        aggregate_bars(base, &plan.spec)
                    } else {
                        base.to_vec()
                    }
                };
                if raw.is_empty() {
                    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                        pane.base.clear();
                        pane.bars.clear();
                        pane.loading = false;
                    }
                    paint_data(&app, index);
                    paint_pane_head(&app, index);
                    paint_pane_note(&app, index);
                    return;
                }
                if more {
                    let (have, prev_len) = {
                        let state = app.borrow();
                        let Some(pane) = state.panes.get(index) else { return };
                        (
                            pane.base.iter().map(|bar| bar.time).collect::<HashSet<_>>(),
                            pane.bars.len(),
                        )
                    };
                    let older: Vec<Bar> = raw
                        .into_iter()
                        .filter(|bar| !have.contains(&bar.time))
                        .collect();
                    if older.is_empty() {
                        if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                            pane.more = false;
                            pane.loading = false;
                        }
                        return;
                    }
                    let (bars, added, chart) = {
                        let mut state = app.borrow_mut();
                        let Some(pane) = state.panes.get_mut(index) else { return };
                        let mut base = older;
                        base.extend(pane.base.iter().cloned());
                        pane.base = base;
                        pane.bars = derive(&pane.base);
                        pane.more = value.get("more").and_then(Value::as_bool).unwrap_or(false);
                        pane.loading = false;
                        (
                            pane.bars.clone(),
                            pane.bars.len().saturating_sub(prev_len),
                            pane.chart.clone(),
                        )
                    };
                    let _ = bars;
                    paint_data(&app, index);
                    if added > 0 {
                        let range = api::visible_range(&chart);
                        let from = api::get(&range, "from").as_f64();
                        let to = api::get(&range, "to").as_f64();
                        if let (Some(from), Some(to)) = (from, to) {
                            api::set_visible_range(&chart, from + added as f64, to + added as f64);
                        }
                    }
                } else {
                    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                        pane.base = raw;
                        pane.bars = derive(&pane.base);
                        pane.more = value.get("more").and_then(Value::as_bool).unwrap_or(false);
                        pane.loading = false;
                    }
                    paint_data(&app, index);
                    let range = app.borrow().range.clone();
                    apply_range(&app, index, &range, false);
                }
                paint_pane_head(&app, index);
                paint_pane_note(&app, index);
            }
            Err(error) => {
                set_pane_error(&app, index, &error);
                paint_pane_note(&app, index);
                if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                    pane.loading = false;
                }
            }
        }
    });
}

fn set_pane_error(app: &Rc<RefCell<App>>, index: usize, message: &str) {
    let state = app.borrow();
    let Some(pane) = state.panes.get(index) else { return };
    if let Ok(Some(element)) = pane.el.query_selector(".pane-ohlc") {
        element.set_inner_html(&format!(
            r#"<span style="color:var(--red)">{}</span>"#,
            esc(message)
        ));
    }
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
    kick_ruler(app, index);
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
            let app_ruler = app.clone();
            let ruler_index = index;
            request_animation_frame(move || {
                api::set_pane_height(&chart, pane_index, 58.0);
                kick_ruler(&app_ruler, ruler_index);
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
        kick_ruler(app, index);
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
    kick_ruler(app, index);
}

fn clear_inspect_crosshair(app: &Rc<RefCell<App>>, index: usize) {
    if !crate::config::is_mobile_viewport() {
        return;
    }
    let (chart, last) = {
        let mut state = app.borrow_mut();
        let Some(pane) = state.panes.get_mut(index) else { return };
        let active = pane
            .ruler
            .as_ref()
            .and_then(|ruler| ruler.cursor_y)
            .is_some();
        if !active {
            return;
        }
        if let Some(ruler) = pane.ruler.as_mut() {
            ruler.cursor_y = None;
            ruler.cursor_price = None;
            ruler.dirty = true;
        }
        pane.hover_bar = None;
        (pane.chart.clone(), pane.bars.last().cloned())
    };
    api::clear_crosshair_position(&chart);
    if let Some(last) = last {
        paint_pane_ohlc(app, index, last);
    }
    kick_ruler(app, index);
}

fn on_visible_range(app: Rc<RefCell<App>>, index: usize, range: JsValue) {
    if crate::config::is_mobile_viewport() {
        // Panning, pinch zoom and time-range changes all land here. A pinned
        // inspection crosshair should not float over a new viewport.
        clear_inspect_crosshair(&app, index);
    }
    let from = api::get(&range, "from").as_f64().unwrap_or(0.0);
    let to = api::get(&range, "to").as_f64().unwrap_or(0.0);
    kick_ruler(&app, index);
    // LWC can finish its autoscale after this callback. A second kick on the
    // next frame catches the settled price-scale range during pinch/pan.
    if crate::config::is_mobile_viewport() {
        let settle_app = app.clone();
        request_animation_frame(move || kick_ruler(&settle_app, index));
    }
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
    let time_missing = time.is_undefined() || time.is_null();
    let point = api::get(&param, "point");
    let point_missing = point.is_undefined() || point.is_null();
    let plot_height = app
        .borrow()
        .panes
        .get(index)
        .map(|pane| (pane.el.client_height() as f64 - RULER_TIME_SCALE_HEIGHT).max(0.0))
        .unwrap_or(0.0);
    // The ruler follows the pointer even in the empty right-offset margin,
    // where LWC reports no candle time. Time is only needed for OHLC.
    let cursor_y = if point_missing {
        None
    } else {
        api::get(&point, "y")
            .as_f64()
            .filter(|y| y.is_finite() && *y >= 0.0 && *y <= plot_height)
    };
    let main = app
        .borrow()
        .panes
        .get(index)
        .and_then(|pane| pane.main.clone());
    let cursor_price = cursor_y.and_then(|y| {
        main.as_ref()
            .and_then(|main| api::coordinate_to_price(main, y))
    });
    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
        if let Some(ruler) = pane.ruler.as_mut() {
            ruler.cursor_y = cursor_y;
            ruler.cursor_price = cursor_price;
            ruler.dirty = true;
        }
    }
    kick_ruler(&app, index);

    if time_missing {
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

fn inspect_chart_tap(
    app: &Rc<RefCell<App>>,
    index: usize,
    param: &JsValue,
    active_at_down: Option<(f64, i64)>,
) {
    let point = api::get(param, "point");
    if point.is_undefined() || point.is_null() {
        return;
    }
    let y = api::get(&point, "y").as_f64().unwrap_or(f64::NAN);
    if !y.is_finite() {
        return;
    }
    let time = api::get(param, "time");
    if time.is_undefined() || time.is_null() {
        return;
    }
    let Some(time_secs) = time.as_f64().map(|value| value.round() as i64) else {
        return;
    };
    let Some(plot_height) = app
        .borrow()
        .panes
        .get(index)
        .map(|pane| (pane.el.client_height() as f64 - RULER_TIME_SCALE_HEIGHT).max(0.0))
    else {
        return;
    };
    if y < 0.0 || y > plot_height {
        return;
    }
    let (chart, main, active_cursor_y, active_time, bar) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (
            pane.chart.clone(),
            pane.main.clone(),
            pane.ruler.as_ref().and_then(|ruler| ruler.cursor_y),
            pane.hover_bar.as_ref().map(|bar| bar.time),
            pane.bars.iter().find(|bar| bar.time == time_secs).cloned(),
        )
    };
    let Some(main) = main else { return };
    let same_spot = active_cursor_y
        .map(|cursor_y| (cursor_y - y).abs() <= 16.0)
        .unwrap_or(false)
        && active_time == Some(time_secs);
    let dismissed_spot = active_at_down
        .map(|(cursor_y, time)| (cursor_y - y).abs() <= 16.0 && time == time_secs)
        .unwrap_or(false);
    if same_spot || dismissed_spot {
        clear_inspect_crosshair(app, index);
        return;
    }
    let Some(price) = api::coordinate_to_price(&main, y) else { return };
    api::set_crosshair_position(&chart, price, &time, &main);
    {
        let mut state = app.borrow_mut();
        let Some(pane) = state.panes.get_mut(index) else { return };
        if let Some(ruler) = pane.ruler.as_mut() {
            ruler.cursor_y = Some(y);
            ruler.cursor_price = Some(price);
            ruler.display_y = Some(y);
            ruler.dirty = true;
        }
        if let Some(bar) = bar.clone() {
            pane.hover_bar = Some(bar);
        }
    }
    if let Some(bar) = bar {
        paint_pane_ohlc(app, index, bar);
    }
    kick_ruler(app, index);
}

fn on_chart_click(
    app: Rc<RefCell<App>>,
    index: usize,
    param: JsValue,
    active_at_down: Option<(f64, i64)>,
) {
    set_active(&app, index);
    let tool = app.borrow().tool.clone();
    if crate::config::is_mobile_viewport() && tool != "hline" {
        inspect_chart_tap(&app, index, &param, active_at_down);
        return;
    }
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
    let Some(price_value) = api::coordinate_to_price(&main, y) else { return };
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
    if let Some(el) = by_id("mPrice") {
        el.set_text_content(Some(&nf(Some(quote.price), symbol.price_precision)));
        let _ = el.set_class_name(&format!("m-price {}", cls(Some(quote.change))));
    }
    set_html(
        "#mChg",
        &format!(
            r#"<span class="{}">{} ({}%)</span>"#,
            cls(Some(quote.change)),
            signed(Some(quote.change), 2),
            signed(Some(quote.change_pct), 2)
        ),
    );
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
    kick_ruler(app, index);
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
        kick_ruler(&app, index);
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
                update_watch_quotes(&app);
                let count = app.borrow().panes.len();
                for index in 0..count {
                    kick_ruler(&app, index);
                }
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
    let (symbol_id, plan, gen) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        (pane.symbol.id.clone(), interval_plan(&state), pane.gen)
    };
    spawn_local(async move {
        let url = format!(
            "/api/charts/latest?id={}&iv={}",
            encode(&symbol_id),
            encode(&plan.src_iv)
        );
        let Ok(value) = fetch_json(&url).await else { return };
        let current_gen = {
            let state = app.borrow();
            state.panes.get(index).map(|pane| pane.gen).unwrap_or(u64::MAX)
        };
        if current_gen != gen {
            return;
        }
        let raw: Vec<Bar> = value
            .get("bars")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(parse_bar).collect())
            .unwrap_or_default();
        if plan.kind == "ticks" {
            let last = raw.last().cloned();
            if let Some(last) = last {
                let now = now_ms() / 1000;
                if now - last.time < 300 && record_tick(&app, &symbol_id, now, last.close) {
                    let bars = {
                        let state = app.borrow();
                        bars_from_ticks(&state, &symbol_id, &plan.spec)
                    };
                    if let Some(pane) = app.borrow_mut().panes.get_mut(index) {
                        pane.bars = bars;
                    }
                    paint_data(&app, index);
                    paint_pane_head(&app, index);
                    paint_pane_note(&app, index);
                }
            }
            return;
        }
        let changed = {
            let mut state = app.borrow_mut();
            let Some(pane) = state.panes.get_mut(index) else { return };
            let mut changed = false;
            for bar in raw {
                if let Some(existing) = pane.base.iter_mut().find(|item| item.time == bar.time) {
                    if existing.close != bar.close || existing.high != bar.high || existing.low != bar.low {
                        *existing = bar;
                        changed = true;
                    }
                } else {
                    pane.base.push(bar);
                    changed = true;
                }
            }
            if changed {
                pane.base.sort_by_key(|bar| bar.time);
                pane.bars = if plan.kind == "agg" {
                    aggregate_bars(&pane.base, &plan.spec)
                } else {
                    pane.base.clone()
                };
            }
            changed
        };
        if changed {
            paint_data(&app, index);
            paint_pane_head(&app, index);
            paint_pane_note(&app, index);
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

fn watch_rows_html(state: &App, rows: &[Symbol]) -> String {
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
              <button type="button" class="st {}" data-star="{}" aria-label="{} {} {} list">{}</button>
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
            if starred { "Remove" } else { "Add" },
            esc(&row.ticker),
            if starred { "from My" } else { "to My" },
            if starred { "★" } else { "☆" }
        ));
    }
    html
}

fn paint_watch(app: &Rc<RefCell<App>>) {
    let state = app.borrow();
    let rows = if state.watch_searching {
        state.watch_search_rows.clone()
    } else if state.watch_tab == "mine" {
        state.mine.clone()
    } else {
        state.watch.clone()
    };
    let html = watch_rows_html(&state, &rows);
    if !html.is_empty() {
        set_html("#watchList", &html);
        return;
    }
    let empty = if state.watch_searching {
        if input_value("#watchSearch").trim().is_empty() {
            r#"<div class="watch-empty"><b>Search MARKT</b><span>Stocks, indices, F&amp;O, commodities and crypto.</span></div>"#
        } else {
            r#"<div class="watch-empty"><b>No matches</b><span>Try a ticker or company name.</span></div>"#
        }
    } else if state.watch_tab == "mine" {
        r#"<div class="watch-empty"><b>Your list is empty</b><span>Tap ☆ on any symbol to keep it here.</span></div>"#
    } else {
        r#"<div class="watch-empty"><b>No symbols</b><span>Try another market category.</span></div>"#
    };
    set_html("#watchList", empty);
}

fn update_watch_quotes(app: &Rc<RefCell<App>>) {
    let state = app.borrow();
    for row in qsa("#watchList .wrow") {
        let Some(id) = dataset(&row, "id") else { continue };
        let quote = state.quotes.get(&id).cloned().unwrap_or_default();
        if let Some(price) = row.query_selector(".px").ok().flatten() {
            price.set_text_content(Some(&if quote.price != 0.0 {
                nf(Some(quote.price), 2)
            } else {
                "—".into()
            }));
        }
        if let Some(change) = row.query_selector(".pc").ok().flatten() {
            change.set_text_content(Some(&if quote.change_pct != 0.0 {
                format!("{}%", signed(Some(quote.change_pct), 2))
            } else {
                String::new()
            }));
            let _ = change.set_class_name(&format!("pc {}", cls(Some(quote.change_pct))));
        }
    }
}

fn load_watch_search(app: Rc<RefCell<App>>, query: String, generation: u64) {
    spawn_local(async move {
        let url = format!("/api/charts/search?q={}&cat=all", encode(&query));
        let Ok(value) = fetch_json(&url).await else { return };
        if app.borrow().watch_search_gen != generation {
            return;
        }
        let rows: Vec<Symbol> = value
            .get("results")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .take(30)
                    .filter_map(|row| serde_json::from_value::<Symbol>(row.clone()).ok())
                    .collect()
            })
            .unwrap_or_default();
        if !rows.is_empty() {
            let ids: Vec<String> = rows.iter().map(|row| row.id.clone()).collect();
            let quote_url = format!("/api/charts/quotes?ids={}", encode(&ids.join(",")));
            if let Ok(value) = fetch_json(&quote_url).await {
                if app.borrow().watch_search_gen != generation {
                    return;
                }
                let mut state = app.borrow_mut();
                if let Some(rows) = value.get("quotes").and_then(Value::as_array) {
                    for row in rows {
                        if let Ok(quote) = serde_json::from_value::<Quote>(row.clone()) {
                            state.quotes.insert(quote.id.clone(), quote);
                        }
                    }
                }
            }
        }
        {
            let mut state = app.borrow_mut();
            if state.watch_search_gen != generation {
                return;
            }
            state.watch_search_rows = rows;
        }
        paint_watch(&app);
    });
}

fn set_watch_search(app: &Rc<RefCell<App>>, on: bool) {
    {
        let mut state = app.borrow_mut();
        state.watch_searching = on;
        state.watch_search_gen = state.watch_search_gen.wrapping_add(1);
        state.watch_search_rows.clear();
    }
    if on {
        show("#watchSearchPanel");
        if let Some(button) = by_id("watchSearchBtn") {
            let _ = button.set_attribute("aria-expanded", "true");
            toggle_el_class(&button, "on", true);
        }
        focus_input("#watchSearch");
    } else {
        hide("#watchSearchPanel");
        if let Some(button) = by_id("watchSearchBtn") {
            let _ = button.set_attribute("aria-expanded", "false");
            toggle_el_class(&button, "on", false);
        }
        set_input_value("#watchSearch", "");
    }
    paint_watch(app);
}

fn close_watch_search(app: &Rc<RefCell<App>>) {
    {
        let mut state = app.borrow_mut();
        state.watch_searching = false;
        state.watch_search_rows.clear();
        state.watch_search_gen = state.watch_search_gen.wrapping_add(1);
    }
    hide("#watchSearchPanel");
    if let Some(button) = by_id("watchSearchBtn") {
        let _ = button.set_attribute("aria-expanded", "false");
        toggle_el_class(&button, "on", false);
    }
    set_input_value("#watchSearch", "");
    paint_watch(app);
}

fn bind_watch_search(app: &Rc<RefCell<App>>) {
    if let Some(button) = by_id("watchSearchBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            let on = !app.borrow().watch_searching;
            set_watch_search(&app, on);
        });
    }
    if let Some(button) = by_id("watchSearchCancel") {
        let app = app.clone();
        on_click(&button, move |_event| close_watch_search(&app));
    }
    let Some(input) = qs("#watchSearch") else { return };
    {
        let app = app.clone();
        on_input(&input, move |_event| {
            let query = input_value("#watchSearch").trim().to_string();
            let generation = {
                let mut state = app.borrow_mut();
                state.watch_search_gen = state.watch_search_gen.wrapping_add(1);
                state.watch_search_gen
            };
            if query.is_empty() {
                app.borrow_mut().watch_search_rows.clear();
                paint_watch(&app);
                return;
            }
            let app_next = app.clone();
            set_timeout(180, move || load_watch_search(app_next, query, generation));
        });
    }
    {
        let app = app.clone();
        on_keydown(&input, move |event| {
            if event.key() == "Escape" {
                close_watch_search(&app);
            }
        });
    }
}

fn bind_watch_list(app: &Rc<RefCell<App>>) {
    let Some(list) = qs("#watchList") else { return };
    let app_click = app.clone();
    on_click(&list, move |event| {
        let Some(target) = event.target().and_then(|value| value.dyn_into::<Element>().ok()) else {
            return;
        };
        if let Ok(Some(star)) = target.closest(".st") {
            event.prevent_default();
            event.stop_propagation();
            let Some(id) = dataset(&star, "star") else { return };
            toggle_mine(&app_click, &id);
            return;
        }
        let Some(row) = target.closest(".wrow").ok().flatten() else { return };
        let Some(id) = dataset(&row, "id") else { return };
        let meta = {
            let state = app_click.borrow();
            state
                .watch
                .iter()
                .chain(state.watch_search_rows.iter())
                .find(|item| item.id == id)
                .cloned()
        }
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
        if crate::config::is_mobile_viewport() {
            set_body_class("watch-open", false);
            refresh_sheet_state();
        }
    });
}

fn toggle_mine(app: &Rc<RefCell<App>>, id: &str) {
    let starred = app.borrow().mine.iter().any(|item| item.id == id);
    if starred {
        app.borrow_mut().mine.retain(|item| item.id != id);
    } else {
        let meta = {
            let state = app.borrow();
            state
                .watch
                .iter()
                .chain(state.watch_search_rows.iter())
                .find(|item| item.id == id)
                .cloned()
        };
        if let Some(row) = meta {
            app.borrow_mut().mine.push(mine_meta(&row));
        }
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
        pane.base.clear();
        pane.gen = pane.gen.wrapping_add(1);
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
        if crate::config::is_mobile_viewport() {
            set_el_style(&menu, "left", "12px");
            set_el_style(&menu, "right", "12px");
            set_el_style(&menu, "min-width", "0");
            set_el_style(&menu, "width", "auto");
            set_el_style(&menu, "z-index", "150");
            if menu_selector == "#symDrop" {
                set_el_style(&menu, "top", &format!("{}px", rect.bottom() + 6.0));
                set_el_style(&menu, "bottom", "auto");
            } else {
                set_el_style(&menu, "top", "auto");
                set_el_style(
                    &menu,
                    "bottom",
                    "calc(var(--nav-h) + var(--safe-bottom) + 8px)",
                );
            }
            return;
        }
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

fn zoom_chart(app: &Rc<RefCell<App>>, index: usize, direction: &str) {
    clear_inspect_crosshair(app, index);
    let chart = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        pane.chart.clone()
    };
    let range = api::visible_range(&chart);
    let from = api::get(&range, "from").as_f64();
    let to = api::get(&range, "to").as_f64();
    if let (Some(from), Some(to)) = (from, to) {
        let mid = (from + to) / 2.0;
        let half = ((to - from) / 2.0 * if direction == "zoomin" { 0.75 } else { 1.35 }).max(5.0);
        api::set_visible_range(&chart, mid - half, mid + half);
    }
    kick_ruler(app, index);
    let settle_app = app.clone();
    request_animation_frame(move || kick_ruler(&settle_app, index));
}

fn go_live(app: &Rc<RefCell<App>>, index: usize) {
    clear_inspect_crosshair(app, index);
    let chart = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(index) else { return };
        pane.chart.clone()
    };
    api::scroll_to_realtime(&chart);
    api::set_price_auto_scale(&chart, true);
    kick_ruler(app, index);
    let settle_app = app.clone();
    request_animation_frame(move || kick_ruler(&settle_app, index));
}

fn reset_chart(app: &Rc<RefCell<App>>, index: usize) {
    clear_inspect_crosshair(app, index);
    let range = app.borrow().range.clone();
    apply_range(app, index, &range, false);
    go_live(app, index);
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
    if app.borrow().panes.get(active).is_none() {
        return;
    }
    match tool {
        "zoomin" | "zoomout" => {
            zoom_chart(app, active, tool);
            set_tool(app, "cross");
        }
        "reset" => {
            reset_chart(app, active);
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
    sync_mobile_tools(app);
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
            sync_mobile_tools(&app);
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
                    storage_set("markt.indColors", &text);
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
        if !crate::util::closest(&target, "#ivMenu, #ivBtn, #mIvBtn") {
            hide("#ivMenu");
            set_body_class("iv-open", false);
            refresh_sheet_state();
        }
    });
    if let Some(button) = by_id("typeBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            hide("#indMenu");
            float_menu("#typeMenu", "#typeBtn", 150.0);
            toggle_class("#typeMenu", "hidden", !is_hidden("#typeMenu"));
        });
    }
    if let Some(button) = by_id("indBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            hide("#typeMenu");
            float_menu("#indMenu", "#indBtn", 200.0);
            toggle_class("#indMenu", "hidden", !is_hidden("#indMenu"));
        });
    }
    if let Some(button) = by_id("layoutBtn") {
        let _ = app;
        on_click(&button, move |_event| {
            float_menu("#layoutMenu", "#layoutBtn", 170.0);
            toggle_class("#layoutMenu", "hidden", !is_hidden("#layoutMenu"));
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
    sync_mobile_tools(app);
}

fn bind_timeframes(app: &Rc<RefCell<App>>) {
    for button in qsa("#tf button, #mTf button[data-iv]") {
        let Some(iv) = dataset(&button, "iv") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| set_iv(&app, &iv, false));
    }
    for button in qsa("#ivQuick button") {
        let Some(iv) = dataset(&button, "iv") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| set_iv(&app, &iv, true));
    }
    if let Some(button) = by_id("ivApply") {
        let app = app.clone();
        on_click(&button, move |_event| apply_iv_form(&app));
    }
    if let Some(input) = qs("#ivN") {
        let app = app.clone();
        on_keydown(&input, move |event| {
            if event.key() == "Enter" {
                event.prevent_default();
                apply_iv_form(&app);
            }
        });
    }
    if let Some(button) = by_id("ivBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            let _ = &app;
            hide("#typeMenu");
            hide("#indMenu");
            float_menu("#ivMenu", "#ivBtn", 236.0);
            toggle_class("#ivMenu", "hidden", !is_hidden("#ivMenu"));
            if !is_hidden("#ivMenu") {
                focus_input("#ivN");
            }
        });
    }
    paint_iv_buttons(app);
}

fn paint_iv_buttons(app: &Rc<RefCell<App>>) {
    let state = app.borrow();
    let preset = TF_PRESETS.contains(&state.iv.as_str());
    for item in qsa("#tf button, #mTf button[data-iv]") {
        toggle_el_class(&item, "on", dataset(&item, "iv").as_deref() == Some(state.iv.as_str()));
    }
    if let Some(button) = by_id("ivBtn") {
        let _ = button.class_list().toggle_with_force("on", !preset);
    }
    if let Some(button) = by_id("mIvBtn") {
        let _ = button.class_list().toggle_with_force("on", !preset);
        button.set_title(if preset { "Custom interval" } else { &state.iv });
    }
    set_text("#ivLabel", if preset { "Custom" } else { &state.iv });
    for item in qsa("#ivQuick button") {
        toggle_el_class(&item, "on", dataset(&item, "iv").as_deref() == Some(state.iv.as_str()));
    }
    if !preset {
        if let Some(spec) = state.iv_spec.as_ref() {
            set_input_value("#ivN", &spec.n.to_string());
            set_select_value("#ivUnit", &spec.unit.to_string());
        }
    }
}

fn apply_iv_form(app: &Rc<RefCell<App>>) {
    let n = input_value("#ivN").trim().parse::<i64>().unwrap_or(0);
    if n <= 0 {
        focus_input("#ivN");
        return;
    }
    let unit = select_value("#ivUnit").unwrap_or_else(|| "m".into());
    set_iv(app, &format!("{n}{unit}"), true);
}

fn set_iv(app: &Rc<RefCell<App>>, iv: &str, from_menu: bool) {
    let Some(spec) = parse_iv(iv) else { return };
    {
        let mut state = app.borrow_mut();
        state.iv = spec.label.clone();
        state.iv_spec = Some(spec);
    }
    storage_set("markt.iv", iv);
    paint_iv_buttons(app);
    let count = app.borrow().panes.len();
    for index in 0..count {
        let chart = {
            let mut state = app.borrow_mut();
            let Some(pane) = state.panes.get_mut(index) else { continue };
            pane.base.clear();
            pane.bars.clear();
            pane.more = false;
            pane.gen = pane.gen.wrapping_add(1);
            pane.chart.clone()
        };
        apply_time_scale(app, &chart);
    }
    for index in 0..count {
        load_bars(app.clone(), index, false);
    }
    if from_menu {
        hide("#ivMenu");
        set_body_class("iv-open", false);
        refresh_sheet_state();
    }
}

fn range_of(el: &Element) -> Option<String> {
    dataset(el, "r").or_else(|| dataset(el, "mrange"))
}

fn bind_ranges(app: &Rc<RefCell<App>>) {
    for button in qsa("#ranges button, #mRanges button") {
        let Some(range) = range_of(&button) else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            for item in qsa("#ranges button, #mRanges button") {
                toggle_el_class(&item, "on", range_of(&item).as_deref() == Some(range.as_str()));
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
            go_live(&app, active);
        });
    }
}

fn bind_watch_tabs(app: &Rc<RefCell<App>>) {
    for button in qsa("#watchTabs button") {
        let Some(cat) = dataset(&button, "cat") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            let searching = app.borrow().watch_searching;
            if searching {
                close_watch_search(&app);
            }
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
            let searching = app.borrow().watch_searching;
            if searching {
                close_watch_search(&app);
            }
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

pub(crate) fn refresh_sheet_state() {
    let Some(body) = document().body() else { return };
    let classes = body.class_list();
    let open = classes.contains("tools-open")
        || classes.contains("watch-open")
        || classes.contains("trade-open")
        || classes.contains("iv-open");
    let _ = classes.toggle_with_force("sheet-open", open);
}

fn set_body_class(name: &str, on: bool) {
    if let Some(body) = document().body() {
        let _ = body.class_list().toggle_with_force(name, on);
    }
}

fn chart_overlay_open() -> bool {
    let sheet = document()
        .body()
        .map(|body| {
            let classes = body.class_list();
            classes.contains("sheet-open")
                || classes.contains("tools-open")
                || classes.contains("watch-open")
                || classes.contains("trade-open")
                || classes.contains("iv-open")
        })
        .unwrap_or(false);
    if sheet {
        return true;
    }
    ["#symDrop", "#watchSearchPanel", "#typeMenu", "#indMenu", "#layoutMenu", "#ivMenu"]
        .iter()
        .any(|selector| {
            qs(selector)
                .map(|element| !element.class_list().contains("hidden"))
                .unwrap_or(false)
        })
}

/// Android back is driven from MainActivity. It calls this JS hook and only
/// exits the activity when the hook returns false, so open sheets always win.
/// Keeping the decision in Rust/WASM means the same overlay state drives both
/// platforms.
fn bind_android_back(app: &Rc<RefCell<App>>) {
    let window = window();
    let ua = window.navigator().user_agent().unwrap_or_default();
    if !ua.contains("Android") {
        return;
    }
    if Reflect::get(&window, &JsValue::from_str("__MARKT_BACK__"))
        .ok()
        .map(|value| value.is_function())
        .unwrap_or(false)
    {
        return;
    }

    let app = app.clone();
    let callback = Closure::<dyn FnMut() -> JsValue>::new(move || {
        if document().fullscreen_element().is_some() {
            let _ = document().exit_fullscreen();
            return JsValue::TRUE;
        }
        if chart_overlay_open() {
            close_chart_sheets(&app);
            close_search(&app);
            refresh_sheet_state();
            return JsValue::TRUE;
        }
        JsValue::FALSE
    });
    let _ = Reflect::set(&window, &JsValue::from_str("__MARKT_BACK__"), callback.as_ref());
    callback.forget();
}

fn close_chart_sheets(app: &Rc<RefCell<App>>) {
    let searching = app.borrow().watch_searching;
    if searching {
        close_watch_search(app);
    }
    set_body_class("tools-open", false);
    set_body_class("watch-open", false);
    set_body_class("iv-open", false);
    hide("#typeMenu");
    hide("#indMenu");
    hide("#layoutMenu");
    hide("#ivMenu");
    hide("#symDrop");
    if let Some(body) = document().body() {
        if body.class_list().contains("trade-open") {
            crate::trade::close_dock(app);
        }
    }
    refresh_sheet_state();
}

fn open_tools_sheet() {
    hide("#ivMenu");
    set_body_class("watch-open", false);
    set_body_class("iv-open", false);
    set_body_class("tools-open", true);
    refresh_sheet_state();
}

fn open_watch_sheet(app: &Rc<RefCell<App>>) {
    let searching = app.borrow().watch_searching;
    if searching {
        close_watch_search(app);
    }
    hide("#ivMenu");
    set_body_class("tools-open", false);
    set_body_class("iv-open", false);
    set_body_class("watch-open", true);
    refresh_sheet_state();
    load_watch(app.clone());
}

fn open_iv_sheet(app: &Rc<RefCell<App>>) {
    let _ = app;
    hide("#typeMenu");
    hide("#indMenu");
    hide("#layoutMenu");
    set_body_class("tools-open", false);
    set_body_class("watch-open", false);
    float_menu("#ivMenu", "#mIvBtn", 236.0);
    show("#ivMenu");
    set_body_class("iv-open", true);
    refresh_sheet_state();
    focus_input("#ivN");
}

fn sync_mobile_tools(app: &Rc<RefCell<App>>) {
    let state = app.borrow();
    for button in qsa("#mTypes button") {
        toggle_el_class(&button, "on", dataset(&button, "mtype").as_deref() == Some(state.chart_type.as_str()));
    }
    for button in qsa("#mInds button") {
        let on = dataset(&button, "mind")
            .map(|value| state.indicators.contains(&value))
            .unwrap_or(false);
        toggle_el_class(&button, "on", on);
    }
    for button in qsa("#mLayouts button") {
        let on = dataset(&button, "mlayout")
            .and_then(|value| value.parse::<usize>().ok())
            .map(|value| value == state.layout)
            .unwrap_or(false);
        toggle_el_class(&button, "on", on);
    }
    for button in qsa("#mTools button") {
        toggle_el_class(&button, "on", dataset(&button, "tool").as_deref() == Some(state.tool.as_str()));
    }
    for button in qsa("#mRanges button") {
        toggle_el_class(&button, "on", dataset(&button, "mrange").as_deref() == Some(state.range.as_str()));
    }
    let starred = state
        .panes
        .get(state.active)
        .map(|pane| state.mine.iter().any(|item| item.id == pane.symbol.id))
        .unwrap_or(false);
    set_text("#mStarBtn", if starred { "★ In my list" } else { "☆ My list" });
}

fn bind_mobile_shell(app: &Rc<RefCell<App>>) {
    if let Some(button) = by_id("mMenuBtn") {
        on_click(&button, move |_event| open_tools_sheet());
    }
    if let Some(button) = by_id("mIvBtn") {
        let app = app.clone();
        on_click(&button, move |_event| open_iv_sheet(&app));
    }
    if let Some(backdrop) = by_id("sheetBackdrop") {
        let app = app.clone();
        on_click(&backdrop, move |_event| close_chart_sheets(&app));
    }
    for button in qsa("[data-close-sheet]") {
        let app = app.clone();
        on_click(&button, move |_event| close_chart_sheets(&app));
    }
    for link in qsa(".bottom-nav a[data-action]") {
        let Some(action) = dataset(&link, "action") else { continue };
        let app = app.clone();
        on_click(&link, move |event| {
            event.prevent_default();
            match action.as_str() {
                "watch" => open_watch_sheet(&app),
                "paper" => crate::trade::open_book(&app, "positions"),
                _ => {}
            }
        });
    }
    for button in qsa("#mTypes button") {
        let Some(kind) = dataset(&button, "mtype") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| set_type(&app, &kind));
    }
    for button in qsa("#mInds button") {
        let Some(value) = dataset(&button, "mind") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| {
            let on = {
                let mut state = app.borrow_mut();
                let on = !state.indicators.contains(&value);
                if on {
                    state.indicators.insert(value.clone());
                } else {
                    state.indicators.remove(&value);
                }
                on
            };
            if on {
                crate::config::haptic("light");
            }
            let count = app.borrow().panes.len();
            for index in 0..count {
                paint_indicators(&app, index);
            }
            sync_mobile_tools(&app);
        });
    }
    for button in qsa("#mLayouts button") {
        let Some(n) = dataset(&button, "mlayout").and_then(|value| value.parse::<usize>().ok()) else { continue };
        let app = app.clone();
        on_click(&button, move |_event| set_layout(&app, n));
    }
    for button in qsa("#mTools button") {
        let Some(tool) = dataset(&button, "tool") else { continue };
        let app = app.clone();
        on_click(&button, move |_event| set_tool(&app, &tool));
    }
    if let Some(button) = by_id("mStarBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            close_chart_sheets(&app);
            if let Some(original) = by_id("starBtn") {
                let _ = original.click();
            }
            sync_mobile_tools(&app);
        });
    }
    if let Some(button) = by_id("mShotBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            close_chart_sheets(&app);
            if let Some(original) = by_id("shotBtn") {
                let _ = original.click();
            }
        });
    }
    if let Some(button) = by_id("mFsBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            close_chart_sheets(&app);
            set_body_class("chart-full", true);
        });
    }
    if let Some(button) = by_id("mFsExit") {
        on_click(&button, move |_event| set_body_class("chart-full", false));
    }
    if let Some(button) = by_id("mBuyBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            close_chart_sheets(&app);
            crate::trade::open_order(&app, "BUY");
        });
    }
    if let Some(button) = by_id("mSellBtn") {
        let app = app.clone();
        on_click(&button, move |_event| {
            close_chart_sheets(&app);
            crate::trade::open_order(&app, "SELL");
        });
    }

    let resize_app = app.clone();
    on(&window(), "resize", move |_event: web_sys::Event| {
        let mobile = crate::config::is_mobile_viewport();
        relocate_sheets(mobile);
        sync_price_scale_mode(&resize_app);
        if mobile {
            let layout = resize_app.borrow().layout;
            if layout > 2 {
                set_layout(&resize_app, 2);
            }
        }
        sync_mobile_tools(&resize_app);
    });
}

fn bind_keyboard(app: &Rc<RefCell<App>>) {
    let app = app.clone();
    on_window_keydown(move |event| {
        if event.key() == "Escape" {
            close_chart_sheets(&app);
            set_body_class("chart-full", false);
            return;
        }
        if input_focused() {
            return;
        }
        let map = [
            ("1", "1s"),
            ("2", "5s"),
            ("3", "1m"),
            ("4", "5m"),
            ("5", "15m"),
            ("6", "1h"),
            ("7", "1D"),
        ];
        if let Some((_, iv)) = map.iter().find(|(key, _)| *key == event.key()) {
            set_iv(&app, iv, false);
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

fn paint_pane_note(app: &Rc<RefCell<App>>, index: usize) {
    let state = app.borrow();
    let Some(pane) = state.panes.get(index) else { return };
    let plan = interval_plan(&state);
    let Ok(Some(element)) = pane.el.query_selector(".pane-note") else { return };
    if plan.kind != "ticks" {
        let _ = element.set_class_name("pane-note hidden");
        element.set_text_content(Some(""));
        return;
    }
    let label = plan.spec.label.clone();
    if !pane.bars.is_empty() {
        let count = state.ticks.get(&pane.symbol.id).map(|ticks| ticks.len()).unwrap_or(0);
        let _ = element.set_class_name("pane-note live");
        element.set_text_content(Some(&format!(
            "{label} candles from {count} live price samples · feed has no {label} history"
        )));
        return;
    }
    let (_market, _) = market_state();
    let open = market_state().0 == "open";
    let _ = element.set_class_name("pane-note");
    let body = if open {
        "They build from live price samples as ticks arrive — the feed refreshes about every 3 s.".to_string()
    } else {
        format!(
            "Markets are closed, so nothing is arriving. {label} candles will build from live ticks at the next open; the feed's finest history is 1 minute."
        )
    };
    element.set_inner_html(&format!(
        "<b>{} candles have no history in the feed</b><br>{}",
        esc(&label),
        body
    ));
}
