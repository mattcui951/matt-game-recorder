import type { LanguageSetting } from './i18n.svelte';

export type Timing = { before: number; after: number };

export type GameSettings = {
  enabled: boolean;
  openAppOnEnd: boolean;
  dashboardOnSecondary: boolean;
  collectApm: boolean;
  captureCursor: boolean;
  captureMode: 'manual' | 'highlights' | 'match' | 'session';
  /** Highlights without event data. */
  noEvents: 'match' | 'nothing';
  events: Record<string, boolean>;
  timing: Record<string, Timing>;
  hotkeys: {
    bookmarkToggle: string;
    bookmarkToggleBefore: number;
    placeBookmark: string;
    placeBefore: number;
    placeAfter: number;
    screenshot: string;
    toggleApp: string;
    toggleWebcam: string;
    toggleDashboard: string;
    dashboardLayout: string;
    ultimateKey: string;
  };
};

export type CustomTheme = { id: string; name: string; dark: boolean; colors: Record<string, string> };

export type Appearance = {
  theme: string;
  followSystem: boolean;
  lightTheme: string;
  darkTheme: string;
  /** Tweaks to built-in themes: theme id -> token -> #rrggbb. */
  overrides: Record<string, Record<string, string>>;
  fontUi: string;
  fontScore: string;
  uiScale: number;
  corners: 'sharp' | 'default' | 'round';
  /** Letters and numbers only, percent: 80 to 150 in steps of 5. */
  textSize: number;
  /** '' (from the theme), 'soft', 'bright', 'warm' or #rrggbb. */
  textColor: string;
  density: 'compact' | 'standard' | 'spacious';
  detail: 'simple' | 'standard' | 'full';
  customThemes: CustomTheme[];
  windowBg: string;
};

export type Settings = {
  appearance: Appearance;
  ui: {
    libraryView: 'table' | 'grid';
    showApm: boolean;
    volume: number;
    /** Main window Ctrl+wheel zoom, percent. */
    zoom: number;
    timelineFilter: string[];
  };
  general: {
    captureOwnWindows: boolean;
    captureNotifications: boolean;
    discordPresence: boolean;
    discordAppId: string;
    watermark: boolean;
    startWithWindows: boolean;
    layout: 'art' | 'plain';
    language: LanguageSetting;
    checkUpdates: boolean;
  };
  video: {
    preset: 'low' | 'medium' | 'high' | 'custom';
    resolution: number;
    bitrateKbps: number;
    fps: number;
    force169: boolean;
    cropMode: 'fit' | 'stretch';
    encoder: string;
    encoderPreset: string;
    buffer: 'ram' | 'disk';
  };
  audio: {
    systemEnabled: boolean;
    systemDevice: string;
    systemVolume: number;
    micEnabled: boolean;
    micDevice: string;
    micVolume: number;
    gameOnly: boolean;
    micMono: boolean;
  };
  webcam: { enabled: boolean; device: string; mode: 'always' | 'visible' };
  screenRecorder: {
    captureCursor: boolean;
    showBorder: boolean;
    display: number;
    hotkeyToggle: string;
    hotkeyBookmark: string;
    bookmarkBefore: number;
    bookmarkAfter: number;
  };
  storage: { mode: 'manual' | 'auto'; limitGb: number; ageLimitEnabled: boolean; ageLimitMonths: number; keepDeletedDays: number; mediaFolder: string; extraFolders: string[]; recordFirst: string; lowSpaceMatches: number; whenLow: 'warn' | 'deleteOldest' | 'smaller' | 'highlights' };
  notifications: { sessionStart: boolean; matchStart: boolean; matchEnd: boolean; manualCapture: boolean; gameEventCapture: boolean; enabled: boolean; lowSpace: boolean };
  games: {
    lol: GameSettings;
    tft: { enabled: boolean; openAppOnEnd: boolean };
  };
};

export type Kda = { kills: number; deaths: number; assists: number };

export type RecEvent = {
  t: number;
  kind: string;
  label: string;
  multi?: number;
  before: number;
  after: number;
  /** The other champion (Data Dragon key): who was killed, or who killed you. */
  champion?: string;
  /** Multikills: seconds from the streak's first kill (`t`) to its last. */
  span?: number;
};

