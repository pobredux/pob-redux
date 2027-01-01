import { strict as assert } from "node:assert";
import { after, before, test } from "node:test";
import { FIND_TOOLS, loadToolDefs, refuseCall } from "./tools";

const refused = ["load_build", "save_build", "delete_item", "delete_spec", "delete_loadout", "plugin_hidden"];
const allowed = ["get_stats", "list_skill_sets", "set_level", "new_build", "plugin_shown"];
const registry = [...refused, ...allowed].map((name) => ({ name, assistant: name === "plugin_shown" }));

const scope = globalThis as { window?: unknown };
const original = scope.window;
before(() => {
  scope.window = { __TAURI_INTERNALS__: { invoke: async () => registry } };
});
after(() => {
  scope.window = original;
});

test("a call runs only if the panel may use the tool", async () => {
  const defs = await loadToolDefs();
  for (const name of [...refused, "no_such_tool"]) {
    assert.equal(refuseCall(defs, name), `${name} is not available in the assistant.`);
  }
  for (const name of [...allowed, FIND_TOOLS]) assert.equal(refuseCall(defs, name), null, name);
});
