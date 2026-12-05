//! Pure functions: yt-dlp JSON, yt-dlp/ffmpeg progress lines, error text, argument lists.
//! No I/O here so everything is unit-tested with fixture strings.

use std::collections::BTreeSet;
use std::path::PathBuf;

use serde_json::Value;

use crate::{
    AudioFormat, Container, MediaChoice, MediaError, MediaEvent, MediaFormat, MediaInfo,
    PlaylistEntry, Stage,
};

/// yt-dlp progress line: numbers first, format id last (it may contain anything). NA = unknown.
pub const DL_TEMPLATE: &str = "download:DMP %(progress.downloaded_bytes)s %(progress.total_bytes)s \
%(progress.total_bytes_estimate)s %(progress.speed)s %(progress.eta)s %(info.format_id)s";
pub const PP_TEMPLATE: &str = "postprocess:DMPP %(progress.status)s %(progress.postprocessor)s";
pub const FILE_PRINT: &str = "after_move:DMFILE %(filepath)s";

// ---------- yt-dlp -J ----------

pub fn parse_info(json: &str, url: &str) -> Result<MediaInfo, MediaError> {
    let v: Value = serde_json::from_str(json)
        .map_err(|e| MediaError::Failed(format!("yt-dlp gave unreadable output: {e}")))?;
    if v["is_live"] == true || v["live_status"] == "is_live" {
        return Err(MediaError::Live);
    }
    if v["live_status"] == "is_upcoming" {
        return Err(MediaError::Failed("This video hasn't started yet.".into()));
    }
    let entries = match v["entries"].as_array() {
        Some(list) if v["_type"] == "playlist" => list
            .iter()
            .filter_map(|e| {
                let url = e["url"].as_str().or(e["webpage_url"].as_str())?.to_string();
                Some(PlaylistEntry {
                    title: e["title"].as_str().unwrap_or(&url).to_string(),
                    url,
                })
            })
            .collect(),
        _ => vec![],
    };
    let all: &[Value] = v["formats"].as_array().map_or(&[], |f| f.as_slice());
    let formats: Vec<&Value> = all.iter().filter(|f| f["has_drm"] != true).collect();
    if !all.is_empty() && formats.is_empty() {
        return Err(MediaError::Drm);
    }
    let duration = v["duration"].as_f64();
    Ok(MediaInfo {
        url: v["webpage_url"].as_str().unwrap_or(url).to_string(),
        title: v["title"].as_str().unwrap_or(url).to_string(),
        duration_secs: duration,
        thumbnail: v["thumbnail"].as_str().map(str::to_string),
        formats: video_formats(&formats, duration),
        entries,
        is_live: false,
    })
}

/// One choice per distinct height, best first; label/size describe what `-S res,fps,vcodec:h264` picks.
fn video_formats(formats: &[&Value], duration: Option<f64>) -> Vec<MediaFormat> {
    let is_video = |f: &&&Value| f["vcodec"] != "none" && f["height"].as_u64().is_some();
    let heights: BTreeSet<u64> = formats
        .iter()
        .filter(is_video)
        .filter_map(|f| f["height"].as_u64())
        .collect();
    let best_audio = formats
        .iter()
        .filter(|f| f["vcodec"] == "none" && f["acodec"].as_str().is_some_and(|a| a != "none"))
        .max_by_key(|f| {
            (
                f["acodec"].as_str().is_some_and(|a| a.starts_with("mp4a")),
                num(f, "abr").or(num(f, "tbr")).unwrap_or(0.0) as u64,
            )
        });
    if heights.is_empty() && formats.iter().any(|f| f["vcodec"] != "none") {
        // direct links often carry no height/codec: still offer the one video there is
        return vec![MediaFormat {
            selector: "bv*+ba/b".into(),
            label: "Best available".into(),
            height: None,
            vcodec: None,
            fps: None,
            approx_size: None,
        }];
    }
    heights
        .into_iter()
        .rev()
        .filter_map(|h| {
            let f = formats
                .iter()
                .filter(is_video)
                .filter(|f| f["height"].as_u64() == Some(h))
                .max_by_key(|f| {
                    (
                        num(f, "fps").unwrap_or(0.0) as u64,
                        f["vcodec"]
                            .as_str()
                            .is_some_and(|c| codec_name(c) == "H.264"),
                        num(f, "tbr").unwrap_or(0.0) as u64,
                    )
                })?;
            let vcodec = f["vcodec"].as_str().map(codec_name);
            let fps = num(f, "fps").map(|x| x as f32);
            let audio = if f["acodec"] == "none" {
                best_audio.map(|a| size(a, duration))
            } else {
                Some(Some(0))
            };
            let approx_size = match (size(f, duration), audio) {
                (Some(v), Some(Some(a))) => Some(v.saturating_add(a)),
                (Some(v), None) => Some(v), // site has no separate audio: the video stream is all there is
                _ => None,
            };
            let mut label = format!("{h}p");
            if let Some(c) = &vcodec {
                label += &format!(" {c}");
            }
            if let Some(r) = fps.filter(|r| *r > 30.5) {
                label += &format!(" {}fps", r.round());
            }
            Some(MediaFormat {
                selector: format!("bv*[height<={h}]+ba/b[height<={h}]"),
                label,
                height: Some(h as u32),
                vcodec,
                fps,
                approx_size,
            })
        })
        .collect()
}

