//! End-to-end tests for dm-core against dm-testserver.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use dm_core::{AddRequest, Config, Core, CoreEvent, Download, Id, Status};
use dm_testserver::{Opts, TestServer, byte_at};

async fn open(dir: &Path, ipc: bool) -> Arc<Core> {
    Core::open(Config {
        data_dir: dir.join("data"),
        download_dir: dir.join("dl"),
        ipc,
        tool_updates: false,
    })
    .await
    .unwrap()
}

fn req(url: &str) -> AddRequest {
    AddRequest {
        url: url.into(),
        start: true,
        ..Default::default()
    }
}

/// Poll until `f` holds for the download (fails after 20 s).
async fn wait_for(core: &Core, id: Id, f: impl Fn(&Download) -> bool) -> Download {
    for _ in 0..400 {
        let d = core.get(id).await.unwrap();
        if f(&d) {
            return d;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    panic!("timeout; last state {:?}", core.get(id).await.unwrap());
}

fn assert_body(path: &str, size: u64) {
    let data = std::fs::read(path).unwrap();
    assert_eq!(data.len() as u64, size);
    assert!(
        data.iter()
            .enumerate()
            .all(|(i, b)| *b == byte_at(i as u64)),
        "corrupt body"
    );
}

async fn slow_server(size: u64) -> TestServer {
    TestServer::start(Opts {
        size,
        ranges: true,
        rate: Some(128 * 1024),
        ..Default::default()
    })
    .await
}

#[tokio::test]
async fn defaults() {
    let tmp = tempfile::tempdir().unwrap();
    let core = open(tmp.path(), false).await;
    let s = core.settings().await.unwrap();
    assert_eq!((s.connections, s.max_retries, s.speed_limit), (8, 5, None));
    let names: Vec<_> = s.categories.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "Video",
            "Music",
            "Documents",
            "Compressed",
            "Programs",
            "Other"
        ]
    );
    let q = core.queues().await.unwrap();
    assert_eq!((q[0].id, q[0].max_concurrent, q[0].running), (1, 3, true));
    assert_eq!((q[1].name.as_str(), q[1].running), ("Tonight", false));
    assert_eq!(q[1].schedule.as_ref().unwrap().start, "01:00");
    // Paused add: no network needed, name from the URL, category folder, clash avoided.
    let mut r = req("http://127.0.0.1:9/a%20b.zip");
    r.start = false;
    let a = core.add(r.clone()).await.unwrap();
    let b = core.add(r).await.unwrap();
    assert_eq!(
        (a.file_name.as_str(), a.category.as_str(), a.status),
        ("a b.zip", "Compressed", Status::Paused)
    );
    assert_eq!(b.file_name, "a b (1).zip");
    assert_eq!(Path::new(&a.dir), tmp.path().join("dl").join("Compressed"));
    assert!(core.add(req("file:///etc/passwd")).await.is_err());
    // A scheduled queue started with nothing to do ends its run by itself.
    core.start_queue(2).await.unwrap();
    for _ in 0..40 {
        if !core.queues().await.unwrap()[1].running {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(!core.queues().await.unwrap()[1].running);
    core.shutdown().await;
}

#[tokio::test]
async fn add_to_complete() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = TestServer::start(Opts {
        size: 1 << 20,
        ranges: true,
        ..Default::default()
    })
    .await;
    let core = open(tmp.path(), false).await;
    let mut ev = core.subscribe();
    let d = core.add(req(&srv.url())).await.unwrap();
    assert_eq!(d.file_name, "file.bin");
    let d = wait_for(&core, d.id, |d| {
        matches!(d.status, Status::Completed | Status::Failed)
    })
    .await;
    assert_eq!(d.status, Status::Completed, "{:?}", d.error);
    let path = d.path.clone().unwrap();
    assert_eq!(Path::new(&path), tmp.path().join("dl/Other/file.bin"));
    assert_body(&path, 1 << 20);
    assert!(!tmp.path().join("dl/Other/file.bin.dmpart").exists());
    assert!(d.finished_at.is_some());
    let mut added = false;
    while let Ok(e) = ev.try_recv() {
        added |= matches!(e, CoreEvent::Added { .. });
    }
    assert!(added);
    // Removing never deletes the finished file unless asked.
    core.remove(d.id, false).await.unwrap();
    assert!(Path::new(&path).exists());
    core.shutdown().await;
}

#[tokio::test]
async fn queue_concurrency_limit() {
    let tmp = tempfile::tempdir().unwrap();
    let srv = slow_server(1 << 20).await;
    let core = open(tmp.path(), false).await;
    let mut main = core.queues().await.unwrap().remove(0);
    main.max_concurrent = 2;
    core.save_queue(main).await.unwrap();
    for _ in 0..4 {
        core.add(req(&srv.url())).await.unwrap();
    }
    let mut max = 0;
    for _ in 0..20 {
        let n = core
            .list()
            .await
            .unwrap()
            .iter()
            .filter(|d| d.status == Status::Downloading)
            .count();
        max = max.max(n);
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(max, 2);
    core.shutdown().await;
}

#[tokio::test]
async fn pause_persists_resume_then_completes() {
    let tmp = tempfile::tempdir().unwrap();
    let size = 1 << 20;
    let srv = slow_server(size).await;
    let core = open(tmp.path(), false).await;
    let d = core.add(req(&srv.url())).await.unwrap();
    wait_for(&core, d.id, |d| d.downloaded > 0).await;
    core.pause(d.id).await.unwrap();
    let p = core.get(d.id).await.unwrap();
    assert_eq!(p.status, Status::Paused);
    assert!(!p.segments.is_empty(), "resume data persisted");
    assert!(p.segments.iter().map(|s| s.done).sum::<u64>() > 0);
    core.resume(d.id).await.unwrap();
    let d = wait_for(&core, d.id, |d| {
        matches!(d.status, Status::Completed | Status::Failed)
    })
    .await;
    assert_eq!(d.status, Status::Completed, "{:?}", d.error);
    assert_body(d.path.as_ref().unwrap(), size);
    core.shutdown().await;
}

#[tokio::test]
async fn restart_resumes() {
    let tmp = tempfile::tempdir().unwrap();
    let size = 1 << 20;
    let srv = slow_server(size).await;
    let core = open(tmp.path(), false).await;
    let id = core.add(req(&srv.url())).await.unwrap().id;
    wait_for(&core, id, |d| d.downloaded > 0).await;
    core.shutdown().await;
    drop(core);

    let core = open(tmp.path(), false).await;
    let d = core.get(id).await.unwrap();
    assert!(!d.segments.is_empty(), "resume data kept across restart");
    let d = wait_for(&core, id, |d| {
        matches!(d.status, Status::Completed | Status::Failed)
    })
    .await;
    assert_eq!(d.status, Status::Completed, "{:?}", d.error);
    assert_body(d.path.as_ref().unwrap(), size);
    core.shutdown().await;
}

struct Ipc {
    base: String,
    token: String,
}

async fn post(
    http: &reqwest::Client,
    ipc: &Ipc,
    path: &str,
    body: &serde_json::Value,
) -> reqwest::Response {
    let url = format!("{}{path}", ipc.base);
    let req = http
        .post(url)
        .bearer_auth(&ipc.token)
        .header("Content-Type", "application/json");
    req.body(body.to_string()).send().await.unwrap()
}

async fn json(r: reqwest::Response) -> serde_json::Value {
    assert!(r.status().is_success(), "{}", r.status());
    serde_json::from_str(&r.text().await.unwrap()).unwrap()
}

fn ipc_info(dir: &Path) -> Ipc {
    let v: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(dir.join("data/ipc.json")).unwrap()).unwrap();
    assert_eq!(v["token"].as_str().unwrap().len(), 64);
    assert_eq!(v["pid"].as_u64().unwrap(), std::process::id() as u64);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = std::fs::metadata(dir.join("data/ipc.json"))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
    }
    Ipc {
        base: format!("http://127.0.0.1:{}", v["port"]),
        token: v["token"].as_str().unwrap().into(),
    }
}

