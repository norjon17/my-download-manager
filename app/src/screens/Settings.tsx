import { useEffect, useState, type ReactNode } from 'react';
import { api, autostart, inTauri, windowAction } from '../api';
import { DEFAULT_UI, type Queue, type Settings, type ToolStatus, type UiPrefs } from '../api/types';
import { Chips, Segmented, Switch, TrafficLights, WinControls } from '../components/ui';
import { Icon, P } from '../lib/icons';
import { forcedSolid } from '../lib/theme';
import { refreshBrowser } from '../lib/boot';
import { useApp } from '../store/app';

const NAV: [string, string, string][] = [
  ['General', P.sliders, 'startup clipboard folder'],
  ['Appearance', P.palette, 'theme dark light glass accent density motion text size window'],
  ['Downloads', P.download, 'categories folders extensions'],
  ['Connection', P.wifi, 'connections retries'],
  ['Speed & limits', P.speed, 'speed limit bandwidth'],
  ['Scheduler', P.calendar, 'queue schedule tonight shutdown sleep'],
  ['Browser integration', P.globe, 'chrome firefox extension'],
  ['Video', P.video, 'mp3 audio container bitrate yt-dlp ffmpeg deno components update'],
  ['Notifications', P.bell, 'toast finished'],
  ['Privacy & security', P.shield, 'token cookies'],
  ['Advanced', P.code, 'data portable logs export bug report'],
  ['About', P.info, 'version licence'],
];
const ACCENTS: [string, string][] = [['#6f8dff', 'Periwinkle'], ['#2fcbe6', 'Cyan'], ['#2ed3a9', 'Teal'], ['#f2c14e', 'Amber'], ['#f472b6', 'Pink'], ['#a3a7b5', 'Graphite']];
const MB = 1 << 20;

export function SettingsScreen({ section, onClose }: { section?: string; onClose?: () => void }) {
  const [cur, setCur] = useState(() => section ?? localStorage.getItem('dm.settings.section') ?? 'Appearance');
  const [q, setQ] = useState('');
  const { settings, saveUi } = useApp();
  useEffect(() => { localStorage.removeItem('dm.settings.section'); }, []);
  const nav = NAV.filter(([l, , k]) => !q || `${l} ${k}`.toLowerCase().includes(q.toLowerCase()));
  const close = onClose ?? (() => void windowAction('close'));
  // In the main window (browser) Settings is a dialog over the main landmark: no second <main>.
  const Main = onClose ? 'section' : 'main';

  return (
    <div className="win settings-win">
      <div className="ambient" />
      <aside className="sidebar glass narrow" aria-label="Settings sections">
        <TrafficLights onClose={close} />
        <div className="set-title" data-tauri-drag-region>Settings</div>
        <label className="search-field">
          <Icon d={P.search} size={14} sw={2} />
          <input type="search" aria-label="Search settings" placeholder="Search settings" value={q} onChange={(e) => setQ(e.target.value)} />
        </label>
        <nav className="col gap2 set-nav">
          {nav.map(([label, d]) => (
            <button key={label} className="side-item tall" aria-current={cur === label ? 'page' : undefined} onClick={() => setCur(label)}>
              <Icon d={d} /><span>{label}</span>
            </button>
          ))}
        </nav>
        <button className="btn ghost-line mt-auto" onClick={() => saveUi({ ...DEFAULT_UI, video: useApp.getState().ui.video })}>Reset appearance to defaults</button>
      </aside>
      <Main className="sheet set-sheet" aria-label={cur}>
        <div className="set-ctl" data-tauri-drag-region><WinControls onClose={close} /></div>
        {!settings ? <p className="pad c3">Loading…</p> : <Section name={cur} settings={settings} />}
      </Main>
    </div>
  );
}

function Head({ title, sub }: { title: string; sub: string }) {
  return (
    <div className="set-head" data-tauri-drag-region>
      <h1>{title}</h1>
      <p>{sub}</p>
    </div>
  );
}

function Row({ label, hint, children, htmlFor }: { label: string; hint?: ReactNode; children: ReactNode; htmlFor?: string }) {
  return (
    <div className="set-row">
      <span className="grow min0">
        {htmlFor ? <label htmlFor={htmlFor} className="block fw500">{label}</label> : <span className="block fw500">{label}</span>}
        {hint && <span className="block f115 c3">{hint}</span>}
      </span>
      {children}
    </div>
  );
}

