<script lang="ts">
  import { untrack, type Snippet } from 'svelte';
  let {
    open = $bindable(false),
    anchor,
    children,
    align = 'right',
    placement = 'below',
    width = 280,
  }: { open?: boolean; anchor: Snippet<[() => void]>; children: Snippet<[() => void]>; align?: 'left' | 'right'; placement?: 'below' | 'above'; width?: number } = $props();

  let root: HTMLDivElement;
  const toggle = () => (open = !open);
  const close = () => (open = false);

  // Never taller than the room left in the window: past that the panel scrolls, so its last
  // controls stay reachable in the smallest window.
  let room = $state(9999);
  function measure() {
    if (!root) return;
    const r = root.getBoundingClientRect();
    room = Math.max(160, Math.floor(placement === 'above' ? r.top - scrollTop() - 16 : window.innerHeight - r.bottom - 16));
  }
  /** Top of the scrolling area the panel opens in: above it there is nothing to scroll to. */
  function scrollTop() {
    for (let p = root.parentElement; p; p = p.parentElement)
      if (/auto|scroll/.test(getComputedStyle(p).overflowY)) return Math.max(0, p.getBoundingClientRect().top);
    return 0;
  }
  $effect(() => {
    if (open) measure();
  });

  // A wider panel (larger text) stays inside the main area.
  let pop = $state<HTMLDivElement>();
  let shift = $state(0);
  $effect(() => {
    if (!open || !pop) return void (shift = 0);
    const r = pop.getBoundingClientRect();
    const main = root.closest('.main')?.getBoundingClientRect();
    const lo = (main?.left ?? 0) + 8;
    const hi = (main?.right ?? window.innerWidth) - 8;
    const applied = untrack(() => shift);
    const left = r.left - applied;
    shift = left < lo ? lo - left : left + r.width > hi ? hi - left - r.width : 0;
  });

  function onWindowDown(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }
  function onKey(e: KeyboardEvent) {
    if (open && e.key === 'Escape') {
      e.stopPropagation();
      open = false;
    }
  }
</script>

<svelte:window onpointerdown={onWindowDown} onkeydown={onKey} onresize={measure} />

<div class="pop-root" bind:this={root}>
  {@render anchor(toggle)}
  {#if open}
    <div bind:this={pop} class="pop {align} {placement}" style="width:min(calc({width}px * var(--wk)), calc(100vw - 76px));max-height:{room}px;translate:{shift}px 0" role="dialog">
      {@render children(close)}
    </div>
  {/if}
</div>

<style>
  .pop-root {
    position: relative;
    display: inline-flex;
  }
  .pop {
    position: absolute;
    z-index: 50;
    background: var(--panel);
    border: 1px solid var(--seam-strong);
    border-radius: var(--r-lg);
    box-shadow: var(--shadow-pop);
    padding: 12px;
    overflow-y: auto;
    animation: pop-in 160ms var(--ease-out);
  }
  .pop > :global(.pop-foot) {
    display: grid;
    gap: calc(8px * var(--sp));
    padding-top: calc(8px * var(--sp));
  }
  /* A panel with a fixed foot: the body above it scrolls and the foot stays put. In a window
     under 540 px high there is no room for that, so the whole panel scrolls as one. */
  @media (min-height: 540px) {
    .pop:has(> :global(.pop-foot)) {
      display: flex;
      flex-direction: column;
    }
    .pop > :global(.pop-scroll) {
      min-height: 0;
      overflow-y: auto;
      /* Rows keep their height and scroll; they are never squeezed to fit. */
      grid-auto-rows: max-content;
      margin: -12px -12px 0;
      padding: 12px 12px 2px;
    }
    .pop > :global(.pop-foot) {
      flex: none;
      margin: 0 -12px;
      padding-inline: 12px;
      border-top: 1px solid var(--seam);
    }
  }
  .below {
    top: calc(100% + 8px);
  }
  .above {
    bottom: calc(100% + 8px);
  }
  .right {
    right: 0;
  }
  .left {
    left: 0;
  }
  @keyframes pop-in {
    from {
      opacity: 0;
      transform: translateY(-4px);
    }
  }
</style>
