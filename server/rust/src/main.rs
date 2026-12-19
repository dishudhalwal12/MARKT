//! MARKT local server: static frontend + reverse proxy for marketseasy.in
//! + the paper-trading engine.

mod orderflow;
mod paper;
mod upstox_api;
mod web;

use std::{
    env,
    io::{Error as IoError, ErrorKind},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::{Component, Path, PathBuf},
    sync::Arc,
    time::{Duration, Instant},
};

use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, Response, StatusCode},
    routing::any,
    Router,
};
use futures_util::StreamExt;
use hickory_resolver::{
    config::{NameServerConfig, NameServerConfigGroup, ResolverConfig},
    name_server::TokioConnectionProvider,
    proto::xfer::Protocol,
    TokioResolver,
};
use orderflow::OrderFlowEngine;
use paper::Paper;
use upstox_api::UpstoxApi;
use reqwest::dns::{Addrs, Name, Resolve, Resolving};
use serde_json::json;

const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";
const DEFAULT_PORT: u16 = 5173;
const DEFAULT_UPSTREAM: &str = "https://marketseasy.in";

#[derive(Clone)]
struct AppState {
    client: reqwest::Client,
    orderflow: OrderFlowEngine,
    upstox: UpstoxApi,
    paper: Paper,
    public: PathBuf,
    upstream: String,
    port: u16,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let public = find_public_dir()?;
    let root = public.parent().unwrap_or_else(|| Path::new("."));
    load_dotenv(&root.join(".env"));
    if let Ok(cwd) = env::current_dir() {
        let cwd_env = cwd.join(".env");
        if cwd_env != root.join(".env") {
            load_dotenv(&cwd_env);
        }
    }

