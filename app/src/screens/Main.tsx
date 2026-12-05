import { useEffect, useMemo, useRef, useState } from 'react';
import { api, inTauri, onShell } from '../api';
import type { Download, Id } from '../api/types';
import { FileIcon, Ring, SpeedWave, TrafficLights, WinControls, useCalm } from '../components/ui';
import { P, Icon } from '../lib/icons';
import { clock, doneBy, formatBytes, formatEta, formatSpeed, partOfDay, splitBytes } from '../lib/format';
import { DROP_KEY, urlsFromDrop } from '../lib/links';
import { kbd } from '../lib/os';
import { counts, island } from '../lib/select';
import { isActive, typeKey } from '../lib/status';
import { useApp, type View } from '../store/app';
import { useDownloads, useLive } from '../store/downloads';
import { CommandBar } from './CommandBar';
import { DownloadTable } from './DownloadTable';
import { Overlays } from './Overlays';

const VIEWS: [View, string, string][] = [
  ['all', 'All downloads', P.list],
  ['active', 'Downloading', P.download],
  ['queued', 'Queued', P.clock],
  ['completed', 'Completed', P.check],
  ['failed', 'Failed', P.alert],
];
const CAT_ICON: Record<string, string> = { video: P.video, music: P.music, docs: P.docs, zip: P.zip, app: P.app, other: P.other };

