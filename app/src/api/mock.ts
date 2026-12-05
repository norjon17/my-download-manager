// In-memory backend for running the UI in a plain browser (npm run dev) and in tests.
// Simulates segmented downloads, queues, settings, captures and media inspect, emitting
// the same CoreEvents as the Rust core at 4 Hz.
import type {
  AddRequest, AudioFormat, CaptureRequest, Category, CoreEvent, Download, Id, MediaInfo, ProbeInfo, Queue, Segment, Settings,
  ToolStatus,
} from './types';
import { DEFAULT_UI } from './types';

const KB = 1024, MB = KB * 1024, GB = MB * 1024;
const MIN = 60_000;

const listeners = new Set<(e: CoreEvent) => void>();
const emit = (e: CoreEvent) => listeners.forEach((l) => l(structuredClone(e)));

export const DEFAULT_CATEGORIES: Category[] = [
  { name: 'Video', extensions: ['mp4', 'mkv', 'webm', 'mov', 'avi', 'm4v'], dir: '~/Downloads/Video' },
  { name: 'Music', extensions: ['mp3', 'm4a', 'flac', 'wav', 'opus', 'aac', 'ogg'], dir: '~/Downloads/Music' },
  { name: 'Documents', extensions: ['pdf', 'doc', 'docx', 'xls', 'xlsx', 'ppt', 'pptx', 'txt', 'epub', 'csv'], dir: '~/Downloads/Documents' },
  { name: 'Compressed', extensions: ['zip', 'rar', '7z', 'gz', 'tar', 'xz', 'bz2', 'iso'], dir: '~/Downloads/Compressed' },
  { name: 'Programs', extensions: ['exe', 'msi', 'dmg', 'deb', 'rpm', 'appimage', 'pkg'], dir: '~/Downloads/Programs' },
  { name: 'Other', extensions: [], dir: '~/Downloads' },
];

function loadSettings(): Settings {
  const base: Settings = {
    downloadDir: '~/Downloads', categories: DEFAULT_CATEGORIES, connections: 8, speedLimit: null, maxRetries: 5,
    clipboardWatch: true, notifyOnComplete: true, browserIntegration: true, ui: { ...DEFAULT_UI },
    autoUpdateTools: true, toolsCheckedAt: null,
  };
  try {
    const saved = localStorage.getItem('dm.mock.settings');
    if (saved) return { ...base, ...JSON.parse(saved) };
  } catch { /* no storage */ }
  return base;
}

let settings = loadSettings();
let queues: Queue[] = [
  { id: 1, name: 'Main queue', maxConcurrent: 3, schedule: null, running: true, afterDone: 'nothing' },
  { id: 2, name: 'Tonight', maxConcurrent: 2, schedule: { start: '01:00', stop: '07:00', days: [] }, running: false, afterDone: 'nothing' },
];
const items = new Map<Id, Download>();
const target = new Map<Id, number>(); // simulated line speed per download
const pending = new Map<string, CaptureRequest>();
let nextId = 1;

export function categoryFor(fileName: string, cats: Category[] = settings.categories): Category {
  const ext = fileName.split('.').pop()?.toLowerCase() ?? '';
  return cats.find((c) => c.extensions.includes(ext)) ?? cats.find((c) => c.name === 'Other') ?? cats[cats.length - 1];
}

function makeSegments(size: number, n: number, fractions?: number[]): Segment[] {
  const len = Math.floor(size / n);
  return Array.from({ length: n }, (_, i) => {
    const start = i * len;
    const end = i === n - 1 ? size : start + len;
    return { start, end, done: Math.floor((end - start) * (fractions?.[i] ?? 0)) };
  });
}

