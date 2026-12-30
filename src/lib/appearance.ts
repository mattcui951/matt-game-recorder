// Applies the Appearance settings: theme colors, fonts, text size, spacing, corners and interface size.
// Everything is CSS custom properties on <html>, so every view follows without its own code.

import { emit } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { i18n, t } from './i18n.svelte';
import { bestInk, blend, calm, DEFAULT_THEME, isHex, readableColors, THEMES, TOKENS, type Colors, type ThemeDef, type TokenKey } from './themes';
import type { Appearance, CustomTheme } from './types';
import { resultZoom } from './zoom';

export const DEFAULT_APPEARANCE: Appearance = {
  theme: DEFAULT_THEME,
  followSystem: false,
  lightTheme: 'cafe-day',
  darkTheme: 'cafe',
  overrides: {},
  fontUi: '',
  fontScore: '',
  uiScale: 100,
  corners: 'default',
  textSize: 100,
  textColor: '',
  density: 'standard',
  detail: 'standard',
  customThemes: [],
  windowBg: '#0d1014',
};

/** What "Use the old look" sets, and nothing else. */
export const OLD_LOOK: Partial<Appearance> = { fontUi: '', fontScore: 'Rajdhani', textSize: 90, density: 'standard' };
/** What "Reset text and layout" sets back, besides the zoom; theme and colors stay. */
export const DEFAULT_LOOK: Partial<Appearance> = Object.fromEntries(
  (['fontUi', 'fontScore', 'textSize', 'textColor', 'density', 'detail', 'corners', 'uiScale'] as const).map((k) => [k, DEFAULT_APPEARANCE[k]]),
);
export const hasLook = (a: Appearance, look: Partial<Appearance>) => Object.entries(look).every(([k, v]) => a[k as keyof Appearance] === v);

/** Windows' UI font; on macOS the system font (SF Pro), which CSS can only reach as system-ui. */
export const DEFAULT_FONT_UI = typeof navigator !== 'undefined' && /Mac/.test(navigator.platform) ? 'System UI' : 'Segoe UI Variable Text';
export const DEFAULT_FONT_SCORE = 'Rajdhani';
/** Fonts that ship inside the app (always available, even if not installed on the system). */
export const BUNDLED_FONTS = ['Rajdhani', 'Chakra Petch', 'Inter', 'Atkinson Hyperlegible Next'];
/** Shown first in the font list, when they exist. */
export const SUGGESTED_FONTS = ['Segoe UI Variable Text', 'Inter', 'Atkinson Hyperlegible Next', 'Microsoft YaHei UI', 'Noto Sans SC'];
/** The family names the bundled variable fonts register themselves under. */
export const FACES: Record<string, string> = { Inter: 'Inter Variable', 'Atkinson Hyperlegible Next': 'Atkinson Hyperlegible Next Variable' };
export const fontName = (name: string) => (name === 'Segoe UI Variable Text' ? 'Segoe UI Variable' : name);

// The Rust reader validates the settings file; these repeat it for what does not pass through Rust.
export const clampSize = (v: unknown) => (typeof v === 'number' && Number.isFinite(v) ? Math.min(150, Math.max(80, Math.round(v / 5) * 5)) : 100);
const oneOf = <T extends string>(v: unknown, fallback: T, ...others: T[]): T => others.find((o) => o === v) ?? fallback;
export const textK = (a: Appearance) => clampSize(a.textSize) / 100;
/** Size of the timeline marks: unchanged up to 100 % text size, then a slow growth. Never spacing. */
export const markK = (ts: number) => 1 + 0.4 * Math.max(0, ts - 1);
/** Spacing choice: factor for padding and gaps, for control heights, library picture width, line height. */
const DENSITY = { compact: [0.7, 0.88, 88, 1.4], standard: [1, 1, 128, 1.5], spacious: [1.35, 1.18, 168, 1.6] };
export const densityOf = (a: Appearance) => oneOf(a.density, 'standard', 'compact', 'spacious');
export const detailOf = (a: Appearance) => oneOf(a.detail, 'standard', 'simple', 'full');
export const textColorOf = (a: Appearance) => (['soft', 'bright', 'warm'].includes(a.textColor) || (typeof a.textColor === 'string' && isHex(a.textColor)) ? a.textColor : '');

