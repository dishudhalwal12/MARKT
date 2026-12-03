use js_sys::{Array, Function, Object, Reflect};
use serde::Serialize;
use serde_json::{json, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::Element;

use crate::util;

pub fn lwc() -> JsValue {
    Reflect::get(&util::window(), &JsValue::from_str("LightweightCharts")).unwrap_or(JsValue::UNDEFINED)
}

pub fn get(object: &JsValue, key: &str) -> JsValue {
    Reflect::get(object, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

pub fn set(object: &JsValue, key: &str, value: &JsValue) {
    let _ = Reflect::set(object, &JsValue::from_str(key), value);
}

pub fn call(object: &JsValue, method: &str, args: &[JsValue]) -> JsValue {
    let function = get(object, method);
    let Some(function) = function.dyn_ref::<Function>() else {
        return JsValue::UNDEFINED;
    };
    let array = Array::new();
    for arg in args {
        array.push(arg);
    }
    match function.apply(object, &array) {
        Ok(value) => value,
        Err(error) => {
            web_sys::console::warn_2(&JsValue::from_str(method), &error);
            JsValue::UNDEFINED
        }
    }
}

pub fn call0(object: &JsValue, method: &str) -> JsValue {
    call(object, method, &[])
}

pub fn call1(object: &JsValue, method: &str, a: &JsValue) -> JsValue {
    call(object, method, &[a.clone()])
}

pub fn call2(object: &JsValue, method: &str, a: &JsValue, b: &JsValue) -> JsValue {
    call(object, method, &[a.clone(), b.clone()])
}

pub fn call3(object: &JsValue, method: &str, a: &JsValue, b: &JsValue, c: &JsValue) -> JsValue {
    call(object, method, &[a.clone(), b.clone(), c.clone()])
}

pub fn to_js(value: &Value) -> JsValue {
    let serializer = serde_wasm_bindgen::Serializer::new()
        .serialize_maps_as_objects(true)
        .serialize_large_number_types_as_bigints(false);
    value.serialize(&serializer).unwrap_or(JsValue::UNDEFINED)
}

pub fn create_chart(container: &Element, options: &JsValue) -> JsValue {
    call2(&lwc(), "createChart", container.as_ref(), options)
}

pub fn series_definition(kind: &str) -> JsValue {
    let name = match kind {
        "hist" => "HistogramSeries",
        "line" => "LineSeries",
        "area" => "AreaSeries",
        "bar" => "BarSeries",
        _ => "CandlestickSeries",
    };
    get(&lwc(), name)
}

pub fn base_chart_options() -> JsValue {
    to_js(&json!({
        "autoSize": false,
        "layout": {
            "background": {"type": "solid", "color": "transparent"},
            "textColor": "rgba(245,245,247,.55)",
            "fontSize": 9.5,
            "fontFamily": "ui-monospace, SFMono-Regular, Menlo, monospace",
            "attributionLogo": false
        },
        "grid": {
            "vertLines": {"color": "rgba(245,245,247,.05)", "visible": false},
            "horzLines": {"color": "rgba(245,245,247,.05)", "visible": false}
        },
        "rightPriceScale": {
            "borderColor": "rgba(245,245,247,.14)",
            "scaleMargins": {"top": 0.08, "bottom": 0.22},
            "entireTextOnly": false
        },
        "timeScale": {
            "borderColor": "rgba(245,245,247,.14)",
            "timeVisible": true,
            "secondsVisible": false,
            "rightOffset": 4,
            "barSpacing": 5,
            "lockVisibleTimeRangeOnResize": true
        },
        "crosshair": {
            "mode": 0,
            "vertLine": {"color": "rgba(245,245,247,.32)", "width": 1, "style": 2, "labelBackgroundColor": "#1a1a1a"},
            "horLine": {"color": "rgba(245,245,247,.32)", "width": 1, "style": 2, "labelBackgroundColor": "#1a1a1a"}
        }
    }))
}

pub fn interaction_options(mobile: bool) -> JsValue {
    if mobile {
        to_js(&json!({
            "trackingMode": {"exitMode": 1},
            "handleScroll": {
                "horzTouchDrag": true,
                "vertTouchDrag": false,
                "mouseWheel": true,
                "pressedMouseMove": true
            },
            "handleScale": {
                "pinch": true,
                "mouseWheel": true,
                "axisPressedMouseMove": {"time": true, "price": false},
                "axisDoubleClickReset": {"time": true, "price": true}
            },
            "kineticScroll": {"touch": true, "mouse": false}
        }))
    } else {
        // LWC v5 defaults, applied only when crossing back from mobile.
        to_js(&json!({
            "trackingMode": {"exitMode": 1},
            "handleScroll": {
                "horzTouchDrag": true,
                "vertTouchDrag": true,
                "mouseWheel": true,
                "pressedMouseMove": true
            },
            "handleScale": {
                "pinch": true,
                "mouseWheel": true,
                "axisPressedMouseMove": {"time": true, "price": true},
                "axisDoubleClickReset": {"time": true, "price": true}
            },
            "kineticScroll": {"touch": true, "mouse": false}
        }))
    }
}

pub fn chart_options_with_formatter(formatter: &JsValue, mobile: bool) -> JsValue {
    let options = base_chart_options();
    let time_scale = get(&options, "timeScale");
    set(&time_scale, "tickMarkFormatter", formatter);
    if mobile {
        let price_scale = get(&options, "rightPriceScale");
        set(&price_scale, "visible", &JsValue::FALSE);
        let crosshair = get(&options, "crosshair");
        let hor_line = get(&crosshair, "horLine");
        set(&hor_line, "labelVisible", &JsValue::FALSE);
        let interaction = interaction_options(true);
        for key in ["trackingMode", "handleScroll", "handleScale", "kineticScroll"] {
            set(&options, key, &get(&interaction, key));
        }
    }
    options
}

pub fn apply_chart_mode(chart: &JsValue, mobile: bool) {
    let scale = price_scale(chart, "right");
    call1(
        &scale,
        "applyOptions",
        &to_js(&json!({"visible": !mobile})),
    );
    call1(
        chart,
        "applyOptions",
        &to_js(&json!({"crosshair": {"horLine": {"labelVisible": !mobile}}})),
    );
    call1(chart, "applyOptions", &interaction_options(mobile));
}

pub fn set_price_auto_scale(chart: &JsValue, enabled: bool) {
    let scale = price_scale(chart, "right");
    call1(
        &scale,
        "applyOptions",
        &to_js(&json!({"autoScale": enabled})),
    );
}

pub fn chart_time_scale(chart: &JsValue) -> JsValue {
    call0(chart, "timeScale")
}

pub fn apply_tick_formatter(chart: &JsValue, formatter: &JsValue) {
    let time_scale = chart_time_scale(chart);
    let options = Object::new();
    let _ = Reflect::set(&options, &JsValue::from_str("tickMarkFormatter"), formatter);
    call1(&time_scale, "applyOptions", &options.into());
}

pub fn add_series(chart: &JsValue, kind: &str, options: &JsValue, pane: Option<usize>) -> JsValue {
    let definition = series_definition(kind);
    match pane {
        Some(index) => call3(chart, "addSeries", &definition, options, &JsValue::from_f64(index as f64)),
        None => call2(chart, "addSeries", &definition, options),
    }
}

pub fn set_data(series: &JsValue, data: &JsValue) {
    call1(series, "setData", data);
}

pub fn set_markers(series: &JsValue, markers: &JsValue) {
    call1(series, "setMarkers", markers);
}

pub fn remove_series(chart: &JsValue, series: &JsValue) {
    call1(chart, "removeSeries", series);
}

pub fn create_price_line(series: &JsValue, options: &JsValue) -> JsValue {
    call1(series, "createPriceLine", options)
}

pub fn remove_price_line(series: &JsValue, line: &JsValue) {
    call1(series, "removePriceLine", line);
}

pub fn visible_range(chart: &JsValue) -> JsValue {
    call0(&chart_time_scale(chart), "getVisibleLogicalRange")
}

pub fn set_visible_range(chart: &JsValue, from: f64, to: f64) {
    let range = Object::new();
    let _ = Reflect::set(&range, &JsValue::from_str("from"), &JsValue::from_f64(from));
    let _ = Reflect::set(&range, &JsValue::from_str("to"), &JsValue::from_f64(to));
    call1(&chart_time_scale(chart), "setVisibleLogicalRange", &range.into());
}

pub fn fit_content(chart: &JsValue) {
    call0(&chart_time_scale(chart), "fitContent");
}

pub fn scroll_to_realtime(chart: &JsValue) {
    call0(&chart_time_scale(chart), "scrollToRealTime");
}

pub fn price_scale(chart: &JsValue, id: &str) -> JsValue {
    call1(chart, "priceScale", &JsValue::from_str(id))
}

pub fn price_to_coordinate(series: &JsValue, price: f64) -> Option<f64> {
    if !price.is_finite() {
        return None;
    }
    call1(series, "priceToCoordinate", &JsValue::from_f64(price))
        .as_f64()
        .filter(|value| value.is_finite())
}

pub fn coordinate_to_price(series: &JsValue, y: f64) -> Option<f64> {
    if !y.is_finite() {
        return None;
    }
    call1(series, "coordinateToPrice", &JsValue::from_f64(y))
        .as_f64()
        .filter(|value| value.is_finite())
}

pub fn set_crosshair_position(chart: &JsValue, price: f64, time: &JsValue, series: &JsValue) {
    if !price.is_finite() {
        return;
    }
    call3(
        chart,
        "setCrosshairPosition",
        &JsValue::from_f64(price),
        time,
        series,
    );
}

pub fn clear_crosshair_position(chart: &JsValue) {
    call0(chart, "clearCrosshairPosition");
}

pub fn pane_at(chart: &JsValue, index: usize) -> JsValue {
    let panes = call0(chart, "panes");
    let Some(array) = panes.dyn_ref::<Array>() else {
        return JsValue::UNDEFINED;
    };
    array.get(index as u32)
}

pub fn set_pane_height(chart: &JsValue, index: usize, height: f64) {
    let pane = pane_at(chart, index);
    if !pane.is_undefined() {
        call1(&pane, "setHeight", &JsValue::from_f64(height));
    }
}

pub fn resize_chart(chart: &JsValue, width: f64, height: f64) {
    if width <= 0.0 || height <= 0.0 {
        return;
    }
    call2(
        chart,
        "resize",
        &JsValue::from_f64(width.round()),
        &JsValue::from_f64(height.round()),
    );
}

pub fn remove_chart(chart: &JsValue) {
    call0(chart, "remove");
}

pub fn take_screenshot(chart: &JsValue) -> JsValue {
    call0(chart, "takeScreenshot")
}