export type Session = {
  id: string;
  game: string;
  title: string;
  startedAt: string;
  endedAt?: string | null;
  champion?: string | null;
  championKey?: string | null;
  kda?: Kda | null;
  result?: 'win' | 'loss' | null;
  gameMode?: string | null;
  captureMode: string;
  relDir: string;
};

export type Recording = {
  id: string;
  sessionId: string;
  kind: 'match' | 'session' | 'highlight' | 'manual' | 'clip' | 'screen' | 'export' | 'supercut' | 'screenshot';
  title: string;
  file: string;
  thumb?: string | null;
  createdAt: string;
  duration: number;
  size: number;
  width: number;
  height: number;
  fps: number;
  codec: string;
  /** Highlight and manual clips: where the clip starts in the match's recording, in seconds. */
  matchStart?: number;
  favorite: boolean;
  events: RecEvent[];
  apm?: number[];
  sourceId?: string | null;
  /** Original file this recording was imported from. */
  importedFrom?: string | null;
  deletedAt?: string | null;
  originalDir?: string | null;
  relDir: string;
};

export type Snapshot = { sessions: Session[]; recordings: Recording[] };

export type Status = {
  state: 'idle' | 'waiting' | 'recording' | 'saving' | 'error' | 'full';
  game?: string | null;
  mode?: string | null;
  sessionId?: string | null;
  title?: string | null;
  elapsed: number;
  champion?: string | null;
  championKey?: string | null;
  kda?: Kda | null;
  eventsStatus: 'good' | 'partial' | 'down' | 'idle';
  events: RecEvent[];
  clipsSaved: number;
  bookmarking: boolean;
  screenRecording: boolean;
  screenElapsed: number;
  message?: string | null;
  apm: number;
};

export type CpuAssist = { on: boolean; available: boolean; speedup: number | null; measuring: boolean };

export type UpdateState = {
  phase: 'idle' | 'checking' | 'available' | 'downloading' | 'installing' | 'error';
  version: string | null;
  progress: number | null;
  error: string | null;
  checkedAt: number | null;
};

export type Job = {
  id: string;
  kind: string;
  /** An import's source: "outplayed" | "library". */
  tag: string;
  title: string;
  state: 'running' | 'done' | 'error' | 'cancelled';
  progress: number;
  message?: string | null;
  resultId?: string | null;
  pausable: boolean;
  paused: boolean;
  elapsed: number;
};

export type DiskInfo = {
  /** Null when the drive cannot be measured. */
  free: number | null;
  total: number | null;
  library: number;
  level: 'ok' | 'low' | 'critical' | 'unknown';
  /** Matches there is still room for; null when the free space is unknown. */
  matchesLeft: number | null;
  /** Expected size of one match now, and with "Record smaller files". */
  estimate: number;
  smaller: { bitrateKbps: number; estimate: number };
  drive: string;
  /** Free space over all connected folders, each drive once. */
  freeAll: number | null;
  /** Recordings on the drive the next match goes to. */
  libraryHere: number;
  /** The recording folders in order of use. */
  folders: RecordingFolder[];
};

export type RecordingFolder = {
  path: string;
  drive: string;
  connected: boolean;
  free: number | null;
  matchesLeft: number | null;
  recordings: number;
  bytes: number;
  main: boolean;
};

export type Devices = {
  audio: { outputs: { id: string; name: string }[]; inputs: { id: string; name: string }[] };
  webcams: string[];
  monitors: { index: number; handle: number; name: string; primary: boolean; width: number; height: number }[];
  encoders: { id: string; label: string; available: boolean }[];
};

export type ProjectClip = { id: string; recordingId: string; start: number; end: number; crop: 'fit' | 'fill' | 'stretch'; volume: number };

export type Project = {
  id: string;
  name: string;
  createdAt: string;
  updatedAt: string;
  aspect: string;
  volume: number;
  protect: boolean;
  watermark: boolean;
  media: string[];
  clips: ProjectClip[];
};

export type OutplayedScan = {
  folder?: string | null;
  files: number;
  bytes: number;
  withEvents: number;
  alreadyImported: number;
  deletedAfterImport: number;
  /** Free space on the media folder's drive. */
  freeBytes: number;
  /** The Outplayed folder is on the media folder's drive. */
  sameDrive: boolean;
};

/** The operating system the app runs on. */
export type Platform = 'windows' | 'macos';

export interface Permissions {
  screen: boolean;
  input: boolean;
}
