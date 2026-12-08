<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { appOptions } from "$lib/state/options.svelte";
  import { game, GAMES, GAME_SHORT, GAME_LABEL, type Game } from "$lib/state/game.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Kbd from "$lib/components/Kbd.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import type { MenuItem } from "$lib/components/MoreMenu.svelte";
  import { goTo, tabList, tabs as tabWindows, tearable } from "$lib/state/tabs.svelte";
  import { isTextField, shortcutKey } from "$lib/keys";
  import { wheelX } from "$lib/wheel-x";
  import { m } from "$lib/paraglide/messages";

  import LogoMark from "$lib/components/LogoMark.svelte";
  import AccountMenu from "$lib/components/AccountMenu.svelte";

  const win = getCurrentWindow();
  let maximized = $state(false);
  let tabsEl = $state<HTMLDivElement | null>(null);
  let spacerEl = $state<HTMLDivElement | null>(null);
  let measureEl = $state<HTMLDivElement | null>(null);
  let measureTightEl = $state<HTMLDivElement | null>(null);
  let labelFit = $state<"full" | "tight" | "icons">("full");
  const compact = $derived(ui.tabIcons || labelFit === "icons");
  const tight = $derived(!compact && labelFit === "tight");

  function openView(id: ViewId) {
    goTo(id);
  }

  let menu = $state<{ x: number; y: number; view: ViewId } | null>(null);
  const menuItems = $derived.by<MenuItem[]>(() => {
    const at = menu;
    if (!at) return [];
    return tabWindows.isTorn(at.view)
      ? [
          { label: m.tab_window_show(), onclick: () => tabWindows.show(at.view) },
          { label: m.tab_window_dock_menu(), onclick: () => tabWindows.dock(at.view) },
        ]
      : [{ label: m.tab_window_open(), onclick: () => void tabWindows.tearOff(at.view) }];
  });

  function openMenu(e: MouseEvent, view: ViewId) {
    e.preventDefault();
    if (build.loaded && tearable(view)) menu = { x: e.clientX, y: e.clientY, view };
  }

  // A tab dragged out of the window and dropped opens in its own window there.
  let pull: { view: ViewId; pointer: number } | null = null;
  let pulling = $state<ViewId | null>(null);
  let tore = false;

  const outside = (e: PointerEvent) => e.clientX < 0 || e.clientY < 0 || e.clientX > window.innerWidth || e.clientY > window.innerHeight;

  function pullStart(e: PointerEvent, view: ViewId) {
    tore = false;
    if (e.button !== 0 || !build.loaded || !tearable(view) || tabWindows.isTorn(view)) return;
    pull = { view, pointer: e.pointerId };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function pullMove(e: PointerEvent) {
    if (pull?.pointer === e.pointerId) pulling = outside(e) ? pull.view : null;
  }

  function pullEnd(e: PointerEvent) {
    const p = pull;
    pull = null;
    pulling = null;
    if (p?.pointer !== e.pointerId || e.type === "pointercancel" || !outside(e)) return;
    tore = true;
    void tabWindows.tearOff(p.view, true);
  }

  // Declining the unsaved-changes prompt leaves the game as it was, which the
  // select cannot know, so put it back.
  async function onGame(e: Event) {
    const el = e.currentTarget as HTMLSelectElement;
    if (!(await game.choose(el.value as Game))) el.value = game.current;
  }

  $effect(() => {
    void build.view;
    void appOptions.open;
    tabsEl?.querySelector(".tab.active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  const tabs = $derived(tabList());

  function tabTitle(t: { id: ViewId; label: string; key: string }) {
    if (tabWindows.isTorn(t.id)) return m.tab_window_torn_title({ tab: t.label });
    const shortcut = t.key ? `Ctrl+${t.key}` : "";
    if (!compact) return shortcut || undefined;
    return shortcut ? `${t.label} (${shortcut})` : t.label;
  }

  // the build name lives in the sidebar; the OS title carries it for the taskbar
  $effect(() => {
    const name = build.info?.name;
    win.setTitle(name ? `${name}${build.info?.unsaved ? " •" : ""} — PoB Redux` : "PoB Redux").catch(() => {});
  });

  onMount(() => {
    win.isMaximized().then((v) => (maximized = v));
    const un = win.onResized(async () => (maximized = await win.isMaximized()));
    const onKey = (e: KeyboardEvent) => {
      const key = shortcutKey(e);
      if (e.ctrlKey && !e.altKey && key === "Tab") {
        const open = tabs.filter((t) => (build.loaded || t.id === "import") && !tabWindows.isTorn(t.id));
        const at = Math.max(0, open.findIndex((t) => t.id === build.view));
        openView(open[(at + (e.shiftKey ? -1 : 1) + open.length) % open.length].id);
        e.preventDefault();
        return;
      }
      if (e.ctrlKey && e.shiftKey && !e.altKey && key.toLowerCase() === "s") {
        void build.saveAs();
        e.preventDefault();
        return;
      }
      if (e.ctrlKey && !e.shiftKey && !e.altKey) {
        if (key === "s") {
          void build.save();
          e.preventDefault();
        }
        const t = tabs.find((t) => t.key === key);
        if (t && build.loaded) {
          openView(t.id);
          e.preventDefault();
        }
        const treeUndo = build.view === "tree" && !appOptions.open && !isTextField(e.target);
        if (key === "z" && treeUndo) {
          build.undo();
          e.preventDefault();
        }
        if (key === "y" && treeUndo) {
          build.redo();
          e.preventDefault();
        }
        if (key === "b") {
          ui.toggleSidebar();
          e.preventDefault();
        }
        if (key === ",") {
          appOptions.open = !appOptions.open;
          e.preventDefault();
        }
        if (key === "=" || key === "+") {
          ui.stepScale(1);
          e.preventDefault();
        }
        if (key === "-") {
          ui.stepScale(-1);
          e.preventDefault();
        }
        if (key === "0") {
          ui.setScale(1);
          e.preventDefault();
        }
      }
    };
    window.addEventListener("keydown", onKey);
    const width = (el: HTMLElement | null) => el?.getBoundingClientRect().width ?? 0;
    const fit = new ResizeObserver(() => {
      const room = width(tabsEl) + width(spacerEl);
      // Each layout splits the room differently, so without slack a borderline width flips them every frame.
      const fits = (el: HTMLElement | null, mode: typeof labelFit) => width(el) <= room - (labelFit === mode ? 0 : 1);
      labelFit = fits(measureEl, "full") ? "full" : fits(measureTightEl, "tight") ? "tight" : "icons";
    });
    for (const el of [measureEl, measureTightEl, tabsEl, spacerEl]) if (el) fit.observe(el);
    return () => {
      fit.disconnect();
      un.then((f) => f());
      window.removeEventListener("keydown", onKey);
    };
  });
</script>

<header class="titlebar" data-tauri-drag-region>
  <div class="brand" data-tauri-drag-region>
    <LogoMark class="mark" />
    <span class="name">PoB <span class="redux">Redux</span></span>
    <button
      class="sb"
      class:on={!ui.sidebarCollapsed}
      aria-label={ui.sidebarCollapsed ? m.titlebar_sidebar_show() : m.titlebar_sidebar_hide()}
      title={ui.sidebarCollapsed ? m.titlebar_sidebar_show_title() : m.titlebar_sidebar_hide_title()}
      onclick={() => ui.toggleSidebar()}
    >
      <svg width="14" height="12" viewBox="0 0 14 12" fill="none" stroke="currentColor" stroke-width="1">
        <rect x="0.5" y="0.5" width="13" height="11" rx="1.5" />
        <path d="M5 0.5v11" />
      </svg>
    </button>
    <div class="game">
      <select
        class="select gsel"
        aria-label={m.titlebar_game()}
        value={game.current}
        disabled={game.switching || build.busy > 0}
        title={GAME_LABEL[game.current]}
        onchange={onGame}
      >
        {#each GAMES as g (g)}
          <option value={g}>{GAME_SHORT[g]}</option>
        {/each}
      </select>
    </div>
  </div>


  <div class="tabs" class:compact class:tight role="tablist" bind:this={tabsEl} {@attach wheelX}>
    {#each tabs as t (t.id)}
      <button
        role="tab"
        class="tab"
        class:active={build.view === t.id && !appOptions.open}
        class:torn={tabWindows.isTorn(t.id)}
        class:pulling={pulling === t.id}
        aria-selected={build.view === t.id && !appOptions.open}
        disabled={!build.loaded && t.id !== "import"}
        onclick={() => {
          if (tore) tore = false;
          else openView(t.id);
        }}
        oncontextmenu={(e) => openMenu(e, t.id)}
        onpointerdown={(e) => pullStart(e, t.id)}
        onpointermove={pullMove}
        onpointerup={pullEnd}
        onpointercancel={pullEnd}
        title={tabTitle(t)}
        aria-label={t.label}
      >
        {#if compact}<Icon name={t.icon} size={16} />{:else}{t.label}{/if}
        {#if tabWindows.isTorn(t.id)}<span class="out"><Icon name="arrow-square-out" size={11} /></span>{/if}
      </button>
    {/each}
  </div>

  <div class="spacer" data-tauri-drag-region bind:this={spacerEl}></div>
  <div class="measure" aria-hidden="true">
    <div class="tabs" bind:this={measureEl}>
      {#each tabs as t (t.id)}<span class="tab">{t.label}</span>{/each}
    </div>
    <div class="tabs tight" bind:this={measureTightEl}>
      {#each tabs as t (t.id)}<span class="tab">{t.label}</span>{/each}
    </div>
  </div>

  <div class="findcell">
    {#if build.loaded}
      <button class="find" title={m.palette_title()} onclick={() => (ui.paletteOpen = true)}>
        <Icon name="magnifying-glass" size={12} />
        <span>{m.palette_button()}</span>
        <Kbd keys="Mod+K" />
      </button>
    {/if}
    <AccountMenu />
  </div>

  <div class="controls">
    <button
      class="wc opts"
      class:on={appOptions.open}
      aria-label={m.titlebar_settings()}
      aria-pressed={appOptions.open}
      title={m.titlebar_settings_title()}
      onclick={() => (appOptions.open = !appOptions.open)}
    >
      <Icon name="gear" size={15} />
    </button>
    <button class="wc" aria-label={m.titlebar_minimize()} onclick={() => win.minimize()}>
      <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5.5h10" stroke="currentColor" stroke-width="1" /></svg>
    </button>
    <button class="wc" aria-label={m.titlebar_maximize()} onclick={() => win.toggleMaximize()}>
      {#if maximized}
        <svg width="10" height="10" viewBox="0 0 10 10"
          ><path d="M2.5 0.5h7v7M0.5 2.5h7v7h-7z" fill="none" stroke="currentColor" stroke-width="1" /></svg
        >
      {:else}
        <svg width="10" height="10" viewBox="0 0 10 10"><rect x="0.5" y="0.5" width="9" height="9" fill="none" stroke="currentColor" stroke-width="1" /></svg>
      {/if}
    </button>
    <button class="wc close" aria-label={m.titlebar_close()} onclick={() => win.close()}>
      <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0.5 0.5l9 9M9.5 0.5l-9 9" stroke="currentColor" stroke-width="1.1" /></svg>
    </button>
  </div>
</header>

{#if menu}
  <ContextMenu x={menu.x} y={menu.y} label={m.tab_window_menu()} items={menuItems} onclose={() => (menu = null)} />
{/if}

<style>
  .titlebar {
    height: var(--titlebar-h);
    display: grid;
    grid-template-columns: auto minmax(0, auto) minmax(0, 1fr) auto auto;
    align-items: stretch;
    background: linear-gradient(90deg, var(--glow), transparent 55%), var(--bg-1);
    border-bottom: 1px solid var(--line-0);
    -webkit-app-region: drag;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    width: var(--sidebar-w);
    padding: 0 10px 0 14px;
    border-right: 1px solid var(--line-0);
  }
  .sb {
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--fg-3);
    margin-left: auto;
    padding: 4px;
    border-radius: var(--r-1);
    display: grid;
    place-items: center;
    cursor: var(--cursor-pointer, pointer);
    -webkit-app-region: no-drag;
  }
  .sb:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .sb.on {
    color: var(--fg-2);
  }
  .brand :global(.mark) {
    width: 16px;
    height: 16px;
    flex: none;
    color: var(--fg-0);
    pointer-events: none;
    user-select: none;
  }
  .name {
    font-size: var(--fs-sm);
    font-weight: 800;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    color: var(--fg-0);
  }
  .redux {
    color: var(--fg-2);
  }
  .game {
    display: flex;
    align-items: center;
    margin-left: -6px;
    -webkit-app-region: no-drag;
  }
  .gsel {
    height: 22px;
    /* Fixed, so a longer option cannot widen the closed control. */
    width: 68px;
    padding: 0 20px 0 7px;
    background-color: transparent;
    background-position: right 6px center;
    border-color: transparent;
    color: var(--fg-0);
    font-family: var(--font-ui);
    font-size: var(--fs-xs);
  }
  .gsel:hover:not(:disabled) {
    background-color: var(--bg-hover);
  }
  .gsel:disabled {
    cursor: var(--cursor-arrow, default);
    opacity: 0.6;
  }
  .gsel option {
    background: var(--bg-1);
    color: var(--fg-0);
  }
  .tabs {
    display: flex;
    align-items: center;
    gap: 2px;
    padding: 0 8px;
    min-width: 0;
    overflow-x: auto;
    overflow-y: hidden;
    -webkit-app-region: no-drag;
  }
  .tab {
    flex: none;
    height: 26px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 5px;
    white-space: nowrap;
    appearance: none;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-2);
    font-size: var(--fs-sm);
    padding: 0 12px;
    cursor: var(--cursor-pointer, pointer);
    position: relative;
    letter-spacing: 0.01em;
    transition: background-color 120ms ease, color 120ms ease;
  }
  .tabs.compact .tab {
    width: 32px;
    padding: 0;
  }
  .tabs.tight .tab {
    padding: 0 6px;
  }
  .measure {
    position: absolute;
    width: 0;
    height: 0;
    overflow: hidden;
    visibility: hidden;
  }
  .measure .tabs {
    width: max-content;
    overflow: visible;
  }
  .tab:hover:not(:disabled) {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .tab.active {
    color: var(--fg-0);
    background: var(--bg-active);
    font-weight: 500;
  }
  .tab.active::after {
    content: "";
    position: absolute;
    left: 50%;
    transform: translateX(-50%);
    bottom: -5px;
    width: 16px;
    height: 2px;
    border-radius: 999px;
    background: var(--focus);
  }
  .tabs.compact .tab.active::after {
    width: 14px;
  }
  .tab.torn {
    color: var(--fg-3);
  }
  .tab.pulling {
    opacity: 0.5;
  }
  .out {
    display: inline-grid;
  }
  .tabs.compact .out {
    position: absolute;
    top: 3px;
    right: 3px;
    margin: 0;
  }
  .tab:disabled {
    color: var(--fg-4);
    cursor: var(--cursor-arrow, default);
  }
  .spacer {
    display: flex;
    align-items: center;
    justify-content: center;
    min-width: 0;
  }
  .controls {
    display: flex;
    -webkit-app-region: no-drag;
  }
  .findcell {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 6px;
    -webkit-app-region: no-drag;
  }
  .find {
    display: flex;
    align-items: center;
    gap: 6px;
    height: 24px;
    padding: 0 6px 0 8px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-1);
    color: var(--fg-3);
    font: inherit;
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .find:hover {
    background: var(--bg-hover);
    color: var(--fg-1);
  }
  .wc {
    appearance: none;
    width: 46px;
    border: 0;
    background: transparent;
    color: var(--fg-2);
    cursor: var(--cursor-arrow, default);
    display: grid;
    place-items: center;
  }
  .wc:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .wc.opts {
    position: relative;
    align-self: center;
    width: 30px;
    height: 26px;
    margin-right: 10px;
    border-radius: 6px;
    cursor: var(--cursor-pointer, pointer);
    transition: background-color 120ms ease, color 120ms ease;
  }
  .wc.opts.on {
    color: var(--fg-0);
    background: var(--bg-active);
  }
  .wc.opts.on::after {
    content: "";
    position: absolute;
    left: 50%;
    transform: translateX(-50%);
    bottom: -5px;
    width: 14px;
    height: 2px;
    border-radius: 999px;
    background: var(--focus);
  }
  .wc.close:hover {
    background: #c42b1c;
    color: #fff;
  }
  @media (max-width: 1360px) {
    .brand {
      width: auto;
    }
    .name {
      display: none;
    }
    .tab {
      padding: 0 9px;
    }
    .tabs.compact .tab {
      padding: 0;
    }
  }
</style>
