<script lang="ts">
  import { onMount, untrack } from "svelte";
  import TitleBar from "$lib/components/TitleBar.svelte";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import SidebarRail from "$lib/components/SidebarRail.svelte";
  import StatusBar from "$lib/components/StatusBar.svelte";
  import AppToast from "$lib/components/AppToast.svelte";
  import ErrorToast from "$lib/components/ErrorToast.svelte";
  import CharacterDialog from "$lib/components/CharacterDialog.svelte";
  import ViewHost from "$lib/components/ViewHost.svelte";
  import PageHost from "$lib/components/PageHost.svelte";
  import SettingsView from "$lib/views/SettingsView.svelte";
  import ConfirmModal from "$lib/components/ConfirmModal.svelte";
  import Tooltip from "$lib/components/Tooltip.svelte";
  import ItemDragGhost from "$lib/components/ItemDragGhost.svelte";
  import { tooltip } from "$lib/state/tooltip.svelte";
  import ChatPanel from "$lib/components/ChatPanel.svelte";
  import CommandPalette from "$lib/components/CommandPalette.svelte";
  import RegexDialogHost from "$lib/components/RegexDialogHost.svelte";
  import LoadoutDialogHost from "$lib/components/LoadoutDialogHost.svelte";
  import { regexes } from "$lib/state/regex.svelte";
  import { navHistory } from "$lib/state/nav-history.svelte";
  import { modKey, shortcutKey } from "$lib/keys";
  import UpdateBanner from "$lib/components/UpdateBanner.svelte";
  import LogoMark from "$lib/components/LogoMark.svelte";
  import { engine, setTrayLabels } from "$lib/engine.svelte";
  import { prefetchArt } from "$lib/item-art";
  import { app } from "$lib/state/app.svelte";
  import { build } from "$lib/state/build.svelte";
  import { dialogLayer } from "$lib/state/dialog-layer.svelte";
  import { layout } from "$lib/state/layout.svelte";
  import { chat } from "$lib/state/chat.svelte";
  import { handsfree } from "$lib/state/handsfree.svelte";
  import { game, GAMES, GAME_LABEL } from "$lib/state/game.svelte";
  import { gpu } from "$lib/state/gpu.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { itemWindow } from "$lib/state/item-window.svelte";
  import { overlays } from "$lib/state/overlays.svelte";
  import { followOtherWindows, sidebarWindow, tabs } from "$lib/state/tabs.svelte";
  import { modules, SIDEBAR_PANEL } from "$lib/layout";
  import { viewDef } from "$lib/view-registry";
  import { activeTool } from "$lib/state/tools.svelte";
  import { appOptions } from "$lib/state/options.svelte";
  import { m } from "$lib/paraglide/messages";

  let bootDots = $state(0);
  const status = $derived(app.status);
  const paths = $derived(app.paths);

  $effect(() => {
    setTrayLabels(m.tray_show(), m.tray_quit()).catch(() => {});
  });

  $effect(() => {
    if (status && status.state !== "booting" && app.ready) return;
    const tick = window.setInterval(() => (bootDots = (bootDots + 1) % 4), 400);
    return () => clearInterval(tick);
  });

  $effect(() => {
    if (build.info?.generation == null) return;
    untrack(() => {
      const current = game.current;
      const gems = current === "poe1"
        ? (build.skills?.socketGroups ?? []).flatMap((group) => group.gems).flatMap((gem) => (gem.name ? [{ name: gem.name, support: gem.support }] : []))
        : [];
      engine.getItems().then(({ items }) => prefetchArt(current, items, gems)).catch(() => {});
    });
  });

  let restored = false;
  $effect(() => {
    if (!app.ready || restored) return;
    restored = true;
    untrack(() => {
      if (layout.on) tabs.dockAll();
      else tabs.restore();
      sidebarWindow.restore();
    });
  });

  const pageHasSidebar = $derived(
    layout.on && !appOptions.open && build.view !== "import" && !layout.fallback && !!layout.page && modules(layout.page.root).includes(SIDEBAR_PANEL),
  );

  const noBuildView = $derived.by(() => {
    const shown = build.view === "tools" ? activeTool() : build.view;
    return build.view === "import" || viewDef(shown)?.needsBuild === false || (build.view === "tools" && !build.loaded);
  });
  $effect(() => {
    const noBuild = noBuildView;
    untrack(() => ui.setSidebarAutoCollapsed(noBuild));
  });
  const sidebarDocked = $derived(!sidebarWindow.open && !pageHasSidebar && !appOptions.open);
  const showRail = $derived(sidebarDocked && ui.sidebarHiddenByUser && !noBuildView && build.loaded);
  const railOverTree = $derived(showRail && build.view === "tree");
  const railInset = $derived(railOverTree ? "68px" : null);
  const flip = $derived(ui.sidebarSide === "right");
  const cardsView = $derived(!appOptions.open && !(layout.on && build.view !== "import") && (build.view === "overview" || build.view === "items") && status?.state === "ready" && app.ready);

  $effect(() => {
    const g = game.current;
    untrack(() => void layout.load(g));
  });

  $effect(() => {
    const view = build.view;
    untrack(() => layout.follow(view));
  });

  $effect(() => {
    if (!ui.autoSave) return;
    const every = ui.autoSaveMinutes * 60_000;
    let due = Date.now() + every;
    // Checked often, so a save that is due while the engine or the assistant works runs soon after.
    const timer = setInterval(() => {
      if (Date.now() < due || !app.ready || build.busy > 0 || chat.busy) return;
      due = Date.now() + every;
      void build.autoSaveFile();
    }, 5_000);
    return () => clearInterval(timer);
  });

  onMount(() => {
    // Single-letter keys belong to the tree view.
    const onKey = (e: KeyboardEvent) => {
      if (!modKey(e) || e.shiftKey || e.altKey) return;
      const key = shortcutKey(e).toLowerCase();
      if (key === "k" && status?.state === "ready") {
        e.preventDefault();
        ui.paletteOpen = !ui.paletteOpen;
      } else if (key === "l") {
        e.preventDefault();
        chat.toggle();
      }
    };
    window.addEventListener("keydown", onKey);
    const offTooltips = tooltip.install();
    itemWindow.init();
    overlays.init();
    tabs.init();
    layout.init();
    const following = followOtherWindows();
    const regexOpen = regexes.listen();
    const offHistory = navHistory.init();
    void app.boot();
    void gpu.init();
    void handsfree.init();
    return () => {
      window.removeEventListener("keydown", onKey);
      offTooltips();
      offHistory();
      void following.then((off) => off());
      void regexOpen.then((off) => off());
    };
  });