/** Text colour choices: [on dark themes, on light themes]. */
export const TEXT_COLORS: Record<string, [string, string]> = { soft: ['#cdd3da', '#343c45'], bright: ['#ffffff', '#000000'], warm: ['#f2e4cc', '#3b2d1c'] };

const CORNERS: Record<string, [number, number, number]> = { sharp: [1, 2, 2], default: [4, 6, 10], round: [6, 9, 14] };
const HAS_TAURI = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
const CACHE_KEY = 'mgr.theme';

/** A custom theme as a full theme: missing colors come from a built-in of the same lightness. */
export function customToTheme(c: CustomTheme): ThemeDef {
  const base = THEMES.find((x) => x.id === (c.dark ? 'cafe' : 'cafe-day'))!.colors;
  const colors = { ...base };
  for (const tk of TOKENS) if (isHex(c.colors[tk.key] ?? '')) colors[tk.key] = c.colors[tk.key].toLowerCase();
  return { id: c.id, name: c.name, dark: c.dark, colors, custom: true };
}

export function allThemes(a: Appearance): ThemeDef[] {
  return [...THEMES, ...a.customThemes.map(customToTheme)];
}

export function themeById(a: Appearance, id: string): ThemeDef {
  return allThemes(a).find((x) => x.id === id) ?? THEMES[0];
}

export const systemDark = () => typeof matchMedia === 'undefined' || matchMedia('(prefers-color-scheme: dark)').matches;

/** The theme in use right now (with "match Windows" on, it depends on Windows' mode). */
export function activeThemeId(a: Appearance): string {
  return a.followSystem ? (systemDark() ? a.darkTheme : a.lightTheme) : a.theme;
}

/** A theme's colors as stored: the theme, plus the user's tweaks to it. */
export function storedColors(a: Appearance, id: string): Colors {
  const th = themeById(a, id);
  const colors = { ...th.colors };
  for (const [k, v] of Object.entries(a.overrides[th.id] ?? {})) if (k in colors && isHex(v)) colors[k as TokenKey] = v.toLowerCase();
  return colors;
}

/**
 * Colors of a theme as applied: the stored ones, with the chosen text color, made readable.
 * The correction is never saved.
 */
export function themeColors(a: Appearance, id: string): Colors {
  const th = themeById(a, id);
  const colors = storedColors(a, id);
  const choice = textColorOf(a);
  if (choice) {
    // Secondary and muted text follow the main one.
    const [second, muted] = choice === 'bright' ? [0.1, 0.24] : [0.18, 0.36];
    colors.text = TEXT_COLORS[choice]?.[th.dark ? 0 : 1] ?? calm(choice.toLowerCase());
    colors.text2 = blend(colors.text, colors.bg, second);
    colors.text3 = blend(colors.text, colors.bg, muted);
  }
  return readableColors(colors, !!choice, th.colors.youInk);
}

function mix(a: string, b: string, t: number): string {
  const p = (h: string) => [1, 3, 5].map((i) => parseInt(h.slice(i, i + 2), 16));
  const [x, y] = [p(a), p(b)];
  return x.map((v, i) => Math.round(v + (y[i] - v) * t)).join(' ');
}

const font = (name: string, fallback: string) => `"${(FACES[name] ?? name).replace(/"/g, '')}", ${fallback}`;

// Windows' face first, then its macOS equivalent.
const CJK: Record<string, string> = {
  'zh-CN': "'Microsoft YaHei UI', 'PingFang SC'",
  'zh-TW': "'Microsoft JhengHei UI', 'PingFang TC'",
  ja: "'Yu Gothic UI', 'Hiragino Sans'",
  ko: "'Malgun Gothic', 'Apple SD Gothic Neo'",
};

