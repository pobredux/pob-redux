import assert from "node:assert/strict";
import { describe, test } from "node:test";
import { tradeLeague } from "./markdown";

describe("tradeLeague", () => {
  test("reads the league from pathofexile.com trade links", () => {
    assert.equal(tradeLeague("https://www.pathofexile.com/trade/search/Standard/abc"), "Standard");
    assert.equal(tradeLeague("https://pathofexile.com/trade2/search/poe2/Standard/abc"), "Standard");
    assert.equal(tradeLeague("https://pathofexile2.com/trade/search/poe2/Fate%20of%20the%20Vaal/abc"), "Fate of the Vaal");
  });

  test("rejects lookalike hosts", () => {
    assert.equal(tradeLeague("https://evilpathofexile.com/trade/search/Standard/abc"), null);
    assert.equal(tradeLeague("https://pathofexile.com.evil.example/trade/search/Standard/abc"), null);
    assert.equal(tradeLeague("https://evilpathofexile2.com/trade/search/poe2/Standard/abc"), null);
  });

  test("rejects non-trade links", () => {
    assert.equal(tradeLeague("https://www.pathofexile.com/trade/search/"), null);
    assert.equal(tradeLeague("https://poe.ninja/trade/search/Standard/abc"), null);
  });
});
