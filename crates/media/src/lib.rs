//! dm-media: yt-dlp + ffmpeg runner. Programs are started with an argument list,
//! never through a shell, and verified by SHA-256 before first run when we download them.
//!
//! CONTRACT (dm-core codes against this; change only together with crates/core):

mod parse;
mod tools;

pub use tools::{TOOL_NAMES, ToolSource, ToolStatus, ToolUpdate, UpdateReport};

use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, BufReader};
use tokio::process::{Child, Command};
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
pub enum Container {
    Mp4,
    Mkv,
    Webm,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum AudioFormat {
    Mp3,
    M4a,
    Opus,
    Wav,
    Flac,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
// rename_all names the variants; rename_all_fields the fields inside them (the UI sends camelCase).
#[serde(
    rename_all = "camelCase",
    rename_all_fields = "camelCase",
    tag = "mode"
)]
pub enum MediaChoice {
    Video {
        selector: String,
        container: Container,
        subtitles: bool,
        #[serde(alias = "embed_thumbnail_and_chapters")] // rows saved before 0.1.0 fix
        embed_thumbnail_and_chapters: bool,
    },
    Audio {
        format: AudioFormat,
        kbps: u32,
        #[serde(alias = "cover_art")] // rows saved before 0.1.0 fix
        cover_art: bool,
        tags: bool,
        normalize: bool,
    },
}

#[derive(Debug, Clone)]
pub enum MediaEvent {
    Progress {
        downloaded: u64,
        total: Option<u64>,
        speed: u64,
        eta_secs: Option<u64>,
        stage: Stage,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    Downloading,
    Converting,
}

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
    #[error("a video job is running; try again when it finishes")]
    Busy,
    #[error("{0}")]
    Failed(String),
}

/// Where helper programs live (downloaded copies go here).
#[derive(Debug, Clone)]
pub struct Tools {
    pub dir: PathBuf,
}

/// `yt-dlp -J` the page. Only call on a user action (it carries cookies).
/// `cookies`: the browser's `Cookie` header value for `url`; it never appears in argv.
pub async fn inspect(
    tools: &Tools,
    url: &str,
    cookies: Option<&str>,
) -> Result<MediaInfo, MediaError> {
    check_url(url)?;
    let _busy = tools::in_use().await;
    let (yt, deno) = (tools.yt_dlp().await?, tools.deno());
    let (yt, deno) = (&yt, deno.as_deref());
    let once = |cookies| async move {
        let mut cmd = command(yt);
        cmd.args([
            "--ignore-config",
            "-J",
            "--no-warnings",
            "--flat-playlist",
            "--no-playlist",
        ]);
        js_runtime(&mut cmd, deno);
        let _jar = CookieFile::add_to(&mut cmd, &std::env::temp_dir(), url, cookies)?; // deleted on drop
        cmd.arg("--").arg(url).output().await.map_err(spawn_err)
    };
    let mut out = once(cookies).await?;
    if !out.status.success()
        && cookies.is_some()
        && parse::no_formats(&String::from_utf8_lossy(&out.stderr))
    {
        tracing::warn!("yt-dlp found no formats with the browser's cookies; retrying without them");
        out = once(None).await?;
    }
    if !out.status.success() {
        return Err(parse::friendly_error(&String::from_utf8_lossy(&out.stderr)));
    }
    parse::parse_info(&String::from_utf8_lossy(&out.stdout), url)
}

/// yt-dlp needs a JS runtime for YouTube's challenges: only ever our deno, by absolute path.
fn js_runtime(cmd: &mut Command, deno: Option<&Path>) {
    cmd.arg("--no-js-runtimes"); // never a deno (or node) found on PATH
    if let Some(d) = deno {
        cmd.arg("--js-runtimes").arg(prefixed("deno:", d));
    }
}

