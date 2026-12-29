<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { buildScope, keepScroll, recall, remember } from "$lib/view-memory";
  import { onDestroy, onMount, tick, untrack } from "svelte";
  import { listen } from "@tauri-apps/api/event";
  import { readText } from "@tauri-apps/plugin-clipboard-manager";
  import {
    engine,
    type CraftBase,
    type ItemCustomization,
    type ItemCustomizationEdit,
    type ItemDbName,
    type ItemDbRow,
    type ItemInfo,
    type ItemSetInfo,
    type MercenaryState,
    type SharedItem,
    type SlotsResponse,
    type WeaponSet,
    type SquireSlot, type SquireStatKey,
    type SquireState,
    type Tooltip,
  } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { moduleScope } from "$lib/state/module-scope.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { itemWindow } from "$lib/state/item-window.svelte";
  import { itemsLayout, type ItemCard } from "$lib/state/items-layout.svelte";
  import CopiedItems, { collectItemsButton, copiedItemsActions, copiedItemsCard } from "$lib/components/CopiedItems.svelte";
  import { itemCards } from "$lib/state/item-cards.svelte";
  import { layout } from "$lib/state/layout.svelte";
  import { holds, showsItem, type ItemSection, type Page } from "$lib/layout";
  import { createScrollHold } from "$lib/scroll-hold";
  import { removeTemplate, saveTemplate, SHARED_ITEMS_CHANGED } from "$lib/shared-items";
  import { modKey, osKeys, shortcutKey } from "$lib/keys";
  import { canDrop, itemDrag, startItemDrag } from "$lib/item-drag.svelte";
  import SearchClear from "$lib/components/SearchClear.svelte";
  import DialogPortal from "$lib/components/DialogPortal.svelte";
  import { game } from "$lib/state/game.svelte";
  import EquipmentGrid from "$lib/components/EquipmentGrid.svelte";
  import MercenaryPanel from "$lib/components/MercenaryPanel.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import { isWickermanSlot, WICKERMAN_AREAS } from "$lib/equipment";
  import { baseOption, statLabel, itemTypeLabel, slotLabel } from "$lib/pob-labels";
  import ItemCustomizationControls from "$lib/components/ItemCustomizationControls.svelte";
  import CardColumns from "$lib/components/CardColumns.svelte";
  import ItemDetailActions from "$lib/components/ItemDetailActions.svelte";
  import ItemDetailPane from "$lib/components/ItemDetailPane.svelte";
  import ItemTooltipBox from "$lib/components/ItemTooltipBox.svelte";
  import SearchSelect from "$lib/components/SearchSelect.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import SocketViewer from "$lib/components/SocketViewer.svelte";
  import TraderWindow from "$lib/components/TraderWindow.svelte";
  import BuySimilarDialog from "$lib/components/BuySimilarDialog.svelte";
  import { regexes } from "$lib/state/regex.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import type { MenuItem } from "$lib/components/MoreMenu.svelte";
  import SetPicker from "$lib/components/SetPicker.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { confirm } from "$lib/state/confirm.svelte";

  /** With a page, the view shows nothing itself: it draws the Items cards placed on that page. */
  let { page = null }: { page?: Page | null } = $props();
  const placed = untrack(() => page !== null);
  const hasDatabase = $derived(!page || showsItem(page));
  if (placed) onMount(() => itemCards.draw(placedCard));

  function showDatabase() {
    if (page) layout.showModule(page, "items.database");
    else itemsLayout.open("database");
  }

  let slotsResp = $state.raw<SlotsResponse | null>(null);
  let items = $state.raw<ItemInfo[]>([]);
  async function swapWeaponSet(set: WeaponSet) {
    const prev = slotsResp;
    if (prev) {
      slotsResp = {
        ...prev,
        weaponSet: set,
        slots: prev.slots.map((s) => (s.weaponSet !== null ? { ...s, shown: s.weaponSet === set, inactive: s.weaponSet !== set } : s)),
      };
    }
    const res = await build.run(async () => {
      const r = await engine.setWeaponSet(set);
      slotsResp = r;
      return r;
    });
    if (!res && prev) slotsResp = prev;
  }
  let itemSets = $state<ItemSetInfo[]>([]);
  let selectedItem = $state<number | null>(null);
  const memoryScope = buildScope();
  let restoreItem = untrack(() => hasDatabase) ? (recall<number | null>("items:selected", memoryScope) ?? null) : null;
  onDestroy(() => hasDatabase && remember("items:selected", memoryScope, selectedItem));
  let squire = $state<SquireState | null>(null);
  let doll = $state<"character" | "squire" | "wickerman" | "mercenary">("character");
  const squireOffered = $derived(game.current === "poe2" && (build.info?.ascendClassName === "Knight" || !!squire?.present));
  const squireOpen = $derived(squireOffered && doll === "squire");
  const squireLabels = $derived<Record<string, string>>({
    "Weapon 1": m.squire_slot_weapon(),
    "Weapon 2": m.squire_slot_offhand(),
    Helmet: m.squire_slot_helmet(),
    "Body Armour": m.squire_slot_body(),
    Gloves: m.squire_slot_gloves(),
    Boots: m.squire_slot_boots(),
  });
  const squireSlots = $derived<SquireSlot[]>((squire?.slots ?? []).map((s) => ({ ...s, label: squireLabels[s.slot] ?? s.slot })));
  const SQUIRE_STATS: { key: SquireStatKey; label: string; unit?: string; digits?: number }[] = [
    { key: "TotalDPS", label: "Hit DPS" },
    { key: "AverageDamage", label: "Average Damage" },
    { key: "Speed", label: "Attack/Cast Rate", digits: 2 },
    { key: "CritChance", label: "Effective Crit Chance", unit: "%", digits: 1 },
    { key: "HitChance", label: "Hit Chance", unit: "%" },
    { key: "Life", label: "Total Life" },
    { key: "Toughness", label: "Toughness", unit: "%" },
    { key: "EnergyShield", label: "Energy Shield" },
    { key: "Armour", label: "Armour" },
    { key: "Evasion", label: "Evasion rating" },
    { key: "BlockChance", label: "Block Chance", unit: "%" },
    { key: "FireResist", label: "Fire Resistance", unit: "%" },
    { key: "ColdResist", label: "Cold Resistance", unit: "%" },
    { key: "LightningResist", label: "Lightning Resistance", unit: "%" },
    { key: "ChaosResist", label: "Chaos Resistance", unit: "%" },
    { key: "Str", label: "Strength" },
    { key: "Dex", label: "Dexterity" },
    { key: "Int", label: "Intelligence" },
  ];
  const squireStats = $derived(
    SQUIRE_STATS.flatMap(({ key, label, unit = "", digits = 0 }) => {
      const value = squire?.stats?.[key];
      return value == null ? [] : [{ key, label: statLabel(label), value: value.toLocaleString(undefined, { maximumFractionDigits: digits }) + unit }];
    }),
  );
  const squireHeld = $derived(new Set(squireSlots.filter((s) => s.itemId !== 0).map((s) => s.itemId)));
  let merc = $state<MercenaryState | null>(null);
  const mercOffered = $derived(game.current === "poe1");
  const mercOpen = $derived(mercOffered && doll === "mercenary");
  const mercHeld = $derived(new Set(merc && !merc.sharesItemSet ? merc.slots.filter((s) => s.itemId !== 0).map((s) => s.itemId) : []));
  let buySimilarFor = $state<number | null>(null);

  let dbTab = $state<ItemDbName>("unique");
  let sharedTab = $state(false);
  let dbSlot = $state<string | null>(null);
  let dbQuery = $state("");
  let dbType = $state("");
  let dbRows = $state.raw<ItemDbRow[]>([]);
  let dbTypes = $state.raw<{ type: string; count: number }[]>([]);
  let dbTotal = $state(0);
  let dbLoading = $state(false);
  let dbLoaded = $state(false);
  let dbBusy = false;
  let dbStamp = 0;
  let dbTimer = 0;
  let dbLocalCache: { key: string; items: ItemDbRow[]; types: { type: string; count: number }[] } | null = null;

  let editOpen = $state(false);
  let editText = $state("");
  let editItemId = $state<number | null>(null);
  let editingPreview = $state(false);
  let editError = $state<string | null>(null);
  let editBusy = $state(false);

  type Preview = Awaited<ReturnType<typeof engine.itemPreview>> & { text: string; customization: ItemCustomization };
  let preview = $state<Preview | null>(null);
  let previewError = $state<string | null>(null);
  let previewLoading = $state(false);
  let previewCommitting = $state(false);
  let affixPending = $state(false);
  let detailTransition = $state(false);
  let previewSlot = $state("");
  let detailPane = $state<HTMLDivElement | undefined>();
  const scrollHold = createScrollHold();
  let pendingPaste = $state<{ text: string; stamp: number } | null>(null);
  let previewStamp = 0;
  let alive = true;
  const generation = untrack(() => build.info!.generation);
  const previewStale = $derived(preview?.rev !== build.rev);
  // Both flags belong to the open item's controls and stay set if its card folds mid-edit.
  const controlsBusy = $derived((affixPending || detailTransition) && (placed ? itemCards.has("database") : itemsLayout.bodyShown("database")));
  const itemTransitionBusy = $derived(controlsBusy || previewLoading || previewCommitting);
  const itemBusy = $derived(itemTransitionBusy || build.busy > 0);

  onDestroy(() => {
    alive = false;
    previewStamp++;
    clearTimeout(tipTimer);
  });

  function discardPreview() {
    previewStamp++;
    pendingPaste = null;
    preview = null;
    previewError = null;
    previewLoading = false;
  }

  function setAffixPending(pending: boolean) {
    if (pending) scrollHold.capture(detailPane);
    affixPending = pending;
  }

  $effect(() => {
    const pane = detailPane;
    return () => scrollHold.release(pane);
  });

  // The floor only has to outlast the edit; left in place, it keeps blank space below content that shrank.
  $effect(() => {
    if (itemBusy) return;
    void tick().then(() => {
      if (!itemBusy) scrollHold.release();
    });
  });

  async function requestPreview(
    text: string, stamp = ++previewStamp, normalise?: boolean, reportUnrecognized = false, updated?: ItemCustomization,
  ) {
    previewLoading = true;
    previewError = null;
    try {
      if (normalise !== undefined) {
        text = await gameLocale.translateClipboardToEnglish(text);
        if (!alive || stamp !== previewStamp) return false;
        const prepared = await engine.prepareItemPreview(text, generation, normalise);
        if (!alive || stamp !== previewStamp) return false;
        if (prepared.raw == null) {
          if (reportUnrecognized) previewError = m.items_text_unrecognized();
          return false;
        }
        text = prepared.raw;
      }
      if (!text.trim()) throw new Error(m.items_paste_empty());
      if (!hasDatabase) {
        goTo("items", { view: "items", preview: text });
        return true;
      }
      let result: Awaited<ReturnType<typeof engine.itemPreview>>;
      let customization: ItemCustomization;
      for (;;) {
        const showDifferences = statDiff;
        const revision = build.rev;
        [result, customization] = await Promise.all([
          engine.itemPreview(text, generation),
          updated?.raw === text ? updated : engine.itemCustomization({ raw: text, generation }),
        ]);
        if (!alive || stamp !== previewStamp) return false;
        if (revision !== build.rev || showDifferences !== statDiff) continue;
        break;
      }
      const pane = updated && preview ? detailPane : undefined;
      const restoreScroll = scrollHold.keep(pane, () => alive && pane === detailPane);
      if (!updated && preview?.text !== text) showDatabase();
      preview = { ...result, text, customization };
      restoreScroll();
      if (dbSlot && result.slots.some((s) => s.slot === dbSlot)) previewSlot = dbSlot;
      else if (!result.slots.some((s) => s.slot === previewSlot)) previewSlot = result.slots[0]?.slot ?? "";
      hideTip();
      return true;
    } catch (e) {
      if (alive && stamp === previewStamp) previewError = String(e);
      return false;
    } finally {
      if (alive && stamp === previewStamp) previewLoading = false;
    }
  }

  async function customizePreview(edit: ItemCustomizationEdit) {
    if (!preview || previewLoading || previewCommitting) return false;
    scrollHold.capture(detailPane);
    const stamp = ++previewStamp;
    previewLoading = true;
    previewError = null;
    try {
      const updated = await engine.customizeItem({ raw: preview.text, generation }, edit);
      if (alive && stamp === previewStamp) {
        if (await requestPreview(updated.raw, stamp, undefined, false, updated)) return updated;
      }
      return false;
    } catch (e) {
      if (alive && stamp === previewStamp) previewError = String(e);
      return false;
    } finally {
      if (alive && stamp === previewStamp) previewLoading = false;
    }
  }

  async function pasteItem() {
    if (previewCommitting) return;
    const stamp = ++previewStamp;
    pendingPaste = null;
    previewLoading = true;
    previewError = null;
    try {
      const text = (await readText()) ?? "";
      if (alive && stamp === previewStamp) pendingPaste = { text, stamp };
    } catch (e) {
      if (alive && stamp === previewStamp) {
        previewError = m.items_paste_failed({ error: String(e) });
        previewLoading = false;
      }
    }
  }

  $effect(() => {
    const pending = pendingPaste;
    if (!pending || build.busy > 0) return;
    untrack(() => {
      pendingPaste = null;
      if (alive && pending.stamp === previewStamp) void requestPreview(pending.text, pending.stamp, true);
    });
  });

  function editPreview() {
    if (itemTransitionBusy) return;
    editItemId = null;
    editingPreview = true;
    editText = preview?.text ?? "";
    editError = null;
    editOpen = true;
  }

  async function addPreview(equip: boolean) {
    if (!preview || itemBusy || previewStale) return;
    const candidate = preview;
    const slot = previewSlot;
    if (equip && !candidate.slots.some((s) => s.slot === slot)) return;
    previewCommitting = true;
    previewError = null;
    // Clear the committed draft before sync, which can fail independently.
    const result = await build.run(async () => {
      try {
        return equip
          ? await engine.equipItemRaw(candidate.text, slot, generation)
          : await engine.itemEdit(candidate.text, undefined, generation);
      } catch (e) {
        if (alive) previewError = String(e);
        throw e;
      }
    }, { sync: false });
    if (result && alive) {
      discardPreview();
      selectedItem = null;
    }
    if (result) await build.run(() => build.sync(), { sync: false, user: false });
    if (result) followInWindow(result.itemId);
    previewCommitting = false;
  }

  // Only the pop-out follows: inline, the detail would replace the database list being browsed.
  function followInWindow(itemId: number) {
    if (itemWindow.open) void itemWindow.show(itemId);
  }

  async function previewText(load: () => Promise<string>) {
    if (previewCommitting) return;
    const stamp = ++previewStamp;
    previewLoading = true;
    previewError = null;
    try {
      const raw = await load();
      if (alive && stamp === previewStamp) await requestPreview(raw, stamp, true);
    } catch (e) {
      if (alive && stamp === previewStamp) {
        previewError = String(e);
        previewLoading = false;
      }
    }
  }

  // A double-click, or Enter on the focused name, opens the preview; a single click leaves the list in place.
  function previewOnOpen(e: MouseEvent, load: () => Promise<string>) {
    if (e.detail === 0 || e.detail === 2) void previewText(load);
  }

  async function equipFromDb(name: string) {
    const r = await build.run(() => engine.itemDbEquip(dbShown, name, dbSlot ?? undefined));
    if (r) followInWindow(r.itemId);
  }

  async function equipShared(index: number) {
    const r = await build.run(() => engine.equipSharedItem(index, dbSlot ?? undefined));
    if (r) followInWindow(r.itemId);
  }

  $effect(() => {
    build.rev;
    statDiff;
    untrack(() => {
      if (preview && !previewCommitting && !previewLoading) void requestPreview(preview.text);
    });
  });

  type CraftData = { types: string[]; bases: Record<string, CraftBase[]>; noRare: string[] };
  let craftOpen = $state(false);
  let craftAll: CraftData | null = null;
  let craftData = $state<CraftData | null>(null);
  let craftSlot = $state<string | null>(null);
  let craftType = $state("");
  let craftBase = $state("");
  let craftRarity = $state("RARE");
  let craftTitle = $state("New Item");
  let craftEquip = $state(true);
  const craftNoRare = $derived(!!craftData?.noRare.includes(craftType));
  $effect(() => {
    if (craftNoRare && craftRarity === "RARE") craftRarity = "MAGIC";
  });

  // shared items (main.sharedItemList; app-added ones persisted locally)
  let shared = $state<SharedItem[]>([]);
  let sharedRefresh = $state(0);
  const sharedRows = $derived.by(() => {
    const q = dbQuery.trim();
    return q
      ? shared.filter(
          (it) =>
            gameLocale.matches(it.name, gameLocale.itemName(it.name, it.rarity), q) ||
            gameLocale.matches(it.baseName, gameLocale.base(it.baseName), q),
        )
      : shared;
  });
  $effect(() => {
    if (!sharedTab) return;
    build.rev;
    sharedRefresh;
    let live = true;
    engine
      .getSharedItems()
      .then((r) => {
        if (live) shared = r.items;
      })
      .catch(() => {
        if (live) shared = [];
      });
    return () => {
      live = false;
    };
  });
  onMount(() => {
    const off = listen(SHARED_ITEMS_CHANGED, () => sharedRefresh++);
    return () => void off.then((unlisten) => unlisten());
  });
  async function addShared(itemId: number) {
    const items = await saveTemplate(itemId);
    if (items) {
      shared = items;
      templateSaved = itemId;
    }
  }
  let templateSaved = $state<number | null>(null);
  $effect(() => {
    selectedItem;
    build.rev;
    templateSaved = null;
  });
  async function removeShared(it: SharedItem) {
    const items = await removeTemplate(it);
    if (items) shared = items;
  }

  function popOut() {
    if (selectedItem == null) return;
    const id = selectedItem;
    selectItem(null);
    void itemWindow.show(id);
  }

  $effect(() => {
    const id = itemWindow.docked;
    if (id == null) return;
    untrack(() => {
      itemWindow.docked = null;
      if (preview) discardPreview();
      openItem(id);
    });
  });

  // The Trader window: a weighted trade search per slot, opened in the browser.
  let traderOpen = $state(false);
  let traderFocus = $state<string | null>(null);
  function openTrader(slotName: string | null) {
    traderFocus = slotName;
    traderOpen = true;
  }

  async function openCraft(slot: string | null = null, equip = slot != null || craftEquip) {
    craftSlot = slot;
    craftEquip = equip;
    craftOpen = true;
    const loaded = slot ? await engine.craftBases(slot).catch(() => null) : (craftAll ??= await engine.craftBases().catch(() => null));
    if (craftSlot !== slot) return;
    craftData = loaded;
    if (craftData && !craftData.bases[craftType]?.some((b) => b.id === craftBase)) {
      if (!craftData.types.includes(craftType)) craftType = craftData.types[0] ?? "";
      craftBase = craftData.bases[craftType]?.[0]?.id ?? "";
    }
  }
  async function doCraft() {
    if (itemBusy) return;
    const slotName = craftEquip && craftSlot ? craftSlot : undefined;
    const r = await build.run(() => engine.craftItem({ type: craftType, baseName: craftBase, rarity: craftRarity, title: craftTitle, equip: craftEquip, slotName }));
    if (r) {
      craftOpen = false;
      if (hasDatabase) selectedItem = r.itemId;
    }
  }


  let tip = $state<{ tt: Tooltip; x: number; y: number } | null>(null);
  let tipTimer = 0;
  const tipCache = new Map<string, Tooltip>();

  const shownSlots = $derived((slotsResp?.slots ?? []).filter((s) => s.shown && !s.inactive));
  const gearSlots = $derived(shownSlots.filter((s) => s.nodeId == null && !isWickermanSlot(s)));
  const socketSlots = $derived(shownSlots.filter((s) => s.nodeId != null));
  const characterSlots = $derived((slotsResp?.slots ?? []).filter((s) => !isWickermanSlot(s)));
  const wickermanLabels = $derived([m.wickerman_slot_head(), m.wickerman_slot_torso(), m.wickerman_slot_upper_limb(), m.wickerman_slot_lower_limb()]);
  const wickermanSlots = $derived(shownSlots.filter(isWickermanSlot).map((s, i) => ({ ...s, label: wickermanLabels[i] ?? s.label })));
  const wickermanAreas = $derived(Object.fromEntries(wickermanSlots.map((s, i) => [s.slot, WICKERMAN_AREAS[i]])));
  const wickermanOpen = $derived(wickermanSlots.length > 0 && doll === "wickerman");
  const dbShown = $derived<ItemDbName>(dbTab === "viscera" && !wickermanSlots.length ? "unique" : dbTab);
  const wickermanEmpty = $derived(!items.some((it) => wickermanSlots.some((s) => it.compatibleSlots.includes(s.slot))));
  const selectedEquippedSlot = $derived(selectedItem == null ? null : (items.find((i) => i.id === selectedItem)?.equippedSlot ?? null));

  $effect(() => {
    build.rev;
    tipCache.clear();
    hideTip();
    let live = true;
    const squireFetch = game.current === "poe2" ? engine.getSquire().catch(() => null) : Promise.resolve(null);
    const mercFetch = game.current === "poe1" ? engine.getMercenary().catch(() => null) : Promise.resolve(null);
    Promise.all([engine.listSlots(), engine.getItems(), engine.listItemSets(), squireFetch, mercFetch]).then(([s, i, sets, sq, mc]) => {
      if (!live) return;
      slotsResp = s;
      items = i.items;
      itemSets = sets.itemSets;
      squire = sq;
      merc = mc;
      if (restoreItem != null && items.some((it) => it.id === restoreItem)) selectedItem = restoreItem;
      restoreItem = null;
    });
    return () => { live = false; };
  });

  const dbSlotInfo = $derived(dbSlot ? characterSlots.find((s) => s.slot === dbSlot) : undefined);
  $effect(() => {
    if (dbSlot && slotsResp && (!dbSlotInfo || items.some((it) => it.id === dbSlotInfo.itemId))) dbSlot = null;
  });

  function findForSlot(slot: string, tab?: ItemDbName) {
    hideTip();
    if (!hasDatabase) {
      goTo("items", { view: "items", slot, db: tab });
      return;
    }
    if (preview && !tab) {
      if (preview.slots.some((s) => s.slot === slot)) previewSlot = slot;
      return;
    }
    if (!tab && dbSlot === slot && selectedItem == null) {
      dbSlot = null;
      return;
    }
    if (preview) discardPreview();
    selectedItem = null;
    sharedTab = false;
    showDatabase();
    if (tab) dbTab = tab;
    dbType = "";
    dbSlot = slot;
  }

  let slotMenu = $state<{ x: number; y: number; slot: string; unique?: number; rare?: number } | null>(null);
  function openRegex(slot: string) {
    const entry = characterSlots.find((s) => s.slot === slot);
    const equippedId = entry && entry.itemId !== 0 && items.some((it) => it.id === entry.itemId) ? entry.itemId : null;
    regexes.openDialog({ slot, slotTitle: slotLabel(entry?.label ?? slot), itemId: equippedId });
  }
  function openSlotMenu(e: MouseEvent, slot: string) {
    hideTip();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const fromKeyboard = e.clientX === 0 && e.clientY === 0;
    const menu = { x: fromKeyboard ? r.left + 8 : e.clientX, y: fromKeyboard ? r.bottom : e.clientY, slot };
    slotMenu = menu;
    Promise.all([engine.itemDbList({ db: "unique", slot, limit: 0 }), engine.itemDbList({ db: "rare", slot, limit: 0 })])
      .then(([unique, rare]) => {
        if (slotMenu?.slot === slot) slotMenu = { ...slotMenu, unique: unique.total, rare: rare.total };
      })
      .catch(() => {});
  }
  const slotMenuItems = $derived.by<MenuItem[]>(() => {
    const menu = slotMenu;
    if (!menu) return [];
    const none = m.items_slot_none_fit();
    const equipped = characterSlots.find((s) => s.slot === menu.slot && s.itemId !== 0 && items.some((it) => it.id === s.itemId));
    const list: MenuItem[] = [
      { label: m.items_add_unique(), disabled: menu.unique === 0, title: menu.unique === 0 ? none : undefined, onclick: () => findForSlot(menu.slot, "unique") },
      { label: m.items_add_rare(), disabled: menu.rare === 0, title: menu.rare === 0 ? none : undefined, onclick: () => findForSlot(menu.slot, "rare") },
      { label: m.items_craft(), separator: true, onclick: () => void openCraft(menu.slot) },
      { label: m.items_create_regex(), onclick: () => openRegex(menu.slot) },
    ];
    if (equipped) {
      list.push({
        label: m.items_slot_remove(),
        title: m.items_slot_remove_title(),
        danger: true,
        separator: true,
        onclick: () => build.run(() => engine.equipItem(menu.slot, 0)),
      });
    }
    return list;
  });

  let dbPending = false;
  function loadDb() {
    if (dbBusy) {
      dbPending = true;
      return;
    }
    const loc = gameLocale.active;
    const localFilter = !!loc && dbQuery.trim().length > 0;
    const query = dbQuery;
    const cacheKey = `${game.current}:${dbShown}:${dbType}:${dbSlot ?? ""}`;
    if (localFilter && dbLocalCache?.key === cacheKey) {
      const matched = dbLocalCache.items.filter(
        (row) =>
          gameLocale.matches(row.name, loc.itemName(row.name, row.rarity), query) ||
          gameLocale.matches(row.baseName, loc.base(row.baseName), query) ||
          gameLocale.matches(row.type, loc.itemClass(row.type), query),
      );
      dbRows = matched.slice(0, 80);
      dbTotal = matched.length;
      dbTypes = dbLocalCache.types;
      dbLoaded = true;
      return;
    }
    dbBusy = true;
    dbPending = false;
    const stamp = ++dbStamp;
    dbLoading = !dbLoaded;
    engine
      .itemDbList({ db: dbShown, query: localFilter ? "" : query, type: dbType || undefined, slot: dbSlot ?? undefined, limit: localFilter ? 3000 : 80 })
      .then((r) => {
        if (stamp === dbStamp) {
          if (localFilter) {
            dbLocalCache = { key: cacheKey, items: r.items, types: r.types };
            const matched = r.items.filter(
              (row) =>
                gameLocale.matches(row.name, loc.itemName(row.name, row.rarity), query) ||
                gameLocale.matches(row.baseName, loc.base(row.baseName), query) ||
                gameLocale.matches(row.type, loc.itemClass(row.type), query),
            );
            dbRows = matched.slice(0, 80);
            dbTotal = matched.length;
          } else {
            dbRows = r.items;
            dbTotal = r.total;
          }
          dbTypes = r.types;
          dbLoaded = true;
        }
      })
      .catch(() => {})
      .finally(() => {
        dbBusy = false;
        dbLoading = false;
        if (dbPending) loadDb();
      });
  }
  $effect(() => {
    const q = dbQuery;
    dbType;
    dbShown;
    dbSlot;
    gameLocale.active;
    untrack(() => {
      clearTimeout(dbTimer);
      dbTimer = window.setTimeout(loadDb, q.length > 0 ? 120 : 0);
    });
    return () => clearTimeout(dbTimer);
  });

  function equipSlot(slot: string, id: number) {
    if (itemBusy) return;
    build.run(() => engine.equipItem(slot, id));
  }

  function dragItem(event: PointerEvent, itemId: number, from: string | null) {
    const it = items.find((entry) => entry.id === itemId);
    if (!it || itemBusy) return;
    startItemDrag(event, {
      itemId,
      art: { name: it.title ?? it.name, baseName: it.baseName, rarity: it.rarity },
      from,
      fits: it.compatibleSlots,
      start: hideTip,
      drop: (to, copy) => {
        if (!itemBusy) build.run(() => engine.moveItem(itemId, to, from, copy));
      },
    });
  }

  function slotTip(e: MouseEvent | FocusEvent | HTMLElement, slot: string, itemId: number) {
    showTip(e, `s${slot}:${itemId}`, () => engine.itemTooltip({ itemId, slotName: slot }));
  }

  function slotOptions(slot: string) {
    return [
      { value: "0", label: "—" },
      ...items
        .filter((it) => it.compatibleSlots.includes(slot))
        .map((it) => ({ value: String(it.id), label: gameLocale.itemName(it.name, it.rarity), search: it.name, color: rarityColor[it.rarity ?? ""] })),
    ];
  }

  async function equipSquire(slot: string, id: number) {
    if (itemBusy) return;
    const next = await build.run(() => engine.setSquireItem(slot, id));
    if (next) squire = next;
  }

  function squireOptions(s: SquireSlot) {
    return [
      { value: "0", label: "—" },
      ...items
        .filter((it) => s.options.includes(it.id))
        .map((it) => ({ value: String(it.id), label: gameLocale.itemName(it.name, it.rarity), search: it.name, color: rarityColor[it.rarity ?? ""] })),
    ];
  }

  function itemTip(e: MouseEvent | FocusEvent | HTMLElement, id: number) {
    showTip(e, `i${id}`, () => engine.itemTooltip({ itemId: id }));
  }

  function craftTip(anchor: HTMLElement, baseName: string) {
    const craft = { type: craftType, baseName, rarity: craftRarity, title: craftTitle };
    const slotName = craftSlot ?? undefined;
    showTip(anchor, `c${craftType}:${baseName}:${craftRarity}:${craftTitle}:${slotName ?? ""}`, () => engine.itemTooltip({ craft, slotName }));
  }

  function showSquireStats() {
    if (squire?.group != null) build.setMainSkill(squire.group);
  }

  function openSquireSkill() {
    if (squire?.group == null) return;
    goTo("skills", { view: "skills", group: squire.group });
  }

  function setSlotActive(slot: string, active: boolean) {
    if (itemBusy) return;
    build.run(() => engine.setSlotActive(slot, active));
  }

  async function toggleWeaponSetLock(slot: string, locked: boolean) {
    if (itemBusy) return;
    const prev = slotsResp;
    if (prev) {
      const canon = slot.replace(/ (Swap|Set 3)$/, "");
      const clicked = prev.slots.find((s) => s.slot === slot);
      const source = (clicked && clicked.itemId !== 0 ? clicked : prev.slots.find((s) => s.slot.replace(/ (Swap|Set 3)$/, "") === canon && s.itemId !== 0)) ?? null;
      const keptId = clicked?.itemId ?? 0;
      slotsResp = {
        ...prev,
        slots: prev.slots.map((s) => {
          if (s.slot.replace(/ (Swap|Set 3)$/, "") !== canon) return s;
          if (locked) {
            return {
              ...s,
              lockedToAllSets: true,
              ...(source ? { itemId: source.itemId, itemName: source.itemName, itemRarity: source.itemRarity } : {}),
            };
          }
          const clearPeer = keptId !== 0 && s.slot !== slot && s.itemId === keptId;
          return {
            ...s,
            lockedToAllSets: false,
            ...(clearPeer ? { itemId: 0, itemName: null, itemRarity: null } : {}),
          };
        }),
      };
    }
    const res = await build.run(async () => {
      const r = await engine.setWeaponSetLock(slot, locked);
      slotsResp = r;
      if (r.cleared?.length) {
        const names = r.cleared.map((c) => slotLabel(c)).join(", ");
        ui.notify(locked ? m.items_weapon_lock_cleared({ slots: names }) : m.items_weapon_unlock_cleared({ slots: names }));
      }
      return r;
    });
    if (!res && prev) slotsResp = prev;
  }

  function selectItem(id: number | null) {
    if (id != null && itemWindow.open) {
      hideTip();
      void itemWindow.show(id);
      return;
    }
    openItem(id);
  }

  function openItem(id: number | null) {
    hideTip();
    if (id != null && !hasDatabase) {
      goTo("items", { view: "items", item: id });
      return;
    }
    selectedItem = id;
    if (id != null) showDatabase();
  }
  const shownItem = $derived(selectedItem ?? (itemWindow.open ? itemWindow.itemId : null));

  $effect(() => {
    const j = ui.jump;
    if ((page && (!hasDatabase || holds(page, "items"))) || j?.view !== "items") return;
    untrack(() => {
      ui.jump = null;
      restoreItem = null;
      if ("preview" in j) void requestPreview(j.preview);
      else if ("slot" in j) findForSlot(j.slot, j.db ?? dbShown);
      else selectItem(j.item);
    });
  });

  // PoB's own Ctrl+D: the "removing this item will give you" lines in item tooltips.
  let statDiff = $state<boolean | null>(null);
  engine.statDifferences().then((r) => (statDiff = r.show)).catch(() => {});
  async function setStatDiff(show: boolean) {
    try {
      statDiff = (await engine.statDifferences(show)).show;
      tipCache.clear();
      tip = null;
    } catch {}
  }
  let dbSearchEl = $state<HTMLInputElement>();
  const scope = placed ? itemCards : moduleScope();

  async function focusSearch() {
    showDatabase();
    await tick();
    dbSearchEl?.focus();
    dbSearchEl?.select();
  }

  function onKey(e: KeyboardEvent) {
    if (!scope.owns()) return;
    if (e.defaultPrevented) return;
    if (modKey(e) && !e.shiftKey && !e.altKey && shortcutKey(e).toLowerCase() === "f" && hasDatabase && !editOpen && !craftOpen && !traderOpen && buySimilarFor == null && !document.querySelector('[aria-modal="true"]')) {
      e.preventDefault();
      void focusSearch();
      return;
    }
    const target = e.target;
    if (target instanceof Element && target.closest('input, textarea, select, [contenteditable]:not([contenteditable="false"]), [role="textbox"], [role="dialog"]')) return;
    if (document.querySelector('[aria-modal="true"]')) return;
    if (editOpen || craftOpen || traderOpen || buySimilarFor != null || confirm.current) return;
    if ((e.ctrlKey || e.metaKey) && !e.shiftKey && !e.altKey && shortcutKey(e).toLowerCase() === "v") {
      e.preventDefault();
      if (!e.repeat) void pasteItem();
      return;
    }
    if (modKey(e) && !e.shiftKey && !e.altKey && shortcutKey(e).toLowerCase() === "d" && statDiff !== null) {
      e.preventDefault();
      void setStatDiff(!statDiff);
    }
  }

  // Beside the hovered row rather than under the pointer, so the row's own
  // buttons and the rows below stay visible.
  let tipRequest = 0;
  function showTip(e: MouseEvent | FocusEvent | HTMLElement, key: string, fetch: () => Promise<Tooltip>) {
    if (itemDrag.current) return;
    clearTimeout(tipTimer);
    const request = ++tipRequest;
    tip = null;
    const row = (e instanceof HTMLElement ? e : (e.currentTarget as HTMLElement | null))?.getBoundingClientRect();
    let x = Math.min(("clientX" in e ? e.clientX : 8) + 16, window.innerWidth - 560);
    let y = Math.min(("clientY" in e ? e.clientY : 8) + 12, Math.max(window.innerHeight - 520, 40));
    if (row) {
      x = row.right + 8 + 540 <= window.innerWidth ? row.right + 8 : Math.max(8, row.left - 540 - 8);
      y = row.top;
    }
    tipTimer = window.setTimeout(async () => {
      const cached = tipCache.get(key);
      if (cached) {
        tip = { tt: cached, x, y };
        return;
      }
      try {
        const r = await fetch();
        if (request !== tipRequest) return;
        tipCache.set(key, r);
        tip = { tt: r, x, y };
      } catch {
        if (request === tipRequest) tip = null;
      }
    }, 120);
  }
  function hideTip() {
    tipRequest++;
    clearTimeout(tipTimer);
    tip = null;
  }

  let socketView = $state<{ nodeId: number; anchor: DOMRect } | null>(null);

  const LIST_ROW = 27;
  const databaseTitle = $derived(preview ? m.items_preview_title() : selectedItem != null ? m.items_item() : m.items_database());
  const errorCard = $derived((["database", "controls", "equipment", "slots", "list", "jewels"] as const).find((id) => itemCards.has(id)));
  const cards = $derived<Partial<Record<ItemCard, { title: string; sum?: string; minHeight?: number }>>>({
    equipment: { title: m.items_equipment() },
    slots: mercOpen ? undefined : { title: m.items_slots() },
    list: { title: m.items_in_build(), sum: String(items.length), minHeight: 32 + Math.min(Math.max(items.length, 2), 8) * LIST_ROW },
    jewels: socketSlots.length ? { title: m.items_jewel_sockets(), sum: String(socketSlots.length) } : undefined,
    copied: copiedItemsCard(LIST_ROW),
    database: { title: databaseTitle, sum: preview || selectedItem != null ? undefined : String(sharedTab ? sharedRows.length : dbTotal) },
  });

  async function openEdit(itemId: number | null) {
    if (itemId == null && previewCommitting) return;
    editError = null;
    editItemId = itemId;
    editingPreview = false;
    if (itemId != null) {
      const r = await engine.itemRaw(itemId).catch(() => null);
      editText = r?.raw ?? "";
    } else {
      editText = "";
    }
    editOpen = true;
  }
  async function saveEdit(asNew: boolean) {
    if (editBusy || itemBusy) return;
    editBusy = true;
    editError = null;
    try {
      if (editItemId == null) {
        if (await requestPreview(editText, undefined, !editingPreview, true)) editOpen = false;
        else {
          editError = previewError;
          previewError = null;
        }
        return;
      }
      const normalized = await gameLocale.translateClipboardToEnglish(editText);
      const saved = await build.run(async () => {
        try {
          return await engine.itemEdit(normalized, asNew ? undefined : (editItemId ?? undefined));
        } catch (e) {
          editError = String(e);
          throw e;
        }
      });
      if (saved) editOpen = false;
      else if (!editError) editError = build.error;
    } catch (e) {
      editError = String(e);
    } finally {
      editBusy = false;
    }
  }

  const rarityColor: Record<string, string> = {
    UNIQUE: "var(--c-unique)",
    RARE: "var(--c-rare)",
    MAGIC: "var(--c-magic)",
    NORMAL: "var(--c-normal)",
    RELIC: "var(--c-gem)",
  };
