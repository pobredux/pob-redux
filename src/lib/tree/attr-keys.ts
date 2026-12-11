import { shortcutKey } from "$lib/keys";

export const ATTRIBUTES = ["str", "dex", "int"] as const;
export type Attribute = (typeof ATTRIBUTES)[number];
export type AttrKeys = Record<Attribute, [string | null, string | null]>;

/** PoB's option order on a switchable attribute node. */
export const ATTRIBUTE_INDEX: Record<Attribute, 1 | 2 | 3> = { str: 1, dex: 2, int: 3 };

/** The keys PoB uses. */
export const DEFAULT_ATTR_KEYS: AttrKeys = { str: ["2", "s"], dex: ["3", "d"], int: ["1", "i"] };

/** Must match the single-key shortcuts in TreeView's onKey. */
export const TREE_KEYS = new Set(["f", "h", "a", "p", "r", "u", "/", "+", "=", "-"]);

export function defaultAttrKeys(): AttrKeys {
  return { str: [...DEFAULT_ATTR_KEYS.str], dex: [...DEFAULT_ATTR_KEYS.dex], int: [...DEFAULT_ATTR_KEYS.int] };
}

/** The key as stored: a digit by its position, so Shift (path tracing) still reads as the digit. */
export function attrKeyToken(e: KeyboardEvent): string | null {
  if (e.ctrlKey || e.metaKey || e.altKey) return null;
  const digit = /^(?:Digit|Numpad)(\d)$/.exec(e.code)?.[1];
  if (digit) return digit;
  const key = shortcutKey(e);
  return key.length === 1 && key.trim() ? key.toLowerCase() : null;
}

export function attributeFor(keys: AttrKeys, token: string | null): 1 | 2 | 3 | null {
  if (!token) return null;
  const hit = ATTRIBUTES.find((a) => keys[a].includes(token));
  return hit ? ATTRIBUTE_INDEX[hit] : null;
}

export function parseAttrKeys(value: unknown): AttrKeys | null {
  if (!value || typeof value !== "object") return null;
  const out = defaultAttrKeys();
  for (const a of ATTRIBUTES) {
    const slots = (value as Record<string, unknown>)[a];
    if (!Array.isArray(slots) || slots.length !== 2) return null;
    out[a] = slots.map((k) => (typeof k === "string" && k.length === 1 ? k : null)) as [string | null, string | null];
  }
  return out;
}

/** Puts `key` in one slot and takes it out of every other, so a key picks one attribute. */
export function withAttrKey(keys: AttrKeys, attr: Attribute, slot: 0 | 1, key: string | null): AttrKeys {
  const next = defaultAttrKeys();
  for (const a of ATTRIBUTES) next[a] = keys[a].map((k) => (key && k === key ? null : k)) as [string | null, string | null];
  next[attr][slot] = key;
  return next;
}
