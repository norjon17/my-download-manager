//! dm-engine: fetches one URL into one sparse `.part` file with N connections.
//!
//! CONTRACT (dm-core codes against this; change only together with crates/core):
//! - `run` downloads `job.url` into `job.part_path`, resuming from `resume` when given.
//! - It sends `Event`s while running; `Event::Checkpoint` carries state that is safe to
//!   persist (data is fsynced before the checkpoint is emitted).
//! - `finalize` renames the finished `.part` file to its final name without replacing
//!   an existing file.
//! - Cookies and auth headers live only in `Job::headers`; they are never part of `Resume`.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

mod download;
mod http;
mod limiter;
mod names;
mod planner;
pub use limiter::Limiter;

/// What to download.
#[derive(Debug, Clone)]
pub struct Job {
    pub url: String,
    /// Extra request headers (Cookie, Referer, User-Agent, Authorization...). Never persisted.
    pub headers: Vec<(String, String)>,
    /// Where bytes are written, e.g. `.../file.zip.dmpart`.
    pub part_path: PathBuf,
    /// Maximum parallel connections (1..=32).
    pub connections: u32,
}

/// One byte range of the file. `end` is exclusive; bytes `start..start+done` are on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Segment {
    pub start: u64,
    pub end: u64,
    pub done: u64,
}

/// Persistable resume state. Safe to store as JSON.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Resume {
    /// Final URL after redirects.
    pub url: String,
    pub size: Option<u64>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    /// Empty when the server does not support ranges (restart from zero on resume).
    pub segments: Vec<Segment>,
}

/// Facts learned from the first response.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Probe {
    pub size: Option<u64>,
    pub resumable: bool,
    /// From Content-Disposition, else the URL path; already sanitized for the file system.
    pub file_name: Option<String>,
    pub content_type: Option<String>,
    pub final_url: String,
}

#[derive(Debug, Clone)]
pub enum Event {
    Probed(Probe),
    /// Sent at most ~4 times per second.
    Progress {
        downloaded: u64,
        total: Option<u64>,
        /// Bytes per second, smoothed.
        speed: u64,
        active_connections: u32,
        segments: Vec<Segment>,
    },
    Checkpoint(Resume),
    /// A transient error; the engine is retrying on its own.
    Retrying {
        attempt: u32,
        delay_ms: u64,
        reason: String,
    },
}

#[derive(Debug, Clone)]
pub struct Finished {
    pub size: u64,
    pub resume: Resume,
}

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("cancelled")]
    Cancelled,
    #[error("server answered HTTP {0}")]
    Http(u16),
    #[error("the file changed on the server; restart the download")]
    FileChanged,
    #[error("the server sent a web page instead of the file")]
    GotWebPage,
    #[error("not enough disk space")]
    DiskFull,
    #[error("network error: {0}")]
    Network(String),
    #[error("disk error: {0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Other(String),
}

impl Error {
    /// True when a later retry (e.g. by a queue) could succeed.
    pub fn is_transient(&self) -> bool {
        match self {
            Error::Network(_) => true,
            Error::Http(code) => matches!(code, 408 | 425 | 429 | 500 | 502 | 503 | 504),
            _ => false,
        }
    }
}

/// Shared per-host knowledge (learned connection caps). Clone and share across jobs.
#[derive(Clone, Default)]
pub struct Hosts(pub(crate) Arc<std::sync::Mutex<std::collections::HashMap<String, u32>>>);

impl Hosts {
    /// Learned connection cap for `host` (the URL's host name, without port), if any.
    pub fn cap(&self, host: &str) -> Option<u32> {
        self.0.lock().unwrap().get(host).copied()
    }
}

/// Probe a URL without downloading the body (used by the capture dialog).
/// Sends `GET Range: bytes=0-0` and drops the body.
pub async fn probe(url: &str, headers: &[(String, String)]) -> Result<Probe, Error> {
    let resp = http::get(&http::client()?, url, headers, Some((0, 1)), None, None)
        .await
        .map_err(|f| f.err)?;
    let (p, ..) = http::describe(&resp);
    if http::is_web_page(&p) {
        return Err(Error::GotWebPage);
    }
    Ok(p)
}

/// Download (or resume) a job. `limiters` are applied in order, e.g. [per-download, global].
pub async fn run(
    job: Job,
    resume: Option<Resume>,
    limiters: Vec<Arc<Limiter>>,
    hosts: Hosts,
    events: UnboundedSender<Event>,
    cancel: CancellationToken,
) -> Result<Finished, Error> {
    download::run(job, resume, limiters, hosts, events, cancel).await
}

/// Rename `part` to `dest`; if `dest` exists, use `name (1).ext`, `name (2).ext`...
/// Returns the path actually used. Never replaces an existing file.
pub fn finalize(part: &Path, dest: &Path) -> std::io::Result<PathBuf> {
    names::finalize(part, dest)
}

/// Make a string safe as a file name on Windows, macOS and Linux.
pub fn sanitize_file_name(name: &str) -> String {
    names::sanitize_file_name(name)
}

/// Tag a finished file as downloaded from the internet, as browsers do, so SmartScreen and
/// Gatekeeper still check it before it runs. Best effort: file systems without support skip it.
pub fn mark_from_internet(path: &Path, url: &str) {
    #[cfg(windows)]
    {
        let ads = format!("{}:Zone.Identifier", path.display());
        let _ = std::fs::write(
            ads,
            format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={url}\r\n"),
        );
    }
    #[cfg(target_os = "macos")]
    {
        let secs = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let _ = std::process::Command::new("/usr/bin/xattr")
            .args(["-w", "com.apple.quarantine"])
            .arg(format!("0081;{secs:x};Download Manager;"))
            .arg(path)
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
    let _ = (path, url);
}

#[cfg(all(test, target_os = "macos"))]
mod mark_tests {
    #[test]
    fn quarantine_xattr_is_set() {
        let t = tempfile::tempdir().unwrap();
        let f = t.path().join("a.exe");
        std::fs::write(&f, b"x").unwrap();
        super::mark_from_internet(&f, "https://x.test/a.exe");
        let out = std::process::Command::new("/usr/bin/xattr")
            .args(["-p", "com.apple.quarantine"])
            .arg(&f)
            .output()
            .unwrap();
        assert!(String::from_utf8_lossy(&out.stdout).starts_with("0081;"));
    }
}
