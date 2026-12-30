<script lang="ts">
  let {
    value,
    min = 0,
    max = 100,
    step = 1,
    onchange,
    label,
    suffix = '',
    disabled = false,
    onRelease = false,
  }: { value: number; min?: number; max?: number; step?: number; onchange: (v: number) => void; label: string; suffix?: string; disabled?: boolean; onRelease?: boolean } = $props();
  // `onRelease`, for a setting that moves the slider itself: a drag only moves the knob and the
  // number, and applies when let go (the change event; keys and track clicks send it at once).
  // `shown` follows the pointer until then, and a new `value` from outside replaces it.
  let shown = $derived(value);
  const pct = $derived(((shown - min) / (max - min)) * 100);
  const read = (e: Event) => Number((e.currentTarget as HTMLInputElement).value);
</script>

<div class="slider" class:disabled>
  <input type="range" aria-label={label} {min} {max} {step} value={shown} {disabled} style="--p:{pct}%" oninput={(e) => (onRelease ? (shown = read(e)) : onchange(read(e)))} onchange={(e) => onRelease && onchange(read(e))} />
  <span class="num val">{shown}{suffix}</span>
</div>

<style>
  .slider {
    display: flex;
    align-items: center;
    gap: calc(12px * var(--sp));
    min-width: 0;
  }
  .slider.disabled {
    opacity: 0.45;
  }
  input {
    flex: 1;
    appearance: none;
    height: calc(18px * var(--hk));
    background: transparent;
    cursor: pointer;
    min-width: 0;
  }
  input::-webkit-slider-runnable-track {
    height: 4px;
    border-radius: 2px;
    background: linear-gradient(to right, var(--you) var(--p), var(--panel-3) var(--p));
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: 14px;
    height: 14px;
    margin-top: calc(-5px * var(--sp));
    border-radius: 50%;
    background: var(--text);
    box-shadow: 0 1px 3px rgb(0 0 0 / 0.5);
  }
  .val {
    min-width: calc(44px * var(--wk));
    text-align: right;
    color: var(--text-2);
    font-size: var(--fs-label);
  }
</style>
