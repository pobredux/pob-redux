import assert from "node:assert/strict";
import { test } from "node:test";
import { creditedNotes, creditFor, readAttribution, shareAllowed, sourceAttribution, withAttribution } from "./build-source";

const source = { title: "Lightning Arrow Deadeye", author: "", site: "Maxroll", url: "https://maxroll.gg/poe2/build-guides/lightning-arrow-deadeye", buildUrl: "https://pobb.in/AbCdEfGhIjKl" };

test("the credit block survives a round trip and keeps the user's notes", () => {
  const notes = withAttribution("Author's own notes\n\nLevel with Fireball.", source);
  assert.equal(notes, `Author's own notes\n\nLevel with Fireball.\n\n== Based on ==\nTitle: Lightning Arrow Deadeye\nSite: Maxroll\nPage: ${source.url}\nBuild: ${source.buildUrl}`);
  assert.deepEqual(readAttribution(notes), source);
  assert.deepEqual(readAttribution(withAttribution("", source)), source);
});

test("the block matches the one the assistant's load_build writes", () => {
  assert.equal(withAttribution("", creditFor("https://pobb.in/x#top", { site: "pobb.in" })!), "== Based on ==\nSite: pobb.in\nPage: https://pobb.in/x\nBuild: https://pobb.in/x");
});

test("a known author gets its own line beside the site", () => {
  const notes = withAttribution("", { ...source, author: "Palsteron" });
  assert.ok(notes.includes("\nAuthor: Palsteron\nSite: Maxroll\n"));
  assert.equal(readAttribution(notes)?.author, "Palsteron");
});

test("re-sharing keeps the original credit", () => {
  const shared = `${withAttribution("Mine", source)}\nAdded later.`;
  const again = withAttribution(shared, creditFor("https://pobb.in/Zz", { site: "pobb.in" })!);
  assert.equal(again, shared);
  assert.deepEqual(readAttribution(again), source);
});

test("notes without a block have no credit", () => {
  assert.equal(readAttribution("Plain notes"), null);
  assert.equal(readAttribution("== Based on ==\nSomething: else"), null);
  assert.equal(readAttribution("== Based on ==\nAuthor: Someone"), null);
  assert.ok(withAttribution("== Based on ==\nSomething: else", source).endsWith(`\n\n== Based on ==\nTitle: Lightning Arrow Deadeye\nSite: Maxroll\nPage: ${source.url}\nBuild: ${source.buildUrl}`));
});

test("credit comes from links only", () => {
  assert.equal(creditFor("eNrtfdty2zgS6Hu-", { site: "pobb.in" }), null);
  assert.equal(creditFor("<PathOfBuilding2>", { site: "pobb.in" }), null);
  assert.deepEqual(creditFor(" https://pobb.in/AbCdEfGhIjKl#top ", { site: "pobb.in" }), {
    title: "", author: "", site: "pobb.in", url: "https://pobb.in/AbCdEfGhIjKl", buildUrl: "https://pobb.in/AbCdEfGhIjKl",
  });
  assert.deepEqual(creditFor("https://mobalytics.gg/poe-2/builds/x", { site: "Mobalytics", title: "Act 1 - X", buildUrl: "eNrtfdty2zgS6Hu-" }), {
    title: "Act 1 - X", author: "", site: "Mobalytics", url: "https://mobalytics.gg/poe-2/builds/x", buildUrl: "",
  });
});

test("Share reads the credit back from the notes", () => {
  const credit = readAttribution(withAttribution("", creditFor("https://pastebin.com/abc", { site: "Pastebin.com" })!));
  assert.equal(sourceAttribution(credit!), "Pastebin.com · https://pastebin.com/abc");
  assert.equal(sourceAttribution(source), `Lightning Arrow Deadeye (Maxroll) · ${source.url}`);
  assert.equal(sourceAttribution({ ...source, author: "Palsteron" }), `Lightning Arrow Deadeye by Palsteron (Maxroll) · ${source.url}`);
});

test("sharing or updating a credited build needs the tick and the credit in its notes", () => {
  assert.equal(shareAllowed(null, false), true);
  assert.equal(shareAllowed(source, false), false);
  assert.equal(shareAllowed(source, true), true);
  const line = `Based on ${sourceAttribution(source)}`;
  assert.equal(creditedNotes("How to play", source, line), `${line}\n\nHow to play`);
  assert.equal(creditedNotes("", source, line), line);
  assert.equal(creditedNotes(`Guide: ${source.url}`, source, line), `Guide: ${source.url}`);
  assert.equal(creditedNotes("x".repeat(2000), source, line).length, 2000);
});
