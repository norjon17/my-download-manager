//! dm-core: owns all state (SQLite is the single source of truth), runs queues and the
//! scheduler on top of dm-engine / dm-media, and serves the loopback IPC for the browser.
//!
//! CONTRACT (app/src-tauri and crates/native-host code against this):
//! - `Core::open` loads state; downloads that were running come back Paused... then the
//!   main queue resumes them unless the user paused them.
//! - Every state change is broadcast as a `CoreEvent`.
//! - IPC: see `ipc` module docs. `ipc.json` = {"port":u16,"token":"<64 hex>"} in data_dir.

pub mod model;
pub use model::*;

use std::path::{Path, PathBuf};
use std::sync::Arc;

use tokio::sync::broadcast;

#[derive(Debug, thiserror::Error)]
pub enum CoreError {
    #[error("not found")]
    NotFound,
    #[error("invalid input: {0}")]
    Invalid(String),
    #[error(transparent)]
    Engine(#[from] dm_engine::Error),
    #[error(transparent)]
    Media(#[from] dm_media::MediaError),
    #[error("database: {0}")]
    Db(String),
    #[error("{0}")]
    Other(String),
}

impl serde::Serialize for CoreError {
    fn serialize<S: serde::Serializer>(&self, s: S) -> std::result::Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_string())
    }
}

pub type Result<T> = std::result::Result<T, CoreError>;

/// Paths and host hooks given by the shell.
pub struct Config {
    /// App data folder (db, ipc.json, tools/, partial media).
    pub data_dir: PathBuf,
    /// Default download folder (e.g. ~/Downloads).
    pub download_dir: PathBuf,
    /// Start the loopback IPC server for the browser host.
    pub ipc: bool,
}

pub struct Core {
    _private: (),
}

impl Core {
    pub async fn open(config: Config) -> Result<Arc<Core>> { let _ = config; todo!("core-dev") }
    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> { todo!("core-dev") }

    pub async fn list(&self) -> Result<Vec<Download>> { todo!("core-dev") }
    pub async fn get(&self, id: Id) -> Result<Download> { let _ = id; todo!("core-dev") }
    /// Probe a URL for the Capture / New download dialog.
    pub async fn probe(&self, url: &str, headers: Vec<(String, String)>) -> Result<ProbeInfo> { let _ = (url, headers); todo!("core-dev") }
    pub async fn add(&self, req: AddRequest) -> Result<Download> { let _ = req; todo!("core-dev") }
    pub async fn pause(&self, id: Id) -> Result<()> { let _ = id; todo!("core-dev") }
    pub async fn resume(&self, id: Id) -> Result<()> { let _ = id; todo!("core-dev") }
    /// Never deletes a completed file unless `delete_file`.
    pub async fn remove(&self, id: Id, delete_file: bool) -> Result<()> { let _ = (id, delete_file); todo!("core-dev") }
    pub async fn pause_all(&self) -> Result<()> { todo!("core-dev") }
    pub async fn resume_all(&self) -> Result<()> { todo!("core-dev") }
    /// Swap an expired link; refused if the new one is a different file.
    pub async fn change_url(&self, id: Id, url: String) -> Result<()> { let _ = (id, url); todo!("core-dev") }
    pub async fn set_download_limit(&self, id: Id, bytes_per_sec: Option<u64>) -> Result<()> { let _ = (id, bytes_per_sec); todo!("core-dev") }
    pub async fn set_connections(&self, id: Id, n: u32) -> Result<()> { let _ = (id, n); todo!("core-dev") }

    pub async fn settings(&self) -> Result<Settings> { todo!("core-dev") }
    pub async fn set_settings(&self, s: Settings) -> Result<Settings> { let _ = s; todo!("core-dev") }

    pub async fn queues(&self) -> Result<Vec<Queue>> { todo!("core-dev") }
    pub async fn save_queue(&self, q: Queue) -> Result<Queue> { let _ = q; todo!("core-dev") }
    pub async fn start_queue(&self, id: Id) -> Result<()> { let _ = id; todo!("core-dev") }
    pub async fn stop_queue(&self, id: Id) -> Result<()> { let _ = id; todo!("core-dev") }
    pub async fn cancel_after_done(&self) -> Result<()> { todo!("core-dev") }

    /// Video: inspect a page with yt-dlp (user action only).
    pub async fn media_inspect(&self, url: &str) -> Result<dm_media::MediaInfo> { let _ = url; todo!("core-dev") }
    /// Convert a local file; shows up as a download row with status Converting.
    pub async fn convert(&self, input: &Path, format: dm_media::AudioFormat, kbps: u32) -> Result<Download> { let _ = (input, format, kbps); todo!("core-dev") }

    /// Answer to a `CoreEvent::Capture` (accepted = the browser cancels its own download).
    pub async fn answer_capture(&self, request_id: &str, accepted: bool) -> Result<()> { let _ = (request_id, accepted); todo!("core-dev") }

    /// Pause running downloads and flush state. Call before the app exits.
    pub async fn shutdown(&self) { todo!("core-dev") }
}
