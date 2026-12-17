import { hasTopLevelPipe, wrapIfAlternation } from "./range";

const REGEX_META = /[\\.+*?()[\]{}^$|]/g;

export function escapeRegex(text: string): string {
  return text.replace(REGEX_META, "\\$&");
}

export const TOOLTIP_NOISE_LINES: readonly string[] = [
  "Item Class: Body Armours",
  "Item Class: Helmets",
  "Item Class: Gloves",
  "Item Class: Boots",
  "Item Class: Shields",
  "Item Class: Tower Shields",
  "Item Class: Crest Shields",
  "Item Class: Targes",
  "Item Class: Bucklers",
  "Item Class: Traps",
  "Item Class: Rings",
  "Item Class: Amulets",
  "Item Class: Belts",
  "Item Class: Quivers",
  "Item Class: Foci",
  "Item Class: Wands",
  "Item Class: Bows",
  "Item Class: Crossbows",
  "Item Class: One Hand Axes",
  "Item Class: Two Hand Axes",
  "Item Class: One Hand Maces",
  "Item Class: Two Hand Maces",
  "Item Class: One Hand Swords",
  "Item Class: Two Hand Swords",
  "Item Class: Staves",
  "Item Class: Quarterstaves",
  "Item Class: Sceptres",
  "Item Class: Spears",
  "Item Class: Daggers",
  "Item Class: Claws",
  "Item Class: Flails",
  "Item Class: Life Flasks",
  "Item Class: Mana Flasks",
  "Item Class: Utility Flasks",
  "Item Class: Charms",
  "Item Class: Jewels",
  "Item Class: Tinctures",
  "Rarity: Normal",
  "Rarity: Magic",
  "Rarity: Rare",
  "Rarity: Unique",
  "Quality: +20% (augmented)",
  "Armour: 642 (augmented)",
  "Evasion Rating: 512 (augmented)",
  "Energy Shield: 248 (augmented)",
  "Chance to Block: 26%",
  "Physical Damage: 85-162 (augmented)",
  "Elemental Damage: 42-88 (augmented)",
  "Critical Hit Chance: 7.50%",
  "Attacks per Second: 1.65 (augmented)",
  "Weapon Range: 1.3 metres",
  "Spirit: 100",
  "Requirements:",
  "Level: 78",
  "Str: 155",
  "Dex: 155",
  "Int: 155",
  "Sockets: R-G-B-W",
  "Item Level: 84",
  "Corrupted",
  "Unidentified",
  "Mirrored",
  "Fractured Item",
  "Split",
  "Recovers 1500 Life over 3.00 Seconds",
  "Recovers 600 Mana over 4.00 Seconds",
  "Consumes 20 of 60 Charges on use",
  "Lasts 4.00 Seconds",
  "Currently has 60 Charges",
];

const RANGE_RE = /\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)/g;

export function sampleAdvancedLines(rawModLine: string): string[] {
  if (!RANGE_RE.test(rawModLine)) {
    RANGE_RE.lastIndex = 0;
    return [rawModLine];
  }
  RANGE_RE.lastIndex = 0;
  const loLine = rawModLine.replace(RANGE_RE, (_m, lo, hi) => `${lo}(${lo}-${hi})`);
  const hiLine = rawModLine.replace(RANGE_RE, (_m, lo, hi) => `${hi}(${lo}-${hi})`);
  return loLine === hiLine ? [loLine] : [loLine, hiLine];
}

function staticChunks(templateLine: string): string[] {
  return templateLine
    .replace(/\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)/g, "#")
    .split("#")
    .map((s) => s.trimEnd())
    .filter((s) => s.trim().length > 0);
}

function matchesAll(re: RegExp, lines: string[]): boolean {
  for (let i = 0; i < lines.length; i++) {
    if (!re.test(lines[i])) return false;
  }
  return true;
}

function matchesAny(re: RegExp, lines: string[]): boolean {
  for (let i = 0; i < lines.length; i++) {
    if (re.test(lines[i])) return true;
  }
  return false;
}

export function countCollisions(fragment: string, foreignLines: string[]): number {
  let re: RegExp;
  try {
    re = new RegExp(fragment, "i");
  } catch {
    return foreignLines.length;
  }
  let hits = 0;
  for (let i = 0; i < foreignLines.length; i++) {
    if (re.test(foreignLines[i])) hits++;
  }
  return hits;
}

export interface SolvedFragment {
  fragment: string;
  collisions: number;
}