/** What follows the chosen font, so names in every script show: the interface language's face first. */
function fallbackFonts(): string {
  const first = CJK[i18n.locale];
  const cjk = [...(first ? [first] : []), ...Object.values(CJK).filter((f) => f !== first)].join(', ');
  return `'Segoe UI Variable Text', 'Segoe UI', ${cjk}, system-ui, sans-serif`;
}

/** Every CSS variable the appearance controls. */
export function cssVars(a: Appearance, th: ThemeDef, c: Colors): Record<string, string> {
  const v: Record<string, string> = {};
  for (const tk of TOKENS) v[tk.css] = c[tk.key];
  // Text over video stays light whatever the theme, since video is dark behind it.
  v['--media-bg'] = th.dark ? `rgb(${mix(c.bgSunk, '#000000', 0.65)})` : '#121116';
  v['--media-ink'] = th.dark ? c.text : '#f4f4f7';
  // Light themes have dark accents; over video they need a lighter version to show.
  v['--media-accent'] = th.dark ? c.you : `rgb(${mix(c.you, '#ffffff', 0.45)})`;
  v['--media-ink-2'] = th.dark ? c.text3 : '#bdbdc8';
  v['--danger-ink'] = bestInk(c.death, ['#ffffff', c.bgSunk, '#000000']);
  const shade = mix(th.dark ? c.bgSunk : c.text, '#000000', th.dark ? 0.6 : 0.3);
  v['--shadow-pop'] = th.dark
    ? `0 10px 28px -6px rgb(${shade} / 0.7), 0 2px 6px rgb(${shade} / 0.5)`
    : `0 10px 28px -6px rgb(${shade} / 0.22), 0 2px 6px rgb(${shade} / 0.14)`;
  const [sm, md, lg] = CORNERS[a.corners] ?? CORNERS.default;
  v['--r-sm'] = `${sm}px`;
  v['--r-md'] = `${md}px`;
  v['--r-lg'] = `${lg}px`;
  // macOS's own font is only reachable as system-ui, which must then come before the other fallbacks.
  const ui = !a.fontUi && DEFAULT_FONT_UI === 'System UI' ? `system-ui, ${fallbackFonts()}` : font(a.fontUi || DEFAULT_FONT_UI, fallbackFonts());
  v['--font-ui'] = ui;
  // Titles and numbers use the interface font; big scores keep the scoreboard face.
  v['--font-title'] = v['--font-num'] = a.fontScore ? font(a.fontScore, ui) : ui;
  v['--font-display'] = font(a.fontScore || DEFAULT_FONT_SCORE, ui);

  const ts = textK(a);
  const [sp, height, thumb, lineHeight] = DENSITY[densityOf(a)];
  v['--ts'] = String(ts);
  v['--sp'] = String(sp);
  v['--hk'] = (height * (0.25 + 0.75 * ts) * 1.08).toFixed(3); // control heights
  v['--wk'] = (ts * 1.08).toFixed(3); // fixed widths of fields and panels
  v['--ik'] = ((0.4 + 0.6 * ts) * 1.06).toFixed(3); // icons
  v['--thumb'] = `${thumb}px`;
  v['--lh'] = String(lineHeight);
  return v;
}

/** What `applyAppearance` puts on <html>, and caches for the first paint. */
type Look = { vars: Record<string, string>; dark: boolean; detail?: string; density?: string };

function setLook({ vars, dark, detail = 'standard', density = 'standard' }: Look) {
  const root = document.documentElement;
  for (const [k, val] of Object.entries(vars)) root.style.setProperty(k, val);
  root.style.colorScheme = dark ? 'dark' : 'light';
  root.dataset.scheme = dark ? 'dark' : 'light';
  root.dataset.detail = detail;
  root.dataset.density = density;
}

