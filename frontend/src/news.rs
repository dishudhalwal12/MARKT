use std::{cell::RefCell, rc::Rc};

use serde_json::Value;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::Element;

use crate::{state::Symbol, util::*};

#[derive(Default)]
struct NewsState {
    mode: String, // "all" | "mine"
    selected_stock: Option<Symbol>,
    search_gen: u64,
    search_rows: Vec<Symbol>,
}

pub fn init() {
    let state = Rc::new(RefCell::new(NewsState {
        mode: "all".into(),
        selected_stock: None,
        search_gen: 0,
        search_rows: Vec::new(),
    }));

    update_market_strip();
    set_interval(30_000, update_market_strip);
    load_ticker_strip();

    for btn in qsa("#newsTabs button") {
        let Some(mode) = dataset(&btn, "mode") else { continue };
        let st = state.clone();
        on_click(&btn, move |_| {
            {
                let mut s = st.borrow_mut();
                s.mode = mode.clone();
                s.selected_stock = None;
            }
            set_input_value("#newsSearch", "");
            hide("#newsClearStock");
            hide("#newsDrop");
            for b in qsa("#newsTabs button") {
                toggle_el_class(&b, "on", dataset(&b, "mode").as_deref() == Some(mode.as_str()));
            }
            load_news(st.clone());
        });
    }

    if let Some(btn) = by_id("newsRefresh") {
        let st = state.clone();
        on_click(&btn, move |_| load_news(st.clone()));
    }

    if let Some(btn) = by_id("newsClearStock") {
        let st = state.clone();
        on_click(&btn, move |_| {
            st.borrow_mut().selected_stock = None;
            set_input_value("#newsSearch", "");
            hide("#newsClearStock");
            load_news(st.clone());
        });
    }

    if let Some(input) = by_id("newsSearch") {
        let st = state.clone();
        on_input(&input, move |_| {
            let q = input_value("#newsSearch").trim().to_string();
            if q.is_empty() {
                hide("#newsDrop");
                return;
            }
            let gen = {
                let mut s = st.borrow_mut();
                s.search_gen += 1;
                s.search_gen
            };
            let st_async = st.clone();
            set_timeout(160, move || {
                if st_async.borrow().search_gen != gen {
                    return;
                }
                search_stocks(st_async, q, gen);
            });
        });
    }

    if let Some(drop) = by_id("newsDrop") {
        let st = state.clone();
        on_click(&drop, move |event| {
            let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) else { return };
            let Ok(Some(item)) = target.closest(".sym-item[data-i]") else { return };
            let Some(idx) = dataset(&item, "i").and_then(|v| v.parse::<usize>().ok()) else { return };
            let sym = st.borrow().search_rows.get(idx).cloned();
            if let Some(sym) = sym {
                st.borrow_mut().selected_stock = Some(sym.clone());
                set_input_value("#newsSearch", &sym.ticker);
                set_text("#newsClearStock", &format!("{} ×", sym.ticker));
                show("#newsClearStock");
                hide("#newsDrop");
                load_news(st.clone());
            }
        });
    }

    let st_doc = state.clone();
    on_click(&document(), move |event| {
        if let Some(target) = event.target().and_then(|t| t.dyn_into::<Element>().ok()) {
            if target.closest("#newsSearchWrap").ok().flatten().is_none() {
                hide("#newsDrop");
            }
        }
        let _ = &st_doc;
    });

    load_news(state.clone());
    set_interval(60_000, move || load_news(state.clone()));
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

fn search_stocks(state: Rc<RefCell<NewsState>>, query: String, gen: u64) {
    spawn_local(async move {
        let url = format!("/api/charts/search?q={}&cat=stocks", encode(&query));
        let Ok(val) = fetch_json(&url).await else { return };
        if state.borrow().search_gen != gen {
            return;
        }
        let rows: Vec<Symbol> = val
            .get("results")
            .and_then(Value::as_array)
            .map(|arr| {
                arr.iter()
                    .filter_map(|r| serde_json::from_value::<Symbol>(r.clone()).ok())
                    .filter(|s| s.id.contains("NSE_EQ|") || s.id.contains("BSE_EQ|"))
                    .take(12)
                    .collect()
            })
            .unwrap_or_default();
        let html = if rows.is_empty() {
            r#"<div class="sym-empty">No NSE/BSE stocks found</div>"#.into()
        } else {
            rows.iter()
                .enumerate()
                .map(|(i, s)| {
                    format!(
                        r#"<div class="sym-item" data-i="{i}"><span class="tk">{}</span><span class="nm">{}</span><span class="ex">{}</span></div>"#,
                        esc(&s.ticker),
                        esc(&s.name),
                        esc(&s.exchange)
                    )
                })
                .collect::<String>()
        };
        state.borrow_mut().search_rows = rows;
        set_html("#newsDrop", &html);
        show("#newsDrop");
    });
}

fn watchlist_keys() -> Vec<String> {
    let raw = storage_get("markt.mine")
        .or_else(|| storage_get("acb.mine"))
        .or_else(|| storage_get("me.mine"));
    let Some(raw) = raw else { return Vec::new() };
    let Ok(arr) = serde_json::from_str::<Vec<Value>>(&raw) else { return Vec::new() };
    let mut keys = Vec::new();
    for item in arr {
        let id = item
            .as_str()
            .map(str::to_string)
            .or_else(|| item.get("id").and_then(Value::as_str).map(str::to_string));
        if let Some(id) = id {
            let key = id.strip_prefix("upstox:").unwrap_or(&id).trim().to_string();
            if key.starts_with("NSE_EQ|") || key.starts_with("BSE_EQ|") {
                if !keys.contains(&key) {
                    keys.push(key);
                }
            }
        }
    }
    keys
}

