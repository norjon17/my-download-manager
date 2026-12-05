//! `run`: probe, spawn workers, report progress, checkpoint safely.

use std::fs::{File, OpenOptions};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use futures_util::StreamExt;
use reqwest::{Client, Response};
use tokio::sync::mpsc::UnboundedSender;
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

use crate::http::{self, Fail};
use crate::planner::Plan;
use crate::{Error, Event, Finished, Hosts, Job, Limiter, Resume};

const MIN_SPLIT: u64 = 1 << 20;
/// Received bytes are coalesced into positioned writes of this size.
const BUF: usize = 256 * 1024;
/// Consecutive failed attempts (no bytes received) before a worker gives up.
const MAX_FAILS: u32 = 6;
const TICK: Duration = Duration::from_millis(250);
const CHECKPOINT_EVERY: Duration = Duration::from_secs(2);

struct Shared {
    job: Job,
    host: String,
    hosts: Hosts,
    size: Option<u64>,
    resumable: bool,
    /// If-Range value: strong ETag, else Last-Modified.
    validator: Option<String>,
    file: Arc<File>,
    limiters: Vec<Arc<Limiter>>,
    events: UnboundedSender<Event>,
    stop: CancellationToken,
    st: Mutex<State>,
}

struct State {
    plan: Plan,
    /// Workers still running; only changed together with `plan` (see `shed`).
    active: u32,
}

impl Shared {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.st.lock().unwrap()
    }
    fn emit(&self, e: Event) {
        let _ = self.events.send(e);
    }
}

