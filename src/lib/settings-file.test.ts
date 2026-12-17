import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { applySettings, collectSettings, groupsIn, parseSettingsFile } from "./settings-file";
import { layoutCode, readLayoutCode } from "./layout-code";
import type { Node } from "./layout";

class MemoryStore {
  map = new Map<string, string>();
  getItem(k: string) {
    return this.map.get(k) ?? null;
  }
  setItem(k: string, v: string) {
    this.map.set(k, v);
  }
  removeItem(k: string) {
    this.map.delete(k);
  }
}

const customPage = { id: "p1", title: "Mapping", root: { split: "row", sizes: [0.6, 0.4], children: [{ stack: ["view.tree"], active: 0 }, { stack: ["view.items"], active: 0 }] } };

function source() {
  const store = new MemoryStore();
  store.setItem("pob-redux:ui", JSON.stringify({ theme: "abyss", font: "custom", fontName: "Fira Sans", fontCopy: "abc.ttf", customLayout: true, treeGpu: false, hiddenTabs: ["notes"] }));
  store.setItem("pob-redux:stats-order", JSON.stringify(["life", "mana"]));
  store.setItem("pob-redux:builds-view", "community");
  store.setItem("pob-redux:regex:poe2", JSON.stringify([{ name: "maps", text: "abc" }]));
  store.setItem("pob-redux:mcp", JSON.stringify({ token: "secret" }));
  store.setItem("pob-redux:characters", JSON.stringify(["someone"]));
  const layouts = { poe2: JSON.stringify({ version: 1, pages: [customPage], torn: ["p1"] }), poe1: null };
  return { store, layouts };
}

describe("settings file", () => {
  test("leaves out sign-ins, characters and machine-only values", () => {
    const { store, layouts } = source();
    const text = JSON.stringify(collectSettings(store, layouts, "0.9.33"));
    assert.ok(!text.includes("secret"));
    assert.ok(!text.includes("someone"));
    assert.ok(!text.includes("treeGpu"));
    assert.ok(!text.includes("abc.ttf"));
  });

  test("a custom font is named but this machine keeps its own", () => {
    const { store, layouts } = source();
    const file = parseSettingsFile(JSON.stringify(collectSettings(store, layouts)))!;
    assert.equal(file.groups.appearance?.customFont, "Fira Sans");
    const target = new MemoryStore();
    target.setItem("pob-redux:ui", JSON.stringify({ font: "system", theme: "dark" }));
    applySettings(file, ["appearance"], target);
    const ui = JSON.parse(target.getItem("pob-redux:ui")!);
    assert.equal(ui.font, "system");
    assert.equal(ui.theme, "abyss");
  });

  test("a round trip restores every chosen group and only those", () => {
    const { store, layouts } = source();
    const file = parseSettingsFile(JSON.stringify(collectSettings(store, layouts)))!;
    assert.deepEqual(groupsIn(file), ["layouts", "appearance", "panels", "build", "hotkeys", "regex"]);
    const target = new MemoryStore();
    target.setItem("pob-redux:ui", JSON.stringify({ theme: "dark", treeGpu: true }));
    target.setItem("pob-redux:regex:poe2", "[]");
    target.setItem("pob-redux:calcs-section-open", JSON.stringify({ a: true }));
    const out = applySettings(file, ["layouts", "panels"], target);
    const ui = JSON.parse(target.getItem("pob-redux:ui")!);
    assert.equal(ui.customLayout, true);
    assert.deepEqual(ui.hiddenTabs, ["notes"]);
    assert.equal(ui.theme, "dark");
    assert.equal(ui.treeGpu, true);
    assert.equal(target.getItem("pob-redux:stats-order"), JSON.stringify(["life", "mana"]));
    assert.equal(target.getItem("pob-redux:builds-view"), "community");
    assert.equal(target.getItem("pob-redux:calcs-section-open"), null);
    assert.equal(target.getItem("pob-redux:regex:poe2"), "[]");
    assert.equal(out.poe2?.pages[0].title, "Mapping");
    assert.deepEqual(out.poe2?.torn, []);
    assert.ok(out.poe1 && out.poe1.pages.length > 0);
  });

  test("rejects other JSON and keys outside each group", () => {
    assert.equal(parseSettingsFile("{}"), null);
    assert.equal(parseSettingsFile("not json"), null);
    assert.equal(parseSettingsFile(JSON.stringify({ format: "pob-redux-settings", version: 2, groups: { panels: {} } })), null);
    const file = parseSettingsFile(
      JSON.stringify({ format: "pob-redux-settings", version: 1, groups: { panels: { storage: { "pob-redux:mcp": { token: "x" }, "pob-redux:stats-order": ["life"] } } } }),
    )!;
    assert.deepEqual(file.groups.panels?.storage, { "pob-redux:stats-order": ["life"] });
    const target = new MemoryStore();
    applySettings(file, ["panels"], target);
    assert.equal(target.getItem("pob-redux:mcp"), null);
  });
});

describe("layout code", () => {
  const root: Node = { split: "column", sizes: [0.3333333, 0.6666667], children: [{ stack: ["view.tree", "view.items"], active: 1 }, { stack: ["view.calcs"], active: 0 }] };

  test("round trips a page from text around it", async () => {
    const code = await layoutCode({ title: "Leveling", root });
    assert.match(code, /^pobredux-layout:[zj][A-Za-z0-9_-]+$/);
    const page = await readLayoutCode(`look at this: ${code} thanks`);
    assert.equal(page?.title, "Leveling");
    assert.deepEqual(page?.root, { split: "column", sizes: [0.333, 0.667], children: [{ stack: ["view.tree", "view.items"], active: 1 }, { stack: ["view.calcs"], active: 0 }] });
  });

  test("rejects text that is not a layout code", async () => {
    assert.equal(await readLayoutCode("hello"), null);
    assert.equal(await readLayoutCode("pobredux-layout:zAAAA"), null);
    const empty = await layoutCode({ title: "x", root: { stack: [], active: 0 } });
    assert.equal(await readLayoutCode(empty), null);
  });
});
