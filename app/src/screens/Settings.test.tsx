import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { boot } from '../lib/boot';
import { SettingsScreen } from './Settings';

describe('Settings → Video → Components (mock backend)', () => {
  it('lists the built-in tools, checks for updates and resets', async () => {
    const stop = boot();
    render(<SettingsScreen section="Video" />);
    await act(() => new Promise((r) => setTimeout(r, 100)));
    expect(screen.getByText('ffmpeg + ffprobe')).toBeTruthy();
    expect(screen.getByRole('switch', { name: 'Update automatically' })).toBeTruthy();
    expect(screen.getByText(/Contacts GitHub only/)).toBeTruthy();
    expect(screen.queryByRole('button', { name: 'Reset to built-in' })).toBeNull();

    fireEvent.click(screen.getByRole('button', { name: 'Check for updates' }));
    await act(() => new Promise((r) => setTimeout(r, 600)));
    expect(screen.getByRole('status').textContent).toContain('yt-dlp updated to 2026.12.01');
    expect(screen.getByText('Updated copy')).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Reset to built-in' }));
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(screen.getByRole('status').textContent).toContain('built-in');
    expect(screen.queryByText('Updated copy')).toBeNull();
    stop();
  });
});
