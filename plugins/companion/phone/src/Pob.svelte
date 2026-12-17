<script lang="ts">
  import { parsePobText } from "$lib/pobtext";

  let { text }: { text: string | null | undefined } = $props();
</script>

{#each parsePobText(text) as sp, i (i)}<span style:color={sp.color}>{sp.text}</span>{/each}
