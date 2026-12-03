use js_sys::Function;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Document, Element, Event, EventTarget, HtmlElement, HtmlInputElement, Window};

pub fn window() -> Window {
    web_sys::window().expect("no window")
}

pub fn document() -> Document {
    window().document().expect("no document")
}

pub fn qs(selector: &str) -> Option<Element> {
    document().query_selector(selector).ok().flatten()
}

pub fn qs_html(selector: &str) -> Option<HtmlElement> {
    qs(selector)?.dyn_into::<HtmlElement>().ok()
}

pub fn qsa(selector: &str) -> Vec<Element> {
    let Ok(list) = document().query_selector_all(selector) else {
        return Vec::new();
    };
    (0..list.length())
        .filter_map(|i| list.item(i))
        .filter_map(|node| node.dyn_into::<Element>().ok())
        .collect()
}

pub fn by_id(id: &str) -> Option<HtmlElement> {
    document().get_element_by_id(id)?.dyn_into::<HtmlElement>().ok()
}

pub fn set_text(selector: &str, text: &str) {
    if let Some(el) = qs(selector) {
        el.set_text_content(Some(text));
    }
}

pub fn set_html(selector: &str, html: &str) {
    if let Some(el) = qs(selector) {
        el.set_inner_html(html);
    }
}

pub fn add_class(selector: &str, class: &str) {
    if let Some(el) = qs(selector) {
        let _ = el.class_list().add_1(class);
    }
}

pub fn remove_class(selector: &str, class: &str) {
    if let Some(el) = qs(selector) {
        let _ = el.class_list().remove_1(class);
    }
}

pub fn toggle_class(selector: &str, class: &str, on: bool) {
    if let Some(el) = qs(selector) {
        let _ = el.class_list().toggle_with_force(class, on);
    }
}

pub fn toggle_el_class(el: &Element, class: &str, on: bool) {
    let _ = el.class_list().toggle_with_force(class, on);
}

pub fn on<T>(target: &EventTarget, event: &str, mut handler: impl FnMut(T) + 'static)
where
    T: JsCast + 'static,
{
    let cb = Closure::wrap(Box::new(move |raw: Event| {
        if let Ok(event) = raw.dyn_into::<T>() {
            handler(event);
        }
    }) as Box<dyn FnMut(Event)>);
    let _ = target.add_event_listener_with_callback(event, cb.as_ref().unchecked_ref());
    cb.forget();
}

pub fn on_click(target: &EventTarget, handler: impl FnMut(web_sys::MouseEvent) + 'static) {
    on(target, "click", handler);
}

pub fn on_pointerdown(target: &EventTarget, handler: impl FnMut(web_sys::PointerEvent) + 'static) {
    on(target, "pointerdown", handler);
}

pub fn on_input(target: &EventTarget, handler: impl FnMut(web_sys::Event) + 'static) {
    on(target, "input", handler);
}

pub fn on_keydown(target: &EventTarget, handler: impl FnMut(web_sys::KeyboardEvent) + 'static) {
    on(target, "keydown", handler);
}

pub fn on_window_keydown(handler: impl FnMut(web_sys::KeyboardEvent) + 'static) {
    on(&window(), "keydown", handler);
}

pub fn input_value(selector: &str) -> String {
    qs(selector)
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
        .map(|el| el.value())
        .unwrap_or_default()
}

pub fn set_input_value(selector: &str, value: &str) {
    if let Some(el) = qs(selector).and_then(|el| el.dyn_into::<HtmlInputElement>().ok()) {
        el.set_value(value);
    }
}

pub fn select_value(selector: &str) -> Option<String> {
    qs(selector)
        .and_then(|el| el.dyn_into::<web_sys::HtmlSelectElement>().ok())
        .map(|el| el.value())
}

pub fn set_select_value(selector: &str, value: &str) {
    if let Some(el) = qs(selector).and_then(|el| el.dyn_into::<web_sys::HtmlSelectElement>().ok()) {
        el.set_value(value);
    }
}

pub fn focus_input(selector: &str) {
    if let Some(el) = qs(selector).and_then(|el| el.dyn_into::<HtmlInputElement>().ok()) {
        let _ = el.focus();
        el.select();
    }
}

pub fn input_focused() -> bool {
    document()
        .active_element()
        .map(|el| el.tag_name() == "INPUT")
        .unwrap_or(false)
}

pub fn encode(value: &str) -> String {
    js_sys::encode_uri_component(value).as_string().unwrap_or_default()
}

pub fn now_ms() -> i64 {
    js_sys::Date::now() as i64
}

pub fn nf(value: Option<f64>, digits: usize) -> String {
    match value {
        Some(v) if v.is_finite() => format_number(v, digits),
        _ => "—".into(),
    }
}

pub fn nf_val(value: f64, digits: usize) -> String {
    if value.is_finite() {
        format_number(value, digits)
    } else {
        "—".into()
    }
}

fn format_number(value: f64, digits: usize) -> String {
    let negative = value < 0.0;
    let text = format!("{:.*}", digits, value.abs());
    let (integer, fraction) = text.split_once('.').unwrap_or((text.as_str(), ""));
    let digits_vec: Vec<char> = integer.chars().collect();
    let mut grouped = String::new();
    for (index, digit) in digits_vec.iter().enumerate() {
        let remaining = digits_vec.len() - index;
        if index > 0 && (remaining == 3 || (remaining > 3 && (remaining - 3) % 2 == 0)) {
            grouped.push(',');
        }
        grouped.push(*digit);
    }
    if digits > 0 {
        grouped.push('.');
        grouped.push_str(fraction);
    }
    if negative {
        format!("-{grouped}")
    } else {
        grouped
    }
}

pub fn signed(value: Option<f64>, digits: usize) -> String {
    match value {
        Some(v) if v.is_finite() => {
            let prefix = if v > 0.0 { "+" } else { "" };
            format!("{prefix}{}", format_number(v, digits))
        }
        _ => "—".into(),
    }
}

pub fn cls(value: Option<f64>) -> &'static str {
    match value {
        Some(v) if v > 0.0 => "up",
        Some(v) if v < 0.0 => "down",
        _ => "flat",
    }
}

