<script lang="ts">
  import ItemRegexDialog from "./ItemRegexDialog.svelte";
  import { regexes } from "$lib/state/regex.svelte";
</script>

{#if regexes.dialog}
  {#key regexes.dialog}
    <ItemRegexDialog slot={regexes.dialog.slot} slotTitle={regexes.dialog.slotTitle} itemId={regexes.dialog.itemId} onclose={() => (regexes.dialog = null)} />
  {/key}
{/if}
