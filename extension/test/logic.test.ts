import { describe, expect, it } from 'vitest';
import {
  DEFAULT_SETTINGS,
  MAX_MEDIA_PER_TAB,
  addMedia,
  baseName,
  browserName,
  captureItem,
  classifyMedia,
  cookieHeader,
  skipReason,
  videoPage,
} from '../src/shared/logic';

const MB = 1024 * 1024;
const H = (o: Record<string, string>) => Object.entries(o).map(([name, value]) => ({ name, value }));

describe('skipReason', () => {
  it('captures normal downloads, unknown size included', () => {
    expect(skipReason('https://x.test/a.zip', 5 * MB, DEFAULT_SETTINGS, false)).toBeNull();
    expect(skipReason('https://x.test/a.zip', -1, DEFAULT_SETTINGS, false)).toBeNull();
  });
  it('leaves blob/data, small files, Alt and disabled capture to the browser', () => {
    expect(skipReason('blob:https://x.test/1', -1, DEFAULT_SETTINGS, false)).toBe('scheme');
    expect(skipReason('data:text/plain,hi', -1, DEFAULT_SETTINGS, false)).toBe('scheme');
    expect(skipReason('https://x.test/a', MB - 1, DEFAULT_SETTINGS, false)).toBe('small');
    expect(skipReason('https://x.test/a', 0.4 * MB, { ...DEFAULT_SETTINGS, minSizeMB: 0 }, false)).toBeNull();
    expect(skipReason('https://x.test/a', -1, DEFAULT_SETTINGS, true)).toBe('alt');
    expect(skipReason('https://x.test/a', -1, { ...DEFAULT_SETTINGS, captureEnabled: false }, false)).toBe('disabled');
  });
});

describe('capture items', () => {
  it('builds the contract item with Cookie and User-Agent headers', () => {
    const cookie = cookieHeader([{ name: 'a', value: '1' }, { name: 'b', value: '2' }]);
    expect(captureItem({ url: 'https://x.test/f', fileName: 'f.zip', referrer: 'https://x.test/', cookie, userAgent: 'UA' })).toEqual({
      url: 'https://x.test/f',
      fileName: 'f.zip',
      referrer: 'https://x.test/',
      headers: [['Cookie', 'a=1; b=2'], ['User-Agent', 'UA']],
    });
    expect(cookieHeader([])).toBeUndefined();
    expect(captureItem({ url: 'https://x.test/f', referrer: 'chrome://newtab/' })).toEqual({ url: 'https://x.test/f', headers: [] });
  });
  it('takes the base name of local paths', () => {
    expect(baseName('C:\\Users\\me\\Downloads\\a.zip')).toBe('a.zip');
    expect(baseName('/home/me/a.zip')).toBe('a.zip');
    expect(baseName('')).toBeUndefined();
  });
  it('names the browser', () => {
    expect(browserName('firefox', '')).toBe('firefox');
    expect(browserName('chromium', 'Mozilla/5.0 Chrome/130 Safari/537.36 Edg/130.0')).toBe('edge');
    expect(browserName('chromium', 'Mozilla/5.0 Chrome/130 Safari/537.36')).toBe('chrome');
  });
});

describe('classifyMedia', () => {
  it('lists manifests whatever their size', () => {
    expect(classifyMedia('https://c.test/v/master.m3u8?t=1', [])?.kind).toBe('hls');
    expect(classifyMedia('https://c.test/play', H({ 'Content-Type': 'application/vnd.apple.mpegURL' }))?.kind).toBe('hls');
    expect(classifyMedia('https://c.test/m.mpd', [])?.kind).toBe('dash');
  });
  it('lists media files of at least 64 KiB', () => {
    expect(classifyMedia('https://c.test/a.mp4', H({ 'content-length': '70000' }))).toMatchObject({ kind: 'file', size: 70000 });
    expect(classifyMedia('https://c.test/a.mp4', H({ 'content-length': '1000' }))).toBeNull();
    expect(classifyMedia('https://c.test/x', H({ 'content-type': 'audio/mpeg', 'content-length': '900000' }))?.kind).toBe('file');
    expect(
      classifyMedia('https://c.test/x', H({ 'content-type': 'video/webm', 'content-length': '1000', 'content-range': 'bytes 0-999/5000000' })),
    ).toMatchObject({ size: 5000000 });
  });
  it('ignores segments, pages and non-http', () => {
    expect(classifyMedia('https://c.test/seg1.ts', H({ 'content-type': 'video/mp2t', 'content-length': '900000' }))).toBeNull();
    expect(classifyMedia('https://c.test/s.m4s', H({ 'content-length': '900000' }))).toBeNull();
    expect(classifyMedia('https://c.test/', H({ 'content-type': 'text/html' }))).toBeNull();
    expect(classifyMedia('blob:https://c.test/1', H({ 'content-type': 'video/mp4' }))).toBeNull();
  });
});

describe('addMedia', () => {
  it('dedupes by path and stays bounded', () => {
    const e = (u: string) => ({ url: u, kind: 'file' as const, mime: 'video/mp4', size: -1 });
    const one = addMedia([], e('https://c.test/a.mp4?range=0-1'))!;
    expect(addMedia(one, e('https://c.test/a.mp4?range=2-3'))).toBeNull();
    let list = one;
    for (let i = 0; i < MAX_MEDIA_PER_TAB + 5; i++) list = addMedia(list, e(`https://c.test/${i}.mp4`))!;
    expect(list).toHaveLength(MAX_MEDIA_PER_TAB);
    expect(list.at(-1)!.url).toBe(`https://c.test/${MAX_MEDIA_PER_TAB + 4}.mp4`);
  });
});

describe('videoPage', () => {
  it('uses the tab URL in the top frame (YouTube changes videos without reloading)', () => {
    expect(videoPage(0, 'https://www.youtube.com/', 'https://www.youtube.com/watch?v=x')).toBe('https://www.youtube.com/watch?v=x');
  });
  it('keeps an embedded player frame URL', () => {
    expect(videoPage(3, 'https://player.example/embed/1', 'https://blog.example/post')).toBe('https://player.example/embed/1');
  });
  it('falls back to the frame URL when the tab URL is not a web URL', () => {
    expect(videoPage(0, 'https://a.example/v', 'chrome://newtab/')).toBe('https://a.example/v');
  });
});
