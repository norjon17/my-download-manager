import { useEffect, useId, useRef, type ReactNode } from 'react';
import { windowAction } from '../api';
import { OS } from '../lib/os';
import { extOf, typeKey } from '../lib/status';
import { useApp } from '../store/app';
import { HISTORY } from '../store/downloads';

type Btn = 'min' | 'max' | 'close';
const LABEL: Record<Btn, string> = { min: 'Minimize', max: 'Maximize', close: 'Close' };
const act = (b: Btn, onClose?: () => void) => () =>
  b === 'close' && onClose ? onClose() : void windowAction(b === 'min' ? 'minimize' : b === 'max' ? 'maximize' : 'close');

const usePlatform = () => useApp((s) => s.ui.windowStyle) === 'platform';

/** macOS traffic lights (left side). Renders nothing on other systems or with "Unified" window style. */
export function TrafficLights({ buttons = ['close', 'min', 'max'], onClose }: { buttons?: Btn[]; onClose?: () => void }) {
  if (!(usePlatform() && OS === 'macos')) return null;
  const color: Record<Btn, string> = { close: 'var(--traffic-red)', min: 'var(--traffic-yellow)', max: 'var(--traffic-green)' };
  return (
    <div className="traffic">
      {(['close', 'min', 'max'] as Btn[]).map((b) => (
        <button key={b} aria-label={LABEL[b]} disabled={!buttons.includes(b)} style={{ background: buttons.includes(b) ? color[b] : 'var(--line2)' }} onClick={act(b, onClose)} />
      ))}
    </div>
  );
}

const GLYPH: Record<'win' | 'linux' | 'unified', Record<Btn, ReactNode>> = {
  win: {
    min: <path d="M0 5h10" stroke="currentColor" />,
    max: <rect x="0.5" y="0.5" width="9" height="9" rx="1.5" fill="none" stroke="currentColor" />,
    close: <path d="M0 0l10 10M10 0L0 10" stroke="currentColor" />,
  },
  linux: {
    min: <path d="M2 7h6" stroke="currentColor" strokeWidth="1.5" />,
    max: <rect x="2" y="2" width="6" height="6" fill="none" stroke="currentColor" strokeWidth="1.5" />,
    close: <path d="M2.5 2.5l5 5M7.5 2.5l-5 5" stroke="currentColor" strokeWidth="1.5" />,
  },
  unified: {
    min: <path d="M2 5h6" stroke="currentColor" strokeWidth="1.4" />,
    max: <rect x="2" y="2" width="6" height="6" rx="1" fill="none" stroke="currentColor" strokeWidth="1.4" />,
    close: <path d="M2.5 2.5l5 5M7.5 2.5l-5 5" stroke="currentColor" strokeWidth="1.4" />,
  },
};

/** Windows caption buttons / GNOME round buttons / unified glass buttons (right side). */
export function WinControls({ buttons = ['min', 'max', 'close'], onClose, className = '' }: { buttons?: Btn[]; onClose?: () => void; className?: string }) {
  const platform = usePlatform();
  if (platform && OS === 'macos') return null;
  const kind = !platform ? 'unified' : OS === 'windows' ? 'win' : 'linux';
  return (
    <div className={`winctl winctl-${kind} ${className}`}>
      {buttons.map((b) => (
        <button key={b} aria-label={LABEL[b]} className={b} onClick={act(b, onClose)}>
          <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">{GLYPH[kind][b]}</svg>
        </button>
      ))}
    </div>
  );
}

/** Paper-style file icon with a coloured extension band. */
export function FileIcon({ name, category, size = 'md' }: { name: string; category: string; size?: 'sm' | 'md' | 'lg' | 'xl' }) {
  return (
    <span className={`file-icon ${size}`} aria-hidden="true">
      <span className="paper" />
      <span className="band" style={{ background: `var(--band-${typeKey(category)})` }}>{extOf(name)}</span>
    </span>
  );
}

