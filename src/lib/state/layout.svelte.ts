import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import {
  activate,
  defaultLayout,
  dropModule,
  edgeModule,
  holds,
  isStack,
  moduleOf,
  modules,
  newPageId,
  nodeAt,
  parseLayout,
  presetPage,
  removeModule,
  setSizes,
  showsItem,
  stackPath,
  touches,
  viewOf,
  visible,
  type Layout,
  type ModuleId,
  type Node,
  type Page,
  type PageView,
  type Path,
  type Zone,
} from "$lib/layout";
import { build, type ViewId } from "$lib/state/build.svelte";
import { game } from "$lib/state/game.svelte";
import { appOptions } from "$lib/state/options.svelte";
import { savedBounds, tabs } from "$lib/state/tabs.svelte";
import { viewShown } from "$lib/state/plugins.svelte";
import { viewDef } from "$lib/view-registry";
import { ui, type Jump } from "$lib/state/ui.svelte";
import { IS_MAIN_WINDOW, TAB_PAGE, WINDOW_LABEL } from "$lib/window";
import { m } from "$lib/paraglide/messages";
import { layoutCode, type SharedPage } from "$lib/layout-code";

const pageKey = (g: string) => `pob-redux:layout-page:${g}`;

export type PickerAt = { x: number; y: number; page: string; path: Path | null; zone: Zone };
const windowOf = (id: string) => `page-${id}`;

class LayoutStore {
  data = $state.raw<Layout>(defaultLayout());
  pageId = $state("overview");
  editing = $state(false);
  /** A view no docked page holds, shown in the page area until the user goes back. */
  fallback = $state<PageView | null>(null);
  /** The module picker, adding to the stack at `path` (by `zone`), or along the page's edge when `path` is null. */
  picker = $state<PickerAt | null>(null);
  error = $state<string | null>(null);
  private game: string | null = null;
  private saveTimer = 0;
  private claimed: PageView | null = null;

  get on() {
    return ui.customLayout;
  }

  get page(): Page | null {
    if (TAB_PAGE) return this.find(TAB_PAGE);
    const current = this.find(this.pageId);
    return current && this.docked().includes(current) ? current : (this.shown()[0] ?? this.docked()[0] ?? null);
  }

  find(id: string) {
    return this.data.pages.find((p) => p.id === id) ?? null;
  }

  /** Call inside `$derived`, so preset names follow a language change. */
  title(page: Page) {
    if (page.title) return page.title;
    const def = page.preset ? viewDef(page.preset) : null;
    return def?.label() ?? m.layout_page_untitled();
  }

  isTorn(id: string) {
    return this.data.torn.includes(id);
  }

  /** Docked pages, leaving out a view page for the other game or a plugin that is off. */
  docked() {
    return this.data.pages.filter((p) => !this.isTorn(p.id) && (!p.preset || viewShown(p.preset)));
  }

  /** Docked pages the tab bar lists. */
  shown() {
    return this.docked().filter((p) => !p.hidden);
  }

  private othersShown(id: string) {
    return this.shown().some((p) => p.id !== id);
  }

  canTear(id: string) {
    return !this.isTorn(id) && this.othersShown(id);
  }

  canRemove(id: string) {
    return this.data.pages.length > 1 && (this.isTorn(id) || this.othersShown(id));
  }

  canHide(id: string) {
    return !this.isTorn(id) && !this.find(id)?.hidden && this.othersShown(id);
  }

  setHidden(id: string, hidden: boolean) {
    if (hidden && !this.canHide(id)) return;
    this.setPage(id, (p) => {
      const { hidden: _, ...rest } = p;
      return hidden ? { ...rest, hidden: true } : rest;
    });
    if (hidden && this.pageId === id && !TAB_PAGE) this.openPage(this.shown()[0].id);
  }

  showAll() {
    this.commit({ ...this.data, pages: this.data.pages.map(({ hidden: _, ...p }) => p) });
  }

