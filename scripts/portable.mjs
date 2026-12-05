// After `tauri build`, collects this OS's installers into dist/ and makes the portable builds:
//   Windows: DownloadManager_<ver>_<arch>_portable.zip  (exe + sidecars: dm-native-host, yt-dlp, ffmpeg,
//            ffprobe, deno + licenses/ + `portable` marker)
//   macOS:   DownloadManager_<ver>_<arch>.app.zip       (Download Manager.app, tools inside, + `portable` marker)
//   Linux:   the AppImage is the portable build (copied with the installers).
// Usage: node scripts/portable.mjs [--target <triple>] [--debug]   (same --target as tauri build)
import { execFileSync } from 'node:child_process';
import { copyFileSync, cpSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const argv = process.argv.slice(2);
const target = argv.includes('--target') ? argv[argv.indexOf('--target') + 1] : undefined;
const host = /^host: (.+)$/m.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1].trim();
const triple = target || host;
const out = join(root, 'target', ...(target ? [target] : []), argv.includes('--debug') ? 'debug' : 'release');
const bundle = join(out, 'bundle');
const version = /\[workspace\.package\][^[]*?version\s*=\s*"([^"]+)"/.exec(readFileSync(join(root, 'Cargo.toml'), 'utf8'))[1];
const arch = { x86_64: 'x64', aarch64: 'arm64', universal: 'universal' }[triple.split('-')[0]] ?? triple.split('-')[0];
const base = `DownloadManager_${version}_${arch}`;
const dist = join(root, 'dist');
const stage = join(dist, '.stage', 'DownloadManager');
if (!existsSync(bundle)) throw new Error(`no bundle folder at ${bundle}: run tauri build first`);
rmSync(join(dist, '.stage'), { recursive: true, force: true });
mkdirSync(stage, { recursive: true });

// Installers (and the AppImage): every file in bundle/<kind>/, spaces made URL-safe.
for (const kind of readdirSync(bundle)) {
  if (kind === 'macos') continue; // the .app is zipped below
  for (const f of readdirSync(join(bundle, kind))) {
    const p = join(bundle, kind, f);
    if (statSync(p).isFile() && /\.(exe|msi|dmg|deb|rpm|AppImage)$/.test(f)) {
      copyFileSync(p, join(dist, f.replaceAll(' ', '_')));
      console.log('installer:', f);
    }
  }
}

writeFileSync(join(stage, 'portable'), '');
let zip;
if (triple.includes('windows')) {
  copyFileSync(join(out, 'download-manager.exe'), join(stage, 'download-manager.exe'));
  // Tauri's externalBin files, without the triple (as the installer lays them out), and their licences.
  for (const bin of ['dm-native-host', 'yt-dlp', 'ffmpeg', 'ffprobe', 'deno']) {
    copyFileSync(join(root, 'app', 'src-tauri', 'binaries', `${bin}-${triple}.exe`), join(stage, `${bin}.exe`));
  }
  cpSync(join(root, 'app', 'src-tauri', 'licenses'), join(stage, 'licenses'), { recursive: true });
  copyFileSync(join(root, 'THIRD_PARTY.md'), join(stage, 'licenses', 'THIRD_PARTY.md'));
  zip = join(dist, `${base}_portable.zip`);
  rmSync(zip, { force: true });
  execFileSync('tar', ['-a', '-c', '-f', zip, '-C', join(dist, '.stage'), 'DownloadManager'], { stdio: 'inherit' }); // bsdtar
} else if (triple.includes('apple')) {
  execFileSync('ditto', [join(bundle, 'macos', 'Download Manager.app'), join(stage, 'Download Manager.app')]);
  zip = join(dist, `${base}.app.zip`);
  rmSync(zip, { force: true });
  execFileSync('ditto', ['-c', '-k', '--norsrc', '--noextattr', '--keepParent', stage, zip]);
}
rmSync(join(dist, '.stage'), { recursive: true, force: true });
if (zip) console.log('portable:', zip);
