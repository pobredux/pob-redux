import type { Tooltip, TooltipHeader, TooltipLine } from "$lib/engine.svelte";
import type { Keyword, TreeKeywords } from "$lib/tree/keywords";

export interface GameLocalePack {
  version: string;
  game: "poe1" | "poe2";
  locale: string;
  hasDat: boolean;
  classes: Record<string, string>;
  itemClasses: Record<string, string>;
  bases: Record<string, string>;
  uniques: Record<string, string>;
  gems: Record<string, string>;
  gemTags: Record<string, string>;
  passives: Record<string, string>;
  passiveFlavours: Record<string, string>;
  descriptions?: Record<string, string>;
  keywords: Record<string, Keyword>;
  clientStrings: Record<string, string>;
  clientLabels: Record<string, string>;
  statExact: Record<string, string>;
  statTemplates: Record<string, string>;
}

export type GameLocaleOverride = Partial<
  Pick<
    GameLocalePack,
    | "classes"
    | "itemClasses"
    | "bases"
    | "uniques"
    | "gems"
    | "gemTags"
    | "passives"
    | "passiveFlavours"
    | "descriptions"
    | "keywords"
    | "clientLabels"
    | "statExact"
    | "statTemplates"
  >
>;

/** Merges a plain-JSON contributor override on top of an R2 pack, or builds a standalone pack when no R2 pack exists. */
export function mergeGameLocaleOverride(
  base: GameLocalePack | null,
  override: GameLocaleOverride | null,
  game: "poe1" | "poe2",
  locale: string,
): GameLocalePack | null {
  if (!base && !override) return null;
  const ov = override ?? {};
  return {
    version: base?.version ?? "",
    game: base?.game ?? game,
    locale: base?.locale ?? locale,
    hasDat: base?.hasDat ?? Object.keys(ov.bases ?? {}).length > 0,
    classes: { ...base?.classes, ...ov.classes },
    itemClasses: { ...base?.itemClasses, ...ov.itemClasses },
    bases: { ...base?.bases, ...ov.bases },
    uniques: { ...base?.uniques, ...ov.uniques },
    gems: { ...base?.gems, ...ov.gems },
    gemTags: { ...base?.gemTags, ...ov.gemTags },
    passives: { ...base?.passives, ...ov.passives },
    passiveFlavours: { ...base?.passiveFlavours, ...ov.passiveFlavours },
    descriptions: { ...base?.descriptions, ...ov.descriptions },
    keywords: { ...base?.keywords, ...ov.keywords },
    clientStrings: { ...base?.clientStrings },
    clientLabels: { ...base?.clientLabels, ...ov.clientLabels },
    statExact: { ...base?.statExact, ...ov.statExact },
    statTemplates: { ...base?.statTemplates, ...ov.statTemplates },
  };
}

interface ParsedTemplate {
  literals: string[];
  order: number[];
  skeleton: string;
}

interface CompiledRule {
  src: ParsedTemplate;
  dst: ParsedTemplate;
  requireNegative?: Set<number>;
}

const PLACEHOLDER_RE = /\{(\d+)\}/g;
const SIGNED_PLACEHOLDER_RE = /\+\{(\d+)\}/g;
const LEADING_COLOR_RE = /^((?:\s*(?:\^x[0-9a-fA-F]{6}|\^\d))*\s*)([\s\S]*)$/;
const POB_COLOR_RE = /\^x[0-9a-fA-F]{6}|\^\d/g;
const TRAILING_COLOR_RE = /(?:\^x[0-9a-fA-F]{6}|\^\d)+$/;
const POB_COLOR_SPLIT_RE = /(\^x[0-9a-fA-F]{6}|\^\d)/g;
// Matches PoB value ranges like (60-79) or (1.5-2.5), signed/plain numbers, or a roll with its range or base value like 40(40-49) or 33(30).
const VALUE_TOKEN_RE = /\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)|(?<![A-Za-z0-9_])-?\d+(?:\.\d+)?(?:\(-?\d+(?:\.\d+)?(?:--?\d+(?:\.\d+)?)?\))?/g;
const VALUE_AT_START_RE = /^(?:\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)|-?\d+(?:\.\d+)?(?:\(-?\d+(?:\.\d+)?(?:--?\d+(?:\.\d+)?)?\))?)/;
const TRAILING_TAG_RE = /^(.*?)(\s*\((?:implicit|enchant|crafted|fractured|synthesised|scourge|crucible|mutated|desecrated|augmented|unmet|rune|soul core)\))$/i;

function mapColoredText(text: string, fn: (segment: string) => string): string {
  const parts = text.split(POB_COLOR_SPLIT_RE);
  for (let i = 0; i < parts.length; i += 2) {
    if (parts[i]) parts[i] = fn(parts[i]);
  }
  return parts.join("");
}

function parseTemplate(tpl: string): ParsedTemplate {
  const literals: string[] = [];
  const order: number[] = [];
  let skeleton = "";
  let last = 0;
  PLACEHOLDER_RE.lastIndex = 0;
  let m: RegExpExecArray | null;
  while ((m = PLACEHOLDER_RE.exec(tpl)) !== null) {
    const lit = tpl.slice(last, m.index);
    literals.push(lit);
    // Normalize literal numbers (like "per 10 Strength" or "6m") to "#" in the lookup skeleton.
    skeleton += lit.replace(VALUE_TOKEN_RE, "#") + "#";
    order.push(Number(m[1]));
    last = m.index + m[0].length;
  }
  const tail = tpl.slice(last);
  literals.push(tail);
  skeleton += tail.replace(VALUE_TOKEN_RE, "#");
  return { literals, order, skeleton };
}

