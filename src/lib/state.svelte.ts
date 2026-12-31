import { open as openDialog } from '@tauri-apps/plugin-dialog';
import { emit, listen } from '@tauri-apps/api/event';
import { api } from './api';
import { activeThemeId, applyAppearance, broadcastAppearance, DEFAULT_APPEARANCE, pageZoom, setWindowZoom, shownZoom, themeColors } from './appearance';
import { championsLocal } from './format.svelte';
import { applyLanguage, i18n, resolveLanguage, t, type LanguageSetting } from './i18n.svelte';
import { nextZoom, wheelNotches, zoomKey, type ZoomAction } from './zoom';
import type { Appearance, CpuAssist, DiskInfo, Job, Platform, Recording, Session, Settings, Snapshot, Status, UpdateState } from './types';

export type LibraryRoute = { name: 'library'; tab: 'sessions' | 'favorites' | 'deleted' };
export type Route =
  | LibraryRoute
  | { name: 'session'; sessionId: string; recordingId?: string; at?: number }
  | { name: 'editor'; projectId?: string }
  | { name: 'settings'; page: string };

type Toast = { id: number; text: string; tone: 'info' | 'error' | 'ok'; action?: { label: string; run: () => void } };

const idleStatus: Status = { state: 'idle', elapsed: 0, eventsStatus: 'idle', events: [], clipsSaved: 0, bookmarking: false, screenRecording: false, screenElapsed: 0, apm: 0 };

export const app = $state({
  ready: false,
  /** The operating system, from the backend (until then a guess from the browser). */
  platform: (typeof navigator !== 'undefined' && /Mac/.test(navigator.platform) ? 'macos' : 'windows') as Platform,
  settings: null as Settings | null,
  mediaUrl: '',
  version: '',
  status: idleStatus as Status,
  library: { sessions: [], recordings: [] } as Snapshot,
  route: { name: 'library', tab: 'sessions' } as Route,
  /** The library as it was last left (which tab), for the way back to it. */
  lastLibrary: { name: 'library', tab: 'sessions' } as LibraryRoute,
  jobs: {} as Record<string, Job>,
  disk: null as DiskInfo | null,
  toasts: [] as Toast[],
  artReady: {} as Record<string, boolean>,
  cpuAssist: { on: false, available: false, speedup: null, measuring: false } as CpuAssist,
  update: { phase: 'idle', version: null, progress: null, error: null, checkedAt: null } as UpdateState,
  /** "Later" on the update banner hides it for that version until the app restarts. */
  updateDismissed: null as string | null,
  /** The low-space banner stays closed until the state is worse than this. */
  spaceDismissed: null as 'low' | 'critical' | null,
});

/** The operating system's name, for labels such as "Match Windows". */
export function osName(): string {
  return app.platform === 'macos' ? 'macOS' : 'Windows';
}

const RELEASES = 'https://github.com/mattcui951/matt-game-recorder/releases';

export function releaseUrl(version: string): string {
  return `${RELEASES}/tag/v${version}`;
}

/** Updating closes the app. Keep it open while waiting for a match, recording or saving. */
export function updateBlocked(): boolean {
  return app.status.screenRecording || app.status.state === 'waiting' || app.status.state === 'recording' || app.status.state === 'saving' || app.status.eventsStatus !== 'idle';
}

export async function checkUpdate() {
  try {
    app.update = await api.checkUpdate();
  } catch (e) {
    toast(errorText(e), 'error');
  }
}

export async function installUpdate() {
  try {
    await api.installUpdate();
  } catch (e) {
    toast(errorText(e), 'error');
  }
}

/**
 * View state. `libraryView` and `showApm` are remembered in settings (`settings.ui`, saved with
 * the rest when they change); the library date filter lasts while the app runs.
 */
