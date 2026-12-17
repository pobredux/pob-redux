import assert from "node:assert/strict";
import { readdirSync, readFileSync } from "node:fs";
import { describe, test } from "node:test";
import { explainItemRegexTest } from "./compiler";
import { compileUltimatum, emptyUltimatum, parseUltimatum, UNIQUE_REWARD, type UltimatumData, type UltimatumState } from "./ultimatum";
import ultimatumJson from "./data/poe1/ultimatum.json";

const data = ultimatumJson as UltimatumData;
const fixtures = new URL("./fixtures/", import.meta.url);
const items = (name: string) =>
  readFileSync(new URL(name, fixtures), "utf8")
    .replace(/\r\n/g, "\n")
    .split("\n=====\n")
    .map((s) => s.trim())
    .filter(Boolean);

const samples = items("ultimatum-poe1.txt");
const others = readdirSync(fixtures)
  .filter((f) => f.endsWith("-poe1.txt") && f !== "ultimatum-poe1.txt")
  .flatMap(items);
const matches = (query: string, text: string) => explainItemRegexTest(query, text).matched;
const state = (over: Partial<UltimatumState>): UltimatumState => ({ ...emptyUltimatum(), ...over });
const lines = (text: string) => text.split("\n").map((l) => l.trim());
const line = (text: string, label: string) => lines(text).find((l) => l.startsWith(`${label}: `))?.slice(label.length + 2) ?? "";
const reward = (text: string) => data.rewards.find((r) => line(text, "Reward") === r.name)?.id ?? UNIQUE_REWARD;
const sacrifice = (text: string) => data.sacrifices.find((x) => line(text, "Requires Sacrifice").replace(/ x\d+$/, "") === x.name)?.id;
const tiers = data.families.flatMap((f) => f.tiers);
const withLevel = (text: string, n: number) => text.replace(/^Area Level: \d+$/m, `Area Level: ${n}`);

