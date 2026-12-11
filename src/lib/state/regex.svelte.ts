import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import type { SlotInfo } from "$lib/engine.svelte";
import { slotLabel } from "$lib/pob-labels";
import type { RareMatchMode, RareModPick, RarityFilter, RegexMode } from "$lib/regex";
import { game, GAMES, type Game } from "$lib/state/game.svelte";
import { OVERLAY_KIND } from "$lib/window";

export type RegexTypePicks = {
  type: string;
  base: string;
  sources: string[];
  rarePicks: Record<string, RareModPick>;
  magicPicks: Record<string, string[]>;
};

export type RegexDraft = RegexTypePicks & {
  mode: RegexMode;
  rareMatchMode: RareMatchMode;
  magicRequireBoth: boolean;
  magicMatchOpenAffix: boolean;
  minIlvl: number | null;
  includeBaseName: boolean;
  includeItemClass: boolean;
  rarityFilter: RarityFilter;
  customText: string;
  others: RegexTypePicks[];
};

export type SavedRegex = { id: string; name: string; query: string; draft: RegexDraft; at: number };

export type RegexTarget = { slot: string; slotTitle: string; itemId: number | null };

export function regexTarget(slot: string, slots: Pick<SlotInfo, "slot" | "label" | "itemId">[]): RegexTarget {
  const s = slots.find((x) => x.slot === slot);
  return { slot, slotTitle: slotLabel(s?.label ?? slot), itemId: s && s.itemId > 0 ? s.itemId : null };
}

export function emptyDraft(): RegexDraft {
  return {
    type: "",
    base: "",
    sources: [],
    mode: "rare",
    rareMatchMode: "all",
    magicRequireBoth: false,
    magicMatchOpenAffix: false,
    rarePicks: {},
    magicPicks: {},
    minIlvl: null,
    includeBaseName: false,
    includeItemClass: false,
    rarityFilter: "none",
    customText: "",
    others: [],
  };
}

const PREFIX = "pob-redux:regex:";

const str = (v: unknown, f: string) => (typeof v === "string" ? v : f);
const bool = (v: unknown) => v === true;
const obj = (v: unknown) => (v && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : {});
const strings = (v: unknown) => (Array.isArray(v) ? v.filter((s): s is string => typeof s === "string") : []);

function parseTypePicks(r: Record<string, unknown>): RegexTypePicks {
  const t: RegexTypePicks = { type: str(r.type, ""), base: str(r.base, ""), sources: strings(r.sources), rarePicks: {}, magicPicks: {} };
  for (const [k, v] of Object.entries(obj(r.rarePicks))) {
    const p = obj(v);
    if (p.action !== "include" && p.action !== "exclude") continue;
    t.rarePicks[k] = {
      familyId: k,
      action: p.action,
      minTier: typeof p.minTier === "number" ? p.minTier : null,
      minValue: typeof p.minValue === "number" ? p.minValue : null,
    };
  }
  for (const [k, v] of Object.entries(obj(r.magicPicks))) {
    const ids = strings(v);
    if (ids.length) t.magicPicks[k] = ids;
  }
  return t;
}

export function hasPicks(t: Pick<RegexTypePicks, "rarePicks" | "magicPicks">): boolean {
  return Object.keys(t.rarePicks).length > 0 || Object.keys(t.magicPicks).length > 0;
}

function parseDraft(raw: unknown): RegexDraft {
  const d = emptyDraft();
  if (!raw || typeof raw !== "object") return d;
  const r = raw as Record<string, unknown>;
  Object.assign(d, parseTypePicks(r));
  d.mode = r.mode === "magic" ? "magic" : "rare";
  d.rareMatchMode = r.rareMatchMode === "any" || r.rareMatchMode === "prefix_and_suffix" ? r.rareMatchMode : "all";
  d.magicRequireBoth = bool(r.magicRequireBoth);
  d.magicMatchOpenAffix = bool(r.magicMatchOpenAffix);
  d.others = (Array.isArray(r.others) ? r.others : [])
    .map((o) => parseTypePicks(obj(o)))
    .filter((o) => o.type && o.base && o.type !== d.type && hasPicks(o));
  d.minIlvl = typeof r.minIlvl === "number" && Number.isFinite(r.minIlvl) ? r.minIlvl : null;
  d.includeBaseName = bool(r.includeBaseName);
  d.includeItemClass = bool(r.includeItemClass);
  d.rarityFilter = r.rarityFilter === "normal" || r.rarityFilter === "magic" || r.rarityFilter === "rare" ? r.rarityFilter : "none";
  d.customText = str(r.customText, "");
  return d;
}

