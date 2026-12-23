import { osKeys } from "$lib/keys";
import { m } from "$lib/paraglide/messages";
import * as english from "$lib/paraglide/messages/en.js";
import { labelSlug, slotLabelKey, withoutColon } from "$lib/pob-label-slug";
import type { CraftBase, Tooltip } from "$lib/engine.svelte";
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

const ITEM_TYPE_NAMES: Record<string, string> = { "Staff: Warstaff": "Quarterstaff" };

export const itemTypeLabel = (pobType: string) => gameLocale.itemClass(ITEM_TYPE_NAMES[pobType] ?? pobType);

/** A picker entry for a base; bases that share a name keep PoB's suffix: an implicit, a level or a number. */
export function baseOption(b: CraftBase): { value: string; label: string; search: string } {
  const name = gameLocale.base(b.name);
  const suffix = b.label?.startsWith(`${b.name} (`) ? b.label.slice(b.name.length + 2, -1) : "";
  const level = /^Level (\d+)$/.exec(suffix)?.[1];
  const label = suffix ? `${name} (${level ? m.items_mod_level({ level }) : gameLocale.statLine(suffix)})` : name;
  return { value: b.id, label, search: b.label ?? b.name };
}

const TIP_RE = /^Tip: Press Ctrl\+D( in the Items tab)? to (enable|disable) the display of stat differences\.$/;
const SLOT_HEAD_RE = /^(Removing this item from|Equipping this item in) (.+?) will give you:([\s\S]*)$/;
const COMPARE_COLORS = new Set(["^x33FF77", "^xDD0022"]);
const COMPARE_RE = /^([+-][\d,.]+%?) (.+?)((?: \([+-][\d,.]+%\))?)(?: \^8\[(.+) per point\])?$/;
const TRAILING_CODES = /(?:\^x[0-9a-fA-F]{6}|\^\d)+$/;

const HEADS: Record<string, () => string> = {
  "Activating this flask will give you:": () => m.tt_gives_flask_on(),
  "Deactivating this flask will give you:": () => m.tt_gives_flask_off(),
  "Activating this charm will give you:": () => m.tt_gives_charm_on(),
  "Deactivating this charm will give you:": () => m.tt_gives_charm_off(),
  "Allocating this node will give you:": () => m.tt_gives_node_alloc(),
  "Unallocating this node will give you:": () => m.tt_gives_node_unalloc(),
  "This node is granted by an item. Removing it will give you:": () => m.tt_gives_node_granted(),
  "Allocating this node and all nodes leading to it will give you:": () => m.tt_gives_path_alloc(),
  "Unallocating this node and all nodes depending on it will give you:": () => m.tt_gives_path_unalloc(),
  "Enabling this gem will give you:": () => m.tt_gives_gem_enable(),
  "Disabling this gem will give you:": () => m.tt_gives_gem_disable(),
  "Switching to this tree will give you:": () => m.tt_gives_spec_switch(),
};

function pobSentence(line: string): string | null {
  const [, codes, body] = LEADING_CODES.exec(line)!;
  const reset = TRAILING_CODES.exec(body)?.[0] ?? "";
  const text = reset ? body.slice(0, -reset.length) : body;
  const tip = TIP_RE.exec(text);
  if (tip) {
    const on = tip[2] === "enable";
    const out = osKeys(tip[1] ? (on ? m.tt_tip_diff_on_items() : m.tt_tip_diff_off_items()) : on ? m.tt_tip_diff_on() : m.tt_tip_diff_off());
    return codes + out + reset;
  }
  const head = HEADS[text.trim()];
  if (head) return codes + head() + reset;
  const slotHead = SLOT_HEAD_RE.exec(text);
  if (slotHead) {
    const slot = slotLabel(slotHead[2]);
    const out = slotHead[1].startsWith("Removing") ? m.tt_gives_remove_item({ slot }) : m.tt_gives_equip_item({ slot });
    return codes + out + slotHead[3] + reset;
  }
  if (!COMPARE_COLORS.has(codes)) return null;
  const cmp = COMPARE_RE.exec(text);
  if (!cmp) return null;
  const [, value, label, pct, perPoint] = cmp;
  const shown = statLabel(label);
  if (shown === label && !perPoint) return null;
  const per = perPoint ? ` ^8[${m.tt_per_point({ value: perPoint })}]` : "";
  return `${codes}${value} ${shown}${pct}${per}${reset}`;
}

/** A tooltip line in the UI language: Path of Building's own sentences first, then the game's text. */
export function tooltipLine(text: string, header?: Tooltip["header"], isTitle = false): string {
  return (!isTitle && text && pobSentence(text)) || gameLocale.tooltipLine(text, header, isTitle);
}

export function statLabelText(pobText: string | null | undefined): string {
  const [, codes, text] = LEADING_CODES.exec(pobText ?? "")!;
  return codes + statLabel(text.trim());
}
