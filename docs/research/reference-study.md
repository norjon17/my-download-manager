# Reference study: six open-source download managers

Written 2026-12-05 from a read-only review of every repo in `F:\Workstation\download-manager\` except `my-download-manager`. Notes for each repo, with file paths, are in [notes/](notes/).

## 1. The repos at a glance

| Repo | Stack | License | Engine | Maturity | Best reference for |
|---|---|---|---|---|---|
| **prism-download-manager** (v1.3.1) | Rust + Tauri 2 + React 19 | **MIT** | Custom Rust (tokio + reqwest) | Clean, well-tested, some docs out of date | **Overall architecture, engine, crash safety, browser bridge** |
| **misterdownloadmanager** (0.6.0-pre) | Rust + egui (forked) | **GPL-3.0** | Custom Rust | Huge, mostly AI-written, one maintainer | Engine heuristics, test lab server, security, CI/process |
| **Motrix** ("Turbo" 2.5.2) | Electron 45 + React 19 + TS | **MIT** (bundled aria2 is GPL-2.0) | aria2 fork over JSON-RPC | Very large, very complex | UI/UX, host-neutral core, headless/NAS mode |
| **ab-download-manager** (1.11.4) | Kotlin + Compose Multiplatform | **Apache-2.0** | Custom Kotlin (OkHttp) | Popular, simpler, few tests | Product features and screens, settings model |
| **miserdownloadmanager-naimbh** | Fork of misterdownloadmanager | GPL-3.0 | Same as upstream | About 98 commits behind upstream | Only its "Calm" UI skin and the upstream-sync CI job |
| **video-downloader** | Python + Tkinter + yt-dlp | MIT | yt-dlp library | Small | How to use yt-dlp in an app |

**Licensing for code reuse:**
- We can copy from Prism, Motrix, AB DM and video-downloader if we keep their copyright notices (Apache-2.0 also needs its NOTICE file kept).
- Code from **misterdownloadmanager or its fork would force our project to become GPL-3.0.** Take *ideas* only from those, not code.
- Bundling aria2 (as Motrix does) or a GPL ffmpeg build brings GPL source-offer obligations. Prism and misterdownloadmanager avoid this by **downloading yt-dlp and ffmpeg at runtime and running them as separate processes**.

## 2. Download engine: where the repos agree

The three custom engines (Prism, misterdownloadmanager, AB DM) independently reached nearly the same design. Treat these as settled:

1. **HTTP/1.1 only, one TCP connection per worker.** All three force it so that "connections" really means parallel sockets. Keep connections alive and reuse them across segments.
2. **The probe is the first download.**
   - Prism: `GET Range: bytes=0-4MiB`. misterdownloadmanager: a plain GET.
   - The probe response becomes worker 0's data stream, so it costs no extra round trip.
   - Decide that the server supports resume only after a real `206` with a correct `Content-Range` (AB DM requires 206 + Content-Length + Content-Range). Never trust `Accept-Ranges`.
   - Send `Accept-Encoding: identity` so byte offsets stay exact.
3. **Write straight into one partial file at final offsets, with no merge step.**
   - Use a sparse file on Windows (`FSCTL_SET_SPARSE` before `set_len`; Prism found that clearing the flag early caused a 10 GB zero-fill) and `fallocate` on Linux.
   - Check free space first.
4. **Dynamic segmentation by work stealing.**
   - Start by splitting the file into **equal shares** (misterdownloadmanager measured that naive halving made early requests ask for 2.5× the file in total).
   - When a worker goes idle: take an unowned segment → else split the **largest remaining** segment in half (4 KiB-aligned, with a minimum split size) → else take over a slow or stalled tail (misterdownloadmanager) or race it (Prism).
   - Split behind the victim's **in-flight/reserved** bytes, so a split can never cut data that is being written:
     - misterdownloadmanager: `start ≤ cursor ≤ reserved ≤ end`
     - AB DM: a 1 MiB "safe zone"
     - Prism: split just behind the bounded request already in flight
   - Keep the planner **pure (no I/O)** and test it with property tests or simulation. misterdownloadmanager uses proptest; Prism uses Kani proofs.
5. **Learn per-host connection limits.** When a 429/503, or a 403 after a good probe, arrives on extra connections, lower that host's cap. Share the cap across downloads, give it a time limit, and probe upward again later.
6. **Retry:** sort errors into transient / refused / link-dead / fatal; use exponential backoff with jitter (cap about 30 s); honour `Retry-After`; reset the counter whenever data flows. When a link dies, first re-resolve the original URL (signed redirect targets expire), then ask the user for a new address (the "Refresh download address" feature).
7. **Speed limiting:** token bucket or GCRA, one per download plus one global (and optionally one per queue). Throttle where the socket is read, so TCP backpressure slows the server.
8. **Crash-safe resume. This is the most important correctness rule.**
   - Flush and fsync the data file **before** atomically saving the segment table. The saved state must never claim bytes that aren't on disk.
   - Prism keeps two separate positions, `pos` (handed to the writer) and `written` (on disk).
   - AB DM rolls back to the last good snapshot if a flush fails.
   - On resume, send `If-Range` with the strong ETag or Last-Modified. If there are no validators, re-fetch the bytes just before the resume point and compare them. Size or ETag changed → restart or ask the user.
   - **Never save cookies or auth headers** in the resume state (misterdownloadmanager).
9. **Finishing a download:** fsync → size check → checksum → atomic rename **without replacing** an existing file. Retry if antivirus is holding the file, and fall back to a hard link or copy. Use numbered names (`name (1).ext`) to avoid conflicts. *Prism bug to avoid: it renames to the final name before the checksum is checked.*
10. **Memory budget:** a dedicated writer per download that coalesces writes into large positioned writes, with an engine-wide semaphore (Prism: 64 MiB) so a slow disk applies backpressure instead of growing buffers without limit.

**Where they differ, and what we pick:**
- **Progress delivery.** misterdownloadmanager makes the UI poll snapshots. Prism pushes events plus snapshots → **pick Prism: push diffs at about 4 Hz, and resend the full list if the channel lags.**
- **Persistence.** misterdownloadmanager keeps a JSON file per download *beside the download* plus a separate `downloads.json`, so there are two sources of truth and clutter. Motrix keeps aria2 state and SQLite (a 2.5k-line reconciler). → **Pick one SQLite database (WAL mode)**, with the resume state as a JSON column (Prism), and the engine returning `ResumeState` for the caller to store.
- **Mirrors.** Only Prism has them (round-robin, validated by size, a failing mirror benched for 60 s). This is a nice-to-have for later.

## 3. Architecture patterns worth copying

- **Engine crate/module with no UI and no database** (Prism, misterdownloadmanager). Protocols plug in behind a trait: Prism's `RangeFetcher` lets HTTP and FTP share the planner. AB DM's `Downloader` registry and misterdownloadmanager's `Unlocker` trait keep debrid and account logic out of the engine.
- **Core with no host dependency, wrapped by thin shells.**
  - Motrix runs the same core under Electron *and* a headless/Docker server, and a script (`check-boundaries.mjs`) checks the layer rules.
  - misterdownloadmanager's `--headless` runs the same app state machine without a window.
- **One command model for every outside entry point.** misterdownloadmanager sends the CLI, MCP, remote control, aria2 RPC and the browser host through one `Command` type.
- **A typed contract between UI and backend.**
  - Motrix's untyped `invoke(channel, ...args): unknown` led to about 160 casts. Avoid that.
  - Prism's typed `api.ts`, backed by a **mock backend** when running outside Tauri, enables UI work in a plain browser, a live demo on the website, and marketing screenshots. Copy this.
- **The UI thread never blocks** (misterdownloadmanager): clipboard, disk, tray, registry and external programs each run on their own worker, and results come back through channels.
- **The backend decides OS side effects** (Prism): opening windows, notifications and tray updates are decided in Rust, so several webviews don't race each other. Notification bursts are limited (3 per 10 s).
- **Separate stores for items and progress** (Prism, zustand), so a progress tick re-renders only the rows that changed.
- **Durable intent** (Motrix): write the task to the database *before* starting it in the engine, and undo it if the start fails.
- **Event context** (AB DM): each event records who caused it (User / Queue / DuplicateRemoval).

## 4. Browser integration (all four desktop apps do this the same way)

- **Extension:** Manifest V3. Chromium 116+ with a pinned `key` so the extension ID stays fixed; Firefox 140+.
  - **Chromium:** `downloads.onDeterminingFilename` *holds* the download while the extension asks the app. The browser's download is cancelled only after the app accepts → **fail open, never lose a download, never download it twice.**
  - **Firefox:** blocking `webRequest.onHeadersReceived`, with `downloads.onCreated` as a backstop.
  - **Send along with each download:** cookies from the *correct* store (incognito, containers, partitioned cookies), Referer, User-Agent, Origin, and optionally the POST body and proxy.
  - **Alt+click** leaves the download to the browser (useful for Cloudflare bot checks).
  - **Media sniffing:** HLS/DASH manifests and media files per tab, bounded in size. A video "Download" button is drawn in Shadow DOM. **Look the video up only when the menu is opened, never on hover**, because the lookup sends the site's cookies (Prism security advisory GHSA-45cq).
  - **Error badge** linking to a help page for the exact failure.
- **Transport:** native-messaging host → loopback HTTP or socket to the app, authenticated with a **256-bit token from a CSPRNG** stored in an owner-only `ipc.json`.
  - The host launches the app (`--background`) if it isn't running.
  - Prism adds an HMAC challenge so the host can tell the real app from a program squatting on its port.
  - The host accepts only our own extension IDs.
  - **Re-register the host manifests on every app start**, so the integration repairs itself.
  - A persistent `connectNative` port also keeps the MV3 service worker alive.
- **Document the extension protocol** (Prism's `extension/README.md`) and require the app to *reply immediately* and show any UI afterwards.

## 5. Security lessons (including mistakes to avoid)

- **AB DM's local API on `127.0.0.1:15151` has auth off by default and no Origin/Host checks.** Any web page can POST `/add` with `silentStart`. Its kRPC single-instance IPC is unauthenticated too. → **Every local endpoint needs a token plus Host/Origin checks.**
- misterdownloadmanager derives its IPC token from SipHash `RandomState`, which is not a real CSPRNG. Use `getrandom` / OS randomness.
- **Remote control:** off by default; one-time pairing codes (10 min, 5 tries); store only a hash of each device token; bind to specific LAN addresses, never `0.0.0.0`; check Host and Origin (against DNS rebinding).
- **Helper binaries** (yt-dlp, ffmpeg): pin versions and verify them. misterdownloadmanager verifies yt-dlp's `SHA2-256SUMS` against yt-dlp's **pinned OpenPGP key**. A checksum from the same GitHub release proves only integrity, not authenticity. Never use `yt-dlp -U`; switch versions atomically and keep a rollback copy.
- **Archive extraction:** reject `..`, absolute or drive paths, and `:` (NTFS streams); skip links and devices; limit bytes, entry count and depth (archive bombs); extract to a staging folder.
- **Torrent paths:** block paths that escape the download folder, including `C:x` drive-relative paths on Windows (Prism security advisory GHSA-p4jr).
- **File names from servers:** sanitize them (reserved names, trailing dots, a 255-byte cap) and fuzz the sanitizer.
- **Secrets** go in the OS keychain (misterdownloadmanager), not plain JSON (AB DM).
- **Updates** must be signature-checked: Prism uses minisign; AB DM ignores its .md5 files.

## 6. Video support

- **Use yt-dlp as an external process** (licence isolation and easy updates) with a JSON `--progress-template` (Prism). In Python apps it can also be imported as a library (video-downloader).
- **Faster path** (Prism and misterdownloadmanager): yt-dlp only *chooses* the formats. Our own segmented engine downloads each stream with yt-dlp's headers, then ffmpeg muxes with `-c copy`. Fall back to plain yt-dlp on a 403.
- **Look the video up again on resume** to refresh expired signed URLs (video-downloader, misterdownloadmanager's `StreamLink`).
- **Prefer H.264/AAC** (`format_sort`) so files play everywhere. Estimate sizes from filesize → filesize_approx → tbr×duration.
- **Kill the whole process tree on cancel** (Windows Job Object, or a Unix process group).
- **Our own HLS/DASH:** keep each segment as its own file (write, fsync, rename), so resume skips finished segments. Then mux. VOD only at first; forward the playlist's headers and cookies to each segment request (AB DM forgets to).

## 7. Product and UX features worth having

- **Add dialog:** a box that accepts anything — several URLs, magnet links, and a pasted `curl` command whose headers and cookies are read without running it (Motrix). Fill it from the clipboard. Accept a `.torrent` dropped anywhere. Show the live size and whether the download can resume. Offer **Add** (to queue) *and* **Download**. Ask about duplicates (ask / number / overwrite / resume).
- **Per-download window:** a segmented progress bar, a table per connection, per-item overrides (connections, speed, shut down when done).
- **Sidebar:** All / Unfinished / Finished, with categories nested under each (each category set by extensions or URL patterns and given its own folder), plus Queues.
- **Queues:** maximum concurrent downloads, a weekday/time schedule that fires on *time crossings* with catch-up (Prism, so sleep doesn't break it), an action when the queue finishes (shutdown or sleep) with a cancelable countdown.
- **Speed limit modes** (off / on / auto by schedule), reachable from the status bar and the tray.
- **Refresh download address** for expired links: check the new link is the same file by size, ETag or digest.
- **Tray:** pause or resume everything, the speed limiter, a mini window and a drop zone. On updates, save download progress and resume the downloads after restart (Prism).
- **Resilience:** destroy the hidden main webview after 60 s to save memory (Prism). Hold pop-ups while a full-screen app runs (misterdownloadmanager). Group completion notifications into one summary.
- **Automation:** CLI with `--json`, an MCP server for AI agents, and optional aria2 JSON-RPC compatibility. All are **off by default**.

## 8. Testing (the strongest shared lesson)

- **Build a fault-injecting test server on day one.**
  - It serves deterministic content generated from `(seed, offset)`, so files of any size cost no memory and their hashes are known (Prism).
  - Fault controls: throttling, slow connections, `drop_after`, random drops, ignoring Range, max connections (503/429), ETag changes, expiring links (410), redirect chains, HTML/bot-check pages, chunked responses.
  - Use the same server for integration tests, benchmarks (against aria2c/curl), and fake versions of real sites.
- **Property tests** for the planner and segment table; a **crash-and-resume test** (kill the process in the middle of a write; Motrix SIGKILLs a child process at real I/O points).
- **Fuzz every parser of outside input:** file names, HLS, DASH, torrent, zip directory, native messages, RPC.
- **E2E:** Playwright against the real app with a temporary data folder and a free port (Motrix), and the extension tested in real headless browsers with the real native host and a mock app (Prism).
- **Benchmark with statistics** (medians, confidence intervals) if speed is a selling point (misterdownloadmanager vs IDM).

## 9. Release and process

- **One source for the version number**, with a script that derives every other form of it, and a test that fails if any file has its own copy (misterdownloadmanager).
- Signed `SHA256SUMS`, Sigstore build provenance, GitHub Actions pinned by SHA, Docker base images pinned by digest, Dependabot with a cooldown.
- **Windows code signing.** Prism and Motrix are both unsigned, so users see SmartScreen warnings. Budget for a certificate.
- **CI scoped to the changed paths**, with a run-everything fallback and a single aggregate status check (misterdownloadmanager).
- A PR template with `Verified:` / `Not verified:` lines and a review checklist where an item is added only after the same miss repeats (misterdownloadmanager).

## 10. Anti-patterns seen

| Anti-pattern | Where |
|---|---|
| God objects (24k-line `app.rs`, 3.6k-line `main/index.ts`, 8.3k-line `download.rs`) | misterdownloadmanager, Motrix |
| Two sources of truth needing a big reconciler | Motrix (aria2 + SQLite), misterdownloadmanager (per-file JSON + list) |
| Forked GUI toolkit or engine you must maintain | misterdownloadmanager (egui/winit/wgpu), Motrix (aria2) |
| Frameless/transparent windows, causing endless platform bugs | Prism (many issue-numbered workarounds) |
| Thread per part + coroutines + shared mutable state | AB DM |
| Fixed retry delays, no 429/Retry-After handling | AB DM |
| Insecure localhost API / unsigned updates / plaintext secrets | AB DM |
| Machine-translated catalogs nobody reviews | misterdownloadmanager |
| Scope creep (debrid, galleries, ad-blocking browser, plugins, NAS…) before the core is solid | misterdownloadmanager, Motrix |

## 11. Recommended starting point for my-download-manager

*This is a proposal, open to discussion.*

- **Stack: Rust core plus a Tauri 2 shell with a React + TypeScript UI**, i.e. Prism's shape.
  - It has the best engine quality, needs no forks, has a permissive license, and lets us reuse web UI patterns from Motrix and Prism.
  - Electron + aria2 (Motrix's shape) is faster to prototype but brings GPL, a second source of truth, and about 100 MB more memory.
- **Workspace layout:**
  - `engine` (pure, no DB/UI)
  - `core` (manager, queues, scheduler, SQLite, IPC server)
  - `native-host`
  - `testserver`
  - `app` (Tauri + React)
  - `extension` (MV3, TypeScript)
- **MVP scope:** HTTP/HTTPS segmented engine with crash-safe resume; queue and scheduler; categories; browser extension (Chromium and Firefox); tray; speed limits; SQLite persistence; test server and fuzzing from the start.
- **Second phase:** yt-dlp video, HLS/DASH, FTP, torrent (librqbit, Apache-2.0), CLI/MCP, headless mode.
