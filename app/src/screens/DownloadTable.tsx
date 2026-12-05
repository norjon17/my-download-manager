import { useVirtualizer } from '@tanstack/react-virtual';
import { memo, useEffect, useMemo, useRef, useState } from 'react';
import { api, copyText } from '../api';
import type { Download, Id } from '../api/types';
import { FileIcon, useMenu } from '../components/ui';
import { Icon } from '../lib/icons';
import { formatAdded, formatBytes, formatEta, formatSpeed, percent } from '../lib/format';
import { kbd } from '../lib/os';
import { visible } from '../lib/select';
import { isActive, statusView, subline } from '../lib/status';
import { useApp } from '../store/app';
import { useDownloads, useLive } from '../store/downloads';
import { pauseResume } from '../lib/actions';

const ROW = { comfortable: 54, compact: 32 };

export function DownloadTable() {
  const items = useDownloads((s) => s.items);
  const { view, category, queueId, sort, selected, anchor, set, open, ui } = useApp();
  const rows = useMemo(() => visible(items, { view, category, queueId, sort }), [items, view, category, queueId, sort]);
  const scrollRef = useRef<HTMLDivElement>(null);
  const rowH = ROW[ui.density];
  const v = useVirtualizer({ count: rows.length, getScrollElement: () => scrollRef.current, estimateSize: () => rowH, overscan: 8 });
  useEffect(() => { v.measure(); }, [rowH, v]);
  const [menu, setMenu] = useState<{ x: number; y: number } | null>(null);

  const sel = new Set(selected);
  const indexOf = (id: Id | null) => rows.findIndex((d) => d.id === id);

  const click = (e: React.MouseEvent, d: Download) => {
    if (e.shiftKey && anchor != null) {
      const [a, b] = [indexOf(anchor), indexOf(d.id)].sort((x, y) => x - y);
      set({ selected: rows.slice(Math.max(0, a), b + 1).map((r) => r.id) });
    } else if (e.metaKey || e.ctrlKey) {
      set({ selected: sel.has(d.id) ? selected.filter((x) => x !== d.id) : [...selected, d.id], anchor: d.id });
    } else set({ selected: [d.id], anchor: d.id });
  };

  const openProgress = (id: Id) => open(`progress-${id}`, { kind: 'progress', id });

  const onKey = (e: React.KeyboardEvent) => {
    const i = indexOf(anchor);
    if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const j = Math.min(rows.length - 1, Math.max(0, i + (e.key === 'ArrowDown' ? 1 : -1)));
      const id = rows[j]?.id;
      if (id == null) return;
      if (e.shiftKey) set({ selected: [...new Set([...selected, id])], anchor: id });
      else set({ selected: [id], anchor: id });
      v.scrollToIndex(j);
    } else if ((e.key === 'Home' || e.key === 'End') && rows.length) {
      e.preventDefault();
      const j = e.key === 'Home' ? 0 : rows.length - 1;
      set({ selected: [rows[j].id], anchor: rows[j].id });
      v.scrollToIndex(j);
    } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === 'a') {
      e.preventDefault();
      set({ selected: rows.map((r) => r.id) });
    } else if (e.key === 'Enter' && anchor != null) {
      openProgress(anchor);
    } else if (e.key === ' ' && selected.length) {
      e.preventDefault();
      void pauseResume(selected);
    } else if ((e.key === 'Delete' || (e.key === 'Backspace' && e.metaKey)) && selected.length) {
      set({ overlay: { kind: 'confirm', ids: selected, deleteFile: e.shiftKey } });
    } else if ((e.key === 'ContextMenu' || (e.key === 'F10' && e.shiftKey)) && selected.length) {
      e.preventDefault();
      const r = (document.getElementById(`row-${anchor}`) ?? (e.target as HTMLElement)).getBoundingClientRect();
      setMenu({ x: r.left + 40, y: r.top + 40 });
    }
  };

  return (
    <div className="table">
      <div className="t-row t-head" aria-hidden="true">
        <span /><span>Name</span><span className="r">Size</span><span>Progress</span><span className="r">Speed</span><span className="r">Time left</span><span className="r added">Added</span>
      </div>
      <div
        ref={scrollRef}
        className="t-body"
        role="grid"
        aria-label="Downloads"
        aria-multiselectable="true"
        aria-rowcount={rows.length}
        aria-activedescendant={anchor != null && sel.has(anchor) ? `row-${anchor}` : undefined}
        tabIndex={0}
        onKeyDown={onKey}
      >
        {rows.length === 0 && <div className="empty">Nothing here yet. Paste a link with {kbd('K')} or drop one anywhere.</div>}
        <div style={{ height: v.getTotalSize(), position: 'relative' }}>
          {v.getVirtualItems().map((vi) => {
            const d = rows[vi.index];
            return (
              <Row
                key={d.id}
                d={d}
                top={vi.start}
                index={vi.index}
                selected={sel.has(d.id)}
                onClick={click}
                onDouble={openProgress}
                onMenu={(e) => {
                  e.preventDefault();
                  if (!sel.has(d.id)) set({ selected: [d.id], anchor: d.id });
                  setMenu({ x: e.clientX, y: e.clientY });
                }}
              />
            );
          })}
        </div>
      </div>
      <StatusBar />
      {menu && <ContextMenu x={menu.x} y={menu.y} onClose={() => setMenu(null)} openProgress={openProgress} />}
    </div>
  );
}

