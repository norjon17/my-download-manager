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
- A signed `latest.json` for the updater

Updates work differently by build type:
- **Installed builds** update themselves, using signed updates.
- **Portable builds** check for updates and offer the new zip or AppImage.

How the packages get made:
- **Tauri 2's bundler** makes the NSIS, MSI, DMG, deb, rpm and AppImage packages.
- **`scripts/portable.mjs`** makes the portable zip and the `.app.zip` after `tauri build`.
- **Each OS builds on its own machine.** Installers don't cross-compile reliably, so this PC builds the Windows packages and CI builds macOS and Linux.

**Unsigned builds still work but show warnings, so a decision is needed before the first public release:**
- **Windows:** without a code-signing certificate, SmartScreen shows "Windows protected your PC". Options are Azure Trusted Signing (cheap, monthly) or an OV/EV certificate.
- **macOS:** without an Apple Developer ID and notarisation (US$99/yr), users see "unidentified developer".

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

Plain npm + cargo (no `just`, no xtask). Frontend commands run in `app/` (it has its own `package-lock.json`).

| Command | Does |
|---|---|
| `cd app && npm run tauri dev` | Runs the app with hot reload (builds the browser-host sidecar, starts Vite on :1420, then `tauri dev`) |
| `cargo fmt --all --check && cargo clippy --workspace --all-targets -- -D warnings && cargo test --workspace` | Rust checks (run `node scripts/build-sidecar.mjs --debug` once first: tauri-build needs the sidecar file) |
| `cd app && npm run typecheck && npm test` | UI checks |
| `cd app && npm run tauri build` | Release-profile installers for this OS into `target/release/bundle/` |
| `node scripts/portable.mjs` | After a build: copies the installers to `dist/` and makes the portable zip / `.app.zip` |
| `git tag v0.1.0 && git push --tags` | CI release workflow: every OS, `dist` profile settings, portable builds, `SHA256SUMS`, draft GitHub release |

Release builds in CI apply the `dist` profile through `CARGO_PROFILE_RELEASE_LTO=fat`, `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=1`, `CARGO_PROFILE_RELEASE_STRIP=symbols`, so Tauri keeps its normal `release` paths. Locally: set the same three variables before `npm run tauri build`.

Other scripts: `node scripts/make-icon.mjs` redraws `app/src-tauri/icons/source.png`; then `cd app && npx tauri icon src-tauri/icons/source.png` regenerates every icon (delete the `android/` and `ios/` folders it adds).

Tools: Rust (stable, via rustup), Node 22 LTS + npm. Windows: Visual Studio Build Tools (C++). Linux: `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev patchelf libxdo-dev libssl-dev`.

## Status of implementation

Done (platform-dev):
- `app/src-tauri`: Tauri 2 shell (`dm-app`, binary `download-manager`), every CONTRACTS.md command, `dm://event` forwarding, tray/menu bar, windows, notifications, single instance, autostart, `--background`, portable data folder, native host as a sidecar registered on start.
- `.github/workflows/ci.yml` (fmt, clippy, test, frontend on Windows/macOS/Linux) and `release.yml` (tags `v*` → draft release, unsigned).
- `scripts/build-sidecar.mjs`, `scripts/portable.mjs`, `scripts/make-icon.mjs`.

Left to do:
- shortcut: **updater is not enabled.** `tauri-plugin-updater` needs a signing keypair (`npx tauri signer generate`, private key + password as `TAURI_SIGNING_PRIVATE_KEY[_PASSWORD]` secrets), the public key and an endpoint (e.g. the GitHub `latest.json`) in `tauri.conf.json` (`plugins.updater`), `bundle.createUpdaterArtifacts: true`, and a job that writes and uploads `latest.json`. Do it before the first public release; never ship an unsigned manifest.
- shortcut: **code signing is off.** Hooks are commented in `release.yml` (Apple secrets; Windows `bundle.windows.signCommand`).
- Not done: file/magnet associations, native Mica/vibrancy, detecting RDP / software rendering / Reduce transparency to force Solid, sccache and nextest in CI, Windows ARM64 MSI.
