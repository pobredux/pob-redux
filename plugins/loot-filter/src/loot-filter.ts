import { m } from "$lib/plugin-api";

export type Colour = [number, number, number, number];
export type Beam = { colour: string; temporary: boolean };
export type MapIcon = { size: number; colour: string; shape: string };
export type Sound = { id: number; volume: number };
export type Look = {
  text?: Colour | null;
  border?: Colour | null;
  background?: Colour | null;
  font_size?: number | null;
  beam?: Beam | "none" | null;
  icon?: MapIcon | "none" | null;
  sound?: Sound | "none" | null;
};
export type Fit = { enabled: boolean; weapons: string[]; armours: string[] };
export type Rule = {
  name: string;
  action: "show" | "hide" | "highlight";
  base_types: string[];
  classes: string[];
  rarity: string | null;
  min_item_level: number | null;
  look: Look;
};
export type Settings = {
  strictness: number;
  style: string;
  build_fit: Fit;
  tiers: Record<string, Look & { show?: boolean | null }>;
  rules: Rule[];
  folder: string | null;
  file_name: string;
};
export type FilterSectionId =
  | "currency" | "uniques" | "waystones" | "fragments" | "gems" | "socketables"
  | "jewels" | "flasks" | "gold" | "campaign" | "other";
export type Tier = {
  section: FilterSectionId;
  type: string;
  tier: string;
  label: string;
  shown: boolean;
  look: Look;
  item_count: number;
  base_types: string[];
};
export type FilterState = {
  source_version: string;
  settings: Settings;
  detected: {
    class: string | null;
    build_fit: Fit;
    classes: string[];
    weapons: string[];
    armours: string[];
  };
  groups: Tier[];
  previews: Tier[];
  classes: string[];
  orphans: string[];
  source: { tag: string; built_in: boolean };
  saved: { path: string; current: boolean } | null;
  folders: string[];
  colours: string[];
  shapes: string[];
};

export function labelSize(fontSize: number | null | undefined, large = false): number {
  const game = Math.max(18, Math.min(45, fontSize ?? 32));
  return Math.round(large ? 16 + ((game - 18) * 14) / 27 : 12 + ((game - 18) * 8) / 27);
}

export function previewStyle(look: Look, large = false): string {
  const size = labelSize(look.font_size, large);
  const rgba = (c: Colour) => `rgba(${c[0]},${c[1]},${c[2]},${c[3] / 255})`;
  return [
    `color:${rgba(look.text ?? [200, 200, 200, 255])}`,
    `background:${rgba(look.background ?? [0, 0, 0, 210])}`,
    `border:${large ? 2 : 1}px solid ${rgba(look.border ?? [0, 0, 0, 0])}`,
    `font-size:${size}px`,
    `padding:${Math.round(size * 0.12)}px ${Math.round(size * 0.4)}px`,
  ].join(";");
}

export const SHAPE_PATHS: Record<string, string> = {
  Circle: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Z",
  Diamond: "M12 1 23 12 12 23 1 12Z",
  Hexagon: "m6 2 12 0 6 10-6 10H6L0 12Z",
  Square: "M2 2h20v20H2Z",
  Star: "m12 1 3 7 8 1-6 6 2 8-7-4-7 4 2-8-6-6 8-1Z",
  Triangle: "m12 2 11 20H1Z",
  Cross: "M8 2h8v6h6v8h-6v6H8v-6H2V8h6Z",
  Moon: "M21 12.79A9 9 0 1 1 11.21 3 7 7 0 0 0 21 12.79Z",
  Raindrop: "M12 1C9 6 4 11 4 15a8 8 0 0 0 16 0C20 11 15 6 12 1Z",
  Kite: "M12 1 22 9 12 23 2 9Z",
  Pentagon: "m12 1 11 8-4 13H5L1 9Z",
  UpsideDownHouse: "M3 2h18v12l-9 9-9-9Z",
};

export function gameColour(name: string): string {
  const colours: Record<string, string> = {
    Red: "#ff3b30", Green: "#3ddc5a", Blue: "#3b82ff", Brown: "#a0682e", White: "#ffffff", Yellow: "#ffe14d",
    Cyan: "#3de0f0", Grey: "#9a9a9a", Orange: "#ff8a1f", Pink: "#ff6fcf", Purple: "#a855f7",
  };
  return colours[name] ?? name.toLowerCase();
}

export const effectOf = <T>(value: T | "none" | null | undefined): T | null =>
  typeof value === "object" && value ? value : null;

export type FilterSection = {
  id: FilterSectionId;
  label: string;
  tiers: Tier[];
  merged: boolean;
};