function make(p: Partial<Download> & Pick<Download, 'url' | 'fileName' | 'status'>): Download {
  const cat = categoryFor(p.fileName);
  const d: Download = {
    id: nextId++, kind: { type: 'file' }, dir: cat.dir, path: null, category: cat.name, queueId: 1, size: null,
    downloaded: 0, speed: 0, etaSecs: null, activeConnections: 0, maxConnections: settings.connections, speedLimit: null,
    resumable: true, error: null, description: null, referrer: null, addedAt: Date.now(), finishedAt: null, segments: [],
    ...p,
  };
  if (d.status === 'completed') {
    d.downloaded = d.size ?? 0;
    d.path = `${d.dir}/${d.fileName}`;
    d.finishedAt ??= d.addedAt + 60_000;
  }
  items.set(d.id, d);
  return d;
}

function seed() {
  const now = Date.now();
  const ago = (m: number) => now - m * MIN;
  const day = 24 * 60;
  const run = (url: string, fileName: string, size: number, fr: number[], speed: number, m: number, extra: Partial<Download> = {}) => {
    const d = make({ url, fileName, size, status: 'downloading', addedAt: ago(m), segments: makeSegments(size, fr.length, fr), ...extra });
    d.downloaded = d.segments.reduce((a, s) => a + s.done, 0);
    target.set(d.id, speed);
  };
  run('https://releases.ubuntu.com/24.04.1/ubuntu-24.04.1-desktop-amd64.iso', 'ubuntu-24.04.1-desktop-amd64.iso', 5.69 * GB,
    [0.92, 0.7, 0.48, 0.81, 0.64, 0.4, 0.58, 0.45], 24.1 * MB, 5);
  run('https://media.university.edu/cs/lecture-07-distributed-systems-1080p.mp4', 'lecture-07-distributed-systems-1080p.mp4', 1.24 * GB,
    [0.5, 0.42, 0.3, 0.35, 0.4, 0.31], 16.3 * MB, 3, { kind: { type: 'media', choice: { mode: 'video', selector: 'bv*[height<=1080]+ba/b', container: 'mp4', subtitles: true, embedThumbnailAndChapters: true } }, maxConnections: 6 });
  run('https://cdn.vendor.io/toolkit/toolkit-installer-4.3-x64.msi', 'toolkit-installer-4.3-x64.msi', 412 * MB, [0.9, 0.85, 0.75, 0.74], 8.2 * MB, 2, { maxConnections: 4 });
  const photos = make({ url: 'https://files.team-drive.net/s/8f2c41/product-photos-2026.zip?dl=1', fileName: 'product-photos-2026.zip', size: 2.1 * GB, status: 'paused', addedAt: ago(90) });
  photos.segments = makeSegments(photos.size!, 8, [0.5, 0.45, 0.4, 0.48, 0.42, 0.44, 0.41, 0.42]);
  photos.downloaded = photos.segments.reduce((a, s) => a + s.done, 0);
  make({ url: 'https://feeds.podcast.fm/ep142/podcast-ep142-final.mp3', fileName: 'podcast-ep142-final.mp3', size: 86 * MB, status: 'queued', addedAt: ago(8) });
  const ds = make({ url: 'https://data.lab.org/sets/dataset-images-part2.tar.gz', fileName: 'dataset-images-part2.tar.gz', size: 18.2 * GB, status: 'failed', addedAt: ago(160), error: 'connection reset' });
  ds.downloaded = Math.floor(ds.size! * 0.23);
  make({ url: 'https://docs.company.com/reports/annual-report-2026.pdf', fileName: 'annual-report-2026.pdf', size: 12.4 * MB, status: 'completed', addedAt: ago(30) });
  make({ url: 'https://nodejs.org/dist/v22.11.0/node-v22.11.0-x64.msi', fileName: 'node-v22.11.0-x64.msi', size: 28.4 * MB, status: 'completed', addedAt: ago(day + 120) });
  make({ url: 'https://events.example.com/keynote/conference-keynote-4k.mp4', fileName: 'conference-keynote-4k.mp4', size: 3.4 * GB, status: 'queued', queueId: 2, addedAt: ago(20) });
  make({ url: 'https://books.example.net/audio/audiobook-chapter-03.m4a', fileName: 'audiobook-chapter-03.m4a', size: 64 * MB, status: 'queued', addedAt: ago(9) });
  make({ url: 'https://developer.example.dev/sdk-docs-offline.pdf', fileName: 'sdk-docs-offline.pdf', size: 38 * MB, status: 'queued', addedAt: ago(10) });
  const done: [string, string, number, number][] = [
    ['https://media.example.org/trailer-final-2160p.mkv', 'trailer-final-2160p.mkv', 2.3 * GB, 2 * day],
    ['https://cdn.learn.dev/tutorial-react-hooks.webm', 'tutorial-react-hooks.webm', 340 * MB, 3 * day],
    ['https://share.example.com/drone-footage-raw.mov', 'drone-footage-raw.mov', 4.8 * GB, 5 * day],
    ['https://share.example.com/family-trip-edit.mp4', 'family-trip-edit.mp4', 1.1 * GB, 6 * day],
    ['https://music.example.fm/lofi-mix-vol2.flac', 'lofi-mix-vol2.flac', 412 * MB, 4 * day],
    ['https://billing.example.com/invoice-2026-11.pdf', 'invoice-2026-11.pdf', 220 * KB, 5 * day],
    ['https://notes.example.org/research-notes.docx', 'research-notes.docx', 1.8 * MB, 7 * day],
    ['https://finance.example.com/budget-q4.xlsx', 'budget-q4.xlsx', 640 * KB, 8 * day],
    ['https://fonts.example.com/fonts-collection.zip', 'fonts-collection.zip', 96 * MB, 9 * day],
    ['https://update.code.example.com/vscode-1.96-x64.exe', 'vscode-1.96-x64.exe', 102 * MB, 10 * day],
    ['https://desktop.docker.example.com/docker-desktop-4.36.dmg', 'docker-desktop-4.36.dmg', 1.6 * GB, 11 * day],
    ['https://router.example.net/backup-config.json', 'backup-config.json', 14 * KB, 12 * day],
    ['https://support.example.com/firmware-v2.1.bin', 'firmware-v2.1.bin', 32 * MB, 13 * day],
  ];
  for (const [url, fileName, size, m] of done) make({ url, fileName, size: Math.round(size), status: 'completed', addedAt: ago(m) });
  for (const d of items.values()) if (d.size) d.size = Math.round(d.size);
}
seed();

