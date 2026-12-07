use std::{cell::RefCell, rc::Rc};

use chrono::{FixedOffset, TimeZone};
use serde::Deserialize;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{EventSource, HtmlElement, MessageEvent};

use crate::{state::*, util::*};

#[derive(Clone, Debug, Deserialize)]
struct BookLevelDto {
    price: f64,
    qty: i64,
    cum_qty: i64,
    #[serde(default)]
    is_wall: bool,
    #[serde(default)]
    orders: Option<i64>,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct BookDto {
    #[serde(default)]
    bids: Vec<BookLevelDto>,
    #[serde(default)]
    asks: Vec<BookLevelDto>,
    #[serde(default)]
    total_bid_qty: f64,
    #[serde(default)]
    total_ask_qty: f64,
    #[serde(default)]
    spread: f64,
    #[serde(default)]
    imbalance_ratio: f64,
}

#[derive(Clone, Debug, Deserialize)]
struct TapeTradeDto {
    ts_ms: i64,
    price: f64,
    qty: i64,
    side: String,
    #[serde(default)]
    is_large_lot: bool,
}

#[derive(Clone, Debug, Deserialize)]
struct FootprintLevelDto {
    price: f64,
    bid_vol: i64,
    ask_vol: i64,
    #[serde(default)]
    is_poc: bool,
    #[serde(default)]
    bid_imbalance: bool,
    #[serde(default)]
    ask_imbalance: bool,
}

#[derive(Clone, Debug, Default, Deserialize)]
struct FootprintDto {
    #[serde(default)]
    buy_vol: i64,
    #[serde(default)]
    sell_vol: i64,
    #[serde(default)]
    net_delta: i64,
    #[serde(default)]
    delta_pct: f64,
    #[serde(default)]
    levels: Vec<FootprintLevelDto>,
}

#[derive(Clone, Debug, Deserialize)]
struct AbsorptionDto {
    kind: String,
    price: f64,
    absorbed_vol: i64,
}

#[derive(Clone, Debug, Deserialize)]
struct FrameDto {
    #[serde(default)]
    feed_state: String,
    #[serde(default)]
    status_label: String,
    #[serde(default)]
    is_spot_index: bool,
    #[serde(default)]
    book: BookDto,
    #[serde(default)]
    tape: Vec<TapeTradeDto>,
    #[serde(default)]
    session_cvd: i64,
    #[serde(default)]
    footprint: FootprintDto,
    #[serde(default)]
    absorption: Option<AbsorptionDto>,
    #[serde(default)]
    detail: Option<String>,
}

struct OrderFlowState {
    open: bool,
    big_lots_only: bool,
    dock_width: f64,
    connected_key: Option<String>,
    source: Option<EventSource>,
    latest_frame: Option<FrameDto>,
    futures_hint: Option<Symbol>,
    futures_lookup_for: Option<String>,
    raf_pending: bool,
    resizing: bool,
    resize_start_x: f64,
    resize_start_w: f64,
}

impl Default for OrderFlowState {
    fn default() -> Self {
        Self {
            open: false,
            big_lots_only: false,
            dock_width: 368.0,
            connected_key: None,
            source: None,
            latest_frame: None,
            futures_hint: None,
            futures_lookup_for: None,
            raf_pending: false,
            resizing: false,
            resize_start_x: 0.0,
            resize_start_w: 368.0,
        }
    }
}

thread_local! {
    static OF_STATE: RefCell<OrderFlowState> = RefCell::new(OrderFlowState::default());
}

fn is_mobile_ua() -> bool {
    let ua = window()
        .navigator()
        .user_agent()
        .unwrap_or_default()
        .to_ascii_lowercase();
    ua.contains("android")
        || ua.contains("iphone")
        || ua.contains("ipad")
        || ua.contains("ipod")
        || ua.contains("mobile")
}

pub fn is_desktop_web() -> bool {
    if is_mobile_ua() {
        return false;
    }
    let width = window()
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0);
    if width <= 768.0 {
        return false;
    }
    if let Ok(Some(mql)) = window().match_media("(max-width: 768px)") {
        if mql.matches() {
            return false;
        }
    }
    true
}

