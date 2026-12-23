<script lang="ts">
  import type { ItemInfo, SlotInfo, Tooltip } from "$lib/engine.svelte";
  import { call } from "./api";
  import { itemArt } from "./art";
  import { phone } from "./data.svelte";
  import Img from "./Img.svelte";
  import Sheet from "./Sheet.svelte";
  import Tip from "./Tip.svelte";

  $effect(() => phone.need("gear"));

  const RARITY: Record<string, string> = {
    UNIQUE: "var(--c-unique)",
    RELIC: "var(--c-unique)",
    RARE: "var(--c-rare)",
    MAGIC: "var(--c-magic)",
    NORMAL: "var(--c-normal)",
  };
  const DOLL = ["Weapon 1", "Helmet", "Weapon 2", "Body Armour", "Ring 1", "Ring 2", "Gloves", "Amulet", "Boots", "Belt"];
  const AREA: Record<string, string> = {
    "Weapon 1": "w1",
    "Weapon 2": "w2",
    Helmet: "helm",
    "Body Armour": "body",
    "Ring 1": "r1",
    "Ring 2": "r2",
    Gloves: "gl",
    Amulet: "amu",
    Boots: "bo",
    Belt: "belt",
  };
  const SET_SUFFIX = ["", "", " Swap", " Set 3"];

  let set = $state(0);
  const slots = $derived(phone.slots?.slots ?? []);
  const bySlot = $derived(new Map(slots.map((s) => [s.slot, s])));
  const items = $derived(new Map(phone.items.map((i) => [i.id, i])));
  const sets = $derived([1, 2, 3].filter((k) => k === 1 || ["Weapon 1", "Weapon 2"].some((w) => bySlot.get(w + SET_SUFFIX[k])?.itemId)));
  const shownSet = $derived(set && sets.includes(set) ? set : (phone.slots?.weaponSet ?? 1));
  const doll = $derived(
    DOLL.map((name) => {
      const key = name.startsWith("Weapon") ? name + SET_SUFFIX[shownSet] : name;
      return { area: AREA[name], label: name, slot: bySlot.get(key) ?? null };
    }),
  );
  const isJewel = (s: SlotInfo) => s.nodeId != null;
  const flasks = $derived(slots.filter((s) => /^(Flask|Charm) \d+$/.test(s.slot) && s.shown && s.itemId));
  const jewels = $derived(slots.filter((s) => isJewel(s) && s.itemId));
  const others = $derived(
    slots.filter((s) => s.shown && s.itemId && !isJewel(s) && !DOLL.includes(s.slot) && !/^(Flask|Charm) \d+$/.test(s.slot) && !/^Weapon \d/.test(s.slot)),
  );
  const unequipped = $derived(phone.items.filter((i) => !i.equippedSlot).length);

  let open = $state(false);
  let title = $state("");
  let tip = $state<Tooltip | null | "error">(null);
  async function show(s: SlotInfo, label: string) {
    title = label;
    tip = null;
    open = true;
    try {
      tip = await call<Tooltip>("item_tooltip", { itemId: s.itemId, slotName: s.slot, statDifferences: false });
    } catch {
      tip = "error";
    }
  }
  const art = (it: ItemInfo | undefined) => (it ? itemArt({ game: phone.game, name: it.name, baseName: it.baseName, rarity: it.rarity }) : null);
</script>

