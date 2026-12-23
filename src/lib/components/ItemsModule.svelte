<script lang="ts">
  import { onMount } from "svelte";
  import type { ItemSection } from "$lib/layout";
  import { itemCards } from "$lib/state/item-cards.svelte";
  import { moduleScope } from "$lib/state/module-scope.svelte";

  let { section }: { section: ItemSection } = $props();

  const scope = moduleScope();
  onMount(() => itemCards.place(section, scope));
</script>

{@render itemCards.body?.(section)}
