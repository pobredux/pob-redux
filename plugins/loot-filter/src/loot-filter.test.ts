import assert from "node:assert/strict";
import { describe, test } from "node:test";
import en from "../messages/en.json";
import tr from "../messages/tr.json";
import type { FilterState, Tier } from "./loot-filter";

let locale: "en" | "tr" = "en";
const messages = { en, tr };
const overwriteGetLocale = (get: () => "en" | "tr") => locale = get();

// These helpers need messages, while the rest of the plugin API needs the app's Svelte runtime.
declare const Bun: { jest(path: string): { mock: { module(name: string, factory: () => unknown): void } } };
Bun.jest(import.meta.filename).mock.module("$lib/plugin-api", () => ({
  definePlugin: (def: unknown) => def,
  m: Object.fromEntries(Object.keys(en).filter((key) => key !== "$schema").map((key) => [key, (args: Record<string, string> = {}) => {
    const raw: unknown = messages[locale][key as keyof typeof en];
    const text = typeof raw === "string" ? raw : (raw as { match: Record<string, string> }[])[0].match[args.count === "1" ? "countPlural=one" : "countPlural=*"];
    return text.replace(/\{(\w+)\}/g, (_: string, name: string) => args[name]);
  }])),
}));

const {
  changedTierKeys, filterSections, previewStyle, previewText, rulePreview, searchTiers, tagLabel,
  tierFamilies, tierRowLabel,
} = await import("./loot-filter");

function tier(overrides: Partial<Tier> = {}): Tier {
  return {
    section: "currency", type: "currency", tier: "s", label: "S", shown: true,
    look: {}, item_count: 1, base_types: ["Mirror of Kalandra"], ...overrides,
  };
}

describe("loot filter previews", () => {
  test("scales game font sizes and preserves RGBA colours", () => {
    const style = previewStyle({ font_size: 45, text: [1, 2, 3, 255], border: [4, 5, 6, 0], background: [7, 8, 9, 255] });
    assert.ok(style.includes("font-size:20px"));
    assert.ok(style.includes("padding:2px 8px"));
    assert.ok(style.includes("color:rgba(1,2,3,1)"));
    assert.ok(style.includes("border:1px solid rgba(4,5,6,0)"));
    assert.ok(style.includes("background:rgba(7,8,9,1)"));
    assert.ok(previewStyle({ font_size: 18 }).includes("font-size:12px"));
    assert.ok(previewStyle({ font_size: 100 }).includes("font-size:20px"));
  });

  test("shows an actual item and falls back to the translated tier", () => {
    overwriteGetLocale(() => "en");
    assert.equal(previewText(tier()), "Mirror of Kalandra");
    assert.equal(previewText(tier({ tier: "t3", base_types: [] })), "Tier 3");
  });
});

describe("loot filter sections and names", () => {
  test("uses the backend section id, fixed order and a single advanced section", () => {
    overwriteGetLocale(() => "en");
    const tiers = [
      tier({ section: "other", type: "xenotiering" }),
      tier({ type: "currency->omen" }),
      tier(),
      tier({ section: "other", type: "artifact" }),
      tier({ section: "socketables", type: "sockets->general" }),
    ];
    const sections = filterSections(tiers);
    assert.deepEqual(sections.map((section) => section.id), [
      "currency", "uniques", "waystones", "fragments", "gems", "socketables", "jewels", "flasks", "gold", "campaign", "other",
    ]);
    assert.equal(sections[0].merged, true);
    assert.equal(sections[5].merged, false);
    assert.equal(sections.at(-1)?.label, "Other (advanced)");
    assert.equal(sections.at(-1)?.tiers.length, 2);
    assert.equal(sections.reduce((sum, section) => sum + section.tiers.length, 0), tiers.length);
    assert.equal(tierRowLabel(tiers[1], true), "Omens · S");
    assert.equal(tierRowLabel(tiers[1], false), "S");
  });

  test("translates common families, tier numbers and default hiding in both locales", () => {
    for (const [locale, tierName, hidden, rest, lineage, runes] of [
      ["en", "Tier 17", "Hidden by default", "The rest", "Lineage gems", "Runes & soul cores"],
      ["tr", "Kademe 17", "Varsayılan olarak gizli", "Kalanlar", "Soy Taşları", "Rünler ve ruh çekirdekleri"],
    ] as const) {
      overwriteGetLocale(() => locale);
      assert.equal(tagLabel("t17"), tierName);
      assert.equal(tagLabel("waystone_t17"), tierName);
      assert.equal(tagLabel("exhide"), hidden);
      assert.equal(tagLabel("hideable"), hidden);
      assert.equal(tagLabel("restex"), rest);
      assert.equal(tagLabel("rest"), rest);
      assert.equal(tagLabel("lineage"), lineage);
      assert.equal(filterSections([])[5].label, runes);
      assert.equal(tagLabel("generic"), "");
      assert.equal(tagLabel("general"), "");
      assert.equal(tagLabel("s"), "S");
      assert.equal(tagLabel("future_tier"), "Future tier");
    }
    overwriteGetLocale(() => "en");
  });
});

