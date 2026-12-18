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
  changedTierKeys, conditionText, conditionsText, filterSections, previewStyle, previewText, rulePreview, searchTiers, tagLabel,
  tierFamilies, tierRowLabel,
} = await import("./loot-filter");

function tier(overrides: Partial<Tier> = {}): Tier {
  return {
    section: "currency", type: "currency", tier: "s", label: "S", shown: true,
    look: {}, item_count: 1, base_types: ["Mirror of Kalandra"], conditions: [], ...overrides,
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
  test("uses the backend section id and a fixed order", () => {
    overwriteGetLocale(() => "en");
    const tiers = [
      tier({ section: "league", type: "xenotiering" }),
      tier({ type: "currency->omen" }),
      tier(),
      tier({ section: "league", type: "artifact" }),
      tier({ section: "socketables", type: "sockets->general" }),
    ];
    const sections = filterSections(tiers);
    assert.deepEqual(sections.map((section) => section.id), [
      "currency", "uniques", "waystones", "fragments", "gems", "socketables", "jewels", "flasks", "gold", "league", "campaign", "endgame", "hiding",
    ]);
    assert.equal(sections[0].merged, true);
    assert.equal(sections[5].merged, false);
    assert.equal(sections[9].tiers.length, 2);
    assert.equal(sections.at(-1)?.label, "Hiding rules");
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

  test("names gear tiers plainly and lists the best first", () => {
    overwriteGetLocale(() => "en");
    const gear = (type: string, ...tiers: string[]) => tierFamilies(tiers.map((id) => tier({ section: "endgame", type, tier: id })))[0];
    const rares = gear("rr", "t2_other", "t1_other", "t2_top", "t1_top");
    assert.equal(rares.label, "Rare gear");
    assert.deepEqual(rares.tiers.map((member) => tierRowLabel(member, false)), ["Tier 1, top", "Tier 1, low", "Tier 2, top", "Tier 2, low"]);
    const bases = gear("endgame->jewellery", "jt1", "jt2", "jt1ideallevel");
    assert.equal(bases.label, "Jewellery");
    assert.deepEqual(bases.tiers.map((member) => member.tier), ["jt1ideallevel", "jt1", "jt2"]);
    assert.deepEqual(gear("ut->rare", "gear4a", "j5a", "gear5b", "gear5a").tiers.map((member) => member.tier), ["gear5a", "gear4a", "gear5b", "j5a"]);
    assert.equal(tierRowLabel(tier({ type: "hidelayer", tier: "final" }), true), "Hidden gear · All other gear");
    const stack = { key: "StackSize", op: ">=", values: ["5000"] };
    assert.equal(tierRowLabel(tier({ type: "gold", tier: "stack3", conditions: [stack] }), false), "Stack size 5000+");
    assert.equal(tierRowLabel(tier({ type: "uniques", tier: "t3boss", base_types: ["Ring"] }), false), "Ring");
  });

  test("finds tiers by their plain name", () => {
    overwriteGetLocale(() => "en");
    const omens = tier({ type: "currency->omen" });
    assert.deepEqual(searchTiers([tier(), omens], " OMen "), [omens]);
    assert.deepEqual(searchTiers([omens], "unknown"), []);
    assert.deepEqual(searchTiers([omens], "   "), []);
  });

  test("writes filter conditions in plain words", () => {
    overwriteGetLocale(() => "en");
    const condition = (key: string, op: string, ...values: string[]) => ({ key, op, values });
    assert.equal(conditionsText([condition("ItemLevel", ">=", "82"), condition("AreaLevel", "<", "65")]), "item level 82+, area level up to 64");
    assert.equal(conditionsText([condition("ItemLevel", ">=", "75"), condition("ItemLevel", "<=", "81")]), "item level 75 to 81");
    assert.equal(conditionText(condition("HasExplicitMod", "", ">=7", "a", "o")), "with many modifiers");
    assert.equal(conditionText(condition("Rarity", "<=", "Rare")), "Normal, Magic or Rare");
    assert.equal(conditionText(condition("Rarity", "", "Magic", "Rare")), "Magic or Rare");
    assert.equal(conditionText(condition("Corrupted", "", "False")), "not corrupted");
    assert.equal(conditionText(condition("Class", "==", "A", "B", "C", "D", "E")), "A, B, C and 2 more");
    assert.equal(conditionText(condition("TwiceCorrupted", "", "True")), "twice corrupted");
    assert.equal(conditionText(condition("BaseArmour", ">", "0")), "has armour");
    assert.equal(conditionsText([condition("BaseEvasion", "", "0"), condition("BaseArmour", ">", "0")]), "has armour");
    assert.equal(conditionText(condition("HasExplicitMod", "", ">=1", "Hellion's")), "with Hellion's");
    assert.equal(conditionText(condition("NewThing", ">=", "3")), "new thing >= 3");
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
