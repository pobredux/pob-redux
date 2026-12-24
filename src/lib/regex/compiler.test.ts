import assert from "node:assert/strict";
import { describe, test } from "node:test";
import type { ItemRegexPool } from "$lib/engine.svelte";
import {
  POE_REGEX_LIMIT,
  compactAlternation,
  compileItemRegex,
  compileItemRegexGroups,
  decimalRangeRegex,
  explainItemRegexTest,
  integerRangeRegex,
  resolveItemClassName,
  testItemRegex,
  type RegexPickGroup,
} from "./index";

function makeBootsPool(): ItemRegexPool {
  return {
    game: "poe2",
    baseName: "Rough Greaves",
    baseId: "Rough Greaves",
    itemType: "Boots: Armour",
    itemClass: "Boots",
    itemLevel: 82,
    magicOnly: false,
    availableSources: [{ id: "CORRUPTED", label: "Corrupted" }],
    activeSources: [],
    implicits: [],
    equipped: null,
    families: [
      {
        id: "Prefix:IncreasedLife:887",
        affixType: "Prefix",
        source: "Explicit",
        group: "IncreasedLife",
        template: "+# to maximum Life",
        lines: ["+# to maximum Life"],
        tags: ["resource", "life"],
        tiers: [
          { modId: "IncreasedLife9", tier: 1, affix: "Athlete's", level: 60, lines: ["+(120-149) to maximum Life"] },
          { modId: "IncreasedLife8", tier: 2, affix: "Virile", level: 54, lines: ["+(100-119) to maximum Life"] },
          { modId: "IncreasedLife7", tier: 3, affix: "Rotund", level: 46, lines: ["+(85-99) to maximum Life"] },
          { modId: "IncreasedLife6", tier: 4, affix: "Robust", level: 38, lines: ["+(70-84) to maximum Life"] },
        ],
      },
      {
        id: "Prefix:MovementVelocity:900",
        affixType: "Prefix",
        source: "Explicit",
        group: "MovementVelocity",
        template: "#% increased Movement Speed",
        lines: ["#% increased Movement Speed"],
        tags: ["speed"],
        tiers: [
          { modId: "MovementVelocity6", tier: 1, affix: "Hellion's", level: 82, lines: ["35% increased Movement Speed"] },
          { modId: "MovementVelocity5", tier: 2, affix: "Cheetah's", level: 65, lines: ["30% increased Movement Speed"] },
          { modId: "MovementVelocity4", tier: 3, affix: "Gazelle's", level: 50, lines: ["25% increased Movement Speed"] },
          { modId: "MovementVelocity3", tier: 4, affix: "Stallion's", level: 30, lines: ["20% increased Movement Speed"] },
        ],
      },
      {
        id: "Prefix:LifeRegen:910",
        affixType: "Prefix",
        source: "Explicit",
        group: "LifeRegen",
        template: "Regenerate # Life per second",
        lines: ["Regenerate # Life per second"],
        tags: ["resource", "life"],
        tiers: [
          { modId: "LifeRegen3", tier: 1, affix: "of Trolls", level: 60, lines: ["Regenerate (25.1-35.5) Life per second"] },
          { modId: "LifeRegen2", tier: 2, affix: "of Newts", level: 30, lines: ["Regenerate (10.5-25) Life per second"] },
        ],
      },
      {
        id: "Suffix:FireResistance:1014",
        affixType: "Suffix",
        source: "Explicit",
        group: "FireResistance",
        template: "+#% to Fire Resistance",
        lines: ["+#% to Fire Resistance"],
        tags: ["elemental", "fire", "resistance"],
        tiers: [
          { modId: "FireResist8", tier: 1, affix: "of Tzteosh", level: 82, lines: ["+(41-45)% to Fire Resistance"] },
          { modId: "FireResist7", tier: 2, affix: "of Magma", level: 71, lines: ["+(36-40)% to Fire Resistance"] },
          { modId: "FireResist6", tier: 3, affix: "of the Volcano", level: 60, lines: ["+(31-35)% to Fire Resistance"] },
          { modId: "FireResist5", tier: 4, affix: "of the Furnace", level: 48, lines: ["+(26-30)% to Fire Resistance"] },
        ],
      },
      {
        id: "Suffix:ColdResistance:1020",
        affixType: "Suffix",
        source: "Explicit",
        group: "ColdResistance",
        template: "+#% to Cold Resistance",
        lines: ["+#% to Cold Resistance"],
        tags: ["elemental", "cold", "resistance"],
        tiers: [
          { modId: "ColdResist8", tier: 1, affix: "of Haast", level: 82, lines: ["+(41-45)% to Cold Resistance"] },
          { modId: "ColdResist7", tier: 2, affix: "of the Ice", level: 71, lines: ["+(36-40)% to Cold Resistance"] },
          { modId: "ColdResist6", tier: 3, affix: "of the Polar Bear", level: 60, lines: ["+(31-35)% to Cold Resistance"] },
        ],
      },
      {
        id: "Suffix:LightningResistance:1023",
        affixType: "Suffix",
        source: "Explicit",
        group: "LightningResistance",
        template: "+#% to Lightning Resistance",
        lines: ["+#% to Lightning Resistance"],
        tags: ["elemental", "lightning", "resistance"],
        tiers: [
          { modId: "LightningResist8", tier: 1, affix: "of Ephij", level: 82, lines: ["+(41-45)% to Lightning Resistance"] },
          { modId: "LightningResist7", tier: 2, affix: "of the Lightning", level: 71, lines: ["+(36-40)% to Lightning Resistance"] },
          { modId: "LightningResist6", tier: 3, affix: "of the Maelstrom", level: 60, lines: ["+(31-35)% to Lightning Resistance"] },
        ],
      },
      {
        id: "Suffix:Strength:992",
        affixType: "Suffix",
        source: "Explicit",
        group: "Strength",
        template: "+# to Strength",
        lines: ["+# to Strength"],
        tags: ["attribute"],
        tiers: [
          { modId: "Strength8", tier: 1, affix: "of the Titan", level: 74, lines: ["+(31-33) to Strength"] },
          { modId: "Strength7", tier: 2, affix: "of the Leviathan", level: 66, lines: ["+(28-30) to Strength"] },
          { modId: "Strength6", tier: 3, affix: "of the Goliath", level: 55, lines: ["+(25-27) to Strength"] },
        ],
      },
    ],
  };
}

