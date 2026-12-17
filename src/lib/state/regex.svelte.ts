import { invoke } from "@tauri-apps/api/core";
import { emitTo, listen } from "@tauri-apps/api/event";
import { writeText } from "@tauri-apps/plugin-clipboard-manager";
import type { SlotInfo } from "$lib/engine.svelte";
import { slotLabel } from "$lib/pob-labels";
import type { RareMatchMode, RareModPick, RarityFilter, RegexMode } from "$lib/regex";
import { emptyAffix, parseAffix, type AffixState } from "$lib/regex/affix";
import { emptyChaos, parseChaos, type ChaosState } from "$lib/regex/chaos";
import { emptyUltimatum, parseUltimatum, type UltimatumState } from "$lib/regex/ultimatum";
import { emptyHeist, parseHeist, type HeistState } from "$lib/regex/heist";
import { emptyGems, parseGems, type GemsState } from "$lib/regex/gems";
import { emptyPicks, parsePicks, type PickState } from "$lib/regex/picks";
import { emptyMaps, parseMaps, type MapsState } from "$lib/regex/maps";
import { emptyVendor, parseVendor, type VendorState } from "$lib/regex/vendor";
import { regexLanguages } from "$lib/regex/data";
import { game, GAMES, type Game } from "$lib/state/game.svelte";
import { locale } from "$lib/state/locale.svelte";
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

export type PageStates = { maps: MapsState; vendor: VendorState; tablets: AffixState; relics: AffixState; chaos: ChaosState; ultimatum: UltimatumState; heist: HeistState; gems: GemsState; cards: PickState; beasts: PickState; tattoos: PickState; runegrafts: PickState };
export type PickPage = "cards" | "beasts" | "tattoos" | "runegrafts";
export type StatePage = keyof PageStates;
export type RegexPage = "items" | StatePage;

const PAGE_STATE: { [P in StatePage]: { empty: () => PageStates[P]; parse: (raw: unknown) => PageStates[P] } } = {
  maps: { empty: emptyMaps, parse: parseMaps },
  vendor: { empty: emptyVendor, parse: parseVendor },
  tablets: { empty: emptyAffix, parse: parseAffix },
  relics: { empty: emptyAffix, parse: parseAffix },
  chaos: { empty: emptyChaos, parse: parseChaos },
  ultimatum: { empty: emptyUltimatum, parse: parseUltimatum },
  heist: { empty: emptyHeist, parse: parseHeist },
  gems: { empty: emptyGems, parse: parseGems },
  cards: { empty: emptyPicks, parse: parsePicks },
  beasts: { empty: emptyPicks, parse: parsePicks },
  tattoos: { empty: emptyPicks, parse: parsePicks },
  runegrafts: { empty: emptyPicks, parse: parsePicks },
};
const STATE_PAGES = Object.keys(PAGE_STATE) as StatePage[];
const isStatePage = (p: unknown): p is StatePage => STATE_PAGES.includes(p as StatePage);

export const GAME_PAGES: Record<Game, RegexPage[]> = {
  poe1: ["items", "maps", "vendor", "ultimatum", "heist", "gems", "cards", "beasts", "tattoos", "runegrafts"],
  poe2: ["items", "maps", "vendor", "tablets", "relics", "chaos"],
};
export const REGEX_PAGES: RegexPage[] = ["items", ...STATE_PAGES];

const emptyStates = (): PageStates => ({ maps: emptyMaps(), vendor: emptyVendor(), tablets: emptyAffix(), relics: emptyAffix(), chaos: emptyChaos(), ultimatum: emptyUltimatum(), heist: emptyHeist(), gems: emptyGems(), cards: emptyPicks(), beasts: emptyPicks(), tattoos: emptyPicks(), runegrafts: emptyPicks() });

