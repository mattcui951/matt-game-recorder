<script lang="ts">
  import Icon from './Icon.svelte';
  import Popover from './Popover.svelte';
  import { api } from '../lib/api';
  import { BUNDLED_FONTS, FACES, fontName, SUGGESTED_FONTS } from '../lib/appearance';
  import { t } from '../lib/i18n.svelte';

  // Pick any installed font; each name is shown in its own face. Empty value = automatic.
  let { value, fallback, label, onchange }: { value: string; fallback: string; label: string; onchange: (v: string) => void } = $props();

  let open = $state(false);
  let query = $state('');
  let fonts = $state<string[]>([]);
  let loading = $state(false);

  async function load() {
    if (fonts.length || loading) return;
    loading = true;
    try {
      fonts = [...new Set([...BUNDLED_FONTS, ...(await api.systemFonts())])].sort((a, b) => a.localeCompare(b));
    } catch {
      fonts = [...BUNDLED_FONTS];
    } finally {
      loading = false;
    }
  }
  $effect(() => {
    if (open) {
      load();
      query = '';
    }
  });

  const shown = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return q ? fonts.filter((f) => f.toLowerCase().includes(q)) : fonts;
  });
  const current = $derived(value || fallback);
  const face = (f: string) => `font-family: "${(FACES[f] ?? f).replace(/"/g, '')}", system-ui`;

  function pick(v: string, close: () => void) {
    onchange(v);
    close();
  }
  function focusOnMount(el: HTMLInputElement) {
    el.focus();
  }
</script>

{#snippet option(f: string, name: string, close: () => void)}
  <button class="opt" class:on={value === f} role="option" aria-selected={value === f} onclick={() => pick(f, close)}>
    <span style={face(f)}>{name}</span>
    {#if BUNDLED_FONTS.includes(f)}<span class="tag">{t.fonts.builtIn}</span>{/if}
  </button>
{/snippet}

<Popover bind:open width={300} align="right">
  {#snippet anchor(toggle)}
    <button class="trigger" onclick={toggle} aria-label="{label}: {fontName(current)}" aria-expanded={open}>
      <span class="name" style={face(current)}>{fontName(current)}</span>
      {#if !value}<span class="tag">{t.fonts.automatic}</span>{/if}
      <Icon name="chevron-down" size={14} />
    </button>
  {/snippet}
  {#snippet children(close)}
    <div class="fp">
      <div class="search">
        <Icon name="search" size={14} />
        <input class="field" placeholder={t.fonts.search(fonts.length || '')} bind:value={query} aria-label={t.fonts.searchAria} use:focusOnMount />
      </div>
      <div class="list" role="listbox" aria-label={label}>
        {#if !query}
          <button class="opt" class:on={!value} role="option" aria-selected={!value} onclick={() => pick('', close)}>
            <span style={face(fallback)}>{fontName(fallback)}</span><span class="tag">{t.fonts.automatic}</span>
          </button>
          <span class="grp">{t.fonts.suggested}</span>
          {#each SUGGESTED_FONTS.filter((f) => f !== fallback && fonts.includes(f)) as f (f)}
            {@render option(f, fontName(f), close)}
          {/each}
          <span class="grp">{t.fonts.all}</span>
        {/if}
        {#each shown as f (f)}
          {@render option(f, f, close)}
        {:else}
          <p class="empty">{loading ? t.fonts.loading : t.fonts.none}</p>
        {/each}
      </div>
    </div>
  {/snippet}
</Popover>

<style>
  .trigger {
    display: flex;
    align-items: center;
    gap: calc(8px * var(--sp));
    width: min(20em, 78vw);
    height: max(24px, calc(34px * var(--hk)));
    padding: 0 calc(10px * var(--sp));
    background: var(--panel-2);
    border-radius: var(--r-md);
    box-shadow: inset 0 0 0 1px var(--seam);
    color: var(--text);
    text-align: left;
  }
  .trigger:hover {
    box-shadow: inset 0 0 0 1px var(--seam-strong);
  }
  .name {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-body);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .tag {
    flex: none;
    font-size: var(--fs-tag);
    color: var(--text-3);
  }
  .fp {
    display: grid;
    gap: calc(8px * var(--sp));
  }
  .search {
    position: relative;
    color: var(--text-3);
  }
  .search :global(svg) {
    position: absolute;
    left: 10px;
    top: 50%;
    translate: 0 -50%;
  }
  .search input {
    width: 100%;
    padding-left: max(30px, calc(30px * var(--sp)));
  }
  .list {
    max-height: 300px;
    overflow: auto;
    display: grid;
    gap: 1px;
    margin: 0 calc(-4px * var(--sp));
  }
  .opt {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: calc(10px * var(--sp));
    min-height: calc(32px * var(--hk));
    padding: calc(4px * var(--sp)) calc(8px * var(--sp));
    border-radius: var(--r-sm);
    color: var(--text);
    font-size: var(--fs-title);
    text-align: left;
  }
  .opt span:first-child {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .opt:hover {
    background: var(--panel-2);
  }
  .opt.on {
    background: var(--panel-3);
    color: var(--you);
  }
  .grp {
    padding: calc(8px * var(--sp)) calc(8px * var(--sp)) 2px;
    font-size: var(--fs-note);
    color: var(--text-3);
  }
  .empty {
    margin: calc(8px * var(--sp));
    color: var(--text-3);
    font-size: var(--fs-label);
  }
</style>
