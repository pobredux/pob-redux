import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { zstdDecompressSync } from "node:zlib";
import type { TooltipLine } from "$lib/engine.svelte";
import { CompiledGameLocale, matchesBilingual, mergeGameLocaleOverride, type GameLocalePack } from "./game-locale";

const packPath = (game: "poe1" | "poe2", locale: string) => `target/locales/${game}/${locale}.json.zst`;
const hasPacks = (game: "poe1" | "poe2", locales: string[]) => locales.every((l) => existsSync(packPath(game, l)));

function loadPack(game: "poe1" | "poe2", locale: string): CompiledGameLocale {
  const bytes = readFileSync(packPath(game, locale));
  const pack = JSON.parse(zstdDecompressSync(bytes).toString("utf8")) as GameLocalePack;
  return new CompiledGameLocale(pack);
}

function line(text: string, size = 16, opts: Partial<TooltipLine> = {}): TooltipLine {
  return { text, size, center: false, sep: false, font: null, ...opts };
}

describe("CompiledGameLocale (offline)", () => {
  test("bilingual search matches both English and localized names", () => {
    assert.equal(matchesBilingual("Headhunter", "Kopfjäger", "kopf"), true);
    assert.equal(matchesBilingual("Headhunter", "Kopfjäger", "head"), true);
    assert.equal(matchesBilingual("Headhunter", "Kopfjäger", "mageblood"), false);
  });

  test("builds standalone locale pack from plain-JSON overrides", () => {
    const standalone = mergeGameLocaleOverride(
      null,
      { classes: { Witch: "Cadı" }, statTemplates: { "+{0} to maximum Life": "+{0} maksimum Can" } },
      "poe2",
      "tr",
    );
    assert.ok(standalone);
    const tr = new CompiledGameLocale(standalone);
    assert.equal(tr.className("Witch"), "Cadı");
    assert.equal(tr.statLine("+50 to maximum Life"), "+50 maksimum Can");
  });

  test("reads a stat that shares its translation with a longer line as the plain stat", () => {
    const pack = mergeGameLocaleOverride(
      null,
      {
        statTemplates: {
          "Grants {0}% increased Attack Speed": "공격 속도 {0}% 증가",
          "{0}% increased Attack Speed": "공격 속도 {0}% 증가",
        },
      },
      "poe2",
      "ko",
    );
    assert.ok(pack);
    const english = new CompiledGameLocale(pack).translateClipboardToEnglish("--------\n공격 속도 6(5-7)% 증가");
    assert.equal(english, "--------\n6(5-7)% increased Attack Speed");
  });

  test("reads a changed fixed value that shows its base value in brackets", () => {
    const pack = mergeGameLocaleOverride(
      null,
      {
        statTemplates: {
          "{0}% reduced Life Recovery rate": "{0}% снижение скорости восстановления здоровья",
          "{0}% to Fire Resistance": "{0}% к сопротивлению огню",
        },
      },
      "poe2",
      "ru",
    );
    assert.ok(pack);
    const english = new CompiledGameLocale(pack).translateClipboardToEnglish(
      "--------\n33(30)% снижение скорости восстановления здоровья\n-12.5(-10)% к сопротивлению огню",
    );
    assert.equal(english, "--------\n33(30)% reduced Life Recovery rate\n-12.5(-10)% to Fire Resistance");
  });

  test("reads quality that applies to one kind of modifier, including long labels", () => {
    const pack = mergeGameLocaleOverride(
      null,
      {
        clientLabels: {
          Quality: "Качество",
          "Quality (Fire Modifiers)": "Качество (свойства урона от огня)",
          "Quality (Physical and Chaos Damage Modifiers)": "Качество (свойства физического урона и урона хаосом)",
        },
      },
      "poe2",
      "ru",
    );
    assert.ok(pack);
    const english = new CompiledGameLocale(pack).translateClipboardToEnglish(
      [
        "--------",
        "Качество: +20% (augmented)",
        "Качество (свойства урона от огня): +10% (augmented)",
        "Качество (свойства физического урона и урона хаосом): +12% (augmented)",
      ].join("\n"),
    );
    assert.deepEqual(english.split("\n"), [
      "--------",
      "Quality: +20% (augmented)",
      "Quality (Fire Modifiers): +10% (augmented)",
      "Quality (Physical and Chaos Damage Modifiers): +12% (augmented)",
    ]);
  });

  test("converts a Russian advanced copy with rolls, modifier headers and requirements", () => {
    const pack = mergeGameLocaleOverride(
      null,
      {
        itemClasses: { Quarterstaves: "Боевые посохи" },
        bases: { "Long Quarterstaff": "Длинный боевой посох" },
        gemTags: { Attack: "Атака", Physical: "Физический", Fire: "Огонь" },
        clientLabels: {
          "Item Class": "Класс предмета",
          Rarity: "Редкость",
          Rare: "Редкий",
          "Item Level": "Уровень предмета",
          "Requires:": "Требуется:",
          Level: "Уровень",
          Dex: "Ловк",
          Damage: "Урон",
          "Implicit Modifier": "Собственное свойство",
        },
        statTemplates: {
          'Prefix Modifier "{0}"': 'Префикс "{0}"',
          'Suffix Modifier "{0}"': 'Суффикс "{0}"',
          "(Tier: {0})": "(Уровень: {0})",
          "{0}% increased Physical Damage": "{0}% увеличение физического урона",
          "Adds {0} to {1} Fire Damage": "Добавляет от {0} до {1} урона от огня",
          "{0}% increased Attack Speed": "{0}% повышение скорости атаки",
          "{0}% increased Melee Strike Range with this weapon": "{0}% увеличение дальности ударов этим оружием в ближнем бою",
          "{0}% to Fire Resistance": "{0}% к сопротивлению огню",
        },
      },
      "poe2",
      "ru",
    );
    assert.ok(pack);
    const english = new CompiledGameLocale(pack).translateClipboardToEnglish(
      [
        "Класс предмета: Боевые посохи",
        "Редкость: Редкий",
        "Тяжёлый напев",
        "Длинный боевой посох",
        "--------",
        "Требуется: Уровень 6, 9 (не выполнено) Ловк",
        "--------",
        "Уровень предмета: 8",
        "--------",
        "{ Собственное свойство — Атака }",
        "16% увеличение дальности ударов этим оружием в ближнем бою",
        "--------",
        '{ Префикс "Увесистый" (Уровень: 8) — Урон, Физический, Неизвестный, Атака }',
        "40(40-49)% увеличение физического урона",
        "(Пояснение на",
        "две строки)",
        '{ Префикс "Тлеющий" (Уровень: 9) — Урон, Огонь, Атака  — 20% увеличение }',
        "Добавляет от 6(5-9) до 13(9-15) урона от огня",
        '{ Суффикс "навыка" (Уровень: 8) — Неизвестный }',
        "6(5-7)% повышение скорости атаки",
        "-10(-15--5)% к сопротивлению огню — Неизменяемое значение",
      ].join("\r\n"),
    );
    assert.deepEqual(english.split("\n"), [
      "Item Class: Quarterstaves",
      "Rarity: Rare",
      "Тяжёлый напев",
      "Long Quarterstaff",
      "--------",
      "Requires: Level 6, 9 Dex",
      "--------",
      "Item Level: 8",
      "--------",
      "{ Implicit Modifier — Attack }",
      "16% increased Melee Strike Range with this weapon",
      "--------",
      '{ Prefix Modifier "Увесистый" (Tier: 8) — Damage, Physical, Attack }',
      "40(40-49)% increased Physical Damage",
      '{ Prefix Modifier "Тлеющий" (Tier: 9) — Damage, Fire, Attack }',
      "Adds 6(5-9) to 13(9-15) Fire Damage",
      '{ Suffix Modifier "навыка" (Tier: 8) }',
      "6(5-7)% increased Attack Speed",
      "-10(-15--5)% to Fire Resistance — Unscalable Value",
    ]);
  });
});