export function filterSections(tiers: Tier[]): FilterSection[] {
  const labels: [FilterSectionId, string][] = [
    ["currency", m.loot_filter_currency()],
    ["uniques", m.loot_filter_uniques()],
    ["waystones", m.loot_filter_waystones_maps()],
    ["fragments", m.loot_filter_fragments_tablets()],
    ["gems", m.loot_filter_gems()],
    ["socketables", m.loot_filter_runes_soul_cores()],
    ["jewels", m.loot_filter_jewels()],
    ["flasks", m.loot_filter_flasks_charms()],
    ["gold", m.loot_filter_gold()],
    ["campaign", m.loot_filter_campaign_gear()],
    ["other", m.loot_filter_other_advanced()],
  ];
  return labels.map(([id, label]) => {
    const members = tiers.filter((tier) => tier.section === id);
    return { id, label, tiers: members, merged: new Set(members.map((tier) => tier.type)).size > 1 };
  });
}

export function familyLabel(type: string): string {
  const parts = type.split("->");
  if (parts.length > 1 && ["currency", "gems", "sockets", "jewels", "fragments", "relics", "leveling"].includes(parts[0])) {
    parts.shift();
  }
  return tagLabel(parts.join("->")) || tagLabel(type.split("->")[0]);
}

export function tierRowLabel(tier: Tier, merged: boolean): string {
  const label = tagLabel(tier.tier);
  return merged ? [familyLabel(tier.type), label].filter(Boolean).join(" · ") : label;
}

export const tierKey = (tier: Tier) => `${tier.type}|${tier.tier}`;

export function tierFamilies(tiers: Tier[]) {
  const families = new Map<string, Tier[]>();
  for (const tier of tiers) {
    const family = families.get(tier.type) ?? [];
    family.push(tier);
    families.set(tier.type, family);
  }
  const rank = (id: string) => {
    const letter = ["s", "a", "b", "c", "d", "e"].indexOf(id);
    if (letter >= 0) return letter;
    const waystone = /^waystone_t(\d+)$/.exec(id);
    if (waystone) return 17 - Number(waystone[1]);
    const number = /^t(\d+)$/.exec(id);
    if (number) return Number(number[1]) - 1;
    if (id === "exhide" || id.startsWith("hide")) return 201;
    return id.startsWith("rest") ? 200 : 100;
  };
  return [...families]
    .sort(([a], [b]) => a.split("->").length - b.split("->").length)
    .map(([type, members]) => ({
      type,
      label: familyLabel(type),
      tiers: members.sort((a, b) => rank(a.tier) - rank(b.tier) || a.tier.localeCompare(b.tier, undefined, { numeric: true })),
    }));
}

export function changedTierKeys(data: FilterState): Set<string> {
  const original = new Map(data.previews.map((tier) => [tierKey(tier), tier]));
  return new Set(data.groups.filter((tier) => {
    const base = original.get(tierKey(tier));
    return Object.values(data.settings.tiers[tierKey(tier)] ?? {}).some((value) => value != null)
      || (base && (base.shown !== tier.shown || JSON.stringify(base.look) !== JSON.stringify(tier.look)));
  }).map(tierKey));
}

export function searchTiers(tiers: Tier[], query: string) {
  const term = query.trim().toLowerCase();
  if (!term) return [];
  return tiers.flatMap((tier) => {
    const item = tier.base_types.find((name) => name.toLowerCase().includes(term));
    const label = tierRowLabel(tier, true);
    return item || label.toLowerCase().includes(term) ? [{ tier, item: item ?? previewText(tier) }] : [];
  }).slice(0, 12);
}

export function rulePreview(rule: Rule): Look {
  const highlight: Look = rule.action === "highlight" ? {
    font_size: 45,
    border: [255, 255, 255, 255],
    beam: { colour: "White", temporary: false },
    icon: { size: 0, colour: "White", shape: "Star" },
  } : {};
  return { ...highlight, ...Object.fromEntries(Object.entries(rule.look).filter(([, value]) => value != null)) };
}

export function previewText(tier: Tier): string {
  return tier.base_types[0] || tagLabel(tier.tier) || familyLabel(tier.type);
}

export function colourLabel(colour: string): string {
  const labels: Record<string, () => string> = {
    Red: m.loot_filter_colour_red,
    Green: m.loot_filter_colour_green,
    Blue: m.loot_filter_colour_blue,
    Brown: m.loot_filter_colour_brown,
    White: m.loot_filter_colour_white,
    Yellow: m.loot_filter_colour_yellow,
    Cyan: m.loot_filter_colour_cyan,
    Grey: m.loot_filter_colour_grey,
    Orange: m.loot_filter_colour_orange,
    Pink: m.loot_filter_colour_pink,
    Purple: m.loot_filter_colour_purple,
  };
  return labels[colour]?.() ?? colour;
}

export function shapeLabel(shape: string): string {
  const labels: Record<string, () => string> = {
    Circle: m.loot_filter_shape_circle,
    Diamond: m.loot_filter_shape_diamond,
    Hexagon: m.loot_filter_shape_hexagon,
    Square: m.loot_filter_shape_square,
    Star: m.loot_filter_shape_star,
    Triangle: m.loot_filter_shape_triangle,
    Cross: m.loot_filter_shape_cross,
    Moon: m.loot_filter_shape_moon,
    Raindrop: m.loot_filter_shape_raindrop,
    Kite: m.loot_filter_shape_kite,
    Pentagon: m.loot_filter_shape_pentagon,
    UpsideDownHouse: m.loot_filter_shape_upside_down_house,
  };
  return labels[shape]?.() ?? shape;
}

