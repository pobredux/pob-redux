<script lang="ts">
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { regexes, regexTarget } from "$lib/state/regex.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import EquipmentGrid from "$lib/components/EquipmentGrid.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import { m } from "$lib/paraglide/messages";
  import { overviewData as data } from "./data.svelte";
  import { overviewUi } from "./ui.svelte";

  const ui = overviewUi();
  let menu = $state<{ x: number; y: number; slot: string } | null>(null);

  function openMenu(e: MouseEvent, slot: string) {
    ui.hideTip();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const fromKeyboard = e.clientX === 0 && e.clientY === 0;
    menu = { x: fromKeyboard ? r.left + 8 : e.clientX, y: fromKeyboard ? r.bottom : e.clientY, slot };
  }
</script>

<EquipmentGrid
  slots={data.slots}
  items={data.items}
  game={game.current}
  groups={build.skills?.socketGroups ?? []}
  selectedItem={null}
  legend={false}
  framed
  weaponSet={data.weaponSet}
  weaponSetCount={data.weaponSetCount}
  weaponSetDisabled={build.busy > 0}
  onweaponset={(set) => data.swapWeaponSet(set)}
  onselect={(id) => goTo("items", { view: "items", item: id })}
  onslotmenu={openMenu}
  onitemhover={(e, id, slot) => ui.showTip(e, () => engine.itemTooltip({ itemId: id, slotName: slot }))}
  ongemhover={(e, g, i) => ui.showTip(e, () => engine.gemTooltip(g, i))}
  onleave={() => ui.hideTip()}
/>

{#if menu}
  {const slot = $derived(menu.slot)}
  <ContextMenu
    x={menu.x}
    y={menu.y}
    label={m.items_slot_menu()}
    items={[{ label: m.items_create_regex(), onclick: () => regexes.openDialog(regexTarget(slot, data.slots)) }]}
    onclose={() => (menu = null)}
  />
{/if}
