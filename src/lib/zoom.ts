// Browser-style zoom of the main window: which input means what, and by how much. Levels are percent.

export type ZoomAction = 'in' | 'out' | 'reset';

/** One notch of a mouse wheel: `wheelDeltaY` times the page zoom. Display scaling does not change it. */
const NOTCH = 120;

const MIN = 50;
const MAX = 200;

/** The zoom the webview gets: the appearance size times the level, kept inside the limits. */
export function resultZoom(size: number, level: number): number {
  return Math.min(MAX, Math.max(MIN, (size * level) / 100));
}

/** The level after a step. A step that would take the level or the result past a limit changes nothing. */
export function nextZoom(level: number, action: ZoomAction, size: number): number {
  if (action === 'reset') return 100;
  const step = action === 'in' ? 10 : -10;
  const shown = resultZoom(size, level);
  let next = level + step;
  // After a size change the result can sit clamped at a limit: skip the levels that would not move it.
  while (((size * next) / 100 - shown) * step <= 0) next += step;
  const result = (size * next) / 100;
  return next < MIN || next > MAX || result < MIN || result > MAX ? level : next;
}

export function zoomKey(e: { key: string; code: string; ctrlKey: boolean; metaKey: boolean; altKey: boolean }, mac: boolean): ZoomAction | null {
  // AltGr reports Ctrl+Alt and types characters on many layouts.
  if (!(mac ? e.metaKey : e.ctrlKey) || e.altKey) return null;
  if (e.key === '+' || e.key === '=' || e.code === 'NumpadAdd') return 'in';
  if (e.key === '-' || e.code === 'NumpadSubtract') return 'out';
  // Numpad0 is "Insert" with Num Lock off.
  if (e.key === '0' || e.code === 'Numpad0') return 'reset';
  return null;
}

/** Whole notches in `rest + delta` (positive zooms in). Trackpads send fractions of a notch, which add up. */
export function wheelNotches(rest: number, delta: number): { notches: number; rest: number } {
  const total = (rest * delta < 0 ? 0 : rest) + delta;
  // Chromium rounds the delta (133 for a notch at 90%), so a notch may fall slightly short.
  const notches = Math.trunc((total + Math.sign(total) * 12) / NOTCH);
  return { notches, rest: total - notches * NOTCH };
}
