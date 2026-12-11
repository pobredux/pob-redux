import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import type { IconName } from "$lib/components/Icon.svelte";
import { build, type ViewId } from "$lib/state/build.svelte";
import { appOptions } from "$lib/state/options.svelte";
import { ui, type Jump } from "$lib/state/ui.svelte";
import { layout } from "$lib/state/layout.svelte";
import { IS_MAIN_WINDOW, TAB_PAGE, TAB_SIDEBAR, TAB_VIEW, WINDOW_LABEL } from "$lib/window";
import { renamedView } from "$lib/layout";
import { m } from "$lib/paraglide/messages";

const TORN_KEY = "pob-redux:torn-tabs";
const SIDEBAR_KEY = "pob-redux:sidebar-window";
const SIDEBAR = "sidebar";
const boundsKey = (key: string) => `pob-redux:tab-window:${key}`;

export type Tab = { id: ViewId; label: string; key: string; icon: IconName };

/** Call inside `$derived`, so the labels follow a language change. */
export function tabList(): Tab[] {
  return [
    { id: "overview", label: m.view_overview(), key: "1", icon: "squares-four" },
    { id: "tree", label: m.view_tree(), key: "2", icon: "graph" },
    { id: "skills", label: m.view_skills(), key: "3", icon: "diamonds-four" },
    { id: "items", label: m.view_items(), key: "4", icon: "sword" },
    { id: "calcs", label: m.view_calcs(), key: "5", icon: "calculator" },
    { id: "config", label: m.view_config(), key: "6", icon: "sliders-horizontal" },
    { id: "notes", label: m.view_notes(), key: "7", icon: "note-pencil" },
    { id: "party", label: m.view_party(), key: "8", icon: "users-three" },
    { id: "tools", label: m.view_tools(), key: "9", icon: "wrench" },
    { id: "compare", label: m.view_compare(), key: "", icon: "scales" },
    { id: "graph", label: m.view_graph(), key: "", icon: "share-network" },
  ];
}

export function tearable(view: ViewId) {
  return view !== "import" && view !== "graph"; // the graph keeps its file and scores in the main window
}

type Bounds = { x: number; y: number; width: number; height: number };

export function savedBounds(key: string): Bounds | null {
  try {
    const b = JSON.parse(localStorage.getItem(boundsKey(key)) ?? "null");
    return b && [b.x, b.y, b.width, b.height].every(Number.isFinite) ? b : null;
  } catch {
    return null;
  }
}

/** Torn-off windows keep their own place and size, so the next tear-off or start puts them back there. */
export async function rememberBounds() {
  const key = TAB_PAGE ? `page-${TAB_PAGE}` : TAB_SIDEBAR ? SIDEBAR : TAB_VIEW;
  if (!key) return;
  const win = getCurrentWindow();
  if (await win.isMaximized().catch(() => true)) return;
  try {
    const f = await win.scaleFactor();
    const pos = (await win.outerPosition()).toLogical(f);
    const size = (await win.innerSize()).toLogical(f);
    localStorage.setItem(boundsKey(key), JSON.stringify({ x: pos.x, y: pos.y, width: size.width, height: size.height }));
  } catch {}
}

class TabsStore {
  /** Tabs in their own window, in the order they were torn off. Kept across starts. */
  torn = $state<ViewId[]>([]);

  constructor() {
    try {
      const saved = JSON.parse(localStorage.getItem(TORN_KEY) ?? "[]");
      if (Array.isArray(saved)) this.torn = saved.map(renamedView).filter((v): v is ViewId => typeof v === "string" && tearable(v as ViewId));
      const old = localStorage.getItem(boundsKey("optimise"));
      if (old && !localStorage.getItem(boundsKey("tools"))) localStorage.setItem(boundsKey("tools"), old);
    } catch {}
  }

  isTorn(view: ViewId) {
    return this.torn.includes(view);
  }

  async tearOff(view: ViewId, atCursor = false) {
    if (!tearable(view)) return;
    try {
      await invoke("tab_window_open", { view, bounds: savedBounds(view), atCursor });
    } catch (e) {
      build.error = String(e);
      return;
    }
    if (!this.isTorn(view)) this.set([...this.torn, view]);
    if (build.view === view) build.view = this.firstDocked();
  }

  show(view: ViewId) {
    void invoke("tab_window_open", { view, bounds: null }).catch(() => {});
  }

  dock(view: ViewId) {
    void invoke("tab_window_close", { view }).catch(() => {});
  }

  dockAll() {
    for (const view of this.torn) this.dock(view);
    this.set([]);
  }

  /** Reopens the windows that were open when the app last closed. */
  restore() {
    for (const view of this.torn) {
      void invoke("tab_window_open", { view, bounds: savedBounds(view) }).catch(() => this.closed(view));
    }
    if (this.isTorn(build.view)) build.view = this.firstDocked();
  }

