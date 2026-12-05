//! Default settings, categories, save rules, schedule times.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::{Category, Schedule, Settings};

pub(crate) fn default_settings(download_dir: &Path) -> Settings {
    let cat = |name: &str, exts: &str| Category {
        name: name.into(),
        extensions: exts.split_whitespace().map(String::from).collect(),
        dir: download_dir.join(name).to_string_lossy().into_owned(),
    };
    Settings {
        download_dir: download_dir.to_string_lossy().into_owned(),
        categories: vec![
            cat("Video", "mp4 mkv webm avi mov wmv flv m4v mpg mpeg 3gp ts"),
            cat("Music", "mp3 m4a aac flac wav ogg opus wma"),
            cat(
                "Documents",
                "pdf doc docx xls xlsx ppt pptx odt ods odp txt rtf csv epub",
            ),
            cat("Compressed", "zip rar 7z tar gz tgz bz2 xz zst iso"),
            cat("Programs", "exe msi dmg pkg deb rpm appimage apk"),
            cat("Other", ""),
        ],
        connections: 8,
        speed_limit: None,
        max_retries: 5,
        clipboard_watch: false,
        notify_on_complete: true,
        browser_integration: true,
        ui: serde_json::json!({}),
        auto_update_tools: true,
        tools_checked_at: None,
    }
}

pub(crate) fn category_for(s: &Settings, file_name: &str) -> String {
    let ext = Path::new(file_name)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    s.categories
        .iter()
        .find(|c| !ext.is_empty() && c.extensions.contains(&ext))
        .map_or_else(|| "Other".into(), |c| c.name.clone())
}

pub(crate) fn category_dir(s: &Settings, category: &str) -> String {
    s.categories
        .iter()
        .find(|c| c.name == category && !c.dir.is_empty())
        .map_or_else(|| s.download_dir.clone(), |c| c.dir.clone())
}

/// Last URL path segment, decoded and made safe; "download" when there is none.
pub(crate) fn name_from_url(url: &str) -> String {
    let seg = url::Url::parse(url)
        .ok()
        .and_then(|u| {
            u.path_segments()
                .and_then(|mut s| s.next_back().map(String::from))
        })
        .unwrap_or_default();
    let name = percent_encoding::percent_decode_str(&seg).decode_utf8_lossy();
    let name = dm_engine::sanitize_file_name(&name);
    if name.trim().is_empty() {
        "download".into()
    } else {
        name
    }
}

/// `name`, else `name (1).ext`, `name (2).ext`... not on disk (also as `.dmpart`) and not `taken`.
pub(crate) fn unique_name(dir: &Path, name: &str, taken: &HashSet<String>) -> String {
    let p = Path::new(name);
    let stem = p
        .file_stem()
        .map_or(name.into(), |s| s.to_string_lossy().into_owned());
    let ext = p
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    (0..)
        .map(|n| {
            if n == 0 {
                name.to_string()
            } else {
                format!("{stem} ({n}){ext}")
            }
        })
        .find(|c| {
            !taken.contains(c) && !dir.join(c).exists() && !dir.join(format!("{c}.dmpart")).exists()
        })
        .unwrap()
}

/// Moves yt-dlp's finished `main` from `stage` into `dir` without replacing anything
/// (`x.mp4`, else `x (1).mp4`, …), then any side files (`x.en.vtt`) under main's final stem,
/// then removes `stage` if it is empty. Returns main's new path.
pub(crate) fn publish(stage: &Path, main: &Path, dir: &Path) -> std::io::Result<PathBuf> {
    let file = main.file_name().unwrap_or_default();
    let to = dm_engine::finalize(main, &dir.join(file))?;
    let (old, new) = (
        main.file_stem().unwrap_or_default().to_string_lossy(),
        to.file_stem().unwrap_or_default().to_string_lossy(),
    );
    for e in std::fs::read_dir(stage)?.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let name = name
            .strip_prefix(&*old)
            .map_or(name.clone(), |rest| format!("{new}{rest}"));
        if let Err(err) = dm_engine::finalize(&e.path(), &dir.join(&name)) {
            tracing::warn!("moving {name}: {err}"); // left in the stage folder, never deleted
        }
    }
    let _ = std::fs::remove_dir(stage);
    Ok(to)
}

pub(crate) fn part_path(dir: &str, file_name: &str) -> PathBuf {
    Path::new(dir).join(format!("{file_name}.dmpart"))
}

/// "HH:MM", 24 h, zero-padded (schedules compare these strings).
pub(crate) fn valid_hm(s: &str) -> bool {
    let b = s.as_bytes();
    b.len() == 5
        && b[2] == b':'
        && s[..2]
            .parse::<u8>()
            .is_ok_and(|h| h < 24 && b[0].is_ascii_digit() && b[1].is_ascii_digit())
        && s[3..]
            .parse::<u8>()
            .is_ok_and(|m| m < 60 && b[3].is_ascii_digit() && b[4].is_ascii_digit())
}

