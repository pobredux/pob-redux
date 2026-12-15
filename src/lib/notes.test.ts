import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { parseNotes, type NoteSpan } from "./notes";

const plain = (spans: NoteSpan[]) => spans.map((s) => s.text).join("");

describe("parseNotes", () => {
  test("keeps every line, blank ones included", () => {
    const blocks = parseNotes("one\n\n\ntwo");
    assert.deepEqual(blocks.map((b) => b.kind), ["line", "line", "line", "line"]);
    assert.equal(blocks[1].kind === "line" && blocks[1].spans.length, 0);
  });

  test("reads headings, lists, tables, fences and rules", () => {
    const blocks = parseNotes("# Title\n- a\n  - b\n2. c\n| Gem | Level |\n|---|--:|\n| Arc | 20 |\n```\n^7raw\n```\n---");
    assert.deepEqual(blocks.map((b) => b.kind), ["h", "list", "table", "pre", "rule"]);
    const [h, list, table, pre] = blocks;
    assert.ok(h.kind === "h" && h.level === 1 && plain(h.spans) === "Title");
    assert.ok(list.kind === "list");
    assert.deepEqual(list.items.map((i) => [i.marker, i.depth, plain(i.spans)]), [["•", 0, "a"], ["•", 1, "b"], ["2.", 0, "c"]]);
    assert.ok(table.kind === "table");
    assert.deepEqual(table.head.map(plain), ["Gem", "Level"]);
    assert.deepEqual(table.rows.map((r) => r.map(plain)), [["Arc", "20"]]);
    assert.ok(pre.kind === "pre" && pre.text === "^7raw");
  });

  test("a pipe line without a separator row stays text", () => {
    assert.deepEqual(parseNotes("| a | b |\n| c | d |").map((b) => b.kind), ["line", "line"]);
  });

  test("a colour code carries across lines and into markup", () => {
    const blocks = parseNotes("^xAF6025# Unique\n**bold** text\n^7- back");
    const [h, line, list] = blocks;
    assert.ok(h.kind === "h" && line.kind === "line" && list.kind === "list");
    assert.equal(h.spans[0].kind !== "link" && h.spans[0].color, "var(--c-unique)");
    assert.deepEqual(line.spans.map((s) => [s.kind, s.text, s.kind === "link" ? null : s.color]), [
      ["bold", "bold", "var(--c-unique)"],
      ["text", " text", "var(--c-unique)"],
    ]);
    assert.equal(list.items[0].spans[0].kind !== "link" && list.items[0].spans[0].color, "var(--fg-0)");
  });

  test("links and image links become links, bare URLs stop at a colour code", () => {
    const [line] = parseNotes("[guide](https://a.example/x) ![shot](https://b.example/y.png) https://c.example/z^7.");
    assert.ok(line.kind === "line");
    const links = line.spans.filter((s) => s.kind === "link");
    assert.deepEqual(links.map((s) => [s.text, s.kind === "link" && s.href]), [
      ["guide", "https://a.example/x"],
      ["shot", "https://b.example/y.png"],
      ["", "https://c.example/z"],
    ]);
  });

  test("star runs are not bold", () => {
    const [line] = parseNotes("***** IMPORTANT *****");
    assert.ok(line.kind === "line" && line.spans.every((s) => s.kind === "text"));
  });

  test("headings have unique Unicode anchors and accept explicit IDs", () => {
    const blocks = parseNotes("# **Акт V**\n## Акт V\n## Новый заголовок {#old-title}\n[К акту](#акт-v)\n[К разделу](#old-title)");
    const headings = blocks.filter((b) => b.kind === "h");
    assert.deepEqual(headings.map((h) => [h.anchor, plain(h.spans)]), [
      ["акт-v", "Акт V"], ["акт-v-2", "Акт V"], ["old-title", "Новый заголовок"],
    ]);
    assert.deepEqual(blocks.filter((b) => b.kind === "line").map((b) => b.spans[0]), [
      { kind: "link", text: "К акту", href: "#акт-v" },
      { kind: "link", text: "К разделу", href: "#old-title" },
    ]);
  });

  test("collapsible sections nest and preserve headings, lists and their anchors", () => {
    const [closed, after] = parseNotes([
      "::: details Campaign", "## Quest", "::: details Rewards", "- Pick up the reward", ":::", ":::", "After the section",
    ].join("\n"));
    assert.ok(closed.kind === "details" && after.kind === "line");
    assert.equal(plain(closed.title), "Campaign");
    const [heading, nested] = closed.blocks;
    assert.ok(heading.kind === "h" && heading.anchor === "quest");
    assert.ok(nested.kind === "details" && nested.blocks[0].kind === "list");
  });

  test("numeric footnotes survive PoB colour parsing and retain each reference", () => {
    const [one, two, notes] = parseNotes("^1Fire[^1]^7 after\nSecond[^1]\n[^1]: See [source](https://a.example/)");
    assert.ok(one.kind === "line" && two.kind === "line" && notes.kind === "footnotes");
    assert.deepEqual(one.spans.map((s) => [s.kind, s.kind === "link" ? null : s.color]), [["text", "var(--bad)"], ["reference", null], ["text", "var(--fg-0)"]]);
    assert.deepEqual(notes.notes[0].references, [1, 2]);
    assert.equal(plain(notes.notes[0].spans), "See source");
  });

  test("footnotes follow the first reference in the main text", () => {
    const blocks = parseNotes([
      "[^unused]: An unreferenced note",
      "[^later]: See also[^first] and [^source]",
      "[^first]: The first note",
      "[^source]: The source",
      "::: details Campaign",
      "Missing[^missing], then first[^first]",
      ":::",
      "Later[^later], then first again[^first]",
    ].join("\n"));
    const footnotes = blocks.at(-1);
    assert.ok(footnotes?.kind === "footnotes");
    assert.deepEqual(footnotes.notes.map(({ key, references }) => [key, references]), [
      ["first", [4, 6, 1]],
      ["later", [5]],
      ["unused", []],
      ["source", [2]],
    ]);
  });

  test("unclosed markup stays text and fenced examples stay code", () => {
    const blocks = parseNotes("::: details Unclosed\n```\n::: details Sample\n[^1]: Example\n:::\n```\nText[^missing]");
    assert.deepEqual(blocks.map((b) => b.kind), ["line", "pre", "line"]);
    assert.ok(blocks[2].kind === "line" && plain(blocks[2].spans) === "Text[^missing]");
  });
});
