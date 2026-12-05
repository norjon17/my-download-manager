//! dm-core: owns all state (SQLite is the single source of truth), runs queues and the
//! scheduler on top of dm-engine / dm-media, and serves the loopback IPC for the browser.
//!
//! CONTRACT (app/src-tauri and crates/native-host code against this):
//! - `Core::open` loads state; downloads that were running come back Queued (with their
//!   resume data) and their queue restarts them; ones the user paused stay Paused.
//! - Every state change is broadcast as a `CoreEvent`.
//! - IPC: see `ipc` module docs. `ipc.json` = {"port":u16,"token":"<64 hex>","pid":u32} in data_dir.
//! - Call `shutdown` before exit (it also stops the background tasks).

pub mod model;
pub use model::*;

mod ipc;
mod rules;
mod store;

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use chrono::Datelike;
use dm_engine::{Event, Hosts, Job, Limiter};
use dm_media::{MediaChoice, MediaError, MediaEvent, Stage, Tools};
use tokio::sync::{Notify, broadcast, mpsc, oneshot};
use tokio_util::sync::CancellationToken;

use rules::{category_dir, category_for, name_from_url, part_path, unique_name};
use store::Store;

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
    /// Run the weekly helper-program update check (`Settings::auto_update_tools`). Uses the network.
    pub tool_updates: bool,
}

/// How often the automatic helper-program check runs.
const TOOLS_CHECK_EVERY_MS: i64 = 7 * 24 * 3600 * 1000;

const MAIN_QUEUE: Id = 1;
const RETRY_DELAY: Duration = Duration::from_secs(30);
const AFTER_DONE_SECS: u32 = 60;
const CAPTURE_WAIT: Duration = Duration::from_secs(120);

/// Why a running job was cancelled; the first reason wins.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Stop {
    Pause,
    Requeue,
    Remove,
    Shutdown,
}

struct Running {
    queue_id: Id,
    cancel: CancellationToken,
    /// Cancelled once the job's final state is in the DB.
    finished: CancellationToken,
    limiter: Arc<Limiter>,
    stop: Mutex<Option<Stop>>,
}

impl Running {
    fn halt(&self, why: Stop) {
        self.stop.lock().unwrap().get_or_insert(why);
        self.cancel.cancel();
    }
    async fn halt_wait(&self, why: Stop) {
        self.halt(why);
        self.finished.cancelled().await;
    }
}

enum Outcome {
    Done(PathBuf),
    /// `reset` = drop resume data (the partial bytes are useless).
    Failed {
        msg: String,
        transient: bool,
        reset: bool,
    },
    Cancelled,
}

fn failed(msg: impl ToString) -> Outcome {
    Outcome::Failed {
        msg: msg.to_string(),
        transient: false,
        reset: false,
    }
}

/// In-memory session state. Never held across an await.
#[derive(Default)]
struct State {
    jobs: HashMap<Id, Arc<Running>>,
    live: HashMap<Id, ProgressTick>,
    dirty: bool,
    /// Request headers (cookies...) for this session only; never stored.
    headers: HashMap<Id, Vec<(String, String)>>,
    /// Resumed by the user: start even if its queue is not running.
    forced: HashSet<Id>,
    retries: HashMap<Id, u32>,
    not_before: HashMap<Id, Instant>,
    captures: HashMap<String, oneshot::Sender<bool>>,
    after_done: Option<CancellationToken>,
    /// Running queues that had work; finishing it triggers after-done.
    busy_queues: HashSet<Id>,
    last_minute: String,
}

pub struct Core {
    store: Arc<Store>,
    data_dir: PathBuf,
    tools: Tools,
    events: broadcast::Sender<CoreEvent>,
    hosts: Hosts,
    global: Arc<Limiter>,
    st: Mutex<State>,
    kick: Notify,
    stop: CancellationToken,
    ipc: bool,
}

