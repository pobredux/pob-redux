import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { explainItemRegexTest } from "./compiler";
import { escapeRegex } from "./fragment";
import { anyOf, term } from "./search";
import { compileVendor, emptyVendor, linkBody, linkLabel, linkPick, nameBody, parseVendor, socketsBody, statBody, wantBody, type LinkPick, type VendorData, type VendorStat, type VendorState } from "./vendor";
import poe1 from "./data/poe1/vendor.json";
import poe2 from "./data/poe2/vendor.json";

const items = (name: string) =>
  readFileSync(new URL(`./fixtures/${name}`, import.meta.url), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim());

const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const lines = (text: string) => text.split("\n").map((l) => l.trim());
const shape = (line: string) => line.replace(/\d+(?:\.\d+)?/g, "#").toLowerCase();
const state = (over: Partial<VendorState>): VendorState => ({ ...emptyVendor(), ...over });

const value = (text: string, stat: string) =>
  lines(text)
    .filter((l) => shape(l) === stat.toLowerCase())
    .map((l) => Number(/\d+/.exec(l)![0]));

const groups = (text: string) => {
  const line = lines(text).find((l) => l.startsWith("Sockets: "));
  return line ? line.slice(9).trim().split(" ").map((g) => g.split("-").map((s) => s.toLowerCase())) : [];
};

const nameLine = (text: string) => {
  const head = text.split("\n--------\n")[0].split("\n");
  return head[head.length - 1].trim();
};
const hasAffix = (text: string, name: string) => /^Rarity: Magic$/m.test(text) && new RegExp(`(^|\\s)${escapeRegex(name)}(\\s|$)`, "i").test(nameLine(text));

const linkFits = (text: string, p: LinkPick) =>
  groups(text).some((g) => g.length >= p.size && (["r", "g", "b"] as const).every((c) => g.filter((s) => s === c).length >= p[c]));