export const ui = $state({
  libraryView: 'table' as 'table' | 'grid',
  showApm: false,
  // Library date filter; kept while you open a match and come back, not across restarts.
  libraryYear: null as number | null,
  libraryMonth: null as number | null,
  libraryDay: null as number | null,
  /** The "Make room" dialog is open. */
  makeRoom: false,
  /** "Make room" asked for the oldest matches, ready to select. */
  chooseOld: false,
});

$effect.root(() => {
  $effect(() => {
    const view = ui.libraryView;
    const apm = ui.showApm;
    const saved = app.settings?.ui;
    if (saved && (saved.libraryView !== view || saved.showApm !== apm)) {
      updateSettings((s) => {
        s.ui.libraryView = view;
        s.ui.showApm = apm;
      });
    }
  });
});

/** Change a remembered view choice (`settings.ui`). */
export function setUiPref<K extends keyof Settings['ui']>(key: K, value: Settings['ui'][K]) {
  if (app.settings && JSON.stringify(app.settings.ui[key]) !== JSON.stringify(value)) updateSettings((s) => {
      s.ui[key] = value;
    });
}

let toastId = 0;
export function toast(text: string, tone: Toast['tone'] = 'info', action?: Toast['action']) {
  const id = ++toastId;
  app.toasts.push({ id, text, tone, action });
  setTimeout(() => {
    app.toasts = app.toasts.filter((t) => t.id !== id);
  }, tone === 'error' ? 7000 : 4000);
}

// Jobs whose result the user is offered when they finish (see `offerResult`).
const resultHandlers = new Map<string, (resultId: string) => void>();

function jobEnded(j: Job) {
  const open = resultHandlers.get(j.id);
  resultHandlers.delete(j.id);
  if (open && j.state === 'done' && j.resultId) toast(t.common.ready(j.title), 'ok', { label: t.common.open, run: () => open(j.resultId!) });
}

/** When `job` finishes, a toast offers to open what it made. */
export function offerResult(job: string, open: (resultId: string) => void) {
  resultHandlers.set(job, open);
  const j = app.jobs[job];
  if (j && j.state !== 'running') jobEnded(j);
}

