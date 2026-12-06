import { act, fireEvent, render, screen } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { api } from '../api';
import { boot } from '../lib/boot';
import { useApp } from '../store/app';
import { AddDialog } from './AddDialog';

const settle = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));

describe('AddDialog (mock backend)', () => {
  it('submits the typed file name and remembers a folder picked before changing the category', async () => {
    const stop = boot();
    const add = vi.spyOn(api, 'addDownload');
    const onClose = vi.fn();
    render(<AddDialog url="https://example.org/files/report.zip" onClose={onClose} />);
    await settle(900); // 400 ms debounce + the mock probe

    const name = screen.getByLabelText('File name') as HTMLInputElement;
    expect(name.value).toBe('report.zip');
    fireEvent.change(name, { target: { value: 'Q4 report.zip' } });

    fireEvent.change(screen.getByLabelText('Folder'), { target: { value: 'D:\\Work\\' } });
    fireEvent.change(screen.getByLabelText('Category'), { target: { value: 'Documents' } });
    expect((screen.getByLabelText('Folder') as HTMLInputElement).value).toBe('D:\\Work\\'); // not reset by the category
    expect(screen.getByLabelText(/Remember this folder for Documents/)).toBeTruthy();

    fireEvent.click(screen.getByRole('button', { name: 'Start download' }));
    await settle(50);
    expect(add).toHaveBeenCalledWith(expect.objectContaining({ fileName: 'Q4 report.zip', dir: 'D:\\Work\\', category: 'Documents' }));
    expect(useApp.getState().settings?.categories.find((c) => c.name === 'Documents')?.dir).toBe('D:\\Work\\');
    expect(onClose).toHaveBeenCalledWith(true);
    add.mockRestore();
    stop();
  });

  it('hands a YouTube link to the Video dialog instead of probing it', async () => {
    const stop = boot();
    const probe = vi.spyOn(api, 'probeUrl');
    render(<AddDialog onClose={vi.fn()} />);
    fireEvent.change(screen.getByLabelText('URL'), { target: { value: 'https://youtu.be/jNQXAC9IVRw' } });
    await settle(500);
    expect(useApp.getState().overlay).toEqual({ kind: 'video', url: 'https://youtu.be/jNQXAC9IVRw' });
    expect(probe).not.toHaveBeenCalled();
    probe.mockRestore();
    stop();
  });
});
