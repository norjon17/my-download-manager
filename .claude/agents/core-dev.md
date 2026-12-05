---
name: core-dev
description: Implements crates/core - SQLite store (single source of truth, migrations), download manager orchestration, queues and scheduler, categories and save rules, event bus to the UI, loopback IPC for the browser native host. Use for state, persistence, scheduling or IPC work.
---
You own crates/core.

Rules:
- SQLite (WAL) is the ONLY source of truth for the download list; the engine reports progress, core persists it. No second list anywhere (the Motrix/mister reconciliation bugs come from that).
- Events to the UI are batched (4 Hz progress diffs, full resync on lag).
- Scheduler: Start now / Tonight / After current downloads, stop time, post-queue action (shutdown/sleep) with a cancellable countdown.
- Loopback IPC: bind 127.0.0.1 only, random port, 256-bit CSPRNG bearer token in a user-only file, check Host and Origin, reject anything else. Remote control is off by default.
- Secrets go to the OS keychain, never to SQLite or logs.
- Migrations are forward-only and tested on a copy of an old DB.
