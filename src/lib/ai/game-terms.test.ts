import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { test } from "node:test";
import { zstdDecompressSync } from "node:zlib";
import { CompiledGameLocale, mergeGameLocaleOverride, type GameLocalePack } from "../game-locale";
import { GameTermBridge, LOCALIZED_REPLIES } from "./game-terms";
import { style } from "./prompt";

function fixture(game: "poe1" | "poe2" = "poe2", locale = "tr") {
  return new CompiledGameLocale(mergeGameLocaleOverride(null, {
    classes: { Witch: "Cadı", Invoker: "Çağırıcı" },
    itemClasses: { Wands: "Asalar" }, bases: { "Stellar Amulet": "Yıldız Tılsımı" },
    uniques: { Headhunter: "Kelle Avcısı" }, gems: { Fireball: "Ateş Topu", "Greater Fireball": "Büyük Ateş Topu" },
    passives: { "Chaos Inoculation": "Kaos Aşısı" },
    statExact: { "Cannot be Frozen": "Dondurulamaz" },
    statTemplates: { "+{0} to maximum Life": "+{0} maksimum Can", "Adds {0} to {1} Fire Damage": "{1} üst {0} alt Ateş Hasarı" },
  }, game, locale)!);
}

for (const game of ["poe1", "poe2"] as const) {
  test(`${game}: resolves localized terms in prose without changing the user's input`, () => {
    const bridge = new GameTermBridge(fixture(game), game, "tr");
    const text = "CADI için Büyük Ateş Topu, Asalar, Yıldız Tılsımı, Kelle Avcısı ve Kaos Aşısı nasıl?";
    const message = bridge.message(text, "Open build: Witch");
    assert.ok(message.endsWith(text));
    for (const name of ["Witch", "Greater Fireball", "Wands", "Stellar Amulet", "Headhunter", "Chaos Inoculation"]) assert.ok(message.includes(name), name);
    assert.ok(!message.includes('"english":"Fireball"'), "longest phrase wins");
    assert.equal(bridge.note("Ateş Topukları", "input"), "");
  });
}

test("the build context carries its own note and is not scanned twice", () => {
  const bridge = new GameTermBridge(fixture(), "poe2", "tr");
  const context = `Open build: Witch\n${bridge.note({ class: "Witch" }, "output")}`;
  assert.equal(bridge.message("hello", context), `${context}\n\nhello`);
});

test("numeric mod lines in sentences preserve values, signs, ranges, and placeholder order", () => {
  const bridge = new GameTermBridge(fixture(), "poe2", "tr");
  assert.ok(bridge.note("+73 maksimum Can istiyorum", "input").includes("+73 to maximum Life"));
  assert.ok(bridge.note("-12 maksimum Can", "input").includes("-12 to maximum Life"));
  assert.ok(bridge.note("+(60-79) maksimum Can", "input").includes("+(60-79) to maximum Life"));
  assert.ok(bridge.note("25 üst 10 alt Ateş Hasarı", "input").includes("Adds 10 to 25 Fire Damage"));
  assert.ok(bridge.note("Dondurulamaz", "input").includes("Cannot be Frozen"));
});

test("build and tool outputs supply localized names and mod lines without mutating payloads or IDs", () => {
  const bridge = new GameTermBridge(fixture(), "poe2", "tr");
  const result = { id: "Fireball", name: "Headhunter", mods: ["+73 to maximum Life"], class: "Witch", missing: "Untranslated Sword" };
  const original = JSON.stringify(result);
  const note = bridge.note(result, "output");
  for (const name of ["Kelle Avcısı", "+73 maksimum Can", "Cadı"]) assert.ok(note.includes(name));
  assert.ok(!note.includes("Ateş Topu"), "IDs do not become names");
  assert.ok(!note.includes("Untranslated Sword"));
  assert.equal(JSON.stringify(result), original);
  assert.equal(bridge.note(JSON.stringify(result), "output"), note);
});

test("colliding names and stat templates retain all canonical candidates", () => {
  const pack = fixture().pack;
  const active = new CompiledGameLocale({ ...pack, gems: { Alpha: "Ortak", Beta: "Ortak" }, statTemplates: { "+{0} to maximum Life": "+{0} ortak", "+{0} to maximum Mana": "+{0} ortak" } });
  const note = new GameTermBridge(active, "poe2", "tr").note("Ortak, +42 ortak", "input");
  for (const name of ["Alpha", "Beta", "+42 to maximum Life", "+42 to maximum Mana"]) assert.ok(note.includes(name));
  assert.ok(note.includes("ambiguous"));
});