pub fn init(app: &Rc<RefCell<App>>) {
    // Strictly exclude mobile viewports and Tauri mobile builds.
    if is_mobile_ua() {
        if let Some(btn) = by_id("ofBtn") {
            btn.remove();
        }
        return;
    }

    sync_viewport_visibility(app);

    if let Some(btn) = by_id("ofBtn") {
        let app_click = app.clone();
        on_click(&btn, move |_event| {
            if !is_desktop_web() {
                return;
            }
            let open = OF_STATE.with(|st| !st.borrow().open);
            if open {
                open_dock(&app_click);
            } else {
                close_dock(&app_click);
            }
        });
    }

    let app_resize = app.clone();
    on(&window(), "resize", move |_event: web_sys::Event| {
        sync_viewport_visibility(&app_resize);
    });
}

fn sync_viewport_visibility(app: &Rc<RefCell<App>>) {
    let desktop = is_desktop_web();
    if let Some(btn) = by_id("ofBtn") {
        toggle_el_class(&btn, "hidden", !desktop);
    }
    if !desktop {
        close_dock(app);
        if let Some(dock) = by_id("ofDock") {
            dock.remove();
        }
    }
}

pub fn sync(app: &Rc<RefCell<App>>) {
    if !is_desktop_web() {
        return;
    }
    let open = OF_STATE.with(|st| st.borrow().open);
    if open {
        connect_for_active(app);
    }
}

fn open_dock(app: &Rc<RefCell<App>>) {
    if !is_desktop_web() {
        return;
    }
    ensure_dock_mounted(app);
    OF_STATE.with(|st| st.borrow_mut().open = true);
    if let Some(btn) = by_id("ofBtn") {
        toggle_el_class(&btn, "on", true);
    }
    if let Some(body) = qs(".chart-body") {
        toggle_el_class(&body, "of-open", true);
    }
    show("#ofDock");
    connect_for_active(app);
    schedule_render(app);
}

fn close_dock(app: &Rc<RefCell<App>>) {
    let _ = app;
    disconnect_stream();
    OF_STATE.with(|st| {
        let mut st = st.borrow_mut();
        st.open = false;
        st.connected_key = None;
    });
    if let Some(btn) = by_id("ofBtn") {
        toggle_el_class(&btn, "on", false);
        toggle_el_class(&btn, "live", false);
    }
    if let Some(body) = qs(".chart-body") {
        toggle_el_class(&body, "of-open", false);
    }
    hide("#ofDock");
}

fn disconnect_stream() {
    OF_STATE.with(|st| {
        let mut st = st.borrow_mut();
        if let Some(src) = st.source.take() {
            src.close();
        }
        st.connected_key = None;
    });
}