function FolderInput({ id, value, onChange, label }: { id: string; value: string; onChange: (v: string) => void; label: string }) {
  const [v, setV] = useState(value);
  useEffect(() => { setV(value); }, [value]);
  return (
    <span className="row gap6 w320">
      <input id={id} aria-label={label} className="field mono grow min0" value={v} onChange={(e) => setV(e.target.value)} onBlur={() => v !== value && onChange(v)} />
      <button className="btn sm" aria-label={`Browse: ${label}`} onClick={async () => { const f = await api.pickFolder(); if (f) onChange(f); }}><Icon d={P.folder} size={13} />Browse</button>
    </span>
  );
}

function Section({ name, settings: s }: { name: string; settings: Settings }) {
  const { saveSettings: save, ui, saveUi } = useApp();
  switch (name) {
    case 'Appearance':
      return <Appearance ui={ui} saveUi={saveUi} />;
    case 'General':
      return (
        <>
          <Head title="General" sub="How the app starts and where files go." />
          <section className="set-card">
            <Autostart />
            <Row label="Watch the clipboard for links" hint="Offer to download when you copy a link"><Switch label="Watch the clipboard" on={s.clipboardWatch} onChange={(v) => save({ clipboardWatch: v })} /></Row>
            <Row label="Default download folder" hint="Used for categories without their own folder" htmlFor="dl-dir"><FolderInput id="dl-dir" label="Default download folder" value={s.downloadDir} onChange={(v) => save({ downloadDir: v })} /></Row>
          </section>
        </>
      );
    case 'Downloads':
      return (
        <>
          <Head title="Downloads" sub="Files are sorted into categories by extension. Each category has its own folder." />
          <section className="set-card">
            {s.categories.map((c, i) => {
              const upd = (patch: Partial<typeof c>) => save({ categories: s.categories.map((x, j) => (j === i ? { ...x, ...patch } : x)) });
              return (
                <div key={c.name} className="set-row tall">
                  <span className="grow min0">
                    <span className="block fw500">{c.name}</span>
                    <input aria-label={`${c.name} extensions`} className="field slim mono mt4" defaultValue={c.extensions.join(', ')} placeholder="everything else"
                      onBlur={(e) => upd({ extensions: e.target.value.split(/[\s,]+/).map((x) => x.replace(/^\./, '').toLowerCase()).filter(Boolean) })} />
                  </span>
                  <FolderInput id={`cat-${i}`} label={`${c.name} folder`} value={c.dir} onChange={(dir) => upd({ dir })} />
                </div>
              );
            })}
          </section>
        </>
      );
    case 'Connection':
      return (
        <>
          <Head title="Connection" sub="How hard each download pulls." />
          <section className="set-card">
            <Row label="Connections per download" hint="More connections help on slow servers; 8 suits most">
              <span className="row gap10"><input type="range" className="range w180" aria-label="Connections per download" min={1} max={32} value={s.connections} style={{ ['--p' as string]: `${((s.connections - 1) / 31) * 100}%` }} onChange={(e) => save({ connections: Number(e.target.value) })} /><span className="mono w40 r">{s.connections}</span></span>
            </Row>
            <Row label="Retries before failing" hint="Waits longer between each try" htmlFor="retries">
              <input id="retries" type="number" className="field w80" min={0} max={50} value={s.maxRetries} onChange={(e) => save({ maxRetries: Math.max(0, Math.min(50, Number(e.target.value) || 0)) })} />
            </Row>
          </section>
        </>
      );
    case 'Speed & limits':
      return (
        <>
          <Head title="Speed & limits" sub="A global cap shared by all downloads. Each download can also have its own limit in its Progress window." />
          <section className="set-card">
            <Row label="Limit total download speed"><Switch label="Limit total download speed" on={s.speedLimit != null} onChange={(v) => save({ speedLimit: v ? 5 * MB : null })} /></Row>
            <Row label="Maximum speed" hint="MB/s" htmlFor="glimit">
              <input id="glimit" type="number" className="field w80 mono" min={0.1} step={0.5} disabled={s.speedLimit == null} value={s.speedLimit ? +(s.speedLimit / MB).toFixed(2) : ''} onChange={(e) => { const v = Number(e.target.value); if (v > 0) void save({ speedLimit: Math.round(v * MB) }); }} />
            </Row>
          </section>
        </>
      );
    case 'Scheduler':
      return <Scheduler />;
    case 'Browser integration':
      return <Browser s={s} />;
    case 'Video':
      return (
        <>
          <Head title="Video" sub="Defaults for the Download video window. yt-dlp, ffmpeg and Deno are built in. DRM-protected media is not supported." />
          <section className="set-card">
            <Row label="Video container"><Chips label="Video container" value={ui.video?.container ?? 'mp4'} options={[['mp4', 'MP4'], ['mkv', 'MKV'], ['webm', 'WebM']]} onChange={(container) => saveUi({ video: { container, audioFormat: ui.video?.audioFormat ?? 'mp3', kbps: ui.video?.kbps ?? 192 } })} /></Row>
            <Row label="Audio format"><Chips label="Audio format" value={ui.video?.audioFormat ?? 'mp3'} options={[['mp3', 'MP3'], ['m4a', 'M4A'], ['opus', 'OPUS'], ['wav', 'WAV']]} onChange={(audioFormat) => saveUi({ video: { container: ui.video?.container ?? 'mp4', audioFormat, kbps: ui.video?.kbps ?? 192 } })} /></Row>
            <Row label="Audio bitrate" hint="kbps"><Segmented label="Audio bitrate" className="mono" value={ui.video?.kbps ?? 192} options={[128, 192, 256, 320].map((b) => [b, String(b)] as [number, string])} onChange={(kbps) => saveUi({ video: { container: ui.video?.container ?? 'mp4', audioFormat: ui.video?.audioFormat ?? 'mp3', kbps } })} /></Row>
          </section>
          <Components s={s} />
        </>
      );
    case 'Notifications':
      return (
        <>
          <Head title="Notifications" sub="What the app tells you when downloads finish." />
          <section className="set-card">
            <Row label="Notify when a download finishes" hint="A system notification plus a toast with Open and Show in folder"><Switch label="Notify when a download finishes" on={s.notifyOnComplete} onChange={(v) => save({ notifyOnComplete: v })} /></Row>
          </section>
        </>
      );
    case 'Privacy & security':
      return (
        <>
          <Head title="Privacy & security" sub="What stays on this computer." />
          <section className="set-card prose">
            <p>The browser extension talks to the app only through a local connection protected by a random token. Web pages cannot drive the app.</p>
            <p>Cookies and headers the browser hands over are used for that one download and never stored. No accounts, no telemetry.</p>
            <p>With <b>Update automatically</b> on (Settings → Video), the app asks GitHub once a week for newer yt-dlp, ffmpeg and Deno releases and downloads them. Nothing about you or your downloads is sent.</p>
          </section>
        </>
      );
    case 'Advanced':
      return (
        <>
          <Head title="Advanced" sub="For troubleshooting." />
          <section className="set-card">
            <ExportLogs />
          </section>
          <section className="set-card prose">
            <p>All data lives in one SQLite database in the app data folder. Put an empty file named <code>portable</code> next to the program to keep data in <code>./data</code> beside it instead.</p>
            <p>yt-dlp, ffmpeg and Deno ship with the app. Updates from <b>Settings → Video → Components</b> go into the data folder's <code>tools/updates/</code>, each checked by SHA-256 before first use.</p>
          </section>
        </>
      );
    default:
      return (
        <>
          <Head title="About" sub="Download Manager 0.1.0" />
          <section className="set-card prose">
            <p>A fast, resumable download manager for Windows, macOS and Linux, with browser integration and video downloads.</p>
            <p>Fonts: Geist and Geist Mono (SIL Open Font License). Built with Tauri, React and Rust.</p>
          </section>
        </>
      );
  }
}

