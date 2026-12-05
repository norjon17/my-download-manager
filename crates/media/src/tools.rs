//! Finding yt-dlp/ffmpeg, and downloading pinned, SHA-256-verified copies into `Tools::dir`.

use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::{MediaError, Tools};

const YT_DLP_VERSION: &str = "2026.11.23";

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

impl Tools {
    /// Path to yt-dlp: only the pinned, hash-checked build in `dir` (downloaded when missing or
    /// stale). Distro copies on PATH can be years old with known holes (CVE-2024-38519), so PATH
    /// is used only on platforms we have no pinned build for.
    pub async fn yt_dlp(&self) -> Result<PathBuf, MediaError> {
        let Some((asset, sha)) = yt_dlp_asset() else {
            return self.find("yt-dlp").ok_or_else(|| {
                MediaError::MissingTool(format!(
                    "no yt-dlp build for this platform; put yt-dlp in {}",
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

    /// Path to ffmpeg, same rules. Downloaded only on Windows; macOS/Linux users install it from their package manager.
    pub async fn ffmpeg(&self) -> Result<PathBuf, MediaError> {
        if let Some(p) = self.find("ffmpeg") {
            return Ok(p);
        }
        let missing = |how: &str| {
            MediaError::MissingTool(format!(
                "ffmpeg was not found. {how}, or put ffmpeg and ffprobe in {}",
                self.dir.display()
            ))
        };
        if cfg!(target_os = "macos") {
            return Err(missing("Install it with `brew install ffmpeg`"));
        }
        if !cfg!(windows) {
            return Err(missing(
                "Install it with your package manager (e.g. `sudo apt install ffmpeg` or `sudo dnf install ffmpeg`)",
            ));
        }
        let (name, sha) = ffmpeg_windows_asset()
            .ok_or_else(|| missing("No ffmpeg build for this CPU; download one"))?;
        let _guard = INSTALL.lock().await;
        if let Some(p) = self.find("ffmpeg") {
            return Ok(p);
        }
        let url = format!(
            "https://github.com/BtbN/FFmpeg-Builds/releases/download/{FFMPEG_TAG}/{name}.zip"
        );
        let bytes = fetch_verified(&url, sha).await?;
        install_ffmpeg_zip(&bytes, &self.dir, name).await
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

/// Absolute path to a Windows system program, so a planted copy on PATH is never run.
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
    let io = |e: std::io::Error| {
        MediaError::MissingTool(format!("could not install {}: {e}", dest.display()))
    };
    let tmp = dest.with_extension("download");
    tokio::fs::create_dir_all(dest.parent().unwrap_or(Path::new(".")))
        .await
        .map_err(io)?;
    tokio::fs::write(&tmp, bytes).await.map_err(io)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o755))
            .await
            .map_err(io)?;
    }
    tokio::fs::rename(&tmp, dest).await.map_err(io)?;
    Ok(dest.to_path_buf())
}

/// Unzips with Windows' own tar.exe (bsdtar, Windows 10 1803+), then moves ffmpeg.exe and ffprobe.exe into `dir`.
async fn install_ffmpeg_zip(bytes: &[u8], dir: &Path, name: &str) -> Result<PathBuf, MediaError> {
    let io = |e: std::io::Error| {
        MediaError::MissingTool(format!(
            "could not install ffmpeg into {}: {e}",
            dir.display()
        ))
    };
    let (zip, unpacked) = (dir.join("ffmpeg.zip.download"), dir.join("ffmpeg.unpack"));
    let _ = tokio::fs::remove_dir_all(&unpacked).await;
    tokio::fs::create_dir_all(&unpacked).await.map_err(io)?;
    tokio::fs::write(&zip, bytes).await.map_err(io)?;
    let ok = tokio::process::Command::new(system32("tar.exe"))
        .arg("-xf")
        .arg(&zip)
        .arg("-C")
        .arg(&unpacked)
        .status()
        .await
        .map_err(io)?
        .success();
    let result = async {
        if !ok {
            return Err(MediaError::MissingTool(
                "could not unpack the ffmpeg download".into(),
            ));
        }
        for tool in ["ffprobe.exe", "ffmpeg.exe"] {
            tokio::fs::rename(unpacked.join(name).join("bin").join(tool), dir.join(tool))
                .await
                .map_err(io)?;
        }
        Ok(dir.join("ffmpeg.exe"))
    }
    .await;
    let _ = tokio::fs::remove_file(&zip).await;
    let _ = tokio::fs::remove_dir_all(&unpacked).await;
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

    /// Real network: downloads the pinned yt-dlp into a temp dir (unless on PATH) and runs it.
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
}
