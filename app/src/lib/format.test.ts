import { describe, expect, it } from 'vitest';
import { doneBy, formatAdded, formatBytes, formatEta, formatSpeed, partOfDay, splitBytes } from './format';

const KB = 1024, MB = KB * 1024, GB = MB * 1024;

describe('bytes and speed', () => {
  it('uses three significant digits like the mockups', () => {
    expect(formatBytes(5.69 * GB)).toBe('5.69 GB');
    expect(formatBytes(412 * MB)).toBe('412 MB');
    expect(formatBytes(86 * MB)).toBe('86.0 MB');
    expect(formatBytes(1.24 * GB)).toBe('1.24 GB');
    expect(formatBytes(18.2 * GB)).toBe('18.2 GB');
    expect(formatBytes(512)).toBe('512 B');
    expect(formatBytes(null)).toBe('—');
  });
  it('never shows four digits', () => {
    expect(splitBytes(1023 * KB)).toEqual(['1.00', 'MB']);
    expect(splitBytes(999.6 * MB)).toEqual(['0.98', 'GB']);
  });
  it('formats speed', () => {
    expect(formatSpeed(48.6 * MB)).toBe('48.6 MB/s');
    expect(formatSpeed(0)).toBe('0 B/s');
  });
});

describe('time', () => {
  it('formats ETA', () => {
    expect(formatEta(47)).toBe('47s');
    expect(formatEta(92)).toBe('1m 32s');
    expect(formatEta(3900)).toBe('1h 5m');
    expect(formatEta(90000)).toBe('1d 1h');
    expect(formatEta(null)).toBe('—');
  });
  it('computes "all done by"', () => {
    const now = new Date(2026, 11, 5, 10, 50, 30).getTime();
    expect(doneBy(92, now)).toBe('10:52');
    expect(doneBy(3600 * 14, now)).toBe('00:50');
  });
  it('formats the Added column', () => {
    const now = new Date(2026, 11, 5, 12, 0).getTime();
    expect(formatAdded(new Date(2026, 11, 5, 10, 39).getTime(), now)).toBe('Today 10:39');
    expect(formatAdded(new Date(2026, 11, 4, 9, 0).getTime(), now)).toBe('Yesterday');
    expect(formatAdded(new Date(2026, 10, 30).getTime(), now)).toBe('Nov 30');
    expect(formatAdded(new Date(2025, 10, 30).getTime(), now)).toBe('Nov 30, 2025');
  });
  it('names the part of the day', () => {
    expect(partOfDay(new Date(2026, 11, 5, 19, 0))).toBe('Saturday evening');
  });
});
