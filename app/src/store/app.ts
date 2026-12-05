import { create } from 'zustand';
import { api, inTauri } from '../api';
import type { AfterDone, BrowserStatus, CaptureRequest, Id, Queue, Settings, UiPrefs } from '../api/types';
import { uiOf } from '../lib/theme';

export type View = 'all' | 'active' | 'queued' | 'completed' | 'failed';
export type SortKey = 'added' | 'name' | 'size';

export type Overlay =
  | { kind: 'progress'; id: Id }
  | { kind: 'settings'; section?: string }
  | { kind: 'add'; url?: string; capture?: CaptureRequest }
  | { kind: 'video'; url?: string; capture?: CaptureRequest; tab?: 'video' | 'audio' | 'convert' }
  | { kind: 'links'; urls: string[] }
  | { kind: 'confirm'; ids: Id[]; deleteFile: boolean }
  | { kind: 'refresh'; id: Id }
  | { kind: 'limit' };

interface AppState {
  settings: Settings | null;
  ui: UiPrefs;
  queues: Queue[];
  browser: BrowserStatus | null;
  view: View;
  category: string | null;
  queueId: Id | null;
  sort: SortKey;
  selected: Id[];
  anchor: Id | null;
  overlay: Overlay | null;
  commandOpen: boolean;
  captures: CaptureRequest[];
  afterDone: { action: AfterDone; until: number } | null;
  /** One-line toast, e.g. "yt-dlp updated to 2026.12.01". */
  notice: string | null;
  set(p: Partial<AppState>): void;
  saveSettings(patch: Partial<Settings>): Promise<void>;
  saveUi(patch: Partial<UiPrefs>): Promise<void>;
  open(label: string, overlay?: Overlay): void;
}

export const useApp = create<AppState>((set, get) => ({
  settings: null,
  ui: uiOf(null),
  queues: [],
  browser: null,
  view: 'all',
  category: null,
  queueId: null,
  sort: 'added',
  selected: [],
  anchor: null,
  overlay: null,
  commandOpen: false,
  captures: [],
  afterDone: null,
  notice: null,
  set: (p) => set(p),
  saveSettings: async (patch) => {
    const cur = get().settings;
    if (!cur) return;
    const next = { ...cur, ...patch };
    set({ settings: next, ui: uiOf(next.ui) }); // optimistic; SettingsChanged confirms
    await api.setSettings(next);
  },
  saveUi: (patch) => get().saveSettings({ ui: { ...get().ui, ...patch } }),
  /** Open a window by its Tauri label; in a browser (or for dialogs the shell has no window for) use an overlay. */
  open: (label, overlay) => {
    const shellWindow = /^(progress-\d+|capture-[\w-]+|settings|video|mini|dropzone|main)$/.test(label);
    if (inTauri && shellWindow) {
      // Separate windows can't take props: hand over the few they need through localStorage (same origin).
      if (overlay?.kind === 'settings' && overlay.section) localStorage.setItem('dm.settings.section', overlay.section);
      if (overlay?.kind === 'video') localStorage.setItem('dm.video.open', JSON.stringify({ url: overlay.url, tab: overlay.tab }));
      void api.openWindow(label);
    } else if (label === 'mini' || label === 'dropzone') {
      window.open(`#/${label}`, label, label === 'mini' ? 'width=340,height=300' : 'width=160,height=160');
    } else if (overlay) set({ overlay });
  },
}));
