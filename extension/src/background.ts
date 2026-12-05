// Background: download capture, context menus, media sniffing, toolbar badge.
// Capture flow inspired by Prism's extension (MIT): hold -> ask the app -> cancel only if accepted.
import { TARGET, api, nativeRequest } from './shared/api';
import {
  type CaptureItem,
  DEFAULT_SETTINGS,
  type MediaEntry,
  type Settings,
  addMedia,
  baseName,
  browserName,
  captureItem,
  classifyMedia,
  cookieHeader,
  isWebUrl,
  skipReason,
  videoPage,
} from './shared/logic';

const BROWSER = browserName(TARGET, navigator.userAgent);
/** The app's Capture dialog waits up to 120 s. */
const ASK_TIMEOUT_MS = 130_000;
const MAX_LINKS = 2000;

// ---- helpers -------------------------------------------------------------------

async function getSettings(): Promise<Settings> {
  return (await api.storage.local.get(DEFAULT_SETTINGS)) as Settings;
}

async function altHeld(): Promise<boolean> {
  const { altUntil = 0 } = (await api.storage.session.get('altUntil')) as { altUntil?: number };
  return Date.now() < altUntil;
}

/** Cookie store of the download/tab: containers and private windows have their own. */
function storeFor(incognito: boolean, cookieStoreId?: string): string | undefined {
  return cookieStoreId ?? (incognito ? (TARGET === 'firefox' ? 'firefox-private' : '1') : undefined);
}

async function cookiesFor(url: string, storeId?: string): Promise<string | undefined> {
  try {
    return cookieHeader(await api.cookies.getAll({ url, ...(storeId ? { storeId } : {}) }));
  } catch {
    return undefined;
  }
}

async function item(url: string, o: { fileName?: string; referrer?: string; storeId?: string }): Promise<CaptureItem> {
  const cookie = await cookiesFor(url, o.storeId);
  return captureItem({ url, ...o, ...(cookie ? { cookie } : {}), userAgent: navigator.userAgent });
}

/** Sends a capture; resolves to the app's reply, or an error reply (never throws). */
async function sendCapture(items: CaptureItem[], media: boolean): Promise<{ ok: boolean; accepted?: boolean; error?: string }> {
  try {
    return await nativeRequest({ type: 'capture', ask: true, media, browser: BROWSER, items }, ASK_TIMEOUT_MS);
  } catch (e) {
    return { ok: false, error: String((e as Error)?.message ?? e) };
  }
}

function flagError(tabId: number | undefined, error: string | undefined): void {
  if (tabId === undefined || tabId < 0) return;
  void api.action.setBadgeText({ tabId, text: '!' }).catch(() => {});
  void api.action.setTitle({ tabId, title: `Download Manager: ${error ?? 'failed'}` }).catch(() => {});
}

async function cancelAndErase(id: number): Promise<void> {
  await api.downloads.cancel(id).catch(() => {});
  await api.downloads.erase({ id }).catch(() => {});
}

// ---- download capture (fail open) ------------------------------------------------

type Item = chrome.downloads.DownloadItem & { cookieStoreId?: string };

/** The capture item for a browser download, or null when it stays in the browser. */
async function prepare(d: Item): Promise<CaptureItem | null> {
  if (d.byExtensionId === api.runtime.id) return null;
  const url = d.finalUrl || d.url;
  const size = d.totalBytes > 0 ? d.totalBytes : d.fileSize > 0 ? d.fileSize : -1;
  if (skipReason(url, size, await getSettings(), await altHeld())) return null;
  const fileName = baseName(d.filename);
  const storeId = storeFor(d.incognito, d.cookieStoreId);
  return item(url, {
    ...(fileName ? { fileName } : {}),
    ...(d.referrer ? { referrer: d.referrer } : {}),
    ...(storeId ? { storeId } : {}),
  });
}

async function accepted(it: CaptureItem): Promise<boolean> {
  const r = await sendCapture([it], false);
  return r.ok && r.accepted === true;
}

if (api.downloads.onDeterminingFilename) {
  // Chromium: the download waits until suggest() is called.
  api.downloads.onDeterminingFilename.addListener((d, suggest) => {
    void (async () => {
      try {
        const it = await prepare(d);
        // Cancel before releasing, so no Save-As dialog appears.
        if (it && (await accepted(it))) await cancelAndErase(d.id);
      } catch {
        /* fail open */
      }
      try {
        suggest();
      } catch {
        /* the download is gone */
      }
    })();
    return true;
  });
} else {
  // Firefox: no onDeterminingFilename, so pause the started download while asking.
  api.downloads.onCreated.addListener((d) => {
    void (async () => {
      if (d.state !== 'in_progress') return;
      let paused = false;
      try {
        const it = await prepare(d);
        if (!it) return;
        paused = await api.downloads.pause(d.id).then(() => true, () => false);
        if (await accepted(it)) return await cancelAndErase(d.id);
      } catch {
        /* fail open */
      }
      if (paused) await api.downloads.resume(d.id).catch(() => {});
    })();
  });
}

// ---- context menus ------------------------------------------------------------

const TITLE = 'Download with Download Manager';
api.contextMenus.removeAll(() => {
  api.contextMenus.create({ id: 'dm-link', title: TITLE, contexts: ['link'] });
  api.contextMenus.create({ id: 'dm-media', title: TITLE, contexts: ['image', 'video', 'audio'] });
  api.contextMenus.create({ id: 'dm-page', title: TITLE, contexts: ['page'] });
  api.contextMenus.create({ id: 'dm-all', title: 'Download all links…', contexts: ['page', 'selection'] });
});

