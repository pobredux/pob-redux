<script lang="ts">
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import EquipmentGrid from "$lib/components/EquipmentGrid.svelte";
  import { overviewData as data } from "./data.svelte";
  import { overviewUi } from "./ui.svelte";

  const ui = overviewUi();
</script>

<EquipmentGrid
  slots={data.slots}
  items={data.items}
  game={game.current}
  groups={build.skills?.socketGroups ?? []}
  selectedItem={null}
  legend={false}
  framed
  weaponSet={data.useSecondWeaponSet ? 2 : 1}
  weaponSetDisabled={build.busy > 0}
  onweaponset={(set) => data.swapWeaponSet(set)}
  onselect={(id) => goTo("items", { view: "items", item: id })}
  onitemhover={(e, id) => ui.showTip(e, () => engine.itemTooltip({ itemId: id }))}
  ongemhover={(e, g, i) => ui.showTip(e, () => engine.gemTooltip(g, i))}
  onleave={() => ui.hideTip()}
/>
