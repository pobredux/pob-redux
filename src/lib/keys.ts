export const isMac = /mac/i.test(navigator.userAgent);
export const isLinux = /linux/i.test(navigator.userAgent) && !/android/i.test(navigator.userAgent);

/** Ctrl, or Cmd on macOS. */
export function modKey(e: KeyboardEvent | MouseEvent): boolean {
  return isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
}

const US_PUNCTUATION: Record<string, [string, string]> = {
  BracketLeft: ["[", "{"],
  BracketRight: ["]", "}"],
  Semicolon: [";", ":"],
  Quote: ["'", '"'],
  Comma: [",", "<"],
  Period: [".", ">"],
  Slash: ["/", "?"],
  Backquote: ["`", "~"],
};

/** `e.key`, except that a key typing a non-Latin character (Cyrillic, Greek) reads as the US key in its place. */
export function shortcutKey(e: KeyboardEvent): string {
  if (e.key.length !== 1 || e.key.charCodeAt(0) < 128) return e.key;
  const letter = /^Key([A-Z])$/.exec(e.code)?.[1];
  if (letter) return e.shiftKey ? letter : letter.toLowerCase();
  return US_PUNCTUATION[e.code]?.[e.shiftKey ? 1 : 0] ?? e.key;
}

const NON_TEXT_INPUTS = new Set(["checkbox", "radio", "button", "submit", "reset", "range", "color", "file", "image"]);

export function isTextField(target: EventTarget | null): boolean {
  if (!(target instanceof HTMLElement)) return false;
  if (target.isContentEditable || target instanceof HTMLTextAreaElement) return true;
  return target instanceof HTMLInputElement && !NON_TEXT_INPUTS.has(target.type);
}

/** The keycaps for a shortcut written "Mod+Shift+K". */
export function keycaps(shortcut: string): string[] {
  return shortcut.split("+").map((k) => {
    if (k === "Mod") return isMac ? "⌘" : "Ctrl";
    if (k === "Ctrl") return isMac ? "⌃" : "Ctrl";
    if (k === "Shift") return isMac ? "⇧" : "Shift";
    if (k === "Alt") return isMac ? "⌥" : "Alt";
    return k;
  });
}

export function shortcutLabel(shortcut: string): string {
  return keycaps(shortcut).join(isMac ? "" : "+");
}

/** A translated text with its Ctrl shortcuts written for this platform: ⌘ on macOS. */
export function osKeys(text: string): string {
  if (!isMac) return text;
  return text.replace(/\b(?:Ctrl|Strg)\+(Shift\+)?(Alt\+)?/g, (_, shift, alt) => `⌘${shift ? "⇧" : ""}${alt ? "⌥" : ""}`);
}

const ACCEL_CODE: Record<string, string> = {
  Space: "Space",
  Tab: "Tab",
  Insert: "Insert",
  Delete: "Delete",
  Home: "Home",
  End: "End",
  PageUp: "PageUp",
  PageDown: "PageDown",
  ArrowUp: "Up",
  ArrowDown: "Down",
  ArrowLeft: "Left",
  ArrowRight: "Right",
  Backquote: "Backquote",
  Minus: "Minus",
  Equal: "Equal",
  BracketLeft: "BracketLeft",
  BracketRight: "BracketRight",
  Backslash: "Backslash",
  Semicolon: "Semicolon",
  Quote: "Quote",
  Comma: "Comma",
  Period: "Period",
  Slash: "Slash",
};

const ACCEL_DISPLAY: Record<string, string> = {
  Backquote: "`",
  Minus: "-",
  Equal: "=",
  BracketLeft: "[",
  BracketRight: "]",
  Backslash: "\\",
  Semicolon: ";",
  Quote: "'",
  Comma: ",",
  Period: ".",
  Slash: "/",
  Up: "↑",
  Down: "↓",
  Left: "←",
  Right: "→",
};

const MODIFIER_KEYS = new Set(["Control", "Shift", "Alt", "Meta", "OS"]);

export function recordAccelerator(e: KeyboardEvent): string | null {
  if (MODIFIER_KEYS.has(e.key)) return null;
  let token: string | null = null;
  let isFn = false;
  const letter = /^Key([A-Z])$/.exec(e.code)?.[1];
  const digit = /^Digit([0-9])$/.exec(e.code)?.[1];
  const fnKey = /^F([1-9]|1[0-9]|2[0-4])$/.exec(e.code)?.[0];
  const numpad = /^Numpad([0-9])$/.exec(e.code)?.[0];
  if (letter) token = letter;
  else if (digit) token = digit;
  else if (fnKey) {
    token = fnKey;
    isFn = true;
  } else if (numpad) token = numpad;
  else if (ACCEL_CODE[e.code]) token = ACCEL_CODE[e.code];
  if (!token) return null;

  const hasPrimary = e.ctrlKey || e.metaKey || e.altKey;
  if (!isFn && !hasPrimary) return null;

  const mods: string[] = [];
  if (isMac) {
    if (e.metaKey) mods.push("CommandOrControl");
    if (e.ctrlKey) mods.push("Ctrl");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");
  } else {
    if (e.ctrlKey) mods.push("Ctrl");
    if (e.altKey) mods.push("Alt");
    if (e.shiftKey) mods.push("Shift");
    if (e.metaKey) mods.push("Super");
  }
  return [...mods, token].join("+");
}

export function acceleratorToKbd(accel: string): string {
  return accel
    .split("+")
    .map((part) => {
      const p = part.trim();
      if (p === "CommandOrControl" || p === "CmdOrCtrl") return "Mod";
      if (p === "Control") return "Ctrl";
      if (p === "Super" || p === "Command" || p === "Cmd" || p === "Meta") return isMac ? "⌘" : "Win";
      return ACCEL_DISPLAY[p] ?? p;
    })
    .join("+");
}
