<script lang="ts" generics="C extends string">
  import { tick, type Snippet } from "svelte";
  import { flip } from "svelte/animate";
  import type { Side } from "$lib/card-columns";
  import type { CardLayout } from "$lib/state/card-layout.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { sortDrag, type SortZone } from "$lib/sortable";
  import { m } from "$lib/paraglide/messages";
  import CardHead from "./CardHead.svelte";
  import Icon from "./Icon.svelte";

  type Head = { title: string; sum?: string; minHeight?: number };

  let {
    layout,
    cards,
    body,
    actions = {},
    ondragstart,
  }: {
    layout: CardLayout<C>;
    /** The cards on screen; one left out keeps its place until it comes back. */
    cards: Partial<Record<C, Head>>;
    body: Snippet<[C]>;
    actions?: Partial<Record<C, Snippet>>;
    ondragstart?: () => void;
  } = $props();

  const GAP = 8;
  const EDGE: Record<Side, string> = { left: "edge:left", right: "edge:right" };
  const SIDES: Side[] = ["left", "right"];

  let width = $state(0);
  let root = $state<HTMLDivElement>();
  const colEls = $state<Record<string, HTMLDivElement | undefined>>({});
  const edgeEls = $state<Partial<Record<Side, HTMLDivElement>>>({});
  let origin = $state<string>();
  let ghost = $state<{ x: number; y: number; width: number } | null>(null);
  let resizing = $state<string | null>(null);

  const hidden = $derived((Object.keys(layout.specs) as C[]).filter((id) => !cards[id]));
  const columns = $derived(
    layout.columns
      .map((col) => ({ ...col, cards: col.cards.filter((id) => cards[id]) }))
      .filter((col) => col.cards.length > 0 || (layout.dragging !== null && col.id === origin)),
  );

  // An emptied column keeps the width its card gave it, so the page holds still until the drop.
  const tracks = $derived(layout.tracks(columns.map((col) => (col.cards.length || layout.dragging === null ? col : { ...col, cards: [layout.dragging] }))));

  function canSplit(id: C, side: Side): boolean {
    const end = side === "left" ? columns[0] : columns[columns.length - 1];
    if (!end?.cards.some((c) => c !== id)) return false;
    const others = columns.map((col) => col.cards.filter((c) => c !== id)).filter((ids) => ids.length);
    return others.reduce((sum, ids) => sum + layout.minWidth(ids) + GAP, layout.minWidth([id])) <= width;
  }

  function startDrag(e: PointerEvent, id: C) {
    const start = (e.currentTarget as HTMLElement).closest<HTMLElement>("[data-sort]")!.offsetWidth;
    sortDrag<string>(e, {
      id,
      zones: () => [
        ...SIDES.map((side): SortZone<string> => ({ column: EDGE[side], el: edgeEls[side], edge: true })),
        ...columns.map((col): SortZone<string> => ({ column: col.id, el: colEls[col.id] })),
      ],
      scroller: () => colEls[layout.columnOf(id)],
      move: (to, index) => {
        const side = SIDES.find((s) => EDGE[s] === to);
        if (side) layout.split(id, side, origin);
        else layout.place(id, to, index, hidden, origin);
      },
      follow: (x, y) => (ghost = { x, y, width: Math.min(start, 380) }),
      onstart: () => {
        origin = layout.columnOf(id);
        layout.dragging = id;
        ondragstart?.();
      },
      onend: () => {
        layout.dragging = null;
        ghost = null;
        layout.save();
      },
    });
  }

  async function nudge(e: KeyboardEvent, id: C) {
    if (!e.altKey || !e.key.startsWith("Arrow")) return;
    e.preventDefault();
    const before = layout.columns;
    const at = columns.findIndex((col) => col.cards.includes(id));
    const index = columns[at].cards.indexOf(id);
    if (e.key === "ArrowUp" && index > 0) layout.place(id, columns[at].id, index - 1, hidden);
    else if (e.key === "ArrowDown") layout.place(id, columns[at].id, index + 1, hidden);
    else if (e.key === "ArrowLeft" || e.key === "ArrowRight") {
      const side: Side = e.key === "ArrowLeft" ? "left" : "right";
      const next = columns[at + (side === "left" ? -1 : 1)];
      if (next) layout.place(id, next.id, index, hidden);
      else if (canSplit(id, side)) layout.split(id, side);
    }
    if (layout.columns === before) return;
    layout.save();
    await tick();
    root?.querySelector<HTMLElement>(`[data-sort="${id}"] .cardhead`)?.focus();
  }

  const measure = () => new Map(columns.map((col) => [col.id, colEls[col.id]?.offsetWidth ?? col.width]));

  function dragDivider(e: PointerEvent, i: number) {
    if (e.button !== 0) return;
    const grip = e.currentTarget as HTMLElement;
    const [left, right] = [columns[i], columns[i + 1]];
    const measured = measure();
    const from = e.clientX;
    grip.setPointerCapture(e.pointerId);
    resizing = left.id;
    const move = (ev: PointerEvent) => layout.resize(measured, left, right, ev.clientX - from);
    const end = () => {
      resizing = null;
      layout.save();
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", end);
      grip.removeEventListener("pointercancel", end);
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", end);
    grip.addEventListener("pointercancel", end);
  }

  function nudgeDivider(e: KeyboardEvent, i: number) {
    const dir = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!dir) return;
    e.preventDefault();
    layout.resize(measure(), columns[i], columns[i + 1], dir * (e.shiftKey ? 40 : 12));
    layout.save();
  }
