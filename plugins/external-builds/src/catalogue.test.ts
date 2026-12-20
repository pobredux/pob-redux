import { test } from "node:test";
import assert from "node:assert/strict";
import { manualBuild, fromSite } from "./catalogue";
import { cached, searchWords, pageCards, mergeFeeds, updateFeed, classify } from "./feeds";

test("share links use the reader; unknown sites are browser-only and retain credit", () => {
  for (const path of ["pobb.in/a_B-9", "pob.codes/b/abc", "poe2db.tw/pob/abc", "poedb.tw/pob/abc", "pastebin.com/xyz", "pastebinp.com/abc", "rentry.co/abc", "maxroll.gg/poe/pob/abc", "poe.ninja/poe2/pob/abc", "poe.ninja/pob/abc", "poe2.ninja/pob/abc"]) {
    assert.equal(fromSite(`https://${path}`).provider, "share");
  }
  for (const host of ["pobb.in.example.org", "pobarchives.com"]) {
    const card = fromSite(`https://${host}/pob/abc#tracking`);
    assert.equal(card.provider, "browser");
    assert.equal(card.buildUrl, `https://${host}/pob/abc`);
  }
  for (const url of ["http://example.org/a", "https://127.0.0.1/a", "https://localhost/x", "https://x@example.org/a", "https://example.org/a?key=x", "https://example.org:123/a"]) assert.throws(() => fromSite(url));
});

const builds = [
  { title: "RF Chief League Start (Best)", author: "Pohx", url: "https://www.pohx.net/", catalogue: "https://www.pohx.net/", buildUrl: "https://pobb.in/cYgy70giDjbo" },
  { title: "3.19 · Elementalist · Lightning Conduit · Basic Starter", author: "Ruetoo", url: "https://gist.github.com/Quantrik/fa28c91162b907b74951d359b8aba307", catalogue: "Quantrik 3.19", buildUrl: "https://pobb.in/Ol4vcjp6bBun" },
];
test("catalogues merge equivalent links and mark additions and edits only after a baseline", () => {
  const first = updateFeed(undefined, builds, 100);
  assert.equal(first.items[0].change, undefined);
  const next = updateFeed(first, [{ ...builds[0], title: "Changed" }, builds[1], { ...builds[0], buildUrl: "https://pobb.in/new" }], 200);
  assert.deepEqual(next.items.map(b => b.change), ["updated", undefined, "new"]);
  assert.equal(mergeFeeds({ pohx: next, quantrik: first }).length, 3);
  assert.equal(mergeFeeds({ pohx: next, quantrik: first }, ["quantrik"])[0].provider, "quantrik");
  assert.equal(mergeFeeds({ pohx: next, quantrik: first }, ["missing", "quantrik", "pohx"])[0].provider, "quantrik");
  const tagged = updateFeed(undefined, [{ ...builds[0], patch: "3.19" }], 100);
  assert.equal(updateFeed(tagged, builds, 200).items[0].change, "updated");
  assert.equal(classify(builds[1], [{ name: "Witch", ascendancies: ["Elementalist"] }]).className, "Witch");
});

test("an explicit archive ascendancy wins over an overlapping current name", () => {
  const row = { ...builds[0], className: "Witch", ascendancy: "Abyssal Lich", title: "Comet · Abyssal Lich" };
  assert.equal(classify(row, [{ name: "Witch", ascendancies: ["Lich"] }]).ascendancy, "Abyssal Lich");
});

test("Turkish and English game names match the same card", () => {
  const labels = ["Kuyruklu Yıldızı", "Comet", "Cadı", "Witch"];
  assert(searchWords(labels, "KUYRUKLU YILDIZI cadı"));
  assert(searchWords(labels, "comet witch"));
  assert(!searchWords(labels, "Comet ranger"));
});

test("large catalogues paginate without losing or doubling entries", () => {
  const cards = Array.from({ length: 345 }, (_, i) => ({ ...builds[0], provider: "vault2", title: String(i) }));
  const first = pageCards(cards, 0);
  assert.equal(first.items.length, 36);
  assert.equal(first.pages, 10);
  assert.deepEqual(Array.from({ length: first.pages }, (_, i) => pageCards(cards, i).items).flat(), cards);
  assert.equal(pageCards(cards.slice(0, 1), 9).page, 0);
  assert.deepEqual(pageCards([], 0).items, []);
});

