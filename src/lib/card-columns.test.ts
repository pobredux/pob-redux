import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { columnTracks, dropEmpty, makeColumns, parseColumns, placeCard, resizePair, splitCard, type CardColumn, type CardSpecs } from "./card-columns";

type Card = "doll" | "slots" | "list" | "jewels" | "db";

const specs: CardSpecs<Card> = {
  doll: { size: "content", width: 380, min: 260 },
  slots: { size: "content", width: 380, min: 260 },
  list: { size: "list", width: 400, min: 200 },
  jewels: { size: "content", width: 300, min: 200 },
  db: { size: "fill", width: 400, min: 200 },
};
const defaults: Card[][] = [["doll", "slots"], ["list", "jewels"], ["db"]];
const cards = (cols: CardColumn<Card>[]) => cols.map((c) => c.cards);
const fresh = () => makeColumns(defaults, specs);

describe("parseColumns", () => {
  test("falls back to the default when nothing usable is saved", () => {
    for (const raw of [null, "x", {}, [], [{ cards: ["nope"] }], [null, 3]]) assert.deepEqual(cards(parseColumns(raw, specs, defaults)), defaults);
  });

  test("keeps order and widths, and drops unknown and repeated cards", () => {
    const cols = parseColumns([{ width: 512, cards: ["db", "old", "db"] }, { width: -1, cards: ["jewels", "list", "slots", "doll"] }], specs, defaults);
    assert.deepEqual(cards(cols), [["db"], ["jewels", "list", "slots", "doll"]]);
    assert.deepEqual(cols.map((c) => c.width), [512, 400]);
  });

  test("puts a card the saved layout lacks beside its default neighbour", () => {
    const cols = parseColumns([{ width: 400, cards: ["db"] }, { width: 400, cards: ["list", "slots"] }], specs, defaults);
    assert.deepEqual(cards(cols), [["db"], ["list", "slots", "doll", "jewels"]]);
  });

  test("never treats an inherited object key as a card", () => {
    assert.deepEqual(cards(parseColumns([{ cards: ["toString", "constructor"] }], specs, defaults)), defaults);
  });
});

describe("placeCard", () => {
  test("moves within and between columns", () => {
    const cols = fresh();
    assert.deepEqual(cards(placeCard(cols, "slots", cols[0].id, 0)), [["slots", "doll"], ["list", "jewels"], ["db"]]);
    assert.deepEqual(cards(placeCard(cols, "list", cols[2].id, 0)), [["doll", "slots"], ["jewels"], ["list", "db"]]);
  });

  test("returns the same columns when the card stays put or the column is gone", () => {
    const cols = fresh();
    assert.equal(placeCard(cols, "slots", cols[0].id, 1), cols);
    assert.equal(placeCard(cols, "slots", "gone", 0), cols);
  });

  test("a hidden card keeps its place", () => {
    const cols = parseColumns([{ cards: ["list", "jewels", "doll"] }, { cards: ["db", "slots"] }], specs, defaults);
    assert.deepEqual(cards(placeCard(cols, "list", cols[0].id, 1, ["jewels"])), [["jewels", "doll", "list"], ["db", "slots"]]);
  });
});

describe("columns", () => {
  test("splitting gives the card a column at that end, and empty ones go unless kept", () => {
    const cols = fresh();
    const split = splitCard(cols, "db", "left", specs);
    assert.deepEqual(cards(split), [["db"], ["doll", "slots"], ["list", "jewels"], []]);
    assert.deepEqual(cards(dropEmpty(split)), [["db"], ["doll", "slots"], ["list", "jewels"]]);
    assert.equal(dropEmpty(split, cols[2].id), split);
  });

  test("content columns keep pixels while the rest share by weight", () => {
    assert.equal(columnTracks(fresh(), specs), "minmax(260px, 380px) minmax(200px, 400fr) minmax(200px, 400fr)");
  });

  test("resizing keeps the total and stops at each side's minimum", () => {
    const cols = fresh();
    const [a, b, c] = cols;
    const measured = new Map([[a.id, 380], [b.id, 600], [c.id, 700]]);
    const width = (dx: number) => resizePair(cols, measured, a.id, b.id, dx, { left: 260, right: 200 }, specs).map((x) => x.width);
    assert.deepEqual(width(100), [480, 500, 700]);
    assert.deepEqual(width(-900), [260, 720, 700]);
    assert.deepEqual(width(900), [780, 200, 700]);
  });
});