fn ensure_dock_mounted(app: &Rc<RefCell<App>>) {
    if by_id("ofDock").is_some() {
        return;
    }
    let Some(body) = qs(".chart-body") else { return };
    let Ok(el) = document().create_element("aside") else { return };
    let Ok(dock) = el.dyn_into::<HtmlElement>() else { return };
    dock.set_id("ofDock");
    let _ = dock.set_class_name("of-dock hidden");
    let _ = dock.set_attribute("aria-label", "Order Flow");
    dock.set_inner_html(
        r#"<div class="of-resizer" id="ofResizer" title="Drag to resize"></div>
<div class="of-head">
  <span class="of-title">Order Flow</span>
  <span class="of-sym mono" id="ofSym">—</span>
  <span class="of-status dim" id="ofStatus">CONNECTING</span>
  <button class="of-close" id="ofClose" title="Close">✕</button>
</div>
<div class="of-notice hidden" id="ofNotice">
  <div class="of-notice-title" id="ofNoticeTitle"></div>
  <div class="of-notice-msg" id="ofNoticeMsg"></div>
  <button class="of-jump hidden" id="ofJumpBtn"></button>
</div>
<div class="of-stack" id="ofStack">
  <section class="of-mod of-dom">
    <div class="of-mod-head"><b>DOM · Depth</b><span class="of-mod-meta mono" id="ofSpread">Spread —</span></div>
    <div class="of-imb">
      <div class="of-imb-nums mono"><span class="up" id="ofBidPct">BIDS —</span><span class="down" id="ofAskPct">ASKS —</span></div>
      <div class="of-imb-bar"><div class="of-imb-bid" id="ofImbFill" style="width:50%"></div></div>
    </div>
    <div class="of-dom-cols"><span><i>Cum</i><i>Qty</i><i>Bid</i></span><span><i>Ask</i><i>Qty</i><i>Cum</i></span></div>
    <div class="of-dom-body"><div class="of-dom-grid"><div class="of-side bids" id="ofBids"></div><div class="of-side asks" id="ofAsks"></div></div></div>
  </section>
  <section class="of-mod of-fp">
    <div class="of-mod-head"><b id="ofFpTitle">Footprint</b><span class="of-abs hidden" id="ofAbsBadge"></span></div>
    <div class="of-delta-strip mono">
      <div class="of-kpi"><span>Candle Δ</span><b id="ofCandleDelta">—</b></div>
      <div class="of-kpi"><span>Buy / Sell</span><b id="ofBuySell">—</b></div>
      <div class="of-kpi"><span>Session CVD</span><b id="ofCvd">—</b></div>
    </div>
    <div class="of-fp-cols"><span>Bid</span><span>Price</span><span>Ask</span></div>
    <div class="of-fp-list" id="ofFpList"></div>
  </section>
  <section class="of-mod of-tape">
    <div class="of-mod-head">
      <b>Time &amp; Sales</b>
      <div class="of-filter" id="ofTapeFilter">
        <button data-f="all" class="on">All</button>
        <button data-f="big">Big Lots</button>
      </div>
    </div>
    <div class="of-tape-cols"><span>Time</span><span>Price</span><span>Qty</span></div>
    <div class="of-tape-list" id="ofTapeList"></div>
  </section>
</div>"#,
    );

    if let Some(watch) = qs(".chart-body .watch") {
        let _ = body.insert_before(&dock, Some(&watch));
    } else {
        let _ = body.append_child(&dock);
    }

    if let Some(close) = by_id("ofClose") {
        let app = app.clone();
        on_click(&close, move |_| close_dock(&app));
    }

    for btn in qsa("#ofTapeFilter button") {
        let app = app.clone();
        on_click(&btn, move |event| {
            let Some(target) = event.current_target().and_then(|t| t.dyn_into::<web_sys::Element>().ok()) else { return };
            let big = dataset(&target, "f").as_deref() == Some("big");
            OF_STATE.with(|st| st.borrow_mut().big_lots_only = big);
            for b in qsa("#ofTapeFilter button") {
                let on = dataset(&b, "f").as_deref() == Some(if big { "big" } else { "all" });
                toggle_el_class(&b, "on", on);
            }
            schedule_render(&app);
        });
    }

    if let Some(jump_btn) = by_id("ofJumpBtn") {
        let app = app.clone();
        on_click(&jump_btn, move |_| {
            let fut = OF_STATE.with(|st| st.borrow().futures_hint.clone());
            if let Some(symbol) = fut {
                crate::charts::switch_active_symbol(&app, symbol);
            }
        });
    }

    bind_resizer();
}

