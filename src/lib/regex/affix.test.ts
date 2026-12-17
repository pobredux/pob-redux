import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { compileAffix, emptyAffix, modBody, parseAffix, type AffixData, type AffixMod, type AffixState } from "./affix";
import { explainItemRegexTest } from "./compiler";
import { term } from "./search";
import tablets from "./data/poe2/tablets.json";
import relics from "./data/poe2/relics.json";

const fixture = (name: string) => new URL(`./fixtures/${name}`, import.meta.url);
const items = (name: string) =>
  readFileSync(fixture(name), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim());

const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const lines = (text: string) => text.split("\n").map((l) => l.trim());
const shape = (line: string) => line.replace(/\(-?\d+(?:\.\d+)?--?\d+(?:\.\d+)?\)|\d+(?:\.\d+)?/g, "#").toLowerCase();
const state = (over: Partial<AffixState>): AffixState => ({ ...emptyAffix(), ...over });
const has = (text: string, mod: AffixMod) => {
  const own = new Set(lines(text).map(shape));
  return mod.text.every((l) => own.has(shape(l))) || (mod.alt ?? []).some((l) => own.has(shape(l)));
};
const value = (text: string, mod: AffixMod) =>
  lines(text)
    .filter((l) => shape(l) === shape(mod.text[0]))
    .map((l) => Number(/\d+/.exec(l)![0]));
const baseOf = (data: AffixData, text: string) => data.bases.find((b) => lines(text).slice(2, 4).some((l) => l === b.name || l.includes(` ${b.name}`) || l.startsWith(`${b.name} `)))!;

for (const [name, data, file] of [
  ["PoE2 tablets", tablets as AffixData, "tablets-poe2.txt"],
  ["PoE2 relics", relics as AffixData, "relics-poe2.txt"],
] as const) {
  describe(name, () => {
    const samples = existsSync(fixture(file)) ? items(file) : [];

    test("the fixtures cover every base", () => {
      assert.ok(samples.length >= 40, `${file} has ${samples.length} items`);
      for (const b of data.bases) assert.ok(samples.some((t) => baseOf(data, t)?.id === b.id), `no ${b.name} in ${file}`);
    });

    test("every mod fragment finds exactly the items that have the mod", () => {
      let found = 0;
      for (const mod of data.mods) {
        for (const text of samples) {
          const want = has(text, mod);
          if (want) found++;
          assert.equal(matches(term(mod.frag), text), want, `${mod.id} (${mod.frag}) ${want ? "misses" : "hits"}:\n${text}`);
        }
      }
      assert.ok(found >= samples.length, `only ${found} mod lines in the fixtures`);
    });

    test("a minimum keeps the items that reach it", () => {
      let checked = 0;
      for (const mod of data.mods.filter((x) => x.min)) {
        for (const text of samples) {
          const best = Math.max(...value(text, mod));
          if (!Number.isFinite(best)) continue;
          checked++;
          assert.ok(matches(term(modBody(mod, best)), text), `${mod.id} >= ${best} misses:\n${text}`);
          assert.ok(!matches(term(modBody(mod, best + 1)), text), `${mod.id} >= ${best + 1} hits:\n${text}`);
          if (best > 1) assert.ok(matches(term(modBody(mod, best - 1)), text), `${mod.id} >= ${best - 1} misses:\n${text}`);
        }
      }
      assert.ok(checked >= 20, `only ${checked} values checked`);
    });

    test("other wordings of a mod match its fragment and a minimum of 1", () => {
      for (const mod of data.mods.filter((x) => x.alt)) {
        for (const line of mod.alt!) {
          assert.ok(matches(term(mod.frag), line), `${mod.id} ${mod.frag} misses ${line}`);
          assert.ok(matches(term(modBody(mod, 1)), line), `${mod.id} >= 1 misses ${line}`);
        }
      }
    });

    test("a base pick finds only that base", () => {
      for (const b of data.bases) {
        const q = compileAffix(data, state({ bases: [b.id] })).query;
        for (const text of samples) assert.equal(matches(q, text), baseOf(data, text).id === b.id, `${b.name} (${q}):\n${text}`);
      }
      const two = data.bases.slice(0, 2);
      const q = compileAffix(data, state({ bases: two.map((b) => b.id) })).query;
      for (const text of samples) assert.equal(matches(q, text), two.some((b) => b.id === baseOf(data, text).id));
      assert.equal(compileAffix(data, state({ bases: data.bases.map((b) => b.id) })).query, "");
    });

    test("a mod only lists bases it rolls on", () => {
      for (const text of samples) {
        const base = baseOf(data, text).id;
        for (const mod of data.mods) if (mod.on && mod.text.every((l) => lines(text).some((x) => shape(x) === shape(l)))) assert.ok(mod.on.includes(base), `${mod.id} on ${base}`);
      }
    });

    test("Any wants one mod and All wants every mod", () => {
      const text = samples.find((t) => data.mods.filter((x) => has(t, x)).length >= 2)!;
      const [a, b] = data.mods.filter((x) => has(text, x));
      const missing = data.mods.find((x) => !has(text, x) && (!x.on || x.on.includes(baseOf(data, text).id)))!;
      assert.ok(matches(compileAffix(data, state({ want: [a.id, missing.id] })).query, text));
      assert.ok(!matches(compileAffix(data, state({ want: [a.id, missing.id], wantAll: true })).query, text));
      assert.ok(matches(compileAffix(data, state({ want: [a.id, b.id], wantAll: true })).query, text));
      assert.ok(!matches(compileAffix(data, state({ avoid: [a.id] })).query, text));
      assert.ok(matches(compileAffix(data, state({ avoid: [missing.id] })).query, text));
    });

    test("an empty page gives no query and extra text goes last", () => {
      assert.equal(compileAffix(data, emptyAffix()).query, "");
      const mod = data.mods[0];
      const { terms } = compileAffix(data, state({ want: [mod.id], custom: "corrupted" }));
      assert.equal(terms.at(-1), "corrupted");
    });

    test("saved state survives a round trip and bad input", () => {
      const s = state({ bases: [data.bases[0].id], rarity: ["magic"], uses: 4, want: ["a"], avoid: ["b"], mins: { a: 12 }, wantAll: true, round: true, custom: "x" });
      assert.deepEqual(parseAffix(JSON.parse(JSON.stringify(s))), s);
      assert.deepEqual(parseAffix({ want: ["a"], avoid: ["a"], mins: { a: -1, b: 1.5 }, rarity: ["unique"], uses: 0 }), state({ avoid: ["a"] }));
      assert.deepEqual(parseAffix(null), emptyAffix());
    });
  });
}

