// Content script: the glass "Download video" pill over <video>, Alt+click bypass, link collection.
// Privacy: nothing leaves the page until the user clicks the pill or a menu item.
import { api } from './shared/api';
import { type MediaEntry, isWebUrl } from './shared/logic';

const send = (msg: object): Promise<unknown> => {
  try {
    return api.runtime.sendMessage(msg);
  } catch {
    return Promise.reject(new Error('extension reloaded, refresh the page'));
  }
};

// Alt+click leaves the next download to the browser (e.g. sites behind bot checks).
// isTrusted: a page must not be able to opt itself out of capture with synthetic clicks.
document.addEventListener('click', (e) => e.isTrusted && e.altKey && void send({ type: 'alt' }).catch(() => {}), true);

api.runtime.onMessage.addListener((msg: { type?: string; selection?: boolean }, _sender, reply) => {
  if (msg?.type !== 'links') return false;
  const sel = getSelection();
  const useSel = msg.selection && sel && !sel.isCollapsed;
  const urls = new Set<string>();
  for (const a of document.querySelectorAll<HTMLAnchorElement>('a[href]')) {
    if ((!useSel || sel.containsNode(a, true)) && isWebUrl(a.href)) urls.add(a.href.split('#')[0]!);
  }
  reply([...urls]);
  return false;
});

// ---- video pill ---------------------------------------------------------------------

const CSS = `
:host { all: initial; }
* { box-sizing: border-box; }
.wrap { font: 600 12px/1 Geist, 'Segoe UI Variable Text', system-ui, sans-serif; color: #fff; display: flex; flex-direction: column; align-items: flex-end; gap: 6px; }
.glass { background: rgba(24,25,34,0.70); -webkit-backdrop-filter: blur(36px) saturate(180%); backdrop-filter: blur(36px) saturate(180%);
  border: 1px solid rgba(255,255,255,0.13); box-shadow: 0 12px 32px -12px rgba(0,0,0,0.6); }
@media (prefers-reduced-transparency: reduce) { .glass { background: rgb(24,25,34); -webkit-backdrop-filter: none; backdrop-filter: none; } }
.pill { display: flex; height: 32px; border-radius: 16px; overflow: hidden; }
button { font: inherit; color: inherit; background: none; border: 0; cursor: pointer; display: flex; align-items: center; gap: 8px; }
button:hover { background: rgba(255,255,255,0.08); }
button:focus-visible { outline: 2px solid #6f8dff; outline-offset: -2px; }
.main { padding: 0 8px 0 10px; }
.more { padding: 0 10px 0 6px; border-left: 1px solid rgba(255,255,255,0.13); }
[role=menu] { width: 260px; padding: 6px; border-radius: 10px; }
[role=menu][hidden] { display: none; }
.head { font-size: 10px; letter-spacing: 0.08em; color: rgba(255,255,255,0.55); padding: 4px 8px 6px; }
[role=menuitem] { width: 100%; min-height: 26px; border-radius: 6px; padding: 0 8px; font-weight: 500; font-size: 12.5px; }
[role=menuitem] span:first-child { flex: 1; text-align: left; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
.dim { font: 400 11px 'Geist Mono', ui-monospace, monospace; color: rgba(255,255,255,0.6); }
.status { padding: 6px 10px; border-radius: 8px; font-weight: 500; }
.status:empty { display: none; }
`;

const ICON = `<svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="#6f8dff" stroke-width="2.4" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="M12 4v12m0 0l-5-5m5 5l5-5M5 20h14"/></svg>`;
const CHEVRON = `<svg width="12" height="12" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" aria-hidden="true"><path d="M6 9l6 6 6-6"/></svg>`;

const host = document.createElement('dm-video-pill');
host.style.cssText = 'all:initial;position:fixed;z-index:2147483647;display:none;transform:translateX(-100%)';
const root = host.attachShadow({ mode: 'closed' });
root.innerHTML = `<style>${CSS}</style>
<div class="wrap">
  <div class="pill glass">
    <button class="main" type="button">${ICON}Download video</button>
    <button class="more" type="button" aria-label="More download options" aria-haspopup="menu" aria-expanded="false">${CHEVRON}</button>
  </div>
  <div class="glass" role="menu" aria-label="Download options" hidden></div>
  <div class="status glass" role="status" aria-live="polite"></div>
</div>`;
const $ = <T extends Element>(s: string) => root.querySelector<T>(s)!;
const menu = $<HTMLDivElement>('[role=menu]');
const more = $<HTMLButtonElement>('.more');
const status = $<HTMLDivElement>('.status');

let current: HTMLVideoElement | null = null;
let hideTimer: ReturnType<typeof setTimeout> | undefined;

