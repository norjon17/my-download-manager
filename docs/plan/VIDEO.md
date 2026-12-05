# Feature: video detection, download, and convert to MP3

Status: specification only. Detection is built in Phase 5 (browser integration); download and convert are built in Phase 6.
The design is the **Video download** screen on the design canvas, together with the video pill on the **On the desktop** screen.

## What the user gets

1. **Detection.** While a video or audio plays on a web page, a glass **Download video** pill appears on it. The browser toolbar icon also shows how many items were found on the current page.
2. **Download.** The user picks a quality (2160p down to 360p), a container (MP4, MKV or WebM), and optional subtitles, thumbnail and chapters. For a playlist, they pick which videos to get.
3. **Audio only / convert to MP3.** Download only the sound as **MP3**, M4A, Opus or WAV. MP3 comes at a chosen bitrate (128, 192, 256 or 320 kbps), with cover art and title/artist tags embedded.
4. **Convert an existing file.** Right-click any finished video or audio file and choose **Convert to → MP3 / M4A / MP4 (H.264)…**. Dropping files in does the same, and several files can be converted at once.

## How detection works

| Layer | What it catches |
|---|---|
| **Extension content script** | `<video>` and `<audio>` elements on the page. It shows the pill over each player inside a Shadow DOM, so the page's styles can't break it. |
| **Extension network observer** | Responses that look like media, by MIME type or extension: `video/*`, `audio/*`, HLS `.m3u8`, DASH `.mpd`, and `.mp4`, `.webm`, `.m4a` and `.mp3` files of at least 64 KiB. These cover players that use `blob:` URLs, because the real stream URL appears on the network. The list for each tab is kept in `storage.session`. |
| **yt-dlp (in the app)** | Pages of supported sites. When the user pastes a page URL (or uses Ctrl/⌘K), the app runs `yt-dlp -J` and lists every format and playlist item. |
| **Clipboard monitor** (opt-in) | Copied links to media or supported pages. |

**Privacy rule:** a page is probed or sent to yt-dlp **only when the user acts**, by opening the pill or the menu. A probe carries the user's cookies, so it must never run on its own.

## How downloading works

- **Fast path (default).**
  1. yt-dlp resolves the formats.
  2. **Our own segmented engine** downloads the chosen video and audio streams over several connections, with resume. For HLS, it downloads the segments in parallel.
  3. **ffmpeg** joins the streams with `-c copy`, so nothing is re-encoded and it finishes in seconds.
- **Fallback.** Some sites need special handling, such as signature or throttling logic. For those, yt-dlp does the downloading itself, and we show its progress.
- **Resume.** Video links expire, so on resume we resolve the page again to get fresh stream URLs. We then continue from the bytes already on disk.

## How converting works

All conversion runs locally with **ffmpeg**:

| Target | Method |
|---|---|
| **MP3** | `libmp3lame`, either at a constant bitrate (128, 192, 256 or 320 kbps) or with VBR `-q:a 0`. ID3v2.3 tags. The thumbnail is embedded as cover art. |
| **M4A** | When the source audio is already AAC, it is **copied without re-encoding**, which is instant and loses no quality. |
| **Opus, WAV, FLAC** | Re-encoded with ffmpeg. |
| **MP4 (H.264/AAC)** | For "make it play everywhere". |

Other details:
- **Loudness normalisation** (`loudnorm`) is optional.
- **Progress** comes from `ffmpeg -progress pipe:1`, so the bar and time left are accurate.
- **CPU use:** conversions go through a queue. By default it runs at most **CPU cores ÷ 4** jobs at once, so downloads and the PC stay responsive. The user can change this.
- **The source video is deleted after conversion** unless "Keep the video" is ticked.

## Helper programs (yt-dlp, ffmpeg, deno)

- They run as **separate programs**, started with an argument list and never through a shell string. They are not linked into our app, which keeps the licensing simple:
  - yt-dlp is under the Unlicense.
  - We use an **LGPL build of ffmpeg** only, which includes libmp3lame (also LGPL) and libopus (BSD). No GPL or non-free ffmpeg builds.
  - deno is under MIT. Licence texts ship in the app's `licenses/` folder; see `THIRD_PARTY.md`.
