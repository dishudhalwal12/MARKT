use std::{cell::RefCell, rc::Rc};

use serde_json::Value;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::Element;

use crate::util::*;

#[derive(Default)]
struct IpoState {
    status: String,
    issue_type: String,
    selected_id: Option<String>,
    items: Vec<Value>,
    loading: bool,
}

pub fn init() {
    let state = Rc::new(RefCell::new(IpoState {
        status: "open".into(),
        issue_type: String::new(),
        selected_id: None,
        items: Vec::new(),
        loading: false,
    }));

    update_market_strip();
    set_interval(30_000, update_market_strip);
    load_ticker_strip();

    for btn in qsa("#ipoTabs button") {
        let Some(status) = dataset(&btn, "status") else { continue };
        let st = state.clone();
        on_click(&btn, move |_| {
            st.borrow_mut().status = status.clone();
            st.borrow_mut().selected_id = None;
            hide("#ipoDrawer");
            for b in qsa("#ipoTabs button") {
                toggle_el_class(&b, "on", dataset(&b, "status").as_deref() == Some(status.as_str()));
            }
            load_ipos(st.clone());
        });
    }

    for btn in qsa("#ipoSegs button") {
        let Some(seg) = dataset(&btn, "seg") else { continue };
        let st = state.clone();
        on_click(&btn, move |_| {
            st.borrow_mut().issue_type = seg.clone();
            st.borrow_mut().selected_id = None;
            hide("#ipoDrawer");
            for b in qsa("#ipoSegs button") {
                toggle_el_class(&b, "on", dataset(&b, "seg").as_deref() == Some(seg.as_str()));
            }
            load_ipos(st.clone());
        });
    }

    if let Some(btn) = by_id("ipoRefresh") {
        let st = state.clone();
        on_click(&btn, move |_| load_ipos(st.clone()));
    }

    if let Some(btn) = by_id("drawerClose") {
        let st = state.clone();
        on_click(&btn, move |_| {
            st.borrow_mut().selected_id = None;
            hide("#ipoDrawer");
            highlight_selected(&st);
        });
    }

    if let Some(tbody) = by_id("ipoRows") {
        let st = state.clone();
        on_click(&tbody, move |event| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else { return };
            let Ok(Some(row)) = target.closest("tr[data-id]") else { return };
            let Some(id) = dataset(&row, "id") else { return };
            open_detail(st.clone(), id);
        });
    }

    load_ipos(state);
}

fn update_market_strip() {
    let (cls_name, label) = market_state();
    if let Some(dot) = by_id("mkt-dot") {
        let _ = dot.set_class_name(&format!("dot {cls_name}"));
    }
    set_text("#mkt-status", label);
    set_text("#mkt-time", &format!("{} IST", ist_clock()));
}

