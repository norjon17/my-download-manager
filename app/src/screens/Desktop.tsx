import { useState } from 'react';
import { api } from '../api';
import { Ring, SpeedWave } from '../components/ui';
import { Icon, P } from '../lib/icons';
import { formatEta, percent, splitBytes } from '../lib/format';
import { DROP_KEY, urlsFromDrop } from '../lib/links';
import { isActive } from '../lib/status';
import { useApp } from '../store/app';
import { useDownloads, useLive } from '../store/downloads';

/** Always-on-top mini window: island, total speed, the three busiest downloads. */
export function Mini() {
  const items = useDownloads((s) => s.items);
  const { totalSpeed, history } = useLive();
  const open = useApp((s) => s.open);
  const active = Object.values(items).filter(isActive).sort((a, b) => b.speed - a.speed);
  const size = active.reduce((a, d) => a + (d.size ?? 0), 0);
  const [num, unit] = splitBytes(totalSpeed);
  return (
    <main className="mini glass-strong" aria-label="Mini window" data-tauri-drag-region>
      <h1 className="sr-only">Downloads</h1>
      <div className="row gap8" data-tauri-drag-region>
        <span className="island sm"><Ring frac={size ? active.reduce((a, d) => a + d.downloaded, 0) / size : 1} size={16} sw={3.5} /><b>{active.length ? `${active.length} downloading` : 'Idle'}</b></span>
        <span className="grow" data-tauri-drag-region />
        <button className="icon-btn sq" aria-label="Pause all" title="Pause all" onClick={() => api.pauseAll()}><Icon d={P.pause} size={13} sw={2.4} /></button>
        <button className="icon-btn sq ghost" aria-label="Open main window" title="Open main window" onClick={() => open('main')}><Icon d={P.external} size={13} sw={2.2} /></button>
      </div>
      <div className="row gap12 mt10 end">
        <div className="row baseline gap5"><span className="grad-num f26">{num}</span><span className="f12 c2">{unit}/s</span></div>
        <SpeedWave samples={history.slice(-120)} w={160} h={30} fill={false} className="grow" />
      </div>
      <div className="col gap7 mt8">
        {active.slice(0, 3).map((d) => {
          const p = percent(d.downloaded, d.size);
          return (
            <div key={d.id}>
              <div className="row-between gap8 f115"><span className="ellipsis">{d.fileName}</span><span className="mono f11 c3 nowrap">{Math.floor(p)}% · {formatEta(d.etaSecs)}</span></div>
              <div className="bar thin mt4"><span className="bar-in tone-acc" style={{ width: `${p}%` }} /></div>
            </div>
          );
        })}
      </div>
    </main>
  );
}

/** Floating round dropzone: dropped links go to the main window for review; nothing is added unseen. */
export function Dropzone() {
  const [over, setOver] = useState(false);
  const [note, setNote] = useState('Drop links here');
  const open = useApp((s) => s.open);
  const onDrop = async (e: React.DragEvent) => {
    e.preventDefault();
    setOver(false);
    const urls = await urlsFromDrop(e.dataTransfer);
    if (urls.length) {
      localStorage.setItem(DROP_KEY, JSON.stringify(urls));
      open('main');
    }
    setNote(urls.length ? 'Review in the main window' : 'No links found');
    setTimeout(() => setNote('Drop links here'), 2500);
  };
  return (
    <div className="dropzone-win" data-tauri-drag-region>
      <button
        className={`dropzone glass-strong ${over ? 'over' : ''}`}
        aria-label="Dropzone: drop links here, or click to open the main window"
        onClick={() => open('main')}
        onDragOver={(e) => { e.preventDefault(); setOver(true); }}
        onDragLeave={() => setOver(false)}
        onDrop={onDrop}
      >
        <Icon d={P.download} size={30} sw={1.9} />
      </button>
      <span className="dz-note glass" role="status">{note}</span>
    </div>
  );
}