function skeletonizeLine(line: string): { skeleton: string; values: string[] } {
  const values: string[] = [];
  const skeleton = line.replace(VALUE_TOKEN_RE, (match) => {
    values.push(match);
    return "#";
  });
  return { skeleton, values };
}

function matchRule(line: string, src: ParsedTemplate): Map<number, string> | null {
  if (!line.startsWith(src.literals[0])) return null;
  let pos = src.literals[0].length;
  const byIndex = new Map<number, string>();
  for (let i = 0; i < src.order.length; i++) {
    const m = VALUE_AT_START_RE.exec(line.slice(pos));
    if (!m) return null;
    byIndex.set(src.order[i], m[0]);
    pos += m[0].length;
    const nextLit = src.literals[i + 1];
    if (!line.startsWith(nextLit, pos)) return null;
    pos += nextLit.length;
  }
  return pos === line.length ? byIndex : null;
}

function matchAndRender(line: string, index: Map<string, CompiledRule[]>): string | null {
  const { skeleton, values } = skeletonizeLine(line);
  if (values.length === 0) return null;
  const rules = index.get(skeleton);
  if (!rules) return null;

  for (const rule of rules) {
    const byIndex = matchRule(line, rule.src);
    if (!byIndex) continue;
    if (rule.requireNegative) {
      let negOk = true;
      for (const idx of rule.requireNegative) {
        if (!byIndex.get(idx)?.startsWith("-")) {
          negOk = false;
          break;
        }
      }
      if (!negOk) continue;
    }

    let out = "";
    let ok = true;
    for (let i = 0; i < rule.dst.order.length; i++) {
      const val = byIndex.get(rule.dst.order[i]);
      if (val === undefined) {
        ok = false;
        break;
      }
      const lit = rule.dst.literals[i];
      if (lit.endsWith("+") && val.startsWith("-")) {
        out += lit.slice(0, -1) + val;
      } else {
        out += lit + val;
      }
    }
    if (!ok) continue;
    out += rule.dst.literals[rule.dst.order.length];
    return out;
  }
  return null;
}

function buildReverseMap(src: Record<string, string>): Map<string, string> {
  const rev = new Map<string, string>();
  for (const [en, loc] of Object.entries(src)) {
    if (loc && !rev.has(loc)) rev.set(loc, en);
  }
  return rev;
}

function buildLowerMap(src: Record<string, string>): Map<string, string> {
  const out = new Map<string, string>();
  for (const [k, v] of Object.entries(src)) {
    if (v) out.set(k.toLowerCase(), v);
  }
  return out;
}

const RARITY_EN = new Set(["Normal", "Magic", "Rare", "Unique", "Currency", "Gem", "Divination Card", "Quest"]);

const CLIPBOARD_PROP_KEYS = [
  "Item Class",
  "Rarity",
  "Quality",
  "Requirements",
  "Level",
  "Str",
  "Dex",
  "Int",
  "Strength",
  "Dexterity",
  "Intelligence",
  "Sockets",
  "Item Level",
  "Area Level",
  "Map Tier",
  "Waystone Tier",
  "Armour",
  "Evasion Rating",
  "Energy Shield",
  "Ward",
  "Spirit",
  "Block chance",
  "Chance to Block",
  "Physical Damage",
  "Elemental Damage",
  "Chaos Damage",
  "Critical Strike Chance",
  "Critical Hit Chance",
  "Attacks per Second",
  "Weapon Range",
  "Cast Time",
  "Note",
] as const;

const MOD_HEADER_KINDS = [
  "Implicit Modifier",
  "Corruption Implicit Modifier",
  "Vestigial Implicit Modifier",
  "Unique Modifier",
  "Vaal Unique Modifier",
  "Foulborn Unique Modifier",
  "Enchantment Modifier",
  "Scourge Modifier",
  "Enhancement",
  "Corruption Enhancement",
] as const;

const MOD_HEADER_TEMPLATES = [
  'Prefix Modifier "{0}"',
  'Suffix Modifier "{0}"',
  "Eater of Worlds Implicit Modifier ({0})",
  "Searing Exarch Implicit Modifier ({0})",
] as const;

const MOD_TAGS = [
  "Damage", "Elemental", "Physical", "Fire", "Cold", "Lightning", "Chaos", "Attack", "Caster", "Speed", "Critical",
  "Defences", "Armour", "Evasion", "Energy Shield", "Life", "Mana", "Attribute", "Resistance", "Ailment",
  "Minion", "Gem", "Aura", "Curse",
] as const;

const REQUIREMENT_KEYS = new Set(["Level", "Str", "Dex", "Int", "Strength", "Dexterity", "Intelligence"]);

const escapeRegExp = (text: string) => text.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

const CLIPBOARD_FLAGS = ["Corrupted", "Unidentified", "Mirrored", "Split", "Synthesised", "Fractured"] as const;

export class CompiledGameLocale {
  readonly pack: GameLocalePack;
  readonly forwardStats = new Map<string, CompiledRule[]>();
  readonly reverseStats = new Map<string, CompiledRule[]>();

