//! ACB Market local server: static frontend + reverse proxy for marketseasy.in.
//!
//! The upstream does not send CORS headers, so the browser cannot call it
//! directly. This server keeps the browser same-origin and streams SSE
//! responses through without buffering.

use std::{
    env,
    io::{Error as IoError, ErrorKind},
    net::{IpAddr, Ipv4Addr, SocketAddr},
    path::PathBuf,
    time::Instant,
};

use axum::{
    body::Body,
    extract::{Request, State},
    http::{header, HeaderValue, Response, StatusCode},
    routing::any,
    Router,
};
use futures_util::StreamExt;
use serde_json::json;
use tower_http::{
    services::{ServeDir, ServeFile},
    set_header::SetResponseHeaderLayer,
};

const UPSTREAM: &str = "https://marketseasy.in";
const UA: &str = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/158.0.0.0 Safari/537.36";
const DEFAULT_PORT: u16 = 5173;

#[derive(Clone)]
struct AppState {
    client: reqwest::Client,
}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    let port = env::args()
        .nth(1)
        .or_else(|| env::var("PORT").ok())
        .and_then(|value| value.parse().ok())
        .unwrap_or(DEFAULT_PORT);
    let public = find_public_dir()?;

    let client = reqwest::Client::builder().build()?;
    let state = AppState { client };

    let serve_dir = ServeDir::new(&public)
        .append_index_html_on_directories(true)
        .fallback(ServeFile::new(public.join("index.html")));

    let app = Router::new()
        .route("/api/{*rest}", any(proxy))
        .fallback_service(serve_dir)
        .layer(SetResponseHeaderLayer::if_not_present(
            header::CACHE_CONTROL,
            HeaderValue::from_static("no-cache"),
        ))
        .with_state(state);

    let addr = SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), port);
    let listener = tokio::net::TcpListener::bind(addr).await?;
    println!("ACB Market     →  http://{addr}");
    println!("proxy          →  {UPSTREAM}/api/*");
    axum::serve(listener, app).await?;
    Ok(())
}

/// Proxy every /api/* request upstream, preserving SSE streams.
async fn proxy(State(state): State<AppState>, req: Request) -> Response<Body> {
    let path = req
        .uri()
        .path_and_query()
        .map(|parts| parts.as_str())
        .unwrap_or("/");
    let target = format!("{UPSTREAM}{path}");

    let accept = req
        .headers()
        .get(header::ACCEPT)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("*/*");
    let last_event_id = req
        .headers()
        .get("last-event-id")
        .and_then(|value| value.to_str().ok());

    let mut upstream_req = state
        .client
        .get(&target)
        .header(header::USER_AGENT, UA)
        .header(header::ACCEPT, accept)
        .header(header::ACCEPT_LANGUAGE, "en-IN,en;q=0.9")
        .header(header::REFERER, format!("{UPSTREAM}/"));
    if let Some(id) = last_event_id {
        upstream_req = upstream_req.header("last-event-id", id);
    }

    let started = Instant::now();
    let upstream = match upstream_req.send().await {
        Ok(response) => response,
        Err(error) => return upstream_error(&error),
    };

    let content_type = upstream
        .headers()
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("application/octet-stream")
        .to_string();

    if content_type.contains("text/event-stream") {
        let stream = upstream.bytes_stream().map(|chunk| {
            chunk.map_err(|error| IoError::new(ErrorKind::Other, error))
        });
        return Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/event-stream; charset=utf-8")
            .header(header::CACHE_CONTROL, "no-cache, no-transform")
            .header("x-accel-buffering", "no")
            .body(Body::from_stream(stream))
            .expect("valid SSE response");
    }

    let status = upstream.status();
    let upstream_cache = upstream
        .headers()
        .get("x-cache")
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();

    let bytes = match upstream.bytes().await {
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
        .body(Body::from(bytes))
        .expect("valid proxy response")
}

fn upstream_error(error: &reqwest::Error) -> Response<Body> {
    let body = json!({
        "error": "upstream_unreachable",
        "message": error.to_string(),
    });
    Response::builder()
        .status(StatusCode::BAD_GATEWAY)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body.to_string()))
        .expect("valid error response")
}

/// Resolve the public/ directory from an env override, the working directory,
/// or the executable location. This keeps the binary usable from the repo
/// root, from `server/rust/`, and from the Cargo target directory.
fn find_public_dir() -> Result<PathBuf, IoError> {
    let mut candidates = Vec::new();

    if let Ok(dir) = env::var("ACB_PUBLIC_DIR") {
        candidates.push(PathBuf::from(dir));
    }
    if let Ok(cwd) = env::current_dir() {
        candidates.push(cwd.join("public"));
        candidates.push(cwd.join("../../public"));
    }
    if let Ok(exe) = env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("public"));
            candidates.push(dir.join("../../../../public"));
        }
    }
    #[cfg(debug_assertions)]
    candidates.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../public"));

    for candidate in candidates {
        if candidate.join("index.html").is_file() {
            return candidate.canonicalize();
        }
    }

    Err(IoError::new(
        ErrorKind::NotFound,
        "could not find public/ (set ACB_PUBLIC_DIR to the ACB Market public directory)",
    ))
}