pub fn money(value: Option<f64>) -> String {
    match value {
        Some(v) if v.is_finite() => format!("₹{}", format_number(v, 2)),
        _ => "—".into(),
    }
}

pub fn esc(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&#39;")
}

fn ist(ts: i64) -> chrono::DateTime<chrono::FixedOffset> {
    use chrono::FixedOffset;
    let offset = FixedOffset::east_opt(19_800).expect("IST offset");
    chrono::DateTime::from_timestamp_millis(ts)
        .unwrap_or_else(|| chrono::DateTime::from_timestamp(0, 0).unwrap())
        .with_timezone(&offset)
}

pub fn fmt_time(ts: i64) -> String {
    ist(ts).format("%H:%M").to_string()
}

pub fn fmt_time_sec(ts: i64, seconds: bool) -> String {
    if seconds {
        ist(ts).format("%H:%M:%S").to_string()
    } else {
        ist(ts).format("%H:%M").to_string()
    }
}

pub fn fmt_date(ts: i64) -> String {
    ist(ts).format("%d %b").to_string()
}

pub fn fmt_datetime(ts: i64) -> String {
    ist(ts).format("%d %b, %H:%M").to_string()
}

pub fn fmt_year(ts: i64) -> String {
    ist(ts).format("%Y").to_string()
}

pub fn ist_clock() -> String {
    ist(now_ms()).format("%H:%M").to_string()
}

pub fn market_state() -> (&'static str, &'static str) {
    use chrono::{Datelike, Timelike, Weekday};
    let date = ist(now_ms());
    let minutes = date.hour() * 60 + date.minute();
    if matches!(date.weekday(), Weekday::Sat | Weekday::Sun) {
        return ("closed", "Closed");
    }
    if minutes < 540 {
        return ("closed", "Pre-market");
    }
    if minutes < 555 {
        return ("pre", "Pre-open");
    }
    if minutes < 915 {
        return ("open", "Market open");
    }
    if minutes < 940 {
        return ("open", "Closing");
    }
    ("closed", "Closed")
}

pub fn storage_get(key: &str) -> Option<String> {
    window()
        .local_storage()
        .ok()
        .flatten()
        .and_then(|storage| storage.get_item(key).ok().flatten())
}

pub fn storage_set(key: &str, value: &str) {
    if let Ok(Some(storage)) = window().local_storage() {
        let _ = storage.set_item(key, value);
    }
}

pub async fn fetch_json(url: &str) -> Result<serde_json::Value, String> {
    let resolved = crate::config::api_url(url);
    let response = gloo_net::http::Request::get(&resolved)
        .header("accept", "application/json")
        .send()
        .await
        .map_err(|error| error.to_string())?;
    if !response.ok() {
        return Err(format!("{} {}", response.status(), resolved));
    }
    response
        .json::<serde_json::Value>()
        .await
        .map_err(|error| error.to_string())
}

pub fn set_timeout<F: FnOnce() + 'static>(ms: u32, callback: F) {
    let timeout = gloo_timers::callback::Timeout::new(ms, callback);
    timeout.forget();
}

pub fn set_interval<F: FnMut() + 'static>(ms: u32, mut callback: F) {
    let interval = gloo_timers::callback::Interval::new(ms, move || callback());
    interval.forget();
}

pub fn request_animation_frame<F: FnOnce() + 'static>(callback: F) {
    let closure = Closure::once(Box::new(callback) as Box<dyn FnOnce()>);
    let _ = window().request_animation_frame(closure.as_ref().unchecked_ref::<Function>());
    closure.forget();
}

pub fn set_style(selector: &str, property: &str, value: &str) {
    if let Some(el) = qs(selector).and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        let _ = el.style().set_property(property, value);
    }
}

pub fn set_el_style(el: &HtmlElement, property: &str, value: &str) {
    let _ = el.style().set_property(property, value);
}

pub fn hide(selector: &str) {
    add_class(selector, "hidden");
}

pub fn show(selector: &str) {
    remove_class(selector, "hidden");
}

pub fn is_hidden(selector: &str) -> bool {
    qs(selector)
        .map(|el| el.class_list().contains("hidden"))
        .unwrap_or(true)
}

pub fn closest(target: &JsValue, selector: &str) -> bool {
    target
        .dyn_ref::<Element>()
        .and_then(|el| el.closest(selector).ok().flatten())
        .is_some()
}

pub fn target_element(event: &Event) -> Option<Element> {
    event.target()?.dyn_into::<Element>().ok()
}

pub fn attr(el: &Element, name: &str) -> Option<String> {
    el.get_attribute(name)
}

pub fn dataset(el: &Element, name: &str) -> Option<String> {
    el.get_attribute(&format!("data-{name}"))
}