  readonly revClasses: Map<string, string>;
  readonly revItemClasses: Map<string, string>;
  readonly revBases: Map<string, string>;
  readonly revUniques: Map<string, string>;
  readonly revGems: Map<string, string>;
  readonly revPassives: Map<string, string>;
  readonly revClientLabels: Map<string, string>;
  readonly revStatExact: Map<string, string>;
  readonly revRarity = new Map<string, string>();
  readonly revPropKey = new Map<string, string>();
  readonly revFlag = new Map<string, string>();
  readonly revModTag = new Map<string, string>();
  readonly revHeaderKind = new Map<string, string>();
  readonly headerTemplates: { en: string; re: RegExp }[] = [];
  readonly requiresKeys = new Set<string>();
  readonly basesLower: Map<string, string>;
  readonly gemsLower: Map<string, string>;
  readonly gemTagsLower: Map<string, string>;
  readonly clientLabelsLower: Map<string, string>;
  readonly allocatesLocTpl: string | null = null;
  readonly allocatesRevPrefix: string | null = null;
  readonly allocatesRevSuffix: string | null = null;

  constructor(pack: GameLocalePack) {
    this.pack = pack;

    for (const [enTpl, locTpl] of Object.entries(pack.statTemplates)) {
      const enParsed = parseTemplate(enTpl);
      const locParsed = parseTemplate(locTpl);
      if (enParsed.order.length === 0 || locParsed.order.length === 0) continue;

      const fwd = this.forwardStats.get(enParsed.skeleton);
      const fwdRule: CompiledRule = { src: enParsed, dst: locParsed };
      if (fwd) fwd.push(fwdRule);
      else this.forwardStats.set(enParsed.skeleton, [fwdRule]);

      // Allow negative values (e.g. "-10% to Chaos Resistance") to match "+{0}" signed templates.
      if (SIGNED_PLACEHOLDER_RE.test(enTpl)) {
        SIGNED_PLACEHOLDER_RE.lastIndex = 0;
        const negIndices = new Set<number>();
        const negSrcTpl = enTpl.replace(SIGNED_PLACEHOLDER_RE, (_, d: string) => {
          negIndices.add(Number(d));
          return `{${d}}`;
        });
        const negSrc = parseTemplate(negSrcTpl);
        const negRule: CompiledRule = { src: negSrc, dst: locParsed, requireNegative: negIndices };
        const negBucket = this.forwardStats.get(negSrc.skeleton);
        if (negBucket) negBucket.push(negRule);
        else this.forwardStats.set(negSrc.skeleton, [negRule]);
      }
      SIGNED_PLACEHOLDER_RE.lastIndex = 0;

      this.addReverseStat({ src: locParsed, dst: enParsed });

      if (SIGNED_PLACEHOLDER_RE.test(locTpl)) {
        SIGNED_PLACEHOLDER_RE.lastIndex = 0;
        const negIndices = new Set<number>();
        const negSrcTpl = locTpl.replace(SIGNED_PLACEHOLDER_RE, (_, d: string) => {
          negIndices.add(Number(d));
          return `{${d}}`;
        });
        const negSrc = parseTemplate(negSrcTpl);
        this.addReverseStat({ src: negSrc, dst: enParsed, requireNegative: negIndices });
      }
      SIGNED_PLACEHOLDER_RE.lastIndex = 0;
    }

    this.revClasses = buildReverseMap(pack.classes);
    this.revItemClasses = buildReverseMap(pack.itemClasses);
    this.revBases = buildReverseMap(pack.bases);
    this.revUniques = buildReverseMap(pack.uniques);
    this.revGems = buildReverseMap(pack.gems);
    this.revPassives = buildReverseMap(pack.passives);
    this.revClientLabels = buildReverseMap(pack.clientLabels);
    this.revStatExact = buildReverseMap(pack.statExact);
    this.basesLower = buildLowerMap(pack.bases);
    this.gemsLower = buildLowerMap(pack.gems);
    this.gemTagsLower = buildLowerMap(pack.gemTags);
    this.clientLabelsLower = buildLowerMap(pack.clientLabels);

    for (const r of RARITY_EN) {
      const loc = pack.clientLabels[r];
      if (loc) this.revRarity.set(loc.toLowerCase(), r);
      this.revRarity.set(r.toLowerCase(), r);
    }
    for (const k of CLIPBOARD_PROP_KEYS) {
      const loc = pack.clientLabels[k];
      if (loc) this.revPropKey.set(loc.replace(/:\s*$/, "").toLowerCase(), k);
      this.revPropKey.set(k.toLowerCase(), k);
    }
    for (const [en, loc] of Object.entries(pack.clientLabels)) {
      if (loc && /^Quality \(.+\)$/.test(en)) this.revPropKey.set(loc.toLowerCase(), en);
    }
    for (const f of CLIPBOARD_FLAGS) {
      const loc = pack.clientLabels[f];
      if (loc) this.revFlag.set(loc.toLowerCase(), f);
      this.revFlag.set(f.toLowerCase(), f);
    }

    for (const tag of MOD_TAGS) {
      for (const loc of [pack.gemTags[tag], pack.clientLabels[tag]]) {
        if (loc && !this.revModTag.has(loc.toLowerCase())) this.revModTag.set(loc.toLowerCase(), tag);
      }
    }
    for (const kind of MOD_HEADER_KINDS) {
      const loc = pack.clientLabels[kind];
      if (loc) this.revHeaderKind.set(loc.toLowerCase(), kind);
    }
    for (const en of MOD_HEADER_TEMPLATES) {
      const [before, after] = (pack.statTemplates[en] ?? "").split("{0}");
      if (!before?.trim() || !after) continue;
      const source = [before, after].map((part) => escapeRegExp(part.trim()).replace(/\s+/g, "\\s*")).join("\\s*(.+?)\\s*");
      this.headerTemplates.push({ en, re: new RegExp(`${source}\\s*(.*)$`, "iu") });
    }
    for (const key of ["Requires", "Requires:"]) {
      const loc = pack.clientLabels[key]?.replace(/\s*[:：]\s*$/, "").toLowerCase();
      if (loc) this.requiresKeys.add(loc);
    }

    const alloc = pack.statTemplates["Allocates {0}"];
    if (alloc && alloc.includes("{0}")) {
      this.allocatesLocTpl = alloc;
      const idx = alloc.indexOf("{0}");
      this.allocatesRevPrefix = alloc.slice(0, idx);
      this.allocatesRevSuffix = alloc.slice(idx + 3);
    }
  }