describe("PoE2 tablets only", () => {
  const data = tablets as AffixData;
  const samples = items("tablets-poe2.txt");
  const uses = (text: string) => Number(/^(\d+) uses? remaining$/m.exec(text)![1]);

  test("rarity picks", () => {
    for (const r of ["magic", "rare"] as const) {
      const q = compileAffix(data, state({ rarity: [r] })).query;
      for (const text of samples) assert.equal(matches(q, text), text.includes(`Rarity: ${r[0].toUpperCase()}${r.slice(1)}`), `${r} (${q}):\n${text}`);
    }
  });

  test("uses remaining keeps tablets with at least that many", () => {
    for (const n of [2, 3, 5, 9, 10]) {
      const q = compileAffix(data, state({ uses: n })).query;
      for (const text of samples) assert.equal(matches(q, text), uses(text) >= n, `${n} uses (${q}):\n${text}`);
    }
    assert.equal(compileAffix(data, state({ uses: 1 })).query, "");
  });

  test("filters combine with wanted mods", () => {
    const pack = data.mods.find((x) => x.text[0].includes("Pack Size in Map") && !x.on)!;
    const breach = data.bases.find((b) => b.name === "Breach Tablet")!;
    const q = compileAffix(data, state({ want: [pack.id], mins: { [pack.id]: 6 }, bases: [breach.id], rarity: ["rare"], uses: 5 })).query;
    let hits = 0;
    for (const text of samples) {
      const expect = baseOf(data, text).id === breach.id && text.includes("Rarity: Rare") && uses(text) >= 5 && value(text, pack).some((v) => v >= 6);
      if (expect) hits++;
      assert.equal(matches(q, text), expect, `${q}:\n${text}`);
    }
    assert.ok(hits > 0);
  });
});
