//! Finding yt-dlp, ffmpeg (+ ffprobe) and deno, and updating them.
//!
//! Order: a verified update in `dir/updates/` that is newer than the built-in copy → the built-in
//! copy next to the app executable (bundled by scripts/fetch-tools.mjs, signed with the app) → a
//! pinned, SHA-256-checked download into `dir` (yt-dlp everywhere, ffmpeg on Windows; for runs
//! without the bundle, e.g. `cargo run`) → PATH / Homebrew.

use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::{MediaError, Tools};

const YT_DLP_VERSION: &str = "2026.11.23";
/// Versions of the copies scripts/fetch-tools.mjs bundles (it checks these match its table).
const FFMPEG_VERSION: &str = "9.1";
const DENO_VERSION: &str = "2.9.8";
/// BtbN's Windows/Linux builds are the release/9.1 branch plus 7 commits ("n9.1-7-g…").
const FFMPEG_BTBN_VERSION: &str = "9.1.7";
const FFMPEG_REPO: &str = "FFmpeg-Builds/FFmpeg-Builds"; // BtbN's builds (moved from BtbN/FFmpeg-Builds)

/// The tools the UI lists. ffprobe always travels with ffmpeg.
pub const TOOL_NAMES: [&str; 3] = ["yt-dlp", "ffmpeg", "deno"];

/// (release asset, SHA-256) for this platform, copied from that tag's SHA2-256SUMS.
/// Hard-coded rather than fetched at runtime, so a later-tampered release can't pass. Bump both together.
fn yt_dlp_asset() -> Option<(&'static str, &'static str)> {
    Some(match (std::env::consts::OS, std::env::consts::ARCH) {
        ("windows", "x86_64") => (
            "yt-dlp.exe",
            "622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c",
        ),
        ("windows", "aarch64") => (
            "yt-dlp_arm64.exe",
            "9bb324203d02970b70dab6c9f6a48bd5ff185db7859d562cdacd1dc655ccb72a",
        ),
        ("macos", _) => (
            "yt-dlp_macos",
            "57654854886d0398a798895aadf5173e2749fbb5e249b9f3728022ab376e11fb",
        ), // universal2
        ("linux", "x86_64") => (
            "yt-dlp_linux",
            "249ddb058234276bc449b9cd9492aad9f133bda5923c61a9e39983ae114ef17d",
        ),
        ("linux", "aarch64") => (
            "yt-dlp_linux_aarch64",
            "fb847a2e4a9ddc8cf5fcfb4bb7f42ba8969ecf72068def0278074f9d300bd13c",
        ),
        _ => return None,
    })
}

/// BtbN LGPL static build (has libmp3lame, libopus). Monthly builds are kept two years: pinned to the last November 2026 one.
const FFMPEG_TAG: &str = "autobuild-2026-11-30-12-45";
fn ffmpeg_windows_asset() -> Option<(&'static str, &'static str)> {
    Some(match std::env::consts::ARCH {
        "x86_64" => (
            "ffmpeg-n9.1-7-gb19b76de55-win64-lgpl-9.1",
            "b6542fbb6d391bab3c52f77210e2403b3804b90241c3099f8497d8f4ca772536",
        ),
        "aarch64" => (
            "ffmpeg-n9.1-7-gb19b76de55-winarm64-lgpl-9.1",
            "9567d114632dff266a5a28af73f2a75aed3f363543f40c67b3286c37c436deb3",
        ),
        _ => return None,
    })
}

/// One install at a time, so two jobs never write the same file.
static INSTALL: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());
/// Held (shared) by every yt-dlp/ffmpeg run; an update needs it exclusively, so it never swaps a
/// program out from under a running job.
static IN_USE: tokio::sync::RwLock<()> = tokio::sync::RwLock::const_new(());

pub(crate) async fn in_use() -> tokio::sync::RwLockReadGuard<'static, ()> {
    IN_USE.read().await
}

/// What the Settings → Video → Components card shows.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolStatus {
    pub name: String,
    /// None when the copy in use is not ours (found on PATH).
    pub version: Option<String>,
    pub source: ToolSource,
    /// false: no update channel here (ffmpeg on macOS is built with the app).
    pub updatable: bool,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ToolSource {
    /// A verified newer copy in `dir/updates/`.
    Updated,
    /// Shipped with the app.
    Builtin,
    /// Pinned download in `dir`, or a system copy.
    Other,
    Missing,
}

/// One tool that `update` installed.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct ToolUpdate {
    pub name: String,
    pub version: String,
}

