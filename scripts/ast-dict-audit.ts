/**
 * AST-аудит словарей переводов: ищет ключи, которые есть в английском (en.json),
 * но отсутствуют в переведённых файлах (ru.json, de.json, es.json и т.д.).
 * Группирует пропущенные ключи по категориям по префиксам ключей.
 *
 *   bun run ast-dict-audit          # полный отчёт
 *   bun run ast-dict-audit --check  # exit 1 если есть пропущенные ключи
 *   bun run ast-dict-audit --locale ru   # проверить только одну локаль
 */

import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const MESSAGES_DIR = "messages";
const CHECK = process.argv.includes("--check");
const VERBOSE = process.argv.includes("--verbose");
const LOCALE_FILTER = process.argv.find((a) => a.startsWith("--locale="))?.split("=")[1];

// Категории по префиксам ключей (как в pob-labels.ts / ru-translations.ts)
const CATEGORIES: Record<string, string> = {
  "pob_stat_": "pob_stat_ (BuildDisplayStats.lua метки)",
  "pob_calc_": "pob_calc_ (CalcSections.lua метки)",
  "pob_config_": "pob_config_ (ConfigOptions.lua метки)",
  "pob_slot_": "pob_slot_ (слоты предметов)",
  "settings_": "settings (настройки UI)",
  "common_": "common (общие элементы)",
  "sidebar_": "sidebar (боковая панель)",
  "stat_group_": "stat_group (группы характеристик)",
  "calcs_": "calcs (вкладка расчётов)",
  "ov_": "ov (вкладка Обзор)",
  "view_": "view (вкладки)",
  "titlebar_": "titlebar (строка заголовка)",
  "stat_group_": "stat_group (группы характеристик)",
  "calcs_": "calcs (вкладка расчётов)",
  "skill_": "skill (навыки)",
  "item_": "item (предметы)",
  "gem_": "gem (камни)",
  "node_": "node (узлы дерева)",
  "tree_": "tree (древо пассивок)",
  "party_": "party (группа)",
  "trade_": "trade (торговля)",
  "voice_": "voice (голосовой ввод)",
  "wake_": "wake (слово активации)",
  "tts_": "tts (озвучивание)",
  "assistant_": "assistant (ассистент)",
  "experimental_": "experimental (экспериментальное)",
  "mcp_": "mcp (сервер MCP)",
  "boot_": "boot (запуск)",
  "welcome_": "welcome (приветствие)",
  "game_": "game (выбор игры)",
  "palette_": "palette (палитра команд)",
  "calendar_": "calendar (календарь)",
  "config_": "config (настройка)",
  "notes_": "notes (заметки)",
  "breakdown_": "breakdown (разбор характеристик)",
};

function categoryForKey(key: string): string {
  for (const [prefix, label] of Object.entries(CATEGORIES)) {
    if (key.startsWith(prefix)) return label;
  }
  return "other (прочие)";
}

function parseJsonFile(path: string): Record<string, string> | null {
  try {
    const text = readFileSync(path, "utf8");
    const json = JSON.parse(text);
    if (typeof json !== "object" || json === null || Array.isArray(json)) return null;
    const result: Record<string, string> = {};
    for (const [k, v] of Object.entries(json)) {
      if (typeof v === "string") result[k] = v;
    }
    return result;
  } catch {
    return null;
  }
}

interface MissingEntry {
  key: string;
  enText: string;
  category: string;
  missingLocales: string[];
}

interface LocaleReport {
  locale: string;
  totalInEn: number;
  missing: number;
  missingPercent: number;
}

interface CategoryReport {
  category: string;
  missingKeys: MissingEntry[];
}