// ---- simulation ----
function startDownload(d: Download) {
  // Like dm-core: local conversions run as Converting, counting milliseconds of media instead of bytes.
  d.status = d.url.startsWith('file:') ? 'converting' : 'downloading';
  d.error = null;
  if (d.kind.type === 'file' && d.size && d.segments.length === 0) {
    const n = d.size < 4 * MB ? 1 : Math.min(d.maxConnections, 8);
    const fr = d.downloaded / d.size;
    d.segments = makeSegments(d.size, n, Array(n).fill(fr));
  }
  if (!target.has(d.id)) target.set(d.id, (4 + Math.random() * 14) * MB);
}

function pump() {
  for (const q of queues) {
    if (!q.running) continue;
    let active = [...items.values()].filter((d) => d.queueId === q.id && (d.status === 'downloading' || d.status === 'converting')).length;
    const waiting = [...items.values()].filter((d) => d.queueId === q.id && d.status === 'queued').sort((a, b) => a.addedAt - b.addedAt);
    for (const d of waiting) {
      if (active >= q.maxConcurrent) break;
      startDownload(d);
      emit({ type: 'updated', download: d });
      active++;
    }
  }
}

function finish(d: Download) {
  d.status = 'completed';
  d.downloaded = d.size ?? d.downloaded;
  d.speed = 0;
  d.etaSecs = null;
  d.activeConnections = 0;
  d.segments = [];
  d.finishedAt = Date.now();
  d.path = `${d.dir}/${d.fileName}`;
  emit({ type: 'updated', download: d });
}

