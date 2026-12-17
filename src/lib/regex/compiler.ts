import type { ItemRegexFamily, ItemRegexPool, ItemRegexTier } from "$lib/engine.svelte";
import {
  compactAlternation,
  countCollisions,
  escapeRegex,
  sampleAdvancedLines,
  solveShortestFragment,
  TOOLTIP_NOISE_LINES,
} from "./fragment";
import { decimalRangeRegex, integerRangeRegex, wrapIfAlternation } from "./range";

export const POE_REGEX_LIMIT = 250;

export type RegexMode = "rare" | "magic";
export type RareMatchMode = "all" | "any" | "prefix_and_suffix";
export type RarityFilter = "none" | "normal" | "magic" | "rare";

export interface RareModPick {
  familyId: string;
  action: "include" | "exclude";
  minTier?: number | null;
  minValue?: number | null;
}

export interface MagicModPick {
  familyId: string;
  tierModIds: string[];
}

export interface RegexBuildInput {
  pool: ItemRegexPool;
  mode: RegexMode;
  rarePicks: RareModPick[];
  rareMatchMode: RareMatchMode;
  magicPicks: MagicModPick[];
  magicRequireBoth: boolean;
  magicMatchOpenAffix: boolean;
  minIlvl?: number | null;
  includeBaseName: boolean;
  includeItemClass: boolean;
  rarityFilter: RarityFilter;
  customText?: string;
}

export interface RegexPickGroup {
  key: string;
  pool: ItemRegexPool;
  rarePicks: RareModPick[];
  magicPicks: MagicModPick[];
}

export type RegexGroupsInput = Omit<RegexBuildInput, "pool" | "rarePicks" | "magicPicks"> & { groups: RegexPickGroup[] };

export interface RegexFragmentDetail {
  group: string;
  familyId: string;
  label: string;
  action: "include" | "exclude";
  fragment: string;
  affixType: "Prefix" | "Suffix" | "Implicit";
  source: string;
  collisions: number;
}

export interface RegexCompileOutput {
  query: string;
  length: number;
  limit: number;
  exceeded: boolean;
  fragments: RegexFragmentDetail[];
  warnings: string[];
}

const ITEM_CLASS_BY_BASE_TYPE: Record<string, string> = {
  Amulet: "Amulets",
  Belt: "Belts",
  "Body Armour": "Body Armours",
  Boots: "Boots",
  Bow: "Bows",
  Charm: "Charms",
  Claw: "Claws",
  Crossbow: "Crossbows",
  Dagger: "Daggers",
  "Fishing Rod": "Fishing Rods",
  Flail: "Flails",
  Focus: "Foci",
  Gloves: "Gloves",
  Helmet: "Helmets",
  Jewel: "Jewels",
  "One Hand Axe": "One Hand Axes",
  "One Handed Axe": "One Hand Axes",
  "One Hand Mace": "One Hand Maces",
  "One Handed Mace": "One Hand Maces",
  "One Hand Sword": "One Hand Swords",
  "One Handed Sword": "One Hand Swords",
  Quiver: "Quivers",
  Ring: "Rings",
  Sceptre: "Sceptres",
  Shield: "Shields",
  Spear: "Spears",
  Staff: "Staves",
  Talisman: "Talismans",
  Tincture: "Tinctures",
  Trap: "Traps",
  "Two Hand Axe": "Two Hand Axes",
  "Two Handed Axe": "Two Hand Axes",
  "Two Hand Mace": "Two Hand Maces",
  "Two Handed Mace": "Two Hand Maces",
  "Two Hand Sword": "Two Hand Swords",
  "Two Handed Sword": "Two Hand Swords",
  Wand: "Wands",
};

