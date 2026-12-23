/**
 * Regenerates PoE 1 and/or PoE 2 stash layouts and bundled tooltips directly
 * from official GGPK `*StashTabLayout.json` exports (e.g. from `ggpk-explorer`)
 * combined with `data.exiledata.dev`.
 *
 * Usage:
 *   bun plugins/stash/scripts/data.ts --poe2 "C:\path\to\poe2-exports"
 *   bun plugins/stash/scripts/data.ts --poe1 "C:\path\to\poe1-exports"
 */
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { join, resolve } from "node:path";

const EXILEDATA_BASE = "https://data.exiledata.dev";
const PLUGIN_SRC = resolve(import.meta.dir, "../src");

interface GgpkRow {
  Id?: string;
  XOffset?: number;
  YOffset?: number;
  Width?: number;
  Height?: number;
  SlotSize?: number;
  ShowIfEmpty?: boolean;
  HideIfEmpty?: boolean;
  IsHidden?: boolean;
  SubGroup?: string | number | { RowIndex?: number };
  SlotGroup?: number;
  Tab?: number;
  Subtab?: number;
  TabIndex?: number;
  // Unnamed schema columns in PoE 2 BreachStashTabLayout.datc64
  _2?: number;
  _3?: number;
  _4?: number;
  _7?: number;
  _8?: number | boolean;
  _12?: boolean;
  _15?: boolean;
  _9?: boolean;
}

interface TooltipEntry {
  stack_size?: number;
  description?: string;
  directions?: string;
}

interface RawBaseItem {
  name?: string;
  release_state?: string;
  properties?: {
    description?: string;
    directions?: string;
    stack_size?: number;
  };
}

interface RawAugment {
  categories?: Record<string, { stat_text?: string[] }>;
  required_level?: number;
  limit?: string;
  type_name?: string;
}

function cleanMarkup(raw: string | undefined): string {
  if (!raw) return "";
  return raw
    .replace(/\[([^\]|]+)\|([^\]]+)\]/g, "$2")
    .replace(/\[([^\]]+)\]/g, "$1")
    .replace(/<[^>]+>/g, "")
    .trim();
}

function formatAugment(aug: RawAugment): { description: string; directions: string } {
  const lines: string[] = [];
  const order = [
    "Martial Weapon",
    "Wand or Staff",
    "Sceptre",
    "Caster",
    "Armour",
    "Body Armour",
    "Helmet",
    "Gloves",
    "Boots",
    "Shield",
    "Focus",
    "Quiver",
  ];
  const cats = aug.categories ?? {};
  const seen = new Set<string>();
  for (const catName of order) {
    const cat = cats[catName];
    if (!cat) continue;
    seen.add(catName);
    for (const stat of cat.stat_text ?? []) {
      const clean = cleanMarkup(stat);
      if (clean) lines.push(`${catName}: ${clean}`);
    }
  }
  for (const [catName, cat] of Object.entries(cats)) {
    if (seen.has(catName)) continue;
    for (const stat of cat.stat_text ?? []) {
      const clean = cleanMarkup(stat);
      if (clean) lines.push(`${catName}: ${clean}`);
    }
  }
  if (aug.limit?.trim()) lines.push(`Limit: ${cleanMarkup(aug.limit)}`);
  if (aug.required_level && aug.required_level > 0) lines.push(`Requires Level ${aug.required_level}`);

  const typeLabel = cleanMarkup(aug.type_name);
  const directions = typeLabel
    ? `Place into an empty Socket on an item to apply its ${typeLabel} effect.`
    : "Place into an empty Socket on an item to apply its effect.";
  return { description: lines.join("\n"), directions };
}

function parseKeyIndex(val: string | number | { RowIndex?: number } | undefined): number | null {
  if (val === undefined || val === null) return null;
  if (typeof val === "number") return val;
  if (typeof val === "object") return typeof val.RowIndex === "number" ? val.RowIndex : null;
  const m = /^Key\((\d+)\)$/.exec(val);
  return m ? Number(m[1]) : null;
}

function isVisible(row: GgpkRow): boolean {
  if (row.IsHidden === true) return false;
  if (row.HideIfEmpty === true) return false;
  if (row._9 === true) return false;
  if (row.ShowIfEmpty === false) return false;
  return true;
}

function argValue(flag: string): string | null {
  const idx = process.argv.indexOf(flag);
  return idx >= 0 && idx + 1 < process.argv.length ? process.argv[idx + 1] : null;
}

function readRows(dir: string, filename: string): GgpkRow[] {
  const full = join(dir, filename);
  if (!existsSync(full)) throw new Error(`Missing GGPK layout file: ${full}`);
  return JSON.parse(readFileSync(full, "utf8")) as GgpkRow[];
}

