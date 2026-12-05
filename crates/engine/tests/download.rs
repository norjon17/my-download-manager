use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use dm_engine::{Error, Event, Finished, Hosts, Job, Limiter, Resume, probe, run};
use dm_testserver::{Opts, TestServer, byte_at};
use tokio_util::sync::CancellationToken;

const MIB: u64 = 1 << 20;

struct Run {
    url: String,
    part: PathBuf,
    conns: u32,
    resume: Option<Resume>,
    limiters: Vec<Arc<Limiter>>,
    hosts: Hosts,
    cancel_after: Option<Duration>,
}

impl Run {
    fn new(url: String, part: &Path, conns: u32) -> Run {
        Run {
            url,
            part: part.into(),
            conns,
            resume: None,
            limiters: vec![],
            hosts: Hosts::default(),
            cancel_after: None,
        }
    }
    async fn go(self) -> (Result<Finished, Error>, Vec<Event>) {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let cancel = CancellationToken::new();
        if let Some(d) = self.cancel_after {
            let c = cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(d).await;
                c.cancel();
            });
        }
        let job = Job {
            url: self.url,
            headers: vec![],
            part_path: self.part,
            connections: self.conns,
        };
        let r = run(job, self.resume, self.limiters, self.hosts, tx, cancel).await;
        let mut ev = vec![];
        while let Ok(e) = rx.try_recv() {
            ev.push(e);
        }
        (r, ev)
    }
}

fn opts(size: u64) -> Opts {
    Opts {
        size,
        ranges: true,
        etag: Some("\"v1\"".into()),
        ..Opts::default()
    }
}

fn assert_file(path: &Path, size: u64) {
    let data = std::fs::read(path).unwrap();
    assert_eq!(data.len() as u64, size);
    if let Some(i) = data
        .iter()
        .enumerate()
        .position(|(i, &b)| b != byte_at(i as u64))
    {
        panic!("byte {i} is wrong");
    }
}

fn last_checkpoint(ev: &[Event]) -> Resume {
    ev.iter()
        .rev()
        .find_map(|e| {
            if let Event::Checkpoint(r) = e {
                Some(r.clone())
            } else {
                None
            }
        })
        .expect("a checkpoint")
}

fn probed(ev: &[Event]) -> dm_engine::Probe {
    ev.iter()
        .find_map(|e| {
            if let Event::Probed(p) = e {
                Some(p.clone())
            } else {
                None
            }
        })
        .expect("probed")
}

#[tokio::test(flavor = "multi_thread")]
async fn eight_connections_integrity() {
    let size = 16 * MIB + 12345;
    let srv = TestServer::start(opts(size)).await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let (r, ev) = Run::new(srv.url(), &part, 8).go().await;
    let fin = r.unwrap();
    assert_eq!(fin.size, size);
    assert_file(&part, size);
    let p = probed(&ev);
    assert!(p.resumable);
    assert_eq!(
        (p.size, p.file_name.as_deref()),
        (Some(size), Some("file.bin"))
    );
    assert!(srv.requests() >= 8, "only {} requests", srv.requests());
    let ck = last_checkpoint(&ev);
    assert_eq!(ck.etag.as_deref(), Some("\"v1\""));
    assert_eq!(ck.segments.iter().map(|s| s.done).sum::<u64>(), size);
}