export function Main() {
  const items = useDownloads((s) => s.items);
  const { settings, view, category, queueId, queues, overlay, commandOpen, captures, set, open } = useApp();
  const c = useMemo(() => counts(items), [items]);
  const [dropping, setDropping] = useState(false);

  // Browser captures: the Tauri shell opens capture/video windows itself; in a browser they open here, one at a time.
  useEffect(() => {
    if (inTauri || overlay || !captures.length) return;
    const [next, ...rest] = captures;
    set({ captures: rest, overlay: next.media ? { kind: 'video', capture: next } : { kind: 'add', capture: next } });
  }, [overlay, captures, set]);

  // Links dropped on the dropzone window arrive through localStorage and are shown for review.
  useEffect(() => {
    const take = () => {
      const raw = localStorage.getItem(DROP_KEY);
      if (!raw) return;
      localStorage.removeItem(DROP_KEY);
      try {
        const urls = (JSON.parse(raw) as unknown[]).filter((u): u is string => typeof u === 'string');
        if (urls.length === 1) set({ overlay: { kind: 'add', url: urls[0] } });
        else if (urls.length > 1) set({ overlay: { kind: 'links', urls } });
      } catch { /* ignore malformed */ }
    };
    take();
    const onStorage = (e: StorageEvent) => e.key === DROP_KEY && e.newValue && take();
    window.addEventListener('storage', onStorage);
    return () => window.removeEventListener('storage', onStorage);
  }, [set]);

  // Tray actions.
  useEffect(() => onShell((a) => (a === 'addUrl' ? set({ commandOpen: true }) : set({ overlay: { kind: 'limit' } }))), [set]);

  // Global shortcuts (the tray menu only shows their labels).
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const m = e.metaKey || e.ctrlKey;
      const k = e.key.toLowerCase();
      if (m && e.shiftKey && (k === 'p' || k === 'r')) {
        e.preventDefault();
        void (k === 'p' ? api.pauseAll() : api.resumeAll());
      } else if (m && !e.shiftKey && k === 'm') {
        e.preventDefault();
        open('mini');
      } else if (m && k === 'k') {
        e.preventDefault();
        set({ commandOpen: !useApp.getState().commandOpen });
      } else if (m && k === 'n') {
        e.preventDefault();
        set({ overlay: { kind: 'add' } });
      } else if (m && e.key === ',') {
        e.preventDefault();
        open('settings', { kind: 'settings' });
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [set, open]);

  // Drop sheet: links, text with links, .txt lists dropped anywhere on the window.
  const depth = useRef(0);
  const onDragEnter = (e: React.DragEvent) => {
    if (!e.dataTransfer.types.some((t) => t === 'Files' || t.startsWith('text/'))) return;
    depth.current++;
    setDropping(true);
  };
  const onDragLeave = () => {
    if (--depth.current <= 0) setDropping(false);
  };
  const onDrop = async (e: React.DragEvent) => {
    e.preventDefault();
    depth.current = 0;
    setDropping(false);
    const urls = await urlsFromDrop(e.dataTransfer);
    if (urls.length === 1) set({ overlay: { kind: 'add', url: urls[0] } });
    else if (urls.length > 1) set({ overlay: { kind: 'links', urls } });
  };

  const title = category ?? (queueId != null ? queues.find((q) => q.id === queueId)?.name : null) ?? VIEWS.find((v) => v[0] === view)![1];
  const pick = (p: { view?: View; category?: string | null; queueId?: Id | null }) => set({ view: 'all', category: null, queueId: null, selected: [], ...p });

  return (
    <div className="win main-win" onDragEnter={onDragEnter} onDragOver={(e) => e.preventDefault()} onDragLeave={onDragLeave} onDrop={onDrop}>
      <div className="ambient" />
      <aside className="sidebar glass" aria-label="Sidebar">
        <TrafficLights />
        <div className="brand" data-tauri-drag-region>
          <span className="logo" aria-hidden="true"><Icon d={P.download} size={16} sw={2.4} color="#fff" /></span>
          <span>Download Manager</span>
        </div>
        <button className="btn-primary new-btn" onClick={() => set({ overlay: { kind: 'add' } })}>
          <Icon d={P.plus} sw={2.2} />New download
        </button>
        <button className="search-btn" onClick={() => set({ commandOpen: true })}>
          <Icon d={P.search} size={14} sw={2} />
          <span>Search or paste a link</span>
          <kbd>{kbd('K')}</kbd>
        </button>

        <nav aria-label="Library" className="side-nav">
          <div className="side-h" role="heading" aria-level={2}>LIBRARY</div>
          {VIEWS.map(([v, label, d]) => (
            <button key={v} className="side-item" aria-current={view === v && !category && queueId == null ? 'page' : undefined} onClick={() => pick({ view: v })}>
              <Icon d={d} />
              <span className="grow">{label}</span>
              <span className="count">{v === 'all' ? c.all : c[v]}</span>
            </button>
          ))}
          <div className="side-h" role="heading" aria-level={2}>CATEGORIES</div>
          {(settings?.categories ?? []).map((cat) => (
            <button key={cat.name} className="side-item" aria-current={category === cat.name ? 'page' : undefined} onClick={() => pick({ category: cat.name })}>
              <Icon d={CAT_ICON[typeKey(cat.name)]} color={`var(--t-${typeKey(cat.name)})`} />
              <span className="grow">{cat.name}</span>
              <span className="count">{c.cat[cat.name] ?? 0}</span>
            </button>
          ))}
          <div className="side-h" role="heading" aria-level={2}>QUEUES</div>
          {queues.map((q) => (
            <button key={q.id} className="side-item" aria-current={queueId === q.id ? 'page' : undefined} onClick={() => pick({ queueId: q.id })}>
              <Icon d={q.schedule ? P.moon : P.queue} />
              <span className="grow">{q.name}</span>
              {q.running ? <span className="q-state ok">running</span> : <span className="q-state">{q.schedule?.start ?? 'stopped'}</span>}
            </button>
          ))}
        </nav>
        <DriveCard bytes={c.catBytes} />
      </aside>

      <main className="sheet" aria-label={title}>
        <Header title={title} />
        <SpeedPanel />
        <FilterBar c={c} />
        <DownloadTable />
      </main>

      <Toasts />
      <FailAnnouncer />
      <AfterDoneBanner />
      {commandOpen && <CommandBar onClose={() => set({ commandOpen: false })} />}
      <Overlays />
      {dropping && (
        <div className="drop-sheet" role="region" aria-label="Drop sheet">
          <div className="drop-inner">
            <div className="drop-orb" aria-hidden="true"><Icon d={P.download} size={46} sw={2.2} color="#fff" /></div>
            <div className="drop-title">Drop links or text with links</div>
            <div className="drop-sub">We'll catch every URL and let you pick</div>
            <div className="drop-tags"><span>URLs</span><span>Text and HTML</span><span>.txt link lists</span></div>
          </div>
        </div>
      )}
    </div>
  );
}

