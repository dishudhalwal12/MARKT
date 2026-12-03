mod chart_api;
mod charts;
mod config;
mod dashboard;
mod state;
mod trade;
mod util;

use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn boot() {
    console_error_panic_hook::set_once();
}

#[wasm_bindgen]
pub fn start() {
    let window = util::window();
    if window.navigator().user_agent().unwrap_or_default().contains("Android") {
        if let Some(root) = util::document().document_element() {
            let _ = root.class_list().add_1("android");
        }
    }
    let path = window
        .location()
        .pathname()
        .unwrap_or_else(|_| "/".into());
    if path.contains("dashboard") {
        dashboard::init();
    } else {
        charts::init();
    }
}
