import type { Download } from '../api/types';
import { hostOf } from './format';

export type Tone = 'acc' | 'warn' | 'muted' | 'ok' | 'bad';

/** Status = colour + icon + text. */
export function statusView(d: Download): { label: string; tone: Tone; icon: string } {
  switch (d.status) {
    case 'downloading':
      return { label: 'Downloading', tone: 'acc', icon: 'M12 4v12m0 0l-5-5m5 5l5-5M5 20h14' };
    case 'converting':
      return { label: 'Converting', tone: 'acc', icon: 'M4 7h13l-3-3M20 17H7l3 3' };
    case 'paused':
      return { label: 'Paused', tone: 'warn', icon: 'M8 5v14M16 5v14' };
    case 'queued':
      return { label: 'Queued', tone: 'muted', icon: 'M12 7v5l3 2M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z' };
    case 'completed':
      return { label: 'Completed', tone: 'ok', icon: 'M5 12.5l4.5 4.5L19 7.5' };
    case 'failed':
      return { label: d.error ? `Failed · ${d.error}` : 'Failed', tone: 'bad', icon: 'M12 8v5m0 3h.01M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18z' };
  }
}

export const isActive = (d: Download) => d.status === 'downloading' || d.status === 'converting';

/** Second line under the file name: "releases.ubuntu.com · 8 connections" */
export function subline(d: Download): string {
  const parts = [d.url.startsWith('file:') ? 'local file' : hostOf(d.url)];
  if (d.kind.type === 'media') parts.push(d.kind.choice.mode === 'audio' ? `audio · ${d.kind.choice.format}` : 'video');
  if (d.status === 'downloading' && d.activeConnections) parts.push(`${d.activeConnections} connection${d.activeConnections === 1 ? '' : 's'}`);
  if (d.status === 'paused' && d.resumable) parts.push('resumable');
  if (d.description) parts.push(d.description);
  return parts.join(' · ');
}

export type TypeKey = 'video' | 'music' | 'docs' | 'zip' | 'app' | 'other';
const TYPE: Record<string, TypeKey> = { Video: 'video', Music: 'music', Documents: 'docs', Compressed: 'zip', Programs: 'app' };
export const typeKey = (category: string): TypeKey => TYPE[category] ?? 'other';
export const extOf = (name: string) => (name.includes('.') ? name.split('.').pop()!.slice(0, 4).toUpperCase() : 'FILE');
