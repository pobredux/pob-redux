<script lang="ts">
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import ModulePicker from "$lib/components/ModulePicker.svelte";
  import type { MenuItem } from "$lib/components/MoreMenu.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import PaneNode from "$lib/components/PaneNode.svelte";
  import ItemsView from "$lib/views/ItemsView.svelte";
  import ViewHost from "$lib/components/ViewHost.svelte";
  import { modules, parseId, type Page, type PageView } from "$lib/layout";
  import { build } from "$lib/state/build.svelte";
  import { layout } from "$lib/state/layout.svelte";
  import { providePageDrag } from "$lib/state/page-drag.svelte";
  import { tabList } from "$lib/state/tabs.svelte";
  import { m } from "$lib/paraglide/messages";

  let { page, fallback = null }: { page: Page | null; fallback?: PageView | null } = $props();

  const drag = providePageDrag();
  const labels = $derived(Object.fromEntries(tabList().map((t) => [t.id, t.label])) as Record<string, string>);
  const empty = $derived(!page || !modules(page.root).length);
  const itemCards = $derived(!!page && modules(page.root).some((id) => parseId(id).owner === "items"));
  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);

  function openPicker(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    if (page) layout.picker = { x: r.left, y: r.bottom + 4, page: page.id, path: null, zone: "center" };
  }

  function emptyMenu(e: MouseEvent) {
    if (!page) return;
    e.preventDefault();
    const at = { x: e.clientX, y: e.clientY, page: page.id, path: null, zone: "center" as const };
    const pick = () => {
      layout.picker = at;
    };
    menu = { x: at.x, y: at.y, items: [{ label: m.layout_add_view(), onclick: pick }] };
  }
</script>

<div class="host" bind:this={drag.host}>
  {#if fallback}
    <div class="fallbar">
      <button class="btn sm ghost" onclick={() => layout.back()}>
        <Icon name="arrow-left" size={13} />
        {m.layout_back({ page: page ? layout.title(page) : "" })}
      </button>
      <span class="dim">{m.layout_not_on_page({ view: labels[fallback] })}</span>
    </div>
    <div class="body">
      <ViewHost view={fallback} />
    </div>
  {:else if page && !empty}
    <PaneNode {page} node={page.root} path={[]} />
    {#if itemCards && build.info}
      {#key build.info.generation}<ItemsView {page} />{/key}
    {/if}
  {:else}
    <div class="empty" role="presentation" oncontextmenu={emptyMenu}>
      <p>{m.layout_empty()}</p>
      {#if page}
        <button class="btn" onclick={openPicker}><Icon name="plus" size={13} />{m.layout_add_view()}</button>
      {/if}
    </div>
  {/if}
  {#if drag.target}
    {const b = $derived(drag.target.box)}
    <div class="drop" style:left="{b.x}px" style:top="{b.y}px" style:width="{b.w}px" style:height="{b.h}px"></div>
  {/if}
</div>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} label={m.layout_page_menu()} items={menu.items} onclose={() => (menu = null)} />
{/if}

{#if layout.picker && page && layout.picker.page === page.id}
  <ModulePicker x={layout.picker.x} y={layout.picker.y} {page} onpick={(id) => layout.picker && layout.place(layout.picker, id)} onclose={() => (layout.picker = null)} />
{/if}

<style>
  .host {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    position: relative;
    overflow: hidden;
  }
  .fallbar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 10px;
    height: 32px;
    padding: 0 8px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
    font-size: var(--fs-xs);
  }
  .fallbar .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .body {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    position: relative;
    container-type: inline-size;
  }
  .empty {
    flex: 1;
    display: grid;
    place-content: center;
    justify-items: center;
    gap: 12px;
    color: var(--fg-3);
    font-size: var(--fs-sm);
  }
  .empty p {
    margin: 0;
  }
  .empty .btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .drop {
    position: absolute;
    z-index: 2;
    pointer-events: none;
    border: 1px solid var(--focus);
    border-radius: var(--r-1);
    background: color-mix(in oklab, var(--focus) 14%, transparent);
    transition:
      left 80ms,
      top 80ms,
      width 80ms,
      height 80ms;
  }
  @media (prefers-reduced-motion: reduce) {
    .drop {
      transition: none;
    }
  }
</style>
