//! Message handling: extension message → loopback IPC call → reply.

use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Map, Value, json};

/// The app may keep an `ask` capture open for 120 s while the user decides.
const ASK_TIMEOUT: Duration = Duration::from_secs(130);
const SHORT_TIMEOUT: Duration = Duration::from_secs(10);
/// Most items one capture may carry ("Download all links").
const MAX_ITEMS: usize = 2000;
/// Rows returned to the popup (keeps the reply far below 1 MB).
const LIST_LIMIT: usize = 50;

pub struct Host {
    /// None when the OS gives no data folder (no home); every IPC call then fails.
    pub data_dir: Option<PathBuf>,
    /// The app binary, started with `--background` when it isn't running.
    pub app_exe: PathBuf,
    /// How long to wait for a just-launched app to answer.
    pub launch_wait: Duration,
}

enum IpcError {
    /// No ipc.json or nothing listening: launching the app may help.
    Unreachable(String),
    Other(String),
}

impl IpcError {
    fn text(self) -> String {
        match self {
            IpcError::Unreachable(e) => format!("app not reachable: {e}"),
            IpcError::Other(e) => e,
        }
    }
}

#[derive(serde::Deserialize)]
struct IpcInfo {
    port: u16,
    token: String,
}

fn err(e: impl std::fmt::Display) -> Value {
    json!({"ok": false, "error": e.to_string()})
}

impl Host {
    /// Host for the running executable: app binary and data folder beside it.
    pub fn from_env() -> Host {
        let dir = crate::exe_dir().unwrap_or_default();
        Host {
            data_dir: crate::data_dir_for(&dir),
            app_exe: dir.join(format!("download-manager{}", std::env::consts::EXE_SUFFIX)),
            launch_wait: Duration::from_secs(10),
        }
    }