for (const [name, data, fixture] of [
  ["PoE1 vendor", poe1 as VendorData, "vendor-poe1.txt"],
  ["PoE2 vendor", poe2 as VendorData, "vendor-poe2.txt"],
] as const) {
  describe(name, () => {
    const samples = items(fixture);
    const stats = data.stats.flat();

    test("every stat fragment finds exactly the items that have the stat", () => {
      for (const s of stats) {
        for (const text of samples) {
          const has = value(text, s.text).length > 0;
          assert.equal(matches(term(s.frag), text), has, `${s.id} (${s.frag}) ${has ? "misses" : "hits"}:\n${text}`);
        }
      }
    });

    test("a minimum keeps the items that reach it", () => {
      let checked = 0;
      for (const s of stats.filter((x) => x.min)) {
        for (const text of samples) {
          const best = Math.max(...value(text, s.text));
          if (!Number.isFinite(best)) continue;
          checked++;
          assert.ok(matches(term(statBody(s, best)), text), `${s.id} >= ${best} misses:\n${text}`);
          assert.ok(!matches(term(statBody(s, best + 1)), text), `${s.id} >= ${best + 1} hits:\n${text}`);
          if (best > 1) assert.ok(matches(term(statBody(s, best - 1)), text), `${s.id} >= ${best - 1} misses:\n${text}`);
        }
      }
      assert.ok(checked > 20, `only ${checked} stat values in the fixtures`);
    });

    test("class picks find only items of those classes", () => {
      for (const c of data.classes) {
        const query = compileVendor(data, state({ classes: [c.id] })).query;
        for (const text of samples) assert.equal(matches(query, text), text.startsWith(`Item Class: ${c.name}\n`), `${c.name} (${query}):\n${text}`);
      }
      const both = data.classes.filter((c) => ["Boots", "Ring"].includes(c.id)).map((c) => c.id);
      const query = compileVendor(data, state({ classes: both })).query;
      for (const text of samples) assert.equal(matches(query, text), /^Item Class: (Boots|Rings)\n/.test(text), `${query}:\n${text}`);
    });

    test("rarity picks keep only those rarities", () => {
      for (const picked of [["magic"], ["rare"], ["normal", "magic"]] as const) {
        const query = compileVendor(data, state({ rarity: [...picked] })).query;
        for (const text of samples) {
          const rarity = /^Rarity: (\w+)$/m.exec(text)![1].toLowerCase();
          assert.equal(matches(query, text), (picked as readonly string[]).includes(rarity), `${picked} (${query}):\n${text}`);
        }
      }
    });

    test("socket counts", () => {
      for (let n = 1; n <= 6; n++) {
        const query = term(socketsBody(data, n));
        for (const text of samples) assert.equal(matches(query, text), groups(text).flat().length >= n, `${n} sockets (${query}):\n${text}`);
      }
    });

    test("quality minimum", () => {
      const query = compileVendor(data, state({ quality: 1 })).query;
      for (const text of samples) assert.equal(matches(query, text), /^Quality: \+[1-9]/m.test(text), `${query}:\n${text}`);
    });

    test("wanted stats combine as any or all", () => {
      const [a, b] = ["life", "moveSpeed"];
      const any = compileVendor(data, state({ want: [a, b] })).query;
      const all = compileVendor(data, state({ want: [a, b], wantAll: true })).query;
      const has = (text: string, id: string) => value(text, stats.find((s) => s.id === id)!.text).length > 0;
      for (const text of samples) {
        assert.equal(matches(any, text), has(text, a) || has(text, b), `${any}:\n${text}`);
        assert.equal(matches(all, text), has(text, a) && has(text, b), `${all}:\n${text}`);
      }
    });

    test("filters narrow the wanted stats", () => {
      const query = compileVendor(data, state({ want: ["moveSpeed"], mins: { moveSpeed: 15 }, classes: ["Boots"], rarity: ["magic"] })).query;
      const hits = samples.filter((t) => matches(query, t));
      assert.ok(hits.length > 0, query);
      for (const text of samples) {
        const ok = text.startsWith("Item Class: Boots\n") && /^Rarity: Magic$/m.test(text) && value(text, "#% increased Movement Speed").some((v) => v >= 15);
        assert.equal(matches(query, text), ok, `${query}:\n${text}`);
      }
    });

    test("every affix name fragment finds exactly the magic items with that affix", () => {
      let found = 0;
      for (const s of stats)
        for (const t of s.names ?? [])
          if (t.frag)
            for (const text of samples) {
              const has = hasAffix(text, t.name);
              if (has) found++;
              assert.equal(matches(term(t.frag), text), has, `${s.id} ${t.name} (${t.frag}) ${has ? "misses" : "hits"}:\n${text}`);
            }
      assert.ok(found > 10, `only ${found} named affixes`);
    });

    test("affix names replace a stat when they are shorter", () => {
      const ms = stats.find((x) => x.id === "moveSpeed")!;
      const s = state({ want: ["moveSpeed"], names: true, itemLevel: [null, 12] });
      const tiers = ms.names!.filter((t) => t.level <= 12);
      assert.equal(wantBody(ms, s), anyOf(tiers.map((t) => t.frag!)));
      const query = term(wantBody(ms, s));
      for (const text of samples) assert.equal(matches(query, text), tiers.some((t) => hasAffix(text, t.name)), `${query}:\n${text}`);
      assert.equal(wantBody(ms, { ...s, rarity: ["rare"] }), statBody(ms, undefined));
      assert.equal(wantBody(ms, { ...s, names: false }), statBody(ms, undefined));
    });

    test("an empty page gives no query, extra text goes last", () => {
      assert.equal(compileVendor(data, emptyVendor()).query, "");
      assert.equal(compileVendor(data, state({ custom: " foo " })).query, "foo");
    });
  });
}

