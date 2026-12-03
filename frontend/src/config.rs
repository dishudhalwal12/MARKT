//! One place for backend and stream origins.
//!
//! Web builds keep same-origin relative URLs. Packaged Tauri builds can bake a
//! remote backend in with `MARKT_API_BASE_URL=... npm run build:tauri-frontend`.
//! A runtime `window.__MARKT_CONFIG__ = { apiBase: "https://..." }` object and
//! the `markt.apiBase` localStorage key override the baked value, which makes
//! local debugging possible without rebuilding.

use js_sys::Reflect;
use wasm_bindgen::{JsCast, JsValue};

const STORAGE_KEY: &str = "markt.apiBase";
const BAKED: Option<&str> = option_env!("MARKT_API_BASE_URL");

fn clean(value: &str) -> String {
    value.trim().trim_end_matches('/').to_string()
}

fn runtime_base() -> Option<String> {
    let window = web_sys::window()?;
    let global = Reflect::get(&window, &JsValue::from_str("__MARKT_CONFIG__")).ok()?;
    if global.is_undefined() || global.is_null() {
        return None;
    }
    let value = Reflect::get(&global, &JsValue::from_str("apiBase")).ok()?;
    value.as_string().map(|text| clean(&text)).filter(|text| !text.is_empty())
}

fn stored_base() -> Option<String> {
    web_sys::window()?
        .local_storage()
        .ok()
        .flatten()?
        .get_item(STORAGE_KEY)
        .ok()
        .flatten()
        .map(|text| clean(&text))
        .filter(|text| !text.is_empty())
}

pub fn api_base() -> String {
    if let Some(base) = runtime_base() {
        return base;
    }
    if let Some(base) = stored_base() {
        return base;
    }
    BAKED
        .map(clean)
        .filter(|text| !text.is_empty())
        .unwrap_or_default()
}

pub fn api_url(path: &str) -> String {
    if path.starts_with("http://") || path.starts_with("https://") {
        return path.to_string();
    }
    let base = api_base();
    if base.is_empty() {
        return path.to_string();
    }
    if path.starts_with('/') {
        format!("{base}{path}")
    } else {
        format!("{base}/{path}")
    }
}

/// Kept explicit for future WebSocket feeds. The current MARKT realtime
/// transport is SSE, but keeping the conversion here prevents ad-hoc URL
/// assembly if a socket endpoint is added.
pub fn ws_url(path: &str) -> String {
    if path.starts_with("ws://") || path.starts_with("wss://") {
        return path.to_string();
    }
    let base = api_base();
    if base.is_empty() {
        let window = web_sys::window();
        let protocol = window
            .as_ref()
            .and_then(|window| window.location().protocol().ok())
            .unwrap_or_else(|| "http:".into());
        let host = window
            .as_ref()
            .and_then(|window| window.location().host().ok())
            .unwrap_or_default();
        let scheme = if protocol == "https:" { "wss" } else { "ws" };
        let suffix = if path.starts_with('/') { path.to_string() } else { format!("/{path}") };
        return format!("{scheme}://{host}{suffix}");
    }
    let socket = if base.starts_with("https://") {
        base.replacen("https://", "wss://", 1)
    } else if base.starts_with("http://") {
        base.replacen("http://", "ws://", 1)
    } else {
        base
    };
    if path.starts_with('/') {
        format!("{socket}{path}")
    } else {
        format!("{socket}/{path}")
    }
}

/// Lightweight haptic hook. Android WebView and most mobile browsers support
/// `navigator.vibrate`; iOS WebView is a safe no-op unless a native haptic
/// plugin is added to the Tauri shell.
pub fn haptic(pattern: &str) {
    let Some(window) = web_sys::window() else { return };
    let navigator = window.navigator();
    let vibrate = Reflect::get(navigator.as_ref(), &JsValue::from_str("vibrate")).ok();
    let Some(vibrate) = vibrate.and_then(|value| value.dyn_into::<js_sys::Function>().ok()) else {
        return;
    };
    let duration = match pattern {
        "success" => 18.0,
        "warning" => 32.0,
        _ => 10.0,
    };
    let _ = vibrate.call1(navigator.as_ref(), &JsValue::from_f64(duration));
}

pub fn is_mobile_viewport() -> bool {
    let Some(window) = web_sys::window() else { return false };
    let width = window
        .inner_width()
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0);
    let height = window
        .inner_height()
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0);
    width <= 768.0 || (width <= 1024.0 && height <= 500.0)
}