export function errorText(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export function go(route: Route) {
  if (app.route.name === 'library') app.lastLibrary = app.route;
  app.route = route;
}

/** Back to the list of matches, as it was left. Not to the previous page: after a few games in a
 *  row each match has opened itself on top of the last, and back would step through all of them. */
export function backToLibrary() {
  app.route = app.lastLibrary;
}

export function mediaSrc(r: { relDir: string }, file?: string | null): string {
  if (!file) return '';
  const path = [...r.relDir.split('/'), file].filter(Boolean).map(encodeURIComponent).join('/');
  return `${app.mediaUrl}media/${path}`;
}

export function cacheSrc(rel: string): string {
  return `${app.mediaUrl}media/${rel.split('/').map(encodeURIComponent).join('/')}`;
}

// Plain set (not state): artSrc is called from templates and derived values, which must not write state.
const artRequested = new Set<string>();

export function artSrc(key: string | null | undefined, kind: 'icon' | 'splash' = 'icon'): string {
  if (!key) return '';
  if (!artRequested.has(key)) {
    artRequested.add(key);
    api.ensureArt(key).then((ok) => {
      app.artReady[key] = ok;
    }).catch(() => {});
  }
  if (!app.artReady[key]) return '';
  return `${app.mediaUrl}art/${encodeURIComponent(kind === 'icon' ? `${key}.png` : `${key}_splash.jpg`)}`;
}

export async function refreshLibrary() {
  app.library = await api.getLibrary();
}

export async function refreshDisk() {
  try {
    app.disk = await api.diskInfo();
    if (app.disk.level === 'ok') app.spaceDismissed = null;
  } catch {
    /* disk info is best-effort */
  }
}

export async function addFolder() {
  const path = await openDialog({ directory: true, multiple: false });
  if (typeof path !== 'string') return;
  try {
    toast(t.folders.added(await api.addFolder(path)), 'ok');
    refreshDisk();
  } catch (e) {
    toast(errorText(e), 'error');
  }
}

export async function saveSettings(next: Settings) {
  const prev = app.settings;
  app.settings = next;
  try {
    await api.saveSettings($state.snapshot(next) as Settings);
  } catch (e) {
    app.settings = prev;
    toast(t.common.settingsNotSaved(errorText(e)), 'error');
  }
}

/** Mutate settings in place and persist (debounced so sliders do not spam disk). */
let saveTimer: ReturnType<typeof setTimeout> | undefined;
/** A change of ours is waiting to be saved: settings broadcast meanwhile are older than it. */
let savePending = false;
export function updateSettings(mut: (s: Settings) => void) {
  if (!app.settings) return;
  mut(app.settings);
  clearTimeout(saveTimer);
  savePending = true;
  saveTimer = setTimeout(() => {
    savePending = false;
    // The room for matches follows the settings.
    if (app.settings) api.saveSettings($state.snapshot(app.settings) as Settings).then(refreshDisk, (e) => toast(t.common.settingsNotSaved(errorText(e)), 'error'));
  }, 250);
}

/** Change the look: applied at once in every window, saved shortly after. */
export function setAppearance(mut: (a: Appearance) => void) {
  updateSettings((s) => {
    mut(s.appearance);
    s.appearance.windowBg = themeColors(s.appearance, activeThemeId(s.appearance)).bg;
  });
  if (!app.settings) return;
  const a = $state.snapshot(app.settings.appearance) as Appearance;
  applyAppearance(a);
  broadcastAppearance(a);
}

/** Switch the UI language: applied at once in every window, saved shortly after. */
export function setLanguage(language: LanguageSetting) {
  updateSettings((s) => (s.general.language = language));
  useLanguage(language);
  emit('language', language).catch(() => {});
}

function useLanguage(language: string | undefined) {
  applyLanguage(language);
  const locale = i18n.locale;
  // The fallback fonts follow the language.
  if (app.settings) applyAppearance($state.snapshot(app.settings.appearance) as Appearance);
  if (locale !== 'en' && championsLocal.locale !== locale) {
    api.championNames(locale).then((names) => {
      if (i18n.locale !== locale) return;
      championsLocal.names = Object.fromEntries(Object.entries(names).map(([k, v]) => [k.toLowerCase(), v]));
      championsLocal.locale = locale;
    }).catch(() => {});
  }
}

export function liveRecordings(): Recording[] {
  return app.library.recordings.filter((r) => !r.deletedAt);
}

export function sessionById(id: string): Session | undefined {
  return app.library.sessions.find((s) => s.id === id);
}

export function recordingsOf(sessionId: string): Recording[] {
  return app.library.recordings.filter((r) => r.sessionId === sessionId && !r.deletedAt).sort((a, b) => a.createdAt.localeCompare(b.createdAt));
}

/**
 * Set the main window's zoom, from the Zoom row or the keyboard. An "Interface size" left from
 * before is part of the number shown, so the first change folds it into the zoom.
 */
export function setZoom(level: number) {
  if (!app.settings) return;
  updateSettings((s) => (s.ui.zoom = level));
  setWindowZoom(level, 100);
  if (app.settings.appearance.uiScale !== 100) setAppearance((a) => (a.uiScale = 100));
}

/** Ctrl+wheel and Ctrl/Cmd +, -, 0. For the main window only. */
function startZoom() {
  const zoom = (action: ZoomAction) => {
    if (!app.settings) return;
    const shown = shownZoom(app.settings.appearance, app.settings.ui.zoom);
    const level = nextZoom(shown, action, 100);
    if (level !== shown) setZoom(level);
  };
  setWindowZoom(app.settings!.ui.zoom);
  // Capture phase: some buttons stop keydown. A hotkey field that is listening keeps the keys.
  addEventListener('keydown', (e) => {
    const action = zoomKey(e, app.platform === 'macos');
    if (!action || (e.target as Element).closest?.('.hk.listening')) return;
    e.preventDefault();
    zoom(action);
  }, true);
  // Bubble phase: a view with its own Ctrl+wheel (the match timeline) has already claimed the event.
  let rest = 0;
  addEventListener('wheel', (e) => {
    if (!e.ctrlKey || e.defaultPrevented) return;
    e.preventDefault();
    // Chromium divides wheel deltas by the page zoom.
    const r = wheelNotches(rest, (e as WheelEvent & { wheelDeltaY: number }).wheelDeltaY * pageZoom());
    rest = r.rest;
    for (let i = 0; i < Math.abs(r.notches); i++) zoom(r.notches > 0 ? 'in' : 'out');
  }, { passive: false });
}

export async function init() {
  const boot = await api.bootstrap();
  boot.settings.appearance = { ...DEFAULT_APPEARANCE, ...(boot.settings.appearance ?? {}) };
  app.settings = boot.settings;
  ui.libraryView = boot.settings.ui.libraryView;
  ui.showApm = boot.settings.ui.showApm;
  i18n.system = boot.systemLanguage;
  app.platform = boot.platform;
  document.documentElement.dataset.platform = boot.platform;
  useLanguage(boot.settings.general.language);
  applyAppearance(boot.settings.appearance);
  if (location.hash !== '#dashboard') startZoom();
  // The system switching light/dark matters when the theme follows it.
  matchMedia('(prefers-color-scheme: dark)').addEventListener('change', () => {
    if (app.settings?.appearance.followSystem) setAppearance(() => {});
  });
  app.mediaUrl = boot.mediaUrl;
  app.version = boot.version;
  app.update = boot.update;
  if (boot.updatedFrom) toast(t.update.done(boot.version), 'ok');
  app.status = boot.status;
  await refreshLibrary();
  refreshDisk();
  setInterval(refreshDisk, 60_000);
  await listen<Status>('status', (e) => {
    app.status = e.payload;
  });
  await listen('library-changed', () => {
    refreshLibrary();
    refreshDisk();
  });
  await listen<Job>('job', (e) => {
    const j = e.payload;
    app.jobs[j.id] = j;
    if (j.state === 'error') toast(t.common.jobFailed(j.title, j.message ?? t.common.failedLower), 'error');
    if (j.state === 'done' && (j.kind === 'import' || j.kind === 'backup') && j.message) toast(j.message, 'ok');
    if (j.state !== 'running') {
      jobEnded(j);
      setTimeout(() => delete app.jobs[j.id], j.state === 'done' ? 6000 : 300);
    }
  });
  // Opening the live dashboard at match start must never launch an encoder benchmark.
  if (location.hash !== '#dashboard') app.cpuAssist = await api.importCpuAssist().catch(() => app.cpuAssist);
  await listen<Appearance>('appearance', (e) => {
    if (app.settings) app.settings.appearance = e.payload;
    applyAppearance(e.payload);
  });
  // Saved by any window: everyone works from the same settings.
  await listen<Settings>('settings', (e) => {
    if (savePending) return;
    const next = e.payload;
    next.appearance = { ...DEFAULT_APPEARANCE, ...(next.appearance ?? {}) };
    app.settings = next;
    ui.libraryView = next.ui.libraryView;
    ui.showApm = next.ui.showApm;
    if (resolveLanguage(next.general.language) !== i18n.locale) useLanguage(next.general.language);
  });
  await listen<UpdateState>('update', (e) => {
    app.update = e.payload;
  });
  await listen<LanguageSetting>('language', (e) => {
    if (app.settings) app.settings.general.language = e.payload;
    useLanguage(e.payload);
  });
  await listen<CpuAssist>('import-cpu-assist', (e) => {
    app.cpuAssist = e.payload;
  });
  // Jobs that started before this window opened (e.g. an import resumed at startup).
  for (const j of await api.listJobs().catch(() => [] as Job[])) app.jobs[j.id] = j;
  await listen<string>('open-session', (e) => go({ name: 'session', sessionId: e.payload }));
  app.ready = true;
}