#[tokio::test(flavor = "multi_thread")]
async fn no_range_server_uses_one_connection() {
    let size = 3 * MIB + 7;
    let srv = TestServer::start(Opts {
        ranges: false,
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let (r, ev) = Run::new(srv.url(), &part, 8).go().await;
    assert_eq!(r.unwrap().size, size);
    assert_file(&part, size);
    assert!(!probed(&ev).resumable);
    assert_eq!(srv.requests(), 1);
    assert!(last_checkpoint(&ev).segments.is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn unknown_size_reads_to_eof() {
    let size = 2 * MIB + 3;
    let srv = TestServer::start(Opts {
        ranges: false,
        no_length: true,
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let (r, ev) = Run::new(srv.url(), &part, 4).go().await;
    assert_eq!(r.unwrap().size, size);
    assert_file(&part, size);
    assert_eq!(probed(&ev).size, None);
}

/// Start a throttled download, cancel it mid-way, return the checkpoint it left behind.
async fn cancelled_half(srv: &TestServer, part: &Path, size: u64) -> Resume {
    let mut run = Run::new(srv.url(), part, 4);
    run.cancel_after = Some(Duration::from_millis(400));
    let (r, ev) = run.go().await;
    assert!(matches!(r, Err(Error::Cancelled)), "{r:?}");
    assert!(
        matches!(ev.last(), Some(Event::Checkpoint(_))),
        "cancel must end with a checkpoint"
    );
    let ck = last_checkpoint(&ev);
    let done: u64 = ck.segments.iter().map(|s| s.done).sum();
    assert!(done > 0 && done < size, "done {done}");
    // The checkpoint never claims bytes that are not on disk.
    let data = std::fs::read(part).unwrap();
    for s in &ck.segments {
        for i in s.start..s.start + s.done {
            assert_eq!(data[i as usize], byte_at(i));
        }
    }
    ck
}

#[tokio::test(flavor = "multi_thread")]
async fn resume_after_cancel_gives_identical_file() {
    let size = 8 * MIB;
    let srv = TestServer::start(Opts {
        rate: Some(2 * MIB),
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let ck = cancelled_half(&srv, &part, size).await;
    let fast = TestServer::start(opts(size)).await;
    let mut run = Run::new(fast.url(), &part, 4);
    run.resume = Some(ck);
    let (r, ev) = run.go().await;
    assert_eq!(r.unwrap().size, size);
    assert_file(&part, size);
    assert!(
        !ev.iter().any(|e| matches!(e, Event::Probed(_))),
        "resume must not restart"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn changed_etag_is_file_changed() {
    let size = 8 * MIB;
    let srv = TestServer::start(Opts {
        rate: Some(2 * MIB),
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let ck = cancelled_half(&srv, &part, size).await;
    let changed = TestServer::start(Opts {
        etag: Some("\"v2\"".into()),
        ..opts(size)
    })
    .await;
    let mut run = Run::new(changed.url(), &part, 4);
    run.resume = Some(ck);
    let (r, _) = run.go().await;
    assert!(matches!(r, Err(Error::FileChanged)), "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn connection_reset_mid_body_recovers() {
    let size = 4 * MIB;
    let srv = TestServer::start(Opts {
        reset_after: Some(3 * MIB / 2),
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let (r, ev) = Run::new(srv.url(), &part, 2).go().await;
    assert_eq!(r.unwrap().size, size);
    assert_file(&part, size);
    assert!(ev.iter().any(|e| matches!(e, Event::Retrying { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn max_conns_learns_host_cap() {
    let size = 4 * MIB;
    let srv = TestServer::start(Opts {
        max_conns: Some(2),
        rate: Some(4 * MIB),
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let run = Run::new(srv.url(), &part, 8);
    let hosts = run.hosts.clone();
    let (r, _) = run.go().await;
    assert_eq!(r.unwrap().size, size);
    assert_file(&part, size);
    let cap = hosts.cap("127.0.0.1").expect("a learned cap");
    assert!((1..=2).contains(&cap), "cap {cap}");
}

#[tokio::test(flavor = "multi_thread")]
async fn limiter_roughly_holds_rate() {
    let size = 3 * MIB;
    let srv = TestServer::start(opts(size)).await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let mut run = Run::new(srv.url(), &part, 4);
    run.limiters = vec![
        Arc::new(Limiter::new(None)),
        Arc::new(Limiter::new(Some(2 * MIB))),
    ];
    let t = Instant::now();
    let (r, _) = run.go().await;
    let secs = t.elapsed().as_secs_f64();
    assert_eq!(r.unwrap().size, size);
    assert!((1.0..2.8).contains(&secs), "took {secs}s for ~1.5s");
}

#[tokio::test(flavor = "multi_thread")]
async fn probe_reads_content_disposition() {
    let srv = TestServer::start(Opts {
        content_disposition: Some(
            "attachment; filename=\"plain.pdf\"; filename*=UTF-8''r%C3%A9sum%C3%A9%3F.pdf".into(),
        ),
        ..opts(5000)
    })
    .await;
    let p = probe(&srv.url(), &[]).await.unwrap();
    assert_eq!(p.file_name.as_deref(), Some("résumé.pdf"));
    assert_eq!(p.size, Some(5000));
    assert!(p.resumable);
    assert_eq!(srv.requests(), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn html_instead_of_file_is_web_page() {
    let srv = TestServer::start(Opts {
        content_type: Some("text/html; charset=utf-8".into()),
        ..opts(5000)
    })
    .await;
    assert!(matches!(
        probe(&srv.url(), &[]).await,
        Err(Error::GotWebPage)
    ));
    let d = tempfile::tempdir().unwrap();
    let (r, _) = Run::new(srv.url(), &d.path().join("f.dmpart"), 2)
        .go()
        .await;
    assert!(matches!(r, Err(Error::GotWebPage)), "{r:?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn missing_file_is_not_retried() {
    let srv = TestServer::start(opts(10)).await;
    let d = tempfile::tempdir().unwrap();
    let (r, ev) = Run::new(format!("{}/nope", srv.base), &d.path().join("f.dmpart"), 2)
        .go()
        .await;
    assert!(matches!(r, Err(Error::Http(404))), "{r:?}");
    assert!(!ev.iter().any(|e| matches!(e, Event::Retrying { .. })));
}

#[tokio::test(flavor = "multi_thread")]
async fn idle_workers_steal_by_splitting() {
    let size = 8 * MIB;
    let srv = TestServer::start(Opts {
        rate: Some(4 * MIB),
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    std::fs::File::create(&part).unwrap().set_len(size).unwrap();
    let mut run = Run::new(srv.url(), &part, 4);
    let seg = dm_engine::Segment {
        start: 0,
        end: size,
        done: 0,
    };
    run.resume = Some(Resume {
        url: srv.url(),
        size: Some(size),
        etag: Some("\"v1\"".into()),
        segments: vec![seg],
        ..Resume::default()
    });
    let (r, _) = run.go().await;
    let fin = r.unwrap();
    assert_file(&part, size);
    assert!(fin.resume.segments.len() >= 4, "{:?}", fin.resume.segments);
}

/// One run that is interrupted after `at`: gracefully (cancel) or like a crash (the task is
/// dropped, so only checkpoints already sent survive). Returns the state a restart would load,
/// or `None` when the download finished first.
async fn interrupted(
    url: &str,
    part: &Path,
    prev: Option<Resume>,
    at: Duration,
    crash: bool,
) -> Option<Option<Resume>> {
    let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
    let cancel = CancellationToken::new();
    let job = Job {
        url: url.into(),
        headers: vec![],
        part_path: part.into(),
        connections: 4,
    };
    let mut task = tokio::spawn(run(
        job,
        prev.clone(),
        vec![],
        Hosts::default(),
        tx,
        cancel.clone(),
    ));
    let r = tokio::select! {
        r = &mut task => r.unwrap(),
        _ = tokio::time::sleep(at) => {
            if crash {
                task.abort();
                let _ = task.await;
                Err(Error::Cancelled)
            } else {
                cancel.cancel();
                task.await.unwrap()
            }
        }
    };
    let mut ck = None;
    while let Ok(e) = rx.try_recv() {
        if let Event::Checkpoint(c) = e {
            ck = Some(c);
        }
    }
    match r {
        Ok(_) => None,
        Err(Error::Cancelled) => {
            if !crash {
                assert!(ck.is_some(), "a cancel must leave a checkpoint");
            }
            let state = ck.or(prev);
            // Whatever a restart would load must already be on disk.
            if let Some(s) = &state {
                let data = std::fs::read(part).unwrap();
                for g in &s.segments {
                    if let Some(i) =
                        (g.start..g.start + g.done).find(|&i| data[i as usize] != byte_at(i))
                    {
                        panic!("checkpoint claims byte {i} but it is wrong on disk");
                    }
                }
            }
            Some(state)
        }
        Err(e) => panic!("unexpected error: {e:?}"),
    }
}

/// Interrupt at seeded random points, restart from the saved state each time, finish, compare.
async fn chaos(seed: u64, size: u64, rate: u64, crash_ratio: f64, window_ms: (u64, u64)) {
    use rand::{Rng, SeedableRng};
    let mut rng = rand::rngs::StdRng::seed_from_u64(seed);
    let srv = TestServer::start(Opts {
        rate: Some(rate),
        reset_after: Some(rng.random_range(MIB / 2..2 * MIB)),
        ..opts(size)
    })
    .await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let mut state = None;
    for _ in 0..rng.random_range(3..7) {
        let at = Duration::from_millis(rng.random_range(window_ms.0..window_ms.1));
        let crash = rng.random_bool(crash_ratio);
        match interrupted(&srv.url(), &part, state.clone(), at, crash).await {
            Some(s) => state = s,
            None => break, // finished before the interruption
        }
    }
    let mut run = Run::new(srv.url(), &part, 4);
    run.resume = state;
    let (r, _) = run.go().await;
    assert_eq!(r.unwrap().size, size, "seed {seed}");
    assert_file(&part, size);
}

#[tokio::test(flavor = "multi_thread")]
async fn random_cancels_then_resume_is_byte_identical() {
    for seed in 0..4 {
        chaos(seed, 4 * MIB, 3 * MIB, 0.0, (20, 300)).await;
    }
}

/// Crashes need runs past the 2 s periodic checkpoint, so this takes ~30 s.
#[tokio::test(flavor = "multi_thread")]
#[ignore = "slow: cargo test -p dm-engine -- --ignored"]
async fn random_crashes_then_resume_is_byte_identical() {
    for seed in 100..104 {
        chaos(seed, 12 * MIB, MIB, 0.7, (300, 3500)).await;
    }
}

/// Throughput budget on loopback. The floor is far below what a laptop does (~1 GB/s) so CI
/// runners don't flake; it catches pathological regressions (per-byte locking, tiny writes).
#[tokio::test(flavor = "multi_thread")]
async fn throughput_64_mib_eight_connections() {
    let size = 64 * MIB;
    let srv = TestServer::start(opts(size)).await;
    let d = tempfile::tempdir().unwrap();
    let part = d.path().join("f.dmpart");
    let t = Instant::now();
    let (r, _) = Run::new(srv.url(), &part, 8).go().await;
    let secs = t.elapsed().as_secs_f64();
    assert_eq!(r.unwrap().size, size);
    let mbps = size as f64 / secs / 1e6;
    eprintln!("64 MiB, 8 connections: {secs:.2} s = {mbps:.0} MB/s");
    assert!(mbps > 40.0, "only {mbps:.0} MB/s");
    assert_file(&part, size);
}
