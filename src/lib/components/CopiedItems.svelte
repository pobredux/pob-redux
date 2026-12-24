<script module lang="ts">
  import { copiedItems } from "$lib/state/copied-items.svelte";
  import { m } from "$lib/paraglide/messages";

  export { collectItemsButton, collectItemsStatus };

  export function copiedItemsCard(row: number) {
    return copiedItems.watching || copiedItems.error || copiedItems.items.length
      ? { title: m.copied_items_title(), sum: String(copiedItems.items.length), minHeight: 32 + Math.min(Math.max(copiedItems.items.length, 2), 8) * row }
      : undefined;
  }

  export function copiedItemsActions() {
    return copiedItems.items.length ? clearButton : undefined;
  }
</script>

<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { engine, type Tooltip } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";

  let {
    showTip,
    hideTip,
    rarityColor,
    onopen,
  }: {
    showTip: (e: MouseEvent, key: string, fetch: () => Promise<Tooltip>) => void;
    hideTip: () => void;
    rarityColor: Record<string, string>;
    onopen: (text: string) => void;
  } = $props();
</script>

{#snippet collectItemsButton()}
  <button class={["btn", "sm", { on: copiedItems.watching }]} aria-pressed={copiedItems.watching} title={m.copied_items_collect_title()} onclick={() => copiedItems.toggle()}>
    {#if copiedItems.watching}<span class="live" aria-hidden="true"></span>{/if}{m.copied_items_collect()}
  </button>
{/snippet}

{#snippet clearButton()}
  <button class="btn sm ghost" onclick={() => copiedItems.remove()}>{m.copied_items_clear()}</button>
{/snippet}

{#snippet collectItemsStatus()}
  {#if copiedItems.watching}
    <span class="seg collect" title={m.copied_items_status_title()}><span class="dot pulse"></span>{m.copied_items_status({ count: copiedItems.items.length })}</span>
  {/if}
{/snippet}

{#if copiedItems.error}<div class="alert err small" role="alert">{m.copied_items_collect_failed({ error: copiedItems.error })}</div>{/if}
<div class="scroll scroll-hint" {@attach scrollHint} {@attach keepScroll("items:copied")}>
  {#each copiedItems.items as it (it.id)}
    <div
      class="item"
      role="note"
      title={it.kind === "game" ? m.copied_items_game_title() : undefined}
      onmouseenter={it.kind === "game" ? undefined : (e) => showTip(e, `c${it.id}:${build.rev}`, () => engine.itemTooltip({ raw: it.text }))}
      onmouseleave={hideTip}
    >
      {#if it.kind === "game"}
        <span class="iname" style:color={rarityColor[it.rarity ?? ""] ?? "var(--fg-1)"}>{gameLocale.itemName(it.name, it.rarity)}{#if it.stack != null}<span class="dim">{` ×${it.stack}`}</span>{/if}</span>
      {:else}
        <button class="iname" style:color={rarityColor[it.rarity ?? ""] ?? "var(--fg-1)"} title={m.copied_items_open_title()} onclick={() => onopen(it.text)}>{gameLocale.itemName(it.name, it.rarity)}</button>
      {/if}
      <span class="itag dim">{it.base ? gameLocale.base(it.base) : ""}</span>
      <span class="iops">
        <button class="mini x" title={m.copied_items_remove()} aria-label={m.copied_items_remove()} onclick={() => copiedItems.remove(it.id)}>✕</button>
      </span>
    </div>
  {/each}
  {#if copiedItems.watching && copiedItems.items.length === 0}
    <div class="dim small pad">{m.copied_items_empty()}</div>
  {/if}
</div>

<style>
  /* Copies of the ItemsView and StatusBar rules these elements used there. */
  .live {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
    animation: pulse 1.6s ease-in-out infinite;
  }
  .seg {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 0 10px;
    border-right: 1px solid var(--line-0);
    white-space: nowrap;
  }
  .collect {
    border-left: 1px solid var(--line-0);
  }
  .dot {
    width: 6px;
    height: 6px;
    border-radius: 50%;
    background: var(--ok);
  }
  .pulse {
    animation: pulse 1.2s ease-in-out infinite;
  }
  .alert {
    flex: none;
    padding: 7px 12px;
    border: 1px solid color-mix(in oklab, var(--bad) 45%, var(--line-1));
    border-radius: var(--r-2);
    background: var(--bg-1);
  }
  .err {
    color: var(--bad);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .pad {
    padding: 10px 12px;
  }
  .scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }
  .item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    position: relative;
    gap: 10px;
    height: 27px;
    padding: 0 10px 0 14px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .item:last-child {
    border-bottom: 0;
  }
  .item:hover {
    background: var(--bg-2);
  }
  .iname {
    appearance: none;
    border: 0;
    background: none;
    padding: 0;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-arrow, default);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .itag {
    font-size: var(--fs-2xs);
    white-space: nowrap;
  }
  .iops {
    display: none;
    gap: 4px;
  }
  .item:is(:hover, :focus-within) .iops {
    display: inline-flex;
  }
  .item:is(:hover, :focus-within) .itag {
    display: none;
  }
  .mini {
    appearance: none;
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    color: var(--fg-2);
    font-size: var(--fs-2xs);
    height: 18px;
    padding: 0 6px;
    cursor: var(--cursor-pointer, pointer);
    border-radius: 3px;
  }
  .mini:hover {
    color: var(--fg-0);
  }
  .mini.x:hover {
    color: var(--bad);
  }
</style>