function tick() {
  const running = [...items.values()].filter((d) => d.status === 'downloading' || d.status === 'converting');
  const global = settings.speedLimit ? settings.speedLimit / Math.max(1, running.length) : Infinity;
  let total = 0;
  const ticks = [];
  for (const d of running) {
    const base = target.get(d.id) ?? 5 * MB;
    const wobble = 1 + 0.18 * Math.sin(Date.now() / 2300 + d.id) + (Math.random() - 0.5) * 0.12;
    const speed = Math.max(0, Math.min(base * wobble, d.speedLimit ?? Infinity, global));
    let budget = speed / 4;
    const size = d.size ?? 0;
    if (d.segments.length) {
      const open = d.segments.filter((s) => s.done < s.end - s.start);
      for (const s of open) {
        const take = Math.min(budget / open.length, s.end - s.start - s.done);
        s.done += Math.floor(take);
      }
      d.downloaded = d.segments.reduce((a, s) => a + s.done, 0);
      d.activeConnections = d.segments.filter((s) => s.done < s.end - s.start).length;
    } else {
      d.downloaded = Math.min(size, d.downloaded + Math.floor(budget));
      d.activeConnections = 1;
    }
    d.speed = Math.round(speed);
    d.etaSecs = speed > 0 && size ? Math.ceil((size - d.downloaded) / speed) : null;
    if (d.status === 'downloading') total += d.speed; // converting speed is media ms/s, not bytes
    if (size && d.downloaded >= size) finish(d);
    else ticks.push({ id: d.id, downloaded: d.downloaded, size: d.size, speed: d.speed, etaSecs: d.etaSecs, activeConnections: d.activeConnections, segments: d.segments });
  }
  emit({ type: 'progress', ticks, totalSpeed: total });
  if (ticks.length < running.length) pump();
}

let timer: ReturnType<typeof setInterval> | undefined;
function ensureRunning() {
  timer ??= setInterval(tick, 250);
}

// ---- commands ----
function get(id: Id): Download {
  const d = items.get(id);
  if (!d) throw `download ${id} not found`;
  return d;
}

const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));

function hash(s: string) {
  let h = 0;
  for (const ch of s) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return h;
}

function probe(url: string): ProbeInfo {
  let u: URL;
  try {
    u = new URL(url);
  } catch {
    throw 'That is not a valid link';
  }
  if (!/^https?:|^ftp:/.test(u.protocol)) throw 'Only http, https and ftp links are supported';
  const fileName = decodeURIComponent(u.pathname.split('/').filter(Boolean).pop() ?? '') || u.hostname.replace(/\W+/g, '-') + '.html';
  const cat = categoryFor(fileName);
  const size = 1 * MB + (hash(url) % (2 * GB));
  const duplicateOf = [...items.values()].find((d) => d.fileName === fileName) ?? null;
  return { url, fileName, size: duplicateOf?.size ?? size, resumable: hash(url) % 7 !== 0, contentType: null, category: cat.name, suggestedPath: `${cat.dir}/${fileName}`, duplicateOf };
}

function add(req: AddRequest): Download {
  const p = (() => { try { return probe(req.url); } catch { return null; } })();
  // Like dm-core: a media name is a stem, yt-dlp adds the extension.
  const k = req.kind;
  const ext = k?.type === 'media' ? (k.choice.mode === 'audio' ? k.choice.format : k.choice.container) : null;
  const fileName = (req.fileName && ext ? `${req.fileName}.${ext}` : req.fileName) || p?.fileName || 'download';
  const cat = settings.categories.find((c) => c.name === req.category) ?? categoryFor(fileName);
  const d = make({
    url: req.url, fileName, status: req.start ? 'queued' : 'paused', kind: req.kind ?? { type: 'file' },
    dir: req.dir || cat.dir, category: cat.name, queueId: req.queueId ?? 1, size: p?.size ?? null,
    description: req.description ?? null, referrer: req.referrer ?? null, resumable: p?.resumable ?? null,
  });
  if (d.kind.type === 'media') d.maxConnections = 1;
  emit({ type: 'added', download: d });
  pump();
  return d;
}