export function resolveItemClassName(pool: ItemRegexPool): string {
  if (pool.itemClass === "Flask") {
    if (pool.itemType.includes("Life")) return "Life Flasks";
    if (pool.itemType.includes("Mana")) return "Mana Flasks";
    if (pool.itemType.includes("Hybrid")) return "Hybrid Flasks";
    return "Utility Flasks";
  }
  if (pool.itemClass === "Staff" && pool.itemType.toLowerCase().includes("quarterstaff")) {
    return "Quarterstaves";
  }
  if (pool.itemClass === "Staff" && pool.itemType.toLowerCase().includes("warstaff")) {
    return "Warstaves";
  }
  if (pool.game === "poe2" && pool.itemClass === "Shield") {
    const base = pool.baseName.toLowerCase();
    if (base.endsWith("buckler")) return "Bucklers";
    if (base.endsWith("tower shield")) return "Tower Shields";
    if (base.endsWith("crest shield")) return "Crest Shields";
    if (base.endsWith("targe")) return "Targes";
  }
  if (pool.itemClass === "Transcendent Limb") {
    return pool.baseName.endsWith("Leg") ? "Transcendent Leg" : "Transcendent Arm";
  }
  return ITEM_CLASS_BY_BASE_TYPE[pool.itemClass] ?? pool.itemClass;
}

const FIRST_RANGE_RE = /\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)/;
const FIRST_NUM_RE = /(-?\d+(?:\.\d+)?)/;

export interface TierNumericSpan {
  lo: number;
  hi: number;
  ranged: boolean;
  decimal: boolean;
  prefixChar: string;
  suffixChar: string;
}

export function extractLineSpan(line: string): TierNumericSpan | null {
  const rm = FIRST_RANGE_RE.exec(line);
  if (rm) {
    const lo = Number(rm[1]);
    const hi = Number(rm[2]);
    if (!Number.isFinite(lo) || !Number.isFinite(hi)) return null;
    const start = rm.index;
    const end = start + rm[0].length;
    return {
      lo: Math.min(lo, hi),
      hi: Math.max(lo, hi),
      ranged: true,
      decimal: rm[1].includes(".") || rm[2].includes("."),
      prefixChar: start > 0 ? line[start - 1] : "",
      suffixChar: end < line.length ? line[end] : "",
    };
  }
  const nm = FIRST_NUM_RE.exec(line);
  if (nm) {
    const val = Number(nm[1]);
    if (!Number.isFinite(val)) return null;
    const start = nm.index;
    const end = start + nm[0].length;
    return {
      lo: val,
      hi: val,
      ranged: false,
      decimal: nm[1].includes("."),
      prefixChar: start > 0 ? line[start - 1] : "",
      suffixChar: end < line.length ? line[end] : "",
    };
  }
  return null;
}

export function familyNumericBounds(
  family: ItemRegexFamily,
  lineIndex = 0,
): { min: number; max: number; hasDecimals: boolean; allRanged: boolean; anyRanged: boolean } | null {
  let min = Infinity;
  let max = -Infinity;
  let hasDecimals = false;
  let allRanged = true;
  let anyRanged = false;
  let count = 0;

  for (const tier of family.tiers) {
    const line = tier.lines[lineIndex];
    if (!line) continue;
    const span = extractLineSpan(line);
    if (!span) continue;
    count++;
    if (span.lo < min) min = span.lo;
    if (span.hi > max) max = span.hi;
    if (span.decimal) hasDecimals = true;
    if (span.ranged) anyRanged = true;
    else allRanged = false;
  }

  if (count === 0) return null;
  return { min, max, hasDecimals, allRanged, anyRanged };
}

interface PoolCorpus {
  byFamilyId: Map<string, ItemRegexFamily>;
  familySamples: Map<string, string[][]>;
  baseNoise: string[];
  fragmentCache: Map<string, { fragment: string; collisions: number; lineIndex: number }>;
}

const corpusCache = new WeakMap<ItemRegexPool, PoolCorpus>();

function getCorpus(pool: ItemRegexPool): PoolCorpus {
  const cached = corpusCache.get(pool);
  if (cached) return cached;

  const byFamilyId = new Map<string, ItemRegexFamily>();
  const familySamples = new Map<string, string[][]>();
  for (const fam of pool.families) {
    byFamilyId.set(fam.id, fam);
    const perLine: string[][] = fam.lines.map(() => []);
    for (const tier of fam.tiers) {
      for (let li = 0; li < tier.lines.length; li++) {
        if (!perLine[li]) perLine[li] = [];
        for (const s of sampleAdvancedLines(tier.lines[li])) {
          perLine[li].push(s);
        }
      }
    }
    familySamples.set(fam.id, perLine);
  }

  const baseNoise: string[] = [
    ...TOOLTIP_NOISE_LINES,
    pool.baseName,
    ...pool.implicits.flatMap((imp) => sampleAdvancedLines(imp)),
  ];

  const corpus: PoolCorpus = {
    byFamilyId,
    familySamples,
    baseNoise,
    fragmentCache: new Map(),
  };
  corpusCache.set(pool, corpus);
  return corpus;
}

