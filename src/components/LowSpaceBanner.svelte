<script lang="ts">
  import Icon from './Icon.svelte';
  import { t } from '../lib/i18n.svelte';
  import { app, ui } from '../lib/state.svelte';

  // Room for only a few matches: said on every page. Closed, it stays away until that gets worse.
  const disk = $derived(app.disk);
  const show = $derived(disk !== null && disk.level !== 'ok' && disk.level !== 'unknown' && disk.matchesLeft !== null && app.spaceDismissed !== 'critical' && app.spaceDismissed !== disk.level);
</script>

{#if show && disk && disk.level !== 'ok' && disk.level !== 'unknown'}
  <div class="banner" role="status">
    <span class="mark"><Icon name="disk" size={16} /></span>
    <b class="text">{disk.folders.length > 1 ? t.folders.room(disk.matchesLeft!) : t.space.roomOn(disk.matchesLeft!, disk.drive)}</b>
    <button class="btn sm primary" onclick={() => (ui.makeRoom = true)}>{t.space.makeRoom}</button>
    <button class="btn sm ghost" aria-label={t.common.close} title={t.common.close} onclick={() => (app.spaceDismissed = disk.level as 'low' | 'critical')}><Icon name="close" size={14} /></button>
  </div>
{/if}

<style>
  .banner {
    flex: none;
    display: flex;
    align-items: center;
    gap: calc(12px * var(--sp));
    padding: calc(9px * var(--sp)) calc(16px * var(--sp)) calc(9px * var(--sp)) calc(14px * var(--sp));
    background: color-mix(in oklab, var(--warn) 12%, var(--bg-sunk));
    border-bottom: 1px solid color-mix(in oklab, var(--warn) 35%, var(--seam));
  }
  .mark {
    flex: none;
    display: grid;
    place-items: center;
    width: max(24px, calc(30px * var(--hk)));
    height: max(24px, calc(30px * var(--hk)));
    border-radius: 50%;
    color: var(--warn);
    background: color-mix(in oklab, var(--warn) 18%, transparent);
  }
  .text {
    flex: 1;
    min-width: 0;
    font-weight: 600;
    font-size: var(--fs-body);
  }
</style>
