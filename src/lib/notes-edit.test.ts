import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { apply, block, colour, indent, link, section, toggleLines, toggleMark, type Edit } from "./notes-edit";
import { parseNotes } from "./notes";

const run = (value: string, edit: Edit) => ({ text: apply(value, edit), selected: apply(value, edit).slice(...edit.select) });

describe("toggleMark", () => {
  test("wraps the selection and keeps it selected", () => {
    assert.deepEqual(run("a word here", toggleMark("a word here", 2, 6, "**", "bold")), { text: "a **word** here", selected: "word" });
  });
  test("leaves spaces at the edges outside the mark, as bold needs", () => {
    const value = "a word here";
    const { text } = run(value, toggleMark(value, 1, 7, "**", "bold"));
    assert.equal(text, "a **word** here");
    const line = parseNotes(text)[0];
    assert.equal(line.kind === "line" && line.spans[1].kind, "bold");
  });
  test("takes the mark off when the selection is already wrapped", () => {
    assert.equal(apply("a **word** here", toggleMark("a **word** here", 4, 8, "**", "bold")), "a word here");
    assert.equal(apply("a **word** here", toggleMark("a **word** here", 2, 10, "**", "bold")), "a word here");
  });
  test("inserts a selected placeholder at a bare cursor", () => {
    assert.deepEqual(run("ab", toggleMark("ab", 1, 1, "`", "code")), { text: "a`code`b", selected: "code" });
  });
});

describe("toggleLines", () => {
  test("steps a heading from # to ### and then off", () => {
    let value = "Title";
    const seen: string[] = [];
    for (let i = 0; i < 4; i++) {
      value = apply(value, toggleLines(value, 2, 2, "heading"));
      seen.push(value);
    }
    assert.deepEqual(seen, ["# Title", "## Title", "### Title", "Title"]);
  });
  test("keeps a line's leading colour code in front of the heading mark", () => {
    const value = "^xFF0000Title";
    const text = apply(value, toggleLines(value, 0, 0, "heading"));
    assert.equal(text, "^xFF0000# Title");
    assert.equal(parseNotes(text)[0].kind, "h");
  });
  test("bullets every filled line of the selection and skips blank ones", () => {
    const value = "one\n\ntwo\nthree";
    assert.equal(apply(value, toggleLines(value, 0, value.length, "bullet")), "- one\n\n- two\n- three");
  });
  test("numbers in order, and a second press takes the markers off", () => {
    const value = "one\ntwo";
    const numbered = apply(value, toggleLines(value, 0, value.length, "number"));
    assert.equal(numbered, "1. one\n2. two");
    assert.equal(apply(numbered, toggleLines(numbered, 0, numbered.length, "number")), "one\ntwo");
  });
  test("swaps bullets for numbers and keeps the indent", () => {
    const value = "- one\n  - two";
    assert.equal(apply(value, toggleLines(value, 0, value.length, "number")), "1. one\n  2. two");
  });
  test("a selection that ends at the start of a line leaves that line alone", () => {
    const value = "one\ntwo\nthree";
    assert.equal(apply(value, toggleLines(value, 0, 8, "bullet")), "- one\n- two\nthree");
  });
  test("moves the cursor with the text", () => {
    const edit = toggleLines("one", 3, 3, "bullet");
    assert.deepEqual(edit.select, [5, 5]);
  });
});

describe("indent", () => {
  test("puts spaces at the cursor on a plain line", () => {
    assert.deepEqual(run("ab", indent("ab", 1, 1, false)), { text: "a  b", selected: "" });
  });
  test("moves a list line a level in, wherever the cursor is", () => {
    const text = apply("- one", indent("- one", 5, 5, false));
    assert.equal(text, "  - one");
    const list = parseNotes(text)[0];
    assert.equal(list.kind === "list" && list.items[0].depth, 1);
  });
  test("indents and outdents every line of a selection", () => {
    const value = "one\n  two\n\nthree";
    const inner = apply(value, indent(value, 0, value.length, false));
    assert.equal(inner, "  one\n    two\n\n  three");
    assert.equal(apply(inner, indent(inner, 0, inner.length, true)), value);
  });
  test("outdents a tab and indents after a leading colour code", () => {
    assert.equal(apply("\tone", indent("\tone", 0, 0, true)), "one");
    assert.equal(apply("^7- one", indent("^7- one", 3, 3, false)), "^7  - one");
  });
});

describe("colour", () => {
  test("inserts the code at a bare cursor", () => {
    assert.equal(apply("ab", colour("ab", 1, 1, "^xFF0000")), "a^xFF0000b");
  });
  test("ends a coloured selection with the colour that held after it", () => {
    const value = "^x8888FFsome text after";
    const { text, selected } = run(value, colour(value, 13, 17, "^xFF0000"));
    assert.equal(text, "^x8888FFsome ^xFF0000text^x8888FF after");
    assert.equal(selected, "text");
  });
  test("restores the default colour when no code came before", () => {
    assert.equal(apply("some text after", colour("some text after", 5, 9, "^xFF0000")), "some ^xFF0000text^7 after");
  });
  test("recolours in place instead of stacking codes", () => {
    const value = "some ^xFF0000text^7 after";
    assert.equal(apply(value, colour(value, 13, 17, "^x00FF00")), "some ^x00FF00text^7 after");
  });
});

describe("link", () => {
  test("turns selected words into link text and selects the address to fill in", () => {
    const { text, selected } = run("see the wiki now", link("see the wiki now", 4, 13, "text"));
    assert.equal(text, "see [the wiki](https://) now");
    assert.equal(selected, "https://");
  });
  test("turns a selected address into the link target", () => {
    const value = "https://poe.ninja";
    assert.deepEqual(run(value, link(value, 0, value.length, "text")), { text: "[text](https://poe.ninja)", selected: "text" });
  });
});

describe("blocks", () => {
  test("a block goes on lines of its own", () => {
    const body = "| Column | Column |\n| --- | --- |\n|  |  |";
    const { text, selected } = run("ab", block("ab", 1, 1, body, "Column"));
    assert.equal(text, `a\n${body}\nb`);
    assert.equal(selected, "Column");
    assert.equal(parseNotes(text)[1].kind, "table");
  });
  test("a divider leaves the cursor after it", () => {
    const edit = block("ab", 2, 2, "---", "");
    assert.equal(apply("ab", edit), "ab\n---");
    assert.deepEqual(edit.select, [6, 6]);
  });
  test("a section wraps the selected lines and selects its title", () => {
    const value = "one\ntwo";
    const { text, selected } = run(value, section(value, 1, 5, "Title"));
    assert.equal(text, "::: details Title\none\ntwo\n:::");
    assert.equal(selected, "Title");
    assert.equal(parseNotes(text)[0].kind, "details");
  });
});
