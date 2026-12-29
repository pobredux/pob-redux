import { mkdirSync } from "node:fs";
import { expect, test, type Page } from "@playwright/test";

const SCREENSHOT_DIR = "target/playwright/screenshots";

async function installTauriMock(page: Page) {
  await page.addInitScript(() => {
    const slotsState = [
      { slot: "Weapon 1", label: null, itemId: 1, itemName: "Iron Bow", itemRarity: "RARE", nodeId: null, weaponSet: 1, shown: true, inactive: false, active: null, lockedToAllSets: true },
      { slot: "Weapon 1 Swap", label: null, itemId: 1, itemName: "Iron Bow", itemRarity: "RARE", nodeId: null, weaponSet: 2, shown: false, inactive: true, active: null, lockedToAllSets: true },
      { slot: "Weapon 2", label: null, itemId: 2, itemName: "Broadhead Quiver", itemRarity: "RARE", nodeId: null, weaponSet: 1, shown: true, inactive: false, active: null, lockedToAllSets: false },
      { slot: "Weapon 2 Swap", label: null, itemId: 3, itemName: "Tower Shield", itemRarity: "MAGIC", nodeId: null, weaponSet: 2, shown: false, inactive: true, active: null, lockedToAllSets: false },
      { slot: "Helmet", label: null, itemId: 4, itemName: "Iron Greathelm", itemRarity: "RARE", nodeId: null, weaponSet: null, shown: true, inactive: false, active: null },
      { slot: "Ring 1", label: null, itemId: 5, itemName: "Ruby Ring", itemRarity: "MAGIC", nodeId: null, weaponSet: null, shown: true, inactive: false, active: null },
    ];

    const itemsState = [
      { id: 1, name: "Iron Bow", title: "Iron Bow", baseName: "Crude Bow", rarity: "RARE", type: "Bow", compatibleSlots: ["Weapon 1", "Weapon 1 Swap"], runes: ["Iron Rune", "Iron Rune"], sockets: [] },
      { id: 2, name: "Broadhead Quiver", title: "Broadhead Quiver", baseName: "Broadhead Quiver", rarity: "RARE", type: "Quiver", compatibleSlots: ["Weapon 2", "Weapon 2 Swap"], runes: [], sockets: [] },
      { id: 3, name: "Tower Shield", title: "Tower Shield", baseName: "Splintered Tower Shield", rarity: "MAGIC", type: "Shield", compatibleSlots: ["Weapon 2", "Weapon 2 Swap"], runes: [], sockets: [] },
      { id: 4, name: "Iron Greathelm", title: "Iron Greathelm", baseName: "Rusted Greathelm", rarity: "RARE", type: "Helmet", compatibleSlots: ["Helmet"], runes: [], sockets: [] },
      { id: 5, name: "Ruby Ring", title: "Ruby Ring", baseName: "Ruby Ring", rarity: "MAGIC", type: "Ring", compatibleSlots: ["Ring 1", "Ring 2"], runes: [], sockets: [] },
    ];

    let weaponSet = 1;
    let generation = 1;

    const getSlotsResp = (cleared?: string[]) => ({
      slots: slotsState.map((s) => ({ ...s })),
      activeItemSet: 1,
      weaponSet,
      weaponSetCount: 2,
      ...(cleared?.length ? { cleared } : {}),
    });

    const buildInfo = () => ({
      generation,
      checkpointScope: 1,
      name: "E2E Lock Build",
      file: null,
      level: 60,
      levelAuto: false,
      classId: 2,
      className: "Ranger",
      ascendClassId: 1,
      ascendClassName: "Deadeye",
      secondaryAscendClassId: 0,
      secondaryAscendClassName: null,
      mainSocketGroup: 1,
      treeVersion: "0_3",
      unsaved: false,
      bandit: null,
      rev: generation,
    });

    const handleEngine = (method: string, params: Record<string, unknown> | null) => {
      switch (method) {
        case "get_build":
        case "load_build_file":
        case "load_build_xml":
          return buildInfo();
        case "list_slots":
          return getSlotsResp();
        case "get_items":
          return { items: itemsState, activeItemSet: 1 };
        case "list_item_sets":
          return { itemSets: [{ id: 1, title: "Default", active: true }], activeItemSet: 1 };
        case "get_skills":
          return { socketGroups: [], activeSkillSet: 1, skillSets: [{ id: 1, title: "Default", active: true }], mainSocketGroup: 1, socketSlots: null, weaponSetMains: null };
        case "get_tree_state":
          return {
            hasPath: false,
            treeVersion: "0_3",
            classId: 2,
            className: "Ranger",
            ascendClassId: 1,
            ascendClassName: "Deadeye",
            allocatedNodes: [],
            allocatedNodeCount: 0,
            grantedNodes: [],
            weaponSet1Nodes: [],
            weaponSet2Nodes: [],
            weaponSet3Nodes: [],
            weaponSetCount: 2,
            pointsUsed: 0,
            pointsMax: 123,
            activeSpec: 1,
          };
        case "list_specs":
          return { specs: [{ index: 1, title: "Default", active: true, className: "Ranger", ascendClassName: "Deadeye", nodes: 0 }], activeSpec: 1 };
        case "get_sidebar":
          return { rows: [], warnings: [], rev: generation };
        case "get_stats":
          return { stats: {} };
        case "get_squire":
          return { present: false, group: null, level: null, grantedBy: null, slots: [], itemSet: null, isMainSkill: false, stats: null };
        case "get_mercenary":
          return { present: false, slots: [], groups: [] };
        case "set_weapon_set": {
          const to = params?.set === 2 ? 2 : 1;
          weaponSet = to;
          for (const s of slotsState) {
            if (s.weaponSet != null) {
              s.shown = s.weaponSet === to;
              s.inactive = s.weaponSet !== to;
            }
          }
          generation++;
          return getSlotsResp();
        }
        case "set_weapon_set_lock": {
          const slot = String(params?.slot ?? "Weapon 1");
          const locked = Boolean(params?.locked);
          const canon = slot.replace(/ (Swap|Set 3)$/, "");
          const clicked = slotsState.find((s) => s.slot === slot);
          const peers = slotsState.filter((s) => s.slot.replace(/ (Swap|Set 3)$/, "") === canon);
          const cleared: string[] = [];
          if (locked) {
            const src = clicked && clicked.itemId !== 0 ? clicked : peers.find((s) => s.itemId !== 0);
            for (const p of peers) {
              p.lockedToAllSets = true;
              if (src) {
                p.itemId = src.itemId;
                p.itemName = src.itemName;
                p.itemRarity = src.itemRarity;
              }
            }
            // Simulate incompatible shield removal on Weapon 2 Swap when locking Weapon 1.
            const w2s = slotsState.find((s) => s.slot === "Weapon 2 Swap");
            if (canon === "Weapon 1" && w2s && w2s.itemId === 3) {
              w2s.itemId = 0;
              w2s.itemName = null;
              w2s.itemRarity = null;
              cleared.push("Weapon 2 Swap");
            }
          } else {
            const keptId = clicked?.itemId ?? 0;
            for (const p of peers) {
              p.lockedToAllSets = false;
              if (keptId !== 0 && p.slot !== slot && p.itemId === keptId) {
                p.itemId = 0;
                p.itemName = null;
                p.itemRarity = null;
                cleared.push(p.slot);
              }
            }
          }
          generation++;
          return getSlotsResp(cleared);
        }
        case "stat_differences":
          return { stats: [] };
        case "list_classes":
          return { classes: [], secondaryAscendancies: [] };
        case "loadout_table":
          return { trees: [], sets: { items: [], skills: [], config: [] } };
        case "get_loadouts":
        case "list_loadouts":
          return { loadouts: [], active: null, tree: "" };
        case "item_db_list":
          return { items: [], total: 0, types: [] };
        case "craft_bases":
          return { bases: [] };
        default:
          return {};
      }
    };

    const callbackMap = new Map<number, (event: unknown) => void>();
    let cbId = 1;

    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {
      metadata: {
        currentWindow: { label: "main" },
        currentWebview: { windowLabel: "main", label: "main" },
      },
      transformCallback: (cb: (event: unknown) => void) => {
        const id = cbId++;
        callbackMap.set(id, cb);
        return id;
      },
      unregisterCallback: (id: number) => callbackMap.delete(id),
      convertFileSrc: (filePath: string) => filePath,
      invoke: async (cmd: string, args: Record<string, unknown> = {}) => {
        switch (cmd) {
          case "game_status":
            return { game: "poe2", firstRun: false };
          case "engine_status":
            return { state: "ready", message: null, boot_ms: 5, pob_root: "", user_dir: "" };
          case "app_paths":
            return {
              game: "poe2",
              pob_root: "",
              user_dir: "",
              builds_dir: "",
              default_builds_dir: "",
              sync: null,
              open_on_start: "E2E.xml",
              chat_allow: null,
              chat_log: null,
              chat_provider: null,
              chat_model: null,
              initial_view: "items",
              chat_open: null,
              chat_ask: null,
            };
          case "build_file_game":
          case "build_xml_game":
            return "poe2";
          case "session_info":
            return { uncleanExit: false, safeMode: false };
          case "plugins_enabled":
          case "plugins_list":
          case "list_builds":
            return [];
          case "copied_items":
          case "copied_items_status":
          case "copied_items_state":
            return { epoch: 0, watching: false, items: [], error: null };
          case "index_builds":
            return {};
          case "mcp_status":
            return { enabled: false, running: false, port: 7315, token: "" };
          case "tree_art_status":
          case "game_data_status":
            return { state: "ready", done: 0, total: 0 };
          case "chat_status":
          case "update_status":
          case "gpu_status":
          case "webview_crash":
            return null;
          case "engine_call": {
            const method = String(args.method ?? "");
            const params = (args.params ?? null) as Record<string, unknown> | null;
            if (!["get_build", "load_build_file", "load_build_xml", "list_slots", "get_items", "list_item_sets", "get_skills", "get_tree_state", "list_specs", "get_sidebar", "get_stats", "get_squire", "get_mercenary", "set_weapon_set", "set_weapon_set_lock", "stat_differences", "item_db_list", "craft_bases", "list_loadouts"].includes(method)) {
              console.log("UNHANDLED engine_call:", method);
            }
            return { result: handleEngine(method, params), elapsed_ms: 1 };
          }
          case "plugin:event|listen":
            return cbId++;
          case "plugin:event|unlisten":
          case "plugin:event|emit":
            return null;
          case "plugin:window|inner_size":
            return { width: window.innerWidth, height: window.innerHeight };
          case "plugin:window|scale_factor":
            return window.devicePixelRatio || 1;
          default:
            if (!cmd.startsWith("plugin:")) console.log("UNHANDLED invoke:", cmd);
            return null;
        }
      },
    };
    (window as unknown as Record<string, unknown>).__TAURI_EVENT_PLUGIN_INTERNALS__ = {
      unregisterListener: () => {},
    };
  });
}

