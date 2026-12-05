import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { api, inTauri } from '../api';
import { FileIcon } from '../components/ui';
import { Icon, P } from '../lib/icons';
import { formatBytes, hostOf, percent } from '../lib/format';
import { extractUrls } from '../lib/links';
import { isMac, kbd, mod } from '../lib/os';
import { statusView } from '../lib/status';
import { useApp } from '../store/app';
import { useDownloads } from '../store/downloads';

interface Entry {
  section: 'DOWNLOAD' | 'COMMANDS' | 'DOWNLOADS';
  key: string;
  label: ReactNode;
  sub?: string;
  hint?: ReactNode;
  icon: ReactNode;
  big?: boolean;
  run: () => void;
}

/** Ctrl/⌘K: paste detection, download this link, commands, search downloads. */
export function CommandBar({ onClose }: { onClose: () => void }) {
  const [q, setQ] = useState('');
  const [pasted, setPasted] = useState(false);
  const [active, setActive] = useState(0);
  const listRef = useRef<HTMLDivElement>(null);
  const items = useDownloads((s) => s.items);
  const { settings, queues, ui, set, open, saveSettings, saveUi } = useApp();

  // Focus goes back to where it was when the bar closes (unless a command moved it on, e.g. into a dialog).
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    return () => {
      if (!document.activeElement || document.activeElement === document.body) opener?.focus?.();
    };
  }, []);

  useEffect(() => {
    api.readClipboard().then((t) => {
      if (t && extractUrls(t).length) {
        setQ((cur) => cur || t.trim());
        setPasted(true);
      }
    }, () => {});
  }, []);

  const entries = useMemo<Entry[]>(() => {
    const urls = extractUrls(q);
    const go = (fn: () => void) => () => { onClose(); fn(); };
    const out: Entry[] = [];
    const orb = (d: string) => <span className="cmd-orb"><Icon d={d} size={15} sw={2.4} color="#fff" /></span>;
    const tile = (d: string) => <span className="cmd-tile"><Icon d={d} size={15} sw={1.9} /></span>;
    if (urls.length === 1) {
      out.push({ section: 'DOWNLOAD', key: 'dl', big: true, label: 'Download this link', sub: `${hostOf(urls[0])} · checks size and resume support`, hint: <kbd>↵</kbd>, icon: orb(P.download), run: go(() => set({ overlay: { kind: 'add', url: urls[0] } })) });
      out.push({ section: 'DOWNLOAD', key: 'vid', label: 'Download as video or audio…', hint: <span className="c3 f115">yt-dlp</span>, icon: tile(P.video), run: go(() => open('video', { kind: 'video', url: urls[0] })) });
    } else if (urls.length > 1) {
      out.push({ section: 'DOWNLOAD', key: 'dl', big: true, label: `Download ${urls.length} links`, sub: 'Pick which ones on the next screen', hint: <kbd>↵</kbd>, icon: orb(P.download), run: go(() => set({ overlay: { kind: 'links', urls } })) });
    }
    const tonight = queues.find((x) => x.schedule);
    const limit5 = 5 << 20;
    const cmds: [string, string, string, () => void][] = [
      ['New download', P.plus, kbd('N'), () => set({ overlay: { kind: 'add' } })],
      ['Pause all', P.pause, isMac ? '⌘⇧P' : 'Ctrl+Shift+P', () => api.pauseAll()],
      ['Resume all', P.play, isMac ? '⌘⇧R' : 'Ctrl+Shift+R', () => api.resumeAll()],
      [settings?.speedLimit === limit5 ? 'Speed limit: off' : 'Speed limit: 5 MB/s', P.gauge, '', () => saveSettings({ speedLimit: settings?.speedLimit === limit5 ? null : limit5 })],
      ...(tonight ? [[`Start ${tonight.name} queue now`, P.moon, '', () => api.startQueue(tonight.id)] as [string, string, string, () => void]] : []),
      ['Download video…', P.video, '', () => open('video', { kind: 'video' })],
      ['Convert a file to MP3…', P.convert, '', () => open('video', { kind: 'video', tab: 'convert' })],
      ['Open settings', P.sliders, isMac ? '⌘,' : 'Ctrl+,', () => open('settings', { kind: 'settings' })],
      ['Mini window', P.external, '', () => open('mini')],
      ['Dropzone', P.download, '', () => open('dropzone')],
      [`Switch to ${ui.theme === 'light' ? 'dark' : 'light'} theme`, P.palette, '', () => saveUi({ theme: ui.theme === 'light' ? 'dark' : 'light' })],
    ];
    if (!inTauri) {
      cmds.push(['Simulate browser capture (mock)', P.globe, '', () => import('../api/mock').then((m) => m.mockCapture(false))]);
      cmds.push(['Simulate video capture (mock)', P.video, '', () => import('../api/mock').then((m) => m.mockCapture(true))]);
    }
    const needle = urls.length ? '' : q.trim().toLowerCase();
    for (const [label, d, key, fn] of cmds) {
      if (urls.length || (needle && !label.toLowerCase().includes(needle))) continue;
      out.push({ section: 'COMMANDS', key: label, label, icon: <span className="cmd-ico"><Icon d={d} /></span>, hint: <span className="mono f11 c3">{key}</span>, run: go(fn) });
    }
    if (needle || urls.length) {
      const hits = Object.values(items)
        .filter((d) => (urls.length ? urls.some((u) => hostOf(u) === hostOf(d.url)) : `${d.fileName} ${d.url} ${d.description ?? ''}`.toLowerCase().includes(needle)))
        .slice(0, 5);
      for (const d of hits) {
        const st = statusView(d);
        out.push({
          section: 'DOWNLOADS', key: `d${d.id}`, label: <span className="ellipsis block">{d.fileName}</span>, sub: `${hostOf(d.url)} · ${formatBytes(d.size)}`,
          hint: <span className={`f115 fw500 tone-${st.tone}`}>{d.status === 'downloading' ? `Downloading ${Math.floor(percent(d.downloaded, d.size))}%` : st.label}</span>,
          icon: <span className="cmd-ico"><FileIcon name={d.fileName} category={d.category} size="sm" /></span>,
          run: go(() => { set({ selected: [d.id], anchor: d.id }); open(`progress-${d.id}`, { kind: 'progress', id: d.id }); }),
        });
      }
    }
    return out;
  }, [q, items, settings, queues, ui.theme, onClose, set, open, saveSettings, saveUi]);

  useEffect(() => { setActive(0); }, [q]);
  useEffect(() => { listRef.current?.querySelector(`[data-i="${active}"]`)?.scrollIntoView({ block: 'nearest' }); }, [active]);

  const onKey = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') onClose();
    else if (e.key === 'Tab') e.preventDefault(); // modal: the input is the only stop
    else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      setActive((a) => (a + (e.key === 'ArrowDown' ? 1 : entries.length - 1)) % Math.max(1, entries.length));
    } else if (e.key === 'Enter') {
      e.preventDefault();
      entries[active]?.run();
    }
  };

  let lastSection = '';
  return (
    <div className="cmd-scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()}>
      <div role="dialog" aria-modal="true" aria-label="Command bar" className="cmd glass-strong" onKeyDown={onKey}>
        <div className="cmd-input">
          <Icon d={P.search} size={18} sw={2} color="var(--ink3)" />
          <label htmlFor="cmdq" className="sr-only">Search or paste a link</label>
          <input
            id="cmdq" autoFocus value={q} placeholder="Search downloads, run a command or paste a link" autoComplete="off" spellCheck={false}
            role="combobox" aria-expanded="true" aria-autocomplete="list" aria-controls="cmd-list" aria-activedescendant={entries.length ? `cmd-${active}` : undefined}
            onChange={(e) => { setQ(e.target.value); setPasted(false); }}
          />
          {pasted && <span className="paste-chip"><Icon d={P.clipboard} size={12} sw={2.2} />Paste detected</span>}
          <kbd>esc</kbd>
        </div>
        <div className="cmd-list" id="cmd-list" role="listbox" aria-label="Results" ref={listRef}>
          {entries.map((en, i) => {
            const head = en.section !== lastSection ? en.section : null;
            lastSection = en.section;
            return (
              <div key={en.key}>
                {head && <div className="cmd-h" aria-hidden="true">{head}</div>}
                <div id={`cmd-${i}`} data-i={i} role="option" aria-selected={i === active} className={`cmd-item ${en.big ? 'big' : ''}`} onMouseMove={() => setActive(i)} onClick={en.run}>
                  {en.icon}
                  <span className="grow min0 l">
                    <span className="block fw500">{en.label}</span>
                    {en.sub && <span className="block f115 c2 ellipsis">{en.sub}</span>}
                  </span>
                  {en.hint}
                </div>
              </div>
            );
          })}
          {!entries.length && <div className="c3 f12 pad">Nothing matches “{q}”.</div>}
        </div>
        <div className="cmd-foot">
          <span><span className="mono c2">↑↓</span> to move</span>
          <span><span className="mono c2">↵</span> to run</span>
          <span><span className="mono c2">esc</span> to close</span>
          <span className="grow" />
          <span>{mod === '⌘' ? '⌘K' : 'Ctrl K'} anywhere</span>
        </div>
      </div>
    </div>
  );
}