pub(crate) fn day_matches(s: &Schedule, weekday_from_sunday: u8) -> bool {
    s.days.is_empty() || s.days.contains(&weekday_from_sunday)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn categories_and_names() {
        let s = default_settings(Path::new("/dl"));
        assert_eq!(category_for(&s, "a.MP4"), "Video");
        assert_eq!(category_for(&s, "a.tar.gz"), "Compressed");
        assert_eq!(category_for(&s, "README"), "Other");
        assert_eq!(
            category_dir(&s, "Music"),
            Path::new("/dl").join("Music").to_string_lossy()
        );
        assert_eq!(category_dir(&s, "Nope"), "/dl");
        let names: Vec<_> = s.categories.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            names,
            [
                "Video",
                "Music",
                "Documents",
                "Compressed",
                "Programs",
                "Other"
            ]
        );
    }

    #[test]
    fn unique_names() {
        let d = tempfile::tempdir().unwrap();
        std::fs::write(d.path().join("a.zip"), b"").unwrap();
        std::fs::write(d.path().join("a (1).zip.dmpart"), b"").unwrap();
        let taken = HashSet::from(["a (2).zip".to_string()]);
        assert_eq!(unique_name(d.path(), "a.zip", &taken), "a (3).zip");
        assert_eq!(unique_name(d.path(), "b", &taken), "b");
    }

    #[test]
    fn publish_never_replaces_and_cleans_the_stage() {
        let d = tempfile::tempdir().unwrap();
        let dir = d.path();
        let job = |id: u32, name: &str, sides: &[&str]| {
            let stage = dir.join(format!(".dm-{id}"));
            std::fs::create_dir_all(&stage).unwrap();
            for s in sides {
                std::fs::write(stage.join(s), s).unwrap();
            }
            std::fs::write(stage.join(name), id.to_string()).unwrap();
            let to = publish(&stage, &stage.join(name), dir).unwrap();
            assert!(!stage.exists());
            to
        };
        // the same video twice
        assert_eq!(job(1, "x [id].mp4", &[]), dir.join("x [id].mp4"));
        assert_eq!(
            job(2, "x [id].mp4", &["x [id].en.vtt"]),
            dir.join("x [id] (1).mp4")
        );
        assert_eq!(std::fs::read(dir.join("x [id].mp4")).unwrap(), b"1");
        assert_eq!(std::fs::read(dir.join("x [id] (1).mp4")).unwrap(), b"2");
        assert!(dir.join("x [id] (1).en.vtt").is_file());
        // a custom stem, as core sanitizes it before yt-dlp sees it
        let stem = dm_engine::sanitize_file_name("My: clip?");
        assert_eq!(job(3, &format!("{stem}.mp4"), &[]), dir.join("My clip.mp4"));
    }

    use proptest::prelude::*;

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn valid_hm_matches_the_spec(s in prop_oneof![
            any::<String>(),
            "[0-9+ -]{0,3}:[0-9+ -]{0,3}",
            "[0-2٣][0-9]:[0-6][0-9]",
            ".{2}:.{2}",
        ]) {
            let b = s.as_bytes();
            let digits = |i: usize, j: usize| -> Option<u32> {
                b[i..j].iter().all(u8::is_ascii_digit).then(|| s[i..j].parse().unwrap())
            };
            let want = b.len() == 5 && b[2] == b':'
                && digits(0, 2).is_some_and(|h| h < 24)
                && digits(3, 5).is_some_and(|m| m < 60);
            prop_assert_eq!(valid_hm(&s), want, "{:?}", s);
        }

        #[test]
        fn every_real_time_is_valid(h in 0u32..24, m in 0u32..60) {
            let s = format!("{h:02}:{m:02}");
            prop_assert!(valid_hm(&s));
        }

        #[test]
        fn name_from_url_is_safe(path in "(/[^?#]{0,30}){0,4}", host in "[a-z]{1,8}") {
            let n = name_from_url(&format!("https://{host}{path}"));
            prop_assert!(!n.is_empty() && n.len() <= 200);
            prop_assert!(!n.contains(['/', '\\', '\0']), "{:?}", n);
            prop_assert_eq!(dm_engine::sanitize_file_name(&n), n);
        }

        #[test]
        fn name_from_any_string_never_panics(s in any::<String>()) {
            prop_assert!(!name_from_url(&s).is_empty());
        }

        #[test]
        fn category_is_always_known(name in any::<String>()) {
            let s = default_settings(Path::new("/dl"));
            let c = category_for(&s, &name);
            prop_assert!(s.categories.iter().any(|k| k.name == c));
        }
    }

    #[test]
    fn hm() {
        assert!(valid_hm("01:00") && valid_hm("23:59"));
        assert!(
            !valid_hm("24:00") && !valid_hm("1:00") && !valid_hm("01:60") && !valid_hm("+1:00")
        );
    }
}
