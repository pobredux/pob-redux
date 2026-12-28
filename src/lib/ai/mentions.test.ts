import { test } from "node:test";
import { strict as assert } from "node:assert";
import { describeMentions, mentionQuery, searchMentions, splitMentions, type Mention } from "./mentions";

const all: Mention[] = [
  { name: "Fire", label: "Fire", kind: "support" },
  { name: "Fireball", label: "Feuerball", kind: "skill" },
  { name: "Kaom's Heart", label: "Kaom's Heart", kind: "unique", detail: "Conqueror Plate" },
  { name: "Heart of Ice", label: "Heart of Ice", kind: "notable", node: 7 },
  { name: "Avatar of Fire", label: "Avatar of Fire", kind: "keystone", node: 42 },
];

test("the query runs from the @ to the caret and may hold spaces", () => {
  assert.deepEqual(mentionQuery("use @Kaom's He", 14), { start: 4, query: "Kaom's He" });
  assert.equal(mentionQuery("me@example", 10), null);
  assert.equal(mentionQuery("a @ b", 5), null);
  assert.equal(mentionQuery("@a\nb", 4), null);
});

test("search matches either language, best first, and closes once a name is complete", () => {
  assert.deepEqual(searchMentions(all, "fire").map((m) => m.name), ["Fire", "Fireball", "Avatar of Fire"]);
  assert.deepEqual(searchMentions(all, "feuer").map((m) => m.name), ["Fireball"]);
  assert.deepEqual(searchMentions(all, "Kaom's Heart "), []);
  assert.deepEqual(searchMentions(all, ""), []);
});

test("splitting takes the longest whole name", () => {
  assert.deepEqual(splitMentions("swap @kaom's heart, or @Fireball? @Fires me@Fire", all).map((s) => [s.text, s.mention?.name]), [
    ["swap ", undefined],
    ["@kaom's heart", "Kaom's Heart"],
    [", or ", undefined],
    ["@Fireball", "Fireball"],
    ["? @Fires me@Fire", undefined],
  ]);
});

test("the note names each tag once in English with the tool that reads it", () => {
  const { note, tools } = describeMentions("@Feuerball @Fireball @Avatar of Fire", all);
  assert.equal(note.match(/"Fireball"/g)?.length, 1);
  assert.match(note, /keystone passive, node 42/);
  assert.deepEqual(tools, ["list_gems", "node_info"]);
  assert.equal(describeMentions("no tags", all).note, "");
});
