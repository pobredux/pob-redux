export type PanelId = "gear" | "skills" | "health" | "defences" | "passives" | "regex";
export type Column = "left" | "right";
export type Layout = Record<Column, PanelId[]>;

const KEY = "pob-redux:overview-layout";
const COLLAPSED_KEY = "pob-redux:overview-collapsed";
const COLUMNS: Column[] = ["left", "right"];
const DEFAULT: Layout = { left: ["skills", "health"], right: ["gear", "passives", "defences", "regex"] };
// Reset used to save the default it restored, so a saved copy of an old default is not a customisation.
const OLD_DEFAULTS: Layout[] = [{ left: ["gear", "skills"], right: ["health", "defences", "passives", "regex"] }];
const same = (a: Layout, b: Layout) => COLUMNS.every((c) => a[c].join() === b[c].join());
const fresh = (): Layout => ({ left: [...DEFAULT.left], right: [...DEFAULT.right] });

function load(): Layout {
  let saved: Partial<Layout> = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? "{}");
  } catch {}
  const known = new Set<PanelId>([...DEFAULT.left, ...DEFAULT.right]);
  const seen = new Set<PanelId>();
  const out: Layout = { left: [], right: [] };
  for (const c of COLUMNS) {
    for (const id of Array.isArray(saved[c]) ? saved[c] : []) {
      if (known.has(id) && !seen.has(id)) {
        seen.add(id);
        out[c].push(id);
      }
    }
  }
  for (const c of COLUMNS) for (const id of DEFAULT[c]) if (!seen.has(id)) out[c].push(id);
  return OLD_DEFAULTS.some((d) => same(d, out)) ? fresh() : out;
}

function loadCollapsed(): PanelId[] {
  try {
    const saved: unknown = JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]");
    const known = new Set<string>([...DEFAULT.left, ...DEFAULT.right]);
    return Array.isArray(saved) ? saved.filter((id): id is PanelId => known.has(id)) : [];
  } catch {
    return [];
  }
}

class OverviewLayout {
  columns = $state<Layout>(load());
  collapsed = $state<PanelId[]>(loadCollapsed());

  isOpen(id: PanelId): boolean {
    return !this.collapsed.includes(id);
  }

  toggle(id: PanelId) {
    this.collapsed = this.isOpen(id) ? [...this.collapsed, id] : this.collapsed.filter((p) => p !== id);
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify(this.collapsed));
    } catch {}
  }

  get changed(): boolean {
    return !same(this.columns, DEFAULT);
  }

  where(id: PanelId): { column: Column; index: number } {
    const column = COLUMNS.find((c) => this.columns[c].includes(id)) ?? "left";
    return { column, index: this.columns[column].indexOf(id) };
  }

  /** `index` counts only the shown panels, so hidden ones keep their slots. */
  move(id: PanelId, column: Column, index: number, hidden: PanelId[] = []): boolean {
    const from = this.where(id);
    const rest = this.columns[column].filter((p) => p !== id);
    const shown = rest.filter((p) => !hidden.includes(p));
    const before = shown[Math.max(0, index)];
    const at = before ? rest.indexOf(before) : shown.length ? rest.indexOf(shown[shown.length - 1]) + 1 : 0;
    if (from.column === column && from.index === at) return false;
    const next: Layout = { left: this.columns.left.filter((p) => p !== id), right: this.columns.right.filter((p) => p !== id) };
    next[column] = [...rest.slice(0, at), id, ...rest.slice(at)];
    this.columns = next;
    return true;
  }

  nudge(id: PanelId, key: string, hidden: PanelId[] = []): boolean {
    const { column } = this.where(id);
    const index = this.columns[column].filter((p) => !hidden.includes(p)).indexOf(id);
    if (key === "ArrowUp") return index > 0 && this.move(id, column, index - 1, hidden);
    if (key === "ArrowDown") return this.move(id, column, index + 1, hidden);
    const other: Column = column === "left" ? "right" : "left";
    if ((key === "ArrowLeft" && column === "right") || (key === "ArrowRight" && column === "left")) return this.move(id, other, index, hidden);
    return false;
  }

  save() {
    try {
      localStorage.setItem(KEY, JSON.stringify(this.columns));
    } catch {}
  }

  reset() {
    this.columns = fresh();
    try {
      localStorage.removeItem(KEY);
    } catch {}
  }
}

export const overviewLayout = new OverviewLayout();