function read(g: Game): SavedRegex[] {
  try {
    const raw: unknown = JSON.parse(localStorage.getItem(PREFIX + g) ?? "[]");
    if (!Array.isArray(raw)) return [];
    return raw.flatMap((e): SavedRegex[] => {
      if (!e || typeof e !== "object") return [];
      const r = e as Record<string, unknown>;
      if (typeof r.id !== "string" || typeof r.name !== "string" || typeof r.query !== "string") return [];
      return [{ id: r.id, name: r.name, query: r.query, draft: parseDraft(r.draft), at: typeof r.at === "number" ? r.at : 0 }];
    });
  } catch {
    return [];
  }
}

export async function copyText(text: string) {
  try {
    await writeText(text);
  } catch {
    await navigator.clipboard?.writeText(text).catch(() => {});
  }
}

class RegexStore {
  private byGame = $state<Record<Game, SavedRegex[]>>({ poe1: read("poe1"), poe2: read("poe2") });
  dialog = $state<RegexTarget | null>(null);
  /** The Tools page builder, kept while the user visits other tabs. */
  draft = $state<RegexDraft>(emptyDraft());
  editing = $state<string | null>(null);
  /** Changes when the Tools builder starts over on another entry, so it reloads that entry's pool. */
  session = $state(0);

  constructor() {
    window.addEventListener("storage", (e) => {
      const g = GAMES.find((x) => e.key === PREFIX + x);
      if (g) this.byGame[g] = read(g);
    });
  }

  get list(): SavedRegex[] {
    return this.byGame[game.current];
  }

  find(id: string | null) {
    return id ? (this.list.find((e) => e.id === id) ?? null) : null;
  }

  add(name: string, query: string, draft: RegexDraft): string {
    const id = Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
    this.set([...this.list, { id, name: name.trim() || query, query, draft: $state.snapshot(draft), at: Date.now() }]);
    return id;
  }

  update(id: string, patch: Partial<Pick<SavedRegex, "name" | "query" | "draft">>) {
    this.set(
      this.list.map((e) => {
        if (e.id !== id) return e;
        const draft = patch.draft ? $state.snapshot(patch.draft) : e.draft;
        return { ...e, ...patch, name: patch.name?.trim() || e.name, draft, at: Date.now() };
      }),
    );
  }

  remove(id: string) {
    this.set(this.list.filter((e) => e.id !== id));
    if (this.editing === id) this.startNew();
  }

  edit(id: string) {
    const entry = this.find(id);
    if (!entry) return;
    this.editing = id;
    this.draft = $state.snapshot(entry.draft);
    this.session++;
  }

  startNew() {
    this.editing = null;
    this.draft = emptyDraft();
    this.session++;
  }

  // Overlay windows are too small for the dialog, so they hand it to the main window.
  openDialog(target: RegexTarget) {
    if (OVERLAY_KIND) {
      void emitTo("main", "regex:open", target).catch(() => {});
      void invoke("main_window_focus").catch(() => {});
      return;
    }
    this.dialog = target;
  }

  listen() {
    return listen<RegexTarget>("regex:open", (e) => (this.dialog = e.payload));
  }

  private set(list: SavedRegex[]) {
    const g = game.current;
    this.byGame[g] = list;
    try {
      localStorage.setItem(PREFIX + g, JSON.stringify(list));
    } catch {}
  }
}

export const regexes = new RegexStore();
