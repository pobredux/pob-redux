<script lang="ts">
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { onMount } from "svelte";
  import { MediaQuery } from "svelte/reactivity";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { appOptions } from "$lib/state/options.svelte";
  import Icon, { type IconName } from "$lib/components/Icon.svelte";
  import LogoMark from "$lib/components/LogoMark.svelte";
  import Kbd from "$lib/components/Kbd.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import type { MenuItem } from "$lib/components/MoreMenu.svelte";
  import { goTo, sidebarWindow, tabList, tabs as tabWindows, tearable } from "$lib/state/tabs.svelte";
  import { layout } from "$lib/state/layout.svelte";
  import { viewShown, viewUsable } from "$lib/state/plugins.svelte";
  import { viewDef } from "$lib/view-registry";
  import { confirm } from "$lib/state/confirm.svelte";
  import { isMac, isTextField, modKey, osKeys, shortcutKey, shortcutLabel } from "$lib/keys";
  import { wheelX } from "$lib/wheel-x";
  import { m } from "$lib/paraglide/messages";

  import AccountMenu from "$lib/components/AccountMenu.svelte";
  import { windowFrame } from "$lib/state/window-frame.svelte";

  const win = getCurrentWindow();
  let tabsEl = $state<HTMLDivElement | null>(null);
  let spacerEl = $state<HTMLDivElement | null>(null);
  let findEl = $state<HTMLButtonElement | null>(null);
  let measureEl = $state<HTMLDivElement | null>(null);
  let measureTightEl = $state<HTMLDivElement | null>(null);
  let measureFindEl = $state<HTMLSpanElement | null>(null);
  let measureFindIconEl = $state<HTMLSpanElement | null>(null);
  let measureHomeEl = $state<HTMLSpanElement | null>(null);
  let measureHomeIconEl = $state<HTMLSpanElement | null>(null);
  let measureLogoEl = $state<HTMLSpanElement | null>(null);
  let measureLogoMarkEl = $state<HTMLSpanElement | null>(null);
  let labelFit = $state<"full" | "brand" | "search" | "tight" | "home" | "icons">("full");
  const compact = $derived(ui.tabIcons || labelFit === "icons");
  const tight = $derived(!compact && (labelFit === "tight" || labelFit === "home"));
  // Must match the 1360px media query in the styles, where the brand cell stops tracking the sidebar width.
  const narrowBar = new MediaQuery("max-width: 1360px");
  const nameShown = $derived(!narrowBar.current || (ui.tabIcons ? labelFit !== "icons" : labelFit === "full"));
  const findIcon = $derived(ui.tabIcons ? labelFit === "icons" : labelFit !== "full" && labelFit !== "brand");
  const homeIcon = $derived(compact || labelFit === "home");

  const onBuilds = $derived(build.view === "import" && !appOptions.open);

  function openView(id: ViewId) {
    goTo(id);
  }

  let menu = $state<{ x: number; y: number; view: ViewId } | null>(null);
  const menuItems = $derived.by<MenuItem[]>(() => {
    const at = menu;
    if (!at) return [];
    const windowItems: MenuItem[] = !tearable(at.view)
      ? []
      : tabWindows.isTorn(at.view)
        ? [
            { label: m.tab_window_show(), onclick: () => tabWindows.show(at.view) },
            { label: m.tab_window_dock_menu(), onclick: () => tabWindows.dock(at.view) },
          ]
        : [{ label: m.tab_window_open(), onclick: () => void tabWindows.tearOff(at.view) }];
    const hidden = ui.hiddenTabs.includes(at.view);
    const others = tabs.some((t) => t.id !== at.view && !ui.hiddenTabs.includes(t.id));
    const hideItems: MenuItem[] = [
      hidden
        ? { label: m.tab_show(), separator: windowItems.length > 0, onclick: () => ui.setTabHidden(at.view, false) }
        : { label: m.tab_hide(), separator: windowItems.length > 0, disabled: !others, onclick: () => ui.setTabHidden(at.view, true) },
    ];
    if (ui.hiddenTabs.some((id) => id !== at.view)) hideItems.push({ label: m.tab_show_hidden(), onclick: () => ui.showAllTabs() });
    return [...windowItems, ...hideItems, { label: m.layout_use(), separator: true, onclick: () => layout.setOn(true) }];
  });

  function openMenu(e: MouseEvent, view: ViewId) {
    e.preventDefault();
    if (build.loaded) menu = { x: e.clientX, y: e.clientY, view };
  }

  let pageMenu = $state<{ x: number; y: number; id: string } | null>(null);
  const pageMenuItems = $derived.by<MenuItem[]>(() => {
    const page = pageMenu && layout.find(pageMenu.id);
    if (!page) return [];
    const id = page.id;
    const at = layout.data.pages.indexOf(page);
    const torn = layout.isTorn(id);
    const items: MenuItem[] = [
      { label: m.common_rename(), onclick: () => (renaming = id) },
      { label: m.layout_move_left(), disabled: at === 0, onclick: () => layout.move(id, -1) },
      { label: m.layout_move_right(), disabled: at === layout.data.pages.length - 1, onclick: () => layout.move(id, 1) },
    ];
    if (!torn) {
      const x = pageMenu!.x;
      const y = pageMenu!.y;
      items.unshift({
        label: m.layout_add_view(),
        onclick: () => {
          if (!pageOpen(id)) layout.openPage(id);
          layout.picker = { x, y, page: id, path: null, zone: "right" };
        },
      });
      items[1] = { ...items[1], separator: true };
      items.push(
        page.hidden
          ? { label: m.layout_show_page(), onclick: () => layout.setHidden(id, false) }
          : { label: m.layout_hide_page(), disabled: !layout.canHide(id), onclick: () => layout.setHidden(id, true) },
      );
    }
    if (layout.data.pages.some((p) => p.hidden && p.id !== id)) items.push({ label: m.layout_show_hidden(), onclick: () => layout.showAll() });
    if (page.preset) items.push({ label: m.layout_reset_page(), disabled: !layout.canReset(page), onclick: () => layout.reset(id) });
    if (torn) {
      items.push({ label: m.tab_window_show(), separator: true, onclick: () => layout.openPage(id) });
      items.push({ label: m.tab_window_dock_menu(), onclick: () => layout.dock(id) });
    } else {
      items.push({ label: m.tab_window_open(), separator: true, disabled: !layout.canTear(id), onclick: () => void layout.tearOff(id) });
    }
    items.push({ label: m.common_delete(), danger: true, separator: true, disabled: !layout.canRemove(id), onclick: () => void removePage(id) });
    items.push({ label: m.layout_stop(), separator: true, onclick: () => layout.setOn(false) });
    return items;
  });

  function openPageMenu(e: MouseEvent, id: string) {
    e.preventDefault();
    if (build.loaded) pageMenu = { x: e.clientX, y: e.clientY, id };
  }

  async function removePage(id: string) {
    const page = layout.find(id);
    if (!page) return;
    const ok = await confirm.ask({ title: m.layout_delete_title({ page: layout.title(page) }), message: m.layout_delete_message(), ok: m.common_delete() });
    if (ok) layout.remove(id);
  }

  let renaming = $state<string | null>(null);

  function renameKey(e: KeyboardEvent & { currentTarget: HTMLInputElement }, id: string) {
    if (e.key === "Enter") {
      layout.rename(id, e.currentTarget.value);
      renaming = null;
    } else if (e.key === "Escape") {
      renaming = null;
    } else return;
    e.preventDefault();
  }

  function renameBlur(e: FocusEvent & { currentTarget: HTMLInputElement }, id: string) {
    if (renaming !== id) return;
    layout.rename(id, e.currentTarget.value);
    renaming = null;
  }

  const selectAll = (node: HTMLInputElement) => {
    node.focus();
    node.select();
  };

  // A tab dragged out of the window and dropped opens in its own window there.
  let pull: { id: string; pointer: number; tear: (() => void) | null; x: number; page: boolean; moved: boolean } | null = null;
  let pulling = $state<string | null>(null);
  let sliding = $state<string | null>(null);
  let tore = false;

  const outside = (e: PointerEvent) => e.clientX < 0 || e.clientY < 0 || e.clientX > window.innerWidth || e.clientY > window.innerHeight;

  function pullStart(e: PointerEvent, id: string, tear: (() => void) | null, page = false) {
    tore = false;
    if (e.button !== 0 || !build.loaded || (!tear && !page)) return;
    pull = { id, pointer: e.pointerId, tear, x: e.clientX, page, moved: false };
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
  }

  function pullMove(e: PointerEvent) {
    if (pull?.pointer !== e.pointerId) return;
    pulling = pull.tear && outside(e) ? pull.id : null;
    if (pull.page && !pulling) slide(e, pull);
  }

  function slide(e: PointerEvent, p: NonNullable<typeof pull>) {
    if (!p.moved && Math.abs(e.clientX - p.x) < 6) return;
    p.moved = true;
    sliding = p.id;
    const row = [...(tabsEl?.querySelectorAll<HTMLElement>("[data-page]") ?? [])];
    const at = row.findIndex((el) => el.dataset.page === p.id);
    const centre = (el: HTMLElement) => el.getBoundingClientRect().left + el.offsetWidth / 2;
    const centres = row.map(centre);
    let to = at;
    while (to + 1 < row.length && e.clientX > centres[to + 1]) to++;
    while (to > 0 && e.clientX < centres[to - 1]) to--;
    if (at >= 0 && to !== at) layout.moveTo(p.id, row[to].dataset.page!);
  }

  function pullEnd(e: PointerEvent) {
    const p = pull;
    pull = null;
    pulling = null;
    sliding = null;
    if (p?.pointer !== e.pointerId) return;
    if (p.moved) tore = true;
    if (e.type === "pointercancel" || !p.tear || !outside(e)) return;
    tore = true;
    p.tear();
  }

  const viewTear = (view: ViewId) => (tearable(view) && !tabWindows.isTorn(view) ? () => void tabWindows.tearOff(view, true) : null);
  const pageTear = (id: string) => (layout.canTear(id) && renaming !== id ? () => void layout.tearOff(id, true) : null);

  $effect(() => {
    void build.view;
    void appOptions.open;
    void layout.page;
    tabsEl?.querySelector(".tab.active")?.scrollIntoView({ block: "nearest", inline: "nearest" });
  });

  const pageOpen = (id: string) => !onBuilds && !appOptions.open && !layout.fallback && layout.page?.id === id;
  const tabs = $derived(tabList());
  const shownTabs = $derived(tabs.filter((t) => !ui.hiddenTabs.includes(t.id) || (build.view === t.id && !appOptions.open)));
  const pages = $derived.by(() => {
    if (!layout.on) return null;
    let n = 0;
    return layout.data.pages.flatMap((p) => {
      if ((p.hidden && !pageOpen(p.id)) || (p.preset && !viewShown(p.preset))) return [];
      const key = !p.hidden && n < 9 ? String(++n) : "";
      const usable = build.loaded || (!!p.preset && viewUsable(p.preset));
      return [{ id: p.id, label: layout.title(p), icon: (p.preset && viewDef(p.preset)?.icon) || ("layout" as IconName), key, torn: layout.isTorn(p.id), usable }];
    });
  });
  const labels = $derived<{ id: string; label: string }[]>(pages ?? shownTabs);

  let sideMenu = $state<{ x: number; y: number } | null>(null);
  const sideShown = $derived(!ui.sidebarCollapsed && !sidebarWindow.open && !appOptions.open);
  const sideItems = $derived<MenuItem[]>([
    { label: sideShown ? m.titlebar_sidebar_hide() : m.titlebar_sidebar_show(), onclick: toggleSidebar },
    sidebarWindow.open
      ? { label: m.sidebar_window_dock(), onclick: () => sidebarWindow.dock() }
      : { label: m.sidebar_window_open(), disabled: !build.loaded, onclick: () => void sidebarWindow.detach() },
  ]);

  function toggleSidebar() {
    if (sidebarWindow.open) sidebarWindow.dock();
    else ui.toggleSidebar();
  }

  function startEdit() {
    const page = layout.page;
    if (page && (onBuilds || appOptions.open || layout.fallback)) layout.openPage(page.id);
    layout.editing = true;
  }

  function tabTitle(t: { label: string; key: string }, torn: boolean) {
    if (torn) return m.tab_window_torn_title({ tab: t.label });
    const shortcut = t.key ? shortcutLabel(`Mod+${t.key}`) : "";
    if (!compact) return shortcut || undefined;
    return shortcut ? `${t.label} (${shortcut})` : t.label;
  }

  // the build name lives in the sidebar; the OS title carries it for the taskbar
  $effect(() => {
    const name = build.info?.name;
    win.setTitle(name ? `${name}${build.info?.unsaved ? " •" : ""} — PoB Redux` : "PoB Redux").catch(() => {});
  });

  onMount(() => {
    const onKey = (e: KeyboardEvent) => {
      const key = shortcutKey(e);
      // Cmd+Tab belongs to macOS, so tab cycling stays on Control there too.
      if (e.ctrlKey && !e.metaKey && !e.altKey && key === "Tab" && pages) {
        const open = build.loaded ? layout.shown() : [];
        if (!open.length) return;
        const at = Math.max(0, open.findIndex((p) => p.id === layout.page?.id));
        layout.openPage(open[(at + (e.shiftKey ? -1 : 1) + open.length) % open.length].id);
        e.preventDefault();
        return;
      }
      if (e.ctrlKey && !e.metaKey && !e.altKey && key === "Tab") {
        const open = tabs.filter((t) => viewUsable(t.id) && !tabWindows.isTorn(t.id) && !ui.hiddenTabs.includes(t.id));
        if (!open.length) return;
        const at = Math.max(0, open.findIndex((t) => t.id === build.view));
        openView(open[(at + (e.shiftKey ? -1 : 1) + open.length) % open.length].id);
        e.preventDefault();
        return;
      }
      const treeUndo = build.view === "tree" && !appOptions.open && !isTextField(e.target);
      if (modKey(e) && e.shiftKey && !e.altKey) {
        if (key.toLowerCase() === "s") {
          void build.saveAs();
          e.preventDefault();
        }
        if (key.toLowerCase() === "z" && treeUndo) {
          build.redo();
          e.preventDefault();
        }
        return;
      }
      if (modKey(e) && !e.shiftKey && !e.altKey) {
        if (key === "s") {
          void build.save();
          e.preventDefault();
        }
        if (key === "o") {
          openView("import");
          e.preventDefault();
        }
        const p = pages?.find((p) => p.key === key);
        const t = pages ? null : tabs.find((t) => t.key === key);
        if (p?.usable) {
          layout.openPage(p.id);
          e.preventDefault();
        } else if (t && viewUsable(t.id)) {
          openView(t.id);
          e.preventDefault();
        }
        if (key === "z" && treeUndo) {
          build.undo();
          e.preventDefault();
        }
        if (key === "y" && treeUndo) {
          build.redo();
          e.preventDefault();
        }
        if (key === "b" && !appOptions.open) {
          toggleSidebar();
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
      const nameSaving = narrowBar.current ? width(measureLogoEl) - width(measureLogoMarkEl) : 0;
      const findSaving = findEl ? width(measureFindEl) - width(measureFindIconEl) : 0;
      const homeSaving = width(measureHomeEl) - width(measureHomeIconEl);
      const most = width(tabsEl) + width(spacerEl) + (nameShown ? nameSaving : 0) + (findIcon ? 0 : findSaving) + (homeIcon ? 0 : homeSaving);
      // Each layout splits the room differently, so without slack a borderline width flips them every frame.
      const fits = (el: HTMLElement | null, mode: typeof labelFit, space: number) => width(el) <= space - (labelFit === mode ? 0 : 1);
      const stages: [typeof labelFit, HTMLElement | null, number][] = [
        ["full", measureEl, most - nameSaving - findSaving - homeSaving],
        ["brand", measureEl, most - findSaving - homeSaving],
        ["search", measureEl, most - homeSaving],
        ["tight", measureTightEl, most - homeSaving],
        ["home", measureTightEl, most],
      ];
      labelFit = stages.find(([mode, el, space]) => fits(el, mode, space))?.[0] ?? "icons";
    });
    for (const el of [measureEl, measureTightEl, measureFindEl, measureHomeEl, measureLogoEl, tabsEl, spacerEl]) if (el) fit.observe(el);
    return () => {
      fit.disconnect();
      window.removeEventListener("keydown", onKey);
    };
  });
</script>

<header class="titlebar" class:lights={windowFrame.lights} data-tauri-drag-region="deep">
  <div class="brand">
    <button
      class="logo"
      tabindex="-1"
      aria-label={m.view_builds()}
      title={`${m.view_builds()} (${shortcutLabel("Mod+O")})`}
      onclick={() => openView("import")}
    >
      <LogoMark class="mark" />
      {#if nameShown}<span class="name">PoB <span class="redux">Redux</span></span>{/if}
    </button>
    <button
      class="sb"
      class:on={sideShown}
      disabled={appOptions.open}
      aria-label={sideShown ? m.titlebar_sidebar_hide() : m.titlebar_sidebar_show()}
      aria-expanded={sideShown}
      title={osKeys(sideShown ? m.titlebar_sidebar_hide_title() : m.titlebar_sidebar_show_title())}
      onclick={toggleSidebar}
      oncontextmenu={(e) => {
        e.preventDefault();
        sideMenu = { x: e.clientX, y: e.clientY };
      }}
    >
      <svg width="14" height="12" viewBox="0 0 14 12" fill="none" stroke="currentColor" stroke-width="1">
        <rect x="0.5" y="0.5" width="13" height="11" rx="1.5" />
        <path d="M5 0.5v11" />
        {#if sideShown}<rect x="1" y="1" width="4" height="10" rx="1" fill="currentColor" stroke="none" opacity="0.45" />{/if}
      </svg>
    </button>
  </div>

  <div class="homecell">
    <button
      class="tab home"
      class:active={onBuilds}
      class:icon={homeIcon}
      aria-current={onBuilds ? "page" : undefined}
      aria-label={homeIcon ? m.view_builds() : undefined}
      title={homeIcon ? `${m.view_builds()} (${shortcutLabel("Mod+O")})` : shortcutLabel("Mod+O")}
      onclick={() => openView("import")}
    >
      <Icon name="folder" size={15} />
      {#if !homeIcon}{m.view_builds()}{/if}
    </button>
  </div>

  <div class="tabs" class:compact class:tight role="tablist" bind:this={tabsEl} {@attach wheelX}>
    {#if pages}
      {#each pages as p (p.id)}
        {#if renaming === p.id}
          <input
            class="tab rename"
            value={p.label}
            maxlength="40"
            aria-label={m.layout_rename_label()}
            {@attach selectAll}
            onkeydown={(e) => renameKey(e, p.id)}
            onblur={(e) => renameBlur(e, p.id)}
          />
        {:else}
          <button
            role="tab"
            class="tab"
            class:active={pageOpen(p.id)}
            class:torn={p.torn}
            class:pulling={pulling === p.id}
            class:sliding={sliding === p.id}
            data-page={p.id}
            aria-selected={pageOpen(p.id)}
            disabled={!p.usable}
            onclick={() => {
              if (tore) tore = false;
              else layout.openPage(p.id);
            }}
            ondblclick={() => {
              if (layout.editing) renaming = p.id;
            }}
            oncontextmenu={(e) => openPageMenu(e, p.id)}
            onpointerdown={(e) => pullStart(e, p.id, pageTear(p.id), true)}
            onpointermove={pullMove}
            onpointerup={pullEnd}
            onpointercancel={pullEnd}
            title={tabTitle(p, p.torn)}
            aria-label={p.label}
          >
            {#if compact}<Icon name={p.icon} size={16} />{:else}{p.label}{/if}
            {#if p.torn}<span class="out"><Icon name="arrow-square-out" size={11} /></span>{/if}
          </button>
        {/if}
      {/each}
    {:else}
      {#each shownTabs as t (t.id)}
        <button
          role="tab"
          class="tab"
          class:active={build.view === t.id && !appOptions.open}
          class:torn={tabWindows.isTorn(t.id)}
          class:pulling={pulling === t.id}
          aria-selected={build.view === t.id && !appOptions.open}
          disabled={!viewUsable(t.id)}
          onclick={() => {
            if (tore) tore = false;
            else openView(t.id);
          }}
          oncontextmenu={(e) => openMenu(e, t.id)}
          onpointerdown={(e) => pullStart(e, t.id, viewTear(t.id))}
          onpointermove={pullMove}
          onpointerup={pullEnd}
          onpointercancel={pullEnd}
          title={tabTitle(t, tabWindows.isTorn(t.id))}
          aria-label={t.label}
        >
          {#if compact}<Icon name={t.icon} size={16} />{:else}{t.label}{/if}
          {#if tabWindows.isTorn(t.id)}<span class="out"><Icon name="arrow-square-out" size={11} /></span>{/if}
        </button>
      {/each}
    {/if}
  </div>

  <div class="editcell">
    {#if pages && build.loaded}
      {#if layout.editing}
        <button class="tool" title={m.layout_new_page()} aria-label={m.layout_new_page()} onclick={() => layout.newPage()}>
          <Icon name="plus" size={14} />
        </button>
        <button class="done" onclick={() => (layout.editing = false)}>{m.layout_done()}</button>
      {:else}
        <button class="tool" title={m.layout_edit_title()} aria-label={m.layout_edit_title()} onclick={startEdit}>
          <Icon name="pencil" size={14} />
        </button>
      {/if}
    {/if}
  </div>

  <div class="spacer" bind:this={spacerEl}></div>
  <div class="measure" aria-hidden="true">
    <div class="tabs" bind:this={measureEl}>
      {#each labels as t (t.id)}<span class="tab">{t.label}</span>{/each}
    </div>
    <div class="tabs tight" bind:this={measureTightEl}>
      {#each labels as t (t.id)}<span class="tab">{t.label}</span>{/each}
    </div>
    <span class="find" bind:this={measureFindEl}><Icon name="magnifying-glass" size={12} /><span>{m.palette_button()}</span><Kbd keys="Mod+K" /></span>
    <span class="find icon" bind:this={measureFindIconEl}><Icon name="magnifying-glass" size={12} /></span>
    <span class="tab home" bind:this={measureHomeEl}><Icon name="folder" size={15} />{m.view_builds()}</span>
    <span class="tab home icon" bind:this={measureHomeIconEl}><Icon name="folder" size={15} /></span>
    <span class="logo" bind:this={measureLogoEl}><LogoMark class="mark" /><span class="name">PoB <span class="redux">Redux</span></span></span>
    <span class="logo" bind:this={measureLogoMarkEl}><LogoMark class="mark" /></span>
  </div>

  <div class="findcell">
    {#if build.loaded}
      <button
        class="find"
        class:icon={findIcon}
        bind:this={findEl}
        title={findIcon ? `${m.palette_title()} (${shortcutLabel("Mod+K")})` : m.palette_title()}
        aria-label={findIcon ? m.palette_button() : undefined}
        onclick={() => (ui.paletteOpen = true)}
      >
        <Icon name="magnifying-glass" size={12} />
        {#if !findIcon}
          <span>{m.palette_button()}</span>
          <Kbd keys="Mod+K" />
        {/if}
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
      title={osKeys(m.titlebar_settings_title())}
      onclick={() => (appOptions.open = !appOptions.open)}
    >
      <Icon name="gear" size={15} />
    </button>
    {#if !isMac}
      <button class="wc" aria-label={m.titlebar_minimize()} onclick={() => win.minimize()}>
        <svg width="10" height="10" viewBox="0 0 10 10"><path d="M0 5.5h10" stroke="currentColor" stroke-width="1" /></svg>
      </button>
      <button class="wc" aria-label={m.titlebar_maximize()} onclick={() => win.toggleMaximize()}>
        {#if windowFrame.maximized}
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
    {/if}
  </div>
</header>

{#if sideMenu}
  <ContextMenu x={sideMenu.x} y={sideMenu.y} label={m.layout_sidebar()} items={sideItems} onclose={() => (sideMenu = null)} />
{/if}
{#if menu}
  <ContextMenu x={menu.x} y={menu.y} label={m.tab_window_menu()} items={menuItems} onclose={() => (menu = null)} />
{/if}
{#if pageMenu}
  <ContextMenu x={pageMenu.x} y={pageMenu.y} label={m.layout_page_menu()} items={pageMenuItems} onclose={() => (pageMenu = null)} />
{/if}

<style>
  .titlebar {
    height: var(--titlebar-h);
    display: grid;
    grid-template-columns: auto auto minmax(0, auto) auto minmax(0, 1fr) auto auto;
    align-items: stretch;
    background: linear-gradient(90deg, var(--glow), transparent 55%), var(--bg-1);
    border-bottom: 1px solid var(--line-0);
    -webkit-app-region: drag;
  }
  .titlebar :global(:is(button, select):focus-visible) {
    outline: 2px solid var(--focus);
    outline-offset: -2px;
  }
  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    width: var(--sidebar-w);
    min-width: 0;
    padding: 0 10px 0 8px;
    border-right: 1px solid var(--line-0);
  }
  /* Clears the macOS traffic lights. */
  .titlebar.lights .brand {
    padding-left: 72px;
  }
  .logo {
    flex: none;
    height: 26px;
    display: flex;
    align-items: center;
    gap: 9px;
    padding: 0 6px;
    appearance: none;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-0);
    cursor: var(--cursor-pointer, pointer);
  }
  .logo :global(.mark) {
    width: 16px;
    height: 16px;
    flex: none;
  }
  .name {
    font-size: var(--fs-sm);
    font-weight: 800;
    letter-spacing: 0.12em;
    text-transform: uppercase;
    white-space: nowrap;
  }
  .redux {
    color: var(--fg-2);
  }
  .tab.home {
    gap: 7px;
    padding: 0 10px 0 8px;
  }
  .tab.home.icon {
    width: 32px;
    padding: 0;
  }
  .homecell {
    display: flex;
    align-items: center;
    gap: 8px;
    padding-left: 8px;
    -webkit-app-region: no-drag;
  }
  .homecell::after {
    content: "";
    width: 1px;
    height: 16px;
    background: var(--line-1);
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
  .sb:hover:not(:disabled) {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .sb:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .sb.on {
    color: var(--fg-2);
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
  .measure .tabs,
  .measure .find:not(.icon),
  .measure .home:not(.icon),
  .measure .logo {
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
  .tab.sliding {
    color: var(--fg-0);
    background: var(--bg-hover);
    cursor: grabbing;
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
  .tab.rename {
    width: 14ch;
    field-sizing: content;
    min-width: 8ch;
    max-width: 24ch;
    border: 1px solid var(--line-2);
    background: var(--bg-0);
    color: var(--fg-0);
    font: inherit;
    font-size: var(--fs-sm);
    padding: 0 8px;
    cursor: text;
    outline: none;
  }
  .tab.rename:focus {
    border-color: var(--focus);
  }
  .editcell {
    display: flex;
    align-items: center;
    gap: 4px;
    -webkit-app-region: no-drag;
  }
  .tool {
    appearance: none;
    width: 28px;
    height: 26px;
    display: grid;
    place-items: center;
    border: 0;
    border-radius: 6px;
    background: transparent;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
    transition: background-color 120ms ease, color 120ms ease;
  }
  .tool:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .done {
    appearance: none;
    height: 24px;
    margin-right: 4px;
    padding: 0 10px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    background: var(--bg-active);
    color: var(--fg-0);
    font: inherit;
    font-size: var(--fs-xs);
    font-weight: 500;
    white-space: nowrap;
    cursor: var(--cursor-pointer, pointer);
  }
  .done:hover {
    background: var(--bg-hover);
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
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    white-space: nowrap;
  }
  .find:hover {
    background: var(--bg-hover);
    color: var(--fg-1);
  }
  .find.icon {
    justify-content: center;
    width: 30px;
    height: 26px;
    padding: 0;
    border-color: transparent;
    border-radius: 6px;
    background: transparent;
  }
  .find.icon:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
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
    .tab {
      padding: 0 9px;
    }
    .tabs.compact .tab {
      padding: 0;
    }
  }
</style>
