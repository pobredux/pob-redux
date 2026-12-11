<script lang="ts">
  import PluginData from "$lib/components/PluginData.svelte";
  import { plugins, viewShown } from "$lib/state/plugins.svelte";
  import { viewDef } from "$lib/view-registry";

  let { view }: { view: string } = $props();

  const def = $derived(viewDef(view));

  $effect(() => {
    if (def?.plugin && viewShown(view)) void plugins.ensure(def.plugin);
  });
</script>

{#if def?.component && viewShown(view)}
  {#if def.plugin && !plugins.ready(def.plugin)}
    <PluginData id={def.plugin} />
  {:else}
    {#await def.component() then mod}
      <mod.default />
    {:catch error}
      <p class="dim">{String(error)}</p>
    {/await}
  {/if}
{/if}
