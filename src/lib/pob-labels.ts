import { m } from "$lib/paraglide/messages";
import * as english from "$lib/paraglide/messages/en.js";
import { labelSlug, slotLabelKey, withoutColon } from "$lib/pob-label-slug";
import { gameLocale } from "$lib/state/game-locale.svelte";

type Message = (params: { n: string }) => string;
const messages = m as unknown as Record<string, Message | undefined>;
const base = english as unknown as Record<string, Message | undefined>;

const LEADING_CODES = /^((?:\^x[0-9a-fA-F]{6}|\^\d)*)([\s\S]*)$/;

// An untranslated key returns the catalogue's English, which can differ from this game's PoB text in colour codes.
function translated(key: string, n = ""): string | null {
  const text = messages[key]?.({ n });
  return text && text !== base[key]?.({ n }) ? text : null;
}

function gameFallback(plain: string, includeGems: boolean): string | null {
  if (!plain || !gameLocale.active) return null;
  const cl = gameLocale.clientLabel(plain);
  if (cl !== plain) return cl;
  const tag = gameLocale.gemTag(plain);
  if (tag !== plain) return tag;
  const ic = gameLocale.itemClass(plain);
  if (ic !== plain) return ic;
  if (includeGems) {
    const gem = gameLocale.gem(plain);
    if (gem !== plain) return gem;
  }
  const stat = gameLocale.statLine(plain);
  if (stat !== plain) return stat;
  return null;
}

function lookup(prefix: string, pobText: string): string {
  const [, codes, rest] = LEADING_CODES.exec(pobText)!;
  const trimmed = withoutColon(rest).trim();
  const hasColon = /:\s*$/.test(rest);
  const text = translated(prefix + labelSlug(trimmed));
  if (text) {
    const out = hasColon ? `${text}:` : text;
    return text.startsWith("^") ? out : codes + out;
  }
  const fb = gameFallback(trimmed, prefix === "pob_config_" || prefix === "pob_calc_");
  if (!fb) return pobText;
  return codes + (hasColon ? `${fb}:` : fb);
}

export const statLabel = (english: string) => lookup("pob_stat_", english);
export const configLabel = (pobText: string) => lookup("pob_config_", pobText);
export const calcLabel = (pobText: string) => lookup("pob_calc_", pobText);

export function slotLabel(english: string): string {
  const { key, n } = slotLabelKey(english);
  const cat = translated(key, n ?? "");
  if (cat) return cat;
  if (!gameLocale.active) return english;
  const direct = gameFallback(english, false);
  if (direct) return direct;
  const numMatch = /^(.*?)(\s+\d+)$/.exec(english);
  if (numMatch) {
    const baseFb = gameFallback(numMatch[1].trim(), false);
    if (baseFb) return baseFb + numMatch[2];
  }
  return english;
}

export function statLabelText(pobText: string | null | undefined): string {
  const [, codes, text] = LEADING_CODES.exec(pobText ?? "")!;
  return codes + statLabel(text.trim());
}