function Autostart() {
  const [on, setOn] = useState<boolean | null>(null);
  useEffect(() => void autostart().then(setOn, () => setOn(false)), []);
  return (
    <Row label="Start with the system" hint={inTauri ? 'Runs in the tray, ready for the browser' : 'Available in the desktop app'}>
      <Switch label="Start with the system" on={!!on} onChange={(v) => inTauri && autostart(v).then(setOn)} />
    </Row>
  );
}

const TOOL_LABEL: Record<ToolStatus['name'], string> = { 'yt-dlp': 'yt-dlp', ffmpeg: 'ffmpeg + ffprobe', deno: 'Deno' };
const TOOL_SOURCE: Record<ToolStatus['source'], string> = { updated: 'Updated copy', builtin: 'Built in', other: 'Found on this computer', missing: 'Not installed' };

function Components({ s }: { s: Settings }) {
  const save = useApp((x) => x.saveSettings);
  const notice = useApp((x) => x.notice); // an automatic update just landed
  const [tools, setTools] = useState<ToolStatus[]>([]);
  const [busy, setBusy] = useState(false);
  const [msg, setMsg] = useState('');
  useEffect(() => void api.toolsStatus().then(setTools, () => setTools([])), [notice]);
  const act = async (what: string, f: () => Promise<string>) => {
    setBusy(true);
    try {
      setMsg(await f());
    } catch (e) {
      setMsg(`Could not ${what}: ${e}`);
    } finally {
      setBusy(false);
    }
  };
  const check = () => act('check', async () => {
    const r = await api.updateTools();
    setTools(await api.toolsStatus());
    const done = r.updated.length ? r.updated.map((u) => `${u.name} updated to ${u.version}`).join(', ') : 'Everything is up to date';
    return [done, ...r.errors].join('. ');
  });
  const reset = () => act('reset', async () => {
    setTools(await api.resetTools());
    return 'Using the built-in copies';
  });
  const last = s.toolsCheckedAt ? `Last checked ${new Date(s.toolsCheckedAt).toLocaleString()}` : 'Not checked yet';
  return (
    <>
      <h2 className="label pad-x mt16 mb8">COMPONENTS</h2>
      <section className="set-card" aria-label="Components">
        {tools.map((t) => (
          <Row key={t.name} label={TOOL_LABEL[t.name]} hint={TOOL_SOURCE[t.source] + (t.updatable ? '' : ' · updates come with the app')}>
            <span className="mono">{t.version ?? '–'}</span>
          </Row>
        ))}
        <Row label="Update automatically" hint="Once a week, never while a video is downloading. Contacts GitHub only to check versions and download the components.">
          <Switch label="Update automatically" on={s.autoUpdateTools} onChange={(v) => save({ autoUpdateTools: v })} />
        </Row>
        <Row label="Updates" hint={<span role="status">{busy ? 'Checking…' : msg || `${last}. Each download is checked by SHA-256 and test-run before use; the built-in copy stays as the fallback.`}</span>}>
          <span className="row gap8">
            {tools.some((t) => t.source === 'updated') && <button className="btn sm" disabled={busy} onClick={reset}>Reset to built-in</button>}
            <button className="btn sm" disabled={busy} onClick={check}>Check for updates</button>
          </span>
        </Row>
      </section>
    </>
  );
}

