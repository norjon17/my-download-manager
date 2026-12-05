//! Loopback IPC for the browser native host (docs/plan/CONTRACTS.md, "Loopback IPC").
//! 127.0.0.1 on a random port; every request needs the bearer token from `ipc.json`, the exact
//! `Host`, and no `Origin` (browsers always send one, so web pages cannot drive the app).

use std::io::Write;
use std::path::Path;
use std::sync::Arc;

use axum::extract::{Request, State};
use axum::http::{StatusCode, header};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio_util::sync::CancellationToken;

use crate::{AddRequest, Core, Result};

struct Ipc {
    core: Arc<Core>,
    token: String,
    host: String,
}

#[derive(Deserialize)]
pub(crate) struct CaptureBody {
    pub browser: Option<String>,
    #[serde(default)]
    pub ask: bool,
    #[serde(default)]
    pub media: bool,
    pub items: Vec<AddRequest>,
}

/// Bind, write `ipc.json`, and serve until `stop` is cancelled.
pub(crate) async fn start(core: Arc<Core>, data_dir: &Path, stop: CancellationToken) -> Result<()> {
    let listener = tokio::net::TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(io)?;
    let port = listener.local_addr().map_err(io)?.port();
    let token = hex::encode(rand::random::<[u8; 32]>());
    write_info(data_dir, port, &token).map_err(io)?;
    let state = Arc::new(Ipc {
        core,
        token,
        host: format!("127.0.0.1:{port}"),
    });
    let app = Router::new()
        .route(
            "/v1/ping",
            get(|| async { Json(json!({"app": "dm", "version": env!("CARGO_PKG_VERSION")})) }),
        )
        .route("/v1/capture", post(capture))
        .route("/v1/downloads", get(downloads))
        .layer(middleware::from_fn_with_state(state.clone(), guard))
        .with_state(state);
    tokio::spawn(async move {
        if let Err(e) = axum::serve(listener, app)
            .with_graceful_shutdown(stop.cancelled_owned())
            .await
        {
            tracing::warn!("ipc server: {e}");
        }
    });
    Ok(())
}

fn io(e: std::io::Error) -> crate::CoreError {
    crate::CoreError::Other(format!("ipc: {e}"))
}

async fn guard(State(s): State<Arc<Ipc>>, req: Request, next: Next) -> Response {
    let h = req.headers();
    if h.contains_key(header::ORIGIN)
        || h.get(header::HOST).and_then(|v| v.to_str().ok()) != Some(&s.host)
    {
        return StatusCode::FORBIDDEN.into_response();
    }
    let token = h
        .get(header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.strip_prefix("Bearer "));
    if !token.is_some_and(|t| ct_eq(t.as_bytes(), s.token.as_bytes())) {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    next.run(req).await
}

async fn capture(State(s): State<Arc<Ipc>>, Json(body): Json<CaptureBody>) -> Json<Value> {
    Json(json!({"accepted": s.core.capture(body).await}))
}

async fn downloads(State(s): State<Arc<Ipc>>) -> Response {
    match s.core.list().await {
        Ok(list) => Json(list).into_response(),
        Err(e) => (StatusCode::INTERNAL_SERVER_ERROR, e.to_string()).into_response(),
    }
}

/// Constant time for equal lengths (the token length is public anyway).
fn ct_eq(a: &[u8], b: &[u8]) -> bool {
    a.len() == b.len() && a.iter().zip(b).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

/// Atomic replace so the host never reads a half-written file; user-only on unix.
// shortcut: on Windows the file inherits the per-user ACL of the app data folder; set an explicit ACL if the data dir can be shared.
fn write_info(dir: &Path, port: u16, token: &str) -> std::io::Result<()> {
    let tmp = dir.join("ipc.json.tmp");
    let _ = std::fs::remove_file(&tmp);
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(&tmp)?;
    f.write_all(
        json!({"port": port, "token": token, "pid": std::process::id()})
            .to_string()
            .as_bytes(),
    )?;
    f.sync_all()?;
    std::fs::rename(&tmp, dir.join("ipc.json"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn ct_eq_works() {
        assert!(super::ct_eq(b"abc", b"abc"));
        assert!(!super::ct_eq(b"abc", b"abd"));
        assert!(!super::ct_eq(b"abc", b"ab"));
    }
}