fn bind_resizer() {
    let Some(resizer) = by_id("ofResizer") else { return };
    on_pointerdown(&resizer, move |event| {
        event.prevent_default();
        let x = event.client_x() as f64;
        OF_STATE.with(|st| {
            let mut st = st.borrow_mut();
            st.resizing = true;
            st.resize_start_x = x;
            st.resize_start_w = st.dock_width;
        });
        if let Some(r) = by_id("ofResizer") {
            toggle_el_class(&r, "drag", true);
        }
    });

    on(&window(), "pointermove", move |event: web_sys::PointerEvent| {
        let width = OF_STATE.with(|st| {
            let mut st = st.borrow_mut();
            if !st.resizing {
                return None;
            }
            let dx = st.resize_start_x - event.client_x() as f64;
            let next = (st.resize_start_w + dx).clamp(300.0, 540.0);
            st.dock_width = next;
            Some(next)
        });
        if let Some(w) = width {
            if let Some(body) = qs(".chart-body").and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
                let _ = body.style().set_property("--of-w", &format!("{w:.0}px"));
            }
        }
    });

    on(&window(), "pointerup", move |_event: web_sys::PointerEvent| {
        let was_resizing = OF_STATE.with(|st| {
            let mut st = st.borrow_mut();
            let was = st.resizing;
            st.resizing = false;
            was
        });
        if was_resizing {
            if let Some(r) = by_id("ofResizer") {
                toggle_el_class(&r, "drag", false);
            }
        }
    });
}

fn connect_for_active(app: &Rc<RefCell<App>>) {
    let (symbol, iv) = {
        let state = app.borrow();
        let Some(pane) = state.panes.get(state.active) else { return };
        (pane.symbol.clone(), state.iv.clone())
    };
    let key = format!("{}|{}", symbol.id, iv);
    let already = OF_STATE.with(|st| st.borrow().connected_key.as_deref() == Some(&key));
    if already {
        return;
    }

    disconnect_stream();
    OF_STATE.with(|st| {
        let mut st = st.borrow_mut();
        st.connected_key = Some(key.clone());
        st.latest_frame = None;
        st.futures_hint = None;
        st.futures_lookup_for = None;
    });

    set_text(
        "#ofSym",
        if symbol.ticker.is_empty() { &symbol.id } else { &symbol.ticker },
    );
    set_text("#ofStatus", "CONNECTING");
    if let Some(el) = by_id("ofStatus") {
        let _ = el.set_class_name("of-status dim");
    }

    if is_spot_index(&symbol.id) {
        lookup_futures_for_index(app.clone(), symbol.clone());
    }

    let url = format!(
        "/api/orderflow/stream?id={}&iv={}",
        encode(&symbol.id),
        encode(&iv)
    );
    let Ok(source) = EventSource::new(&url) else {
        set_text("#ofStatus", "STREAM ERROR");
        return;
    };

    for event_name in ["snapshot", "frame"] {
        let app_msg = app.clone();
        let expected_key = key.clone();
        on(&source, event_name, move |event: MessageEvent| {
            let still_same = OF_STATE.with(|st| st.borrow().connected_key.as_deref() == Some(&expected_key));
            if !still_same {
                return;
            }
            let Some(text) = event.data().as_string() else { return };
            let Ok(frame) = serde_json::from_str::<FrameDto>(&text) else { return };
            OF_STATE.with(|st| st.borrow_mut().latest_frame = Some(frame));
            schedule_render(&app_msg);
        });
    }

    {
        let expected_key = key.clone();
        let app_err = app.clone();
        on(&source, "error", move |_event: web_sys::Event| {
            let still_same = OF_STATE.with(|st| st.borrow().connected_key.as_deref() == Some(&expected_key));
            if !still_same {
                return;
            }
            if let Some(el) = by_id("ofStatus") {
                el.set_text_content(Some("LIVE DEPTH FEED DISCONNECTED"));
                let _ = el.set_class_name("of-status warn");
            }
            if let Some(btn) = by_id("ofBtn") {
                toggle_el_class(&btn, "live", false);
            }
            schedule_render(&app_err);
        });
    }

    OF_STATE.with(|st| st.borrow_mut().source = Some(source));
}