function ExportLogs() {
  const [state, setState] = useState<string>('Logs stay on this computer. Export them to send with a bug report; they may include download addresses, never cookies or passwords.');
  const [busy, setBusy] = useState(false);
  const run = async () => {
    setBusy(true);
    try {
      const path = await api.exportLogs();
      if (path) setState(`Saved to ${path}`);
    } catch (e) {
      setState(`Could not export logs: ${e}`);
    } finally {
      setBusy(false);
    }
  };
  return (
    <Row label="Logs" hint={<span role="status">{state}</span>}>
      <button className="btn sm" disabled={busy} onClick={run}>{busy ? 'Exporting…' : 'Export logs…'}</button>
    </Row>
  );
}

function Browser({ s }: { s: Settings }) {
  const { browser, saveSettings } = useApp();
  const [busy, setBusy] = useState(false);
  return (
    <>
      <Head title="Browser integration" sub="The extension hands downloads and videos from your browser to the app." />
      <section className="set-card">
        <Row label="Catch downloads from the browser"><Switch label="Catch downloads from the browser" on={s.browserIntegration} onChange={(v) => saveSettings({ browserIntegration: v }).then(refreshBrowser)} /></Row>
        <Row label="Status" hint={browser?.registered ? `Connected · ${browser.browsers.join(', ') || 'no browsers yet'}` : 'The native helper is not registered'}>
          <span className="row gap8">
            <span className={`dot ${browser?.registered ? 'ok' : 'bad'}`} aria-hidden="true" />
            <button className="btn sm" disabled={busy} onClick={async () => { setBusy(true); try { useApp.setState({ browser: await api.repairBrowser() }); } finally { setBusy(false); } }}>{busy ? 'Repairing…' : 'Repair'}</button>
          </span>
        </Row>
      </section>
    </>
  );
}

