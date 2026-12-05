// Builds dist/chromium and dist/firefox from one source (idea from Prism's build.mjs, MIT).
import { build } from 'esbuild';
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const root = dirname(fileURLToPath(import.meta.url));
const pkg = JSON.parse(readFileSync(join(root, 'package.json'), 'utf8'));
// Public half of the dev key: pins the Chromium extension ID (see README.md).
const PUBLIC_KEY = readFileSync(join(root, 'keys', 'public-key.txt'), 'utf8').trim();

const common = {
  manifest_version: 3,
  name: 'Download Manager',
  short_name: 'DM',
  version: pkg.version,
  description: 'Send browser downloads and videos to the Download Manager app.',
  // Permissions are justified in README.md.
  permissions: ['downloads', 'nativeMessaging', 'contextMenus', 'storage', 'cookies', 'webRequest'],
  host_permissions: ['<all_urls>'],
  action: { default_popup: 'popup.html', default_title: 'Download Manager' },
  content_scripts: [{ matches: ['<all_urls>'], js: ['content.js'], run_at: 'document_idle', all_frames: true }],
};

const manifests = {
  chromium: { ...common, key: PUBLIC_KEY, minimum_chrome_version: '116', background: { service_worker: 'background.js' } },
  firefox: {
    ...common,
    background: { scripts: ['background.js'] },
    browser_specific_settings: {
      gecko: { id: 'dm@dm.app', strict_min_version: '140.0', data_collection_permissions: { required: ['none'] } },
    },
  },
};

for (const target of ['chromium', 'firefox']) {
  const out = join(root, 'dist', target);
  rmSync(out, { recursive: true, force: true });
  mkdirSync(out, { recursive: true });
  await build({
    entryPoints: { background: 'src/background.ts', content: 'src/content.ts', popup: 'src/popup.ts' },
    absWorkingDir: root,
    outdir: out,
    bundle: true,
    format: 'iife',
    target: target === 'chromium' ? ['chrome116'] : ['firefox140'],
    minify: true,
    legalComments: 'none',
    define: { __TARGET__: JSON.stringify(target) },
    logLevel: 'warning',
  });
  for (const f of ['popup.html', 'popup.css']) copyFileSync(join(root, 'static', f), join(out, f));
  writeFileSync(join(out, 'manifest.json'), JSON.stringify(manifests[target], null, 2) + '\n');
  console.log(`built dist/${target}`);
}
