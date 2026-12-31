<script lang="ts" generics="T extends string | number">
  import { tick } from 'svelte';
  import Icon from './Icon.svelte';
  let {
    value,
    options,
    onchange,
    label,
    disabled = false,
  }: { value: T; options: { value: T; label: string; disabled?: boolean }[]; onchange: (v: T) => void; label: string; disabled?: boolean } = $props();

  // Once a list has been used, the `selected` attributes no longer move it.
  let select: HTMLSelectElement;
  $effect(() => {
    options;
    select.value = String(value);
  });
</script>

<div class="select" class:disabled>
  <select
    bind:this={select}
    aria-label={label}
    {disabled}
    onchange={(e) => {
      const el = e.currentTarget as HTMLSelectElement;
      const opt = options.find((o) => String(o.value) === el.value);
      if (!opt) return;
      onchange(opt.value);
      // The list shows the value in use, also when the choice was only asked about.
      tick().then(() => (el.value = String(value)));
    }}
  >
    {#each options as o (o.value)}
      <option value={String(o.value)} selected={o.value === value} disabled={o.disabled}>{o.label}</option>
    {/each}
  </select>
  <span class="chev"><Icon name="chevron-down" size={14} /></span>
</div>

<style>
  .select {
    position: relative;
    min-width: 0;
  }
  .select.disabled {
    opacity: 0.45;
  }
  select {
    appearance: none;
    width: 100%;
    height: max(24px, calc(32px * var(--hk)));
    padding: 0 calc(32px * var(--sp)) 0 calc(10px * var(--sp));
    border-radius: var(--r-md);
    background: var(--bg-sunk);
    border: 1px solid var(--seam);
    outline: none;
    cursor: pointer;
    text-overflow: ellipsis;
  }
  select:focus-visible {
    border-color: var(--you);
  }
  option {
    background: var(--panel);
  }
  .chev {
    position: absolute;
    right: 10px;
    top: 50%;
    translate: 0 -50%;
    display: grid;
    color: var(--text-3);
    pointer-events: none;
  }
</style>