fn num(f: &Value, key: &str) -> Option<f64> {
    f[key].as_f64()
}

fn size(f: &Value, duration: Option<f64>) -> Option<u64> {
    f["filesize"]
        .as_u64()
        .or(f["filesize_approx"].as_u64())
        .or_else(|| Some((duration? * num(f, "tbr")? * 125.0) as u64)) // tbr is kbit/s
}

fn codec_name(vcodec: &str) -> String {
    let base = vcodec
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    match base.as_str() {
        "avc1" | "avc3" | "h264" => "H.264",
        "hev1" | "hvc1" | "h265" | "hevc" => "H.265",
        "vp09" | "vp9" => "VP9",
        "av01" | "av1" => "AV1",
        "vp8" => "VP8",
        _ => return base.to_uppercase(),
    }
    .into()
}

// ---------- yt-dlp errors ----------

/// (substrings of yt-dlp's error text, message for the user); first match wins. From video-downloader (MIT).
const ERRORS: &[(&[&str], &str)] = &[
    (
        &[
            "sign in to confirm your age",
            "age-restricted",
            "private video",
            "sign in required",
            "login required",
        ],
        "This video is private or age-restricted and needs a signed-in account.",
    ),
    (
        &["not a bot"],
        "The site wants to confirm you're not a bot. Wait a while and try again.",
    ),
    (
        &["members-only", "available to this channel's members"],
        "This video is for channel members only.",
    ),
    (
        &[
            "available in your country",
            "not available from your location",
            "geo restriction",
        ],
        "This video is blocked in your country.",
    ),
    (
        &["http error 429", "too many requests"],
        "The site is limiting requests. Wait a few minutes and try again.",
    ),
    (
        &[
            "getaddrinfo failed",
            "nodename nor servname",
            "name or service not known",
            "temporary failure in name resolution",
            "network is unreachable",
            "timed out",
        ],
        "Can't reach the site. Check your internet connection.",
    ),
    (
        &["premieres in", "live event will begin"],
        "This video hasn't started yet.",
    ),
    (
        &["copyright grounds"],
        "This video was removed for copyright reasons.",
    ),
    (
        &[
            "unavailable",
            "does not exist",
            "has been removed",
            "http error 404",
        ],
        "This video is unavailable (deleted or private).",
    ),
    (&["no space left"], "The disk is full."),
];

/// Turns yt-dlp's stderr into a MediaError; uses the last "ERROR:" line, else the last non-empty line.
pub fn friendly_error(stderr: &str) -> MediaError {
    let lines = stderr.lines().map(str::trim).filter(|l| !l.is_empty());
    let line = lines
        .clone()
        .rev()
        .find(|l| l.starts_with("ERROR:"))
        .or(lines.clone().next_back())
        .unwrap_or("yt-dlp failed");
    let lower = line.to_lowercase();
    if lower.contains("unsupported url") || lower.contains("is not a valid url") {
        return MediaError::Unsupported;
    }
    if lower.contains("drm") {
        return MediaError::Drm;
    }
    let text = ERRORS
        .iter()
        .find(|(needles, _)| needles.iter().any(|n| lower.contains(n)))
        .map(|(_, t)| t.to_string());
    let text = text.unwrap_or_else(|| line.trim_start_matches("ERROR:").trim().to_string());
    MediaError::Failed(if text.is_empty() {
        "yt-dlp failed".into()
    } else {
        text
    })
}

