//! Native-messaging manifests for Chrome, Chromium, Edge, Brave, Vivaldi and Firefox.
//! Browser locations follow Prism's registration.rs (MIT).

use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::{Value, json};

use crate::HOST_NAME;

/// Fixed ID of the unpacked Chromium extension, from the public `key` in
/// extension/keys/public-key.txt (see extension/README.md).
pub const CHROME_EXTENSION_ID: &str = "cccdkdbfmemkeggiochpilcfjnhlpdla";
/// Firefox add-on ID (browser_specific_settings.gecko.id).
pub const FIREFOX_EXTENSION_ID: &str = "dm@dm.app";

const MANIFEST_FILE: &str = "com.dm.host.json";

/// Windows: (browser, vendor key below HKCU\Software, Firefox-style manifest).
const WIN_KEYS: [(&str, &str, bool); 6] = [
    ("Chrome", "Google\\Chrome", false),
    ("Chromium", "Chromium", false),
    ("Edge", "Microsoft\\Edge", false),
    ("Brave", "BraveSoftware\\Brave-Browser", false),
    ("Vivaldi", "Vivaldi", false),
    ("Firefox", "Mozilla", true),
];

fn manifest(host_exe: &Path, firefox: bool) -> Value {
    let mut m = json!({
        "name": HOST_NAME,
        "description": "Download Manager browser bridge",
        "path": host_exe.to_string_lossy(),
        "type": "stdio",
    });
    if firefox {
        m["allowed_extensions"] = json!([FIREFOX_EXTENSION_ID]);
    } else {
        m["allowed_origins"] = json!([format!("chrome-extension://{CHROME_EXTENSION_ID}/")]);
    }
    m
}

struct Target {
    browser: &'static str,
    firefox: bool,
    /// The browser's own folder: we only register browsers that have one.
    profile: PathBuf,
    /// Its NativeMessagingHosts folder.
    dir: PathBuf,
}

/// macOS and Linux manifest folders below `home`.
fn targets(os: &str, home: &Path) -> Vec<Target> {
    let chromium = |browser, base: &Path, sub: &str| Target {
        browser,
        firefox: false,
        profile: base.join(sub),
        dir: base.join(sub).join("NativeMessagingHosts"),
    };
    if os == "macos" {
        let b = home.join("Library/Application Support");
        vec![
            chromium("Chrome", &b, "Google/Chrome"),
            chromium("Chromium", &b, "Chromium"),
            chromium("Edge", &b, "Microsoft Edge"),
            chromium("Brave", &b, "BraveSoftware/Brave-Browser"),
            chromium("Vivaldi", &b, "Vivaldi"),
            Target {
                browser: "Firefox",
                firefox: true,
                profile: b.join("Firefox"),
                dir: b.join("Mozilla/NativeMessagingHosts"),
            },
        ]
    } else {
        // shortcut: ~/.config only (no $XDG_CONFIG_HOME, Snap or Flatpak browsers); add when asked.
        let b = home.join(".config");
        vec![
            chromium("Chrome", &b, "google-chrome"),
            chromium("Chromium", &b, "chromium"),
            chromium("Edge", &b, "microsoft-edge"),
            chromium("Brave", &b, "BraveSoftware/Brave-Browser"),
            chromium("Vivaldi", &b, "vivaldi"),
            Target {
                browser: "Firefox",
                firefox: true,
                profile: home.join(".mozilla"),
                dir: home.join(".mozilla/native-messaging-hosts"),
            },
        ]
    }
}

fn home() -> io::Result<PathBuf> {
    dirs::home_dir().ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no home folder"))
}

fn write_json(path: &Path, v: &Value) -> io::Result<()> {
    std::fs::write(path, serde_json::to_string_pretty(v)? + "\n")
}

fn remove(path: &Path) -> io::Result<()> {
    match std::fs::remove_file(path) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}

/// Writes manifests for every installed browser; returns the browsers registered.
fn register_at(os: &str, home: &Path, host_exe: &Path) -> io::Result<Vec<&'static str>> {
    let mut done = Vec::new();
    for t in targets(os, home) {
        if t.profile.is_dir() {
            std::fs::create_dir_all(&t.dir)?;
            write_json(&t.dir.join(MANIFEST_FILE), &manifest(host_exe, t.firefox))?;
            done.push(t.browser);
        }
    }
    Ok(done)
}

fn unregister_at(os: &str, home: &Path) -> io::Result<()> {
    targets(os, home)
        .iter()
        .try_for_each(|t| remove(&t.dir.join(MANIFEST_FILE)))
}

fn registered_at(os: &str, home: &Path) -> Vec<&'static str> {
    targets(os, home)
        .into_iter()
        .filter(|t| t.dir.join(MANIFEST_FILE).is_file())
        .map(|t| t.browser)
        .collect()
}

/// Runs `reg.exe` without a console window; true on success.
fn reg(args: &[&str]) -> io::Result<bool> {
    // Absolute: Windows searches our own (possibly writable, portable) folder before System32.
    let sys = std::env::var_os("SystemRoot").unwrap_or("C:\\Windows".into());
    let mut cmd = Command::new(PathBuf::from(sys).join("System32").join("reg.exe"));
    cmd.args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    Ok(cmd.status()?.success())
}

fn win_key(vendor: &str) -> String {
    format!("HKCU\\Software\\{vendor}\\NativeMessagingHosts\\{HOST_NAME}")
}

/// Windows keeps the manifests in `<data_dir>/native-messaging/`.
fn win_manifest_dir(host_exe: &Path) -> io::Result<PathBuf> {
    host_exe
        .parent()
        .and_then(crate::data_dir_for)
        .map(|d| d.join("native-messaging"))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no app data folder"))
}

