<script lang="ts">
  import { getCurrentWindow } from '@tauri-apps/api/window';
  import Icon from './Icon.svelte';
  import Popover from './Popover.svelte';
  import { api } from '../lib/api';
  import { app, go, updateSettings, ui } from '../lib/state.svelte';
  import { bytes, clock, displayTitle, gameName, LEAGUE, TFT } from '../lib/format.svelte';
  import { t } from '../lib/i18n.svelte';

  const win = getCurrentWindow();
  let diskOpen = $state(false);
  let eventsOpen = $state(false);
  let screenOpen = $state(false);
  let layoutOpen = $state(false);

  const disk = $derived(app.disk);
  const pct = (n: number) => (disk?.total ? (n / disk.total) * 100 : 0);
  const unknown = $derived(disk !== null && disk.free === null);
  const usedPct = $derived(disk && disk.free !== null ? pct((disk.total ?? 0) - disk.free) : 0);
  // The library can only be part of what is used (it may live on another drive's quota).
  const libPct = $derived(disk ? Math.min(pct(disk.libraryHere), usedPct) : 0);
  const diskColor = $derived(disk?.level === 'critical' ? 'var(--death)' : disk?.level === 'low' ? 'var(--warn)' : 'var(--win)');
  const diskText = $derived(disk?.level === 'critical' || disk?.level === 'low' ? '' : t.titleBar.goodText);
  const diskState = $derived(disk?.level === 'critical' ? t.titleBar.critical : disk?.level === 'low' ? t.titleBar.low : t.titleBar.good);
  const roomLeft = $derived(disk?.matchesLeft ?? null);
  // With several folders, each drive once with its free space.
  const drives = $derived(disk && disk.folders.length > 1 ? [...new Map(disk.folders.filter((f) => f.connected).map((f) => [f.drive, f.free]))] : []);

  const ev = $derived(app.status.eventsStatus);
  const evColor = $derived(ev === 'down' ? 'var(--death)' : ev === 'partial' ? 'var(--warn)' : 'var(--win)');
  const evText = $derived(ev === 'good' ? t.titleBar.eventsGood : ev === 'down' ? t.titleBar.eventsDown : ev === 'partial' ? t.titleBar.eventsPartial : t.titleBar.eventsIdle);
  const rec = $derived(app.status.state === 'recording');
  const tft = $derived(app.status.game === TFT);
  const importJob = $derived(Object.values(app.jobs).find((j) => j.kind === 'import' && j.state === 'running'));

  // Count completed games, excluding screen recordings and editor sessions.
  const today = $derived.by(() => {
    const day = new Date().toDateString();
    const games = app.library.sessions.filter((s) => (s.game === LEAGUE || s.game === TFT) && s.endedAt && new Date(s.startedAt).toDateString() === day);
    const secs = games.reduce((a, s) => a + Math.max(0, (Date.parse(s.endedAt!) - Date.parse(s.startedAt)) / 1000), 0);
    return { n: games.length, secs };
  });
</script>

