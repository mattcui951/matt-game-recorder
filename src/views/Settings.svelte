<script lang="ts">
  import { open as openDialog } from '@tauri-apps/plugin-dialog';
  import ConfirmDialog from '../components/ConfirmDialog.svelte';
  import HotkeyInput from '../components/HotkeyInput.svelte';
  import Appearance from './Appearance.svelte';
  import Licenses from './Licenses.svelte';
  import Icon from '../components/Icon.svelte';
  import Segmented from '../components/Segmented.svelte';
  import Select from '../components/Select.svelte';
  import Slider from '../components/Slider.svelte';
  import Toggle from '../components/Toggle.svelte';
  import { tick } from 'svelte';
  import { api } from '../lib/api';
  import { addFolder, app, checkUpdate, errorText, go, installUpdate, osName, refreshDisk, releaseUrl, setLanguage, toast, updateBlocked, updateSettings } from '../lib/state.svelte';
  import { openUrl } from '@tauri-apps/plugin-opener';
  import { meta, SETTING_KINDS } from '../lib/events';
  import { bytes, gameName, LEAGUE, TFT } from '../lib/format.svelte';
  import { intlLocale, LANGUAGES, t } from '../lib/i18n.svelte';
  import type { Devices, Permissions, RecordingFolder, Settings } from '../lib/types';

  let { page }: { page: string } = $props();
  // Pages that were folded into others, so that a jump to one still lands.
  const MOVED: Record<string, string> = { games: 'lol', language: 'general', updates: 'general', notifications: 'general' };
  const shown = $derived(MOVED[page] ?? page);
  let content: HTMLDivElement;
  $effect(() => {
    // Start at the page title even after leaving a long list of game settings.
    page;
    content.scrollTop = 0;
  });
  const s = $derived(app.settings!);
  const deletedRecs = $derived(app.library.recordings.filter((r) => r.deletedAt));
  const deletedCount = $derived(deletedRecs.length);
  const deletedBytes = $derived(deletedRecs.reduce((a, r) => a + r.size, 0));
  const set = updateSettings;
  const MAX_LIBRARY_LIMIT_GB = 0xffff_ffff; // Rust stores this setting as a u32.

  function setLibraryLimit(e: Event & { currentTarget: HTMLInputElement }) {
    const input = e.currentTarget;
    const limit = Math.min(MAX_LIBRARY_LIMIT_GB, Math.max(5, Math.trunc(input.valueAsNumber) || 5));
    input.value = String(limit);
    set((x) => (x.storage.limitGb = limit));
  }

  let devices = $state<Devices | null>(null);
  let devicesError = $state('');
  $effect(() => {
    if (!devices && (shown === 'capture' || shown === 'screen')) {
      api.listDevices().then((d) => (devices = d)).catch((e) => (devicesError = errorText(e)));
    }
  });

  const mac = $derived(app.platform === 'macos');
  const games = $derived([
    { id: 'lol', name: LEAGUE },
    { id: 'tft', name: TFT },
  ].filter((g) => g.id !== 'tft' || app.platform === 'windows'));

  // macOS: what the recorder may do. Read again when the window comes back to the front, which
  // is how the user returns from System Settings after allowing something.
  let perms = $state<Permissions | null>(null);
  const readPerms = () => api.permissions().then((p) => (perms = p)).catch(() => {});
  $effect(() => {
    if (!mac || shown !== 'capture') return;
    readPerms();
    window.addEventListener('focus', readPerms);
    return () => window.removeEventListener('focus', readPerms);
  });

  const NAV = [
    { id: 'general', icon: 'globe' },
    { id: 'appearance', icon: 'palette' },
    { id: 'capture', icon: 'record' },
    { id: 'screen', icon: 'monitor' },
    { id: 'storage', icon: 'disk' },
    { id: 'licenses', icon: 'file' },
  ];

  const u = $derived(app.update);
  /** "5 minutes ago" in the UI language. */
  function ago(ms: number): string {
    const min = Math.round((Date.now() - ms) / 60000);
    const rtf = new Intl.RelativeTimeFormat(intlLocale(), { numeric: 'auto' });
    if (min < 60) return rtf.format(-min, 'minute');
    const h = Math.round(min / 60);
    return h < 48 ? rtf.format(-h, 'hour') : rtf.format(-Math.round(h / 24), 'day');
  }
  const updateLine = $derived.by(() => {
    const U = t.update;
    if (u.phase === 'checking') return { color: 'var(--objective)', text: U.checking };
    if (u.phase === 'downloading' && u.version) return { color: 'var(--you)', text: u.progress == null ? U.downloadingNoPct(u.version) : U.downloading(u.version, Math.round(u.progress * 100)) };
    if (u.phase === 'installing') return { color: 'var(--you)', text: U.installing(u.version ?? '') };
    if (u.version) return { color: 'var(--you)', text: U.available(u.version) };
    if (u.phase === 'error') return { color: 'var(--warn)', text: U.failed };
    if (u.checkedAt) return { color: 'var(--win)', text: U.upToDate(ago(u.checkedAt)) };
    return { color: 'var(--text-3)', text: U.notChecked };
  });

  const PRESETS = {
    low: { resolution: 480, fps: 20, bitrateKbps: 1500 },
    medium: { resolution: 720, fps: 30, bitrateKbps: 3500 },
    high: { resolution: 1080, fps: 60, bitrateKbps: 8000 },
  } as const;
  const presetText = $derived({
    low: [t.settings.video.low, t.settings.video.lowHint],
    medium: [t.settings.video.medium, t.settings.video.mediumHint],
    high: [t.settings.video.high, t.settings.video.highHint],
  });
  function applyPreset(p: keyof typeof PRESETS | 'custom') {
    set((x) => {
      x.video.preset = p;
      if (p !== 'custom') Object.assign(x.video, { resolution: PRESETS[p].resolution, fps: PRESETS[p].fps, bitrateKbps: PRESETS[p].bitrateKbps });
    });
  }
  function setVideo<K extends keyof Settings['video']>(k: K, v: Settings['video'][K]) {
    set((x) => {
      x.video[k] = v;
      if (k === 'resolution' || k === 'fps' || k === 'bitrateKbps') x.video.preset = 'custom';
    });
  }
  // Rough size per hour at the bitrate ceiling (average is usually well below with quality-based encoding).
  const gbPerHour = $derived(((s.video.bitrateKbps * 1000) / 8) * 3600 / 1024 ** 3);

  const MODES = $derived([
    { id: 'manual', label: t.settings.lol.modeManual, hint: t.settings.lol.modeManualHint },
    { id: 'highlights', label: t.settings.lol.modeHighlights, hint: t.settings.lol.modeHighlightsHint },
    { id: 'session', label: t.settings.lol.modeSession, hint: t.settings.lol.modeSessionHint },
    { id: 'match', label: t.settings.lol.modeMatch, hint: t.settings.lol.modeMatchHint },
  ] as const);
  const NO_EVENTS = $derived([
    { id: 'match', label: t.settings.lol.noEventsMatch, hint: t.settings.lol.noEventsMatchHint },
    { id: 'nothing', label: t.settings.lol.noEventsNothing, hint: t.settings.lol.noEventsNothingHint },
  ] as const);

  async function pickFolder(): Promise<string | null> {
    const r = await openDialog({ directory: true, multiple: false, defaultPath: s.storage.mediaFolder });
    return typeof r === 'string' ? r : null;
  }
  let moveAsk = $state<string | null>(null);
  async function changeFolder() {
    const p = await pickFolder();
    if (p && p !== s.storage.mediaFolder) moveAsk = p;
  }
  async function confirmMove(move: boolean) {
    const p = moveAsk!;
    moveAsk = null;
    try {
      // A job id means media is moving; otherwise the library switched at once.
      const job = await api.changeMediaFolder(p, move);
      toast(job ? t.settings.storage.moving : t.settings.storage.changed, 'info');
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }
  async function backup() {
    const p = await pickFolder();
    if (!p) return;
    try {
      await api.createBackup(p);
      toast(t.settings.storage.backupStarted, 'info');
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }
  let removeAsk = $state<ConfirmDialog>();
  let removing = $state<RecordingFolder | null>(null);
  async function askRemove(f: RecordingFolder) {
    removing = f;
    await tick();
    removeAsk?.open();
  }
  async function folderAction(p: Promise<void>) {
    try {
      await p;
      await refreshDisk();
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }
  const SECONDS = $derived([0, 5, 10, 15, 20, 30, 45, 60].map((v) => ({ value: v, label: t.settings.seconds(v) })));
  const NOTIFY = ['sessionStart', 'matchStart', 'matchEnd', 'manualCapture', 'gameEventCapture', 'lowSpace'] as const;
  const WHEN_LOW = ['warn', 'deleteOldest', 'smaller', 'highlights'] as const;
  let deleteAsk = $state<ConfirmDialog>();
  function setWhenLow(v: Settings['storage']['whenLow']) {
    // Deleting by itself is asked about once, here and in "Make room".
    if (v === 'deleteOldest') deleteAsk?.open();
    else set((x) => (x.storage.whenLow = v));
  }
</script>

{#snippet bookmarkHotkeys()}
  {@const g = s.games.lol}
  {@const G = t.settings.lol}
  <div class="row"><span>{G.bookmarking}</span><HotkeyInput label={G.bookmarkingAria} value={g.hotkeys.bookmarkToggle} onchange={(v) => set((x) => (x.games.lol.hotkeys.bookmarkToggle = v))} /></div>
  <div class="row tail"><span>{t.settings.screen.before}</span><div class="ctl"><Select label={G.bookmarkingBefore} value={g.hotkeys.bookmarkToggleBefore} onchange={(v) => set((x) => (x.games.lol.hotkeys.bookmarkToggleBefore = v))} options={SECONDS} /></div></div>
  <div class="row"><span>{t.settings.screen.bookmark}</span><HotkeyInput label={t.settings.screen.bookmark} value={g.hotkeys.placeBookmark} onchange={(v) => set((x) => (x.games.lol.hotkeys.placeBookmark = v))} /></div>
  <div class="row tail"><span>{t.settings.screen.before}</span><div class="ctl"><Select label={t.settings.screen.bookmarkBefore} value={g.hotkeys.placeBefore} onchange={(v) => set((x) => (x.games.lol.hotkeys.placeBefore = v))} options={SECONDS} /></div></div>
  <div class="row tail"><span>{t.settings.screen.after}</span><div class="ctl"><Select label={t.settings.screen.bookmarkAfter} value={g.hotkeys.placeAfter} onchange={(v) => set((x) => (x.games.lol.hotkeys.placeAfter = v))} options={SECONDS} /></div></div>
  <div class="row"><span>{G.screenshot}</span><HotkeyInput label={G.screenshot} value={g.hotkeys.screenshot} onchange={(v) => set((x) => (x.games.lol.hotkeys.screenshot = v))} /></div>
{/snippet}

<div class="setc"><div class="settings">
  <nav class="snav" aria-label={t.settings.sections}>
    {#each NAV as n (n.id)}
      <button class:on={shown === n.id} onclick={() => go({ name: 'settings', page: n.id })}><Icon name={n.icon} size={16} />{t.settings.nav[n.id]}</button>
    {/each}
    <div class="sgroup">{t.settings.myGames}</div>
    {#each games as game (game.id)}
      <button class:on={shown === game.id} onclick={() => go({ name: 'settings', page: game.id })}><span class="game-mark" aria-hidden="true">{game.name[0]}</span>{gameName(game.name)}</button>
    {/each}
    <div class="grow"></div>
    <div class="ver"><span class="num">v{app.version}</span><button class="link" onclick={() => api.quitApp()}>{t.settings.quit}</button></div>
  </nav>

  <div class="content settings-page" bind:this={content}>
    {#if shown === 'general'}
      {@const P = t.settings.generalPage}
      {@const C = t.settings.capture}
      {@const L = t.settings.language}
      {@const U = t.update}
      {@const N = t.settings.notifications}
      <h1>{P.title}</h1>
      <p class="lead">{P.lead}</p>
      <section class="group" aria-labelledby="g-app">
        <h2 id="g-app">{P.app}</h2>
        <div class="frame">
          <div class="row">
            <span>{L.title}<small>{L.note}</small></span>
            <div class="ctl"><Select label={L.title} value={s.general.language} onchange={setLanguage} options={[{ value: 'system', label: L.system(osName()) }, ...LANGUAGES]} /></div>
          </div>
          <div class="row"><span>{C.startWithWindows(osName())}<small>{C.startWithWindowsHint}</small></span><Toggle label={C.startWithWindows(osName())} checked={s.general.startWithWindows} onchange={(v) => set((x) => (x.general.startWithWindows = v))} /></div>
          <div class="row"><span>{C.discord}</span><Toggle label={C.discord} checked={s.general.discordPresence} onchange={(v) => set((x) => (x.general.discordPresence = v))} /></div>
          {#if s.general.discordPresence}
            <div class="row sub"><span>{C.discordId}<small>{C.discordIdHint}</small></span><input class="field id" value={s.general.discordAppId} placeholder={C.discordIdPlaceholder} aria-label={C.discordId} onchange={(e) => set((x) => (x.general.discordAppId = (e.currentTarget as HTMLInputElement).value.trim()))} /></div>
          {/if}
        </div>
      </section>
      <section class="group" aria-labelledby="g-updates">
        <h2 id="g-updates">{U.title}</h2>
        <div class="frame">
          <div class="row">
            <span class="upd-line"><i style="background:{updateLine.color}"></i>{updateLine.text}<small>{U.version(app.version)}{u.version && updateBlocked() ? ` · ${U.afterGame}` : ''}</small></span>
            <div class="btns">
              {#if u.version}
                <button class="btn sm" onclick={() => openUrl(releaseUrl(u.version!))}>{U.whatsNew}</button>
                <button class="btn primary sm" disabled={updateBlocked() || u.phase === 'downloading' || u.phase === 'installing'} onclick={installUpdate}><Icon name="download" size={15} />{U.now}</button>
              {:else}
                <button class="btn sm" disabled={u.phase === 'checking'} onclick={checkUpdate}><Icon name="refresh" size={15} />{U.check}</button>
              {/if}
            </div>
          </div>
          {#if u.phase === 'error' && u.error}<p class="note err" title={u.error}>{t.update.unreachable}</p>{/if}
          <div class="row"><span>{U.auto}</span><Toggle label={U.auto} checked={s.general.checkUpdates} onchange={(v) => set((x) => (x.general.checkUpdates = v))} /></div>
          <p class="note">{U.note}</p>
        </div>
      </section>
      <section class="group" aria-labelledby="g-notifications">
        <h2 id="g-notifications">{N.title}</h2>
        <p class="sub-lead">{N.lead(osName())}</p>
        <div class="frame">
          <div class="row"><span>{N.enabled}</span><Toggle label={N.enabled} checked={s.notifications.enabled} onchange={(v) => set((x) => (x.notifications.enabled = v))} /></div>
          {#each NOTIFY as k (k)}
            <div class="row"><span>{N[k]}</span><Toggle label={N[k]} disabled={!s.notifications.enabled} checked={s.notifications[k]} onchange={(v) => set((x) => (x.notifications[k] = v))} /></div>
          {/each}
        </div>
      </section>
    {:else if shown === 'capture'}
      {@const C = t.settings.capture}
      {@const V = t.settings.video}
      {@const A = t.settings.audio}
      {@const W = t.settings.webcam}
      <h1>{C.title}</h1>
      <p class="lead">{C.lead}</p>
      {#if mac && perms}
        <section class="group" aria-labelledby="g-permissions">
          <h2 id="g-permissions">{C.permissions}</h2>
          <div class="frame">
            {#each [{ pane: 'screen' as const, label: C.permScreen, hint: C.permScreenHint, ok: perms.screen }, { pane: 'input' as const, label: C.permInput, hint: C.permInputHint, ok: perms.input }] as p (p.pane)}
              <div class="row"><span>{p.label}<small>{p.hint}</small></span>
                <div class="perm">
                  <span class="perm-state" class:ok={p.ok}><i></i>{p.ok ? C.permAllowed : C.permMissing}</span>
                  {#if !p.ok}<button class="btn sm" onclick={() => api.openPrivacySettings(p.pane).catch((e) => toast(errorText(e), 'error'))}>{C.permOpen}</button>{/if}
                </div>
              </div>
            {/each}
          </div>
        </section>
      {/if}
      <section class="group" aria-labelledby="g-video">
        <h2 id="g-video">{V.title}</h2>
        <p class="sub-lead">{V.lead}</p>
        <div class="frame">
          <div class="cards4">
            {#each Object.keys(PRESETS) as id (id)}
              {@const [label, hint] = presetText[id as keyof typeof PRESETS]}
              <button class="mcard" class:on={s.video.preset === id} onclick={() => applyPreset(id as keyof typeof PRESETS)}><span class="radio"></span><strong>{label}</strong><small>{hint}</small></button>
            {/each}
            <button class="mcard" class:on={s.video.preset === 'custom'} onclick={() => applyPreset('custom')}><span class="radio"></span><strong>{V.custom}</strong><small>{V.customHint}</small></button>
          </div>
          <div class="row"><span>{V.resolution}</span>
            <div class="ctl"><Select label={V.resolution} value={s.video.resolution} onchange={(v) => setVideo('resolution', v)} options={[{ value: 480, label: '480p' }, { value: 720, label: '720p (HD)' }, { value: 1080, label: '1080p (Full HD)' }, { value: 1440, label: '1440p (QHD)' }, { value: 2160, label: '2160p (4K)' }, { value: 0, label: V.native }]} /></div>
          </div>
          <div class="row"><span>{V.bitrate}<small>{V.bitrateHint(gbPerHour.toFixed(1))}</small></span>
            <div class="ctl"><Select label={V.bitrateAria} value={s.video.bitrateKbps} onchange={(v) => setVideo('bitrateKbps', v)} options={[1500, 2500, 3500, 5000, 6000, 8000, 10000, 12000, 16000, 20000, 30000].map((b) => ({ value: b, label: String(b) }))} /></div>
          </div>
          <div class="row"><span>{V.fps}</span>
            <div class="ctl wide"><Segmented label={V.fpsAria} value={s.video.fps} onchange={(v) => setVideo('fps', v)} options={[10, 20, 30, 60, 90, 120].map((f) => ({ value: f, label: String(f) }))} /></div>
          </div>
          <details class="adv">
            <summary><Icon name="chevron-right" size={14} />{V.advanced}</summary>
            <div class="row"><span>{V.force169}</span><Toggle label={V.force169} checked={s.video.force169} onchange={(v) => setVideo('force169', v)} /></div>
            <div class="row" class:off={!s.video.force169}><span>{V.crop}</span>
              <div class="ctl"><Segmented label={V.crop} disabled={!s.video.force169} value={s.video.cropMode} onchange={(v) => setVideo('cropMode', v)} options={[{ value: 'fit', label: V.fit }, { value: 'stretch', label: V.stretch }]} /></div>
            </div>
            <div class="row"><span>{V.encoder}<small>{devices ? '' : V.checkingGpu}</small></span>
              <div class="ctl"><Select label={V.encoder} value={s.video.encoder} onchange={(v) => setVideo('encoder', v)} options={(devices?.encoders ?? [{ id: s.video.encoder, label: s.video.encoder, available: true }]).map((e) => ({ value: e.id, label: e.available ? e.label : V.notAvailable(e.label), disabled: !e.available }))} /></div>
            </div>
            <div class="row"><span>{V.preset}<small>{V.presetHint}</small></span>
              <div class="ctl"><Select label={V.presetAria} value={s.video.encoderPreset} onchange={(v) => setVideo('encoderPreset', v)} options={[{ value: 'default', label: V.presetDefault }, { value: 'quality', label: V.presetQuality }, { value: 'performance', label: V.presetPerformance }, { value: 'lowlatency', label: V.presetLowLatency }, { value: 'perf_lowlatency', label: V.presetPerfLowLatency }, { value: 'quality_lowlatency', label: V.presetQualityLowLatency }]} /></div>
            </div>
            <div class="row"><span>{V.buffer}<small>{V.bufferHint}</small></span>
              <div class="ctl"><Segmented label={V.buffer} value={s.video.buffer} onchange={(v) => setVideo('buffer', v)} options={[{ value: 'ram', label: V.ram }, { value: 'disk', label: V.disk }]} /></div>
            </div>
          </details>
        </div>
      </section>
      <section class="group" aria-labelledby="g-sound">
        <h2 id="g-sound">{A.title}</h2>
        <div class="frame">
          {#if devicesError}<p class="note err">{A.devicesError(devicesError)}</p>{/if}
          <div class="row"><span>{A.system}</span><Toggle label={A.system} checked={s.audio.systemEnabled} onchange={(v) => set((x) => (x.audio.systemEnabled = v))} /></div>
          <!-- macOS records what the Mac plays, whichever output it plays on. -->
          {#if !mac}
            <div class="row" class:off={!s.audio.systemEnabled}><span>{A.output}</span>
              <div class="ctl"><Select label={A.output} disabled={!s.audio.systemEnabled} value={s.audio.systemDevice} onchange={(v) => set((x) => (x.audio.systemDevice = v))} options={[{ value: 'default', label: A.systemDefault }, ...(devices?.audio.outputs ?? []).map((d) => ({ value: d.id, label: d.name }))]} /></div>
            </div>
          {/if}
          <div class="row" class:off={!s.audio.systemEnabled}><span>{A.volume}</span><div class="ctl"><Slider label={A.systemVolume} disabled={!s.audio.systemEnabled} value={s.audio.systemVolume} onchange={(v) => set((x) => (x.audio.systemVolume = v))} /></div></div>
          <div class="row"><span>{A.mic}</span><Toggle label={A.mic} checked={s.audio.micEnabled} onchange={(v) => set((x) => (x.audio.micEnabled = v))} /></div>
          <div class="row" class:off={!s.audio.micEnabled}><span>{A.input}</span>
            <div class="ctl"><Select label={A.input} disabled={!s.audio.micEnabled} value={s.audio.micDevice} onchange={(v) => set((x) => (x.audio.micDevice = v))} options={[{ value: 'default', label: A.systemDefault }, ...(devices?.audio.inputs ?? []).map((d) => ({ value: d.id, label: d.name }))]} /></div>
          </div>
          <div class="row" class:off={!s.audio.micEnabled}><span>{A.volume}</span><div class="ctl"><Slider label={A.micVolume} disabled={!s.audio.micEnabled} value={s.audio.micVolume} onchange={(v) => set((x) => (x.audio.micVolume = v))} /></div></div>
          <details class="adv">
            <summary><Icon name="chevron-right" size={14} />{V.advanced}</summary>
            <div class="row"><span>{A.gameOnly}<small>{A.gameOnlyHint}</small></span><Toggle label={A.gameOnly} checked={s.audio.gameOnly} onchange={(v) => set((x) => (x.audio.gameOnly = v))} /></div>
            <div class="row"><span>{A.mono}</span><Toggle label={A.mono} checked={s.audio.micMono} onchange={(v) => set((x) => (x.audio.micMono = v))} /></div>
          </details>
        </div>
      </section>
      <section class="group" aria-labelledby="g-webcam">
        <h2 id="g-webcam">{W.title}</h2>
        <div class="frame">
          <div class="row"><span>{W.capture}<small>{W.captureHint}</small></span><Toggle label={W.capture} checked={s.webcam.enabled} onchange={(v) => set((x) => (x.webcam.enabled = v))} /></div>
          <div class="row" class:off={!s.webcam.enabled}><span>{W.device}</span>
            <div class="ctl"><Select label={W.deviceAria} disabled={!s.webcam.enabled} value={s.webcam.device} onchange={(v) => set((x) => (x.webcam.device = v))} options={[{ value: '', label: devices?.webcams.length ? W.choose : W.none }, ...(devices?.webcams ?? []).map((w) => ({ value: w, label: w }))]} /></div>
          </div>
          <div class="row" class:off={!s.webcam.enabled}><span>{W.mode}<small>{W.modeHint(s.games.lol.hotkeys.toggleWebcam)}</small></span>
            <div class="ctl"><Segmented label={W.modeAria} disabled={!s.webcam.enabled} value={s.webcam.mode} onchange={(v) => set((x) => (x.webcam.mode = v))} options={[{ value: 'always', label: W.always }, { value: 'visible', label: W.visible }]} /></div>
          </div>
        </div>
      </section>
      <section class="group" aria-labelledby="g-shown">
        <h2 id="g-shown">{C.shown}</h2>
        <div class="frame">
          <div class="row"><span>{C.ownWindows}</span><Toggle label={C.ownWindows} checked={s.general.captureOwnWindows} onchange={(v) => set((x) => (x.general.captureOwnWindows = v))} /></div>
          <div class="row"><span>{C.notifications}</span><Toggle label={C.notifications} checked={s.general.captureNotifications} onchange={(v) => set((x) => (x.general.captureNotifications = v))} /></div>
          <div class="row"><span>{C.watermark}</span><Toggle label={C.watermark} checked={s.general.watermark} onchange={(v) => set((x) => (x.general.watermark = v))} /></div>
        </div>
      </section>
    {:else if shown === 'screen'}
      {@const R = t.settings.screen}
      <h1>{R.title}</h1>
      <p class="lead">{R.lead}</p>
      <section class="group" aria-labelledby="g-recording">
        <h2 id="g-recording">{t.settings.capture.title}</h2>
        <div class="frame">
          <div class="row">
            <span>{R.cantFind}<small>{R.cantFindText}</small></span>
            <button class="btn primary sm" onclick={() => api.toggleScreenRecorder()}><Icon name={app.status.screenRecording ? 'stop' : 'record'} size={14} />{app.status.screenRecording ? R.stop : R.start}</button>
          </div>
          <div class="row"><span>{R.display}</span>
            <div class="ctl"><Select label={R.display} value={s.screenRecorder.display} onchange={(v) => set((x) => (x.screenRecorder.display = v))} options={(devices?.monitors ?? []).map((m) => ({ value: m.index, label: R.displayName(m.index + 1, m.width, m.height, m.primary) }))} /></div>
          </div>
          <div class="row"><span>{R.cursor}</span><Toggle label={R.cursor} checked={s.screenRecorder.captureCursor} onchange={(v) => set((x) => (x.screenRecorder.captureCursor = v))} /></div>
          <!-- The capture border is a Windows feature; macOS marks recording in the menu bar itself. -->
          {#if !mac}
            <div class="row"><span>{R.border}<small>{R.borderHint}</small></span><Toggle label={R.border} checked={s.screenRecorder.showBorder} onchange={(v) => set((x) => (x.screenRecorder.showBorder = v))} /></div>
          {/if}
        </div>
      </section>
      <section class="group" aria-labelledby="g-hotkeys">
        <h2 id="g-hotkeys">{R.hotkeys}</h2>
        <div class="frame">
          <div class="row"><span>{R.toggle}</span><HotkeyInput label={R.toggleAria} value={s.screenRecorder.hotkeyToggle} onchange={(v) => set((x) => (x.screenRecorder.hotkeyToggle = v))} /></div>
          <div class="row"><span>{R.bookmark}</span><HotkeyInput label={R.bookmark} value={s.screenRecorder.hotkeyBookmark} onchange={(v) => set((x) => (x.screenRecorder.hotkeyBookmark = v))} /></div>
          <div class="row tail"><span>{R.before}</span><div class="ctl"><Select label={R.bookmarkBefore} value={s.screenRecorder.bookmarkBefore} onchange={(v) => set((x) => (x.screenRecorder.bookmarkBefore = v))} options={SECONDS} /></div></div>
          <div class="row tail"><span>{R.after}</span><div class="ctl"><Select label={R.bookmarkAfter} value={s.screenRecorder.bookmarkAfter} onchange={(v) => set((x) => (x.screenRecorder.bookmarkAfter = v))} options={SECONDS} /></div></div>
        </div>
      </section>
    {:else if shown === 'storage'}
      {@const St = t.settings.storage}
      <h1>{St.title}</h1>
      <p class="lead">{St.lead}</p>
      <div class="usage">
        <div><span class="u-num num">{bytes(app.disk?.library ?? 0)}</span><span class="u-lbl">{St.usedByRecordings}</span></div>
        {#if app.disk && app.disk.freeAll === null}
          <div><span class="u-lbl">{t.folders.unknown}</span></div>
        {:else}
          <div><span class="u-num num">{bytes(app.disk?.freeAll ?? 0)}</span><span class="u-lbl">{St.freeOnDrive}</span></div>
        {/if}
        <div><span class="u-num num">{deletedCount}</span><span class="u-lbl">{St.inDeleted(bytes(deletedBytes))}</span></div>
      </div>
      {@const Sp = t.space}
      <section class="group" aria-labelledby="g-low">
        <h2 id="g-low">{Sp.group}</h2>
        <div class="frame">
          <div class="row">
            <span>{Sp.warnAt}</span>
            <div class="ctl-sm"><Select label={Sp.warnAt} value={s.storage.lowSpaceMatches} onchange={(v) => set((x) => (x.storage.lowSpaceMatches = v))} options={[3, 5, 10, 20].map((n) => ({ value: n, label: Sp.matches(n) }))} /></div>
          </div>
          <div class="row">
            <span>{Sp.then}<small>{Sp[`${s.storage.whenLow}Help`]}</small></span>
            <div class="ctl"><Select label={Sp.then} value={s.storage.whenLow} onchange={setWhenLow} options={WHEN_LOW.map((v) => ({ value: v, label: Sp[v] }))} /></div>
          </div>
        </div>
      </section>
      <ConfirmDialog bind:this={deleteAsk} title={Sp.askTitle} body={Sp.askBody} cancel={t.common.cancel} confirm={Sp.askConfirm} danger onconfirm={() => set((x) => (x.storage.whenLow = 'deleteOldest'))} />
      <section class="group" aria-labelledby="g-keep">
        <h2 id="g-keep">{St.keep}</h2>
        <p class="sub-lead">{St.keepLead}</p>
        <div class="frame">
          <div class="row">
            <span>{St.recent}<small>{St.recentHint}</small></span>
            <div class="pair">
              <div class="ctl-sm"><Select label={St.keepFor} disabled={!s.storage.ageLimitEnabled} value={s.storage.ageLimitMonths} onchange={(v) => set((x) => (x.storage.ageLimitMonths = v))} options={[1, 2, 3, 6, 9, 12, 18, 24].map((m) => ({ value: m, label: St.months(m) }))} /></div>
              <Toggle label={St.recent} checked={s.storage.ageLimitEnabled} onchange={(v) => set((x) => (x.storage.ageLimitEnabled = v))} />
            </div>
          </div>
          <div class="row">
            <span>{St.limit}<small>{St.limitHint}</small></span>
            <div class="pair">
              <div class="unit"><input class="field num" type="number" min="5" max={MAX_LIBRARY_LIMIT_GB} disabled={s.storage.mode !== 'auto'} value={s.storage.limitGb} onchange={setLibraryLimit} aria-label={St.limitAria} /><span>GB</span></div>
              <Toggle label={St.limit} checked={s.storage.mode === 'auto'} onchange={(v) => set((x) => (x.storage.mode = v ? 'auto' : 'manual'))} />
            </div>
          </div>
          <div class="row">
            <span>{St.emptyAfter}<small>{St.emptyAfterHint}</small></span>
            <div class="ctl-sm"><Select label={St.emptyAria} value={s.storage.keepDeletedDays} onchange={(v) => set((x) => (x.storage.keepDeletedDays = v))} options={[0, 1, 3, 7, 14, 30, 60].map((v) => ({ value: v, label: v === 0 ? St.rightAway : St.days(v) }))} /></div>
          </div>
          {#if !s.storage.ageLimitEnabled && s.storage.mode !== 'auto' && s.storage.whenLow !== 'deleteOldest'}<p class="note">{St.nothingAuto}</p>{/if}
        </div>
      </section>
      {@const F = t.folders}
      <section class="group" aria-labelledby="g-media">
        <h2 id="g-media">{F.group}</h2>
        <div class="frame">
          {#each app.disk?.folders ?? [] as f, i (f.path)}
            <div class="folder">
              <div class="path-row">
                <input class="field path" readonly value={f.path} aria-label={F.group} />
                <button class="btn sm" disabled={!f.connected} onclick={() => api.openMediaFolder(f.path).catch((e) => toast(errorText(e), 'error'))}>{t.common.open}</button>
                {#if f.main}
                  <button class="btn sm" onclick={changeFolder}>{St.change}</button>
                {:else}
                  <button class="btn sm" onclick={() => askRemove(f)}>{F.remove}</button>
                {/if}
                {#if i > 0}<button class="btn sm" onclick={() => folderAction(api.recordFirst(f.path))}>{F.recordFirst}</button>{/if}
              </div>
              <p class="folder-info">
                {#if i === 0}<span class="first">{F.first}</span>{/if}
                <span>{!f.connected ? F.notConnected : f.free === null ? F.unknown : F.info(bytes(f.free), f.matchesLeft, f.recordings, bytes(f.bytes))}</span>
              </p>
            </div>
          {/each}
          {#if moveAsk}
            <div class="callout">
              <span>{St.moveAsk(moveAsk)}</span>
              <div class="btns"><button class="btn primary sm" onclick={() => confirmMove(true)}>{St.moveThem}</button><button class="btn sm" onclick={() => confirmMove(false)}>{St.startFresh}</button><button class="btn ghost sm" onclick={() => (moveAsk = null)}>{t.common.cancel}</button></div>
            </div>
          {/if}
          <div class="row">
            <span><small>{F.addHelp}</small></span>
            <button class="btn sm" onclick={addFolder}>{F.add}</button>
          </div>
          <div class="row">
            <span>{St.backupNote}</span>
            <button class="btn primary sm" onclick={backup}>{St.createBackup}</button>
          </div>
        </div>
      </section>
      <ConfirmDialog bind:this={removeAsk} title={F.askTitle} body={F.askBody(removing?.recordings ?? 0)} cancel={t.common.cancel} confirm={F.askConfirm} onconfirm={() => folderAction(api.removeFolder(removing!.path))} />
    {:else if shown === 'appearance'}
      <Appearance />
    {:else if shown === 'licenses'}
      <Licenses />
    {:else if shown === 'tft' && app.platform === 'windows'}
      {@const G = t.settings.tft}
      <h1>{gameName(TFT)}</h1>
      <p class="lead">{G.lead}</p>
      <section class="group" aria-labelledby="g-recording">
        <h2 id="g-recording">{t.settings.capture.title}</h2>
        <div class="frame">
          <div class="row"><span>{G.record}</span><Toggle label={G.record} checked={s.games.tft.enabled} onchange={(v) => set((x) => (x.games.tft.enabled = v))} /></div>
          <div class="row"><span>{t.settings.lol.openOnEnd}</span><Toggle label={t.settings.lol.openOnEnd} checked={s.games.tft.openAppOnEnd} onchange={(v) => set((x) => (x.games.tft.openAppOnEnd = v))} /></div>
        </div>
      </section>
      <section class="group" aria-labelledby="g-hotkeys">
        <h2 id="g-hotkeys">{t.settings.lol.hotkeys}</h2>
        <p class="sub-lead">{G.hotkeysLead}</p>
        <div class="frame">
          {@render bookmarkHotkeys()}
        </div>
      </section>
    {:else}
      {@const g = s.games.lol}
      {@const G = t.settings.lol}
      <h1>{gameName(LEAGUE)}</h1>
      <p class="lead">{G.lead}</p>
      <section class="group" aria-labelledby="g-recording">
        <h2 id="g-recording">{t.settings.capture.title}</h2>
        <div class="frame">
          <div class="row"><span>{t.settings.games.record}</span><Toggle label={t.settings.games.record} checked={s.games.lol.enabled} onchange={(v) => set((x) => (x.games.lol.enabled = v))} /></div>
          <div class="modes">
            <p id="capture-mode-label">{G.captureMode}</p>
            <div class="cards2" role="group" aria-labelledby="capture-mode-label">
              {#each MODES as m (m.id)}
                <button class="mcard" class:on={g.captureMode === m.id} onclick={() => set((x) => (x.games.lol.captureMode = m.id))}><span class="radio"></span><strong>{m.label}</strong><small>{m.hint}</small></button>
              {/each}
            </div>
            {#if g.captureMode === 'highlights'}
              <p class="sub-lead" id="no-events-label">{G.noEvents}</p>
              <div class="cards2" role="radiogroup" aria-labelledby="no-events-label">
                {#each NO_EVENTS as m (m.id)}
                  {@const on = (g.noEvents ?? 'match') === m.id}
                  <button class="mcard" role="radio" aria-checked={on} class:on onclick={() => set((x) => (x.games.lol.noEvents = m.id))}><span class="radio"></span><strong>{m.label}</strong><small>{m.hint}</small></button>
                {/each}
              </div>
            {/if}
          </div>
          <div class="row"><span>{G.cursor}</span><Toggle label={G.cursor} checked={g.captureCursor} onchange={(v) => set((x) => (x.games.lol.captureCursor = v))} /></div>
          <div class="row"><span>{G.apm}<small>{G.apmHint}</small></span><Toggle label={G.apm} checked={g.collectApm} onchange={(v) => set((x) => (x.games.lol.collectApm = v))} /></div>
          {#if !mac}<p class="note">{t.settings.screen.borderHint}</p>{/if}
        </div>
      </section>
      <section class="group" aria-labelledby="g-during">
        <h2 id="g-during">{G.during}</h2>
        <div class="frame">
          <div class="row"><span>{G.dashboard}</span><Toggle label={G.dashboard} checked={g.dashboardOnSecondary} onchange={(v) => set((x) => (x.games.lol.dashboardOnSecondary = v))} /></div>
          <div class="row"><span>{G.openOnEnd}</span><Toggle label={G.openOnEnd} checked={g.openAppOnEnd} onchange={(v) => set((x) => (x.games.lol.openAppOnEnd = v))} /></div>
        </div>
      </section>
      <section class="group" aria-labelledby="g-events">
        <h2 id="g-events">{G.autoEvents}</h2>
        <p class="sub-lead">{g.captureMode === 'highlights' ? G.eachClip : g.captureMode === 'manual' ? G.markedManual : G.markedTimeline}</p>
        <div class="frame">
          <div class="evgrid">
            {#each SETTING_KINDS as k (k)}
              {@const m = meta(k)}
              <button class="evtoggle" class:on={g.events[k]} style="--c:{m.color}" onclick={() => set((x) => (x.games.lol.events[k] = !x.games.lol.events[k]))} aria-pressed={g.events[k]}>
                <Icon name={m.icon} size={17} /><span>{m.label}</span>{#if g.events[k]}<Icon name="check" size={15} />{/if}
              </button>
            {/each}
          </div>
          <div class="row">
            <span>{G.ultimateKey}<small>{G.ultimateKeyHint}</small>{#if g.events.ultimate}<small>{G.ultimateNote(g.hotkeys.ultimateKey)}</small>{/if}</span>
            <HotkeyInput single label={G.ultimateKeyAria} value={g.hotkeys.ultimateKey} onchange={(v) => set((x) => (x.games.lol.hotkeys.ultimateKey = v))} />
          </div>
          <details class="adv">
            <summary><Icon name="chevron-right" size={14} />{t.settings.video.advanced}</summary>
            <div class="timing-head"><span>{G.secondsBefore}</span><span></span><span>{G.secondsAfter}</span></div>
            {#each SETTING_KINDS as k (k)}
              {@const m = meta(k)}
              {@const tm = g.timing[k] ?? { before: 10, after: 5 }}
              <div class="timing" style="--c:{m.color}">
                <span class="tv num">{tm.before}{t.common.seconds}</span>
                <input type="range" class="rev" min="0" max="30" value={tm.before} aria-label={G.beforeAria(m.label)} oninput={(e) => set((x) => (x.games.lol.timing[k] = { ...tm, before: Number((e.currentTarget as HTMLInputElement).value) }))} />
                <span class="ticon" title={m.label}><Icon name={m.icon} size={16} /></span>
                <input type="range" min="0" max="30" value={tm.after} aria-label={G.afterAria(m.label)} oninput={(e) => set((x) => (x.games.lol.timing[k] = { ...tm, after: Number((e.currentTarget as HTMLInputElement).value) }))} />
                <span class="tv num">{tm.after}{t.common.seconds}</span>
              </div>
            {/each}
          </details>
        </div>
      </section>
      <section class="group" aria-labelledby="g-hotkeys">
        <h2 id="g-hotkeys">{G.hotkeys}</h2>
        <p class="sub-lead">{G.hotkeysLead}</p>
        <div class="frame">
          {@render bookmarkHotkeys()}
          <div class="row"><span>{G.toggleApp}</span><HotkeyInput label={G.toggleAppAria} value={g.hotkeys.toggleApp} onchange={(v) => set((x) => (x.games.lol.hotkeys.toggleApp = v))} /></div>
          <div class="row"><span>{G.toggleWebcam}</span><HotkeyInput label={G.toggleWebcamAria} value={g.hotkeys.toggleWebcam} onchange={(v) => set((x) => (x.games.lol.hotkeys.toggleWebcam = v))} /></div>
          <div class="row"><span>{G.toggleDashboard}</span><HotkeyInput label={G.toggleDashboardAria} value={g.hotkeys.toggleDashboard} onchange={(v) => set((x) => (x.games.lol.hotkeys.toggleDashboard = v))} /></div>
          <div class="row"><span>{G.dashboardLayout}</span><HotkeyInput label={G.dashboardLayout} value={g.hotkeys.dashboardLayout} onchange={(v) => set((x) => (x.games.lol.hotkeys.dashboardLayout = v))} /></div>
        </div>
      </section>
    {/if}
  </div>
</div></div>

<style>
  .setc {
    height: 100%;
    container: set / inline-size;
    font-size: var(--fs-body);
  }
  .settings {
    display: grid;
    grid-template-columns: 16em minmax(0, 1fr);
    height: 100%;
    min-height: 0;
  }
  .snav {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: calc(16px * var(--sp)) calc(10px * var(--sp));
    background: var(--panel);
    border-right: 1px solid var(--seam);
    overflow: auto;
  }
  .sgroup {
    font-family: var(--font-title);
    font-weight: 600;
    font-size: var(--fs-note);
    letter-spacing: 0.08em;
    text-transform: uppercase;
    color: var(--text-3);
    padding: calc(12px * var(--sp)) calc(10px * var(--sp)) calc(6px * var(--sp));
  }
  .snav button {
    display: flex;
    align-items: center;
    gap: calc(10px * var(--sp));
    padding: 0 calc(10px * var(--sp));
    border-radius: var(--r-md);
    color: var(--text-2);
    text-align: left;
    min-height: max(24px, calc(34px * var(--hk)));
  }
  .snav button:hover {
    background: var(--panel-2);
    color: var(--text);
  }
  .snav button.on {
    background: var(--panel-3);
    color: var(--text);
    box-shadow: inset 2px 0 0 var(--you);
  }
  .game-mark {
    display: inline-grid;
    place-items: center;
    flex: none;
    width: calc(18px * var(--hk));
    height: calc(18px * var(--hk));
    border-radius: 3px;
    background: var(--objective);
    color: var(--you-ink);
    font-family: var(--font-title);
    font-weight: 700;
    font-size: var(--fs-note);
  }
  .grow {
    flex: 1;
  }
  .ver {
    display: flex;
    justify-content: space-between;
    align-items: center;
    padding: calc(8px * var(--sp)) calc(10px * var(--sp)) 0;
    font-size: var(--fs-note);
    color: var(--text-3);
  }
  .link {
    color: var(--text-3);
    font-size: var(--fs-note);
  }
  .link:hover {
    color: var(--death);
  }
  .content {
    overflow: auto;
    padding: calc(28px * var(--sp)) calc(40px * var(--sp)) calc(64px * var(--sp));
  }
  .content > * {
    max-width: 760px;
  }
  .row.off > span:first-child {
    color: var(--text-3);
  }
  .ctl {
    width: min(calc(320px * var(--wk)), 100%);
    flex: none;
  }
  /* Hotkey fields line up with the selects (.ctl) in the same section. */
  .row :global(.hk) {
    width: min(calc(320px * var(--wk)), 100%);
    flex: none;
  }
  .ctl.wide {
    width: min(calc(420px * var(--wk)), 100%);
  }
  .field.id {
    width: min(calc(240px * var(--wk)), 100%);
  }
  .note {
    color: var(--text-3);
    font-size: var(--fs-label);
    margin-top: calc(10px * var(--sp));
  }
  .note.err {
    color: var(--death);
  }
  .modes > p:first-child {
    margin-bottom: calc(6px * var(--sp));
  }
  .cards4,
  .cards2 {
    display: grid;
    gap: calc(8px * var(--sp));
  }
  .modes > .cards2 + * {
    margin: calc(12px * var(--sp)) 0 calc(6px * var(--sp));
  }
  .cards4 {
    grid-template-columns: repeat(auto-fit, minmax(10.5em, 1fr));
  }
  .perm {
    display: flex;
    align-items: center;
    gap: calc(12px * var(--sp));
  }
  .perm-state {
    display: inline-flex;
    align-items: center;
    gap: calc(7px * var(--sp));
    color: var(--text-2);
    font-size: var(--fs-label);
  }
  .perm-state i {
    width: 8px;
    height: 8px;
    border-radius: 50%;
    background: var(--death);
  }
  .perm-state.ok i {
    background: var(--win);
  }
  .upd-line {
    position: relative;
    padding-left: max(18px, calc(18px * var(--sp)));
  }
  .upd-line i {
    position: absolute;
    left: 0;
    top: 6px;
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .cards2 {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .mcard {
    position: relative;
    display: grid;
    gap: 2px;
    align-content: start;
    padding: calc(12px * var(--sp)) calc(14px * var(--sp)) calc(12px * var(--sp)) 38px;
    min-height: calc(64px * var(--hk));
    border-radius: var(--r-lg);
    background: var(--panel-2);
    border: 1px solid var(--seam);
    text-align: left;
  }
  .mcard:hover {
    border-color: var(--seam-strong);
  }
  .mcard small {
    color: var(--text-3);
    font-size: var(--fs-note);
  }
  .mcard.on {
    border-color: var(--you);
  }
  .radio {
    position: absolute;
    left: 13px;
    top: 15px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    box-shadow: inset 0 0 0 2px var(--seam-strong);
  }
  .on .radio {
    box-shadow: inset 0 0 0 4px var(--you);
  }
  .callout {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(16px * var(--sp));
    margin: calc(8px * var(--sp)) max(12px, calc(16px * var(--sp)));
    background: var(--panel);
    border: 1px solid var(--seam);
    border-radius: var(--r-lg);
    color: var(--text-2);
    flex-wrap: wrap;
  }
  .callout .btns {
    display: flex;
    gap: calc(6px * var(--sp));
  }
  .usage {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 1px;
    background: var(--seam);
    border: 1px solid var(--seam);
    border-radius: var(--r-lg);
    overflow: hidden;
  }
  .usage > div {
    display: grid;
    gap: 2px;
    padding: calc(12px * var(--sp)) calc(16px * var(--sp));
    background: var(--panel);
  }
  .u-num {
    font-size: var(--fs-page);
    font-family: var(--font-display);
  }
  .u-lbl {
    font-size: var(--fs-note);
    color: var(--text-3);
  }
  .pair {
    display: flex;
    align-items: center;
    gap: calc(14px * var(--sp));
  }
  .ctl-sm {
    width: min(calc(160px * var(--wk)), 100%);
  }
  .unit input:disabled {
    opacity: 0.45;
  }
  .unit {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--sp));
    color: var(--text-3);
  }
  .unit input {
    width: min(calc(90px * var(--wk)), 100%);
  }
  .path-row {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--sp));
    min-height: calc(44px * var(--hk));
  }
  .path {
    flex: 1;
    color: var(--text-2);
  }
  .folder-info {
    display: flex;
    flex-wrap: wrap;
    gap: calc(4px * var(--sp)) calc(8px * var(--sp));
    margin: calc(-4px * var(--sp)) 0 calc(6px * var(--sp));
    padding: 0 calc(16px * var(--sp));
    color: var(--text-3);
    font-size: var(--fs-label);
  }
  .first {
    color: var(--text-2);
    font-weight: 600;
  }
  .evgrid {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: calc(6px * var(--sp));
  }
  .evtoggle {
    display: grid;
    grid-template-columns: calc(20px * var(--wk)) 1fr calc(16px * var(--wk));
    align-items: center;
    gap: calc(10px * var(--sp));
    padding: 0 calc(12px * var(--sp));
    border-radius: var(--r-md);
    background: var(--panel);
    border: 1px solid var(--seam);
    color: var(--text-3);
    text-align: left;
    min-height: max(24px, calc(40px * var(--hk)));
  }
  .evtoggle:hover {
    background: var(--panel-2);
  }
  .evtoggle.on {
    color: var(--text);
    border-color: color-mix(in oklab, var(--c) 55%, transparent);
  }
  .evtoggle > :global(svg:first-child) {
    color: var(--c);
  }
  .evtoggle:not(.on) > :global(svg:first-child) {
    opacity: 0.45;
  }
  .timing-head {
    display: grid;
    grid-template-columns: 1fr calc(40px * var(--wk)) 1fr;
    color: var(--text-3);
    font-size: var(--fs-note);
    margin: calc(6px * var(--sp)) 0;
  }
  .timing-head span:last-child {
    text-align: right;
  }
  .timing {
    display: grid;
    grid-template-columns: calc(34px * var(--wk)) 1fr calc(40px * var(--wk)) 1fr calc(34px * var(--wk));
    align-items: center;
    gap: calc(8px * var(--sp));
    height: max(24px, calc(34px * var(--hk)));
  }
  .tv {
    font-size: var(--fs-label);
    color: var(--text-2);
  }
  .tv:last-child {
    text-align: right;
  }
  .ticon {
    display: grid;
    place-items: center;
    height: calc(26px * var(--hk));
    border-radius: var(--r-sm);
    background: var(--panel-2);
    color: var(--c);
  }
  .timing input {
    appearance: none;
    background: transparent;
    height: 16px;
    cursor: pointer;
  }
  .timing input.rev {
    direction: rtl;
  }
  .timing input::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: var(--panel-3);
  }
  .timing input::-webkit-slider-thumb {
    appearance: none;
    width: 12px;
    height: 12px;
    margin-top: calc(-4px * var(--sp));
    border-radius: 2px;
    background: var(--c);
  }

  .content > * {
    max-width: 52em;
  }
  .callout > span {
    flex: 1 1 14em;
  }
  /* Narrow for the text size: the section list becomes a row of tabs on top. */
  @container set (max-width: 58em) {
    .settings {
      display: flex;
      flex-direction: column;
    }
    .snav {
      flex: none;
      flex-direction: row;
      padding: 8px 12px;
      overflow-x: auto;
      border-right: 0;
      border-bottom: 1px solid var(--seam);
    }
    .snav button {
      flex: none;
    }
    .sgroup,
    .snav .grow {
      display: none;
    }
    .ver {
      flex: none;
      gap: 12px;
      padding: 0 8px;
    }
    .content {
      flex: 1;
      min-height: 0;
      padding-inline: 20px;
    }
  }
  @container set (max-width: 40em) {
    .cards2,
    .evgrid {
      grid-template-columns: minmax(0, 1fr);
    }
    .ctl,
    .ctl.wide,
    .row :global(.hk) {
      width: 100%;
    }
    .usage {
      grid-template-columns: 1fr;
    }
    .path-row {
      flex-wrap: wrap;
    }
    .path {
      flex: 1 1 100%;
    }
  }
</style>
