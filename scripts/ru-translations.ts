import { readFileSync, writeFileSync } from "node:fs";

/**
 * Generates crates/pob-engine/lua/ru_translations.lua from messages/pob/ru.json.
 *
 * The bridge's `labelSlug` strips the `pob_stat_` / `pob_calc_` / `pob_config_`
 * prefixes, so several keys can collapse to the same slug (`pob_stat_armour`
 * and `pob_calc_armour` both become `armour`). Keep the choice deterministic:
 * stat labels win over calc, calc over config, config over slot, slot over the
 * rest. Re-run with `bun run i18n:ru` after editing ru.json.
 */
const SOURCE = "messages/pob/ru.json";
const TARGET = "crates/pob-engine/lua/ru_translations.lua";

const rank = (key: string): number => {
  if (key.startsWith("pob_stat_")) return 0;
  if (key.startsWith("pob_calc_")) return 1;
  if (key.startsWith("pob_config_")) return 2;
  if (key.startsWith("pob_slot_")) return 3;
  return 4;
};

const stripPrefix = (key: string): string => key.replace(/^pob_[a-z]+_/, "");

const escape = (s: string): string => s.replace(/\\/g, "\\\\").replace(/"/g, '\\"').replace(/\n/g, "\\n");

const json = JSON.parse(readFileSync(SOURCE, "utf8")) as Record<string, string>;
delete json.$schema;

const bySlug = new Map<string, { key: string; value: string }>();
for (const [key, value] of Object.entries(json)) {
  if (typeof value !== "string") continue;
  const slug = stripPrefix(key);
  const prev = bySlug.get(slug);
  if (!prev || rank(key) < rank(prev.key)) bySlug.set(slug, { key, value });
}

const entries = [...bySlug.entries()].sort(([a], [b]) => (a < b ? -1 : 1));

let lua = "-- Auto-generated from messages/pob/ru.json -- DO NOT EDIT MANUALLY\n";
lua += "-- Regenerate with `bun run i18n:ru` after editing ru.json.\n";
lua += "RU_TRANSLATIONS = {\n";
for (const [slug, { value }] of entries) lua += `    ["${escape(slug)}"] = "${escape(value)}",\n`;
lua += "}\n";

writeFileSync(TARGET, lua, "utf8");
console.log(`${TARGET}: ${entries.length} unique slugs from ${Object.keys(json).length} keys`);