  className(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.classes[en] ?? en;
  }

  itemClass(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.itemClasses[en] ?? en;
  }

  base(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.bases[en] ?? this.basesLower.get(en.toLowerCase()) ?? en;
  }

  unique(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.uniques[en] ?? en;
  }

  gem(en: string | null | undefined): string {
    if (!en) return "";
    const direct = this.pack.gems[en] ?? this.gemsLower.get(en.toLowerCase());
    if (direct) return direct;
    // PoB sometimes omits " Support" on support gems while DAT includes it (or vice versa).
    if (!en.endsWith(" Support")) {
      const withSup = this.pack.gems[`${en} Support`];
      if (withSup) return withSup;
    } else {
      const bare = en.slice(0, -" Support".length);
      const withoutSup = this.pack.gems[bare];
      if (withoutSup) return withoutSup;
    }
    return this.pack.bases[en] ?? en;
  }

  gemTag(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.gemTags[en] ?? this.gemTagsLower.get(en.toLowerCase()) ?? en;
  }

  gemTagList(tags: string | null | undefined): string {
    if (!tags) return "";
    return tags.split(/,\s*/).map((t) => this.gemTag(t)).join(", ");
  }

  passive(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.passives[en] ?? en;
  }

  passiveFlavour(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.passiveFlavours[en] ?? en;
  }

  clientLabel(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.clientLabels[en] ?? this.clientLabelsLower.get(en.toLowerCase()) ?? en;
  }

  itemName(name: string | null | undefined, rarity?: string | null): string {
    if (!name) return "";
    const r = rarity?.toUpperCase();
    if (r === "GEM") return this.gem(name);
    if (r === "NORMAL") return this.base(name);
    const unique = r === "UNIQUE" || r === "RELIC";
    const whole = this.pack.uniques[name] ?? this.pack.bases[name] ?? (unique ? undefined : this.pack.gems[name]);
    if (whole) return whole;
    const comma = name.lastIndexOf(", ");
    if (comma < 0) return name;
    return `${this.unique(name.slice(0, comma))}, ${this.base(name.slice(comma + 2))}`;
  }

  /** Translates a plain English game stat/mod line (preserving PoB colour codes and trailing mod tags). */
  statLine(line: string): string {
    if (!line) return line;
    const colorMatch = LEADING_COLOR_RE.exec(line);
    const prefix = colorMatch ? colorMatch[1] : "";
    const body = colorMatch ? colorMatch[2] : line;

    // Preserve PoB's trailing tag such as " (implicit)" or " (crafted)".
    let core = body;
    let suffix = "";
    const tagMatch = TRAILING_TAG_RE.exec(body);
    if (tagMatch) {
      core = tagMatch[1];
      suffix = tagMatch[2];
    }

    const translated = this.translateStatCore(core);
    return prefix + translated + suffix;
  }

  private translateStatCore(core: string): string {
    if (!core) return core;
    const exact = this.pack.statExact[core];
    if (exact) return exact;

    if (core.startsWith("Allocates ") && this.allocatesLocTpl) {
      const passiveEn = core.slice("Allocates ".length).trim();
      const passiveLoc = this.pack.passives[passiveEn];
      if (passiveLoc) return this.allocatesLocTpl.replace("{0}", passiveLoc);
    }

    if (core.startsWith("Grants Skill: ")) {
      const skillEn = core.slice("Grants Skill: ".length).trim();
      const skillLoc = this.gem(skillEn);
      const labelLoc = this.clientLabel("Grants Skill");
      if (skillLoc !== skillEn || labelLoc !== "Grants Skill") {
        return `${labelLoc}: ${skillLoc}`;
      }
    }

    const matched = matchAndRender(core, this.forwardStats);
    if (matched) return matched;
    // PoB's GemTooltip writes plural "from Supports" while GGG's ClientStrings use singular "from Support".
    if (core.endsWith(" from Supports")) {
      const singular = matchAndRender(core.slice(0, -1), this.forwardStats);
      if (singular) return singular;
    }

    if (core.includes("\n")) {
      const parts = core.split("\n");
      let changed = false;
      const out = parts.map((p) => {
        const t = this.translateStatCore(p);
        if (t !== p) changed = true;
        return t;
      });
      if (changed) return out.join("\n");
    }

    return core;
  }

  description(en: string | null | undefined): string {
    if (!en) return "";
    return this.pack.descriptions?.[en] ?? this.pack.passiveFlavours[en] ?? en;
  }