impl Core {
    pub async fn open(config: Config) -> Result<Arc<Core>> {
        std::fs::create_dir_all(&config.data_dir)
            .map_err(|e| CoreError::Other(format!("data folder: {e}")))?;
        // History holds signed URLs and referrers; other local users must not read it.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ =
                std::fs::set_permissions(&config.data_dir, std::fs::Permissions::from_mode(0o700));
        }
        let path = config.data_dir.join("dm.sqlite");
        let dl = config.download_dir.clone();
        let (store, settings) = blocking(move || {
            let s = Store::open(&path)?;
            let settings = match s.settings()? {
                Some(x) => x,
                None => {
                    let x = rules::default_settings(&dl);
                    s.put_settings(&x)?;
                    x
                }
            };
            // Interrupted jobs keep their Resume and go back to their queue.
            for st in [Status::Downloading, Status::Converting] {
                for d in s.downloads(Some(st))? {
                    s.update(d.id, |d, _| d.status = Status::Queued)?;
                }
            }
            Ok((s, settings))
        })
        .await?;
        let core = Arc::new(Core {
            store: Arc::new(store),
            tools: Tools {
                dir: config.data_dir.join("tools"),
            },
            data_dir: config.data_dir.clone(),
            events: broadcast::channel(1024).0,
            hosts: Hosts::default(),
            global: Arc::new(Limiter::new(settings.speed_limit)),
            st: Mutex::new(State::default()),
            kick: Notify::new(),
            stop: CancellationToken::new(),
            ipc: config.ipc,
        });
        if config.ipc {
            ipc::start(core.clone(), &config.data_dir, core.stop.clone()).await?;
        }
        tokio::spawn(core.clone().main_loop());
        tokio::spawn(core.clone().progress_loop());
        if config.tool_updates {
            tokio::spawn(core.clone().tools_loop());
        }
        Ok(core)
    }

    pub fn subscribe(&self) -> broadcast::Receiver<CoreEvent> {
        self.events.subscribe()
    }

    pub async fn list(&self) -> Result<Vec<Download>> {
        let v = self.db(|s| s.downloads(None)).await?;
        Ok(v.into_iter().map(|d| self.live(d)).collect())
    }

    pub async fn get(&self, id: Id) -> Result<Download> {
        let d = self.db(move |s| s.get(id)).await?;
        Ok(self.live(d))
    }

    /// Probe a URL for the Capture / New download dialog.
    pub async fn probe(&self, url: &str, headers: Vec<(String, String)>) -> Result<ProbeInfo> {
        check_url(url)?;
        let p = dm_engine::probe(url, &headers).await?;
        let s = self.settings().await?;
        let name = p
            .file_name
            .clone()
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| name_from_url(&p.final_url));
        let category = category_for(&s, &name);
        let dir = category_dir(&s, &category);
        let all = self.list().await?;
        let file = unique_name(Path::new(&dir), &name, &taken(&all, &dir));
        Ok(ProbeInfo {
            url: url.to_string(),
            size: p.size,
            resumable: p.resumable,
            content_type: p.content_type,
            category,
            suggested_path: Path::new(&dir).join(file).to_string_lossy().into_owned(),
            duplicate_of: all
                .into_iter()
                .rev()
                .find(|d| d.status == Status::Completed && d.file_name == name),
            file_name: name,
        })
    }

    pub async fn add(&self, req: AddRequest) -> Result<Download> {
        check_url(&req.url)?;
        let s = self.settings().await?;
        let queue_id = req.queue_id.unwrap_or(MAIN_QUEUE);
        if !self.queues().await?.iter().any(|q| q.id == queue_id) {
            return Err(CoreError::Invalid(format!("no queue {queue_id}")));
        }
        let mut kind = req.kind.unwrap_or(Kind::File);
        let (mut name, mut size, mut resumable) = (
            req.file_name
                .filter(|n| !n.trim().is_empty())
                .map(|n| dm_engine::sanitize_file_name(&n)),
            None,
            None,
        );
        if let Kind::Media { name: stem, .. } = &mut kind {
            *stem = name.clone(); // always the sanitized file_name, never the caller's kind
        }
        if name.as_deref().is_none_or(|n| n.trim().is_empty()) && kind == Kind::File {
            // Learn the server's name (Content-Disposition) and size; offline adds still work.
            if let Ok(Ok(p)) = tokio::time::timeout(
                Duration::from_secs(10),
                dm_engine::probe(&req.url, &req.headers),
            )
            .await
            {
                (name, size, resumable) = (p.file_name, p.size, Some(p.resumable));
            }
        }
        let name = name
            .filter(|n| !n.trim().is_empty())
            .unwrap_or_else(|| name_from_url(&req.url));
        let category = req.category.unwrap_or_else(|| match &kind {
            Kind::Media {
                choice: MediaChoice::Audio { .. },
                ..
            } => "Music".into(),
            Kind::Media { .. } => "Video".into(),
            Kind::File => category_for(&s, &name),
        });
        let dir = req
            .dir
            .filter(|d| !d.trim().is_empty())
            .unwrap_or_else(|| category_dir(&s, &category));
        let all = self.db(|s| s.downloads(None)).await?;
        let d = Download {
            id: 0,
            url: req.url,
            kind,
            file_name: unique_name(Path::new(&dir), &name, &taken(&all, &dir)),
            dir,
            path: None,
            category,
            queue_id,
            status: if req.start {
                Status::Queued
            } else {
                Status::Paused
            },
            size,
            downloaded: 0,
            speed: 0,
            eta_secs: None,
            active_connections: 0,
            max_connections: s.connections,
            speed_limit: None,
            resumable,
            error: None,
            description: req.description,
            referrer: req.referrer,
            added_at: now_ms(),
            finished_at: None,
            segments: vec![],
        };
        let d = self.db(move |s| s.insert(&d)).await?;
        if !req.headers.is_empty() {
            self.lock().headers.insert(d.id, req.headers);
        }
        self.emit(CoreEvent::Added {
            download: d.clone(),
        });
        self.kick.notify_one();
        Ok(d)
    }

    pub async fn pause(&self, id: Id) -> Result<()> {
        let run = {
            let mut st = self.lock();
            st.forced.remove(&id);
            st.not_before.remove(&id);
            st.retries.remove(&id);
            st.jobs.get(&id).cloned()
        };
        if let Some(r) = run {
            r.halt_wait(Stop::Pause).await;
            return Ok(());
        }
        let d = self
            .db(move |s| {
                s.update(id, |d, _| {
                    if d.status == Status::Queued {
                        d.status = Status::Paused
                    }
                })
            })
            .await?;
        self.emit_updated(d);
        Ok(())
    }

    pub async fn resume(&self, id: Id) -> Result<()> {
        if self.lock().jobs.contains_key(&id) {
            return Ok(());
        }
        let d = self
            .db(move |s| {
                s.update(id, |d, _| {
                    if matches!(d.status, Status::Paused | Status::Failed | Status::Queued) {
                        d.status = Status::Queued;
                        d.error = None;
                    }
                })
            })
            .await?;
        if d.status == Status::Queued {
            let mut st = self.lock();
            st.forced.insert(id);
            st.not_before.remove(&id);
            st.retries.remove(&id);
        }
        self.emit_updated(d);
        self.kick.notify_one();
        Ok(())
    }

    /// Never deletes a completed file unless `delete_file`.
    pub async fn remove(&self, id: Id, delete_file: bool) -> Result<()> {
        let run = self.lock().jobs.get(&id).cloned();
        if let Some(r) = run {
            r.halt_wait(Stop::Remove).await;
        }
        let d = self
            .db(move |s| {
                let d = s.get(id)?;
                s.delete(id)?;
                Ok(d)
            })
            .await?;
        if d.status != Status::Completed {
            let _ = std::fs::remove_file(part_path(&d.dir, &d.file_name));
        }
        let _ = std::fs::remove_dir_all(self.partial_dir(id));
        let _ = std::fs::remove_dir_all(stage_dir(&d));
        if let (true, Some(p)) = (delete_file, &d.path) {
            let _ = std::fs::remove_file(p);
        }
        {
            let mut st = self.lock();
            st.headers.remove(&id);
            st.forced.remove(&id);
            st.retries.remove(&id);
            st.not_before.remove(&id);
        }
        self.emit(CoreEvent::Removed { id });
        Ok(())
    }

    pub async fn pause_all(&self) -> Result<()> {
        for d in self.list().await? {
            if matches!(
                d.status,
                Status::Queued | Status::Downloading | Status::Converting
            ) {
                self.pause(d.id).await?;
            }
        }
        Ok(())
    }

    pub async fn resume_all(&self) -> Result<()> {
        for d in self.list().await? {
            if matches!(d.status, Status::Paused | Status::Failed) {
                self.resume(d.id).await?;
            }
        }
        Ok(())
    }

    /// Swap an expired link; refused if the new one is a different file.
    pub async fn change_url(&self, id: Id, url: String) -> Result<()> {
        check_url(&url)?;
        let d = self.get(id).await?;
        let headers = self.lock().headers.get(&id).cloned().unwrap_or_default();
        let p = dm_engine::probe(&url, &headers).await?;
        // shortcut: dm_engine::Probe has no ETag, so only the size is compared; add `etag` to Probe to check both.
        if d.size.is_some() && p.size.is_some() && d.size != p.size {
            return Err(CoreError::Invalid(
                "the new link is a different file (size differs)".into(),
            ));
        }
        let run = self.lock().jobs.get(&id).cloned();
        if let Some(r) = &run {
            r.halt_wait(Stop::Requeue).await;
        }
        let d = self
            .db(move |s| {
                s.update(id, |d, r| {
                    d.url = url;
                    if let Some(r) = r {
                        r.url = p.final_url;
                    }
                })
            })
            .await?;
        self.emit_updated(d);
        self.kick.notify_one();
        Ok(())
    }

    pub async fn set_download_limit(&self, id: Id, bytes_per_sec: Option<u64>) -> Result<()> {
        let d = self
            .db(move |s| s.update(id, |d, _| d.speed_limit = bytes_per_sec))
            .await?;
        if let Some(r) = self.lock().jobs.get(&id) {
            r.limiter.set_rate(bytes_per_sec);
        }
        self.emit_updated(d);
        Ok(())
    }

    // shortcut: the engine cannot change connections mid-run; the new count applies on the next start/resume.
    pub async fn set_connections(&self, id: Id, n: u32) -> Result<()> {
        if !(1..=32).contains(&n) {
            return Err(CoreError::Invalid("connections must be 1..=32".into()));
        }
        let d = self
            .db(move |s| s.update(id, |d, _| d.max_connections = n))
            .await?;
        self.emit_updated(d);
        Ok(())
    }

    pub async fn settings(&self) -> Result<Settings> {
        self.db(|s| s.settings()?.ok_or(CoreError::NotFound)).await
    }

    pub async fn set_settings(&self, s: Settings) -> Result<Settings> {
        if !(1..=32).contains(&s.connections) {
            return Err(CoreError::Invalid("connections must be 1..=32".into()));
        }
        if s.download_dir.trim().is_empty() {
            return Err(CoreError::Invalid("download folder is empty".into()));
        }
        let mut s = s;
        // core-owned: a UI holding an older copy must not roll it back
        s.tools_checked_at = self.settings().await?.tools_checked_at;
        let c = s.clone();
        self.db(move |st| st.put_settings(&c)).await?;
        self.global.set_rate(s.speed_limit);
        self.emit(CoreEvent::SettingsChanged {
            settings: s.clone(),
        });
        Ok(s)
    }

    pub async fn queues(&self) -> Result<Vec<Queue>> {
        self.db(|s| s.queues()).await
    }

    /// `q.id` <= 0 (or unknown) creates a queue.
    // shortcut: lowering max_concurrent does not stop jobs already running; it applies as they finish.
    pub async fn save_queue(&self, q: Queue) -> Result<Queue> {
        if q.name.trim().is_empty() || q.max_concurrent == 0 {
            return Err(CoreError::Invalid(
                "queue needs a name and max_concurrent >= 1".into(),
            ));
        }
        let bad_schedule = |s: &Schedule| {
            !rules::valid_hm(&s.start)
                || s.stop.as_deref().is_some_and(|t| !rules::valid_hm(t))
                || s.days.iter().any(|d| *d > 6)
        };
        if q.schedule.as_ref().is_some_and(bad_schedule) {
            return Err(CoreError::Invalid(
                "schedule times are HH:MM and days 0..=6".into(),
            ));
        }
        let q = self.db(move |s| s.put_queue(q)).await?;
        self.queues_changed().await?;
        self.kick.notify_one();
        Ok(q)
    }

    pub async fn start_queue(&self, id: Id) -> Result<()> {
        self.set_running(id, true).await?;
        self.kick.notify_one();
        Ok(())
    }

    /// Running items go back to Queued and continue when the queue starts again.
    pub async fn stop_queue(&self, id: Id) -> Result<()> {
        self.set_running(id, false).await?;
        let runs: Vec<_> = self
            .lock()
            .jobs
            .values()
            .filter(|r| r.queue_id == id)
            .cloned()
            .collect();
        for r in runs {
            r.halt_wait(Stop::Requeue).await;
        }
        Ok(())
    }

    pub async fn cancel_after_done(&self) -> Result<()> {
        if let Some(t) = self.lock().after_done.take() {
            t.cancel();
        }
        Ok(())
    }

    /// Video: inspect a page with yt-dlp (user action only).
    /// `cookie`: the browser's Cookie header for this page (from a capture), never stored.
    pub async fn media_inspect(
        &self,
        url: &str,
        cookie: Option<&str>,
    ) -> Result<dm_media::MediaInfo> {
        check_url(url)?;
        Ok(dm_media::inspect(&self.tools, url, cookie).await?)
    }

    /// Convert a local file; shows up as a download row with status Converting.
    pub async fn convert(
        &self,
        input: &Path,
        format: dm_media::AudioFormat,
        kbps: u32,
    ) -> Result<Download> {
        if !input.is_file() {
            return Err(CoreError::Invalid(format!(
                "not a file: {}",
                input.display()
            )));
        }
        let input = std::fs::canonicalize(input).map_err(|e| CoreError::Invalid(e.to_string()))?;
        // A file:// URL marks the row as a conversion (see `is_convert`).
        let url = url::Url::from_file_path(&input)
            .map_err(|_| CoreError::Invalid("bad path".into()))?
            .to_string();
        let d = Download {
            id: 0,
            url,
            kind: Kind::Media {
                choice: MediaChoice::Audio {
                    format,
                    kbps,
                    cover_art: true,
                    tags: true,
                    normalize: false,
                },
                name: None,
            },
            file_name: input
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned(),
            dir: input
                .parent()
                .unwrap_or(Path::new(""))
                .to_string_lossy()
                .into_owned(),
            path: None,
            category: "Music".into(),
            queue_id: MAIN_QUEUE,
            status: Status::Queued,
            size: std::fs::metadata(&input).ok().map(|m| m.len()),
            downloaded: 0,
            speed: 0,
            eta_secs: None,
            active_connections: 0,
            max_connections: 1,
            speed_limit: None,
            resumable: None,
            error: None,
            description: None,
            referrer: None,
            added_at: now_ms(),
            finished_at: None,
            segments: vec![],
        };
        let d = self.db(move |s| s.insert(&d)).await?;
        self.lock().forced.insert(d.id);
        self.emit(CoreEvent::Added {
            download: d.clone(),
        });
        self.kick.notify_one();
        Ok(d)
    }

    /// Which copy of yt-dlp / ffmpeg / deno is in use (Settings → Video → Components).
    pub fn tools_status(&self) -> Vec<dm_media::ToolStatus> {
        self.tools.status()
    }

    /// Check GitHub for newer helper programs and install the verified ones (the Settings button).
    /// Fails with `MediaError::Busy` while a video job runs.
    pub async fn update_tools(&self) -> Result<dm_media::UpdateReport> {
        let report = self.tools.update().await?;
        self.tools_checked(&report).await?;
        Ok(report)
    }

    /// Delete updated copies; the built-in ones are used again.
    pub async fn reset_tools(&self) -> Result<Vec<dm_media::ToolStatus>> {
        self.tools.reset().await?;
        tracing::info!("helper programs reset to the built-in copies");
        Ok(self.tools.status())
    }

    async fn tools_checked(&self, report: &dm_media::UpdateReport) -> Result<()> {
        for u in &report.updated {
            tracing::info!("{} updated to {}", u.name, u.version);
            self.emit(CoreEvent::ToolUpdated {
                name: u.name.clone(),
                version: u.version.clone(),
            });
        }
        for e in &report.errors {
            tracing::warn!("tool update: {e}");
        }
        let mut s = self.settings().await?;
        s.tools_checked_at = Some(now_ms());
        let c = s.clone();
        self.db(move |st| st.put_settings(&c)).await?;
        self.emit(CoreEvent::SettingsChanged { settings: s });
        Ok(())
    }

    /// At start and every 15 minutes: run the weekly check when it is due. A running video
    /// job defers it to the next round.
    async fn tools_loop(self: Arc<Self>) {
        let mut every = tokio::time::interval(Duration::from_secs(15 * 60));
        loop {
            tokio::select! {
                _ = self.stop.cancelled() => return,
                _ = every.tick() => {}
            }
            match self.settings().await {
                Ok(s) if tools_check_due(&s, now_ms()) => {}
                _ => continue,
            }
            tracing::info!("checking for helper program updates");
            match self.update_tools().await {
                Err(CoreError::Media(MediaError::Busy)) => {
                    tracing::info!("tool update deferred: a video job is running")
                }
                Err(e) => tracing::warn!("tool update check: {e}"),
                Ok(_) => {}
            }
        }
    }

    /// Answer to a `CoreEvent::Capture` (accepted = the browser cancels its own download).
    pub async fn answer_capture(&self, request_id: &str, accepted: bool) -> Result<()> {
        let tx = self
            .lock()
            .captures
            .remove(request_id)
            .ok_or(CoreError::NotFound)?;
        let _ = tx.send(accepted);
        Ok(())
    }

    /// Stop running downloads (their final checkpoints are saved; they resume on the next
    /// open) and the background tasks. Call before the app exits.
    pub async fn shutdown(&self) {
        self.stop.cancel();
        let runs: Vec<_> = self.lock().jobs.values().cloned().collect();
        for r in &runs {
            r.halt(Stop::Shutdown);
        }
        for r in runs {
            r.finished.cancelled().await;
        }
        if self.ipc {
            let _ = std::fs::remove_file(self.data_dir.join("ipc.json"));
        }
    }

    // ---- IPC ----

    /// `/v1/capture`: true = we took the download (the browser cancels its own).
    pub(crate) async fn capture(&self, mut b: ipc::CaptureBody) -> bool {
        // The browser side may only suggest what to fetch; where and how is the user's call.
        for it in &mut b.items {
            it.dir = None;
            it.kind = None;
            it.queue_id = None;
            it.category = None;
        }
        if b.items.is_empty() || !self.settings().await.is_ok_and(|s| s.browser_integration) {
            return false;
        }
        // Media pages always need the user's format choice.
        if b.ask || b.media {
            let request_id = hex::encode(rand::random::<[u8; 16]>());
            let (tx, rx) = oneshot::channel();
            self.lock().captures.insert(request_id.clone(), tx);
            let request = CaptureRequest {
                request_id: request_id.clone(),
                browser: b.browser,
                items: b.items,
                media: b.media,
            };
            let shown = self.events.send(CoreEvent::Capture { request }).is_ok();
            let answer = if shown {
                tokio::time::timeout(CAPTURE_WAIT, rx)
                    .await
                    .ok()
                    .and_then(|r| r.ok())
            } else {
                None
            };
            self.lock().captures.remove(&request_id);
            return answer == Some(true);
        }
        let mut ok = true;
        for mut it in b.items {
            it.start = true;
            if let Err(e) = self.add(it).await {
                tracing::warn!("capture add failed: {e}");
                ok = false;
            }
        }
        ok
    }

    // ---- internals ----

    fn lock(&self) -> MutexGuard<'_, State> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn emit(&self, e: CoreEvent) {
        let _ = self.events.send(e);
    }

    fn emit_updated(&self, d: Download) {
        self.emit(CoreEvent::Updated {
            download: self.live(d),
        });
    }

    async fn queues_changed(&self) -> Result<()> {
        let queues = self.queues().await?;
        self.emit(CoreEvent::QueuesChanged { queues });
        Ok(())
    }

    async fn db<T: Send + 'static>(
        &self,
        f: impl FnOnce(&Store) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        let s = self.store.clone();
        blocking(move || f(&s)).await
    }

    fn partial_dir(&self, id: Id) -> PathBuf {
        self.data_dir.join("partial").join(id.to_string())
    }

    /// Overlay live progress on a stored row.
    fn live(&self, mut d: Download) -> Download {
        if let Some(t) = self.lock().live.get(&d.id) {
            d.downloaded = t.downloaded;
            d.size = t.size.or(d.size);
            d.speed = t.speed;
            d.eta_secs = t.eta_secs;
            d.active_connections = t.active_connections;
            if !t.segments.is_empty() {
                d.segments = t.segments.clone();
            }
        }
        d
    }

    fn set_live(&self, t: ProgressTick) {
        let mut st = self.lock();
        st.live.insert(t.id, t);
        st.dirty = true;
    }

    async fn set_running(&self, id: Id, running: bool) -> Result<()> {
        let mut q = self
            .queues()
            .await?
            .into_iter()
            .find(|q| q.id == id)
            .ok_or(CoreError::NotFound)?;
        q.running = running;
        self.db(move |s| s.put_queue(q)).await?;
        self.queues_changed().await
    }

    async fn main_loop(self: Arc<Self>) {
        loop {
            if let Err(e) = self.step().await {
                tracing::warn!("queue loop: {e}");
            }
            tokio::select! {
                _ = self.stop.cancelled() => break,
                _ = self.kick.notified() => {}
                _ = tokio::time::sleep(Duration::from_secs(1)) => {}
            }
        }
    }

    async fn step(self: &Arc<Self>) -> Result<()> {
        self.run_schedules().await?;
        self.pump().await
    }

    /// Start/stop scheduled queues once per local minute.
    // shortcut: a start/stop minute missed while the machine slept is skipped; catch up on wake if users ask.
    async fn run_schedules(&self) -> Result<()> {
        let now = chrono::Local::now();
        let minute = now.format("%H:%M").to_string();
        if std::mem::replace(&mut self.lock().last_minute, minute.clone()) == minute {
            return Ok(());
        }
        let day = now.weekday().num_days_from_sunday() as u8;
        for q in self.queues().await? {
            let Some(s) = &q.schedule else { continue };
            if !q.running && s.start == minute && rules::day_matches(s, day) {
                self.start_queue(q.id).await?;
            } else if q.running && s.stop.as_deref() == Some(minute.as_str()) {
                self.stop_queue(q.id).await?;
            }
        }
        Ok(())
    }

    /// Start Queued items of running queues up to `max_concurrent`; detect finished queues.
    async fn pump(self: &Arc<Self>) -> Result<()> {
        // Snapshot jobs before reading the DB: a job that ends in between already wrote its new status.
        let busy: HashMap<Id, Id> = self
            .lock()
            .jobs
            .iter()
            .map(|(id, r)| (*id, r.queue_id))
            .collect();
        let queues = self.queues().await?;
        let queued = self.db(|s| s.downloads(Some(Status::Queued))).await?;
        let now = Instant::now();
        let mut running: HashMap<Id, u32> = HashMap::new();
        for q in busy.values() {
            *running.entry(*q).or_default() += 1;
        }
        let mut pending = running.clone();
        let (start, finished) = {
            let mut st = self.lock();
            let mut start = vec![];
            for d in queued {
                if busy.contains_key(&d.id) {
                    continue;
                }
                *pending.entry(d.queue_id).or_default() += 1;
                let Some(q) = queues.iter().find(|q| q.id == d.queue_id) else {
                    continue;
                };
                let n = running.entry(q.id).or_default();
                if (q.running || st.forced.contains(&d.id))
                    && *n < q.max_concurrent.max(1)
                    && st.not_before.get(&d.id).is_none_or(|t| *t <= now)
                {
                    *n += 1;
                    start.push(d);
                }
            }
            let mut finished = vec![];
            for q in queues.iter().filter(|q| q.running) {
                if pending.get(&q.id).copied().unwrap_or(0) > 0 {
                    st.busy_queues.insert(q.id);
                } else {
                    let had_work = st.busy_queues.remove(&q.id);
                    // A scheduled run also ends when it starts with nothing to do.
                    if had_work || q.schedule.is_some() {
                        finished.push((q.clone(), had_work));
                    }
                }
            }
            (start, finished)
        };
        for (q, had_work) in finished {
            if q.schedule.is_some() {
                self.set_running(q.id, false).await?; // a scheduled run ends when its list is done
            }
            if had_work && q.after_done != AfterDone::Nothing {
                self.after_done(q.after_done);
            }
        }
        for d in start {
            self.start_job(d).await;
        }
        Ok(())
    }

    async fn start_job(self: &Arc<Self>, d: Download) {
        let id = d.id;
        let run = Arc::new(Running {
            queue_id: d.queue_id,
            cancel: CancellationToken::new(),
            finished: CancellationToken::new(),
            limiter: Arc::new(Limiter::new(d.speed_limit)),
            stop: Mutex::new(None),
        });
        // Register before the status write so a concurrent pause/remove always finds the job.
        self.lock().jobs.insert(id, run.clone());
        let status = if is_convert(&d) {
            Status::Converting
        } else {
            Status::Downloading
        };
        let r = if self.stop.is_cancelled() {
            Err(CoreError::Other("shutting down".into()))
        } else {
            self.db(move |s| {
                s.update(id, |d, _| {
                    if d.status == Status::Queued {
                        d.status = status;
                        d.error = None;
                    }
                })
            })
            .await
        };
        match r {
            Ok(d) if d.status == status => {
                {
                    let mut st = self.lock();
                    st.forced.remove(&id);
                    st.not_before.remove(&id);
                }
                self.emit_updated(d.clone());
                tokio::spawn(self.clone().job(d, run));
            }
            _ => {
                self.lock().jobs.remove(&id);
                run.finished.cancel();
            }
        }
    }

    async fn job(self: Arc<Self>, d: Download, run: Arc<Running>) {
        let outcome = if run.cancel.is_cancelled() {
            Outcome::Cancelled
        } else {
            match &d.kind {
                Kind::File => self.run_file(&d, &run).await,
                Kind::Media { choice, name } => {
                    self.run_media(&d, choice, name.as_deref(), &run).await
                }
            }
        };
        self.finish(&d, &run, outcome).await;
    }

    async fn run_file(self: &Arc<Self>, d: &Download, run: &Running) -> Outcome {
        let id = d.id;
        let part = part_path(&d.dir, &d.file_name);
        if let Err(e) = std::fs::create_dir_all(&d.dir) {
            return failed(format!("cannot create {}: {e}", d.dir));
        }
        let resume = match self.db(move |s| s.resume(id)).await {
            Ok(r) => r,
            Err(e) => return failed(e),
        };
        let mut headers = self.lock().headers.get(&id).cloned().unwrap_or_default();
        let has_referer = headers
            .iter()
            .any(|(k, _)| k.eq_ignore_ascii_case("referer"));
        if let Some(r) = d.referrer.as_ref().filter(|_| !has_referer) {
            headers.push(("Referer".into(), r.clone()));
        }
        let job = Job {
            url: d.url.clone(),
            headers,
            part_path: part.clone(),
            connections: d.max_connections.clamp(1, 32),
        };
        let (tx, mut rx) = mpsc::unbounded_channel();
        let limiters = vec![run.limiter.clone(), self.global.clone()];
        let fut = dm_engine::run(
            job,
            resume,
            limiters,
            self.hosts.clone(),
            tx,
            run.cancel.clone(),
        );
        tokio::pin!(fut);
        let r = loop {
            tokio::select! {
                r = &mut fut => break r,
                Some(ev) = rx.recv() => self.on_engine_event(id, ev).await,
            }
        };
        // Events sent before `run` returned (the final checkpoint) are saved before we report the end.
        while let Ok(ev) = rx.try_recv() {
            self.on_engine_event(id, ev).await;
        }
        match r {
            Ok(_) => match dm_engine::finalize(&part, &Path::new(&d.dir).join(&d.file_name)) {
                Ok(p) => Outcome::Done(p),
                Err(e) => failed(format!("cannot rename the finished file: {e}")),
            },
            Err(dm_engine::Error::Cancelled) => Outcome::Cancelled,
            Err(e @ dm_engine::Error::FileChanged) => {
                let _ = std::fs::remove_file(&part);
                Outcome::Failed {
                    msg: e.to_string(),
                    transient: false,
                    reset: true,
                }
            }
            Err(e) => Outcome::Failed {
                msg: e.to_string(),
                transient: e.is_transient(),
                reset: false,
            },
        }
    }

    async fn on_engine_event(&self, id: Id, ev: Event) {
        let r = match ev {
            Event::Progress {
                downloaded,
                total,
                speed,
                active_connections,
                segments,
            } => {
                let eta_secs = eta(downloaded, total, speed);
                self.set_live(ProgressTick {
                    id,
                    downloaded,
                    size: total,
                    speed,
                    eta_secs,
                    active_connections,
                    segments,
                });
                return;
            }
            Event::Checkpoint(r) => self
                .db(move |s| {
                    s.update(id, |d, slot| {
                        d.downloaded = r.segments.iter().map(|s| s.done).sum();
                        d.size = r.size.or(d.size);
                        *slot = Some(r);
                    })
                })
                .await
                .map(drop),
            Event::Probed(p) => self
                .db(move |s| {
                    s.update(id, |d, _| {
                        d.size = p.size.or(d.size);
                        d.resumable = Some(p.resumable);
                    })
                })
                .await
                .map(|d| self.emit_updated(d)),
            Event::Retrying {
                attempt, reason, ..
            } => {
                tracing::info!(id, attempt, "retrying: {reason}");
                return;
            }
        };
        if let Err(e) = r {
            tracing::warn!(id, "saving progress: {e}");
        }
    }

    /// yt-dlp download or, for `file://` rows, an ffmpeg conversion.
    async fn run_media(
        self: &Arc<Self>,
        d: &Download,
        choice: &MediaChoice,
        name: Option<&str>,
        run: &Running,
    ) -> Outcome {
        let id = d.id;
        let tmp = self.partial_dir(id);
        let stage = stage_dir(d);
        let cookie = self.lock().headers.get(&id).and_then(|h| {
            h.iter()
                .find(|(k, _)| k.eq_ignore_ascii_case("cookie"))
                .map(|(_, v)| v.clone())
        });
        let mut converting = is_convert(d);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let fut = async {
            if is_convert(d) {
                let input = url::Url::parse(&d.url)
                    .ok()
                    .and_then(|u| u.to_file_path().ok());
                let (Some(input), MediaChoice::Audio { format, kbps, .. }) = (input, choice) else {
                    return Err(MediaError::Failed("bad conversion row".into()));
                };
                dm_media::convert(&self.tools, &input, *format, *kbps, tx, run.cancel.clone()).await
            } else {
                std::fs::create_dir_all(&stage)
                    .and_then(|_| std::fs::create_dir_all(&tmp))
                    .map_err(|e| MediaError::Failed(e.to_string()))?;
                let p = dm_media::download(
                    &self.tools,
                    &d.url,
                    cookie.as_deref(),
                    choice,
                    name,
                    &stage,
                    &tmp,
                    tx,
                    run.cancel.clone(),
                )
                .await?;
                rules::publish(&stage, &p, Path::new(&d.dir))
                    .map_err(|e| MediaError::Failed(format!("can't move the finished file: {e}")))
            }
        };
        tokio::pin!(fut);
        let r = loop {
            tokio::select! {
                r = &mut fut => break r,
                Some(MediaEvent::Progress { downloaded, total, speed, eta_secs, stage }) = rx.recv() => {
                    self.set_live(ProgressTick { id, downloaded, size: total, speed, eta_secs, active_connections: 1, segments: vec![] });
                    if stage == Stage::Converting && !converting {
                        converting = true;
                        if let Ok(d) = self.db(move |s| s.update(id, |d, _| d.status = Status::Converting)).await {
                            self.emit_updated(d);
                        }
                    }
                }
            }
        };
        let out = match r {
            Ok(p) => Outcome::Done(p),
            Err(MediaError::Cancelled) => {
                let _ = std::fs::remove_dir(&stage); // only when empty: a finished file waits there for the resume
                return Outcome::Cancelled; // keep temp files for the resume
            }
            Err(e) => {
                let _ = std::fs::remove_dir_all(&stage);
                failed(e)
            }
        };
        let _ = std::fs::remove_dir_all(&tmp);
        out
    }

    /// Persist the end state of a job, then release it.
    async fn finish(self: &Arc<Self>, d: &Download, run: &Running, outcome: Outcome) {
        let id = d.id;
        let stop = *run.stop.lock().unwrap();
        let max_retries = self.settings().await.map_or(5, |s| s.max_retries);
        let retry = match &outcome {
            Outcome::Failed {
                transient: true, ..
            } if stop.is_none() => {
                let mut st = self.lock();
                let n = st.retries.entry(id).or_insert(0);
                *n += 1;
                let again = *n <= max_retries;
                if again {
                    st.not_before.insert(id, Instant::now() + RETRY_DELAY);
                }
                again
            }
            _ => false,
        };
        let done = matches!(outcome, Outcome::Done(_));
        if let Outcome::Done(p) = &outcome
            && !is_convert(d)
        {
            dm_engine::mark_from_internet(p, &d.url);
        }
        let saved = if stop == Some(Stop::Remove) {
            None
        } else {
            let r = self
                .db(move |s| {
                    s.update(id, |d, resume| match outcome {
                        Outcome::Done(p) => {
                            d.status = Status::Completed;
                            d.file_name = p
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into_owned();
                            d.size = std::fs::metadata(&p).ok().map(|m| m.len()).or(d.size);
                            d.downloaded = d.size.unwrap_or(d.downloaded);
                            d.path = Some(p.to_string_lossy().into_owned());
                            d.finished_at = Some(now_ms());
                            d.error = None;
                            *resume = None;
                        }
                        // Left as Downloading: the next open requeues it with its Resume.
                        _ if stop == Some(Stop::Shutdown) => {}
                        _ if stop == Some(Stop::Requeue) => d.status = Status::Queued,
                        Outcome::Cancelled | Outcome::Failed { .. }
                            if stop == Some(Stop::Pause) =>
                        {
                            d.status = Status::Paused
                        }
                        Outcome::Failed { msg, reset, .. } => {
                            if retry {
                                d.status = Status::Queued;
                                d.error = Some(format!(
                                    "{msg} (retrying in {} s)",
                                    RETRY_DELAY.as_secs()
                                ));
                            } else {
                                d.status = Status::Failed;
                                d.error = Some(msg);
                            }
                            if reset {
                                *resume = None;
                                d.downloaded = 0;
                            }
                        }
                        Outcome::Cancelled => d.status = Status::Paused,
                    })
                })
                .await;
            if let Err(e) = &r {
                tracing::warn!(id, "saving job end: {e}");
            }
            r.ok()
        };
        {
            let mut st = self.lock();
            st.jobs.remove(&id);
            st.live.remove(&id);
            st.dirty = true;
            if done {
                st.retries.remove(&id);
            }
        }
        if let Some(d) = saved {
            self.emit_updated(d);
        }
        run.finished.cancel();
        self.kick.notify_one();
    }

    async fn progress_loop(self: Arc<Self>) {
        let mut every = tokio::time::interval(Duration::from_millis(250));
        loop {
            tokio::select! {
                _ = self.stop.cancelled() => break,
                _ = every.tick() => {}
            }
            let ev = {
                let mut st = self.lock();
                if !std::mem::take(&mut st.dirty) {
                    continue;
                }
                let ticks: Vec<_> = st.live.values().cloned().collect();
                let total_speed = ticks.iter().map(|t| t.speed).sum();
                CoreEvent::Progress { ticks, total_speed }
            };
            self.emit(ev);
        }
    }

    /// Countdown, then the OS power action, unless `cancel_after_done` or shutdown.
    fn after_done(&self, action: AfterDone) {
        let token = CancellationToken::new();
        if let Some(old) = self.lock().after_done.replace(token.clone()) {
            old.cancel();
        }
        self.emit(CoreEvent::AfterDonePending {
            action,
            seconds: AFTER_DONE_SECS,
        });
        let stop = self.stop.clone();
        tokio::spawn(async move {
            tokio::select! {
                _ = tokio::time::sleep(Duration::from_secs(AFTER_DONE_SECS.into())) => {}
                _ = token.cancelled() => return,
                _ = stop.cancelled() => return,
            }
            let spawned = power_command(action)
                .map(|(cmd, args)| std::process::Command::new(program(cmd)).args(args).spawn());
            if let Some(Err(e)) = spawned {
                tracing::warn!("after-done action: {e}");
            }
        });
    }
}