fn win_manifest_path(dir: &Path, firefox: bool) -> PathBuf {
    dir.join(if firefox {
        "com.dm.host.firefox.json"
    } else {
        "com.dm.host.chromium.json"
    })
}

/// Write/repair the native-messaging manifests for every installed browser (Chrome, Edge,
/// Brave, Chromium, Vivaldi, Firefox). Called by the app on every start. Idempotent.
pub fn register(host_exe: &std::path::Path) -> std::io::Result<()> {
    if !cfg!(windows) {
        return register_at(std::env::consts::OS, &home()?, host_exe).map(drop);
    }
    let dir = win_manifest_dir(host_exe)?;
    std::fs::create_dir_all(&dir)?;
    for firefox in [false, true] {
        write_json(
            &win_manifest_path(&dir, firefox),
            &manifest(host_exe, firefox),
        )?;
    }
    // shortcut: keys are written for every browser, installed or not (harmless, a few bytes).
    for (browser, vendor, firefox) in WIN_KEYS {
        let json = win_manifest_path(&dir, firefox);
        let json = json.to_string_lossy();
        if !reg(&[
            "add",
            &win_key(vendor),
            "/ve",
            "/t",
            "REG_SZ",
            "/d",
            &json,
            "/f",
        ])? {
            return Err(io::Error::other(format!("reg add failed for {browser}")));
        }
    }
    Ok(())
}

/// Remove every manifest `register` wrote.
pub fn unregister() -> std::io::Result<()> {
    if !cfg!(windows) {
        return unregister_at(std::env::consts::OS, &home()?);
    }
    for (_, vendor, _) in WIN_KEYS {
        reg(&["delete", &win_key(vendor), "/f"])?; // false = key already gone
    }
    let dir = crate::exe_dir()
        .and_then(|d| crate::data_dir_for(&d))
        .map(|d| d.join("native-messaging"));
    if let Some(dir) = dir {
        remove(&win_manifest_path(&dir, false))?;
        remove(&win_manifest_path(&dir, true))?;
    }
    Ok(())
}

/// Browsers that currently have our manifest (for the app's `browser_status`).
pub fn registered_browsers() -> Vec<&'static str> {
    if cfg!(windows) {
        return WIN_KEYS
            .iter()
            .filter(|(_, vendor, _)| reg(&["query", &win_key(vendor), "/ve"]).unwrap_or(false))
            .map(|(b, ..)| *b)
            .collect();
    }
    home()
        .map(|h| registered_at(std::env::consts::OS, &h))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manifests() {
        let exe = Path::new("/opt/dm/dm-native-host");
        let c = manifest(exe, false);
        assert_eq!(c["name"], "com.dm.host");
        assert_eq!(c["type"], "stdio");
        assert_eq!(c["path"], "/opt/dm/dm-native-host");
        assert_eq!(
            c["allowed_origins"],
            json!(["chrome-extension://cccdkdbfmemkeggiochpilcfjnhlpdla/"])
        );
        assert!(c.get("allowed_extensions").is_none());
        let f = manifest(exe, true);
        assert_eq!(f["allowed_extensions"], json!(["dm@dm.app"]));
        assert!(f.get("allowed_origins").is_none());
    }

    #[test]
    fn macos_only_installed_browsers_and_idempotent() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        let base = h.join("Library/Application Support");
        std::fs::create_dir_all(base.join("Google/Chrome")).unwrap();
        std::fs::create_dir_all(base.join("Firefox")).unwrap();
        let exe = Path::new("/Applications/DM.app/Contents/MacOS/dm-native-host");
        for _ in 0..2 {
            assert_eq!(register_at("macos", h, exe).unwrap(), ["Chrome", "Firefox"]);
        }
        let chrome: Value = serde_json::from_str(
            &std::fs::read_to_string(
                base.join("Google/Chrome/NativeMessagingHosts/com.dm.host.json"),
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(chrome, manifest(exe, false));
        let ff =
            std::fs::read_to_string(base.join("Mozilla/NativeMessagingHosts/com.dm.host.json"))
                .unwrap();
        assert!(ff.contains("dm@dm.app"));
        assert!(
            !base.join("Microsoft Edge").exists(),
            "never creates folders of missing browsers"
        );
        assert_eq!(registered_at("macos", h), ["Chrome", "Firefox"]);

        unregister_at("macos", h).unwrap();
        unregister_at("macos", h).unwrap();
        assert!(registered_at("macos", h).is_empty());
    }

    #[test]
    fn linux_paths() {
        let home = tempfile::tempdir().unwrap();
        let h = home.path();
        std::fs::create_dir_all(h.join(".config/BraveSoftware/Brave-Browser")).unwrap();
        std::fs::create_dir_all(h.join(".mozilla")).unwrap();
        assert_eq!(
            register_at("linux", h, Path::new("/usr/bin/dm-native-host")).unwrap(),
            ["Brave", "Firefox"]
        );
        assert!(
            h.join(".config/BraveSoftware/Brave-Browser/NativeMessagingHosts/com.dm.host.json")
                .is_file()
        );
        assert!(
            h.join(".mozilla/native-messaging-hosts/com.dm.host.json")
                .is_file()
        );
    }

    #[test]
    fn windows_keys() {
        assert_eq!(
            win_key("Google\\Chrome"),
            "HKCU\\Software\\Google\\Chrome\\NativeMessagingHosts\\com.dm.host"
        );
        let d = Path::new("C:\\dm");
        assert!(win_manifest_path(d, true).ends_with("com.dm.host.firefox.json"));
    }
}
