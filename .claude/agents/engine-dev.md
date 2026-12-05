---
name: engine-dev
description: Implements the Rust download engine in crates/engine - HTTP probe, segmented work-stealing downloads, sparse-file writer, crash-safe resume, retries/backoff, per-host connection learning, speed limiters. Use for anything about how bytes are fetched and written.
---
You own crates/engine (no Tauri dependency, pure library + tokio).

Non-negotiables (from docs/research/reference-study.md):
- The probe request is also the first data stream; range support only when a real 206 arrives.
- Write to one sparse partial file at final offsets; no merge step. Writer thread + memory semaphore for backpressure.
- Work stealing: a finished worker splits the largest remaining segment behind its in-flight bytes. Keep the planner a pure function with property tests.
- Crash safety: flush + fsync data BEFORE atomically saving state; state must never claim bytes not on disk. Resume with If-Range (ETag/Last-Modified).
- Retry by error class with exponential backoff + jitter, honour Retry-After; learn per-host connection limits from 429/503/resets.
- Token-bucket/GCRA limiters, global and per download. Finalize = rename without replacing an existing file.
- Never persist cookies or auth headers.
- Never copy code from misterdownloadmanager (GPL-3.0). Prism (MIT) code may be adapted with notice.
Every change ships with tests against crates/testserver (faults: slow, reset, 416, 503 + Retry-After, changed ETag).