const crossCache = new WeakMap<ItemRegexPool, { others: ItemRegexPool[]; corpus: PoolCorpus }>();

function getCrossCorpus(pool: ItemRegexPool, others: ItemRegexPool[]): PoolCorpus {
  if (others.length === 0) return getCorpus(pool);
  const hit = crossCache.get(pool);
  if (hit && hit.others.length === others.length && hit.others.every((p, i) => p === others[i])) return hit.corpus;

  const own = getCorpus(pool);
  const familySamples = new Map(own.familySamples);
  const baseNoise = [...own.baseNoise];
  for (const other of others) {
    for (const [id, samples] of getCorpus(other).familySamples) {
      if (!familySamples.has(id)) familySamples.set(id, samples);
    }
    baseNoise.push(other.baseName, ...other.implicits.flatMap((imp) => sampleAdvancedLines(imp)));
  }
  const corpus: PoolCorpus = { byFamilyId: own.byFamilyId, familySamples, baseNoise, fragmentCache: new Map() };
  crossCache.set(pool, { others, corpus });
  return corpus;
}

function foreignLinesFor(corpus: PoolCorpus, excludeFamilyId: string): string[] {
  const out = [...corpus.baseNoise];
  for (const [id, perLine] of corpus.familySamples) {
    if (id === excludeFamilyId) continue;
    for (const list of perLine) {
      for (const s of list) out.push(s);
    }
  }
  return out;
}

function baseFragmentForFamily(
  corpus: PoolCorpus,
  family: ItemRegexFamily,
): { fragment: string; collisions: number; lineIndex: number } {
  const hit = corpus.fragmentCache.get(family.id);
  if (hit) return hit;

  const foreign = foreignLinesFor(corpus, family.id);
  const perLine = corpus.familySamples.get(family.id) ?? [];
  let best: { fragment: string; collisions: number; lineIndex: number } | null = null;

  for (let li = 0; li < family.lines.length; li++) {
    const samples = perLine[li] ?? [];
    if (samples.length === 0) continue;
    const solved = solveShortestFragment(family.lines[li], samples, foreign);
    if (
      !best ||
      solved.collisions < best.collisions ||
      (solved.collisions === best.collisions && solved.fragment.length < best.fragment.length)
    ) {
      best = { fragment: solved.fragment, collisions: solved.collisions, lineIndex: li };
    }
  }

  const result = best ?? { fragment: escapeRegex(family.template.toLowerCase()), collisions: 0, lineIndex: 0 };
  corpus.fragmentCache.set(family.id, result);
  return result;
}