/// Result of a check: what was installed, and per-tool errors (the others still went ahead).
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UpdateReport {
    pub updated: Vec<ToolUpdate>,
    pub errors: Vec<String>,
}

fn builtin_version(name: &str) -> &'static str {
    match name {
        "yt-dlp" => YT_DLP_VERSION,
        "deno" => DENO_VERSION,
        _ if cfg!(target_os = "macos") => FFMPEG_VERSION,
        _ => FFMPEG_BTBN_VERSION,
    }
}

/// `a` > `b`, comparing the numbers in them ("2026.11.23" < "2026.12.1", "9.1" < "9.1.7").
pub(crate) fn newer(a: &str, b: &str) -> bool {
    let nums = |s: &str| -> Vec<u64> {
        s.split(|c: char| !c.is_ascii_digit())
            .filter(|p| !p.is_empty())
            .map(|p| p.parse().unwrap_or(u64::MAX))
            .collect()
    };
    nums(a) > nums(b)
}

/// The copy next to the running executable (Tauri's externalBin, triple suffix stripped).
/// Trusted as part of the signed app: not re-hashed. CI's empty placeholder files are skipped.
fn bundled(name: &str) -> Option<PathBuf> {
    let p = std::env::current_exe().ok()?.parent()?.join(exe(name));
    p.metadata()
        .is_ok_and(|m| m.is_file() && m.len() > 0)
        .then_some(p)
}

impl Tools {
    fn updates_dir(&self) -> PathBuf {
        self.dir.join("updates")
    }