export function tagLabel(tag: string): string {
  const tier = /^(?:waystone_)?t([1-9]|1[0-7])$/.exec(tag);
  if (tier) return m.loot_filter_tier_n({ n: tier[1] });
  if (tag === "exhide" || tag.startsWith("hide")) return m.loot_filter_hidden_default();
  if (tag.startsWith("rest")) return m.loot_filter_the_rest();
  const labels: Record<string, string> = {
    generic: "",
    general: "",
    lineage: m.loot_filter_lineage(),
    uncut: m.loot_filter_uncut(),
    omen: m.loot_filter_omens(),
    essence: m.loot_filter_essences(),
    emotions: m.loot_filter_delirium(),
    catalysts: m.loot_filter_catalysts(),
    splinter: m.loot_filter_splinters(),
    magic: m.loot_filter_magic(),
    normal: m.loot_filter_normal(),
    any: m.loot_filter_any(),
    endgame: m.loot_filter_endgame(),
    life: m.loot_filter_life(),
    mana: m.loot_filter_mana(),
    decorators: m.loot_filter_decorators(),
    salvagable: m.loot_filter_salvageable(),
    firstlevelsmagic: m.loot_filter_first_magic(),
    firstlevelsnormal: m.loot_filter_first_normal(),
    normalmagicremarkable: m.loot_filter_remarkable(),
    jewellery: m.loot_filter_jewellery(),
    universal: m.loot_filter_universal(),
    remaining: m.loot_filter_the_rest(),
    supplylow: m.loot_filter_supplies(),
    supplymagic: m.loot_filter_magic_supplies(),
    supplieslow: m.loot_filter_scrolls_shards(),
    jewellers: m.loot_filter_jewellers(),
    wisdom: m.loot_filter_wisdom(),
    wisdomstart: m.loot_filter_wisdom(),
    currency: m.loot_filter_currency(),
    uniques: m.loot_filter_uniques(),
    unique: m.loot_filter_uniques(),
    waystones: m.loot_filter_waystones(),
    gems: m.loot_filter_gems(),
    socketables: m.loot_filter_socketables(),
    sockets: m.loot_filter_socketables(),
    gold: m.loot_filter_gold(),
    jewels: m.loot_filter_jewels(),
    flasks: m.loot_filter_flasks(),
    charms: m.loot_filter_charms(),
    fragments: m.loot_filter_fragments(),
    leveling: m.loot_filter_campaign(),
    rare: m.loot_filter_rare(),
    normalmagic: m.loot_filter_normal_magic(),
    weapons: m.loot_filter_weapons(),
    armours: m.loot_filter_armours(),
    ar: m.loot_filter_ar(),
    ev: m.loot_filter_ev(),
    es: m.loot_filter_es(),
    arev: m.loot_filter_arev(),
    ares: m.loot_filter_ares(),
    eves: m.loot_filter_eves(),
    bows: m.loot_filter_bows(),
    crossbows: m.loot_filter_crossbows(),
    wands: m.loot_filter_wands(),
    foci: m.loot_filter_foci(),
    shieldsar: m.loot_filter_shields_ar(),
    shieldsarev: m.loot_filter_shields_arev(),
    shieldsares: m.loot_filter_shields_ares(),
    sceptres: m.loot_filter_sceptres(),
    staves: m.loot_filter_staves(),
    spears: m.loot_filter_spears(),
    bucklers: m.loot_filter_bucklers(),
    onehandmaces: m.loot_filter_onehandmaces(),
    twohandmaces: m.loot_filter_twohandmaces(),
    talismans: m.loot_filter_talismans(),
    quarterstaves: m.loot_filter_quarterstaves(),
    quivers: m.loot_filter_quivers(),
    daggers: m.loot_filter_daggers(),
    onehandswords: m.loot_filter_onehandswords(),
    twohandswords: m.loot_filter_twohandswords(),
    traps: m.loot_filter_traps(),
    corrupteduniques: m.loot_filter_corrupted_enchanted(),
    earlyleague: m.loot_filter_early_league(),
    loreweaverecipe: m.loot_filter_loreweave_rings(),
    multispecial: m.loot_filter_shared_bases(),
    multispecialhigh: m.loot_filter_shared_bases_high(),
    overqualityuniques: m.loot_filter_over_quality(),
    oversocketuniques1: m.loot_filter_extra_sockets(),
    oversocketuniques2: m.loot_filter_extra_sockets(),
    s: "S",
    a: "A",
    b: "B",
    c: "C",
    d: "D",
    e: "E",
  };
  return tag.split("->")
    .map((part) => labels[part] ?? part.replace(/[_-]/g, " ").replace(/^./, (c) => c.toUpperCase()))
    .filter(Boolean)
    .join(" / ");
}