/// Download one media item into `out_dir`. Returns the produced file.
/// `name`: file name stem (yt-dlp adds the extension; a trailing one matching `choice` is dropped),
/// else "title [id]". The caller sanitizes it. yt-dlp never overwrites (`--no-overwrites`), so give
/// each job its own `out_dir` and move the file out with a collision-free rename.
/// Partial files stay in `temp_dir` on cancel/failure, so calling again with the same `temp_dir` resumes.
/// Progress: bytes; video and audio streams are summed, so `total` grows when the audio stream starts.
/// `cookies`: the browser's `Cookie` header value for `url`; written to a 0600 file in `temp_dir`
/// for yt-dlp (never argv) and deleted when this returns, cancelled or not.
#[allow(clippy::too_many_arguments)] // the contract shape core codes against
pub async fn download(
    tools: &Tools,
    url: &str,
    cookies: Option<&str>,
    choice: &MediaChoice,
    name: Option<&str>,
    out_dir: &Path,
    temp_dir: &Path,
    events: UnboundedSender<MediaEvent>,
    cancel: CancellationToken,
) -> Result<PathBuf, MediaError> {
    check_url(url)?;
    let _busy = tools::in_use().await;
    let (yt, ffmpeg, deno) = (tools.yt_dlp().await?, tools.ffmpeg().await?, tools.deno());
    let once = |cookies| {
        let mut cmd = command(&yt);
        cmd.args([
            "--ignore-config",
            "--no-playlist",
            "--newline",
            "--progress",
            "--no-overwrites",
            "-N",
            "8",
        ])
        .args([
            "--progress-template",
            parse::DL_TEMPLATE,
            "--progress-template",
            parse::PP_TEMPLATE,
            "--print",
            parse::FILE_PRINT,
        ])
        .arg("-o")
        .arg(output_template(name, choice))
        .arg("-P")
        .arg(prefixed("temp:", temp_dir))
        .arg("-P")
        .arg(prefixed("home:", out_dir))
        .arg("--ffmpeg-location")
        .arg(&ffmpeg)
        .args(parse::choice_args(choice));
        js_runtime(&mut cmd, deno.as_deref());
        let jar = CookieFile::add_to(&mut cmd, temp_dir, url, cookies);
        cmd.arg("--").arg(url);
        let events = &events;
        let cancel = &cancel;
        async move {
            let _jar = jar?; // deleted on drop
            let (mut progress, mut file, mut log) =
                (parse::DlProgress::default(), None, VecDeque::new());
            let status = run(cmd, cancel, |line| match progress.feed(line) {
                Some(parse::DlLine::Event(e)) => drop(events.send(e)),
                Some(parse::DlLine::File(f)) => file = Some(f),
                None => remember(&mut log, line),
            })
            .await?;
            Ok::<_, MediaError>((status, file, log))
        }
    };
    let (mut status, mut file, mut log) = once(cookies).await?;
    if !status.success()
        && cookies.is_some()
        && parse::no_formats(&Vec::from(log.clone()).join("\n"))
    {
        tracing::warn!("yt-dlp found no formats with the browser's cookies; retrying without them");
        (status, file, log) = once(None).await?;
    }
    match file {
        // The path comes from yt-dlp's merged output; never hand back (and later delete) a
        // file outside the folder we asked for.
        Some(f)
            if status.success()
                && (!f.starts_with(out_dir)
                    || f.components().any(|c| c == std::path::Component::ParentDir)) =>
        {
            Err(MediaError::Failed(format!(
                "yt-dlp reported a file outside {}",
                out_dir.display()
            )))
        }
        Some(f) if status.success() => Ok(f),
        _ if !status.success() => Err(parse::friendly_error(&Vec::from(log).join("\n"))),
        _ => Err(MediaError::Failed(
            "yt-dlp finished without reporting a file".into(),
        )),
    }
}