async function loadCatalog(game: "poe1" | "poe2") {
  const current = (await (await fetch(`${EXILEDATA_BASE}/current.json`)).json()) as {
    games: { poe1: string; poe2: string };
  };
  const ver = current.games[game];
  console.log(`ExileData ${game.toUpperCase()} version: ${ver}`);

  let augments: Record<string, RawAugment> = {};
  if (game === "poe2") {
    const augRes = await fetch(`${EXILEDATA_BASE}/poe2/${ver}/augments.min.json`);
    if (augRes.ok) augments = (await augRes.json()) as Record<string, RawAugment>;
  }

  const classes =
    game === "poe2"
      ? [
          "StackableCurrency",
          "Omen",
          "SoulCore",
          "Currency",
          "Breachstone",
          "MapFragment",
          "MiscMapItem",
          "UniqueFragment",
        ]
      : [
          "StackableCurrency",
          "Currency",
          "MapFragment",
          "Breachstone",
          "DelveSocketableCurrency",
          "DelveStackableSocketableCurrency",
          "Incubator",
          "IncubatorStackable",
          "MiscMapItem",
          "LabyrinthMapItem",
          "UniqueFragment",
          "MapKey",
        ];

  const byMeta = new Map<string, string>();
  const byTailLower = new Map<string, string>();
  const tooltips: Record<string, TooltipEntry> = {};

  for (const cls of classes) {
    const res = await fetch(`${EXILEDATA_BASE}/${game}/${ver}/base_items/${cls}.min.json`);
    if (!res.ok) continue;
    const data = (await res.json()) as Record<string, RawBaseItem>;
    for (const [key, item] of Object.entries(data)) {
      const name = item.name?.trim();
      if (!name) continue;
      if (game === "poe1" && item.release_state !== "released") continue;
      byMeta.set(key, name);
      byTailLower.set(key.split("/").pop()!.toLowerCase(), name);

      let description = cleanMarkup(item.properties?.description);
      let directions = cleanMarkup(item.properties?.directions);
      if (!description && augments[key]) {
        const aug = formatAugment(augments[key]);
        description = aug.description;
        if (!directions) directions = aug.directions;
      }
      const entry: TooltipEntry = {
        stack_size: Math.max(1, item.properties?.stack_size ?? 1),
        ...(description ? { description } : {}),
        ...(directions ? { directions } : {}),
      };
      if (!tooltips[name] || (!tooltips[name].description && entry.description)) {
        tooltips[name] = entry;
      }
    }
  }

  return { byMeta, byTailLower, tooltips };
}

function buildCanvas(
  rows: GgpkRow[],
  byMeta: Map<string, string>,
  byTailLower: Map<string, string>,
  usedNames: Set<string>,
  opts: { filter?: (r: GgpkRow) => boolean; maxY?: number; defaultSize?: number; skipZero?: boolean } = {},
) {
  const byPos = new Map<string, { name: string; x: number; y: number; w: number; h: number }>();

  for (const row of rows) {
    if (!isVisible(row)) continue;
    if (opts.filter && !opts.filter(row)) continue;
    const id = row.Id?.trim();
    if (!id) continue;
    if (/General|Spare|CraftingSlot|CraftingItem|CraftingInputs|GenericSlot|Generic\d+|BlightedMap|DeliriousMaps|ItemisedTrial/i.test(id)) continue;

    const x = row.XOffset ?? row._2 ?? 0;
    const y = row.YOffset ?? row._3 ?? 0;
    if (opts.skipZero && x === 0 && y === 0) continue;
    if (opts.maxY !== undefined && y >= opts.maxY) continue;

    const tail = id.split("/").pop()!.toLowerCase();
    const name =
      byMeta.get(id) ??
      byTailLower.get(tail) ??
      byTailLower.get(tail.replace(/vigor$/, "vigour")) ??
      null;
    if (!name) continue;

    const size = row.SlotSize ?? row._4 ?? opts.defaultSize ?? 78;
    const w = Math.round((row.Width ?? row._7 ?? 1) * size);
    const h = Math.round((row.Height ?? (typeof row._8 === "number" ? row._8 : undefined) ?? 1) * size);
    const posKey = `${Math.round(x)},${Math.round(y)}`;
    byPos.set(posKey, { name, x, y, w, h });
    usedNames.add(name);
  }

  const rawSlots = [...byPos.values()];
  const minX = Math.min(...rawSlots.map((s) => s.x));
  const minY = Math.min(...rawSlots.map((s) => s.y));
  const maxX = Math.max(...rawSlots.map((s) => s.x + s.w));
  const maxY = Math.max(...rawSlots.map((s) => s.y + s.h));
  const pad = 16;

  return {
    canvasW: Math.round(maxX - minX + pad * 2),
    canvasH: Math.round(maxY - minY + pad * 2),
    slots: rawSlots
      .map((s) => ({
        name: s.name,
        x: Math.round(s.x - minX + pad),
        y: Math.round(s.y - minY + pad),
        w: s.w,
        h: s.h,
      }))
      .sort((a, b) => a.y - b.y || a.x - b.x),
  };
}

