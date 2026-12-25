import assert from "node:assert/strict";
import { test } from "node:test";
import { deflateSync } from "node:zlib";
import { checkImport } from "./import-check";

const xml = (root: string, build = 'level="97" targetVersion="0_1" className="Shadow" ascendClassName="Assassin"') =>
  `<?xml version="1.0"?>\n<${root}>\n<Build ${build}>\n</Build>${Array.from({ length: 400 }, (_, i) => `<Spec n="${i * 7919}"/>`).join("")}</${root}>`;
const encode = (s: string) => deflateSync(s).toString("base64").replaceAll("+", "-").replaceAll("/", "_");
const none = async () => null;
const why = async (text: string) => {
  const r = await checkImport(text, none);
  return r?.kind === "bad" ? r.why : r?.kind;
};

test("a build code tells its game, class and level", async () => {
  const code = encode(xml("PathOfBuilding2"));
  const want = { kind: "build", game: "poe2", cls: "Shadow", asc: "Assassin", level: 97 };
  assert.deepEqual(await checkImport(code, none), want);
  assert.deepEqual(await checkImport(` ${code.replace(/=+$/, "").replace(/(.{76})/g, "$1\n")} `, none), want);
  assert.deepEqual(await checkImport(xml("PathOfBuilding", 'level="1" className="Witch" ascendClassName="None"'), none), { kind: "build", game: "poe1", cls: "Witch", asc: null, level: 1 });
});

test("a cut or changed code is damaged", async () => {
  const code = encode(xml("PathOfBuilding2"));
  assert.equal(await why(code.slice(0, -40)), "damaged");
  assert.equal(await why(code.slice(0, 200) + code.slice(260)), "damaged");
});

test("other text is told apart from a build", async () => {
  assert.equal(await why("hello there"), "unknown");
  assert.equal(await why("a".repeat(80)), "unknown");
  assert.equal(await why(encode(xml("Other"))), "notBuild");
  assert.equal(await why("<html></html>"), "notBuild");
  assert.equal(await checkImport("  ", none), null);
});

test("a link is checked by its site", async () => {
  assert.equal(await why("https://example.com/x"), "site");
  assert.equal(await why("https://app.solvedexile.com/preview#b=abc123"), "copyCode");
  assert.equal(await why("https://app.solvedexile.com/u/someone"), "copyCode");
  assert.equal(await why("https://notsolvedexile.com/u/someone"), "site");
  assert.deepEqual(await checkImport("https://pobb.in/abc", async () => "pobb.in"), { kind: "link", site: "pobb.in" });
});
