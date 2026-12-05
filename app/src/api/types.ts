// Mirror of crates/core/src/model.rs + crates/media/src/lib.rs (camelCase JSON). Keep in sync.

export type Id = number;

export interface Segment {
  start: number;
  end: number;
  done: number;
}

export type Status = 'queued' | 'downloading' | 'converting' | 'paused' | 'completed' | 'failed';

// --- media (dm-media) ---
export type Container = 'mp4' | 'mkv' | 'webm';
export type AudioFormat = 'mp3' | 'm4a' | 'opus' | 'wav' | 'flac';

export type MediaChoice =
  | { mode: 'video'; selector: string; container: Container; subtitles: boolean; embedThumbnailAndChapters: boolean }
  | { mode: 'audio'; format: AudioFormat; kbps: number; coverArt: boolean; tags: boolean; normalize: boolean };

export interface MediaFormat {
  selector: string;
  label: string;
  height: number | null;
  vcodec: string | null;
  fps: number | null;
  approxSize: number | null;
}

export interface PlaylistEntry {
  url: string;
  title: string;
}

export interface MediaInfo {
  url: string;
  title: string;
  durationSecs: number | null;
  thumbnail: string | null;
  /** Best first. */
  formats: MediaFormat[];
  /** Non-empty when the URL is a playlist. */
  entries: PlaylistEntry[];
  isLive: boolean;
}

// --- core model ---
export type Kind = { type: 'file' } | { type: 'media'; choice: MediaChoice };

export interface Download {
  id: Id;
  url: string;
  kind: Kind;
  fileName: string;
  dir: string;
  path: string | null;
  category: string;
  queueId: Id;
  status: Status;
  size: number | null;
  downloaded: number;
  speed: number;
  etaSecs: number | null;
  activeConnections: number;
  maxConnections: number;
  speedLimit: number | null;
  resumable: boolean | null;
  error: string | null;
  description: string | null;
  referrer: string | null;
  /** Unix ms. */
  addedAt: number;
  finishedAt: number | null;
  segments: Segment[];
}

export interface AddRequest {
  url: string;
  kind?: Kind | null;
  fileName?: string | null;
  dir?: string | null;
  category?: string | null;
  queueId?: Id | null;
  /** false = add paused ("Download later"). */
  start: boolean;
  description?: string | null;
  referrer?: string | null;
  headers?: [string, string][];
}

export interface ProbeInfo {
  url: string;
  fileName: string;
  size: number | null;
  resumable: boolean;
  contentType: string | null;
  category: string;
  suggestedPath: string;
  duplicateOf: Download | null;
}

export type AfterDone = 'nothing' | 'sleep' | 'shutdown';

export interface Schedule {
  /** "HH:MM" local time. */
  start: string;
  stop: string | null;
  /** 0 = Sunday .. 6 = Saturday. Empty = every day. */
  days: number[];
}

export interface Queue {
  id: Id;
  name: string;
  maxConcurrent: number;
  schedule: Schedule | null;
  running: boolean;
  afterDone: AfterDone;
}

export interface Category {
  name: string;
  extensions: string[];
  dir: string;
}

export interface Settings {
  downloadDir: string;
  categories: Category[];
  connections: number;
  speedLimit: number | null;
  maxRetries: number;
  clipboardWatch: boolean;
  notifyOnComplete: boolean;
  browserIntegration: boolean;
  /** Opaque UI preferences, see UiPrefs. */
  ui: unknown;
}

export interface ProgressTick {
  id: Id;
  downloaded: number;
  size: number | null;
  speed: number;
  etaSecs: number | null;
  activeConnections: number;
  segments: Segment[];
}

export interface CaptureRequest {
  requestId: string;
  browser: string | null;
  items: AddRequest[];
  /** true = open the Video dialog for items[0].url. */
  media: boolean;
}

export type CoreEvent =
  | { type: 'added'; download: Download }
  | { type: 'updated'; download: Download }
  | { type: 'removed'; id: Id }
  | { type: 'progress'; ticks: ProgressTick[]; totalSpeed: number }
  | { type: 'queuesChanged'; queues: Queue[] }
  | { type: 'settingsChanged'; settings: Settings }
  | { type: 'capture'; request: CaptureRequest }
  | { type: 'afterDonePending'; action: AfterDone; seconds: number };

export interface BrowserStatus {
  registered: boolean;
  browsers: string[];
}

// --- UI-only (stored in Settings.ui) ---
export interface UiPrefs {
  theme: 'dark' | 'light' | 'system';
  glass: 'liquid' | 'frosted' | 'solid';
  accent: string;
  density: 'comfortable' | 'compact';
  windowStyle: 'platform' | 'unified';
  motion: 'full' | 'reduced';
  textSize: number;
  video?: { container: Container; audioFormat: AudioFormat; kbps: number };
}

export const DEFAULT_UI: UiPrefs = {
  theme: 'dark',
  glass: 'liquid',
  accent: '#6f8dff',
  density: 'comfortable',
  windowStyle: 'platform',
  motion: 'full',
  textSize: 13,
};
