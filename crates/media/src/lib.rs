//! dm-media: yt-dlp + ffmpeg runner. Programs are started with an argument list,
//! never through a shell, and verified by SHA-256 before first run when we download them.
//!
//! CONTRACT (dm-core codes against this; change only together with crates/core):

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use tokio::sync::mpsc::UnboundedSender;
use tokio_util::sync::CancellationToken;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaFormat {
    /// yt-dlp format selector that yields exactly this choice, e.g. "bv*[height<=1080]+ba/b".
    pub selector: String,
    /// Human label, e.g. "1080p H.264 60fps".
    pub label: String,
    pub height: Option<u32>,
    pub vcodec: Option<String>,
    pub fps: Option<f32>,
    pub approx_size: Option<u64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PlaylistEntry {
    pub url: String,
    pub title: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct MediaInfo {
    pub url: String,
    pub title: String,
    pub duration_secs: Option<f64>,
    pub thumbnail: Option<String>,
    /// Best first.
    pub formats: Vec<MediaFormat>,
    /// Non-empty when the URL is a playlist.
    pub entries: Vec<PlaylistEntry>,
    pub is_live: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Container { Mp4, Mkv, Webm }

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat { Mp3, M4a, Opus, Wav, Flac }

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase", tag = "mode")]
pub enum MediaChoice {
    Video { selector: String, container: Container, subtitles: bool, embed_thumbnail_and_chapters: bool },
    Audio { format: AudioFormat, kbps: u32, cover_art: bool, tags: bool, normalize: bool },
}

#[derive(Debug, Clone)]
pub enum MediaEvent {
    Progress { downloaded: u64, total: Option<u64>, speed: u64, eta_secs: Option<u64>, stage: Stage },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage { Downloading, Converting }

#[derive(Debug, thiserror::Error)]
pub enum MediaError {
    #[error("yt-dlp or ffmpeg is not available: {0}")]
    MissingTool(String),
    #[error("this site or video is not supported")]
    Unsupported,
    #[error("live streams are not supported")]
    Live,
    #[error("DRM-protected media is not supported")]
    Drm,
    #[error("cancelled")]
    Cancelled,
    #[error("{0}")]
    Failed(String),
}

/// Where helper programs live (downloaded copies go here).
#[derive(Debug, Clone)]
pub struct Tools {
    pub dir: PathBuf,
}

impl Tools {
    /// Path to yt-dlp: PATH first, else `dir`, else download a pinned release and verify it.
    pub async fn yt_dlp(&self) -> Result<PathBuf, MediaError> { todo!("media-dev") }
    /// Path to ffmpeg, same rules.
    pub async fn ffmpeg(&self) -> Result<PathBuf, MediaError> { todo!("media-dev") }
}

/// `yt-dlp -J` the page. Only call on a user action (it carries cookies).
pub async fn inspect(tools: &Tools, url: &str, cookies_header: Option<&str>) -> Result<MediaInfo, MediaError> {
    let _ = (tools, url, cookies_header);
    todo!("media-dev")
}

/// Download one media item into `out_dir`. Returns the produced file.
pub async fn download(
    tools: &Tools,
    url: &str,
    choice: &MediaChoice,
    out_dir: &Path,
    temp_dir: &Path,
    events: UnboundedSender<MediaEvent>,
    cancel: CancellationToken,
) -> Result<PathBuf, MediaError> {
    let _ = (tools, url, choice, out_dir, temp_dir, events, cancel);
    todo!("media-dev")
}

/// Convert a local file with ffmpeg. Returns the produced file (never overwrites).
pub async fn convert(
    tools: &Tools,
    input: &Path,
    format: AudioFormat,
    kbps: u32,
    events: UnboundedSender<MediaEvent>,
    cancel: CancellationToken,
) -> Result<PathBuf, MediaError> {
    let _ = (tools, input, format, kbps, events, cancel);
    todo!("media-dev")
}
