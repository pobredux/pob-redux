import { parseLayout, type Layout } from "$lib/layout";

export const SETTINGS_FORMAT = "pob-redux-settings";
const UI_KEY = "pob-redux:ui";
const GAMES = ["poe1", "poe2"] as const;

export type GroupId = "layouts" | "appearance" | "panels" | "build" | "hotkeys" | "regex";
type GroupDef = { ui: readonly string[]; keys: readonly string[]; layouts?: true };

export const GROUPS: Record<GroupId, GroupDef> = {
  layouts: { ui: ["customLayout", "snapDividers", "hiddenTabs", "sidebarSide", "sidebarCollapsed", "treeBarDock"], keys: [], layouts: true },
  appearance: { ui: ["theme", "contrastAuto", "contrastLevel", "scale", "font", "cursor", "tabIcons", "noteColours"], keys: [] },
  panels: {
    ui: [],
    keys: [
      "pob-redux:overview-layout",
      "pob-redux:overview-collapsed",
      "pob-redux:calcs-order:offence",
      "pob-redux:calcs-order:defence",
      "pob-redux:calcs-order:other",
      "pob-redux:calcs-section-open",
      "pob-redux:stats-order",
      "pob-redux:stats-collapsed",
      "pob-redux:config-collapsed",
      "pob-redux:items-columns",
      "pob-redux:items-layout",
      "pob-redux:items-layout-collapsed",
      "pob-redux:community-cards",
      "pob-redux:compare-only-diff",
      "pob-redux:builds-view",
      "pob-redux:builds-sort",
      "pob-redux:builds-rail",
    ],
  },
  build: { ui: ["treeStatDiff", "treeAscCentre", "treeUnalloc", "gemValidOnly", "autoSave", "autoSaveMinutes"], keys: ["pob-redux:options", "pobredux:atlas:unalloc", ...GAMES.map((g) => `pob-redux:trade-weight-sets:${g}`)] },
  hotkeys: { ui: ["treeAttrKeys"], keys: ["pob-redux:overlay-hotkeys", "pob-redux:overlay-prefs:gear", "pob-redux:overlay-prefs:skills"] },
  regex: { ui: [], keys: [...GAMES.map((g) => `pob-redux:regex:${g}`), "pob-redux:regex-lang", "pob-redux:regex-price-view", "pob-redux:economy-league"] },
};

export const GROUP_IDS = Object.keys(GROUPS) as GroupId[];

export type SettingsGroup = {
  ui?: Record<string, unknown>;
  storage?: Record<string, unknown>;
  layouts?: Record<string, unknown>;
  customFont?: string;
};

export type SettingsFile = {
  format: typeof SETTINGS_FORMAT;
  version: 1;
  app?: string;
  exported?: string;
  groups: Partial<Record<GroupId, SettingsGroup>>;
};

type Store = Pick<Storage, "getItem" | "setItem" | "removeItem">;

const isObject = (x: unknown): x is Record<string, unknown> => !!x && typeof x === "object" && !Array.isArray(x);

function pick(from: Record<string, unknown>, keys: readonly string[]) {
  const out: Record<string, unknown> = {};
  for (const k of keys) if (from[k] !== undefined) out[k] = from[k];
  return out;
}

function readUi(store: Pick<Storage, "getItem">): Record<string, unknown> {
  try {
    const saved: unknown = JSON.parse(store.getItem(UI_KEY) ?? "{}");
    return isObject(saved) ? saved : {};
  } catch {
    return {};
  }
}

// Stored values are kept as JSON where they parse, so the file stays readable; a JSON string stays raw so it round-trips.
function fromStorage(raw: string): unknown {
  try {
    const value: unknown = JSON.parse(raw);
    return typeof value === "string" ? raw : value;
  } catch {
    return raw;
  }
}

const toStorage = (value: unknown) => (typeof value === "string" ? value : JSON.stringify(value));

