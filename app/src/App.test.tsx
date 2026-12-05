import { act, render, screen } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { App } from './App';
import { boot } from './lib/boot';

// Smoke test: the whole main window against the mock backend.
describe('App (mock backend)', () => {
  it('boots the main window with seeded downloads and a live island', async () => {
    const stop = boot();
    render(<App />);
    await act(() => new Promise((r) => setTimeout(r, 600)));
    expect(screen.getByRole('heading', { name: 'All downloads' })).toBeTruthy();
    expect(screen.getAllByRole('row').length).toBeGreaterThan(5);
    expect(screen.getByText(/3 downloading/)).toBeTruthy();
    expect(document.documentElement.dataset.theme).toBe('dark');
    stop();
  });
});
