<script lang="ts">
  import Icon from './Icon.svelte';
  import Slider from './Slider.svelte';
  import SupercutKinds from './SupercutKinds.svelte';
  import { api } from '../lib/api';
  import { modeGroup, modesCorrected, momentSpan, MULTIKILL_TIERS, SUPERCUT_MODES, supercutCounts, supercutKey, type SupercutMode } from '../lib/events';
  import { clock } from '../lib/format.svelte';
  import { t } from '../lib/i18n.svelte';
  import { app, errorText, go, offerResult, toast, ui } from '../lib/state.svelte';
  import type { Recording } from '../lib/types';

  // A supercut across every match in a date range: pick the dates, game mode and kinds of moment
  // (kill tiers too), and they are cut into one video, oldest match first.
  let { onstarted }: { onstarted?: () => void } = $props();

  type Preset = 'today' | 'week' | 'month' | 'last30' | 'all' | 'custom';
  const pad = (n: number) => String(n).padStart(2, '0');
  const ymd = (d: Date) => `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())}`;
  const today = new Date();

  function presetRange(p: Preset): [string, string] {
    const end = ymd(today);
    if (p === 'today') return [end, end];
    if (p === 'week') {
      const d = new Date(today);
      d.setDate(d.getDate() - ((d.getDay() + 6) % 7)); // Monday
      return [ymd(d), end];
    }
    if (p === 'month') return [ymd(new Date(today.getFullYear(), today.getMonth(), 1)), end];
    if (p === 'last30') {
      const d = new Date(today);
      d.setDate(d.getDate() - 29);
      return [ymd(d), end];
    }
    const first = app.library.sessions.reduce((a, s) => (s.startedAt < a ? s.startedAt : a), today.toISOString());
    return [ymd(new Date(first)), end];
  }

  // Start from the period picked in the library's date bar, when there is one.
  function initial(): { preset: Preset; from: string; to: string } {
    const { libraryYear: y, libraryMonth: m, libraryDay: d } = ui;
    if (m !== null) {
      const year = y ?? today.getFullYear();
      if (d !== null) return { preset: 'custom', from: ymd(new Date(year, m, d)), to: ymd(new Date(year, m, d)) };
      return { preset: 'custom', from: ymd(new Date(year, m, 1)), to: ymd(new Date(year, m + 1, 0)) };
    }
    if (y !== null) return { preset: 'custom', from: `${y}-01-01`, to: `${y}-12-31` };
    const [from, to] = presetRange('month');
    return { preset: 'month', from, to };
  }
  const start = initial();
  let preset = $state<Preset>(start.preset);
  let from = $state(start.from);
  let to = $state(start.to);
  function pick(p: Preset) {
    preset = p;
    if (p !== 'custom') [from, to] = presetRange(p);
  }

  let mode = $state<SupercutMode>('all');

  // The recordings the backend will use (see supercut::sources): per match, the full recording,
  // else its highlight and manual clips. `unknown` counts the matches a game mode choice leaves
  // out because their mode was not saved.
  const { sources, unknown } = $derived.by(() => {
    const [a, b] = from <= to ? [from, to] : [to, from];
    const out: Recording[] = [];
    let unknown = 0;
    const corrected = modesCorrected(app.library.sessions, app.library.recordings);
    const sessions = app.library.sessions.filter((s) => {
      const day = ymd(new Date(s.startedAt));
      return day >= a && day <= b;
    });
    for (const s of [...sessions].sort((p, q) => p.startedAt.localeCompare(q.startedAt))) {
      const all = app.library.recordings.filter((r) => r.sessionId === s.id);
      const recs = all.filter((r) => !r.deletedAt);
      const full = recs.filter((r) => r.kind === 'match' || r.kind === 'session');
      const used = full.length ? full : recs.filter((r) => r.kind === 'highlight' || r.kind === 'manual');
      const group = modeGroup(s, all, corrected);
      if (mode === 'all' || group === mode) out.push(...used);
      else if (group === 'unknown' && used.length) unknown++;
    }
    return { sources: out, unknown };
  });
  const counts = $derived(supercutCounts(sources));

  // Streaks by default (doubles and up); single kills when a range has no streak at all.
  let kinds = $state<string[]>([]);
  let touched = false;
  $effect(() => {
    if (touched) return;
    const tiers = MULTIKILL_TIERS.filter((k) => counts[k]);
    kinds = tiers.length ? tiers : counts.kill ? ['kill'] : [];
  });
  let before = $state(5);
  let after = $state(2);

  const picked = $derived(sources.flatMap((r) => r.events.filter((e) => kinds.includes(supercutKey(e))).map((e) => ({ r, e }))));
  const matches = $derived(new Set(picked.map((p) => p.r.sessionId)).size);
  const length = $derived(picked.reduce((a, { r, e }) => a + before + momentSpan(r, e) + after, 0));

  let busy = $state(false);
  async function create() {
    busy = true;
    try {
      const [a, b] = from <= to ? [from, to] : [to, from];
      const job = await api.supercutRange(a, b, mode, kinds, before, after);
      toast(t.session.buildingSupercut, 'info');
      onstarted?.();
      offerResult(job, (id) => {
        const r = app.library.recordings.find((x) => x.id === id);
        if (r) go({ name: 'session', sessionId: r.sessionId, recordingId: r.id });
      });
    } catch (e) {
      toast(errorText(e), 'error');
    } finally {
      busy = false;
    }
  }

  const modeLabel = (m: SupercutMode) => (m === 'all' ? t.supercut.allModes : m === 'aram' ? t.modes.ARAM : t.modes.CLASSIC);
  const PRESETS: Preset[] = ['today', 'week', 'month', 'last30', 'all', 'custom'];