  async load(g: string) {
    const switched = this.game !== null && this.game !== g;
    this.game = g;
    let text: string | null = null;
    try {
      text = await invoke<string | null>("layout_load", { game: g });
    } catch (e) {
      this.error = String(e);
    }
    if (this.game !== g) return;
    const before = this.data.torn;
    this.data = parseLayout(text);
    if (TAB_PAGE) return;
    if (switched) for (const id of before) void invoke("tab_window_close", { view: windowOf(id) }).catch(() => {});
    const remembered = localStorage.getItem(pageKey(g));
    this.pageId = (remembered && this.find(remembered) && !this.isTorn(remembered) && !this.find(remembered)?.hidden ? remembered : this.shown()[0]?.id) ?? "overview";
    this.fallback = null;
    if (this.on) {
      this.restore();
      this.follow(build.view);
    }
  }

  init() {
    void listen<{ game: string; from: string }>("layout:changed", (e) => {
      if (e.payload.from !== WINDOW_LABEL && e.payload.game === this.game) void this.reload();
    });
  }

  private async reload() {
    const text = await invoke<string | null>("layout_load", { game: this.game }).catch(() => null);
    this.data = parseLayout(text);
    if (!TAB_PAGE && (!this.find(this.pageId) || this.isTorn(this.pageId))) this.pageId = this.shown()[0]?.id ?? this.pageId;
  }

  private commit(next: Layout) {
    this.data = next;
    clearTimeout(this.saveTimer);
    const g = this.game;
    if (!g) return;
    this.saveTimer = window.setTimeout(() => {
      invoke("layout_save", { game: g, json: JSON.stringify(this.data, null, 2) }).catch((e) => (this.error = String(e)));
    }, 150);
  }

  private setPage(id: string, change: (page: Page) => Page | null) {
    this.commit({
      ...this.data,
      pages: this.data.pages.flatMap((p) => {
        if (p.id !== id) return [p];
        const next = change(p);
        return next ? [next] : [];
      }),
    });
  }

  private setRoot(id: string, root: Node) {
    this.setPage(id, (p) => (p.root === root ? p : { ...p, root }));
  }

  setOn(on: boolean) {
    if (on === this.on) return;
    ui.setCustomLayout(on);
    this.editing = false;
    this.fallback = null;
    if (on) {
      tabs.dockAll();
      this.restore();
      this.follow(build.view);
    } else {
      for (const id of this.data.torn) void invoke("tab_window_close", { view: windowOf(id) }).catch(() => {});
    }
  }

  openPage(id: string) {
    const page = this.find(id);
    if (!page) return;
    if (this.isTorn(id)) {
      void invoke("tab_window_open", { view: windowOf(id), bounds: null }).catch(() => {});
      return;
    }
    appOptions.open = false;
    this.pageId = id;
    this.fallback = null;
    localStorage.setItem(pageKey(this.game ?? ""), id);
    const first = visible(page.root).map(viewOf).find((v) => v !== null);
    if (first) this.claim(first);
    else if (build.view === "import") this.claim("overview");
  }

  /** Makes `view` current from inside the page, which never navigates away from it. */
  claim(view: PageView) {
    if (build.view === view) return;
    this.claimed = view;
    build.view = view;
  }

  /** Brings `view` into sight after something asked for it: a module on this page, another page, or the fallback. */
  follow(view: ViewId) {
    if (!this.on || view === "import" || TAB_PAGE) return;
    const target = view as PageView;
    const claimed = this.claimed === target;
    this.claimed = null;
    if (claimed) {
      this.fallback = null;
      return;
    }
    const fits = this.fits(target);
    const current = this.page;
    if (current && fits(current)) {
      this.fallback = null;
      this.reveal(current, target);
      return;
    }
    const other = this.shown().find((p) => holds(p, target)) ?? this.shown().find(fits);
    if (other) {
      this.pageId = other.id;
      localStorage.setItem(pageKey(this.game ?? ""), other.id);
      this.fallback = null;
      this.reveal(other, target);
      return;
    }
    this.fallback = target;
  }

