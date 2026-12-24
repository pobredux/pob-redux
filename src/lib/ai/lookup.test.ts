import { test } from "node:test";
import { strict as assert } from "node:assert";
import { lookupHost, POB_CODE_SITE } from "./lookup";

test("the approval names the site read_build_source fetches, never its url argument", () => {
  assert.equal(lookupHost("read_build_source", { source: "https://pobb.in/abc", url: "https://poe2db.tw/x" }), "pobb.in");
  assert.equal(lookupHost("read_build_source", { source: "eNrtfQ", url: "https://pobb.in/abc" }), POB_CODE_SITE);
  assert.equal(lookupHost("read_build_source", { url: "https://pobb.in/abc" }), POB_CODE_SITE);
  assert.equal(lookupHost("read_build_source", { source: " https://www.maxroll.gg/poe2/build-guides/a?ref=1 " }), "maxroll.gg");
  assert.equal(lookupHost("read_web_page", { url: "https://www.poe2db.tw/us/Fireball", source: "https://pobb.in/abc" }), "poe2db.tw");
  assert.equal(lookupHost("read_web_page", null), "");
  assert.equal(lookupHost("compare_build", { source: "https://pobb.in/abc", url: "https://poe2db.tw/x" }), "pobb.in");
  assert.equal(lookupHost("compare_build", {}), POB_CODE_SITE);
});

test("the approval trims the same characters as the Rust reader", () => {
  assert.equal(lookupHost("read_build_source", { source: "\u0085https://pobb.in/abc" }), "pobb.in");
  assert.equal(lookupHost("read_build_source", { source: "\ufeffhttps://pobb.in/abc" }), POB_CODE_SITE);
});
