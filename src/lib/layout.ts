import type { ViewId } from "$lib/state/build.svelte";
import { viewDef, viewDefs } from "$lib/view-registry";

export type PageView = Exclude<ViewId, "import">;
/** `view.<view>` for a whole view, or `<owner>.<section>` for one section of it. */
export type ModuleId = string;
export type Owner = "overview" | "calcs" | "config" | "items" | "optimise" | "tools" | "sidebar";
export type Stack = { stack: ModuleId[]; active: number };
export type Split = { split: "row" | "column"; sizes: number[]; children: Node[] };
export type Node = Stack | Split;
export type Page = { id: string; title?: string; preset?: PageView; hidden?: true; root: Node };
export type Layout = { version: 1; pages: Page[]; torn: string[] };
export type Path = number[];
export type Zone = "center" | "left" | "right" | "top" | "bottom";

export const pageViews = (): PageView[] => viewDefs().filter((v) => !v.plugin).map((v) => v.id);
const isPageView = (id: string) => viewDef(id) !== null;
const MIN_HEIGHT = 240;

export const OVERVIEW_SECTIONS = ["hero", "gear", "skills", "health", "defences", "passives", "regex"] as const;
export const ITEM_SECTIONS = ["controls", "equipment", "slots", "list", "jewels", "database"] as const;
export type ItemSection = (typeof ITEM_SECTIONS)[number];
export const OPTIMISE_SECTIONS = ["review", "gear", "skills", "tree"] as const;
export const TOOLS_SECTIONS = ["optimise", "regex"] as const;
export const SIDEBAR_SECTIONS = ["minion", "offence", "skill", "attributes", "resources", "mitigation", "resistances", "misc", "fulldps", "warnings", "notcounted"] as const;
export const SIDEBAR_PANEL: ModuleId = "sidebar.panel";

const OWNER: Record<Owner, PageView | null> = { overview: "overview", calcs: "calcs", config: "config", items: "items", optimise: "tools", tools: "tools", sidebar: null };
const FIXED: Partial<Record<Owner, readonly string[]>> = { overview: OVERVIEW_SECTIONS, items: ITEM_SECTIONS, optimise: OPTIMISE_SECTIONS, tools: TOOLS_SECTIONS, sidebar: [...SIDEBAR_SECTIONS, "panel"] };
const SECTION_MIN: Record<Owner, number> = { overview: 300, calcs: 340, config: 380, items: 300, optimise: 380, tools: 560, sidebar: 240 };
const MIN_BY_ID: Record<string, number> = { "overview.hero": 420, "overview.gear": 340, "calcs.controls": 420, "config.controls": 400, "items.controls": 420, "items.equipment": 340, "items.database": 360, "sidebar.panel": 260, "tools.optimise": 760 };

export const moduleOf = (view: PageView): ModuleId => `view.${view}`;

/** The Item database card also shows an opened item, so a page holding it needs no whole Items tab for one. */
export const showsItem = (page: Page) => modules(page.root).includes("items.database");

/** Older saved layouts and settings name the Tools tab "optimise". */
export function renamedView<T>(v: T): T | "tools" {
  return v === "optimise" ? "tools" : v;
}
export const isStack = (node: Node): node is Stack => "stack" in node;

export function parseId(id: ModuleId): { owner: Owner | "view"; section: string } {
  const at = id.indexOf(".");
  return { owner: id.slice(0, at) as Owner | "view", section: id.slice(at + 1) };
}

export function viewOf(id: ModuleId): PageView | null {
  const { owner, section } = parseId(id);
  if (owner === "view") return isPageView(section) ? section : null;
  return OWNER[owner] ?? null;
}

export function isModule(x: unknown): x is ModuleId {
  if (typeof x !== "string") return false;
  const match = /^([a-z]+)\.([A-Za-z0-9_-]{1,48})$/.exec(x);
  if (!match) return false;
  const [, owner, section] = match;
  if (owner === "view") return isPageView(section);
  if (!(owner in OWNER)) return false;
  const fixed = FIXED[owner as Owner];
  return !fixed || fixed.includes(section);
}

export function moduleMinWidth(id: ModuleId) {
  const { owner, section } = parseId(id);
  if (owner === "view") return viewDef(section)?.minWidth ?? 320;
  return MIN_BY_ID[id] ?? SECTION_MIN[owner] ?? 300;
}

export function presetPage(view: PageView): Page {
  return { id: view, preset: view, root: { stack: [moduleOf(view)], active: 0 } };
}

export function defaultLayout(): Layout {
  return { version: 1, pages: pageViews().map(presetPage), torn: [] };
}

