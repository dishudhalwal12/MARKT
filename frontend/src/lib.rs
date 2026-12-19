mod chart_api;
mod charts;
mod dashboard;
mod ipo;
mod news;
mod orderflow;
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
    let path = util::window()
        .location()
        .pathname()
        .unwrap_or_else(|_| "/".into());
    if path.starts_with("/ipo") {
        ipo::init();
    } else if path.starts_with("/news") {
        news::init();
    } else if path.contains("dashboard") {
        dashboard::init();
    } else {
        charts::init();
    }
}
