import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { defaultLayout, dropModule, edgeModule, holds, minSize, modules, normalize, parseLayout, removeModule, showsItem, touches, viewOf, type Node, type Page } from "./layout";

const tree: Node = { stack: ["view.tree"], active: 0 };

describe("dropModule", () => {
  test("an edge drop splits the target stack on that side", () => {
    const root = dropModule({ stack: ["view.tree", "view.items"], active: 0 }, "view.items", [], "right");
    assert.deepEqual(root, { split: "row", sizes: [0.5, 0.5], children: [tree, { stack: ["view.items"], active: 0 }] });
  });

  test("a drop beside a stack in a same-direction split adds a sibling instead of nesting", () => {
    const start: Node = { split: "row", sizes: [0.5, 0.5], children: [tree, { stack: ["view.items"], active: 0 }] };
    const root = dropModule({ ...start, children: [...start.children, { stack: ["view.calcs"], active: 0 }], sizes: [0.4, 0.4, 0.2] }, "view.calcs", [0], "left");
    assert.ok(!("stack" in root));
    assert.deepEqual(modules(root), ["view.calcs", "view.tree", "view.items"]);
    assert.deepEqual(root.sizes.map((s) => Math.round(s * 100)), [25, 25, 50]);
  });

  test("a centre drop stacks the module and shows it", () => {
    const start: Node = { split: "column", sizes: [0.5, 0.5], children: [tree, { stack: ["view.items"], active: 0 }] };
    assert.deepEqual(dropModule(start, "view.items", [0], "center"), { stack: ["view.tree", "view.items"], active: 1 });
  });

  test("dropping a lone module on its own stack changes nothing", () => {
    assert.equal(dropModule(tree, "view.tree", [], "left"), tree);
  });

  test("an empty page takes the module whatever the zone", () => {
    assert.deepEqual(dropModule({ stack: [], active: 0 }, "view.notes", [], "top"), { stack: ["view.notes"], active: 0 });
  });
});

describe("normalize", () => {
  test("unwraps one-child splits and flattens same-direction nesting", () => {
    const nested: Node = {
      split: "row",
      sizes: [1, 1],
      children: [
        { split: "row", sizes: [1, 3], children: [tree, { stack: ["view.items"], active: 0 }] },
        { split: "column", sizes: [1], children: [{ stack: ["view.calcs"], active: 5 }] },
      ],
    };
    assert.deepEqual(normalize(nested), {
      split: "row",
      sizes: [0.125, 0.375, 0.5],
      children: [tree, { stack: ["view.items"], active: 0 }, { stack: ["view.calcs"], active: 0 }],
    });
  });

  test("removing the last module leaves an empty page", () => {
    assert.deepEqual(removeModule(tree, "view.tree"), { stack: [], active: 0 });
  });
});

describe("parseLayout", () => {
  test("bad or empty input gives the default tabs", () => {
    assert.deepEqual(parseLayout("not json"), defaultLayout());
    assert.deepEqual(parseLayout(JSON.stringify({ pages: [] })), defaultLayout());
  });

  test("drops unknown modules, duplicate modules and bad ids", () => {
    const text = JSON.stringify({
      pages: [
        { id: "mapping", title: " Mapping ", root: { split: "row", children: [{ stack: ["view.tree", "view.bogus"] }, { stack: ["view.tree", "view.items"] }] } },
        { id: "Bad Id", root: { stack: ["view.notes"] } },
      ],
      torn: ["mapping", "gone"],
    });
    assert.deepEqual(parseLayout(text), {
      version: 1,
      pages: [{ id: "mapping", title: "Mapping", root: { split: "row", sizes: [0.5, 0.5], children: [tree, { stack: ["view.items"], active: 0 }] } }],
      torn: ["mapping"],
    });
  });

  test("keeps section modules of known tabs and drops unknown owners and sections", () => {
    const text = JSON.stringify({
      pages: [{ id: "mix", root: { stack: ["overview.gear", "calcs.HitDamage", "optimise.review", "sidebar.resistances", "overview.bogus", "optimise.bogus", "sidebar.bogus", "nothing.gear", "overview", "calcs.a b"] } }],
    });
    assert.deepEqual(parseLayout(text).pages[0].root, { stack: ["overview.gear", "calcs.HitDamage", "optimise.review", "sidebar.resistances"], active: 0 });
  });

  test("moves the old Optimize tab into Tools", () => {
    const text = JSON.stringify({ pages: [{ id: "optimise", preset: "optimise", root: { stack: ["view.optimise", "optimise.gear"] } }] });
    assert.deepEqual(parseLayout(text).pages, [{ id: "optimise", preset: "tools", root: { stack: ["view.tools", "optimise.gear"], active: 0 } }]);
  });

  test("keeps the whole sidebar as a module", () => {
    const text = JSON.stringify({ pages: [{ id: "side", root: { stack: ["sidebar.panel", "view.tree"] } }] });
    assert.deepEqual(modules(parseLayout(text).pages[0].root), ["sidebar.panel", "view.tree"]);
  });

  test("keeps hidden pages but never hides every docked page", () => {
    const one = (id: string, hidden: boolean) => ({ id, hidden, root: { stack: [`view.${id}`] } });
    const kept = parseLayout(JSON.stringify({ pages: [one("tree", true), one("items", false)] }));
    assert.deepEqual(kept.pages.map((p) => p.hidden ?? false), [true, false]);
    const all = parseLayout(JSON.stringify({ pages: [one("tree", true), one("items", true), one("notes", true)], torn: ["tree"] }));
    assert.deepEqual(all.pages.map((p) => p.hidden ?? false), [true, false, true]);
  });
});

