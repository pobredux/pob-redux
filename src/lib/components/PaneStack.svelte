<script lang="ts">
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ModuleHost from "$lib/components/ModuleHost.svelte";
  import type { MenuItem } from "$lib/components/MoreMenu.svelte";
  import { isTextField } from "$lib/keys";
  import { moduleMinWidth, viewOf, type ModuleId, type Page, type Path, type Stack, type Zone } from "$lib/layout";
  import { panDrag } from "$lib/pan-drag";
  import { sideHint } from "$lib/side-hint";
  import { moduleRegistry } from "$lib/modules.svelte";
  import { layout } from "$lib/state/layout.svelte";
  import { pageDrag } from "$lib/state/page-drag.svelte";
  import { m } from "$lib/paraglide/messages";

  let { page, node, path }: { page: Page; node: Stack; path: Path } = $props();

  const drag = pageDrag();
  const active = $derived(node.stack[node.active] ?? node.stack[0]);
  const view = $derived(active ? viewOf(active) : null);
  const head = $derived(layout.editing || node.stack.length > 1 || node.stack.some((id) => !id.startsWith("view.")));
  let menu = $state<{ x: number; y: number; id: ModuleId | null } | null>(null);

  const menuItems = $derived.by<MenuItem[]>(() => {
    const at = menu;
    if (!at) return [];
    const add = (zone: Zone) => () => {
      layout.picker = { x: at.x, y: at.y, page: page.id, path, zone };
    };
    const items: MenuItem[] = [
      { label: m.layout_add_here(), onclick: add("center") },
      { label: m.layout_add_right(), onclick: add("right") },
      { label: m.layout_add_below(), onclick: add("bottom") },
    ];
    const id = at.id;
    if (id) items.push({ label: m.layout_remove_view({ view: moduleRegistry.fullTitle(id) }), separator: true, onclick: () => layout.close(page, id) });
    items.push({ label: layout.editing ? m.layout_menu_done() : m.layout_menu_edit(), separator: true, onclick: () => (layout.editing = !layout.editing) });
    return items;
  });

  function openMenu(e: MouseEvent) {
    if (e.defaultPrevented) return;
    const target = e.target as HTMLElement;
    const tab = target.closest<HTMLElement>("[data-module]");
    const own = !!tab || !!target.closest(".phead") || layout.editing;
    // Text the user selected or can edit keeps the native menu, for copy and paste.
    if (!own && (isTextField(target) || !(document.getSelection()?.isCollapsed ?? true))) return;
    e.preventDefault();
    menu = { x: e.clientX, y: e.clientY, id: tab?.dataset.module ?? active ?? null };
  }

  let press: { id: ModuleId; x: number; y: number; pointer: number } | null = null;
  let dragged = false;

  function down(e: PointerEvent, id: ModuleId) {
    dragged = false;
    if (e.button !== 0 || !layout.editing) return;
    press = { id, x: e.clientX, y: e.clientY, pointer: e.pointerId };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function move(e: PointerEvent) {
    if (press?.pointer !== e.pointerId) return;
    if (!drag.moving && Math.hypot(e.clientX - press.x, e.clientY - press.y) < 4) return;
    drag.moving = press.id;
    drag.aim(e.clientX, e.clientY);
  }

  function up(e: PointerEvent) {
    const p = press;
    press = null;
    if (p?.pointer !== e.pointerId || !drag.moving) return;
    dragged = true;
    const target = drag.target;
    drag.end();
    if (target && e.type === "pointerup") layout.drop(page, p.id, target.path, target.zone);
  }

  function cancel(e: KeyboardEvent) {
    if (e.key !== "Escape" || !drag.moving) return;
    e.preventDefault();
    press = null;
    dragged = true;
    drag.end();
  }

  function claim() {
    if (view) layout.claim(view);
  }

  function openPicker(e: MouseEvent) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    layout.picker = { x: r.left, y: r.bottom + 4, page: page.id, path, zone: "center" };
  }
