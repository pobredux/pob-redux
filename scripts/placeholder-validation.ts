/**
 * Валидация плейсхолдеров в переводах: проверяет совпадение
 * форматещих строк (%d, %s, {0}, {1} и т.д.) и цветовых тегов
 * (^7, ^xRRGGBB, ^1-^9) между английским и переведёнными строками.
 *
 *   bun run placeholder-validation          # полный отчёт
 *   bun run placeholder-validation --check  # exit 1 если есть несоответствия
 *   bun run placeholder-validation --locale ru   # проверить только одну локаль
 */

import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const MESSAGES_DIR = "messages";
const CHECK = process.argv.includes("--check");
const VERBOSE = process.argv.includes("--verbose");
const LOCALE_FILTER = process.argv.find((a) => a.startsWith("--locale="))?.split("=")[1];

// Плейсхолдеры: {0}, {1}, %d, %s, %f, %g и т.д.
const PLACEHOLDER_RE = /\{\d+\}|%(?:d|s|f|g|e)/g;
// Цветовые коды PoB: ^7, ^xRRGGBB, ^1-^9
const COLOUR_CODE_RE = /\^\^?[\dx][0-9a-fA-F]{0,6}/g;

function extractPlaceholders(s: string): string[] {
  return s.match(PLACEHOLDER_RE) ?? [];
}

function extractColours(s: string): string[] {
  return s.match(COLOUR_CODE_RE) ?? [];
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

interface MismatchEntry {
  key: string;
  enText: string;
  locale: string;
  missingPlaceholders: string[];
  extraPlaceholders: string[];
  missingColours: string[];
  extraColours: string[];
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

  const allMismatches: MismatchEntry[] = [];

  for (const localeFile of locales) {
    const locale = localeFile.replace(".json", "");
    const path = join(MESSAGES_DIR, localeFile);
    const translated = parseJsonFile(path);

    if (!translated) {
      console.error(`Не удалось распарсить ${path}`);
      continue;
    }

    for (const key of enKeys) {
      const enText = en[key];
      const trText = translated[key];
      if (trText === undefined) continue; // пропущенные ключи проверяет ast-dict-audit

      const enPlaceholders = extractPlaceholders(enText);
      const trPlaceholders = extractPlaceholders(trText);
      const enColours = extractColours(enText);
      const trColours = extractColours(trText);

      const missingPlaceholders = enPlaceholders.filter(p => !trPlaceholders.includes(p));
      const extraPlaceholders = trPlaceholders.filter(p => !enPlaceholders.includes(p));
      const missingColours = enColours.filter(c => !trColours.includes(c));
      const extraColours = trColours.filter(c => !enColours.includes(c));

      if (missingPlaceholders.length > 0 || extraPlaceholders.length > 0 ||
          missingColours.length > 0 || extraColours.length > 0) {
        allMismatches.push({
          key,
          enText,
          locale,
          missingPlaceholders,
          extraPlaceholders,
          missingColours,
          extraColours,
        });
      }
    }
  }

  // Сортируем по ключу для стабильного вывода
  allMismatches.sort((a, b) => a.key.localeCompare(b.key));

  console.log("=== Валидация плейсхолдеров и цветовых тегов ===");
  console.log(`Всего ключей в en.json: ${enKeys.length}`);
  console.log(`Локалей проверено: ${locales.length}`);
  console.log(`Всего несоответствий: ${allMismatches.length}`);
  console.log("");

  if (allMismatches.length > 0) {
    for (const m of allMismatches.slice(0, 50)) {
      const displayText = m.enText.length > 60 ? m.enText.slice(0, 57) + "..." : m.enText;
      const issues: string[] = [];
      if (m.missingPlaceholders.length) issues.push(`отсутствуют плейсхолдеры: ${m.missingPlaceholders.join(", ")}`);
      if (m.extraPlaceholders.length) issues.push(`лишние плейсхолдеры: ${m.extraPlaceholders.join(", ")}`);
      if (m.missingColours.length) issues.push(`отсутствуют цвета: ${m.missingColours.join(", ")}`);
      if (m.extraColours.length) issues.push(`лишние цвета: ${m.extraColours.join(", ")}`);
      console.log(`  [${m.locale}] ${m.key} — "${displayText}" | ${issues.join("; ")}`);
    }
    if (allMismatches.length > 50) {
      console.log(`  ... и ещё ${allMismatches.length - 50} несоответствий`);
    }
    console.log("");

    console.log("AUDIT FAILED: есть несоответствия плейсхолдеров/цветов");
    if (CHECK) process.exit(1);
  } else {
    console.log("AUDIT PASSED: все плейсхолдеры и цветовые теги совпадают");
  }
}

main();
