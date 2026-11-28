<script lang="ts">
  import type { Tooltip, TooltipLine } from "$lib/engine.svelte";
  import { engine } from "$lib/engine.svelte";
  import { locale } from "$lib/state/locale.svelte";
  import ItemFrame from "./ItemFrame.svelte";
  import PobText from "./PobText.svelte";
  import { m } from "$lib/paraglide/messages";

  let { tt, art = true, compareTarget }: { tt: Tooltip; art?: boolean; compareTarget?: { itemId: number; generation: number; rev: number } } = $props();

  /** Explicit compareTarget wins; otherwise fall back to the locale comparison target. */
  const effectiveCompare = $derived(compareTarget ?? locale.comparisonTarget);

  let compareTooltip = $state<Tooltip | null>(null);
  let compareLoading = $state(false);
  let shiftHeld = $state(false);
  let slotPickerOpen = $state(false);
  let slots = $state<{ slot: string; label: string }[]>([]);
  let equippedItems = $state<{ id: number; name: string; slot: string }[]>([]);

  function lineStyle(l: TooltipLine): string {
    if (l.size >= 20) return "font-size:13px;font-weight:600";
    if (l.size >= 16) return "font-size:12px";
    return "font-size:11px";
  }

  // Track the SHIFT key for slot switching.
  $effect(() => {
    const onKeyDown = (e: KeyboardEvent) => { if (e.key === "Shift") shiftHeld = true; };
    const onKeyUp = (e: KeyboardEvent) => { if (e.key === "Shift") { shiftHeld = false; slotPickerOpen = false; } };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    return () => { window.removeEventListener("keydown", onKeyDown); window.removeEventListener("keyup", onKeyUp); };
  });

  // Load slots and equipped items lazily when SHIFT is held.
  $effect(() => {
    if (!shiftHeld) { slots = []; equippedItems = []; return; }
    let cancelled = false;
    (async () => {
      const [slotResp, itemsResp] = await Promise.all([
        engine.listSlots(),
        engine.getItems(),
      ]);
      if (cancelled) return;
      slots = slotResp.slots.map((s) => ({ slot: s.slot, label: s.label || s.slot }));
      equippedItems = (itemsResp.items ?? [])
        .filter((i) => i.equippedSlot)
        .map((i) => ({ id: i.id, name: i.name, slot: i.equippedSlot! }));
    })();
    return () => { cancelled = true; };
  });

  // Load the comparison tooltip when the target changes.
  $effect(() => {
    if (effectiveCompare && !compareTooltip) {
      compareLoading = true;
      engine.itemTooltip({ itemId: effectiveCompare.itemId }).then((r) => {
        compareTooltip = r;
        compareLoading = false;
      }).catch(() => { compareTooltip = null; compareLoading = false; });
    } else if (!effectiveCompare) {
      compareTooltip = null;
      compareLoading = false;
    }
  });

  function currentCompareSlot(): string | null {
    if (!effectiveCompare) return null;
    const item = equippedItems.find((i) => i.id === effectiveCompare.itemId);
    return item ? item.slot : null;
  }

  function pickSlot(slot: string) {
    const item = equippedItems.find((i) => i.slot === slot);
    if (item) {
      locale.setComparisonTarget({ itemId: item.id, generation: 0, rev: 0 });
    }
    slotPickerOpen = false;
  }

  function clearCompare() {
    locale.setComparisonTarget(null);
    compareTooltip = null;
  }
</script>

