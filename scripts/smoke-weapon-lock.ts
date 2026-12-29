/**
 * Live MCP smoke test for weapon_set_lock + QoL #2 (`cleared` payload) against
 * the running app (`POB_REDUX_MCP=7315 bun run tauri dev`).
 *
 * Uses a temporary in-memory build (`new_build`) and never saves to disk.
 *
 *   bun run smoke:mcp
 */
import assert from "node:assert/strict";
import { callTool, listTools } from "./mcp-tools";

type SlotRow = { slot: string; itemId: number; lockedToAllSets?: boolean };
type SlotsRes = { slots: SlotRow[]; cleared?: string[] };

const find = (res: SlotsRes, name: string) => {
  const s = res.slots.find((r) => r.slot === name);
  assert.ok(s, `slot ${name} missing`);
  return s;
};

async function main() {
  const port = process.env.POB_REDUX_MCP ?? "7315";
  let tools;
  try {
    tools = await listTools(port);
  } catch (err) {
    console.error(`Could not reach MCP server on http://127.0.0.1:${port}/mcp.`);
    console.error("Start the app first with: POB_REDUX_MCP=7315 bun run tauri dev");
    console.error(String(err));
    process.exit(1);
  }

  assert.ok(
    tools.some((t) => t.name === "set_weapon_set_lock"),
    "set_weapon_set_lock is not registered in the open game (is PoE 2 open?)",
  );

  // Use a temporary in-memory build so user files in Documents/ are never touched.
  await callTool("new_build", { name: "MCP Smoke Weapon Lock" }, port);
  await callTool("set_level", { level: 60 }, port);

  // 1) Equip bow -> lock propagates and reports lockedToAllSets = true.
  const bow = await callTool<{ itemId: number }>(
    "equip_item_raw",
    { slot: "Weapon 1", item_text: "Rarity: Rare\nSmoke Bow\nCrude Bow\nImplicits: 0\nAdds 10 to 20 Physical Damage" },
    port,
  );
  const locked = await callTool<SlotsRes>("set_weapon_set_lock", { slot: "Weapon 1", locked: true }, port);
  assert.equal(find(locked, "Weapon 1").itemId, bow.itemId);
  assert.equal(find(locked, "Weapon 1").lockedToAllSets, true);
  assert.equal(locked.cleared, undefined, "locking bow with no conflicting offhand should not clear anything");
  console.log("ok   lock propagates and marks Weapon 1 lockedToAllSets = true");

  // 2) Unlock clears the duplicate item from the peer slot and reports cleared: ["Weapon 1 Swap"].
  const unlocked = await callTool<SlotsRes>("set_weapon_set_lock", { slot: "Weapon 1", locked: false }, port);
  assert.equal(find(unlocked, "Weapon 1").itemId, bow.itemId);
  assert.equal(find(unlocked, "Weapon 1").lockedToAllSets, false);
  assert.deepEqual(unlocked.cleared, ["Weapon 1 Swap"]);
  console.log("ok   unlock clears peer slot and reports cleared: ['Weapon 1 Swap']");

  // 3) Locking a 2H club onto a swap holding an incompatible shield clears Weapon 2 Swap.
  await callTool(
    "equip_item_raw",
    { slot: "Weapon 1", item_text: "Rarity: Rare\nSmoke Club\nFelled Greatclub\nImplicits: 0\nAdds 20 to 30 Physical Damage" },
    port,
  );
  await callTool(
    "equip_item_raw",
    { slot: "Weapon 2 Swap", item_text: "Rarity: Rare\nSmoke Shield\nSplintered Tower Shield\nImplicits: 0\n+20 to maximum Life" },
    port,
  );
  const locked2h = await callTool<SlotsRes>("set_weapon_set_lock", { slot: "Weapon 1", locked: true }, port);
  assert.equal(find(locked2h, "Weapon 1").lockedToAllSets, true);
  assert.deepEqual(locked2h.cleared, ["Weapon 2 Swap"]);
  console.log("ok   locking 2H clears incompatible Weapon 2 Swap");

  console.log("\nMCP weapon lock smoke test passed.");
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