const DAYS = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'];

function Scheduler() {
  const queues = useApp((s) => s.queues);
  return (
    <>
      <Head title="Scheduler" sub="Queues run a few downloads at a time, optionally on a schedule." />
      {queues.map((q) => <QueueCard key={q.id} q={q} />)}
      <div className="pad-x mt12">
        <button className="btn" onClick={() => api.saveQueue({ id: 0, name: 'New queue', maxConcurrent: 2, schedule: { start: '01:00', stop: null, days: [] }, running: false, afterDone: 'nothing' })}>
          <Icon d={P.plus} size={14} />Add queue
        </button>
      </div>
    </>
  );
}

function QueueCard({ q }: { q: Queue }) {
  const [d, setD] = useState(q);
  useEffect(() => { setD(q); }, [q]);
  const dirty = JSON.stringify(d) !== JSON.stringify(q);
  const id = `q${q.id}`;
  return (
    <section className="set-card" aria-label={q.name}>
      <Row label="Name" htmlFor={`${id}-name`}><input id={`${id}-name`} className="field w200" value={d.name} onChange={(e) => setD({ ...d, name: e.target.value })} /></Row>
      <Row label="Downloads at a time" htmlFor={`${id}-max`}><input id={`${id}-max`} type="number" min={1} max={16} className="field w80" value={d.maxConcurrent} onChange={(e) => setD({ ...d, maxConcurrent: Math.max(1, Math.min(16, Number(e.target.value) || 1)) })} /></Row>
      <Row label="Run on a schedule" hint={d.schedule ? undefined : 'Runs whenever it has downloads'}>
        <Switch label="Run on a schedule" on={!!d.schedule} onChange={(v) => setD({ ...d, schedule: v ? { start: '01:00', stop: '07:00', days: [] } : null })} />
      </Row>
      {d.schedule && (
        <Row label="Start / stop" hint={d.schedule.days.length ? undefined : 'Every day'}>
          <span className="row gap8 wrap">
            <input type="time" aria-label="Start time" className="field w100" value={d.schedule.start} onChange={(e) => setD({ ...d, schedule: { ...d.schedule!, start: e.target.value } })} />
            <input type="time" aria-label="Stop time" className="field w100" value={d.schedule.stop ?? ''} onChange={(e) => setD({ ...d, schedule: { ...d.schedule!, stop: e.target.value || null } })} />
            <span role="group" aria-label="Days" className="days">
              {DAYS.map((n, i) => (
                <button key={n} aria-label={n} aria-pressed={d.schedule!.days.includes(i)} onClick={() => setD({ ...d, schedule: { ...d.schedule!, days: d.schedule!.days.includes(i) ? d.schedule!.days.filter((x) => x !== i) : [...d.schedule!.days, i].sort() } })}>{n[0]}</button>
              ))}
            </span>
          </span>
        </Row>
      )}
      <Row label="When the queue finishes">
        <Segmented label="When the queue finishes" value={d.afterDone} options={[['nothing', 'Nothing'], ['sleep', 'Sleep'], ['shutdown', 'Shut down']]} onChange={(afterDone) => setD({ ...d, afterDone })} />
      </Row>
      <div className="set-row">
        <span className={`grow f12 ${q.running ? 'tone-ok' : 'c3'}`}>{q.running ? 'Running' : 'Stopped'}</span>
        <button className="btn sm" onClick={() => (q.running ? api.stopQueue(q.id) : api.startQueue(q.id))}>{q.running ? 'Stop' : 'Start now'}</button>
        <button className="btn-primary sm" disabled={!dirty} onClick={() => api.saveQueue(d)}>Save</button>
      </div>
    </section>
  );
}