test.beforeAll(() => {
  mkdirSync(SCREENSHOT_DIR, { recursive: true });
});

test("weapon set lock layout, z-index, slot row toggle, and cleared toast", async ({ page }) => {
  const pageErrors: string[] = [];
  page.on("pageerror", (err) => pageErrors.push(err.message));
  await installTauriMock(page);
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto("/");

  // Wait for the equipment grid + weapon lock button to render on the Items view.
  const mainLock = page.locator('.cell[data-drop-slot="Weapon 1"] .act.wlock');
  const miniLock = page.locator('.cell.mini[data-drop-slot="Weapon 1 Swap"] .act.wlock');
  await expect(mainLock).toBeVisible({ timeout: 15_000 });
  await expect(miniLock).toBeVisible();

  // 1) Wide slot (> 40px): bottom-right corner like flask .act.
  const mainCellBox = (await page.locator('.cell[data-drop-slot="Weapon 1"]').boundingBox())!;
  const mainBtnBox = (await mainLock.boundingBox())!;
  expect(mainCellBox.width).toBeGreaterThan(40);
  expect(Math.abs((mainCellBox.x + mainCellBox.width) - (mainBtnBox.x + mainBtnBox.width) - 2)).toBeLessThanOrEqual(2);
  expect(Math.abs((mainCellBox.y + mainCellBox.height) - (mainBtnBox.y + mainBtnBox.height) - 2)).toBeLessThanOrEqual(2);

  // 2) Mini slot (narrow): horizontally centered along bottom edge.
  const miniCellBox = (await page.locator('.cell.mini[data-drop-slot="Weapon 1 Swap"]').boundingBox())!;
  const miniBtnBox = (await miniLock.boundingBox())!;
  const miniCellCenterX = miniCellBox.x + miniCellBox.width / 2;
  const miniBtnCenterX = miniBtnBox.x + miniBtnBox.width / 2;
  expect(Math.abs(miniBtnCenterX - miniCellCenterX)).toBeLessThanOrEqual(1.5);
  expect(Math.abs((miniCellBox.y + miniCellBox.height) - (miniBtnBox.y + miniBtnBox.height) - 2)).toBeLessThanOrEqual(2);

  // 3) Hover over mini weapon with runes: lock button stays above rune overlay for clicks.
  await miniLock.hover();
  const hitTag = await page.evaluate(({ x, y }) => {
    const el = document.elementFromPoint(x, y);
    return el?.closest("button.act.wlock") !== null;
  }, { x: miniBtnBox.x + miniBtnBox.width / 2, y: miniBtnBox.y + miniBtnBox.height / 2 });
  expect(hitTag).toBe(true);

  await page.screenshot({ path: `${SCREENSHOT_DIR}/lock-desktop.png` });

  // 4) Narrow viewport screenshot check (move cursor away so no tooltip covers the panel).
  await page.mouse.move(0, 0);
  await page.setViewportSize({ width: 1100, height: 680 });
  await page.waitForTimeout(150);
  const miniCellNarrow = (await page.locator('.cell.mini[data-drop-slot="Weapon 1 Swap"]').boundingBox())!;
  const miniBtnNarrow = (await miniLock.boundingBox())!;
  expect(Math.abs((miniBtnNarrow.x + miniBtnNarrow.width / 2) - (miniCellNarrow.x + miniCellNarrow.width / 2))).toBeLessThanOrEqual(1.5);
  expect(Math.abs((miniCellNarrow.y + miniCellNarrow.height) - (miniBtnNarrow.y + miniBtnNarrow.height) - 2)).toBeLessThanOrEqual(2);
  await page.screenshot({ path: `${SCREENSHOT_DIR}/lock-narrow.png` });

  // 5) Slot list button (.wlock-row) appears on weapon rows only, toggles lock, and shows cleared toast.
  await page.setViewportSize({ width: 1440, height: 900 });
  await expect(page.locator('.slot[data-drop-slot="Weapon 1"] .wlock-row')).toBeVisible();
  await expect(page.locator('.slot[data-drop-slot="Weapon 2"] .wlock-row')).toBeVisible();
  await expect(page.locator('.slot[data-drop-slot="Helmet"] .wlock-row')).toHaveCount(0);
  await expect(page.locator('.slot[data-drop-slot="Ring 1"] .wlock-row')).toHaveCount(0);

  // Unlock -> clears Weapon 1 Swap and displays toast.
  await page.locator('.slot[data-drop-slot="Weapon 1"] .wlock-row').click();
  await expect(page.locator('.slot[data-drop-slot="Weapon 1"] .wlock-row')).toHaveAttribute("aria-pressed", "false");
  const toast = page.locator(".toast.notice");
  await expect(toast).toBeVisible();
  await expect(toast).toContainText(/Weapon 1 Swap|Troca de Arma 1|Arma 1/i);

  // Dismiss toast via close button.
  await toast.locator(".toast-close").click();
  await expect(toast).toHaveCount(0);

  // Re-lock -> clears incompatible Weapon 2 Swap shield and shows toast.
  await page.locator('.slot[data-drop-slot="Weapon 1"] .wlock-row').click();
  await expect(page.locator('.slot[data-drop-slot="Weapon 1"] .wlock-row')).toHaveAttribute("aria-pressed", "true");
  await expect(toast).toBeVisible();
  await expect(toast).toContainText(/Weapon 2 Swap|Troca de Arma 2|Arma 2/i);

  expect(pageErrors).toEqual([]);
});
