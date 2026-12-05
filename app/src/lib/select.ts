import type { Download, Id } from '../api/types';
import type { SortKey, View } from '../store/app';
import { isActive } from './status';

export const inView = (d: Download, view: View) =>
  view === 'all' ||
  (view === 'active' && isActive(d)) ||
  (view === 'queued' && d.status === 'queued') ||
  (view === 'completed' && d.status === 'completed') ||
  (view === 'failed' && d.status === 'failed');

export function visible(items: Record<Id, Download>, f: { view: View; category: string | null; queueId: Id | null; sort: SortKey }): Download[] {
  const list = Object.values(items).filter(
    (d) => inView(d, f.view) && (f.category == null || d.category === f.category) && (f.queueId == null || d.queueId === f.queueId),
  );
  const by: Record<SortKey, (a: Download, b: Download) => number> = {
    added: (a, b) => b.addedAt - a.addedAt,
    name: (a, b) => a.fileName.localeCompare(b.fileName),
    size: (a, b) => (b.size ?? 0) - (a.size ?? 0),
  };
  return list.sort(by[f.sort]);
}

export function counts(items: Record<Id, Download>) {
  const c = { all: 0, active: 0, queued: 0, completed: 0, failed: 0, cat: {} as Record<string, number>, catBytes: {} as Record<string, number> };
  for (const d of Object.values(items)) {
    c.all++;
    if (isActive(d)) c.active++;
    if (d.status === 'queued') c.queued++;
    if (d.status === 'completed') c.completed++;
    if (d.status === 'failed') c.failed++;
    c.cat[d.category] = (c.cat[d.category] ?? 0) + 1;
    c.catBytes[d.category] = (c.catBytes[d.category] ?? 0) + d.downloaded;
  }
  return c;
}

/** Island pill: active count, overall fraction, and the longest ETA ("all done by"). */
export function island(items: Record<Id, Download>) {
  const active = Object.values(items).filter(isActive);
  const size = active.reduce((a, d) => a + (d.size ?? 0), 0);
  const done = active.reduce((a, d) => a + d.downloaded, 0);
  const etas = active.map((d) => d.etaSecs);
  return {
    n: active.length,
    frac: size ? done / size : 0,
    maxEta: etas.length && etas.every((e) => e != null) ? Math.max(...(etas as number[])) : null,
    connections: active.reduce((a, d) => a + d.activeConnections, 0),
  };
}
