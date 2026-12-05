import { create } from 'zustand';
import type { CoreEvent, Download, Id } from '../api/types';

/** Download items. Progress ticks (4 Hz) are merged into the items they belong to. */
interface DownloadsState {
  items: Record<Id, Download>;
  /** Downloads that just completed, for toasts (main window only). */
  finished: Download[];
  setAll(list: Download[]): void;
  apply(e: CoreEvent): void;
  dismissFinished(id: Id): void;
}

export const useDownloads = create<DownloadsState>((set) => ({
  items: {},
  finished: [],
  setAll: (list) => set({ items: Object.fromEntries(list.map((d) => [d.id, d])) }),
  dismissFinished: (id) => set((s) => ({ finished: s.finished.filter((d) => d.id !== id) })),
  apply: (e) =>
    set((s) => {
      switch (e.type) {
        case 'added':
          return { items: { ...s.items, [e.download.id]: e.download } };
        case 'updated': {
          const was = s.items[e.download.id];
          const finished = was && was.status !== 'completed' && e.download.status === 'completed' ? [...s.finished, e.download].slice(-3) : s.finished;
          return { items: { ...s.items, [e.download.id]: e.download }, finished };
        }
        case 'removed': {
          const items = { ...s.items };
          delete items[e.id];
          return { items };
        }
        case 'progress': {
          if (!e.ticks.length) return s;
          const items = { ...s.items };
          for (const t of e.ticks) if (items[t.id]) items[t.id] = { ...items[t.id], ...t };
          return { items };
        }
        default:
          return s;
      }
    }),
}));

export const HISTORY = 240; // 60 s at 4 Hz

/** Live totals, kept apart from the items so the speed panel can tick without touching rows. */
interface LiveState {
  totalSpeed: number;
  history: number[];
  /** per-download speed history, for the Progress window chart */
  perId: Record<Id, number[]>;
  apply(e: CoreEvent): void;
}

export const useLive = create<LiveState>((set) => ({
  totalSpeed: 0,
  history: [],
  perId: {},
  apply: (e) => {
    if (e.type !== 'progress') return;
    set((s) => {
      const perId: Record<Id, number[]> = {};
      for (const t of e.ticks) perId[t.id] = [...(s.perId[t.id] ?? []), t.speed].slice(-HISTORY);
      return { totalSpeed: e.totalSpeed, history: [...s.history, e.totalSpeed].slice(-HISTORY), perId: { ...s.perId, ...perId } };
    });
  },
}));