pub async fn run(
    job: Job,
    resume: Option<Resume>,
    limiters: Vec<Arc<Limiter>>,
    hosts: Hosts,
    events: UnboundedSender<Event>,
    cancel: CancellationToken,
) -> Result<Finished, Error> {
    let host = url::Url::parse(&job.url)
        .ok()
        .and_then(|u| u.host_str().map(str::to_owned))
        .unwrap_or_default();
    let want = job
        .connections
        .clamp(1, 32)
        .min(hosts.cap(&host).unwrap_or(32))
        .max(1);
    let stop = cancel.child_token();

    // Resume only when the part file still holds what the state says.
    let part_len = std::fs::metadata(&job.part_path).map(|m| m.len()).ok();
    let resume =
        resume.filter(|r| !r.segments.is_empty() && r.size.is_some() && part_len == r.size);
    let (meta, plan, file, first, resumable) = match resume {
        Some(r) => {
            let file = OpenOptions::new()
                .write(true)
                .open(&job.part_path)
                .map_err(io_err)?;
            (
                r.clone(),
                Plan::resume(&r.segments, MIN_SPLIT),
                file,
                None,
                true,
            )
        }
        None => {
            let client = http::client()?;
            let resp = first_response(&client, &job, &events, &stop).await?;
            let (probe, etag, last_modified) = http::describe(&resp);
            if http::is_web_page(&probe) {
                return Err(Error::GotWebPage);
            }
            let _ = events.send(Event::Probed(probe.clone()));
            let file = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&job.part_path)
                .map_err(io_err)?;
            let plan = match probe.size {
                Some(size) if probe.resumable => {
                    // shortcut: Windows files are not marked sparse, so set_len may zero-fill; add FSCTL_SET_SPARSE via windows-sys if large files stall.
                    file.set_len(size).map_err(io_err)?;
                    Plan::new(size, want as u64, MIN_SPLIT)
                }
                size => Plan::single(size),
            };
            let meta = Resume {
                url: probe.final_url.clone(),
                size: probe.size,
                etag,
                last_modified,
                segments: vec![],
            };
            (meta, plan, file, Some((client, resp)), probe.resumable)
        }
    };
    let validator = meta
        .etag
        .clone()
        .filter(|e| !e.starts_with("W/"))
        .or(meta.last_modified.clone());
    let workers = if resumable { want } else { 1 };
    let sh = Arc::new(Shared {
        job,
        host,
        hosts,
        size: meta.size,
        resumable,
        validator,
        file: Arc::new(file),
        limiters,
        events,
        stop: stop.clone(),
        st: Mutex::new(State {
            plan,
            active: workers,
        }),
    });

    let mut set = JoinSet::new();
    let mut first = first.map(|(c, r)| {
        sh.lock().plan.segs[0].busy = true;
        (c, (0, r))
    });
    for _ in 0..workers {
        let (client, assigned) = match first.take() {
            Some((c, a)) => (c, Some(a)),
            None => (http::client()?, None),
        };
        set.spawn(worker(sh.clone(), client, assigned));
    }

    let mut tick = tokio::time::interval(TICK);
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    let (mut last_ck, mut last_t, mut last_done, mut speed) = (
        Instant::now(),
        Instant::now(),
        sh.lock().plan.done(),
        None::<f64>,
    );
    let mut err = None;
    loop {
        tokio::select! {
            j = set.join_next() => match j {
                None => break,
                Some(Ok(Ok(()))) => {}
                Some(r) => {
                    let e = r.unwrap_or_else(|je| Err(Error::Other(je.to_string()))).unwrap_err();
                    if err.is_none() && !matches!(e, Error::Cancelled) {
                        err = Some(e);
                    }
                    stop.cancel();
                }
            },
            _ = tick.tick() => {
                let (done, active, segments) = { let s = sh.lock(); (s.plan.done(), s.active, s.plan.segments()) };
                // Smoothed speed: EMA with a ~2.5 s time constant.
                let dt = last_t.elapsed().as_secs_f64().max(1e-3);
                let inst = done.saturating_sub(last_done) as f64 / dt;
                let a = (dt / 2.5).min(1.0);
                let v = speed.map_or(inst, |s| s + a * (inst - s));
                speed = Some(v);
                (last_t, last_done) = (Instant::now(), done);
                sh.emit(Event::Progress { downloaded: done, total: sh.size, speed: v as u64, active_connections: active, segments });
                if last_ck.elapsed() >= CHECKPOINT_EVERY {
                    last_ck = Instant::now();
                    if let Err(e) = checkpoint(&sh, &meta).await {
                        err.get_or_insert(e);
                        stop.cancel();
                    }
                }
            }
        }
    }

    // Workers have flushed what they had; make it durable and say so.
    let resume = checkpoint(&sh, &meta).await?;
    if cancel.is_cancelled() {
        return Err(Error::Cancelled);
    }
    if let Some(e) = err {
        return Err(e);
    }
    let st = sh.lock();
    if !st.plan.complete() {
        return Err(Error::Other("download stopped before the end".into()));
    }
    let size = st.plan.done();
    Ok(Finished {
        size,
        resume: Resume {
            size: Some(size),
            segments: st.plan.segments(),
            ..resume
        },
    })
}

/// The probe: `GET Range: bytes=0-`, retried like any data request. Its body is segment 0.
async fn first_response(
    client: &Client,
    job: &Job,
    events: &UnboundedSender<Event>,
    stop: &CancellationToken,
) -> Result<Response, Error> {
    let mut fails = 0;
    loop {
        let get = http::get(
            client,
            &job.url,
            &job.headers,
            Some((0, u64::MAX)),
            None,
            None,
        );
        let f = tokio::select! {
            r = get => match r {
                Ok(r) => return Ok(r),
                Err(f) => f,
            },
            _ = stop.cancelled() => return Err(Error::Cancelled),
        };
        fails += 1;
        backoff(fails, f, events, stop).await?;
    }
}