    /// Handles one raw message. Never panics; every failure is `{"ok":false,"error":…}`.
    pub fn handle(&self, raw: &[u8]) -> Value {
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| self.handle_inner(raw)))
            .unwrap_or_else(|_| err("internal error"))
    }

    fn handle_inner(&self, raw: &[u8]) -> Value {
        let msg: Value = match serde_json::from_slice(raw) {
            Ok(v) => v,
            Err(e) => return err(format!("bad message: {e}")),
        };
        match msg.get("type").and_then(Value::as_str) {
            Some("ping") => self.ping(),
            Some("capture") => self.capture(&msg),
            Some("list") => self.list(),
            Some("open") => match self.launch(false) {
                Ok(()) => json!({"ok": true}),
                Err(e) => err(e),
            },
            _ => err("unknown message type"),
        }
    }

    /// Reports whether the app runs; never launches it (the popup pings on every open).
    fn ping(&self) -> Value {
        match self.try_ipc("GET", "/v1/ping", None, SHORT_TIMEOUT) {
            Ok(v) => {
                json!({"ok": true, "app": true, "version": v.get("version").cloned().unwrap_or(Value::Null)})
            }
            Err(_) => json!({"ok": true, "app": false, "version": env!("CARGO_PKG_VERSION")}),
        }
    }

    fn capture(&self, msg: &Value) -> Value {
        let Some(items) = msg.get("items").and_then(Value::as_array) else {
            return err("items missing");
        };
        if items.is_empty() || items.len() > MAX_ITEMS {
            return err("bad number of items");
        }
        let mut clean = Vec::with_capacity(items.len());
        for it in items {
            match clean_item(it) {
                Some(i) => clean.push(i),
                None => return err("bad item: needs an http(s) or ftp url"),
            }
        }
        let body = json!({
            "browser": msg.get("browser").and_then(Value::as_str).unwrap_or("unknown"),
            // Always ask: any sideloaded extension can claim our public-key-derived ID.
            "ask": true,
            "media": msg.get("media").and_then(Value::as_bool).unwrap_or(false),
            "items": clean,
        });
        match self.ipc("POST", "/v1/capture", Some(&body), ASK_TIMEOUT) {
            Ok(v) => {
                json!({"ok": true, "accepted": v.get("accepted").and_then(Value::as_bool).unwrap_or(false)})
            }
            Err(e) => err(e),
        }
    }

    fn list(&self) -> Value {
        match self.ipc("GET", "/v1/downloads", None, SHORT_TIMEOUT) {
            Ok(Value::Array(mut rows)) => {
                // Newest first, without the bulky segment maps.
                rows.sort_by_key(|r| {
                    std::cmp::Reverse(r.get("addedAt").and_then(Value::as_i64).unwrap_or(0))
                });
                rows.truncate(LIST_LIMIT);
                for r in &mut rows {
                    if let Some(o) = r.as_object_mut() {
                        o.remove("segments");
                    }
                }
                json!({"ok": true, "downloads": rows})
            }
            Ok(_) => err("app answered an unexpected list"),
            Err(e) => err(e),
        }
    }

    /// IPC call that starts the app and retries once when it isn't running.
    fn ipc(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, String> {
        match self.try_ipc(method, path, body, timeout) {
            Err(IpcError::Unreachable(_)) => {
                self.launch(true)?;
                self.wait_ready()?;
                self.try_ipc(method, path, body, timeout)
                    .map_err(IpcError::text)
            }
            r => r.map_err(IpcError::text),
        }
    }

    fn try_ipc(
        &self,
        method: &str,
        path: &str,
        body: Option<&Value>,
        timeout: Duration,
    ) -> Result<Value, IpcError> {
        let dir = self
            .data_dir
            .as_ref()
            .ok_or_else(|| IpcError::Other("no app data folder".into()))?;
        let text = std::fs::read_to_string(dir.join("ipc.json"))
            .map_err(|e| IpcError::Unreachable(format!("ipc.json: {e}")))?;
        let info: IpcInfo = serde_json::from_str(&text)
            .map_err(|e| IpcError::Unreachable(format!("ipc.json: {e}")))?;
        let client = reqwest::blocking::Client::builder()
            .no_proxy()
            .timeout(timeout)
            .build()
            .map_err(|e| IpcError::Other(e.to_string()))?;
        // reqwest sets Host: 127.0.0.1:<port> from the URL and never adds an Origin header.
        let base = format!("http://127.0.0.1:{}", info.port);
        let token = info.token.trim();
        // ipc.json can outlive the app; whoever holds that port now must prove it knows the
        // token before we send the token or any cookies.
        let nonce = hex::encode(rand::random::<[u8; 32]>());
        let hello: Value = client
            .get(format!("{base}/v1/hello?n={nonce}"))
            .send()
            .and_then(|r| r.error_for_status())
            .and_then(|r| r.json())
            .map_err(|e| IpcError::Unreachable(format!("app hello: {e}")))?;
        if hello.get("proof").and_then(Value::as_str) != Some(&proof(token, &nonce)) {
            return Err(IpcError::Unreachable(
                "the app on that port is not ours".into(),
            ));
        }
        let url = format!("{base}{path}");
        let mut req = if method == "POST" {
            client.post(url)
        } else {
            client.get(url)
        };
        req = req.bearer_auth(token);
        if let Some(b) = body {
            req = req.json(b);
        }
        let resp = req.send().map_err(|e| {
            if e.is_connect() {
                IpcError::Unreachable(e.to_string())
            } else {
                IpcError::Other(format!("app request failed: {e}"))
            }
        })?;
        if !resp.status().is_success() {
            return Err(IpcError::Other(format!("app answered {}", resp.status())));
        }
        resp.json()
            .map_err(|e| IpcError::Other(format!("bad app answer: {e}")))
    }

    fn wait_ready(&self) -> Result<(), String> {
        let end = Instant::now() + self.launch_wait;
        while Instant::now() < end {
            if self
                .try_ipc("GET", "/v1/ping", None, Duration::from_secs(2))
                .is_ok()
            {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        Err("the app did not start in time".into())
    }

    /// Starts the app detached from the browser's pipes (and job object on Windows).
    fn launch(&self, background: bool) -> Result<(), String> {
        let make = || {
            let mut cmd = Command::new(&self.app_exe);
            if background {
                cmd.arg("--background");
            }
            cmd.stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            cmd
        };
        let fail =
            |e: std::io::Error| format!("cannot start the app ({}): {e}", self.app_exe.display());
        #[cfg(windows)]
        {
            // Adapted from Prism (MIT): browsers kill the host's job object with the port, so
            // break away when allowed; retry without it when the job forbids breakaway.
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let base = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
            make()
                .creation_flags(base | CREATE_BREAKAWAY_FROM_JOB)
                .spawn()
                .or_else(|_| make().creation_flags(base).spawn())
                .map(drop)
                .map_err(fail)
        }
        #[cfg(unix)]
        {
            use std::os::unix::process::CommandExt;
            make().process_group(0).spawn().map(drop).map_err(fail)
        }
        #[cfg(not(any(windows, unix)))]
        {
            make().spawn().map(drop).map_err(fail)
        }
    }
}

/// `hex(sha256("dm-ipc-hello\0" ‖ token ‖ "\0" ‖ nonce))`. Must match `dm_core`'s ipc.rs.
fn proof(token: &str, nonce: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut h = Sha256::new();
    for part in [
        &b"dm-ipc-hello\0"[..],
        token.as_bytes(),
        b"\0",
        nonce.as_bytes(),
    ] {
        h.update(part);
    }
    hex::encode(h.finalize())
}

/// Keeps only the AddRequest fields the browser may set (never `dir`, `queueId`, …).
fn clean_item(it: &Value) -> Option<Value> {
    let url = it.get("url")?.as_str()?;
    let scheme = url.split_once(':')?.0.to_ascii_lowercase();
    if !matches!(scheme.as_str(), "http" | "https" | "ftp") {
        return None;
    }
    let mut o = Map::new();
    o.insert("url".into(), url.into());
    for k in ["fileName", "referrer", "description"] {
        if let Some(s) = it.get(k).and_then(Value::as_str) {
            o.insert(k.into(), s.into());
        }
    }
    let headers: Vec<Value> = it
        .get("headers")
        .and_then(Value::as_array)
        .map(|hs| {
            hs.iter()
                .filter_map(|h| match h.as_array()?.as_slice() {
                    [Value::String(k), Value::String(v)] => Some(json!([k, v])),
                    _ => None,
                })
                .collect()
        })
        .unwrap_or_default();
    o.insert("headers".into(), headers.into());
    o.insert("start".into(), true.into());
    Some(Value::Object(o))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{Arc, Mutex};

    /// Recorded request: (method + path, headers lowercased, body).
    type Seen = Arc<Mutex<Vec<(String, Vec<String>, String)>>>;

    /// Tiny HTTP/1.1 responder standing in for the app's loopback IPC.
    fn fake_app(dir: &std::path::Path) -> Seen {
        fake_app_with(dir, true)
    }

    fn fake_app_with(dir: &std::path::Path, honest: bool) -> Seen {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::fs::write(
            dir.join("ipc.json"),
            format!(r#"{{"port":{port},"token":"tok","pid":1}}"#),
        )
        .unwrap();
        let seen: Seen = Arc::default();
        let s = seen.clone();
        std::thread::spawn(move || {
            for conn in l.incoming() {
                let mut conn = conn.unwrap();
                let mut r = BufReader::new(conn.try_clone().unwrap());
                let mut line = String::new();
                r.read_line(&mut line).unwrap();
                let mut headers = Vec::new();
                let mut len = 0;
                loop {
                    let mut h = String::new();
                    r.read_line(&mut h).unwrap();
                    let h = h.trim().to_ascii_lowercase();
                    if h.is_empty() {
                        break;
                    }
                    if let Some(v) = h.strip_prefix("content-length:") {
                        len = v.trim().parse().unwrap();
                    }
                    headers.push(h);
                }
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                let target = line
                    .split_whitespace()
                    .take(2)
                    .collect::<Vec<_>>()
                    .join(" ");
                let answer = match target.as_str() {
                    t if t.starts_with("GET /v1/hello?n=") => {
                        let n = &t["GET /v1/hello?n=".len()..];
                        let p = if honest { proof("tok", n) } else { "00".into() };
                        json!({ "proof": p }).to_string()
                    }
                    "GET /v1/ping" => r#"{"app":"dm","version":"0.1.0"}"#.to_string(),
                    "POST /v1/capture" => r#"{"accepted":true}"#.to_string(),
                    "GET /v1/downloads" => {
                        let rows: Vec<_> = (0..80)
                            .map(|i| json!({"id": i, "addedAt": i, "segments": [1, 2]}))
                            .collect();
                        Value::from(rows).to_string()
                    }
                    _ => "{}".to_string(),
                };
                s.lock()
                    .unwrap()
                    .push((target, headers, String::from_utf8(body).unwrap()));
                write!(conn, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}", answer.len()).unwrap();
            }
        });
        seen
    }

    fn host(dir: &std::path::Path) -> Host {
        Host {
            data_dir: Some(dir.into()),
            app_exe: dir.join("no-such-app"),
            launch_wait: Duration::from_millis(300),
        }
    }

    #[test]
    fn ping_capture_list_against_fake_app() {
        let t = tempfile::tempdir().unwrap();
        let seen = fake_app(t.path());
        let h = host(t.path());

        assert_eq!(
            h.handle(br#"{"type":"ping"}"#),
            json!({"ok": true, "app": true, "version": "0.1.0"})
        );

        let msg = json!({"type": "capture", "ask": true, "browser": "chrome", "items": [
            {"url": "https://x.test/a.zip", "fileName": "a.zip", "referrer": "https://x.test/",
             "headers": [["Cookie", "a=1"], ["bad"]], "dir": "/etc"}
        ]});
        assert_eq!(
            h.handle(msg.to_string().as_bytes()),
            json!({"ok": true, "accepted": true})
        );

        let list = h.handle(br#"{"type":"list"}"#);
        let rows = list["downloads"].as_array().unwrap();
        assert_eq!(rows.len(), LIST_LIMIT);
        assert_eq!(rows[0]["id"], 79);
        assert!(rows[0].get("segments").is_none());

        let seen = seen.lock().unwrap();
        for (target, headers, _) in seen.iter() {
            let hello = target.starts_with("GET /v1/hello");
            assert_eq!(
                headers.contains(&"authorization: bearer tok".to_string()),
                !hello
            );
            assert!(headers.iter().all(|h| !h.starts_with("origin:")));
            assert!(headers.iter().any(|h| h.starts_with("host: 127.0.0.1:")));
        }
        let (_, _, body) = seen.iter().find(|(t, ..)| t == "POST /v1/capture").unwrap();
        let body: Value = serde_json::from_str(body).unwrap();
        assert_eq!(
            body,
            json!({"browser": "chrome", "ask": true, "media": false, "items": [
                {"url": "https://x.test/a.zip", "fileName": "a.zip", "referrer": "https://x.test/",
                 "headers": [["Cookie", "a=1"]], "start": true}
            ]})
        );
    }

    #[test]
    fn proof_known_answer() {
        // Same vector as dm_core's ipc.rs test.
        assert_eq!(
            proof("tok", "abc"),
            "7d5e94727d49e80bdde44a290dbeade793eead37b99862a772e6019d8a2c1141"
        );
    }

    #[test]
    fn impostor_on_stale_port_gets_no_token_or_cookies() {
        let t = tempfile::tempdir().unwrap();
        let seen = fake_app_with(t.path(), false);
        let h = host(t.path());
        let msg = json!({"type": "capture", "items": [
            {"url": "https://x.test/a.zip", "headers": [["Cookie", "secret=1"]]}
        ]});
        assert_eq!(h.handle(msg.to_string().as_bytes())["ok"], false);
        assert_eq!(h.handle(br#"{"type":"ping"}"#)["app"], false);
        for (target, headers, body) in seen.lock().unwrap().iter() {
            assert!(target.starts_with("GET /v1/hello"), "{target}");
            assert!(headers.iter().all(|h| !h.starts_with("authorization:")));
            assert!(body.is_empty());
        }
    }

    #[test]
    fn app_missing_fails_cleanly() {
        let t = tempfile::tempdir().unwrap();
        let h = host(t.path());
        assert_eq!(h.handle(br#"{"type":"ping"}"#)["app"], false);
        let r = h.handle(br#"{"type":"capture","items":[{"url":"https://x.test/f"}]}"#);
        assert_eq!(r["ok"], false);
        assert!(
            r["error"]
                .as_str()
                .unwrap()
                .contains("cannot start the app")
        );
        assert_eq!(h.handle(br#"{"type":"list"}"#)["ok"], false);
    }

    use proptest::prelude::*;

    fn json_value() -> impl Strategy<Value = Value> {
        let leaf = prop_oneof![
            Just(Value::Null),
            any::<bool>().prop_map(Value::from),
            any::<i64>().prop_map(Value::from),
            prop_oneof![
                any::<String>(),
                "(https?|ftp|file|javascript|HTTP|data):[ -~]{0,20}",
            ]
            .prop_map(Value::from),
        ];
        leaf.prop_recursive(4, 48, 6, |inner| {
            prop_oneof![
                prop::collection::vec(inner.clone(), 0..6).prop_map(Value::from),
                prop::collection::vec(
                    (
                        prop::sample::select(vec![
                            "url",
                            "fileName",
                            "referrer",
                            "description",
                            "headers",
                            "dir",
                            "queueId",
                            "kind",
                            "start",
                            "x",
                        ])
                        .prop_map(String::from),
                        inner,
                    ),
                    0..6,
                )
                .prop_map(|kv| Value::Object(kv.into_iter().collect())),
            ]
        })
    }

    proptest! {
        #![proptest_config(ProptestConfig::with_cases(2000))]

        #[test]
        fn clean_item_keeps_only_allowed_fields(it in json_value()) {
            if let Some(Value::Object(o)) = clean_item(&it) {
                for k in o.keys() {
                    prop_assert!(
                        ["url", "fileName", "referrer", "description", "headers", "start"].contains(&k.as_str()),
                        "leaked {}", k
                    );
                }
                let scheme = o["url"].as_str().unwrap().split(':').next().unwrap().to_ascii_lowercase();
                prop_assert!(["http", "https", "ftp"].contains(&scheme.as_str()));
                prop_assert_eq!(&o["start"], &Value::Bool(true));
                for h in o["headers"].as_array().unwrap() {
                    let h = h.as_array().unwrap();
                    prop_assert!(h.len() == 2 && h.iter().all(Value::is_string));
                }
            }
        }
    }

    #[test]
    fn handle_never_panics_on_odd_messages() {
        let h = Host {
            data_dir: None,
            app_exe: "/nonexistent/dm-app".into(),
            launch_wait: Duration::ZERO,
        };
        let mut runner = proptest::test_runner::TestRunner::new(ProptestConfig::with_cases(300));
        let msg = prop_oneof![
            prop::collection::vec(any::<u8>(), 0..64),
            (
                prop::sample::select(vec!["capture", "nope", "list"]),
                json_value()
            )
                .prop_map(|(t, items)| {
                    serde_json::json!({"type": t, "items": items})
                        .to_string()
                        .into_bytes()
                }),
        ];
        runner
            .run(&msg, |raw| {
                let r = h.handle(&raw);
                prop_assert!(r["ok"].is_boolean(), "{}", r);
                prop_assert_ne!(&r["error"], &serde_json::json!("internal error"));
                Ok(())
            })
            .unwrap();
    }

    #[test]
    fn rejects_bad_messages() {
        let t = tempfile::tempdir().unwrap();
        let h = host(t.path());
        for raw in [
            &b"not json"[..],
            br#"{"type":"nope"}"#,
            br#"{"type":"capture"}"#,
            br#"{"type":"capture","items":[]}"#,
            br#"{"type":"capture","items":[{"url":"file:///etc/passwd"}]}"#,
            br#"{"type":"capture","items":[{"url":"javascript:alert(1)"}]}"#,
        ] {
            assert_eq!(
                h.handle(raw)["ok"],
                false,
                "{}",
                String::from_utf8_lossy(raw)
            );
        }
    }
}