function buildValueThresholdFragment(
  corpus: PoolCorpus,
  family: ItemRegexFamily,
  minValue: number,
  maxValue: number,
  lineIndex: number,
): { fragment: string; collisions: number } {
  const base = baseFragmentForFamily(corpus, family);
  const template = family.lines[lineIndex] ?? family.lines[0] ?? "";
  const bounds = familyNumericBounds(family, lineIndex);
  if (!bounds || minValue <= bounds.min) {
    return { fragment: base.fragment, collisions: base.collisions };
  }

  const firstTierLine = family.tiers[0]?.lines[lineIndex] ?? "";
  const span = extractLineSpan(firstTierLine);
  if (!span) return { fragment: base.fragment, collisions: base.collisions };

  const hi = Math.max(minValue, Math.min(maxValue, bounds.max));
  const numExpr = bounds.hasDecimals ? decimalRangeRegex(minValue, hi) : integerRangeRegex(minValue, hi);
  const wrappedNum = wrapIfAlternation(numExpr);

  // Anchor left boundary so e.g. `5(` does not match `15(`.
  const leftAnchor =
    span.prefixChar === "+"
      ? "\\+"
      : span.prefixChar === ""
        ? "^"
        : escapeRegex(span.prefixChar.toLowerCase());

  // Anchor right boundary on `(` for ranged stats so endpoints inside `(lo-hi)` never match.
  let rightAnchor: string;
  if (bounds.allRanged) {
    rightAnchor = "\\(";
  } else if (!bounds.anyRanged) {
    rightAnchor = span.suffixChar ? escapeRegex(span.suffixChar.toLowerCase()) : "$";
  } else {
    const lit = span.suffixChar ? escapeRegex(span.suffixChar.toLowerCase()) : "$";
    rightAnchor = `(\\(|${lit})`;
  }

  const valueToken = `${leftAnchor}${wrappedNum}${rightAnchor}`;
  const hashPos = template.indexOf("#");
  const beforeHash = hashPos >= 0 ? template.slice(0, hashPos) : "";
  const afterHash = hashPos >= 0 ? template.slice(hashPos + 1) : template;

  const foreign = foreignLinesFor(corpus, family.id);
  const lowerRejectedSamples: string[] = [];
  for (const tier of family.tiers) {
    const tLine = tier.lines[lineIndex];
    if (!tLine) continue;
    const ts = extractLineSpan(tLine);
    if (!ts) continue;
    if (ts.lo < minValue) {
      const below = Math.min(ts.hi, Math.floor(minValue - (bounds.hasDecimals ? 0.1 : 1)));
      if (below >= ts.lo) {
        lowerRejectedSamples.push(
          ts.ranged
            ? tLine.replace(FIRST_RANGE_RE, `${below}(${ts.lo}-${ts.hi})`)
            : tLine,
        );
      }
    }
  }
  const allRejected = [...foreign, ...lowerRejectedSamples];

  const candidateFragments: string[] = [];
  const baseFrag = base.fragment;

  if (hashPos >= 0) {
    const cleanAfter = afterHash.toLowerCase();
    const cleanBefore = beforeHash.toLowerCase();
    const strippedBase = baseFrag.replace(/^\^/, "").replace(/\$$/, "");

    if (cleanAfter.includes(strippedBase)) {
      candidateFragments.push(`${valueToken}.*${baseFrag.replace(/^\^/, "")}`);
    } else if (cleanBefore.includes(strippedBase)) {
      candidateFragments.push(`${baseFrag.replace(/\$$/, "")}.*${valueToken}`);
    }

    const maxTail = Math.min(cleanAfter.length, 24);
    for (let len = 3; len <= maxTail; len++) {
      for (let s = 0; s <= cleanAfter.length - len; s++) {
        const sub = cleanAfter.slice(s, s + len);
        if (!/[a-z]/.test(sub)) continue;
        const tail = escapeRegex(sub);
        candidateFragments.push(`${valueToken}.*${tail}`);
        if (s + len === cleanAfter.length) {
          candidateFragments.push(`${valueToken}.*${tail}$`);
        }
      }
    }

    if (cleanBefore.trim().length >= 3) {
      const maxHead = Math.min(cleanBefore.length, 20);
      for (let len = 3; len <= maxHead; len++) {
        for (let s = 0; s <= cleanBefore.length - len; s++) {
          const sub = cleanBefore.slice(s, s + len);
          if (!/[a-z]/.test(sub)) continue;
          const head = escapeRegex(sub);
          candidateFragments.push(`${head}.*${valueToken}`);
        }
      }
    }
  }

  candidateFragments.sort((a, b) => a.length - b.length || (a < b ? -1 : 1));

  const allowedSamples: string[] = [];
  for (const tier of family.tiers) {
    const tLine = tier.lines[lineIndex];
    if (!tLine) continue;
    const ts = extractLineSpan(tLine);
    if (!ts || ts.hi < minValue) continue;
    const testLo = Math.max(ts.lo, minValue);
    if (ts.ranged) {
      allowedSamples.push(tLine.replace(FIRST_RANGE_RE, `${testLo}(${ts.lo}-${ts.hi})`));
      allowedSamples.push(tLine.replace(FIRST_RANGE_RE, `${ts.hi}(${ts.lo}-${ts.hi})`));
    } else {
      allowedSamples.push(tLine);
    }
  }

  for (const expr of candidateFragments) {
    let re: RegExp;
    try {
      re = new RegExp(expr, "i");
    } catch {
      continue;
    }
    if (allowedSamples.every((s) => re.test(s)) && countCollisions(expr, allRejected) === 0) {
      return { fragment: expr, collisions: 0 };
    }
  }

  const fallback = `${valueToken}.*${baseFrag.replace(/^\^/, "")}`;
  return { fragment: fallback, collisions: countCollisions(fallback, allRejected) };
}

