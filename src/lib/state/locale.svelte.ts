import { invoke } from "@tauri-apps/api/core";
import {
  baseLocale,
  locales,
  isLocale,
  overwriteGetLocale,
  getTextDirection,
  localStorageKey,
  type Locale,
} from "$lib/paraglide/runtime";

export type LocalePreference = "system" | Locale;

export const LOCALES = locales as readonly Locale[];

/** Each language in its own name, which is what a language picker should show. */
export const LOCALE_LABEL: Record<Locale, string> = {
  en: "English",
  de: "Deutsch",
  es: "Español",
  fr: "Français",
  ja: "日本語",
  ko: "한국어",
  "pt-BR": "Português (Brasil)",
  ru: "Русский",
  th: "ไทย",
  "zh-CN": "简体中文",
  "zh-TW": "繁體中文",
};

/** itemLanguage governs translation of PoB game entities (items, gems, mods,
 * tree nodes, breakdown). Independent of uiLanguage. Any UI locale code may be
 * used; when no dictionary exists for a language, English is shown. */
export type ItemLanguage = Locale;

/** Label for each item language (shown in its own name, like LOCALE_LABEL). */
export const ITEM_LANGUAGE_LABEL: Record<ItemLanguage, string> = {
  en: "English",
  de: "Deutsch",
  es: "Español",
  fr: "Français",
  ja: "日本語",
  ko: "한국어",
  "pt-BR": "Português (Brasil)",
  ru: "Русский",
  th: "ไทย",
  "zh-CN": "简体中文",
  "zh-TW": "繁體中文",
};

/** Whether to show English text together with the item language (dual mode). */
export type ItemDualMode = "off" | "on";

export const ITEM_DUAL_MODE_LABEL: Record<ItemDualMode, string> = {
  off: "Только язык предметов",
  on: "Английский + язык предметов",
};

const ITEM_LANGUAGE_KEY = "pob-redux-item-language";
const ITEM_DUAL_KEY = "pob-redux-item-dual";
const COMPACT_TOOLTIPS_KEY = "pob-redux-compact-tooltips";
const COMPARISON_KEY = "pob-redux-comparison";

/** Tags the OS may report that no shipped locale matches exactly. */
const ALIASES: Record<string, Locale> = {
  pt: "pt-BR",
  "pt-pt": "pt-BR",
  "zh-hant": "zh-TW",
  "zh-hk": "zh-TW",
  "zh-mo": "zh-TW",
  hant: "zh-TW",
};

function match(tag: string): Locale | undefined {
  const lower = tag.toLowerCase();
  const exact = LOCALES.find((l) => l.toLowerCase() === lower);
  if (exact) return exact;
  if (ALIASES[lower]) return ALIASES[lower];
  const parts = lower.split("-");
  // A script subtag (zh-Hant-TW) must win over the bare-language fallback, which takes the first zh locale.
  for (const part of parts) if (ALIASES[part]) return ALIASES[part];
  const base = parts[0];
  return LOCALES.find((l) => l.toLowerCase().split("-")[0] === base) ?? ALIASES[base];
}

function detectSystem(): Locale {
  for (const tag of navigator?.languages ?? []) {
    const hit = match(tag);
    if (hit) return hit;
  }
  return baseLocale as Locale;
}

/** `getLocale()` reads `current`, so every message re-runs on a change and the app switches without a reload. */
class LocaleStore {
  preference = $state<LocalePreference>("system");
  system = $state<Locale>(baseLocale as Locale);
  current = $state<Locale>(baseLocale as Locale);
  itemLanguage = $state<ItemLanguage>(baseLocale as Locale);
  itemLanguageDual = $state<ItemDualMode>("off");
  compactTooltips = $state<boolean>(false);
  /** Currently compared equipped item (side-by-side tooltip comparison). */
  comparisonTarget = $state<{ itemId: number; generation: number; rev: number } | null>(null);
  /** Main window position/size/maximised state, persisted across runs. */
  windowState = $state<{ x?: number; y?: number; width?: number; height?: number; maximized?: boolean }>({});

