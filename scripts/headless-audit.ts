/**
 * Headless audit script: scans PoB Lua modules for user-facing strings and
 * checks them against the Russian translations in messages/pob/ru.json.
 *
 *   bun run headless-audit          # full audit
 *   bun run headless-audit --check  # exit 1 if any untranslated strings found
 *
 * Scans:
 *   src-tauri/resources/pob/Modules/*.lua   (PoE2)
 *   src-tauri/resources/pob1/Modules/*.lua  (PoE1)
 *
 * Looks for string assignments like:
 *   label = "..."
 *   text = "..."
 *   tooltipText = "..."
 *   section = "..."
 *
 * Reports:
 *   - Strings missing from ru.json translations
 *   - Placeholder mismatches ({0}, %d, %s)
 *   - Colour code mismatches (^7, ^xRRGGBB)
 */

import { existsSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";

const POB2_MODULES = "src-tauri/resources/pob/Modules";
const POB1_MODULES = "src-tauri/resources/pob1/Modules";
const RU_TRANSLATIONS = "messages/pob/ru.json";
const EN_TRANSLATIONS = "messages/pob/en.json";

const check = process.argv.includes("--check");
const verbose = process.argv.includes("--verbose");

// Patterns for PoB Lua string assignments.
// Matches: label = "...", text = "...", tooltipText = "...", section = "...", etc.
const STRING_ASSIGN_RE = /(?:label|text|tooltipText|section|header|title)\s*=\s*"((?:[^"\\]|\\.)*)"/g;
// Matches colour codes like ^7, ^xRRGGBB, ^1-^9
const COLOUR_CODE_RE = /\^\^?[\dx][0-9a-fA-F]{0,6}/g;
// Matches placeholders like {0}, {1}, %d, %s, %f
const PLACEHOLDER_RE = /\{\d+\}|%(?:d|s|f|g|e)/g;

function extractStrings(text: string): string[] {
  const strings: string[] = [];
  let match: RegExpExecArray | null;
  while ((match = STRING_ASSIGN_RE.exec(text))) {
    strings.push(match[1]);
  }
  return strings;
}

function stripColourCodes(s: string): string {
  return s.replace(COLOUR_CODE_RE, "");
}

function stripPlaceholders(s: string): string {
  return s.replace(PLACEHOLDER_RE, "{}");
}

function extractColourCodes(s: string): string[] {
  return s.match(COLOUR_CODE_RE) ?? [];
}

function extractPlaceholders(s: string): string[] {
  return s.match(PLACEHOLDER_RE) ?? [];
}

function normalize(s: string): string {
  return stripColourCodes(stripPlaceholders(s)).trim();
}

interface AuditEntry {
  key: string;
  text: string;
  file: string;
  line: number;
  translated: boolean;
  missingPlaceholders: string[];
  extraPlaceholders: string[];
  missingColours: string[];
  extraColours: string[];
}

interface AuditReport {
  totalStrings: number;
  translated: number;
  untranslated: number;
  entries: AuditEntry[];
}

function auditFile(filePath: string, ruTranslations: Map<string, string>): AuditEntry[] {
  const text = readFileSync(filePath, "utf8");
  const strings = extractStrings(text);
  const entries: AuditEntry[] = [];

  // Compute line numbers for each string (rough, by searching from previous position)
  let lastIndex = 0;
  for (const str of strings) {
    const idx = text.indexOf(str, lastIndex);
    if (idx === -1) continue;
    lastIndex = idx + str.length;
    const lineNum = text.slice(0, idx).split("\n").length;

    const ruText = ruTranslations.get(str);
    const translated = ruText !== undefined;

    const srcPlaceholders = extractPlaceholders(str);
    const ruPlaceholders = ruText ? extractPlaceholders(ruText) : [];
    const missingPlaceholders = srcPlaceholders.filter(p => !ruPlaceholders.includes(p));
    const extraPlaceholders = ruPlaceholders.filter(p => !srcPlaceholders.includes(p));

    const srcColours = extractColourCodes(str);
    const ruColours = ruText ? extractColourCodes(ruText) : [];
    const missingColours = srcColours.filter(c => !ruColours.includes(c));
    const extraColours = ruColours.filter(c => !srcColours.includes(c));

    entries.push({
      key: str,
      text: str,
      file: filePath,
      line: lineNum,
      translated,
      missingPlaceholders,
      extraPlaceholders,
      missingColours,
      extraColours,
    });
  }

  return entries;
}