function tierMinBound(family: ItemRegexFamily, minTier: number, lineIndex: number): number | null {
  const clamped = Math.max(1, Math.min(family.tiers.length, minTier));
  const tier: ItemRegexTier | undefined = family.tiers[clamped - 1];
  if (!tier) return null;
  const line = tier.lines[lineIndex] ?? tier.lines[0];
  if (!line) return null;
  const span = extractLineSpan(line);
  return span ? span.lo : null;
}

function quoteTerm(term: string): string {
  return `"${term}"`;
}

function quoteExclusion(term: string): string {
  return `"!${term}"`;
}

function rareFragment(corpus: PoolCorpus, pick: RareModPick, group: string): RegexFragmentDetail | null {
  const family = corpus.byFamilyId.get(pick.familyId);
  if (!family) return null;

  const base = baseFragmentForFamily(corpus, family);
  const bounds = familyNumericBounds(family, base.lineIndex);

  let effectiveMin: number | null = null;
  if (pick.minValue != null && Number.isFinite(pick.minValue)) {
    effectiveMin = pick.minValue;
  } else if (pick.minTier != null && pick.minTier >= 1 && pick.minTier < family.tiers.length) {
    effectiveMin = tierMinBound(family, pick.minTier, base.lineIndex);
  }

  let solved: { fragment: string; collisions: number };
  if (effectiveMin != null && bounds && effectiveMin > bounds.min) {
    solved = buildValueThresholdFragment(corpus, family, effectiveMin, bounds.max, base.lineIndex);
  } else {
    solved = { fragment: base.fragment, collisions: base.collisions };
  }

  const label =
    effectiveMin != null && bounds && effectiveMin > bounds.min
      ? `${family.template} (>= ${effectiveMin})`
      : family.template;

  return {
    group,
    familyId: family.id,
    label,
    action: pick.action,
    fragment: solved.fragment,
    affixType: family.affixType,
    source: family.source,
    collisions: solved.collisions,
  };
}

function sharedFilterBlocks(input: RegexGroupsInput): string[] {
  const blocks: string[] = [];
  if (input.rarityFilter !== "none") {
    blocks.push(quoteTerm(`rarity: ${input.rarityFilter}`));
  }
  if (input.minIlvl != null && input.minIlvl > 1) {
    const ilvlExpr = wrapIfAlternation(integerRangeRegex(input.minIlvl, 100));
    blocks.push(quoteTerm(`m level: ${ilvlExpr}`));
  }
  return blocks;
}

function finishOutput(blocks: string[], fragments: RegexFragmentDetail[], warnings: string[]): RegexCompileOutput {
  const query = blocks.join(" ");
  const exceeded = query.length > POE_REGEX_LIMIT;
  if (exceeded) {
    warnings.unshift(`Exceeds the ${POE_REGEX_LIMIT}-character in-game search limit by ${query.length - POE_REGEX_LIMIT}.`);
  }
  return { query, length: query.length, limit: POE_REGEX_LIMIT, exceeded, fragments, warnings };
}

