<script lang="ts">
  import { untrack } from "svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { build } from "$lib/state/build.svelte";
  import { overviewData as data, type OverviewPart } from "./data.svelte";
  import { provideOverviewUi } from "./ui.svelte";
  import OverviewPopups from "./OverviewPopups.svelte";
  import OvHero from "./OvHero.svelte";
  import OvGear from "./OvGear.svelte";
  import OvSkills from "./OvSkills.svelte";
  import OvHealth from "./OvHealth.svelte";
  import OvDefences from "./OvDefences.svelte";
  import OvPassives from "./OvPassives.svelte";
  import OvRegex from "./OvRegex.svelte";

  let { section }: { section: string } = $props();

  const PARTS: Record<string, OverviewPart[]> = {
    hero: ["stats", "summary"],
    gear: ["gear"],
    skills: ["summary"],
    health: ["sanity"],
    defences: ["stats"],
    passives: ["model", "gear"],
  };

  const ui = provideOverviewUi();
  const kind = untrack(() => section);
  data.use(...(PARTS[kind] ?? []));
  if (kind === "hero") data.useArt(0);
  if (kind === "skills") data.useArt(null);
</script>

{#if build.info}
  <div class="sec scroll-hint" {@attach scrollHint}>
    {#if kind === "hero"}<OvHero />{:else if kind === "gear"}<OvGear />{:else if kind === "skills"}<OvSkills />{:else if kind === "health"}<OvHealth />{:else if kind === "defences"}<OvDefences />{:else if kind === "passives"}<OvPassives />{:else if kind === "regex"}<OvRegex />{/if}
  </div>
  <OverviewPopups {ui} />
{/if}

<style>
  .sec {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg-1);
  }
</style>
