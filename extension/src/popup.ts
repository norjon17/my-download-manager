// Popup: connection status, recent downloads, capture toggle, "Open app".
import { api, nativeRequest } from './shared/api';
import { DEFAULT_SETTINGS, type Settings } from './shared/logic';

const $ = <T extends HTMLElement>(id: string) => document.getElementById(id) as T;
const statusEl = $('status');
const statusText = $('status-text');
const capture = $<HTMLInputElement>('capture');
const minSize = $<HTMLInputElement>('minsize');
const recent = $<HTMLUListElement>('recent');

interface Row {
  fileName: string;
  status: string;
  size?: number | null;
  downloaded?: number;
}

function setStatus(text: string, cls: 'ok' | 'bad' | ''): void {
  statusText.textContent = text;
  statusEl.className = cls;
}

function li(text: string, detail?: string): HTMLLIElement {
  const el = document.createElement('li');
  const name = document.createElement('span');
  name.className = 'name';
  name.textContent = text;
  el.append(name);
  if (detail === undefined) el.className = 'empty';
  else {
    const st = document.createElement('span');
    st.className = 'st';
    st.textContent = detail;
    el.append(st);
  }
  return el;
}

async function refresh(): Promise<void> {
  try {
    const ping = await nativeRequest({ type: 'ping' }, 10_000);
    if (!ping.app) {
      setStatus('App not running', 'bad');
      recent.replaceChildren(li('Start the app to see downloads'));
      return;
    }
    setStatus(`Connected · v${String(ping.version ?? '?')}`, 'ok');
    const list = await nativeRequest({ type: 'list' }, 15_000);
    const rows = (list.ok && Array.isArray(list.downloads) ? list.downloads : []) as Row[];
    recent.replaceChildren(
      ...(rows.length
        ? rows.slice(0, 8).map((r) => {
            const pct = r.size && r.status !== 'completed' ? ` ${Math.floor(((r.downloaded ?? 0) / r.size) * 100)}%` : '';
            return li(r.fileName, r.status + pct);
          })
        : [li('No downloads yet')]),
    );
  } catch (e) {
    setStatus(`Host not installed: ${(e as Error).message}`, 'bad');
    recent.replaceChildren(li('Install or start the app once to connect'));
  }
}

void (async () => {
  const s = (await api.storage.local.get(DEFAULT_SETTINGS)) as Settings;
  capture.checked = s.captureEnabled;
  minSize.value = String(s.minSizeMB);
})();
capture.addEventListener('change', () => void api.storage.local.set({ captureEnabled: capture.checked }));
minSize.addEventListener('change', () => {
  const n = Number(minSize.value);
  if (Number.isFinite(n) && n >= 0) void api.storage.local.set({ minSizeMB: n });
});
$('open').addEventListener('click', () => {
  setStatus('Opening the app…', '');
  void nativeRequest({ type: 'open' }, 10_000)
    .then((r) => (r.ok ? setTimeout(() => void refresh(), 2000) : setStatus(`Cannot open: ${r.error ?? ''}`, 'bad')))
    .catch((e: Error) => setStatus(`Cannot open: ${e.message}`, 'bad'));
});
void refresh();