  constructor() {
    let saved: string | null = null;
    try {
      saved = localStorage.getItem(localStorageKey);
    } catch {}
    this.system = detectSystem();
    this.preference = isLocale(saved) ? saved : "system";
    this.current = this.preference === "system" ? this.system : this.preference;
    overwriteGetLocale(() => this.current);
    this.applyDocument();

    // Game entities (items, mods, gems, tree nodes) follow the UI language on
    // first run: a Russian UI gets Russian game data, everything else stays
    // English. A saved choice always wins.
    this.itemLanguage = this.current;

    // Restore itemLanguage from localStorage
    try {
      const savedItemLang = localStorage.getItem(ITEM_LANGUAGE_KEY);
      if (savedItemLang && LOCALES.includes(savedItemLang as Locale)) {
        this.itemLanguage = savedItemLang as Locale;
      }
    } catch {}

    // Restore dual mode from localStorage
    try {
      const savedDual = localStorage.getItem(ITEM_DUAL_KEY);
      if (savedDual === "off" || savedDual === "on") {
        this.itemLanguageDual = savedDual;
      }
    } catch {}

    // Restore compact tooltips from localStorage
    try {
      const savedCompact = localStorage.getItem(COMPACT_TOOLTIPS_KEY);
      if (savedCompact === "true" || savedCompact === "false") {
        this.compactTooltips = savedCompact === "true";
      }
    } catch {}

    // Restore comparison target from localStorage
    try {
      const saved = localStorage.getItem(COMPARISON_KEY);
      if (saved) {
        const parsed = JSON.parse(saved);
        if (parsed && typeof parsed.itemId === "number" && typeof parsed.generation === "number") {
          this.comparisonTarget = { itemId: parsed.itemId, generation: parsed.generation, rev: parsed.rev ?? 0 };
        }
      }
    } catch {}
  }

  set(preference: LocalePreference) {
    this.preference = preference;
    this.current = preference === "system" ? this.system : preference;
    try {
      if (preference === "system") localStorage.removeItem(localStorageKey);
      else localStorage.setItem(localStorageKey, preference);
    } catch {}
    this.applyDocument();

    // Persist window size changes to Tauri so the next launch restores them.
    // Position and maximised state are also saved by Rust on window close.
    const persistWindowState = () => {
      void invoke("save_window_state", { state: this.windowState }).catch(() => {});
    };
    window.addEventListener("resize", () => {
      this.windowState = {
        ...this.windowState,
        width: window.innerWidth,
        height: window.innerHeight,
      };
      persistWindowState();
    });
    // Also persist on page visibility change (covers maximise/restore toggles).
    window.addEventListener("visibilitychange", persistWindowState);
  }

  setItemLanguage(lang: ItemLanguage) {
    this.itemLanguage = lang;
    try {
      localStorage.setItem(ITEM_LANGUAGE_KEY, lang);
    } catch {}
  }

  setItemDualMode(mode: ItemDualMode) {
    this.itemLanguageDual = mode;
    try {
      localStorage.setItem(ITEM_DUAL_KEY, mode);
    } catch {}
  }

  setCompactTooltips(enabled: boolean) {
    this.compactTooltips = enabled;
    try {
      localStorage.setItem(COMPACT_TOOLTIPS_KEY, String(enabled));
    } catch {}
  }

  setComparisonTarget(target: { itemId: number; generation: number; rev: number } | null) {
    this.comparisonTarget = target;
    try {
      if (target) localStorage.setItem(COMPARISON_KEY, JSON.stringify(target));
      else localStorage.removeItem(COMPARISON_KEY);
    } catch {}
  }

  private applyDocument() {
    document.documentElement.lang = this.current;
    document.documentElement.dir = getTextDirection(this.current);
  }
}

export const locale = new LocaleStore();