describe("edgeModule", () => {
  test("puts a module along the page's right edge, beside everything else", () => {
    const start: Node = { split: "column", sizes: [0.5, 0.5], children: [tree, { stack: ["view.items"], active: 0 }] };
    const root = edgeModule(start, "view.notes", "right");
    assert.ok(!("stack" in root) && root.split === "row");
    assert.deepEqual(root.children[0], start);
    assert.deepEqual(root.children[1], { stack: ["view.notes"], active: 0 });
    assert.deepEqual(root.sizes, [0.5, 0.5]);
  });

  test("gives the new module an equal share of a split that runs the same way", () => {
    const start: Node = { split: "row", sizes: [0.75, 0.25], children: [tree, { stack: ["view.items"], active: 0 }] };
    const root = edgeModule(start, "view.notes", "right");
    assert.ok(!("stack" in root) && root.children.length === 3);
    assert.deepEqual(root.sizes.map((s) => Math.round(s * 1000) / 1000), [0.5, 0.167, 0.333]);
  });

  test("moves a module that is already on the page instead of copying it", () => {
    const start: Node = { split: "row", sizes: [0.5, 0.5], children: [tree, { stack: ["view.items"], active: 0 }] };
    assert.deepEqual(modules(edgeModule(start, "view.tree", "bottom")), ["view.items", "view.tree"]);
  });

  test("fills an empty page", () => {
    assert.deepEqual(edgeModule({ stack: [], active: 0 }, "view.notes", "left"), { stack: ["view.notes"], active: 0 });
  });
});

describe("viewOf and touches", () => {
  test("a section belongs to its tab and a sidebar card to none", () => {
    assert.equal(viewOf("view.tree"), "tree");
    assert.equal(viewOf("overview.gear"), "overview");
    assert.equal(viewOf("calcs.Crit"), "calcs");
    assert.equal(viewOf("sidebar.offence"), null);
  });

  test("a page touches a tab when it shows the tab whole or one of its sections", () => {
    const page: Page = { id: "p", root: { stack: ["overview.gear", "view.tree"], active: 0 } };
    assert.equal(touches(page, "overview"), true);
    assert.equal(holds(page, "overview"), false);
    assert.equal(touches(page, "tree"), true);
    assert.equal(touches(page, "calcs"), false);
  });
});

test("minSize adds widths along a row and takes the widest across a column", () => {
  const root: Node = { split: "row", sizes: [0.5, 0.5], children: [tree, { split: "column", sizes: [0.5, 0.5], children: [{ stack: ["view.notes"], active: 0 }, { stack: ["view.items"], active: 0 }] }] };
  assert.equal(minSize(root, "row"), 360 + 720);
  assert.equal(minSize(root, "column"), 480);
});

test("a section is narrower than its whole tab", () => {
  assert.equal(minSize({ stack: ["overview.defences"], active: 0 }, "row"), 300);
  assert.equal(minSize({ stack: ["overview.hero", "overview.gear"], active: 0 }, "row"), 420);
});

test("an item opens on a page that holds the Item database card", () => {
  const page = (id: string): Page => ({ id: "p", root: { stack: [id], active: 0 } });
  assert.equal(viewOf("items.slots"), "items");
  assert.equal(showsItem(page("items.database")), true);
  assert.equal(showsItem(page("items.equipment")), false);
});

test("a saved page keeps Items cards and drops an unknown one", () => {
  const text = JSON.stringify({ pages: [{ id: "p", root: { stack: ["items.equipment", "items.slots", "items.nope"], active: 0 } }] });
  assert.deepEqual(modules(parseLayout(text).pages[0].root), ["items.equipment", "items.slots"]);
});