  /** Translates a single line inside an item or gem tooltip. */
  tooltipLine(text: string, header?: TooltipHeader, isTitle = false): string {
    if (!text) return text;
    const colorMatch = LEADING_COLOR_RE.exec(text);
    const prefix = colorMatch ? colorMatch[1] : "";
    const rest = colorMatch ? colorMatch[2] : text;
    const trimmed = rest.trim();
    if (!trimmed) return text;

    // PoB closes most lines with a colour reset; only colours inside the text need the inline handling below.
    const reset = TRAILING_COLOR_RE.exec(rest)?.[0];
    if (reset && !rest.slice(0, -reset.length).includes("^")) {
      return this.tooltipLine(prefix + rest.slice(0, -reset.length), header, isTitle) + reset;
    }

    if (isTitle) {
      const plainTitle = trimmed.replace(POB_COLOR_RE, "").trim();
      if (header === "GEM") {
        const loc = this.gem(plainTitle);
        if (loc !== plainTitle) return prefix + loc;
        const cl = this.clientLabel(plainTitle);
        if (cl !== plainTitle) return prefix + cl;
        return prefix + this.gemTag(plainTitle);
      }
      if (header === "UNIQUE" || header === "RELIC") {
        return prefix + (this.pack.uniques[plainTitle] ?? this.pack.bases[plainTitle] ?? plainTitle);
      }
      if (header === "NORMAL") return prefix + this.base(plainTitle);
      return prefix + (this.pack.bases[plainTitle] ?? this.pack.uniques[plainTitle] ?? this.pack.gems[plainTitle] ?? plainTitle);
    }

    // Inline PoB colours mid-line (e.g. "Quality: ^x8888FF+20%", "Requires Level ^714^8, ^724 ^8Str").
    if (rest.includes("^")) {
      const translatedColon = this.translateColoredProperty(rest);
      if (translatedColon) return prefix + translatedColon;
      const req = this.translateColoredRequirements(rest);
      if (req) return prefix + req;
      // Check if stripping inline colour codes matches an exact stat, template, or description.
      const plain = trimmed.replace(POB_COLOR_RE, "");
      const desc = this.pack.descriptions?.[plain] ?? this.pack.passiveFlavours[plain];
      if (desc) return prefix + desc;
      const stat = this.statLine(plain);
      if (stat !== plain) return prefix + stat;
      return text;
    }

    // Gem/skill description or unique item flavour text.
    const desc = this.pack.descriptions?.[trimmed] ?? this.pack.passiveFlavours[trimmed];
    if (desc) return prefix + desc;

    // Standalone client flags or labels (e.g. "Corrupted", "Unidentified", "Requirements:", "Skill", "Support").
    const hasTrailingColon = trimmed.endsWith(":");
    const bare = hasTrailingColon ? trimmed.slice(0, -1) : trimmed;
    const directLabel = this.pack.clientLabels[bare] ?? this.clientLabelsLower.get(bare.toLowerCase());
    if (directLabel) {
      return prefix + (hasTrailingColon ? `${directLabel}:` : directLabel);
    }

    // "Key: Value" property lines (Item Class, Quality, Armour, Level, Str, Dex, Int, etc.).
    const colonIdx = rest.indexOf(":");
    if (colonIdx > 0 && colonIdx < 40) {
      const key = rest.slice(0, colonIdx).trim();
      const val = rest.slice(colonIdx + 1).trim();
      const locKey = this.pack.clientLabels[key] ?? this.clientLabelsLower.get(key.toLowerCase());
      if (locKey) {
        const locVal = this.translatePropertyValue(key, val);
        return `${prefix}${locKey}: ${locVal}`;
      }
    }

    // Gem tag list line ("Attack, AoE, Melee, Fire").
    if ((header === "GEM" || !header) && trimmed.includes(", ")) {
      const tags = trimmed.split(/,\s*/);
      if (tags.length >= 2 && tags.every((t) => this.pack.gemTags[t] !== undefined || this.gemTagsLower.has(t.toLowerCase()) || /^[A-Z][a-zA-Z\s]+$/.test(t))) {
        const translated = tags.map((t) => this.gemTag(t));
        if (translated.some((t, i) => t !== tags[i])) {
          return prefix + translated.join(", ");
        }
      }
    }

    // Item class line right under title, or secondary granted skill / stat-set header in gem tooltips.
    if (this.pack.itemClasses[trimmed]) {
      return prefix + this.pack.itemClasses[trimmed];
    }
    if (header === "GEM" && this.pack.gems[trimmed]) {
      return prefix + this.pack.gems[trimmed];
    }

    const stat = this.statLine(trimmed);
    if (stat !== trimmed) return prefix + stat;
    return prefix + (this.keywordTerm(trimmed) ?? trimmed);
  }