function Appearance({ ui, saveUi }: { ui: UiPrefs; saveUi: (p: Partial<UiPrefs>) => Promise<void> }) {
  const solid = forcedSolid();
  const themes: [UiPrefs['theme'], string, string][] = [['dark', 'Dark', 'Obsidian'], ['light', 'Light', 'Porcelain'], ['system', 'Match system', 'Follows the OS']];
  const mats: [UiPrefs['glass'], string, string][] = [['liquid', 'Liquid', 'Blur and rim light'], ['frosted', 'Frosted', 'Lighter blur'], ['solid', 'Solid', 'No blur, for older GPUs and remote desktop']];
  return (
    <>
      <Head title="Appearance" sub="How the app looks on this computer. Changes apply instantly." />
      <section aria-label="Theme" className="pad-x mt16">
        <h2 className="label mb8">THEME</h2>
        <div className="grid3">
          {themes.map(([id, label, hint]) => (
            <button key={id} className="pick-card" aria-pressed={ui.theme === id} onClick={() => saveUi({ theme: id })}>
              <span className={`theme-prev ${id}`} aria-hidden="true"><span className="tp-side" /><span className="tp-sheet" /><span className="tp-l l1" /><span className="tp-l l2" /><span className="tp-l l3" /></span>
              <span className="row-between mt7 fw500"><span>{label}</span><span className="f11 fw400 c3">{hint}</span></span>
            </button>
          ))}
        </div>
      </section>
      <section aria-label="Glass material" className="pad-x mt16">
        <h2 className="label mb8">GLASS MATERIAL</h2>
        <div className="grid3">
          {mats.map(([id, label, hint]) => (
            <button key={id} className="pick-card" aria-pressed={ui.glass === id} onClick={() => saveUi({ glass: id })}>
              <span className="mat-prev" aria-hidden="true"><span className={`mat-chip mat-${id}`}><span>Downloading</span><span className="mono">48.6 MB/s</span></span></span>
              <span className="block mt7 fw500">{label}</span>
              <span className="block mt1 f115 c3">{hint}</span>
            </button>
          ))}
        </div>
        <p className="f115 c3 row gap6 mt8"><Icon d={P.info} size={13} sw={2} />{solid ? 'Solid is in use now: the system asked for reduced transparency.' : 'Auto: Solid is used when the system asks for reduced transparency or the GPU is software-rendered'}</p>
      </section>
      <section aria-label="Details" className="set-card">
        <Row label="Accent color" hint="Active downloads, selection and focus rings">
          <span className="row gap8">
            {ACCENTS.map(([hex, n]) => (
              <button key={hex} className="swatch" aria-label={`Accent: ${n}`} aria-pressed={ui.accent === hex} style={{ background: hex, ['--sw' as string]: hex }} onClick={() => saveUi({ accent: hex })} />
            ))}
          </span>
        </Row>
        <Row label="Density" hint={ui.density === 'compact' ? 'Compact rows: 32 px, one line' : 'Comfortable rows: 54 px, two lines'}>
          <Segmented label="Density" value={ui.density} options={[['comfortable', 'Comfortable'], ['compact', 'Compact']]} onChange={(density) => saveUi({ density })} />
        </Row>
        <Row label="Window style" hint={ui.windowStyle === 'platform' ? 'Window buttons look like this OS' : 'Same glass buttons on every OS'}>
          <Segmented label="Window style" value={ui.windowStyle} options={[['platform', 'Platform controls'], ['unified', 'Unified']]} onChange={(windowStyle) => saveUi({ windowStyle })} />
        </Row>
        <Row label="Motion" hint={ui.motion === 'full' ? 'Progress glides, dialogs ease in' : 'No easing; follows the OS setting'}>
          <Segmented label="Motion" value={ui.motion} options={[['full', 'Full'], ['reduced', 'Reduced']]} onChange={(motion) => saveUi({ motion })} />
        </Row>
        <Row label="Text size" hint="Applies to every window">
          <span className="row gap10">
            <button className="ts-btn small" aria-label="Smaller text" onClick={() => saveUi({ textSize: Math.max(11, ui.textSize - 1) })}>A</button>
            <input type="range" className="range w180" aria-label="Text size" min={11} max={16} value={ui.textSize} style={{ ['--p' as string]: `${((ui.textSize - 11) / 5) * 100}%` }} onChange={(e) => saveUi({ textSize: Number(e.target.value) })} />
            <button className="ts-btn large" aria-label="Larger text" onClick={() => saveUi({ textSize: Math.min(16, ui.textSize + 1) })}>A</button>
            <span className="mono f12 c2 w40 r">{ui.textSize} px</span>
          </span>
        </Row>
      </section>
    </>
  );
}
