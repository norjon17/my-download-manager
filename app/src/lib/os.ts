export type Os = 'windows' | 'macos' | 'linux';

/** `?os=` overrides detection so every platform's chrome can be previewed in a browser. */
export function detectOs(): Os {
  const q = new URLSearchParams(location.search).get('os');
  if (q === 'windows' || q === 'macos' || q === 'linux') return q;
  const ua = `${navigator.userAgent} ${navigator.platform}`;
  if (/Mac|iPhone|iPad/i.test(ua)) return 'macos';
  if (/Win/i.test(ua)) return 'windows';
  return 'linux';
}

export const OS = typeof navigator === 'undefined' ? 'windows' : detectOs();
export const isMac = OS === 'macos';
export const mod = isMac ? '⌘' : 'Ctrl';
/** "⌘K" on macOS, "Ctrl K" elsewhere (mockup). */
export const kbd = (key: string) => (isMac ? `⌘${key}` : `Ctrl ${key}`);
export const sep = OS === 'windows' ? '\\' : '/';
