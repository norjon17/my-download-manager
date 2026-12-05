import { act, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { DownloadTable } from '../screens/DownloadTable';
import { useApp } from '../store/app';
import { useDownloads } from '../store/downloads';
import { dl } from './fixtures';

// Performance budget: the list stays virtualised at 10,000 downloads (jsdom: an 800 px viewport, see setup.ts).
describe('DownloadTable at 10,000 downloads', () => {
  it('keeps the DOM under 100 rows and renders and updates in reasonable time', () => {
    useApp.setState({ view: 'all', category: null, queueId: null, selected: [], anchor: null });
    const list = Array.from({ length: 10_000 }, (_, i) =>
      dl({ id: i + 1, fileName: `bulk-${i}.bin`, status: i % 3 ? 'paused' : 'downloading', addedAt: i }),
    );
    useDownloads.getState().setAll(list);

    let t = performance.now();
    render(<DownloadTable />);
    const first = performance.now() - t;
    const rows = screen.getAllByRole('row');
    expect(rows.length).toBeGreaterThan(5);
    expect(rows.length).toBeLessThan(100);
    expect(first).toBeLessThan(2000); // generous: jsdom on a slow CI runner

    // A 4 Hz progress tick for every active download must not re-render the world.
    const ticks = list.filter((d) => d.status === 'downloading').map((d) => ({
      id: d.id, downloaded: 75, size: 100, speed: 1, etaSecs: 1, activeConnections: 8, segments: [],
    }));
    t = performance.now();
    act(() => useDownloads.getState().apply({ type: 'progress', totalSpeed: 1, ticks }));
    expect(performance.now() - t).toBeLessThan(1000);
    expect(screen.getAllByRole('row').length).toBeLessThan(100);
  });
});