function inspect(url: string): MediaInfo {
  const playlist = /list=|playlist/i.test(url);
  const fmt = (label: string, height: number, vcodec: string, fps: number, size: number) =>
    ({ selector: `bv*[height<=${height}]+ba/b`, label, height, vcodec, fps, approxSize: Math.round(size) });
  return {
    url,
    title: 'Lecture 07 — Distributed systems',
    durationSecs: 2892,
    thumbnail: null,
    formats: [fmt('2160p 4K', 2160, 'AV1', 60, 2.9 * GB), fmt('1440p', 1440, 'VP9', 60, 1.6 * GB), fmt('1080p', 1080, 'H.264', 30, 1.24 * GB),
      fmt('720p', 720, 'H.264', 30, 640 * MB), fmt('480p', 480, 'H.264', 30, 310 * MB)],
    entries: playlist ? Array.from({ length: 12 }, (_, i) => ({ url: `${url}&index=${i + 1}`, title: `Lecture ${String(i + 1).padStart(2, '0')} — Distributed systems` })) : [],
    isLive: false,
  };
}

function convert(path: string, format: AudioFormat, kbps: number): Download {
  const base = path.split(/[\\/]/).pop()!.replace(/\.[^.]+$/, '');
  const d = make({
    url: `file://${path}`, fileName: `${base}.${format}`, status: 'queued', size: 2_892_000, // duration in ms
    kind: { type: 'media', choice: { mode: 'audio', format, kbps, coverArt: true, tags: true, normalize: false } },
  });
  d.maxConnections = 1;
  target.set(d.id, 60_000); // 60x realtime
  emit({ type: 'added', download: d });
  pump();
  return d;
}

function saveSettings(s: Settings) {
  settings = s;
  try { localStorage.setItem('dm.mock.settings', JSON.stringify(s)); } catch { /* ignore */ }
  emit({ type: 'settingsChanged', settings });
  return settings;
}

const queuesChanged = () => emit({ type: 'queuesChanged', queues: structuredClone(queues) });

