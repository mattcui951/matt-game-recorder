<script lang="ts">
  import { openUrl } from '@tauri-apps/plugin-opener';
  import Icon from './Icon.svelte';
  import { t } from '../lib/i18n.svelte';
  import { app, installUpdate, releaseUrl, updateBlocked } from '../lib/state.svelte';

  // A new version: offered here until "Later" (for that version, this run), never forced.
  const u = $derived(app.update);
  const working = $derived(u.phase === 'downloading' || u.phase === 'installing');
  const show = $derived(Boolean(u.version) && (working || (u.phase === 'available' && app.updateDismissed !== u.version)));
  const pct = $derived(u.progress == null ? null : Math.round(u.progress * 100));
</script>

{#if show && u.version}
  <div class="banner" role="status">
    <span class="mark"><Icon name="download" size={16} /></span>
    <div class="text">
      {#if u.phase === 'downloading'}
        <b>{pct == null ? t.update.downloadingNoPct(u.version) : t.update.downloading(u.version, pct)}</b>
        {#if app.platform !== 'macos'}<span>{t.update.adminNote}</span>{/if}
      {:else if u.phase === 'installing'}
        <b>{t.update.installing(u.version)}</b>
        {#if app.platform !== 'macos'}<span>{t.update.adminNote}</span>{/if}
      {:else}
        <b>{t.update.available(u.version)}</b>
        <span>{updateBlocked() ? t.update.afterGame : t.update.current(app.version)}</span>
      {/if}
    </div>
    {#if !working}
      <div class="actions">
        <button class="btn sm ghost" onclick={() => openUrl(releaseUrl(u.version!))}>{t.update.whatsNew}</button>
        <button class="btn sm ghost" onclick={() => (app.updateDismissed = u.version)}>{t.update.later}</button>
        <button class="btn sm primary" disabled={updateBlocked()} onclick={installUpdate}>{t.update.now}</button>
      </div>
    {/if}
    {#if u.phase === 'downloading'}
      <div class="bar" class:indeterminate={pct == null}><i style:width={pct == null ? null : `${pct}%`}></i></div>
    {/if}
  </div>
{/if}

<style>
  .banner {
    position: relative;
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(12px * var(--sp));
    padding: calc(9px * var(--sp)) calc(16px * var(--sp)) calc(9px * var(--sp)) calc(14px * var(--sp));
    background: color-mix(in oklab, var(--you) 12%, var(--bg-sunk));
    border-bottom: 1px solid color-mix(in oklab, var(--you) 35%, var(--seam));
    overflow: hidden;
  }
  .mark {
    flex: none;
    display: grid;
    place-items: center;
    width: max(24px, calc(30px * var(--hk)));
    height: max(24px, calc(30px * var(--hk)));
    border-radius: 50%;
    color: var(--you);
    background: color-mix(in oklab, var(--you) 18%, transparent);
  }
  .text {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 1px;
  }
  .text b {
    font-weight: 600;
    font-size: var(--fs-body);
  }
  .text span {
    color: var(--text-2);
    font-size: var(--fs-label);
  }
  .actions {
    flex: none;
    display: flex;
    gap: calc(6px * var(--sp));
  }
  .bar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    height: 3px;
    background: color-mix(in oklab, var(--you) 20%, transparent);
  }
  .bar i {
    display: block;
    height: 100%;
    background: var(--you);
    transition: width 200ms linear;
  }
  .bar.indeterminate i {
    width: 30%;
    animation: slide 1.2s ease-in-out infinite;
  }
  @keyframes slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(340%);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .bar.indeterminate i {
      animation: none;
      width: 100%;
      opacity: 0.5;
    }
  }
</style>
