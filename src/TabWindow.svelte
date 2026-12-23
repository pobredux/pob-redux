<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { emitTo, listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { status as engineStatus } from "$lib/engine.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import ViewHost from "$lib/components/ViewHost.svelte";
  import PageHost from "$lib/components/PageHost.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import ConfirmModal from "$lib/components/ConfirmModal.svelte";
  import RegexDialogHost from "$lib/components/RegexDialogHost.svelte";
  import LoadoutDialogHost from "$lib/components/LoadoutDialogHost.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import LogoMark from "$lib/components/LogoMark.svelte";
  import Tooltip from "$lib/components/Tooltip.svelte";
  import ItemDragGhost from "$lib/components/ItemDragGhost.svelte";
  import ErrorToast from "$lib/components/ErrorToast.svelte";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { dialogLayer } from "$lib/state/dialog-layer.svelte";
  import { game } from "$lib/state/game.svelte";
  import { layout } from "$lib/state/layout.svelte";
  import { minSize, viewOf, visible } from "$lib/layout";
  import { itemWindow } from "$lib/state/item-window.svelte";
  import { overlays } from "$lib/state/overlays.svelte";
  import { followOtherWindows, rememberBounds } from "$lib/state/tabs.svelte";
  import { plugins, viewUsable } from "$lib/state/plugins.svelte";
  import { viewDef } from "$lib/view-registry";
  import { tooltip } from "$lib/state/tooltip.svelte";
  import { isMac, isTextField, modKey, shortcutKey } from "$lib/keys";
  import { windowFrame } from "$lib/state/window-frame.svelte";
  import { TAB_PAGE, TAB_SIDEBAR, TAB_VIEW } from "$lib/window";
  import { m } from "$lib/paraglide/messages";

  const view = TAB_VIEW as ViewId;
  const torn = TAB_PAGE ? `page-${TAB_PAGE}` : TAB_SIDEBAR ? "sidebar" : view;
  const win = getCurrentWindow();
  const tab = $derived(viewDef(view));
  const page = $derived(TAB_PAGE ? layout.page : null);
  const heading = $derived(TAB_SIDEBAR ? m.layout_sidebar() : page ? layout.title(page) : (tab?.label() ?? view));
  const icon = $derived(TAB_SIDEBAR ? "sidebar-simple" : page ? ((page.preset && viewDef(page.preset)?.icon) || "layout") : tab?.icon);
  let ready = $state(false);
  let loaded = $state(false);
  let engineError = $state<string | null>(null);

  $effect(() => {
    const name = build.info?.name;
    win.setTitle(`${heading}${name ? ` — ${name}` : ""} — PoB Redux`).catch(() => {});
  });

  $effect(() => {
    if (!page) return;
    const zoom = ui.scaleApplied;
    const header = parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--titlebar-h")) || 38;
    const width = minSize(page.root, "row") * zoom;
    const height = (minSize(page.root, "column") + header) * zoom;
    void invoke("tab_window_min_size", { width, height }).catch(() => {});
  });

  // A page deleted, or left behind by a game switch, has nothing to show.
  $effect(() => {
    if (TAB_PAGE && loaded && !page) void invoke("tab_window_close", { view: torn });
  });

  async function engineReady() {
    for (;;) {
      const s = await engineStatus().catch(() => null);
      if (s?.state === "ready") return;
      if (s?.state === "error" || s?.state === "stopped") {
        throw new Error(s.message || m.boot_failed());
      }
      await new Promise((r) => setTimeout(r, 100));
    }
  }

  async function dock() {
    await rememberBounds();
    await emitTo("main", "tab-window:dock", torn).catch(() => {});
    void invoke("tab_window_close", { view: torn });
  }

  async function close() {
    await rememberBounds();
    void invoke("tab_window_close", { view: torn });
  }

  function onKey(e: KeyboardEvent) {
    if (!modKey(e) || e.altKey) return;
    const key = shortcutKey(e).toLowerCase();
    if (key === "s") {
      e.preventDefault();
      void emitTo("main", "tab:command", e.shiftKey ? "save-as" : "save");
    } else if (e.shiftKey) {
      return;
    } else if ((key === "z" || key === "y") && build.view === "tree" && !isTextField(e.target)) {
      e.preventDefault();
      void (key === "z" ? build.undo() : build.redo());
    } else if (key === "=" || key === "+") {
      e.preventDefault();
      ui.stepScale(1);
    } else if (key === "-") {
      e.preventDefault();
      ui.stepScale(-1);
    } else if (key === "0") {
      e.preventDefault();
      ui.setScale(1);
    }
  }

  onMount(() => {
    const offTips = tooltip.install();
    const offs: (() => void)[] = [];
    let boundsTimer = 0;
    const keepBounds = () => {
      clearTimeout(boundsTimer);
      boundsTimer = window.setTimeout(() => void rememberBounds(), 400);
    };
    void (async () => {
      try {
        offs.push(await followOtherWindows());
        offs.push(await listen("game:changed", () => location.reload()));
        offs.push(await win.onMoved(keepBounds));
        offs.push(await win.onResized(keepBounds));
        itemWindow.init();
        overlays.init();
        void rememberBounds();
        await game.init().catch(() => {});
        await plugins.init().catch(() => {});
        if (TAB_PAGE) {
          layout.init();
          await layout.load(game.current);
          loaded = true;
        }
        await engineReady();
        const first = page && visible(page.root).map(viewOf).find((v) => v !== null);
        build.view = first || view || "overview";
        await build.sync().catch((e) => (build.error = String(e)));
        ready = true;
      } catch (e) {
        engineError = e instanceof Error ? e.message : String(e);
      }
    })();
    window.addEventListener("keydown", onKey);
    return () => {
      clearTimeout(boundsTimer);
      window.removeEventListener("keydown", onKey);
      offTips();
      for (const off of offs) off();
    };
  });
</script>

<div class="win">
  <header class={["bar", { lights: windowFrame.lights }]} data-tauri-drag-region>
    <LogoMark class="mark" />
    {#if icon}<span class="icon" data-tauri-drag-region><Icon name={icon} size={14} /></span>{/if}
    <span class="name" data-tauri-drag-region>{heading}</span>
    {#if build.info && !TAB_SIDEBAR}<span class="build" data-tauri-drag-region>{build.info.name}{build.info.unsaved ? " •" : ""}</span>{/if}
    <div class="grow" data-tauri-drag-region></div>
    {#if TAB_PAGE}
      {#if layout.editing}
        <button class="done" onclick={() => (layout.editing = false)}>{m.layout_done()}</button>
      {:else}
        <button class="wc" title={m.layout_edit_title()} aria-label={m.common_edit()} onclick={() => (layout.editing = true)}>
          <Icon name="pencil" size={15} />
        </button>
      {/if}
    {/if}
    <button class="wc" title={TAB_SIDEBAR ? m.sidebar_window_dock_title() : m.tab_window_dock_title()} aria-label={m.item_window_dock()} onclick={dock}>
      <Icon name="arrow-square-in" size={15} />
    </button>
    {#if !isMac}
      <button class="wc" aria-label={m.titlebar_minimize()} onclick={() => win.minimize()}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5.5h10" stroke="currentColor" stroke-width="1" /></svg>
      </button>
      <button class="wc" aria-label={m.titlebar_maximize()} onclick={() => win.toggleMaximize()}>
        {#if windowFrame.maximized}
          <svg width="10" height="10" viewBox="0 0 10 10"><path d="M2.5 0.5h7v7M0.5 2.5h7v7h-7z" fill="none" stroke="currentColor" stroke-width="1" /></svg>
        {:else}
          <svg width="10" height="10" viewBox="0 0 10 10"><rect x="0.5" y="0.5" width="9" height="9" fill="none" stroke="currentColor" stroke-width="1" /></svg>
        {/if}
      </button>
      <button class="wc close" aria-label={m.common_close()} onclick={close}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0.5 0.5l9 9M9.5 0.5l-9 9" stroke="currentColor" stroke-width="1.1" /></svg>
      </button>
    {/if}
  </header>
  <main class="view">
    {#if engineError}
      <div class="center">
        <div class="boot err">
          <div class="label" style:color="var(--bad)">{m.boot_failed()}</div>
          <pre class="mono small selectable">{engineError}</pre>
        </div>
      </div>
    {:else if ready && (build.loaded || (TAB_VIEW && viewUsable(view)))}
      {#if TAB_PAGE}<PageHost {page} />{:else if TAB_SIDEBAR}<Sidebar pane />{:else}<ViewHost {view} />{/if}
    {:else}
      <div class="wait dim">{m.tab_window_loading()}</div>
    {/if}
    <div class="dialogs" {@attach dialogLayer.attach}></div>
  </main>
  {#if build.notice}
    <div class="strip ok">{build.notice}</div>
  {/if}
  <div class="toast-stack" style:--toast-bottom="0px"><ErrorToast /></div>
  <ConfirmModal />
  <RegexDialogHost />
  <LoadoutDialogHost />
  <Tooltip />
  <ItemDragGhost />
</div>

<style>
  .win {
    position: relative;
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--bg-0);
  }
  .bar {
    flex: none;
    height: var(--titlebar-h);
    display: flex;
    align-items: stretch;
    gap: 10px;
    padding-left: 12px;
    background: linear-gradient(90deg, var(--glow), transparent 55%), var(--bg-1);
    border-bottom: 1px solid var(--line-0);
    -webkit-app-region: drag;
    user-select: none;
  }
  .bar.lights {
    padding-left: 78px;
  }
  .bar :global(.mark) {
    align-self: center;
    width: 15px;
    height: 15px;
    flex: none;
    color: var(--fg-0);
    pointer-events: none;
  }
  .icon {
    align-self: center;
    display: grid;
    color: var(--fg-2);
  }
  .name {
    align-self: center;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-0);
  }
  .build {
    align-self: center;
    min-width: 0;
    overflow: hidden;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .grow {
    flex: 1;
  }
  .wc {
    appearance: none;
    width: 42px;
    display: grid;
    place-items: center;
    border: 0;
    background: transparent;
    color: var(--fg-2);
    cursor: var(--cursor-arrow, default);
    -webkit-app-region: no-drag;
  }
  .wc:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .done {
    align-self: center;
    margin: 0 6px;
    padding: 3px 10px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    background: var(--bg-2);
    color: var(--fg-0);
    font-size: var(--fs-xs);
    font-weight: 600;
    cursor: var(--cursor-pointer, pointer);
    -webkit-app-region: no-drag;
  }
  .done:hover {
    background: var(--bg-hover);
  }
  .wc.close:hover {
    background: #c42b1c;
    color: #fff;
  }
  .view {
    flex: 1;
    min-width: 0;
    min-height: 0;
    position: relative;
    display: flex;
    flex-direction: column;
    container-type: inline-size;
  }
  .dialogs {
    display: contents;
  }
  .wait {
    margin: auto;
    font-size: var(--fs-sm);
  }
  .center {
    flex: 1;
    display: grid;
    place-items: center;
    padding: 10px;
  }
  .boot {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 640px;
    padding: 22px 26px;
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    background: var(--bg-1);
  }
  .boot.err pre {
    margin: 0;
    white-space: pre-wrap;
    color: var(--fg-1);
    max-height: 40vh;
    overflow: auto;
  }
  .small {
    font-size: var(--fs-xs);
  }
  .strip {
    flex: none;
    padding: 4px 12px;
    border: 0;
    border-top: 1px solid var(--line-0);
    background: var(--bg-1);
    font: inherit;
    font-size: var(--fs-xs);
    text-align: left;
  }
  .strip.ok {
    color: var(--ok);
  }
</style>