test("missing dictionaries, wrong game, stale locale and English safely fall back", () => {
  for (const bridge of [new GameTermBridge(null, "poe1", "tr"), new GameTermBridge(fixture(), "poe1", "tr"), new GameTermBridge(fixture(), "poe2", "de"), new GameTermBridge(fixture(), "poe2", "en")]) {
    assert.equal(bridge.note("Ateş Topu Fireball", "input"), "");
    assert.equal(bridge.message("hello", "context"), "context\n\nhello");
  }
  const de = new CompiledGameLocale({ ...fixture().pack, locale: "de", gems: { Fireball: "Feuerball" } });
  assert.ok(new GameTermBridge(de, "poe2", "de").note("Feuerball", "input").includes("Fireball"));
});

test("notes are bounded and only include relevant dictionary entries", () => {
  const pack = fixture().pack;
  const gems = Object.fromEntries(Array.from({ length: 500 }, (_, i) => [`Skill ${i}`, `Beceri ${i}`]));
  const bridge = new GameTermBridge(new CompiledGameLocale({ ...pack, gems }), "poe2", "tr");
  const small = bridge.note("Beceri 43", "input");
  assert.ok(small.includes("Skill 43"));
  assert.ok(!small.includes("Skill 44"));
  assert.ok(bridge.note(Object.keys(gems).join(", "), "output").length <= 6000);
});

test("language prompt allows verified localized replies and canonical tool arguments", () => {
  const prompt = style("poe2", "tr");
  assert.ok(!prompt.includes("keep those names in English in replies"));
  assert.ok(prompt.includes("canonical English"));
  assert.ok(prompt.includes("Never invent"));
  assert.ok(prompt.includes(LOCALIZED_REPLIES.prompt));
  assert.ok(new GameTermBridge(fixture(), "poe2", "tr").note("Kelle Avcısı", "input").includes(LOCALIZED_REPLIES.note));
});

test("templates without inner words and terms starting with punctuation are still found", () => {
  const pack = { ...fixture().pack, statExact: { "(Hidden) Cannot Evade": "(Gizli) Kaçınamaz" }, statTemplates: { "{0}% increased Fire Damage": "%{0} artmış" } };
  const bridge = new GameTermBridge(new CompiledGameLocale(pack), "poe2", "tr");
  const note = bridge.note("(gizli) kaçınamaz ve %25 artmış", "input");
  assert.ok(note.includes("(Hidden) Cannot Evade"));
  assert.ok(note.includes("25% increased Fire Damage"));
  assert.ok(bridge.note({ mods: ["25% increased Fire Damage"] }, "output").includes("%25 artmış"));
});

test("bridges over the same compiled pack reuse its index and agree", () => {
  const active = fixture();
  const text = "CADI için +73 maksimum Can ve Kelle Avcısı";
  const first = new GameTermBridge(active, "poe2", "tr").note(text, "input");
  assert.equal(new GameTermBridge(active, "poe2", "tr").note(text, "input"), first);
  assert.equal(new GameTermBridge(fixture(), "poe2", "tr").note(text, "input"), first);
});

for (const game of ["poe1", "poe2"] as const) {
  const path = `target/locales/${game}/tr.json.zst`;
  const overridePath = `messages/game/${game}/tr.json`;
  test(`${game}: actual Turkish locale resource`, { skip: !existsSync(path) && !existsSync(overridePath) }, () => {
    const base = existsSync(path) ? JSON.parse(zstdDecompressSync(readFileSync(path)).toString()) as GameLocalePack : null;
    const override = existsSync(overridePath) ? JSON.parse(readFileSync(overridePath, "utf8")) : null;
    const pack = mergeGameLocaleOverride(base, override, game, "tr")!;
    const bridge = new GameTermBridge(new CompiledGameLocale(pack), game, "tr");
    for (const section of ["classes", "itemClasses", "bases", "uniques", "gems", "passives", "statExact"] as const) {
      const entries = Object.entries(pack[section]).filter(([en, loc]) => loc && en !== loc);
      for (const [en, loc] of entries.slice(0, 5)) {
        assert.ok(JSON.parse(bridge.note(loc, "input").split("\n").at(-1)!).some((row: { english: string[] }) => row.english.includes(en)), `${section}: ${loc}`);
        assert.ok(JSON.parse(bridge.note(en, "output").split("\n").at(-1)!).some((row: { localized: string }) => row.localized === loc), `${section}: ${en}`);
      }
    }
    for (const english of ["+73 to maximum Life", "-12% to Fire Resistance"]) {
      const localized = new CompiledGameLocale(pack).statLine(english);
      if (localized !== english) {
        const note = bridge.note(`Bu eşyada ${localized} istiyorum.`, "input");
        assert.ok(JSON.parse(note.split("\n").at(-1)!).some((row: { english: string[] }) => row.english.includes(english)));
        assert.ok(bridge.note({ mods: [english] }, "output").includes(localized));
      }
    }
    const entry = Object.entries(pack.statTemplates).find(([en, loc]) => en !== loc && en.includes("{0}") && !en.includes("{1}"));
    if (entry) {
      const [en, loc] = entry.map((s) => s.replaceAll("{0}", "73"));
      assert.ok(JSON.parse(bridge.note(loc, "input").split("\n").at(-1)!).some((row: { english: string[] }) => row.english.includes(en)));
    }
  });
}

