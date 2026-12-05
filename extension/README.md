# Download Manager browser extension (MV3)

One TypeScript source, two builds: `dist/chromium` (Chrome, Edge, Brave, Vivaldi, Chromium 116+)
and `dist/firefox` (Firefox 140+). It talks to the app only through the native-messaging host
`com.dm.host` (`crates/native-host`); the protocol is in
[docs/plan/CONTRACTS.md](../docs/plan/CONTRACTS.md) ("Browser bridge").

```
npm install                       # from the repo root (or here)
npm run build -w extension        # → extension/dist/{chromium,firefox}
npm test -w extension             # vitest, pure logic
npm run typecheck -w extension
```

## Load it unpacked

Two separate things are needed: the **extension** in the browser (loaded by hand, steps below;
browsers do not let any command install it) and the **native host registration**, which tells
each browser where the `dm-native-host` helper is so the extension can reach the app.

The app registers the host on every start, so normally you only do the steps below. To test the
extension without the app (development), register the host by hand once:

```
cargo build -p dm-native-host
target/debug/dm-native-host --register     # registers the helper only, not the extension; --unregister undoes it
```

- **Chrome / Edge / Brave / Vivaldi:** open `chrome://extensions` (`edge://extensions`), turn on
  *Developer mode*, *Load unpacked*, pick `extension/dist/chromium`. The ID shown must be
  `cccdkdbfmemkeggiochpilcfjnhlpdla`.
- **Firefox:** open `about:debugging#/runtime/this-firefox`, *Load Temporary Add-on…*, pick
  `extension/dist/firefox/manifest.json`. The add-on ID is `dm@dm.app` (from
  `browser_specific_settings.gecko.id`). If the toolbar popup says it cannot reach the host,
  check that *Access your data for all websites* is granted in the add-on's permissions.

## Extension ID and key

Native messaging only lets listed extensions in, so the Chromium ID must never change:

- `keys/public-key.txt` is the public half (base64 SPKI DER) of an RSA-2048 key generated once
  with `openssl genpkey`. `build.mjs` puts it in the Chromium manifest as `"key"`, which pins
  the unpacked extension's ID to **`cccdkdbfmemkeggiochpilcfjnhlpdla`**
  (= first 32 hex digits of SHA-256(key DER), with `0-9a-f` mapped to `a-p`).
- The native host allows exactly `chrome-extension://cccdkdbfmemkeggiochpilcfjnhlpdla/`
  (`dm_native_host::CHROME_EXTENSION_ID`) and, for Firefox, `dm@dm.app`.
- The **private key is not in the repo** (and `*.pem` is git-ignored). It is only needed to pack
  a `.crx` with the same ID. A Chrome Web Store or Edge Add-ons listing gets its own ID, which
  must then be added to the host's allowed origins.

Recompute the ID:

```
openssl base64 -d -A -in keys/public-key.txt | shasum -a 256 | cut -c1-32 | tr 0-9a-f a-p
```

## What it does

- **Capture.** Chromium holds each download in `downloads.onDeterminingFilename`; Firefox pauses
  it in `downloads.onCreated`. The extension asks the app (`capture`, `ask: true`) with the URL,
  file name, referrer, the Cookie header from the download's own cookie store (private windows,
  containers) and the User-Agent. Only when the app answers `accepted: true` is the browser's
  download cancelled and erased. Any error, timeout or `false` leaves it to the browser (fail
  open). Skipped: `blob:`/`data:` URLs, files under the minimum size (default 1 MB, when known),
  capture switched off in the popup, and Alt+click.
- **Context menu.** "Download with Download Manager" on links, images, video, audio and the page;
  "Download all links…" sends every link of the page (or of the selection) for the app to list.
- **Video.** A non-blocking `webRequest` observer lists media responses per tab in
  `storage.session` (HLS/DASH manifests; `video/*`, `audio/*`, `.mp4/.webm/.m4a/.mp3` of at least
  64 KiB); the toolbar badge shows the count. A glass **Download video ▾** pill (Shadow DOM)
  appears over a hovered `<video>`: the pill sends the page URL (`media: true`) so the app opens
  its Video dialog; the ▾ menu also lists the streams seen on the network.
  **Privacy:** nothing is sent to the app until the user clicks.
- **Popup.** Connection status (`ping`, never starts the app), the 8 newest downloads (`list`),
  the capture switch and minimum size, and **Open app** (`{"type":"open"}`).

## Permissions (why each one)

| Permission | Why |
|---|---|
| `downloads` | Hold, cancel and erase browser downloads the app takes over. |
| `nativeMessaging` | The only channel to the app (`com.dm.host`). |
| `contextMenus` | "Download with Download Manager" / "Download all links…". |
| `storage` | Settings (`local`) and the per-tab media list (`session`, cleared with the browser). |
| `cookies` | Forward the site's cookies so the app's request is authorised like the browser's. Never stored. |
| `webRequest` | Observe (never block) response headers to spot media streams. |
| `<all_urls>` host access | Cookies and media detection must work on whatever site the user downloads from, and the content script draws the video pill on any page. |