const Row = memo(function Row({ d, top, index, selected, onClick, onDouble, onMenu }: {
  d: Download; top: number; index: number; selected: boolean;
  onClick: (e: React.MouseEvent, d: Download) => void; onDouble: (id: Id) => void; onMenu: (e: React.MouseEvent) => void;
}) {
  const st = statusView(d);
  const pct = d.status === 'completed' ? 100 : percent(d.downloaded, d.size);
  const active = isActive(d);
  const speed = d.status === 'downloading' ? formatSpeed(d.speed) : '';
  const eta = active ? formatEta(d.etaSecs) : '';
  // The name stays stable; the 4 Hz numbers go in the description, which screen readers do not re-announce.
  const desc = [d.status === 'converting' ? '' : formatBytes(d.size), d.status === 'completed' ? '' : `${Math.floor(pct)}%`, speed, eta && `${eta} left`, `added ${formatAdded(d.addedAt)}`].filter(Boolean).join(', ');
  return (
    <div
      id={`row-${d.id}`}
      role="row"
      aria-rowindex={index + 1}
      aria-selected={selected}
      aria-label={`${d.fileName}, ${st.label}`}
      aria-describedby={`row-${d.id}-desc`}
      className={`t-row t-item ${selected ? 'sel' : ''} ${d.status}`}
      style={{ transform: `translateY(${top}px)` }}
      onClick={(e) => onClick(e, d)}
      onDoubleClick={() => onDouble(d.id)}
      onContextMenu={onMenu}
    >
      {active && <span className="fill" aria-hidden="true" style={{ width: `${pct}%` }} />}
      <span id={`row-${d.id}-desc`} hidden>{desc}</span>
      <span role="gridcell"><FileIcon name={d.fileName} category={d.category} size="md" /></span>
      <span role="gridcell" className="name-cell">
        <span className="name">{d.fileName}</span>
        <span className="subl">{subline(d)}</span>
      </span>
      <span role="gridcell" className="r mono c2">{d.status === 'converting' ? '—' : formatBytes(d.size)}</span>
      <span role="gridcell" className="prog">
        <span className="prog-top">
          <span className={`st tone-${st.tone}`}><Icon d={st.icon} size={11} sw={2.4} />{st.label}</span>
          {d.status !== 'completed' && <span className="mono c3">{Math.floor(pct)}%</span>}
        </span>
        <span className="bar"><span className={`bar-in tone-${st.tone}`} style={{ width: `${pct}%` }} /></span>
      </span>
      <span role="gridcell" className={`r mono ${active ? '' : 'c3'}`}>{speed || (d.status === 'completed' ? '' : '—')}</span>
      <span role="gridcell" className="r mono c2">{eta || (d.status === 'completed' ? '' : '—')}</span>
      <span role="gridcell" className="r c3 added">{formatAdded(d.addedAt)}</span>
    </div>
  );
});