function makeDaggerPool(): ItemRegexPool {
  return {
    game: "poe2",
    baseName: "Glass Shank",
    baseId: "Glass Shank",
    itemType: "Dagger",
    itemClass: "Dagger",
    itemLevel: 82,
    magicOnly: false,
    availableSources: [],
    activeSources: [],
    implicits: [],
    equipped: null,
    families: [
      {
        id: "Prefix:MeleeSkills:1200",
        affixType: "Prefix",
        source: "Explicit",
        group: "MeleeSkills",
        template: "+# to Level of all Melee Skills",
        lines: ["+# to Level of all Melee Skills"],
        tags: ["attack", "gem"],
        tiers: [
          { modId: "MeleeSkills3", tier: 1, affix: "Warlord's", level: 75, lines: ["+3 to Level of all Melee Skills"] },
          { modId: "MeleeSkills2", tier: 2, affix: "Champion's", level: 41, lines: ["+2 to Level of all Melee Skills"] },
          { modId: "MeleeSkills1", tier: 3, affix: "Veteran's", level: 5, lines: ["+1 to Level of all Melee Skills"] },
        ],
      },
      {
        id: "Prefix:LocalPhysicalDamagePercent:820",
        affixType: "Prefix",
        source: "Explicit",
        group: "LocalPhysicalDamagePercent",
        template: "#% increased Physical Damage",
        lines: ["#% increased Physical Damage"],
        tags: ["physical", "attack"],
        tiers: [
          { modId: "LocalPhys8", tier: 1, affix: "Tyrannical", level: 75, lines: ["(155-169)% increased Physical Damage"] },
          { modId: "LocalPhys7", tier: 2, affix: "Merciless", level: 65, lines: ["(135-154)% increased Physical Damage"] },
        ],
      },
      {
        id: "Suffix:IncreasedAttackSpeed:950",
        affixType: "Suffix",
        source: "Explicit",
        group: "IncreasedAttackSpeed",
        template: "#% increased Attack Speed",
        lines: ["#% increased Attack Speed"],
        tags: ["attack", "speed"],
        tiers: [
          { modId: "AttackSpeed4", tier: 1, affix: "of Grandmastery", level: 77, lines: ["(17-19)% increased Attack Speed"] },
          { modId: "AttackSpeed3", tier: 2, affix: "of Mastery", level: 60, lines: ["(14-16)% increased Attack Speed"] },
          { modId: "AttackSpeed2", tier: 3, affix: "of Ease", level: 22, lines: ["(11-13)% increased Attack Speed"] },
        ],
      },
      {
        id: "Suffix:Strength:992",
        affixType: "Suffix",
        source: "Explicit",
        group: "Strength",
        template: "+# to Strength",
        lines: ["+# to Strength"],
        tags: ["attribute"],
        tiers: [
          { modId: "Strength8", tier: 1, affix: "of the Titan", level: 74, lines: ["+(31-33) to Strength"] },
          { modId: "Strength7", tier: 2, affix: "of the Leviathan", level: 66, lines: ["+(28-30) to Strength"] },
        ],
      },
    ],
  };
}

