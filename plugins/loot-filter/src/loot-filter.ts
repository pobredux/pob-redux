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
  | "jewels" | "flasks" | "gold" | "league" | "campaign" | "endgame" | "hiding";
export type Condition = { key: string; op: string; values: string[] };
export type Step = { rule: string | null; type: string; tier: string; shown: boolean; normal: boolean; conditions: Condition[] };
export type Found = { name: string; class: string; is_class: boolean; is_rest: boolean; by_rarity: boolean; by_area: boolean; steps: Step[] };
export type Tier = {
  section: FilterSectionId;
  type: string;
  tier: string;
  label: string;
  shown: boolean;
  look: Look;
  item_count: number;
  base_types: string[];
  conditions: Condition[];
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
  items: string[];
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
    ["league", m.loot_filter_league_items()],
    ["campaign", m.loot_filter_campaign_gear()],
    ["endgame", m.loot_filter_endgame_gear()],
    ["hiding", m.loot_filter_hiding_rules()],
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
  if (parts[0] === "endgame" && ["normalcraft", "jewellery", "salvagable"].includes(parts[1])) parts.shift();
  return tagLabel(parts.join("->")) || tagLabel(type.split("->")[0]);
}

export function tierRowLabel(tier: Tier, merged: boolean): string {
  const label = tierLabel(tier);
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
    const number = /^j?t(\d+)$/.exec(id);
    if (number) return Number(number[1]) - 1;
    const gear = /^j?t(\d)(_top|ideallevel|_a1|_a2|_other|onlevel)$/.exec(id);
    if (gear) return Number(gear[1]) - 1 + ["_top", "ideallevel", "_a1", "_a2", "_other", "onlevel"].indexOf(gear[2]) / 10 - 0.6;
    const modTier = /^(gear|j)(\d)([a-c])$/.exec(id);
    if (modTier) return (modTier[1] === "j" ? 12 : 0) + "abc".indexOf(modTier[3]) * 4 + 5 - Number(modTier[2]);
    if (id === "any") return 199;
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

export function searchTiers(tiers: Tier[], query: string): Tier[] {
  const term = query.trim().toLowerCase();
  if (term.length < 2) return [];
  return tiers.filter((tier) => tierRowLabel(tier, true).toLowerCase().includes(term)).slice(0, 12);
}

const RARITIES = ["Normal", "Magic", "Rare", "Unique"];

function few(names: string[], max = 3): string {
  if (names.length <= max) return names.join(", ");
  return m.loot_filter_and_more({ names: names.slice(0, max).join(", "), count: String(names.length - max) });
}

export function conditionText({ key, op, values }: Condition): string {
  const numbers: Record<string, () => string> = {
    ItemLevel: m.loot_filter_cond_item_level,
    AreaLevel: m.loot_filter_cond_area_level,
    DropLevel: m.loot_filter_cond_base_level,
    Quality: m.loot_filter_cond_quality,
    StackSize: m.loot_filter_cond_stack,
    Sockets: m.loot_filter_cond_sockets,
    GemLevel: m.loot_filter_cond_gem_level,
    UnidentifiedItemTier: m.loot_filter_cond_mod_tier,
    WaystoneTier: m.loot_filter_cond_waystone_tier,
    Width: m.loot_filter_cond_width,
    Height: m.loot_filter_cond_height,
  };
  if (numbers[key]) {
    const value = Number(values.at(-1)) + (op === ">" ? 1 : op === "<" ? -1 : 0);
    const text = { name: numbers[key](), n: String(value) };
    if (op.startsWith(">")) return m.loot_filter_cond_at_least(text);
    if (op.startsWith("<")) return m.loot_filter_cond_at_most(text);
    return m.loot_filter_cond_exactly(text);
  }
  const flags: Record<string, [() => string, () => string]> = {
    Corrupted: [m.loot_filter_corrupted, m.loot_filter_not_corrupted],
    Identified: [m.loot_filter_identified, m.loot_filter_unidentified],
    Mirrored: [m.loot_filter_mirrored, m.loot_filter_not_mirrored],
    AnyEnchantment: [m.loot_filter_cond_enchanted, m.loot_filter_cond_not_enchanted],
    BaseArmour: [m.loot_filter_cond_armour, () => ""],
    BaseEvasion: [m.loot_filter_cond_evasion, () => ""],
    BaseEnergyShield: [m.loot_filter_cond_es, () => ""],
  };
  if (flags[key]) return flags[key][values[0] === "False" || (values[0] === "0" && op !== ">") ? 1 : 0]();
  if (values[0] === "True") {
    if (key === "TwiceCorrupted") return m.loot_filter_cond_twice_corrupted();
    if (key === "HasVaalUniqueMod") return m.loot_filter_cond_vaal_mod();
    if (key === "IsVaalUnique") return m.loot_filter_cond_vaal_unique();
  }
  if (key === "Rarity") {
    const at = RARITIES.indexOf(values[0]);
    const names = op === "<=" ? RARITIES.slice(0, at + 1) : op === ">=" ? RARITIES.slice(at) : op === "<" ? RARITIES.slice(0, at) : op === ">" ? RARITIES.slice(at + 1) : values;
    const labels: Record<string, () => string> = { Normal: m.loot_filter_normal, Magic: m.loot_filter_magic, Rare: m.loot_filter_rare, Unique: m.loot_filter_unique };
    const shown = names.map((name) => labels[name]?.() ?? name);
    return shown.length > 1 ? m.loot_filter_rarity_list({ names: shown.slice(0, -1).join(", "), last: shown.at(-1) ?? "" }) : shown.join("");
  }
  if (key === "Class") return few(values);
  if (key === "HasExplicitMod") {
    if (Number(/^>=(\d+)$/.exec(values[0])?.[1]) > 1) return m.loot_filter_cond_many_mods();
    return m.loot_filter_cond_mod({ names: few(values.filter((value) => !/^[<>=]+\d*$/.test(value)), 2) });
  }
  if (key === "AlwaysShow") return "";
  return [key.replace(/([a-z])([A-Z])/g, "$1 $2").toLowerCase(), op, ...values].filter(Boolean).join(" ");
}

export function conditionsText(conditions: Condition[]): string {
  return conditions.flatMap((condition, index) => {
    const upper = condition.op === ">=" ? conditions.slice(index + 1).find((other) => other.key === condition.key && other.op === "<=") : undefined;
    if (upper) return m.loot_filter_cond_range({ name: conditionText({ ...condition, op: "", values: [""] }).replace(/ \S*$/, ""), from: condition.values[0], to: upper.values[0] });
    const paired = condition.op === "<=" && conditions.slice(0, index).some((other) => other.key === condition.key && other.op === ">=");
    return paired ? [] : conditionText(condition) || [];
  }).join(", ");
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
  return tier.base_types[0] || tierLabel(tier) || familyLabel(tier.type);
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

const sentence = (text: string) => text.charAt(0).toUpperCase() + text.slice(1);

const TAG_PATTERNS: [RegExp, (match: RegExpExecArray) => string][] = [
  [/^(?:waystone_|j)?t([1-9]|1[0-7])$/, (match) => m.loot_filter_tier_n({ n: match[1] })],
  [/^j?t([1-9])ideallevel$/, (match) => m.loot_filter_ideal_level({ tier: m.loot_filter_tier_n({ n: match[1] }) })],
  [/^t([1-9])onlevel$/, (match) => m.loot_filter_on_level({ tier: m.loot_filter_tier_n({ n: match[1] }) })],
  [/^t([1-9])_(top|a1|a2|other)$/, (match) => m.loot_filter_tier_kind({
    n: match[1],
    kind: ({ top: m.loot_filter_top, a1: m.loot_filter_high, a2: m.loot_filter_mid, other: m.loot_filter_low } as Record<string, () => string>)[match[2]](),
  })],
  [/^group(\d)t(\d)$/, (match) => m.loot_filter_group_tier({ group: match[1], n: match[2] })],
  [/^(gear|j)(\d)([a-c])$/, (match) => m.loot_filter_mod_tier_group({ kind: match[1] === "j" ? m.loot_filter_jewellery() : m.loot_filter_gear(), n: match[2], group: match[3].toUpperCase() })],
  [/^anyremaining(\d)(gear|j)$/, (match) => m.loot_filter_mod_tier_other({ kind: (match[2] === "j" ? m.loot_filter_jewellery() : m.loot_filter_gear()).toLowerCase(), n: match[1] })],
  [/^outdatedlevelflask/, () => m.loot_filter_old_flasks()],
  [/decoratorremover$/, () => m.loot_filter_remove_highlight()],
  [/decorator(?:jwlry)?\d*$/, () => m.loot_filter_decorators()],
  [/^(?:normal|ilvl)(\d+)$/, (match) => sentence(m.loot_filter_cond_at_least({ name: m.loot_filter_cond_item_level(), n: match[1] }))],
  [/^twicecorrupted(rare|magic)$/, (match) => tagLabel(match[1])],
  [/^chance(a|any)$/, (match) => tagLabel(match[1])],
  [/^overqual\d/, () => m.loot_filter_extra_quality()],
  [/^oversockt\d/, () => m.loot_filter_extra_socket_count()],
  [/^chancingover/, () => m.loot_filter_chancing_bases()],
  [/^quality\d*(martial|caster|armor)any$/, (match) => tagLabel(`${match[1]}weapons`)],
  [/^quality\d*flask$/, () => m.loot_filter_flasks()],
  [/^qualitycharms$/, () => m.loot_filter_with_quality()],
  [/^sockets(small|others)/, () => m.loot_filter_with_sockets()],
  [/^pseudocrafts/, () => m.loot_filter_special_bases()],
  [/^medium\d$/, () => m.loot_filter_medium()],
  [/^(?:anything)?act(\d)$/, (match) => m.loot_filter_act_n({ n: match[1] })],
  [/^highertier(\d)$/, (match) => m.loot_filter_mod_tier_n({ n: match[1] })],
  [/^cm(.+)$/, (match) => tagLabel(match[1])],
];

function knownLabel(tag: string): string | undefined {
  for (const [pattern, label] of TAG_PATTERNS) {
    const match = pattern.exec(tag);
    if (match) return label(match);
  }
  if (tag === "exhide" || /^hide(?!layer)/.test(tag)) return m.loot_filter_hidden_default();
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
    miscmapitemsextra: m.loot_filter_trial_keys(),
    "maplike->special": m.loot_filter_keys_logbooks(),
    rr: m.loot_filter_rare_gear(),
    jewelleryeg: m.loot_filter_endgame_jewellery(),
    ut: m.loot_filter_high_mod_tier(),
    exoticbases: m.loot_filter_exotic_bases(),
    superexoticbases: m.loot_filter_most_valuable(),
    kalandrabases: m.loot_filter_kalandra_bases(),
    assassincoins: m.loot_filter_coins(),
    commonexoticbases: m.loot_filter_common(),
    commonexoticbaseshigh: m.loot_filter_common_high(),
    exotic: m.loot_filter_exotic_items(),
    exceptional: m.loot_filter_exceptional(),
    state: m.loot_filter_twice_corrupted(),
    exoticmods: m.loot_filter_valuable_mods(),
    chancing: m.loot_filter_chancing_bases(),
    normalcraft: m.loot_filter_crafting_bases(),
    economy: m.loot_filter_valuable(),
    extra: m.loot_filter_extra(),
    rareeg: m.loot_filter_endgame_rares(),
    hidelayer: m.loot_filter_hidden_gear(),
    normalmagicendgame: m.loot_filter_normal_magic_endgame(),
    raresendgame: m.loot_filter_rare_endgame(),
    final: m.loot_filter_other_gear(),
    xenotiering: m.loot_filter_new_league_items(),
    legacytemp: m.loot_filter_legacy_augments(),
    verisium: "Verisium",
    specialcurrency: m.loot_filter_special(),
    special: m.loot_filter_special(),
    alwaysshow: m.loot_filter_always_shown(),
    wombgifts: m.loot_filter_wombgifts(),
    questlikeexception: m.loot_filter_keys_quest(),
    questlike: m.loot_filter_keys(),
    questitems: m.loot_filter_quest_items(),
    artifact: m.loot_filter_fishing_rods(),
    fishingrod: m.loot_filter_fishing_rods(),
    anyremaining: m.loot_filter_anything_left(),
    tinyrares: m.loot_filter_small_rares(),
    corruptedrares: m.loot_filter_corrupted_rares(),
    corruptedraresimplicit: m.loot_filter_corrupted_rares_implicit(),
    martialweapons: m.loot_filter_martial_weapons(),
    armorweapons: m.loot_filter_ar(),
    toplevelqualityflasks: m.loot_filter_top_level_quality(),
    toplevelflasks: m.loot_filter_top_level(),
    topqualitycharms: m.loot_filter_top_level_quality(),
    hight1charms: m.loot_filter_ideal_level({ tier: m.loot_filter_tier_n({ n: "1" }) }),
    highothercharms: m.loot_filter_top_level(),
    earlymappingcharms: m.loot_filter_early_maps(),
    anycharm: m.loot_filter_any(),
    largemagic: m.loot_filter_large(),
    tiny: m.loot_filter_small(),
    noticeearly: m.loot_filter_first_areas(),
    earlyboots: m.loot_filter_early_boots(),
    casterweapons: m.loot_filter_caster_weapons(),
    ranged: m.loot_filter_ranged_weapons(),
    "2handed": m.loot_filter_two_handed(),
    s: "S",
    a: "A",
    b: "B",
    c: "C",
    d: "D",
    e: "E",
  };
  return labels[tag];
}

export function tagLabel(tag: string): string {
  return knownLabel(tag) ?? tag.split("->")
    .map((part) => knownLabel(part) ?? sentence(part.replace(/[_-]/g, " ")))
    .filter(Boolean)
    .join(" / ");
}

function tierLabel(tier: Tier): string {
  const when = tier.conditions.filter(({ key, values }) => !["Class", "Rarity"].includes(key) && values[0] !== "False");
  const items = tier.base_types.length < 3 ? tier.base_types.join(", ") : "";
  const text = sentence(conditionsText(when));
  return knownLabel(tier.tier) ?? ((when.every(({ key }) => key === "AreaLevel") && items) || text || items || tagLabel(tier.tier));
}
