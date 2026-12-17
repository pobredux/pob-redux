import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { explainItemRegexTest } from "./compiler";
import { compileGems, emptyGems, parseGems, showGem, type GemsData, type GemsState } from "./gems";
import gemsJson from "./data/poe1/gems.json";

const data = gemsJson as unknown as GemsData;
const fixtures = new URL("./fixtures/", import.meta.url);
const items = (name: string) =>
  readFileSync(new URL(name, fixtures), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim())
    .filter(Boolean);

const samples = items("gems-poe1.txt");
const others = readdirSync(fixtures)
  .filter((f) => f.endsWith("-poe1.txt") && f !== "gems-poe1.txt")
  .flatMap(items);
const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const state = (over: Partial<GemsState>): GemsState => ({ ...emptyGems(), ...over });
const lines = (text: string) => text.split("\n").map((l) => l.trim().toLowerCase());
const has = (text: string, name: string) => lines(text).includes(name.toLowerCase());
const levels = (text: string) => lines(text).flatMap((l) => (l.match(/^level: (\d+)( \(max\))?$/) ? [Number(l.match(/\d+/)![0])] : []));
const quality = (text: string) => Number(text.match(/^Quality: \+(\d+)%/m)?.[1] ?? 0);

describe("PoE1 Gems", () => {
  test("every gem in the fixtures is a known gem", () => {
    assert.ok(samples.length >= 60, `${samples.length} gems`);
    for (const t of samples) assert.ok(data.gems.some((g) => has(t, g.name)), `unknown gem:\n${t}`);
    const kinds = new Set(data.gems.filter((g) => samples.some((t) => has(t, g.name))).flatMap((g) => g.kinds));
    for (const k of ["skill", "support", "awakened", "transfigured", "vaal"]) assert.ok(kinds.has(k as never), `no ${k} gem in the fixtures`);
  });

  test("a gem pick finds the items that carry that name line and no others", () => {
    for (const g of data.gems) {
      const q = compileGems(data, state({ gems: [g.id] })).query;
      for (const t of samples) assert.equal(matches(q, t), has(t, g.name), `${g.name} ${q}:\n${t}`);
    }
  });

  test("several picks find any of them", () => {
    const picked = data.gems.filter((g) => ["Cleave of Rage", "Awakened Enhance Support", "Frostbolt"].includes(g.name));
    assert.equal(picked.length, 3);
    const q = compileGems(data, state({ gems: picked.map((g) => g.id) })).query;
    for (const t of samples) assert.equal(matches(q, t), picked.some((g) => has(t, g.name)), `${q}:\n${t}`);
  });

  test("a level span matches the gem level or the required level, and max finds fully levelled gems", () => {
    for (const span of [[20, null], [21, 21], [1, 4], [null, 10], [5, 15]] as [number | null, number | null][]) {
      const q = compileGems(data, state({ level: span })).query;
      const lo = span[0] ?? 1;
      const hi = span[1] ?? data.maxLevel;
      for (const t of samples) assert.equal(matches(q, t), levels(t).some((n) => n >= lo && n <= hi), `${q}:\n${t}`);
    }
    const max = compileGems(data, state({ max: true })).query;
    for (const t of samples) assert.equal(matches(max, t), / \(Max\)$/m.test(t), `${max}:\n${t}`);
  });

  test("a quality span keeps gems inside it, counting no quality line as zero", () => {
    for (const span of [[20, null], [23, 23], [10, 15], [null, 0], [null, 12], [0, 20]] as [number | null, number | null][]) {
      const q = compileGems(data, state({ quality: span })).query;
      const lo = span[0] ?? 0;
      const hi = span[1] ?? data.maxQuality;
      for (const t of samples) assert.equal(matches(q, t), quality(t) >= lo && quality(t) <= hi, `${q}:\n${t}`);
    }
  });

  test("no filter matches items that are not gems", () => {
    assert.ok(others.length >= 100, `${others.length} other items`);
    const queries = [
      state({ gems: data.gems.slice(0, 40).map((g) => g.id) }),
      state({ level: [1, null] }),
      state({ quality: [1, null] }),
      state({ quality: [null, 5] }),
      state({ max: true }),
    ].map((s) => compileGems(data, s).query);
    for (const q of queries) for (const t of others) assert.ok(!matches(q, t), `${q}:\n${t}`);
  });

  test("the type filter shows gems of any picked kind", () => {
    const count = (kinds: GemsState["kinds"]) => data.gems.filter((g) => showGem(g, kinds)).length;
    assert.equal(count([]), data.gems.length);
    assert.ok(data.gems.every((g) => g.kinds.includes("skill") !== g.kinds.includes("support")));
    assert.ok(data.gems.filter((g) => g.kinds.includes("awakened")).every((g) => g.kinds.includes("support")));
    assert.ok(count(["awakened"]) >= 30 && count(["vaal"]) >= 30 && count(["transfigured"]) >= 100, "kind counts");
    assert.equal(count(["skill", "support"]), data.gems.length);
  });

  test("an empty page gives no query and extra text goes last", () => {
    assert.equal(compileGems(data, emptyGems()).query, "");
    assert.equal(compileGems(data, state({ custom: "x" })).query, "x");
    assert.ok(compileGems(data, state({ max: true, custom: "abc" })).query.endsWith(" abc"));
  });

  test("saved state parses back and bad input falls back", () => {
    const s = state({ gems: [data.gems[0].id], kinds: ["support", "vaal"], level: [20, null], max: true, quality: [0, 20], custom: "z" });
    assert.deepEqual(parseGems(JSON.parse(JSON.stringify(s))), s);
    assert.deepEqual(parseGems({ gems: [1], kinds: ["nope"], level: [0, "x"], quality: [-1, 2.5], max: "yes" }), emptyGems());
    assert.deepEqual(parseGems(undefined), emptyGems());
  });
});
