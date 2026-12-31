<script lang="ts">
  // Ways to make room, one row each; a row that would do nothing is left out. The dialog stays
  // open after an action so the figures can be seen to change.
  import ConfirmDialog from './ConfirmDialog.svelte';
  import Toasts from './Toasts.svelte';
  import { api } from '../lib/api';
  import { bytes } from '../lib/format.svelte';
  import { t } from '../lib/i18n.svelte';
  import { addFolder, app, errorText, go, toast, ui, updateSettings } from '../lib/state.svelte';

  const s = $derived(app.settings!);
  const disk = $derived(app.disk);
  const many = $derived((disk?.folders.length ?? 0) > 1);
  const free = $derived(disk ? (many ? disk.freeAll : disk.free) : null);
  const deleted = $derived(app.library.recordings.filter((r) => r.deletedAt));
  const hasMatches = $derived(app.library.recordings.some((r) => !r.deletedAt));

  let dialog = $state<HTMLDialogElement>();
  let emptyAsk = $state<ConfirmDialog>();
  let deleteAsk = $state<ConfirmDialog>();
  $effect(() => {
    dialog?.showModal();
  });

  /** A settings change from this dialog, with the way back. */
  function change<T>(read: () => T, write: (v: T) => void, next: T, done: string) {
    const before = read();
    write(next);
    toast(done, 'ok', { label: t.common.undo, run: () => write(before) });
  }

  const quality = () => ({ fps: s.video.fps, bitrateKbps: s.video.bitrateKbps });
  const setQuality = (v: { fps: number; bitrateKbps: number }) => updateSettings((x) => Object.assign(x.video, v));

  async function empty() {
    try {
      await api.emptyRecentlyDeleted();
      toast(t.library.emptied, 'ok');
    } catch (e) {
      toast(errorText(e), 'error');
    }
  }

  function choose() {
    ui.makeRoom = false;
    ui.chooseOld = true;
    go({ name: 'library', tab: 'sessions' });
  }
</script>

{#snippet row(title: string, text: string, button: string, run: () => void)}
  <li>
    <div><b>{title}</b><span>{text}</span></div>
    <button class="btn sm" onclick={run}>{button}</button>
  </li>
{/snippet}

{#if disk}
  {@const Sp = t.space}
  <dialog bind:this={dialog} aria-labelledby="make-room" onclose={(e) => e.target === dialog && (ui.makeRoom = false)}>
    <h2 id="make-room">{many ? Sp.makeRoom : Sp.dialogTitle(disk.drive)}</h2>
    <p>{free === null ? t.folders.unknown : Sp.freeLine(bytes(free), disk.matchesLeft === null ? '' : Sp.room(disk.matchesLeft))}</p>
    <ul>
      {@render row(t.folders.anotherTitle, t.folders.anotherText, t.folders.add, addFolder)}
      {#if deleted.length}
        {@render row(Sp.emptyTitle, Sp.emptyText(bytes(deleted.reduce((a, r) => a + r.size, 0))), Sp.empty, () => emptyAsk?.open())}
      {/if}
      {#if hasMatches}
        {@render row(Sp.oldTitle, Sp.oldText, Sp.choose, choose)}
      {/if}
      {#if s.video.fps > 30}
        {@render row(Sp.smallerTitle, disk.smaller.estimate < disk.estimate ? Sp.smallerText(bytes(disk.smaller.estimate), bytes(disk.estimate)) : Sp.smallerOnly, Sp.switch, () =>
          change(quality, setQuality, { fps: 30, bitrateKbps: disk.smaller.bitrateKbps }, Sp.smallerOn))}
      {/if}
      {#if s.games.lol.captureMode === 'match' || s.games.lol.captureMode === 'session'}
        {@render row(Sp.highlightsTitle, Sp.highlightsText, Sp.switch, () =>
          change(() => s.games.lol.captureMode, (v) => updateSettings((x) => (x.games.lol.captureMode = v)), 'highlights', Sp.highlightsOn))}
      {/if}
      {#if s.storage.whenLow !== 'deleteOldest'}
        {@render row(Sp.autoTitle, Sp.autoText, Sp.turnOn, () => deleteAsk?.open())}
      {/if}
    </ul>
    <div class="btns"><button class="btn ghost sm" onclick={() => dialog?.close()}>{t.common.close}</button></div>

    <ConfirmDialog bind:this={emptyAsk} title={t.library.purgeAllAsk(deleted.length)} body={t.library.purgeBody} cancel={t.common.cancel} confirm={t.library.deleteAllForever} danger onconfirm={empty} />
    <ConfirmDialog bind:this={deleteAsk} title={Sp.askTitle} body={Sp.askBody} cancel={t.common.cancel} confirm={Sp.askConfirm} danger
      onconfirm={() => change(() => s.storage.whenLow, (v) => updateSettings((x) => (x.storage.whenLow = v)), 'deleteOldest', Sp.autoOn)} />
    <!-- Over a modal dialog only its own content can be clicked, so "Undo" is offered in here. -->
    <Toasts />
  </dialog>
{/if}

<style>
  dialog {
    width: min(560px, calc(100vw - 32px));
    max-height: calc(100vh - 32px);
    padding: calc(20px * var(--sp)) calc(22px * var(--sp)) calc(18px * var(--sp));
    background: var(--panel);
    color: var(--text);
    border: 1px solid var(--seam-strong);
    border-radius: var(--r-lg);
    box-shadow: var(--shadow-pop);
    outline: none;
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  h2 {
    margin: 0 0 calc(6px * var(--sp));
    font-family: var(--font-title);
    font-weight: 600;
    font-size: var(--fs-title);
  }
  p {
    margin: 0 0 calc(8px * var(--sp));
    font-size: var(--fs-label);
    color: var(--text-2);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
    display: flex;
    align-items: center;
    gap: calc(12px * var(--sp));
    padding: calc(10px * var(--sp)) 0;
    border-top: 1px solid var(--seam);
  }
  li div {
    flex: 1;
    min-width: 0;
    display: grid;
    gap: 2px;
  }
  li b {
    font-weight: 600;
    font-size: var(--fs-body);
  }
  li span {
    font-size: var(--fs-label);
    line-height: 1.4;
    color: var(--text-2);
  }
  .btns {
    display: flex;
    justify-content: flex-end;
    margin-top: calc(12px * var(--sp));
  }
</style>