</script>

{#snippet sidebarSlot()}
  {#if sidebarDocked && !ui.sidebarCollapsed}<Sidebar />
  {:else if showRail && !railOverTree}<SidebarRail />{/if}
{/snippet}
{#snippet chatSlot()}
  {#if chat.open && !chat.poppedOut && !appOptions.open && status?.state === "ready"}<ChatPanel />{/if}
{/snippet}

<div class="app">
  <TitleBar />
  <UpdateBanner />
  <div class="body">
    {#if flip}{@render chatSlot()}{:else}{@render sidebarSlot()}{/if}
    <main class={["view", { framed: !cardsView }]} style:--rail-left={flip ? null : railInset} style:--rail-right={flip ? railInset : null}>
      {#if railOverTree}<SidebarRail overlay />{/if}
      {#if appOptions.open}
        <SettingsView />
      {:else if !status || status.state === "booting" || (status.state === "ready" && !app.ready)}
        <div class="center">
          <div class="boot">
            <LogoMark class="bootlogo" />
            <div class="label">{m.boot_engine()}</div>
            <div class="big">{m.boot_loading({ suffix: game.isPoe1 ? "" : " (PoE2)", dots: ".".repeat(bootDots) })}</div>
            <div class="dim mono small">{status?.pob_root ?? ""}</div>
          </div>
        </div>
      {:else if status.state === "error" || status.state === "stopped"}
        <div class="center">
          <div class="boot err">
            <div class="label" style:color="var(--bad)">{m.boot_failed()}</div>
            <pre class="mono small selectable">{status.message}</pre>
            <div class="dim small">
              {m.boot_pob_dir()} <span class="mono">{status.pob_root || m.boot_pob_dir_missing()}</span><br />
              {#if import.meta.env.DEV}{m.boot_run_sync()} <span class="mono">bun run sync</span>{:else}{m.boot_reinstall()}{/if}
            </div>
          </div>
        </div>
      {:else if layout.on && build.view !== "import"}
        <PageHost page={layout.page} fallback={layout.fallback} />
      {:else}
        <ViewHost view={build.view} {paths} />
      {/if}
      <div class="dialogs" {@attach dialogLayer.attach}></div>
    </main>
    {#if flip}{@render sidebarSlot()}{:else}{@render chatSlot()}{/if}
  </div>
  <StatusBar {status} {paths} />
  <div class="toast-stack">
    <AppToast />
    <ErrorToast />
  </div>
  <ConfirmModal />
  <CommandPalette />
  <RegexDialogHost />
  <LoadoutDialogHost />
  {#if ui.newBuildOpen && build.loaded}<CharacterDialog mode="new" folder={ui.newBuildFolder} onclose={() => ui.closeNewBuild()} />{/if}
  <Tooltip />
  <ItemDragGhost />
  {#if game.firstRun}
    <div class="pick-backdrop">
      <div class="pick">
        <div class="label">{m.welcome_title()}</div>
        <div class="big">{m.welcome_first_time()}</div>
        <div>{m.welcome_question()}</div>
        <div class="dim small">{m.welcome_hint()}</div>
        <div class="pick-row">
          {#each GAMES as g (g)}
            <button class="pick-btn" onclick={() => game.choose(g)} disabled={game.switching}>
              <span class="pick-name">{GAME_LABEL[g]}</span>
              <span class="dim small">{g === "poe1" ? m.game_poe1_note() : m.game_poe2_note()}</span>
            </button>
          {/each}
        </div>
        <div class="dim small">{m.welcome_next()}</div>
        {#if game.error}<div class="small" style:color="var(--bad)">{game.error}</div>{/if}
      </div>
    </div>
  {/if}
</div>

<style>
  .app {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: var(--bg-0);
  }
  .body {
    flex: 1;
    display: flex;
    gap: var(--gap);
    min-height: 0;
    padding: var(--gap);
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
  .view:not(.framed) {
    --view-pad: 0px;
  }
  .view.framed {
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-0);
    overflow: clip;
  }
  .dialogs {
    display: contents;
  }
  .center {
    flex: 1;
    display: grid;
    place-items: center;
  }
  .boot :global(.bootlogo) {
    width: 40px;
    height: 40px;
    margin-bottom: 6px;
    color: var(--fg-0);
    user-select: none;
  }
  .boot,
  .pick {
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
  .big {
    font-size: var(--fs-lg);
    color: var(--fg-0);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .pick-backdrop {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: color-mix(in srgb, var(--bg-0) 72%, transparent);
    z-index: 40;
  }
  .pick {
    min-width: 440px;
  }
  .pick-row {
    display: flex;
    gap: 10px;
    margin-top: 10px;
  }
  .pick-btn {
    flex: 1;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 4px;
    padding: 14px 16px;
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    background: var(--bg-0);
    color: var(--fg-0);
    cursor: var(--cursor-pointer, pointer);
    text-align: left;
  }
  .pick-btn:hover:not(:disabled) {
    background: var(--bg-hover);
  }
  .pick-btn:disabled {
    color: var(--fg-4);
    cursor: var(--cursor-arrow, default);
  }
  .pick-name {
    font-size: var(--fs-md);
    font-weight: 600;
  }
</style>