  // Keyword ids are the English name in PascalCase: "Legacy of Bismuth" is LegacyOfBismuth.
  private keywordTerm(name: string): string | undefined {
    if (!/^[A-Za-z' ]{3,40}$/.test(name)) return undefined;
    const id = name.replace(/'/g, "").replace(/(?:^|\s+)(\w)/g, (_, c: string) => c.toUpperCase());
    return this.pack.keywords[id]?.term;
  }

  private matchPropertyTemplate(val: string): string | null {
    const direct = matchAndRender(val, this.forwardStats);
    if (direct) return direct;
    // PoB's GemTooltip writes "0.70 sec" while GGG's ClientStrings use "{0}s".
    if (/\s+sec\b/.test(val)) {
      return matchAndRender(val.replace(/\s+sec\b/g, "s"), this.forwardStats);
    }
    return null;
  }

  private translatePropertyValue(key: string, val: string): string {
    if (key === "Item Class") return this.itemClass(val);
    if (key === "Rarity") return this.clientLabel(val);
    if (key === "Requires" || key === "Category") {
      return val
        .split(/,\s*/)
        .map((part) => this.pack.itemClasses[part] ?? this.pack.gemTags[part] ?? this.clientLabel(part))
        .join(", ");
    }
    if (this.pack.clientLabels[val]) return this.pack.clientLabels[val];
    const templated = this.matchPropertyTemplate(val);
    if (templated) return templated;
    return this.translateInlineValueWords(val);
  }

  private translateInlineValueWords(val: string): string {
    return mapColoredText(val, (seg) =>
      seg.replace(/\b(Mana|Life|Spirit|Instant|Seconds|Second|metres|metre|uses|use|Max)\b/g, (word) => {
        return this.pack.clientLabels[word] ?? this.clientLabelsLower.get(word.toLowerCase()) ?? word;
      }),
    );
  }

  private translateColoredProperty(rest: string): string | null {
    const colonIdx = rest.indexOf(":");
    if (colonIdx <= 0 || colonIdx > 48) return null;
    const rawKey = rest.slice(0, colonIdx).replace(POB_COLOR_RE, "").trim();
    const locKey = this.pack.clientLabels[rawKey] ?? this.clientLabelsLower.get(rawKey.toLowerCase());
    if (!locKey) return null;
    const keyPart = rest.slice(0, colonIdx).replace(rawKey, locKey);
    const valPart = rest.slice(colonIdx + 1);
    const valLeadMatch = LEADING_COLOR_RE.exec(valPart);
    const valLead = valLeadMatch ? valLeadMatch[1] : "";
    const valClean = valPart.replace(POB_COLOR_RE, "").trim();
    if (valClean) {
      const templated = this.matchPropertyTemplate(valClean);
      if (templated) return keyPart + ":" + valLead + templated;
      if (rawKey === "Requires" || rawKey === "Category") {
        const locVal = this.translatePropertyValue(rawKey, valClean);
        if (locVal !== valClean) {
          return keyPart + ":" + valLead + locVal;
        }
      }
      const exactVal = this.pack.clientLabels[valClean];
      if (exactVal) return keyPart + ":" + valLead + exactVal;
    }
    return keyPart + ":" + this.translateInlineValueWords(valPart);
  }

  private translateColoredRequirements(rest: string): string | null {
    const plain = rest.replace(POB_COLOR_RE, "").trim();
    if (!plain.startsWith("Requires ")) return null;
    let out = mapColoredText(rest, (seg) => {
      let s = seg;
      for (const word of ["Requires", "Level", "Class", "Str", "Dex", "Int", "Strength", "Dexterity", "Intelligence"]) {
        const loc = this.pack.clientLabels[word];
        if (loc && loc !== word) {
          s = s.replace(new RegExp(`\\b${word}\\b`, "g"), loc);
        }
      }
      return s;
    });
    // Also localize class name on "Requires Class <ClassName>".
    const clsMatch = /^Requires Class\s+(.+)$/.exec(plain);
    if (clsMatch) {
      const clsName = clsMatch[1].trim();
      const locCls = this.className(clsName);
      if (locCls !== clsName) out = out.replace(clsName, locCls);
    }
    return out !== rest ? out : null;
  }

  /** Returns a localized copy of a PoB Tooltip object. */
  tooltip(tt: Tooltip): Tooltip {
    let inTitle = !!tt.header;
    const lines: TooltipLine[] = tt.lines.map((l) => {
      if (l.sep) {
        inTitle = false;
        return l;
      }
      const next = this.tooltipLine(l.text, tt.header, inTitle);
      return next === l.text ? l : { ...l, text: next };
    });
    return { ...tt, lines };
  }

  /** Overlays localized keyword popups and maps translated stat lines back to their keyword links. */
  localizeKeywords(enKw: TreeKeywords | null): TreeKeywords | null {
    if (!enKw) return null;
    if (Object.keys(this.pack.keywords).length === 0) return enKw;
    const keywords: Record<string, Keyword> = { ...enKw.keywords };
    for (const [id, loc] of Object.entries(this.pack.keywords)) {
      keywords[id] = loc;
    }
    return { lines: enKw.lines, keywords };
  }

  /** Re-attaches keyword popup links onto a translated stat line using localized keyword terms. */
  localizeKeywordLine(enLinked: string, locLine: string, keywords: Record<string, Keyword>): string {
    const ids: string[] = [];
    for (const m of enLinked.matchAll(/\[([A-Za-z0-9_-]+)(?:\|[^\]]+)?\]/g)) {
      if (!ids.includes(m[1])) ids.push(m[1]);
    }
    if (ids.length === 0) return locLine;
    // Match longest terms first so compound keywords win over substrings.
    const candidates = ids
      .map((id) => ({ id, term: keywords[id]?.term ?? "" }))
      .filter((c) => c.term.length > 0)
      .sort((a, b) => b.term.length - a.term.length);
    let result = locLine;
    for (const { id, term } of candidates) {
      if (result.includes(`[${id}|`) || result.includes(`[${id}]`)) continue;
      const idx = result.toLowerCase().indexOf(term.toLowerCase());
      if (idx === -1) continue;
      // Avoid replacing inside an already-inserted [Id|Label] link.
      const before = result.slice(0, idx);
      if (before.lastIndexOf("[") > before.lastIndexOf("]")) continue;
      const matched = result.slice(idx, idx + term.length);
      result = before + `[${id}|${matched}]` + result.slice(idx + term.length);
    }
    return result;
  }

  /** Translates a localized stat/mod line back to canonical English (for clipboard import). */
  reverseStatLine(line: string): string {
    if (!line) return line;
    const exact = this.revStatExact.get(line);
    if (exact) return exact;

    if (this.allocatesRevPrefix !== null && this.allocatesRevSuffix !== null) {
      if (line.startsWith(this.allocatesRevPrefix) && line.endsWith(this.allocatesRevSuffix)) {
        const passiveLoc = line.slice(
          this.allocatesRevPrefix.length,
          line.length - this.allocatesRevSuffix.length,
        ).trim();
        const passiveEn = this.revPassives.get(passiveLoc);
        if (passiveEn) return `Allocates ${passiveEn}`;
      }
    }

    const matched = matchAndRender(line, this.reverseStats);
    if (matched) return matched;

    return line;
  }

  /** Returns true when a pasted PoE clipboard block contains localized headers for this locale. */
  looksLikeMyClipboard(rawText: string): boolean {
    const firstLines = rawText.split(/\r?\n/).slice(0, 5);
    const locItemClass = this.pack.clientLabels["Item Class"];
    const locRarity = this.pack.clientLabels["Rarity"];
    for (const raw of firstLines) {
      const line = raw.trim().replace("：", ":");
      if (locItemClass && locItemClass !== "Item Class" && line.startsWith(`${locItemClass}:`)) return true;
      if (locRarity && locRarity !== "Rarity" && line.startsWith(`${locRarity}:`)) return true;
    }
    return false;
  }

  /** Converts a localized PoE 1 / PoE 2 Ctrl+C item text into canonical English for PoB's item parser. */
  translateClipboardToEnglish(rawText: string): string {
    const lines = rawText.replace(/\r\n/g, "\n").split("\n");
    const out: string[] = [];
    let section = 0;
    let rarity: string | null = null;
    const headerNames: number[] = [];

    for (let i = 0; i < lines.length; i++) {
      const raw = lines[i];
      const trimmed = raw.trim();
      if (trimmed === "--------") {
        section++;
        out.push(raw);
        continue;
      }
      if (!trimmed) {
        out.push(raw);
        continue;
      }

      const normColon = trimmed.replace("：", ":");
      if (section === 0) {
        const colon = normColon.indexOf(":");
        if (colon > 0) {
          const rawKey = normColon.slice(0, colon).trim();
          const rawVal = normColon.slice(colon + 1).trim();
          const enKey = this.revPropKey.get(rawKey.toLowerCase());
          if (enKey === "Item Class") {
            const enClass = this.revItemClasses.get(rawVal) ?? rawVal;
            out.push(`Item Class: ${enClass}`);
            continue;
          }
          if (enKey === "Rarity") {
            rarity = this.revRarity.get(rawVal.toLowerCase()) ?? rawVal;
            out.push(`Rarity: ${rarity}`);
            continue;
          }
        }
        headerNames.push(out.length);
        out.push(trimmed);
        continue;
      }

      if (trimmed.startsWith("{") && trimmed.endsWith("}")) {
        out.push(this.reverseModHeader(trimmed.slice(1, -1).trim()) ?? raw);
        continue;
      }

      // PoB skips reminder text only when it starts with an ASCII letter.
      if (/^[(（]\p{L}/u.test(trimmed)) {
        while (i < lines.length - 1 && !/[)）]$/.test(lines[i].trim()) && lines[i + 1].trim() !== "--------") i++;
        continue;
      }

      // Property lines (Quality, Armour, Requirements, Level, Str, Dex, Int, Item Level, etc.)
      const colon = normColon.indexOf(":");
      if (colon > 0) {
        const rawKey = normColon.slice(0, colon).trim();
        const rawVal = normColon.slice(colon + 1).trim();
        if (rawVal && this.requiresKeys.has(rawKey.toLowerCase())) {
          out.push(this.reverseRequirements(rawVal) ?? raw);
          continue;
        }
        const enKey = this.revPropKey.get(rawKey.toLowerCase());
        if (enKey) {
          const cleanVal = this.reversePropertyValue(rawVal);
          out.push(cleanVal ? `${enKey}: ${cleanVal}` : `${enKey}:`);
          continue;
        }
      }

      // Standalone flag lines (Corrupted, Unidentified, Mirrored, Split, Requirements:)
      const bare = normColon.endsWith(":") ? normColon.slice(0, -1) : normColon;
      const enFlag = this.revFlag.get(bare.toLowerCase()) ?? this.revPropKey.get(bare.toLowerCase());
      if (enFlag) {
        out.push(normColon.endsWith(":") ? `${enFlag}:` : enFlag);
        continue;
      }

      // Mod lines: strip localized trailing parenthetical tags like (implicit), (enchant), (crafted), (fractured), (desecrated).
      const { core, tag } = this.splitLocalizedModTag(trimmed);
      const enCore = this.reverseModLine(core);
      out.push(tag ? `${enCore} ${tag}` : enCore);
    }

    // Resolve item name / base name lines in header section now that rarity is known.
    if (headerNames.length === 1) {
      const idx = headerNames[0];
      out[idx] = this.reverseSingleNameLine(out[idx], rarity);
    } else if (headerNames.length >= 2) {
      const nameIdx = headerNames[0];
      const baseIdx = headerNames[1];
      if (rarity === "Unique") {
        out[nameIdx] = this.revUniques.get(out[nameIdx]) ?? out[nameIdx];
      }
      out[baseIdx] = this.revBases.get(out[baseIdx]) ?? this.revGems.get(out[baseIdx]) ?? out[baseIdx];
    }

    return out.join("\n");
  }

  // "Grants {0}% increased Attack Speed" and the plain stat can share one translation; items use the plain stat.
  private addReverseStat(rule: CompiledRule) {
    const bucket = this.reverseStats.get(rule.src.skeleton);
    if (!bucket) {
      this.reverseStats.set(rule.src.skeleton, [rule]);
      return;
    }
    const plain = rule.dst.skeleton.toLowerCase();
    const at = bucket.findIndex(({ dst }) => {
      const other = dst.skeleton.toLowerCase();
      return other.endsWith(plain) && /[a-z]/.test(other.slice(0, -plain.length));
    });
    bucket.splice(at < 0 ? bucket.length : at, 0, rule);
  }

  private reverseModLine(line: string): string {
    const direct = this.reverseStatLine(line);
    const dash = line.lastIndexOf(" — ");
    if (direct !== line || dash < 0) return direct;
    const core = line.slice(0, dash).trim();
    const en = this.reverseStatLine(core);
    return en === core ? line : `${en} — Unscalable Value`;
  }

  /** The inside of an advanced-copy header, such as `Prefix Modifier "Heavy" (Tier: 8) — Damage, Attack`. */
  private reverseModHeader(inner: string): string | null {
    const [head, details = ""] = inner.split(/\s+[—–-]\s+/);
    let en = this.revHeaderKind.get(head.toLowerCase()) ?? null;
    for (const template of en ? [] : this.headerTemplates) {
      const match = template.re.exec(head);
      if (!match) continue;
      const tier = match[2] && matchAndRender(match[2], this.reverseStats);
      en = template.en.replace("{0}", () => match[1]) + (tier ? ` ${tier}` : "");
      break;
    }
    if (!en) return null;
    const tags = details.split(/\s*[,、，]\s*/).flatMap((tag) => this.revModTag.get(tag.toLowerCase()) ?? []);
    return tags.length ? `{ ${en} — ${tags.join(", ")} }` : `{ ${en} }`;
  }

  /** "Уровень 6, 9 Ловк" to "Requires: Level 6, 9 Dex". */
  private reverseRequirements(value: string): string | null {
    const parts: string[] = [];
    for (const part of value.split(/\s*[,、，]\s*/)) {
      const amount = /\d+/.exec(part)?.[0];
      const label = part.replace(/\d+|[(（][^)）]*[)）]/g, "").trim().toLowerCase();
      const en = this.revPropKey.get(label);
      if (!amount || !en || !REQUIREMENT_KEYS.has(en)) return null;
      parts.push(en === "Level" ? `Level ${amount}` : `${amount} ${en.slice(0, 3)}`);
    }
    return `Requires: ${parts.join(", ")}`;
  }

  private reverseSingleNameLine(line: string, rarity: string | null): string {
    const direct = this.revBases.get(line) ?? this.revGems.get(line) ?? this.revUniques.get(line);
    if (direct) return direct;
    // For Magic or Superior items, find the longest localized base item name contained in the line.
    if (rarity === "Magic" || rarity === "Normal" || rarity === null) {
      let bestLoc = "";
      let bestEn = "";
      for (const [loc, en] of this.revBases) {
        if (loc.length > bestLoc.length && line.includes(loc)) {
          bestLoc = loc;
          bestEn = en;
        }
      }
      if (bestEn) return bestEn;
    }
    return line;
  }

  private reversePropertyValue(val: string): string {
    // Strip localized "(augmented)" / "(unmet)" suffixes back to English.
    return val.replace(/\s*\(([^)]+)\)\s*$/g, (full, inner: string) => {
      const en = this.revClientLabels.get(inner.trim()) ?? this.revClientLabels.get(`(${inner.trim()})`);
      if (!en) return full;
      const clean = en.replace(/^\(|\)$/g, "");
      return ` (${clean})`;
    });
  }