fn is_spot_index(id: &str) -> bool {
    id.contains("NSE_INDEX|") || id.contains("BSE_INDEX|")
}

fn futures_search_term(symbol: &Symbol) -> Option<&'static str> {
    let id = symbol.id.as_str();
    let tk = symbol.ticker.to_ascii_uppercase();
    if id.contains("Nifty 50") || tk == "NIFTY" {
        Some("NIFTY")
    } else if id.contains("Nifty Bank") || tk == "BANKNIFTY" {
        Some("BANKNIFTY")
    } else if id.contains("Nifty Fin") || tk == "FINNIFTY" {
        Some("FINNIFTY")
    } else if id.contains("MID") || tk == "MIDCPNIFTY" {
        Some("MIDCPNIFTY")
    } else if id.contains("SENSEX") || tk == "SENSEX" {
        Some("SENSEX")
    } else if id.contains("BANKEX") || tk == "BANKEX" {
        Some("BANKEX")
    } else {
        None
    }
}

fn lookup_futures_for_index(app: Rc<RefCell<App>>, symbol: Symbol) {
    let Some(term) = futures_search_term(&symbol) else { return };
    let symbol_id = symbol.id.clone();
    OF_STATE.with(|st| st.borrow_mut().futures_lookup_for = Some(symbol_id.clone()));

    spawn_local(async move {
        let url = format!("/api/charts/search?q={}&cat=futures", encode(term));
        let Ok(value) = fetch_json(&url).await else { return };
        let Some(rows) = value.get("results").and_then(serde_json::Value::as_array) else {
            return;
        };
        let first_fut = rows
            .iter()
            .filter_map(|row| serde_json::from_value::<Symbol>(row.clone()).ok())
            .find(|sym| {
                let t = sym.ticker.to_ascii_uppercase();
                t.starts_with(term) && t.contains("FUT")
            })
            .or_else(|| {
                rows.first()
                    .and_then(|row| serde_json::from_value::<Symbol>(row.clone()).ok())
            });
        let Some(fut) = first_fut else { return };
        let updated = OF_STATE.with(|st| {
            let mut st = st.borrow_mut();
            if st.futures_lookup_for.as_deref() == Some(&symbol_id) {
                st.futures_hint = Some(fut);
                true
            } else {
                false
            }
        });
        if updated {
            schedule_render(&app);
        }
    });
}

fn schedule_render(app: &Rc<RefCell<App>>) {
    let should_schedule = OF_STATE.with(|st| {
        let mut st = st.borrow_mut();
        if !st.open || st.raf_pending {
            false
        } else {
            st.raf_pending = true;
            true
        }
    });
    if !should_schedule {
        return;
    }
    let app = app.clone();
    request_animation_frame(move || {
        OF_STATE.with(|st| st.borrow_mut().raf_pending = false);
        render_dock(&app);
    });
}

