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
});