function StatusBar() {
  const total = useLive((s) => s.totalSpeed);
  const items = useDownloads((s) => s.items);
  const { settings, queues, browser, saveSettings, set, open } = useApp();
  const [limitMenu, setLimitMenu] = useState(false);
  const q = queues[0];
  const inQ = Object.values(items).filter((d) => d.queueId === q?.id && d.status !== 'completed' && d.status !== 'paused' && d.status !== 'failed');
  const limits: [string, number | null][] = [['Off', null], ['1 MB/s', 1 << 20], ['5 MB/s', 5 << 20], ['10 MB/s', 10 << 20], ['25 MB/s', 25 << 20]];
  return (
    <footer className="status-bar glass">
      <span className="mono">↓ {formatSpeed(total)}</span>
      <span className="pop-wrap">
        <button className="link-btn" aria-haspopup="menu" aria-expanded={limitMenu} onClick={() => setLimitMenu(!limitMenu)}>
          Speed limit: {settings?.speedLimit ? formatSpeed(settings.speedLimit) : 'Off'}
        </button>
        {limitMenu && (
          <LimitMenu onClose={() => setLimitMenu(false)}>
            {limits.map(([label, v]) => (
              <button key={label} role="menuitemradio" aria-checked={(settings?.speedLimit ?? null) === v} onClick={() => { void saveSettings({ speedLimit: v }); setLimitMenu(false); }}>
                <span className="check" aria-hidden="true">{(settings?.speedLimit ?? null) === v ? '✓' : ''}</span>{label}
              </button>
            ))}
            <button role="menuitem" onClick={() => { setLimitMenu(false); set({ overlay: { kind: 'limit' } }); }}><span className="check" />Custom…</button>
          </LimitMenu>
        )}
      </span>
      {q && <span>{q.name} · {inQ.filter(isActive).length} of {inQ.length}</span>}
      <span className="grow" />
      <button className="link-btn row gap6" onClick={() => open('settings', { kind: 'settings', section: 'Browser integration' })}>
        <span className={`dot ${browser?.registered ? 'ok' : 'bad'}`} aria-hidden="true" />
        {browser?.registered ? `Browser connected${browser.browsers.length ? ' · ' + browser.browsers.join(', ') : ''}` : 'Browser not connected'}
      </button>
      <button className="link-btn c3" onClick={() => set({ commandOpen: true })}>{kbd('K')} commands</button>
    </footer>
  );
}

function LimitMenu({ children, onClose }: { children: React.ReactNode; onClose: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const onKey = useMenu(ref, onClose);
  return <div ref={ref} role="menu" aria-label="Speed limit" className="menu glass-strong up" onMouseLeave={onClose} onKeyDown={onKey}>{children}</div>;
}

function ContextMenu({ x, y, onClose, openProgress }: { x: number; y: number; onClose: () => void; openProgress: (id: Id) => void }) {
  const items = useDownloads((s) => s.items);
  const { selected, set } = useApp();
  const ref = useRef<HTMLDivElement>(null);
  const list = selected.map((id) => items[id]).filter(Boolean);
  const one = list.length === 1 ? list[0] : null;
  const onKey = useMenu(ref, onClose);
  useEffect(() => {
    const close = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && onClose();
    window.addEventListener('mousedown', close);
    return () => window.removeEventListener('mousedown', close);
  }, [onClose]);
  const canPause = list.some((d) => isActive(d) || d.status === 'queued');
  const entries: ([string, () => void, boolean?] | null)[] = [
    ['Open', () => one && api.openFile(one.id), one?.status !== 'completed'],
    ['Show in folder', () => one && api.showInFolder(one.id), !one],
    null,
    [canPause ? 'Pause' : 'Resume', () => void pauseResume(selected), list.every((d) => d.status === 'completed')],
    ['Copy link', () => void copyText(list.map((d) => d.url).join('\n'))],
    ['Refresh link…', () => one && set({ overlay: { kind: 'refresh', id: one.id } }), !one || one.status === 'completed'],
    null,
    ['Delete', () => set({ overlay: { kind: 'confirm', ids: selected, deleteFile: false } })],
    ['Delete with file', () => set({ overlay: { kind: 'confirm', ids: selected, deleteFile: true } })],
    null,
    ['Properties', () => one && openProgress(one.id), !one],
  ];
  return (
    <div ref={ref} role="menu" aria-label="Download actions" className="menu glass-strong ctx" style={{ left: Math.min(x, innerWidth - 230), top: Math.min(y, innerHeight - 320) }} onKeyDown={onKey}>
      {entries.map((e, i) =>
        e ? (
          <button key={e[0]} role="menuitem" disabled={e[2]} onClick={() => { e[1](); onClose(); }}>{e[0]}</button>
        ) : (
          <div key={i} className="menu-sep" aria-hidden="true" />
        ),
      )}
    </div>
  );
}
