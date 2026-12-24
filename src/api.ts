import { invoke } from '@tauri-apps/api/core';
import type { Lang } from './i18n';

export interface Settings {
  outputDir: string | null;
  concurrency: number;
  format: string;
  videoQuality: string;
  audioQuality: string;
  organizeByPlaylist: boolean;
  clipboardWatch: boolean;
  notifications: boolean;
  autoUpdate: boolean;
  hotkey: boolean;
  speedLimit: number;
  skipDownloaded: boolean;
  subtitles: string;
  subtitleLangs: string;
  cookiesBrowser: string;
  cookiesScope: string;
  theme: string;
  language: string;
  phone: boolean;
}

export interface NewJob {
  url: string;
  title: string;
  uploader: string | null;
  thumbnail: string | null;
  duration: number | null;
  format: string;
  videoQuality: string;
  res?: number;
  audioQuality: string;
  trimStart?: number | null;
  trimEnd?: number | null;
  isLive?: boolean;
  playlistTitle?: string;
  playlistIndex?: number;
  infoFile?: string | null;
  item?: number | null;
}

export interface Job extends NewJob {
  id: string;
  status: 'queued' | 'running' | 'retrying' | 'paused' | 'done' | 'error';
  stage: 'read' | 'download' | 'convert';
  percent: number | null;
  downloaded: number | null;
  total: number | null;
  speed: number | null;
  eta: number | null;
  file: string | null;
  bytes: number | null;
  existed: boolean;
  error: string | null;
}

export interface HistoryEntry {
  id: string;
  title: string;
  uploader: string | null;
  thumbnail: string | null;
  url: string;
  format: string;
  duration: number | null;
  file: string | null;
  bytes: number | null;
  completedAt: number;
}

/** Hoja de fotogramas pequeños: `cols` por `rows` en cada imagen, `fps` por segundo de vídeo. */
export interface Board {
  width: number;
  height: number;
  cols: number;
  rows: number;
  fps: number;
  /** Fotogramas en total. La última hoja viene recortada a los que quedan. */
  count: number;
  urls: string[];
}

export interface Peek {
  title: string | null;
  uploader: string | null;
  thumbnail: string | null;
}

export interface Video extends Peek {
  kind: 'video';
  title: string;
  duration: number | null;
  url: string;
  isLive: boolean;
  /** `name` es como se la llama (1080); `res`, su lado corto real. */
  formats: { name: number; res: number; bytes: number | null }[];
  chapters: { title: string; start: number }[];
  boards: { strip: Board; scrub: Board } | null;
  inPlaylist: boolean;
  infoFile: string | null;
}

export interface Entry extends Peek {
  id: string;
  title: string;
  duration: number | null;
  url: string;
  /** Su número, si son varios vídeos de una misma publicación. */
  item: number | null;
}

export interface Playlist {
  kind: 'playlist';
  title: string;
  uploader: string | null;
  entries: Entry[];
}

export interface Engines {
  ready: boolean;
  busy: boolean;
  step: string | null;
  done: number;
  total: number;
  error: string | null;
  version: string | null;
  js: string | null;
}

/** La puerta para el móvil. */
export interface PhoneState {
  on: boolean;
  /** Lo que lleva el QR. Sin wifi ni cable, nada. */
  url: string | null;
  inside: boolean;
}

export const api = {
  ready: () => invoke<void>('ready'),
  peek: (url: string) => invoke<Peek | null>('peek_link', { url }),
  readLink: (url: string, asList: boolean) => invoke<Video | Playlist>('read_link', { url, asList }),
  isList: (url: string) => invoke<boolean>('is_list', { url }),
  cancelRead: () => invoke<void>('cancel_read'),
  art: (url: string) => invoke<{ file: string; h: number; c: number }>('art_get', { url }),
  queue: () => invoke<Job[]>('queue_get'),
  add: (items: NewJob[]) => invoke<void>('queue_add', { items }),
  pause: (id: string) => invoke<void>('queue_pause', { id }),
  resume: (id: string) => invoke<void>('queue_resume', { id }),
  remove: (id: string) => invoke<void>('queue_remove', { id }),
  clearDone: () => invoke<void>('queue_clear_done'),
  settings: () => invoke<Settings>('settings_get'),
  saveSettings: (settings: Settings) => invoke<Settings>('settings_set', { settings }),
  /** El que toca de verdad: «system» ya resuelto con el de Windows. */
  language: () => invoke<Lang>('language'),
  outputFolder: () => invoke<string>('output_folder'),
  pickFolder: () => invoke<string | null>('pick_folder'),
  history: () => invoke<HistoryEntry[]>('history_get'),
  forget: (id: string) => invoke<HistoryEntry[]>('history_remove', { id }),
  clearHistory: () => invoke<HistoryEntry[]>('history_clear'),
  reveal: (path: string) => invoke<void>('reveal', { path }),
  play: (path: string) => invoke<void>('play', { path }),
  openFolder: () => invoke<void>('open_folder'),
  browsers: () => invoke<{ id: string; label: string }[]>('browsers'),
  clipboardLink: () => invoke<string | null>('clipboard_link'),
  engines: () => invoke<Engines>('engines_get'),
  updateEngines: () => invoke<void>('engines_update'),
  phone: () => invoke<PhoneState>('phone_get'),
  phoneOpen: () => invoke<void>('phone_open'),
  phoneClose: () => invoke<void>('phone_close'),
  phoneRenew: () => invoke<void>('phone_renew'),
};
