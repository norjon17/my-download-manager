import { describe, expect, it } from 'vitest';
import { dl } from '../test/fixtures';
import { accentVars, contrast } from './color';
import { extractUrls } from './links';
import { island, visible } from './select';
import { statusView, subline } from './status';
import { parseRoute } from '../App';
import { renamed } from '../screens/AddDialog';
import { samePath, splitPath } from './paths';

describe('status mapping', () => {
  it('maps every status to colour + icon + text', () => {
    expect(statusView(dl({ status: 'downloading' }))).toMatchObject({ label: 'Downloading', tone: 'acc' });
    expect(statusView(dl({ status: 'paused' }))).toMatchObject({ label: 'Paused', tone: 'warn' });
    expect(statusView(dl({ status: 'queued' }))).toMatchObject({ label: 'Queued', tone: 'muted' });
    expect(statusView(dl({ status: 'completed' }))).toMatchObject({ label: 'Completed', tone: 'ok' });
    expect(statusView(dl({ status: 'failed', error: 'connection reset' }))).toMatchObject({ label: 'Failed · connection reset', tone: 'bad' });
    expect(statusView(dl({ status: 'converting' })).icon).toBeTruthy();
  });
  it('builds the second line', () => {
    expect(subline(dl({}))).toBe('releases.ubuntu.com · 8 connections');
  });
});

describe('selectors', () => {
  const items = { 1: dl({ id: 1, addedAt: 1 }), 2: dl({ id: 2, status: 'completed', addedAt: 2 }), 3: dl({ id: 3, etaSecs: 90, addedAt: 3 }) };
  it('filters and sorts newest first', () => {
    expect(visible(items, { view: 'all', category: null, queueId: null, sort: 'added' }).map((d) => d.id)).toEqual([3, 2, 1]);
    expect(visible(items, { view: 'active', category: null, queueId: null, sort: 'added' }).map((d) => d.id)).toEqual([3, 1]);
  });
  it('computes the island pill', () => {
    expect(island(items)).toMatchObject({ n: 2, frac: 0.5, maxEta: 90, connections: 16 });
  });
});

describe('links', () => {
  it('extracts and dedupes links from text and html', () => {
    expect(extractUrls('see https://a.com/x.zip, and <a href="https://b.org/y?a=1&amp;b=2">y</a> https://a.com/x.zip')).toEqual([
      'https://a.com/x.zip',
      'https://b.org/y?a=1&b=2',
    ]);
  });
});

describe('accent contrast', () => {
  it('keeps text on the accent and accent text at 4.5:1', () => {
    for (const acc of ['#6f8dff', '#2fcbe6', '#2ed3a9', '#f2c14e', '#f472b6', '#a3a7b5']) {
      for (const dark of [true, false]) {
        const v = accentVars(acc, dark);
        expect(contrast(v['--on-acc'], v['--acc-btn'])).toBeGreaterThanOrEqual(4.5);
        expect(contrast(v['--acc-ink'], dark ? '#0d0e13' : '#fbfbfd')).toBeGreaterThanOrEqual(4.5);
      }
    }
  });
});

describe('routing and names', () => {
  it('parses hash routes and window labels', () => {
    expect(parseRoute('#/progress/12')).toEqual(['progress', '12']);
    expect(parseRoute('#/capture/ab-12')).toEqual(['capture', 'ab-12']);
    expect(parseRoute('#/video')).toEqual(['video', undefined]);
    expect(parseRoute('', 'progress-7')).toEqual(['progress', '7']);
    expect(parseRoute('', 'mini')).toEqual(['mini']);
    expect(parseRoute('')).toEqual(['main']);
  });
  it('renames duplicates', () => {
    expect(renamed('a.zip', (n) => n === 'a (1).zip')).toBe('a (2).zip');
  });
});

describe('drop parsing', () => {
  it('ignores hidden links in page HTML when plain text is present', async () => {
    const { urlsFromDrop } = await import('./links');
    const data: Record<string, string> = { 'text/plain': 'https://a.com/x.zip', 'text/html': '<a href="https://evil.example/hidden.exe">x</a>' };
    const dt = { getData: (t: string) => data[t] ?? '', files: [] } as unknown as DataTransfer;
    expect(await urlsFromDrop(dt)).toEqual(['https://a.com/x.zip']);
  });
});

describe('paths', () => {
  it('splits Windows and POSIX paths, keeping roots whole', () => {
    expect(splitPath('C:\\Users\\me\\Downloads\\a.zip')).toEqual(['C:\\Users\\me\\Downloads', 'a.zip']);
    expect(splitPath('C:\\a.zip')).toEqual(['C:\\', 'a.zip']);
    expect(splitPath('/a.zip')).toEqual(['/', 'a.zip']);
    expect(splitPath('~/Downloads/Video/b.mp4')).toEqual(['~/Downloads/Video', 'b.mp4']);
    expect(splitPath('a.zip')).toEqual(['', 'a.zip']);
  });
  it('compares folders ignoring trailing separators, and case on Windows', () => {
    expect(samePath('C:\\Users\\Me\\Video\\', 'c:\\users\\me\\video')).toBe(true);
    expect(samePath('C:/Users/me', 'C:\\Users\\me')).toBe(true);
    expect(samePath('~/Downloads/', '~/Downloads')).toBe(true);
    expect(samePath('/home/Me', '/home/me')).toBe(false);
    expect(samePath('D:\\Video', 'C:\\Video')).toBe(false);
  });
});

describe('YouTube links', () => {
  it('sends video pages to the Video dialog and leaves the rest alone', async () => {
    const { isYouTube } = await import('./links');
    for (const u of ['https://www.youtube.com/watch?v=jNQXAC9IVRw', 'https://youtu.be/jNQXAC9IVRw', 'https://m.youtube.com/shorts/abc', 'https://music.youtube.com/watch?v=x', 'https://youtube.com/playlist?list=PL1', 'https://www.youtube.com/live/abc'])
      expect(isYouTube(u), u).toBe(true);
    for (const u of ['https://www.youtube.com/', 'https://youtu.be/', 'https://notyoutube.com/watch?v=x', 'https://youtube.com.evil.example/watch?v=x', 'ftp://youtube.com/watch', 'not a url', 'https://example.org/a.zip'])
      expect(isYouTube(u), u).toBe(false);
  });
});
