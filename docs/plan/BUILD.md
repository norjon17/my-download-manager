# Build and packaging plan

Status: these are **recommendations**. They get set up in Phase 1 (foundations) and Phase 7 (release). No build files exist yet.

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
- **Our own `xtask dist` step** makes the portable zip and the `.app.zip`.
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

There will be a `justfile` (`just` is a cross-platform task runner), backed by a Rust `xtask` for the packaging logic:

| Command | Does |
|---|---|
| `just dev` | Runs the app with hot reload (Vite dev server + `tauri dev`) |
| `just check` | Runs fmt, clippy, cargo-nextest and vitest, in parallel |
| `just build` | Builds the release profile app for this OS |
| `just dist` | Uses the `dist` profile to make the installers **and** the portable builds for this OS, plus checksums, into `dist/` |
| `just dist-all` | Triggers the CI release workflow (Windows + macOS + Linux) |

Tools to install in Phase 1:
- Rust (stable, via rustup)
- Node 22 LTS and pnpm
- `just`
- `cargo-nextest`
- `sccache`
- Windows only: Visual Studio Build Tools (C++)
