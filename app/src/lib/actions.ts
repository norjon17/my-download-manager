import { api } from '../api';
import type { Id } from '../api/types';
import { useDownloads } from '../store/downloads';
import { isActive } from './status';

/** Space / context menu: pause what runs, resume what doesn't. */
export async function pauseResume(ids: Id[]) {
  const items = useDownloads.getState().items;
  const anyRunning = ids.some((id) => items[id] && (isActive(items[id]) || items[id].status === 'queued'));
  for (const id of ids) {
    const d = items[id];
    if (!d || d.status === 'completed') continue;
    if (anyRunning) {
      if (isActive(d) || d.status === 'queued') await api.pause(id);
    } else await api.resume(id);
  }
}