function compileRare(input: RegexGroupsInput, groups: RegexPickGroup[]): RegexCompileOutput {
  const cross = groups.length > 1;
  const primary = groups[0].pool;
  const fragments: RegexFragmentDetail[] = [];

  for (const g of groups) {
    const corpus = getCrossCorpus(g.pool, groups.filter((o) => o !== g).map((o) => o.pool));
    for (const pick of g.rarePicks) {
      const f = rareFragment(corpus, pick, g.key);
      if (f) fragments.push(f);
    }
  }

  const blocks: string[] = [];

  if (!cross && input.includeItemClass) {
    const cls = resolveItemClassName(primary);
    blocks.push(quoteTerm(`item class: ${escapeRegex(cls.toLowerCase())}`));
  }
  if (!cross && input.includeBaseName) {
    blocks.push(quoteTerm(escapeRegex(primary.baseName.toLowerCase())));
  }
  blocks.push(...sharedFilterBlocks(input));

  const included = fragments.filter((f) => f.action === "include");
  const excluded = fragments.filter((f) => f.action === "exclude");
  const matchMode: RareMatchMode = cross ? "any" : input.rareMatchMode;

  if (included.length > 0) {
    if (matchMode === "any") {
      blocks.push(quoteTerm(compactAlternation([...new Set(included.map((f) => f.fragment))])));
    } else if (matchMode === "prefix_and_suffix") {
      const prefixes = included.filter((f) => f.affixType === "Prefix").map((f) => f.fragment);
      const suffixes = included.filter((f) => f.affixType === "Suffix").map((f) => f.fragment);
      const implicits = included.filter((f) => f.affixType === "Implicit").map((f) => f.fragment);
      if (prefixes.length > 0) blocks.push(quoteTerm(compactAlternation(prefixes)));
      if (suffixes.length > 0) blocks.push(quoteTerm(compactAlternation(suffixes)));
      for (const imp of implicits) blocks.push(quoteTerm(imp));
    } else {
      for (const f of included) {
        blocks.push(quoteTerm(f.fragment));
      }
    }
  }

  if (excluded.length > 0) {
    blocks.push(quoteExclusion(compactAlternation([...new Set(excluded.map((f) => f.fragment))])));
  }

  const custom = input.customText?.trim();
  if (custom) blocks.push(custom);

  const warnings: string[] = [];
  const collisionCount = fragments.filter((f) => f.collisions > 0).length;
  if (collisionCount > 0) {
    const where = cross ? "on these item types" : "on this base";
    warnings.push(`${collisionCount} mod fragment${collisionCount === 1 ? "" : "s"} may overlap with another stat ${where}.`);
  }
  return finishOutput(blocks, fragments, warnings);
}

function compileMagic(input: RegexGroupsInput, groups: RegexPickGroup[]): RegexCompileOutput {
  const cross = groups.length > 1;
  const fragments: RegexFragmentDetail[] = [];

  const prefixNames: string[] = [];
  const suffixNames: string[] = [];

  for (const g of groups) {
    const corpus = getCorpus(g.pool);
    for (const pick of g.magicPicks) {
      const family = corpus.byFamilyId.get(pick.familyId);
      if (!family) continue;
      const chosenTiers =
        pick.tierModIds.length > 0
          ? family.tiers.filter((t) => pick.tierModIds.includes(t.modId))
          : family.tiers;

      const names = [...new Set(chosenTiers.map((t) => t.affix.trim()).filter((n) => n.length > 0))];
      if (names.length === 0) continue;

      const escaped = names.map((n) => escapeRegex(n.toLowerCase()));
      if (family.affixType === "Prefix") prefixNames.push(...escaped);
      else suffixNames.push(...escaped);

      const frag =
        family.affixType === "Prefix"
          ? `^${wrapIfAlternation(compactAlternation(escaped))}`
          : `${wrapIfAlternation(compactAlternation(escaped))}$`;

      fragments.push({
        group: g.key,
        familyId: family.id,
        label: `${family.template} (${names.length} tier${names.length === 1 ? "" : "s"})`,
        action: "include",
        fragment: frag,
        affixType: family.affixType,
        source: family.source,
        collisions: 0,
      });
    }
  }

  const requireBoth = !cross && input.magicRequireBoth;
  const openAffix = !cross && input.magicMatchOpenAffix;
  const baseEsc = escapeRegex(groups[0].pool.baseName.toLowerCase());
  const openPrefix = `^${baseEsc}`;
  const openSuffix = `${baseEsc}$`;

  const blocks = sharedFilterBlocks(input);

  const uniqPre = [...new Set(prefixNames)];
  const uniqSuf = [...new Set(suffixNames)];

  if (uniqPre.length > 0 || uniqSuf.length > 0) {
    const preExpr = uniqPre.length > 0 ? wrapIfAlternation(compactAlternation(uniqPre)) : "";
    const sufExpr = uniqSuf.length > 0 ? wrapIfAlternation(compactAlternation(uniqSuf)) : "";

    if (!requireBoth && !openAffix) {
      const parts: string[] = [];
      if (preExpr) parts.push(`^${preExpr} `);
      if (sufExpr) parts.push(` ${sufExpr}$`);
      blocks.push(quoteTerm(parts.join("|")));
    } else if (!requireBoth && openAffix) {
      const parts: string[] = [];
      if (preExpr) parts.push(`^${preExpr} `);
      if (sufExpr) parts.push(` ${sufExpr}$`);
      parts.push(openPrefix, openSuffix);
      blocks.push(quoteTerm(parts.join("|")));
    } else if (requireBoth && !openAffix) {
      if (preExpr && sufExpr) {
        blocks.push(quoteTerm(`^${preExpr} ${baseEsc} ${sufExpr}$`));
      } else if (preExpr) {
        blocks.push(quoteTerm(`^${preExpr} ${baseEsc}`));
      } else if (sufExpr) {
        blocks.push(quoteTerm(`${baseEsc} ${sufExpr}$`));
      }
    } else {
      if (preExpr) blocks.push(quoteTerm(`^${preExpr} ${baseEsc}|${openPrefix}`));
      if (sufExpr) blocks.push(quoteTerm(`${baseEsc} ${sufExpr}$|${openSuffix}`));
    }
  } else if (!cross && input.includeBaseName) {
    blocks.push(quoteTerm(baseEsc));
  }

  const custom = input.customText?.trim();
  if (custom) blocks.push(custom);

  return finishOutput(blocks, fragments, []);
}