export function newPageId(pages: Page[]) {
  for (;;) {
    const id = "p" + Math.random().toString(36).slice(2, 8);
    if (!pages.some((p) => p.id === id)) return id;
  }
}

export function modules(node: Node): ModuleId[] {
  return isStack(node) ? [...node.stack] : node.children.flatMap(modules);
}

export function holds(page: Page, view: PageView) {
  return modules(page.root).includes(moduleOf(view));
}

export function touches(page: Page, view: PageView) {
  return modules(page.root).some((id) => viewOf(id) === view);
}

/** The modules a user sees on the page without switching a stack's tab, in reading order. */
export function visible(node: Node): ModuleId[] {
  if (isStack(node)) return node.stack.length ? [node.stack[node.active] ?? node.stack[0]] : [];
  return node.children.flatMap(visible);
}

export function nodeAt(root: Node, path: Path): Node | null {
  let node: Node | undefined = root;
  for (const i of path) node = node && !isStack(node) ? node.children[i] : undefined;
  return node ?? null;
}

export function stackPath(root: Node, id: ModuleId, path: Path = []): Path | null {
  if (isStack(root)) return root.stack.includes(id) ? path : null;
  for (let i = 0; i < root.children.length; i++) {
    const found = stackPath(root.children[i], id, [...path, i]);
    if (found) return found;
  }
  return null;
}

export function minSize(node: Node, axis: "row" | "column"): number {
  if (isStack(node)) return axis === "row" ? Math.max(0, ...node.stack.map(moduleMinWidth)) : MIN_HEIGHT;
  const mins = node.children.map((child) => minSize(child, axis));
  return node.split === axis ? mins.reduce((a, b) => a + b, 0) : Math.max(0, ...mins);
}

function parseNode(raw: unknown, seen: Set<ModuleId>): Node | null {
  if (!raw || typeof raw !== "object") return null;
  const r = raw as Record<string, unknown>;
  if (Array.isArray(r.stack)) {
    const stack = r.stack.map((id) => (id === "view.optimise" ? moduleOf("tools") : id)).filter((id): id is ModuleId => isModule(id) && !seen.has(id));
    for (const id of stack) seen.add(id);
    return { stack, active: typeof r.active === "number" ? r.active : 0 };
  }
  if ((r.split === "row" || r.split === "column") && Array.isArray(r.children)) {
    const children: Node[] = [];
    const sizes: number[] = [];
    r.children.forEach((c, i) => {
      const node = parseNode(c, seen);
      if (!node) return;
      children.push(node);
      const size = Array.isArray(r.sizes) ? Number(r.sizes[i]) : NaN;
      sizes.push(Number.isFinite(size) && size > 0 ? size : 1);
    });
    return { split: r.split, sizes, children };
  }
  return null;
}

export function parseRoot(raw: unknown): Node | null {
  const root = parseNode(raw, new Set());
  if (!root) return null;
  const fixed = normalize(root);
  return modules(fixed).length ? fixed : null;
}

export function parseLayout(text: string | null): Layout {
  let raw: unknown;
  try {
    raw = text ? JSON.parse(text) : null;
  } catch {
    raw = null;
  }
  const r = raw && typeof raw === "object" ? (raw as Record<string, unknown>) : {};
  const pages: Page[] = [];
  for (const p of Array.isArray(r.pages) ? r.pages : []) {
    if (!p || typeof p !== "object") continue;
    const id = (p as Record<string, unknown>).id;
    if (typeof id !== "string" || !/^[a-z0-9-]{1,40}$/.test(id) || pages.some((q) => q.id === id)) continue;
    const root = parseNode((p as Record<string, unknown>).root, new Set());
    if (!root) continue;
    const title = (p as Record<string, unknown>).title;
    const preset = renamedView((p as Record<string, unknown>).preset);
    pages.push({
      id,
      ...(typeof title === "string" && title.trim() ? { title: title.trim().slice(0, 40) } : {}),
      ...(typeof preset === "string" && isPageView(preset) ? { preset } : {}),
      ...((p as Record<string, unknown>).hidden === true ? { hidden: true as const } : {}),
      root: normalize(root),
    });
  }
  if (!pages.length) return defaultLayout();
  const torn = Array.isArray(r.torn) ? r.torn.filter((id): id is string => typeof id === "string" && pages.some((p) => p.id === id)) : [];
  const docked = pages.filter((p) => !torn.includes(p.id));
  if (docked.length && docked.every((p) => p.hidden)) delete docked[0].hidden;
  return { version: 1, pages, torn };
}