describe("PoE1 links", () => {
  const data = poe1 as VendorData;
  const samples = items("vendor-poe1.txt");
  const picks = [linkPick(2), linkPick(3), linkPick(4), linkPick(5), linkPick(6), linkPick(3, 1, 1, 1), linkPick(3, 2, 0, 0), linkPick(4, 0, 1, 0), linkPick(3, 0, 1, 1), linkPick(2, 1, 0, 0), linkPick(6, 1, 0, 0), linkPick(3, 1, 0, 2)];

  test("a link pick finds the items with such a linked group", () => {
    let found = 0;
    for (const p of picks) {
      const query = term(linkBody(data.labels.sockets, p));
      for (const text of samples) {
        const fits = linkFits(text, p);
        if (fits) found++;
        assert.equal(matches(query, text), fits, `${linkLabel(p)} (${query}):\n${lines(text).find((l) => l.startsWith("Sockets"))}`);
      }
    }
    assert.ok(found > 30, `only ${found} fitting items`);
  });

  test("colours never cross into another linked group", () => {
    const text = "Item Class: Boots\nRarity: Magic\nSockets: R-G B";
    assert.ok(!matches(term(linkBody(data.labels.sockets, linkPick(3, 1, 1, 1))), text));
    assert.ok(matches(term(linkBody(data.labels.sockets, linkPick(2, 1, 1, 0))), text));
  });

  test("labels and limits", () => {
    assert.equal(linkLabel(linkPick(4, 2, 0, 1)), "R-R-B-*");
    assert.equal(linkLabel(linkPick(2, 1, 1, 1)), "R-G-B");
    assert.deepEqual(linkPick(9, 0, 0, 0), { size: 6, r: 0, g: 0, b: 0 });
    assert.deepEqual(linkPick(1), { size: 2, r: 0, g: 0, b: 0 });
  });
});

describe("PoE2 levels", () => {
  const data = poe2 as VendorData;
  const samples = items("vendor-poe2.txt");
  const level = (text: string, re: RegExp) => Number(re.exec(text)?.[1] ?? NaN);

  test("item level and required level spans", () => {
    for (const [lo, hi] of [[40, null], [10, 50], [null, 30], [55, 55]] as const) {
      const il = compileVendor(data, state({ itemLevel: [lo, hi] })).query;
      const rl = compileVendor(data, state({ reqLevel: [lo, hi] })).query;
      for (const text of samples) {
        const inSpan = (n: number) => Number.isFinite(n) && n >= (lo ?? 1) && n <= (hi ?? Infinity);
        assert.equal(matches(il, text), inSpan(level(text, /^Item Level: (\d+)$/m)), `${il}:\n${text}`);
        assert.equal(matches(rl, text), inSpan(level(text, /^Requires: Level (\d+)/m)), `${rl}:\n${text}`);
      }
    }
  });
});

describe("affix name tiers", () => {
  const stat: VendorStat = {
    id: "x",
    text: "+# to X",
    frag: "to x",
    min: ["\\+", " to x"],
    names: [
      { name: "Low", lo: 1, hi: 5, level: 1, frag: "low" },
      { name: "Mid", lo: 6, hi: 9, level: 10 },
      { name: "High", lo: 10, hi: 14, level: 20, frag: "hig" },
    ],
  };

  test("a tier without a fragment that could roll keeps the stat text", () => {
    assert.equal(nameBody(stat, undefined, null), null);
    assert.equal(nameBody(stat, undefined, 5), "low");
    assert.equal(nameBody(stat, 10, null), "hig");
    assert.equal(nameBody(stat, 7, 25), null);
    assert.equal(nameBody(stat, 12, 15), null);
  });
});

describe("saved vendor picks", () => {
  test("parse round trip and bad input", () => {
    const s = state({ want: ["life"], mins: { life: 40 }, wantAll: true, links: [linkPick(4, 1, 1, 0)], sockets: 6, quality: 10, rarity: ["magic"], classes: ["Boots"], itemLevel: [60, null], reqLevel: [null, 40], names: true, custom: "x" });
    assert.deepEqual(parseVendor(JSON.parse(JSON.stringify(s))), s);
    assert.deepEqual(parseVendor(null), emptyVendor());
    const bad = parseVendor({ mins: { life: -3, mana: "x" }, sockets: 9, quality: 0, rarity: ["unique"], links: [{ size: 12, r: 9 }], itemLevel: [0, 500] });
    assert.deepEqual(bad.mins, {});
    assert.equal(bad.sockets, null);
    assert.equal(bad.quality, null);
    assert.deepEqual(bad.rarity, []);
    assert.deepEqual(bad.links, [linkPick(6, 6, 0, 0)]);
    assert.deepEqual(bad.itemLevel, [null, null]);
  });
});
