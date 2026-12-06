import { useEffect, useState } from 'react';
import { api } from '../api';
import type { CaptureRequest, ProbeInfo } from '../api/types';
import { FileIcon, TrafficLights, WinControls, rovingKeys } from '../components/ui';
import { Icon, P } from '../lib/icons';
import { formatAdded, formatBytes, hostOf } from '../lib/format';
import { isYouTube, looksLikeUrl } from '../lib/links';
import { samePath, splitPath } from '../lib/paths';
import { typeKey } from '../lib/status';
import { useApp } from '../store/app';
import { useDownloads } from '../store/downloads';

type When = 'now' | 'tonight' | 'after';

/** "name.ext" -> "name (1).ext" */
export function renamed(name: string, taken: (n: string) => boolean): string {
  const dot = name.lastIndexOf('.');
  const [base, ext] = dot > 0 ? [name.slice(0, dot), name.slice(dot)] : [name, ''];
  for (let i = 1; ; i++) if (!taken(`${base} (${i})${ext}`)) return `${base} (${i})${ext}`;
}

/** Capture dialog ("Download file info") and New download: same form, fed by probe_url. */
export function AddDialog({ url: initialUrl, capture, onClose }: { url?: string; capture?: CaptureRequest; onClose: (accepted: boolean) => void }) {
  const { settings, queues, saveSettings, set } = useApp();
  const items = useDownloads((s) => s.items);
  const first = capture?.items[0];
  const [url, setUrl] = useState(first?.url ?? initialUrl ?? '');
  const [probe, setProbe] = useState<ProbeInfo | null>(null);
  const [probing, setProbing] = useState(false);
  const [error, setError] = useState('');
  const [category, setCategory] = useState('');
  const [dir, setDir] = useState('');
  const [fileName, setFileName] = useState('');
  const [remember, setRemember] = useState(true);
  const [description, setDescription] = useState(first?.description ?? '');
  const [when, setWhen] = useState<When>('now');
  const [dupOk, setDupOk] = useState(false);
  const [busy, setBusy] = useState(false);

  // New download with no link: take one from the clipboard if it holds one.
  useEffect(() => {
    if (capture || initialUrl) return;
    api.readClipboard().then((t) => t && looksLikeUrl(t) && setUrl((u) => u || t.trim()), () => {});
  }, [capture, initialUrl]);

  useEffect(() => {
    setProbe(null);
    setError('');
    if (!url.trim()) return;
    setProbing(true);
    const t = setTimeout(() => {
      // Same as a YouTube capture from the browser: pick Video or MP3 in the Video dialog.
      if (!capture && isYouTube(url)) return set({ overlay: { kind: 'video', url: url.trim() } });
      api.probeUrl(url.trim()).then(
        (p) => {
          setProbe(p);
          setCategory(p.category);
          const [d, n] = splitPath(p.suggestedPath);
          setDir(d);
          setFileName(first?.fileName && !capture?.media ? first.fileName : n);
          setDupOk(false);
          setProbing(false);
        },
        (e) => { setError(String(e)); setProbing(false); },
      );
    }, capture ? 0 : 400);
    return () => clearTimeout(t);
  }, [url, capture, first, set]);

  const cats = settings?.categories ?? [];
  const catDir = (name: string) => cats.find((c) => c.name === name)?.dir ?? settings?.downloadDir ?? '';
  const tonight = queues.find((q) => q.schedule);
  const mainQ = queues.find((q) => !q.schedule) ?? queues[0];
  const active = Object.values(items).filter((d) => d.status === 'downloading').length;
  const dup = probe?.duplicateOf?.fileName === fileName && !dupOk ? probe.duplicateOf : null;
  const conns = settings?.connections ?? 8;

  const copy = {
    now: ['Start download', P.download, `Starts immediately with ${conns} connections`],
    tonight: [`Schedule for ${tonight?.schedule?.start ?? '01:00'}`, P.clock, `Joins the ${tonight?.name ?? 'Tonight'} queue · starts ${tonight?.schedule?.start ?? ''}`],
    after: ['Add to queue', P.queue, active ? `Starts when ${active} active download${active === 1 ? '' : 's'} finish` : 'Starts next in the main queue'],
  }[when];

  const submit = async (start: boolean) => {
    if (!probe) return;
    setBusy(true);
    try {
      if (remember && dir && !samePath(dir, catDir(category)) && settings) {
        await saveSettings({ categories: cats.map((c) => (c.name === category ? { ...c, dir } : c)) });
      }
      const reqs = capture?.items.length ? capture.items : [{ url: url.trim(), start: true }];
      for (const [i, r] of reqs.entries()) {
        await api.addDownload({
          ...r,
          url: i === 0 ? url.trim() : r.url,
          fileName: i === 0 ? fileName : r.fileName ?? null,
          dir, category: i === 0 ? category : null,
          queueId: when === 'tonight' ? tonight?.id ?? null : mainQ?.id ?? null,
          start,
          description: description || null,
          referrer: r.referrer ?? null,
        });
      }
      if (capture) await api.answerCapture(capture.requestId, true);
      onClose(true);
    } catch (e) {
      setError(String(e));
      setBusy(false);
    }
  };

  const cancel = () => onClose(false);
  const typeCol = `var(--t-${typeKey(category)})`;

  return (
    <div className="dialog-win add-win">
      <div className="ambient dialog" />
      <form className="dialog-body glass-strong pad add-form" aria-label="Download file info" onSubmit={(e) => { e.preventDefault(); void submit(true); }}>
        <div className="titlebar slim" data-tauri-drag-region>
          <TrafficLights buttons={['close', 'min']} onClose={cancel} />
          <span className="grow" data-tauri-drag-region />
          <WinControls buttons={['min', 'close']} onClose={cancel} className="edge" />
        </div>
        <header className="row gap14 mt4">
          <FileIcon name={fileName || 'file'} category={category || 'Other'} size="xl" />
          <div className="grow min0">
            <h1 className="dlg-title">{capture ? 'Download file info' : 'New download'}</h1>
            <div className="f12 c3 mt3 row gap6">
              <Icon d={P.globe} size={13} sw={2} />
              {capture ? `From ${capture.browser ?? 'browser'} · ${hostOf(url)}` : url ? hostOf(url) : 'Paste or type a link'}
              {capture && capture.items.length > 1 && ` · and ${capture.items.length - 1} more file${capture.items.length > 2 ? 's' : ''}`}
            </div>
          </div>
        </header>

        <div className="col gap10 mt14">
          <div>
            <label className="field-label" htmlFor="cap-url">URL</label>
            <input id="cap-url" className="field mono" value={url} aria-invalid={!!error} aria-describedby={error ? 'cap-err' : undefined} readOnly={!!capture} autoFocus={!capture} placeholder="https://…" onChange={(e) => setUrl(e.target.value)} />
          </div>
          <div>
            <label className="field-label" htmlFor="cap-name">File name</label>
            <input id="cap-name" className="field" value={fileName} disabled={!probe} spellCheck={false} onChange={(e) => { setFileName(e.target.value); setDupOk(false); }} />
          </div>
          <div className="row gap10">
            <div className="w170">
              <label className="field-label" htmlFor="cap-cat">Category</label>
              <span className="select-wrap">
                <span className="cat-dot" style={{ background: typeCol }} aria-hidden="true" />
                <select id="cap-cat" className="field select" value={category} disabled={!probe} onChange={(e) => {
                  // A folder the user picked stays; only the category's own folder follows the category.
                  if (samePath(dir, catDir(category))) setDir(catDir(e.target.value));
                  setCategory(e.target.value);
                }}>
                  {cats.map((c) => <option key={c.name}>{c.name}</option>)}
                </select>
                <Icon d={P.chevron} size={12} sw={2} className="select-chev" />
              </span>
            </div>
            <div className="grow min0">
              <label className="field-label" htmlFor="cap-dir">Folder</label>
              <div className="row gap6">
                <input id="cap-dir" className="field mono grow min0" value={dir} disabled={!probe} onChange={(e) => setDir(e.target.value)} />
                <button type="button" className="btn sm" disabled={!probe} onClick={async () => { const f = await api.pickFolder(); if (f) setDir(f); }}>
                  <Icon d={P.folder} size={13} sw={1.9} />Browse
                </button>
              </div>
            </div>
          </div>
          <label className="check-row c2 f12"><input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />Remember this folder for {category || 'this category'}</label>
          <div>
            <label className="field-label" htmlFor="cap-desc">Description <span className="fw400">(optional)</span></label>
            <input id="cap-desc" className="field" placeholder="Add a note to find this later" value={description} onChange={(e) => setDescription(e.target.value)} />
          </div>
        </div>

        <div className="info-strip mt12" role="status">
          {probing ? <span className="c3">Checking size and resume support…</span> : error ? <span id="cap-err" className="tone-bad" role="alert">{error}</span> : probe ? (
            <>
              <span>Size <b className="mono c1 fw500">{formatBytes(probe.size)}</b></span>
              <span>Resumable <b className={probe.resumable ? 'tone-ok' : 'tone-warn'}>{probe.resumable ? 'Yes' : 'No'}</b></span>
              <span>{probe.resumable ? conns : 1} connection{probe.resumable && conns > 1 ? 's' : ''}</span>
              <span className="grow" />
              <span className="c3">{probe.resumable ? 'Server supports ranges' : 'No range support'}</span>
            </>
          ) : <span className="c3">Paste a link to see its size.</span>}
        </div>

        {dup && (
          <div role="status" className="dup-warn mt10">
            <Icon d={P.warn} size={18} sw={2} color="var(--warn)" />
            <span className="grow">A file with this name was downloaded {formatAdded(dup.finishedAt ?? dup.addedAt).replace(/^Today/, 'today at')}.</span>
            <button type="button" onClick={() => { setFileName(renamed(fileName, (n) => Object.values(items).some((d) => d.fileName === n))); setDupOk(true); }}>Rename</button>
            <button type="button" onClick={() => setDupOk(true)}>Overwrite</button>
            <button type="button" onClick={() => { void api.openFile(dup.id); cancel(); }}>Open existing</button>
          </div>
        )}

        <div className="row gap12 mt12">
          <span id="cap-when" className="field-label w36 mb0">When</span>
          <div role="radiogroup" aria-labelledby="cap-when" className="when-group" onKeyDown={rovingKeys}>
            {(['now', 'tonight', 'after'] as When[]).filter((w) => w !== 'tonight' || tonight).map((w) => (
              <button type="button" key={w} role="radio" aria-checked={when === w} tabIndex={when === w ? 0 : -1} onClick={() => setWhen(w)}>
                <Icon d={w === 'now' ? P.play : w === 'tonight' ? P.moon : P.queue} size={13} sw={2} />
                {w === 'now' ? 'Start now' : w === 'tonight' ? `${tonight?.name ?? 'Tonight'} ${tonight?.schedule?.start ?? ''}` : 'After current downloads'}
              </button>
            ))}
          </div>
        </div>

        <footer className="dlg-foot mt-auto">
          <span className="f115 c3">{copy[2]}</span>
          <span className="grow" />
          <button type="button" className="btn ghost" onClick={cancel}>Cancel</button>
          <button type="button" className="btn" disabled={!probe || busy} onClick={() => submit(false)}>Download later</button>
          <button className="btn-primary" disabled={!probe || busy || !fileName.trim()}>
            <Icon d={copy[1]} size={15} sw={2.2} />{copy[0]}
          </button>
        </footer>
      </form>
    </div>
  );
}
