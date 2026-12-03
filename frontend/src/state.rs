use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    rc::Rc,
};

use serde::{Deserialize, Serialize};
use wasm_bindgen::{prelude::Closure, JsValue};
use web_sys::{HtmlCanvasElement, HtmlElement};

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Symbol {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub ticker: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub exchange: String,
    #[serde(rename = "pricePrecision", default = "default_precision")]
    pub price_precision: usize,
    #[serde(rename = "delayMin", default)]
    pub delay_min: i64,
    #[serde(default)]
    pub source: String,
}

fn default_precision() -> usize {
    2
}

impl Symbol {
    pub fn new(id: &str, ticker: &str, name: &str, exchange: &str) -> Self {
        Self {
            id: id.into(),
            ticker: ticker.into(),
            name: name.into(),
            exchange: exchange.into(),
            price_precision: 2,
            delay_min: 0,
            source: "upstox".into(),
        }
    }

    pub fn key(&self) -> String {
        self.id
            .split('|')
            .last()
            .unwrap_or(&self.id)
            .to_string()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Quote {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: Option<String>,
    #[serde(default)]
    pub price: f64,
    #[serde(default)]
    pub change: f64,
    #[serde(rename = "changePct", alias = "changePercent", default)]
    pub change_pct: f64,
    #[serde(default)]
    pub high: f64,
    #[serde(default)]
    pub low: f64,
    #[serde(rename = "prevClose", default)]
    pub prev_close: f64,
    #[serde(default)]
    pub at: Option<i64>,
}

#[derive(Clone, Debug)]
pub struct Tick {
    pub t: i64,
    pub p: f64,
}

#[derive(Clone, Debug)]
pub struct IvSpec {
    pub label: String,
    pub n: i64,
    pub unit: char,
    pub sec: i64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Bar {
    #[serde(default)]
    pub time: i64,
    #[serde(default)]
    pub open: f64,
    #[serde(default)]
    pub high: f64,
    #[serde(default)]
    pub low: f64,
    #[serde(default)]
    pub close: f64,
    #[serde(default)]
    pub volume: f64,
}

pub struct Ruler {
    pub canvas: HtmlCanvasElement,
    pub cursor_y: Option<f64>,
    pub cursor_price: Option<f64>,
    pub display_y: Option<f64>,
    pub live_y: Option<f64>,
    pub dirty: bool,
    pub looping: bool,
    pub mobile: bool,
}

impl Ruler {
    pub fn new(canvas: HtmlCanvasElement, mobile: bool) -> Self {
        Self {
            canvas,
            cursor_y: None,
            cursor_price: None,
            display_y: None,
            live_y: None,
            dirty: true,
            looping: false,
            mobile,
        }
    }
}

pub struct Pane {
    pub el: HtmlElement,
    pub chart: JsValue,
    pub main: Option<JsValue>,
    pub overlays: HashMap<String, JsValue>,
    pub pane_sig: String,
    pub bars: Vec<Bar>,
    pub base: Vec<Bar>,
    pub gen: u64,
    pub more: bool,
    pub loading: bool,
    pub symbol: Symbol,
    pub quote: Option<Quote>,
    pub hover_bar: Option<Bar>,
    pub quote_last: i64,
    pub ruler: Option<Ruler>,
    pub lines: Vec<JsValue>,
    pub paper_lines: Vec<JsValue>,
    pub _tick: Option<Closure<dyn FnMut(f64, i32) -> JsValue>>,
    pub _crosshair: Option<Closure<dyn FnMut(JsValue)>>,
    pub _click: Option<Closure<dyn FnMut(JsValue)>>,
    pub _range: Option<Closure<dyn FnMut(JsValue)>>,
    pub _resize: Option<web_sys::ResizeObserver>,
    pub _resize_cb: Option<Closure<dyn FnMut(js_sys::Array, JsValue)>>,
}

pub struct App {
    pub symbol: Symbol,
    pub iv: String,
    pub range: String,
    pub chart_type: String,
    pub layout: usize,
    pub panes: Vec<Pane>,
    pub active: usize,
    pub indicators: HashSet<String>,
    pub ind_colors: HashMap<String, String>,
    pub markets: HashMap<String, Quote>,
    pub extra: HashMap<String, Quote>,
    pub quotes: HashMap<String, Quote>,
    pub watch: Vec<Symbol>,
    pub mine: Vec<Symbol>,
    pub watch_search_rows: Vec<Symbol>,
    pub watch_searching: bool,
    pub watch_search_gen: u64,
    pub watch_cat: String,
    pub watch_tab: String,
    pub sse: String,
    pub search_target: usize,
    pub tool: String,
    pub search_rows: Vec<Symbol>,
    pub search_sel: i32,
    pub search_gen: u64,
    pub paper: Option<serde_json::Value>,
    pub paper_tab: String,
    pub paper_open: bool,
    pub ticket_side: String,
    pub ticket_product: String,
    pub ticket_type: String,
    pub ticket_symbol: Option<String>,
    pub paper_busy: bool,
    pub paper_estimate_seq: u64,
    pub paper_last_estimate: String,
    pub live_source: Option<web_sys::EventSource>,
    pub paper_source: Option<web_sys::EventSource>,
    pub iv_spec: Option<IvSpec>,
    pub ticks: HashMap<String, Vec<Tick>>,
}

impl App {
    pub fn new() -> Self {
        let mut indicators = HashSet::new();
        indicators.insert("volume".into());
        Self {
            symbol: default_symbol(),
            iv: "15m".into(),
            range: "5D".into(),
            chart_type: "candles".into(),
            layout: 1,
            panes: Vec::new(),
            active: 0,
            indicators,
            ind_colors: HashMap::new(),
            markets: HashMap::new(),
            extra: HashMap::new(),
            quotes: HashMap::new(),
            watch: Vec::new(),
            mine: Vec::new(),
            watch_search_rows: Vec::new(),
            watch_searching: false,
            watch_search_gen: 0,
            watch_cat: "popular".into(),
            watch_tab: "markets".into(),
            sse: "connecting".into(),
            search_target: 0,
            tool: "cross".into(),
            search_rows: Vec::new(),
            search_sel: -1,
            search_gen: 0,
            paper: None,
            paper_tab: "positions".into(),
            paper_open: false,
            ticket_side: "BUY".into(),
            ticket_product: "MIS".into(),
            ticket_type: "MARKET".into(),
            ticket_symbol: None,
            paper_busy: false,
            paper_estimate_seq: 0,
            paper_last_estimate: String::new(),
            live_source: None,
            paper_source: None,
            iv_spec: None,
            ticks: HashMap::new(),
        }
    }

    pub fn active_pane(&self) -> Option<&Pane> {
        self.panes.get(self.active)
    }

    pub fn active_pane_mut(&mut self) -> Option<&mut Pane> {
        self.panes.get_mut(self.active)
    }

    pub fn pane_index(&self, id: &str) -> Option<usize> {
        self.panes.iter().position(|pane| pane.symbol.id == id)
    }
}

thread_local! {
    static APP: RefCell<Option<Rc<RefCell<App>>>> = const { RefCell::new(None) };
}

pub fn install(app: Rc<RefCell<App>>) {
    APP.with(|cell| *cell.borrow_mut() = Some(app));
}

pub fn app() -> Rc<RefCell<App>> {
    APP.with(|cell| cell.borrow().clone().expect("app installed"))
}

pub fn default_symbol() -> Symbol {
    Symbol::new(
        "upstox:NSE_INDEX|Nifty 50",
        "NIFTY",
        "Nifty 50",
        "NSE",
    )
}

pub const PANE_POOL: [(&str, &str, &str, &str); 8] = [
    ("upstox:NSE_INDEX|Nifty Bank", "BANKNIFTY", "Nifty Bank", "NSE"),
    ("upstox:NSE_EQ|INE002A01018", "RELIANCE", "Reliance Industries", "NSE"),
    ("upstox:NSE_EQ|INE040A01034", "HDFCBANK", "HDFC Bank", "NSE"),
    ("upstox:NSE_EQ|INE009A01021", "INFY", "Infosys", "NSE"),
    (
        "upstox:NSE_INDEX|Nifty Fin Service",
        "FINNIFTY",
        "Nifty Fin Service",
        "NSE",
    ),
    ("upstox:BSE_INDEX|SENSEX", "SENSEX", "BSE SENSEX", "BSE"),
    ("upstox:NSE_EQ|INE467B01029", "TCS", "Tata Consultancy", "NSE"),
    ("upstox:NSE_EQ|INE154A01025", "ITC", "ITC", "NSE"),
];

pub const TICKER: [(&str, &str, &str); 18] = [
    ("live", "^NSEI", "NIFTY 50"),
    ("live", "^NSEBANK", "BANK NIFTY"),
    ("live", "^CNXMIDCAP", "MIDCAP"),
    ("live", "^CNXFIN", "FIN NIFTY"),
    ("live", "^BSESN", "SENSEX"),
    ("yahoo", "yahoo:^GSPC", "S&P 500"),
    ("yahoo", "yahoo:^IXIC", "NASDAQ"),
    ("live", "^DJI", "DOW JONES"),
    ("yahoo", "yahoo:^HSI", "HANG SENG"),
    ("yahoo", "yahoo:000001.SS", "SHANGHAI"),
    ("yahoo", "yahoo:^N225", "NIKKEI 225"),
    ("yahoo", "yahoo:^FTSE", "FTSE 100"),
    ("yahoo", "yahoo:^GDAXI", "DAX"),
    ("live", "USDINR=X", "USD/INR"),
    ("yahoo", "yahoo:^VIX", "VIX"),
    ("live", "BTC-USD", "BITCOIN"),
    ("live", "GC=F", "GOLD"),
    ("live", "CL=F", "CRUDE OIL"),
];

pub fn extra_ids() -> Vec<String> {
    TICKER
        .iter()
        .filter(|entry| entry.0 == "yahoo")
        .map(|entry| entry.1.to_string())
        .collect()
}

pub fn layout_dims(layout: usize) -> (usize, usize) {
    match layout {
        2 => (2, 1),
        4 => (2, 2),
        6 => (3, 2),
        8 => (4, 2),
        _ => (1, 1),
    }
}

pub fn is_intraday(iv: &str) -> bool {
    matches!(iv, "1m" | "5m" | "15m" | "30m" | "1h")
}

pub fn ind_color(id: &str, colors: &HashMap<String, String>) -> String {
    if let Some(color) = colors.get(id) {
        return color.clone();
    }
    match id {
        "ema20" => "#f5f5f7",
        "ema50" => "#b9b9c0",
        "sma200" => "#8a8a92",
        "bb" => "#6f6f77",
        "vwap" => "#d4d4da",
        "rsi" => "#f5f5f7",
        "macd" => "#f5f5f7",
        "macdSignal" => "#9a9aa0",
        _ => "#f5f5f7",
    }
    .into()
}