describe("PoE1 Ultimatum", () => {
  test("the fixtures cover every challenge and the common rewards", () => {
    assert.ok(samples.length >= 15, `${samples.length} items`);
    for (const c of data.challenges) assert.ok(samples.some((t) => line(t, "Challenge") === c.name), `no ${c.name}`);
    for (const id of ["currency", "cards", UNIQUE_REWARD]) assert.ok(samples.some((t) => reward(t) === id), `no ${id} reward`);
  });

  test("every modifier on an item is a known tier", () => {
    for (const t of samples) {
      const mods = t.split("\n--------\n")[2].split("\n").filter((l) => !/^\d+% (increased|more) Monster/.test(l));
      for (const m of mods) assert.ok(tiers.some((x) => x.name === m), `unknown modifier ${m}`);
    }
  });

  test("avoiding a tier or a whole family hides the items that have it", () => {
    let checked = 0;
    for (const f of data.families) {
      for (const tier of f.tiers) {
        const q = compileUltimatum(data, state({ avoid: [tier.id] })).query;
        for (const t of samples) assert.equal(matches(q, t), !lines(t).includes(tier.name), `${q}:\n${t}`);
        checked++;
      }
      if (f.tiers.length < 2) continue;
      const q = compileUltimatum(data, state({ avoid: f.tiers.map((x) => x.id) })).query;
      assert.ok(q.includes(f.frag), q);
      for (const t of samples) assert.equal(matches(q, t), !f.tiers.some((x) => lines(t).includes(x.name)), `${q}:\n${t}`);
    }
    assert.ok(checked >= 100, `${checked} tiers`);
  });

  test("a challenge pick keeps those challenges", () => {
    for (const c of data.challenges) {
      const q = compileUltimatum(data, state({ challenges: [c.id] })).query;
      for (const t of samples) assert.equal(matches(q, t), line(t, "Challenge") === c.name, `${q}:\n${t}`);
    }
    assert.equal(compileUltimatum(data, state({ challenges: data.challenges.map((c) => c.id) })).query, "");
  });

  test("a skipped challenge hides those items and shares the avoid term", () => {
    for (const c of data.challenges) {
      const q = compileUltimatum(data, state({ skip: [c.id] })).query;
      for (const t of samples) assert.equal(matches(q, t), line(t, "Challenge") !== c.name, `${q}:\n${t}`);
    }
    const both = compileUltimatum(data, state({ skip: [data.challenges[0].id], avoid: [tiers[0].id] })).query;
    assert.equal(both.split("!").length, 2, both);
    const three = data.challenges.slice(0, 3).map((c) => c.id);
    const q = compileUltimatum(data, state({ challenges: three })).query;
    assert.ok(q.includes("!"), q);
    for (const t of samples) assert.equal(matches(q, t), three.some((id) => data.challenges.find((c) => c.id === id)!.name === line(t, "Challenge")), `${q}:\n${t}`);
    assert.deepEqual(parseUltimatum({ challenges: ["Survival"], skip: ["Survival", "Conquer"] }).skip, ["Conquer"]);
  });

  test("rewards and sacrifices find the items that give or need them", () => {
    const picks: string[][] = [["currency"], ["cards"], [UNIQUE_REWARD], ["currency", "cards"], ["currency", UNIQUE_REWARD], ["cards", UNIQUE_REWARD]];
    for (const pick of picks) {
      const q = compileUltimatum(data, state({ rewards: pick })).query;
      for (const t of samples) assert.equal(matches(q, t), pick.includes(reward(t)), `${pick} ${q}:\n${t}`);
    }
    const used = [...new Set(samples.map(sacrifice).filter((x): x is string => !!x))];
    assert.ok(used.length >= 3, `${used.length} sacrifices in the fixtures`);
    for (const id of used) {
      const q = compileUltimatum(data, state({ sacrifices: [id] })).query;
      for (const t of samples) assert.equal(matches(q, t), sacrifice(t) === id, `${id} ${q}:\n${t}`);
      const withUnique = compileUltimatum(data, state({ sacrifices: [id], rewards: [UNIQUE_REWARD] })).query;
      for (const t of samples) assert.equal(matches(withUnique, t), sacrifice(t) === id || reward(t) === UNIQUE_REWARD, `${id} + unique ${withUnique}:\n${t}`);
      const withCards = compileUltimatum(data, state({ sacrifices: [id], rewards: ["currency", "cards"] })).query;
      for (const t of samples) assert.equal(matches(withCards, t), sacrifice(t) === id || reward(t) === "cards", `${id} + cards ${withCards}:\n${t}`);
    }
  });

  test("sacrifice amounts keep only those amounts", () => {
    const base = samples.find((t) => reward(t) === "currency")!;
    const counted = data.sacrifices.filter((x) => x.amounts);
    assert.ok(counted.length >= 10, `${counted.length} sacrifices with amounts`);
    const made = counted.flatMap((x) => x.amounts!.map((a) => ({ id: x.id, n: a.n, text: base.replace(/^Requires Sacrifice: .*$/m, `Requires Sacrifice: ${x.name} x${a.n}`) })));
    const amountOf = (t: string) => Number(/ x(\d+)$/.exec(line(t, "Requires Sacrifice"))?.[1] ?? 0);
    for (const x of counted) {
      const all = x.amounts!.map((a) => a.n);
      for (const pick of [[all[0]], [all.at(-1)!], all.slice(0, 2), all]) {
        const q = compileUltimatum(data, state({ sacrifices: [x.id], amounts: { [x.id]: pick } })).query;
        for (const m of made) assert.equal(matches(q, m.text), m.id === x.id && pick.includes(m.n), `${x.name} ${pick} ${q}: ${m.id} x${m.n}`);
        for (const t of samples) assert.equal(matches(q, t), sacrifice(t) === x.id && pick.includes(amountOf(t)), `${x.name} ${pick} ${q}:\n${t}`);
      }
    }
  });

  test("an area level span keeps the items inside it", () => {
    const pool = samples.flatMap((t) => [70, 79, 80, 83, 84].map((n) => withLevel(t, n)));
    for (const span of [[80, null], [83, null], [null, 79], [80, 83]] as [number | null, number | null][]) {
      const q = compileUltimatum(data, state({ level: span })).query;
      for (const t of pool) {
        const n = Number(line(t, "Area Level"));
        assert.equal(matches(q, t), n >= (span[0] ?? 1) && n <= (span[1] ?? Infinity), `${q}:\n${t}`);
      }
    }
  });

  test("no filter matches items that are not Ultimatums", () => {
    assert.ok(others.length >= 60, `${others.length} other items`);
    const queries = [
      state({ avoid: [tiers[0].id] }),
      state({ rewards: [UNIQUE_REWARD] }),
      state({ rewards: ["currency"] }),
      state({ challenges: [data.challenges[0].id] }),
      state({ level: [1, null] }),
    ].map((s) => compileUltimatum(data, s).query);
    for (const q of queries) for (const t of others) assert.ok(!matches(q, t), `${q}:\n${t}`);
  });

  test("an empty page gives no query and extra text goes last", () => {
    assert.equal(compileUltimatum(data, emptyUltimatum()).query, "");
    assert.equal(compileUltimatum(data, state({ custom: "x" })).query, "x");
    assert.ok(compileUltimatum(data, state({ rewards: ["cards"], custom: "abc" })).query.endsWith(" abc"));
  });

  test("saved state parses back and bad input falls back", () => {
    const s = state({ level: [80, null], challenges: ["Survival"], rewards: ["currency"], sacrifices: [data.sacrifices[0].id], avoid: [tiers[0].id], custom: "z" });
    assert.deepEqual(parseUltimatum(JSON.parse(JSON.stringify(s))), s);
    assert.deepEqual(parseUltimatum({ level: ["x"], challenges: [1], rewards: null, custom: 3 }), emptyUltimatum());
    assert.deepEqual(parseUltimatum(undefined), emptyUltimatum());
  });
});