/// Convert a local file with ffmpeg. Returns the produced file (never overwrites): `name.mp3`, else `name (1).mp3`, …
/// Progress units are milliseconds of media, not bytes: `downloaded` = ms converted, `total` = duration in ms,
/// `speed` = media ms per second (1000 = realtime), stage = Converting.
pub async fn convert(
    tools: &Tools,
    input: &Path,
    format: AudioFormat,
    kbps: u32,
    events: UnboundedSender<MediaEvent>,
    cancel: CancellationToken,
) -> Result<PathBuf, MediaError> {
    if !input.is_file() {
        return Err(MediaError::Failed(format!(
            "{} was not found",
            input.display()
        )));
    }
    let _busy = tools::in_use().await;
    let ffmpeg = tools.ffmpeg().await?;
    // `ffmpeg -i` alone prints duration and streams to stderr (then exits non-zero: no output given)
    let info = command(&ffmpeg)
        .args(["-hide_banner", "-nostdin", "-i"])
        .arg(prefixed("file:", input))
        .output()
        .await
        .map_err(spawn_err)?;
    let (duration_ms, codec) = parse::probe(&String::from_utf8_lossy(&info.stderr));
    if codec.is_none() {
        return Err(MediaError::Failed(
            "This file has no audio that ffmpeg can read.".into(),
        ));
    }
    let output = free_name(input, parse::audio_codec(format).0)
        .map_err(|e| MediaError::Failed(format!("can't create the output file: {e}")))?;
    let mut cmd = command(&ffmpeg);
    // -y only overwrites the empty placeholder free_name just reserved for us
    cmd.args([
        "-hide_banner",
        "-nostdin",
        "-y",
        "-nostats",
        "-progress",
        "pipe:1",
        "-i",
    ])
    .arg(prefixed("file:", input))
    .arg("-vn")
    .args(parse::convert_args(format, kbps, codec.as_deref()))
    .arg(prefixed("file:", &output)); // file: so a name like "http:x" is never read as a protocol
    let (mut progress, mut log) = (parse::FfProgress::default(), VecDeque::new());
    let result = run(cmd, &cancel, |line| {
        match progress.feed(line, duration_ms) {
            Some(e) => drop(events.send(e)),
            None => remember(&mut log, line),
        }
    })
    .await;
    match result {
        Ok(s) if s.success() => Ok(output),
        other => {
            let _ = tokio::fs::remove_file(&output).await; // ours: reserved by free_name
            Err(other.err().unwrap_or_else(|| {
                MediaError::Failed(format!(
                    "ffmpeg could not convert the file: {}",
                    log.back().map_or("", String::as_str)
                ))
            }))
        }
    }
}

/// yt-dlp's `-o`: `name` (`%` escaped, without a doubled extension), else "title [id]".
fn output_template(name: Option<&str>, choice: &MediaChoice) -> String {
    let Some(name) = name.map(str::trim).filter(|n| !n.is_empty()) else {
        return "%(title).180B [%(id).20B].%(ext)s".into(); // bytes, not chars: names are capped at 255 bytes
    };
    let ext = match choice {
        MediaChoice::Video { container, .. } => match container {
            Container::Mp4 => "mp4",
            Container::Mkv => "mkv",
            Container::Webm => "webm",
        },
        MediaChoice::Audio { format, .. } => parse::audio_codec(*format).0,
    };
    let cut = name.len().saturating_sub(ext.len() + 1);
    let stem = match name.get(cut..) {
        Some(tail) if cut > 0 && tail.eq_ignore_ascii_case(&format!(".{ext}")) => &name[..cut],
        _ => name,
    };
    format!("{}.%(ext)s", stem.replace('%', "%%"))
}

fn check_url(url: &str) -> Result<(), MediaError> {
    let lower = url.trim_start().to_ascii_lowercase();
    if lower.starts_with("http://") || lower.starts_with("https://") {
        Ok(())
    } else {
        Err(MediaError::Unsupported)
    }
}

fn prefixed(prefix: &str, path: &Path) -> OsString {
    let mut s = OsString::from(prefix);
    s.push(path);
    s
}

/// A Netscape cookies file for yt-dlp's `--cookies`; removed on drop, so also on cancel and error.
struct CookieFile(PathBuf);

impl CookieFile {
    /// Adds `--cookies <file>` to `cmd` when `header` holds any usable cookie for `url`.
    fn add_to(
        cmd: &mut Command,
        dir: &Path,
        url: &str,
        header: Option<&str>,
    ) -> Result<Option<Self>, MediaError> {
        let Some(text) = header.and_then(|h| netscape_cookies(url, h)) else {
            return Ok(None);
        };
        let jar = Self::create(dir, &text)
            .map_err(|e| MediaError::Failed(format!("can't write the cookies file: {e}")))?;
        cmd.arg("--cookies").arg(&jar.0);
        Ok(Some(jar))
    }

