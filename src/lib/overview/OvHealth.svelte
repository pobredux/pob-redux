<script lang="ts">
  import type { ViewId } from "$lib/state/build.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { healthFix, healthMessage } from "$lib/engine-text";
  import { m } from "$lib/paraglide/messages";
  import { overviewData as data } from "./data.svelte";

  let { links = true }: { links?: boolean } = $props();

  const AREA_VIEW: Record<string, ViewId> = {
    resistances: "items", "passive points": "tree", ascendancy: "tree", supports: "skills", spirit: "skills", reservation: "skills",
    buttons: "skills", charms: "items", flasks: "items", gear: "items", gems: "skills", movement: "items", pantheon: "config",
    requirements: "items", survivability: "calcs", "weapon sets": "tree",
  };
  const VIEW_LABEL = $derived<Record<string, string>>({
    items: m.view_items(), tree: m.view_tree(), skills: m.view_skills(), config: m.view_config(), calcs: m.view_calcs(),
  });
  const sevLabel = $derived<Record<string, string>>({ high: m.opt_sev_high(), medium: m.opt_sev_medium(), low: m.opt_sev_low() });
  const sentence = (s: string) => s.charAt(0).toUpperCase() + s.slice(1);
</script>

{#each data.findings as f, i (i)}
  {@const view = links ? AREA_VIEW[f.area] : undefined}
  <div class="finding">
    <span class="dot" class:warn={f.severity === "medium"} class:bad={f.severity === "high"} class:low={f.severity === "low"} role="img" aria-label={sevLabel[f.severity]} title={sevLabel[f.severity]}></span>
    <div class="ft"><div class="msg">{sentence(healthMessage(stripPobText(f.message)))}</div>{#if f.fix}<div class="fix">{healthFix(f.fix)}</div>{/if}</div>
    {#if view}<button class="golink" onclick={() => goTo(view)}>{m.ov_open_view({ view: VIEW_LABEL[view] })}</button>{/if}
  </div>
{/each}

<style>
  .finding {
    display: grid;
    grid-template-columns: 8px minmax(0, 1fr) auto;
    align-items: baseline;
    gap: 10px;
    padding: 8px 12px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .finding:first-child {
    border-top: 0;
  }
  .dot {
    width: 7px;
    height: 7px;
    border-radius: 50%;
    background: var(--fg-3);
  }
  .dot.warn {
    background: var(--warn);
  }
  .dot.bad {
    border-radius: 1px;
    rotate: 45deg;
    background: var(--bad);
  }
  .dot.low {
    background: transparent;
    box-shadow: inset 0 0 0 1.5px var(--fg-3);
  }
  .msg {
    color: var(--fg-0);
  }
  .fix {
    max-width: 80ch;
    margin-top: 2px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    line-height: 1.4;
  }
  .golink {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    white-space: nowrap;
    text-decoration: underline;
    text-decoration-color: var(--line-2);
    text-underline-offset: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  .golink:hover {
    color: var(--fg-0);
    text-decoration-color: currentColor;
  }
</style>
