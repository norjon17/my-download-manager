//! Shared data model. Serialized as camelCase JSON to the UI (Tauri), the IPC API and
//! the browser host. The TypeScript mirror is app/src/api/types.ts: keep them in sync.

use dm_engine::Segment;
use dm_media::MediaChoice;
use serde::{Deserialize, Serialize};

pub type Id = i64;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Queued,
    Downloading,
    Converting,
    Paused,
    Completed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", tag = "type")]
pub enum Kind {
    File,
    Media {
        choice: MediaChoice,
        /// Sanitized file name stem from `AddRequest.file_name` (core sets it; yt-dlp adds the extension).
        /// None: "title [id]".
        #[serde(default, skip_serializing_if = "Option::is_none")]
        name: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Download {
    pub id: Id,
    pub url: String,
    pub kind: Kind,
    pub file_name: String,
    /// Folder the finished file goes to.
    pub dir: String,
    /// Full path once completed.
    pub path: Option<String>,
    pub category: String,
    pub queue_id: Id,
    pub status: Status,
    pub size: Option<u64>,
    pub downloaded: u64,
    /// Bytes/s, 0 when not running.
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub active_connections: u32,
    pub max_connections: u32,
    /// Per-download limit in bytes/s.
    pub speed_limit: Option<u64>,
    pub resumable: Option<bool>,
    pub error: Option<String>,
    pub description: Option<String>,
    pub referrer: Option<String>,
    /// Unix milliseconds.
    pub added_at: i64,
    pub finished_at: Option<i64>,
    /// Live segment map (empty unless running or paused with resume data).
    pub segments: Vec<Segment>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AddRequest {
    pub url: String,
    /// Default: Kind::File.
    pub kind: Option<Kind>,
    /// Default: from the server / URL. For `Kind::Media`: the stem without extension, else "title [id]".
    pub file_name: Option<String>,
    /// Default: the category's folder.
    pub dir: Option<String>,
    /// Default: by extension.
    pub category: Option<String>,
    /// Default: main queue (id 1).
    pub queue_id: Option<Id>,
    /// false = add paused ("Download later").
    pub start: bool,
    pub description: Option<String>,
    pub referrer: Option<String>,
    /// Request headers for this session only (Cookie, User-Agent...). Never stored.
    #[serde(default)]
    pub headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProbeInfo {
    pub url: String,
    pub file_name: String,
    pub size: Option<u64>,
    pub resumable: bool,
    pub content_type: Option<String>,
    pub category: String,
    /// Where it would be saved with the current rules.
    pub suggested_path: String,
    /// A previous download with the same file name, if any.
    pub duplicate_of: Option<Download>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum AfterDone {
    #[default]
    Nothing,
    Sleep,
    Shutdown,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Schedule {
    /// "HH:MM" local time.
    pub start: String,
    pub stop: Option<String>,
    /// 0 = Sunday .. 6 = Saturday. Empty = every day.
    pub days: Vec<u8>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Queue {
    pub id: Id,
    pub name: String,
    pub max_concurrent: u32,
    /// None = runs whenever it has items (the main queue).
    pub schedule: Option<Schedule>,
    pub running: bool,
    pub after_done: AfterDone,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Category {
    pub name: String,
    /// Lower-case extensions without dot.
    pub extensions: Vec<String>,
    pub dir: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Settings {
    pub download_dir: String,
    pub categories: Vec<Category>,
    /// Connections per download (1..=32), default 8.
    pub connections: u32,
    /// Global limit, bytes/s.
    pub speed_limit: Option<u64>,
    pub max_retries: u32,
    pub clipboard_watch: bool,
    pub notify_on_complete: bool,
    pub browser_integration: bool,
    /// Opaque UI preferences (theme, glass, accent, density, motion, text size).
    pub ui: serde_json::Value,
    /// Weekly: install newer verified yt-dlp / ffmpeg / deno (Settings → Video → Components).
    #[serde(default = "yes")]
    pub auto_update_tools: bool,
    /// Last update check, ms since epoch. Written by core only.
    #[serde(default)]
    pub tools_checked_at: Option<i64>,
}

fn yes() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProgressTick {
    pub id: Id,
    pub downloaded: u64,
    pub size: Option<u64>,
    pub speed: u64,
    pub eta_secs: Option<u64>,
    pub active_connections: u32,
    pub segments: Vec<Segment>,
}

/// A capture from the browser waiting for the user (Capture dialog).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureRequest {
    pub request_id: String,
    pub browser: Option<String>,
    pub items: Vec<AddRequest>,
    /// true = open the Video dialog for items[0].url instead of the Capture dialog.
    #[serde(default)]
    pub media: bool,
}

/// Everything the UI needs to stay live. Emitted to Tauri as event "dm://event".
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "type"
)]
pub enum CoreEvent {
    Added {
        download: Download,
    },
    Updated {
        download: Download,
    },
    Removed {
        id: Id,
    },
    /// Batched, ~4 Hz. `total_speed` is the sum over all running downloads.
    Progress {
        ticks: Vec<ProgressTick>,
        total_speed: u64,
    },
    QueuesChanged {
        queues: Vec<Queue>,
    },
    SettingsChanged {
        settings: Settings,
    },
    Capture {
        request: CaptureRequest,
    },
    /// e.g. shut down in 60 s; UI shows a cancel countdown.
    AfterDonePending {
        action: AfterDone,
        seconds: u32,
    },
    /// A helper program was updated (UI shows "yt-dlp updated to 2026.12.01").
    ToolUpdated {
        name: String,
        version: String,
    },
}

#[cfg(test)]
mod event_shape {
    use super::*;

    /// The UI reads `totalSpeed` (app/src/api/types.ts); rename_all alone would leave `total_speed`.
    #[test]
    fn progress_fields_are_camel_case() {
        let ev = CoreEvent::Progress {
            ticks: vec![],
            total_speed: 5,
        };
        let json = serde_json::to_string(&ev).unwrap();
        assert_eq!(json, r#"{"type":"progress","ticks":[],"totalSpeed":5}"#);
    }
}
