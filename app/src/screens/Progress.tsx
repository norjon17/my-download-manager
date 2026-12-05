import { useEffect, useRef, useState } from 'react';
import { api, windowAction } from '../api';
import type { AfterDone, Id } from '../api/types';
import { FileIcon, SpeedWave, Switch, TrafficLights, WinControls, rovingKeys } from '../components/ui';
import { doneBy, formatBytes, formatEta, formatSpeed, percent } from '../lib/format';
import { isActive, statusView } from '../lib/status';
import { useApp } from '../store/app';
import { useDownloads, useLive } from '../store/downloads';

const TABS = [['status', 'Status'], ['conns', 'Connections'], ['limit', 'Speed limiter'], ['done', 'On completion']] as const;
type Tab = (typeof TABS)[number][0];
const MB = 1 << 20;
const PRESETS = [1, 5, 10, 25, 50];
const DONE_OPTS: [string, string][] = [
  ['Show completion dialog', 'Open, show in folder or drag the file out'],
  ['Open the file', 'Runs with the default app for this file type'],
  ['Open the containing folder', ''],
  ['Shut down when all downloads finish', 'A 60-second countdown lets you cancel'],
  ['Sleep when all downloads finish', 'Downloads resume after wake'],
];

export function Progress({ id, onClose }: { id: Id; onClose?: () => void }) {
  const d = useDownloads((s) => s.items[id]);
  const history = useLive((s) => s.perId[id]) ?? [];
  const queues = useApp((s) => s.queues);
  const [tab, setTab] = useState<Tab>('status');
  const [details, setDetails] = useState(true);
  const [onDone, setOnDone] = useState(() => Number(localStorage.getItem(`dm.onDone.${id}`) ?? 0));
  const close = onClose ?? (() => void windowAction('close'));

  // Per-segment speed from the bytes gained between ticks.
  const prev = useRef<{ t: number; done: number[] }>({ t: 0, done: [] });
  const [segSpeed, setSegSpeed] = useState<number[]>([]);
  useEffect(() => {
    if (!d) return;
    const now = performance.now();
    const dt = (now - prev.current.t) / 1000;
    if (dt > 0.1 && prev.current.done.length === d.segments.length) setSegSpeed(d.segments.map((s, i) => Math.max(0, (s.done - prev.current.done[i]) / dt)));
    prev.current = { t: now, done: d.segments.map((s) => s.done) };
  }, [d]);

  // Act on "On completion" once the download finishes.
  const status = d?.status;
  useEffect(() => {
    if (status !== 'completed') return;
    if (onDone === 1) void api.openFile(id);
    if (onDone === 2) void api.showInFolder(id);
  }, [status, onDone, id]);

  if (!d) return <div className="dialog-win"><div className="dialog-body glass-strong pad">This download no longer exists. <button className="btn" onClick={close}>Close</button></div></div>;

  const pct = d.status === 'completed' ? 100 : percent(d.downloaded, d.size);
  const st = statusView(d);
  const active = isActive(d);
  const avg = history.length ? history.reduce((a, b) => a + b, 0) / history.length : 0;
  const total = d.size ?? 0;
  const segs = d.segments;

  const pickDone = (i: number) => {
    setOnDone(i);
    localStorage.setItem(`dm.onDone.${id}`, String(i));
    const q = queues.find((x) => x.id === d.queueId);
    const after: AfterDone = i === 3 ? 'shutdown' : i === 4 ? 'sleep' : 'nothing';
    if (q && (i >= 3 || q.afterDone !== 'nothing')) void api.saveQueue({ ...q, afterDone: after });
  };

  const limitMB = d.speedLimit ? d.speedLimit / MB : null;
  const setLimit = (mb: number | null) => void api.setDownloadLimit(id, mb == null ? null : Math.round(mb * MB));

  return (
    <div className="dialog-win progress-win">
      <div className="ambient dialog" />
      <div className="dialog-body glass-strong">
        <div className="titlebar" data-tauri-drag-region>
          <TrafficLights buttons={['close', 'min']} onClose={onClose} />
          <span className="logo sm" aria-hidden="true"><svg width="11" height="11" viewBox="0 0 24 24" fill="none" stroke="#fff" strokeWidth="3" strokeLinecap="round" strokeLinejoin="round"><path d="M12 4v12m0 0l-5-5m5 5l5-5M5 20h14" /></svg></span>
          <span className="grow c2 f12" data-tauri-drag-region>{Math.floor(pct)}% · {st.label}</span>
          <WinControls buttons={['min', 'close']} onClose={onClose} />
        </div>

        <div className="pg-head">
          <FileIcon name={d.fileName} category={d.category} size="lg" />
          <div className="min0">
            <h1 className="pg-name ellipsis">{d.fileName}</h1>
            <div className="mono f11 c3 ellipsis mt3">{d.url}</div>
          </div>
        </div>

        {details && (
          <>
            <div role="tablist" aria-label="Download details" className="tabs" onKeyDown={rovingKeys}>
              {TABS.map(([t, label]) => (
                <button key={t} role="tab" id={`tab-${t}`} aria-selected={tab === t} tabIndex={tab === t ? 0 : -1} aria-controls="pg-panel" onClick={() => setTab(t)}>{label}</button>
              ))}
            </div>
            <div className="pg-panel" id="pg-panel" role="tabpanel" aria-labelledby={`tab-${tab}`}>
              {tab === 'status' && (
                <div className="col gap14">
                  <div className="row-between end">
                    <div className="pg-pct"><span className="grad-num">{pct.toFixed(1)}</span><span>%</span></div>
                    <div className="r f12 c3">
                      {active ? `Receiving data · ${d.activeConnections} of ${d.maxConnections} connections active` : st.label}
                      <br />Saving to {d.path ?? d.dir}
                    </div>
                  </div>
                  <div className="tiles">
                    {/* Converting ticks count media milliseconds, not bytes: show a percentage only. */}
                    {d.status === 'converting' ? (
                      <Tile k="CONVERTED" v={`${Math.floor(pct)}%`} sub="ffmpeg, on this computer" />
                    ) : (
                      <Tile k="DOWNLOADED" v={formatBytes(d.downloaded)} sub={`of ${formatBytes(d.size)}`} />
                    )}
                    <Tile k="TRANSFER RATE" v={d.status === 'downloading' ? formatSpeed(d.speed) : '—'} sub={`${d.maxConnections} connections`} />
                    <Tile k="TIME LEFT" v={active ? formatEta(d.etaSecs) : '—'} sub={active && d.etaSecs != null ? `done at ${doneBy(d.etaSecs)}` : ' '} />
                    <Tile k="RESUME" v={d.resumable == null ? 'Unknown' : d.resumable ? 'Yes' : 'No'} sub={d.resumable ? 'server accepts ranges' : 'restarts if paused'} tone={d.resumable ? 'ok' : d.resumable === false ? 'warn' : undefined} />
                  </div>
                  <div>
                    <div className="label row-between mb6"><span>FILE MAP · {segs.length || 1} SEGMENT{segs.length === 1 ? '' : 'S'}</span><span>WRITTEN IN PLACE, NO MERGE STEP</span></div>
                    <div className="filemap" role="img" aria-label={`Segment map, ${Math.floor(pct)} percent written`}>
                      {(segs.length ? segs : [{ start: 0, end: 1, done: pct / 100 }]).map((s, i) => {
                        const f = s.end > s.start ? (s.done / (s.end - s.start)) * 100 : 0;
                        return (
                          <span key={i} style={{ flexGrow: s.end - s.start || 1 }}>
                            <span className="fm-fill" style={{ width: `${f}%`, background: `var(--spec-${(i % 8) + 1})` }} />
                            {active && f < 100 && <span className="fm-head" style={{ left: `${f}%`, boxShadow: `0 0 8px 1px var(--spec-${(i % 8) + 1})` }} />}
                          </span>
                        );
                      })}
                    </div>
                  </div>
                  <div>
                    <div className="label row-between mb4"><span>{d.status === 'converting' ? 'CONVERSION RATE' : 'TRANSFER RATE'} · LAST 60 SECONDS</span>{d.status !== 'converting' && <span>AVG {formatSpeed(avg)} · PEAK {formatSpeed(Math.max(0, ...history))}</span>}</div>
                    <SpeedWave samples={history} w={700} h={72} grid />
                  </div>
                </div>
              )}

              {tab === 'conns' && (
                <div>
                  <div className="row gap10 mb10 f12 c2">
                    Max connections
                    <span className="stepper">
                      <button aria-label="Fewer connections" onClick={() => api.setConnections(id, Math.max(1, d.maxConnections - 1))}>−</button>
                      <span className="mono" aria-live="polite">{d.maxConnections}</span>
                      <button aria-label="More connections" onClick={() => api.setConnections(id, Math.min(32, d.maxConnections + 1))}>+</button>
                    </span>
                  </div>
                  <div role="table" aria-label="Connections" className="conn-table">
                    <div role="row" className="conn-row head"><span role="columnheader">#</span><span role="columnheader">Byte range</span><span role="columnheader">Progress</span><span role="columnheader" className="r">Speed</span><span role="columnheader">Status</span></div>
                    {segs.map((s, i) => {
                      const f = (s.done / Math.max(1, s.end - s.start)) * 100;
                      return (
                        <div role="row" key={i} className="conn-row">
                          <span role="cell" className="mono c3">{i + 1}</span>
                          <span role="cell" className="mono c2 f115">{formatBytes(s.start)} – {formatBytes(s.end)}</span>
                          <span role="cell" className="cbar"><span style={{ width: `${f}%`, background: `var(--spec-${(i % 8) + 1})` }} /></span>
                          <span role="cell" className="r mono">{active && f < 100 ? formatSpeed(segSpeed[i] ?? 0) : '—'}</span>
                          <span role="cell" className="c2">{f >= 100 ? 'Finished' : active ? 'Receiving data' : 'Idle'}</span>
                        </div>
                      );
                    })}
                    {!segs.length && <p className="c3 f12">No live connections. {total ? '' : 'Size unknown, single stream.'}</p>}
                  </div>
                  <p className="f115 c3 mt10">A connection that finishes early takes over half of the largest piece still left. A new connection count applies on the next start or resume.</p>
                </div>
              )}

              {tab === 'limit' && (
                <div className="col gap18">
                  <div className="card row-between">
                    <div><div className="fw500">Limit this download</div><div className="f12 c3 mt2">Other downloads keep their own limits. The global limit is in the status bar.</div></div>
                    <Switch on={limitMB != null} label="Limit this download" onChange={(on) => setLimit(on ? 10 : null)} />
                  </div>
                  <div style={{ opacity: limitMB != null ? 1 : 0.4 }}>
                    <label className="row-between" htmlFor="limit-range"><span className="f12 c2">Maximum speed</span><span className="mono f18 fw500">{limitMB != null ? `${limitMB.toFixed(0)} MB/s` : 'Off'}</span></label>
                    <input id="limit-range" type="range" className="range" min={1} max={50} value={limitMB ?? 10} disabled={limitMB == null} aria-valuetext={`${limitMB ?? 10} MB/s`} onChange={(e) => setLimit(Number(e.target.value))} style={{ ['--p' as string]: `${(((limitMB ?? 10) - 1) / 49) * 100}%` }} />
                    <div className="row-between mono f11 c3 mt6"><span>1 MB/s</span><span>50 MB/s</span></div>
                    <div className="row gap8 mt16">
                      {PRESETS.map((p) => <button key={p} className="chip" aria-pressed={limitMB === p} disabled={limitMB == null} onClick={() => setLimit(p)}>{p} MB/s</button>)}
                    </div>
                  </div>
                </div>
              )}

              {tab === 'done' && (
                <div role="radiogroup" aria-label="When this download finishes" className="col gap6" onKeyDown={rovingKeys}>
                  {DONE_OPTS.map(([label, sub], i) => (
                    <button key={label} role="radio" aria-checked={onDone === i} tabIndex={onDone === i ? 0 : -1} className="radio-card" onClick={() => pickDone(i)}>
                      <span className="radio-dot" aria-hidden="true" />
                      <span><span className="block fw500">{label}</span><span className="block f12 c3 mt1">{i === 2 ? d.dir : sub}</span></span>
                    </button>
                  ))}
                </div>
              )}
            </div>
          </>
        )}

        <footer className="pg-foot">
          <span className="grow f12 c3 row gap6"><span className={`dot ${d.resumable === false ? 'warn' : 'ok'}`} aria-hidden="true" />{d.resumable === false ? 'Resume not supported · pausing restarts it' : 'Resume supported · safe to pause'}</span>
          <button className="btn" aria-expanded={details} onClick={() => setDetails(!details)}>{details ? 'Hide details' : 'Show details'}</button>
          {d.status === 'completed' ? (
            <button className="btn-primary" onClick={() => api.openFile(id)}>Open</button>
          ) : active || d.status === 'queued' ? (
            <button className="btn-primary" onClick={() => api.pause(id)}>Pause</button>
          ) : (
            <button className="btn-primary" onClick={() => api.resume(id)}>Resume</button>
          )}
          <button className="btn" onClick={() => { if (active) void api.pause(id); close(); }}>{d.status === 'completed' ? 'Close' : 'Cancel'}</button>
        </footer>
      </div>
    </div>
  );
}

function Tile({ k, v, sub, tone }: { k: string; v: string; sub: string; tone?: 'ok' | 'warn' }) {
  return (
    <div className="tile">
      <div className="label">{k}</div>
      <div className={`mono tile-v ${tone ? `tone-${tone}` : ''}`}>{v}</div>
      <div className="f11 c3 mt2">{sub}</div>
    </div>
  );
}