/// Sleep before retry `fails`, or return the error when it is not worth retrying.
async fn backoff(
    fails: u32,
    f: Fail,
    events: &UnboundedSender<Event>,
    stop: &CancellationToken,
) -> Result<(), Error> {
    if !f.err.is_transient() || fails >= MAX_FAILS {
        return Err(f.err);
    }
    // 0.5 s doubling, capped at 30 s, with jitter in [50%, 100%]; Retry-After wins.
    let base = (0.5 * 2f64.powi(fails as i32 - 1)).min(30.0) * (0.5 + rand::random::<f64>() * 0.5);
    let delay = f.retry_after.unwrap_or(Duration::from_secs_f64(base));
    let _ = events.send(Event::Retrying {
        attempt: fails,
        delay_ms: delay.as_millis() as u64,
        reason: f.err.to_string(),
    });
    tokio::select! {
        _ = tokio::time::sleep(delay) => Ok(()),
        _ = stop.cancelled() => Err(Error::Cancelled),
    }
}

/// fsync, then emit the state that is now on disk.
async fn checkpoint(sh: &Shared, meta: &Resume) -> Result<Resume, Error> {
    let segments = if sh.resumable {
        sh.lock().plan.segments()
    } else {
        vec![]
    };
    let f = sh.file.clone();
    tokio::task::spawn_blocking(move || f.sync_data())
        .await
        .map_err(|e| Error::Other(e.to_string()))?
        .map_err(io_err)?;
    let r = Resume {
        segments,
        ..meta.clone()
    };
    sh.emit(Event::Checkpoint(r.clone()));
    Ok(r)
}

/// One connection: take segments until none are left.
async fn worker(
    sh: Arc<Shared>,
    client: Client,
    mut assigned: Option<(usize, Response)>,
) -> Result<(), Error> {
    let mut buf = Vec::with_capacity(BUF);
    loop {
        let (i, resp) = match assigned.take() {
            Some((i, r)) => (i, Some(r)),
            None => {
                let mut st = sh.lock();
                match st.plan.take() {
                    Some(i) => (i, None),
                    None => {
                        st.active -= 1;
                        return Ok(());
                    }
                }
            }
        };
        let r = segment(&sh, &client, i, resp, &mut buf).await;
        let mut st = sh.lock();
        match r {
            Ok(true) => return Ok(()), // shed: already released and uncounted
            Ok(false) => st.plan.release(i),
            Err(e) => {
                st.plan.release(i);
                st.active -= 1;
                return Err(e);
            }
        }
    }
}

/// Fetch segment `i` to its (possibly shrinking) end, retrying. `Ok(true)` = this connection was
/// refused while others work, so it gave its segment back and the host cap was lowered.
async fn segment(
    sh: &Shared,
    client: &Client,
    i: usize,
    mut resp: Option<Response>,
    buf: &mut Vec<u8>,
) -> Result<bool, Error> {
    let mut fails = 0;
    loop {
        let (off, end, before) = {
            let st = sh.lock();
            let s = &st.plan.segs[i];
            (s.start + s.done, s.end, s.done)
        };
        if off >= end {
            return Ok(false);
        }
        let r = match resp.take() {
            Some(r) => Ok(r),
            None => {
                let (range, size) = if sh.resumable {
                    (Some((off, end)), sh.size)
                } else {
                    (None, None)
                };
                let get = http::get(
                    client,
                    &sh.job.url,
                    &sh.job.headers,
                    range,
                    sh.validator.as_deref(),
                    size,
                );
                tokio::select! {
                    r = get => r,
                    _ = sh.stop.cancelled() => return Err(Error::Cancelled),
                }
            }
        };
        let f = match r {
            Ok(r) => match pump(sh, i, r, buf).await {
                Ok(()) => return Ok(false),
                Err(f) => f,
            },
            Err(f) => f,
        };
        if sh.stop.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let progressed = sh.lock().plan.segs[i].done > before;
        if progressed {
            fails = 0;
        } else if f.throttle && shed(sh, i) {
            return Ok(true);
        }
        fails += 1;
        backoff(fails, f, &sh.events, &sh.stop).await?;
        if !sh.resumable {
            sh.lock().plan.restart(i);
        }
    }
}

