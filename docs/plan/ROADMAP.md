# Roadmap: an IDM-class download manager for Windows, macOS and Linux

Status: **Phase 0 (design sign-off)**. Nothing below Phase 0 has started.
The ideas come from [../research/reference-study.md](../research/reference-study.md).

## Ground rules

- **Stack.** Rust handles the engine and core. The desktop shell is Tauri 2. The UI is React 19 + TypeScript + Vite. SQLite is the single source of truth. This follows Prism's architecture, but our code is written from scratch.
- **Licences.** Ideas from any reference repo are fine. Code may come only from Prism and Motrix (MIT) or ab-download-manager (Apache-2.0), with their notices kept. Never copy code from misterdownloadmanager or miserdownloadmanager-naimbh, because they are GPL-3.0.
- **Minimum OS (about 5 years back).**

  | OS | Minimum | Notes |
  |---|---|---|
  | Windows | Windows 10 21H2 and Windows 11 | x64 and ARM64. Uses the WebView2 Evergreen runtime. |
  | macOS | 12 Monterey | Intel and Apple silicon. Uses WKWebView, Safari 15+. |
  | Linux | Ubuntu 22.04, Debian 12, Fedora 36 or newer | Needs WebKitGTK 4.1, which Tauri 2 requires. X11 and Wayland. |

- **The liquid glass look is the same on all three OSes.** It is drawn inside the app with CSS backdrop-filter, over the app's own ambient canvas. Native effects (Mica on Windows 11, vibrancy on macOS) are an opt-in extra and are never needed. The app switches to **Solid** automatically when:
  - the OS asks for reduced transparency,
  - the GPU is software-rendered, or
  - it runs over Remote Desktop.
- **Glass goes on the chrome, solid surfaces go under the data.** The download list never sits on top of blur.

## Phases

| # | Phase | Goal / exit criteria | Lead subagents | Can run in parallel with |
|---|---|---|---|---|
| 0 | **Design sign-off** | Pick a direction on the design canvas, freeze the tokens (colour, type, glass, spacing), and approve the screen list. | `ui-designer` | – |
| 1 | **Foundations** | Set up the repos: a Cargo workspace plus a pnpm workspace. Run CI on Windows, macOS and Linux (fmt, clippy, test, vitest). Turn the design tokens into CSS. Add a mock backend so the UI runs in a plain browser. Build the first version of the fault-injection test server. | `platform-dev`, `ui-designer`, `test-engineer` | – |
| 2 | **Download engine** | The probe request is also the first data stream. A 206 response confirms range support. Workers write into one sparse partial file at final offsets. Workers steal work from each other. Crash safety: fsync the data before saving state, then resume with If-Range. Add retry classes, Retry-After handling, per-host learned limits, and token-bucket limiters (global and per download). Cover everything with property tests and fuzzing. | `engine-dev`, `test-engineer` | 3 (once the event API is frozen) |
| 3 | **Core services** | SQLite storage with migrations. Queues and a scheduler (Tonight, after current downloads, a stop time, and shutdown or sleep when done). Categories and save rules. A batched event bus at 4 Hz. A loopback IPC with a CSPRNG token. | `core-dev` | 2, 4 |
| 4 | **Desktop app** | The main window, progress window, capture dialog, settings, tray or menu-bar icon, mini window, dropzone, Ctrl/⌘K command bar, notifications, single instance, and autostart. The glass material system includes the Solid fallback. Every screen also runs on the mock backend. | `ui-dev`, `platform-dev` | 3, 5 |
| 5 | **Browser integration** | An MV3 extension for Chromium 116+ and Firefox 140+. Captures follow hold, ask, then cancel, and fail open if the app is unreachable. Forward cookies, Referer and the user agent, never storing them. A native-messaging host repairs its own registration on every app start and launches the app if needed. A video-sniffer pill. | `browser-ext-dev`, `security-reviewer` | 4 |
| 6 | **Video and streams** | Run yt-dlp as an external process. In the fast path our own engine downloads the streams and ffmpeg muxes them with `-c copy`. Support HLS and DASH. Look the link up again when resuming. Verify the helper binaries. | `media-dev` | 5 |
| 7 | **Hardening and release** | Security review: IPC, extension, updater, and path escapes. Accessibility audit (WCAG AA) and performance budgets. Packaging: MSI/NSIS, DMG, deb/rpm/AppImage. Localisation. Unsigned builds, no auto-updater, and local logs the user can export instead of crash reports (decided 2026-12-05). | `security-reviewer`, `platform-dev`, `test-engineer` | – |
| 8 | **Later** | Torrent, FTP and SFTP, a site grabber, a CLI and headless mode, and a portable build. | as needed | – |

### Phase 1 scaffold (proposed layout)

```
my-download-manager/
  crates/engine/       # HTTP engine, planner, writer, limiter (no Tauri deps)
  crates/core/         # SQLite, queues, scheduler, events, IPC
  crates/native-host/  # browser native-messaging host
  crates/testserver/   # fault-injecting HTTP server for tests and benches
  app/                 # Tauri 2 shell (src-tauri) + React UI (src)
  extension/           # MV3 extension, TypeScript + esbuild
  docs/                # research, plan, design decisions
```

## Subagents

Their definitions live in [`.claude/agents/`](../../.claude/agents/). Claude Code picks one by its description, or you can name it, for example "use engine-dev to …". The read-only ones cannot edit files.

| Agent | Owns | Writes code? |
|---|---|---|
| `ui-designer` | Design tokens, the glass material, screen specs, and the design canvas | Tokens and CSS only |
| `ui-dev` | React screens, state, virtualised lists, and the mock backend | Yes |
| `platform-dev` | The Tauri shell, windows, tray, OS integration, packaging, and CI | Yes |
| `engine-dev` | `crates/engine` | Yes |
| `core-dev` | `crates/core` (DB, queues, scheduler, IPC) | Yes |
| `browser-ext-dev` | `extension/` and `crates/native-host` | Yes |
| `media-dev` | The yt-dlp and ffmpeg pipelines, and HLS/DASH | Yes |
| `test-engineer` | The test server, property tests, fuzzing, and e2e tests | Tests only |
| `security-reviewer` | Reviews of IPC, extension, updater, and file paths | No (read-only) |
| `reference-scout` | Answers "how did Prism, Motrix or the others solve X?" while respecting licences | No (read-only) |

**How work flows:** each phase starts with a `Plan` pass. Agents that own separate directories then work in parallel, and `test-engineer` adds tests for every change. `security-reviewer` runs before each phase is closed.