    let port = env::args()
        .nth(1)
        .or_else(|| env::var("PORT").ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let host = env::var("HOST").unwrap_or_else(|_| "127.0.0.1".into());
    let ip: IpAddr = host.parse().unwrap_or_else(|_| {
        eprintln!("Invalid HOST `{host}`; using 127.0.0.1.");
        IpAddr::V4(Ipv4Addr::LOCALHOST)
    });
    let data_dir = env::var("MARKT_DATA_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| root.join("data"));
    let upstream = env::var("MARKT_UPSTREAM")
        .unwrap_or_else(|_| DEFAULT_UPSTREAM.into())
        .trim_end_matches('/')
        .to_string();

    let client = build_client(&upstream)?;
    let paper = match Paper::new(
        data_dir.join("paper.db"),
        upstream.clone(),
        client.clone(),
    )
    .await
    {
        Ok(paper) => paper,
        Err(error) => {
            eprintln!("paper initialisation failed: {}", error.body);
            std::process::exit(1);
        }
    };

    // The original server ticked immediately and then every 1.5 s.
    let ticker = paper.clone();
    tokio::spawn(async move {
        ticker.tick().await;
        let mut interval = tokio::time::interval(Duration::from_millis(1500));
        interval.tick().await;
        loop {
            interval.tick().await;
            ticker.tick().await;
        }
    });

    let orderflow = OrderFlowEngine::start(client.clone());
    let upstox = UpstoxApi::from_env(client.clone(), paper.clone());
    let state = AppState {
        client,
        orderflow,
        upstox,
        paper,
        public,
        upstream,
        port,
    };
    let app = Router::new()
        .route("/", any(web_index))
        .route("/index.html", any(web_index))
        .route("/dashboard", any(web_dashboard))
        .route("/dashboard.html", any(web_dashboard))
        .route("/ipo", any(web_ipo))
        .route("/ipo.html", any(web_ipo))
        .route("/news", any(web_news))
        .route("/news.html", any(web_news))
        .route("/assets/css/styles.css", any(web_styles_css))
        .route("/assets/css/charts.css", any(web_charts_css))
        .route("/assets/css/trade.css", any(web_trade_css))
        .fallback(static_file)
        .route("/api/{*rest}", any(api))
        .with_state(state.clone());

    let addr = SocketAddr::new(ip, port);
    let listener = match tokio::net::TcpListener::bind(addr).await {
        Ok(listener) => listener,
        Err(error) if error.kind() == ErrorKind::AddrInUse => {
            eprintln!("Port {port} is already in use. Run with PORT=<port>.");
            std::process::exit(1);
        }
        Err(error) => return Err(error.into()),
    };

    let shown_host = if ip == IpAddr::V4(Ipv4Addr::UNSPECIFIED) {
        "127.0.0.1"
    } else {
        &host
    };
    println!();
    println!("  MARKT");
    println!("  Local:    http://{shown_host}:{port}");
    if ip == IpAddr::V4(Ipv4Addr::UNSPECIFIED) {
        println!("  Network:  http://<this-machine-ip>:{port}");
    }
    println!("  Upstream: {}/api/*", state.upstream);
    println!(
        "  Paper:    /api/paper/*  (data: {})",
        data_dir.display()
    );
    println!();
    println!("  Ctrl+C to stop.");
    println!();

    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;
    Ok(())
}

async fn shutdown_signal() {
    let _ = tokio::signal::ctrl_c().await;
}

/// Route the health check and paper engine first, then fall through to the
/// upstream proxy.
async fn api(State(state): State<AppState>, req: Request) -> Response<Body> {
    let path = req.uri().path().to_string();
    if path == "/api/health" {
        return send_json(
            StatusCode::OK,
            json!({
                "ok": true,
                "upstream": state.upstream,
                "paper": true,
                "port": state.port,
            }),
        );
    }
    if path.starts_with("/api/paper/") {
        return state.paper.handle(req).await;
    }
    if path == "/api/orderflow/status" {
        return state.orderflow.handle_status().await;
    }
    if path == "/api/orderflow/stream" {
        return state.orderflow.handle_stream(req).await;
    }
    if path.starts_with("/api/upstox/") {
        return state.upstox.handle_upstox(req).await;
    }
    if path.starts_with("/api/sandbox/") {
        return state.upstox.handle_sandbox(req).await;
    }
    proxy(&state.client, &state.upstream, req).await
}

/// Proxy every other /api/* request upstream, preserving SSE streams.
async fn proxy(client: &reqwest::Client, upstream: &str, req: Request) -> Response<Body> {
    let path = req
        .uri()
        .path_and_query()
        .map(|parts| parts.as_str())
        .unwrap_or("/");
    let target = format!("{upstream}{path}");

    let accept = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("*/*");
    let last_event_id = req
        .headers()
        .get("last-event-id")
        .and_then(|value| value.to_str().ok());

    let mut upstream_req = client
        .get(&target)
        .header(header::USER_AGENT, UA)
        .header(header::ACCEPT, accept)
        .header(header::ACCEPT_LANGUAGE, "en-IN,en;q=0.9")
        .header(header::REFERER, format!("{upstream}/"));
    if let Some(id) = last_event_id {
        upstream_req = upstream_req.header("last-event-id", id);
    }

    let started = Instant::now();
    let upstream_response = match upstream_req.send().await {
        Ok(response) => response,
        Err(error) => return upstream_error(&error),
    };

    let content_type = upstream_response
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    if content_type.contains("text/event-stream") {
        let stream = upstream_response
            .bytes_stream()
            .map(|chunk| chunk.map_err(|error| IoError::new(ErrorKind::Other, error)));
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-cache, no-transform")
            .header("x-accel-buffering", "no")
            .body(Body::from_stream(stream))
            .expect("valid SSE response");
    }

    let status = upstream_response.status();
    let upstream_cache = upstream_response
        .headers()
        .get("x-cache")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();

    let bytes = match upstream_response.bytes().await {
        Ok(bytes) => bytes,
        Err(error) => return upstream_error(&error),
    };

    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-store")
        .header("x-upstream-cache", upstream_cache)
        .header("x-upstream-ms", started.elapsed().as_millis().to_string())
        .header(header::CONTENT_LENGTH, bytes.len().to_string())
        .header("x-content-type-options", "nosniff")
        .body(Body::from(bytes))
        .expect("valid proxy response")
}

fn upstream_error(error: &reqwest::Error) -> Response<Body> {
    send_json(
        StatusCode::BAD_GATEWAY,
        json!({
            "error": "upstream_unreachable",
            "message": error.to_string(),
        }),
    )
}

/// Serve a document shell or stylesheet compiled into the binary. The bytes and
/// headers match what the static handler would have produced for the former
/// `public/index.html`, `public/dashboard.html`, and `public/assets/css/*.css`.
async fn web_index(req: Request) -> Response<Body> {
    compiled_response(&req, web::INDEX_HTML, web::HTML_TYPE)
}

async fn web_dashboard(req: Request) -> Response<Body> {
    compiled_response(&req, web::DASHBOARD_HTML, web::HTML_TYPE)
}

async fn web_ipo(req: Request) -> Response<Body> {
    compiled_response(&req, web::IPO_HTML, web::HTML_TYPE)
}

async fn web_news(req: Request) -> Response<Body> {
    compiled_response(&req, web::NEWS_HTML, web::HTML_TYPE)
}

async fn web_styles_css(req: Request) -> Response<Body> {
    compiled_response(&req, web::STYLES_CSS, web::CSS_TYPE)
}

async fn web_charts_css(req: Request) -> Response<Body> {
    compiled_response(&req, web::CHARTS_CSS, web::CSS_TYPE)
}

async fn web_trade_css(req: Request) -> Response<Body> {
    compiled_response(&req, web::TRADE_CSS, web::CSS_TYPE)
}

fn compiled_response(req: &Request, body: &'static str, content_type: &'static str) -> Response<Body> {
    if req.method() != axum::http::Method::GET && req.method() != axum::http::Method::HEAD {
        return not_found();
    }
    let is_head = req.method() == axum::http::Method::HEAD;

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::CONTENT_LENGTH, body.len().to_string())
        .header("x-content-type-options", "nosniff")
        .header("referrer-policy", "same-origin")
        .body(if is_head {
            Body::empty()
        } else {
            Body::from(body)
        })
        .expect("valid compiled response")
}

/// Serve the remaining browser assets from `public/` (favicon, vendored charts,
/// compiled WASM). Missing files are a plain 404 (matching the original server).
async fn static_file(State(state): State<AppState>, req: Request) -> Response<Body> {
    if req.method() != axum::http::Method::GET && req.method() != axum::http::Method::HEAD {
        return not_found();
    }

    let path = req.uri().path();
    let requested = path.to_string();

    let relative = requested.trim_start_matches('/');
    let mut candidate = state.public.clone();
    for component in Path::new(relative).components() {
        match component {
            Component::Normal(part) => candidate.push(part),
            Component::CurDir => {}
            _ => return not_found(),
        }
    }

    let metadata = match tokio::fs::metadata(&candidate).await {
        Ok(metadata) => metadata,
        Err(_) => return not_found(),
    };
    if metadata.is_dir() {
        candidate.push("index.html");
        if !tokio::fs::metadata(&candidate)
            .await
            .map(|value| value.is_file())
            .unwrap_or(false)
        {
            return not_found();
        }
    } else if !metadata.is_file() {
        return not_found();
    }

    let body = match tokio::fs::read(&candidate).await {
        Ok(body) => body,
        Err(_) => return not_found(),
    };
    let content_type = mime_type(&candidate);
    let is_vendor = candidate
        .to_string_lossy()
        .contains(&format!("{}vendor{}", std::path::MAIN_SEPARATOR, std::path::MAIN_SEPARATOR));
    let cache = if is_vendor {
        "public, max-age=31536000, immutable"
    } else {
        "no-cache"
    };
    let content_length = body.len();
    let is_head = req.method() == axum::http::Method::HEAD;

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(header::CACHE_CONTROL, cache)
        .header(header::CONTENT_LENGTH, content_length.to_string())
        .header("x-content-type-options", "nosniff")
        .header("referrer-policy", "same-origin")
        .body(if is_head {
            Body::empty()
        } else {
            Body::from(body)
        })
        .expect("valid static response")
}

fn not_found() -> Response<Body> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .header("x-content-type-options", "nosniff")
        .body(Body::from("Not found\n"))
        .expect("valid 404 response")
}

