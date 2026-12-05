import { useState } from 'react';
import { api } from '../api';
import type { Id } from '../api/types';
import { Modal } from '../components/ui';
import { hostOf } from '../lib/format';
import { useApp } from '../store/app';
import { useDownloads } from '../store/downloads';
import { AddDialog } from './AddDialog';
import { Progress } from './Progress';
import { SettingsScreen } from './Settings';
import { Video } from './Video';

/** In-app windows of the main window: dialogs, and in a browser every window the shell would open. */
export function Overlays() {
  const { overlay, set } = useApp();
  if (!overlay) return null;
  const close = () => set({ overlay: null });
  // Closing a capture dialog without accepting tells the browser to keep its own download.
  const closeCapture = (accepted = false) => {
    const cap = (overlay.kind === 'add' || overlay.kind === 'video') && overlay.capture;
    if (cap && !accepted) void api.answerCapture(cap.requestId, false);
    close();
  };
  switch (overlay.kind) {
    case 'progress':
      return <Modal label="Download details" width={760} height={560} onClose={close}><Progress id={overlay.id} onClose={close} /></Modal>;
    case 'settings':
      return <Modal label="Settings" width={1040} height={680} onClose={close}><SettingsScreen section={overlay.section} onClose={close} /></Modal>;
    case 'add':
      return <Modal label="Download file info" width={680} height={560} onClose={() => closeCapture()}><AddDialog url={overlay.url} capture={overlay.capture} onClose={closeCapture} /></Modal>;
    case 'video':
      return <Modal label="Download video" width={1040} height={660} onClose={() => closeCapture()}><Video url={overlay.url} capture={overlay.capture} tab={overlay.tab} onClose={closeCapture} /></Modal>;
    case 'links':
      return <Modal label="Links found" width={600} height={480} onClose={close}><LinkPicker urls={overlay.urls} onClose={close} /></Modal>;
    case 'confirm':
      return <ConfirmDelete ids={overlay.ids} deleteFile={overlay.deleteFile} onClose={close} />;
    case 'refresh':
      return <RefreshLink id={overlay.id} onClose={close} />;
    case 'limit':
      return <SpeedLimitDialog onClose={close} />;
  }
}

function ConfirmDelete({ ids, deleteFile, onClose }: { ids: Id[]; deleteFile: boolean; onClose: () => void }) {
  const [withFile, setWithFile] = useState(deleteFile);
  const items = useDownloads((s) => s.items);
  const n = ids.length;
  const go = async () => {
    for (const id of ids) await api.remove(id, withFile);
    useApp.setState({ selected: [] });
    onClose();
  };
  return (
    <Modal label="Delete downloads" width={440} height={230} onClose={onClose}>
      <div className="small-dialog">
        <h1>Delete {n === 1 ? `“${items[ids[0]]?.fileName ?? 'download'}”` : `${n} downloads`}?</h1>
        <p className="c3">They are removed from the list. Completed files stay on disk unless you tick the box.</p>
        <label className="check-row"><input type="checkbox" checked={withFile} onChange={(e) => setWithFile(e.target.checked)} />Also delete the file{n === 1 ? '' : 's'} from disk</label>
        <footer>
          <button className="btn ghost" onClick={onClose}>Cancel</button>
          <button className={withFile ? 'btn-danger' : 'btn-primary'} onClick={go}>{withFile ? 'Delete with file' : 'Delete'}</button>
        </footer>
      </div>
    </Modal>
  );
}

