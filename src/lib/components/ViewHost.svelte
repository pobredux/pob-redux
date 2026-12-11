<script lang="ts">
  import TreeView from "$lib/views/TreeView.svelte";
  import OverviewView from "$lib/views/OverviewView.svelte";
  import SkillsView from "$lib/views/SkillsView.svelte";
  import ItemsView from "$lib/views/ItemsView.svelte";
  import CalcsView from "$lib/views/CalcsView.svelte";
  import ConfigView from "$lib/views/ConfigView.svelte";
  import NotesView from "$lib/views/NotesView.svelte";
  import PartyView from "$lib/views/PartyView.svelte";
  import ToolsView from "$lib/views/ToolsView.svelte";
  import CompareView from "$lib/views/CompareView.svelte";
  import GraphView from "$lib/views/GraphView.svelte";
  import ImportView from "$lib/views/ImportView.svelte";
  import type { AppPaths } from "$lib/engine.svelte";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { provideModuleScope } from "$lib/state/module-scope.svelte";
  import PluginData from "$lib/components/PluginData.svelte";
  import { plugins, viewShown } from "$lib/state/plugins.svelte";
  import { viewDef } from "$lib/view-registry";

  let { view, paths = null }: { view: ViewId; paths?: AppPaths | null } = $props();

  const plugin = $derived(viewDef(view)?.component ?? null);
  const owner = $derived(viewDef(view)?.plugin ?? null);

  $effect(() => {
    if (owner && viewShown(view)) void plugins.ensure(owner);
  });

  const scope = provideModuleScope();
</script>

<div class="module" {@attach scope.attach}>
  {#if view === "overview"}
    <OverviewView />
  {:else if view === "tree"}
    <TreeView />
  {:else if view === "skills"}
    <SkillsView />
  {:else if view === "items"}
    {#key build.info?.generation}
      <ItemsView />
    {/key}
  {:else if view === "calcs"}
    <CalcsView />
  {:else if view === "config"}
    <ConfigView />
  {:else if view === "notes"}
    <NotesView />
  {:else if view === "party"}
    <PartyView />
  {:else if view === "tools"}
    <ToolsView />
  {:else if view === "compare"}
    <CompareView />
  {:else if view === "graph"}
    <GraphView />
  {:else if plugin}
    {#if viewShown(view)}
      {#if owner && !plugins.ready(owner)}
        <PluginData id={owner} />
      {:else}
        {#await plugin() then mod}
          <mod.default />
        {:catch error}
          <p class="dim">{String(error)}</p>
        {/await}
      {/if}
    {/if}
  {:else}
    <ImportView {paths} />
  {/if}
</div>

<style>
  .module {
    display: contents;
  }
</style>
