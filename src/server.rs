//! Local HTTP server exposing the Anthropic Messages API, forwarding to an
//! OpenAI-compatible chat-completions endpoint.

use std::collections::VecDeque;
use std::io;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    extract::{DefaultBodyLimit, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use bytes::Bytes;
use futures_util::StreamExt;
use serde_json::{json, Value};
use tokio::sync::{mpsc, oneshot};
use tokio_stream::wrappers::ReceiverStream;

use crate::config::Config;
use crate::convert::{self, Ev, StreamConv};

pub struct Shared {
    cfg: Config,
    http: reqwest::Client,
}

pub fn router(cfg: Config) -> Result<Router, String> {
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .read_timeout(Duration::from_secs(cfg.request_timeout_secs))
        .build()
        .map_err(|e| format!("http client: {e}"))?;
    let state = Arc::new(Shared { cfg, http });
    Ok(Router::new()
        .route("/", get(root))
        .route("/health", get(health))
        .route("/v1/messages", post(messages))
        .route("/v1/messages/count_tokens", post(count_tokens))
        .layer(DefaultBodyLimit::max(64 * 1024 * 1024))
        .with_state(state))
}

/// Run the server on an already-bound listener in a background thread.
/// Sending on the returned channel triggers graceful shutdown.
pub fn spawn(cfg: Config, listener: std::net::TcpListener) -> Result<oneshot::Sender<()>, String> {
    let app = router(cfg)?;
    let (tx, rx) = oneshot::channel::<()>();
    listener
        .set_nonblocking(true)
        .map_err(|e| format!("listener: {e}"))?;
    std::thread::spawn(move || {
        let rt = match tokio::runtime::Builder::new_multi_thread().enable_all().build() {
            Ok(rt) => rt,
            Err(e) => {
                eprintln!("tokio runtime: {e}");
                return;
            }
        };
        rt.block_on(async move {
            let listener = match tokio::net::TcpListener::from_std(listener) {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("listener: {e}");
                    return;
                }
            };
            if let Err(e) = axum::serve(listener, app)
                .with_graceful_shutdown(async {
                    let _ = rx.await;
                })
                .await
            {
                eprintln!("server error: {e}");
            }
        });
    });
    Ok(tx)
}

fn err_resp(status: StatusCode, kind: &str, msg: &str) -> Response {
    (
        status,
        Json(json!({"type": "error", "error": {"type": kind, "message": msg}})),
    )
        .into_response()
}

fn check_key(cfg: &Config, headers: &HeaderMap) -> Result<(), Response> {
    if cfg.anthropic_api_key.is_empty() {
        return Ok(());
    }
    let provided = headers
        .get("x-api-key")
        .and_then(|v| v.to_str().ok())
        .map(String::from)
        .or_else(|| {
            headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .and_then(|s| s.strip_prefix("Bearer "))
                .map(String::from)
        });
    if provided.as_deref() == Some(cfg.anthropic_api_key.as_str()) {
        Ok(())
    } else {
        Err(err_resp(
            StatusCode::UNAUTHORIZED,
            "authentication_error",
            "Invalid API key. Please provide a valid Anthropic API key.",
        ))
    }
}

/// Pull a readable message out of an upstream error body.
fn upstream_error_message(text: &str) -> String {
    serde_json::from_str::<Value>(text)
        .ok()
        .and_then(|v| v["error"]["message"].as_str().map(String::from))
        .unwrap_or_else(|| text.chars().take(500).collect())
}

async fn root(State(sh): State<Arc<Shared>>) -> Json<Value> {
    Json(json!({
        "message": "Claude-to-OpenAI API Proxy (Rust)",
        "status": "running",
        "openai_base_url": sh.cfg.openai_base_url,
        "big_model": sh.cfg.big_model,
        "middle_model": sh.cfg.middle_model,
        "small_model": sh.cfg.small_model,
        "endpoints": ["/v1/messages", "/v1/messages/count_tokens", "/health"],
    }))
}

async fn health(State(sh): State<Arc<Shared>>) -> Json<Value> {
    Json(json!({
        "status": "healthy",
        "openai_api_configured": !sh.cfg.openai_api_key.trim().is_empty(),
        "client_api_key_validation": !sh.cfg.anthropic_api_key.is_empty(),
    }))
}

const ACTIVITY_CAP: usize = 200;

static ACTIVITY: OnceLock<Mutex<VecDeque<Value>>> = OnceLock::new();

/// Record request metadata only: no prompts or responses.
fn record_activity(model: &str, stream: bool, status: u16, started: Instant) {
    let time = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let entry = json!({
        "time": time,
        "model": model,
        "endpoint": "/v1/messages",
        "status": status,
        "duration_ms": started.elapsed().as_millis() as u64,
        "stream": stream,
    });
    let log = ACTIVITY.get_or_init(|| Mutex::new(VecDeque::new()));
    if let Ok(mut q) = log.lock() {
        if q.len() == ACTIVITY_CAP {
            q.pop_front();
        }
        q.push_back(entry);
    }
}

/// Recent requests, newest first.
pub fn activity_snapshot() -> Vec<Value> {
    let log = ACTIVITY.get_or_init(|| Mutex::new(VecDeque::new()));
    log.lock()
        .map(|q| q.iter().rev().cloned().collect())
        .unwrap_or_default()
}

