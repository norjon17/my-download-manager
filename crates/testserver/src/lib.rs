//! Deterministic HTTP server for tests. Owned by test-engineer / engine-dev.
//! CONTRACT: `TestServer::start(opts).await` serves a generated body of `opts.size` bytes
//! (byte i = (i % 251) as u8) at `/file.bin` and returns its base URL.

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
}

pub struct TestServer {
    pub base: String,
}

impl TestServer {
    pub async fn start(opts: Opts) -> TestServer {
        let _ = opts;
        todo!("test-engineer")
    }
    pub fn url(&self) -> String {
        format!("{}/file.bin", self.base)
    }
}

/// The expected body byte at `i`.
pub fn byte_at(i: u64) -> u8 {
    (i % 251) as u8
}
