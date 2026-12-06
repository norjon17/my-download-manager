// Pull http(s)/ftp links out of pasted or dropped text, HTML or .txt lists.
const URL_RE = /\b(?:https?|ftp):\/\/[^\s<>"'`]+/gi;

export function extractUrls(text: string): string[] {
  const out = new Set<string>();
  for (const m of text.match(URL_RE) ?? []) {
    const url = m.replace(/[),.;:!?\]]+$/, '').replace(/&amp;/g, '&');
    try {
      out.add(new URL(url).href);
    } catch {
      /* not a url */
    }
  }
  return [...out];
}

/** A YouTube video, short, live or playlist page: it opens the Video dialog instead of a plain download. */
export function isYouTube(s: string): boolean {
  try {
    const u = new URL(s.trim());
    const host = u.hostname.toLowerCase().replace(/^(www|m|music)\./, '');
    if (!/^https?:$/.test(u.protocol)) return false;
    if (host === 'youtu.be') return u.pathname.length > 1;
    return host === 'youtube.com' && /^\/(watch|shorts\/|live\/|playlist|embed\/)/.test(u.pathname);
  } catch {
    return false;
  }
}

export const looksLikeUrl = (s: string) => extractUrls(s.trim()).length === 1 && /^\S+$/.test(s.trim());

/** Links from a DataTransfer: uri-list and plain text first; page HTML (which can hide links) only when neither exists. */
export async function urlsFromDrop(dt: DataTransfer): Promise<string[]> {
  const parts = [dt.getData('text/uri-list'), dt.getData('text/plain')];
  if (!parts.join('').trim()) parts.push(dt.getData('text/html'));
  for (const f of Array.from(dt.files)) {
    if (/\.(txt|url|csv)$/i.test(f.name) || f.type === 'text/plain') parts.push(await f.text());
  }
  return extractUrls(parts.join('\n'));
}

/** The dropzone window hands dropped links to the main window, which shows them for review. */
export const DROP_KEY = 'dm.drop.urls';
