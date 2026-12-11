<script lang="ts">
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import SkillSummaryList from "$lib/components/SkillSummaryList.svelte";
  import { overviewData as data } from "./data.svelte";
  import { overviewUi } from "./ui.svelte";

  let { limit }: { limit?: number } = $props();

  const ui = overviewUi();
  const summary = $derived(data.summary);
</script>

<SkillSummaryList
  rows={data.skillRows}
  groups={build.skills?.socketGroups ?? []}
  art={data.art}
  game={game.current}
  spirit={summary ? { used: summary.spirit - summary.spiritUnreserved, total: summary.spirit, unreserved: summary.spiritUnreserved } : null}
  {limit}
  onselect={(group) => {
    ui.hideTip();
    goTo("skills", { view: "skills", group });
  }}
  onmore={() => goTo("skills")}
  ongemhover={(e, g, i, anchor) => ui.showTip(e, () => engine.gemTooltip(g, i), anchor)}
  onleave={() => ui.hideTip()}
/>