/// Give segment `i` back and lower the host's connection cap, unless this is the last worker.
fn shed(sh: &Shared, i: usize) -> bool {
    let mut st = sh.lock();
    if st.active <= 1 {
        return false;
    }
    st.plan.release(i);
    st.active -= 1;
    let mut caps = sh.hosts.0.lock().unwrap();
    let cap = caps.entry(sh.host.clone()).or_insert(st.active);
    *cap = (*cap).min(st.active);
    // shortcut: caps never expire or probe upward again; add a TTL when users hit stale caps.
    true
}

/// Stream a response into segment `i` until its end, EOF, error or stop. Always flushes what it got.
async fn pump(sh: &Shared, i: usize, resp: Response, buf: &mut Vec<u8>) -> Result<(), Fail> {
    let mut body = resp.bytes_stream();
    let r = loop {
        let next = tokio::select! {
            n = body.next() => n,
            _ = sh.stop.cancelled() => break Err(Error::Cancelled.into()),
        };
        let chunk = match next {
            None if sh.size.is_none() => {
                flush(sh, i, buf).await?;
                sh.lock().plan.eof(i);
                break Ok(());
            }
            None => break Err(Error::Network("connection closed early".into()).into()),
            Some(Err(e)) => break Err(http::net(e).into()),
            Some(Ok(c)) => c,
        };
        if !throttle(sh, chunk.len()).await {
            break Err(Error::Cancelled.into());
        }
        let (n, left) = {
            let mut st = sh.lock();
            let n = st.plan.reserve(i, chunk.len() as u64) as usize;
            let s = &st.plan.segs[i];
            (n, s.end - s.start - s.pos)
        };
        buf.extend_from_slice(&chunk[..n]);
        if left == 0 {
            break Ok(());
        }
        if buf.len() >= BUF {
            flush(sh, i, buf).await?;
        }
    };
    flush(sh, i, buf).await?;
    r
}

/// Wait on every limiter; false if stopped meanwhile.
async fn throttle(sh: &Shared, n: usize) -> bool {
    for l in &sh.limiters {
        tokio::select! {
            _ = l.acquire(n) => {}
            _ = sh.stop.cancelled() => return false,
        }
    }
    true
}

/// Write the buffered bytes of segment `i` at their final offset, then count them as done.
async fn flush(sh: &Shared, i: usize, buf: &mut Vec<u8>) -> Result<(), Error> {
    if buf.is_empty() {
        return Ok(());
    }
    let off = {
        let st = sh.lock();
        st.plan.segs[i].start + st.plan.segs[i].done
    };
    let (f, data) = (sh.file.clone(), std::mem::take(buf));
    let (data, r) = tokio::task::spawn_blocking(move || {
        let r = write_at(&f, &data, off);
        (data, r)
    })
    .await
    .map_err(|e| Error::Other(e.to_string()))?;
    r.map_err(io_err)?;
    sh.lock().plan.commit(i, data.len() as u64);
    *buf = data;
    buf.clear();
    Ok(())
}

#[cfg(unix)]
fn write_at(f: &File, buf: &[u8], off: u64) -> std::io::Result<()> {
    std::os::unix::fs::FileExt::write_all_at(f, buf, off)
}

#[cfg(windows)]
fn write_at(f: &File, mut buf: &[u8], mut off: u64) -> std::io::Result<()> {
    while !buf.is_empty() {
        let n = std::os::windows::fs::FileExt::seek_write(f, buf, off)?;
        if n == 0 {
            return Err(std::io::ErrorKind::WriteZero.into());
        }
        buf = &buf[n..];
        off += n as u64;
    }
    Ok(())
}

pub fn io_err(e: std::io::Error) -> Error {
    if e.kind() == std::io::ErrorKind::StorageFull {
        Error::DiskFull
    } else {
        Error::Io(e)
    }
}
