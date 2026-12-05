# CLAUDE.md: project context for Claude Code

This file is the hand-off from the first planning sessions (2026-12-05), so any machine (Windows, the MacBook, Linux) starts with the same context.

## What we are building

An **IDM-class download manager** for Windows 10 21H2+/11, macOS 12+ and Linux (Ubuntu 22.04+, Debian 12+, Fedora 36+). It has **one unified liquid-glass design** on all three.

## Decisions already made (do not re-ask)

| Topic | Decision | Doc |
|---|---|---|
| Language | **Rust** for the engine, core, native host and Tauri 2 shell. **TypeScript + React 19** for the UI and the MV3 browser extension. **SQLite** as the single source of truth. | [docs/plan/ROADMAP.md](docs/plan/ROADMAP.md) |
| Design | **Direction A, "Glass Calm"**: a mix of Prism "Obsidian Glass" and naimbh "Calm". Glass on chrome, solid under data. Every glass surface has a Solid fallback. The glass is drawn in-app with CSS, so it looks the same on every OS. | [docs/design/DECISION.md](docs/design/DECISION.md), canvas https://claude.ai/artifact/3MwJgzcFVQauouqKKzwxLn, sources in [docs/design/mockups/](docs/design/mockups/) |
| Packaging | **Installers and portable builds** on every OS: NSIS + MSI + portable zip on Windows; DMG + .app.zip on macOS; deb + rpm + AppImage on Linux. | [docs/plan/BUILD.md](docs/plan/BUILD.md) |
| Build speed | Use **all CPU cores**: split into small crates; rust-lld; sccache; tuned dev, release and dist profiles; nextest; parallel frontend build; `just` commands. | [docs/plan/BUILD.md](docs/plan/BUILD.md) |
| Video | Detect videos in the browser, download them, keep **audio only as MP3** (128–320 kbps) or M4A, Opus or WAV, and **convert existing files**. yt-dlp and ffmpeg run as separate programs that are verified before use. No DRM. | [docs/plan/VIDEO.md](docs/plan/VIDEO.md) |

## Current status

- **Phases 1–7 are built and committed** (engine, core + IPC, Tauri shell + React UI, extension + native host, media, hardening). Phase 8 is "later"; localisation is not started.
- **Run it:** `npm install`, then `npm run dev` (Tauri) or `npm run ui` (UI only, on the mock backend in a browser). `cargo test --workspace` and `npm test` cover the Rust and TypeScript side. Seams between parts are in [docs/plan/CONTRACTS.md](docs/plan/CONTRACTS.md).
- **Release decisions (2026-12-05):** free software, so builds are **unsigned** (macOS ad-hoc only) with **no auto-updater**. No crash reports are sent; logs stay local and the user exports them from Settings → Advanced. Still waiting on the user: the GitHub remote.

## Workspace layout (must be the same on every machine)

```
download-manager/                 # Windows: F:\Workstation\download-manager
  my-download-manager/            # THIS repo (ours)
  prism-download-manager/         # reference, MIT
  Motrix/                         # reference, MIT (its aria2 is GPL-2.0: ideas only)
  ab-download-manager/            # reference, Apache-2.0
  misterdownloadmanager/          # reference, GPL-3.0: ideas only, never copy code
  miserdownloadmanager-naimbh/    # reference, GPL-3.0 fork: ideas only
  video-downloader/               # reference, MIT
```

To recreate it, run `scripts/clone-references.sh`. See [docs/SETUP.md](docs/SETUP.md).

## Rules

- **Never edit the reference repos.** They are read-only study material. For summaries, start from [docs/research/reference-study.md](docs/research/reference-study.md) and [docs/research/notes/](docs/research/notes/).
- **Licences:** code may be adapted only from Prism, Motrix or video-downloader (MIT) or ab-download-manager (Apache-2.0), keeping their notices. Take ideas only from misterdownloadmanager, the naimbh fork, and aria2.
- **Subagents:** use the ones in [.claude/agents/](.claude/agents/) for their areas. ROADMAP.md shows which phase uses which.
- **Git:** commit only when the user asks. End commit messages with the co-author line. The user adds the GitHub remote themselves.
