<script lang="ts">
  interface Props {
    value: number;
    min: number;
    max: number;
    marks: number[];
    label: string;
  }
  let { value = $bindable(), min, max, marks, label }: Props = $props();
  const at = (v: number) => (max > min ? (v - min) / (max - min) : 0);
</script>

<div class="slider" style:--fill={at(value)}>
  <div class="track"><div class="fill"></div></div>
  {#each marks as v (v)}<span class="mark" style:--at={at(v)}></span>{/each}
  <input type="range" {min} {max} bind:value aria-label={label} />
</div>

<style>
  .slider {
    --thumb: 16px;
    position: relative;
    flex: 1 1 0;
    min-width: 80px;
    height: 24px;
  }
  .track {
    position: absolute;
    left: calc(var(--thumb) / 2);
    right: calc(var(--thumb) / 2);
    top: 10px;
    height: 4px;
    border-radius: 2px;
    background: var(--line-2);
    overflow: hidden;
  }
  .fill {
    width: calc(var(--fill) * 100%);
    height: 100%;
    background: var(--fg-1);
  }
  .mark {
    position: absolute;
    top: 5px;
    left: calc(var(--thumb) / 2 + (100% - var(--thumb)) * var(--at));
    width: 2px;
    height: 14px;
    margin-left: -1px;
    border-radius: 1px;
    background: var(--bad);
  }
  input {
    appearance: none;
    position: relative;
    display: block;
    width: 100%;
    height: 100%;
    margin: 0;
    background: transparent;
  }
  input::-webkit-slider-runnable-track {
    height: 24px;
    background: transparent;
  }
  input::-webkit-slider-thumb {
    appearance: none;
    width: var(--thumb);
    height: var(--thumb);
    margin-top: 4px;
    border-radius: 50%;
    background: var(--fg-0);
    box-shadow: 0 0 0 2px var(--bg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  input:focus-visible {
    outline: none;
  }
  input:focus-visible::-webkit-slider-thumb {
    box-shadow:
      0 0 0 2px var(--bg-1),
      0 0 0 4px var(--focus);
  }
</style>