fn set_status(live: bool, text: &str) {
    if let Some(dot) = by_id("newsDot") {
        let _ = dot.set_class_name(if live { "live" } else { "dead" });
    }
    set_text("#newsStatusTxt", text);
}

fn load_news(state: Rc<RefCell<NewsState>>) {
    let (mode, selected) = {
        let st = state.borrow();
        (st.mode.clone(), st.selected_stock.clone())
    };
    hide("#newsNotice");

    let (keys_param, include_defaults) = if let Some(sym) = selected {
        let key = sym.id.strip_prefix("upstox:").unwrap_or(&sym.id).to_string();
        (Some(vec![key]), false)
    } else if mode == "mine" {
        let mine = watchlist_keys();
        if mine.is_empty() {
            set_status(true, "empty");
            set_text("#newsCount", "0 articles");
            set_html(
                "#newsList",
                r#"<div class="term-empty mono">No NSE/BSE equities starred in My List yet. Star stocks on Live Charts or use the search box above.</div>"#,
            );
            return;
        }
        (Some(mine), false)
    } else {
        let mine = watchlist_keys();
        if mine.is_empty() {
            (None, true)
        } else {
            (Some(mine), true)
        }
    };

    set_status(false, "loading");
    spawn_local(async move {
        let mut url = String::from("/api/upstox/news?page_number=1&page_size=50");
        if include_defaults {
            url.push_str("&include_defaults=1");
        }
        if let Some(keys) = keys_param {
            url.push_str(&format!("&instrument_keys={}", encode(&keys.join(","))));
        }
        match fetch_json_allow_err(&url).await {
            Ok((true, data)) => {
                let articles = data.get("articles").and_then(Value::as_array).cloned().unwrap_or_default();
                set_status(true, "live");
                set_text("#newsCount", &format!("{} articles", articles.len()));
                set_text("#newsStamp", &format!("Updated {} IST", ist_clock()));
                render_articles(&articles);
            }
            Ok((false, err)) => {
                let msg = err
                    .get("message")
                    .or_else(|| err.get("error"))
                    .and_then(Value::as_str)
                    .unwrap_or("Unable to load Upstox news");
                set_status(false, "unavailable");
                set_text("#newsCount", "0 articles");
                if let Some(notice) = by_id("newsNotice") {
                    let _ = notice.set_class_name("term-status-msg err");
                    notice.set_text_content(Some(msg));
                }
                set_html("#newsList", r#"<div class="term-empty mono">No news available.</div>"#);
            }
            Err(err) => {
                set_status(false, "offline");
                if let Some(notice) = by_id("newsNotice") {
                    let _ = notice.set_class_name("term-status-msg err");
                    notice.set_text_content(Some(&err));
                }
                set_html("#newsList", r#"<div class="term-empty mono">Request failed.</div>"#);
            }
        }
    });
}

fn render_articles(articles: &[Value]) {
    if articles.is_empty() {
        set_html("#newsList", r#"<div class="term-empty mono">No news articles found for the selected instruments.</div>"#);
        return;
    }

    let now = now_ms();
    let mut html = String::with_capacity(articles.len() * 420);
    for art in articles {
        let heading = art.get("heading").and_then(Value::as_str).unwrap_or("");
        let summary = art.get("summary").and_then(Value::as_str).unwrap_or("");
        let link = art.get("article_link").and_then(Value::as_str).unwrap_or("#");
        let ts = art.get("published_time").and_then(Value::as_i64).unwrap_or(0);
        let thumb = art
            .get("thumbnail")
            .and_then(Value::as_str)
            .filter(|s| s.starts_with("http"));

        let ist_str = if ts > 0 { format!("{} IST", fmt_datetime(ts)) } else { "—".into() };
        let rel = if ts > 0 { rel_age(now, ts) } else { String::new() };

        let mut badges = String::new();
        if let (Some(keys), Some(tickers)) = (
            art.get("instrument_keys").and_then(Value::as_array),
            art.get("tickers").and_then(Value::as_array),
        ) {
            for (k, t) in keys.iter().zip(tickers.iter()).take(4) {
                if let (Some(key), Some(tk)) = (k.as_str(), t.as_str()) {
                    let sym_id = format!("upstox:{key}");
                    badges.push_str(&format!(
                        r#"<a class="news-tk mono" href="/?symbol={}&ticker={}" title="Open {} chart">{}</a>"#,
                        encode(&sym_id),
                        encode(tk),
                        esc(tk),
                        esc(tk)
                    ));
                }
            }
        }

        let img_html = thumb
            .map(|src| {
                format!(
                    r#"<img class="news-thumb" src="{}" alt="" loading="lazy" onerror="this.style.display='none'">"#,
                    esc(src)
                )
            })
            .unwrap_or_default();

        html.push_str(&format!(
            r#"<article class="news-row">
  <div class="news-main">
    <div class="news-meta"><span class="mono">{}{}</span>{badges}</div>
    <a class="news-head" href="{}" target="_blank" rel="noopener">{}</a>
    <div class="news-sum">{}</div>
  </div>
  {img_html}
</article>"#,
            esc(&ist_str),
            if rel.is_empty() { String::new() } else { format!(" · {rel}") },
            esc(link),
            esc(heading),
            esc(summary)
        ));
    }
    set_html("#newsList", &html);
}

fn rel_age(now_ms: i64, ts_ms: i64) -> String {
    let diff = ((now_ms - ts_ms) / 1000).max(0);
    if diff < 60 {
        format!("{diff}s ago")
    } else if diff < 3600 {
        format!("{}m ago", diff / 60)
    } else if diff < 86_400 {
        format!("{}h ago", diff / 3600)
    } else {
        format!("{}d ago", diff / 86_400)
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
