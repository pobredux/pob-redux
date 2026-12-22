<script lang="ts">
  import ViewHost from "$lib/components/ViewHost.svelte";
  import OverviewModule from "$lib/overview/OverviewModule.svelte";
  import CalcsModule from "$lib/calcs/CalcsModule.svelte";
  import ConfigModule from "$lib/config/ConfigModule.svelte";
  import SidebarModule from "$lib/sidebar/SidebarModule.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import OptimiseView from "$lib/views/OptimiseView.svelte";
  import ItemsModule from "$lib/components/ItemsModule.svelte";
  import RegexTool from "$lib/tools/RegexTool.svelte";
  import type { OptimiseTab } from "$lib/state/optimise.svelte";
  import { isModule, parseId, SIDEBAR_PANEL, type ItemSection, type ModuleId, type PageView } from "$lib/layout";
  import { moduleRegistry } from "$lib/modules.svelte";
  import { provideModuleScope } from "$lib/state/module-scope.svelte";
  import { m } from "$lib/paraglide/messages";

  let { id }: { id: ModuleId } = $props();

  const parsed = $derived(parseId(id));
  const known = $derived(isModule(id) && (parsed.owner === "view" || id === SIDEBAR_PANEL || !moduleRegistry.ready(parsed.owner) || moduleRegistry.list(parsed.owner).some((e) => e.id === id)));
  const scope = provideModuleScope();
</script>

{#if parsed.owner === "view"}
  <ViewHost view={parsed.section as PageView} />
{:else}
  <div class="module" {@attach scope.attach}>
    {#if !known}
      <p class="missing">{m.layout_module_missing()}</p>
    {:else if parsed.owner === "overview"}
      {#key id}<OverviewModule section={parsed.section} />{/key}
    {:else if parsed.owner === "calcs"}
      {#key id}<CalcsModule section={parsed.section} />{/key}
    {:else if parsed.owner === "config"}
      {#key id}<ConfigModule section={parsed.section} />{/key}
    {:else if parsed.owner === "items"}
      {#key id}<ItemsModule section={parsed.section as ItemSection} />{/key}
    {:else if parsed.owner === "optimise"}
      <OptimiseView part={parsed.section as "review" | OptimiseTab} />
    {:else if parsed.owner === "tools"}
      {#if parsed.section === "optimise"}<OptimiseView />{:else}<RegexTool />{/if}
    {:else if id === SIDEBAR_PANEL}
      <Sidebar pane />
    {:else if parsed.owner === "sidebar"}
      <SidebarModule section={parsed.section} />
    {/if}
  </div>
{/if}

<style>
  .module {
    display: contents;
  }
  .missing {
    margin: auto;
    padding: 16px;
    color: var(--fg-3);
    font-size: var(--fs-sm);
    text-align: center;
  }
</style>