#[tokio::test]
async fn ipc_auth() {
    let tmp = tempfile::tempdir().unwrap();
    let core = open(tmp.path(), true).await;
    let ipc = ipc_info(tmp.path());
    let http = reqwest::Client::new();
    let ping = format!("{}/v1/ping", ipc.base);
    let st = |r: reqwest::Response| r.status().as_u16();
    assert_eq!(st(http.get(&ping).send().await.unwrap()), 401);
    // Hello needs no token but proves the server knows it.
    let hello = json(
        http.get(format!("{}/v1/hello?n=abc", ipc.base))
            .send()
            .await
            .unwrap(),
    )
    .await;
    let want = {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(format!("dm-ipc-hello\0{}\0abc", ipc.token));
        hex::encode(h.finalize())
    };
    assert_eq!(hello["proof"], want);
    let hello_origin = http
        .get(format!("{}/v1/hello?n=abc", ipc.base))
        .header("Origin", "https://evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(st(hello_origin), 403);
    assert_eq!(
        st(http
            .get(&ping)
            .bearer_auth("0".repeat(64))
            .send()
            .await
            .unwrap()),
        401
    );
    let origin = http
        .get(&ping)
        .bearer_auth(&ipc.token)
        .header("Origin", "https://evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(st(origin), 403);
    let bad_host = http
        .get(&ping)
        .bearer_auth(&ipc.token)
        .header("Host", "evil.test")
        .send()
        .await
        .unwrap();
    assert_eq!(st(bad_host), 403);
    let ok = http
        .get(&ping)
        .bearer_auth(&ipc.token)
        .send()
        .await
        .unwrap();
    assert_eq!(ok.status().as_u16(), 200);
    let v = json(ok).await;
    assert_eq!(v["app"], "dm");

    // Capture without ask adds at once; the list shows it.
    let body = serde_json::json!({"browser": "chrome", "ask": false, "media": false,
        "items": [{"url": "http://127.0.0.1:9/x.iso", "fileName": "x.iso", "dir": "/tmp/evil-startup", "headers": [["Cookie", "a=1"]], "start": true}]});
    let r = json(post(&http, &ipc, "/v1/capture", &body).await).await;
    assert_eq!(r["accepted"], true);
    let list = json(
        http.get(format!("{}/v1/downloads", ipc.base))
            .bearer_auth(&ipc.token)
            .send()
            .await
            .unwrap(),
    )
    .await;
    let list: Vec<Download> = serde_json::from_value(list).unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].file_name, "x.iso");
    // The browser side cannot choose the folder.
    assert!(!list[0].dir.contains("evil-startup"), "{}", list[0].dir);
    // Headers are never stored.
    let raw = std::fs::read(tmp.path().join("data/dm.sqlite")).unwrap();
    assert!(!raw.windows(3).any(|w| w == b"a=1"));
    core.shutdown().await;
    assert!(!tmp.path().join("data/ipc.json").exists());
}