async fn messages(
    State(sh): State<Arc<Shared>>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Response {
    let started = Instant::now();
    let model = body["model"].as_str().unwrap_or("").to_string();
    let stream = body["stream"].as_bool().unwrap_or(false);
    let resp = messages_inner(sh, headers, body).await;
    record_activity(&model, stream, resp.status().as_u16(), started);
    resp
}

async fn messages_inner(sh: Arc<Shared>, headers: HeaderMap, body: Value) -> Response {
    if let Err(resp) = check_key(&sh.cfg, &headers) {
        return resp;
    }

    let model = body["model"].as_str().unwrap_or("").to_string();
    let stream = body["stream"].as_bool().unwrap_or(false);

    let req = match convert::claude_to_openai(&body, &sh.cfg) {
        Ok(r) => r,
        Err(e) => return err_resp(StatusCode::BAD_REQUEST, "invalid_request_error", &e),
    };

    let url = format!("{}/chat/completions", sh.cfg.openai_base_url.trim_end_matches('/'));
    let upstream = match sh
        .http
        .post(&url)
        .bearer_auth(&sh.cfg.openai_api_key)
        .json(&req)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            return err_resp(
                StatusCode::BAD_GATEWAY,
                "api_error",
                &format!("upstream request failed: {e}"),
            )
        }
    };

    let status = upstream.status();
    if !status.is_success() {
        let text = upstream.text().await.unwrap_or_default();
        let code = StatusCode::from_u16(status.as_u16()).unwrap_or(StatusCode::BAD_GATEWAY);
        return err_resp(code, "api_error", &upstream_error_message(&text));
    }

    if !stream {
        return match upstream.json::<Value>().await {
            Ok(v) => Json(convert::openai_to_claude(&v, &model)).into_response(),
            Err(e) => err_resp(
                StatusCode::BAD_GATEWAY,
                "api_error",
                &format!("invalid upstream JSON: {e}"),
            ),
        };
    }

    let (tx, rx) = mpsc::channel::<Result<Bytes, io::Error>>(64);
    tokio::spawn(pump(upstream, model, tx));
    Response::builder()
        .header("content-type", "text/event-stream")
        .header("cache-control", "no-cache")
        .header("connection", "keep-alive")
        .body(Body::from_stream(ReceiverStream::new(rx)))
        .expect("valid response")
}

fn sse(ev: &Ev) -> Bytes {
    Bytes::from(format!("event: {}\ndata: {}\n\n", ev.0, ev.1))
}

/// Send events to the client. Returns false if the client has gone away.
async fn emit(tx: &mpsc::Sender<Result<Bytes, io::Error>>, evs: Vec<Ev>) -> bool {
    for ev in evs {
        if tx.send(Ok(sse(&ev))).await.is_err() {
            return false;
        }
    }
    true
}

/// Read the upstream SSE stream, convert chunks, and forward to the client.
/// Dropping the client body closes `tx`, which ends this task and the upstream read.
async fn pump(
    upstream: reqwest::Response,
    model: String,
    tx: mpsc::Sender<Result<Bytes, io::Error>>,
) {
    let mut conv = StreamConv::new(model);
    if !emit(&tx, conv.start()).await {
        return;
    }

    let mut bytes_stream = upstream.bytes_stream();
    let mut buf: Vec<u8> = Vec::new();
    let mut done = false;

    while !done {
        let Some(item) = bytes_stream.next().await else {
            break;
        };
        let chunk = match item {
            Ok(b) => b,
            Err(e) => {
                let ev = (
                    "error",
                    json!({"type": "error",
                           "error": {"type": "api_error",
                                     "message": format!("Streaming error: {e}")}}),
                );
                let _ = emit(&tx, vec![ev]).await;
                return;
            }
        };
        buf.extend_from_slice(&chunk);

        while let Some(pos) = buf.iter().position(|&b| b == b'\n') {
            let line_bytes: Vec<u8> = buf.drain(..=pos).collect();
            let line = String::from_utf8_lossy(&line_bytes);
            let line = line.trim();
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                done = true;
                break;
            }
            if let Ok(v) = serde_json::from_str::<Value>(data) {
                if !emit(&tx, conv.chunk(&v)).await {
                    return;
                }
            }
        }
    }

    let _ = emit(&tx, conv.finish()).await;
}

async fn count_tokens(State(_sh): State<Arc<Shared>>, headers: HeaderMap, Json(body): Json<Value>) -> Response {
    if let Err(resp) = check_key(&_sh.cfg, &headers) {
        return resp;
    }
    // Rough estimate, same as the Python reference: ~4 characters per token.
    let mut chars = convert::system_text(&body["system"]).len();
    if let Some(msgs) = body["messages"].as_array() {
        for m in msgs {
            match &m["content"] {
                Value::String(s) => chars += s.len(),
                Value::Array(blocks) => {
                    for b in blocks {
                        chars += b["text"].as_str().map_or(0, str::len);
                    }
                }
                _ => {}
            }
        }
    }
    Json(json!({"input_tokens": (chars / 4).max(1)})).into_response()
}