</script>

<div
  class={["cols hscroll", { sorting: layout.dragging !== null, resizing: resizing !== null }]}
  bind:this={root}
  bind:clientWidth={width}
  style:grid-template-columns={tracks}
>
  {#each columns as col, i (col.id)}
    <div class="lane">
      <div class="col scroll-hint" {@attach scrollHint} {@attach keepScroll(`cards:${col.id}`)} bind:this={colEls[col.id]}>
        {#each col.cards as id (id)}
          {const head = $derived(cards[id]!)}
          {const open = $derived(layout.isOpen(id))}
          <section
            class={[
              "card",
              open && layout.dragging !== id ? layout.specs[id].size : "folded",
              { mark: layout.dragging === id, shared: col.cards.some((c) => c !== id && layout.specs[c].size === "fill" && layout.bodyShown(c)) },
            ]}
            data-sort={id}
            style:--card-min={head.minHeight === undefined ? null : `${head.minHeight}px`}
            animate:flip={{ duration: 200 }}
          >
            {#snippet sum()}<span class="num sum">{head.sum}</span>{/snippet}
            <CardHead
              {open}
              sortable
              onclick={() => layout.toggle(id)}
              onpointerdown={(e) => startDrag(e, id)}
              onkeydown={(e) => nudge(e, id)}
              extra={head.sum ? sum : undefined}
              actions={open ? actions[id] : undefined}
            >
              {#snippet name()}{head.title}{/snippet}
            </CardHead>
            {#if layout.bodyShown(id)}
              <div class="cardbody">{@render body(id)}</div>
            {/if}
          </section>
        {:else}
          <div class="vacant">{m.ov_drop_here()}</div>
        {/each}
      </div>
      {#if i < columns.length - 1 && layout.dragging === null}
        {const next = $derived(columns[i + 1])}
        <div
          class={["divider", { dragging: resizing === col.id }]}
          role="slider"
          aria-label={m.layout_resize()}
          aria-valuenow={Math.round((col.width / (col.width + next.width)) * 100)}
          aria-valuemin={0}
          aria-valuemax={100}
          tabindex="0"
          title={m.items_resize_title()}
          onpointerdown={(e) => dragDivider(e, i)}
          onkeydown={(e) => nudgeDivider(e, i)}
          ondblclick={() => layout.resetWidths()}
        ></div>
      {/if}
    </div>
  {/each}
  {#if layout.dragging !== null}
    {#each SIDES as side (side)}
      {#if canSplit(layout.dragging, side)}
        <div class="edge {side}" bind:this={edgeEls[side]}><Icon name="plus" size={12} /></div>
      {/if}
    {/each}
  {/if}
</div>

{#if ghost && layout.dragging !== null}
  <div class="ghost" aria-hidden="true" style:width="{ghost.width}px" style:transform="translate({ghost.x}px, {ghost.y}px)">
    <Icon name="dots-six-vertical" size={9} />{cards[layout.dragging]?.title}
  </div>
{/if}

<style>
  .cols {
    position: relative;
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-rows: minmax(0, 1fr);
    gap: var(--gap);
    overflow-x: auto;
    overflow-y: hidden;
  }
  .sorting {
    cursor: grabbing;
    user-select: none;
  }
  .sorting .cardbody {
    pointer-events: none;
  }
  .resizing {
    cursor: col-resize;
    user-select: none;
  }
  .lane {
    position: relative;
    min-width: 0;
    min-height: 0;
  }
  .col {
    position: relative;
    height: 100%;
    display: flex;
    flex-direction: column;
    gap: var(--gap);
    overflow-y: auto;
  }
  .col.scroll-hint::after {
    margin-top: calc(-40px - var(--gap));
  }
  .card {
    flex: none;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    min-width: 0;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
    overflow: hidden;
  }
  .card.list {
    flex: 0 1 auto;
    min-height: var(--card-min, 240px);
  }
  .card.list.shared {
    max-height: calc(50% - var(--gap));
  }
  .card.fill {
    flex: 1 1 0;
    min-height: max(260px, 50%);
  }
  .card.mark {
    border-style: dashed;
    border-color: var(--focus);
    background: color-mix(in oklab, var(--focus) 8%, transparent);
  }
  .card.mark > :global(*) {
    visibility: hidden;
  }
  .cardbody {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .sum {
    color: var(--fg-2);
  }
  .vacant {
    display: grid;
    place-items: center;
    flex: 1;
    padding: 8px;
    border: 1px dashed var(--line-2);
    border-radius: var(--r-2);
    color: var(--fg-3);
    font-size: var(--fs-xs);
    text-align: center;
  }
  .divider {
    position: absolute;
    top: 0;
    bottom: 0;
    right: calc(-1 * var(--gap));
    width: var(--gap);
    z-index: 2;
    cursor: col-resize;
    touch-action: none;
  }
  .divider:hover::after,
  .divider:focus-visible::after,
  .divider.dragging::after {
    content: "";
    position: absolute;
    inset: 0 3px;
    border-radius: 1px;
    background: var(--focus);
  }
  .divider:focus-visible {
    outline: none;
  }
  .edge {
    position: absolute;
    z-index: 3;
    top: 0;
    bottom: 0;
    width: 28px;
    display: grid;
    place-items: center;
    border: 1px dashed color-mix(in oklab, var(--focus) 55%, var(--line-2));
    border-radius: var(--r-2);
    background: color-mix(in oklab, var(--focus) 6%, var(--bg-0));
    color: var(--focus);
    pointer-events: none;
  }
  .edge.left {
    left: 0;
  }
  .edge.right {
    right: 0;
  }
  .ghost {
    position: fixed;
    top: 0;
    left: 0;
    z-index: 60;
    display: flex;
    align-items: center;
    gap: 3px;
    height: 32px;
    padding: 0 12px 0 3px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    background: var(--bg-2);
    color: var(--fg-0);
    font-size: var(--fs-md);
    font-weight: 600;
    white-space: nowrap;
    box-shadow: var(--shadow-pop);
    pointer-events: none;
    will-change: transform;
  }
  .ghost :global(svg) {
    color: var(--fg-3);
  }
</style>