export function compileItemRegexGroups(input: RegexGroupsInput): RegexCompileOutput {
  const picked = input.groups
    .filter((g) => (input.mode === "magic" ? g.magicPicks : g.rarePicks).length > 0)
    .sort((a, b) => (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
  const groups = picked.length > 0 ? picked : input.groups.slice(0, 1);
  if (groups.length === 0) return finishOutput([], [], []);
  return input.mode === "magic" ? compileMagic(input, groups) : compileRare(input, groups);
}

export function compileItemRegex(input: RegexBuildInput): RegexCompileOutput {
  const { pool, rarePicks, magicPicks, ...rest } = input;
  return compileItemRegexGroups({ ...rest, groups: [{ key: "", pool, rarePicks, magicPicks }] });
}

export interface RegexBlockResult {
  raw: string;
  pattern: string;
  excluded: boolean;
  passed: boolean;
  invalid: boolean;
  matchedLines: number[];
}

export interface RegexTestLine {
  text: string;
  original: string;
  simulated: boolean;
  matchedBy: number[];
  excludedBy: number[];
}

export interface RegexTestReport {
  matched: boolean;
  blocks: RegexBlockResult[];
  lines: RegexTestLine[];
  augmentedCount: number;
}

const ADVANCED_ROLL_RE = /-?\d+(?:\.\d+)?\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)/;
const POB_TAG_PREFIX_RE = /^(?:\{[^}]+\})+/;

function normalizeForMatch(line: string): string {
  return line
    .replace(/\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)/g, "#")
    .replace(/-?\d+(?:\.\d+)?/g, "#")
    .trim()
    .toLowerCase();
}

function stripPobTags(line: string): string {
  return line.replace(POB_TAG_PREFIX_RE, "").trim();
}

function tokenizeQuery(query: string): { raw: string; pattern: string; excluded: boolean }[] {
  const trimmed = query.trim();
  const tokens: { raw: string; pattern: string; excluded: boolean }[] = [];
  let i = 0;
  while (i < trimmed.length) {
    while (i < trimmed.length && /\s/.test(trimmed[i])) i++;
    if (i >= trimmed.length) break;
    const start = i;
    let excluded = false;
    if (trimmed[i] === "!") {
      excluded = true;
      i++;
    }
    if (trimmed[i] === '"') {
      const end = trimmed.indexOf('"', i + 1);
      let phrase = end === -1 ? trimmed.slice(i + 1) : trimmed.slice(i + 1, end);
      if (phrase.startsWith("!")) {
        excluded = true;
        phrase = phrase.slice(1);
      }
      i = end === -1 ? trimmed.length : end + 1;
      tokens.push({ raw: trimmed.slice(start, i), pattern: phrase, excluded });
    } else {
      let j = i;
      while (j < trimmed.length && !/\s/.test(trimmed[j])) j++;
      i = j;
      tokens.push({ raw: trimmed.slice(start, i), pattern: trimmed.slice(excluded ? start + 1 : start, i), excluded });
    }
  }
  return tokens;
}