const NO_FILTERS = {
  rareMatchMode: "all",
  magicRequireBoth: false,
  magicMatchOpenAffix: false,
  includeBaseName: false,
  includeItemClass: false,
  rarityFilter: "none",
} as const;

describe("integerRangeRegex", () => {
  const cases: [number, number][] = [
    [0, 9],
    [5, 8],
    [5, 6],
    [7, 15],
    [31, 45],
    [70, 129],
    [82, 100],
    [100, 149],
    [15, 250],
  ];

  for (const [lo, hi] of cases) {
    test(`matches exact range [${lo}, ${hi}]`, () => {
      const expr = integerRangeRegex(lo, hi);
      const re = new RegExp(`^(${expr})$`);
      for (let n = 0; n <= 300; n++) {
        assert.equal(re.test(String(n)), n >= lo && n <= hi);
      }
    });
  }
});

describe("decimalRangeRegex", () => {
  test("matches fractional values inside bounds", () => {
    const expr = decimalRangeRegex(0.2, 0.25);
    const re = new RegExp(`^(${expr})$`);
    assert.equal(re.test("0.20"), true);
    assert.equal(re.test("0.25"), true);
    assert.equal(re.test("0.15"), false);
    assert.equal(re.test("0.30"), false);
  });
});

describe("compactAlternation", () => {
  test("factors shared prefixes without breaking character classes", () => {
    const factored = compactAlternation(["of the titan", "of the leviathan", "of the goliath"]);
    assert.equal(factored, "of the (titan|leviathan|goliath)");

    const numeric = compactAlternation([
      "\\+(3[6-9]|4[0-5])\\(.*fire",
      "\\+(3[6-9]|4[0-5])\\(.*cold",
    ]);
    assert.equal(numeric, "\\+(3[6-9]|4[0-5])\\(.*(fire|cold)");
  });
});

