import { useEffect, useState } from 'react';
import { api } from '../api';
import type { AudioFormat, CaptureRequest, Container, Id, MediaChoice, MediaInfo } from '../api/types';
import { Chips, FileIcon, Segmented, TrafficLights, WinControls, rovingKeys } from '../components/ui';
import { Icon, P } from '../lib/icons';
import { formatBytes, formatDuration, formatEta, hostOf, percent } from '../lib/format';
import { samePath } from '../lib/paths';
import { extOf } from '../lib/status';
import { useApp } from '../store/app';
import { useDownloads } from '../store/downloads';

type Mode = 'video' | 'audio' | 'convert';
const MODES: [Mode, string, string][] = [['video', 'Video', P.video], ['audio', 'Audio only (MP3)', P.music], ['convert', 'Convert file', P.convert]];
const FORMATS: [AudioFormat, string][] = [['mp3', 'MP3'], ['m4a', 'M4A'], ['opus', 'OPUS'], ['wav', 'WAV']];
const BITRATES = [128, 192, 256, 320];
/** yt-dlp picks the extension, so a typed one is dropped from the name. */
const MEDIA_EXT = /\.(mp4|mkv|webm|mp3|m4a|opus|wav)$/i;

/** Video: detect/inspect a page with yt-dlp, download video or audio only, or convert a local file. */
export function Video({ url: initialUrl, capture, tab, onClose }: { url?: string; capture?: CaptureRequest; tab?: Mode; onClose: (accepted: boolean) => void }) {
  const { settings, ui, saveUi, saveSettings } = useApp();
  const prefs = ui.video ?? { container: 'mp4' as Container, audioFormat: 'mp3' as AudioFormat, kbps: 192 };
  const [url, setUrl] = useState(capture?.items[0]?.url ?? initialUrl ?? '');
  const [info, setInfo] = useState<MediaInfo | null>(null);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState('');
  const [mode, setMode] = useState<Mode>(tab ?? 'video');
  const [q, setQ] = useState(0);
  const [container, setContainer] = useState<Container>(prefs.container);
  const [fmt, setFmt] = useState<AudioFormat>(prefs.audioFormat);
  const [kbps, setKbps] = useState(prefs.kbps);
  const [opt, setOpt] = useState({ subs: true, thumb: true, cover: true, tags: true, norm: false });
  const [det, setDet] = useState(() => (capture?.items ?? []).map((_, i) => i === 0));
  const [picked, setPicked] = useState<Set<string>>(new Set());
  const [showList, setShowList] = useState(false);
  const [file, setFile] = useState<string | null>(null);
  const [convertId, setConvertId] = useState<Id | null>(null);
  const catDir = (name: string) => settings?.categories.find((c) => c.name === name)?.dir ?? settings?.downloadDir ?? '';
  const category = mode === 'audio' ? 'Music' : 'Video';
  // null = follow the category's folder; once typed or browsed it stays across mode and settings changes.
  const [typedDir, setTypedDir] = useState<string | null>(null);
  const dir = typedDir ?? catDir(category);
  const [remember, setRemember] = useState(true);
  const [name, setName] = useState<string | null>(null); // null = the video's title
  const converting = useDownloads((s) => (convertId != null ? s.items[convertId] : undefined));

  const inspect = async (u = url) => {
    if (!u.trim()) return;
    setLoading(true);
    setError('');
    try {
      // A captured page's own cookies let yt-dlp see videos behind a login.
      const cookie = capture?.items
        .find((x) => x.url === u.trim())
        ?.headers?.find(([k]) => k.toLowerCase() === 'cookie')?.[1];
      const i = await api.mediaInspect(u.trim(), cookie);
      setInfo(i);
      setName(null);
      setQ(Math.max(0, i.formats.findIndex((f) => (f.height ?? 0) <= 1080)));
    } catch (e) {
      setError(String(e));
      setInfo(null);
    }
    setLoading(false);
  };
  useEffect(() => {
    if (url && mode !== 'convert') void inspect(url);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const duration = info?.durationSecs ?? 0;
  const format = info?.formats[q];
  const lossless = fmt === 'wav';
  const estimate = duration ? (duration * (lossless ? 1411 : kbps) * 1000) / 8 : null;
  const choice: MediaChoice =
    mode === 'audio'
      ? { mode: 'audio', format: fmt, kbps: lossless ? 1411 : kbps, coverArt: opt.cover, tags: opt.tags, normalize: opt.norm }
      : { mode: 'video', selector: format?.selector ?? 'bv*+ba/b', container, subtitles: opt.subs, embedThumbnailAndChapters: opt.thumb };

  const targets = picked.size ? [...picked] : capture?.items.length ? capture.items.filter((_, i) => det[i]).map((r) => r.url) : url ? [url.trim()] : [];
  // A name only fits one video: the one that was inspected, not a playlist or several picks.
  const single = !!info && !info.entries.length && targets.length === 1 && targets[0] === url.trim();
  const stem = name ?? info?.title ?? '';
  const ext = mode === 'audio' ? fmt : container;

  const submit = async (start: boolean) => {
    try {
      if (mode === 'convert') {
        if (!file) return;
        const d = await api.convertFile(file, fmt, lossless ? 1411 : kbps);
        setConvertId(d.id);
        return;
      }
      if (remember && dir && settings && !samePath(dir, catDir(category))) {
        await saveSettings({ categories: settings.categories.map((c) => (c.name === category ? { ...c, dir } : c)) });
      }
      const fileName = single ? stem.trim().replace(MEDIA_EXT, '').trim() || null : null;
      for (const u of targets) {
        const r = capture?.items.find((x) => x.url === u);
        await api.addDownload({ url: u, kind: { type: 'media', choice }, fileName, dir, category, start, referrer: r?.referrer ?? null, headers: r?.headers ?? [] });
      }
      void saveUi({ video: { container, audioFormat: fmt, kbps } });
      if (capture) await api.answerCapture(capture.requestId, true);
      onClose(true);
    } catch (e) {
      setError(String(e));
    }
  };

  const best = info?.formats[0]?.height;
  const primary = mode === 'video' ? `Download ${format?.label.split(' ')[0] ?? ''} ${container.toUpperCase()}` : mode === 'audio' ? `Download as ${fmt.toUpperCase()}` : `Convert to ${fmt.toUpperCase()}`;

  return (
    <div className="dialog-win video-win">
      <div className="ambient" />
      <div className="dialog-body glass-strong">
        <header className="vid-head" data-tauri-drag-region>
          <TrafficLights buttons={['close', 'min']} onClose={() => onClose(false)} />
          <span className="logo lg" aria-hidden="true"><Icon d={P.video} size={16} sw={2.2} color="#fff" /></span>
          <div className="grow min0" data-tauri-drag-region>
            <h1 className="dlg-title f16">Download video</h1>
            <div className="f12 c3 mt1">{capture ? `Detected on ${hostOf(url)} · via browser extension` : info ? `From ${hostOf(info.url)}` : 'Paste a page or video link'}</div>
          </div>
          <WinControls buttons={['min', 'close']} onClose={() => onClose(false)} />
        </header>

        <div className="vid-main">
          <section aria-label="Detected media" className="vid-left">
            {!capture && (
              <form className="row gap6" onSubmit={(e) => { e.preventDefault(); void inspect(); }}>
                <label htmlFor="vid-url" className="sr-only">Page or video link</label>
                <input id="vid-url" className="field mono grow min0" placeholder="https://…" value={url} aria-invalid={!!error} aria-describedby={error ? 'vid-err' : undefined} onChange={(e) => setUrl(e.target.value)} autoFocus />
                <button className="btn sm" disabled={!url.trim() || loading}>{loading ? 'Checking…' : 'Inspect'}</button>
              </form>
            )}
            <div className="thumb">
              {info?.thumbnail && <img src={info.thumbnail} alt="" />}
              <span className="thumb-play" aria-hidden="true"><svg width="22" height="22" viewBox="0 0 24 24" fill="#fff"><path d="M8 5l12 7-12 7z" /></svg></span>
              {duration > 0 && <span className="thumb-dur mono">{formatDuration(duration)}</span>}
              {best && <span className="thumb-badge">{best}p available</span>}
            </div>
            <div className="vid-title" aria-live="polite">{loading ? 'Asking yt-dlp…' : error ? <span id="vid-err" className="tone-bad" role="alert">{error}</span> : info?.title ?? 'No video yet'}</div>
            {info?.isLive && <p className="tone-warn f12">Live streams are not supported.</p>}

            {capture && capture.items.length > 0 && (
              <div className="sheet-card">
                <div className="label row-between card-h"><span>DETECTED ON THIS PAGE</span><span>{det.filter(Boolean).length} selected</span></div>
                {capture.items.map((it, i) => (
                  <label key={it.url} className="det-row">
                    <input type="checkbox" checked={det[i]} onChange={() => setDet(det.map((v, j) => (j === i ? !v : v)))} />
                    <span className="det-badge" style={{ background: /\.(m4a|mp3|opus)/i.test(it.url) ? 'var(--band-music)' : /\.vtt/i.test(it.url) ? 'var(--band-docs)' : 'var(--band-video)' }}>{/\.\w{2,4}($|\?)/.test(it.url) ? extOf(new URL(it.url).pathname) : 'PAGE'}</span>
                    <span className="grow min0"><span className="block fw500 ellipsis">{it.fileName ?? it.url}</span><span className="block f11 c3 ellipsis">{hostOf(it.url)}</span></span>
                  </label>
                ))}
              </div>
            )}
            <div className="f115 c3 lh">Also detects: HTML5 video/audio, HLS (.m3u8), DASH (.mpd), 1,800+ sites via yt-dlp</div>
          </section>

          <section aria-label="Options" className="vid-right">
            <div role="tablist" aria-label="Mode" className="mode-tabs" onKeyDown={rovingKeys}>
              {MODES.map(([m, label, d]) => (
                <button key={m} role="tab" aria-selected={mode === m} tabIndex={mode === m ? 0 : -1} onClick={() => setMode(m)}><Icon d={d} size={15} sw={1.9} />{label}</button>
              ))}
            </div>

            {mode === 'video' && (
              <div className="col gap12">
                <div className="label">QUALITY</div>
                <div className="sheet-card" role="radiogroup" aria-label="Quality" onKeyDown={rovingKeys}>
                  {(info?.formats ?? []).map((f, i) => (
                    <button key={f.selector + i} role="radio" aria-checked={q === i} tabIndex={q === i ? 0 : -1} className="qual-row" onClick={() => setQ(i)}>
                      <span className="radio-dot" aria-hidden="true" />
                      <span className="w110 fw600">{f.label}</span>
                      {f.vcodec && <span className="codec">{f.vcodec}</span>}
                      <span className="f115 c3">{f.fps ? `${f.fps} fps` : ''}</span>
                      <span className="grow" />
                      <span className="mono f12 c2">{formatBytes(f.approxSize)}</span>
                    </button>
                  ))}
                  {!info && <div className="pad c3 f12">{loading ? 'Loading formats…' : 'Inspect a link to list its formats.'}</div>}
                </div>
                <div className="row gap10"><span className="f12 c2 w74">Container</span><Chips label="Container" value={container} onChange={setContainer} options={[['mp4', 'MP4'], ['mkv', 'MKV'], ['webm', 'WebM']]} /></div>
                <div className="row gap22">
                  <label className="check-row c2"><input type="checkbox" checked={opt.subs} onChange={() => setOpt({ ...opt, subs: !opt.subs })} />Download subtitles</label>
                  <label className="check-row c2"><input type="checkbox" checked={opt.thumb} onChange={() => setOpt({ ...opt, thumb: !opt.thumb })} />Embed thumbnail &amp; chapters</label>
                </div>
              </div>
            )}

            {(mode === 'audio' || mode === 'convert') && (
              <div className="col gap14">
                <div className="row gap10"><span className="f12 c2 w74">Format</span><Chips label="Format" value={fmt} onChange={setFmt} options={FORMATS} /></div>
                <div className="row gap10">
                  <span className="f12 c2 w74">Bitrate</span>
                  <Segmented label="Bitrate" className="mono" value={lossless ? 1411 : kbps} onChange={(v) => !lossless && setKbps(v)} options={lossless ? [[1411, '1411 (lossless)']] : BITRATES.map((b) => [b, String(b)] as [number, string])} />
                  <span className="f12 c2">kbps</span>
                </div>
              </div>
            )}

            {mode === 'audio' && (
              <div className="col gap14 mt14">
                <div className="sheet-card row gap14 pad-card">
                  <Icon d={P.music} size={28} sw={1.7} color="var(--t-music)" />
                  <div className="grow min0">
                    <div className="fw600 ellipsis">{(single && stem.replace(MEDIA_EXT, '')) || info?.title || 'Audio'}.{fmt}</div>
                    <div className="f12 c3 mt2">{formatDuration(duration || null)} · {fmt.toUpperCase()} · {lossless ? 1411 : kbps} kbps</div>
                  </div>
                  <div className="mono">≈ {formatBytes(estimate)}</div>
                </div>
                <div className="col gap9">
                  <label className="check-row c2"><input type="checkbox" checked={opt.cover} onChange={() => setOpt({ ...opt, cover: !opt.cover })} />Embed cover art</label>
                  <label className="check-row c2"><input type="checkbox" checked={opt.tags} onChange={() => setOpt({ ...opt, tags: !opt.tags })} />Write title/artist tags</label>
                  <label className="check-row c2"><input type="checkbox" checked={opt.norm} onChange={() => setOpt({ ...opt, norm: !opt.norm })} />Normalize loudness</label>
                </div>
                <div className="note"><Icon d={P.info} size={16} />Converted locally with ffmpeg — the video is not kept unless you choose to.</div>
              </div>
            )}

            {mode === 'convert' && (
              <div className="col gap12 mt14">
                <button className="drop-area" onClick={async () => { const f = await api.pickFiles(); if (f?.[0]) { setFile(f[0]); setConvertId(null); } }}>
                  <Icon d={P.upload} size={26} color="var(--acc)" />
                  <span className="fw500 c1">Pick a video or audio file from your computer</span>
                  <span className="f115 c3">MP4, MKV, WebM, MOV, M4A, WAV, FLAC</span>
                </button>
                {file && (
                  <div className="sheet-card row gap12 pad-card">
                    <FileIcon name={file} category="Video" />
                    <div className="grow min0"><div className="fw500 ellipsis">{file.split(/[\\/]/).pop()}</div><div className="f115 c3 ellipsis">{file}</div></div>
                    <button className="icon-btn xs" aria-label="Remove file" onClick={() => setFile(null)}><Icon d={P.close} size={14} sw={2} /></button>
                  </div>
                )}
                {converting && (
                  <div className="sheet-card pad-card">
                    <div className="row-between f12 mb6">
                      <span className="tone-acc fw500" role="status">{converting.status === 'completed' ? 'Done' : 'Converting…'}</span>
                      <span className="mono c3">{Math.floor(percent(converting.downloaded, converting.size))}% · {formatEta(converting.etaSecs)} left</span>
                    </div>
                    <div className="bar" role="progressbar" aria-label="Conversion" aria-valuenow={Math.floor(percent(converting.downloaded, converting.size))}><span className="bar-in tone-acc" style={{ width: `${percent(converting.downloaded, converting.size)}%` }} /></div>
                  </div>
                )}
              </div>
            )}

            {mode !== 'convert' && (
              <div className="col gap6 save-to">
                {single && (
                  <>
                    <label htmlFor="vid-name" className="f12 c2">File name</label>
                    <div className="row gap8">
                      <input id="vid-name" className="field grow min0" value={stem} spellCheck={false} aria-describedby="vid-ext" onChange={(e) => setName(e.target.value)} />
                      <span id="vid-ext" className="mono f12 c3">.{ext}</span>
                    </div>
                  </>
                )}
                <label htmlFor="saveto" className={`f12 c2${single ? ' mt6' : ''}`}>Save to</label>
                <div className="row gap8">
                  <input id="saveto" className="field mono grow min0" value={dir} onChange={(e) => setTypedDir(e.target.value)} />
                  <button className="btn" onClick={async () => { const f = await api.pickFolder(); if (f) setTypedDir(f); }}>Browse…</button>
                </div>
                <label className="check-row c2 f12"><input type="checkbox" checked={remember} onChange={(e) => setRemember(e.target.checked)} />Remember this folder for {category}</label>
              </div>
            )}
          </section>
        </div>

        <footer className="vid-foot">
          {info && info.entries.length > 0 && (
            <span className="pop-wrap row gap10">
              <Icon d={P.playlist} color="var(--ink3)" />
              <span className="f125 c2">Playlist detected: {info.entries.length} videos{picked.size ? ` · ${picked.size} selected` : ''} —</span>
              <button className="link-btn acc" aria-expanded={showList} aria-controls="playlist" onClick={() => setShowList(!showList)}>Select…</button>
              {showList && (
                <div id="playlist" className="menu glass-strong up playlist" role="group" aria-label="Playlist videos"
                  onKeyDown={(e) => { if (e.key === 'Escape') { e.stopPropagation(); setShowList(false); document.querySelector<HTMLElement>('[aria-controls="playlist"]')?.focus(); } }}>
                  <button onClick={() => setPicked(picked.size === info.entries.length ? new Set() : new Set(info.entries.map((e) => e.url)))}>{picked.size === info.entries.length ? 'Select none' : 'Select all'}</button>
                  {info.entries.map((e) => (
                    <label key={e.url} className="check-row"><input type="checkbox" checked={picked.has(e.url)} onChange={() => { const n = new Set(picked); if (n.has(e.url)) n.delete(e.url); else n.add(e.url); setPicked(n); }} /><span className="ellipsis">{e.title}</span></label>
                  ))}
                </div>
              )}
            </span>
          )}
          <span className="grow" />
          <button className="btn ghost" onClick={() => onClose(false)}>Cancel</button>
          {mode !== 'convert' && <button className="btn" disabled={!info || !targets.length} onClick={() => submit(false)}>Add to queue</button>}
          <button className="btn-primary" disabled={mode === 'convert' ? !file : !info || !targets.length || info.isLive} onClick={() => submit(true)}>
            <Icon d={P.download} size={15} sw={2.2} />{primary}{targets.length > 1 && mode !== 'convert' ? ` (${targets.length})` : ''}
          </button>
        </footer>
      </div>
    </div>
  );
}
