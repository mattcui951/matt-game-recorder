import { championName, LEAGUE } from './format.svelte';
import { t } from './i18n.svelte';
import type { RecEvent, Recording, Session } from './types';

export type EventMeta = { label: string; color: string; icon: string };

/** Each kind's color comes from the phosphor role that owns it. */
const EVENT_STYLE: Record<string, { color: string; icon: string }> = {
  victory: { color: 'var(--win)', icon: 'trophy' },
  kill: { color: 'var(--you)', icon: 'swords' },
  multikill: { color: 'var(--you)', icon: 'swords' },
  death: { color: 'var(--death)', icon: 'skull' },
  assist: { color: 'var(--assist)', icon: 'assist' },
  ultimate: { color: 'var(--assist)', icon: 'bolt' },
  baron: { color: 'var(--objective)', icon: 'baron' },
  dragon: { color: 'var(--objective)', icon: 'dragon' },
  herald: { color: 'var(--objective)', icon: 'herald' },
  turret: { color: 'var(--objective)', icon: 'turret' },
  inhibitor: { color: 'var(--objective)', icon: 'inhibitor' },
  bookmark: { color: 'var(--mark)', icon: 'flag' },
};

/** Kinds that can be toggled in settings, in Outplayed's order. */
export const SETTING_KINDS = ['victory', 'kill', 'death', 'assist', 'ultimate', 'baron', 'dragon', 'herald', 'turret', 'inhibitor'];

/** Kinds offered by filters (multikill folds into kill), most important first. */
export const FILTER_KINDS = ['kill', 'death', 'assist', 'ultimate', 'turret', 'inhibitor', 'dragon', 'herald', 'baron', 'victory', 'bookmark'];

/** Timeline rows, most important first: fights, then team play, then the map. */
export const LANES: { id: 'fights' | 'team' | 'map'; kinds: string[] }[] = [
  { id: 'fights', kinds: ['kill', 'multikill', 'death'] },
  { id: 'team', kinds: ['assist', 'ultimate'] },
  { id: 'map', kinds: ['turret', 'inhibitor', 'dragon', 'herald', 'baron', 'victory', 'bookmark'] },
];

export function laneOf(kind: string): number {
  const i = LANES.findIndex((l) => l.kinds.includes(kind));
  return i < 0 ? LANES.length - 1 : i;
}

/** How much an event matters, for picking which one stands for a group. */
export function rank(e: RecEvent): number {
  const order = ['multikill', 'kill', 'death', 'baron', 'dragon', 'herald', 'inhibitor', 'turret', 'victory', 'assist', 'ultimate', 'bookmark'];
  const i = order.indexOf(e.kind);
  return (e.multi ?? 0) * 100 + (i < 0 ? 0 : order.length - i);
}

export function meta(kind: string): EventMeta {
  const style = EVENT_STYLE[kind] ?? { color: 'var(--mark)', icon: 'flag' };
  return { ...style, label: t.events[kind] ?? kind };
}

export function filterKey(e: RecEvent): string {
  return e.kind === 'multikill' ? 'kill' : e.kind;
}

// Labels are stored in English by the recorder and the Outplayed import (see lol.rs, import.rs).
const MULTI = ['', '', 'Double Kill', 'Triple Kill', 'Quadra Kill', 'Penta Kill'];
const DRAKES = ['Fire', 'Water', 'Earth', 'Air', 'Hextech', 'Chemtech', 'Elder', 'Infernal', 'Ocean', 'Mountain', 'Cloud'];

/** A name in a label: player names stay, the generic ones are translated. */
function who(name: string): string {
  const L = t.eventLabel;
  return name === 'a turret' ? L.aTurret : name === 'minions' ? L.minions : name === 'the enemy' ? L.theEnemy : name;
}

function objective(text: string): string {
  const L = t.eventLabel;
  const m = /^(.*) Drake$/.exec(text);
  if (m && DRAKES.includes(m[1])) return m[1] === 'Elder' ? L.elder : L.drake(L.drakeTypes[m[1]] ?? m[1]);
  if (text === 'Elder Dragon') return L.elder;
  if (text === 'Dragon') return L.dragon;
  if (text === 'Rift Herald') return L.herald;
  if (text === 'Baron Nashor') return L.baron;
  return text;
}

/**
 * An event's label in the UI language. Kills, deaths and assists name the other champion when
 * it is known (player names are not interesting); a multikill is "Double Kill" etc.
 */
export function eventLabel(e: RecEvent): string {
  const L = t.eventLabel;
  if (e.kind === 'multikill' && e.multi && L.multi[e.multi]) return L.multi[e.multi];
  if (e.champion) {
    const c = championName(e.champion);
    if (e.kind === 'death') return L.killedBy(c);
    if (e.kind === 'assist') return L.assistOn(c);
    if (e.kind === 'kill') return e.label.startsWith('First Blood') ? L.firstBlood(c) : L.killed(c);
  }
  return labelText(e.label);
}