    /// Versions of the verified copies in `updates/`, written only after they passed every check.
    fn update_versions(&self) -> BTreeMap<String, String> {
        std::fs::read(self.updates_dir().join("versions.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    /// The updated copy, only while it is newer than the built-in one (an app update may ship newer).
    fn updated(&self, name: &str) -> Option<PathBuf> {
        let v = self.update_versions().remove(name)?;
        let p = self.updates_dir().join(exe(name));
        (newer(&v, builtin_version(name)) && p.is_file()).then_some(p)
    }

    /// Path to yt-dlp: updated / built-in copy, else only the pinned, hash-checked build in `dir`
    /// (downloaded when missing or stale). Distro copies on PATH can be years old with known holes
    /// (CVE-2024-38519), so PATH is used only on platforms we have no pinned build for.
    pub async fn yt_dlp(&self) -> Result<PathBuf, MediaError> {
        if let Some(p) = self.updated("yt-dlp").or_else(|| bundled("yt-dlp")) {
            return Ok(p);
        }
        let Some((asset, sha)) = yt_dlp_asset() else {
            return self.find("yt-dlp").ok_or_else(|| {
                MediaError::MissingTool(format!(
                    "no yt-dlp build for this CPU; put yt-dlp in {}",
                    self.dir.display()
                ))
            });
        };
        let local = self.dir.join(exe("yt-dlp"));
        if file_sha_is(&local, sha).await {
            return Ok(local);
        }
        let _guard = INSTALL.lock().await;
        if file_sha_is(&local, sha).await {
            return Ok(local); // another job installed it while we waited
        }
        let url =
            format!("https://github.com/yt-dlp/yt-dlp/releases/download/{YT_DLP_VERSION}/{asset}");
        let bytes = fetch_verified(&url, sha).await?;
        install(&bytes, &local).await
    }

    /// Path to ffmpeg (ffprobe sits beside it): updated / built-in copy, else PATH, Homebrew or
    /// `dir`; on Windows a pinned download as the last resort.
    pub async fn ffmpeg(&self) -> Result<PathBuf, MediaError> {
        if let Some(p) = self
            .updated("ffmpeg")
            .or_else(|| bundled("ffmpeg"))
            .or_else(|| self.find("ffmpeg"))
        {
            return Ok(p);
        }
        let missing = || {
            MediaError::MissingTool(format!(
                "ffmpeg is missing from this installation; reinstall the app, or put ffmpeg and ffprobe in {}",
                self.dir.display()
            ))
        };
        let Some((name, sha)) = ffmpeg_windows_asset().filter(|_| cfg!(windows)) else {
            return Err(missing());
        };
        let _guard = INSTALL.lock().await;
        if let Some(p) = self.find("ffmpeg") {
            return Ok(p);
        }
        let url =
            format!("https://github.com/{FFMPEG_REPO}/releases/download/{FFMPEG_TAG}/{name}.zip");
        let bytes = fetch_verified(&url, sha).await?;
        let stage = self.dir.join("ffmpeg.unpack");
        let members = ["ffmpeg", "ffprobe"].map(|t| format!("{name}/bin/{}", exe(t)));
        unpack_and_install(bytes, true, &members, &stage, &self.dir).await?;
        Ok(self.dir.join(exe("ffmpeg")))
    }

    /// Path to deno for yt-dlp's YouTube challenges; None in builds without the bundle.
    pub fn deno(&self) -> Option<PathBuf> {
        self.updated("deno").or_else(|| bundled("deno"))
    }

    /// Which copy of each tool is in use, without running anything.
    pub fn status(&self) -> Vec<ToolStatus> {
        let versions = self.update_versions();
        TOOL_NAMES
            .iter()
            .map(|&name| {
                let (source, version) = if self.updated(name).is_some() {
                    (ToolSource::Updated, versions.get(name).cloned())
                } else if bundled(name).is_some() {
                    (ToolSource::Builtin, Some(builtin_version(name).to_string()))
                } else if name != "deno" && self.find(name).is_some() {
                    (ToolSource::Other, None)
                } else {
                    (ToolSource::Missing, None)
                };
                ToolStatus {
                    name: name.into(),
                    version,
                    source,
                    updatable: update_source(name).is_some(),
                }
            })
            .collect()
    }

    /// Checks GitHub for newer releases and installs the verified ones into `dir/updates/`.
    /// Never over the built-in copies, never a downgrade. Fails with `Busy` while a job runs.
    pub async fn update(&self) -> Result<UpdateReport, MediaError> {
        let _busy = IN_USE.try_write().map_err(|_| MediaError::Busy)?;
        let _guard = INSTALL.lock().await;
        let mut report = UpdateReport::default();
        for name in TOOL_NAMES {
            match self.update_one(name).await {
                Ok(Some(version)) => report.updated.push(ToolUpdate {
                    name: name.into(),
                    version,
                }),
                Ok(None) => {}
                Err(MediaError::MissingTool(e) | MediaError::Failed(e)) => {
                    report.errors.push(format!("{name}: {e}"))
                }
                Err(e) => report.errors.push(format!("{name}: {e}")),
            }
        }
        Ok(report)
    }

    /// Deletes the updated copies; the built-in ones are used again.
    pub async fn reset(&self) -> Result<(), MediaError> {
        let _busy = IN_USE.try_write().map_err(|_| MediaError::Busy)?;
        let _guard = INSTALL.lock().await;
        match tokio::fs::remove_dir_all(self.updates_dir()).await {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(MediaError::Failed(format!(
                "could not remove the updated tools: {e}"
            ))),
            _ => Ok(()),
        }
    }

    async fn update_one(&self, name: &str) -> Result<Option<String>, MediaError> {
        let Some(src) = update_source(name) else {
            return Ok(None);
        };
        let mut versions = self.update_versions();
        let current = versions
            .get(name)
            .filter(|v| newer(v, builtin_version(name)))
            .map_or(builtin_version(name), String::as_str)
            .to_string();
        let Some(c) = src.latest().await? else {
            return Ok(None);
        };
        if !newer(&c.version, &current) {
            tracing::info!("{name} {current} is up to date (latest {})", c.version);
            return Ok(None);
        }
        tracing::info!("updating {name} {current} -> {}", c.version);
        let bytes = fetch_verified(&c.url, &c.sha256).await?;
        let dir = self.updates_dir();
        let stage = dir.join("staging");
        let files: Vec<String> = src.files().iter().map(|f| exe(f)).collect();
        match &c.members {
            None => {
                let _ = tokio::fs::remove_dir_all(&stage).await;
                install(&bytes, &stage.join(&files[0])).await?;
            }
            Some(members) => unpack(bytes, c.url.ends_with(".zip"), members, &stage).await?,
        }
        // Run it before trusting it: a build that can't start (wrong CPU, too-new OS) is dropped.
        let ok = run_version(&stage.join(&files[0]), src.version_flag(), &c.expect).await;
        if let Err(e) = ok {
            let _ = tokio::fs::remove_dir_all(&stage).await;
            return Err(e);
        }
        let io = |e: std::io::Error| MediaError::Failed(format!("could not install {name}: {e}"));
        for f in &files {
            tokio::fs::rename(stage.join(f), dir.join(f))
                .await
                .map_err(io)?;
        }
        let _ = tokio::fs::remove_dir_all(&stage).await;
        versions.insert(name.into(), c.version.clone());
        let json = serde_json::to_vec_pretty(&versions).expect("string map");
        install_file(&json, &dir.join("versions.json"), false)
            .await
            .map_err(io)?;
        tracing::info!("{name} updated to {}", c.version);
        Ok(Some(c.version))
    }

    fn find(&self, name: &str) -> Option<PathBuf> {
        let file = exe(name);
        // Empty or relative PATH entries would resolve against the current folder.
        let path = std::env::var_os("PATH")
            .map(|p| {
                std::env::split_paths(&p)
                    .filter(|d| d.is_absolute())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        // GUI apps started from Finder don't get Homebrew's PATH
        let brew: &[&str] = if cfg!(target_os = "macos") {
            &["/opt/homebrew/bin", "/usr/local/bin"]
        } else {
            &[]
        };
        path.into_iter()
            .chain(brew.iter().map(PathBuf::from))
            .chain([self.dir.clone()])
            .map(|d| d.join(&file))
            .find(|p| p.is_file())
    }
}

// ---------- update channels (GitHub releases, HTTPS only) ----------

enum Source {
    YtDlp(&'static str),
    Deno(String),
    /// BtbN platform name: win64, winarm64, linux64, linuxarm64.
    Ffmpeg(&'static str),
}

/// A newer release, with the hash from the publisher's checksum file of that same release.
struct Candidate {
    version: String,
    url: String,
    sha256: String,
    /// Archive members to unpack, in `Source::files` order; None = the download is the program.
    members: Option<Vec<String>>,
    /// Text the program's version output must contain.
    expect: String,
}

fn update_source(name: &str) -> Option<Source> {
    let (os, arch) = (std::env::consts::OS, std::env::consts::ARCH);
    match name {
        "yt-dlp" => yt_dlp_asset().map(|(a, _)| Source::YtDlp(a)),
        "deno" => {
            let target = match os {
                "windows" => "pc-windows-msvc",
                "macos" => "apple-darwin",
                "linux" => "unknown-linux-gnu",
                _ => return None,
            };
            matches!(arch, "x86_64" | "aarch64").then(|| Source::Deno(format!("{arch}-{target}")))
        }
        // No LGPL macOS build is published; macOS gets ffmpeg updates with the app.
        "ffmpeg" => match (os, arch) {
            ("windows", "x86_64") => Some(Source::Ffmpeg("win64")),
            ("windows", "aarch64") => Some(Source::Ffmpeg("winarm64")),
            ("linux", "x86_64") => Some(Source::Ffmpeg("linux64")),
            ("linux", "aarch64") => Some(Source::Ffmpeg("linuxarm64")),
            _ => None,
        },
        _ => None,
    }
}

impl Source {
    fn repo(&self) -> &'static str {
        match self {
            Source::YtDlp(_) => "yt-dlp/yt-dlp",
            Source::Deno(_) => "denoland/deno",
            Source::Ffmpeg(_) => FFMPEG_REPO,
        }
    }

    /// Program files, main one first.
    fn files(&self) -> &'static [&'static str] {
        match self {
            Source::YtDlp(_) => &["yt-dlp"],
            Source::Deno(_) => &["deno"],
            Source::Ffmpeg(_) => &["ffmpeg", "ffprobe"],
        }
    }

    fn version_flag(&self) -> &'static str {
        match self {
            Source::Ffmpeg(_) => "-version",
            _ => "--version",
        }
    }

    async fn latest(&self) -> Result<Option<Candidate>, MediaError> {
        let repo = self.repo();
        // Web pages, not the REST API: that allows 60 calls an hour per IP, often shared.
        let tag = match self {
            // its "latest" release has unversioned names; the feed lists the dated builds
            Source::Ffmpeg(_) => {
                let feed = get(&format!("https://github.com/{repo}/releases.atom")).await?;
                let feed = String::from_utf8_lossy(&feed);
                let Some(t) = feed
                    .split("/releases/tag/")
                    .skip(1)
                    .find(|t| t.starts_with("autobuild-"))
                else {
                    return Ok(None);
                };
                t.split(['"', '<', '/'])
                    .next()
                    .unwrap_or_default()
                    .to_string()
            }
            // GitHub's own pick: newest release that is not a draft or pre-release
            _ => latest_tag(repo).await?,
        };
        if tag.is_empty()
            || !tag
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
        {
            return Err(MediaError::Failed(format!(
                "unexpected release name {tag:?}"
            )));
        }
        // Our own URLs: always HTTPS github.com, this repo, this tag.
        let base = format!("https://github.com/{repo}/releases/download/{tag}");
        // shortcut: the checksum file comes from the same release over HTTPS; yt-dlp also signs
        // SHA2-256SUMS (GPG) but checking that needs a full OpenPGP stack. Add it if one gets small.
        let sums = match self {
            Source::YtDlp(_) => format!("{base}/SHA2-256SUMS"),
            Source::Deno(t) => format!("{base}/deno-{t}.zip.sha256sum"),
            Source::Ffmpeg(_) => format!("{base}/checksums.sha256"),
        };
        let sums = String::from_utf8_lossy(&get(&sums).await?).into_owned();
        let (asset, version) = match self {
            Source::YtDlp(a) => (a.to_string(), tag.clone()),
            Source::Deno(t) => match tag.strip_prefix('v') {
                Some(v) => (format!("deno-{t}.zip"), v.to_string()),
                None => return Ok(None),
            },
            Source::Ffmpeg(plat) => {
                let builds = sums.lines().filter_map(|l| l.split_whitespace().nth(1));
                let best = builds
                    .filter_map(|n| btbn_version(n, plat).map(|v| (n.to_string(), v)))
                    .reduce(|a, b| if newer(&b.1, &a.1) { b } else { a });
                match best {
                    Some(x) => x,
                    None => return Ok(None),
                }
            }
        };
        let sha256 = checksum_for(&sums, &asset).ok_or_else(|| {
            MediaError::Failed(format!("{asset} is not in the release's checksum file"))
        })?;
        let (members, expect) = match self {
            Source::YtDlp(_) => (None, version.clone()),
            Source::Deno(_) => (Some(vec![exe("deno")]), format!("deno {version}")),
            Source::Ffmpeg(_) => {
                let stem = asset.trim_end_matches(".zip").trim_end_matches(".tar.xz");
                let m = self
                    .files()
                    .iter()
                    .map(|f| format!("{stem}/bin/{}", exe(f)));
                // "ffmpeg-n9.1-12-g…" → the program reports "n9.1-12-g…"
                let v: Vec<_> = stem["ffmpeg-".len()..].split('-').take(2).collect();
                (Some(m.collect()), v.join("-"))
            }
        };
        Ok(Some(Candidate {
            url: format!("{base}/{asset}"),
            version,
            sha256,
            members,
            expect,
        }))
    }
}

/// Tag of `repo`'s latest release, from where github.com/<repo>/releases/latest redirects.
async fn latest_tag(repo: &str) -> Result<String, MediaError> {
    let url = format!("https://github.com/{repo}/releases/latest");
    let r = client()
        .head(&url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(|e| MediaError::Failed(format!("could not reach {url}: {e}")))?;
    let path = r.url().path().to_string();
    Ok(path
        .split_once("/releases/tag/")
        .map(|(_, t)| t.to_string())
        .unwrap_or_default())
}

fn client() -> reqwest::Client {
    reqwest::Client::builder()
        .user_agent("download-manager")
        .build()
        .unwrap_or_default()
}

/// "ffmpeg-n9.1-12-gabc123-win64-lgpl-9.1.zip" → "9.1.12" (release-branch LGPL static builds only).
fn btbn_version(name: &str, plat: &str) -> Option<String> {
    let ext = if plat.starts_with("win") {
        "zip"
    } else {
        "tar.xz"
    };
    let (head, tail) = name
        .strip_prefix("ffmpeg-n")?
        .split_once(&format!("-{plat}-lgpl-"))?;
    let mut parts = head.split('-');
    let (ver, n, hash) = (parts.next()?, parts.next()?, parts.next()?);
    let ok = parts.next().is_none()
        && tail == format!("{ver}.{ext}")
        && ver.split('.').all(|p| p.parse::<u32>().is_ok())
        && n.parse::<u32>().is_ok()
        && hash.starts_with('g');
    ok.then(|| format!("{ver}.{n}"))
}

/// The SHA-256 for `asset` in a checksum file: "<hex>  <name>" lines, or deno's single-file
/// formats ("<hex>  <name>", or PowerShell's "Hash : <HEX>").
fn checksum_for(sums: &str, asset: &str) -> Option<String> {
    let is_hex = |t: &str| t.len() == 64 && t.chars().all(|c| c.is_ascii_hexdigit());
    let line = sums.lines().find(|l| {
        let mut t = l.split_whitespace();
        t.next().is_some_and(is_hex) && t.next().map(|n| n.trim_start_matches('*')) == Some(asset)
    });
    let line = line.or_else(|| {
        // single-asset file (deno): the only hash in it is the one
        let hashes: Vec<_> = sums
            .lines()
            .filter(|l| l.split_whitespace().any(is_hex))
            .collect();
        (hashes.len() == 1).then(|| hashes[0])
    })?;
    line.split_whitespace()
        .find(|t| is_hex(t))
        .map(str::to_ascii_lowercase)
}

async fn get(url: &str) -> Result<Vec<u8>, MediaError> {
    let fail = |e: reqwest::Error| MediaError::Failed(format!("could not reach {url}: {e}"));
    let r = client()
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .map_err(fail)?;
    Ok(r.bytes().await.map_err(fail)?.to_vec())
}

/// Runs `program flag` (30 s at most); its output must contain `expect`.
async fn run_version(program: &Path, flag: &str, expect: &str) -> Result<(), MediaError> {
    let mut cmd = tokio::process::Command::new(program);
    cmd.arg(flag)
        .stdin(std::process::Stdio::null())
        .kill_on_drop(true);
    #[cfg(windows)]
    cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    let out = tokio::time::timeout(std::time::Duration::from_secs(30), cmd.output())
        .await
        .map_err(|_| MediaError::Failed("the new version did not start".into()))?
        .map_err(|e| MediaError::Failed(format!("the new version did not start: {e}")))?;
    if out.status.success() && String::from_utf8_lossy(&out.stdout).contains(expect) {
        Ok(())
    } else {
        Err(MediaError::Failed(format!(
            "the new version did not report {expect}; kept the current one"
        )))
    }
}

/// Absolute path to a Windows system program, so a planted copy on PATH is never run.
#[cfg(windows)]
pub(crate) fn system32(program: &str) -> PathBuf {
    PathBuf::from(std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into()))
        .join("System32")
        .join(program)
}

fn exe(name: &str) -> String {
    if cfg!(windows) {
        format!("{name}.exe")
    } else {
        name.to_string()
    }
}

async fn file_sha_is(path: &Path, sha256: &str) -> bool {
    tokio::fs::read(path)
        .await
        .is_ok_and(|b| hex::encode(Sha256::digest(&b)) == sha256)
}

async fn fetch_verified(url: &str, sha256: &str) -> Result<Vec<u8>, MediaError> {
    let fail =
        |e: reqwest::Error| MediaError::MissingTool(format!("could not download {url}: {e}"));
    let bytes = reqwest::get(url)
        .await
        .and_then(|r| r.error_for_status())
        .map_err(fail)?
        .bytes()
        .await
        .map_err(fail)?;
    let got = hex::encode(Sha256::digest(&bytes));
    if got != sha256 {
        return Err(MediaError::MissingTool(format!(
            "{url} failed its SHA-256 check (got {got}); not installing it"
        )));
    }
    Ok(bytes.to_vec())
}

/// Writes to a temp name, marks it executable, then renames, so a half-written tool is never found.
async fn install(bytes: &[u8], dest: &Path) -> Result<PathBuf, MediaError> {
    install_file(bytes, dest, true).await.map_err(|e| {
        MediaError::MissingTool(format!("could not install {}: {e}", dest.display()))
    })?;
    Ok(dest.to_path_buf())
}

async fn install_file(bytes: &[u8], dest: &Path, executable: bool) -> std::io::Result<()> {
    let tmp = dest.with_extension("download");
    tokio::fs::create_dir_all(dest.parent().unwrap_or(Path::new("."))).await?;
    tokio::fs::write(&tmp, bytes).await?;
    #[cfg(unix)]
    if executable {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755)).await?;
    }
    #[cfg(not(unix))]
    let _ = executable;
    tokio::fs::rename(&tmp, dest).await
}

/// Unpacks `members` of a zip / tar.xz into `stage` (named by their last path part, made
/// executable). Archive paths are only matched, never used to write, so nothing escapes `stage`.
async fn unpack(
    archive: Vec<u8>,
    zip: bool,
    members: &[String],
    stage: &Path,
) -> Result<(), MediaError> {
    let (members, stage) = (members.to_vec(), stage.to_path_buf());
    tokio::task::spawn_blocking(move || {
        let _ = std::fs::remove_dir_all(&stage);
        std::fs::create_dir_all(&stage)?;
        let dest = |m: &str| stage.join(m.rsplit('/').next().unwrap_or(m));
        let mut found = 0;
        let mut save = |m: &str, r: &mut dyn Read| -> std::io::Result<()> {
            let p = dest(m);
            std::io::copy(r, &mut std::fs::File::create(&p)?)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755))?;
            }
            found += 1;
            Ok(())
        };
        if zip {
            let mut z = zip::ZipArchive::new(Cursor::new(archive))?;
            for m in &members {
                save(m, &mut z.by_name(m)?)?;
            }
        } else {
            let xz = lzma_rust2::XzReader::new(Cursor::new(archive), true);
            for e in tar::Archive::new(xz).entries()? {
                let mut e = e?;
                let path = e.path()?.to_string_lossy().into_owned();
                if members.contains(&path) {
                    save(&path, &mut e)?;
                }
            }
        }
        if found == members.len() {
            Ok(())
        } else {
            Err(std::io::Error::other("the archive is missing a program"))
        }
    })
    .await
    .expect("unpack task")
    .map_err(|e: std::io::Error| MediaError::Failed(format!("could not unpack: {e}")))
}