  /** A page fits `view` when it shows it whole, or shows a section of it that any jump can use. */
  fits(view: PageView, jump: Jump | null = ui.jump) {
    const whole = jump?.view === view;
    return (page: Page) => holds(page, view) || (whole ? view === "items" && showsItem(page) : touches(page, view));
  }

  /** A torn-off page window holding `view`, when no docked page holds it. */
  routeToWindow(view: PageView, jump: Jump | null) {
    const fits = this.fits(view, jump);
    if (this.shown().some(fits)) return false;
    const torn = this.data.pages.find((p) => this.isTorn(p.id) && fits(p));
    if (!torn) return false;
    void emitTo(`tab-${windowOf(torn.id)}`, "tab:goto-page", { view, jump });
    void invoke("tab_window_open", { view: windowOf(torn.id), bounds: null }).catch(() => {});
    return true;
  }

  reveal(page: Page, view: PageView) {
    const shown = visible(page.root);
    const own = modules(page.root).filter((m) => viewOf(m) === view);
    const id = own.includes(moduleOf(view)) ? moduleOf(view) : shown.some((m) => viewOf(m) === view) ? null : own[0];
    if (id) this.showModule(page, id);
  }

  /** Brings the tab of `id` to the front of its stack. */
  showModule(page: Page, id: ModuleId) {
    const path = stackPath(page.root, id);
    const node = path && nodeAt(page.root, path);
    if (path && node && isStack(node) && node.stack[node.active] !== id) this.setRoot(page.id, activate(page.root, path, node.stack.indexOf(id)));
  }

  back() {
    this.openPage(this.page?.id ?? this.pageId);
  }

  activate(page: Page, path: Path, index: number) {
    this.setRoot(page.id, activate(page.root, path, index));
  }

  resize(page: Page, path: Path, sizes: number[], save: boolean) {
    const root = setSizes(page.root, path, sizes);
    if (save) this.setRoot(page.id, root);
    else this.data = { ...this.data, pages: this.data.pages.map((p) => (p.id === page.id ? { ...p, root } : p)) };
  }

  drop(page: Page, id: ModuleId, target: Path, zone: Zone) {
    this.setRoot(page.id, dropModule(page.root, id, target, zone));
  }

  close(page: Page, id: ModuleId) {
    this.setRoot(page.id, removeModule(page.root, id));
  }

  add(page: Page, id: ModuleId, target: Path) {
    this.drop(page, id, target, "center");
  }

  place(at: PickerAt, id: ModuleId) {
    const page = this.find(at.page);
    if (!page) return;
    const empty = isStack(page.root) && !page.root.stack.length;
    if (empty) this.setRoot(page.id, dropModule(page.root, id, [], "center"));
    else if (at.path) this.drop(page, id, at.path, at.zone);
    else this.setRoot(page.id, edgeModule(page.root, id, at.zone === "center" ? "right" : at.zone));
  }

  newPage() {
    const n = this.data.pages.length + 1;
    const page: Page = { id: newPageId(this.data.pages), title: m.layout_page_n({ n }), root: { stack: [], active: 0 } };
    this.commit({ ...this.data, pages: [...this.data.pages, page] });
    this.openPage(page.id);
    this.editing = true;
  }

  rename(id: string, title: string) {
    const clean = title.trim().slice(0, 40);
    this.setPage(id, (p) => {
      const { title: _, ...rest } = p;
      return clean ? { ...rest, title: clean } : rest;
    });
  }

  move(id: string, by: number) {
    const pages = [...this.data.pages];
    const at = pages.findIndex((p) => p.id === id);
    const to = at + by;
    if (at < 0 || to < 0 || to >= pages.length) return;
    [pages[at], pages[to]] = [pages[to], pages[at]];
    this.commit({ ...this.data, pages });
  }

