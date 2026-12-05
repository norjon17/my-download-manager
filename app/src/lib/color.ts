// Accent colour maths: the user picks any accent, we derive tints and a text colour
// that keeps WCAG AA (4.5:1) on both themes.
type RGB = [number, number, number];

export function hexToRgb(hex: string): RGB {
  const h = hex.replace('#', '');
  const f = h.length === 3 ? h.split('').map((c) => c + c).join('') : h;
  return [0, 2, 4].map((i) => parseInt(f.slice(i, i + 2), 16)) as RGB;
}

const toHex = (c: RGB) => '#' + c.map((v) => Math.round(v).toString(16).padStart(2, '0')).join('');

export function luminance([r, g, b]: RGB): number {
  const lin = (v: number) => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

export function contrast(a: string, b: string): number {
  const [x, y] = [luminance(hexToRgb(a)), luminance(hexToRgb(b))].sort((p, q) => q - p);
  return (x + 0.05) / (y + 0.05);
}

const mix = (a: RGB, b: RGB, t: number): RGB => [0, 1, 2].map((i) => a[i] + (b[i] - a[i]) * t) as RGB;

/** Move `fg` toward black/white until it reaches `min` (4.5:1 by default) on `bg`. */
export function readable(fg: string, bg: string, toward: 'black' | 'white', min = 4.5): string {
  const end: RGB = toward === 'black' ? [0, 0, 0] : [255, 255, 255];
  const start = hexToRgb(fg);
  for (let t = 0; t <= 1; t += 0.05) {
    const c = toHex(mix(start, end, t));
    if (contrast(c, bg) >= min) return c;
  }
  return toHex(end);
}

const rgba = (hex: string, a: number) => `rgba(${hexToRgb(hex).join(',')},${a})`;

/** CSS variables for an accent on a theme. Light theme swaps the default periwinkle for a deeper blue (mockups). */
export function accentVars(accent: string, dark: boolean): Record<string, string> {
  const acc = !dark && accent.toLowerCase() === '#6f8dff' ? '#3d6bff' : accent;
  // Worst surface text sits on: glass (or a card on glass) over the brightest/darkest ambient glow, not the plain sheet.
  const sheet = dark ? '#322e5f' : '#dedbfe';
  const toward = dark ? 'white' : 'black';
  const ink = '#0b0d14';
  // Filled buttons: white or near-black text, whichever reaches 4.5:1; mid-tone accents get a deeper fill under white text.
  const onAcc = contrast('#ffffff', acc) >= 4.5 ? '#ffffff' : contrast(ink, acc) >= 4.5 ? ink : '#ffffff';
  return {
    '--acc': acc,
    '--acc-btn': onAcc === '#ffffff' ? readable(acc, '#ffffff', 'black') : acc,
    '--acc-ink': readable(acc, sheet, toward),
    // Gradient numbers are large text (3:1); the second stop is the fixed cyan.
    '--acc-grad-ink': `linear-gradient(90deg, ${readable(acc, sheet, toward, 3)}, ${readable('#2fcbe6', sheet, toward, 3)})`,
    '--on-acc': onAcc,
    '--acc-sel': rgba(acc, dark ? 0.16 : 0.1),
    '--acc-hl': rgba(acc, dark ? 0.22 : 0.14),
    '--acc-ring': rgba(acc, dark ? 0.25 : 0.18),
    '--acc-fill-a': rgba(acc, dark ? 0.02 : 0.01),
    '--acc-fill-b': rgba(acc, dark ? 0.09 : 0.06),
    '--acc-38': rgba(acc, 0.38),
  };
}
