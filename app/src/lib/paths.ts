/** "C:\a\b.zip" -> ["C:\a", "b.zip"]; a root keeps its separator ("C:\", "/"). */
export function splitPath(p: string): [string, string] {
  const i = Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\'));
  if (i < 0) return ['', p];
  const dir = p.slice(0, i);
  return [dir === '' || /^[A-Za-z]:$/.test(dir) ? p.slice(0, i + 1) : dir, p.slice(i + 1)];
}

/** Same folder, ignoring trailing separators; Windows paths also ignore case and slash direction. */
export function samePath(a: string, b: string): boolean {
  const norm = (p: string) => {
    const s = p.replace(/[\\/]+$/, '');
    return /^[A-Za-z]:|\\/.test(p) ? s.replace(/\//g, '\\').toLowerCase() : s;
  };
  return norm(a) === norm(b);
}