export type SavedRegex = { id: string; name: string; query: string; page: RegexPage; draft: RegexDraft; state?: PageStates[StatePage]; lang?: string; at: number };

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
const LANG_KEY = "pob-redux:regex-lang";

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
      const at = typeof r.at === "number" ? r.at : 0;
      const lang = typeof r.lang === "string" && r.lang !== "en" ? { lang: r.lang } : {};
      if (isStatePage(r.page)) return [{ id: r.id, name: r.name, query: r.query, page: r.page, draft: emptyDraft(), state: PAGE_STATE[r.page].parse(r.state ?? r[r.page]), ...lang, at }];
      return [{ id: r.id, name: r.name, query: r.query, page: "items", draft: parseDraft(r.draft), at }];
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
  page = $state<RegexPage>("items");
  /** The Tools page builders, kept while the user visits other tabs. */
  draft = $state<RegexDraft>(emptyDraft());
  pages = $state<PageStates>(emptyStates());
  private editingBy = $state<Record<RegexPage, string | null>>(Object.fromEntries(REGEX_PAGES.map((p) => [p, null])) as Record<RegexPage, string | null>);
  /** Changes when the Tools builder starts over on another entry, so it reloads that entry's pool. */
  session = $state(0);
  private langChoice = $state<string | null>(localStorage.getItem(LANG_KEY));

  constructor() {
    window.addEventListener("storage", (e) => {
      const g = GAMES.find((x) => e.key === PREFIX + x);
      if (g) this.byGame[g] = read(g);
    });
  }

  get lang(): string {
    const have = regexLanguages(game.current);
    if (this.langChoice && have.includes(this.langChoice)) return this.langChoice;
    return have.includes(locale.current) ? locale.current : "en";
  }

  setLang(lang: string) {
    this.langChoice = lang;
    try {
      localStorage.setItem(LANG_KEY, lang);
    } catch {}
  }

  get list(): SavedRegex[] {
    return this.byGame[game.current];
  }

  /** The open page, or Items when the open game has no such page. */
  get view(): RegexPage {
    return GAME_PAGES[game.current].includes(this.page) ? this.page : "items";
  }

  get editing(): string | null {
    return this.editingBy[this.view];
  }

  set editing(id: string | null) {
    this.editingBy[this.view] = id;
  }

  find(id: string | null) {
    return id ? (this.list.find((e) => e.id === id) ?? null) : null;
  }

  add(name: string, query: string, draft: RegexDraft): string {
    return this.insert({ name, query, page: "items", draft: $state.snapshot(draft) });
  }

  addState<P extends StatePage>(page: P, name: string, query: string, state: PageStates[P]): string {
    return this.insert({ name, query, page, draft: emptyDraft(), state: $state.snapshot(state) as PageStates[P], ...(this.lang !== "en" ? { lang: this.lang } : {}) });
  }

  update(id: string, patch: Partial<Pick<SavedRegex, "name" | "query" | "draft" | "state">>) {
    this.set(
      this.list.map((e) => {
        if (e.id !== id) return e;
        const draft = patch.draft ? $state.snapshot(patch.draft) : e.draft;
        const state = patch.state ? ($state.snapshot(patch.state) as PageStates[StatePage]) : e.state;
        const lang = patch.query !== undefined && isStatePage(e.page) ? this.lang : (e.lang ?? "en");
        const { lang: _old, ...rest } = e;
        return { ...rest, ...patch, name: patch.name?.trim() || e.name, draft, state, ...(lang !== "en" ? { lang } : {}), at: Date.now() };
      }),
    );
  }

  remove(id: string) {
    this.set(this.list.filter((e) => e.id !== id));
    for (const p of REGEX_PAGES) if (this.editingBy[p] === id) this.reset(p);
  }

  edit(id: string) {
    const entry = this.find(id);
    if (!entry) return;
    this.page = entry.page;
    this.editingBy[entry.page] = id;
    if (isStatePage(entry.page) && (entry.lang ?? "en") !== this.lang) this.setLang(entry.lang ?? "en");
    if (isStatePage(entry.page)) this.load(entry.page, entry.state);
    else this.draft = $state.snapshot(entry.draft);
    this.session++;
  }

  startNew() {
    this.reset(this.view);
  }

  setPage(page: RegexPage) {
    this.page = page;
  }

  private reset(page: RegexPage) {
    this.editingBy[page] = null;
    if (isStatePage(page)) this.load(page, undefined);
    else this.draft = emptyDraft();
    this.session++;
  }

  private load<P extends StatePage>(page: P, state: unknown) {
    this.pages[page] = state ? ($state.snapshot(state) as PageStates[P]) : PAGE_STATE[page].empty();
  }

  private insert(e: Omit<SavedRegex, "id" | "at">): string {
    const id = Date.now().toString(36) + Math.random().toString(36).slice(2, 6);
    this.set([...this.list, { ...e, id, name: e.name.trim() || e.query, at: Date.now() }]);
    return id;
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
      localStorage.setItem(PREFIX + g, JSON.stringify(list.map(({ draft, state, ...e }) => (isStatePage(e.page) ? { ...e, state } : { ...e, draft }))));
    } catch {}
  }
}

export const regexes = new RegexStore();
