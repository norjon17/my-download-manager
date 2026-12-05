# Contracts between the parts

These are the seams the parallel work is built against. Change one only together with every
side that uses it.

| Seam | Source of truth |
|---|---|
| Engine API | `crates/engine/src/lib.rs` |
| Media API | `crates/media/src/lib.rs`: `inspect(tools, url, cookies)`, `download(tools, url, cookies, choice, out_dir, temp_dir, events, cancel)`. `cookies: Option<&str>` is the browser's `Cookie` header value for `url`; yt-dlp gets it as a 0600 Netscape file scoped to `url`'s host (never argv), deleted when the call returns |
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
- `tools/`: downloaded yt-dlp / ffmpeg
- `partial/`: media temp folders (a job's cookies file lives here only while yt-dlp runs)

## Tauri commands (app/src-tauri, called from app/src/api)

Each one maps 1:1 to a `Core` method; arguments and results are camelCase JSON, errors are strings.

`list_downloads`, `get_download {id}`, `probe_url {url}`, `add_download {req}`,
`pause {id}`, `resume {id}`, `remove {id, deleteFile}`, `pause_all`, `resume_all`,
`change_url {id, url}`, `set_download_limit {id, bytesPerSec}`, `set_connections {id, n}`,
`get_settings`, `set_settings {settings}`, `list_queues`, `save_queue {queue}`,
`start_queue {id}`, `stop_queue {id}`, `cancel_after_done`,
`media_inspect {url, cookie?}`, `convert_file {path, format, kbps}`, `answer_capture {requestId, accepted}`,
plus shell-only: `open_file {id}`, `show_in_folder {id}`, `open_window {label}` (`progress-<id>`,
`mini`, `dropzone`, `settings`), `pick_folder`, `pick_files`, `read_clipboard`,
`browser_status` → `{registered: bool, browsers: string[]}`, `repair_browser`.

Event: `dm://event`, payload = `CoreEvent` (tagged by `type`).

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