/// A resolver that avoids the broken IPv6 nameserver that makes the macOS
/// `getaddrinfo` path hang. It uses IPv4 nameservers from /etc/resolv.conf and
/// falls back to public DNS if the local one is unavailable.
struct DnsResolver(TokioResolver);

impl Resolve for DnsResolver {
    fn resolve(&self, name: Name) -> Resolving {
        let resolver = self.0.clone();
        Box::pin(async move {
            let lookup = resolver
                .lookup_ip(name.as_str())
                .await
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error + Send + Sync>)?;
            let addrs: Vec<SocketAddr> = lookup
                .iter()
                .map(|ip| SocketAddr::new(ip, 0))
                .collect();
            let addrs: Addrs = Box::new(addrs.into_iter());
            Ok(addrs)
        })
    }
}

fn build_client(upstream: &str) -> Result<reqwest::Client, Box<dyn std::error::Error>> {
    let mut builder = reqwest::Client::builder();

    // Prefer pinning the upstream host's addresses. On some macOS networks the
    // system resolver hangs on a stale IPv6 nameserver; `dig` is a reliable
    // fallback there and removes DNS latency from every API call.
    let mut pinned = false;
    if let Ok(url) = url::Url::parse(upstream) {
        if let Some(host) = url.host_str() {
            if host.parse::<IpAddr>().is_err() {
                if let Some(addrs) = dig_lookup(host, url.port_or_known_default().unwrap_or(443)) {
                    builder = builder.resolve_to_addrs(host, &addrs);
                    pinned = true;
                }
            }
        }
    }

    if !pinned {
        let mut servers: Vec<IpAddr> = Vec::new();
        if let Ok(text) = std::fs::read_to_string("/etc/resolv.conf") {
            for line in text.lines() {
                if let Some(rest) = line.trim().strip_prefix("nameserver ") {
                    if let Ok(ip) = rest.trim().parse::<IpAddr>() {
                        if ip.is_ipv4() {
                            servers.push(ip);
                        }
                    }
                }
            }
        }
        for fallback in ["1.1.1.1", "8.8.8.8", "9.9.9.9"] {
            if let Ok(ip) = fallback.parse::<IpAddr>() {
                if !servers.contains(&ip) {
                    servers.push(ip);
                }
            }
        }

        // UDP DNS is unreliable on some macOS networks (the system resolver can
        // hang on a stale IPv6 nameserver). DNS-over-TCP is universally supported
        // and avoids that failure mode.
        let configs: Vec<NameServerConfig> = servers
            .into_iter()
            .map(|ip| NameServerConfig {
                socket_addr: SocketAddr::new(ip, 53),
                protocol: Protocol::Tcp,
                tls_dns_name: None,
                http_endpoint: None,
                trust_negative_responses: true,
                bind_addr: None,
            })
            .collect();
        let group: NameServerConfigGroup = configs.into();
        let config = ResolverConfig::from_parts(None, vec![], group);
        let mut resolver_builder =
            TokioResolver::builder_with_config(config, TokioConnectionProvider::default());
        resolver_builder.options_mut().timeout = Duration::from_secs(3);
        resolver_builder.options_mut().attempts = 2;
        let resolver = resolver_builder.build();
        builder = builder.dns_resolver(Arc::new(DnsResolver(resolver)));
    }

    Ok(builder.build()?)
}