function DriveCard({ bytes }: { bytes: Record<string, number> }) {
  const total = Object.values(bytes).reduce((a, b) => a + b, 0);
  return (
    <div className="drive-card">
      <div className="drive-top"><span>Downloads</span><span className="mono">{formatBytes(total)}</span></div>
      <div className="drive-bar" role="img" aria-label={Object.entries(bytes).map(([cat, b]) => `${cat} ${formatBytes(b)}`).join(', ')}>
        {Object.entries(bytes).map(([cat, b]) => (
          <span key={cat} title={`${cat} · ${formatBytes(b)}`} style={{ width: `${(b / Math.max(1, total)) * 100}%`, background: `var(--t-${typeKey(cat)})` }} />
        ))}
      </div>
    </div>
  );
}

function Header({ title }: { title: string }) {
  const items = useDownloads((s) => s.items);
  const { selected, set, open } = useApp();
  const isl = island(items);
  const today = new Date().toDateString();
  const todayBytes = Object.values(items).reduce((a, d) => a + (new Date(d.addedAt).toDateString() === today ? d.downloaded : 0), 0);
  const queued = Object.values(items).filter((d) => d.status === 'queued').length;
  const ids = selected;
  // Toolbar acts on the selection, or on everything when nothing is selected.
  const act = (fn: (id: Id) => Promise<void>, ok: (d: Download) => boolean, all: () => Promise<void>) => () =>
    ids.length ? ids.forEach((id) => items[id] && ok(items[id]) && fn(id)) : all();
  const tools: [string, string, () => void, boolean?][] = [
    ['Resume', P.play, act(api.resume, (d) => d.status !== 'completed' && !isActive(d), api.resumeAll)],
    ['Pause', P.pause, act(api.pause, (d) => isActive(d) || d.status === 'queued', api.pauseAll)],
    ['Delete', P.trash, () => set({ overlay: { kind: 'confirm', ids, deleteFile: false } }), !ids.length],
    ['Scheduler', P.calendar, () => open('settings', { kind: 'settings', section: 'Scheduler' })],
    ['Settings', P.sliders, () => open('settings', { kind: 'settings' })],
  ];
  return (
    <header className="main-head" data-tauri-drag-region>
      <div className="title" data-tauri-drag-region>
        <h1>{title}</h1>
        <div className="sub">{partOfDay()} · {formatBytes(todayBytes)} downloaded today · {isl.connections} connections</div>
      </div>
      <button className="island" onClick={() => set({ view: 'active', category: null, queueId: null })}>
        <Ring frac={isl.n ? isl.frac : 1} />
        {isl.n ? (
          <><b>{isl.n} downloading</b>{isl.maxEta != null && <span>all done by {doneBy(isl.maxEta)}</span>}</>
        ) : (
          <><b>Nothing downloading</b><span>{queued ? `${queued} queued` : `as of ${clock(new Date())}`}</span></>
        )}
      </button>
      <div className="toolbar" data-tauri-drag-region>
        {tools.map(([label, d, fn, disabled]) => (
          <button key={label} className="icon-btn" aria-label={label} title={label} disabled={disabled} onClick={fn}>
            <Icon d={d} size={18} />
          </button>
        ))}
        <WinControls className="main-ctl" />
      </div>
    </header>
  );
}