function videoAt(x: number, y: number): HTMLVideoElement | null {
  for (const v of document.querySelectorAll('video')) {
    const r = v.getBoundingClientRect();
    if (r.width >= 160 && r.height >= 90 && x >= r.left && x <= r.right && y >= r.top && y <= r.bottom) return v;
  }
  return null;
}

function place(v: HTMLVideoElement): void {
  const r = v.getBoundingClientRect();
  host.style.left = `${Math.min(r.right, innerWidth) - 12}px`;
  host.style.top = `${Math.max(r.top, 0) + 12}px`;
}

function show(v: HTMLVideoElement): void {
  clearTimeout(hideTimer);
  if (!host.isConnected) document.documentElement.append(host);
  current = v;
  place(v);
  host.style.display = 'block';
}

function hide(): void {
  if (!menu.hidden) return;
  host.style.display = 'none';
  current = null;
}

let frame = 0;
document.addEventListener(
  'pointermove',
  (e) => {
    if (frame) return;
    frame = requestAnimationFrame(() => {
      frame = 0;
      if (e.target === host) return clearTimeout(hideTimer);
      const v = videoAt(e.clientX, e.clientY);
      if (v) show(v);
      else if (current) {
        clearTimeout(hideTimer);
        hideTimer = setTimeout(hide, 1200);
      }
    });
  },
  { capture: true, passive: true },
);
addEventListener('scroll', () => current && place(current), { capture: true, passive: true });

function setStatus(text: string): void {
  status.textContent = text;
  setTimeout(() => status.textContent === text && (status.textContent = ''), 4000);
}

async function capture(streamUrl?: string): Promise<void> {
  closeMenu();
  setStatus('Sending to Download Manager…');
  try {
    const r = (await send({ type: 'capture-video', ...(streamUrl ? { streamUrl } : {}) })) as { ok?: boolean; error?: string } | undefined;
    setStatus(r?.ok ? 'Opened in Download Manager' : `Not sent: ${r?.error ?? 'no answer'}`);
  } catch (e) {
    setStatus(`Not sent: ${(e as Error).message}`);
  }
}

function closeMenu(): void {
  menu.hidden = true;
  more.setAttribute('aria-expanded', 'false');
}

function menuItem(label: string, detail: string, onClick: () => void): HTMLButtonElement {
  const b = document.createElement('button');
  b.type = 'button';
  b.setAttribute('role', 'menuitem');
  b.tabIndex = -1;
  const l = document.createElement('span');
  l.textContent = label;
  const d = document.createElement('span');
  d.className = 'dim';
  d.textContent = detail;
  b.append(l, d);
  b.addEventListener('click', onClick);
  return b;
}

const sizeText = (n: number) => (n > 0 ? `${(n / 1048576).toFixed(n < 10485760 ? 1 : 0)} MB` : '');
function nameOf(url: string): string {
  const last = new URL(url).pathname.split('/').pop() || url;
  try {
    return decodeURIComponent(last).slice(0, 60);
  } catch {
    return last.slice(0, 60);
  }
}

async function openMenu(): Promise<void> {
  // Lists what the background already saw on the network; no request is made.
  const found = ((await send({ type: 'media-list' }).catch(() => [])) as MediaEntry[]) ?? [];
  const head = document.createElement('div');
  head.className = 'head';
  head.textContent = 'DOWNLOAD';
  const items = [
    menuItem('Choose quality in the app…', '', () => void capture()),
    ...found
      .slice(-8)
      .reverse()
      .map((m) => menuItem(m.kind === 'file' ? nameOf(m.url) : `${m.kind.toUpperCase()} stream`, m.kind === 'file' ? sizeText(m.size) : nameOf(m.url), () => void capture(m.url))),
  ];
  menu.replaceChildren(head, ...items);
  menu.hidden = false;
  more.setAttribute('aria-expanded', 'true');
  items[0]!.focus();
}

document.addEventListener('pointerdown', (e) => e.target !== host && !menu.hidden && closeMenu(), true);
$<HTMLButtonElement>('.main').addEventListener('click', () => void capture());
more.addEventListener('click', () => (menu.hidden ? void openMenu() : closeMenu()));
root.addEventListener('keydown', (e) => {
  const ev = e as KeyboardEvent;
  if (ev.key === 'Escape') {
    closeMenu();
    more.focus();
  } else if (!menu.hidden && (ev.key === 'ArrowDown' || ev.key === 'ArrowUp')) {
    ev.preventDefault();
    const list = [...menu.querySelectorAll<HTMLButtonElement>('[role=menuitem]')];
    const i = list.indexOf(root.activeElement as HTMLButtonElement);
    list[(i + (ev.key === 'ArrowDown' ? 1 : -1) + list.length) % list.length]?.focus();
  }
});
