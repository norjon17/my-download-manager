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

## Helper programs (yt-dlp, ffmpeg)

- They run as **separate programs**, started with an argument list and never through a shell string. They are not linked into our app, which keeps the licensing simple:
  - yt-dlp is under the Unlicense.
  - We use an **LGPL build of ffmpeg**, which includes libmp3lame (also LGPL).
- They are **downloaded on first use** from pinned sources, and their **SHA-256 hash is checked before they ever run**. Updates are offered with user consent.
- Installers stay small (about 15 MB). A **"portable full"** zip, for offline use, bundles both helpers.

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