{#if tt.header}
  <div class="tooltip-wrap" class:comparing={effectiveCompare !== null}>
    <ItemFrame lines={tt.lines} header={tt.header} runic={tt.runic} uniqueGem={tt.uniqueGem} itemArt={art ? tt.itemArt : undefined} />
    {#if effectiveCompare && compareTooltip}
      <div class="compare-panel">
        {#if shiftHeld}
          <div class="compare-shift-hint">{m.items_compare_shift_hint()}</div>
        {/if}
        {#if compareTooltip.header}
          <ItemFrame lines={compareTooltip.lines} header={compareTooltip.header} runic={compareTooltip.runic} uniqueGem={compareTooltip.uniqueGem} itemArt={compareTooltip.itemArt} />
        {:else}
          <div class="plain">
            {#each compareTooltip.lines as l}
              {#if l.sep}<div class="sep"></div>
              {:else}<div class="line" class:center={l.center} style={lineStyle(l)}><PobText text={l.text} /></div>{/if}
            {/each}
          </div>
        {/if}
      </div>
    {/if}
    {#if shiftHeld && effectiveCompare}
      <div class="compare-slot-picker" class:open={slotPickerOpen}>
        <button class="compare-slot-btn" onclick={() => (slotPickerOpen = !slotPickerOpen)}>
          {currentCompareSlot() ?? "—"}
        </button>
        {#if slotPickerOpen}
          <div class="compare-slot-list">
            {#each slots as s}
              <button class="compare-slot-item" class:active={s.slot === currentCompareSlot()} onclick={() => pickSlot(s.slot)}>{s.label}</button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </div>
{:else}
  <div class="plain tooltip-wrap" class:comparing={effectiveCompare !== null}>
    {#each tt.lines as l}
      {#if l.sep}<div class="sep"></div>
      {:else}<div class="line" class:center={l.center} style={lineStyle(l)}><PobText text={l.text} /></div>{/if}
    {/each}
    {#if effectiveCompare && compareTooltip}
      <div class="compare-panel">
        {#if shiftHeld}
          <div class="compare-shift-hint">{m.items_compare_shift_hint()}</div>
        {/if}
        {#each compareTooltip.lines as l}
          {#if l.sep}<div class="sep"></div>
          {:else}<div class="line" class:center={l.center} style={lineStyle(l)}><PobText text={l.text} /></div>{/if}
        {/each}
      </div>
    {/if}
    {#if shiftHeld && effectiveCompare}
      <div class="compare-slot-picker" class:open={slotPickerOpen}>
        <button class="compare-slot-btn" onclick={() => (slotPickerOpen = !slotPickerOpen)}>
          {currentCompareSlot() ?? "—"}
        </button>
        {#if slotPickerOpen}
          <div class="compare-slot-list">
            {#each slots as s}
              <button class="compare-slot-item" class:active={s.slot === currentCompareSlot()} onclick={() => pickSlot(s.slot)}>{s.label}</button>
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  </div>
{/if}

<style>
  .tooltip-wrap {
    display: flex;
    gap: 12px;
    align-items: flex-start;
  }
  .plain {
    padding: 10px 12px;
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    background: var(--bg-1);
    line-height: 1.45;
  }
  .line {
    color: var(--fg-1);
    white-space: pre-wrap;
  }
  .center {
    text-align: center;
  }
  .sep {
    height: 1px;
    background: var(--line-1);
    margin: 6px 0;
  }
  .compare-panel {
    max-width: 450px;
    min-width: 200px;
    padding: 10px 12px;
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    background: color-mix(in srgb, var(--bg-1) 85%, transparent);
    line-height: 1.45;
    overflow-wrap: anywhere;
  }
  .compare-shift-hint {
    font-size: 10px;
    color: var(--fg-2);
    margin-bottom: 6px;
    text-transform: uppercase;
    letter-spacing: 0.5px;
  }
  .compare-slot-picker {
    margin-top: 8px;
    font-size: 11px;
    color: var(--fg-1);
  }
  .compare-slot-btn {
    background: var(--bg-2);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    color: var(--fg-0);
    padding: 2px 8px;
    cursor: pointer;
    font: inherit;
  }
  .compare-slot-btn:hover {
    background: var(--bg-hover);
  }
  .compare-slot-list {
    position: absolute;
    margin-top: 4px;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-pop);
    z-index: 1001;
    min-width: 140px;
  }
  .compare-slot-item {
    width: 100%;
    text-align: left;
    background: none;
    border: 0;
    border-bottom: 1px solid var(--line-0);
    color: var(--fg-1);
    padding: 4px 8px;
    cursor: pointer;
    font: inherit;
    font-size: 11px;
  }
  .compare-slot-item:last-child { border-bottom: 0; }
  .compare-slot-item:hover { background: var(--bg-hover); }
  .compare-slot-item.active { color: var(--focus); background: color-mix(in srgb, var(--focus) 12%, transparent); }
  .compare-slot-item.active::after { content: " ✔"; }
</style>