/** Apply the cached look before the app has loaded its settings, so a light theme never flashes dark. */
export function applyCachedAppearance() {
  try {
    const cached = JSON.parse(localStorage.getItem(CACHE_KEY) ?? 'null') as Look | null;
    if (cached?.vars) setLook(cached);
  } catch {
    /* no cache yet */
  }
}

let lastZoom = 0;
let lastBg = '';
/** The appearance size and this window's Ctrl+wheel zoom, percent; the webview gets their product. */
let uiScale = 100;
let windowZoom = 100;

const sizeOf = (a: Appearance) => Math.min(150, Math.max(80, a.uiScale || 100));
/** The zoom the main window has: the level, times an "Interface size" left from before it. */
export const shownZoom = (a: Appearance, level: number) => resultZoom(sizeOf(a), level);

/** The webview zoom factor in use. */
export const pageZoom = () => resultZoom(uiScale, windowZoom) / 100;

function applyZoom() {
  const zoom = pageZoom();
  if (!HAS_TAURI || zoom === lastZoom) return;
  lastZoom = zoom;
  getCurrentWebview().setZoom(zoom).catch(() => {});
}

export function setWindowZoom(level: number, size = uiScale) {
  uiScale = size;
  windowZoom = level;
  applyZoom();
}

/** Apply `a` to this window. */
export function applyAppearance(a: Appearance) {
  const th = themeById(a, activeThemeId(a));
  const colors = themeColors(a, th.id);
  const look: Look = { vars: cssVars(a, th, colors), dark: th.dark, detail: detailOf(a), density: densityOf(a) };
  setLook(look);
  try {
    localStorage.setItem(CACHE_KEY, JSON.stringify(look));
  } catch {
    /* storage unavailable */
  }
  if (!HAS_TAURI) return;
  uiScale = sizeOf(a);
  applyZoom();
  if (colors.bg !== lastBg) {
    lastBg = colors.bg;
    getCurrentWindow().setBackgroundColor(colors.bg).catch(() => {});
  }
}

/** Tell the other windows (the live dashboard) to follow. */
export function broadcastAppearance(a: Appearance) {
  if (HAS_TAURI) emit('appearance', a).catch(() => {});
}

// ---------- theme files ----------

export const THEME_FILE_TYPE = 'matt-game-recorder-theme';

export function themeFile(name: string, dark: boolean, colors: Colors): string {
  return JSON.stringify({ type: THEME_FILE_TYPE, version: 1, name, dark, colors }, null, 2) + '\n';
}

/** Read a theme file. Accepts partial color sets; anything missing comes from a built-in theme. */
export function parseThemeFile(text: string): { name: string; dark: boolean; colors: Partial<Colors> } {
  let raw: unknown;
  try {
    raw = JSON.parse(text);
  } catch {
    throw new Error(t.appearance.notJson);
  }
  const o = raw as { name?: unknown; dark?: unknown; colors?: Record<string, unknown> };
  if (!o || typeof o !== 'object' || !o.colors || typeof o.colors !== 'object') throw new Error(t.appearance.noColors);
  const colors: Partial<Colors> = {};
  for (const tk of TOKENS) {
    const val = o.colors[tk.key];
    if (typeof val === 'string' && isHex(val)) colors[tk.key] = val.toLowerCase();
  }
  if (!Object.keys(colors).length) throw new Error(t.appearance.unreadable);
  const bg = colors.bg;
  const dark = typeof o.dark === 'boolean' ? o.dark : bg ? parseInt(bg.slice(1, 3), 16) + parseInt(bg.slice(3, 5), 16) + parseInt(bg.slice(5, 7), 16) < 384 : true;
  const name = typeof o.name === 'string' && o.name.trim() ? o.name.trim().slice(0, 40) : t.appearance.importedName;
  return { name, dark, colors };
}
