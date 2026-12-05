import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { api } from '../api';
import { boot } from '../lib/boot';
import { useApp } from '../store/app';
import { Video } from './Video';

const settle = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));
const download = () => screen.getAllByRole('button').find((b) => b.className === 'btn-primary')!;

describe('Video dialog (mock backend)', () => {
  it('one video: sends the typed name without extension and remembers the folder', async () => {
    const stop = boot();
    const add = vi.spyOn(api, 'addDownload');
    render(<Video url="https://media.university.edu/watch?v=lec07" onClose={() => {}} />);
    await settle(900); // mock inspect

    const name = screen.getByLabelText('File name') as HTMLInputElement;
    expect(name.value).toBe('Lecture 07 — Distributed systems');
    fireEvent.change(name, { target: { value: 'My lecture.MP4' } });

    const dir = screen.getByLabelText('Save to') as HTMLInputElement;
    fireEvent.change(dir, { target: { value: 'D:\\Lectures' } });
    expect((screen.getByLabelText(/Remember this folder for Video/) as HTMLInputElement).checked).toBe(true);

    // Switching mode keeps the typed folder; settings arriving later don't reset it either.
    fireEvent.click(screen.getByRole('tab', { name: /Audio only/ }));
    expect(dir.value).toBe('D:\\Lectures');
    expect(screen.getByLabelText(/Remember this folder for Music/)).toBeTruthy();
    expect(screen.getByText('.mp3')).toBeTruthy();
    fireEvent.click(screen.getByRole('tab', { name: 'Video' }));
    await act(() => useApp.getState().saveUi({ video: { container: 'mkv', audioFormat: 'mp3', kbps: 192 } }));
    expect(dir.value).toBe('D:\\Lectures');

    fireEvent.click(download());
    await settle(50);
    expect(add).toHaveBeenCalledTimes(1);
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ fileName: 'My lecture', dir: 'D:\\Lectures', category: 'Video' }));
    expect(useApp.getState().settings?.categories.find((c) => c.name === 'Video')?.dir).toBe('D:\\Lectures');
    add.mockRestore();
    stop();
  });

  it('playlist: no name field, and no fileName is sent', async () => {
    const stop = boot();
    const add = vi.spyOn(api, 'addDownload');
    render(<Video url="https://media.university.edu/watch?v=lec07&list=cs" onClose={() => {}} />);
    await settle(900);
    expect(screen.getByText(/Playlist detected/)).toBeTruthy();
    expect(screen.queryByLabelText('File name')).toBeNull();
    fireEvent.change(screen.getByLabelText('Save to'), { target: { value: 'E:\\Playlists' } });
    fireEvent.click(screen.getByLabelText(/Remember this folder/)); // off: the category keeps its folder
    const before = useApp.getState().settings?.categories;

    fireEvent.click(download());
    await settle(50);
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ fileName: null, dir: 'E:\\Playlists' }));
    expect(useApp.getState().settings?.categories).toEqual(before);
    add.mockRestore();
    stop();
  });
});