fn load_ticker_strip() {
    spawn_local(async move {
        let Ok(val) = fetch_json("/api/markets").await else { return };
        let Some(rows) = val.get("markets").and_then(Value::as_array) else { return };
        let mut items = String::new();
        for row in rows.iter().take(10) {
            let name = row.get("name").and_then(Value::as_str).unwrap_or("");
            let px = row.get("price").and_then(Value::as_f64);
            let chg = row.get("change").and_then(Value::as_f64);
            let pct = row.get("changePercent").or_else(|| row.get("changePct")).and_then(Value::as_f64);
            items.push_str(&format!(
                r#"<div class="titem"><span class="tn">{}</span><span class="tp">{}</span><span class="tc {}">{} ({}%)</span></div>"#,
                esc(name),
                nf(px, 2),
                cls(chg),
                signed(chg, 2),
                signed(pct, 2)
            ));
        }
        set_html(
            "#tickerTrack",
            &format!(r#"<div class="ticker-group">{items}</div><div class="ticker-group" aria-hidden="true">{items}</div>"#),
        );
    });
}

fn set_status(live: bool, text: &str) {
    if let Some(dot) = by_id("ipoDot") {
        let _ = dot.set_class_name(if live { "live" } else { "dead" });
    }
    set_text("#ipoStatusTxt", text);
}

fn load_ipos(state: Rc<RefCell<IpoState>>) {
    let (status, issue_type) = {
        let mut st = state.borrow_mut();
        st.loading = true;
        (st.status.clone(), st.issue_type.clone())
    };
    set_status(false, "loading");
    set_html("#ipoRows", r#"<tr><td colspan="8" class="term-empty mono">Loading Upstox IPOs…</td></tr>"#);
    hide("#ipoNotice");

    spawn_local(async move {
        let mut url = format!("/api/upstox/ipos?status={}&page_number=1&records=30", encode(&status));
        if !issue_type.is_empty() {
            url.push_str(&format!("&issue_type={}", encode(&issue_type)));
        }
        let val = fetch_json_allow_err(&url).await;
        state.borrow_mut().loading = false;

        match val {
            Ok((true, data)) => {
                let rows = data.get("data").and_then(Value::as_array).cloned().unwrap_or_default();
                let count = rows.len();
                state.borrow_mut().items = rows;
                set_status(true, "live");
                set_text("#ipoCount", &format!("{count} issues"));
                set_text("#ipoStamp", &format!("Updated {} IST", ist_clock()));
                render_table(&state);
            }
            Ok((false, err)) => {
                let msg = err
                    .get("message")
                    .or_else(|| err.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("Unable to load Upstox IPOs");
                set_status(false, "unavailable");
                set_text("#ipoCount", "0 issues");
                if let Some(notice) = by_id("ipoNotice") {
                    let _ = notice.set_class_name("term-status-msg err");
                    notice.set_text_content(Some(msg));
                }
                set_html("#ipoRows", r#"<tr><td colspan="8" class="term-empty mono">No IPO data available.</td></tr>"#);
            }
            Err(err) => {
                set_status(false, "offline");
                if let Some(notice) = by_id("ipoNotice") {
                    let _ = notice.set_class_name("term-status-msg err");
                    notice.set_text_content(Some(&err));
                }
                set_html("#ipoRows", r#"<tr><td colspan="8" class="term-empty mono">Request failed.</td></tr>"#);
            }
        }
    });
}

fn render_table(state: &Rc<RefCell<IpoState>>) {
    let st = state.borrow();
    if st.items.is_empty() {
        set_html("#ipoRows", r#"<tr><td colspan="8" class="term-empty mono">No IPOs found for this filter.</td></tr>"#);
        return;
    }

    let mut html = String::with_capacity(st.items.len() * 320);
    for item in &st.items {
        let id = item.get("id").and_then(Value::as_str).unwrap_or("");
        let name = item.get("name").and_then(Value::as_str).unwrap_or("—");
        let symbol = item.get("symbol").and_then(Value::as_str).unwrap_or("—");
        let seg_raw = item.get("issue_type").and_then(Value::as_str).unwrap_or("");
        let seg = if seg_raw.eq_ignore_ascii_case("sme") { "SME" } else { "Mainboard" };
        let min_p = item.get("minimum_price").and_then(Value::as_f64);
        let max_p = item.get("maximum_price").and_then(Value::as_f64);
        let band = fmt_band(min_p, max_p);

        let lot = item.get("lot_size").and_then(Value::as_i64);
        let min_inv = item.get("min_investment").and_then(Value::as_f64);
        let lot_text = match (lot, min_inv) {
            (Some(l), Some(inv)) => format!("{l} sh · {}", money(Some(inv))),
            (Some(l), None) => format!("{l} sh"),
            _ => "—".into(),
        };

        let start = item.get("bidding_start_date").and_then(Value::as_str).unwrap_or("—");
        let end = item.get("bidding_end_date").and_then(Value::as_str).unwrap_or("—");
        let dates = format!("{start} → {end}");

        let sub = item
            .get("total_subscription")
            .and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_f64().map(|n| format!("{n:.2}"))))
            .map(|s| format!("{s}x"))
            .unwrap_or_else(|| "—".into());

        let status = item.get("status").and_then(Value::as_str).unwrap_or("—");
        let tag_cls = if status.eq_ignore_ascii_case("open") { "term-tag open" } else { "term-tag" };

        let list_px = item.get("listing_price").and_then(Value::as_f64);
        let gain_pct = item.get("listing_gain_pct").and_then(Value::as_f64);
        let listing_html = match (list_px, gain_pct) {
            (Some(px), Some(g)) => format!(
                r#"<span>{}</span> <span class="{}">({}%)</span>"#,
                money(Some(px)),
                cls(Some(g)),
                signed(Some(g), 2)
            ),
            (Some(px), None) => money(Some(px)),
            _ => "—".into(),
        };

        let sel_cls = if st.selected_id.as_deref() == Some(id) { " class=\"sel\"" } else { "" };
        html.push_str(&format!(
            r#"<tr data-id="{}"{sel_cls}>
  <td><div class="ipo-co">{}</div><div class="ipo-sym mono">{}</div></td>
  <td><span class="term-tag">{}</span></td>
  <td class="num mono">{}</td>
  <td class="num mono">{}</td>
  <td class="mono">{}</td>
  <td class="num mono">{}</td>
  <td><span class="{tag_cls}">{}</span></td>
  <td class="num mono">{}</td>
</tr>"#,
            esc(id),
            esc(name),
            esc(symbol),
            seg,
            esc(&band),
            esc(&lot_text),
            esc(&dates),
            esc(&sub),
            esc(status),
            listing_html
        ));
    }
    set_html("#ipoRows", &html);
}

fn highlight_selected(state: &Rc<RefCell<IpoState>>) {
    let sel = state.borrow().selected_id.clone();
    for tr in qsa("#ipoRows tr[data-id]") {
        toggle_el_class(&tr, "sel", dataset(&tr, "id") == sel);
    }
}

fn open_detail(state: Rc<RefCell<IpoState>>, id: String) {
    state.borrow_mut().selected_id = Some(id.clone());
    highlight_selected(&state);
    show("#ipoDrawer");
    set_text("#drawerTitle", "Loading…");
    set_text("#drawerSub", &id);
    set_html("#drawerBody", r#"<div class="term-empty mono">Loading IPO details…</div>"#);

    spawn_local(async move {
        let url = format!("/api/upstox/ipos/{}", encode(&id));
        match fetch_json_allow_err(&url).await {
            Ok((true, resp)) => {
                let Some(d) = resp.get("data") else {
                    set_html("#drawerBody", r#"<div class="term-empty mono">No detail payload.</div>"#);
                    return;
                };
                if state.borrow().selected_id.as_deref() != Some(id.as_str()) {
                    return;
                }
                render_drawer(d);
            }
            Ok((false, err)) => {
                let msg = err.get("message").and_then(Value::as_str).unwrap_or("Failed to load detail");
                set_html("#drawerBody", &format!(r#"<div class="term-empty mono">{}</div>"#, esc(msg)));
            }
            Err(err) => {
                set_html("#drawerBody", &format!(r#"<div class="term-empty mono">{}</div>"#, esc(&err)));
            }
        }
    });
}

fn render_drawer(d: &Value) {
    let name = d.get("name").and_then(Value::as_str).unwrap_or("—");
    let symbol = d.get("symbol").and_then(Value::as_str).unwrap_or("—");
    let isin = d.get("isin").and_then(Value::as_str).unwrap_or("—");
    let ex = d.get("listing_exchange").and_then(Value::as_str).unwrap_or("NSE/BSE");
    set_text("#drawerTitle", name);
    set_text("#drawerSub", &format!("{symbol} · {isin} · {ex}"));

    let band = fmt_band(
        d.get("minimum_price").and_then(Value::as_f64),
        d.get("maximum_price").and_then(Value::as_f64),
    );
    let lot = d.get("lot_size").and_then(Value::as_i64);
    let min_qty = d.get("minimum_quantity").and_then(Value::as_i64);
    let max_p = d.get("maximum_price").and_then(Value::as_f64);
    let lot_val = match (lot, max_p) {
        (Some(l), Some(p)) => format!("{l} sh · {}", money(Some(l as f64 * p))),
        (Some(l), None) => format!("{l} sh"),
        _ => "—".into(),
    };
    let size = d.get("issue_size").and_then(Value::as_f64).map(|s| format!("₹{s:.2} Cr")).unwrap_or_else(|| "—".into());
    let sub = d.get("total_subscription").and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_f64().map(|n| format!("{n:.2}")))).map(|s| format!("{s}x")).unwrap_or_else(|| "—".into());
    let cutoff = money(d.get("cut_off_price").and_then(Value::as_f64));
    let face = money(d.get("face_value").and_then(Value::as_f64));
    let listing = money(d.get("listing_price").and_then(Value::as_f64));

    let mut html = format!(
        r#"<div class="drawer-kpis">
  <div class="drawer-kpi"><span>Price Band</span><b>{}</b></div>
  <div class="drawer-kpi"><span>Lot &amp; Min Inv.</span><b>{}</b></div>
  <div class="drawer-kpi"><span>Issue Size</span><b>{}</b></div>
  <div class="drawer-kpi"><span>Total Sub.</span><b>{}</b></div>
  <div class="drawer-kpi"><span>Cut-off / FV</span><b>{} / {}</b></div>
  <div class="drawer-kpi"><span>Listing Price</span><b>{}</b></div>
</div>"#,
        esc(&band),
        esc(&lot_val),
        esc(&size),
        esc(&sub),
        esc(&cutoff),
        esc(&face),
        esc(&listing)
    );

    if let Some(mq) = min_qty {
        html.push_str(&format!(
            r#"<div class="drawer-sec"><h3>Lot Details</h3>
  <div class="drawer-kv"><span>Lot Size</span><b>{}</b></div>
  <div class="drawer-kv"><span>Minimum Quantity</span><b>{}</b></div>
  <div class="drawer-kv"><span>Daily Bid Window</span><b>{} – {}</b></div>
</div>"#,
            lot.map(|v| v.to_string()).unwrap_or_else(|| "—".into()),
            mq,
            esc(d.get("daily_start_time").and_then(Value::as_str).unwrap_or("10:00:00")),
            esc(d.get("daily_end_time").and_then(Value::as_str).unwrap_or("17:00:00")),
        ));
    }

    if let Some(tl) = d.get("timeline").and_then(Value::as_object) {
        let mut rows = String::new();
        for (k, label) in [
            ("pre_apply_start_date", "Pre-Apply Start"),
            ("application_start_date", "Issue Open"),
            ("application_end_date", "Issue Close"),
            ("allotment_start_date", "Allotment Start"),
            ("allotment_date", "Allotment Final"),
            ("refund_initiation_date", "Refund Initiation"),
            ("listing_date", "Listing Date"),
            ("mandate_end_date", "Mandate End"),
        ] {
            if let Some(val) = tl.get(k).and_then(Value::as_str) {
                rows.push_str(&format!(r#"<div class="drawer-kv"><span>{label}</span><b>{}</b></div>"#, esc(val)));
            }
        }
        if !rows.is_empty() {
            html.push_str(&format!(r#"<div class="drawer-sec"><h3>Schedule Timeline</h3>{rows}</div>"#));
        }
    }

    if let Some(investors) = d.get("investors").and_then(Value::as_array) {
        if !investors.is_empty() {
            let mut rows = String::new();
            for inv in investors {
                let cat = inv.get("category").and_then(Value::as_str).unwrap_or("Category");
                let sub_x = inv
                    .get("subscription")
                    .or_else(|| inv.get("times"))
                    .and_then(|v| v.as_str().map(str::to_string).or_else(|| v.as_f64().map(|n| format!("{n:.2}x"))))
                    .or_else(|| inv.get("description").and_then(Value::as_str).map(str::to_string))
                    .unwrap_or_else(|| "Eligible".into());
                rows.push_str(&format!(r#"<div class="drawer-kv"><span>{}</span><b>{}</b></div>"#, esc(cat), esc(&sub_x)));
            }
            html.push_str(&format!(r#"<div class="drawer-sec"><h3>Investor Categories &amp; Sub.</h3>{rows}</div>"#));
        }
    }

    if let Some(reg) = d.get("registrar_info").and_then(Value::as_object) {
        let rname = reg.get("name").and_then(Value::as_str).unwrap_or("—");
        let remail = reg.get("email").and_then(Value::as_str).unwrap_or("—");
        let rphone = reg.get("contact_number").and_then(Value::as_str).unwrap_or("—");
        let rweb = reg.get("website").and_then(Value::as_str).unwrap_or("");
        html.push_str(&format!(
            r#"<div class="drawer-sec"><h3>Registrar</h3>
  <div class="drawer-kv"><span>Entity</span><b>{}</b></div>
  <div class="drawer-kv"><span>Email</span><b>{}</b></div>
  <div class="drawer-kv"><span>Contact</span><b>{}</b></div>
</div>"#,
            esc(rname),
            esc(remail),
            esc(rphone),
        ));
        let mut links = String::new();
        if !rweb.is_empty() {
            links.push_str(&format!(r#"<a class="drawer-link" href="{}" target="_blank" rel="noopener">Registrar Portal</a>"#, esc(rweb)));
        }
        if let Some(rhp) = d.get("rhp_url").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            links.push_str(&format!(r#"<a class="drawer-link" href="{}" target="_blank" rel="noopener">RHP</a>"#, esc(rhp)));
        }
        if let Some(drhp) = d.get("drhp_url").and_then(Value::as_str).filter(|s| !s.is_empty()) {
            links.push_str(&format!(r#"<a class="drawer-link" href="{}" target="_blank" rel="noopener">DRHP</a>"#, esc(drhp)));
        }
        if !links.is_empty() {
            html.push_str(&format!(r#"<div class="drawer-links">{links}</div>"#));
        }
    }

    set_html("#drawerBody", &html);
}

fn fmt_band(min_p: Option<f64>, max_p: Option<f64>) -> String {
    match (min_p, max_p) {
        (Some(a), Some(b)) if (a - b).abs() < 1e-6 => format!("₹{a:.0}"),
        (Some(a), Some(b)) => format!("₹{a:.0} – ₹{b:.0}"),
        (None, Some(b)) => format!("₹{b:.0}"),
        _ => "—".into(),
    }
}

async fn fetch_json_allow_err(url: &str) -> Result<(bool, Value), String> {
    let response = gloo_net::http::Request::get(url)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|e| e.to_string())?;
    let ok = response.ok();
    let val = response.json::<Value>().await.unwrap_or_else(|_| serde_json::json!({}));
    Ok((ok, val))
}
