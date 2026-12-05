# Contracts between the parts

These are the seams the parallel work is built against. Change one only together with every
side that uses it.

| Seam | Source of truth |
|---|---|
| Engine API | `crates/engine/src/lib.rs` |
| Media API | `crates/media/src/lib.rs`: `inspect(tools, url, cookies)`, `download(tools, url, cookies, choice, name, out_dir, temp_dir, events, cancel)`. `name: Option<&str>` is the file name stem (yt-dlp adds the extension), else `title [id]`. Core passes `out_dir` = `<dir>/.dm-<id>` (a per-job stage folder) and moves the result into `<dir>` as `x.mp4`, else `x (1).mp4`, … (side files such as `x.en.vtt` follow), so nothing is ever overwritten or reused; the stage is removed when the job finishes, fails or is removed (kept while paused only if it holds a finished file). `convert` names its output `x.mp3`, else `x (1).mp3`, …. `cookies: Option<&str>` is the browser's `Cookie` header value for `url`; yt-dlp gets it as a 0600 Netscape file scoped to `url`'s host (never argv), deleted when the call returns. When yt-dlp finds no formats with cookies ("Requested format is not available" / "Only images are available"), both retry once without them. `Tools::{status, update, reset}` in `crates/media/src/tools.rs` |
| Core API and data model | `crates/core/src/lib.rs`, `crates/core/src/model.rs` |
| UI data types | `app/src/api/types.ts` (mirror of `model.rs`, camelCase JSON) |
| Tauri commands and events | below |
| Loopback IPC | below |
| Browser bridge | below |

## Data folder

`<data_dir>` = Tauri's app data dir (`com.dm.app`), or `./data` next to the executable when a
file named `portable` sits beside it.

- `dm.sqlite`: the database (single source of truth)
- `ipc.json`: `{"port": 49xxx, "token": "<64 hex chars>", "pid": 1234}`; rewritten on every start
- `tools/`: a pinned yt-dlp (and ffmpeg on Windows) downloaded only when the app runs without its bundled copies (dev); `tools/updates/`: newer verified yt-dlp / ffmpeg+ffprobe / deno from **Check for updates**, with `versions.json` (written last). The built-in copies sit next to the executable (Tauri `externalBin`) and are never overwritten.
- `partial/`: media temp folders (a job's cookies file lives here only while yt-dlp runs)

## Tauri commands (app/src-tauri, called from app/src/api)

Each one maps 1:1 to a `Core` method; arguments and results are camelCase JSON, errors are strings.

`add_download {req}` takes an `AddRequest` (`model.rs`). `fileName` is the full file name for a plain
download. For `kind: {type: "media"}` it is the file name **stem without extension** (e.g. `"My clip"`;
yt-dlp picks the extension, and a trailing extension equal to the chosen container or audio format is
dropped, so `"My clip.mp4"` does not become `My clip.mp4.mp4`). Core sanitizes it and stores it as
`kind.name`; a `name` sent inside `kind` is ignored. Empty or missing: `title [id]`. Either way the
collision rule above applies.

`list_downloads`, `get_download {id}`, `probe_url {url}`, `add_download {req}`,
`pause {id}`, `resume {id}`, `remove {id, deleteFile}`, `pause_all`, `resume_all`,
`change_url {id, url}`, `set_download_limit {id, bytesPerSec}`, `set_connections {id, n}`,
`get_settings`, `set_settings {settings}`, `list_queues`, `save_queue {queue}`,
`start_queue {id}`, `stop_queue {id}`, `cancel_after_done`,
`media_inspect {url, cookie?}`, `convert_file {path, format, kbps}`, `answer_capture {requestId, accepted}`,
`tools_status` → `ToolStatus[]` (`{name: "yt-dlp"|"ffmpeg"|"deno", version: string|null, source: "updated"|"builtin"|"other"|"missing", updatable: bool}`),
`update_tools` → `{updated: [{name, version}], errors: string[]}` (fails with "a video job is running…" while one runs), `reset_tools` → `ToolStatus[]`,
plus shell-only: `open_file {id}`, `show_in_folder {id}`, `open_window {label}` (`progress-<id>`,
`mini`, `dropzone`, `settings`), `pick_folder`, `pick_files`, `read_clipboard`,
`browser_status` → `{registered: bool, browsers: string[]}`, `repair_browser`.

Event: `dm://event`, payload = `CoreEvent` (tagged by `type`). `toolUpdated {name, version}` is sent for every helper program a check installed.

Settings fields for the helpers: `autoUpdateTools` (default true: weekly check, also at start when a week has passed, installs newer verified versions; deferred while a video job runs) and `toolsCheckedAt` (ms, written by core only).

## Loopback IPC (crates/core `ipc` module)

HTTP/1.1 on `127.0.0.1:<random port>`. Every request must have:
- `Authorization: Bearer <token>` from `ipc.json` (compared in constant time),
- `Host: 127.0.0.1:<port>`,
- **no** `Origin` header (browsers always send one; the native host never does). This blocks
  web pages from driving the app (the CSRF hole found in ab-download-manager).

| Method | Path | Body | Answer |
|---|---|---|---|
| GET | `/v1/hello?n=<nonce>` | – (no token; Host/Origin checks still apply) | `{"proof": hex(sha256("dm-ipc-hello\0" ‖ token ‖ "\0" ‖ nonce))}`. The host calls this first with a fresh random nonce and sends the token or any body only if the proof matches, so a process squatting a stale port from `ipc.json` learns nothing. |
| GET | `/v1/ping` | – | `{"app":"dm","version":"0.1.0"}` |
| POST | `/v1/capture` | `{"browser":"chrome","ask":true,"media":false,"items":[AddRequest…]}` | `{"accepted":bool}`. Core ignores `dir`, `kind`, `queueId` and `category` from this endpoint, and the native host always sends `ask: true`. With `ask` the call waits (≤ 120 s) for the user's answer in the Capture dialog; timeout = `false`. Without `ask` items are added at once. |
| GET | `/v1/downloads` | – | `[Download…]` (for the extension popup) |

## Browser bridge

Extension ⇄ (native messaging, stdio, 4-byte length + JSON, ≤ 1 MB) ⇄ `dm-native-host` ⇄ loopback IPC.

Messages from the extension:
- `{"type":"ping"}` → `{"ok":true,"app":true|false,"version":"…"}`
- `{"type":"capture","ask":true,"media":false,"browser":"chrome","items":[{"url","fileName","referrer","headers":[[k,v]…]}]}` → `{"ok":true,"accepted":bool}`
- `{"type":"list"}` → `{"ok":true,"downloads":[…]}` (newest 50, without `segments`, so the reply stays under the 1 MB native-messaging limit)
- `{"type":"open"}` → `{"ok":true}`. Starts the app in the foreground (no `--background`); single-instance brings an existing window forward.
- `ping` never starts the app; `capture` and `list` do.

If the app is not running the host starts it (the app binary sits next to the host binary;
`--background` flag), waits up to 10 s for `ipc.json`, then forwards. Any failure → `{"ok":false,"error":"…"}`
and the extension lets the browser keep its download (fail open).
