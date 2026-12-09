<script lang="ts">
  import PaneNode from "$lib/components/PaneNode.svelte";
  import PaneStack from "$lib/components/PaneStack.svelte";
  import { isStack, minSize, type Node, type Page, type Path, type Split } from "$lib/layout";
  import { layout } from "$lib/state/layout.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { modKey, shortcutLabel } from "$lib/keys";
  import { m } from "$lib/paraglide/messages";

  let { page, node, path }: { page: Page; node: Node; path: Path } = $props();

  const SNAP_PX = 8;
  const FRACTIONS = [1 / 4, 1 / 3, 1 / 2, 2 / 3, 3 / 4];

  let splitEl = $state<HTMLDivElement | null>(null);
  let boxWidth = $state(0);
  let boxHeight = $state(0);
  const fit = $derived.by(() => {
    if (isStack(node)) return 1;
    const need = node.children.reduce((sum, child) => sum + minSize(child, node.split), 0);
    const room = (node.split === "row" ? boxWidth : boxHeight) - (node.children.length - 1);
    return room > 0 && need > room ? room / need : 1;
  });
  let resizing = $state(-1);
  let snapped = $state(false);

  function grab(e: PointerEvent, split: Split, at: number) {
    if (e.button !== 0 || !splitEl) return;
    e.preventDefault();
    const row = split.split === "row";
    const cells = [...splitEl.children].filter((c) => c.classList.contains("cell")) as HTMLElement[];
    const px = cells.map((c) => (row ? c.getBoundingClientRect().width : c.getBoundingClientRect().height));
    const mins = split.children.map((c) => minSize(c, split.split) * fit);
    const pair = px[at - 1] + px[at];
    const handle = e.currentTarget as HTMLElement;
    const centre = (el: Element) => {
      const r = el.getBoundingClientRect();
      return row ? r.left + r.width / 2 : r.top + r.height / 2;
    };
    const origin = centre(handle);
    const grip = (row ? e.clientX : e.clientY) - origin;
    const low = origin + Math.min(mins[at - 1], pair / 2) - px[at - 1];
    const high = origin + pair - Math.min(mins[at], pair / 2) - px[at - 1];
    const box = splitEl.getBoundingClientRect();
    const from = row ? box.left : box.top;
    const length = row ? box.width : box.height;
    const host = splitEl.closest(".host") ?? document;
    const lines = [...host.querySelectorAll<HTMLElement>(".divider")].filter((d) => d !== handle && d.getAttribute("aria-orientation") === handle.getAttribute("aria-orientation"));
    const targets = [
      ...FRACTIONS.map((f) => ({ at: from + f * length, line: null as HTMLElement | null })),
      { at: origin + pair / 2 - px[at - 1], line: null },
      ...lines.map((line) => ({ at: centre(line), line })),
    ].filter((t) => t.at >= low && t.at <= high);
    let mate: HTMLElement | null = null;
    handle.setPointerCapture(e.pointerId);
    resizing = at;
    const sizesAt = (ev: PointerEvent) => {
      let pos = (row ? ev.clientX : ev.clientY) - grip;
      const near = ui.snapDividers !== modKey(ev) ? targets.filter((t) => Math.abs(t.at - pos) <= SNAP_PX).sort((a, b) => Math.abs(a.at - pos) - Math.abs(b.at - pos))[0] : undefined;
      if (near) pos = near.at;
      snapped = !!near;
      if (mate !== (near?.line ?? null)) {
        mate?.classList.remove("snapmate");
        mate = near?.line ?? null;
        mate?.classList.add("snapmate");
      }
      const a = Math.min(Math.max(px[at - 1] + pos - origin, Math.min(mins[at - 1], pair / 2)), pair - Math.min(mins[at], pair / 2));
      const next = [...px];
      next[at - 1] = a;
      next[at] = pair - a;
      const total = next.reduce((s, v) => s + v, 0);
      return next.map((v) => v / total);
    };
    const onMove = (ev: PointerEvent) => layout.resize(page, path, sizesAt(ev), false);
    const onUp = (ev: PointerEvent) => {
      handle.removeEventListener("pointermove", onMove);
      handle.removeEventListener("pointerup", onUp);
      handle.removeEventListener("pointercancel", onUp);
      const sizes = sizesAt(ev);
      resizing = -1;
      snapped = false;
      mate?.classList.remove("snapmate");
      layout.resize(page, path, sizes, true);
    };
    handle.addEventListener("pointermove", onMove);
    handle.addEventListener("pointerup", onUp);
    handle.addEventListener("pointercancel", onUp);
  }

  function nudge(e: KeyboardEvent, split: Split, at: number) {
    const row = split.split === "row";
    const back = row ? "ArrowLeft" : "ArrowUp";
    const fwd = row ? "ArrowRight" : "ArrowDown";
    if (e.key !== back && e.key !== fwd) return;
    e.preventDefault();
    const step = (e.key === fwd ? 1 : -1) * 0.02;
    const sizes = [...split.sizes];
    const pair = sizes[at - 1] + sizes[at];
    sizes[at - 1] = Math.min(Math.max(sizes[at - 1] + step, pair * 0.1), pair * 0.9);
    sizes[at] = pair - sizes[at - 1];
    layout.resize(page, path, sizes, true);
  }