</script>

<section class={["pane", { editing: layout.editing }]} data-pane={path.join(".")} role="group" aria-label={active ? moduleRegistry.fullTitle(active) : m.layout_pane_menu()} oncontextmenu={openMenu}>
  {#if head}
    <div class="phead" role="tablist">
      {#each node.stack as id, i (id)}
        {const name = $derived(moduleRegistry.title(id))}
        {const full = $derived(moduleRegistry.fullTitle(id))}
        <div class={["ptab", { on: id === active, moving: drag.moving === id }]} data-module={id}>
          <button
            role="tab"
            class="plabel"
            aria-selected={id === active}
            title={layout.editing ? m.layout_drag_view({ view: full }) : full !== name ? full : undefined}
            onclick={() => {
              if (dragged) dragged = false;
              else layout.activate(page, path, i);
            }}
            onpointerdown={(e) => down(e, id)}
            onpointermove={move}
            onpointerup={up}
            onpointercancel={up}
            onkeydown={cancel}
          >
            {#if layout.editing}<Icon name="dots-six-vertical" size={12} />{/if}
            <span class="own"><Icon name={moduleRegistry.icon(id)} size={12} /></span>
            {name}
          </button>
          {#if layout.editing}
            <button class="pico" aria-label={m.layout_remove_view({ view: full })} title={m.layout_remove_view({ view: full })} onclick={() => layout.close(page, id)}>
              <Icon name="x" size={11} />
            </button>
          {/if}
        </div>
      {/each}
      {#if layout.editing}
        <button class="pico add" aria-label={m.layout_add_view()} title={m.layout_add_view()} onclick={openPicker}><Icon name="plus" size={12} /></button>
      {/if}
    </div>
  {/if}
  <div class="pwrap side-hint">
    <div class="pbody hscroll" inert={layout.editing} onpointerdowncapture={claim} onfocusin={claim} {@attach panDrag} {@attach sideHint}>
      <div class="pfit" style:min-width="{active ? moduleMinWidth(active) : 0}px">
        {#if active}<ModuleHost id={active} />{/if}
      </div>
    </div>
  </div>
</section>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} label={m.layout_pane_menu()} items={menuItems} onclose={() => (menu = null)} />
{/if}

<style>
  .pane {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    position: relative;
    background: var(--bg-0);
  }
  .phead {
    flex: none;
    display: flex;
    align-items: center;
    gap: 2px;
    height: 30px;
    padding: 0 6px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
    overflow: hidden;
  }
  .ptab {
    display: flex;
    align-items: center;
    min-width: 0;
    border-radius: 3px;
  }
  .ptab.on {
    background: var(--bg-active);
  }
  .ptab.moving {
    opacity: 0.4;
  }
  .plabel {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    min-width: 0;
    padding: 3px 8px;
    border: 0;
    background: none;
    color: var(--fg-2);
    font-size: var(--fs-sm);
    font-weight: 600;
    white-space: nowrap;
    cursor: var(--cursor-pointer, pointer);
    touch-action: none;
  }
  .ptab.on .plabel {
    color: var(--fg-0);
  }
  .editing .plabel {
    cursor: grab;
    padding-left: 4px;
  }
  .plabel :global(svg) {
    color: var(--fg-4);
  }
  .plabel .own {
    display: contents;
  }
  .plabel .own :global(svg) {
    color: var(--fg-3);
  }
  .pico {
    appearance: none;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    border: 0;
    border-radius: 3px;
    background: none;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .pico:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .pico.add {
    margin-left: 2px;
  }
  :is(.plabel, .pico):focus-visible {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .pwrap {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .pbody {
    flex: 1;
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow-x: auto;
    overflow-y: hidden;
  }
  .pfit {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    position: relative;
    container-type: inline-size;
  }
  .editing .pbody {
    opacity: 0.5;
  }
</style>