/// yt-dlp saw the page but no downloadable format: with logged-in YouTube cookies this happens
/// when the JS challenge can't be solved, and the same page works without the cookies.
pub fn no_formats(stderr: &str) -> bool {
    stderr.lines().any(|l| {
        let l = l.to_lowercase();
        l.starts_with("error:")
            && (l.contains("requested format is not available")
                || l.contains("only images are available"))
    })
}

// ---------- yt-dlp download progress ----------

pub enum DlLine {
    Event(MediaEvent),
    File(PathBuf),
}

/// Sums streams (video then audio are separate files) so `downloaded` never goes backwards.
#[derive(Default)]
pub struct DlProgress {
    format_id: String,
    base: u64,
    done: u64,
    total: Option<u64>,
}

impl DlProgress {
    pub fn feed(&mut self, line: &str) -> Option<DlLine> {
        if let Some(path) = line.strip_prefix("DMFILE ") {
            return Some(DlLine::File(PathBuf::from(path)));
        }
        if let Some(rest) = line.strip_prefix("DMPP ") {
            let (status, pp) = rest.split_once(' ')?;
            // MoveFiles only renames the finished file: not worth a "Converting" stage
            return (status == "started" && pp != "MoveFiles")
                .then(|| self.event(0, None, Stage::Converting));
        }
        let mut p = line.strip_prefix("DMP ")?.splitn(6, ' ');
        let mut n = || {
            p.next()
                .and_then(|x| x.parse::<f64>().ok())
                .map(|x| x as u64)
        };
        let (done, total, estimate, speed, eta) = (n(), n(), n(), n(), n());
        let format_id = p.next().unwrap_or_default();
        if format_id != self.format_id {
            self.base = self
                .base
                .saturating_add(self.total.unwrap_or(0).max(self.done));
            (self.format_id, self.done, self.total) = (format_id.to_string(), 0, None);
        }
        self.done = done.unwrap_or(self.done);
        self.total = total.or(estimate);
        Some(self.event(speed.unwrap_or(0), eta, Stage::Downloading))
    }

    fn event(&self, speed: u64, eta_secs: Option<u64>, stage: Stage) -> DlLine {
        // saturating: yt-dlp may print `inf` or huge sizes, which cast to u64::MAX
        let total = self
            .total
            .map(|t| self.base.saturating_add(t.max(self.done)));
        DlLine::Event(MediaEvent::Progress {
            downloaded: self.base.saturating_add(self.done),
            total,
            speed,
            eta_secs,
            stage,
        })
    }
}

pub fn choice_args(choice: &MediaChoice) -> Vec<String> {
    let mut a: Vec<String> = vec![];
    let mut push = |xs: &[&str]| a.extend(xs.iter().map(|x| x.to_string()));
    match choice {
        MediaChoice::Video {
            selector,
            container,
            subtitles,
            embed_thumbnail_and_chapters,
        } => {
            let (ext, sort) = match container {
                Container::Mp4 => ("mp4", "res,fps,vcodec:h264,acodec:aac"), // plays everywhere (QuickTime, Windows player)
                Container::Mkv => ("mkv", "res,fps,vcodec:h264,acodec:aac"),
                Container::Webm => ("webm", "res,fps,vcodec:vp9,acodec:opus"), // webm only holds VP8/VP9/AV1 + Vorbis/Opus
            };
            push(&["-f", selector, "-S", sort, "--merge-output-format", ext]);
            if *container != Container::Webm {
                push(&["--remux-video", ext]); // a single pre-muxed stream may come in another container
            }
            if *subtitles {
                push(&[
                    "--write-subs",
                    "--sub-langs",
                    "all,-live_chat",
                    "--embed-subs",
                ]);
            }
            if *embed_thumbnail_and_chapters {
                push(&["--embed-chapters"]);
                if *container != Container::Webm {
                    push(&["--embed-thumbnail"]); // yt-dlp can't embed covers in webm and would fail the job
                }
            }
        }
        MediaChoice::Audio {
            format,
            kbps,
            cover_art,
            tags,
            normalize,
        } => {
            let (name, codec) = audio_codec(*format);
            let q = format!("{kbps}K");
            push(&[
                "-f",
                "ba/b",
                "-x",
                "--audio-format",
                name,
                "--audio-quality",
                &q,
            ]);
            if *cover_art && *format != AudioFormat::Wav {
                push(&["--embed-thumbnail"]); // wav has no cover art slot; yt-dlp would fail
            }
            if *tags {
                push(&["--embed-metadata"]);
            }
            if *normalize {
                // the explicit codec overrides yt-dlp's "-acodec copy" (same-codec sources), which can't be filtered
                let mut pp = format!("ExtractAudio:-af loudnorm -c:a {codec}");
                if lossy(*format) {
                    pp += &format!(" -b:a {kbps}k");
                }
                push(&["--postprocessor-args", &pp]);
            }
        }
    }
    a
}