function RefreshLink({ id, onClose }: { id: Id; onClose: () => void }) {
  const d = useDownloads((s) => s.items[id]);
  const [url, setUrl] = useState('');
  const [err, setErr] = useState('');
  const go = async () => {
    try {
      await api.changeUrl(id, url.trim());
      onClose();
    } catch (e) {
      setErr(String(e));
    }
  };
  return (
    <Modal label="Refresh download link" width={520} height={250} onClose={onClose}>
      <form className="small-dialog" onSubmit={(e) => { e.preventDefault(); void go(); }}>
        <h1>Refresh link</h1>
        <p className="c3">Paste a fresh link for <b className="c1">{d?.fileName}</b> (from {d ? hostOf(d.url) : ''}). It must point to the same file.</p>
        <label className="field-label" htmlFor="refresh-url">New link</label>
        <input id="refresh-url" className="field mono" value={url} onChange={(e) => setUrl(e.target.value)} placeholder="https://…" autoFocus aria-invalid={!!err} aria-describedby={err ? 'refresh-err' : undefined} />
        {err && <p id="refresh-err" className="tone-bad" role="alert">{err}</p>}
        <footer>
          <button type="button" className="btn ghost" onClick={onClose}>Cancel</button>
          <button className="btn-primary" disabled={!url.trim()}>Use this link</button>
        </footer>
      </form>
    </Modal>
  );
}

/** Custom global speed limit (tray "Speed limit › Custom…"). */
function SpeedLimitDialog({ onClose }: { onClose: () => void }) {
  const { settings, saveSettings } = useApp();
  const [mb, setMb] = useState(settings?.speedLimit ? String(+(settings.speedLimit / 1048576).toFixed(2)) : '');
  const value = Number(mb);
  const ok = mb === '' || (isFinite(value) && value > 0);
  const save = async (limit: number | null) => {
    await saveSettings({ speedLimit: limit });
    onClose();
  };
  return (
    <Modal label="Custom speed limit" width={420} height={230} onClose={onClose}>
      <form className="small-dialog" onSubmit={(e) => { e.preventDefault(); if (ok) void save(mb === '' ? null : Math.round(value * 1048576)); }}>
        <h1>Global speed limit</h1>
        <p id="limit-hint" className={ok ? 'c3' : 'tone-bad'}>{ok ? 'Applies to all downloads together. Leave empty for no limit.' : 'Enter a number above 0, or leave it empty for no limit.'}</p>
        <label className="field-label" htmlFor="limit-mb">Maximum speed (MB/s)</label>
        <input id="limit-mb" className="field mono" inputMode="decimal" value={mb} onChange={(e) => setMb(e.target.value)} autoFocus aria-invalid={!ok} aria-describedby="limit-hint" />
        <footer>
          <button type="button" className="btn ghost" onClick={() => save(null)}>Turn off</button>
          <span className="grow" />
          <button type="button" className="btn ghost" onClick={onClose}>Cancel</button>
          <button className="btn-primary" disabled={!ok}>Save</button>
        </footer>
      </form>
    </Modal>
  );
}

/** Several links dropped/pasted at once: pick which to add. */
export function LinkPicker({ urls, onClose }: { urls: string[]; onClose: () => void }) {
  const [on, setOn] = useState(() => new Set(urls));
  const toggle = (u: string) => setOn((s) => { const n = new Set(s); if (n.has(u)) n.delete(u); else n.add(u); return n; });
  const add = async (start: boolean) => {
    for (const url of urls) if (on.has(url)) await api.addDownload({ url, start });
    onClose();
  };
  return (
    <div className="dialog-win">
      <div className="ambient dialog" />
      <div className="dialog-body glass-strong pad">
        <h1 className="dlg-title">{urls.length} links found</h1>
        <p className="c3 mt4">Pick the ones to download.</p>
        <div className="link-list" role="group" aria-label="Links">
          {urls.map((u) => (
            <label key={u} className="check-row link-row"><input type="checkbox" checked={on.has(u)} onChange={() => toggle(u)} /><span className="mono ellipsis">{u}</span></label>
          ))}
        </div>
        <footer className="dlg-foot">
          <button className="btn ghost" onClick={() => setOn(on.size ? new Set() : new Set(urls))}>{on.size ? 'Select none' : 'Select all'}</button>
          <span className="grow" />
          <button className="btn ghost" onClick={onClose}>Cancel</button>
          <button className="btn" disabled={!on.size} onClick={() => add(false)}>Download later</button>
          <button className="btn-primary" disabled={!on.size} onClick={() => add(true)}>Download {on.size}</button>
        </footer>
      </div>
    </div>
  );
}