  moveTo(id: string, onto: string) {
    const pages = [...this.data.pages];
    const from = pages.findIndex((p) => p.id === id);
    const to = pages.findIndex((p) => p.id === onto);
    if (from < 0 || to < 0 || from === to) return;
    pages.splice(to, 0, pages.splice(from, 1)[0]);
    this.commit({ ...this.data, pages });
  }

  canReset(page: Page) {
    if (!page.preset) return false;
    const preset = presetPage(page.preset);
    return JSON.stringify(page.root) !== JSON.stringify(preset.root) || page.title !== undefined;
  }

  reset(id: string) {
    this.setPage(id, (p) => (p.preset ? { ...presetPage(p.preset), id: p.id } : p));
  }

  remove(id: string) {
    if (!this.canRemove(id)) return;
    if (this.isTorn(id)) void invoke("tab_window_close", { view: windowOf(id) }).catch(() => {});
    const pages = this.data.pages.filter((p) => p.id !== id);
    this.commit({ ...this.data, pages, torn: this.data.torn.filter((t) => t !== id) });
    if (this.pageId === id && !TAB_PAGE) this.openPage(this.shown()[0]?.id ?? pages[0].id);
  }

  resetAll() {
    for (const id of this.data.torn) void invoke("tab_window_close", { view: windowOf(id) }).catch(() => {});
    this.commit(defaultLayout());
    this.pageId = this.data.pages[0].id;
    this.follow(build.view);
  }

  async code(id: string) {
    const page = this.find(id);
    return page ? layoutCode({ title: this.title(page), root: page.root }) : null;
  }

  addShared(shared: SharedPage) {
    const title = shared.title || m.layout_page_n({ n: this.data.pages.length + 1 });
    const page: Page = { id: newPageId(this.data.pages), title, root: shared.root };
    this.commit({ ...this.data, pages: [...this.data.pages, page] });
    this.openPage(page.id);
  }

  async files() {
    const read = (g: string) => invoke<string | null>("layout_load", { game: g }).catch(() => null);
    const [poe1, poe2] = await Promise.all([read("poe1"), read("poe2")]);
    return { poe1, poe2 };
  }

  async replaceFiles(layouts: Partial<Record<string, Layout>>) {
    clearTimeout(this.saveTimer);
    const torn = this.data.torn;
    const next = this.game ? layouts[this.game] : undefined;
    if (next) this.data = next;
    for (const id of torn) await invoke("tab_window_close", { view: windowOf(id) }).catch(() => {});
    for (const [g, value] of Object.entries(layouts)) await invoke("layout_save", { game: g, json: JSON.stringify(value, null, 2) });
  }

  async tearOff(id: string, atCursor = false) {
    if (!this.canTear(id)) return;
    try {
      await invoke("tab_window_open", { view: windowOf(id), bounds: savedBounds(windowOf(id)), atCursor });
    } catch (e) {
      build.error = String(e);
      return;
    }
    if (!this.isTorn(id)) this.commit({ ...this.data, torn: [...this.data.torn, id] });
    if (this.pageId === id) {
      const next = this.shown()[0];
      if (next) this.openPage(next.id);
    }
  }

  dock(id: string) {
    void invoke("tab_window_close", { view: windowOf(id) }).catch(() => {});
  }

  /** The window of a torn page closed: by Dock, its own button or the OS. */
  closed(id: string, show: boolean) {
    if (this.isTorn(id)) this.commit({ ...this.data, torn: this.data.torn.filter((t) => t !== id) });
    if (show) this.openPage(id);
  }

  private restore() {
    if (!IS_MAIN_WINDOW) return;
    for (const id of this.data.torn) {
      void invoke("tab_window_open", { view: windowOf(id), bounds: savedBounds(windowOf(id)) }).catch(() => this.closed(id, false));
    }
    if (this.isTorn(this.pageId)) this.pageId = this.shown()[0]?.id ?? this.pageId;
  }
}

export const layout = new LayoutStore();