/// (yt-dlp/extension name, ffmpeg encoder)
pub fn audio_codec(f: AudioFormat) -> (&'static str, &'static str) {
    match f {
        AudioFormat::Mp3 => ("mp3", "libmp3lame"),
        AudioFormat::M4a => ("m4a", "aac"),
        AudioFormat::Opus => ("opus", "libopus"),
        AudioFormat::Wav => ("wav", "pcm_s16le"),
        AudioFormat::Flac => ("flac", "flac"),
    }
}

fn lossy(f: AudioFormat) -> bool {
    matches!(f, AudioFormat::Mp3 | AudioFormat::M4a | AudioFormat::Opus)
}

// ---------- ffmpeg ----------

/// From `ffmpeg -i <file>` stderr: (duration in ms, codec of the first audio stream).
pub fn probe(stderr: &str) -> (Option<u64>, Option<String>) {
    let duration = stderr.lines().find_map(|l| {
        let t = l.trim().strip_prefix("Duration: ")?.split(',').next()?;
        let mut parts = t.split(':').map(|x| x.parse::<f64>().ok());
        let (h, m, s) = (parts.next()??, parts.next()??, parts.next()??);
        Some(((h * 3600.0 + m * 60.0 + s) * 1000.0) as u64)
    });
    let codec = stderr.lines().find_map(|l| {
        let rest = l.trim().strip_prefix("Stream #")?.split_once("Audio: ")?.1;
        rest.split([' ', ',']).next().map(str::to_string)
    });
    (duration, codec)
}

/// ffmpeg encoder arguments for one target; M4A copies AAC sources untouched.
pub fn convert_args(format: AudioFormat, kbps: u32, src_codec: Option<&str>) -> Vec<String> {
    let b = format!("{kbps}k");
    let a: &[&str] = match format {
        AudioFormat::Mp3 => &["-c:a", "libmp3lame", "-b:a", &b, "-id3v2_version", "3"],
        AudioFormat::M4a if src_codec == Some("aac") => {
            &["-c:a", "copy", "-movflags", "+faststart"]
        }
        AudioFormat::M4a => &["-c:a", "aac", "-b:a", &b, "-movflags", "+faststart"],
        AudioFormat::Opus => &["-c:a", "libopus", "-b:a", &b],
        AudioFormat::Wav => &["-c:a", "pcm_s16le"],
        AudioFormat::Flac => &["-c:a", "flac"],
    };
    a.iter().map(|x| x.to_string()).collect()
}

/// Reads `ffmpeg -progress pipe:1` key=value blocks. Units: milliseconds of media (see `convert`).
#[derive(Default)]
pub struct FfProgress {
    done_ms: u64,
    speed: f64,
}

