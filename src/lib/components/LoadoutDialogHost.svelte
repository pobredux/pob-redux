<script lang="ts">
  import LoadoutManager from "./LoadoutManager.svelte";
  import { build } from "$lib/state/build.svelte";
  import { loadouts } from "$lib/state/loadouts.svelte";
</script>

{#if loadouts.dialog && build.loaded}<LoadoutManager bind:tab={loadouts.dialog} onclose={() => (loadouts.dialog = null)} />{/if}