describe("compileItemRegex - Rare mode", () => {
  const pool = makeBootsPool();

  test("compiles AND + minTier + exclusion cleanly with zero collisions", () => {
    const res = compileItemRegex({
      pool,
      mode: "rare",
      rarePicks: [
        { familyId: "Prefix:IncreasedLife:887", action: "include", minTier: 2 },
        { familyId: "Suffix:FireResistance:1014", action: "include", minTier: 2 },
        { familyId: "Prefix:LifeRegen:910", action: "exclude" },
      ],
      rareMatchMode: "all",
      magicPicks: [],
      magicRequireBoth: false,
      magicMatchOpenAffix: false,
      minIlvl: 82,
      includeBaseName: false,
      includeItemClass: true,
      rarityFilter: "rare",
    });

    assert.equal(res.exceeded, false);
    assert.ok(res.length < POE_REGEX_LIMIT);
    assert.equal(res.fragments.every((f) => f.collisions === 0), true);

    const goodBoots = [
      "Item Class: Boots",
      "Rarity: Rare",
      "Viper Pace",
      "Rough Greaves",
      "Item Level: 84",
      "+108(100-119) to maximum Life",
      "+38(36-40)% to Fire Resistance",
    ].join("\n");
    assert.equal(testItemRegex(res.query, goodBoots), true);

    const lowLifeBoots = goodBoots.replace("+108(100-119)", "+95(85-99)");
    assert.equal(testItemRegex(res.query, lowLifeBoots), false);

    const trickyBracketBoots = goodBoots.replace("+108(100-119)", "+95(90-115)");
    assert.equal(testItemRegex(res.query, trickyBracketBoots), false);

    const regenBoots = `${goodBoots}\nRegenerate 28.5(25.1-35.5) Life per second`;
    assert.equal(testItemRegex(res.query, regenBoots), false);

    const lowIlvlBoots = goodBoots.replace("Item Level: 84", "Item Level: 75");
    assert.equal(testItemRegex(res.query, lowIlvlBoots), false);
  });

  test("handles fixed-value tiers (e.g. Movement Speed) cleanly", () => {
    const res = compileItemRegex({
      pool,
      mode: "rare",
      rarePicks: [{ familyId: "Prefix:MovementVelocity:900", action: "include", minTier: 2 }],
      rareMatchMode: "all",
      magicPicks: [],
      magicRequireBoth: false,
      magicMatchOpenAffix: false,
      includeBaseName: false,
      includeItemClass: false,
      rarityFilter: "none",
    });

    assert.equal(testItemRegex(res.query, "35% increased Movement Speed"), true);
    assert.equal(testItemRegex(res.query, "30% increased Movement Speed"), true);
    assert.equal(testItemRegex(res.query, "25% increased Movement Speed"), false);
  });

  test("compacts Prefix + Suffix mode with factored resistances", () => {
    const res = compileItemRegex({
      pool,
      mode: "rare",
      rarePicks: [
        { familyId: "Prefix:IncreasedLife:887", action: "include" },
        { familyId: "Suffix:FireResistance:1014", action: "include", minTier: 2 },
        { familyId: "Suffix:ColdResistance:1020", action: "include", minTier: 2 },
        { familyId: "Suffix:LightningResistance:1023", action: "include", minTier: 2 },
      ],
      rareMatchMode: "prefix_and_suffix",
      magicPicks: [],
      magicRequireBoth: false,
      magicMatchOpenAffix: false,
      includeBaseName: false,
      includeItemClass: false,
      rarityFilter: "none",
    });

    const hasFire = "+105(100-119) to maximum Life\n+42(41-45)% to Fire Resistance";
    const hasCold = "+80(70-84) to maximum Life\n+37(36-40)% to Cold Resistance";
    const missingLife = "+42(41-45)% to Fire Resistance";
    const lowRes = "+105(100-119) to maximum Life\n+32(31-35)% to Cold Resistance";

    assert.equal(testItemRegex(res.query, hasFire), true);
    assert.equal(testItemRegex(res.query, hasCold), true);
    assert.equal(testItemRegex(res.query, missingLife), false);
    assert.equal(testItemRegex(res.query, lowRes), false);
  });
});

describe("compileItemRegex - Magic mode", () => {
  const pool = makeBootsPool();

  test("matches prefix/suffix affix names and open affixes", () => {
    const res = compileItemRegex({
      pool,
      mode: "magic",
      rarePicks: [],
      rareMatchMode: "all",
      magicPicks: [
        { familyId: "Prefix:IncreasedLife:887", tierModIds: ["IncreasedLife9", "IncreasedLife8"] },
        { familyId: "Suffix:Strength:992", tierModIds: ["Strength8", "Strength7"] },
      ],
      magicRequireBoth: false,
      magicMatchOpenAffix: false,
      includeBaseName: false,
      includeItemClass: false,
      rarityFilter: "none",
    });

    assert.equal(testItemRegex(res.query, "Athlete's Rough Greaves"), true);
    assert.equal(testItemRegex(res.query, "Rough Greaves of the Titan"), true);
    assert.equal(testItemRegex(res.query, "Rotund Rough Greaves of the Goliath"), false);

    const bothWithOpen = compileItemRegex({
      pool,
      mode: "magic",
      rarePicks: [],
      rareMatchMode: "all",
      magicPicks: [
        { familyId: "Prefix:IncreasedLife:887", tierModIds: ["IncreasedLife9"] },
        { familyId: "Suffix:Strength:992", tierModIds: ["Strength8"] },
      ],
      magicRequireBoth: true,
      magicMatchOpenAffix: true,
      includeBaseName: false,
      includeItemClass: false,
      rarityFilter: "none",
    });

    assert.equal(testItemRegex(bothWithOpen.query, "Athlete's Rough Greaves of the Titan"), true);
    assert.equal(testItemRegex(bothWithOpen.query, "Athlete's Rough Greaves"), true);
    assert.equal(testItemRegex(bothWithOpen.query, "Rough Greaves of the Titan"), true);
    assert.equal(testItemRegex(bothWithOpen.query, "Athlete's Rough Greaves of the Bear"), false);
  });
});