fn render_dock(app: &Rc<RefCell<App>>) {
    let (frame, big_only, fut_hint, symbol, iv) = {
        let state = app.borrow();
        let sym = state.panes.get(state.active).map(|p| p.symbol.clone());
        let iv = state.iv.clone();
        let (frame, big, fut) = OF_STATE.with(|st| {
            let st = st.borrow();
            (st.latest_frame.clone(), st.big_lots_only, st.futures_hint.clone())
        });
        (frame, big, fut, sym, iv)
    };

    let Some(symbol) = symbol else { return };
    set_text(
        "#ofSym",
        if symbol.ticker.is_empty() { &symbol.id } else { &symbol.ticker },
    );

    let Some(frame) = frame else {
        hide("#ofNotice");
        show("#ofStack");
        render_empty_modules(&iv);
        return;
    };

    let is_live = frame.feed_state == "LIVE";
    let status_cls = if is_live {
        "of-status live"
    } else if matches!(
        frame.feed_state.as_str(),
        "TOKEN_MISSING" | "AUTH_EXPIRED" | "MARKET_CLOSED" | "DISCONNECTED" | "ERROR"
    ) {
        "of-status warn"
    } else {
        "of-status dim"
    };
    if let Some(el) = by_id("ofStatus") {
        el.set_text_content(Some(&frame.status_label));
        let _ = el.set_class_name(status_cls);
    }
    if let Some(btn) = by_id("ofBtn") {
        toggle_el_class(&btn, "live", is_live);
    }

    // Spot index or disconnected / unavailable state banner (zero fake numbers).
    let show_notice = frame.is_spot_index || !is_live;
    if show_notice {
        show("#ofNotice");
        if frame.is_spot_index {
            set_text("#ofNoticeTitle", "SPOT INDEX · NO ORDER BOOK");
            if let Some(el) = by_id("ofNoticeTitle") {
                let _ = el.set_class_name("of-notice-title info");
            }
            set_text(
                "#ofNoticeMsg",
                "No exchange order book for spot index — switch to Futures or Equity.",
            );
            if let Some(fut) = fut_hint {
                set_text("#ofJumpBtn", &format!("Jump to {} →", fut.ticker));
                show("#ofJumpBtn");
            } else {
                hide("#ofJumpBtn");
            }
            hide("#ofStack");
            return;
        } else {
            hide("#ofJumpBtn");
            set_text("#ofNoticeTitle", &frame.status_label);
            if let Some(el) = by_id("ofNoticeTitle") {
                let _ = el.set_class_name("of-notice-title");
            }
            let msg = frame.detail.as_deref().unwrap_or(match frame.feed_state.as_str() {
                "TOKEN_MISSING" => "LIVE DEPTH FEED DISCONNECTED — Set UPSTOX_ACCESS_TOKEN in .env to stream live Level-2 depth & order flow.",
                "AUTH_EXPIRED" => "Upstox access token expired or unauthorized (401/403). Refresh UPSTOX_ACCESS_TOKEN and restart.",
                "MARKET_CLOSED" => "MARKET CLOSED — Exchange order book and live trade tape are inactive outside session hours.",
                "UNSUPPORTED_FEED" => "Order book & order flow require an NSE/BSE Equity or Futures symbol.",
                _ => "LIVE DEPTH FEED DISCONNECTED — Waiting for upstream Level-2 connection.",
            });
            set_text("#ofNoticeMsg", msg);
            // If market closed / disconnected and we have no real levels, hide stack so zero numbers are fabricated.
            if frame.book.bids.is_empty() && frame.book.asks.is_empty() && frame.tape.is_empty() {
                hide("#ofStack");
                return;
            }
        }
    } else {
        hide("#ofNotice");
    }

    show("#ofStack");
    render_dom(&frame, symbol.price_precision);
    render_footprint(&frame, &iv, symbol.price_precision);
    render_tape(&frame, big_only, symbol.price_precision);
}