if (hasPacks("poe2", ["de", "ja", "ko", "zh-CN"])) {
describe("CompiledGameLocale (PoE 2 live packs)", () => {
  const de = loadPack("poe2", "de");
  const ja = loadPack("poe2", "ja");
  const ko = loadPack("poe2", "ko");
  const zhCn = loadPack("poe2", "zh-CN");

  test("translates proper nouns across classes, bases, uniques, gems, passives, and keywords", () => {
    assert.notEqual(de.className("Witch"), "Witch");
    assert.equal(de.className("Blood Mage"), "Blutmagierin");
    assert.equal(de.unique("Headhunter"), "Kopfjäger");
    assert.equal(de.unique("Lifesprig"), "Lebenszweiglein");
    assert.equal(de.base("Chaos Orb"), "Chaossphäre");
    assert.notEqual(de.gem("Fireball"), "Fireball");
    assert.ok(Object.keys(de.pack.keywords).length > 500);
    assert.notEqual(ja.className("Witch"), "Witch");
    assert.notEqual(ko.unique("Headhunter"), "Headhunter");
  });

  test("translates numeric stat lines, literal-number templates, negatives, Grants Skill, and colour codes", () => {
    assert.equal(de.statLine("+73 to maximum Life"), "+73 zu maximalem Leben");
    assert.equal(de.statLine("+(60-79) to maximum Life"), "+(60-79) zu maximalem Leben");
    assert.equal(de.statLine("^x8888FF+73 to maximum Life (implicit)"), "^x8888FF+73 zu maximalem Leben (implicit)");
    assert.notEqual(de.statLine("-20% to all Elemental Resistances"), "-20% to all Elemental Resistances");
    assert.ok(de.statLine("-20% to all Elemental Resistances").includes("-20"));
    assert.notEqual(de.statLine("Enemies you Curse have -3% to Chaos Resistance"), "Enemies you Curse have -3% to Chaos Resistance");
    assert.equal(de.statLine("2% increased Spell Damage per 10 Strength"), "2% erhöhter Zauberschaden pro 10 Stärke");
    assert.notEqual(
      de.statLine("Projectiles deal 15% increased Damage with Hits against Enemies further than 6m"),
      "Projectiles deal 15% increased Damage with Hits against Enemies further than 6m",
    );
    assert.notEqual(de.statLine("Grants Skill: Spark"), "Grants Skill: Spark");
    assert.ok(ja.statLine("+73 to maximum Life").includes("73"));
    assert.notEqual(ja.statLine("+73 to maximum Life"), "+73 to maximum Life");
    assert.ok(zhCn.statLine("+73 to maximum Life").includes("73"));
    assert.notEqual(zhCn.statLine("+73 to maximum Life"), "+73 to maximum Life");
  });

  test("translates indented gem, support, spirit, and flask tooltip lines with inline colours", () => {
    const gemTt = ko.tooltip({
      header: "GEM",
      runic: false,
      uniqueGem: false,
      lines: [
        line("^x1BA29B            Spark", 20),
        line("^x7F7F7F                  Skill", 16),
        line("", 0, { sep: true }),
        line("   ^x7F7F7FSpell, Projectile, Lightning", 16),
        line("^x7F7F7F   Level: ^714 (Max)", 16),
        line("   ^714 Levels from Gem (Max)", 16),
        line("^x8888FF   +1 Levels from Supports", 16),
        line("^x7F7F7F   Cost: ^728 Mana", 16),
        line("^x7F7F7F   Reservation: ^730 Spirit", 16),
        line("^x7F7F7F   Cast Time: ^70.70 sec", 16),
        line("^x7F7F7F   Cast Time: ^7Instant", 16),
        line("^x7F7F7F   Cooldown Time: ^74.00 sec (2 uses)", 16),
        line("^x7F7F7F   Attack Speed: ^780% of base", 16),
        line("^x7F7F7FRequires Level ^714^x7F7F7F, ^734 ^x7F7F7FInt", 16),
        line("   ^x7F7F7FRequires: ^7Quarterstaff", 16),
        line("Recovers ^7120 ^x7F7F7FLife over ^74.00 ^x7F7F7FSeconds", 16),
        line("Consumes ^710 ^x7F7F7Fof ^730 ^x7F7F7FCharges on use", 16),
        line("Lasts ^74.00 ^x7F7F7FSeconds", 16),
      ],
    });
    for (const [i, orig] of [
      "Spark",
      "Skill",
      "",
      "Spell",
      "Level:",
      "Levels from Gem",
      "Supports",
      "Mana",
      "Spirit",
      "sec",
      "Instant",
      "uses",
      "of base",
      "Int",
      "Quarterstaff",
      "Recovers",
      "Consumes",
      "Lasts",
    ].entries()) {
      if (!orig) continue;
      assert.ok(!gemTt.lines[i].text.includes(orig), `expected line ${i} (${gemTt.lines[i].text}) not to retain "${orig}"`);
    }
    assert.ok(Object.keys(ko.pack.descriptions ?? {}).length > 5000);
  });

  test("translates item tooltips including headers, properties, and mod lines", () => {
    const tt = de.tooltip({
      header: "UNIQUE",
      runic: false,
      uniqueGem: false,
      lines: [
        line("^xAF6025Headhunter", 20, { center: true }),
        line("^xAF6025Heavy Belt", 20, { center: true }),
        line("", 0, { sep: true }),
        line("^7Item Level: 84", 16),
        line("^x8888FF+45 to maximum Life", 16),
        line("^xD20000Corrupted", 16),
      ],
    });
    assert.equal(tt.lines[0].text, "^xAF6025Kopfjäger");
    assert.equal(tt.lines[3].text, "^7Gegenstandsstufe: 84");
    assert.equal(tt.lines[4].text, "^x8888FF+45 zu maximalem Leben");
    assert.equal(tt.lines[5].text, "^xD20000Verderbt");
  });

  test("translates class lines and keyword names that end in a colour reset", () => {
    assert.equal(ja.tooltipLine("^x7F7F7FBelt^7"), "^x7F7F7Fベルト^7");
    assert.equal(ja.tooltipLine("^x8888FFLegacy of Bismuth^7"), "^x8888FFビスマスの遺産^7");
    assert.equal(de.tooltipLine("^x8888FFLegacy of Jade^7"), "^x8888FFVermächtnis der Jade^7");
    assert.equal(ja.tooltipLine("^x8888FF20% of Flask Recovery applied Instantly^7"), "^x8888FFフラスコによる回復の20%が即時に適用される^7");
  });

  test("translates item list names that join a name and a base with a comma", () => {
    assert.equal(de.itemName("Mageblood, Utility Belt", "UNIQUE"), `${de.unique("Mageblood")}, ${de.base("Utility Belt")}`);
    assert.notEqual(de.itemName("Mageblood, Utility Belt", "UNIQUE"), "Mageblood, Utility Belt");
    assert.equal(ja.itemName("Brood Pole, Utility Belt", "RARE"), `Brood Pole, ${ja.base("Utility Belt")}`);
    assert.equal(de.itemName("Mageblood", "UNIQUE"), "Magierblut");
  });

  test("converts localized German and Japanese Ctrl+C items back to English", () => {
    const deBelt = de.base("Heavy Belt");
    const deItemClass = de.itemClass("Belts");
    const deClip = [
      `Gegenstandsklasse: ${deItemClass}`,
      "Seltenheit: Einzigartig",
      "Kopfjäger",
      deBelt,
      "--------",
      "Anforderungen:",
      "Stufe: 40",
      "--------",
      "Gegenstandsstufe: 84",
      "--------",
      "+55 zu maximalem Leben",
      "Verderbt",
    ].join("\n");

    assert.equal(de.looksLikeMyClipboard(deClip), true);
    const enOut = de.translateClipboardToEnglish(deClip);
    assert.ok(enOut.includes("Item Class: Belts"));
    assert.ok(enOut.includes("Rarity: Unique"));
    assert.ok(enOut.includes("Headhunter"));
    assert.ok(enOut.includes("Heavy Belt"));
    assert.ok(enOut.includes("Requirements:"));
    assert.ok(enOut.includes("Level: 40"));
    assert.ok(enOut.includes("Item Level: 84"));
    assert.ok(enOut.includes("+55 to maximum Life"));
    assert.ok(enOut.includes("Corrupted"));

    const jaLife = ja.statLine("+55 to maximum Life");
    const jaHeadhunter = ja.unique("Headhunter");
    const jaBelt = ja.base("Heavy Belt");
    const jaClip = [
      "レアリティ： ユニーク",
      jaHeadhunter,
      jaBelt,
      "--------",
      "アイテムレベル: 82",
      "--------",
      jaLife,
      "コラプト状態",
    ].join("\n");

    assert.equal(ja.looksLikeMyClipboard(jaClip), true);
    const jaEn = ja.translateClipboardToEnglish(jaClip);
    assert.ok(jaEn.includes("Rarity: Unique"));
    assert.ok(jaEn.includes("Headhunter"));
    assert.ok(jaEn.includes("Heavy Belt"));
    assert.ok(jaEn.includes("Item Level: 82"));
    assert.ok(jaEn.includes("+55 to maximum Life"));
    assert.ok(jaEn.includes("Corrupted"));
  });

  test("merges plain-JSON git overrides on top of R2 packs", () => {
    const patched = mergeGameLocaleOverride(de.pack, { uniques: { Headhunter: "Custom Kopfjäger" } }, "poe2", "de");
    assert.ok(patched);
    const compiledPatched = new CompiledGameLocale(patched);
    assert.equal(compiledPatched.unique("Headhunter"), "Custom Kopfjäger");
    assert.equal(compiledPatched.unique("Lifesprig"), "Lebenszweiglein");
  });
});
}

if (hasPacks("poe1", ["ru", "zh-TW"])) {
describe("CompiledGameLocale (PoE 1 live packs)", () => {
  const ru = loadPack("poe1", "ru");
  const zhTw = loadPack("poe1", "zh-TW");

  test("translates PoE 1 uniques, gems, and stat lines", () => {
    assert.notEqual(ru.unique("Mageblood"), "Mageblood");
    assert.ok(ru.statLine("+70 to maximum Life").includes("70"));
    assert.notEqual(ru.statLine("+70 to maximum Life"), "+70 to maximum Life");
    assert.notEqual(zhTw.unique("Mageblood"), "Mageblood");
    assert.notEqual(zhTw.gem("Lightning Arrow"), "Lightning Arrow");
  });
});
}