/// Unpacks into `stage`, then moves the programs into `dir` (pinned Windows ffmpeg fallback).
async fn unpack_and_install(
    archive: Vec<u8>,
    zip: bool,
    members: &[String],
    stage: &Path,
    dir: &Path,
) -> Result<(), MediaError> {
    let result = async {
        unpack(archive, zip, members, stage).await?;
        // ffprobe first: `find("ffmpeg")` must not see ffmpeg before its ffprobe is there
        for m in members.iter().rev() {
            let f = m.rsplit('/').next().unwrap_or(m);
            tokio::fs::rename(stage.join(f), dir.join(f))
                .await
                .map_err(|e| MediaError::MissingTool(format!("could not install {f}: {e}")))?;
        }
        Ok(())
    }
    .await;
    let _ = tokio::fs::remove_dir_all(stage).await;
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn finds_tool_in_dir_and_installs_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let tools = Tools {
            dir: dir.path().to_path_buf(),
        };
        let name = "dm-media-test-tool-xyz";
        assert!(tools.find(name).is_none());
        let p = install(b"#!/bin/sh\n", &dir.path().join(exe(name)))
            .await
            .unwrap();
        assert_eq!(tools.find(name), Some(p));
        assert!(!dir.path().join(format!("{name}.download")).exists());
    }

    #[test]
    fn version_order() {
        assert!(newer("2026.12.01", "2026.11.23"));
        assert!(newer("2026.11.23.1", "2026.11.23"));
        assert!(!newer("2026.11.23", "2026.11.23"));
        assert!(!newer("2026.9.30", "2026.11.23"));
        assert!(newer("2.10.0", "2.9.8")); // numeric, not text
        assert!(newer("9.1.7", "9.1"));
        assert!(newer("10.0.1", "9.1.7"));
        assert!(!newer("8.1.40", "9.1.7"));
    }

    #[test]
    fn btbn_names() {
        let v = |n| btbn_version(n, "win64");
        assert_eq!(
            v("ffmpeg-n9.1-12-gabc1234-win64-lgpl-9.1.zip").as_deref(),
            Some("9.1.12")
        );
        assert_eq!(v("ffmpeg-n9.1-12-gabc1234-win64-lgpl-shared-9.1.zip"), None);
        assert_eq!(v("ffmpeg-n9.1-12-gabc1234-win64-gpl-9.1.zip"), None);
        assert_eq!(v("ffmpeg-n9.1-12-gabc1234-winarm64-lgpl-9.1.zip"), None);
        assert_eq!(v("ffmpeg-n9.1-latest-win64-lgpl-9.1.zip"), None);
        assert_eq!(v("ffmpeg-master-latest-win64-lgpl.zip"), None);
        assert_eq!(
            btbn_version(
                "ffmpeg-n9.1-7-gb19b76de55-linux64-lgpl-9.1.tar.xz",
                "linux64"
            )
            .as_deref(),
            Some("9.1.7")
        );
    }

    #[test]
    fn checksum_files() {
        let h = "ab".repeat(32);
        let sums = format!("{}  yt-dlp.exe\n{h}  yt-dlp_macos\n", "cd".repeat(32));
        assert_eq!(checksum_for(&sums, "yt-dlp_macos"), Some(h.clone()));
        assert_eq!(checksum_for(&sums, "yt-dlp"), None);
        // deno, Windows flavour
        let ps = format!(
            "\nAlgorithm : SHA256\nHash      : {}\nPath      : C:\\a\\deno.zip\n",
            h.to_uppercase()
        );
        assert_eq!(
            checksum_for(&ps, "deno-x86_64-pc-windows-msvc.zip"),
            Some(h)
        );
    }

    /// Resolution: an update wins only while it is newer than the built-in version and present.
    #[tokio::test]
    async fn updated_copy_only_when_newer() {
        let dir = tempfile::tempdir().unwrap();
        let tools = Tools {
            dir: dir.path().to_path_buf(),
        };
        let up = tools.updates_dir();
        let write = |v: &str| {
            std::fs::create_dir_all(&up).unwrap();
            std::fs::write(up.join("versions.json"), format!(r#"{{"yt-dlp":"{v}"}}"#)).unwrap();
        };
        write("2099.1.1");
        assert_eq!(tools.updated("yt-dlp"), None, "no file yet");
        std::fs::write(up.join(exe("yt-dlp")), b"x").unwrap();
        assert_eq!(tools.updated("yt-dlp"), Some(up.join(exe("yt-dlp"))));
        assert_eq!(tools.status()[0].source, ToolSource::Updated);
        write(YT_DLP_VERSION); // the app now ships the same (or newer): built-in wins
        assert_eq!(tools.updated("yt-dlp"), None);
        // A running job defers updates and resets (the auto-check tries again later).
        let job = in_use().await;
        assert!(matches!(tools.update().await, Err(MediaError::Busy)));
        assert!(matches!(tools.reset().await, Err(MediaError::Busy)));
        drop(job);
        tools.reset().await.unwrap();
        assert!(!up.exists());
    }

    /// Real network: downloads the pinned yt-dlp into a temp dir (unless bundled) and runs it.
    #[tokio::test]
    #[ignore]
    async fn real_yt_dlp_install() {
        let dir = tempfile::tempdir().unwrap();
        let p = Tools {
            dir: dir.path().to_path_buf(),
        }
        .yt_dlp()
        .await
        .unwrap();
        let out = tokio::process::Command::new(p)
            .arg("--version")
            .output()
            .await
            .unwrap();
        assert!(out.status.success());
    }

    /// Real network: asks GitHub for the latest releases and installs newer ones into a temp dir.
    #[tokio::test]
    #[ignore]
    async fn real_update_check() {
        let dir = tempfile::tempdir().unwrap();
        let tools = Tools {
            dir: dir.path().to_path_buf(),
        };
        for name in TOOL_NAMES {
            if let Some(src) = update_source(name) {
                let c = src.latest().await.unwrap().expect("a release");
                println!("{name}: latest {} ({})", c.version, c.url);
            }
        }
        // BtbN's feed + checksum parsing, whatever this machine is
        let c = Source::Ffmpeg("linux64")
            .latest()
            .await
            .unwrap()
            .expect("a build");
        println!("ffmpeg linux64: latest {} ({})", c.version, c.url);
        assert!(newer(&c.version, "9.0"));
        let report = tools.update().await.unwrap();
        println!("{report:?}");
        assert!(report.errors.is_empty(), "{:?}", report.errors);
        for u in &report.updated {
            assert_eq!(
                tools
                    .status()
                    .iter()
                    .find(|s| s.name == u.name)
                    .unwrap()
                    .source,
                ToolSource::Updated
            );
        }
    }

    /// Real network: the unpack path for every archive kind, on this machine's real downloads.
    #[tokio::test]
    #[ignore]
    async fn real_unpack_deno_and_btbn() {
        let dir = tempfile::tempdir().unwrap();
        let deno = fetch_verified(
            "https://github.com/denoland/deno/releases/download/v2.9.8/deno-aarch64-apple-darwin.zip",
            "9f0bf660393da2eaff044cdc7444cb08c73f235849b61d224d825a194ce7c98e",
        )
        .await
        .unwrap();
        unpack(deno, true, &["deno".into()], &dir.path().join("d"))
            .await
            .unwrap();
        assert!(dir.path().join("d/deno").metadata().unwrap().len() > 10 << 20);
        let ff = fetch_verified(
            &format!("https://github.com/{FFMPEG_REPO}/releases/download/{FFMPEG_TAG}/ffmpeg-n9.1-7-gb19b76de55-linuxarm64-lgpl-9.1.tar.xz"),
            "73e935cda863b75a3b6d7ff9e4ce69c6a07620de345f6bca4d4a1052ae011f34",
        )
        .await
        .unwrap();
        let m = ["ffmpeg", "ffprobe"]
            .map(|f| format!("ffmpeg-n9.1-7-gb19b76de55-linuxarm64-lgpl-9.1/bin/{f}"));
        unpack(ff, false, &m, &dir.path().join("f")).await.unwrap();
        assert!(dir.path().join("f/ffprobe").metadata().unwrap().len() > 10 << 20);
    }
}
