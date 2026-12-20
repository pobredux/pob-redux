import { test } from "node:test";
import { strict as assert } from "node:assert";
import { plannerIssues, previewRequest, importSource, readAttribution, sourceAttribution, withAttribution, type BuildSource } from "./build-source";
import { ALLOWED, CORE } from "./ai/allowed";

const source: BuildSource = { title: "RF Chief League Start (Best)", author: "Pohx", url: "https://www.pohx.net/", catalogue: "https://www.pohx.net/", buildUrl: "https://pobb.in/cYgy70giDjbo" };

test("source reader is available to both assistant tool paths without enabling build replacement", () => {
  assert(ALLOWED.has("read_build_source"));
  assert(!CORE.has("read_build_source"));
  assert(!ALLOWED.has("load_build"));
});

test("import waits for the existing guarded load and only then carries attribution", async () => {
  const calls: string[] = [];
  let allow = false;
  const io = {
    exportCode: async (url: string) => { assert.equal(url, source.buildUrl); calls.push("export"); return "actual-export"; },
    inspect: async () => { calls.push("preview"); return { game: "poe1" }; },
    game: () => "poe1",
    load: async () => { calls.push("guarded load"); return allow; },
    annotate: async (s: BuildSource) => { assert.deepEqual(s, source); calls.push("notes"); },
  };
  assert.equal(await importSource(source, undefined, io), null);
  assert.deepEqual(calls, ["export", "preview", "guarded load"]);
  allow = true;
  const provenance = await importSource(source, undefined, io);
  assert.deepEqual(provenance, source);
  assert.deepEqual(calls.slice(3), ["export", "preview", "guarded load", "notes"]);
  assert(sourceAttribution(provenance!).includes(source.author));
  assert(sourceAttribution(provenance!).includes(source.catalogue));
  assert(sourceAttribution(provenance!).includes(source.buildUrl));
  assert.equal(sourceAttribution({ ...source, catalogue: source.buildUrl }).split(source.buildUrl).length, 2);
});

test("browser handoff is inspected before loading; wrong-game exports never reach the guard", async () => {
  let loads = 0;
  const io = {
    exportCode: async () => { throw new Error("browser handoff must not download"); },
    inspect: async (code: string) => { assert.equal(code, "pasted-export"); return { game: "poe2" }; },
    game: () => "poe1",
    load: async () => { loads++; return true; },
    annotate: async () => { throw new Error("nothing was imported"); },
  };
  await assert.rejects(importSource(source, " pasted-export ", io), /source_wrong_game/);
  assert.equal(loads, 0);
});

test("the active game is rechecked after an asynchronous inspection", async () => {
  let game = "poe2";
  let loads = 0;
  await assert.rejects(importSource(source, "export", {
    exportCode: async () => "unused",
    inspect: async () => { game = "poe1"; return { game: "poe2" }; },
    game: () => game,
    load: async () => { loads++; return true; },
    annotate: async () => { throw new Error("nothing was imported"); },
  }), /source_wrong_game/);
  assert.equal(loads, 0);
});

test("planner exports retain the guarded import and provenance without being treated as PoB codes", async () => {
  let allow = false;
  let loads = 0;
  const io = {
    exportCode: async () => ({ format: "planner" as const, value: "selected native export", game: "poe2" }),
    inspect: async () => { throw new Error("planner JSON is not a PoB code"); },
    game: () => "poe2",
    load: async () => { throw new Error("planner JSON must use the planner importer"); },
    loadPlanner: async () => { loads++; return allow; },
    annotate: async () => {},
  };
  assert.equal(await importSource(source, undefined, io), null);
  allow = true;
  assert.deepEqual(await importSource(source, undefined, io), source);
  assert.equal(loads, 2);
  await assert.rejects(importSource(source, undefined, { ...io, game: () => "poe1" }), /source_wrong_game/);
  assert.equal(loads, 2);
});

test("code previews never fall back to reading URLs, even for empty downloads", () => {
  for (const code of [" https://pobb.in/cYgy70giDjbo ", "", " abc-123 "]) {
    assert.deepEqual(previewRequest(source, { code }), { command: "source_inspect_code", args: { code: code.trim() } });
  }
  assert.deepEqual(previewRequest(source, { variant: "first" }), {
    command: "source_read", args: { source: source.buildUrl, variant: "first" },
  });
});

test("resolved guides read only an exact pobb.in share and keep the original guide", async () => {
  const guide = { ...source, buildUrl: "https://poebuilds.app/builds/ice-shot/" };
  const share = "https://pobb.in/MI01a3vKy0yC";
  assert.deepEqual(previewRequest(guide, { share }), { command: "source_read", args: { source: share } });
  for (const bad of ["", "https://pobb.in/x", share + "/", share + "?", share + "#", share + "\n",
    share.replace("https", "http"), share.replace(".in", ".in.evil"), share.replace(".in", ".in:443")]) {
    assert.throws(() => previewRequest(guide, { share: bad }), /source_no_export/);
  }
  const imported = await importSource(guide, undefined, {
    exportCode: async () => "export", inspect: async () => ({ game: "poe2" }),
    game: () => "poe2", load: async () => true, annotate: async () => {},
  });
  assert.equal(imported?.buildUrl, "https://poebuilds.app/builds/ice-shot/");
});

test("planner feedback lists warnings and each missing passive and skill", () => {
  const labels = {
    import_gb_unknown_passive: ({ name }: { name: string }) => `Passive: ${name}`,
    import_gb_unknown_gem: ({ name }: { name: string }) => `Gem: ${name}`,
  };
  assert.deepEqual(plannerIssues({ warnings: ["Skipped item"], missingPassives: ["A", "B"], missingSkills: ["C"] }, labels),
    ["Skipped item", "Passive: A", "Passive: B", "Gem: C"]);
  assert.deepEqual(plannerIssues({ warnings: [], missingPassives: [], missingSkills: [] }, labels), []);
});

test("the source survives save and reopen in the build's notes, and a re-import replaces it", () => {
  const notes = withAttribution("Author's own notes\n\nLevel with Fireball.", source);
  assert(notes.startsWith("Author's own notes\n\nLevel with Fireball.\n\n== Imported build source =="));
  assert.deepEqual(readAttribution(notes), source);
  const other = { ...source, author: "Someone\nElse", buildUrl: "https://pobb.in/other" };
  const again = withAttribution(`${notes}\nAdded later.`, other);
  assert.equal(again.split("== Imported build source ==").length, 2);
  assert(again.startsWith("Author's own notes\n\nLevel with Fireball.\nAdded later.\n\n== Imported build source ==\nTitle: "));
  assert.deepEqual(readAttribution(again), { ...other, author: "Someone Else" });
  assert.equal(readAttribution("Plain notes"), null);
  assert.equal(readAttribution("== Imported build source ==\nSomething: else"), null);
  assert.deepEqual(readAttribution(withAttribution("", source)), source);
});
