import assert from "node:assert/strict";
import { test } from "node:test";
import { EngineError } from "./engine-error";

const TRACEBACK = "\nstack traceback:\n\t[C]: in function 'error'\n\t[string \"bridge.lua\"]:411: in function 'setWeaponSets'";

test("a refusal shows only its sentence and keeps the traceback in its stack", () => {
  const raw = `lua: runtime error: this skill cannot be used with the weapons in set 2${TRACEBACK}`;
  const e = new EngineError("set_socket_group", raw);
  assert.equal(e.message, "this skill cannot be used with the weapons in set 2");
  assert.equal(String(e), e.message);
  assert.ok(e.stack?.startsWith(`set_socket_group: ${raw}\n`));
});

test("a message without Lua text stays as it is", () => {
  assert.equal(String(new EngineError("get_build", "engine is not running: boot failed")), "engine is not running: boot failed");
});

test("a multi-line message loses only the traceback", () => {
  assert.equal(String(new EngineError("load_build_xml", `lua: runtime error: first line\nsecond line${TRACEBACK}`)), "first line\nsecond line");
});

test("a Lua fault keeps its location", () => {
  const e = new EngineError("get_skills", `lua: runtime error: [string "bridge.lua"]:123: attempt to index a nil value${TRACEBACK}`);
  assert.equal(String(e), '[string "bridge.lua"]:123: attempt to index a nil value');
});
