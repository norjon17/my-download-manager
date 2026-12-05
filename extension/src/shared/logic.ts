// Pure logic (no browser APIs), unit-tested in test/logic.test.ts.

export interface Settings {
  captureEnabled: boolean;
  /** Downloads smaller than this (when the size is known) stay in the browser. */
  minSizeMB: number;
}
export const DEFAULT_SETTINGS: Settings = { captureEnabled: true, minSizeMB: 1 };

/** One AddRequest item of the `capture` message (CONTRACTS.md "Browser bridge"). */
export interface CaptureItem {
  url: string;
  fileName?: string;
  referrer?: string;
  headers: [string, string][];
}

export const isWebUrl = (url: string | undefined): url is string => !!url && /^(https?|ftp):/i.test(url);

/** Why a browser download stays in the browser, or null to offer it to the app. */
export function skipReason(url: string, size: number, s: Settings, altHeld: boolean): string | null {
  if (!s.captureEnabled) return 'disabled';
  if (altHeld) return 'alt';
  if (!isWebUrl(url)) return 'scheme'; // blob:, data:, file:…
  if (size > 0 && size < s.minSizeMB * 1024 * 1024) return 'small';
  return null;
}

export function cookieHeader(cookies: { name: string; value: string }[]): string | undefined {
  return cookies.length ? cookies.map((c) => `${c.name}=${c.value}`).join('; ') : undefined;
}

export function captureItem(o: { url: string; fileName?: string; referrer?: string; cookie?: string; userAgent?: string }): CaptureItem {
  const headers: [string, string][] = [];
  if (o.cookie) headers.push(['Cookie', o.cookie]);
  if (o.userAgent) headers.push(['User-Agent', o.userAgent]);
  return {
    url: o.url,
    ...(o.fileName ? { fileName: o.fileName } : {}),
    ...(isWebUrl(o.referrer) ? { referrer: o.referrer } : {}),
    headers,
  };
}

/** Last path segment of a local path (Firefox gives the full target path). */
export function baseName(path: string | undefined): string | undefined {
  return path?.split(/[\\/]/).pop() || undefined;
}

export function browserName(target: string, userAgent: string): string {
  if (target === 'firefox') return 'firefox';
  return /\bEdg\//.test(userAgent) ? 'edge' : 'chrome';
}

// ---- media sniffing -----------------------------------------------------------

export interface MediaEntry {
  url: string;
  kind: 'hls' | 'dash' | 'file';
  mime: string;
  /** Bytes, -1 when unknown. */
  size: number;
}

export const MIN_MEDIA_BYTES = 64 * 1024;
export const MAX_MEDIA_PER_TAB = 50;

const HLS_TYPES = ['application/vnd.apple.mpegurl', 'application/x-mpegurl', 'audio/mpegurl', 'audio/x-mpegurl'];

/** Classifies a response as media worth listing, from its URL and response headers. */
export function classifyMedia(url: string, headers: { name: string; value?: string }[]): MediaEntry | null {
  if (!/^https?:/i.test(url)) return null;
  const h = (n: string) => headers.find((x) => x.name.toLowerCase() === n)?.value ?? '';
  const mime = h('content-type').split(';')[0]!.trim().toLowerCase();
  let path: string;
  try {
    path = new URL(url).pathname.toLowerCase();
  } catch {
    return null;
  }
  if (HLS_TYPES.includes(mime) || path.endsWith('.m3u8')) return { url, kind: 'hls', mime, size: -1 };
  if (mime === 'application/dash+xml' || path.endsWith('.mpd')) return { url, kind: 'dash', mime, size: -1 };
  // Stream segments would flood the list; their manifest is listed instead.
  if (mime === 'video/mp2t' || mime === 'video/iso.segment' || /\.(ts|m4s)$/.test(path)) return null;
  const isMedia = mime.startsWith('video/') || mime.startsWith('audio/') || /\.(mp4|webm|m4a|mp3)$/.test(path);
  if (!isMedia) return null;
  // A 206 answer's length is one chunk; Content-Range carries the whole size.
  const total = Number(h('content-range').split('/')[1]);
  const size = total > 0 ? total : Number(h('content-length')) || -1;
  if (size >= 0 && size < MIN_MEDIA_BYTES) return null;
  return { url, kind: 'file', mime, size };
}

/** Same resource, ignoring the query (range/sequence params change per request). */
function mediaKey(url: string): string {
  const u = new URL(url);
  return u.origin + u.pathname;
}

/** New list with `e` added, or null when it is already listed. Bounded, newest kept. */
export function addMedia(list: MediaEntry[], e: MediaEntry): MediaEntry[] | null {
  const k = mediaKey(e.url);
  if (list.some((x) => mediaKey(x.url) === k)) return null;
  return [...list, e].slice(-MAX_MEDIA_PER_TAB);
}

/**
 * The page a video request came from. In the top frame use the tab's current URL: single-page
 * sites (YouTube) change videos with pushState, and `sender.url` keeps the URL the page loaded with.
 * Embedded players (sub-frames) keep their own frame URL.
 */
export function videoPage(frameId: number | undefined, frameUrl: string | undefined, tabUrl: string | undefined): string | undefined {
  return frameId === 0 && isWebUrl(tabUrl) ? tabUrl : frameUrl;
}