{#snippet cell(s: SlotInfo | null, label: string, area?: string)}
  {const it = $derived(s?.itemId ? items.get(s.itemId) : undefined)}
  {#if s && it}
    <button type="button" class="cell" style:grid-area={area} onclick={() => show(s, label)} aria-label="{label}: {it.name}">
      <Img class="pic" src={art(it)} />
      <span class="name" style:color={RARITY[it.rarity ?? ""]}>{it.title ?? it.name}</span>
    </button>
  {:else}
    <div class="cell empty" style:grid-area={area}><span>{label}</span></div>
  {/if}
{/snippet}

{#if !phone.slots}
  <p class="wait">Loading gear…</p>
{:else}
  {#if sets.length > 1}
    <div class="sets" role="radiogroup" aria-label="Weapon set">
      {#each sets as k (k)}
        <button type="button" role="radio" aria-checked={shownSet === k} class={{ on: shownSet === k }} onclick={() => (set = k)}>Set {["", "I", "II", "III"][k]}</button>
      {/each}
    </div>
  {/if}

  <section class="doll" aria-label="Equipped">
    {#each doll as d (d.area)}
      {@render cell(d.slot, d.label, d.area)}
    {/each}
  </section>

  {#if flasks.length}
    <h2>Flasks and charms</h2>
    <section class="strip">
      {#each flasks as s (s.slot)}{@render cell(s, s.label ?? s.slot)}{/each}
    </section>
  {/if}

  {#if jewels.length || others.length}
    <h2>Jewels and other slots</h2>
    <ul class="list">
      {#each [...jewels, ...others] as s (s.slot)}
        {const it = $derived(items.get(s.itemId))}
        {#if it}
          <li>
            <button type="button" onclick={() => show(s, s.label ?? s.slot)}>
              <Img class="thumb" src={art(it)} />
              <span class="name" style:color={RARITY[it.rarity ?? ""]}>{it.title ?? it.name}</span>
              <span class="slot">{isJewel(s) ? "Tree" : (s.label ?? s.slot)}</span>
            </button>
          </li>
        {/if}
      {/each}
    </ul>
  {/if}
  {#if unequipped}<p class="wait">{unequipped} more {unequipped === 1 ? "item is" : "items are"} in the build but not equipped.</p>{/if}
{/if}

<Sheet bind:open {title}>
  <Tip {tip} />
</Sheet>

<style>
  .wait {
    color: var(--fg-3);
    margin: 16px 0;
    font-size: 14px;
  }
  .sets {
    display: flex;
    gap: 0;
    margin: 12px 0 0;
    border: 1px solid var(--line-1);
    border-radius: 8px;
    overflow: hidden;
    width: max-content;
  }
  .sets button {
    min-height: 36px;
    padding: 0 16px;
    border: 0;
    background: none;
    color: var(--fg-2);
    font: inherit;
    font-size: 14px;
  }
  .sets button + button {
    border-left: 1px solid var(--line-1);
  }
  .sets button.on {
    background: var(--bg-3);
    color: var(--fg-0);
  }
  .doll {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    grid-template-rows: repeat(5, 76px);
    grid-template-areas:
      "w1 helm w2"
      "w1 body w2"
      "r1 body r2"
      "gl amu bo"
      "gl belt bo";
    gap: 6px;
    margin-top: 12px;
  }
  .cell {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 4px;
    min-width: 0;
    padding: 6px;
    border: 1px solid var(--line-1);
    border-radius: 6px;
    background: var(--bg-1);
    font: inherit;
    color: inherit;
  }
  .cell.empty {
    color: var(--fg-4);
    font-size: 12px;
  }
  .cell :global(.pic) {
    flex: 1;
    min-height: 0;
    width: 100%;
  }
  .cell .name {
    max-width: 100%;
    font-size: 11px;
    line-height: 1.2;
    text-align: center;
    overflow: hidden;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
  }
  h2 {
    margin: 20px 0 8px;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-2);
  }
  .strip {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(84px, 1fr));
    grid-auto-rows: 84px;
    gap: 6px;
  }
  .list {
    list-style: none;
    margin: 0;
    padding: 0;
    border-top: 1px solid var(--line-1);
  }
  .list button {
    display: flex;
    align-items: center;
    gap: 10px;
    width: 100%;
    min-height: 52px;
    padding: 4px 2px;
    border: 0;
    border-bottom: 1px solid var(--line-1);
    background: none;
    font: inherit;
    text-align: left;
  }
  .list :global(.thumb) {
    width: 36px;
    height: 36px;
    flex: none;
  }
  .list .name {
    flex: 1;
    min-width: 0;
    font-size: 14px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .list .slot {
    color: var(--fg-3);
    font-size: 13px;
    flex: none;
  }
</style>