  private splitLocalizedModTag(line: string): { core: string; tag: string } {
    const m = /^(.*?)\s*\(([^)]+)\)\s*$/.exec(line);
    if (!m) return { core: line, tag: "" };
    const inner = m[2].trim();
    const lower = inner.toLowerCase();
    if (["implicit", "enchant", "crafted", "fractured", "desecrated", "rune", "mutated", "scourge", "crucible"].includes(lower)) {
      return { core: m[1].trim(), tag: `(${lower})` };
    }
    const rev = this.revClientLabels.get(inner) ?? this.revClientLabels.get(`(${inner})`);
    if (rev) {
      const clean = rev.replace(/^\(|\)$/g, "").toLowerCase();
      if (["implicit", "enchant", "crafted", "fractured", "desecrated", "rune", "mutated"].includes(clean)) {
        return { core: m[1].trim(), tag: `(${clean})` };
      }
    }
    return { core: line, tag: "" };
  }
}

/** Checks if a search query matches either the localized label or the English canonical name. */
export function matchesBilingual(english: string | null | undefined, localized: string | null | undefined, query: string): boolean {
  const q = query.trim().toLowerCase();
  if (!q) return true;
  if (english && english.toLowerCase().includes(q)) return true;
  if (localized && localized !== english && localized.toLowerCase().includes(q)) return true;
  return false;
}
