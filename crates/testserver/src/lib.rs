//! Deterministic HTTP server for tests. Owned by test-engineer / engine-dev.
//! CONTRACT: `TestServer::start(opts).await` serves a generated body of `opts.size` bytes
//! (byte i = (i % 251) as u8) at `/file.bin` and returns its base URL.

use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use axum::body::Body;
use axum::extract::State;
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::Response;
use bytes::Bytes;

#[derive(Debug, Clone, Default)]
pub struct Opts {
    pub size: u64,
    /// Answer range requests with 206 (false = always 200 full body).
    pub ranges: bool,
    /// Bytes per second per connection; None = unlimited.
    pub rate: Option<u64>,
    /// Max concurrent connections; extra ones get 503 + Retry-After: 1.
    pub max_conns: Option<u32>,
    /// Drop the connection after sending this many bytes (once per request).
    pub reset_after: Option<u64>,
    pub etag: Option<String>,
    /// Raw `Content-Disposition` header value.
    pub content_disposition: Option<String>,
    /// `Content-Type`; default `application/octet-stream`.
    pub content_type: Option<String>,
    /// Send no `Content-Length` (chunked body of unknown size).
    pub no_length: bool,
}

pub struct TestServer {
    pub base: String,
    active: Arc<AtomicU32>,
    requests: Arc<AtomicU32>,
}

struct Ctx {
    opts: Opts,
    active: Arc<AtomicU32>,
    requests: Arc<AtomicU32>,
}

impl TestServer {
    pub async fn start(opts: Opts) -> TestServer {
        let active = Arc::new(AtomicU32::new(0));
        let requests = Arc::new(AtomicU32::new(0));
        let ctx = Arc::new(Ctx {
            opts,
            active: active.clone(),
            requests: requests.clone(),
        });
        let app = axum::Router::new()
            .route("/file.bin", axum::routing::get(serve))
            .with_state(ctx);
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await.ok() });
        TestServer {
            base,
            active,
            requests,
        }
    }
    pub fn url(&self) -> String {
        format!("{}/file.bin", self.base)
    }
    /// Responses currently streaming.
    pub fn active(&self) -> u32 {
        self.active.load(Ordering::SeqCst)
    }
    /// Requests received so far (including rejected ones).
    pub fn requests(&self) -> u32 {
        self.requests.load(Ordering::SeqCst)
    }
}

/// The expected body byte at `i`.
pub fn byte_at(i: u64) -> u8 {
    (i % 251) as u8
}

const CHUNK: u64 = 16 * 1024;

/// 251 * 67 bytes (> 250 + 16 KiB): any 16 KiB window of the body is a zero-copy slice of this.
fn pattern() -> Bytes {
    static P: std::sync::OnceLock<Bytes> = std::sync::OnceLock::new();
    P.get_or_init(|| (0..251 * 67).map(byte_at).collect::<Vec<u8>>().into())
        .clone()
}

/// Decrements the active count when the response body is dropped.
struct Guard(Arc<AtomicU32>);
impl Drop for Guard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

fn parse_range(v: &str, size: u64) -> Option<(u64, u64)> {
    let (a, b) = v.strip_prefix("bytes=")?.split_once('-')?;
    let start = a.trim().parse().ok()?;
    let end = match b.trim() {
        "" => size,
        b => b.parse::<u64>().ok()?.saturating_add(1).min(size),
    };
    Some((start, end))
}

async fn serve(State(ctx): State<Arc<Ctx>>, headers: HeaderMap) -> Response {
    let o = &ctx.opts;
    ctx.requests.fetch_add(1, Ordering::SeqCst);
    let n = ctx.active.fetch_add(1, Ordering::SeqCst);
    let guard = Guard(ctx.active.clone());
    if o.max_conns.is_some_and(|m| n >= m) {
        return Response::builder()
            .status(StatusCode::SERVICE_UNAVAILABLE)
            .header(header::RETRY_AFTER, "1")
            .body(Body::empty())
            .unwrap();
    }
    let hdr = |h| {
        headers
            .get(h)
            .and_then(|v: &header::HeaderValue| v.to_str().ok())
    };
    let if_range_ok = hdr(header::IF_RANGE).is_none_or(|v| o.etag.as_deref() == Some(v));
    let range = hdr(header::RANGE)
        .filter(|_| o.ranges && if_range_ok)
        .and_then(|v| parse_range(v, o.size));

    let mut b = Response::builder().header(
        header::CONTENT_TYPE,
        o.content_type
            .as_deref()
            .unwrap_or("application/octet-stream"),
    );
    if o.ranges {
        b = b.header(header::ACCEPT_RANGES, "bytes");
    }
    if let Some(e) = &o.etag {
        b = b.header(header::ETAG, e);
    }
    if let Some(d) = &o.content_disposition {
        b = b.header(header::CONTENT_DISPOSITION, d);
    }
    let (start, end) = match range {
        Some((s, _)) if s >= o.size => {
            return b
                .status(StatusCode::RANGE_NOT_SATISFIABLE)
                .header(header::CONTENT_RANGE, format!("bytes */{}", o.size))
                .body(Body::empty())
                .unwrap();
        }
        Some((s, e)) => {
            b = b.status(StatusCode::PARTIAL_CONTENT).header(
                header::CONTENT_RANGE,
                format!("bytes {s}-{}/{}", e - 1, o.size),
            );
            (s, e)
        }
        None => (0, o.size),
    };
    if !o.no_length {
        b = b.header(header::CONTENT_LENGTH, end - start);
    }

    let (rate, reset) = (o.rate, o.reset_after);
    let body =
        futures_util::stream::unfold((start, 0u64, guard), move |(pos, sent, g)| async move {
            if pos >= end {
                return None;
            }
            if reset.is_some_and(|r| sent >= r) {
                // An errored body makes hyper abort the connection mid-response.
                let err = std::io::Error::new(std::io::ErrorKind::ConnectionReset, "test reset");
                return Some((Err(err), (end, sent, g)));
            }
            let mut n = (end - pos).min(CHUNK);
            if let Some(r) = reset {
                n = n.min(r - sent);
            }
            if let Some(r) = rate {
                n = n.min((r / 20).max(1));
                tokio::time::sleep(Duration::from_secs_f64(n as f64 / r as f64)).await;
            }
            let off = (pos % 251) as usize;
            Some((
                Ok(pattern().slice(off..off + n as usize)),
                (pos + n, sent + n, g),
            ))
        });
    b.body(Body::from_stream(body)).unwrap()
}
