//! One HTTP request: client per connection, status classification, response facts.

use std::time::Duration;

use reqwest::header::{self, HeaderMap};
use reqwest::{Client, Response};

use crate::{Error, Probe, names};

/// A failed attempt plus what the retry logic needs to know.
pub struct Fail {
    pub err: Error,
    pub retry_after: Option<Duration>,
    /// The server refused this connection (429/503/connect error): maybe too many connections.
    pub throttle: bool,
}

impl From<Error> for Fail {
    fn from(err: Error) -> Fail {
        Fail {
            err,
            retry_after: None,
            throttle: false,
        }
    }
}

/// HTTP/1.1 only, so every worker is its own TCP connection.
pub fn client() -> Result<Client, Error> {
    Client::builder()
        .http1_only()
        .no_gzip()
        .user_agent(concat!("dm/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()
        .map_err(|e| Error::Other(e.to_string()))
}

pub fn net(e: reqwest::Error) -> Error {
    let mut s = e.to_string();
    let mut src = std::error::Error::source(&e);
    while let Some(x) = src {
        s = format!("{s}: {x}");
        src = x.source();
    }
    Error::Network(s)
}

/// GET `url`. `range` = (start, exclusive end or `u64::MAX` for open); `size` = expected total
/// (set for data requests after the probe, so a mismatch means the file changed).
pub async fn get(
    client: &Client,
    url: &str,
    headers: &[(String, String)],
    range: Option<(u64, u64)>,
    if_range: Option<&str>,
    size: Option<u64>,
) -> Result<Response, Fail> {
    let mut rb = client.get(url).header(header::ACCEPT_ENCODING, "identity");
    for (k, v) in headers {
        rb = rb.header(k, v);
    }
    if let Some((a, b)) = range {
        let r = if b == u64::MAX {
            format!("bytes={a}-")
        } else {
            format!("bytes={a}-{}", b - 1)
        };
        rb = rb.header(header::RANGE, r);
        if let Some(v) = if_range {
            rb = rb.header(header::IF_RANGE, v);
        }
    }
    let resp = rb.send().await.map_err(|e| Fail {
        throttle: e.is_connect(),
        ..Fail::from(net(e))
    })?;
    let status = resp.status().as_u16();
    match (status, range) {
        (206, Some((a, _))) => match content_range(resp.headers()) {
            Some((start, total)) if start == a && (size.is_none() || total == size) => Ok(resp),
            Some((_, total)) if size.is_some() && total != size => Err(Error::FileChanged.into()),
            _ => Err(Error::Other("server sent the wrong byte range".into()).into()),
        },
        // A ranged request after the probe got the whole file: If-Range failed or ranges stopped working.
        (200, Some(_)) if size.is_some() => Err(Error::FileChanged.into()),
        (200..=299, _) => Ok(resp),
        _ => Err(Fail {
            err: Error::Http(status),
            retry_after: retry_after(resp.headers()),
            throttle: matches!(status, 429 | 503),
        }),
    }
}

/// `Content-Range: bytes a-b/total` → (a, total). `total` is None for `*`.
fn content_range(h: &HeaderMap) -> Option<(u64, Option<u64>)> {
    let v = h.get(header::CONTENT_RANGE)?.to_str().ok()?;
    let (range, total) = v.strip_prefix("bytes ")?.split_once('/')?;
    let start = range.split_once('-')?.0.trim().parse().ok()?;
    Some((start, total.trim().parse().ok()))
}

// shortcut: only delta-seconds; HTTP-date Retry-After falls back to backoff. Add httpdate if servers need it.
fn retry_after(h: &HeaderMap) -> Option<Duration> {
    let s: u64 = h
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some(Duration::from_secs(s.min(300)))
}

pub fn header_str(h: &HeaderMap, k: header::HeaderName) -> Option<String> {
    h.get(k)
        .map(|v| String::from_utf8_lossy(v.as_bytes()).into_owned())
}

/// Facts from the first response, plus (etag, last_modified).
pub fn describe(resp: &Response) -> (Probe, Option<String>, Option<String>) {
    let h = resp.headers();
    let (size, resumable) = match content_range(h) {
        Some((0, Some(total))) if resp.status() == 206 => (Some(total), true),
        _ if resp.status() == 206 => (None, false),
        _ => (resp.content_length(), false),
    };
    let file_name = header_str(h, header::CONTENT_DISPOSITION)
        .and_then(|v| names::disposition_name(&v))
        .or_else(|| names::url_name(resp.url()))
        .map(|n| names::sanitize_file_name(&n));
    let probe = Probe {
        size,
        resumable,
        file_name,
        content_type: header_str(h, header::CONTENT_TYPE),
        final_url: resp.url().to_string(),
    };
    (
        probe,
        header_str(h, header::ETAG),
        header_str(h, header::LAST_MODIFIED),
    )
}

/// HTML where the URL names a non-page file (`.zip`, `.bin`...) is a login or error page.
pub fn is_web_page(p: &Probe) -> bool {
    let html = p
        .content_type
        .as_deref()
        .is_some_and(|t| t.trim_start().to_ascii_lowercase().starts_with("text/html"));
    let ext = url::Url::parse(&p.final_url)
        .ok()
        .and_then(|u| names::url_name(&u))
        .and_then(|n| n.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()));
    let page = [
        "htm", "html", "xhtml", "shtml", "php", "asp", "aspx", "jsp", "cgi", "pl",
    ];
    html && ext.is_some_and(|e| !page.contains(&e.as_str()))
}