/** A stored English label in the UI language. Unknown labels (typed by the user) are left alone. */
function labelText(label: string): string {
  const L = t.eventLabel;
  let m: RegExpExecArray | null;
  if ((m = /^Killed by (.+)$/.exec(label))) return L.killedBy(who(m[1]));
  if ((m = /^First Blood - (.+)$/.exec(label))) return L.firstBlood(who(m[1]));
  if ((m = /^Killed (.+)$/.exec(label))) return L.killed(who(m[1]));
  if ((m = /^Assist on (.+)$/.exec(label))) return L.assistOn(who(m[1]));
  if ((m = /^(.+) \(stolen\)$/.exec(label))) return L.stolen(objective(m[1]));
  const multi = MULTI.indexOf(label);
  if (multi > 1) return L.multi[multi];
  if (label === 'Turret destroyed') return L.turret;
  if (label === 'Inhibitor destroyed') return L.inhibitor;
  if (label === 'Victory') return L.victory;
  if (label === 'Ultimate') return L.ultimate;
  if (label === 'Manual capture') return L.manual;
  if (label === 'Bookmark') return L.bookmark;
  // Outplayed imports label plain events by kind.
  if (label === 'Kill' || label === 'Death' || label === 'Assist') return t.events[label.toLowerCase()];
  return objective(label);
}

// ---------- supercuts ----------

/** Supercut choices, most exciting first: kill tiers, then the other kinds. Mirrors `supercut::key`. */
export const SUPERCUT_KINDS = ['penta', 'quadra', 'triple', 'double', 'kill', 'death', 'assist', 'ultimate', 'baron', 'dragon', 'herald', 'inhibitor', 'turret', 'victory', 'bookmark'];
const TIERS: Record<string, number> = { double: 2, triple: 3, quadra: 4, penta: 5 };
export const MULTIKILL_TIERS = Object.keys(TIERS);

/** The supercut kind of an event: its kind, or its multikill tier. */
export function supercutKey(e: RecEvent): string {
  if (e.kind !== 'multikill') return e.kind;
  return ['double', 'double', 'double', 'triple', 'quadra', 'penta'][e.multi ?? 2] ?? 'double';
}

/** Game mode choices of a supercut across matches. */
export const SUPERCUT_MODES = ['all', 'aram', 'rift'] as const;
export type SupercutMode = (typeof SUPERCUT_MODES)[number];

/** Whether the modes of the library's imported matches were corrected by hand: the import never
 *  saves ARAM itself. Mirrors `supercut::modes_corrected`. */
export function modesCorrected(sessions: Session[], recs: Recording[]): boolean {
  return sessions.some((s) => s.game === LEAGUE && s.gameMode === 'ARAM' && recs.some((r) => r.sessionId === s.id && r.importedFrom));
}

/** The game mode group of a match, given all its recordings and `modesCorrected` of the library.
 *  Mirrors `supercut::mode_group`. */
export function modeGroup(s: Session, recs: Recording[], corrected: boolean): 'aram' | 'rift' | 'unknown' | 'other' {
  if (s.game !== LEAGUE) return 'other';
  const imported = recs.some((r) => r.importedFrom);
  if (s.gameMode === 'ARAM' || s.gameMode === 'KIWI') return 'aram';
  // In a corrected library the imported ARAM matches were changed, so CLASSIC is the Rift.
  if (corrected && s.gameMode === 'CLASSIC') return 'rift';
  if (imported && (s.gameMode === 'CLASSIC' || s.gameMode == null)) return recs.some((r) => r.events.some((e) => ['dragon', 'herald', 'baron'].includes(e.kind))) ? 'rift' : 'unknown';
  return s.gameMode === 'CLASSIC' || s.gameMode === 'SWIFTPLAY' ? 'rift' : 'other';
}

/** Seconds from a moment's first kill to its last. Mirrors `supercut::timed`. */
export function momentSpan(r: Recording, e: RecEvent): number {
  const span = e.span ?? 0;
  const half = e.after - span;
  if (!r.importedFrom || e.kind !== 'multikill' || half < 8 || Math.abs(e.before - half) >= 0.05) return span;
  return Math.max(0, half - 8 + (half - 12));
}

/** Label, color and icon of a supercut kind ("Penta Kill", "Single kills", "Deaths"...). */
export function supercutMeta(k: string): EventMeta {
  if (TIERS[k]) return { ...meta('multikill'), label: t.eventLabel.multi[TIERS[k]] };
  if (k === 'kill') return { ...meta('kill'), label: t.supercut.singleKills };
  return meta(k);
}

/** How many moments of each supercut kind the recordings have. */
export function supercutCounts(recs: { events: RecEvent[] }[]): Record<string, number> {
  const c: Record<string, number> = {};
  for (const r of recs) for (const e of r.events) c[supercutKey(e)] = (c[supercutKey(e)] ?? 0) + 1;
  return c;
}
