# Download Manager (working name)

An IDM-class download manager for **Windows 10 21H2+, macOS 12+ and Linux (Ubuntu 22.04+)**. It has one unified liquid-glass design across all three.

Status: **Phases 1–6 built; Phase 7 (hardening and release) in progress.** Run `npm install` then `npm run dev`. See [CLAUDE.md](CLAUDE.md).

| Topic | Document |
|---|---|
| Research on the reference download managers | [docs/research/reference-study.md](docs/research/reference-study.md) |
| Phases and subagents | [docs/plan/ROADMAP.md](docs/plan/ROADMAP.md) |
| Build speed, installers and portable builds | [docs/plan/BUILD.md](docs/plan/BUILD.md) |
| Video detection, download and MP3 conversion | [docs/plan/VIDEO.md](docs/plan/VIDEO.md) |
| Design decision (Direction A, "Glass Calm") | [docs/design/DECISION.md](docs/design/DECISION.md) |
| Claude Code subagents | [.claude/agents/](.claude/agents/) |
| Set up on another machine | [docs/SETUP.md](docs/SETUP.md) |

**Stack:**
- **Rust:** the engine, core, native host, and the Tauri 2 shell.
- **TypeScript + React:** the UI and the browser extension.
- **SQLite:** the database.