function main() {
  const ruJson = JSON.parse(readFileSync(RU_TRANSLATIONS, "utf8")) as Record<string, string>;
  const ruTranslations = new Map<string, string>();
  for (const [key, value] of Object.entries(ruJson)) {
    if (typeof value === "string") ruTranslations.set(key, value);
  }

  const enJson = existsSync(EN_TRANSLATIONS)
    ? JSON.parse(readFileSync(EN_TRANSLATIONS, "utf8")) as Record<string, string>
    : {};

  const roots = [POB2_MODULES, POB1_MODULES].filter(d => existsSync(d));
  if (roots.length === 0) {
    console.error("No PoB module directories found. Checked:", POB2_MODULES, POB1_MODULES);
    process.exit(1);
  }

  let allEntries: AuditEntry[] = [];
  for (const root of roots) {
    const files = readdirSync(root).filter(f => f.endsWith(".lua")).sort();
    for (const file of files) {
      const filePath = join(root, file);
      const entries = auditFile(filePath, ruTranslations);
      allEntries.push(...entries);
    }
  }

  // Deduplicate by text
  const seen = new Set<string>();
  const uniqueEntries: AuditEntry[] = [];
  for (const e of allEntries) {
    if (!seen.has(e.text)) {
      seen.add(e.text);
      uniqueEntries.push(e);
    }
  }

  const untranslated = uniqueEntries.filter(e => !e.translated);
  const translated = uniqueEntries.filter(e => e.translated);
  const withIssues = uniqueEntries.filter(
    e =>
      e.missingPlaceholders.length > 0 ||
      e.extraPlaceholders.length > 0 ||
      e.missingColours.length > 0 ||
      e.extraColours.length > 0,
  );

  console.log("=== Headless Audit Report ===");
  console.log(`Scanned: ${roots.join(", ")}`);
  console.log(`Total unique strings: ${uniqueEntries.length}`);
  console.log(`Translated: ${translated.length}`);
  console.log(`Untranslated: ${untranslated.length}`);
  console.log(`With placeholder/colour issues: ${withIssues.length}`);
  console.log("");

  if (untranslated.length > 0) {
    console.log("--- Untranslated strings ---");
    for (const e of untranslated.slice(0, 50)) {
      const displayText = e.text.length > 80 ? e.text.slice(0, 77) + "..." : e.text;
      console.log(`  [${e.file}:${e.line}] ${displayText}`);
    }
    if (untranslated.length > 50) {
      console.log(`  ... and ${untranslated.length - 50} more`);
    }
    console.log("");
  }

  if (withIssues.length > 0) {
    console.log("--- Placeholder / colour issues ---");
    for (const e of withIssues.slice(0, 30)) {
      const displayText = e.text.length > 60 ? e.text.slice(0, 57) + "..." : e.text;
      const issues: string[] = [];
      if (e.missingPlaceholders.length) issues.push(`missing placeholders: ${e.missingPlaceholders.join(", ")}`);
      if (e.extraPlaceholders.length) issues.push(`extra placeholders: ${e.extraPlaceholders.join(", ")}`);
      if (e.missingColours.length) issues.push(`missing colours: ${e.missingColours.join(", ")}`);
      if (e.extraColours.length) issues.push(`extra colours: ${e.extraColours.join(", ")}`);
      console.log(`  [${e.file}:${e.line}] ${displayText} | ${issues.join("; ")}`);
    }
    if (withIssues.length > 30) {
      console.log(`  ... and ${withIssues.length - 30} more`);
    }
    console.log("");
  }

  if (untranslated.length > 0 || withIssues.length > 0) {
    console.log(`AUDIT FAILED: ${untranslated.length} untranslated, ${withIssues.length} with issues`);
    if (check) process.exit(1);
  } else {
    console.log("AUDIT PASSED: all strings translated and consistent");
  }
}

main();