describe("compileItemRegexGroups - several item types", () => {
  const boots = makeBootsPool();
  const dagger = makeDaggerPool();

  test("ORs picks from every type and keeps each fragment off the other types' lines", () => {
    const daggerGroup: RegexPickGroup = { key: "Dagger", pool: dagger, rarePicks: [{ familyId: "Prefix:MeleeSkills:1200", action: "include", minTier: 2 }], magicPicks: [] };
    const bootsGroup: RegexPickGroup = { key: "Boots", pool: boots, rarePicks: [{ familyId: "Prefix:MovementVelocity:900", action: "include", minTier: 2 }], magicPicks: [] };
    const settings = { ...NO_FILTERS, mode: "rare", includeItemClass: true, includeBaseName: true } as const;
    const res = compileItemRegexGroups({ ...settings, groups: [daggerGroup, bootsGroup] });
    const flipped = compileItemRegexGroups({ ...settings, groups: [bootsGroup, daggerGroup] });

    assert.equal(flipped.query, res.query);
    assert.deepEqual(
      res.fragments.map((f) => f.group),
      ["Boots", "Dagger"],
    );
    assert.equal(res.query.includes("item class"), false);
    assert.equal(res.query.includes("glass shank"), false);
    assert.equal(res.fragments.every((f) => f.collisions === 0), true);

    assert.equal(testItemRegex(res.query, "Rarity: Rare\nGlass Shank\n+2 to Level of all Melee Skills"), true);
    assert.equal(testItemRegex(res.query, "Rarity: Rare\nRough Greaves\n30% increased Movement Speed"), true);
    assert.equal(testItemRegex(res.query, "Rarity: Rare\nRough Greaves\n25% increased Movement Speed"), false);
    assert.equal(testItemRegex(res.query, "Rarity: Rare\nGlass Shank\n+1 to Level of all Melee Skills"), false);
    assert.equal(
      testItemRegex(res.query, "Rarity: Rare\nGlass Shank\n18(17-19)% increased Attack Speed\n160(155-169)% increased Physical Damage"),
      false,
    );
  });

  test("a fragment that is safe on one type is widened when another type is added", () => {
    const pick = { familyId: "Prefix:MovementVelocity:900", action: "include" } as const;
    const alone = compileItemRegexGroups({ ...NO_FILTERS, mode: "rare", groups: [{ key: "Boots", pool: boots, rarePicks: [pick], magicPicks: [] }] });
    const daggerLine = "14(14-16)% increased Attack Speed";
    assert.equal(testItemRegex(alone.query, daggerLine), true);

    const mixed = compileItemRegexGroups({
      ...NO_FILTERS,
      mode: "rare",
      groups: [
        { key: "Boots", pool: boots, rarePicks: [pick], magicPicks: [] },
        { key: "Dagger", pool: dagger, rarePicks: [{ familyId: "Suffix:Strength:992", action: "include" }], magicPicks: [] },
      ],
    });
    assert.equal(testItemRegex(mixed.query, daggerLine), false);
    assert.equal(testItemRegex(mixed.query, "20% increased Movement Speed"), true);
    assert.equal(testItemRegex(mixed.query, "+29(28-30) to Strength"), true);
  });

  test("one type with picks keeps its match mode and filters, even when it is not the open type", () => {
    const res = compileItemRegexGroups({
      ...NO_FILTERS,
      mode: "rare",
      includeItemClass: true,
      groups: [
        { key: "Dagger", pool: dagger, rarePicks: [], magicPicks: [] },
        {
          key: "Boots",
          pool: boots,
          rarePicks: [
            { familyId: "Prefix:IncreasedLife:887", action: "include" },
            { familyId: "Suffix:FireResistance:1014", action: "include" },
          ],
          magicPicks: [],
        },
      ],
    });
    assert.ok(res.query.startsWith('"item class: boots"'));
    assert.equal(testItemRegex(res.query, "Item Class: Boots\n+80(70-84) to maximum Life"), false);
    assert.equal(testItemRegex(res.query, "Item Class: Boots\n+80(70-84) to maximum Life\n+42(41-45)% to Fire Resistance"), true);
  });

  test("magic mode joins every type's affix names into one term", () => {
    const res = compileItemRegexGroups({
      ...NO_FILTERS,
      mode: "magic",
      magicRequireBoth: true,
      magicMatchOpenAffix: true,
      groups: [
        { key: "Boots", pool: boots, rarePicks: [], magicPicks: [{ familyId: "Prefix:MovementVelocity:900", tierModIds: ["MovementVelocity6"] }] },
        { key: "Dagger", pool: dagger, rarePicks: [], magicPicks: [{ familyId: "Suffix:IncreasedAttackSpeed:950", tierModIds: ["AttackSpeed4"] }] },
      ],
    });
    assert.equal(res.query.includes("rough greaves"), false);
    assert.equal(testItemRegex(res.query, "Hellion's Rough Greaves"), true);
    assert.equal(testItemRegex(res.query, "Glass Shank of Grandmastery"), true);
    assert.equal(testItemRegex(res.query, "Glass Shank of Mastery"), false);
  });
});

