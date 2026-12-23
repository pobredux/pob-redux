<script lang="ts">
  import { engine, type GemInfo, type SocketGroup } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { moved } from "$lib/gem-order";
  import Icon from "$lib/components/Icon.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import { m } from "$lib/paraglide/messages";

  let { groups, art }: { groups: SocketGroup[]; art: (gem: GemInfo) => string | undefined } = $props();

  interface Row {
    key: string;
    group: number;
    gem: GemInfo;
    skill: string | null;
  }
  const nameOf = (gem: GemInfo) => gameLocale.gem(gem.name ?? gem.nameSpec ?? "?");
  const rows = $derived<Row[]>(
    groups.flatMap((g) => {
      const active = g.gems.find((x) => !x.support);
      const own = g.gems.filter((x) => x.index !== 1 || !(g.source || g.grantedBy));
      return own.map((gem) => ({ key: `${g.index}.${gem.index}`, group: g.index, gem, skill: gem.support && active ? nameOf(active) : null }));
    }),
  );
  const placed = $derived(rows.filter((r) => r.gem.pickup).sort((a, b) => a.gem.pickup! - b.gem.pickup!));
  const rest = $derived(rows.filter((r) => !r.gem.pickup));

  let listEl = $state<HTMLElement>();
  let drag = $state<{ from: number; to: number } | null>(null);
  const shown = $derived(drag ? moved(placed, drag.from, drag.to) : placed);

  const save = (list: Row[]) => build.run(() => engine.setGemOrder(list.map((r) => ({ group: r.group, gem: r.gem.index }))));

  function onDown(e: PointerEvent, from: number) {
    if (e.button !== 0 || build.busy > 0) return;
    e.preventDefault();
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { from, to: from };
  }
  function onMove(e: PointerEvent) {
    if (!drag || !listEl) return;
    const box = listEl.getBoundingClientRect();
    const to = Math.floor(((e.clientY - box.top) / box.height) * placed.length);
    drag.to = Math.max(0, Math.min(placed.length - 1, to));
  }
  async function onUp() {
    if (!drag) return;
    const { from, to } = drag;
    if (from !== to) await save(moved(placed, from, to));
    drag = null;
  }
</script>

{#snippet label(r: Row)}
  {const icon = $derived(art(r.gem))}
  <span class="art">{#if icon}<img src={icon} alt="" />{/if}</span>
  <span class="name"><PobText text={(r.gem.color ?? "^7") + nameOf(r.gem)} />{#if r.skill}<span class="dim small">{r.skill}</span>{/if}</span>
{/snippet}

<div class="order">
  <div class="head">
    <span class="dim">{m.skills_order_hint()}</span>
    {#if placed.length}
      <button class="btn sm ghost" disabled={build.busy > 0} onclick={() => save([])}>{m.skills_order_clear()}</button>
    {/if}
  </div>
  {#if placed.length}
    <ol bind:this={listEl}>
      {#each shown as r, i (r.key)}
        <li class={{ held: drag?.to === i }}>
          <span class="grip" role="presentation" onpointerdown={(e) => onDown(e, i)} onpointermove={onMove} onpointerup={onUp} onpointercancel={() => (drag = null)}><Icon name="dots-six-vertical" size={14} /></span>
          <span class="place num">{i + 1}</span>
          {@render label(r)}
          <button class="btn sm ghost icon" title={m.common_move_up()} aria-label={m.common_move_up()} disabled={i === 0 || build.busy > 0} onclick={() => save(moved(placed, i, i - 1))}><Icon name="arrow-up" size={12} /></button>
          <button class="btn sm ghost icon" title={m.common_move_down()} aria-label={m.common_move_down()} disabled={i === placed.length - 1 || build.busy > 0} onclick={() => save(moved(placed, i, i + 1))}><Icon name="arrow-down" size={12} /></button>
          <button class="btn sm ghost icon" title={m.common_remove()} aria-label={m.common_remove()} disabled={build.busy > 0} onclick={() => save(placed.filter((x) => x !== r))}><Icon name="x" size={12} /></button>
        </li>
      {/each}
    </ol>
  {/if}
  {#if rest.length}
    <div class="head">
      <span>{m.skills_order_rest()}</span>
      <button class="btn sm ghost" disabled={build.busy > 0} onclick={() => save([...placed, ...rest])}>{m.skills_order_add_all()}</button>
    </div>
    <div class="rest">
      {#each rest as r (r.key)}
        <button class="add" disabled={build.busy > 0} onclick={() => save([...placed, r])}>{@render label(r)}<Icon name="plus" size={12} /></button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .order {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 640px;
    padding: 12px;
    font-size: var(--fs-sm);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    min-height: 26px;
  }
  ol {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li,
  .add {
    display: flex;
    align-items: center;
    gap: 8px;
    width: 100%;
    min-height: 32px;
    padding: 3px 4px;
    border: 0;
    border-bottom: 1px solid var(--line-0);
  }
  li.held {
    background: var(--bg-active);
  }
  .add {
    appearance: none;
    background: none;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .add:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .grip {
    display: grid;
    color: var(--fg-3);
    cursor: grab;
    touch-action: none;
  }
  .place {
    min-width: 22px;
    color: var(--fg-2);
    text-align: right;
  }
  .art {
    flex: none;
    width: 20px;
    height: 20px;
  }
  .art img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .name {
    display: flex;
    flex: 1;
    align-items: baseline;
    gap: 8px;
    min-width: 0;
  }
</style>
