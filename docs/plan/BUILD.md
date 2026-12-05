# Build and packaging plan

Status: the shell, packaging scripts and CI exist (see **Status of implementation** at the end). Not yet used: sccache, nextest, `just`/xtask.

## 1. What we ship

Every release produces both **installers** and **portable** builds.

| OS | Installer | Portable | Built on |
|---|---|---|---|
| **Windows 10 21H2+ / 11**<br>x64 + ARM64 | **`*_setup.exe`** (NSIS): installs per-user with no admin rights. It adds a Start menu entry, an uninstaller and file/magnet associations, and registers the browser host. It also installs WebView2 if missing.<br>**`*.msi`** (WiX): for companies (GPO / Intune). | **`*_portable.zip`**: `DownloadManager.exe` plus a `portable` marker file. Settings, database and logs go in `.\data\` next to the exe, with nothing in AppData. It writes no registry keys except when the user clicks **Connect browser**, which adds one HKCU key that **Disconnect** removes. | `windows-latest` runner, or this PC |
| **macOS 12+**<br>Universal (Intel + Apple silicon) | **`*.dmg`**: drag to Applications. | **`*.app.zip`**: the app runs from any folder or USB drive. If a `portable` file sits next to the `.app`, data stays beside it. | `macos-latest` runner (signing needs a Mac) |
| **Linux**<br>Ubuntu 22.04+, Debian 12+, Fedora 36+ | **`.deb`** and **`.rpm`** | **`.AppImage`**: one file, runs without installing. | **`ubuntu-22.04`** runner. We build on the oldest supported distro so the glibc version is compatible everywhere. |

Every release also includes:
- `SHA256SUMS`

Updates: there is no auto-updater (decision 2026-12-05, free software, no signing). Users download new versions from the GitHub releases page.

How the packages get made:
- **Tauri 2's bundler** makes the NSIS, MSI, DMG, deb, rpm and AppImage packages.
- **`scripts/fetch-tools.mjs`** (in `beforeDevCommand` / `beforeBuildCommand`, after `build-sidecar.mjs`) puts the pinned, SHA-256-checked yt-dlp, ffmpeg, ffprobe and deno for the target in `app/src-tauri/binaries/` for Tauri's `externalBin`, cached in `target/tools-cache/`. On macOS it compiles the LGPL ffmpeg from pinned sources (Xcode command-line tools; about 5 minutes per arch the first time). `--placeholder` writes empty files instead (CI lint jobs). See [VIDEO.md](VIDEO.md#helper-programs-yt-dlp-ffmpeg-deno).
- **`scripts/portable.mjs`** makes the portable zip (with the tools and `licenses/`) and the `.app.zip` after `tauri build`.
- **Each OS builds on its own machine.** Installers don't cross-compile reliably, so this PC builds the Windows packages and CI builds macOS and Linux.

**Builds are unsigned (decision 2026-12-05: free software, no paid certificates).** Users will see a warning on first launch; the release notes should say how to get past it:
- **Windows:** SmartScreen shows "Windows protected your PC" → **More info → Run anyway**.
- **macOS:** the app is ad-hoc signed (`signingIdentity: "-"`, free; Apple silicon will not run an app with no signature at all). Gatekeeper says it "cannot be opened" → **System Settings → Privacy & Security → Open Anyway**, or `xattr -dr com.apple.quarantine "/Applications/Download Manager.app"`.

**Crash reports:** none are sent anywhere. The app keeps `logs/app.log` (+ `app.1.log`, 5 MB each) in its data folder and logs panics there; **Settings → Advanced → Export logs…** saves them as one text file the user can attach to a GitHub issue.

**WebView2 on portable Windows:** Windows 11 already has it, and so does almost every up-to-date Windows 10. If it's missing, the portable app shows a download link. Optional: a "portable-offline" zip that bundles a fixed WebView2 runtime, which adds about 150 MB.

## 2. Fast builds: use every CPU core

This PC has an i5-13500 (14 cores / 20 threads) and 32 GB RAM. Cargo already runs **one compile job per logical CPU** (20 here) by default, so the wins come from removing what *stops* those jobs running in parallel.

| # | Recommendation | Why it helps |
|---|---|---|
| 1 | **Split the code into many small crates**: `engine`, `core`, `native-host`, `testserver`, plus a thin `app` | Cargo builds independent crates at the same time on different cores. A change in `engine` doesn't rebuild the UI shell. |
| 2 | **Fast linker**: `rust-lld` on Windows; on Linux, lld is already the Rust default (optionally `mold`); on macOS the default `ld-prime` is fine | Linking is single-threaded with the old linkers and is often the slowest step of an incremental build |
| 3 | **sccache** (`RUSTC_WRAPPER=sccache`) locally and in CI | Reuses compiled crates across branches, `cargo clean` and CI runs |
| 4 | **Dev profile tuned**: our code builds without optimisation, dependencies with `opt-level = 2`, and debug info is `line-tables-only` | Dependencies compile once and are then cached. The dev app still runs fast, and rebuilds stay quick. |
| 5 | **Two release profiles**: `release` uses thin LTO and `codegen-units = 16`, which is **parallel** and used for daily and test builds. `dist` uses fat LTO, `codegen-units = 1` and stripping, which is slower but smallest and fastest; it's used **only for installers**. | Fat LTO forces the last step onto one core, so we pay that cost only when making a release |
| 6 | **Rust and frontend build at the same time**: `vite build` (Rolldown, multithreaded) runs alongside `cargo build`, and TypeScript type-checking runs alongside both | They don't depend on each other until packaging |
| 7 | **cargo-nextest** for Rust tests; **vitest** (worker threads) for UI tests | Every test binary and test file runs in parallel |
| 8 | **Windows only: put the repo, `target/`, `~/.cargo` and `~/.rustup` on a Dev Drive (ReFS), or exclude them from Defender real-time scanning** | Defender scanning every `.rlib` and `.obj` is the biggest slowdown of Rust builds on Windows. This often makes builds 1.5–2× faster. |
| 9 | **CI runs the OS matrix in parallel** (win-x64, win-arm64, mac-universal, linux-x64), with `Swatinem/rust-cache` and sccache | All platforms build at once. Repeat builds take minutes, not tens of minutes. |
| 10 | **Optional cap**: `cargo build -j -2` leaves 2 threads free so the PC stays responsive while building | With 32 GB RAM, the full 20 jobs are safe; fat LTO peaks at a few GB |

Proposed files, written in Phase 1:

```toml
# .cargo/config.toml
[target.x86_64-pc-windows-msvc]
linker = "rust-lld.exe"
[target.aarch64-pc-windows-msvc]
linker = "rust-lld.exe"