test("cross-category conflicts are explicit and numeric templates match Turkish casing", () => {
  const active = fixture();
  const pack = { ...active.pack, classes: { Witch: "Ortak" }, gems: { Fireball: "Ortak" } };
  const bridge = new GameTermBridge(new CompiledGameLocale(pack), "poe2", "tr");
  assert.ok(bridge.note("Ortak", "input").includes("ambiguous"));
  assert.ok(bridge.note("+73 MAKSİMUM CAN", "input").includes("+73 to maximum Life"));
});

test("a repeated placeholder cannot resolve conflicting numeric values", () => {
  const pack = { ...fixture().pack, statTemplates: { "Adds {0} to {0} Fire Damage": "{0} ve {0} Ateş" } };
  const bridge = new GameTermBridge(new CompiledGameLocale(pack), "poe2", "tr");
  assert.equal(bridge.note("10 ve 25 Ateş", "input"), "");
});

test("a localized alias colliding with an unchanged English name stays ambiguous", () => {
  const active = new CompiledGameLocale({ ...fixture().pack, gems: { Alpha: "Alpha", Beta: "Alpha" } });
  const note = new GameTermBridge(active, "poe2", "tr").note("Alpha", "input");
  assert.ok(note.includes("Alpha") && note.includes("Beta"));
  assert.ok(note.includes("ambiguous"));
});

test("names inside Japanese, Chinese, Korean and Thai sentences are found without spaces", () => {
  const cases: { locale: string; gems: Record<string, string>; classes: Record<string, string>; life: string; text: string }[] = [
    { locale: "ja", gems: { Fireball: "ファイヤーボール", Spark: "スパーク" }, classes: { Witch: "ウィッチ" }, life: "最大ライフ +{0}",
      text: "ウィッチでファイヤーボールとスパークを使うなら最大ライフ +80で足りますか？弓は？" },
    { locale: "zh-TW", gems: { Fireball: "火球", Spark: "電球" }, classes: { Witch: "女巫" }, life: "+{0}最大生命",
      text: "女巫用火球和電球，需要+80最大生命嗎？要不要用「弓」？" },
    { locale: "ko", gems: { Fireball: "화염구", Spark: "전기불꽃" }, classes: { Witch: "위치" }, life: "생명력 최대치 +{0}",
      text: "위치로 화염구를 쓰고 전기불꽃은 어때요? 생명력 최대치 +80이면 될까요? 활을 들까요?" },
    { locale: "th", gems: { Fireball: "บอลไฟ", Spark: "ประกายสายฟ้า" }, classes: {}, life: "พลังชีวิตสูงสุด +{0}",
      text: "ฉันใช้บอลไฟกับประกายสายฟ้าและพลังชีวิตสูงสุด +80 พอไหม ธนูล่ะ" },
  ];
  const bows = { ja: "弓", "zh-TW": "弓", ko: "활", th: "ธนู" } as Record<string, string>;
  for (const c of cases) {
    const pack = mergeGameLocaleOverride(null, { classes: c.classes, gems: c.gems, itemClasses: { Bows: bows[c.locale] }, statTemplates: { "+{0} to maximum Life": c.life } }, "poe2", c.locale)!;
    const note = new GameTermBridge(new CompiledGameLocale(pack), "poe2", c.locale).note(c.text, "input");
    const english = JSON.parse(note.split("\n").at(-1)!).flatMap((row: { english: string[] }) => row.english);
    const expected = [...Object.keys(c.classes), "Fireball", "Spark", "+80 to maximum Life", "Bows"];
    assert.deepEqual(english.sort(), expected.sort(), c.locale);
  }
});

test("one-character names in unspaced scripts need a particle or a non-letter beside them", () => {
  for (const [locale, name, inside] of [["zh-TW", "弓", "我喜歡弓箭"], ["ja", "弓", "弓道の話"], ["ko", "활", "활동을 해요"]] as const) {
    const pack = mergeGameLocaleOverride(null, { itemClasses: { Bows: name } }, "poe2", locale)!;
    assert.equal(new GameTermBridge(new CompiledGameLocale(pack), "poe2", locale).note(inside, "input"), "", locale);
  }
});

test("names in spaced scripts still need word boundaries", () => {
  const pack = mergeGameLocaleOverride(null, { gems: { Spark: "Funke" } }, "poe2", "de")!;
  const bridge = new GameTermBridge(new CompiledGameLocale(pack), "poe2", "de");
  assert.equal(bridge.note("Funken fliegen", "input"), "");
  assert.ok(bridge.note("Ist Funke gut?", "input").includes("Spark"));
});