function simulateAdvancedLine(rawLine: string, pool: ItemRegexPool | null | undefined): { text: string; simulated: boolean } {
  const cleaned = stripPobTags(rawLine);
  if (!pool || !cleaned || ADVANCED_ROLL_RE.test(cleaned)) {
    return { text: cleaned, simulated: false };
  }
  const key = normalizeForMatch(cleaned);
  for (const fam of pool.families) {
    for (let li = 0; li < fam.lines.length; li++) {
      if (normalizeForMatch(fam.lines[li]) !== key) continue;
      const numMatch = /-?\d+(?:\.\d+)?/.exec(cleaned);
      if (!numMatch) return { text: cleaned, simulated: false };
      const val = Number(numMatch[0]);
      let chosenLo: number | null = null;
      let chosenHi: number | null = null;
      for (const tier of fam.tiers) {
        const span = extractLineSpan(tier.lines[li] ?? "");
        if (!span || !span.ranged) continue;
        if (val >= span.lo && val <= span.hi) {
          chosenLo = span.lo;
          chosenHi = span.hi;
          break;
        }
        if (chosenLo === null) {
          chosenLo = span.lo;
          chosenHi = span.hi;
        }
      }
      if (chosenLo === null || chosenHi === null) return { text: cleaned, simulated: false };
      const pos = numMatch.index + numMatch[0].length;
      const sim = `${cleaned.slice(0, pos)}(${chosenLo}-${chosenHi})${cleaned.slice(pos)}`;
      return { text: sim, simulated: true };
    }
  }
  return { text: cleaned, simulated: false };
}

export function explainItemRegexTest(
  query: string,
  itemText: string,
  pool?: ItemRegexPool | null,
): RegexTestReport {
  const tokens = tokenizeQuery(query);
  const rawLines = itemText.split(/\r?\n/);
  let augmentedCount = 0;
  const lines: RegexTestLine[] = rawLines.map((original) => {
    const sim = simulateAdvancedLine(original, pool);
    if (sim.simulated) augmentedCount++;
    return {
      text: sim.text,
      original,
      simulated: sim.simulated,
      matchedBy: [],
      excludedBy: [],
    };
  });

  if (tokens.length === 0) {
    return { matched: false, blocks: [], lines, augmentedCount };
  }

  const blocks: RegexBlockResult[] = [];
  let allPassed = true;

  for (let bi = 0; bi < tokens.length; bi++) {
    const tok = tokens[bi];
    let re: RegExp;
    try {
      re = new RegExp(tok.pattern, "i");
    } catch {
      blocks.push({
        raw: tok.raw,
        pattern: tok.pattern,
        excluded: tok.excluded,
        passed: false,
        invalid: true,
        matchedLines: [],
      });
      allPassed = false;
      continue;
    }

    const matchedLines: number[] = [];
    for (let li = 0; li < lines.length; li++) {
      if (lines[li].text && re.test(lines[li].text)) {
        matchedLines.push(li);
        if (tok.excluded) lines[li].excludedBy.push(bi);
        else lines[li].matchedBy.push(bi);
      }
    }
    const passed = tok.excluded ? matchedLines.length === 0 : matchedLines.length > 0;
    if (!passed) allPassed = false;
    blocks.push({
      raw: tok.raw,
      pattern: tok.pattern,
      excluded: tok.excluded,
      passed,
      invalid: false,
      matchedLines,
    });
  }

  return { matched: allPassed, blocks, lines, augmentedCount };
}

export function testItemRegex(query: string, itemText: string, pool?: ItemRegexPool | null): boolean {
  return explainItemRegexTest(query, itemText, pool).matched;
}