type Args = Record<string, any>;
const handlers: Record<string, (a: Args) => unknown> = {
  list_downloads: () => [...items.values()],
  get_download: (a) => get(a.id),
  probe_url: async (a) => { await wait(350); return probe(a.url); },
  add_download: (a) => add(a.req),
  pause: (a) => {
    const d = get(a.id);
    if (d.status === 'completed') return;
    Object.assign(d, { status: 'paused', speed: 0, etaSecs: null, activeConnections: 0 });
    emit({ type: 'updated', download: d });
    pump();
  },
  resume: (a) => { const d = get(a.id); if (d.status !== 'completed') { startDownload(d); emit({ type: 'updated', download: d }); } },
  remove: (a) => { items.delete(a.id); emit({ type: 'removed', id: a.id }); pump(); },
  pause_all: () => { for (const d of items.values()) if (d.status === 'downloading' || d.status === 'queued') handlers.pause({ id: d.id }); },
  resume_all: () => { for (const d of items.values()) if (d.status === 'paused' || d.status === 'failed') { d.status = 'queued'; emit({ type: 'updated', download: d }); } pump(); },
  change_url: (a) => { const d = get(a.id); d.url = a.url; if (d.status === 'failed') d.status = 'paused'; d.error = null; emit({ type: 'updated', download: d }); },
  set_download_limit: (a) => { const d = get(a.id); d.speedLimit = a.bytesPerSec; emit({ type: 'updated', download: d }); },
  set_connections: (a) => { const d = get(a.id); d.maxConnections = a.n; emit({ type: 'updated', download: d }); },
  get_settings: () => settings,
  set_settings: (a) => saveSettings(a.settings),
  list_queues: () => queues,
  save_queue: (a) => {
    const q: Queue = { ...a.queue, id: a.queue.id || Math.max(...queues.map((x) => x.id)) + 1 };
    queues = queues.some((x) => x.id === q.id) ? queues.map((x) => (x.id === q.id ? q : x)) : [...queues, q];
    queuesChanged();
    pump();
    return q;
  },
  start_queue: (a) => { queues = queues.map((q) => (q.id === a.id ? { ...q, running: true } : q)); queuesChanged(); pump(); },
  stop_queue: (a) => {
    queues = queues.map((q) => (q.id === a.id ? { ...q, running: false } : q));
    for (const d of items.values()) if (d.queueId === a.id && d.status === 'downloading') { d.status = 'queued'; d.speed = 0; emit({ type: 'updated', download: d }); }
    queuesChanged();
  },
  cancel_after_done: () => undefined,
  media_inspect: async (a) => { await wait(700); return inspect(a.url); },
  convert_file: (a) => convert(a.path, a.format, a.kbps),
  answer_capture: (a) => { pending.delete(a.requestId); },
  get_capture: (a) => pending.get(a.requestId) ?? null,
  open_file: (a) => console.info('[mock] open file', get(a.id).path),
  show_in_folder: (a) => console.info('[mock] show in folder', get(a.id).dir),
  open_window: () => undefined, // handled by the browser router (overlays)
  pick_folder: () => window.prompt('Folder (mock picker)', settings.downloadDir) || null,
  pick_files: () => ['~/Downloads/Video/lecture-07-distributed-systems-1080p.mp4'],
  read_clipboard: async () => { try { return await navigator.clipboard.readText(); } catch { return null; } },
  browser_status: () => ({ registered: settings.browserIntegration, browsers: settings.browserIntegration ? ['Chrome', 'Firefox'] : [] }),
  repair_browser: () => { saveSettings({ ...settings, browserIntegration: true }); return handlers.browser_status({}); },
  export_logs: () => '~/Downloads/download-manager-logs.txt',
  tools_status: () => tools,
  update_tools: async () => {
    await new Promise((r) => setTimeout(r, 400));
    const t = tools.find((x) => x.name === 'yt-dlp')!;
    const updated = t.source === 'updated' ? [] : [{ name: 'yt-dlp', version: '2026.12.01' }];
    if (updated.length) { Object.assign(t, { source: 'updated', version: '2026.12.01' }); emit({ type: 'toolUpdated', ...updated[0] }); }
    saveSettings({ ...settings, toolsCheckedAt: Date.now() });
    return { updated, errors: [] };
  },
  reset_tools: () => { tools = mockTools(); return tools; },
};

function mockTools(): ToolStatus[] {
  return [
    { name: 'yt-dlp', version: '2026.11.23', source: 'builtin', updatable: true },
    { name: 'ffmpeg', version: '9.1', source: 'builtin', updatable: false },
    { name: 'deno', version: '2.9.8', source: 'builtin', updatable: true },
  ];
}
let tools = mockTools();

export async function mockInvoke(cmd: string, args: Args = {}): Promise<unknown> {
  ensureRunning();
  const h = handlers[cmd];
  if (!h) throw `unknown command ${cmd}`;
  return structuredClone(await h(args));
}

export function mockSubscribe(cb: (e: CoreEvent) => void) {
  ensureRunning();
  listeners.add(cb);
  return () => listeners.delete(cb);
}

/** Dev helper: pretend the browser extension caught a download (or a video). */
export function mockCapture(media = false) {
  const request: CaptureRequest = media
    ? { requestId: crypto.randomUUID(), browser: 'Chrome', media: true, items: [
      { url: 'https://media.university.edu/watch?v=lec07&list=cs-distributed', start: true, fileName: 'Lecture 07 — main video' },
      { url: 'https://media.university.edu/clips/intro.mp4', start: true, fileName: 'Intro clip (embedded)' },
    ] }
    : { requestId: crypto.randomUUID(), browser: 'Chrome', media: false, items: [
      { url: 'https://files.team-drive.net/s/8f2c41/product-photos-2026.zip?dl=1', start: true, referrer: 'https://files.team-drive.net/s/8f2c41' },
    ] };
  pending.set(request.requestId, request);
  emit({ type: 'capture', request });
}
