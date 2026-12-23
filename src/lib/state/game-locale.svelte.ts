import { BackoffCache } from "$lib/backoff-cache";
import { readGameLocale } from "$lib/engine.svelte";
import {
  CompiledGameLocale,
  matchesBilingual,
  mergeGameLocaleOverride,
  type GameLocaleOverride,
  type GameLocalePack,
} from "$lib/game-locale";
import type { Tooltip } from "$lib/engine.svelte";
import type { TreeKeywords } from "$lib/tree/keywords";
import { game, type Game } from "$lib/state/game.svelte";
import { locale } from "$lib/state/locale.svelte";

const PACK_LOCALES = ["de", "es", "fr", "ja", "ko", "pt-BR", "ru", "th", "zh-TW", "zh-CN"] as const;
const OVERRIDE_LOADERS = import.meta.glob<GameLocaleOverride>("../../../messages/game/*/*.json", { import: "default" });

async function loadOverride(g: Game, loc: string): Promise<GameLocaleOverride | null> {
  const loader = OVERRIDE_LOADERS[`../../../messages/game/${g}/${loc}.json`];
  if (!loader) return null;
  return loader().catch(() => null);
}

/** Reactive game-data locale store: keeps PoB's Lua engine English and localizes display, search, and clipboard paste. */
class GameLocaleStore {
  private packs = new BackoffCache<CompiledGameLocale>(5 * 60_000);
  active = $state<CompiledGameLocale | null>(null);
  private loadSeq = 0;

  constructor() {
    $effect.root(() => {
      $effect(() => {
        const loc = locale.current;
        const g = game.current;
        void this.activate(g, loc);
      });
    });
  }

  private async fetch(g: Game, loc: string): Promise<CompiledGameLocale | null> {
    const [base, override] = await Promise.all([
      readGameLocale(g, loc)
        .then((text) => (text ? (JSON.parse(text) as GameLocalePack) : null))
        .catch(() => null),
      loadOverride(g, loc),
    ]);
    const merged = mergeGameLocaleOverride(base, override, g, loc);
    return merged ? new CompiledGameLocale(merged) : null;
  }

  private async load(g: Game, loc: string): Promise<CompiledGameLocale | null> {
    if (!loc || loc === "en") return null;
    return this.packs.load(`${g}:${loc}`, () => this.fetch(g, loc));
  }

  private async activate(g: Game, loc: string) {
    const seq = ++this.loadSeq;
    if (!loc || loc === "en") {
      this.active = null;
      return;
    }
    const known = this.packs.peek(`${g}:${loc}`);
    if (known !== undefined) {
      this.active = known;
      return;
    }
    this.active = null;
    const compiled = await this.load(g, loc);
    if (seq === this.loadSeq) this.active = compiled;
  }

  /** Waits briefly for a pack still loading; a message is never held up by a slow or failing download. */
  async forAssistant(): Promise<CompiledGameLocale | null> {
    const g = game.current;
    const loc = locale.current;
    if (!loc || loc === "en") return null;
    const compiled = await this.packs.within(`${g}:${loc}`, () => this.fetch(g, loc), 1500);
    if (game.current !== g || locale.current !== loc) return null;
    return compiled?.pack.game === g && compiled.pack.locale === loc ? compiled : null;
  }

  className(en: string | null | undefined): string {
    return this.active ? this.active.className(en) : (en ?? "");
  }

  itemClass(en: string | null | undefined): string {
    return this.active ? this.active.itemClass(en) : (en ?? "");
  }

  base(en: string | null | undefined): string {
    return this.active ? this.active.base(en) : (en ?? "");
  }

  unique(en: string | null | undefined): string {
    return this.active ? this.active.unique(en) : (en ?? "");
  }

  gem(en: string | null | undefined): string {
    return this.active ? this.active.gem(en) : (en ?? "");
  }

  gemTag(en: string | null | undefined): string {
    return this.active ? this.active.gemTag(en) : (en ?? "");
  }

  gemTagList(tags: string | null | undefined): string {
    return this.active ? this.active.gemTagList(tags) : (tags ?? "");
  }

  passive(en: string | null | undefined): string {
    return this.active ? this.active.passive(en) : (en ?? "");
  }

  passiveFlavour(en: string | null | undefined): string {
    return this.active ? this.active.passiveFlavour(en) : (en ?? "");
  }

  clientLabel(en: string | null | undefined): string {
    return this.active ? this.active.clientLabel(en) : (en ?? "");
  }

  description(en: string | null | undefined): string {
    return this.active ? this.active.description(en) : (en ?? "");
  }

  itemName(name: string | null | undefined, rarity?: string | null): string {
    return this.active ? this.active.itemName(name, rarity) : (name ?? "");
  }

  statLine(line: string): string {
    return this.active ? this.active.statLine(line) : line;
  }

  tooltip(tt: Tooltip): Tooltip {
    return this.active ? this.active.tooltip(tt) : tt;
  }

  tooltipLine(text: string, header?: Tooltip["header"], isTitle = false): string {
    return this.active ? this.active.tooltipLine(text, header, isTitle) : text;
  }

  keywords(enKw: TreeKeywords | null): TreeKeywords | null {
    return this.active ? this.active.localizeKeywords(enKw) : enKw;
  }

  keywordLine(enLinked: string, locLine: string, keywords: Record<string, { term: string; definition: string }>): string {
    return this.active ? this.active.localizeKeywordLine(enLinked, locLine, keywords) : enLinked;
  }

  matches(english: string | null | undefined, localized: string | null | undefined, query: string): boolean {
    return matchesBilingual(english, localized, query);
  }

  /** Converts a localized Ctrl+C item text into English, auto-detecting the source locale if needed. */
  async translateClipboardToEnglish(rawText: string): Promise<string> {
    if (!rawText.trim()) return rawText;
    // Fast path: English PoE clipboard always begins with "Item Class:" or "Rarity:".
    if (/^(?:Item Class|Rarity):/m.test(rawText.slice(0, 120))) return rawText;

    if (this.active?.looksLikeMyClipboard(rawText)) {
      return this.active.translateClipboardToEnglish(rawText);
    }

    const g = game.current;
    const candidates = guessClipboardLocales(rawText);
    for (const loc of candidates) {
      const compiled = await this.load(g, loc);
      if (compiled?.looksLikeMyClipboard(rawText)) {
        return compiled.translateClipboardToEnglish(rawText);
      }
    }
    return rawText;
  }
}

function guessClipboardLocales(text: string): readonly string[] {
  const head = text.slice(0, 200);
  if (/[\u3040-\u30ff]/.test(head)) return ["ja"];
  if (/[\uac00-\ud7af]/.test(head)) return ["ko"];
  if (/[\u0400-\u04ff]/.test(head)) return ["ru"];
  if (/[\u0e00-\u0e7f]/.test(head)) return ["th"];
  if (/[\u4e00-\u9fff]/.test(head)) return ["zh-TW", "zh-CN", "ja"];
  return PACK_LOCALES.filter((l) => !["ja", "ko", "ru", "th", "zh-TW", "zh-CN"].includes(l));
}

export const gameLocale = new GameLocaleStore();