fn dig_lookup(host: &str, port: u16) -> Option<Vec<SocketAddr>> {
    let output = std::process::Command::new("dig")
        .args(["+short", "+tcp", "+time=2", "+tries=1", host])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let addrs: Vec<SocketAddr> = text
        .lines()
        .filter_map(|line| line.trim().parse::<IpAddr>().ok())
        .map(|ip| SocketAddr::new(ip, port))
        .collect();
    if addrs.is_empty() {
        None
    } else {
        Some(addrs)
    }
}

fn send_json(status: StatusCode, body: serde_json::Value) -> Response<Body> {
    let payload = body.to_string();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json; charset=utf-8")
        .header(header::CACHE_CONTROL, "no-store")
        .header(header::CONTENT_LENGTH, payload.len().to_string())
        .header("x-content-type-options", "nosniff")
        .body(Body::from(payload))
        .expect("valid JSON response")
}

fn mime_type(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "html" => "text/html; charset=utf-8",
        "js" | "mjs" => "text/javascript; charset=utf-8",
        "css" => "text/css; charset=utf-8",
        "svg" => "image/svg+xml",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "webp" => "image/webp",
        "json" | "map" => "application/json; charset=utf-8",
        "ico" => "image/x-icon",
        "txt" => "text/plain; charset=utf-8",
        "woff2" => "font/woff2",
        "wasm" => "application/wasm",
        _ => "application/octet-stream",
    }
}

