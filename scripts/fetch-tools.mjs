// Puts the pinned yt-dlp, ffmpeg, ffprobe and deno for the target into
// app/src-tauri/binaries/<name>-<triple>[.exe], the names Tauri's externalBin expects, so they ship
// next to the app binary and are signed with it. Runs in beforeDev/BuildCommand after build-sidecar.mjs.
// Every download is checked against the SHA-256 below and cached in target/tools-cache/.
// ffmpeg is the LGPL build: BtbN on Windows/Linux; on macOS (no LGPL build is published) it is
// compiled here from the pinned FFmpeg, LAME and Opus sources (Xcode command-line tools; ~5 min per
// arch, once, then cached).
// Target: TAURI_ENV_TARGET_TRIPLE, else --target <t>, else host (as build-sidecar.mjs).
// --placeholder: write empty files only (CI lint jobs: tauri-build just needs the files to exist).
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { chmodSync, closeSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync, renameSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { availableParallelism, tmpdir } from 'node:os';
import { basename, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const argv = process.argv.slice(2);
const argTarget = argv.includes('--target') ? argv[argv.indexOf('--target') + 1] : undefined;
const host = /^host: (.+)$/m.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1].trim();
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || argTarget || host;
const exe = triple.includes('windows') ? '.exe' : '';
const outDir = join(root, 'app', 'src-tauri', 'binaries');
const cache = join(root, 'target', 'tools-cache');
const NAMES = ['yt-dlp', 'ffmpeg', 'ffprobe', 'deno'];
const out = (name) => join(outDir, `${name}-${triple}${exe}`);

// Versions: keep in step with the *_VERSION constants in crates/media/src/tools.rs (checked below).
const YT_DLP = '2026.11.23';
const FFMPEG = '9.1';
const DENO = '2.9.8';
const BTBN = 'https://github.com/FFmpeg-Builds/FFmpeg-Builds/releases/download/autobuild-2026-11-30-12-45/ffmpeg-n9.1-7-gb19b76de55-';
const ytdlp = (asset, sha) => ({ url: `https://github.com/yt-dlp/yt-dlp/releases/download/${YT_DLP}/${asset}`, sha });
const deno = (t, sha) => ({ url: `https://github.com/denoland/deno/releases/download/v${DENO}/deno-${t}.zip`, sha, member: `deno${t.includes('windows') ? '.exe' : ''}` });
const btbn = (plat, ext, sha) => ['ffmpeg', 'ffprobe'].map((n) => ({
  url: `${BTBN}${plat}-lgpl-${FFMPEG}.${ext}`, sha,
  member: `ffmpeg-n9.1-7-gb19b76de55-${plat}-lgpl-${FFMPEG}/bin/${n}${ext === 'zip' ? '.exe' : ''}`,
}));

// The one table of pinned files. Hashes were computed from the downloaded assets and match the
// publishers' own checksum files (yt-dlp SHA2-256SUMS, BtbN checksums.sha256, deno *.sha256sum).
const TOOLS = {
  'x86_64-pc-windows-msvc': [
    ytdlp('yt-dlp.exe', '622ed48023cac1daa52a3bf3a6ac38f03514de214b5f0fa069389fd0f6d17e5c'),
    ...btbn('win64', 'zip', 'b6542fbb6d391bab3c52f77210e2403b3804b90241c3099f8497d8f4ca772536'),
    deno('x86_64-pc-windows-msvc', 'cba84b26e0df5ae7f74fc66b86a95b866872a86292ebd84fa1e959927edd93bf'),
  ],
  'aarch64-pc-windows-msvc': [
    ytdlp('yt-dlp_arm64.exe', '9bb324203d02970b70dab6c9f6a48bd5ff185db7859d562cdacd1dc655ccb72a'),
    ...btbn('winarm64', 'zip', '9567d114632dff266a5a28af73f2a75aed3f363543f40c67b3286c37c436deb3'),
    deno('aarch64-pc-windows-msvc', 'b413b92b735b50c198e8fe3b85af1aa50e29d5f72e229aab701d132286e14cef'),
  ],
  'x86_64-unknown-linux-gnu': [
    ytdlp('yt-dlp_linux', '249ddb058234276bc449b9cd9492aad9f133bda5923c61a9e39983ae114ef17d'),
    ...btbn('linux64', 'tar.xz', 'bf268ec74d429d326b1aabcce78012d463f383ada0a2d1c438f9343a753cb1d6'),
    deno('x86_64-unknown-linux-gnu', 'e890975bc2549807bbcc0b584ffafda72cc7c93349dd99c80483dd784f6c4609'),
  ],
  'aarch64-unknown-linux-gnu': [
    ytdlp('yt-dlp_linux_aarch64', 'fb847a2e4a9ddc8cf5fcfb4bb7f42ba8969ecf72068def0278074f9d300bd13c'),
    ...btbn('linuxarm64', 'tar.xz', '73e935cda863b75a3b6d7ff9e4ce69c6a07620de345f6bca4d4a1052ae011f34'),
    deno('aarch64-unknown-linux-gnu', 'd49596c20b9788cf8f5d8ddf644103d4bde56ed239753f0bdb92ba9361d51905'),
  ],
  // ffmpeg/ffprobe: built from SOURCES below. yt-dlp_macos is universal2.
  'aarch64-apple-darwin': [
    ytdlp('yt-dlp_macos', '57654854886d0398a798895aadf5173e2749fbb5e249b9f3728022ab376e11fb'),
    { build: 'arm64' }, { build: 'arm64' },
    deno('aarch64-apple-darwin', '9f0bf660393da2eaff044cdc7444cb08c73f235849b61d224d825a194ce7c98e'),
  ],
  'x86_64-apple-darwin': [
    ytdlp('yt-dlp_macos', '57654854886d0398a798895aadf5173e2749fbb5e249b9f3728022ab376e11fb'),
    { build: 'x86_64' }, { build: 'x86_64' },
    deno('x86_64-apple-darwin', '4b2f5edd2639b7470f034238b321d7002d8dfb4726d8558f52c17afac370eb2c'),
  ],
};
// macOS ffmpeg sources. Hashes match Homebrew's formulae; Opus also matches xiph's SHA256SUMS.txt,
// LAME SourceForge's MD5.
const SOURCES = {
  ffmpeg: { url: `https://ffmpeg.org/releases/ffmpeg-${FFMPEG}.tar.xz`, sha: '1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433' },
  lame: { url: 'https://downloads.sourceforge.net/project/lame/lame/4.0/lame-4.0.tar.gz', sha: '3df5124d5ad3a98312ffd7ba6a9b36230e4f8a3e66d3ce0f425e336c32d216eb' },
  opus: { url: 'https://downloads.xiph.org/releases/opus/opus-1.6.1.tar.gz', sha: '6ffcb593207be92584df15b32466ed64bbec99109f007c82205f0194572411a1' },
};

const rs = readFileSync(join(root, 'crates', 'media', 'src', 'tools.rs'), 'utf8');
for (const [k, v] of [['YT_DLP_VERSION', YT_DLP], ['FFMPEG_VERSION', FFMPEG], ['DENO_VERSION', DENO]]) {
  if (!rs.includes(`const ${k}: &str = "${v}";`)) throw new Error(`tools.rs ${k} is not "${v}": update both together`);
}

const sha256 = (file) => createHash('sha256').update(readFileSync(file)).digest('hex');

/** Downloads `url` into the cache once; every use re-checks the hash. */
async function fetchVerified({ url, sha }) {
  const file = join(cache, `${sha.slice(0, 12)}-${basename(url)}`);
  if (existsSync(file) && sha256(file) === sha) return file;
  console.log(`tools: downloading ${url}`);
  const res = await fetch(url);
  if (!res.ok) throw new Error(`${url}: HTTP ${res.status}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  const got = createHash('sha256').update(bytes).digest('hex');
  if (got !== sha) throw new Error(`${url} failed its SHA-256 check (got ${got})`);
  writeFileSync(`${file}.part`, bytes);
  renameSync(`${file}.part`, file);
  return file;
}

/** One member of a zip / tar.xz, streamed to `dest`. */
function extract(archive, member, dest) {
  const fd = openSync(dest, 'w');
  try {
    // GNU tar (Linux) can't read zips; Windows' own bsdtar can (Git's tar on PATH can't).
    const [cmd, args] = archive.endsWith('.zip') && process.platform === 'linux'
      ? ['unzip', ['-p', archive, member]]
      : [process.platform === 'win32' ? join(process.env.SystemRoot ?? 'C:\\Windows', 'System32', 'tar.exe') : 'tar', ['-xOf', archive, member]];
    execFileSync(cmd, args, { stdio: ['ignore', fd, 'inherit'] });
  } finally {
    closeSync(fd);
  }
  if (statSync(dest).size === 0) throw new Error(`${member} not found in ${archive}`);
}

/** LGPL ffmpeg + ffprobe for macOS `arch` (arm64 | x86_64), with libmp3lame and libopus linked in. */
async function buildMacFfmpeg(arch) {
  const done = join(cache, `ffmpeg-${FFMPEG}-lgpl-macos-${arch}`);
  const bins = ['ffmpeg', 'ffprobe'].map((n) => join(done, n));
  if (bins.every(existsSync)) return bins;
  const work = mkdtempSync(join(tmpdir(), 'dm-ffmpeg-')); // autotools can't build in a path with spaces
  const prefix = join(work, 'prefix');
  // configure finds libopus only through pkg-config; this stand-in answers for the copy built here
  // and nothing else, so no library from the build machine (e.g. Homebrew's) gets linked in.
  const pc = join(work, 'pkg-config');
  writeFileSync(pc, `#!/bin/sh
case " $* " in *" --version "*|*" --atleast-pkgconfig-version "*) echo 0.29.2; exit 0;; esac
case " $* " in *" opus "*) ;; *) exit 1;; esac
case " $* " in *" --cflags "*) echo "-I${prefix}/include/opus";; *" --libs "*) echo "-L${prefix}/lib -lopus";; *--variable=includedir*) echo "${prefix}/include";; esac
`, { mode: 0o755 });
  const flags = `-arch ${arch} -mmacosx-version-min=12.0`;
  const env = { ...process.env, MACOSX_DEPLOYMENT_TARGET: '12.0', CC: 'clang', CFLAGS: `${flags} -O2`, LDFLAGS: flags, PKG_CONFIG: pc };
  const run = (cmd, args, cwd) => execFileSync(cmd, args, { cwd, env, stdio: 'inherit' });
  const jobs = String(availableParallelism());
  const src = {};
  for (const [name, s] of Object.entries(SOURCES)) {
    run('tar', ['-xf', await fetchVerified(s), '-C', work]);
    src[name] = join(work, basename(s.url).replace(/\.tar\.(gz|xz)$/, ''));
  }
  const cross = arch !== (process.arch === 'arm64' ? 'arm64' : 'x86_64');
  const lib = [...(cross ? [`--host=${arch === 'arm64' ? 'aarch64' : 'x86_64'}-apple-darwin`] : []), `--prefix=${prefix}`, '--enable-static', '--disable-shared'];
  run('./configure', [...lib, '--disable-frontend', '--disable-decoder'], src.lame);
  run('make', ['-j', jobs, 'install'], src.lame);
  run('./configure', [...lib, '--disable-doc', '--disable-extra-programs'], src.opus);
  run('make', ['-j', jobs, 'install'], src.opus);
  run('./configure', [
    `--prefix=${prefix}`, '--enable-cross-compile', '--target-os=darwin', `--arch=${arch === 'arm64' ? 'aarch64' : 'x86_64'}`,
    '--cc=clang', `--extra-cflags=${flags} -I${prefix}/include`, `--extra-ldflags=${flags} -L${prefix}/lib`, '--extra-libs=-liconv', `--pkg-config=${pc}`,
    // LGPL only: no --enable-gpl / --enable-nonfree. Only system frameworks are auto-detected.
    '--disable-autodetect', '--enable-audiotoolbox', '--enable-videotoolbox', '--enable-securetransport',
    '--enable-zlib', '--enable-bzlib', '--enable-iconv', '--enable-libmp3lame', '--enable-libopus',
    '--disable-ffplay', '--disable-doc', '--disable-debug',
    ...(arch === 'x86_64' ? ['--disable-x86asm'] : []), // no nasm on a stock Mac; audio work barely needs it
  ], src.ffmpeg);
  run('make', ['-j', jobs, 'install'], src.ffmpeg);
  mkdirSync(done, { recursive: true });
  for (const [i, n] of ['ffmpeg', 'ffprobe'].entries()) copyFileSync(join(prefix, 'bin', n), bins[i]);
  rmSync(work, { recursive: true, force: true });
  return bins;
}

/** Path of one tool for a single-arch `t`, from the cache. */
async function tool(t, i) {
  const entry = TOOLS[t]?.[i];
  if (!entry) throw new Error(`no bundled tools for ${t}`);
  if (entry.build) return (await buildMacFfmpeg(entry.build))[i - 1];
  const file = await fetchVerified(entry);
  if (!entry.member) return file;
  const dest = join(cache, `${entry.sha.slice(0, 12)}-${basename(entry.member)}`);
  if (!existsSync(dest)) {
    extract(file, entry.member, `${dest}.part`);
    renameSync(`${dest}.part`, dest);
  }
  return dest;
}

mkdirSync(outDir, { recursive: true });
mkdirSync(cache, { recursive: true });
for (const [i, name] of NAMES.entries()) {
  const dest = out(name);
  if (argv.includes('--placeholder')) {
    if (!existsSync(dest)) writeFileSync(dest, '');
    continue;
  }
  if (triple === 'universal-apple-darwin') {
    const parts = [await tool('aarch64-apple-darwin', i), await tool('x86_64-apple-darwin', i)];
    if (parts[0] === parts[1]) copyFileSync(parts[0], dest); // yt-dlp_macos: already universal2
    else execFileSync('lipo', ['-create', '-output', dest, ...parts], { stdio: 'inherit' });
  } else {
    const src = await tool(triple, i);
    if (!existsSync(dest) || statSync(dest).size !== statSync(src).size) copyFileSync(src, dest);
  }
  chmodSync(dest, 0o755);
  console.log(`tools: ${dest}`);
}
