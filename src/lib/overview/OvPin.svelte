<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";
  import { overviewUi } from "./ui.svelte";

  let { stat, side = false }: { stat: string | null; side?: boolean } = $props();

  const ui = overviewUi();
</script>

{#if ui.pinned(stat)}<span class={["pinmark", { side }]} title={m.sidebar_breakdown_pinned()}><Icon name="push-pin" size={10} /></span>{/if}

<style>
  .pinmark {
    position: absolute;
    top: -6px;
    right: -9px;
    display: grid;
    place-items: center;
    color: var(--focus);
  }
  .pinmark.side {
    top: 50%;
    right: -11px;
    transform: translateY(-50%);
  }
</style>
