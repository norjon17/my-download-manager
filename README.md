# Download Manager

A fast, resumable download manager for **Windows, macOS and Linux**, with browser integration and video downloads. It looks the same on every system: one "liquid glass" design, with a solid fallback for anyone who prefers no transparency.

> **Status: 0.1.0, early.** Everything up to the hardening phase is built and tested on macOS. Windows and Linux builds have not been run on real machines yet. Builds are unsigned (see [First launch](#first-launch)).

## Features

- **Fast downloads:** each file is split across several connections. Idle connections take over the rest of slower ones, so a download doesn't stall on one slow part.
- **Resume anything that can be resumed:** downloads survive pauses, network drops, crashes and restarts, without corrupting the file. Failed requests are retried with backoff, and the server's "try again later" hints are respected.
- **Browser integration:** an extension for Chrome, Edge, Brave, Vivaldi and Firefox hands downloads to the app, with the page's cookies so downloads behind a login work. Hold **Alt** while clicking to let the browser download normally.
- **Video and audio:** detects videos on the page and downloads them in the quality you pick (via yt-dlp). It can keep only the audio as MP3 (128–320 kbps), M4A, Opus or WAV, and can also convert files you already have. DRM-protected media is not supported.
- **Queues and scheduler:** run a few downloads at a time, start a queue tonight or at a set time, stop at a set time, and shut down or sleep when done.
- **Speed limits:** one limit for everything, plus a limit per download.
- **Categories:** files are sorted into folders by type (video, music, documents, programs, archives…).
- **Desktop extras:** tray / menu-bar icon, mini window, drop zone, Ctrl/⌘ K command bar, notifications, start with the system, links from the clipboard.
- **Portable mode:** runs from a folder or USB stick and keeps all its data beside it.
- **Private:** no accounts and no telemetry. See [Privacy](#privacy).

## Install

Download the file for your system from the GitHub **Releases** page:

| System | Installer | Portable |
|---|---|---|
| Windows 10 21H2+ / 11 (x64, ARM64) | `*_setup.exe` (per-user, no admin) or `*.msi` | `*_portable.zip` |
| macOS 12+ (Intel and Apple silicon) | `*.dmg` | `*.app.zip` |
| Linux: Ubuntu 22.04+, Debian 12+, Fedora 36+ | `*.deb`, `*.rpm` | `*.AppImage` |

`SHA256SUMS` in each release lets you check a download. There is no auto-updater: get new versions from the Releases page.

### First launch

The builds are not signed with a paid certificate, so the system warns you once:

- **Windows:** "Windows protected your PC" → **More info** → **Run anyway**.
- **macOS:** "cannot be opened" → **System Settings → Privacy & Security** → **Open Anyway**. Or in Terminal: `xattr -dr com.apple.quarantine "/Applications/Download Manager.app"`.

### Portable mode

Put an empty file named `portable` next to the program: next to `DownloadManager.exe` on Windows, next to `Download Manager.app` on macOS. The app then keeps its settings, database and logs in a `data` folder beside it and writes nothing elsewhere. It only touches the registry or browser settings when you click **Connect browser**. The portable zips already contain the `portable` file.

### Browser extension

The extension is not on the browser stores yet; load it by hand:

1. Build it: `npm install && npm run build:ext` (see [Build from source](#build-from-source)).
2. **Chrome, Edge, Brave, Vivaldi:** open `chrome://extensions`, turn on **Developer mode**, click **Load unpacked** and pick `extension/dist/chromium`.
3. **Firefox:** open `about:debugging#/runtime/this-firefox`, click **Load Temporary Add-on…** and pick `extension/dist/firefox/manifest.json`.
4. Start the app once. It registers itself with the browsers, so the extension can reach it. **Settings → Browser integration** shows the status and has a **Repair** button.

More detail: [extension/README.md](extension/README.md).

### Video downloads

The first time you download a video, the app fetches **yt-dlp** and checks its SHA-256 before running it. Merging video and audio and converting to MP3 also need **ffmpeg**:

- **Windows:** downloaded and checked automatically.
- **macOS:** `brew install ffmpeg`
- **Linux:** `sudo apt install ffmpeg` (or your distribution's package)

## Privacy

- The extension talks to the app only through a local connection on your own computer, protected by a random token. Web pages cannot control the app.
- Cookies the browser hands over are used for that one download and never written to the database.
- Nothing is sent anywhere: no accounts, no telemetry, no crash reports.
- **Logs stay on your computer** (`logs/` in the app's data folder, at most about 10 MB). To report a bug, use **Settings → Advanced → Export logs…** and attach the text file to the issue. Logs can contain download addresses, so look through the file before you share it.

## Build from source

### Prerequisites

- **Rust**, stable, via [rustup](https://rustup.rs). `rust-toolchain.toml` selects the right channel.
- **Node.js 22 LTS** with npm.
- **Windows:** Visual Studio Build Tools with the "Desktop development with C++" workload. WebView2 is already on Windows 11 and up-to-date Windows 10.
- **macOS:** Xcode command-line tools (`xcode-select --install`).
- **Linux (Debian/Ubuntu):**
  ```bash
  sudo apt install libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libxdo-dev libssl-dev
  ```

### Commands

Run them from the repository root.

```bash
npm install              # once: installs the app and extension dependencies

npm run dev              # run the desktop app with hot reload
npm run ui               # UI only, in a normal browser on a built-in mock backend (http://localhost:1420)

npm run build            # release build of the app and its installers for this OS → target/release/bundle/
npm run portable         # after `npm run build`: copies installers to dist/ and makes the portable zip / .app.zip
npm run build:ext        # browser extension → extension/dist/chromium and extension/dist/firefox
```

`npm run dev` and `npm run build` also build the browser helper (`dm-native-host`) that ships inside the app.

### Tests

```bash
npm test                                   # UI and extension unit tests (vitest)
npm run e2e -w app                         # end-to-end UI tests in Chrome (Playwright, mock backend)

node scripts/build-sidecar.mjs --debug     # once, before the first cargo command (the app crate needs the helper file)
cargo test --workspace                     # Rust: engine, core, media, browser helper, app
cargo clippy --workspace --all-targets -- -D warnings
cargo fmt --all --check
```

The Rust tests run downloads against a local test server that drops connections, throttles and lies about ranges, including crash-and-resume runs that must produce a byte-identical file.

### Releases

Push a tag such as `v0.1.0`. The release workflow then builds every system in parallel, adds the portable builds and `SHA256SUMS`, and opens a draft GitHub release. More detail is in [docs/plan/BUILD.md](docs/plan/BUILD.md).

## How it fits together

```
browser extension ──native messaging──▶ dm-native-host ──local HTTP + token──▶ app
                                                                              │
app (Tauri 2 shell + React UI) ◀── events ── core (SQLite, queues, scheduler) ─┤
                                              ├── engine (segmented HTTP downloads)
                                              └── media (yt-dlp + ffmpeg as separate programs)
```

| Folder | What it is |
|---|---|
| `crates/engine` | Download engine: one probe request, segmented work-stealing download, sparse file writer, crash-safe resume, retries, speed limits |
| `crates/core` | SQLite (the single source of truth), queues, scheduler, categories, events, the local connection for the browser |
| `crates/media` | Runs yt-dlp and ffmpeg: formats, playlists, audio extraction, conversion; checks the programs before use |
| `crates/native-host` | The small helper browsers start for the extension; registers it with each browser |
| `crates/testserver` | Fault-injecting HTTP server for tests |
| `app/src-tauri` | Tauri 2 desktop shell: windows, tray, notifications, autostart, logs |
| `app/src` | React 19 + TypeScript UI, with a mock backend so it runs in a browser |
| `extension` | MV3 browser extension (one source, Chromium and Firefox builds) |
| `docs` | Plans, design decision, research, and the contracts between the parts |

## Documentation

| Topic | Document |
|---|---|
| Contracts between the parts (commands, events, browser protocol) | [docs/plan/CONTRACTS.md](docs/plan/CONTRACTS.md) |
| Phases and what each one built | [docs/plan/ROADMAP.md](docs/plan/ROADMAP.md) |
| Packaging, build speed, signing decisions | [docs/plan/BUILD.md](docs/plan/BUILD.md) |
| Video detection, download and conversion | [docs/plan/VIDEO.md](docs/plan/VIDEO.md) |
| Design decision (Direction A, "Glass Calm") | [docs/design/DECISION.md](docs/design/DECISION.md) |
| Research on other download managers | [docs/research/reference-study.md](docs/research/reference-study.md) |
| Setting up the workspace on another machine | [docs/SETUP.md](docs/SETUP.md) |
| Context for Claude Code sessions | [CLAUDE.md](CLAUDE.md) |

## Licence

MIT. Ideas were studied from other open-source download managers. Code was adapted only from MIT and Apache-2.0 projects, keeping their notices. The fonts are Geist and Geist Mono (SIL Open Font License). yt-dlp and ffmpeg are separate programs fetched at run time and keep their own licences.