</script>

<div class="rs pop-scroll">
  <div class="title">{t.supercut.title}</div>
  <div class="presets" role="group" aria-label={t.supercut.dates}>
    {#each PRESETS as p (p)}
      <button class="preset" class:on={preset === p} aria-pressed={preset === p} onclick={() => pick(p)}>{t.supercut.presets[p]}</button>
    {/each}
  </div>
  <div class="dates">
    <label><span>{t.supercut.from}</span><input class="field num" type="date" bind:value={from} max={to} onchange={() => (preset = 'custom')} /></label>
    <label><span>{t.supercut.to}</span><input class="field num" type="date" bind:value={to} min={from} onchange={() => (preset = 'custom')} /></label>
  </div>

  <div class="sub">{t.supercut.mode}</div>
  <div class="presets" role="group" aria-label={t.supercut.mode}>
    {#each SUPERCUT_MODES as m (m)}
      <button class="preset" class:on={mode === m} aria-pressed={mode === m} onclick={() => (mode = m)}>{modeLabel(m)}</button>
    {/each}
  </div>
  {#if unknown}<p class="summary">{t.supercut.unknownMode(unknown)}</p>{/if}

  {#if Object.keys(counts).length}
    <div class="sub">{t.supercut.kinds}</div>
    <SupercutKinds {counts} bind:selected={() => kinds, (v) => ((kinds = v), (touched = true))} />
    <div class="sub">{t.session.clipBuffer}</div>
    <label class="row"><span>{t.session.before}</span><Slider value={before} min={0} max={20} onchange={(v) => (before = v)} label={t.session.secondsBefore} suffix={t.common.seconds} /></label>
    <label class="row"><span>{t.session.after}</span><Slider value={after} min={0} max={20} onchange={(v) => (after = v)} label={t.session.secondsAfter} suffix={t.common.seconds} /></label>
  {:else}
    <p class="summary">{mode === 'all' ? t.supercut.nothing : t.supercut.nothingInMode}</p>
  {/if}
</div>
{#if Object.keys(counts).length}
  <div class="pop-foot">
    <p class="summary">
      {#if picked.length}{t.supercut.summary(picked.length, matches, clock(length))}{:else}{t.supercut.pickKinds}{/if}
    </p>
    <button class="btn primary" disabled={!picked.length || busy} onclick={create}><Icon name="bolt" size={15} />{t.session.createSupercut}</button>
  </div>
{/if}

<style>
  .rs {
    display: grid;
    gap: calc(8px * var(--sp));
  }
  .title {
    font-family: var(--font-title);
    font-weight: 600;
    font-size: var(--fs-body);
  }
  .presets {
    display: flex;
    flex-wrap: wrap;
    gap: calc(4px * var(--sp));
  }
  .preset {
    height: calc(26px * var(--hk));
    padding: 0 calc(10px * var(--sp));
    border-radius: 13px;
    font-size: var(--fs-label);
    color: var(--text-2);
    box-shadow: inset 0 0 0 1px var(--seam-strong);
  }
  .preset:hover {
    color: var(--text);
    background: var(--panel-2);
  }
  .preset.on {
    color: var(--text);
    background: var(--panel-3);
    box-shadow: inset 0 0 0 1px var(--you);
  }
  .dates {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: calc(8px * var(--sp));
  }
  .dates label {
    display: grid;
    gap: calc(3px * var(--sp));
    font-size: var(--fs-note);
    color: var(--text-3);
  }
  .dates input {
    width: 100%;
    min-width: 0;
    color-scheme: dark light;
  }
  .sub {
    margin-top: calc(4px * var(--sp));
    font-size: var(--fs-label);
    color: var(--text-3);
  }
  .row {
    display: grid;
    grid-template-columns: 50px 1fr;
    align-items: center;
    font-size: var(--fs-label);
    color: var(--text-2);
  }
  .summary {
    margin: 2px 0 0;
    font-size: var(--fs-label);
    color: var(--text-2);
  }
</style>