    /// New file only (create_new: never follows a planted symlink), owner-only on unix.
    fn create(dir: &Path, text: &str) -> std::io::Result<Self> {
        use std::io::Write;
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        loop {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos() as u64);
            let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            let path = dir.join(format!(
                "dm-cookies-{}-{:x}.txt",
                std::process::id(),
                nanos ^ n
            ));
            let mut o = std::fs::OpenOptions::new();
            o.write(true).create_new(true);
            #[cfg(unix)]
            std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
            match o.open(&path) {
                Ok(mut f) => {
                    let jar = Self(path); // from here on, drop removes it
                    f.write_all(text.as_bytes())?;
                    return Ok(jar);
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e),
            }
        }
    }
}

impl Drop for CookieFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.0);
    }
}

/// Netscape cookies file text for a `Cookie` header, scoped to `url`'s host only
/// (no subdomains), secure only for https. None when there is no usable cookie.
fn netscape_cookies(url: &str, header: &str) -> Option<String> {
    let u = url::Url::parse(url).ok()?;
    let host = u.host_str()?;
    let secure = if u.scheme() == "https" {
        "TRUE"
    } else {
        "FALSE"
    };
    let lines: String = header
        .split(';')
        .filter_map(|c| c.split_once('='))
        .map(|(n, v)| (n.trim(), v.trim()))
        // a tab or line break would forge fields or whole lines; browsers never send them
        .filter(|(n, v)| {
            !n.is_empty() && !n.contains(char::is_control) && !v.contains(char::is_control)
        })
        .map(|(n, v)| format!("{host}\tFALSE\t/\t{secure}\t0\t{n}\t{v}\n")) // expires 0 = session cookie
        .collect();
    (!lines.is_empty()).then(|| format!("# Netscape HTTP Cookie File\n{lines}"))
}

fn spawn_err(e: std::io::Error) -> MediaError {
    MediaError::MissingTool(format!("could not start helper program: {e}"))
}

/// Keeps the last lines of output for error messages.
fn remember(log: &mut VecDeque<String>, line: &str) {
    if log.len() == 40 {
        log.pop_front();
    }
    log.push_back(line.to_string());
}

/// Reserves `<stem>.<ext>` (or `<stem> (n).<ext>`) next to `input` by creating it empty, so no one else takes it.
fn free_name(input: &Path, ext: &str) -> std::io::Result<PathBuf> {
    let stem = input.file_stem().unwrap_or_default().to_string_lossy();
    for n in 0.. {
        let name = if n == 0 {
            format!("{stem}.{ext}")
        } else {
            format!("{stem} ({n}).{ext}")
        };
        let path = input.with_file_name(name);
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(_) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(e),
        }
    }
    unreachable!()
}

fn command(program: &Path) -> Command {
    let mut c = Command::new(program);
    c.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    #[cfg(unix)]
    c.process_group(0); // own group: cancel must also kill yt-dlp's PyInstaller child and its ffmpeg
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW: no console flashing from a GUI app
    c
}

/// Runs `cmd`, handing every stdout and stderr line to `on_line`; kills the process tree on cancel.
async fn run(
    mut cmd: Command,
    cancel: &CancellationToken,
    mut on_line: impl FnMut(&str),
) -> Result<std::process::ExitStatus, MediaError> {
    let mut child = cmd.spawn().map_err(spawn_err)?;
    let mut out = BufReader::new(child.stdout.take().expect("piped")).split(b'\n');
    let mut err = BufReader::new(child.stderr.take().expect("piped")).split(b'\n');
    let (mut out_open, mut err_open) = (true, true);
    let mut line = |b: Vec<u8>| on_line(String::from_utf8_lossy(&b).trim_end_matches('\r'));
    while out_open || err_open {
        tokio::select! {
            _ = cancel.cancelled() => return Err(kill_tree(&mut child).await),
            r = out.next_segment(), if out_open => match r { Ok(Some(b)) => line(b), _ => out_open = false },
            r = err.next_segment(), if err_open => match r { Ok(Some(b)) => line(b), _ => err_open = false },
        }
    }
    tokio::select! {
        _ = cancel.cancelled() => Err(kill_tree(&mut child).await),
        s = child.wait() => s.map_err(|e| MediaError::Failed(e.to_string())),
    }
}