function parseJson(text: string | null | undefined): unknown {
  if (!text) return null;
  try {
    return JSON.parse(text);
  } catch {
    return null;
  }
}

export function collectSettings(store: Pick<Storage, "getItem">, layouts: Partial<Record<string, string | null>>, app?: string, now = new Date()): SettingsFile {
  const ui = readUi(store);
  const groups: Partial<Record<GroupId, SettingsGroup>> = {};
  for (const id of GROUP_IDS) {
    const def = GROUPS[id];
    const group: SettingsGroup = {};
    if (def.ui.length) {
      group.ui = pick(ui, def.ui);
      if (group.ui.font === "custom") {
        delete group.ui.font;
        if (typeof ui.fontName === "string") group.customFont = ui.fontName;
      }
    }
    if (def.keys.length) {
      group.storage = {};
      for (const key of def.keys) {
        const raw = store.getItem(key);
        if (raw !== null) group.storage[key] = fromStorage(raw);
      }
    }
    if (def.layouts) group.layouts = Object.fromEntries(GAMES.map((g) => [g, parseJson(layouts[g])]));
    groups[id] = group;
  }
  return { format: SETTINGS_FORMAT, version: 1, ...(app ? { app } : {}), exported: now.toISOString(), groups };
}

export function parseSettingsFile(text: string): SettingsFile | null {
  const raw = parseJson(text);
  if (!isObject(raw) || raw.format !== SETTINGS_FORMAT || raw.version !== 1 || !isObject(raw.groups)) return null;
  const groups: Partial<Record<GroupId, SettingsGroup>> = {};
  for (const id of GROUP_IDS) {
    const g = raw.groups[id];
    if (!isObject(g)) continue;
    const def = GROUPS[id];
    const group: SettingsGroup = {};
    if (def.ui.length) group.ui = isObject(g.ui) ? pick(g.ui, def.ui) : {};
    if (def.keys.length) group.storage = isObject(g.storage) ? pick(g.storage, def.keys) : {};
    if (def.layouts) group.layouts = isObject(g.layouts) ? pick(g.layouts, GAMES) : {};
    if (typeof g.customFont === "string" && g.customFont.trim()) group.customFont = g.customFont.trim().slice(0, 120);
    groups[id] = group;
  }
  if (!Object.keys(groups).length) return null;
  return {
    format: SETTINGS_FORMAT,
    version: 1,
    ...(typeof raw.app === "string" ? { app: raw.app.slice(0, 40) } : {}),
    ...(typeof raw.exported === "string" ? { exported: raw.exported.slice(0, 40) } : {}),
    groups,
  };
}

export const groupsIn = (file: SettingsFile) => GROUP_IDS.filter((id) => file.groups[id]);

/** Replaces the chosen groups with the file's values: a setting the file leaves out goes back to its default. */
export function applySettings(file: SettingsFile, ids: GroupId[], store: Store): Partial<Record<(typeof GAMES)[number], Layout>> {
  const ui = readUi(store);
  let uiChanged = false;
  const layouts: Partial<Record<(typeof GAMES)[number], Layout>> = {};
  for (const id of ids) {
    const group = file.groups[id];
    if (!group) continue;
    const def = GROUPS[id];
    for (const field of def.ui) {
      if (field === "font" && group.customFont) continue;
      const value = group.ui?.[field];
      if (value === undefined || value === null) delete ui[field];
      else ui[field] = value;
      uiChanged = true;
    }
    for (const key of def.keys) {
      const value = group.storage?.[key];
      if (value === undefined || value === null) store.removeItem(key);
      else store.setItem(key, toStorage(value));
    }
    if (def.layouts) {
      for (const g of GAMES) {
        const value = group.layouts?.[g];
        layouts[g] = { ...parseLayout(value == null ? null : JSON.stringify(value)), torn: [] };
      }
    }
  }
  if (uiChanged) store.setItem(UI_KEY, JSON.stringify(ui));
  return layouts;
}
