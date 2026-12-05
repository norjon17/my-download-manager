import type { Download } from '../api/types';

export const dl = (p: Partial<Download>): Download => ({
  id: 1, url: 'https://releases.ubuntu.com/a.iso', kind: { type: 'file' }, fileName: 'a.iso', dir: '~/Downloads', path: null, category: 'Compressed',
  queueId: 1, status: 'downloading', size: 100, downloaded: 50, speed: 10, etaSecs: 5, activeConnections: 8, maxConnections: 8, speedLimit: null,
  resumable: true, error: null, description: null, referrer: null, addedAt: 0, finishedAt: null, segments: [], ...p,
});