describe("resolveItemClassName", () => {
  test("maps PoB base types to in-game Item Class names", () => {
    const pool = makeBootsPool();
    assert.equal(resolveItemClassName(pool), "Boots");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "One Handed Axe" }), "One Hand Axes");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Focus" }), "Foci");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Flask", itemType: "Life Flask" }), "Life Flasks");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Trap", baseName: "Dart Trap" }), "Traps");
  });

  test("names each PoE2 shield type and PoE1's single shield class", () => {
    const pool = makeBootsPool();
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Buckler" }), "Bucklers");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Tower Shield" }), "Tower Shields");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Crest Shield" }), "Crest Shields");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Targe" }), "Targes");
    assert.equal(resolveItemClassName({ ...pool, itemClass: "Quarterstaff" }), "Quarterstaves");
    assert.equal(resolveItemClassName({ ...pool, game: "poe1", itemClass: "Shield", baseName: "Pine Buckler" }), "Shields");
  });
});

describe("explainItemRegexTest", () => {
  const pool = makeBootsPool();

  test("simulates advanced roll brackets for plain Ctrl+C and PoB raw text", () => {
    const res = compileItemRegex({
      pool,
      mode: "rare",
      rarePicks: [
        { familyId: "Prefix:IncreasedLife:887", action: "include", minTier: 2 },
        { familyId: "Suffix:FireResistance:1014", action: "include", minTier: 2 },
        { familyId: "Prefix:LifeRegen:910", action: "exclude" },
      ],
      rareMatchMode: "all",
      magicPicks: [],
      magicRequireBoth: false,
      magicMatchOpenAffix: false,
      includeBaseName: false,
      includeItemClass: false,
      rarityFilter: "none",
    });

    const plainCopy = [
      "Rarity: Rare",
      "Viper Pace",
      "Rough Greaves",
      "{tags:resource,life}{range:0.5}+108 to maximum Life",
      "+38% to Fire Resistance",
    ].join("\n");

    const passReport = explainItemRegexTest(res.query, plainCopy, pool);
    assert.equal(passReport.matched, true);
    assert.equal(passReport.augmentedCount, 2);
    assert.equal(passReport.blocks.every((b) => b.passed), true);
    assert.ok(passReport.lines[3].matchedBy.length > 0);
    assert.ok(passReport.lines[4].matchedBy.length > 0);

    const lowRoll = plainCopy.replace("+108 to maximum Life", "+88 to maximum Life");
    const failReport = explainItemRegexTest(res.query, lowRoll, pool);
    assert.equal(failReport.matched, false);
    assert.equal(failReport.blocks[0].passed, false);
    assert.equal(failReport.blocks[1].passed, true);

    const withExcluded = `${plainCopy}\nRegenerate 28.5 Life per second`;
    const exclReport = explainItemRegexTest(res.query, withExcluded, pool);
    assert.equal(exclReport.matched, false);
    assert.equal(exclReport.blocks[2].excluded, true);
    assert.equal(exclReport.blocks[2].passed, false);
    assert.ok(exclReport.lines[5].excludedBy.includes(2));
  });
});
