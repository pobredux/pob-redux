import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { attrKeyToken, attributeFor, defaultAttrKeys, parseAttrKeys, withAttrKey } from "./attr-keys";

const key = (k: string, code: string, mods: Partial<KeyboardEvent> = {}) => ({ key: k, code, ctrlKey: false, metaKey: false, altKey: false, shiftKey: false, ...mods }) as KeyboardEvent;

describe("attrKeyToken", () => {
  test("a digit reads as the digit with Shift held", () => {
    assert.equal(attrKeyToken(key("@", "Digit2", { shiftKey: true })), "2");
    assert.equal(attrKeyToken(key("3", "Numpad3")), "3");
  });
  test("letters are lower case and modifiers other than Shift give nothing", () => {
    assert.equal(attrKeyToken(key("S", "KeyS", { shiftKey: true })), "s");
    assert.equal(attrKeyToken(key("s", "KeyS", { ctrlKey: true })), null);
    assert.equal(attrKeyToken(key("Escape", "Escape")), null);
    assert.equal(attrKeyToken(key(" ", "Space")), null);
  });
});

describe("attributeFor", () => {
  test("PoB's keys pick PoB's option index", () => {
    const keys = defaultAttrKeys();
    assert.equal(attributeFor(keys, "2"), 1);
    assert.equal(attributeFor(keys, "d"), 2);
    assert.equal(attributeFor(keys, "i"), 3);
    assert.equal(attributeFor(keys, "x"), null);
  });
});

describe("withAttrKey", () => {
  test("a key moved to another attribute leaves its old slot", () => {
    const next = withAttrKey(defaultAttrKeys(), "int", 0, "s");
    assert.deepEqual(next.int, ["s", "i"]);
    assert.deepEqual(next.str, ["2", null]);
    assert.equal(attributeFor(next, "s"), 3);
  });
});

describe("parseAttrKeys", () => {
  test("bad saved values fall back", () => {
    assert.equal(parseAttrKeys(null), null);
    assert.equal(parseAttrKeys({ str: ["2"] }), null);
    assert.deepEqual(parseAttrKeys({ str: ["q", 5], dex: [null, "d"], int: ["1", "long"] }), { str: ["q", null], dex: [null, "d"], int: ["1", null] });
  });
});