function SpeedPanel() {
  const { totalSpeed, history } = useLive();
  const items = useDownloads((s) => s.items);
  const limit = useApp((s) => s.settings?.speedLimit);
  const prev = useRef(new Map<string, number>());
  const bars = useCalm(useMemo(() => {
    // Per-connection rate = bytes a live segment gained since the last tick.
    const next = new Map<string, number>();
    const rates: number[] = [];
    for (const d of Object.values(items)) {
      if (d.status !== 'downloading') continue;
      const open = d.segments.filter((s) => s.done < s.end - s.start);
      if (!open.length) {
        for (let i = 0; i < Math.max(1, d.activeConnections); i++) rates.push(d.speed / Math.max(1, d.activeConnections));
        continue;
      }
      for (const s of open) {
        const key = `${d.id}:${s.start}`;
        next.set(key, s.done);
        rates.push(Math.max(0, s.done - (prev.current.get(key) ?? s.done)));
      }
    }
    prev.current = next;
    const max = Math.max(1, ...rates);
    return rates.slice(0, 28).map((r) => Math.max(4, (r / max) * 48));
  }, [items]));
  const [num, unit] = splitBytes(totalSpeed);
  const peak = Math.max(0, ...history);
  return (
    <section className="speed-panel" aria-label="Live speed">
      <div className="sp-total">
        <div className="label">TOTAL SPEED</div>
        <div className="sp-num" aria-live="off"><span className="grad-num">{num}</span><span className="unit">{unit}/s</span></div>
        <div className="hint">{limit ? `limit ${formatSpeed(limit)}` : 'limit off'}</div>
      </div>
      <div className="sp-conns">
        <div className="label">{bars.length} CONNECTION{bars.length === 1 ? '' : 'S'}</div>
        <div className="bars" aria-hidden="true">{bars.map((h, i) => <span key={i} style={{ height: h }} />)}</div>
      </div>
      <div className="sp-wave">
        <div className="label row-between"><span>LAST 60 SECONDS</span><span>PEAK {formatSpeed(peak)}</span></div>
        <SpeedWave samples={history} w={420} h={56} />
      </div>
    </section>
  );
}

function FilterBar({ c }: { c: ReturnType<typeof counts> }) {
  const { view, sort, set } = useApp();
  const chips: [View, string, number][] = [['all', 'All', c.all], ['active', 'Active', c.active], ['queued', 'Queued', c.queued], ['completed', 'Completed', c.completed], ['failed', 'Failed', c.failed]];
  const next = { added: 'name', name: 'size', size: 'added' } as const;
  return (
    <nav className="filter-bar" aria-label="Filter">
      {chips.map(([v, label, n]) => (
        <button key={v} className="chip" aria-pressed={view === v} onClick={() => set({ view: v, selected: [] })}>{label} {n}</button>
      ))}
      <span className="grow" />
      <button className="link-btn" onClick={() => set({ sort: next[sort] })}>
        Sort: {sort[0].toUpperCase() + sort.slice(1)} <span aria-hidden="true">{sort === 'name' ? '↑' : '↓'}</span><span className="sr-only">{sort === 'name' ? 'ascending' : 'descending'}</span>
      </button>
    </nav>
  );
}