</script>

<svelte:window onkeydown={onKey} />

{#snippet slotRow(s: SlotsResponse["slots"][number])}
  {const drag = $derived(itemDrag.current)}
  {const fits = $derived(!!drag && canDrop(drag, s.slot))}
  <div
    class={["slot", { jewel: s.nodeId != null, "drop-ok": fits, "drop-over": fits && drag?.over === s.slot }]}
    data-drop-slot={s.slot}
    role="note"
    onmouseenter={(e) => {
      if (s.nodeId != null) socketView = { nodeId: s.nodeId, anchor: e.currentTarget.getBoundingClientRect() };
      if (s.itemId !== 0) slotTip(e, s.slot, s.itemId);
    }}
    onmouseleave={() => {
      socketView = null;
      hideTip();
    }}
    onfocusin={(e) => s.nodeId != null && (socketView = { nodeId: s.nodeId, anchor: e.currentTarget.getBoundingClientRect() })}
    onfocusout={(e) => !e.currentTarget.contains(e.relatedTarget as Node | null) && (socketView = null)}
    oncontextmenu={(e) => {
      e.preventDefault();
      openSlotMenu(e, s.slot);
    }}
  >
    {#if s.active != null}
      <label class="sname act" title={s.itemId === 0 ? undefined : (s.active ? m.items_slot_on : m.items_slot_off)({ slot: slotLabel(s.label ?? s.slot) })}>
        <input type="checkbox" checked={s.active} disabled={s.itemId === 0 || itemBusy} onchange={(e) => setSlotActive(s.slot, (e.target as HTMLInputElement).checked)} />
        {slotLabel(s.label ?? s.slot)}
      </label>
    {:else}
      <span class="sname">{slotLabel(s.label ?? s.slot)}</span>
    {/if}
    <span class={["pick", { off: s.active === false && s.itemId !== 0 }]}>
      <SearchSelect
        value={String(s.itemId)}
        options={slotOptions(s.slot)}
        label={slotLabel(s.label ?? s.slot)}
        disabled={itemBusy}
        onchange={(id) => equipSlot(s.slot, Number(id))}
        onhover={(id, anchor) => (anchor && Number(id) ? slotTip(anchor, s.slot, Number(id)) : hideTip())}
      />
    </span>
    <span class="sactions">
      {#if game.current === "poe2" && /^(Weapon [12])( Swap| Set 3)?$/.test(s.slot) && (s.itemId !== 0 || s.lockedToAllSets)}
        {const locked = $derived(!!s.lockedToAllSets)}
        {const tip = $derived(locked ? m.items_weapon_unlock() : m.items_weapon_lock())}
        <button
          class={["btn sm ghost wlock-row", { on: locked }]}
          type="button"
          disabled={build.busy > 0}
          aria-pressed={locked}
          aria-label={tip}
          title={locked ? `${tip} (${m.items_weapon_locked_badge()})` : tip}
          onclick={() => toggleWeaponSetLock(s.slot, !locked)}
        >
          <Icon name={locked ? "lock-simple" : "lock-simple-open"} size={13} />
        </button>
      {/if}
      <button
        class="btn sm ghost find"
        disabled={s.itemId === 0}
        onclick={() => (buySimilarFor = s.itemId)}
        title={m.items_buy_similar_title()}
        aria-label={m.items_buy_similar()}
      >
        <Icon name="magnifying-glass" size={14} />
      </button>
    </span>
  </div>
{/snippet}

{#snippet squireRow(s: SquireSlot)}
  <div class="slot" role="note" onmouseenter={(e) => s.itemId !== 0 && itemTip(e, s.itemId)} onmouseleave={hideTip}>
    <span class="sname">{s.label}</span>
    <span class="pick">
      <SearchSelect
        value={String(s.itemId)}
        options={squireOptions(s)}
        label={s.label ?? s.slot}
        disabled={itemBusy}
        onchange={(id) => equipSquire(s.slot, Number(id))}
        onhover={(id, anchor) => (anchor && Number(id) ? itemTip(anchor, Number(id)) : hideTip())}
      />
    </span>
  </div>
{/snippet}

{#snippet equipmentCard()}
  {#if squireOffered || mercOffered || wickermanSlots.length}
    {const characterOpen = $derived(!squireOpen && !wickermanOpen && !mercOpen)}
    <div class="tabrow">
      <span class="tabs2" role="tablist" aria-label={m.items_equipment()}>
        <button class={["t2", { on: characterOpen }]} role="tab" aria-selected={characterOpen} onclick={() => (doll = "character")}>{m.squire_character()}</button>
        {#if squireOffered}
          <button class={["t2", { on: squireOpen }]} role="tab" aria-selected={squireOpen} onclick={() => (doll = "squire")}>{m.squire_title()}</button>
        {/if}
        {#if mercOffered}
          <button class={["t2", { on: mercOpen }]} role="tab" aria-selected={mercOpen} onclick={() => (doll = "mercenary")}>{m.mercenary_title()}</button>
        {/if}
        {#if wickermanSlots.length}
          <button class={["t2", { on: wickermanOpen }]} role="tab" aria-selected={wickermanOpen} onclick={() => (doll = "wickerman")}>{m.wickerman_title()}</button>
        {/if}
      </span>
    </div>
  {/if}
  {#if wickermanOpen}
    <EquipmentGrid slots={wickermanSlots} areas={wickermanAreas} {items} game={game.current} selectedItem={shownItem} legend={false}
      onselect={selectItem}
      onitemhover={(event, id) => itemTip(event, id)}
      ongemhover={() => {}}
      onleave={hideTip} />
    <p class="sqnote">{m.wickerman_hint()}</p>
    {#if wickermanEmpty}<p class="sqnote">{m.wickerman_no_items()}</p>{/if}
  {:else if mercOpen}
    {#if merc}
      <MercenaryPanel {merc} {items} busy={itemBusy} selectedItem={shownItem} optionsFor={squireOptions}
        onstate={(next) => (merc = next)}
        onselect={selectItem}
        onitemhover={itemTip}
        onleave={hideTip} />
    {/if}
  {:else if squireOpen}
    <div class="squirehead">
      <span class="sqname">{m.squire_title()}</span>
      {#if squire?.level != null}<span class="dim num small">{m.squire_level({ level: squire.level })}</span>{/if}
      {#if squire?.grantedBy?.node}<span class="dim small">{m.squire_granted_by({ node: gameLocale.passive(squire.grantedBy.node) })}</span>{/if}
      <span class="grow"></span>
      {#if squire?.group != null}
        <button class="btn sm ghost" title={m.squire_open_skill_title()} onclick={openSquireSkill}>{m.squire_open_skill()}</button>
      {/if}
    </div>
    {#if !squire?.present}<p class="sqnote warn">{m.squire_no_skill()}</p>{/if}
    <EquipmentGrid slots={squireSlots} {items} game={game.current} selectedItem={shownItem} legend={false}
      onselect={selectItem}
      onitemhover={(event, id) => itemTip(event, id)}
      ongemhover={() => {}}
      onleave={hideTip} />
    <p class="sqnote">{m.squire_equipment_hint()}</p>
    {#if squire?.stats}
      <div class="subhead"><span>{m.squire_stats()}</span></div>
      {#if squire.stats.skill}
        <p class="sqnote">{gameLocale.gem(squire.stats.skill)}</p>
      {:else}
        <p class="sqnote">{m.squire_no_usable_skill()}</p>
      {/if}
      <dl class="sqstats">
        {#each squireStats as row (row.key)}
          <div><dt>{row.label}</dt><dd class="num">{row.value}</dd></div>
        {/each}
      </dl>
    {:else if squire?.group != null}
      <div class="subhead"><span>{m.squire_stats()}</span></div>
      <p class="sqnote">{m.squire_stats_main_hint({ skill: gameLocale.gem("Summon Squire") })}</p>
      <div class="sqaction"><button class="btn sm" disabled={itemBusy} onclick={showSquireStats}>{m.skills_set_main()}</button></div>
    {/if}
  {:else}
    <EquipmentGrid slots={characterSlots} {items} game={game.current} groups={build.skills?.socketGroups ?? []} selectedItem={shownItem}
      framed
      weaponSet={slotsResp?.weaponSet ?? 1}
      weaponSetCount={slotsResp?.weaponSetCount ?? 2}
      weaponSetDisabled={build.busy > 0}
      onweaponset={swapWeaponSet}
      targetSlot={preview ? previewSlot : selectedItem == null ? dbSlot : null}
      onselect={(id) => selectItem(selectedItem === id ? null : id)}
      onempty={(slot) => findForSlot(slot)}
      onslotmenu={openSlotMenu}
      ondragitem={(event, slot, id) => dragItem(event, id, slot)}
      onactive={setSlotActive}
      onweaponlock={game.current === "poe2" ? toggleWeaponSetLock : undefined}
      weaponLockDisabled={build.busy > 0}
      onitemhover={(event, id) => showTip(event, `i${id}`, () => engine.itemTooltip({ itemId: id }))}
      ongemhover={(event, group, gem) => showTip(event, `g${group}:${gem}`, () => engine.gemTooltip(group, gem))}
      onleave={hideTip} />
  {/if}
{/snippet}

{#snippet slotsCard()}
  {#if squireOpen}
    {#each squireSlots as s (s.slot)}{@render squireRow(s)}{/each}
  {:else}
    {#each wickermanOpen ? wickermanSlots : gearSlots as s (s.slot)}{@render slotRow(s)}{/each}
  {/if}
{/snippet}

{#snippet jewelsCard()}
  {#each socketSlots as s (s.slot)}{@render slotRow(s)}{/each}
{/snippet}

{#snippet listCard()}
  <div class="scroll scroll-hint" {@attach scrollHint} {@attach keepScroll("items:list")}>
    {#each items as it (it.id)}
      <div
        class={["item", { sel: shownItem === it.id }]}
        role="note"
        onpointerdown={(e) => !(e.target as Element).closest(".iops") && dragItem(e, it.id, it.equippedSlot)}
        onmouseenter={(e) => showTip(e, `i${it.id}`, () => engine.itemTooltip({ itemId: it.id }))}
        onmouseleave={hideTip}
      >
        <button class="iname" style:color={rarityColor[it.rarity ?? ""] ?? "var(--fg-1)"} onclick={() => selectItem(it.id)}>
          {gameLocale.itemName(it.name, it.rarity)}
        </button>
        <span class="itag dim">{it.equippedSlot ? slotLabel(it.equippedSlot) : squireHeld.has(it.id) ? m.squire_tag() : mercHeld.has(it.id) ? m.mercenary_title() : ""}</span>
        <span class="iops">
          {#if !it.equippedSlot && it.primarySlot}
            <button class="mini w" title={m.items_equip_in({ slot: it.primarySlot })} onclick={() => it.primarySlot && build.run(() => engine.equipItem(it.primarySlot!, it.id))}>{m.items_equip()}</button>
          {/if}
          <button class="mini w" onclick={() => openEdit(it.id)}>{m.common_edit()}</button>
          <button class="mini x" title={m.items_delete()} onclick={() => build.run(() => engine.deleteItem(it.id))}>✕</button>
        </span>
      </div>
    {/each}
    {#if items.length === 0}
      <div class="dim small pad">{m.items_none()}</div>
    {/if}
  </div>
{/snippet}

{#snippet databaseCard()}
  {#if preview}
    <div class="scroll detailpane scroll-hint" {@attach scrollHint} bind:this={detailPane} onscroll={scrollHold.follow}>
      <div class="detailcontent">
        <p class="dim small">{m.items_preview_note()}</p>
        <ItemTooltipBox tt={preview.tooltip} art={false} />
        <div class="modrow">
          <button class="btn sm" onclick={editPreview} disabled={itemTransitionBusy}>{m.items_preview_edit()}</button>
          <button class="btn sm primary" onclick={() => addPreview(false)} disabled={itemBusy || previewStale}>{m.items_preview_add()}</button>
        </div>
        {#if preview.slots.length}
          <div class="modrow">
            <select class="select" bind:value={previewSlot} aria-label={m.items_preview_slot()} disabled={itemTransitionBusy}>
              {#each preview.slots as s}<option value={s.slot}>{slotLabel(s.label)}</option>{/each}
            </select>
            <button class="btn sm" onclick={() => addPreview(true)} disabled={itemBusy || previewStale}>{m.items_preview_equip()}</button>
          </div>
        {:else}
          <p class="dim small">{m.items_preview_no_slot()}</p>
        {/if}
        <ItemCustomizationControls
          data={preview.customization}
          target={{ raw: preview.text, generation }}
          busy={itemBusy}
          sourceSlot={previewSlot || undefined}
          onchange={customizePreview}
          onpendingchange={setAffixPending}
        />
      </div>
    </div>
  {:else if selectedItem != null}
    <ItemDetailPane
      itemId={selectedItem}
      {generation}
      rev={build.rev}
      busy={build.busy > 0}
      bind:transitioning={detailTransition}
      onmissing={() => selectItem(null)}
    >
      {#if selectedEquippedSlot}
        <div class="craftsec">
          <div class="label">{m.items_modify()}</div>
          <div class="modrow">
            <button class="btn sm ghost" title={m.items_find_upgrades_title()} onclick={() => openTrader(selectedEquippedSlot!)}>{m.items_find_upgrades()}</button>
          </div>
        </div>
      {/if}
    </ItemDetailPane>
  {:else}
    <div class="dbbar">
      <span class="tabs2">
        <button class={["t2", { on: !sharedTab && dbShown === "unique" }]} onclick={() => { dbTab = "unique"; sharedTab = false; dbType = ""; }}>{m.items_db_uniques()}</button>
        <button class={["t2", { on: !sharedTab && dbShown === "rare" }]} onclick={() => { dbTab = "rare"; sharedTab = false; dbType = ""; }}>{m.items_db_rares()}</button>
        {#if wickermanSlots.length}
          <button class={["t2", { on: !sharedTab && dbShown === "viscera" }]} onclick={() => { dbTab = "viscera"; sharedTab = false; dbType = ""; }}>{m.items_db_viscera()}</button>
        {/if}
        <button class={["t2", { on: sharedTab }]} title={m.items_shared_title()} onclick={() => (sharedTab = true)}>{m.items_shared()}</button>
      </span>
      <div class="dbfind">
        <span class="hinted">
          <input class="input" placeholder={m.common_search()} bind:value={dbQuery} bind:this={dbSearchEl} />
          <SearchClear bind:value={dbQuery} />
        </span>
        {#if sharedTab}
          <button class="btn sm" onclick={() => openCraft(null, false)}>{m.items_craft()}</button>
        {:else}
          <div class="typesel">
            <SearchSelect value={dbType} options={[{ value: "", label: m.common_all_types() }, ...dbTypes.map((t) => ({ value: t.type, label: `${gameLocale.itemClass(t.type)} (${t.count})` }))]} label={m.common_all_types()} onchange={(v) => (dbType = v)} />
          </div>
        {/if}
      </div>
    </div>
    {#if dbSlot}
      <div class="slotbar">
        <span>{m.items_db_for_slot({ slot: slotLabel(dbSlotInfo?.label ?? dbSlot) })}</span>
        <button class="mini x" title={m.items_db_clear_slot()} aria-label={m.items_db_clear_slot()} onclick={() => (dbSlot = null)}>✕</button>
      </div>
    {/if}
    <div class="scroll scroll-hint" {@attach scrollHint} {@attach keepScroll("items:side")}>
      {#if sharedTab}
        {#each sharedRows as it (it.index)}
          <div
            class="item"
            role="note"
            onmouseenter={(e) => showTip(e, `h${it.raw}`, () => engine.itemTooltip({ raw: it.raw }))}
            onmouseleave={hideTip}
          >
            <button class="iname" style:color={rarityColor[it.rarity ?? ""] ?? "var(--fg-1)"} onclick={(e) => previewOnOpen(e, async () => it.raw)}>{gameLocale.itemName(it.name, it.rarity)}</button>
            <span class="itag dim">{gameLocale.base(it.baseName)}</span>
            <span class="iops">
              <button class="mini w" title={m.items_shared_equip_title()} onclick={() => equipShared(it.index)}>{m.items_equip()}</button>
              <button class="mini x" title={m.items_shared_remove_title()} onclick={() => removeShared(it)}>✕</button>
            </span>
          </div>
        {/each}
        {#if sharedRows.length === 0}
          <div class="dim small pad">{shared.length ? m.items_db_none() : m.items_shared_none()}</div>
        {/if}
      {:else}
      {#if dbLoading}
        <div class="dim small pad">{m.items_db_parsing()}</div>
      {/if}
      {#each dbRows as row (dbShown + row.name)}
        <div
          class="item"
          role="note"
          onmouseenter={(e) => showTip(e, `d${dbShown}:${row.name}:${build.rev}`, () => engine.itemTooltip({ db: dbShown, name: row.name }))}
          onmouseleave={hideTip}
        >
          <button class="iname" style:color={rarityColor[row.rarity ?? ""] ?? "var(--fg-1)"} onclick={(e) => previewOnOpen(e, async () => (await engine.itemDbRaw(dbShown, row.name)).raw)}>{gameLocale.itemName(row.name, row.rarity)}</button>
          <span class="itag dim">{row.baseName ? gameLocale.base(row.baseName) : gameLocale.itemClass(row.type)}</span>
          <span class="iops">
            <button class="mini w" title={m.items_db_equip_title()} onclick={() => equipFromDb(row.name)}>{m.items_equip()}</button>
          </span>
        </div>
      {/each}
      {#if !dbLoading && dbRows.length === 0}
        <div class="dim small pad">{m.items_db_none()}</div>
      {/if}
      {/if}
    </div>
  {/if}
{/snippet}

{#snippet previewActions()}
  <button class="btn sm ghost" onclick={discardPreview} disabled={itemTransitionBusy}>{m.items_preview_discard()}</button>
{/snippet}

{#snippet detailActions()}
  <ItemDetailActions
    saved={templateSaved === selectedItem}
    busy={itemBusy}
    onsave={() => selectedItem != null && addShared(selectedItem)}
    onbuy={() => (buySimilarFor = selectedItem)}
    move={{ icon: "arrow-square-out", title: m.items_pop_out_title(), onclick: popOut }}
    close={{ title: m.items_back_to_database(), disabled: itemTransitionBusy, onclick: () => selectItem(null) }}
  />
{/snippet}

{#snippet cardBody(id: ItemCard)}
  {#if id === "equipment"}{@render equipmentCard()}
  {:else if id === "slots"}{@render slotsCard()}
  {:else if id === "jewels"}{@render jewelsCard()}
  {:else if id === "list"}{@render listCard()}
  {:else if id === "copied"}<CopiedItems {showTip} {hideTip} {rarityColor} onopen={(text) => previewText(async () => text)} />
  {:else}{@render databaseCard()}{/if}
{/snippet}

{#snippet toolbar()}
  <SetPicker kind="items" sets={itemSets} />
  <span class="vr"></span>
  <div class="wset" role="group" aria-label={m.items_weapon_set()} title={m.items_weapon_set()}>
    {#each [1, 2, 3] as const as set (set)}
      {#if set < 3 || slotsResp?.weaponSetCount === 3}
        <button class={["btn sm", { on: (slotsResp?.weaponSet ?? 1) === set }]} disabled={build.busy > 0} onclick={() => (slotsResp?.weaponSet ?? 1) !== set && swapWeaponSet(set)}
          ><span class="set{set}">{"I".repeat(set)}</span></button
        >
      {/if}
    {/each}
  </div>
  <span class="vr"></span>
  <button class="btn sm" onclick={() => openCraft()}>{m.items_craft()}</button>
  <button class="btn sm" onclick={() => openEdit(null)} disabled={previewCommitting}>{m.items_new_from_text()}</button>
  <button class="btn sm" onclick={pasteItem} disabled={previewCommitting} title={osKeys(m.items_paste_hint())}>{m.items_paste()}</button>
  {@render collectItemsButton()}
  <button class="btn sm" title={m.items_trader_title()} onclick={() => openTrader(null)}><Icon name="storefront" size={13} />{m.items_trader()}</button>
  {#if statDiff !== null}
    <span class="vr"></span>
    <button class={["btn sm", { on: statDiff }]} aria-pressed={statDiff} title={osKeys(m.items_stat_diff_title())} onclick={() => setStatDiff(!statDiff)}>{m.items_stat_diff()}</button>
  {/if}
  {#if !placed && itemsLayout.changed}<button class="btn sm ghost reset" onclick={() => itemsLayout.reset()}>{m.ov_reset_layout()}</button>{/if}
{/snippet}

{#snippet placedCard(id: ItemSection)}
  {#if previewError && errorCard === id}<div class="alert err small" role="alert">{previewError}</div>{/if}
  {#if id === "controls"}
    <div class="toolbar flat">{@render toolbar()}</div>
  {:else if !cards[id]}
    <div class="flatcard"><p class="dim small pad">{m.layout_section_empty()}</p></div>
  {:else if id === "list" || id === "database"}
    <div class="flatcard">
      {#if id === "database" && (preview || selectedItem != null)}
        <div class="flathead">
          <span>{databaseTitle}</span>
          {#if preview}{@render previewActions()}{:else}{@render detailActions()}{/if}
        </div>
      {/if}
      {@render cardBody(id)}
    </div>
  {:else}
    <div class="flatcard scroll scroll-hint" {@attach scrollHint}>{@render cardBody(id)}</div>
  {/if}
{/snippet}

{#if !placed}
<div class="page">
  <div class="toolbar">{@render toolbar()}</div>

  {#if previewError}<div class="alert err small" role="alert">{previewError}</div>{/if}

  <CardColumns
    layout={itemsLayout}
    {cards}
    body={cardBody}
    actions={{ database: preview ? previewActions : selectedItem != null ? detailActions : undefined, copied: copiedItemsActions() }}
    ondragstart={() => {
      hideTip();
      socketView = null;
    }}
  />
</div>
{/if}

<DialogPortal>
  {#if craftOpen}
    <div class="modal">
      <div class="panel dialog craftdlg">
        <div class="label">{m.items_craft_title()}</div>
        {#if craftSlot}
          <div class="dim small">{m.items_db_for_slot({ slot: slotLabel(characterSlots.find((s) => s.slot === craftSlot)?.label ?? craftSlot) })}</div>
        {/if}
        <div class="crow">
          <span class="clabel">{m.items_rarity()}</span>
          <select class="select" bind:value={craftRarity}>
            <option value="NORMAL">{m.items_rarity_normal()}</option>
            <option value="MAGIC">{m.items_rarity_magic()}</option>
            {#if !craftNoRare}<option value="RARE">{m.items_rarity_rare()}</option>{/if}
            <option value="UNIQUE">{m.items_rarity_unique()}</option>
          </select>
        </div>
        {#if craftRarity === "RARE" || craftRarity === "UNIQUE"}
          <div class="crow"><span class="clabel">{m.items_name()}</span><input class="input" bind:value={craftTitle} /></div>
        {/if}
        <div class="crow">
          <span class="clabel">{m.items_type()}</span>
          <SearchSelect
            value={craftType}
            options={(craftData?.types ?? []).map((t) => ({ value: t, label: itemTypeLabel(t), search: t }))}
            label={m.items_type()}
            onchange={(t) => {
              craftType = t;
              craftBase = craftData?.bases[t]?.[0]?.id ?? "";
            }}
          />
        </div>
        <div class="crow">
          <span class="clabel">{m.items_base()}</span>
          <SearchSelect
            value={craftBase}
            options={(craftData?.bases[craftType] ?? []).map(baseOption)}
            label={m.items_base()}
            onchange={(b) => (craftBase = b)}
            onhover={(b, anchor) => (anchor && b ? craftTip(anchor, b) : hideTip())}
          />
        </div>
        <div class="crow">
          <span class="clabel"></span>
          <label class="chk small"><input type="checkbox" bind:checked={craftEquip} /> {m.items_equip_after()}</label>
        </div>
        <div class="actions">
          <button class="btn primary" onclick={doCraft} disabled={!craftBase || itemBusy}>{m.common_create()}</button>
          <button class="btn ghost" onclick={() => (craftOpen = false)}>{m.common_cancel()}</button>
        </div>
      </div>
    </div>
  {/if}

  {#if editOpen}
    <div class="modal">
      <div class="panel dialog">
        <div class="label">{editItemId != null ? m.items_edit_title() : m.items_new_title()}</div>
        <textarea class="textarea mono" rows="18" bind:value={editText} placeholder={m.items_edit_placeholder()}></textarea>
        {#if editError}<div class="err small">{editError}</div>{/if}
        <div class="actions">
          {#if editItemId != null}
            <button class="btn" onclick={() => saveEdit(true)} disabled={editBusy || itemBusy}>{m.items_save_as_copy()}</button>
          {/if}
          <button class="btn primary" onclick={() => saveEdit(editItemId == null)} disabled={!editText.trim() || editBusy || itemBusy}>
            {editItemId != null ? m.common_save() : m.items_preview_action()}
          </button>
          <button class="btn ghost" onclick={() => (editOpen = false)} disabled={editBusy}>{m.common_cancel()}</button>
        </div>
      </div>
    </div>
  {/if}

  {#if traderOpen}
    <TraderWindow focusSlot={traderFocus} onclose={() => (traderOpen = false)} />
  {/if}
</DialogPortal>

{#if slotMenu}
  <ContextMenu x={slotMenu.x} y={slotMenu.y} label={m.items_slot_menu()} items={slotMenuItems} onclose={() => (slotMenu = null)} />
{/if}

{#if buySimilarFor != null}
  <BuySimilarDialog target={{ itemId: buySimilarFor }} onclose={() => (buySimilarFor = null)} />
{/if}

{#if socketView}
  <SocketViewer nodeId={socketView.nodeId} anchor={socketView.anchor} />
{/if}

{#if tip}
  <PobTooltip lines={tip.tt.lines} header={tip.tt.header} runic={tip.tt.runic} uniqueGem={tip.tt.uniqueGem} itemArt={tip.tt.itemArt} x={tip.x} y={tip.y} />
{/if}

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    position: relative;
    gap: var(--gap);
    padding: var(--view-pad, var(--gap));
    background: var(--bg-0);
  }
  .toolbar {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 7px 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-1);
  }
  .toolbar.flat {
    flex: 1;
    align-content: flex-start;
    border: 0;
    border-radius: 0;
  }
  .flatcard {
    flex: 1 1 auto;
    min-height: 0;
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
  }
  .flathead {
    flex: none;
    display: flex;
    align-items: center;
    gap: 2px;
    min-height: 30px;
    padding: 0 5px 0 14px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-2);
    font-weight: 600;
  }
  .flathead > span {
    flex: 1;
  }
  .reset {
    margin-left: auto;
  }
  .alert {
    flex: none;
    padding: 7px 12px;
    border: 1px solid color-mix(in oklab, var(--bad) 45%, var(--line-1));
    border-radius: var(--r-2);
    background: var(--bg-1);
  }
  .select:disabled {
    opacity: var(--fade-off);
  }
  .vr {
    width: 1px;
    height: 16px;
    background: var(--line-1);
    margin: 0 4px;
  }
  .wset {
    display: inline-flex;
  }
  .wset .set1,
  .wset .set2,
  .wset .set3 {
    font-family: var(--font-ui);
    font-weight: 600;
  }
  .set1 {
    color: var(--bad);
  }
  .set2 {
    color: var(--ok);
  }
  .set3 {
    color: var(--ws3);
  }
  .subhead {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    padding: 10px 12px 4px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-2);
  }
  .modrow {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .wset .btn {
    border-radius: 0;
  }
  .wset .btn:first-child {
    border-radius: var(--r-1) 0 0 var(--r-1);
  }
  .wset .btn:last-child {
    border-radius: 0 var(--r-1) var(--r-1) 0;
    border-left: 0;
  }
  .scroll {
    flex: 1 1 auto;
    min-height: 0;
    overflow-y: auto;
  }
  .slot {
    display: grid;
    grid-template-columns: 104px 1fr auto;
    align-items: center;
    gap: 8px;
    padding: 3px 10px 3px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  .slot:last-child,
  .item:last-child {
    border-bottom: 0;
  }
  .pick {
    min-width: 0;
  }
  .pick :global(.trigger) {
    height: 24px;
  }
  .pick :global(.trigger:disabled) {
    opacity: var(--fade-off);
  }
  .pick.off :global(.trigger) {
    opacity: 0.5;
  }
  .sactions {
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 2px;
  }
  .wlock-row {
    width: 24px;
    height: 24px;
    padding: 0;
    justify-content: center;
    color: var(--fg-3);
  }
  .wlock-row.on {
    color: var(--fg-0);
  }
  .wlock-row:disabled {
    opacity: 0.45;
  }
  .find {
    width: 24px;
    height: 24px;
    padding: 0;
    justify-content: center;
    color: var(--fg-2);
  }
  .find:disabled {
    visibility: hidden;
  }
  .slot.jewel .sname {
    color: var(--fg-3);
  }
  .slot.drop-ok {
    box-shadow: inset 2px 0 0 color-mix(in oklab, var(--focus) 60%, transparent);
  }
  .slot.drop-over {
    background: color-mix(in oklab, var(--focus) 14%, transparent);
    box-shadow: inset 2px 0 0 var(--focus);
  }
  .sname {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .sname.act {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .sname.act input {
    flex-shrink: 0;
    margin: 0;
  }
  .item {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    align-items: center;
    position: relative;
    gap: 10px;
    height: 27px;
    padding: 0 10px 0 14px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .item:hover {
    background: var(--bg-2);
  }
  .item.sel {
    background: var(--bg-active);
  }
  .item.sel::before {
    content: "";
    position: absolute;
    left: 2px;
    top: 50%;
    transform: translateY(-50%);
    width: 2.5px;
    height: 14px;
    border-radius: 999px;
    background: var(--focus);
  }
  .iname {
    appearance: none;
    border: 0;
    background: none;
    padding: 0;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-arrow, default);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .itag {
    font-size: var(--fs-2xs);
    white-space: nowrap;
  }
  .iops {
    display: none;
    gap: 4px;
  }
  .item:is(:hover, :focus-within) .iops {
    display: inline-flex;
  }
  .item:is(:hover, :focus-within) .itag {
    display: none;
  }
  .mini {
    appearance: none;
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    color: var(--fg-2);
    font-size: var(--fs-2xs);
    height: 18px;
    padding: 0 6px;
    cursor: var(--cursor-pointer, pointer);
    border-radius: 3px;
  }
  .mini:hover {
    color: var(--fg-0);
  }
  .mini.x:hover {
    color: var(--bad);
  }
  .squirehead {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  .sqname {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-0);
  }
  .grow {
    flex: 1;
  }
  .sqnote {
    margin: 0;
    padding: 6px 14px;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .sqnote.warn {
    color: var(--warn);
  }
  .sqaction {
    padding: 2px 14px 8px;
  }
  .sqstats {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(180px, 1fr));
    gap: 0 20px;
    margin: 0;
    padding: 2px 14px 10px;
    font-size: var(--fs-xs);
  }
  .sqstats > div {
    display: flex;
    justify-content: space-between;
    gap: 8px;
    padding: 3px 0;
    border-bottom: 1px solid var(--line-0);
  }
  .sqstats dt {
    color: var(--fg-2);
  }
  .sqstats dd {
    margin: 0;
    color: var(--fg-0);
  }
  .tabs2 {
    display: inline-flex;
    flex-wrap: wrap;
    min-width: 0;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: hidden;
  }
  .t2 {
    appearance: none;
    border: 0;
    background: none;
    color: var(--fg-2);
    font-size: var(--fs-sm);
    font-weight: 600;
    white-space: nowrap;
    flex-shrink: 0;
    cursor: var(--cursor-pointer, pointer);
    padding: 2px 10px;
    transition: background-color 120ms ease, color 120ms ease;
  }
  .t2:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .t2.on {
    color: var(--fg-0);
    background: var(--bg-active);
  }
  .tabrow,
  .dbbar {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    padding: 8px 10px;
    border-bottom: 1px solid var(--line-0);
  }
  .tabrow .tabs2,
  .dbbar .tabs2 {
    flex: 1 1 auto;
  }
  .tabrow .t2,
  .dbbar .t2 {
    flex: 1 0 auto;
    min-height: 24px;
  }
  .dbfind {
    flex: 1 1 260px;
    display: flex;
    gap: 6px;
    min-width: 0;
  }
  .dbbar .hinted {
    position: relative;
    display: flex;
    flex: 1 1 120px;
    min-width: 90px;
  }
  .dbbar .input {
    width: 100%;
  }
  .typesel {
    flex: 0 1 170px;
    min-width: 0;
    font-size: var(--fs-xs);
  }
  @container (width < 300px) {
    .slot {
      grid-template-columns: 62px minmax(0, 1fr) auto;
      gap: 6px;
    }
    .dbbar .hinted > :global(:not(.input)) {
      display: none;
    }
  }
  .slotbar {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 4px 6px 4px 12px;
    border-bottom: 1px solid var(--line-0);
    background: color-mix(in oklab, var(--focus) 8%, transparent);
    color: var(--focus);
    font-size: var(--fs-xs);
  }
  .modal {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--backdrop);
    z-index: 5;
  }
  .dialog {
    width: 560px;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .dialog .textarea {
    width: 100%;
  }
  .actions {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
  }
  .err {
    color: var(--bad);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .pad {
    padding: 10px 12px;
  }
  .detailpane {
    padding: 0;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .detailcontent {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 10px 12px;
    box-sizing: border-box;
    flex-shrink: 0;
  }
  .craftsec {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .craftdlg {
    width: 460px;
  }
  .crow {
    display: grid;
    grid-template-columns: 64px 1fr;
    align-items: center;
    gap: 10px;
  }
  .clabel {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    text-align: right;
  }
  .chk {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--fg-2);
  }
</style>