# Cargo.toml (workspace)
[profile.dev]
debug = "line-tables-only"
[profile.dev.package."*"]
opt-level = 2

[profile.release]
lto = "thin"
codegen-units = 16

[profile.dist]          # installers only
inherits = "release"
lto = "fat"
codegen-units = 1
strip = "symbols"
```

## 3. One set of commands

Plain npm + cargo (no `just`, no xtask), run from the repo root (one npm workspace, one `package-lock.json`). The README has the full list.

| Command | Does |
|---|---|
| `npm run dev` | Runs the app with hot reload (builds the browser-host sidecar, starts Vite on :1420, then `tauri dev`) |
| `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` | Rust checks (run `node scripts/build-sidecar.mjs --debug` and `node scripts/fetch-tools.mjs` (or `--placeholder`) once first: tauri-build needs every externalBin file) |
| `npm run typecheck -w app && npm test` | UI checks |
| `npm run build` | Release-profile installers for this OS into `target/release/bundle/` |
| `npm run portable` | After a build: copies the installers to `dist/` and makes the portable zip / `.app.zip` |
| `git tag v0.1.0 && git push --tags` | CI release workflow: every OS, `dist` profile settings, portable builds, `SHA256SUMS`, draft GitHub release |

Release builds in CI apply the `dist` profile through `CARGO_PROFILE_RELEASE_LTO=fat`, `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1`, `CARGO_PROFILE_RELEASE_STRIP=symbols`, so Tauri keeps its normal `release` paths. Locally: set the same three variables before `npm run tauri build`.

Other scripts: `node scripts/make-icon.mjs` redraws `app/src-tauri/icons/source.png`; then `cd app && npx tauri icon src-tauri/icons/source.png` regenerates every icon (delete the `android/` and `ios/` folders it adds).

Tools: Rust (stable, via rustup), Node 22 LTS + npm. Windows: Visual Studio Build Tools (C++). Linux: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libxdo-dev libssl-dev`.

## Status of implementation

Done (platform-dev):
- `app/src-tauri`: Tauri 2 shell (`dm-app`, binary `download-manager`), every CONTRACTS.md command, `dm://event` forwarding, tray/menu bar, windows, notifications, single instance, autostart, `--background`, portable data folder, native host as a sidecar registered on start.
- `.github/workflows/ci.yml` (fmt, clippy, test, frontend on Windows/macOS/Linux) and `release.yml` (tags `v*` → draft release, unsigned).
- `scripts/build-sidecar.mjs`, `scripts/fetch-tools.mjs`, `scripts/portable.mjs`, `scripts/make-icon.mjs`.

Left to do:
- By decision, no code signing and no auto-updater. If that changes: signing hooks are commented in `release.yml`; `tauri-plugin-updater` needs a free keypair (`npx tauri signer generate`), never an unsigned manifest.
- Not done: file/magnet associations, native Mica/vibrancy, detecting RDP / software rendering / Reduce transparency to force Solid, sccache and nextest in CI, Windows ARM64 MSI.