<header class="bar" class:mac={app.platform === 'macos'} data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>
    <svg width="18" height="18" viewBox="0 0 24 24" aria-hidden="true"><circle cx="12" cy="12" r="8" fill="none" stroke="var(--you)" stroke-width="2.6" /><circle cx="12" cy="12" r="4" fill="var(--death)" /></svg>
    <span class="name" data-tauri-drag-region>Matt Game Recorder</span>
    {#if rec}
      <button class="rec-chip" onclick={() => app.status.sessionId && go({ name: 'session', sessionId: app.status.sessionId })}>
        <span class="dot"></span>
        <span class="num">{t.titleBar.rec} {clock(app.status.elapsed)}</span>
        <span class="what">{#if tft}{gameName(TFT)} · {/if}{displayTitle(app.status.title ?? '')}</span>
      </button>
    {:else if app.status.state === 'saving' || (tft && app.status.state === 'waiting')}
      <span class="rec-chip saving">
        <span class="num">{#if tft}{gameName(TFT)} · {/if}{app.status.state === 'waiting' ? t.dashboard.waiting : app.status.message ?? t.common.saving}</span>
      </span>
    {/if}
    {#if importJob && app.route.name !== 'library'}
      <button class="rec-chip imp" onclick={() => go({ name: 'library', tab: 'sessions' })} title={t.titleBar.showImport}>
        <span class="num">{(importJob.paused ? t.titleBar.importPaused : t.titleBar.importing)(Math.round(importJob.progress * 100))}</span>
      </button>
    {/if}
    {#if app.status.state === 'error' || app.status.state === 'full'}
      <span class="rec-chip err" title={app.status.message ?? ''}><span class="num">{app.status.state === 'full' ? app.status.message : t.titleBar.captureError}</span></span>
    {/if}
  </div>

  <div class="tools">
    <span class="today" class:none={!today.n} role="img" aria-label={t.titleBar.todayAria(clock(today.secs), today.n)}>
      <small>{t.titleBar.today}</small>
      <span class="num clk">{clock(today.secs)}</span>
      <small>{t.titleBar.todayGames(today.n)}</small>
    </span>
    <Popover bind:open={diskOpen} width={260}>
      {#snippet anchor(toggle)}
        <button class="pill" onclick={toggle} aria-label={unknown ? t.folders.unknown : t.titleBar.diskButton(bytes(disk?.free ?? 0), Math.round(usedPct))}>
          {#if unknown}
            <span class="p-lbl">{t.folders.unknown}</span>
          {:else}
            <span class="num p-lbl">{t.titleBar.diskFree(bytes(disk?.free ?? 0))}</span>
            <span class="meter"><span style="width:{Math.max(4, usedPct)}%;background:{diskColor}"></span></span>
          {/if}
        </button>
      {/snippet}
      {#snippet children()}
        <div class="pop-body">
          {#if unknown}
            <div class="big">{t.folders.unknown}</div>
          {:else}
            <div class="big num">{bytes(disk?.free ?? 0)} <span class="of">{t.titleBar.freeOf(bytes(disk?.total ?? 0))}</span></div>
            <div class="bar-lg" role="img" aria-label={t.titleBar.usedAria(Math.round(usedPct))}>
              <span style="width:{libPct}%;background:{diskColor}"></span>
              <span style="width:{usedPct - libPct}%;background:var(--text-3)"></span>
            </div>
            <div class="keys">
              <span><i style="background:{diskColor}"></i>{t.titleBar.recordings} <b class="num">{bytes(disk?.libraryHere ?? 0)}</b></span>
              <span><i style="background:var(--text-3)"></i>{t.titleBar.otherFiles} <b class="num">{bytes(Math.max(0, (disk?.total ?? 0) - (disk?.free ?? 0) - (disk?.libraryHere ?? 0)))}</b></span>
              <span><i class="free"></i>{t.titleBar.free} <b class="num">{bytes(disk?.free ?? 0)}</b></span>
            </div>
          {/if}
          {#if drives.length}
            <div class="keys">
              {#each drives as [name, free] (name)}<span>{name} {#if free === null}{t.folders.unknown}{:else}{t.titleBar.free} <b class="num">{bytes(free)}</b>{/if}</span>{/each}
            </div>
          {/if}
          {#if !unknown}<p class="note"><strong style="color:{diskColor}">{diskState}</strong> {diskText}</p>{/if}
          {#if roomLeft !== null}<p class="note">{t.space.room(roomLeft)}</p>{/if}
          {#if disk && (disk.level === 'low' || disk.level === 'critical')}
            <button class="btn sm primary" onclick={() => { diskOpen = false; ui.makeRoom = true; }}>{t.space.makeRoom}</button>
          {/if}
          <button class="btn sm" onclick={() => { diskOpen = false; go({ name: 'settings', page: 'storage' }); }}>{t.titleBar.storageSettings}</button>
        </div>
      {/snippet}
    </Popover>

    {#if !tft}
      <Popover bind:open={eventsOpen} width={290}>
        {#snippet anchor(toggle)}
          <button class="pill" onclick={toggle} aria-label={t.titleBar.gameEventsAria}>
            <span class="p-lbl">{t.titleBar.gameEvents}</span>
            <span class="light" style="background:{evColor}"></span>
          </button>
        {/snippet}
        {#snippet children()}
          <div class="pop-body">
            <div class="game-row">
              <span>{gameName(LEAGUE)}</span>
              <span class="light" style="background:{evColor}"></span>
            </div>
            <p class="note">{evText}</p>
            <div class="legend">
              <span><i style="background:var(--win)"></i>{t.titleBar.legendGood}</span>
              <span><i style="background:var(--warn)"></i>{t.titleBar.legendConnecting}</span>
              <span><i style="background:var(--death)"></i>{t.titleBar.legendDown}</span>
            </div>
          </div>
        {/snippet}
      </Popover>
    {/if}

    <Popover bind:open={screenOpen} width={230}>
      {#snippet anchor(toggle)}
        <button class="icon-btn" class:on={app.status.screenRecording} onclick={toggle} aria-label={t.titleBar.screenRecorder} title={t.titleBar.screenRecorder}>
          <Icon name="monitor" size={17} />
        </button>
      {/snippet}
      {#snippet children()}
        <div class="pop-body center">
          <div class="pop-title">{t.titleBar.screenRecorder}</div>
          <span class="kbd num">{app.settings?.screenRecorder.hotkeyToggle}</span>
          <button class="rec-btn" class:live={app.status.screenRecording} onclick={() => api.toggleScreenRecorder()} aria-label={app.status.screenRecording ? t.titleBar.stopScreen : t.titleBar.startScreen}>
            <Icon name={app.status.screenRecording ? 'stop' : 'record'} size={26} />
          </button>
          <span class="num timer">{clock(app.status.screenElapsed)}</span>
          <button class="btn ghost sm" onclick={() => { screenOpen = false; go({ name: 'settings', page: 'screen' }); }}>{t.titleBar.openSettings}</button>
        </div>
      {/snippet}
    </Popover>

    <Popover bind:open={layoutOpen} width={240}>
      {#snippet anchor(toggle)}
        <button class="icon-btn" onclick={toggle} aria-label={t.titleBar.layout} title={t.titleBar.layout}>
          <Icon name="layout" size={17} />
        </button>
      {/snippet}
      {#snippet children()}
        <div class="pop-body">
          <div class="pop-title">{t.titleBar.appLayout}</div>
          <button class="opt" class:on={app.settings?.general.layout === 'art'} onclick={() => updateSettings((s) => (s.general.layout = 'art'))}>
            <Icon name="image" size={16} /> {t.titleBar.showArt}
          </button>
          <button class="opt" class:on={app.settings?.general.layout === 'plain'} onclick={() => updateSettings((s) => (s.general.layout = 'plain'))}>
            <Icon name="layout" size={16} /> {t.titleBar.hideArt}
          </button>
          <div class="pop-title sub">{t.titleBar.libraryView}</div>
          <button class="opt" class:on={ui.libraryView === 'table'} onclick={() => (ui.libraryView = 'table')}><Icon name="rows" size={16} /> {t.titleBar.scoreTable}</button>
          <button class="opt" class:on={ui.libraryView === 'grid'} onclick={() => (ui.libraryView = 'grid')}><Icon name="grid" size={16} /> {t.titleBar.thumbGrid}</button>
        </div>
      {/snippet}
    </Popover>

    <!-- macOS keeps its own window buttons (the traffic lights, at the bar's left). -->
    {#if app.platform !== 'macos'}
      <div class="sep"></div>
      <button class="win-btn" aria-label={t.titleBar.minimize} onclick={() => win.minimize()}><Icon name="minimize" size={15} /></button>
      <button class="win-btn" aria-label={t.titleBar.maximize} onclick={() => win.toggleMaximize()}><Icon name="maximize" size={13} /></button>
      <button class="win-btn close" aria-label={t.titleBar.closeToTray} title={t.titleBar.closeTitle} onclick={() => win.close()}><Icon name="close" size={15} /></button>
    {/if}
  </div>
</header>

<style>
  .bar {
    height: 40px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding-left: max(14px, calc(14px * var(--sp)));
    background: var(--bg-sunk);
    border-bottom: 1px solid var(--seam);
    flex: none;
    container: bar / inline-size;
    font-size: var(--fs-body);
  }
  /* Room for the traffic lights (three 12px buttons from x = 14). */
  .bar.mac {
    padding-left: max(84px, calc(84px * var(--sp)));
  }
  /* Without window buttons the tools end at the edge; keep the same gap as on the left. */
  .bar.mac .tools {
    padding-right: calc(10px * var(--sp));
  }
  .brand {
    display: flex;
    align-items: center;
    gap: calc(9px * var(--sp));
    min-width: 0;
  }
  .brand > svg {
    flex: none;
  }
  .name {
    font-family: var(--font-title);
    font-weight: 700;
    font-size: var(--fs-body);
    letter-spacing: 0.04em;
    text-transform: uppercase;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rec-chip {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--sp));
    margin-left: calc(12px * var(--sp));
    height: calc(24px * var(--hk));
    padding: 0 calc(10px * var(--sp));
    border-radius: var(--r-sm);
    background: color-mix(in oklab, var(--death) 14%, transparent);
    color: var(--death);
    font-size: var(--fs-label);
    white-space: nowrap;
    min-width: 0;
    overflow: hidden;
  }
  .rec-chip .what {
    color: var(--text-2);
  }
  .rec-chip .what,
  .rec-chip .num {
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rec-chip:has(.dot) .num {
    flex: none;
  }
  .rec-chip.imp {
    background: color-mix(in oklab, var(--you) 14%, transparent);
    color: var(--you);
  }
  .rec-chip.saving {
    background: var(--panel-2);
    color: var(--text-2);
  }
  .rec-chip.err {
    background: color-mix(in oklab, var(--warn) 16%, transparent);
    color: var(--warn);
  }
  .dot {
    width: 8px;
    height: 8px;
    flex: none;
    border-radius: 50%;
    background: var(--death);
    animation: blink 1.2s steps(2, jump-none) infinite;
  }
  @keyframes blink {
    50% {
      opacity: 0.25;
    }
  }
  .tools {
    display: flex;
    flex: none;
    align-items: center;
    gap: calc(4px * var(--sp));
    height: 100%;
    margin-left: calc(8px * var(--sp));
  }
  /* The bar stays 40px, so its controls stop growing at 36px. */
  .tools .pill,
  .tools .today,
  .tools :global(.icon-btn) {
    max-height: 36px;
  }
  .today {
    display: grid;
    grid-auto-flow: column;
    align-content: center;
    align-items: baseline;
    gap: calc(7px * var(--sp));
    height: max(24px, calc(28px * var(--hk)));
    padding: 0 calc(12px * var(--sp)) 0 calc(4px * var(--sp));
    margin-right: calc(6px * var(--sp));
    border-right: 1px solid var(--seam);
    color: var(--text-3);
    font-size: var(--fs-note);
    white-space: nowrap;
  }
  .today .clk {
    font-size: var(--fs-title);
    color: var(--you);
    font-family: var(--font-num);
  }
  .today.none .clk {
    color: var(--text-3);
  }
  .pill {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--sp));
    height: max(24px, calc(28px * var(--hk)));
    padding: 0 calc(10px * var(--sp));
    border-radius: var(--r-md);
    color: var(--text-2);
    font-size: var(--fs-label);
    white-space: nowrap;
  }
  .pill:hover {
    background: var(--panel-2);
    color: var(--text);
  }
  .meter {
    width: 28px;
    height: 9px;
    border-radius: 2px;
    background: var(--panel-3);
    box-shadow: inset 0 0 0 1px var(--seam-strong);
    overflow: hidden;
    display: flex;
  }
  .meter span {
    height: 100%;
  }
  .light {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    box-shadow: 0 0 0 3px color-mix(in oklab, currentColor 0%, transparent);
  }
  .sep {
    width: 1px;
    height: calc(18px * var(--hk));
    background: var(--seam);
    margin: 0 calc(6px * var(--sp));
  }
  .win-btn {
    width: 44px;
    height: 100%;
    display: grid;
    place-items: center;
    color: var(--text-2);
  }
  .win-btn:hover {
    background: var(--panel-2);
    color: var(--text);
  }
  .win-btn.close:hover {
    background: var(--death);
    color: var(--danger-ink);
  }
  .pop-body {
    display: grid;
    gap: calc(10px * var(--sp));
  }
  .pop-body.center {
    justify-items: center;
    text-align: center;
  }
  .pop-title {
    font-family: var(--font-title);
    font-weight: 600;
    font-size: var(--fs-body);
  }
  .pop-title.sub {
    margin-top: calc(6px * var(--sp));
    font-size: var(--fs-label);
    color: var(--text-3);
  }
  .big {
    font-size: var(--fs-page);
    font-family: var(--font-display);
  }
  .of {
    font-family: var(--font-ui);
    font-weight: 400;
    font-size: var(--fs-label);
    color: var(--text-3);
  }
  .bar-lg {
    height: 6px;
    border-radius: 3px;
    background: var(--panel-3);
    overflow: hidden;
  }
  .bar-lg {
    display: flex;
  }
  .bar-lg span {
    height: 100%;
  }
  .keys {
    display: grid;
    gap: calc(5px * var(--sp));
    font-size: var(--fs-label);
    color: var(--text-2);
  }
  .keys span {
    display: flex;
    align-items: center;
  }
  .keys i {
    width: 8px;
    height: 8px;
    border-radius: 2px;
    margin-right: calc(8px * var(--sp));
  }
  .keys i.free {
    background: var(--panel-3);
    box-shadow: inset 0 0 0 1px var(--seam-strong);
  }
  .keys b {
    margin-left: auto;
    font-weight: 500;
    color: var(--text);
  }
  .note {
    font-size: var(--fs-label);
    color: var(--text-2);
  }
  .game-row {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: calc(8px * var(--sp)) calc(10px * var(--sp));
    background: var(--panel-2);
    border-radius: var(--r-md);
  }
  .legend {
    display: flex;
    gap: calc(12px * var(--sp));
    font-size: var(--fs-note);
    color: var(--text-3);
  }
  .legend i {
    display: inline-block;
    width: 7px;
    height: 7px;
    border-radius: 50%;
    margin-right: calc(5px * var(--sp));
  }
  .kbd {
    padding: 2px calc(8px * var(--sp));
    border: 1px solid var(--seam-strong);
    border-radius: var(--r-sm);
    font-size: var(--fs-note);
    color: var(--text-2);
  }
  .rec-btn {
    width: max(24px, calc(54px * var(--hk)));
    height: max(24px, calc(54px * var(--hk)));
    border-radius: 50%;
    display: grid;
    place-items: center;
    color: var(--death);
    background: var(--panel-2);
    box-shadow: inset 0 0 0 2px color-mix(in oklab, var(--death) 50%, transparent);
  }
  .rec-btn:hover {
    background: var(--panel-3);
  }
  .rec-btn.live {
    background: var(--death);
    color: var(--danger-ink);
  }
  .timer {
    font-size: var(--fs-section);
  }
  .opt {
    display: flex;
    align-items: center;
    gap: calc(10px * var(--sp));
    padding: 0 calc(10px * var(--sp));
    border-radius: var(--r-md);
    color: var(--text-2);
    text-align: left;
    min-height: max(24px, calc(32px * var(--hk)));
    white-space: normal;
  }
  .opt:hover {
    background: var(--panel-2);
    color: var(--text);
  }
  .opt.on {
    background: var(--panel-3);
    color: var(--you);
  }

  .today small {
    font-size: var(--fs-tag);
  }
  .rec-chip .num {
    min-width: 0;
  }
  /* The bar folds by its width in em of the reading size. */
  @container bar (max-width: 66em) {
    .today small {
      display: none;
    }
  }
  @container bar (max-width: 50em) {
    .name {
      display: none;
    }
  }
  @container bar (max-width: 44em) {
    .p-lbl {
      display: none;
    }
  }
  @container bar (max-width: 34em) {
    .today {
      display: none;
    }
    .win-btn {
      width: 34px;
    }
    .sep {
      margin: 0 2px;
    }
  }
</style>