- **Built into every installer and portable build** (decision 2026-12-05: works with nothing installed). `scripts/fetch-tools.mjs` runs in `beforeDevCommand` / `beforeBuildCommand`, downloads the pinned versions for the target, checks each against a hard-coded SHA-256 (one table in the script, matched against the publishers' checksum files), caches them in `target/tools-cache/` and puts them in `app/src-tauri/binaries/<name>-<triple>` for Tauri's `externalBin`. They land next to the app executable and are signed with it (ad-hoc on macOS; `Entitlements.plist` carries the hardened-runtime exceptions yt-dlp's Python and deno's JIT need).
  | Tool | Version | Source |
  |---|---|---|
  | yt-dlp | 2026.11.23 | GitHub release standalone builds (`yt-dlp.exe`, `yt-dlp_arm64.exe`, `yt-dlp_macos` universal2, `yt-dlp_linux`, `yt-dlp_linux_aarch64`) |
  | ffmpeg + ffprobe, Windows/Linux | n9.1-7 | BtbN `lgpl` static builds, release `autobuild-2026-11-30-12-45` (LGPL-3.0+) |
  | ffmpeg + ffprobe, macOS | 9.1 | No LGPL macOS build is published (Martin Riedl, evermeet, osxexperts, FFmpegBin are all GPL or non-free), so the script builds one from the pinned FFmpeg 9.1 + LAME 4.0 + Opus 1.6.1 sources: `--disable-autodetect`, system frameworks only (AudioToolbox, VideoToolbox, SecureTransport, zlib, bzip2, iconv), libmp3lame and libopus static, macOS 12+. About 5 min per arch, once, then cached. Universal builds are `lipo`-merged. |
  | deno | 2.9.8 | GitHub release `deno-<target>.zip`. yt-dlp needs a JS runtime for YouTube's challenges; we always pass `--no-js-runtimes --js-runtimes deno:<absolute path>`, never a runtime from PATH. |
- **Lookup order** (`crates/media/src/tools.rs`): a verified update in `<data>/tools/updates/` that is newer than the built-in version → the built-in copy next to the executable → (runs without the bundle, e.g. `cargo run`) the pinned, SHA-256-checked download into `<data>/tools/` (yt-dlp everywhere, ffmpeg on Windows) → PATH / Homebrew (ffmpeg only).
- **Updates** (Settings → Video → Components): **Check for updates**, and **Update automatically** (default on: weekly, and at start when a week has passed). A check asks github.com for the latest release (the `releases/latest` redirect; for BtbN the releases feed), downloads only over HTTPS from github.com, checks the SHA-256 against the checksum file of that same release (yt-dlp `SHA2-256SUMS`, deno `*.sha256sum`, BtbN `checksums.sha256`), runs `--version` / `-version`, and only then moves it into `<data>/tools/updates/`. Never a downgrade; never while a video job runs (deferred to the next round); **Reset to built-in** deletes the updates. macOS gets ffmpeg updates only with app updates. Limit: yt-dlp's GPG signature on `SHA2-256SUMS` is not checked (no small pure-Rust OpenPGP crate).
- Size cost (uncompressed / roughly compressed in the installer): Windows x64 ~398 MB / ~135 MB (ffmpeg and ffprobe are 138 MB each: BtbN links every codec library in), Windows ARM64 ~283 MB / ~103 MB, Linux x64 ~429 MB / ~156 MB, macOS arm64 ~165 MB (measured: the .app went from 30 MB to 188 MB, the DMG from 11 MB to 104 MB), macOS universal ~314 MB / ~155 MB.

## Out of scope

- **DRM-protected streams** (Widevine, FairPlay, etc.) are **not supported**, and we will not circumvent DRM.
- The user is responsible for following each site's terms; the app shows this note once.

## Who builds it

| Part | Subagent |
|---|---|
| Pill, network sniffer, per-tab list | `browser-ext-dev` |
| yt-dlp/ffmpeg runner, formats, convert queue, helper verification | `media-dev` |
| Segmented stream download and HLS segments | `engine-dev` |
| Video download window and Convert menu | `ui-dev`, following `ui-designer`'s spec |
| Helper verification and argument injection review | `security-reviewer` |
| Fixtures: test HLS/DASH streams on the test server, conversion tests | `test-engineer` |