/// Resolve public/ from an env override, the working directory, or the
/// executable location.
fn find_public_dir() -> Result<PathBuf, IoError> {
    let mut candidates = Vec::new();

    if let Ok(dir) = env::var("MARKT_PUBLIC_DIR") {
        candidates.push(PathBuf::from(dir));
    }
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("public"));
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("public"));
            candidates.push(dir.join("../../../public"));
            candidates.push(dir.join("../../../../public"));
        }
    }
    #[cfg(debug_assertions)]
    candidates.push(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("public"),
    );

    // The document shells are compiled into this binary, so probe an asset the
    // server still has to read from disk to recognise `public/`.
    for candidate in candidates {
        if candidate.join("assets/vendor/lightweight-charts.js").is_file() {
            return candidate.canonicalize();
        }
    }

    Err(IoError::new(
        ErrorKind::NotFound,
        "could not find public/ (set MARKT_PUBLIC_DIR to the MARKT public directory)",
    ))
}

fn load_dotenv(path: &Path) {
    let Ok(text) = std::fs::read_to_string(path) else {
        return;
    };
    for line in text.lines() {
        if let Some((key, val)) = parse_dotenv_line(line) {
            if env::var_os(key).is_none() && !val.is_empty() {
                env::set_var(key, val);
            }
        }
    }
}

fn parse_dotenv_line(raw: &str) -> Option<(&str, &str)> {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed.starts_with('#') {
        return None;
    }
    let body = trimmed.strip_prefix("export ").unwrap_or(trimmed).trim_start();
    let (key, val) = body.split_once('=')?;
    let key = key.trim();
    if key.is_empty() {
        return None;
    }
    let val = val.trim();
    let val = if (val.starts_with('"') && val.ends_with('"') && val.len() >= 2)
        || (val.starts_with('\'') && val.ends_with('\'') && val.len() >= 2)
    {
        &val[1..val.len() - 1]
    } else {
        val
    };
    Some((key, val))
}

#[cfg(test)]
mod dotenv_tests {
    use super::parse_dotenv_line;

    #[test]
    fn parses_standard_and_exported_dotenv_lines() {
        assert_eq!(parse_dotenv_line("# comment"), None);
        assert_eq!(parse_dotenv_line("UPSTOX_ACCESS_TOKEN="), Some(("UPSTOX_ACCESS_TOKEN", "")));
        assert_eq!(
            parse_dotenv_line("UPSTOX_ACCESS_TOKEN=\"abc.123\""),
            Some(("UPSTOX_ACCESS_TOKEN", "abc.123"))
        );
        assert_eq!(
            parse_dotenv_line("export UPSTOX_DEPTH_MODE='full_d30'"),
            Some(("UPSTOX_DEPTH_MODE", "full_d30"))
        );
    }
}