async fn kill_tree(child: &mut Child) -> MediaError {
    #[cfg(unix)]
    if let Some(pid) = child.id() {
        // SAFETY: plain syscall; a negative pid targets the process group made in `command`
        unsafe { libc::kill(-(pid as i32), libc::SIGKILL) };
    }
    #[cfg(windows)]
    if let Some(pid) = child.id() {
        let _ = Command::new(tools::system32("taskkill.exe"))
            .args(["/T", "/F", "/PID"])
            .arg(pid.to_string())
            .creation_flags(0x0800_0000)
            .status()
            .await;
    }
    let _ = child.kill().await;
    MediaError::Cancelled
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The JSON the UI sends (app/src/api/types.ts), plus rows saved with the old snake_case names.
    #[test]
    fn media_choice_reads_ui_json_and_old_rows() {
        let ui = r#"{"mode":"audio","format":"mp3","kbps":320,"coverArt":true,"tags":true,"normalize":false}"#;
        let old = r#"{"mode":"audio","format":"mp3","kbps":320,"cover_art":true,"tags":true,"normalize":false}"#;
        let want = MediaChoice::Audio {
            format: AudioFormat::Mp3,
            kbps: 320,
            cover_art: true,
            tags: true,
            normalize: false,
        };
        for json in [ui, old] {
            assert_eq!(serde_json::from_str::<MediaChoice>(json).unwrap(), want);
        }
        assert_eq!(serde_json::to_string(&want).unwrap(), ui);

        let video = r#"{"mode":"video","selector":"bv*+ba","container":"mp4","subtitles":false,"embedThumbnailAndChapters":true}"#;
        let v: MediaChoice = serde_json::from_str(video).unwrap();
        assert_eq!(serde_json::to_string(&v).unwrap(), video);
    }

    #[test]
    fn output_template_uses_the_custom_stem() {
        let video = |container| MediaChoice::Video {
            selector: "b".into(),
            container,
            subtitles: false,
            embed_thumbnail_and_chapters: false,
        };
        let mp4 = video(Container::Mp4);
        assert_eq!(
            output_template(None, &mp4),
            "%(title).180B [%(id).20B].%(ext)s"
        );
        assert_eq!(
            output_template(Some("  "), &mp4),
            output_template(None, &mp4)
        );
        assert_eq!(output_template(Some("My clip"), &mp4), "My clip.%(ext)s");
        assert_eq!(
            output_template(Some("My clip.MP4"), &mp4),
            "My clip.%(ext)s"
        );
        assert_eq!(output_template(Some("a.mkv"), &mp4), "a.mkv.%(ext)s");
        assert_eq!(
            output_template(Some("a.mkv"), &video(Container::Mkv)),
            "a.%(ext)s"
        );
        assert_eq!(output_template(Some(".mp4"), &mp4), ".mp4.%(ext)s"); // never an empty stem
        assert_eq!(
            output_template(Some("100%(id)s é"), &mp4),
            "100%%(id)s é.%(ext)s"
        );
        let mp3 = MediaChoice::Audio {
            format: AudioFormat::Mp3,
            kbps: 192,
            cover_art: false,
            tags: false,
            normalize: false,
        };
        assert_eq!(output_template(Some("song.mp3"), &mp3), "song.%(ext)s");
        assert_eq!(output_template(Some("éé"), &mp3), "éé.%(ext)s"); // no slicing inside a char
    }

    #[test]
    fn free_name_never_reuses_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let input = dir.path().join("song.mp3");
        std::fs::write(&input, b"x").unwrap();
        assert_eq!(
            free_name(&input, "m4a").unwrap(),
            dir.path().join("song.m4a")
        );
        assert_eq!(
            free_name(&input, "mp3").unwrap(),
            dir.path().join("song (1).mp3")
        );
        assert_eq!(
            free_name(&input, "mp3").unwrap(),
            dir.path().join("song (2).mp3")
        );
        assert_eq!(std::fs::read(&input).unwrap(), b"x");
    }

    #[test]
    fn cookie_file_is_scoped_and_cannot_be_injected() {
        let text = netscape_cookies(
            "https://www.example.com:8443/watch?v=1",
            "sid=a=b; bad=x\ty; evil=1\nexample.com\tTRUE\t/\tFALSE\t0\tx\ty; n\rl=z; ; noeq; k = v ",
        )
        .unwrap();
        assert_eq!(
            text,
            "# Netscape HTTP Cookie File\n\
             www.example.com\tFALSE\t/\tTRUE\t0\tsid\ta=b\n\
             www.example.com\tFALSE\t/\tTRUE\t0\tk\tv\n"
        );
        assert!(
            text.lines()
                .all(|l| l.starts_with('#') || l.split('\t').count() == 7)
        );
        assert!(
            netscape_cookies("http://h.test/", "a=1")
                .unwrap()
                .contains("h.test\tFALSE\t/\tFALSE\t0\ta\t1\n")
        );
        assert_eq!(netscape_cookies("https://h.test/", "bad=x\ty; =x"), None);
        assert_eq!(netscape_cookies("not a url", "a=1"), None);
    }

    #[test]
    fn cookie_file_is_private_and_removed_on_drop() {
        let dir = tempfile::tempdir().unwrap();
        let mut cmd = Command::new("yt-dlp");
        let jar = CookieFile::add_to(&mut cmd, dir.path(), "https://h.test/", Some("a=1"))
            .unwrap()
            .unwrap();
        let args: Vec<_> = cmd.as_std().get_args().collect();
        assert_eq!(args, [std::ffi::OsStr::new("--cookies"), jar.0.as_os_str()]);
        assert!(
            std::fs::read_to_string(&jar.0)
                .unwrap()
                .ends_with("\ta\t1\n")
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&jar.0).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let second = CookieFile::create(dir.path(), "x").unwrap();
        assert_ne!(second.0, jar.0);
        let path = jar.0.clone();
        drop(jar);
        assert!(!path.exists());
        assert!(
            CookieFile::add_to(&mut cmd, dir.path(), "https://h.test/", None)
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn only_web_urls() {
        assert!(check_url("https://x/y").is_ok());
        assert!(matches!(
            check_url("-o/etc/x"),
            Err(MediaError::Unsupported)
        ));
        assert!(matches!(
            check_url("file:///etc/passwd"),
            Err(MediaError::Unsupported)
        ));
    }

    /// Real ffmpeg (must be installed): makes a clip, converts it twice, checks names and progress.
    #[tokio::test]
    #[ignore]
    async fn real_ffmpeg_convert() {
        let dir = tempfile::tempdir().unwrap();
        let tools = Tools {
            dir: dir.path().join("tools"),
        };
        let ffmpeg = tools.ffmpeg().await.unwrap();
        let clip = dir.path().join("clip.mp4");
        let ok = Command::new(&ffmpeg)
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-f",
                "lavfi",
                "-i",
                "testsrc=size=320x240:rate=30",
                "-f",
                "lavfi",
                "-i",
                "sine",
                "-t",
                "3",
                "-c:v",
                "libx264",
                "-c:a",
                "aac",
            ])
            .arg(&clip)
            .status()
            .await
            .unwrap()
            .success();
        assert!(ok);
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let m4a = convert(
            &tools,
            &clip,
            AudioFormat::M4a,
            192,
            tx.clone(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(m4a, dir.path().join("clip.m4a"));
        let mp3 = convert(
            &tools,
            &clip,
            AudioFormat::Mp3,
            128,
            tx.clone(),
            CancellationToken::new(),
        )
        .await
        .unwrap();
        let mp3b = convert(
            &tools,
            &clip,
            AudioFormat::Mp3,
            128,
            tx,
            CancellationToken::new(),
        )
        .await
        .unwrap();
        assert_eq!(
            (mp3, mp3b),
            (dir.path().join("clip.mp3"), dir.path().join("clip (1).mp3"))
        );
        assert!(
            std::fs::metadata(dir.path().join("clip (1).mp3"))
                .unwrap()
                .len()
                > 1000
        );
        let mut got_total = false;
        while let Ok(MediaEvent::Progress { total, .. }) = rx.try_recv() {
            got_total |= total == Some(3000);
        }
        assert!(got_total);
    }
}
