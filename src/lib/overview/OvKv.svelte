<script lang="ts">
  import OvPin from "./OvPin.svelte";
  import { overviewUi } from "./ui.svelte";

  let { stat, label, value, title = label }: { stat: string; label: string; value: string; title?: string } = $props();

  const ui = overviewUi();
</script>

<div class="kr" {...ui.bd(stat, title)}><span class="k">{label}</span><span class="v num">{value}<OvPin {stat} side /></span></div>

<style>
  .kr {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }
  .k {
    color: var(--fg-2);
  }
  .v {
    position: relative;
    color: var(--fg-0);
    text-align: right;
  }
  [data-bd] {
    position: relative;
    border-radius: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  [data-bd]:hover {
    background: var(--bg-hover);
  }
</style>
