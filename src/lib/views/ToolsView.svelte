<script lang="ts">
  import { untrack } from "svelte";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import PluginView from "$lib/components/PluginView.svelte";
  import OptimiseView from "$lib/views/OptimiseView.svelte";
  import RegexTool from "$lib/tools/RegexTool.svelte";
  import { build } from "$lib/state/build.svelte";
  import { pluginTools } from "$lib/state/plugins.svelte";
  import { regexes } from "$lib/state/regex.svelte";
  import { activeTool, tools, type ToolTab } from "$lib/state/tools.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { m } from "$lib/paraglide/messages";

  type Tab = { id: ToolTab; label: string; icon: IconName; count: number | null; usable: boolean };

  const TABS = $derived<Tab[]>([
    { id: "optimise", label: m.view_optimise(), icon: "chart-line-up", count: null, usable: build.loaded },
    { id: "regex", label: m.tools_regex(), icon: "magnifying-glass", count: regexes.list.length || null, usable: build.loaded },
    ...pluginTools().map((v) => ({ id: v.id, label: v.label(), icon: v.icon, count: null, usable: build.loaded || !v.needsBuild })),
  ]);

  const active = $derived(activeTool());

  $effect(() => {
    const j = ui.jump;
    if (j?.view !== "tools") return;
    untrack(() => {
      ui.jump = null;
      tools.open(j.tool);
      if (j.regex) regexes.edit(j.regex);
    });
  });
</script>

<div class="tools">
  <div class="bar" role="tablist" aria-label={m.view_tools()}>
    {#each TABS as t (t.id)}
      <button class={["tab", { on: active === t.id }]} role="tab" aria-selected={active === t.id} disabled={!t.usable} onclick={() => tools.open(t.id)}>
        <Icon name={t.icon} size={13} />
        <span>{t.label}</span>
        {#if t.count !== null}<span class="tcount num">{t.count}</span>{/if}
      </button>
    {/each}
  </div>
  {#if active === "optimise"}
    <OptimiseView />
  {:else if active === "regex"}
    <RegexTool />
  {:else}
    {#key active}
      <PluginView view={active} />
    {/key}
  {/if}
</div>

<style>
  .tools {
    flex: 1;
    min-height: 0;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .bar {
    display: flex;
    align-items: stretch;
    gap: 3px;
    padding: 5px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
    flex: 0 0 auto;
  }
  .tab {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 26px;
    padding: 0 11px;
    font-size: var(--fs-sm);
    font-weight: 500;
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-radius: 6px;
    transition: background-color 120ms ease, color 120ms ease;
  }
  .tab :global(svg) {
    color: var(--fg-3);
  }
  .tab:hover:not(:disabled) {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .tab:disabled {
    opacity: var(--fade-off);
  }
  .tab.on {
    color: var(--fg-0);
    background: var(--bg-active);
  }
  .tab.on :global(svg) {
    color: var(--fg-1);
  }
  .tab.on::after {
    content: "";
    position: absolute;
    left: 50%;
    transform: translateX(-50%);
    bottom: -5px;
    width: 16px;
    height: 2px;
    border-radius: 999px;
    background: var(--focus);
  }
  .tcount {
    padding: 0 5px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: var(--bg-3);
    border-radius: var(--r-2);
  }
</style>
