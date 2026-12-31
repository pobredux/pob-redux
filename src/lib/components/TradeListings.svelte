<script lang="ts">
  import { engine, type Tooltip, type TradeResult } from "$lib/engine.svelte";
  import { formatNumber } from "$lib/i18n/format";
  import { m } from "$lib/paraglide/messages";
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import { whispers } from "$lib/trade-listing";

  let {
    results,
    slot,
    picked = null,
    open,
    onpick,
    onopen,
    onimport,
    oncontact,
  }: {
    results: TradeResult[];
    slot: string | null;
    /** `index` of the listing counted in a total; leave it out where nothing is totalled. */
    picked?: number | null;
    open: number | null;
    onpick?: (result: TradeResult) => void;
    onopen: (index: number | null) => void;
    onimport: (result: TradeResult) => void;
    oncontact: (result: TradeResult) => void;
  } = $props();

  const rarityColor: Record<string, string> = {
    UNIQUE: "var(--c-unique)",
    RARE: "var(--c-rare)",
    MAGIC: "var(--c-magic)",
    NORMAL: "var(--c-normal)",
    RELIC: "var(--c-gem)",
  };

  let tip = $state<{ tt: Tooltip; x: number; y: number; width: number } | null>(null);
  let tipFor = -1;

  const signed = (value: number) => `${value >= 0 ? "+" : ""}${value.toFixed(1)}%`;
  const tone = (change: number | null) => (change === null || change === 0 ? undefined : change > 0 ? "var(--ok)" : "var(--bad)");
  const weightTotal = (result: TradeResult) => result.stats.reduce((sum, s) => sum + s.weight, 0);

  function showTip(e: MouseEvent, result: TradeResult) {
    tipFor = result.index;
    const box = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const room = box.left - 16;
    const width = Math.min(540, Math.max(320, room));
    engine
      .itemTooltip({ raw: result.raw, slotName: slot ?? undefined })
      .then((tt) => {
        if (tipFor === result.index) tip = { tt, x: Math.max(8, room - width), y: box.top, width };
      })
      .catch(() => {});
  }

  function hideTip() {
    tipFor = -1;
    tip = null;
  }
</script>

{#snippet summary(result: TradeResult)}
  <span class="lname" style:color={rarityColor[result.rarity ?? ""] ?? "var(--fg-1)"}>{gameLocale.itemName(result.name, result.rarity)}</span>
  <span class="lprice num">{formatNumber(result.amount)} {gameLocale.base(result.currency)}</span>
  <span class="lscore num" style:color={tone(result.score)} title={m.trader_score_title()}>{result.score === null ? "" : signed(result.score)}</span>
{/snippet}

{#each results as result (result.index)}
  {const isOpen = $derived(open === result.index)}
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class={["lrow", { picked: result.index === picked }]} onmouseenter={(e) => showTip(e, result)} onmouseleave={hideTip}>
    {#if onpick}
      <button class="lpick" onclick={() => onpick(result)} title={m.trader_pick_title()}>{@render summary(result)}</button>
    {:else}
      <span class="lpick">{@render summary(result)}</span>
    {/if}
    <button class="lstats" onclick={() => onopen(isOpen ? null : result.index)} aria-expanded={isOpen} title={m.trader_why_title()}>
      <span class="caret"><Icon name={isOpen ? "caret-down" : "caret-right"} size={9} /></span>
      {#each result.stats as s, j (j)}
        <span class="chip">{s.label} <span class="num" style:color={tone(s.change)}>{signed(s.change)}</span></span>
      {/each}
    </button>
    <span class="lacts">
      <button class="btn sm" onclick={() => onimport(result)} disabled={build.busy > 0} title={m.trader_import_title()}>{m.trader_import()}</button>
      <button class="btn sm ghost contact" onclick={() => oncontact(result)} title={whispers(result) ? m.trader_whisper_title() : m.trader_listing_title()}>
        {#if whispers(result)}{m.trader_whisper()}{:else}{m.trader_listing()}<Icon name="arrow-square-out" size={11} />{/if}
      </button>
    </span>
  </div>
  {#if isOpen}
    {const sum = $derived(weightTotal(result))}
    <div class="why small">
      <span class="dim">{m.trader_why_stat()}</span>
      <span class="dim">{m.trader_why_change()}</span>
      <span class="dim">{m.trader_why_weight()}</span>
      <span class="dim">{m.trader_why_counts()}</span>
      {#each result.stats as s, j (j)}
        <span>{s.label}</span>
        <span class="num" style:color={tone(s.change)}>{signed(s.change)}</span>
        <span class="num">{formatNumber(s.weight)}</span>
        <span class="num">{sum > 0 ? signed((s.change * s.weight) / sum) : "–"}</span>
      {/each}
      <span class="wsum dim">{m.trader_why_note({ total: formatNumber(sum) })}</span>
      <span class="num" style:color={tone(result.score)}>{result.score === null ? "–" : signed(result.score)}</span>
    </div>
  {/if}
{/each}

{#if tip}
  <PobTooltip lines={tip.tt.lines} header={tip.tt.header} runic={tip.tt.runic} uniqueGem={tip.tt.uniqueGem} itemArt={tip.tt.itemArt} x={tip.x} y={tip.y} width={tip.width} />
{/if}

<style>
  .lrow {
    display: flex;
    align-items: center;
    gap: 8px;
    border-radius: var(--r-1);
  }
  .lrow:hover {
    background: var(--bg-hover);
  }
  .lrow.picked {
    background: var(--bg-active);
  }
  .lpick,
  .lstats {
    display: flex;
    align-items: center;
    background: none;
    border: 0;
    padding: 3px 4px;
    font: inherit;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .lpick {
    flex: none;
    gap: 8px;
  }
  .lname {
    width: 170px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .lprice {
    width: 96px;
    text-align: right;
    white-space: nowrap;
  }
  .lscore {
    width: 58px;
    text-align: right;
  }
  .lstats {
    flex: 1;
    min-width: 0;
    flex-wrap: wrap;
    gap: 2px 10px;
    color: var(--fg-2);
  }
  .caret {
    display: inline-flex;
    color: var(--fg-3);
  }
  .chip {
    white-space: nowrap;
  }
  .lacts {
    display: flex;
    flex: none;
    gap: 6px;
    opacity: 0;
    transition: opacity 80ms linear;
  }
  .lrow:hover .lacts,
  .lrow:focus-within .lacts,
  .lrow.picked .lacts {
    opacity: 1;
  }
  .why {
    display: grid;
    grid-template-columns: minmax(0, 200px) 64px 56px 72px;
    gap: 2px 14px;
    padding: 4px 4px 8px;
  }
  .why .num {
    text-align: right;
  }
  .wsum {
    grid-column: 1 / 4;
    padding-top: 3px;
    border-top: 1px solid var(--line-0);
  }
  .wsum + .num {
    padding-top: 3px;
    border-top: 1px solid var(--line-0);
  }
  .contact {
    width: 96px;
    flex: none;
    justify-content: center;
  }
  span.lpick {
    cursor: default;
  }
</style>
