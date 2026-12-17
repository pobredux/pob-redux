import type { Game } from "$lib/state/game.svelte";

const FILES = import.meta.glob<{ default: unknown }>("./data/**/*.json");

export const GAME_LANGUAGES: Record<string, string> = {
  en: "English",
  de: "Deutsch",
  es: "Español",
  fr: "Français",
  ja: "日本語",
  ko: "한국어",
  "pt-BR": "Português",
  ru: "Русский",
  th: "ไทย",
  tr: "Türkçe",
  "zh-TW": "繁體中文",
};

const pathOf = (game: Game, page: string, lang: string) => (lang === "en" ? `./data/${game}/${page}.json` : `./data/${game}/${lang}/${page}.json`);

export function regexLanguages(game: Game): string[] {
  const found = new Set(Object.keys(FILES).flatMap((p) => p.match(new RegExp(`^\\./data/${game}/([^/]+)/[^/]+\\.json$`))?.[1] ?? []));
  return Object.keys(GAME_LANGUAGES).filter((l) => l === "en" || found.has(l));
}

export function loadRegexData<T>(game: Game, page: string, lang: string): Promise<T> {
  const load = FILES[pathOf(game, page, lang)] ?? FILES[pathOf(game, page, "en")];
  if (!load) return Promise.reject(new Error(`no ${page} data for ${game}`));
  return load().then((mod) => mod.default as T);
}
