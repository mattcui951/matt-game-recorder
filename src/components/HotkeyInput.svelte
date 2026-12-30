<script lang="ts">
  import { t } from '../lib/i18n.svelte';
  import { app } from '../lib/state.svelte';

  let { value, onchange, label, single = false }: { value: string; onchange: (v: string) => void; label: string; single?: boolean } = $props();
  let listening = $state(false);

  const KEYMAP: Record<string, string> = { ' ': 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right' };
  const SHIFTED_SYMBOL = /^[~!@#$%^&*()_+{}|:"<>?]$/;

  function onKey(e: KeyboardEvent) {
    if (!listening) return;
    e.preventDefault();
    e.stopPropagation();
    if (e.key === 'Escape') {
      listening = false;
      return;
    }
    if ((e.key === 'Backspace' || e.key === 'Delete') && !single) {
      onchange('');
      listening = false;
      return;
    }
    if (['Control', 'Shift', 'Alt', 'Meta'].includes(e.key)) return;
    let key = KEYMAP[e.key] ?? (e.key.length === 1 ? e.key.toUpperCase() : e.key);
    // The native parser uses the base key and treats '+' as a separator.
    if (e.code && (key === '+' || (e.shiftKey && SHIFTED_SYMBOL.test(key)))) {
      key = e.code.replace(/^Digit(?=\d$)/, '');
    }
    if (single) {
      const f = Number(key.match(/^F(\d+)$/)?.[1]);
      if (!/^[A-Z0-9]$/.test(key) && !(f >= 1 && f <= (app.platform === 'macos' ? 20 : 24))) return;
      onchange(key);
    } else {
      const meta = app.platform === 'macos' ? 'Cmd' : 'Super';
      const mods = [e.ctrlKey && 'Ctrl', e.altKey && 'Alt', e.shiftKey && 'Shift', e.metaKey && meta].filter(Boolean);
      onchange([...mods, key].join('+'));
    }
    listening = false;
  }
</script>

<button class="hk" class:listening aria-label={label} onclick={() => (listening = !listening)} onkeydown={onKey} onblur={() => (listening = false)}>
  {#if listening}
    <span class="hint">{single ? t.hotkey.press : t.hotkey.pressClear}</span>
  {:else if value}
    <span class="num">{value}</span>
  {:else}
    <span class="hint">{t.hotkey.notSet}</span>
  {/if}
</button>

<style>
  .hk {
    height: max(24px, calc(32px * var(--hk)));
    min-width: calc(140px * var(--wk));
    padding: 0 calc(12px * var(--sp));
    border-radius: var(--r-md);
    background: var(--bg-sunk);
    border: 1px solid var(--seam);
    text-align: left;
    color: var(--text);
    font-size: var(--fs-body);
  }
  .hk.listening {
    border-color: var(--you);
  }
  .hint {
    color: var(--text-3);
  }
</style>