async function generatePoe2(dir: string) {
  const { byMeta, byTailLower, tooltips } = await loadCatalog("poe2");
  const usedNames = new Set<string>();

  const socketRows = readRows(dir, "SocketableStashTabLayout.json");
  const socketPages = [
    { id: "runes", title: "Runes", group: 0 },
    { id: "kalguuran", title: "Kalguuran", group: 1 },
    { id: "soul_cores", title: "Soul Cores", group: 2 },
    { id: "idols", title: "Idols", group: 3 },
    { id: "ancient_augments", title: "Ancient Augments", group: 4 },
  ].map((p) => ({
    id: p.id,
    title: p.title,
    layout: "canvas",
    ...buildCanvas(socketRows, byMeta, byTailLower, usedNames, {
      filter: (r) => parseKeyIndex(r.SubGroup) === p.group,
    }),
  }));

  const schema = {
    schemaVersion: 4,
    game: "poe2",
    tabs: [
      {
        id: "currency",
        label: "Currency",
        shortLabel: "Currency",
        accent: "#c8a96e",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "CurrencyStashTabLayout.json"), byMeta, byTailLower, usedNames, {
          maxY: 740,
        }),
        sections: [],
      },
      {
        id: "essences",
        label: "Essences",
        shortLabel: "Essences",
        accent: "#6ec8e8",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "EssenceStashTabLayout.json"), byMeta, byTailLower, usedNames),
        sections: [],
      },
      {
        id: "socketables",
        label: "Socketables",
        shortLabel: "Socketables",
        accent: "#9b87f5",
        layout: "subpages",
        sections: socketPages,
      },
      {
        id: "breach",
        label: "Breach",
        shortLabel: "Breach",
        accent: "#c084fc",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "BreachStashTabLayout.json"), byMeta, byTailLower, usedNames),
        sections: [],
      },
      {
        id: "delirium",
        label: "Delirium",
        shortLabel: "Delirium",
        accent: "#94a3b8",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "DeliriumStashTabLayout.json"), byMeta, byTailLower, usedNames),
        sections: [],
      },
      {
        id: "ritual",
        label: "Ritual",
        shortLabel: "Ritual",
        accent: "#e05a6d",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "RitualStashTabLayout.json"), byMeta, byTailLower, usedNames),
        sections: [],
      },
      {
        id: "abyss",
        label: "Abyss",
        shortLabel: "Abyss",
        accent: "#4ade80",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "AbyssStashTabLayout.json"), byMeta, byTailLower, usedNames),
        sections: [],
      },
    ],
  };

  const outTooltips: Record<string, TooltipEntry> = {};
  for (const name of [...usedNames].sort((a, b) => a.localeCompare(b))) {
    if (tooltips[name]) outTooltips[name] = tooltips[name];
  }

  writeFileSync(join(PLUGIN_SRC, "stashSchema.json"), JSON.stringify(schema, null, 2) + "\n");
  writeFileSync(join(PLUGIN_SRC, "stashTooltips.json"), JSON.stringify(outTooltips, null, 2) + "\n");

  for (const t of schema.tabs) {
    if (t.layout === "canvas") console.log(`poe2/${t.id}: ${t.canvasW}x${t.canvasH}, ${t.slots.length} slots`);
    else for (const s of t.sections) console.log(`poe2/${t.id}/${s.id}: ${s.canvasW}x${s.canvasH}, ${s.slots.length} slots`);
  }
  console.log(`poe2 tooltips written: ${Object.keys(outTooltips).length}`);
}

