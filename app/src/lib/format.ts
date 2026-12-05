// Formatting for sizes, speeds and times. Binary units (1024), IDM-style labels.
const UNITS = ['B', 'KB', 'MB', 'GB', 'TB'];

/** [value, unit], three significant digits: 5.69 GB, 86.0 MB, 412 MB. */
export function splitBytes(n: number): [string, string] {
  if (n < 1000) return [String(Math.round(n)), 'B'];
  let v = n;
  let i = 0;
  while (v >= 999.5 && i < UNITS.length - 1) {
    v /= 1024;
    i++;
  }
  return [v >= 99.95 ? v.toFixed(0) : v >= 9.995 ? v.toFixed(1) : v.toFixed(2), UNITS[i]];
}

export const formatBytes = (n: number | null | undefined) => (n == null ? '—' : splitBytes(n).join(' '));
export const formatSpeed = (bps: number) => formatBytes(bps) + '/s';

export function formatEta(secs: number | null | undefined): string {
  if (secs == null || !isFinite(secs)) return '—';
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return `${s}s`;
  if (s < 3600) return `${Math.floor(s / 60)}m ${s % 60}s`;
  if (s < 86400) return `${Math.floor(s / 3600)}h ${Math.floor((s % 3600) / 60)}m`;
  return `${Math.floor(s / 86400)}d ${Math.floor((s % 86400) / 3600)}h`;
}

const pad = (n: number) => String(n).padStart(2, '0');
export const clock = (d: Date) => `${pad(d.getHours())}:${pad(d.getMinutes())}`;

/** "10:52": local time when `etaSecs` from `now` has passed. */
export const doneBy = (etaSecs: number, now = Date.now()) => clock(new Date(now + etaSecs * 1000));

const sameDay = (a: Date, b: Date) => a.toDateString() === b.toDateString();
export function formatAdded(ms: number, now = Date.now()): string {
  const d = new Date(ms);
  const today = new Date(now);
  if (sameDay(d, today)) return `Today ${clock(d)}`;
  if (sameDay(d, new Date(now - 86_400_000))) return 'Yesterday';
  const opts: Intl.DateTimeFormatOptions = { month: 'short', day: 'numeric' };
  if (d.getFullYear() !== today.getFullYear()) opts.year = 'numeric';
  return d.toLocaleDateString('en-US', opts);
}

/** "Saturday evening" */
export function partOfDay(d = new Date()): string {
  const h = d.getHours();
  const part = h < 5 ? 'night' : h < 12 ? 'morning' : h < 17 ? 'afternoon' : h < 21 ? 'evening' : 'night';
  return `${d.toLocaleDateString('en-US', { weekday: 'long' })} ${part}`;
}

export const percent = (done: number, size: number | null) => (size ? Math.min(100, (done / size) * 100) : 0);

export function formatDuration(secs: number | null): string {
  if (secs == null) return '—';
  const s = Math.round(secs);
  const h = Math.floor(s / 3600);
  return h ? `${h}:${pad(Math.floor((s % 3600) / 60))}:${pad(s % 60)}` : `${Math.floor(s / 60)}:${pad(s % 60)}`;
}

export const hostOf = (url: string) => {
  try {
    return new URL(url).hostname;
  } catch {
    return url;
  }
};