export function solveShortestFragment(
  templateLine: string,
  targetSamples: string[],
  foreignSamples: string[],
): SolvedFragment {
  const normalized = templateLine.replace(/\((-?\d+(?:\.\d+)?)-(-?\d+(?:\.\d+)?)\)/g, "#");
  const lowerTargets = targetSamples.map((s) => s.toLowerCase());
  const lowerForeign = foreignSamples.map((s) => s.toLowerCase());

  const chunks = staticChunks(normalized);
  const candidates: string[] = [];
  const seen = new Set<string>();

  const addCandidate = (raw: string, anchorStart = false, anchorEnd = false) => {
    const escaped = escapeRegex(raw.toLowerCase());
    const expr = `${anchorStart ? "^" : ""}${escaped}${anchorEnd ? "$" : ""}`;
    if (seen.has(expr)) return;
    seen.add(expr);
    candidates.push(expr);
  };

  for (const chunk of chunks) {
    const clean = chunk.toLowerCase();
    const isStart = normalized.toLowerCase().startsWith(clean);
    const isEnd = normalized.toLowerCase().endsWith(clean);
    const maxLen = Math.min(clean.length, 32);
    for (let len = 3; len <= maxLen; len++) {
      for (let start = 0; start <= clean.length - len; start++) {
        const sub = clean.slice(start, start + len);
        if (!/\p{L}/u.test(sub)) continue;
        if (sub.startsWith(" ") && sub.endsWith(" ") && sub.trim().length < 2) continue;
        addCandidate(sub);
        if (isStart && start === 0) addCandidate(sub, true, false);
        if (isEnd && start + len === clean.length) addCandidate(sub, false, true);
      }
    }
    if (clean.length > maxLen) {
      addCandidate(clean);
      if (isStart) addCandidate(clean, true, false);
      if (isEnd) addCandidate(clean, false, true);
    }
  }

  candidates.sort((a, b) => a.length - b.length || (a < b ? -1 : 1));

  let bestClean: string | null = null;
  for (const expr of candidates) {
    let re: RegExp;
    try {
      re = new RegExp(expr, "i");
    } catch {
      continue;
    }
    if (matchesAll(re, lowerTargets) && !matchesAny(re, lowerForeign)) {
      bestClean = expr;
      break;
    }
  }

  const limitLen = bestClean ? bestClean.length - 1 : 24;
  if (limitLen >= 7) {
    const words = normalized
      .toLowerCase()
      .replace(/#/g, " ")
      .split(/\s+/)
      .filter((w) => /\p{L}/u.test(w));
    const pieces: { text: string; pos: number }[] = [];
    let cursor = 0;
    const lowerNorm = normalized.toLowerCase();
    for (const w of words) {
      const idx = lowerNorm.indexOf(w, cursor);
      if (idx >= 0) {
        cursor = idx + w.length;
        const p2 = w.slice(0, Math.min(3, w.length));
        const p3 = w.slice(0, Math.min(4, w.length));
        pieces.push({ text: p2, pos: idx });
        if (p3 !== p2) pieces.push({ text: p3, pos: idx });
        if (w.length >= 4) pieces.push({ text: w.slice(-3), pos: idx + w.length - 3 });
      }
    }

    const pairCandidates: string[] = [];
    const seenPairs = new Set<string>();
    for (let i = 0; i < pieces.length; i++) {
      for (let j = i + 1; j < pieces.length; j++) {
        if (pieces[j].pos <= pieces[i].pos + pieces[i].text.length) continue;
        const expr = `${escapeRegex(pieces[i].text)}.*${escapeRegex(pieces[j].text)}`;
        if (expr.length > limitLen || seenPairs.has(expr)) continue;
        seenPairs.add(expr);
        pairCandidates.push(expr);
      }
    }
    pairCandidates.sort((a, b) => a.length - b.length || (a < b ? -1 : 1));
    for (const expr of pairCandidates) {
      if (bestClean && expr.length >= bestClean.length) break;
      const re = new RegExp(expr, "i");
      if (matchesAll(re, lowerTargets) && !matchesAny(re, lowerForeign)) {
        bestClean = expr;
        break;
      }
    }
  }

  if (bestClean) {
    return { fragment: bestClean, collisions: 0 };
  }

  const full = normalized
    .split("#")
    .map((part) => escapeRegex(part.toLowerCase()))
    .join("\\d+(?:\\.\\d+)?(?:\\([^)]+\\))?")
    .replace(/\(\?:/g, "(");
  const anchored = `^${full}$`;
  const hits = countCollisions(anchored, lowerForeign);
  return { fragment: hits === 0 ? anchored : full, collisions: Math.min(hits, countCollisions(full, lowerForeign)) };
}

function tokenizeRegex(expr: string): string[] {
  const tokens: string[] = [];
  let i = 0;
  while (i < expr.length) {
    const c = expr[i];
    if (c === "\\") {
      if (i + 1 < expr.length) {
        tokens.push(expr.slice(i, i + 2));
        i += 2;
      } else {
        tokens.push(c);
        i++;
      }
      continue;
    }
    if (c === "[") {
      let j = i + 1;
      while (j < expr.length) {
        if (expr[j] === "\\") {
          j += 2;
          continue;
        }
        if (expr[j] === "]") {
          j++;
          break;
        }
        j++;
      }
      tokens.push(expr.slice(i, j));
      i = j;
      continue;
    }
    if (c === "(") {
      let depth = 1;
      let j = i + 1;
      let inClass = false;
      while (j < expr.length && depth > 0) {
        if (expr[j] === "\\") {
          j += 2;
          continue;
        }
        if (inClass) {
          if (expr[j] === "]") inClass = false;
        } else if (expr[j] === "[") {
          inClass = true;
        } else if (expr[j] === "(") {
          depth++;
        } else if (expr[j] === ")") {
          depth--;
        }
        j++;
      }
      tokens.push(expr.slice(i, j));
      i = j;
      continue;
    }
    if (c === "{") {
      const end = expr.indexOf("}", i + 1);
      if (end !== -1 && tokens.length > 0) {
        tokens[tokens.length - 1] += expr.slice(i, end + 1);
        i = end + 1;
        continue;
      }
    }
    if ((c === "*" || c === "+" || c === "?") && tokens.length > 0) {
      tokens[tokens.length - 1] += c;
      i++;
      continue;
    }
    tokens.push(c);
    i++;
  }
  return tokens;
}

function canFactorTokens(items: string[]): boolean {
  return items.every((s) => !hasTopLevelPipe(s));
}

function factorPrefixGroup(items: string[]): string {
  if (items.length <= 1) return items[0] ?? "";
  if (!canFactorTokens(items)) return items.join("|");

  const tokenized = items.map(tokenizeRegex);
  const groups = new Map<string, string[][]>();
  for (const toks of tokenized) {
    const key = toks[0] ?? "";
    const list = groups.get(key) ?? [];
    list.push(toks);
    groups.set(key, list);
  }

  const out: string[] = [];
  for (const [, grp] of groups) {
    if (grp.length === 1) {
      out.push(grp[0].join(""));
      continue;
    }
    let commonLen = grp[0].length;
    for (let i = 1; i < grp.length; i++) {
      let k = 0;
      while (k < commonLen && k < grp[i].length && grp[0][k] === grp[i][k]) k++;
      commonLen = k;
    }
    // Never pull trailing `$` into a prefix when suffixes remain.
    while (commonLen > 0 && grp[0][commonLen - 1] === "$") commonLen--;
    const prefix = grp[0].slice(0, commonLen).join("");
    const tails = grp.map((t) => t.slice(commonLen).join(""));
    const rawJoined = grp.map((t) => t.join("")).join("|");
    if (prefix.length >= 2 && tails.every((t) => t.length > 0)) {
      const inner = factorPrefixGroup(tails);
      const factored = `${prefix}${wrapIfAlternation(inner)}`;
      out.push(factored.length < rawJoined.length ? factored : rawJoined);
    } else {
      out.push(rawJoined);
    }
  }
  return out.join("|");
}

function factorSuffixGroup(items: string[]): string {
  if (items.length <= 1) return items[0] ?? "";
  if (!canFactorTokens(items)) return items.join("|");

  const tokenized = items.map(tokenizeRegex);
  const groups = new Map<string, string[][]>();
  for (const toks of tokenized) {
    const key = toks[toks.length - 1] ?? "";
    const list = groups.get(key) ?? [];
    list.push(toks);
    groups.set(key, list);
  }

  const out: string[] = [];
  for (const [, grp] of groups) {
    if (grp.length === 1) {
      out.push(grp[0].join(""));
      continue;
    }
    let commonLen = grp[0].length;
    for (let i = 1; i < grp.length; i++) {
      let k = 0;
      while (
        k < commonLen &&
        k < grp[i].length &&
        grp[0][grp[0].length - 1 - k] === grp[i][grp[i].length - 1 - k]
      ) {
        k++;
      }
      commonLen = k;
    }
    while (commonLen > 0 && grp[0][grp[0].length - commonLen] === "^") commonLen--;
    const suffix = grp[0].slice(grp[0].length - commonLen).join("");
    const heads = grp.map((t) => t.slice(0, t.length - commonLen).join(""));
    const rawJoined = grp.map((t) => t.join("")).join("|");
    if (suffix.length >= 2 && heads.every((h) => h.length > 0)) {
      const factored = `${wrapIfAlternation(heads.join("|"))}${suffix}`;
      out.push(factored.length < rawJoined.length ? factored : rawJoined);
    } else {
      out.push(rawJoined);
    }
  }
  return out.join("|");
}

export function compactAlternation(fragments: string[]): string {
  const uniq = [...new Set(fragments.filter((f) => f.length > 0))];
  if (uniq.length <= 1) return uniq[0] ?? "";
  const raw = uniq.join("|");
  const pref = factorPrefixGroup(uniq);
  const suff = factorSuffixGroup(uniq);
  let best = raw;
  if (pref.length < best.length) best = pref;
  if (suff.length < best.length) best = suff;
  return best;
}
