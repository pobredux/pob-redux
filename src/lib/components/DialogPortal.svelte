<script lang="ts">
  import { getAllContexts, mount, unmount, untrack, type Snippet } from "svelte";
  import DialogRoot from "$lib/components/DialogRoot.svelte";
  import { dialogLayer } from "$lib/state/dialog-layer.svelte";

  let { children }: { children: Snippet } = $props();

  const context = getAllContexts();

  // Svelte removes a moved node's block by walking siblings, so the content is mounted into the layer instead.
  $effect(() => {
    const host = dialogLayer.host;
    if (!host) return;
    const root = mount(DialogRoot, { target: host, props: { children: untrack(() => children) }, context });
    return () => void unmount(root);
  });
</script>

{#if !dialogLayer.host}{@render children()}{/if}
