//! Native-messaging host + browser registration. Owned by browser-ext-dev.
//! CONTRACT: see docs/plan/CONTRACTS.md ("Browser bridge" and "Loopback IPC").
//!
//! Layout and ideas adapted from Prism's prism-native-host (MIT,
//! Copyright (c) Prism Download Manager contributors).

mod framing;
mod host;
mod register;

use std::path::{Path, PathBuf};

pub use framing::{FrameError, MAX_MESSAGE, read_message, write_message};
pub use host::Host;
pub use register::{
    CHROME_EXTENSION_ID, FIREFOX_EXTENSION_ID, register, registered_browsers, unregister,
};

/// Host name registered with browsers.
pub const HOST_NAME: &str = "com.dm.host";

/// Tauri identifier of the app (its data folder name).
pub const APP_ID: &str = "com.dm.app";

/// The app's data folder, by the same rule as the app (CONTRACTS.md "Data folder"):
/// `<exe_dir>/data` when a `portable` file sits beside the executable, else Tauri 2's
/// `app_data_dir` = `dirs::data_dir()/com.dm.app` (macOS ~/Library/Application Support,
/// Windows %APPDATA% (Roaming), Linux $XDG_DATA_HOME or ~/.local/share).
pub fn data_dir_for(exe_dir: &Path) -> Option<PathBuf> {
    let root = portable_root(exe_dir);
    if root.join("portable").exists() {
        return Some(root.join("data"));
    }
    dirs::data_dir().map(|d| d.join(APP_ID))
}

/// Folder holding the `portable` marker: the executable's folder, or the folder
/// beside the `.app` bundle on macOS (`X.app/Contents/MacOS`). The app uses this too.
pub fn portable_root(exe_dir: &Path) -> PathBuf {
    match exe_dir.ancestors().nth(2) {
        Some(app) if app.extension().is_some_and(|e| e == "app") => {
            app.parent().unwrap_or(app).to_path_buf()
        }
        _ => exe_dir.to_path_buf(),
    }
}

/// Folder of the running executable (the host and the app sit side by side).
pub fn exe_dir() -> Option<PathBuf> {
    std::env::current_exe()
        .ok()?
        .parent()
        .map(Path::to_path_buf)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_marker_wins() {
        let t = tempfile::tempdir().unwrap();
        assert_ne!(data_dir_for(t.path()), Some(t.path().join("data")));
        std::fs::write(t.path().join("portable"), "").unwrap();
        assert_eq!(data_dir_for(t.path()), Some(t.path().join("data")));
    }

    #[test]
    fn portable_root_is_beside_exe_or_app_bundle() {
        assert_eq!(portable_root(Path::new("/x/dm")), Path::new("/x/dm"));
        assert_eq!(
            portable_root(Path::new("/x/usb/Download Manager.app/Contents/MacOS")),
            Path::new("/x/usb")
        );
    }
}