impl FfProgress {
    pub fn feed(&mut self, line: &str, total_ms: Option<u64>) -> Option<MediaEvent> {
        let (key, value) = line.trim().split_once('=')?;
        match key {
            // out_time_ms is also microseconds (an old ffmpeg naming bug); prefer out_time_us when present
            "out_time_us" | "out_time_ms" => {
                self.done_ms = value.parse::<u64>().map_or(self.done_ms, |us| us / 1000)
            }
            "speed" => self.speed = value.trim_end_matches('x').trim().parse().unwrap_or(0.0),
            "progress" => {
                let ms_per_sec = (self.speed * 1000.0) as u64;
                let eta_secs = total_ms
                    .filter(|_| ms_per_sec > 0)
                    .map(|t| t.saturating_sub(self.done_ms) / ms_per_sec);
                return Some(MediaEvent::Progress {
                    downloaded: self.done_ms,
                    total: total_ms,
                    speed: ms_per_sec,
                    eta_secs,
                    stage: Stage::Converting,
                });
            }
            _ => {}
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIDEO_JSON: &str = r#"{
      "id": "abc", "title": "Clip", "duration": 100, "thumbnail": "https://i/t.jpg", "webpage_url": "https://v/abc",
      "is_live": false, "live_status": "not_live",
      "formats": [
        {"format_id": "sb0", "vcodec": "none", "acodec": "none", "height": 45},
        {"format_id": "140", "vcodec": "none", "acodec": "mp4a.40.2", "abr": 129, "filesize": 1000},
        {"format_id": "251", "vcodec": "none", "acodec": "opus", "abr": 135, "filesize": 900},
        {"format_id": "137", "vcodec": "avc1.640028", "acodec": "none", "height": 1080, "fps": 60, "tbr": 4000, "filesize": 50000},
        {"format_id": "248", "vcodec": "vp9", "acodec": "none", "height": 1080, "fps": 60, "tbr": 3000, "filesize_approx": 40000},
        {"format_id": "136", "vcodec": "avc1.4d401f", "acodec": "none", "height": 720, "fps": 30, "tbr": 2000},
        {"format_id": "18", "vcodec": "avc1.42001E", "acodec": "mp4a.40.2", "height": 360, "fps": 30, "filesize": 7000},
        {"format_id": "drm", "vcodec": "avc1", "acodec": "none", "height": 2160, "has_drm": true}
      ]}"#;

    #[test]
    fn info_builds_one_format_per_height_best_first() {
        let info = parse_info(VIDEO_JSON, "https://in").unwrap();
        assert_eq!(info.title, "Clip");
        assert_eq!(info.url, "https://v/abc");
        assert_eq!(info.duration_secs, Some(100.0));
        let labels: Vec<_> = info.formats.iter().map(|f| f.label.as_str()).collect();
        assert_eq!(labels, ["1080p H.264 60fps", "720p H.264", "360p H.264"]); // DRM 2160p dropped, storyboard ignored
        assert_eq!(
            info.formats[0].selector,
            "bv*[height<=1080]+ba/b[height<=1080]"
        );
        assert_eq!(info.formats[0].approx_size, Some(51000)); // 1080p H.264 + AAC audio
        assert_eq!(info.formats[1].approx_size, Some(2000 * 100 * 125 + 1000)); // from tbr * duration
        assert_eq!(info.formats[2].approx_size, Some(7000)); // muxed: no extra audio
        assert!(info.entries.is_empty());
    }

    #[test]
    fn info_playlist_live_drm() {
        let pl = r#"{"_type":"playlist","title":"PL","entries":[{"url":"https://v/1","title":"One"},{"url":"https://v/2"},{"title":"no url"}]}"#;
        let info = parse_info(pl, "https://pl").unwrap();
        assert_eq!(
            info.entries,
            vec![
                PlaylistEntry {
                    url: "https://v/1".into(),
                    title: "One".into()
                },
                PlaylistEntry {
                    url: "https://v/2".into(),
                    title: "https://v/2".into()
                },
            ]
        );
        assert!(info.formats.is_empty());
        assert!(matches!(
            parse_info(r#"{"is_live":true}"#, "u"),
            Err(MediaError::Live)
        ));
        assert!(matches!(
            parse_info(r#"{"live_status":"is_live"}"#, "u"),
            Err(MediaError::Live)
        ));
        assert!(matches!(
            parse_info(r#"{"formats":[{"has_drm":true,"height":720}]}"#, "u"),
            Err(MediaError::Drm)
        ));
        assert!(matches!(
            parse_info("not json", "u"),
            Err(MediaError::Failed(_))
        ));
        let direct = parse_info(
            r#"{"title":"clip","formats":[{"format_id":"mp4","vcodec":null,"ext":"mp4"}]}"#,
            "u",
        )
        .unwrap();
        assert_eq!(direct.formats[0].selector, "bv*+ba/b");
        let audio_only =
            parse_info(r#"{"formats":[{"vcodec":"none","acodec":"mp3"}]}"#, "u").unwrap();
        assert!(audio_only.formats.is_empty());
    }

    #[test]
    fn errors_are_friendly() {
        assert!(matches!(
            friendly_error("ERROR: Unsupported URL: https://example.com"),
            MediaError::Unsupported
        ));
        assert!(matches!(
            friendly_error("ERROR: [generic] 'x' is not a valid URL"),
            MediaError::Unsupported
        ));
        assert!(matches!(
            friendly_error("ERROR: [x] abc: This video is DRM protected"),
            MediaError::Drm
        ));
        let e = friendly_error(
            "WARNING: meh\nERROR: [youtube] x: Private video. Sign in if you've been granted access\n",
        );
        assert_eq!(
            e.to_string(),
            "This video is private or age-restricted and needs a signed-in account."
        );
        assert_eq!(
            friendly_error("ERROR: something odd").to_string(),
            "something odd"
        );
    }

    fn ev(l: Option<DlLine>) -> (u64, Option<u64>, u64, Option<u64>, Stage) {
        match l {
            Some(DlLine::Event(MediaEvent::Progress {
                downloaded,
                total,
                speed,
                eta_secs,
                stage,
            })) => (downloaded, total, speed, eta_secs, stage),
            _ => panic!("expected event"),
        }
    }

    #[test]
    fn download_progress_sums_streams() {
        let mut p = DlProgress::default();
        assert_eq!(
            ev(p.feed("DMP 1024 4096 NA 2048.5 1 137")),
            (1024, Some(4096), 2048, Some(1), Stage::Downloading)
        );
        assert_eq!(
            ev(p.feed("DMP 4096 4096 NA NA NA 137")),
            (4096, Some(4096), 0, None, Stage::Downloading)
        );
        // audio stream starts: counts on top of the finished video; estimate used when total is NA
        assert_eq!(
            ev(p.feed("DMP 100 NA 1000.0 50 3 140")),
            (4196, Some(5096), 50, Some(3), Stage::Downloading)
        );
        assert_eq!(ev(p.feed("DMPP started Merger")).4, Stage::Converting);
        assert!(p.feed("DMPP started MoveFiles").is_none());
        assert!(p.feed("DMPP finished Merger").is_none());
        assert!(p.feed("[download] something else").is_none());
        match p.feed("DMFILE /out/My Clip [abc].mp4") {
            Some(DlLine::File(f)) => assert_eq!(f, PathBuf::from("/out/My Clip [abc].mp4")),
            _ => panic!("expected file"),
        }
    }

    #[test]
    fn args_for_choices() {
        let v = choice_args(&MediaChoice::Video {
            selector: "bv*[height<=720]+ba/b[height<=720]".into(),
            container: Container::Webm,
            subtitles: true,
            embed_thumbnail_and_chapters: true,
        });
        assert_eq!(
            v.join(" "),
            "-f bv*[height<=720]+ba/b[height<=720] -S res,fps,vcodec:vp9,acodec:opus --merge-output-format webm \
--write-subs --sub-langs all,-live_chat --embed-subs --embed-chapters"
        );
        let a = choice_args(&MediaChoice::Audio {
            format: AudioFormat::Mp3,
            kbps: 320,
            cover_art: true,
            tags: true,
            normalize: true,
        });
        assert_eq!(
            a.join(" "),
            "-f ba/b -x --audio-format mp3 --audio-quality 320K --embed-thumbnail --embed-metadata \
--postprocessor-args ExtractAudio:-af loudnorm -c:a libmp3lame -b:a 320k"
        );
        let w = choice_args(&MediaChoice::Audio {
            format: AudioFormat::Wav,
            kbps: 0,
            cover_art: true,
            tags: false,
            normalize: false,
        });
        assert!(!w.contains(&"--embed-thumbnail".to_string()));
    }

    use proptest::prelude::*;

    fn num_str() -> impl Strategy<Value = String> {
        prop_oneof![
            Just("NA".to_string()),
            any::<u32>().prop_map(|n| n.to_string()),
            any::<f64>().prop_map(|n| n.to_string()),
            Just("1e30".to_string()),
            Just("-5".to_string()),
            Just("inf".to_string()),
            Just("NaN".to_string()),
        ]
    }

    /// Lines shaped like our --progress-template output, plus noise.
    fn dl_line() -> impl Strategy<Value = String> {
        prop_oneof![
            any::<String>(),
            (prop::collection::vec(num_str(), 0..6), "[ -~]{0,8}")
                .prop_map(|(n, id)| format!("DMP {} {id}", n.join(" "))),
            "DMPP (started|finished)? ?[A-Za-z]{0,10}",
            "DMFILE .{0,20}",
        ]
    }

    fn json_value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            any::<u64>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            any::<f64>().prop_map(Value::from),
            prop_oneof![
                any::<String>(),
                prop::sample::select(vec![
                    "none",
                    "avc1.64",
                    "vp9",
                    "mp4a.40.2",
                    "playlist",
                    "is_live",
                    "is_upcoming"
                ])
                .prop_map(String::from),
            ]
            .prop_map(Value::from),
        ];
        let keys = prop::sample::select(vec![
            "_type",
            "entries",
            "url",
            "webpage_url",
            "title",
            "formats",
            "vcodec",
            "acodec",
            "height",
            "fps",
            "tbr",
            "abr",
            "filesize",
            "filesize_approx",
            "has_drm",
            "duration",
            "is_live",
            "live_status",
            "thumbnail",
        ]);
        leaf.prop_recursive(4, 64, 8, move |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..8).prop_map(Value::from),
                prop::collection::vec((keys.clone().prop_map(String::from), inner), 0..10)
                    .prop_map(|kv| Value::Object(kv.into_iter().collect())),
            ]
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn parse_info_never_panics_on_text(s in any::<String>()) {
            let _ = parse_info(&s, "u");
        }

        #[test]
        fn parse_info_formats_are_distinct_best_first(v in json_value()) {
            if let Ok(info) = parse_info(&v.to_string(), "u") {
                let h: Vec<_> = info.formats.iter().filter_map(|f| f.height).collect();
                prop_assert!(h.windows(2).all(|w| w[0] > w[1]), "{:?}", h);
                prop_assert!(info.formats.iter().all(|f| !f.selector.is_empty() && !f.label.is_empty()));
            }
        }

        #[test]
        fn dl_progress_never_panics_and_total_covers_done(lines in prop::collection::vec(dl_line(), 0..20)) {
            let mut p = DlProgress::default();
            for l in &lines {
                if let Some(DlLine::Event(MediaEvent::Progress { downloaded, total, .. })) = p.feed(l) {
                    prop_assert!(total.is_none_or(|t| t >= downloaded));
                }
            }
        }

        #[test]
        fn dl_progress_is_monotonic_across_streams(
            streams in prop::collection::vec(prop::collection::vec(0u64..1 << 40, 1..6), 1..4)
        ) {
            let mut p = DlProgress::default();
            let mut last = 0;
            for (i, steps) in streams.iter().enumerate() {
                let mut done = 0;
                for s in steps {
                    done += s;
                    let Some(DlLine::Event(MediaEvent::Progress { downloaded, .. })) =
                        p.feed(&format!("DMP {done} NA NA NA NA f{i}")) else { panic!("no event") };
                    prop_assert!(downloaded >= last, "{} < {}", downloaded, last);
                    last = downloaded;
                }
            }
        }

        #[test]
        fn ffmpeg_lines_never_panic(
            lines in prop::collection::vec(prop_oneof![
                any::<String>(),
                ("(out_time_us|out_time_ms|speed|progress)", prop_oneof![num_str(), "[0-9.]{0,6}x?".prop_map(String::from)])
                    .prop_map(|(k, v)| format!("{k}={v}")),
            ], 0..20),
            total in prop::option::of(any::<u64>()),
        ) {
            let mut p = FfProgress::default();
            for l in &lines {
                if let Some(MediaEvent::Progress { total: t, eta_secs, .. }) = p.feed(l, total) {
                    prop_assert_eq!(t, total);
                    prop_assert!(total.is_some() || eta_secs.is_none());
                }
            }
            let _ = probe(&lines.join("\n"));
        }

        #[test]
        fn probe_never_panics(s in prop_oneof![
            any::<String>(),
            "( *Duration: [0-9:.N/A-]{0,14}(, .{0,10})?\n| *Stream #[0-9:]{0,4}.{0,6}(Audio: )?[a-z ,]{0,10}\n){0,4}",
        ]) {
            let _ = probe(&s);
        }

        #[test]
        fn friendly_error_is_never_blank(s in prop_oneof![any::<String>(), "((ERROR|WARNING):? ?[ -~]{0,20}\n?){0,4}"]) {
            prop_assert!(!friendly_error(&s).to_string().trim().is_empty(), "{:?}", s);
        }
    }

    #[test]
    fn huge_sizes_saturate_instead_of_overflowing() {
        let max = u64::MAX;
        let j = format!(
            r#"{{"formats":[{{"vcodec":"avc1","acodec":"none","height":720,"filesize":{max}}},{{"vcodec":"none","acodec":"mp4a","filesize":5}}]}}"#
        );
        assert_eq!(
            parse_info(&j, "u").unwrap().formats[0].approx_size,
            Some(max)
        );
        let mut p = DlProgress::default();
        p.feed("DMP inf NA NA NA NA 137");
        assert_eq!(ev(p.feed("DMP 1e30 1e30 NA NA NA 140")).0, max);
        assert_eq!(friendly_error("ERROR:").to_string(), "yt-dlp failed");
    }

    #[test]
    fn ffmpeg_probe_and_progress() {
        let err = "Input #0, mov,mp4, from 'a.mp4':\n  Duration: 00:01:05.50, start: 0.000000, bitrate: 1 kb/s\n  \
Stream #0:0[0x1](und): Video: h264 (High), yuv420p\n  Stream #0:1[0x2](und): Audio: aac (LC) (mp4a / 0x6134706D), 44100 Hz\n";
        assert_eq!(probe(err), (Some(65_500), Some("aac".into())));
        assert_eq!(probe("  Duration: N/A, bitrate: N/A\n"), (None, None));
        assert_eq!(convert_args(AudioFormat::M4a, 192, Some("aac"))[1], "copy");
        assert_eq!(convert_args(AudioFormat::M4a, 192, Some("opus"))[1], "aac");
        assert_eq!(
            convert_args(AudioFormat::Mp3, 192, None).join(" "),
            "-c:a libmp3lame -b:a 192k -id3v2_version 3"
        );

        let mut p = FfProgress::default();
        let total = Some(65_500);
        for l in ["out_time_us=30000000", "out_time_ms=30000000", "speed=2.5x"] {
            assert!(p.feed(l, total).is_none());
        }
        match p.feed("progress=continue", total) {
            Some(MediaEvent::Progress {
                downloaded,
                total,
                speed,
                eta_secs,
                stage,
            }) => {
                assert_eq!(
                    (downloaded, total, speed, eta_secs, stage),
                    (30_000, Some(65_500), 2500, Some(14), Stage::Converting)
                );
            }
            None => panic!("expected event"),
        }
        p.feed("speed=N/A", total);
        assert!(matches!(
            p.feed("progress=end", None),
            Some(MediaEvent::Progress { eta_secs: None, .. })
        ));
    }

    #[test]
    fn no_formats_detection() {
        assert!(no_formats(
            "WARNING: [youtube] n challenge solving failed\nERROR: [youtube] CwUDRbA2_Dg: Requested format is not available. Use --list-formats for a list of available formats"
        ));
        assert!(no_formats(
            "ERROR: [youtube] abc: Only images are available for download. use --list-formats to see them"
        ));
        assert!(!no_formats("WARNING: Requested format is not available")); // warnings don't count
        assert!(!no_formats("ERROR: [youtube] abc: Video unavailable"));
    }
}