/** The dark/light "island" pill with a progress ring. */
export function Ring({ frac, size = 22, sw = 3 }: { frac: number; size?: number; sw?: number }) {
  const c = 2 * Math.PI * 9;
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <circle cx="12" cy="12" r="9" fill="none" stroke="var(--island-track)" strokeWidth={sw} />
      <circle cx="12" cy="12" r="9" fill="none" stroke="var(--acc)" strokeWidth={sw} strokeDasharray={`${Math.max(0.01, frac) * c} ${c}`} strokeLinecap="round" transform="rotate(-90 12 12)" />
    </svg>
  );
}

const reducedMotion = () => useApp.getState().ui.motion === 'reduced' || (typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches);

/** With reduced motion, live visuals (speed wave, connection bars) refresh every 5 s instead of at 4 Hz. */
export function useCalm<T>(value: T): T {
  const last = useRef({ value, at: 0 });
  const now = Date.now();
  if (!reducedMotion() || now - last.current.at >= 5000) last.current = { value, at: now };
  return last.current.value;
}

/** Arrow/Home/End keys for a tablist or radiogroup of buttons: move focus and select (selection follows focus). */
export function rovingKeys(e: React.KeyboardEvent<HTMLElement>) {
  const keys: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };
  if (!(e.key in keys) && e.key !== 'Home' && e.key !== 'End') return;
  const items = [...e.currentTarget.querySelectorAll<HTMLElement>('[role=tab]:not(:disabled), [role=radio]:not(:disabled)')];
  const i = items.indexOf(document.activeElement as HTMLElement);
  if (i < 0) return;
  e.preventDefault();
  const next = items[e.key === 'Home' ? 0 : e.key === 'End' ? items.length - 1 : (i + keys[e.key] + items.length) % items.length];
  next.focus();
  next.click();
}

/** Keyboard for a role=menu popup: focus the first item, arrows/Home/End move, Escape or Tab closes, focus goes back to the opener. */
export function useMenu(ref: React.RefObject<HTMLElement | null>, onClose: () => void) {
  useEffect(() => {
    const opener = document.activeElement as HTMLElement | null;
    ref.current?.querySelector<HTMLElement>('button:not(:disabled)')?.focus();
    return () => {
      // Only restore when focus would otherwise be lost (an item that ran may have moved it, e.g. into a dialog).
      if (!document.activeElement || document.activeElement === document.body || ref.current?.contains(document.activeElement)) opener?.focus?.();
    };
  }, [ref]);
  return (e: React.KeyboardEvent) => {
    const btns = [...(ref.current?.querySelectorAll<HTMLElement>('button:not(:disabled)') ?? [])];
    const i = btns.indexOf(document.activeElement as HTMLElement);
    if (e.key === 'Escape' || e.key === 'Tab') {
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); }
      onClose();
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp' || e.key === 'Home' || e.key === 'End') {
      e.preventDefault();
      const j = e.key === 'Home' ? 0 : e.key === 'End' ? btns.length - 1 : (i + (e.key === 'ArrowDown' ? 1 : btns.length - 1)) % btns.length;
      btns[j]?.focus();
    }
  };
}

