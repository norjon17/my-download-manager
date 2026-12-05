// Builds dm-native-host and copies it to app/src-tauri/binaries/dm-native-host-<triple>[.exe],
// the name Tauri's externalBin expects. Runs as part of beforeDev/BuildCommand, and in CI
// before clippy (tauri-build fails if the sidecar file is missing).
// Target: TAURI_ENV_TARGET_TRIPLE (set by `tauri build --target`), else --target <t>, else host.
// Debug build when TAURI_ENV_DEBUG=true or --debug, else release.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync } from 'node:fs';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = fileURLToPath(new URL('..', import.meta.url));
const argv = process.argv.slice(2);
const argTarget = argv.includes('--target') ? argv[argv.indexOf('--target') + 1] : undefined;
const host = /^host: (.+)$/m.exec(execFileSync('rustc', ['-vV'], { encoding: 'utf8' }))[1].trim();
const triple = process.env.TAURI_ENV_TARGET_TRIPLE || argTarget || host;
const debug = process.env.TAURI_ENV_DEBUG === 'true' || argv.includes('--debug');
const profile = debug ? 'debug' : 'release';
const exe = triple.includes('windows') ? '.exe' : '';
const outDir = join(root, 'app', 'src-tauri', 'binaries');
const out = join(outDir, `dm-native-host-${triple}${exe}`);

function build(t) {
  // Host target builds without --target so it shares target/<profile> with the app build.
  const args = ['build', '-p', 'dm-native-host', ...(debug ? [] : ['--release'])];
  if (t !== host) args.push('--target', t);
  execFileSync('cargo', args, { cwd: root, stdio: 'inherit' });
  return join(root, 'target', ...(t !== host ? [t] : []), profile, `dm-native-host${exe}`);
}

mkdirSync(outDir, { recursive: true });
if (triple === 'universal-apple-darwin') {
  const parts = ['aarch64-apple-darwin', 'x86_64-apple-darwin'].map(build);
  execFileSync('lipo', ['-create', '-output', out, ...parts], { stdio: 'inherit' });
} else {
  copyFileSync(build(triple), out);
}
console.log(`sidecar: ${out}`);