async function generatePoe1(dir: string) {
  const { byMeta, byTailLower, tooltips } = await loadCatalog("poe1");
  const usedNames = new Set<string>();

  const currencyRows = readRows(dir, "CurrencyStashTabLayout.json");
  const currencyPages = [
    { id: "general", title: "General", group: 0 },
    { id: "atlas", title: "Atlas", group: 1 },
    { id: "league", title: "League", group: 2 },
  ].map((p) => {
    const c = buildCanvas(currencyRows, byMeta, byTailLower, usedNames, {
      filter: (r) => r.SlotGroup === p.group,
      defaultSize: 64,
      skipZero: true,
    });
    // Even out the left/right gaps around the 2-column middle block on General (69px each side)
    if (p.id === "general") {
      for (const s of c.slots) {
        if (s.x >= 300 && s.x <= 460) s.x -= 20;
      }
    }
    return {
      id: p.id,
      title: p.title,
      layout: "canvas",
      ...c,
    };
  });

  const fragRows = readRows(dir, "FragmentStashTabLayout.json");
  const fragPages = [
    { id: "general", title: "General", filter: (r: GgpkRow) => r.Tab === 0 && (r.Subtab ?? 0) === 0 },
    { id: "breach_legion", title: "Breach & Legion", filter: (r: GgpkRow) => r.Tab === 1 },
    { id: "scarabs", title: "Scarabs", filter: (r: GgpkRow) => r.Tab === 2 && r._12 !== true && r._15 !== true },
    { id: "eldritch", title: "Boss & Eldritch", filter: (r: GgpkRow) => r.Tab === 0 && r.Subtab === 1 },
    { id: "allflame", title: "Allflame", filter: (r: GgpkRow) => r.Tab === 4 },
    { id: "threads", title: "Threads", filter: (r: GgpkRow) => r.Tab === 5 },
  ]
    .map((p) => ({
      id: p.id,
      title: p.title,
      layout: "canvas",
      ...buildCanvas(fragRows, byMeta, byTailLower, usedNames, {
        filter: p.filter,
        defaultSize: 66,
        skipZero: true,
      }),
    }))
    .filter((p) => p.slots.length > 0);

  const schema = {
    schemaVersion: 4,
    game: "poe1",
    tabs: [
      {
        id: "currency",
        label: "Currency",
        shortLabel: "Currency",
        accent: "#c8a96e",
        layout: "subpages",
        sections: currencyPages,
      },
      {
        id: "essences",
        label: "Essences",
        shortLabel: "Essences",
        accent: "#6ec8e8",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "EssenceStashTabLayout.json"), byMeta, byTailLower, usedNames, {
          defaultSize: 64,
          skipZero: true,
        }),
        sections: [],
      },
      {
        id: "fragments",
        label: "Fragments",
        shortLabel: "Fragments",
        accent: "#9b87f5",
        layout: "subpages",
        sections: fragPages,
      },
      {
        id: "delve",
        label: "Delve",
        shortLabel: "Delve",
        accent: "#f59e0b",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "DelveStashTabLayout.json"), byMeta, byTailLower, usedNames, {
          defaultSize: 72,
          skipZero: true,
        }),
        sections: [],
      },
      {
        id: "blight",
        label: "Blight",
        shortLabel: "Blight",
        accent: "#eab308",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "BlightStashTabLayout.json"), byMeta, byTailLower, usedNames, {
          defaultSize: 60,
          skipZero: true,
        }),
        sections: [],
      },
      {
        id: "ultimatum",
        label: "Ultimatum",
        shortLabel: "Ultimatum",
        accent: "#e05a6d",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "MetamorphosisStashTabLayout.json"), byMeta, byTailLower, usedNames, {
          defaultSize: 72,
          skipZero: true,
        }),
        sections: [],
      },
      {
        id: "delirium",
        label: "Delirium",
        shortLabel: "Delirium",
        accent: "#94a3b8",
        layout: "canvas",
        ...buildCanvas(readRows(dir, "DeliriumStashTabLayout.json"), byMeta, byTailLower, usedNames, {
          filter: (r) => r._8 !== true,
          defaultSize: 72,
          skipZero: true,
        }),
        sections: [],
      },
    ],
  };

  const outTooltips: Record<string, TooltipEntry> = {};
  for (const name of [...usedNames].sort((a, b) => a.localeCompare(b))) {
    if (tooltips[name]) outTooltips[name] = tooltips[name];
  }

  writeFileSync(join(PLUGIN_SRC, "stashSchemaPoe1.json"), JSON.stringify(schema, null, 2) + "\n");
  writeFileSync(join(PLUGIN_SRC, "stashTooltipsPoe1.json"), JSON.stringify(outTooltips, null, 2) + "\n");

  for (const t of schema.tabs) {
    if (t.layout === "canvas") console.log(`poe1/${t.id}: ${t.canvasW}x${t.canvasH}, ${t.slots.length} slots`);
    else for (const s of t.sections) console.log(`poe1/${t.id}/${s.id}: ${s.canvasW}x${s.canvasH}, ${s.slots.length} slots`);
  }
  console.log(`poe1 tooltips written: ${Object.keys(outTooltips).length}`);
}

async function main() {
  const poe2Dir = argValue("--poe2");
  const poe1Dir = argValue("--poe1");
  if (!poe2Dir && !poe1Dir) {
    console.error(
      'Usage:\n  bun plugins/stash/scripts/data.ts --poe2 "<folder>"\n  bun plugins/stash/scripts/data.ts --poe1 "<folder>"',
    );
    process.exit(1);
  }
  if (poe2Dir) await generatePoe2(poe2Dir);
  if (poe1Dir) await generatePoe1(poe1Dir);
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