fn render_empty_modules(iv: &str) {
    set_text("#ofSpread", "Spread —");
    set_text("#ofBidPct", "BIDS —");
    set_text("#ofAskPct", "ASKS —");
    set_style("#ofImbFill", "width", "50%");
    set_html("#ofBids", r#"<div class="of-empty">Waiting for depth…</div>"#);
    set_html("#ofAsks", r#"<div class="of-empty">Waiting for depth…</div>"#);
    set_text("#ofFpTitle", &format!("Footprint · {iv}"));
    hide("#ofAbsBadge");
    set_text("#ofCandleDelta", "—");
    set_text("#ofBuySell", "—");
    set_text("#ofCvd", "—");
    set_html("#ofFpList", r#"<div class="of-empty">Waiting for live trades…</div>"#);
    set_html("#ofTapeList", r#"<div class="of-empty">Waiting for live trades…</div>"#);
}

fn render_dom(frame: &FrameDto, precision: usize) {
    let book = &frame.book;
    set_text(
        "#ofSpread",
        &if book.spread > 0.0 {
            format!("Spread {}", nf(Some(book.spread), precision))
        } else {
            "Spread —".into()
        },
    );

    let total = book.total_bid_qty + book.total_ask_qty;
    let bid_pct = if total > 0.0 { book.imbalance_ratio * 100.0 } else { 50.0 };
    let ask_pct = 100.0 - bid_pct;
    set_text(
        "#ofBidPct",
        &format!("BIDS {} ({bid_pct:.0}%)", fmt_qty(book.total_bid_qty as i64)),
    );
    set_text(
        "#ofAskPct",
        &format!("({ask_pct:.0}%) {} ASKS", fmt_qty(book.total_ask_qty as i64)),
    );
    set_style("#ofImbFill", "width", &format!("{bid_pct:.1}%"));

    let max_bid_cum = book.bids.last().map(|l| l.cum_qty).unwrap_or(1).max(1) as f64;
    let max_ask_cum = book.asks.last().map(|l| l.cum_qty).unwrap_or(1).max(1) as f64;

    if book.bids.is_empty() {
        set_html("#ofBids", r#"<div class="of-empty">No bids</div>"#);
    } else {
        let mut html = String::with_capacity(book.bids.len() * 120);
        for lvl in &book.bids {
            let w = ((lvl.cum_qty as f64 / max_bid_cum) * 100.0).clamp(2.0, 100.0);
            let wall = if lvl.is_wall { " wall" } else { "" };
            let ord = lvl.orders.map(|o| format!(" ({o})")).unwrap_or_default();
            html.push_str(&format!(
                r#"<div class="of-lvl{wall}"><i class="bar" style="width:{w:.1}%"></i><span class="cum">{}</span><span class="qty">{}{}</span><span class="px">{}</span></div>"#,
                fmt_qty(lvl.cum_qty),
                fmt_qty(lvl.qty),
                ord,
                nf(Some(lvl.price), precision)
            ));
        }
        set_html("#ofBids", &html);
    }

    if book.asks.is_empty() {
        set_html("#ofAsks", r#"<div class="of-empty">No asks</div>"#);
    } else {
        let mut html = String::with_capacity(book.asks.len() * 120);
        for lvl in &book.asks {
            let w = ((lvl.cum_qty as f64 / max_ask_cum) * 100.0).clamp(2.0, 100.0);
            let wall = if lvl.is_wall { " wall" } else { "" };
            let ord = lvl.orders.map(|o| format!(" ({o})")).unwrap_or_default();
            html.push_str(&format!(
                r#"<div class="of-lvl{wall}"><i class="bar" style="width:{w:.1}%"></i><span class="px">{}</span><span class="qty">{}{}</span><span class="cum">{}</span></div>"#,
                nf(Some(lvl.price), precision),
                fmt_qty(lvl.qty),
                ord,
                fmt_qty(lvl.cum_qty)
            ));
        }
        set_html("#ofAsks", &html);
    }
}

fn render_footprint(frame: &FrameDto, iv: &str, precision: usize) {
    let fp = &frame.footprint;
    set_text("#ofFpTitle", &format!("Footprint · {iv}"));

    if let Some(abs) = &frame.absorption {
        let (cls_name, tag) = if abs.kind == "BID_ABSORPTION" {
            ("of-abs bid", "BID ABS")
        } else {
            ("of-abs ask", "ASK ABS")
        };
        if let Some(el) = by_id("ofAbsBadge") {
            let _ = el.set_class_name(cls_name);
            el.set_text_content(Some(&format!(
                "{tag} @ {} ({})",
                nf(Some(abs.price), precision),
                fmt_qty(abs.absorbed_vol)
            )));
        }
    } else {
        hide("#ofAbsBadge");
    }

    if let Some(el) = by_id("ofCandleDelta") {
        let sign = if fp.net_delta > 0 { "+" } else { "" };
        el.set_text_content(Some(&format!(
            "{sign}{} ({:+.1}%)",
            fmt_qty(fp.net_delta),
            fp.delta_pct
        )));
        let _ = el.set_class_name(if fp.net_delta > 0 {
            "up"
        } else if fp.net_delta < 0 {
            "down"
        } else {
            "flat"
        });
    }

    set_text(
        "#ofBuySell",
        &format!("{} / {}", fmt_qty(fp.buy_vol), fmt_qty(fp.sell_vol)),
    );

    if let Some(el) = by_id("ofCvd") {
        let sign = if frame.session_cvd > 0 { "+" } else { "" };
        el.set_text_content(Some(&format!("{sign}{}", fmt_qty(frame.session_cvd))));
        let _ = el.set_class_name(if frame.session_cvd > 0 {
            "up"
        } else if frame.session_cvd < 0 {
            "down"
        } else {
            "flat"
        });
    }

    if fp.levels.is_empty() {
        set_html("#ofFpList", r#"<div class="of-empty">Waiting for candle trades…</div>"#);
        return;
    }

    let mut html = String::with_capacity(fp.levels.len() * 120);
    for lvl in &fp.levels {
        let poc = if lvl.is_poc { " poc" } else { "" };
        let b_imb = if lvl.bid_imbalance { " imb" } else { "" };
        let a_imb = if lvl.ask_imbalance { " imb" } else { "" };
        html.push_str(&format!(
            r#"<div class="of-fp-row{poc}"><span class="bvol{b_imb}">{}</span><span class="px">{}</span><span class="avol{a_imb}">{}</span></div>"#,
            fmt_qty(lvl.bid_vol),
            nf(Some(lvl.price), precision),
            fmt_qty(lvl.ask_vol)
        ));
    }
    set_html("#ofFpList", &html);
}

fn render_tape(frame: &FrameDto, big_only: bool, precision: usize) {
    let rows: Vec<&TapeTradeDto> = frame
        .tape
        .iter()
        .filter(|t| !big_only || t.is_large_lot)
        .collect();

    if rows.is_empty() {
        let msg = if big_only && !frame.tape.is_empty() {
            "No institutional large lots in last 200 trades"
        } else {
            "Waiting for live trades…"
        };
        set_html("#ofTapeList", &format!(r#"<div class="of-empty">{msg}</div>"#));
        return;
    }

    let ist = FixedOffset::east_opt(19_800).unwrap();
    let mut html = String::with_capacity(rows.len() * 110);
    for trade in rows {
        let side = if trade.side == "buy" { "buy" } else { "sell" };
        let big_cls = if trade.is_large_lot { " big" } else { "" };
        let tag = if trade.is_large_lot {
            r#"<span class="of-big-tag">BIG</span>"#
        } else {
            ""
        };
        let tm = ist
            .timestamp_millis_opt(trade.ts_ms)
            .single()
            .map(|dt| dt.format("%H:%M:%S").to_string())
            .unwrap_or_else(|| "—".into());
        html.push_str(&format!(
            r#"<div class="of-trow {side}{big_cls}"><span class="tm">{tm}</span><span class="px">{}</span><span class="qt">{tag}{}</span></div>"#,
            nf(Some(trade.price), precision),
            fmt_qty(trade.qty)
        ));
    }
    set_html("#ofTapeList", &html);
}

fn fmt_qty(qty: i64) -> String {
    let abs = qty.unsigned_abs();
    let prefix = if qty < 0 { "-" } else { "" };
    if abs >= 10_000_000 {
        format!("{prefix}{:.2}Cr", abs as f64 / 10_000_000.0)
    } else if abs >= 100_000 {
        format!("{prefix}{:.2}L", abs as f64 / 100_000.0)
    } else if abs >= 10_000 {
        format!("{prefix}{:.1}K", abs as f64 / 1_000.0)
    } else {
        qty.to_string()
    }
}