  init() {
    void listen<string>("tab-window:closed", (e) => {
      if (e.payload === SIDEBAR) sidebarWindow.closed();
      else if (e.payload.startsWith("page-")) layout.closed(e.payload.slice(5), false);
      else this.closed(e.payload as ViewId);
    });
    void listen<string>("tab-window:dock", (e) => {
      if (e.payload === SIDEBAR) return sidebarWindow.closed(true);
      if (e.payload.startsWith("page-")) return layout.closed(e.payload.slice(5), true);
      this.closed(e.payload as ViewId);
      appOptions.open = false;
      build.view = e.payload as ViewId;
    });
    void listen<{ view: ViewId; jump: Jump | null }>("tab:goto", (e) => goTo(e.payload.view, e.payload.jump));
    void listen<"save" | "save-as">("tab:command", (e) => {
      void getCurrentWindow().setFocus();
      void (e.payload === "save-as" ? build.saveAs() : build.save());
    });
  }

  private closed(view: ViewId) {
    if (this.isTorn(view)) this.set(this.torn.filter((v) => v !== view));
  }

  private firstDocked(): ViewId {
    return (["overview", ...tabList().map((t) => t.id)] as ViewId[]).find((v) => tearable(v) && !this.isTorn(v)) ?? "import";
  }

  private set(torn: ViewId[]) {
    this.torn = torn;
    try {
      localStorage.setItem(TORN_KEY, JSON.stringify(torn));
    } catch {}
  }
}

export const tabs = new TabsStore();

class SidebarWindowStore {
  /** The main window's sidebar is in its own window. Kept across starts. */
  open = $state(localStorage.getItem(SIDEBAR_KEY) === "1");

  async detach() {
    try {
      await invoke("tab_window_open", { view: SIDEBAR, bounds: savedBounds(SIDEBAR) });
    } catch (e) {
      build.error = String(e);
      return;
    }
    this.set(true);
  }

  dock() {
    void invoke("tab_window_close", { view: SIDEBAR }).catch(() => {});
    this.closed(true);
  }

  restore() {
    if (this.open) void invoke("tab_window_open", { view: SIDEBAR, bounds: savedBounds(SIDEBAR) }).catch(() => this.set(false));
  }

  /** Its window closed; `show` when the user docked it, so it comes back even if the main sidebar was hidden. */
  closed(show = false) {
    this.set(false);
    if (show && ui.sidebarCollapsed) ui.toggleSidebar();
  }

  private set(open: boolean) {
    this.open = open;
    try {
      if (open) localStorage.setItem(SIDEBAR_KEY, "1");
      else localStorage.removeItem(SIDEBAR_KEY);
    } catch {}
  }
}

export const sidebarWindow = new SidebarWindowStore();

/** Shows `view`, in whichever window holds it, and hands it `jump` if one is given. */
export function goTo(view: ViewId, jump: Jump | null = null) {
  if (TAB_PAGE) {
    const page = layout.page;
    if (page && view !== "import" && view !== "graph" && layout.fits(view, jump)(page)) {
      ui.jump = jump;
      build.view = view;
      layout.reveal(page, view);
      return;
    }
    void emitTo("main", "tab:goto", { view, jump });
    void invoke("main_window_focus");
    return;
  }
  if (TAB_SIDEBAR) {
    void emitTo("main", "tab:goto", { view, jump });
    void invoke("main_window_focus");
    return;
  }
  if (TAB_VIEW) {
    if (view === TAB_VIEW) {
      ui.jump = jump;
      return;
    }
    void emitTo("main", "tab:goto", { view, jump });
    void invoke("main_window_focus");
    return;
  }
  if (IS_MAIN_WINDOW && layout.on && view !== "import" && view !== "graph") {
    if (layout.routeToWindow(view, jump)) return;
  } else if (IS_MAIN_WINDOW && tabs.isTorn(view)) {
    if (jump) void emitTo(`tab-${view}`, "tab:jump", jump);
    tabs.show(view);
    return;
  }
  appOptions.open = false;
  ui.jump = jump;
  build.view = view;
}

/** Re-pulls the build whenever another window or the assistant changes it; `itemWindow.init` covers the item window. */
export async function followOtherWindows(): Promise<() => void> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const resync = () => {
    clearTimeout(timer);
    timer = setTimeout(() => void build.sync().catch(() => {}), 40);
  };
  const offs: UnlistenFn[] = [
    await listen<{ from?: string } | null>("build:edited", (e) => {
      if (e.payload?.from === WINDOW_LABEL) return;
      // The main window counts edits made anywhere, for the assistant's Undo warning.
      if (IS_MAIN_WINDOW) build.userEdits++;
      resync();
    }),
  ];
  if (TAB_VIEW || TAB_PAGE || TAB_SIDEBAR) offs.push(await listen("mcp:changed", resync));
  if (TAB_VIEW) offs.push(await listen<Jump>("tab:jump", (e) => (ui.jump = e.payload)));
  if (TAB_PAGE) offs.push(await listen<{ view: ViewId; jump: Jump | null }>("tab:goto-page", (e) => goTo(e.payload.view, e.payload.jump)));
  return () => {
    clearTimeout(timer);
    for (const off of offs) off();
  };
}
