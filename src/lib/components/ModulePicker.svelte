<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import { modules, type ModuleId, type Page } from "$lib/layout";
  import { moduleRegistry, type ModuleGroup } from "$lib/modules.svelte";
  import { calcsData } from "$lib/calcs/data.svelte";
  import { configData } from "$lib/config/data.svelte";
  import { m } from "$lib/paraglide/messages";

  let { x, y, page, onpick, onclose }: { x: number; y: number; page: Page; onpick: (id: ModuleId) => void; onclose: () => void } = $props();

  type Row = { id: ModuleId; title: string; group: string };

  let el = $state<HTMLDivElement | null>(null);
  let input = $state<HTMLInputElement | null>(null);
  let width = $state(0);
  let height = $state(0);
  let viewWidth = $state(0);
  let viewHeight = $state(0);
  let query = $state("");
  const groups = $derived(moduleRegistry.groups());
  let current = $state<ModuleGroup["key"]>("overview");
  const group = $derived(groups.find((g) => g.key === current) ?? groups[0]);
  const placed = $derived(new Set(modules(page.root)));
  const left = $derived(Math.max(4, Math.min(x, viewWidth - width - 4)));
  const top = $derived(Math.max(4, Math.min(y, viewHeight - height - 4)));

  const rows = $derived.by((): Row[] => {
    const q = query.trim().toLowerCase();
    if (!q) return [...(group.whole ? [{ id: group.whole, title: group.key === "sidebar" ? m.layout_whole_sidebar() : m.layout_whole_tab(), group: "" }] : []), ...group.sections.map((s) => ({ ...s, group: "" }))];
    return groups.flatMap((g) =>
      [...(g.whole ? [{ id: g.whole, title: g.label, group: "" }] : []), ...g.sections.map((s) => ({ ...s, group: g.label }))].filter(
        (r) => r.title.toLowerCase().includes(q) || r.group.toLowerCase().includes(q),
      ),
    );
  });

  calcsData.prime();
  configData.prime();

  $effect(() => {
    input?.focus();
  });

  function pick(id: ModuleId) {
    if (placed.has(id)) return;
    onpick(id);
    onclose();
  }

  function outside(e: PointerEvent) {
    if (el && !el.contains(e.target as Node)) onclose();
  }

  function focusable(selector: string) {
    return [...(el?.querySelectorAll<HTMLElement>(selector) ?? [])];
  }

  function key(e: KeyboardEvent) {
    const active = document.activeElement as HTMLElement | null;
    if (e.key === "Escape") {
      e.preventDefault();
      onclose();
      return;
    }
    if (e.key === "Tab") return;
    const inGroups = !!active?.closest(".groups");
    const list = focusable(inGroups ? ".groups button" : ".rows button:not([aria-disabled=true])");
    const i = list.indexOf(active as HTMLElement);
    if (e.key === "ArrowDown" || e.key === "ArrowUp") {
      e.preventDefault();
      if (active === input) {
        focusable(".rows button:not([aria-disabled=true])")[0]?.focus();
        return;
      }
      const next = list[i + (e.key === "ArrowDown" ? 1 : -1)];
      if (next) next.focus();
      else if (e.key === "ArrowUp" && !inGroups) input?.focus();
    } else if (e.key === "ArrowRight" && inGroups) {
      e.preventDefault();
      focusable(".rows button:not([aria-disabled=true])")[0]?.focus();
    } else if (e.key === "ArrowLeft" && !inGroups && active !== input) {
      e.preventDefault();
      el?.querySelector<HTMLElement>(".groups button.on")?.focus();
    } else if (e.key === "Enter" && active === input) {
      e.preventDefault();
      const first = rows.find((r) => !placed.has(r.id));
      if (first) pick(first.id);
    }
  }
</script>

<svelte:window bind:innerWidth={viewWidth} bind:innerHeight={viewHeight} onpointerdown={outside} onresize={onclose} onblur={onclose} />

<div
  class="modpick"
  role="dialog"
  tabindex="-1"
  aria-label={m.layout_add_view()}
  bind:this={el}
  bind:offsetWidth={width}
  bind:offsetHeight={height}
  style:left="{left}px"
  style:top="{top}px"
  onkeydown={key}
  oncontextmenu={(e) => e.preventDefault()}
>
  <div class="find">
    <Icon name="magnifying-glass" size={12} />
    <input class="input" type="search" placeholder={m.layout_find()} aria-label={m.layout_find()} bind:value={query} bind:this={input} />
  </div>
  <div class={["body", { flat: !!query.trim() }]}>
    {#if !query.trim()}
      <div class="groups">
        {#each groups as g (g.key)}
          <button type="button" class={{ on: g.key === group.key }} onmouseenter={() => (current = g.key)} onfocus={() => (current = g.key)} onclick={() => (current = g.key)}>
            <Icon name={g.icon} size={13} />
            <span>{g.label}</span>
            {#if g.sections.length}<Icon name="caret-right" size={10} />{/if}
          </button>
        {/each}
      </div>
    {/if}
    <div class="rows">
      {#each rows as r (r.id)}
        {const on = $derived(placed.has(r.id))}
        <button type="button" aria-disabled={on} title={on ? m.layout_on_page() : undefined} onclick={() => pick(r.id)}>
          <span class="t">{r.title}</span>
          {#if r.group}<span class="g">{r.group}</span>{/if}
          {#if on}<Icon name="check" size={11} />{/if}
        </button>
      {:else}
        <p class="none">{m.layout_no_match()}</p>
      {/each}
    </div>
  </div>
</div>

<style>
  .modpick {
    position: fixed;
    z-index: 60;
    width: 380px;
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    background: var(--bg-2);
    box-shadow: var(--shadow-pop);
    font-size: var(--fs-sm);
  }
  .modpick:focus {
    outline: none;
  }
  .find {
    position: relative;
    display: flex;
    padding: 6px;
    border-bottom: 1px solid var(--line-1);
  }
  .find :global(svg) {
    position: absolute;
    left: 14px;
    top: 50%;
    translate: 0 -50%;
    color: var(--fg-3);
    pointer-events: none;
  }
  .find .input {
    flex: 1;
    padding-left: 26px;
  }
  .body {
    display: grid;
    grid-template-columns: 150px minmax(0, 1fr);
    height: 320px;
    min-height: 0;
  }
  .body.flat {
    grid-template-columns: minmax(0, 1fr);
  }
  .groups,
  .rows {
    display: flex;
    flex-direction: column;
    padding: 4px;
    min-height: 0;
    overflow-y: auto;
  }
  .groups {
    border-right: 1px solid var(--line-1);
  }
  button {
    appearance: none;
    display: flex;
    align-items: center;
    gap: 7px;
    flex: none;
    padding: 5px 8px;
    border: 0;
    border-radius: 3px;
    background: none;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
    white-space: nowrap;
    cursor: var(--cursor-pointer, pointer);
  }
  button :global(svg) {
    flex: none;
    color: var(--fg-3);
  }
  .groups button span {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .groups button.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  button:hover:not([aria-disabled="true"]),
  button:focus-visible {
    background: var(--bg-hover);
    color: var(--fg-0);
    outline: none;
  }
  .rows .t {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .rows .g {
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .rows button[aria-disabled="true"] {
    color: var(--fg-3);
    cursor: default;
  }
  .none {
    margin: 0;
    padding: 8px;
    color: var(--fg-3);
  }
</style>
