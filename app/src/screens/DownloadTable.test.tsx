import { act, fireEvent, render, screen } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import { dl } from '../test/fixtures';
import { useApp } from '../store/app';
import { useDownloads } from '../store/downloads';
import { DownloadTable } from './DownloadTable';

describe('DownloadTable', () => {
  beforeEach(() => {
    useApp.setState({ view: 'all', category: null, queueId: null, selected: [], anchor: null });
    useDownloads.getState().setAll([
      dl({ id: 1, fileName: 'ubuntu.iso', status: 'downloading', addedAt: 3 }),
      dl({ id: 2, fileName: 'report.pdf', category: 'Documents', status: 'completed', downloaded: 100, addedAt: 2 }),
      dl({ id: 3, fileName: 'data.tar.gz', status: 'failed', error: 'connection reset', addedAt: 1 }),
    ]);
  });

  it('renders a row per download with its status text', () => {
    render(<DownloadTable />);
    const rows = screen.getAllByRole('row');
    expect(rows.map((r) => r.textContent)).toEqual([
      expect.stringContaining('ubuntu.iso'),
      expect.stringContaining('report.pdf'),
      expect.stringContaining('data.tar.gz'),
    ]);
    expect(rows[0].textContent).toContain('Downloading');
    expect(rows[1].textContent).toContain('Completed');
    expect(rows[2].textContent).toContain('Failed · connection reset');
  });

  it('updates live from progress events and supports selection', () => {
    render(<DownloadTable />);
    act(() => useDownloads.getState().apply({ type: 'progress', totalSpeed: 1, ticks: [{ id: 1, downloaded: 75, size: 100, speed: 1, etaSecs: 3, activeConnections: 4, segments: [] }] }));
    expect(screen.getAllByRole('row')[0].textContent).toContain('75%');
    fireEvent.click(screen.getAllByRole('row')[0]);
    fireEvent.click(screen.getAllByRole('row')[2], { shiftKey: true });
    expect(useApp.getState().selected).toEqual([1, 2, 3]);
    fireEvent.keyDown(screen.getByRole('grid'), { key: 'ArrowDown' });
    expect(useApp.getState().selected).toEqual([2]);
  });

  it('filters by view', () => {
    act(() => useApp.setState({ view: 'completed' }));
    render(<DownloadTable />);
    expect(screen.getAllByRole('row')).toHaveLength(1);
  });
});
