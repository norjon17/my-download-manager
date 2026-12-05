# Third-party programs shipped with Download Manager

The app bundles these programs unmodified, next to its own executable. They run as separate
processes. Their licence texts are in the `licenses/` folder of the installed app (macOS:
`Download Manager.app/Contents/Resources/licenses/`). Pinned versions and SHA-256 hashes are in
`scripts/fetch-tools.mjs`. **Settings → Video → Components** can install newer verified versions
into the app's data folder; those come from the same publishers under the same licences.

| Program | Version | Licence | Source |
|---|---|---|---|
| yt-dlp (standalone build) | 2026.11.23 | Unlicense (public domain). The PyInstaller build also contains Python and other components, listed with their licences in `yt-dlp-THIRD_PARTY_LICENSES.txt` | https://github.com/yt-dlp/yt-dlp/tree/2026.11.23 |
| FFmpeg (`ffmpeg`, `ffprobe`), Windows and Linux | n9.1-7-gb19b76de55, BtbN "lgpl" static build, release `autobuild-2026-11-30-12-45` | LGPL-3.0-or-later (built with `--enable-version3`; no GPL or non-free parts) | FFmpeg: https://github.com/FFmpeg/FFmpeg/commit/b19b76de55 · build scripts and bundled libraries: https://github.com/FFmpeg-Builds/FFmpeg-Builds |
| FFmpeg (`ffmpeg`, `ffprobe`), macOS | 9.1, built by `scripts/fetch-tools.mjs` | LGPL-2.1-or-later (no `--enable-gpl` / `--enable-nonfree`) | https://ffmpeg.org/releases/ffmpeg-9.1.tar.xz |
| LAME (linked into the macOS FFmpeg) | 4.0 | LGPL-2.0-or-later | https://downloads.sourceforge.net/project/lame/lame/4.0/lame-4.0.tar.gz |
| Opus (linked into the macOS FFmpeg) | 1.6.1 | BSD-3-Clause | https://downloads.xiph.org/releases/opus/opus-1.6.1.tar.gz |
| Deno | 2.9.8 | MIT | https://github.com/denoland/deno/tree/v2.9.8 |

The macOS FFmpeg build can be reproduced from the sources above with
`node scripts/fetch-tools.mjs --target aarch64-apple-darwin` (or `x86_64-apple-darwin`); the
exact `configure` line is printed by `ffmpeg -version`.
