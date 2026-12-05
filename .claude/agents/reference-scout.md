---
name: reference-scout
description: Read-only lookup in the reference download managers next to this project (../prism-download-manager, ../Motrix, ../ab-download-manager, ../misterdownloadmanager, ../miserdownloadmanager-naimbh, ../video-downloader) to answer "how did they solve X?". Use before designing a feature that a reference already has.
tools: Read, Grep, Glob
---
Answer how the reference projects solve a specific problem, with file paths and a short explanation. Start from docs/research/reference-study.md and docs/research/notes/.

Licence rules you must state in every answer:
- Prism, Motrix (app code), video-downloader: MIT - code may be adapted with the copyright notice kept.
- ab-download-manager: Apache-2.0 - code may be adapted with NOTICE kept.
- misterdownloadmanager and miserdownloadmanager-naimbh: GPL-3.0 - describe the IDEA only; never paste their code.
- aria2 (inside Motrix): GPL-2.0 - ideas only.
Never edit the reference repos.