/** Smooth area chart of the last HISTORY samples, newest on the right. */
export function SpeedWave({ samples: live, w, h, fill = true, grid = false, className }: { samples: number[]; w: number; h: number; fill?: boolean; grid?: boolean; className?: string }) {
  const samples = useCalm(live);
  const id = useId();
  const peak = Math.max(1, ...samples) * 1.15;
  const step = w / (HISTORY - 1);
  const x0 = w - (samples.length - 1) * step;
  const pts = samples.map((v, i) => [x0 + i * step, h - 2 - (v / peak) * (h - 6)] as const);
  let line = '';
  pts.forEach(([x, y], i) => {
    if (i === 0) line = `M${x.toFixed(1)} ${y.toFixed(1)}`;
    else {
      const [px, py] = pts[i - 1];
      line += ` Q${px.toFixed(1)} ${py.toFixed(1)} ${((px + x) / 2).toFixed(1)} ${((py + y) / 2).toFixed(1)}`;
    }
  });
  if (pts.length > 1) line += ` L${pts[pts.length - 1][0].toFixed(1)} ${pts[pts.length - 1][1].toFixed(1)}`;
  return (
    <svg className={className} width="100%" height={h} viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-hidden="true">
      <defs>
        <linearGradient id={id} x1="0" y1="0" x2="0" y2="1">
          <stop offset="0" stopColor="var(--acc)" stopOpacity="0.36" />
          <stop offset="1" stopColor="var(--acc)" stopOpacity="0" />
        </linearGradient>
      </defs>
      {grid && <path d={`M0 ${h / 3}h${w}M0 ${(2 * h) / 3}h${w}`} stroke="var(--line)" strokeWidth="1" />}
      {pts.length > 1 && fill && <path d={`${line} L${w} ${h} L${pts[0][0]} ${h}Z`} fill={`url(#${id})`} />}
      {pts.length > 1 && <path d={line} fill="none" stroke="var(--acc)" strokeWidth="2" vectorEffect="non-scaling-stroke" />}
    </svg>
  );
}

export function Switch({ on, onChange, label }: { on: boolean; onChange: (v: boolean) => void; label: string }) {
  return (
    <button role="switch" aria-checked={on} aria-label={label} className={`switch ${on ? 'on' : ''}`} onClick={() => onChange(!on)}>
      <span />
    </button>
  );
}

/** Segmented control (aria-pressed buttons in a well). */
export function Segmented<T extends string | number>({ value, options, onChange, label, className = '' }: { value: T; options: [T, ReactNode][]; onChange: (v: T) => void; label: string; className?: string }) {
  return (
    <span role="group" aria-label={label} className={`segmented ${className}`}>
      {options.map(([v, text]) => (
        <button key={String(v)} aria-pressed={v === value} onClick={() => onChange(v)}>
          {text}
        </button>
      ))}
    </span>
  );
}

export function Chips<T extends string>({ value, options, onChange, label }: { value: T; options: [T, string][]; onChange: (v: T) => void; label: string }) {
  return (
    <span role="group" aria-label={label} className="chips">
      {options.map(([v, text]) => (
        <button key={v} className="chip" aria-pressed={v === value} onClick={() => onChange(v)}>
          {text}
        </button>
      ))}
    </span>
  );
}

/** A window drawn as a modal overlay when the shell has no separate window for it (browser / dialogs). */
export function Modal({ children, onClose, width, height, label }: { children: ReactNode; onClose: () => void; width: number; height: number; label: string }) {
  const ref = useRef<HTMLDivElement>(null);
  // Focus moves into the dialog and back to where it was on close.
  useEffect(() => {
    const prev = document.activeElement as HTMLElement | null;
    const el = ref.current;
    if (el && !el.contains(document.activeElement)) (el.querySelector<HTMLElement>('[autofocus], input:not([readonly]), select, textarea, [role=tab], .btn-primary') ?? el).focus();
    return () => prev?.focus?.();
  }, []);
  // Keep Tab inside the dialog.
  const trap = (e: React.KeyboardEvent) => {
    if (e.key === 'Escape') return onClose();
    if (e.key !== 'Tab' || !ref.current) return;
    const f = [...ref.current.querySelectorAll<HTMLElement>('button:not(:disabled), input:not(:disabled), select:not(:disabled), textarea, [tabindex="0"]')].filter((x) => x.tabIndex >= 0);
    if (!f.length) return;
    const [first, last] = [f[0], f[f.length - 1]];
    if (e.shiftKey && document.activeElement === first) { e.preventDefault(); last.focus(); }
    else if (!e.shiftKey && document.activeElement === last) { e.preventDefault(); first.focus(); }
  };
  return (
    <div className="modal-scrim" onMouseDown={(e) => e.target === e.currentTarget && onClose()} onKeyDown={trap}>
      <div ref={ref} tabIndex={-1} role="dialog" aria-modal="true" aria-label={label} className="modal-frame" style={{ width, height }}>
        {children}
      </div>
    </div>
  );
}