describe("loot filter navigation", () => {
  test("orders valuable tiers first and keeps sub-families together", () => {
    const families = tierFamilies([
      tier({ type: "currency->omen", tier: "restex" }),
      tier({ tier: "exhide" }), tier({ tier: "c" }), tier({ tier: "s" }),
      tier({ type: "currency->omen", tier: "t12" }), tier({ type: "currency->omen", tier: "t2" }),
    ]);
    assert.deepEqual(families.map((family) => family.type), ["currency", "currency->omen"]);
    assert.deepEqual(families[0].tiers.map((member) => member.tier), ["s", "c", "exhide"]);
    assert.deepEqual(families[1].tiers.map((member) => member.tier), ["t2", "t12", "restex"]);
    const maps = tierFamilies([tier({ tier: "waystone_t1" }), tier({ tier: "waystone_t17" })]);
    assert.equal(maps[0].tiers[0].tier, "waystone_t17");
  });

  test("finds an item beyond the assistant's five examples and retains its jump target", () => {
    overwriteGetLocale(() => "en");
    const target = tier({ base_types: ["A", "B", "C", "D", "E", "Exalted Orb"], item_count: 6 });
    const results = searchTiers([target], " exALted ");
    assert.equal(results[0].item, "Exalted Orb");
    assert.equal(results[0].tier, target);
    assert.deepEqual(searchTiers([target], "unknown"), []);
    assert.deepEqual(searchTiers([target], "   "), []);
  });

  test("tracks explicit edits and build-fit changes while ignoring reset properties", () => {
    const original = tier({ look: { font_size: 32 } });
    const data = {
      previews: [original], groups: [{ ...original, look: { font_size: 36 } }],
      settings: { tiers: {} },
    } as FilterState;
    assert.deepEqual([...changedTierKeys(data)], ["currency|s"]);
    data.groups = [original];
    data.settings.tiers = { "currency|s": { text: null } };
    assert.equal(changedTierKeys(data).size, 0);
    data.settings.tiers["currency|s"].show = true;
    assert.equal(changedTierKeys(data).size, 1);
  });

  test("previews highlight defaults, explicit effects and larger inspector labels", () => {
    const look = rulePreview({
      name: "Test", action: "highlight", base_types: [], classes: [], rarity: null,
      min_item_level: null, look: { font_size: null, beam: "none" },
    });
    assert.equal(look.font_size, 45);
    assert.equal(look.beam, "none");
    assert.deepEqual(look.icon, { size: 0, colour: "White", shape: "Star" });
    assert.ok(previewStyle(look, true).includes("font-size:30px"));
  });
});

test("the plugin registers a PoE2 view that opens without a build", async () => {
  const plugin = (await import("./index")).default;
  assert.equal(plugin.id, "loot-filter");
  assert.ok(plugin.author);
  assert.deepEqual(plugin.games, ["poe2"]);
  assert.equal(plugin.views?.length, 1);
  const view = plugin.views![0];
  assert.equal(view.id, "loot-filter");
  assert.equal(view.needsBuild, false);
  for (const [language, label] of [["en", "Loot filter"], ["tr", "Ganimet filtresi"]] as const) {
    overwriteGetLocale(() => language);
    assert.equal(plugin.name(), label);
    assert.equal(view.label(), label);
  }
});