test("manual links stay within the chosen provider and PoE2", () => {
  assert.equal(manualBuild("mobalytics", "https://mobalytics.gg/poe-2/builds/fubgun-spear-deadeye").author, "mobalytics.gg");
  assert.equal(manualBuild("maxroll", "https://maxroll.gg/poe2/build-guides/lightning-arrow-deadeye").buildUrl, "https://maxroll.gg/poe2/build-guides/lightning-arrow-deadeye");
  for (const url of [
    "https://maxroll.gg.evil.org/poe2/planner/a", "https://user@maxroll.gg/poe2/planner/a",
    "http://maxroll.gg/poe2/planner/a", "https://maxroll.gg:444/poe2/planner/a",
    "https://maxroll.gg/poe/planner/a", "https://maxroll.gg/poe2/planner/a/extra",
    "https://maxroll.gg/poe2/planner/a?url=http://localhost", "https://mobalytics.gg/poe-2/builds/fubgun-spear-deadeye",
  ]) assert.throws(() => manualBuild("maxroll", url), Error, url);
});

const release = "https://github.com/lifan-builds/poe2brain/releases/tag/build-index";
const providers: [string, string, string, boolean?][] = [
  ["pohx", "https://pohx.net/", builds[0].buildUrl],
  ["quantrik", builds[1].url, builds[1].buildUrl],
  ["poe2brain", release, "https://poe2brain.clifan.com/guides/example-1/PoB2_ShareCode.txt"],
  ["app1", "https://poebuilds.app/sitemap.xml", "https://poebuilds.app/poe1/builds/fire-trap/", true],
  ["app2", "https://poebuilds.app/sitemap.xml", "https://poebuilds.app/builds/ice-shot/", true],
  ["vault1", "https://www.poe-vault.com/guides/builds-for-path-of-exile", "https://www.poe-vault.com/guides/toxic-rain-buildguide", true],
  ["vault2", "https://www.poe2vault.com/sitemaps/builds.xml", "https://www.poe2vault.com/builds/conquerors-1-0-amazon-twister", true],
];

test("cache accepts native feed routes only for their own provider and validates metadata", () => {
  const previous = Object.getOwnPropertyDescriptor(globalThis, "localStorage");
  let raw = "";
  Object.defineProperty(globalThis, "localStorage", { configurable: true, value: { getItem: () => raw } });
  try {
    for (const [id, catalogue, buildUrl, guideOnly] of providers) {
      const row = { title: "Guide", author: "Creator", url: guideOnly ? buildUrl : catalogue, catalogue, buildUrl,
        guideOnly, change: "updated", className: "Witch", ascendancy: "Lich", league: "Standard", patch: "0.5", skill: "Comet" };
      raw = JSON.stringify({ fetched: 100, items: [row] });
      assert.deepEqual(cached(id), JSON.parse(raw), id);
      for (const [other] of providers) if (id !== other) assert.equal(cached(other), undefined, other);
      assert.equal(cached("unknown"), undefined);
      for (const bad of [null, { title: 1 }, { author: [] }, { url: [row.url] }, { buildUrl: [buildUrl] },
        { url: "https://evil.example/" }, { catalogue: "https://evil.example/" }, { catalogue: null },
        { buildUrl: buildUrl + "#" }, { buildUrl: buildUrl.replace("https://", "https://user@") },
        { buildUrl: buildUrl.replace("https://", "http://") }, { guideOnly: !guideOnly }, { guideOnly: "true" },
        { change: "wrong" }, { skill: {} }, { patch: 3 }, { className: [] }, { ascendancy: null }, { league: true }]) {
        raw = JSON.stringify({ fetched: 100, items: [row, bad && { ...row, ...bad }] });
        assert.equal(cached(id), undefined, `${id}: ${JSON.stringify(bad)}`);
      }
    }
  } finally {
    if (previous) Object.defineProperty(globalThis, "localStorage", previous);
    else Reflect.deleteProperty(globalThis, "localStorage");
  }
});