</script>

{#if isStack(node)}
  <PaneStack {page} {node} {path} />
{:else}
  {@const split = node}
  <div class="split" class:row={split.split === "row"} bind:this={splitEl} bind:clientWidth={boxWidth} bind:clientHeight={boxHeight}>
    {#each split.children as child, i (i)}
      {#if i > 0}
        <div
          class="divider"
          class:edit={layout.editing}
          class:on={resizing === i}
          class:snap={resizing === i && snapped}
          title={m.layout_resize_hint({ key: shortcutLabel("Mod") })}
          role="slider"
          tabindex="0"
          aria-orientation={split.split === "row" ? "horizontal" : "vertical"}
          aria-label={m.layout_resize()}
          aria-valuenow={Math.round((split.sizes[i - 1] / (split.sizes[i - 1] + split.sizes[i])) * 100)}
          aria-valuemin={10}
          aria-valuemax={90}
          onpointerdown={(e) => grab(e, split, i)}
          onkeydown={(e) => nudge(e, split, i)}
        ></div>
      {/if}
      <div class="cell" style:flex-grow={split.sizes[i]} style:min-width={split.split === "row" ? `${Math.floor(minSize(child, "row") * fit)}px` : null} style:min-height={split.split === "column" ? `${Math.floor(minSize(child, "column") * fit)}px` : null}>
        <PaneNode {page} node={child} path={[...path, i]} />
      </div>
    {/each}
  </div>
{/if}

<style>
  .split {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .split.row {
    flex-direction: row;
  }
  .cell {
    flex-basis: 0;
    flex-shrink: 1;
    display: flex;
    min-width: 0;
    min-height: 0;
  }
  .divider {
    flex: none;
    position: relative;
    z-index: 1;
    background: var(--line-1);
  }
  .row > .divider {
    width: 1px;
  }
  .split:not(.row) > .divider {
    height: 1px;
  }
  .divider.edit {
    background: var(--line-2);
  }
  .divider::after {
    content: "";
    position: absolute;
    inset: -4px 0;
  }
  .row > .divider::after {
    inset: 0 -4px;
    cursor: col-resize;
  }
  .split:not(.row) > .divider::after {
    cursor: row-resize;
  }
  .divider:hover,
  .divider.on,
  .divider:focus-visible {
    background: var(--focus);
    outline: none;
  }
  .divider.snap,
  .divider:global(.snapmate) {
    background: var(--focus);
    box-shadow: 0 0 0 1px var(--focus);
  }
</style>