/** Drops empty stacks, unwraps one-child splits and flattens a split into a parent of the same direction. */
export function normalize(root: Node): Node {
  const fix = (node: Node): Node | null => {
    if (isStack(node)) {
      if (!node.stack.length) return null;
      return { stack: node.stack, active: Math.min(Math.max(0, Math.round(node.active) || 0), node.stack.length - 1) };
    }
    const children: Node[] = [];
    const sizes: number[] = [];
    node.children.forEach((child, i) => {
      const fixed = fix(child);
      if (!fixed) return;
      const size = node.sizes[i] > 0 ? node.sizes[i] : 1;
      if (!isStack(fixed) && fixed.split === node.split) {
        const total = fixed.sizes.reduce((a, b) => a + b, 0);
        fixed.children.forEach((grand, j) => {
          children.push(grand);
          sizes.push((size * fixed.sizes[j]) / total);
        });
      } else {
        children.push(fixed);
        sizes.push(size);
      }
    });
    if (!children.length) return null;
    if (children.length === 1) return children[0];
    const total = sizes.reduce((a, b) => a + b, 0);
    return { split: node.split, sizes: sizes.map((s) => s / total), children };
  };
  return fix(root) ?? { stack: [], active: 0 };
}

function parentOf(root: Node, target: Node): { parent: Split; index: number } | null {
  if (isStack(root)) return null;
  const index = root.children.indexOf(target);
  if (index >= 0) return { parent: root, index };
  for (const child of root.children) {
    const found = parentOf(child, target);
    if (found) return found;
  }
  return null;
}

export function removeModule(root: Node, id: ModuleId): Node {
  const copy = structuredClone(root);
  const path = stackPath(copy, id);
  if (!path) return root;
  const stack = nodeAt(copy, path) as Stack;
  const at = stack.stack.indexOf(id);
  stack.stack.splice(at, 1);
  if (stack.active >= at && stack.active > 0) stack.active--;
  return normalize(copy);
}

/** Puts `id` into the stack at `target`: its centre stacks it there, an edge splits the stack on that side. */
export function dropModule(root: Node, id: ModuleId, target: Path, zone: Zone): Node {
  const copy = structuredClone(root);
  const into = nodeAt(copy, target);
  if (!into || !isStack(into)) return root;
  const from = stackPath(copy, id);
  const source = from ? (nodeAt(copy, from) as Stack) : null;
  if (source === into && (zone === "center" || into.stack.length === 1)) return root;
  if (source) {
    const at = source.stack.indexOf(id);
    source.stack.splice(at, 1);
    if (source.active >= at && source.active > 0) source.active--;
  }
  if (zone === "center" || (!into.stack.length && into === copy)) {
    into.stack.push(id);
    into.active = into.stack.length - 1;
    return normalize(copy);
  }
  const split = zone === "left" || zone === "right" ? "row" : "column";
  const before = zone === "left" || zone === "top";
  const fresh: Stack = { stack: [id], active: 0 };
  const place = parentOf(copy, into);
  if (place && place.parent.split === split) {
    const half = place.parent.sizes[place.index] / 2;
    place.parent.sizes[place.index] = half;
    place.parent.children.splice(place.index + (before ? 0 : 1), 0, fresh);
    place.parent.sizes.splice(place.index + (before ? 0 : 1), 0, half);
    return normalize(copy);
  }
  const wrapped: Split = { split, sizes: [0.5, 0.5], children: before ? [fresh, into] : [into, fresh] };
  if (!place) return normalize(wrapped);
  place.parent.children[place.index] = wrapped;
  return normalize(copy);
}

/** Puts `id` along one edge of the whole page. */
export function edgeModule(root: Node, id: ModuleId, zone: Exclude<Zone, "center">): Node {
  const rest = removeModule(root, id);
  const fresh: Stack = { stack: [id], active: 0 };
  if (isStack(rest) && !rest.stack.length) return fresh;
  const split = zone === "left" || zone === "right" ? "row" : "column";
  const before = zone === "left" || zone === "top";
  const share = !isStack(rest) && rest.split === split ? 1 / (rest.children.length + 1) : 0.5;
  return normalize({ split, sizes: before ? [share, 1 - share] : [1 - share, share], children: before ? [fresh, rest] : [rest, fresh] });
}

export function setSizes(root: Node, path: Path, sizes: number[]): Node {
  const copy = structuredClone(root);
  const node = nodeAt(copy, path);
  if (!node || isStack(node) || node.sizes.length !== sizes.length) return root;
  node.sizes = sizes;
  return copy;
}

export function activate(root: Node, path: Path, index: number): Node {
  const copy = structuredClone(root);
  const node = nodeAt(copy, path);
  if (!node || !isStack(node) || index < 0 || index >= node.stack.length) return root;
  node.active = index;
  return copy;
}
