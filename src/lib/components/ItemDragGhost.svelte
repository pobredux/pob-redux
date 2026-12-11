<script lang="ts">
  import { itemDrag } from "$lib/item-drag.svelte";
  import { game } from "$lib/state/game.svelte";
  import ItemIcon from "./ItemIcon.svelte";
  import Icon from "./Icon.svelte";

  const rarity: Record<string, string> = { UNIQUE: "var(--c-unique)", RELIC: "var(--c-gem)", RARE: "var(--c-rare)", MAGIC: "var(--c-magic)" };
  const drag = $derived(itemDrag.current);
</script>

{#if drag}
  <div class="ghost" aria-hidden="true" style:translate={`${drag.x + 10}px ${drag.y + 10}px`}
    style:--rarity={rarity[drag.art.rarity ?? ""] ?? "var(--line-2)"}>
    <ItemIcon item={{ game: game.current, name: drag.art.name, baseName: drag.art.baseName, rarity: drag.art.rarity }} fallback={drag.art.name} />
    {#if drag.copy}<span class="copy"><Icon name="plus" size={10} /></span>{/if}
  </div>
{/if}

<style>
  .ghost { position: fixed; left: 0; top: 0; z-index: 1000; display: flex; align-items: center; justify-content: center; width: 44px; height: 44px; padding: 4px; border: 1px solid var(--rarity); border-radius: 3px; background: color-mix(in oklab, var(--bg-0) 85%, transparent); box-shadow: 0 4px 14px rgb(0 0 0 / 0.5); pointer-events: none; }
  .copy { position: absolute; right: -6px; bottom: -6px; display: grid; place-items: center; width: 16px; height: 16px; border: 1px solid var(--fg-2); border-radius: 4px; background: var(--bg-1); color: var(--fg-0); }
  :global(html.item-dragging), :global(html.item-dragging *) { user-select: none; }
</style>
