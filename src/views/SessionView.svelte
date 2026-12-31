<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import Player from '../components/Player.svelte';
  import Popover from '../components/Popover.svelte';
  import RecordingTile from '../components/RecordingTile.svelte';
  import Slider from '../components/Slider.svelte';
  import Timeline from '../components/Timeline.svelte';
  import { api } from '../lib/api';
  import { app, artSrc, backToLibrary, cacheSrc, errorText, go, mediaSrc, offerResult, recordingsOf, sessionById, setUiPref, toast, ui } from '../lib/state.svelte';
  import { championName, clock, dayLabel, displayTitle, gameName, modeName, parseClock, sessionChampion, TFT, timeOfDay } from '../lib/format.svelte';
  import { eventLabel, FILTER_KINDS, filterKey, meta, MULTIKILL_TIERS, supercutCounts } from '../lib/events';
  import SupercutKinds from '../components/SupercutKinds.svelte';
  import { t } from '../lib/i18n.svelte';
  import type { Project, Recording } from '../lib/types';

  let { sessionId, recordingId, at }: { sessionId: string; recordingId?: string; at?: number } = $props();

  const session = $derived(sessionById(sessionId));
  const recs = $derived(recordingsOf(sessionId));
  let selectedId = $state<string | undefined>(undefined);
  $effect.pre(() => {
    selectedId = recordingId;
  });
  const rec = $derived<Recording | undefined>(recs.find((r) => r.id === selectedId) ?? recs.find((r) => r.kind === 'match' || r.kind === 'session') ?? recs[0]);

  let time = $state(0);
  let duration = $state(0);
  let paused = $state(true);
  let seekReq = $state<{ t: number; n: number; play?: boolean } | null>(null);
  let seekN = 0;
  const seek = (t: number, play = false) => (seekReq = { t, n: ++seekN, play });
  $effect(() => {
    // Only in the recording the time belongs to, not in one switched to afterwards.
    if (at !== undefined && rec && rec.id === (recordingId ?? rec.id)) seek(at);
  });

  let sprite = $state<string | null>(null);
  $effect(() => {
    const id = rec?.id;
    sprite = null;
    if (!id) return;
    api.getSprite(id).then((rel) => {
      if (rec?.id === id && rel) sprite = cacheSrc(rel);
    }).catch(() => {});
  });

  // Filter: nothing picked shows everything; pick one or more kinds to see only those, on the
  // timeline and in the moment list alike.
  // Remembered across matches and restarts (settings.ui.timelineFilter). Kinds a match does not
  // have are ignored there; picking none of what it has shows everything.
  let only = $state<string[]>([...(app.settings?.ui.timelineFilter ?? [])]);
  $effect(() => setUiPref('timelineFilter', [...only]));
  // A match kept only as clips lists the moments of all of them; the timeline shows the open one.
  const moments = $derived.by(() => {
    const isClip = (r: Recording) => r.kind === 'highlight' || r.kind === 'manual';
    const all = rec && isClip(rec) && !recs.some((r) => r.kind === 'match' || r.kind === 'session');
    const from = all ? recs.filter(isClip) : rec ? [rec] : [];
    // Older clips do not know their place in the match; those keep clip times and clip order.
    const timed = all && from.every((r) => r.matchStart != null);
    const list = from.flatMap((r) => r.events.map((e) => ({ e, r, at: (timed ? r.matchStart! : 0) + e.t })));
    return timed ? list.sort((a, b) => a.at - b.at) : list;
  });
  const counts = $derived(
    moments.reduce<Record<string, number>>((c, { e }) => ((c[filterKey(e)] = (c[filterKey(e)] ?? 0) + 1), c), {}),
  );
  const kindsHere = $derived(FILTER_KINDS.filter((k) => counts[k]));
  const picked = $derived(only.filter((k) => counts[k]));
  const shown = $derived((rec?.events ?? []).filter((e) => !picked.length || picked.includes(filterKey(e))));
  const shownMoments = $derived(moments.filter(({ e }) => !picked.length || picked.includes(filterKey(e))));
  function openMoment({ e, r }: (typeof moments)[number]) {
    selectedId = r.id;
    seek(Math.max(0, e.t - e.before), true);
    // Narrow page: the list sits below the video. Wide page: nothing scrolls, so nothing moves.
    video?.scrollIntoView({ block: 'start' });
  }
  let video = $state<HTMLDivElement>();
  const pick = (k: string) => (only = only.includes(k) ? only.filter((x) => x !== k) : [...only, k]);
  const current = $derived(rec?.events.findLast((e) => e.t - e.before <= time + 0.25 && e.t + e.after >= time - 0.25));

  // Tools
  let mode = $state<'view' | 'trim' | 'select'>('view');
  let zoom = $state(1);
  let trim = $state({ a: 0, b: 30 });
  let trimName = $state('');
  let selection = $state<{ a: number; b: number }[]>([]);
  let timeline = $state<ReturnType<typeof Timeline>>();
  let player = $state<ReturnType<typeof Player>>();
  let busy = $state(false);

  $effect(() => {
    // Leaving a recording resets transient tools.
    rec?.id;
    mode = 'view';
    selection = [];
    zoom = 1;
  });

  function startTrim() {
    if (mode === 'trim') return (mode = 'view');
    const d = duration || rec?.duration || 30;
    const a = Math.max(0, Math.min(time, d - 1));
    trim = { a, b: Math.min(d, a + 30) };
    trimName = '';
    mode = 'trim';
    timeline?.focusRange(trim.a, trim.b);
  }

  async function createClip() {
    if (!rec) return;
    busy = true;
    try {
      const r = await api.quickTrim(rec.id, trim.a, trim.b, trimName);
      toast(t.common.saved(displayTitle(r.title)), 'ok', { label: t.common.open, run: () => (selectedId = r.id) });
      mode = 'view';
    } catch (e) {
      toast(errorText(e), 'error');
    } finally {
      busy = false;
    }
  }

  let scOpen = $state(false);
  // TFT has manual bookmarks only. League defaults to kill streaks, then single kills.
  const scCounts = $derived(rec ? supercutCounts([rec]) : {});
  let scKinds = $state<string[]>([]);
  $effect(() => {
    rec?.id;
    const tiers = MULTIKILL_TIERS.filter((k) => scCounts[k]);
    scKinds = session?.game === TFT && scCounts.bookmark ? ['bookmark'] : tiers.length ? tiers : scCounts.kill ? ['kill'] : [];
  });
  let scBefore = $state(5);
  let scAfter = $state(2);
  async function createSupercut() {
    if (!rec) return;
    try {
      const job = await api.supercut(rec.id, scKinds, scBefore, scAfter);
      scOpen = false;
      toast(t.session.buildingSupercut, 'info');
      offerResult(job, (id) => (selectedId = id));
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }

  let projects = $state<Project[]>([]);
  let targetProject = $state('new');
  async function enterSelect() {
    if (mode === 'select') return (mode = 'view');
    mode = 'select';
    selection = [];
    projects = await api.listProjects().catch(() => []);
  }
  async function openInEditor() {
    if (!rec) return;
    const ranges = selection.length ? [...selection].sort((p, q) => p.a - q.a) : [{ a: 0, b: rec.duration }];
    const clips = ranges.map((r) => ({ recordingId: rec.id, start: r.a, end: r.b }));
    try {
      if (targetProject === 'new') {
        const p = await api.createProject(clips);
        go({ name: 'editor', projectId: p.id });
      } else {
        const p = await api.getProject(targetProject);
        if (!p.media.includes(rec.id)) p.media.push(rec.id);
        p.clips.push(...clips.map((c) => ({ id: crypto.randomUUID().replaceAll('-', ''), recordingId: c.recordingId, start: c.start, end: c.end, crop: 'fit' as const, volume: 100 })));
        await api.saveProject(p);
        go({ name: 'editor', projectId: p.id });
      }
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }

  async function toggleFav() {
    if (!rec) return;
    try {
      await api.setFavorite(rec.id, !rec.favorite);
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }
  async function remove() {
    if (!rec) return;
    const { id, title } = rec;
    try {
      await api.deleteRecordings([id]);
      selectedId = undefined;
      toast(t.common.movedToDeleted(displayTitle(title)), 'info', { label: t.common.undo, run: () => api.restoreRecordings([id]) });
      if (recs.length <= 1) backToLibrary();
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }

  let renaming = $state(false);
  let nameDraft = $state('');
  async function commitRename() {
    renaming = false;
    if (!rec || !nameDraft.trim() || nameDraft === rec.title) return;
    try {
      await api.renameRecording(rec.id, nameDraft);
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }

  function onKey(e: KeyboardEvent) {
    const tag = (e.target as HTMLElement)?.tagName;
    if (tag === 'INPUT' || tag === 'TEXTAREA' || tag === 'SELECT') return;
    if (e.ctrlKey && e.key.toLowerCase() === 'q') return (e.preventDefault(), startTrim());
    if (e.ctrlKey && e.key.toLowerCase() === 'm' && rec?.events.length) return (e.preventDefault(), (scOpen = !scOpen));
    if (e.ctrlKey && e.key.toLowerCase() === 'e') return (e.preventDefault(), enterSelect());
    if (e.key === 'Escape' && mode !== 'view') return (mode = 'view');
    if (player?.onKey(e)) e.preventDefault();
  }

  const setTrimFrom = (which: 'a' | 'b', input: HTMLInputElement) => {
    const v = parseClock(input.value);
    if (v !== null) {
      trim = which === 'a' ? { a: Math.max(0, Math.min(v, trim.b - 1)), b: trim.b } : { a: trim.a, b: Math.min(duration || v, Math.max(v, trim.a + 1)) };
    }
    input.value = clock(trim[which], true);
  };
  const champIcon = $derived(artSrc(session?.championKey));
</script>

<svelte:window onkeydown={onKey} />

{#if !session || !rec}
  <div class="empty">
    {#if app.status.sessionId === sessionId && (app.status.state === 'recording' || app.status.state === 'saving')}
      <h3>{#if app.status.game === TFT}{gameName(TFT)} · {/if}{displayTitle(app.status.title ?? '')} · {app.status.state === 'saving' ? t.common.saving : `${t.titleBar.rec} ${clock(app.status.elapsed)}`}</h3>
      <p>{t.dashboard.moments} · {app.status.events.length}</p>
    {:else}
      <h3>{t.session.gone}</h3>
      <p>{t.session.goneText}</p>
    {/if}
    <button class="btn sm" onclick={() => go({ name: 'library', tab: 'sessions' })}>{t.session.backToLibrary}</button>
  </div>
{:else}
  <section class="sv"><div class="svi">
    <header class="head">
      <button class="icon-btn" onclick={backToLibrary} aria-label={t.common.back}><Icon name="chevron-left" size={18} /></button>
      {#if champIcon}<img class="champ" src={champIcon} alt="" />{/if}
      <div class="titles">
        {#if renaming}
          <!-- svelte-ignore a11y_autofocus -->
          <input class="field rename" bind:value={nameDraft} autofocus onblur={commitRename} onkeydown={(e) => e.key === 'Enter' && commitRename()} aria-label={t.session.recordingName} />
        {:else}
          <button class="name" onclick={() => ((nameDraft = rec.title), (renaming = true))} title={t.common.rename}><span class="nm">{displayTitle(rec.title)}</span><Icon name="edit" size={13} /></button>
        {/if}
        <span class="sub">
          {#if session.game === TFT}{gameName(TFT)} · {/if}{rec.title === session.title ? `${dayLabel(session.startedAt)} ${timeOfDay(session.startedAt)}` : displayTitle(session.title)}{sessionChampion(session) ? ` · ${championName(sessionChampion(session))}` : ''}{session.gameMode ? ` · ${modeName(session.gameMode)}` : ''}
        </span>
      </div>
      {#if session.result}<span class="result {session.result}">{session.result === 'win' ? t.common.victory : t.common.defeat}</span>{/if}
      {#if session.kda}
        <span class="kda num"><span class="k">{session.kda.kills}</span>/<span class="d">{session.kda.deaths}</span>/<span class="a">{session.kda.assists}</span></span>
      {/if}
      <div class="grow"></div>
      <button class="icon-btn" class:on={rec.favorite} onclick={toggleFav} aria-label={rec.favorite ? t.session.removeFav : t.session.addFav} title={t.session.favorite}>
        <Icon name={rec.favorite ? 'star-on' : 'star'} size={18} />
      </button>
      <button class="icon-btn" onclick={() => api.revealRecording(rec.id)} aria-label={t.session.showInFolder} title={t.session.showInFolder}><Icon name="folder" size={18} /></button>
      <span class="gap"></span>
      <button class="btn danger solid" onclick={remove} aria-label={t.common.delete}><Icon name="trash" size={16} /><span class="d-lbl">{t.common.delete}</span></button>
    </header>

    <div class="main">
      <div class="stage">
        <div class="video" bind:this={video} style="--ar:{rec.width && rec.height ? rec.width / rec.height : 16 / 9}">
          <Player bind:this={player} src={mediaSrc(rec, rec.file)} poster={mediaSrc(rec, rec.thumb)} image={rec.kind === 'screenshot'} bind:time bind:duration bind:paused seekTo={seekReq} />
          {#if current && !paused}
            <span class="now-chip" style="--c:{meta(current.kind).color}"><Icon name={meta(current.kind).icon} size={14} />{eventLabel(current)}</span>
          {/if}
        </div>

        {#if rec.kind !== 'screenshot'}
          <div class="toolbar">
            <div class="mode-panel">
              {#if mode === 'trim'}
                <div class="trim-bar">
                  <label class="tf"><span>{t.session.start}</span><input class="field num" value={clock(trim.a, true)} onchange={(e) => setTrimFrom('a', e.currentTarget)} aria-label={t.timeline.clipStart} /></label>
                  <label class="tf"><span>{t.session.end}</span><input class="field num" value={clock(trim.b, true)} onchange={(e) => setTrimFrom('b', e.currentTarget)} aria-label={t.timeline.clipEnd} /></label>
                  <input class="field clipname" placeholder={t.session.clipName} bind:value={trimName} aria-label={t.session.clipName} />
                  <button class="btn primary sm" disabled={busy} onclick={createClip}><Icon name="scissors" size={15} />{busy ? t.common.saving : t.session.createClip}</button>
                  <button class="btn ghost sm" onclick={() => (mode = 'view')}>{t.common.cancel}</button>
                </div>
              {:else if mode === 'select'}
                <div class="trim-bar">
                  <span class="sel-count"><span class="num">{selection.length}</span> {t.session.rangesSelected(selection.length)} <span class="dim">{t.session.selectHint}</span></span>
                  <select class="field proj" bind:value={targetProject} aria-label={t.session.project}>
                    <option value="new">{t.session.newProject}</option>
                    {#each projects as p (p.id)}<option value={p.id}>{displayTitle(p.name)}</option>{/each}
                  </select>
                  <button class="btn primary sm" onclick={openInEditor}><Icon name="editor" size={15} />{selection.length ? t.session.openInEditor : t.session.openWholeInEditor}</button>
                  {#if selection.length}<button class="btn ghost sm" onclick={() => (selection = [])}>{t.common.clear}</button>{/if}
                </div>
              {:else if kindsHere.length}
                <div class="filters" role="group" aria-label={t.session.filter}>
                  <button class="fchip all" class:on={!picked.length} aria-pressed={!picked.length} onclick={() => (only = [])}>{t.session.tabAll}<span class="num n">{moments.length}</span></button>
                  {#each kindsHere as k (k)}
                    <button class="fchip" class:on={only.includes(k)} aria-pressed={only.includes(k)} style="--c:{meta(k).color}" onclick={() => pick(k)}>
                      <Icon name={meta(k).icon} size={13} /><span>{t.filters[k] ?? meta(k).label}</span><span class="num n">{counts[k]}</span>
                    </button>
                  {/each}
                </div>
              {/if}
            </div>
            <div class="tools">
              <Popover bind:open={scOpen} width={290} placement="above">
                {#snippet anchor(toggleOpen)}
                  <button class="icon-btn" class:on={scOpen} onclick={toggleOpen} aria-label={t.session.supercutKey} title={t.session.supercutKey} disabled={!rec.events.length}><Icon name="bolt" size={17} /></button>
                {/snippet}
                {#snippet children()}
                  <div class="sc pop-scroll">
                    <div class="sc-title">{t.session.supercut}</div>
                    <SupercutKinds counts={scCounts} bind:selected={scKinds} />
                    <div class="sc-title sub">{t.session.clipBuffer}</div>
                    <label class="sc-row"><span>{t.session.before}</span><Slider value={scBefore} min={0} max={20} onchange={(v) => (scBefore = v)} label={t.session.secondsBefore} suffix={t.common.seconds} /></label>
                    <label class="sc-row"><span>{t.session.after}</span><Slider value={scAfter} min={0} max={20} onchange={(v) => (scAfter = v)} label={t.session.secondsAfter} suffix={t.common.seconds} /></label>
                  </div>
                  <div class="pop-foot">
                    <button class="btn primary" disabled={!scKinds.some((k) => scCounts[k])} onclick={createSupercut}><Icon name="bolt" size={15} />{t.session.createSupercut}</button>
                  </div>
                {/snippet}
              </Popover>
              <button class="icon-btn" class:on={mode === 'select'} onclick={enterSelect} aria-label={t.session.editorKey} title={t.session.editorKey}><Icon name="editor" size={17} /></button>
              <button class="icon-btn" class:on={mode === 'trim'} onclick={startTrim} aria-label={t.session.trimKey} title={t.session.trimKey}><Icon name="scissors" size={17} /></button>
              <span class="divider"></span>
              <button class="icon-btn" onclick={() => (zoom = Math.max(1, zoom / 1.5))} disabled={zoom <= 1} aria-label={t.session.zoomOut} title={t.session.zoomOutWheel}><Icon name="minus" size={16} /></button>
              <span class="zoom num">{zoom < 10 ? zoom.toFixed(1) : Math.round(zoom)}x</span>
              <button class="icon-btn" onclick={() => (zoom = Math.min(48, zoom * 1.5))} aria-label={t.session.zoomIn} title={t.session.zoomInWheel}><Icon name="plus" size={16} /></button>
              <span class="divider"></span>
              <button class="icon-btn" class:on={ui.showApm} onclick={() => (ui.showApm = !ui.showApm)} disabled={!rec.apm?.length} aria-label={t.session.apm} title={rec.apm?.length ? t.session.apm : t.session.noApm}><Icon name="gauge" size={17} /></button>
            </div>
          </div>

          <Timeline bind:this={timeline} duration={duration || rec.duration} {time} onseek={seek} events={shown} apm={rec.apm ?? []} showApm={ui.showApm} {sprite} {mode} bind:trim bind:selection bind:zoom />
        {/if}
      </div>

      <aside class="side">
        <div class="side-title head">{t.session.moments} <span class="num dim">{shownMoments.length}</span></div>
        <ol class="moments">
          {#each shownMoments as item (item.e)}
            {@const e = item.e}
            {@const m = meta(e.kind)}
            <li>
              <button class="moment" class:live={current === e} style="--c:{m.color}" onclick={() => openMoment(item)}>
                <span class="m-icon"><Icon name={m.icon} size={15} /></span>
                <span class="m-label">{eventLabel(e)}</span>
                <span class="m-t num">{clock(item.at)}</span>
              </button>
            </li>
          {:else}
            <li class="none">{moments.length ? t.session.nothingInFilter : session.game === TFT ? t.dashboard.noBookmarks : t.session.noGameEvents}</li>
          {/each}
        </ol>
        {#if recs.length > 1}
          <div class="in-session">
            <div class="side-title">{session.captureMode === 'session' || session.captureMode === 'export' ? t.session.inFullSession : t.session.inSession} <span class="num dim">{recs.length}</span></div>
            <div class="strip">
              {#each recs as r (r.id)}
                <RecordingTile rec={r} compact active={r.id === rec.id} onclick={() => (selectedId = r.id)} />
              {/each}
            </div>
          </div>
        {/if}
      </aside>
    </div>
  </div></section>
{/if}

<style>
  .sv {
    font-size: var(--fs-body);
    height: 100%;
    min-height: 0;
    container: sv / size;
  }
  .svi {
    display: flex;
    flex-direction: column;
    height: 100%;
    min-height: 0;
  }
  .head {
    display: flex;
    align-items: center;
    gap: calc(12px * var(--sp));
    padding: 0 calc(16px * var(--sp)) 0 calc(12px * var(--sp));
    border-bottom: 1px solid var(--seam);
    flex: none;
    min-height: calc(60px * var(--hk));
  }
  .champ {
    width: max(24px, calc(38px * var(--hk)));
    height: max(24px, calc(38px * var(--hk)));
    border-radius: var(--r-md);
  }
  .titles {
    display: grid;
    min-width: 0;
    flex: 0 1 auto;
  }
  .name {
    display: inline-flex;
    align-items: center;
    gap: calc(8px * var(--sp));
    font-family: var(--font-title);
    font-weight: 600;
    font-size: var(--fs-section);
    text-align: left;
    white-space: nowrap;
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .name :global(svg) {
    color: var(--text-3);
    opacity: 0;
    transition: opacity 120ms;
  }
  .name:hover :global(svg) {
    opacity: 1;
  }
  .nm {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rename {
    width: min(calc(320px * var(--wk)), 100%);
  }
  .sub {
    color: var(--text-3);
    font-size: var(--fs-label);
    white-space: nowrap;
    min-width: 0;
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .result {
    font-family: var(--font-title);
    font-weight: 700;
    font-size: var(--fs-label);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    padding: calc(3px * var(--sp)) calc(8px * var(--sp));
    border-radius: var(--r-sm);
    white-space: nowrap;
  }
  .result.win {
    color: var(--win);
    background: color-mix(in oklab, var(--win) 12%, var(--panel));
  }
  .result.loss {
    color: var(--death);
    background: color-mix(in oklab, var(--death) 12%, var(--panel));
  }
  .kda {
    font-size: var(--fs-score);
    font-family: var(--font-display);
    color: var(--text-3);
    white-space: nowrap;
  }
  .k {
    color: var(--you);
  }
  .d {
    color: var(--death);
  }
  .a {
    color: var(--assist);
  }
  .grow {
    flex: 1;
  }
  .gap {
    width: 14px;
  }
  .main {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(0, 1fr) 20em;
  }
  .stage {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    padding: calc(14px * var(--sp)) calc(16px * var(--sp)) calc(10px * var(--sp));
    gap: calc(8px * var(--sp));
    overflow-y: auto;
  }
  /* Everything in the stage keeps its height but the video, which gives up height first, down to
     200px with its control bar, so the filters and the timeline stay in view. At most as tall as
     the recording's own shape needs, so an ultrawide match is not letterboxed. */
  .stage > :global(*) {
    flex: none;
  }
  .stage > .video {
    position: relative;
    flex: 1 1 200px;
    min-height: 200px;
    max-height: calc(100cqw / var(--ar) + 12px * var(--sp) + max(24px, 32px * var(--hk)));
  }
  .now-chip {
    position: absolute;
    top: 12px;
    left: 12px;
    display: flex;
    align-items: center;
    gap: calc(6px * var(--sp));
    padding: calc(4px * var(--sp)) calc(10px * var(--sp));
    border-radius: var(--r-sm);
    background: var(--scrim);
    color: var(--c);
    font-weight: 600;
    font-size: var(--fs-label);
    pointer-events: none;
  }
  .toolbar {
    flex: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(12px * var(--sp));
    min-height: 36px;
    flex-wrap: wrap;
    row-gap: 6px;
  }
  .mode-panel {
    min-width: 0;
    flex: 1 1 20em;
  }
  .tools {
    display: flex;
    align-items: center;
    gap: 2px;
    flex-wrap: wrap;
    margin-left: auto;
  }
  .divider {
    width: 1px;
    height: calc(18px * var(--hk));
    background: var(--seam);
    margin: 0 calc(6px * var(--sp));
  }
  .zoom {
    min-width: calc(36px * var(--wk));
    text-align: center;
    font-size: var(--fs-label);
    color: var(--text-3);
  }
  .filters {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .fchip {
    --c: var(--text-2);
    display: inline-flex;
    align-items: center;
    gap: calc(6px * var(--sp));
    height: max(24px, calc(28px * var(--hk)));
    padding: 0 calc(10px * var(--sp));
    border-radius: 14px;
    color: var(--text-2);
    font-size: var(--fs-label);
    font-weight: 600;
    box-shadow: inset 0 0 0 1px var(--seam-strong);
  }
  .fchip :global(svg) {
    color: var(--c);
  }
  .fchip .n {
    font-weight: 500;
    color: var(--text-3);
  }
  .fchip:hover {
    color: var(--text);
    background: var(--panel-2);
  }
  .fchip.on {
    color: var(--text);
    background: color-mix(in oklab, var(--c) 18%, var(--panel-2));
    box-shadow: inset 0 0 0 1px var(--c);
  }
  .fchip.on .n {
    color: var(--text-2);
  }
  .fchip.all.on {
    background: var(--panel-3);
    box-shadow: inset 0 0 0 1px var(--seam-strong);
  }
  .dim {
    color: var(--text-3);
    font-weight: 400;
  }
  .trim-bar {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--sp));
    flex-wrap: wrap;
  }
  .tf {
    display: flex;
    align-items: center;
    gap: calc(6px * var(--sp));
    color: var(--text-3);
    font-size: var(--fs-note);
  }
  .tf input {
    width: min(calc(92px * var(--wk)), 100%);
    height: max(24px, calc(28px * var(--hk)));
    font-size: var(--fs-label);
  }
  .clipname {
    width: min(calc(200px * var(--wk)), 100%);
    height: max(24px, calc(28px * var(--hk)));
  }
  .proj {
    height: max(24px, calc(28px * var(--hk)));
    width: min(calc(200px * var(--wk)), 100%);
  }
  .sel-count {
    font-weight: 600;
  }
  .sc {
    display: grid;
    gap: calc(6px * var(--sp));
  }
  .sc-title {
    font-family: var(--font-title);
    font-weight: 600;
    font-size: var(--fs-body);
    margin-bottom: 2px;
  }
  .sc-title.sub {
    margin-top: calc(6px * var(--sp));
    font-size: var(--fs-label);
    color: var(--text-3);
  }
  .sc-row {
    display: grid;
    grid-template-columns: calc(50px * var(--wk)) 1fr;
    align-items: center;
    font-size: var(--fs-label);
    color: var(--text-2);
  }
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border-left: 1px solid var(--seam);
    background: var(--panel);
  }
  .moments {
    list-style: none;
    margin: 0;
    padding: calc(4px * var(--sp)) calc(8px * var(--sp));
    overflow: auto;
    flex: 1;
    min-height: 100px;
  }
  .moment {
    width: 100%;
    display: grid;
    grid-template-columns: calc(26px * var(--wk)) minmax(0, 1fr) auto;
    align-items: center;
    gap: calc(8px * var(--sp));
    height: max(24px, calc(34px * var(--hk)));
    padding: 0 calc(8px * var(--sp)) 0 calc(4px * var(--sp));
    border-radius: var(--r-md);
    text-align: left;
  }
  .moment:hover {
    background: var(--panel-2);
  }
  .moment.live {
    background: var(--panel-3);
  }
  .m-icon {
    display: grid;
    place-items: center;
    color: var(--c);
  }
  .m-label {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .m-t {
    color: var(--text-3);
    font-size: var(--fs-label);
  }
  .none {
    color: var(--text-3);
    padding: calc(12px * var(--sp)) calc(8px * var(--sp));
    font-size: var(--fs-label);
  }
  .in-session {
    border-top: 1px solid var(--seam);
    padding: calc(10px * var(--sp)) calc(8px * var(--sp));
    max-height: 46%;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .side-title {
    font-family: var(--font-title);
    font-weight: 600;
    font-size: var(--fs-label);
    padding: 0 calc(6px * var(--sp)) calc(6px * var(--sp));
  }
  .side-title.head {
    padding: calc(14px * var(--sp)) calc(14px * var(--sp)) calc(4px * var(--sp));
  }
  .strip {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(8.5em, 1fr));
    gap: 2px;
    overflow: auto;
  }
  @container sv (min-width: 140em) {
    .main {
      grid-template-columns: minmax(0, 1fr) 24em;
    }
  }
  /* Little height: compact spacing whatever the setting, so picture and timeline both fit. */
  @container sv (max-height: 760px) {
    .svi {
      --sp: 0.7;
      --lh: 1.4;
      --hk: calc(0.88 * 1.08 * (0.25 + 0.75 * var(--ts)));
      line-height: var(--lh);
    }
  }
  /* Narrow for the text size: the stage takes the whole height, the list of moments goes below. */
  @container sv (max-width: 62em) {
    .main {
      display: block;
      overflow-y: auto;
    }
    .stage {
      height: 100%;
      min-height: min-content;
      overflow: visible;
    }
    .side {
      border-left: 0;
      border-top: 1px solid var(--seam);
    }
    .moments {
      max-height: 24em;
    }
    .in-session {
      max-height: none;
    }
  }
  /* Short windows (zoomed in, never 1100x680 and larger at 100%): the whole page scrolls. */
  @container sv (max-height: 540px) {
    .svi {
      overflow-y: auto;
    }
    .main {
      display: block;
      flex: none;
      overflow: visible;
    }
    .stage {
      height: auto;
      overflow: visible;
    }
    .stage > .video {
      flex: none;
      height: calc(100cqw / var(--ar) + 50px * var(--hk));
      max-height: 80vh;
    }
    /* The scroll area would cut off a panel opening upwards: pin it to the window instead. */
    .tools :global(.pop) {
      position: fixed;
      right: 16px;
      bottom: 16px;
      max-height: calc(100vh - 32px) !important;
    }
    .side {
      border-left: 0;
      border-top: 1px solid var(--seam);
    }
    .moments {
      max-height: 24em;
    }
    .in-session {
      max-height: none;
    }
  }
  @container sv (max-width: 46em) {
    .d-lbl,
    .gap {
      display: none;
    }
    .head {
      padding-block: 6px;
      gap: 8px;
    }
  }
  @container sv (max-width: 30em) {
    .head {
      flex-wrap: wrap;
    }
    .titles {
      flex: 1 1 8em;
    }
  }
</style>