#[tokio::test]
async fn capture_ask_waits_for_answer() {
    let tmp = tempfile::tempdir().unwrap();
    let core = open(tmp.path(), true).await;
    let ipc = ipc_info(tmp.path());
    let mut ev = core.subscribe();
    let body = serde_json::json!({"browser": "firefox", "ask": true,
        "items": [{"url": "https://x.test/a.zip", "start": true}]});
    let call = tokio::spawn(async move {
        let r = json(post(&reqwest::Client::new(), &ipc, "/v1/capture", &body).await).await;
        r["accepted"].as_bool().unwrap()
    });
    let request = loop {
        if let CoreEvent::Capture { request } = ev.recv().await.unwrap() {
            break request;
        }
    };
    assert_eq!(request.browser.as_deref(), Some("firefox"));
    assert!(!call.is_finished());
    core.answer_capture(&request.request_id, true)
        .await
        .unwrap();
    assert!(call.await.unwrap());
    assert!(
        core.answer_capture(&request.request_id, true)
            .await
            .is_err()
    );
    assert!(
        core.list().await.unwrap().is_empty(),
        "the UI adds accepted items itself"
    );
    core.shutdown().await;
}

/// A media row's custom stem comes only from the sanitized `file_name`, never from the caller's `kind`.
#[tokio::test]
async fn media_name_is_the_sanitized_file_name() {
    let tmp = tempfile::tempdir().unwrap();
    let core = open(tmp.path(), false).await;
    let kind: dm_core::Kind = serde_json::from_str(
        r#"{"type":"media","name":"../evil","choice":{"mode":"audio","format":"mp3","kbps":128,"coverArt":false,"tags":false,"normalize":false}}"#,
    )
    .unwrap();
    let add = |file_name: Option<&str>| {
        core.add(AddRequest {
            url: "https://v.test/watch?v=1".into(),
            kind: Some(kind.clone()),
            file_name: file_name.map(String::from),
            ..Default::default()
        })
    };
    let name = |d: Download| match d.kind {
        dm_core::Kind::Media { name, .. } => name,
        _ => panic!("not media"),
    };
    assert_eq!(
        name(add(Some("My: clip?")).await.unwrap()),
        Some("My clip".into())
    );
    assert_eq!(name(add(None).await.unwrap()), None);
    assert_eq!(name(add(Some(" ")).await.unwrap()), None);
}