function main() {
  const enPath = join(MESSAGES_DIR, "en.json");
  if (!existsSync(enPath)) {
    console.error(`Не найден ${enPath}`);
    process.exit(1);
  }

  const en = parseJsonFile(enPath);
  if (!en) {
    console.error(`Не удалось распарсить ${enPath}`);
    process.exit(1);
  }

  const enKeys = Object.keys(en).sort();
  console.log(`Всего ключей в en.json: ${enKeys.length}`);
  console.log("");

  // Собираем все локали (кроме en и pob)
  const locales = readdirSync(MESSAGES_DIR)
    .filter((f) => f.endsWith(".json") && f !== "en.json" && f !== "pob" && !f.startsWith("pob"))
    .filter((f) => LOCALE_FILTER ? f === `${LOCALE_FILTER}.json` : true)
    .sort();

  const allMissingByKey = new Map<string, MissingEntry>();
  const localeReports: LocaleReport[] = [];

  for (const localeFile of locales) {
    const locale = localeFile.replace(".json", "");
    const path = join(MESSAGES_DIR, localeFile);
    const translated = parseJsonFile(path);

    if (!translated) {
      console.error(`Не удалось распарсить ${path}`);
      continue;
    }

    let missingCount = 0;
    for (const key of enKeys) {
      if (!(key in translated)) {
        missingCount++;
        const existing = allMissingByKey.get(key);
        if (existing) {
          existing.missingLocales.push(locale);
        } else {
          allMissingByKey.set(key, {
            key,
            enText: en[key],
            category: categoryForKey(key),
            missingLocales: [locale],
          });
        }
      }
    }

    localeReports.push({
      locale,
      totalInEn: enKeys.length,
      missing: missingCount,
      missingPercent: ((missingCount / enKeys.length) * 100).toFixed(1),
    });
  }

  // Группируем по категориям
  const categoryReports: CategoryReport[] = [];
  const categoryMap = new Map<string, MissingEntry[]>();
  for (const entry of allMissingByKey.values()) {
    if (!categoryMap.has(entry.category)) categoryMap.set(entry.category, []);
    categoryMap.get(entry.category)!.push(entry);
  }
  for (const [category, entries] of categoryMap) {
    categoryReports.push({ category, missingKeys: entries });
  }
  categoryReports.sort((a, b) => b.missingKeys.length - a.missingKeys.length);

  // Выводим отчёт по локалям
  console.log("=== Отчёт по локалям ===");
  for (const report of localeReports.sort((a, b) => b.missing - a.missing)) {
    console.log(
      `${report.locale}: ${report.missing}/${report.totalInEn} (${report.missingPercent}%)`,
    );
  }
  console.log("");

  // Выводим отчёт по категориям
  console.log("=== Отчёт по категориям (пропущенные ключи) ===");
  for (const report of categoryReports) {
    console.log(`\n${report.category}: ${report.missingKeys.length} ключей`);
    for (const entry of report.missingKeys.slice(0, 10)) {
      const displayText = entry.enText.length > 60 ? entry.enText.slice(0, 57) + "..." : entry.enText;
      const missingLocales = entry.missingLocales.join(", ");
      console.log(`  [${missingLocales}] ${entry.key} — "${displayText}"`);
    }
    if (report.missingKeys.length > 10) {
      console.log(`  ... и ещё ${report.missingKeys.length - 10} ключей`);
    }
  }

  console.log("\n--- Итог ---");
  console.log(`Всего ключей в en.json: ${enKeys.length}`);
  console.log(`Всего уникальных ключей без перевода: ${allMissingByKey.size}`);

  // Средний процент перевода по всем локалям
  if (localeReports.length > 0) {
    const avgMissing = localeReports.reduce((sum, r) => sum + r.missing, 0) / localeReports.length;
    console.log(
      `Средний процент перевода: ${((1 - avgMissing / enKeys.length) * 100).toFixed(1)}%`,
    );
  }

  if (allMissingByKey.size > 0) {
    console.log("\nAUDIT FAILED: есть пропущенные ключи переводов");
    if (CHECK) process.exit(1);
  } else {
    console.log("AUDIT PASSED: все ключи переведены");
  }
}

main();