api.contextMenus.onClicked.addListener((info, tab) => {
  void (async () => {
    const storeId = storeFor(tab?.incognito ?? false, (tab as { cookieStoreId?: string } | undefined)?.cookieStoreId);
    const page = info.frameUrl || info.pageUrl;
    const o = { referrer: page, ...(storeId ? { storeId } : {}) };
    let r: Awaited<ReturnType<typeof sendCapture>>;
    if (info.menuItemId === 'dm-link' && isWebUrl(info.linkUrl)) {
      r = await sendCapture([await item(info.linkUrl, o)], false);
    } else if (info.menuItemId === 'dm-media' && isWebUrl(info.srcUrl)) {
      r = await sendCapture([await item(info.srcUrl, o)], false);
    } else if (info.menuItemId === 'dm-all' && tab?.id !== undefined) {
      const links: unknown = await api.tabs
        .sendMessage(tab.id, { type: 'links', selection: !!info.selectionText }, { frameId: info.frameId ?? 0 })
        .catch(() => []);
      const urls = (Array.isArray(links) ? links : []).filter(isWebUrl).slice(0, MAX_LINKS);
      if (!urls.length) return flagError(tab.id, 'no links found on this page');
      // The page picks these links, so only same-origin ones get cookies; otherwise a hostile page
      // could make us send another site's SameSite=Strict cookies (CSRF via GET).
      // shortcut: same-origin is stricter than same-site (CDN subdomains lose cookies); use a PSL if users hit it.
      // shortcut: one cookie lookup per origin, not per path; fine for "all links" lists.
      const pageOrigin = isWebUrl(page) ? new URL(page).origin : undefined;
      const jar = new Map<string, Promise<string | undefined>>();
      const items = await Promise.all(
        urls.map(async (url) => {
          const origin = new URL(url).origin;
          if (origin === pageOrigin && !jar.has(origin)) jar.set(origin, cookiesFor(url, storeId));
          const cookie = origin === pageOrigin ? await jar.get(origin) : undefined;
          return captureItem({ url, referrer: page, ...(cookie ? { cookie } : {}), userAgent: navigator.userAgent });
        }),
      );
      r = await sendCapture(items, false);
    } else if (isWebUrl(page)) {
      // The page itself, or a blob:/MSE player: the app looks the page up (Video dialog).
      r = await sendCapture([await item(page, { ...(storeId ? { storeId } : {}) })], true);
    } else {
      return;
    }
    if (!r.ok) flagError(tab?.id, r.error);
  })();
});

// ---- media sniffing (observe only, nothing is sent until the user clicks) ---------

const media = new Map<number, MediaEntry[]>();
// The service worker may restart: reload the per-tab lists kept in storage.session.
const ready = api.storage.session.get(null).then((all) => {
  for (const [k, v] of Object.entries(all)) if (k.startsWith('media:')) media.set(Number(k.slice(6)), v as MediaEntry[]);
});

function badge(tabId: number, n: number): void {
  void api.action.setBadgeText({ tabId, text: n ? String(n) : '' }).catch(() => {});
}
void api.action.setBadgeBackgroundColor({ color: '#6f8dff' });

async function record(tabId: number, e: MediaEntry): Promise<void> {
  await ready;
  const list = addMedia(media.get(tabId) ?? [], e);
  if (!list) return;
  media.set(tabId, list);
  badge(tabId, list.length);
  await api.storage.session.set({ [`media:${tabId}`]: list });
}

async function forget(tabId: number): Promise<void> {
  await ready;
  media.delete(tabId);
  badge(tabId, 0);
  await api.storage.session.remove(`media:${tabId}`);
}

api.webRequest.onHeadersReceived.addListener(
  (d) => {
    if (d.tabId < 0) return;
    const run = d.type === 'main_frame' ? forget(d.tabId) : Promise.resolve();
    const e = classifyMedia(d.url, d.responseHeaders ?? []);
    void run.then(() => (e ? record(d.tabId, e) : undefined)).catch(() => {});
  },
  { urls: ['<all_urls>'], types: ['main_frame', 'sub_frame', 'media', 'xmlhttprequest', 'object', 'other'] },
  ['responseHeaders'],
);
api.tabs.onRemoved.addListener((tabId) => void forget(tabId).catch(() => {}));

// ---- messages from the content script ---------------------------------------------

api.runtime.onMessage.addListener((msg: { type?: string; streamUrl?: string }, sender, reply) => {
  const tabId = sender.tab?.id;
  if (sender.id !== api.runtime.id || tabId === undefined) return false;
  if (msg?.type === 'alt') {
    void api.storage.session.set({ altUntil: Date.now() + 5000 });
    return false;
  }
  if (msg?.type === 'media-list') {
    void ready.then(() => reply(media.get(tabId) ?? []));
    return true;
  }
  if (msg?.type === 'capture-video') {
    void (async () => {
      // Trust only what the browser tells us: the tab's or frame's URL, or a stream we saw in this tab.
      const page = videoPage(sender.frameId, sender.url, sender.tab?.url);
      await ready;
      const stream = msg.streamUrl ? media.get(tabId)?.find((m) => m.url === msg.streamUrl)?.url : undefined;
      const url = stream ?? page;
      if (!isWebUrl(url) || (msg.streamUrl && !stream)) return reply({ ok: false, error: 'not allowed' });
      const storeId = storeFor(sender.tab?.incognito ?? false, (sender.tab as { cookieStoreId?: string }).cookieStoreId);
      // A stream's referrer is its page; an embedded player's is the tab's page.
      const referrer = stream ? page : sender.tab?.url !== page ? sender.tab?.url : undefined;
      const it = await item(url, { ...(referrer ? { referrer } : {}), ...(storeId ? { storeId } : {}) });
      reply(await sendCapture([it], true));
    })();
    return true;
  }
  return false;
});