/// Windows searches the app's own folder before System32 (a planted `shutdown.exe` next to a
/// portable build would run), so name System32 explicitly there.
fn program(name: &str) -> std::path::PathBuf {
    if cfg!(windows) {
        std::path::PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
            .join("System32")
            .join(format!("{name}.exe"))
    } else {
        name.into()
    }
}

/// Program + args (never a shell string) for the after-done action on this OS.
fn power_command(action: AfterDone) -> Option<(&'static str, &'static [&'static str])> {
    Some(match action {
        AfterDone::Nothing => return None,
        AfterDone::Shutdown if cfg!(windows) => ("shutdown", &["/s", "/t", "0"]),
        AfterDone::Sleep if cfg!(windows) => {
            ("rundll32", &["powrprof.dll,SetSuspendState", "0,1,0"])
        }
        AfterDone::Shutdown if cfg!(target_os = "macos") => (
            "osascript",
            &["-e", "tell app \"System Events\" to shut down"],
        ),
        AfterDone::Sleep if cfg!(target_os = "macos") => ("pmset", &["sleepnow"]),
        AfterDone::Shutdown => ("systemctl", &["poweroff"]),
        AfterDone::Sleep => ("systemctl", &["suspend"]),
    })
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    tokio::task::spawn_blocking(f)
        .await
        .map_err(|e| CoreError::Other(e.to_string()))?
}

fn check_url(url: &str) -> Result<()> {
    match url::Url::parse(url) {
        Ok(u) if matches!(u.scheme(), "http" | "https") => Ok(()),
        _ => Err(CoreError::Invalid(format!("not an http(s) URL: {url}"))),
    }
}

/// yt-dlp's output folder for a media job, inside the target folder so the final move is a rename.
fn stage_dir(d: &Download) -> PathBuf {
    Path::new(&d.dir).join(format!(".dm-{}", d.id))
}

fn is_convert(d: &Download) -> bool {
    d.url.starts_with("file:")
}

/// File names of unfinished downloads in `dir` (they will claim that name).
fn taken(all: &[Download], dir: &str) -> HashSet<String> {
    all.iter()
        .filter(|d| d.dir == dir && d.status != Status::Completed)
        .map(|d| d.file_name.clone())
        .collect()
}

fn eta(done: u64, total: Option<u64>, speed: u64) -> Option<u64> {
    let t = total?;
    (speed > 0).then(|| t.saturating_sub(done) / speed)
}

/// The automatic check is on and the last one is a week old (or never ran, or the clock jumped back).
fn tools_check_due(s: &Settings, now: i64) -> bool {
    s.auto_update_tools
        && s.tools_checked_at
            .is_none_or(|t| now - t >= TOOLS_CHECK_EVERY_MS || t > now)
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn power_commands_exist() {
        assert!(power_command(AfterDone::Nothing).is_none());
        assert!(power_command(AfterDone::Shutdown).is_some());
        assert!(power_command(AfterDone::Sleep).is_some());
    }

    #[test]
    fn eta_math() {
        assert_eq!(eta(50, Some(150), 10), Some(10));
        assert_eq!(eta(50, Some(150), 0), None);
        assert_eq!(eta(50, None, 10), None);
    }

    #[test]
    fn tools_check_is_weekly_and_optional() {
        let mut s = rules::default_settings(Path::new("/tmp"));
        let now = 1_800_000_000_000;
        assert!(tools_check_due(&s, now), "never checked");
        s.tools_checked_at = Some(now - TOOLS_CHECK_EVERY_MS + 60_000);
        assert!(!tools_check_due(&s, now), "checked 6.99 days ago");
        s.tools_checked_at = Some(now - TOOLS_CHECK_EVERY_MS);
        assert!(tools_check_due(&s, now), "a week ago");
        s.tools_checked_at = Some(now + 3_600_000);
        assert!(tools_check_due(&s, now), "clock went back");
        s.auto_update_tools = false;
        assert!(!tools_check_due(&s, now), "switch off: manual button only");
    }

    /// Settings saved before these fields existed turn the automatic update on.
    #[test]
    fn old_settings_default_to_auto_update() {
        let mut v = serde_json::to_value(rules::default_settings(Path::new("/tmp"))).unwrap();
        let o = v.as_object_mut().unwrap();
        o.remove("autoUpdateTools");
        o.remove("toolsCheckedAt");
        let s: Settings = serde_json::from_value(v).unwrap();
        assert!(s.auto_update_tools && s.tools_checked_at.is_none());
    }
}
