<script lang="ts">
  import type { ItemInfo, SlotInfo, SocketGroup, WeaponSet, WeaponSetCount } from "$lib/engine.svelte";
  import { socketedGems, equipmentArea, PANEL_LAYOUT, panelRect, slotArtBase, socketPosition, trayLayout, visibleEquipment, weaponMinis, weaponSwapRect, type PanelRect } from "$lib/equipment";
  import { m } from "$lib/paraglide/messages";
  import { slotLabel } from "$lib/pob-labels";
  import { socketArtUrls } from "$lib/item-art";
  import poe1Panel from "$lib/assets/inventory/poe1-panel.webp";
  import poe1RingSlot from "$lib/assets/inventory/poe1-ring-slot.webp";
  import poe1Slot from "$lib/assets/inventory/poe1-slot.webp";
  import poe1Tray from "$lib/assets/inventory/poe1-tray.webp";
  import poe1WeaponMini from "$lib/assets/inventory/poe1-weapon-mini.webp";
  import poe1Swap1 from "$lib/assets/inventory/poe1-swap-1.webp";
  import poe1Swap2 from "$lib/assets/inventory/poe1-swap-2.webp";
  import poe2Panel from "$lib/assets/inventory/poe2-panel.webp";
  import poe2RingSlot from "$lib/assets/inventory/poe2-ring-slot.webp";
  import poe2CharmBlocker from "$lib/assets/inventory/poe2-charm-blocker.webp";
  import poe2SixCharms from "$lib/assets/inventory/poe2-charm-slots-6.webp";
  import poe2Slot from "$lib/assets/inventory/poe2-slot.webp";
  import poe2Tray from "$lib/assets/inventory/poe2-tray.webp";
  import poe2TrayEdge from "$lib/assets/inventory/poe2-tray-edge.webp";
  import poe2WeaponMini from "$lib/assets/inventory/poe2-weapon-mini.webp";
  import poe2Swap1On from "$lib/assets/inventory/poe2-swap-1-on.webp";
  import poe2Swap1Off from "$lib/assets/inventory/poe2-swap-1-off.webp";
  import poe2Swap2On from "$lib/assets/inventory/poe2-swap-2-on.webp";
  import poe2Swap2Off from "$lib/assets/inventory/poe2-swap-2-off.webp";
  import poe2Swap3On from "$lib/assets/inventory/poe2-swap-3-on.webp";
  import poe2Swap3Off from "$lib/assets/inventory/poe2-swap-3-off.webp";
  import { canDrop, copyKeyLabel, itemDrag } from "$lib/item-drag.svelte";
  import ItemIcon from "./ItemIcon.svelte";
  import Icon from "./Icon.svelte";

  const PANEL_ART = {
    poe1: { bg: poe1Panel, ring3: poe1RingSlot, slot: poe1Slot, tray: poe1Tray, trayEdge: null, weaponMini: poe1WeaponMini, sixCharms: null, charmBlocker: null, swapCombined: { 1: poe1Swap1, 2: poe1Swap2 }, swapTabs: null },
    poe2: {
      bg: poe2Panel,
      ring3: poe2RingSlot,
      slot: poe2Slot,
      tray: poe2Tray,
      trayEdge: poe2TrayEdge,
      weaponMini: poe2WeaponMini,
      sixCharms: poe2SixCharms,
      charmBlocker: poe2CharmBlocker,
      swapCombined: null,
      swapTabs: { 1: { on: poe2Swap1On, off: poe2Swap1Off }, 2: { on: poe2Swap2On, off: poe2Swap2Off }, 3: { on: poe2Swap3On, off: poe2Swap3Off } },
    },
  } as const;

  let { slots, items, game, groups = [], areas, selectedItem, targetSlot = null, onselect, onempty, onslotmenu, onactive, onweaponlock, weaponLockDisabled = false, onitemhover, ongemhover, onleave, ondragitem, legend = true, framed = false, weaponSet = 1, weaponSetCount = 2, weaponSetDisabled = false, onweaponset }:
    { slots: SlotInfo[]; items: ItemInfo[]; game: "poe1" | "poe2"; groups?: SocketGroup[]; areas?: Record<string, string>; selectedItem: number | null; targetSlot?: string | null;
      onselect: (id: number) => void; onempty?: (slot: string) => void; onslotmenu?: (event: MouseEvent, slot: string) => void;
      ondragitem?: (event: PointerEvent, slot: string, itemId: number) => void;
      onactive?: (slot: string, active: boolean) => void;
      onweaponlock?: (slot: string, locked: boolean) => void;
      weaponLockDisabled?: boolean;
      onitemhover: (event: MouseEvent | FocusEvent, itemId: number) => void;
      ongemhover: (event: MouseEvent | FocusEvent, group: number, gem: number) => void; onleave: () => void;
      legend?: boolean; framed?: boolean; weaponSet?: WeaponSet; weaponSetCount?: WeaponSetCount; weaponSetDisabled?: boolean; onweaponset?: (set: WeaponSet) => void } = $props();
  let keyboardSlot = $state<string | null>(null);
  const visible = $derived(visibleEquipment(slots));
  const useFrame = $derived(framed && !areas);
  const panel = $derived(PANEL_LAYOUT[game]);
  const panelArt = $derived(PANEL_ART[game]);
  const areaOf = (slot: SlotInfo) => areas?.[slot.slot] ?? equipmentArea(slot.slot);
  const sixCharms = $derived(useFrame && visible.some((slot) => /^Charm [456]$/.test(slot.slot)));
  const placeOf = (slot: string) => panelRect(game, slot, sixCharms);
  const body = $derived(visible.filter((slot) => (useFrame ? !!placeOf(slot.slot) : !!areaOf(slot))));
  const hasRing3 = $derived(body.some((slot) => slot.slot === "Ring 3"));
  const blockedCharms = $derived(
    useFrame && game === "poe2"
      ? [1, 2, 3, 4, 5, 6].map((n) => `Charm ${n}`).filter((name) => placeOf(name) && !body.some((slot) => slot.slot === name))
      : [],
  );
  const isSquare = (slot: SlotInfo) => /^(Charm|Prospero's Coin) \d$/.test(slot.slot);
  const isLimb = (slot: SlotInfo) => /^(Arm|Leg) [12]$/.test(slot.slot);
  const limbs = $derived(visible.filter((slot) => isLimb(slot) && byId.has(slot.itemId)));
  const extras = $derived.by(() => {
    const other = visible.filter((slot) => (useFrame ? !placeOf(slot.slot) : !areaOf(slot)) && !isLimb(slot));
    if (game !== "poe2") return other;
    const rank = (slot: string) => {
      if (slot === "Flask 1") return 0;
      const charm = /^Charm (\d+)$/.exec(slot);
      if (charm) return Number(charm[1]);
      return slot === "Flask 2" ? 99 : 100;
    };
    return other.sort((a, b) => rank(a.slot) - rank(b.slot));
  });
  const minis = $derived(useFrame ? weaponMinis(game, slots, weaponSet, weaponSetCount) : []);
  const traySlots = $derived(useFrame ? [...extras, ...limbs] : []);
  const tray = $derived(trayLayout(game, traySlots.length));
  const swapSets = $derived<WeaponSet[]>(weaponSetCount === 3 && panelArt.swapTabs ? [1, 2, 3] : [1, 2]);
  const rectStyle = (rect: PanelRect, within: { width: number; height: number } = panel) =>
    `left:${(rect.x / within.width) * 100}%;top:${(rect.y / within.height) * 100}%;width:${(rect.w / within.width) * 100}%;height:${(rect.h / within.height) * 100}%`;
  const byId = $derived(new Map(items.map((item) => [item.id, item])));
  let sockets = $state<Record<string, string>>({});
  $effect(() => {
    const current = game;
    let live = true;
    socketArtUrls(current).then((urls) => { if (live) sockets = urls; });
    return () => { live = false; };
  });
  const socketArt = $derived<Record<string, string | undefined>>({ R: sockets.red, G: sockets.green, B: sockets.blue, W: sockets.white, A: sockets.abyss });
  const socketWhite = $derived(sockets.white);
  const socketLink = $derived(sockets.link);
  const socketRune = $derived(sockets.empty);
  const rarity: Record<string, string> = { UNIQUE: "var(--c-unique)", RELIC: "var(--c-gem)", RARE: "var(--c-rare)", MAGIC: "var(--c-magic)" };
</script>

{#snippet cell(slot: SlotInfo, rect?: PanelRect, within: { width: number; height: number } = panel, ghosted = !rect)}
  {const item = $derived(byId.get(slot.itemId))}
  {const sockets = $derived(item?.sockets ?? [])}
  {const gems = $derived(game === "poe1" ? socketedGems(slot.slot, sockets, groups) : [])}
  {const drag = $derived(ondragitem ? itemDrag.current : null)}
  {const fits = $derived(!!drag && canDrop(drag, slot.slot))}
  <div class={["cell", { occupied: !!item, off: !!item && slot.active === false, selected: !!item && selectedItem === item.id, targeted: !item && targetSlot === slot.slot, keyboard: keyboardSlot === slot.slot, placed: !!rect, square: !rect && isSquare(slot), "ws-locked": game === "poe2" && !!slot.lockedToAllSets, "drop-ok": fits, "drop-over": fits && drag?.over === slot.slot, "drop-no": !!drag && !fits && drag.from !== slot.slot, "drag-src": !!drag && !drag.copy && drag.from === slot.slot }]}
    data-drop-slot={ondragitem ? slot.slot : undefined}
    onfocusin={(event) => { if ((event.target as HTMLElement).matches(":focus-visible")) keyboardSlot = slot.slot; }}
    onfocusout={(event) => { if (!event.currentTarget.contains(event.relatedTarget as Node | null)) keyboardSlot = null; }}
    style:left={rect ? `${(rect.x / within.width) * 100}%` : undefined}
    style:top={rect ? `${(rect.y / within.height) * 100}%` : undefined}
    style:width={rect ? `${(rect.w / within.width) * 100}%` : undefined}
    style:height={rect ? `${(rect.h / within.height) * 100}%` : undefined}
    style:grid-area={rect ? undefined : areaOf(slot)}
    style:--rarity={rarity[item?.rarity ?? ""] ?? "var(--line-1)"}>
    <button class="gear" disabled={!item && !onempty} aria-label={`${slotLabel(slot.label ?? slot.slot)}: ${item?.name ?? m.items_empty_slot()}`}
      title={item || !onempty ? undefined : m.items_slot_add({ slot: slotLabel(slot.label ?? slot.slot) })}
      aria-pressed={item ? selectedItem === item.id : undefined}
      onmouseenter={(event) => item && onitemhover(event, item.id)} onmouseleave={onleave}
      onfocus={(event) => item && onitemhover(event, item.id)} onblur={onleave}
      onpointerdown={(event) => item && ondragitem?.(event, slot.slot, item.id)}
      onclick={() => (item ? onselect(item.id) : onempty?.(slot.slot))}
      oncontextmenu={(event) => {
        if (!onslotmenu) return;
        event.preventDefault();
        onslotmenu(event, slot.slot);
      }}>
      {#if item}
        <ItemIcon item={{ game, name: item.title ?? item.name, baseName: item.baseName, rarity: item.rarity }} fallback={item.name} />
      {:else if ghosted}
        {const ghost = $derived(slotArtBase(game, slot.slot))}
        {#if ghost}
          <span class="ghost"><ItemIcon item={{ game, name: ghost, baseName: ghost, rarity: null }} fallback={slotLabel(slot.label ?? slot.slot)} /></span>
        {:else}
          <span class="empty">{slotLabel(slot.label ?? slot.slot)}</span>
        {/if}
        {#if onempty}<span class="plus" aria-hidden="true"><Icon name="plus" size={12} /></span>{/if}
      {:else if onempty}
        <span class="plus" aria-hidden="true"><Icon name="plus" size={12} /></span>
      {/if}
    </button>
    {#if item && slot.active != null && onactive}
      {const tip = $derived((slot.active ? m.items_slot_on : m.items_slot_off)({ slot: slotLabel(slot.label ?? slot.slot) }))}
      <button class={["act", { on: slot.active }]} aria-pressed={slot.active} aria-label={tip} title={tip}
        onclick={() => onactive(slot.slot, !slot.active)}><Icon name="power" size={12} /></button>
    {/if}
    {#if item}
      {#if game === "poe1" && sockets.length}
        {const height = $derived(Math.ceil(sockets.length / 2) * 24)}
        <div class="sockets socket-overlay" style:--h={height} aria-label={m.items_assigned_gems()}>
          {#each sockets as socket, index}
            {const point = $derived(socketPosition(index, sockets.length))}
            {#if index && socket.group === sockets[index - 1].group}
              {const previous = $derived(socketPosition(index - 1, sockets.length))}
              <span class={["link", { vertical: previous.x === point.x }]} aria-hidden="true"
                style:left={`${(previous.x + point.x) / 2 / 48 * 100}%`} style:top={`${(previous.y + point.y) / 2 / height * 100}%`}
                style:background-image={socketLink ? `url("${socketLink}")` : undefined}></span>
            {/if}
          {/each}
          {#each sockets as socket, index}
            {const point = $derived(socketPosition(index, sockets.length))}
            {const art = $derived(socketArt[socket.colour] ?? socketWhite)}
            <span class="socket" aria-hidden="true" style:left={`${point.x / 48 * 100}%`} style:top={`${point.y / height * 100}%`}
              style:background-image={art ? `url("${art}")` : undefined}></span>
          {/each}
          {#each gems as entry, index}
            {#if entry}
              {const point = $derived(socketPosition(index, sockets.length))}
              {const name = $derived(entry.gem.name ?? entry.gem.nameSpec ?? "")}
              <button class={["gem", { disabled: !entry.enabled }]} aria-label={name}
                style:left={`${point.x / 48 * 100}%`} style:top={`${point.y / height * 100}%`}
                onmouseenter={(event) => ongemhover(event, entry.groupIndex, entry.gem.index)} onmouseleave={onleave}
                onfocus={(event) => ongemhover(event, entry.groupIndex, entry.gem.index)} onblur={onleave}
                onclick={() => onselect(item.id)}>
                <span class="inset-art"><ItemIcon item={{ game, name, baseName: name, rarity: null }} supportGem={entry.gem.support} fallback="◆" /></span>
              </button>
            {/if}
          {/each}
        </div>
      {/if}
      {#if game === "poe2" && item.runes?.length}
        {const rows = $derived(Math.ceil(item.runes.length / 2))}
        <div class="runes socket-overlay" style:grid-template-rows={`repeat(${rows}, minmax(0, 1fr))`}
          style:height={`min(${rows * 32}px, calc(100% - 6px))`} aria-label={m.items_runes()}>
          {#each item.runes as rune, index}
            {const point = $derived(socketPosition(index, item.runes.length))}
            <span class="rune" style:grid-column={item.runes.length === 1 ? "1 / -1" : `${(point.x + 12) / 24}`}
              style:grid-row={`${(point.y + 12) / 24}`} style:background-image={socketRune ? `url("${socketRune}")` : undefined} title={`${index + 1}: ${rune}`}>
              {#if rune !== "None"}
                <span class="inset-art"><ItemIcon item={{ game, name: rune, baseName: rune, rarity: null }} fallback="◆" /></span>
              {/if}
            </span>
          {/each}
        </div>
      {/if}
    {/if}
  </div>
{/snippet}

<div class={["equipment", { framed: useFrame, "scope-dark": useFrame }]}>
  {#if useFrame}
    <div class="stage" role="group" aria-label={m.items_equipment()} style:aspect-ratio={`${panel.width} / ${panel.height}`}>
      <img class="backdrop" src={panelArt.bg} alt="" decoding="sync" draggable="false" />
      {#if hasRing3}
        <img class="overlay" src={panelArt.ring3} alt="" decoding="sync" draggable="false" style={rectStyle(panel.ring3Frame)} />
      {/if}
      {#if sixCharms && panelArt.sixCharms && panel.sixCharms}
        <img class="overlay" src={panelArt.sixCharms} alt="" decoding="sync" draggable="false" style={rectStyle(panel.sixCharms.frame)} />
      {/if}
      {#each minis as mini (mini.slot.slot)}
        <img class="overlay" src={panelArt.weaponMini} alt="" decoding="sync" draggable="false" style={rectStyle(mini.frame)} />
        {@render cell(mini.slot, mini.rect, panel, game === "poe2")}
      {/each}
      {#if panelArt.charmBlocker}
        {#each blockedCharms as name (name)}
          {const rect = $derived(placeOf(name))}
          {#if rect}
            <img class="overlay" src={panelArt.charmBlocker} alt="" decoding="sync" draggable="false" style={rectStyle(rect)} />
          {/if}
        {/each}
      {/if}
      {#each body as slot (slot.slot)}
        {const rect = $derived(placeOf(slot.slot))}
        {#if rect}{@render cell(slot, rect)}{/if}
      {/each}
      {#if onweaponset}
        {#each panel.weaponSwaps as rect, idx (idx)}
          {const swapRect = $derived(weaponSwapRect(rect, swapSets.length))}
          {const canon = idx === 0 ? "Weapon 1" : "Weapon 2"}
          {const activeSlot = $derived(body.find((s) => s.slot.replace(/ (Swap|Set 3)$/, "") === canon))}
          {const canLock = $derived(game === "poe2" && !!onweaponlock && !!activeSlot && (activeSlot.itemId !== 0 || !!activeSlot.lockedToAllSets))}
          {const locked = $derived(!!activeSlot?.lockedToAllSets)}
          <div class="wswap" role="group" aria-label={m.items_weapon_set()} title={m.items_weapon_set()} style={rectStyle(swapRect)}>
            {#if panelArt.swapCombined}
              <img class="swapbg" src={panelArt.swapCombined[weaponSet === 2 ? 2 : 1]} alt="" draggable="false" />
              {#each [1, 2] as const as set (set)}
                <button
                  class={["swaphit", { on: weaponSet === set }]}
                  aria-pressed={weaponSet === set}
                  aria-label={`${m.items_weapon_set()} ${"I".repeat(set)}`}
                  disabled={weaponSetDisabled}
                  onclick={() => weaponSet !== set && onweaponset(set)}
                ></button>
              {/each}
            {:else if panelArt.swapTabs}
              {#each swapSets as set (set)}
                <button
                  class={["swaptab", { on: weaponSet === set }]}
                  aria-pressed={weaponSet === set}
                  aria-label={`${m.items_weapon_set()} ${"I".repeat(set)}`}
                  disabled={weaponSetDisabled}
                  onclick={() => weaponSet !== set && onweaponset(set)}
                >
                  <img src={weaponSet === set ? panelArt.swapTabs[set].on : panelArt.swapTabs[set].off} alt="" draggable="false" />
                </button>
              {/each}
            {/if}
          </div>
          {#if canLock && activeSlot && onweaponlock}
            {const tip = $derived(locked ? m.items_weapon_unlock() : m.items_weapon_lock())}
            {const lockRect = $derived({ x: idx === 0 ? swapRect.x + swapRect.w + 6 : swapRect.x - 38, y: swapRect.y + 5, w: 32, h: 32 })}
            <button
              class={["wlock", { on: locked }]}
              type="button"
              aria-pressed={locked}
              aria-label={tip}
              title={locked ? `${tip} (${m.items_weapon_locked_badge()})` : tip}
              disabled={weaponLockDisabled}
              style={rectStyle(lockRect)}
              onclick={() => onweaponlock(activeSlot.slot, !locked)}
            >
              <Icon name={locked ? "lock-simple" : "lock-simple-open"} size={13} />
            </button>
          {/if}
        {/each}
      {/if}
    </div>
  {:else}
    <div class="paperdoll" role="group" aria-label={m.items_equipment()}>
      {#each body as slot (slot.slot)}{@render cell(slot)}{/each}
    </div>
  {/if}
  {#if traySlots.length}
    <div class="stage tray" style:aspect-ratio={`${tray.width} / ${tray.height}`} style:background-image={`url("${panelArt.tray}")`}>
      {#if panelArt.trayEdge}<img class="trayedge" src={panelArt.trayEdge} alt="" decoding="sync" draggable="false" />{/if}
      {#each traySlots as slot, index (slot.slot)}
        {const place = $derived(tray.cells[index])}
        <img class="overlay" src={panelArt.slot} alt="" decoding="sync" draggable="false" style={rectStyle(place.frame, tray)} />
        {@render cell(slot, place.rect, tray, true)}
      {/each}
    </div>
  {:else if !useFrame}
    {#if extras.length}<div class="extras">{#each extras as slot (slot.slot)}{@render cell(slot)}{/each}</div>{/if}
    {#if limbs.length}<div class="extras">{#each limbs as slot (slot.slot)}{@render cell(slot)}{/each}</div>{/if}
  {/if}
  {#if legend}
    <div class="legend">
      <span>{onslotmenu ? m.items_equipment_hint_add() : m.items_equipment_hint()}</span>
      {#if ondragitem}<span>{m.items_equipment_hint_drag({ key: copyKeyLabel })}</span>{/if}
    </div>
  {/if}
</div>

<style>
  .equipment { padding: 16px 12px 10px; border-bottom: 1px solid var(--line-0); background: radial-gradient(ellipse at 50% 35%, var(--bg-2), transparent 75%); }
  .equipment.framed { padding: 0; border-bottom: 0; background: #09090b; }
  .stage { position: relative; width: 100%; max-width: 560px; margin: 0 auto; user-select: none; isolation: isolate; contain: layout style; }
  .backdrop { display: block; width: 100%; height: 100%; pointer-events: none; }
  .overlay { position: absolute; object-fit: fill; pointer-events: none; }
  .tray { background-size: 100% auto; background-repeat: no-repeat; }
  .trayedge { position: absolute; left: 0; bottom: 0; width: 100%; pointer-events: none; }
  .wswap { position: absolute; display: flex; z-index: 2; }
  .swapbg { position: absolute; inset: 0; width: 100%; height: 100%; object-fit: fill; pointer-events: none; }
  .swaphit, .swaptab { position: relative; flex: 1; min-width: 0; height: 100%; padding: 0; border: 0; background: none; cursor: var(--cursor-pointer, pointer); }
  .swaphit:not(.on):hover:enabled { background: rgb(255 255 255 / 0.1); }
  .swaptab img { display: block; width: 100%; height: 144.2%; object-fit: fill; pointer-events: none; }
  .swaptab:not(.on):hover:enabled img { filter: brightness(1.3); }
  .swaphit:disabled, .swaptab:disabled { cursor: var(--cursor-arrow, default); }
  .swaphit:focus-visible, .swaptab:focus-visible { outline: 2px solid var(--fg-0); outline-offset: 1px; z-index: 1; }
  .paperdoll { display: grid; grid-template-columns: repeat(8, minmax(0, 1fr)); grid-template-rows: repeat(6, minmax(0, 1fr)); gap: 5px; aspect-ratio: 8 / 6; max-width: 400px; margin: 0 auto; }
  .cell { position: relative; container-type: size; min-width: 0; min-height: 0; border: 1px solid var(--line-1); border-radius: 3px; background: var(--bg-0); }
  .cell.placed { position: absolute; border: 0; border-radius: 1px; background: transparent; }
  .cell.occupied { border-color: color-mix(in srgb, var(--rarity) 40%, var(--line-0)); background: color-mix(in srgb, var(--rarity) 7%, var(--bg-0)); }
  .cell.placed.occupied { background: color-mix(in srgb, var(--rarity) 11%, rgb(0 0 0 / 0.22)); box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--rarity) 40%, transparent); }
  .cell.occupied:hover, .cell:focus-within, .cell.selected { border-color: var(--rarity); box-shadow: 0 0 0 1px var(--rarity); }
  .cell.placed.occupied:hover, .cell.placed:focus-within, .cell.placed.selected { box-shadow: inset 0 0 0 1.5px var(--rarity), inset 0 0 10px color-mix(in srgb, var(--rarity) 24%, transparent); }
  .gear { display: flex; align-items: center; justify-content: center; width: 100%; height: 100%; padding: 3px; background: none; border: 0; color: var(--fg-2); cursor: var(--cursor-pointer, pointer); }
  .gear:disabled { cursor: var(--cursor-arrow, default); }
  .cell:not(.occupied):has(.gear:enabled):hover { border-color: var(--line-2); background: var(--bg-1); }
  .cell.placed:not(.occupied):has(.gear:enabled):hover { background: rgb(255 255 255 / 0.06); box-shadow: inset 0 0 0 1px var(--line-2); }
  .cell:not(.occupied):hover .gear:enabled .empty { color: var(--fg-1); }
  .cell.targeted { border-color: var(--focus); box-shadow: 0 0 0 1px var(--focus); }
  .cell.placed.targeted { box-shadow: inset 0 0 0 1.5px var(--focus); }
  .cell.drop-ok { border-color: color-mix(in oklab, var(--focus) 60%, var(--line-1)); box-shadow: 0 0 0 1px color-mix(in oklab, var(--focus) 60%, transparent); }
  .cell.placed.drop-ok { box-shadow: inset 0 0 0 1.5px color-mix(in oklab, var(--focus) 60%, transparent); }
  .cell.drop-over { border-color: var(--focus); background: color-mix(in oklab, var(--focus) 16%, var(--bg-0)); box-shadow: 0 0 0 1px var(--focus); }
  .cell.placed.drop-over { background: color-mix(in oklab, var(--focus) 18%, transparent); box-shadow: inset 0 0 0 2px var(--focus); }
  .cell.drop-no { opacity: 0.35; }
  .cell.drag-src .gear { opacity: 0.45; }
  .gear:focus-visible, .gem:focus-visible { outline: 2px solid var(--fg-0); outline-offset: 2px; }
  .empty { font-size: clamp(9px, 26cqi, var(--fs-2xs)); line-height: 1.2; color: var(--fg-3); }
  .ghost { display: flex; align-items: center; justify-content: center; width: 100%; height: 100%; padding: 6%; pointer-events: none; }
  .ghost :global(img) { opacity: 0.14; filter: grayscale(1); transition: opacity 120ms; }
  .cell .ghost :global(.fallback) { overflow-wrap: normal; color: var(--fg-3); }
  .cell:hover .ghost :global(img), .cell.targeted .ghost :global(img) { opacity: 0.3; }
  .plus { position: absolute; left: 50%; top: 50%; transform: translate(-50%, -50%); display: grid; place-items: center; width: 18px; height: 18px; border: 1px solid var(--line-2); border-radius: 4px; background: color-mix(in oklab, var(--bg-1) 85%, transparent); color: var(--fg-2); pointer-events: none; transition: opacity 120ms; }
  .cell.placed .plus { opacity: 0; }
  .cell.placed:hover .plus, .cell.placed:focus-within .plus, .cell.placed.targeted .plus { opacity: 1; }
  .cell:hover .plus, .cell.targeted .plus { color: var(--fg-0); border-color: var(--fg-2); }
  .cell.off .gear { opacity: 0.4; filter: grayscale(1); }
  .act { position: absolute; right: 2px; bottom: 2px; display: grid; place-items: center; width: 18px; height: 18px; padding: 0; border: 1px solid var(--line-2); border-radius: 4px; background: color-mix(in oklab, var(--bg-0) 85%, transparent); color: var(--fg-2); cursor: var(--cursor-pointer, pointer); }
  .act.on { opacity: 0; color: var(--fg-0); }
  .cell:hover .act, .cell.keyboard .act { opacity: 1; }
  .act:hover { border-color: var(--fg-2); background: var(--bg-2); color: var(--fg-0); }
  @media (hover: none) { .act.on { opacity: 1; } }
  .act:focus-visible { outline: 2px solid var(--fg-0); outline-offset: 2px; }
  .cell.placed.ws-locked.occupied { box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--c-currency) 68%, transparent), inset 0 0 14px color-mix(in srgb, var(--c-currency) 16%, transparent); }
  .wlock {
    position: absolute;
    z-index: 3;
    display: grid;
    place-items: center;
    padding: 0;
    border-radius: 2px;
    border: 1px solid color-mix(in srgb, var(--c-currency) 36%, #241f18);
    background: linear-gradient(180deg, #1d1914 0%, #0d0b09 100%);
    box-shadow: inset 0 1px 0 rgb(255 232 180 / 0.08), 0 1px 3px rgb(0 0 0 / 0.8);
    color: color-mix(in srgb, var(--c-currency) 62%, #7c7260);
    cursor: var(--cursor-pointer, pointer);
    transition: border-color 120ms, color 120ms, background 120ms, box-shadow 120ms;
  }
  .wlock:hover:enabled {
    border-color: color-mix(in srgb, var(--c-currency) 72%, #3a3022);
    color: var(--c-currency);
    background: linear-gradient(180deg, #2b241b 0%, #14110d 100%);
  }
  .wlock.on {
    border-color: var(--c-currency);
    background: radial-gradient(ellipse at 50% 35%, color-mix(in srgb, var(--c-currency) 26%, #211a12), #100d0a 80%);
    box-shadow: inset 0 0 6px color-mix(in srgb, var(--c-currency) 32%, transparent), 0 0 6px color-mix(in srgb, var(--c-currency) 24%, transparent);
    color: var(--c-rare);
  }
  .wlock:disabled { cursor: var(--cursor-arrow, default); opacity: 0.45; }
  .wlock:focus-visible { outline: 2px solid var(--c-currency); outline-offset: 2px; }
  .socket-overlay { visibility: hidden; pointer-events: none; }
  .cell:hover .socket-overlay, .cell.keyboard .socket-overlay { visibility: visible; }
  .sockets { position: absolute; top: 50%; left: 50%; transform: translate(-50%, -50%); width: min(64px, calc(100% - 6px)); width: min(calc(100cqw - 6px), calc((100cqh - 6px) * 48 / var(--h))); aspect-ratio: 48 / var(--h); filter: drop-shadow(0 1px 2px #000); }
  .socket, .link { position: absolute; transform: translate(-50%, -50%); background-size: contain; background-position: center; background-repeat: no-repeat; }
  .socket { width: 37.5%; aspect-ratio: 1; }
  .link { width: 16.6667%; aspect-ratio: 2; }
  .link.vertical { transform: translate(-50%, -50%) rotate(90deg); }
  .runes { position: absolute; top: 50%; left: 50%; transform: translate(-50%, -50%); display: grid; grid-template-columns: repeat(2, minmax(0, 1fr)); place-items: center; width: min(64px, calc(100% - 6px)); }
  .rune { display: flex; align-items: center; justify-content: center; width: 100%; height: 100%; max-width: 32px; max-height: 32px; min-width: 0; min-height: 0; background-size: contain; background-position: center; background-repeat: no-repeat; }
  .inset-art { display: flex; align-items: center; justify-content: center; width: 60%; height: 60%; }
  .gem .inset-art { width: 120%; height: 120%; flex-shrink: 0; }
  .rune .inset-art { width: 90%; height: 90%; flex-shrink: 0; }
  .gem { position: absolute; transform: translate(-50%, -50%); display: flex; align-items: center; justify-content: center; width: 41.6667%; aspect-ratio: 1; padding: 0; background: transparent; border: 0; border-radius: 50%; cursor: var(--cursor-pointer, pointer); pointer-events: auto; }
  .gem.disabled { opacity: 0.45; }
  .extras { display: flex; justify-content: center; flex-wrap: wrap; gap: 5px; margin: 10px auto 0; max-width: 400px; }
  .extras .cell { width: 38px; height: 62px; }
  .extras .cell.square { align-self: center; height: auto; aspect-ratio: 1; }
  .legend { display: flex; align-items: center; flex-wrap: wrap; justify-content: space-between; gap: 6px; margin-top: 12px; font-size: var(--fs-2xs); color: var(--fg-2); }
  .equipment.framed .legend { margin-top: 0; padding: 6px 14px; border-top: 1px solid var(--line-0); background: var(--bg-1); }
</style>
