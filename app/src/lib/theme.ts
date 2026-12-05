import { DEFAULT_UI, type UiPrefs } from '../api/types';
import { accentVars } from './color';
import { OS } from './os';

export const uiOf = (raw: unknown): UiPrefs => ({ ...DEFAULT_UI, ...(raw && typeof raw === 'object' ? raw : {}) });

const mq = (q: string) => typeof matchMedia === 'function' && matchMedia(q).matches;

/** Solid is forced by the OS (reduced transparency) or by the shell (software rendering, Remote Desktop). */
export const forcedSolid = () =>
  mq('(prefers-reduced-transparency: reduce)') ||
  new URLSearchParams(location.search).has('solid') ||
  !!(window as unknown as { __DM_SOLID__?: boolean }).__DM_SOLID__;

export function resolvedTheme(ui: UiPrefs): 'dark' | 'light' {
  return ui.theme === 'system' ? (mq('(prefers-color-scheme: light)') ? 'light' : 'dark') : ui.theme;
}

/** Push Settings.ui onto <html> as data attributes and CSS variables. */
export function applyUi(ui: UiPrefs) {
  const html = document.documentElement;
  const theme = resolvedTheme(ui);
  html.dataset.theme = theme;
  html.dataset.glass = ui.glass;
  html.dataset.density = ui.density;
  html.dataset.motion = ui.motion;
  html.dataset.winstyle = ui.windowStyle;
  html.dataset.os = OS;
  html.classList.add(OS);
  if (forcedSolid()) html.dataset.solid = '';
  else delete html.dataset.solid;
  for (const [k, v] of Object.entries(accentVars(ui.accent, theme === 'dark'))) html.style.setProperty(k, v);
  html.style.setProperty('--ts', String(ui.textSize / 13));
}
