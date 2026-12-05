// The one door to the backend. Inside Tauri it invokes the Rust commands of
// docs/plan/CONTRACTS.md; in a plain browser it talks to the in-memory mock.
import type {
  AddRequest, AudioFormat, BrowserStatus, CaptureRequest, CoreEvent, Download, Id, MediaInfo, ProbeInfo, Queue, Settings,
  ToolStatus, UpdateReport,
} from './types';

export const inTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;

async function call<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
  if (inTauri) {
    const { invoke } = await import('@tauri-apps/api/core');
    return invoke<T>(cmd, args);
  }
  const { mockInvoke } = await import('./mock');
  return mockInvoke(cmd, args) as Promise<T>;
}

export const api = {
  listDownloads: () => call<Download[]>('list_downloads'),
  getDownload: (id: Id) => call<Download>('get_download', { id }),
  probeUrl: (url: string) => call<ProbeInfo>('probe_url', { url }),
  addDownload: (req: AddRequest) => call<Download>('add_download', { req }),
  pause: (id: Id) => call<void>('pause', { id }),
  resume: (id: Id) => call<void>('resume', { id }),
  remove: (id: Id, deleteFile: boolean) => call<void>('remove', { id, deleteFile }),
  pauseAll: () => call<void>('pause_all'),
  resumeAll: () => call<void>('resume_all'),
  changeUrl: (id: Id, url: string) => call<void>('change_url', { id, url }),
  setDownloadLimit: (id: Id, bytesPerSec: number | null) => call<void>('set_download_limit', { id, bytesPerSec }),
  setConnections: (id: Id, n: number) => call<void>('set_connections', { id, n }),
  getSettings: () => call<Settings>('get_settings'),
  setSettings: (settings: Settings) => call<Settings>('set_settings', { settings }),
  listQueues: () => call<Queue[]>('list_queues'),
  saveQueue: (queue: Queue) => call<Queue>('save_queue', { queue }),
  startQueue: (id: Id) => call<void>('start_queue', { id }),
  stopQueue: (id: Id) => call<void>('stop_queue', { id }),
  cancelAfterDone: () => call<void>('cancel_after_done'),
  mediaInspect: (url: string, cookie?: string) => call<MediaInfo>('media_inspect', { url, cookie: cookie ?? null }),
  convertFile: (path: string, format: AudioFormat, kbps: number) => call<Download>('convert_file', { path, format, kbps }),
  toolsStatus: () => call<ToolStatus[]>('tools_status'),
  /** Check GitHub and install newer verified helpers; rejects while a video job runs. */
  updateTools: () => call<UpdateReport>('update_tools'),
  resetTools: () => call<ToolStatus[]>('reset_tools'),
  answerCapture: (requestId: string, accepted: boolean) => call<void>('answer_capture', { requestId, accepted }),
  /** The pending capture a capture-<id> / video window was opened for (null once answered). */
  getCapture: (requestId: string) => call<CaptureRequest | null>('get_capture', { requestId }),
  // shell-only
  openFile: (id: Id) => call<void>('open_file', { id }),
  showInFolder: (id: Id) => call<void>('show_in_folder', { id }),
  /** main | video | settings | mini | dropzone | progress-<id> | capture-<requestId> */
  openWindow: (label: string) => call<void>('open_window', { label }),
  pickFolder: () => call<string | null>('pick_folder'),
  pickFiles: () => call<string[]>('pick_files'),
  readClipboard: () => call<string | null>('read_clipboard'),
  browserStatus: () => call<BrowserStatus>('browser_status'),
  repairBrowser: () => call<BrowserStatus>('repair_browser'),
  /** Save the log files as one text file (save dialog); null if cancelled. */
  exportLogs: () => call<string | null>('export_logs'),
};

/** Subscribe to "dm://event". Returns an unsubscribe function. */
export function onEvent(cb: (e: CoreEvent) => void): () => void {
  let off: (() => void) | undefined;
  let dead = false;
  const sub = inTauri
    ? import('@tauri-apps/api/event').then(({ listen }) => listen<CoreEvent>('dm://event', (e) => cb(e.payload)))
    : import('./mock').then(({ mockSubscribe }) => mockSubscribe(cb));
  sub.then((u) => (dead ? u() : (off = u)));
  return () => {
    dead = true;
    off?.();
  };
}

export type ShellAction = 'addUrl' | 'customSpeedLimit';

/** "dm://shell": tray actions sent to the main window. */
export function onShell(cb: (a: ShellAction) => void): () => void {
  if (!inTauri) return () => {};
  let off: (() => void) | undefined;
  let dead = false;
  import('@tauri-apps/api/event')
    .then(({ listen }) => listen<ShellAction>('dm://shell', (e) => cb(e.payload)))
    .then((u) => (dead ? u() : (off = u)));
  return () => {
    dead = true;
    off?.();
  };
}

/** Window buttons. Outside Tauri they are no-ops except close, which the caller handles. */
export async function windowAction(action: 'minimize' | 'maximize' | 'close') {
  if (!inTauri) return;
  const { getCurrentWindow } = await import('@tauri-apps/api/window');
  const w = getCurrentWindow();
  if (action === 'minimize') await w.minimize();
  else if (action === 'maximize') await w.toggleMaximize();
  else await w.close();
}

export async function copyText(text: string) {
  if (inTauri) {
    const { writeText } = await import('@tauri-apps/plugin-clipboard-manager');
    return writeText(text);
  }
  return navigator.clipboard?.writeText(text);
}

export async function autostart(enable?: boolean): Promise<boolean> {
  if (!inTauri) return false;
  const a = await import('@tauri-apps/plugin-autostart');
  if (enable === true) await a.enable();
  if (enable === false) await a.disable();
  return a.isEnabled();
}