function Toasts() {
  const finished = useDownloads((s) => s.finished);
  const dismiss = useDownloads((s) => s.dismissFinished);
  const notifyOn = useApp((s) => s.settings?.notifyOnComplete ?? true);
  const seen = useRef(new Set<Id>());
  // A toast under the pointer or holding focus stays until it is left.
  const hold = useRef(new Set<Id>());
  // In-app toast only; the shell sends the OS notification.
  useEffect(() => {
    const later = (id: Id) => setTimeout(() => (hold.current.has(id) ? later(id) : dismiss(id)), 8000);
    for (const d of finished) {
      if (seen.current.has(d.id)) continue;
      seen.current.add(d.id);
      later(d.id);
    }
  }, [finished, dismiss]);
  const notice = useApp((s) => s.notice);
  useEffect(() => {
    if (!notice) return;
    const t = setTimeout(() => useApp.setState({ notice: null }), 8000);
    return () => clearTimeout(t);
  }, [notice]);
  if (!notifyOn && !notice) return null;
  return (
    <div className="toasts" aria-live="polite">
      {notice && (
        <section className="toast glass-strong" aria-label="Update">
          <div className="grow min0">
            <div className="toast-ok"><Icon d={P.tick} size={12} sw={2.6} />Video components</div>
            <div className="toast-name ellipsis">{notice}</div>
          </div>
          <button className="icon-btn xs" aria-label="Dismiss" onClick={() => useApp.setState({ notice: null })}><Icon d={P.close} size={11} sw={2} /></button>
        </section>
      )}
      {notifyOn && finished.map((d) => (
        <section key={d.id} className="toast glass-strong" aria-label="Download finished"
          onMouseEnter={() => hold.current.add(d.id)} onMouseLeave={() => hold.current.delete(d.id)}
          onFocus={() => hold.current.add(d.id)} onBlur={(e) => !e.currentTarget.contains(e.relatedTarget as Node) && hold.current.delete(d.id)}>
          <FileIcon name={d.fileName} category={d.category} size="lg" />
          <div className="grow min0">
            <div className="toast-ok"><Icon d={P.tick} size={12} sw={2.6} />Download finished</div>
            <div className="toast-name ellipsis">{d.fileName}</div>
            <div className="toast-sub">{formatBytes(d.size)}{d.finishedAt ? ` in ${formatEta((d.finishedAt - d.addedAt) / 1000)}` : ''} · {d.category}</div>
            <div className="row gap8 mt10">
              <button className="btn-primary sm" onClick={() => { void api.openFile(d.id); dismiss(d.id); }}>Open</button>
              <button className="btn sm" onClick={() => { void api.showInFolder(d.id); dismiss(d.id); }}>Show in folder</button>
            </div>
          </div>
          <button className="icon-btn xs" aria-label="Dismiss" onClick={() => dismiss(d.id)}><Icon d={P.close} size={11} sw={2} /></button>
        </section>
      ))}
    </div>
  );
}

/** Polite announcement when a download fails (completions are announced by the toasts). */
function FailAnnouncer() {
  const items = useDownloads((s) => s.items);
  const prev = useRef<Record<Id, Download['status']>>({});
  const [msg, setMsg] = useState('');
  useEffect(() => {
    const list = Object.values(items);
    const failed = list.filter((d) => d.status === 'failed' && prev.current[d.id] && prev.current[d.id] !== 'failed');
    prev.current = Object.fromEntries(list.map((d) => [d.id, d.status]));
    if (failed.length) setMsg(failed.map((d) => `Download failed: ${d.fileName}${d.error ? `, ${d.error}` : ''}`).join('. '));
  }, [items]);
  return <div className="sr-only" role="status">{msg}</div>;
}

function AfterDoneBanner() {
  const afterDone = useApp((s) => s.afterDone);
  const [, tick] = useState(0);
  useEffect(() => {
    if (!afterDone) return;
    const t = setInterval(() => tick((n) => n + 1), 1000);
    return () => clearInterval(t);
  }, [afterDone]);
  if (!afterDone) return null;
  const left = Math.max(0, Math.ceil((afterDone.until - Date.now()) / 1000));
  return (
    <div className="after-done glass-strong" role="alertdialog" aria-label="All downloads finished">
      <Icon d={P.moon} />
      <span>All downloads finished. {afterDone.action === 'shutdown' ? 'Shutting down' : 'Going to sleep'} in <b className="mono">{left}s</b></span>
      <button className="btn sm" autoFocus onClick={() => { void api.cancelAfterDone(); useApp.setState({ afterDone: null }); }}>Cancel</button>
    </div>
  );
}
