<script lang="ts">
  import SearchSelect from "$lib/components/SearchSelect.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { buildScope, keepScroll, recall, remember } from "$lib/view-memory";
  import { onDestroy, untrack } from "svelte";
  import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { engine, gemDpsParallel, type GemInfo, type GemSearchRow, type GrantSource, type SkillEntry, type SkillsOptions, type SocketGroup, type SkillChoiceDamage, type Tooltip, type TooltipLine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { moduleScope } from "$lib/state/module-scope.svelte";
  import DialogPortal from "$lib/components/DialogPortal.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { game } from "$lib/state/game.svelte";
  import PobText from "$lib/components/PobText.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import type { MenuItem } from "$lib/components/MoreMenu.svelte";
  import SetPicker from "$lib/components/SetPicker.svelte";
  import { setName } from "$lib/set-names";
  import { skillChoiceText } from "$lib/skill-choices";
  import GemOrder from "$lib/components/GemOrder.svelte";
  import { moved } from "$lib/gem-order";
  import MinionLibrary from "$lib/components/MinionLibrary.svelte";
  import { parsePobText, stripPobText } from "$lib/pobtext";
  import { slotLabel } from "$lib/pob-labels";
  import { gemArtNames, groupArtNames, skillArtUrls } from "$lib/item-art";
  import { isTextField, modKey, osKeys, shortcutKey } from "$lib/keys";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { gemErrorText, grantedText } from "$lib/engine-text";

  const groups = $derived(build.skills?.socketGroups ?? []);
  const skillSets = $derived(build.skills?.skillSets ?? []);
  const socketSlots = $derived(build.skills?.socketSlots ?? null);
  const memoryScope = buildScope();
  let selectedIdx = $state(recall<number>("skills:selected", memoryScope) ?? 1);
  onDestroy(() => remember("skills:selected", memoryScope, selectedIdx));
  const sel = $derived<SocketGroup | undefined>(groups.find((g) => g.index === selectedIdx) ?? groups[0]);
  $effect(() => {
    const j = ui.jump;
    if (j?.view !== "skills") return;
    untrack(() => {
      ui.jump = null;
      selectedIdx = j.group;
    });
  });
  const selSkill = $derived<SkillEntry | undefined>(sel?.skills.find((s) => s.index === (sel?.mainActiveSkill ?? 1)) ?? sel?.skills[0]);
  let libraryKind = $state<"spectre" | "beast" | null>(null);

  let orderOn = $state(false);
  let labelDraft = $state("");

  let pickerQuery = $state("");
  let pickerRows = $state.raw<GemSearchRow[]>([]);
  let pickerLimit = $state(120);
  let pickerBase = $state<number | null>(null);
  let pickerOpen = $state(false);
  let pickerDps = $state(false);
  let pickerUncut = $state(false);
  let pickerScoring = $state(false);
  let pickerBusy = false;
  let pickerRetry = $state(0);
  let pickerStamp = 0;
  let pickerTimer = 0;
  let dpsFilledKey = "";

  // per-build gem defaults (persisted by PoB in the build file)
  let options = $state<SkillsOptions | null>(null);

  // PoB's own labels for the two gem-option dropdowns.
  const SORT_LABELS = $derived<Record<string, string>>({
    FullDPS: m.skills_sort_fulldps(),
    CombinedDPS: m.skills_sort_combined(),
    TotalDPS: m.skills_sort_hit(),
    AverageDamage: m.skills_sort_average(),
    TotalDot: m.skills_sort_dot(),
    BleedDPS: m.skills_sort_bleed(),
    IgniteDPS: m.skills_sort_ignite(),
    TotalPoisonDPS: m.skills_sort_poison(),
    TotalEHP: m.skills_sort_ehp(),
  });
  const SUPPORT_LABELS = $derived<Record<string, string>>({ ALL: m.skills_support_all(), LINEAGE: m.skills_support_lineage(), NORMAL: m.skills_support_normal(), EXCEPTIONAL: m.skills_support_exceptional() });
  $effect(() => {
    build.rev;
    let live = true;
    engine
      .getSkillsOptions()
      .then((o) => {
        if (live) options = o;
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });
  function setOptions(patch: Partial<SkillsOptions>) {
    engine
      .setSkillsOptions(patch)
      .then((o) => (options = o))
      .catch(() => {});
  }

  const sortField = $derived(options?.sortGemsByDPSField ?? "FullDPS");
  let worth = $state(new Map<number, number>());
  let worthBase = $state<number | null>(null);
  $effect(() => {
    const g = sel?.index;
    sortField;
    build.rev;
    if (g == null) return;
    let live = true;
    engine
      .gemToggleDps(g)
      .then((r) => {
        if (!live) return;
        worth = new Map(r.gems.map((x) => [x.index, x.worth]));
        worthBase = r.base;
      })
      .catch(() => {
        if (live) worth = new Map();
      });
    return () => (live = false);
  });

  const choiceKey = $derived(sel && (selSkill?.statSets?.length || selSkill?.parts?.length) ? `${sel.index}:${selSkill.name}` : null);
  let measured = $state.raw<{ key: string; statSets: SkillChoiceDamage[]; parts: SkillChoiceDamage[] } | null>(null);
  $effect(() => {
    const key = choiceKey;
    const g = sel?.index;
    build.rev;
    if (key == null || g == null) return;
    let live = true;
    engine
      .skillChoiceDamage(g)
      .then((r) => live && (measured = { key, statSets: r.statSets, parts: r.parts }))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  let imbuedRows = $state<GemSearchRow[]>([]);
  $effect(() => {
    const g = sel?.index;
    const editable = sel?.imbued?.editable ?? false;
    build.rev;
    if (g == null || !editable) {
      imbuedRows = [];
      return;
    }
    let live = true;
    engine
      .gemSearch({ groupIndex: g, imbued: true, limit: 1000 })
      .then((r) => {
        if (live) imbuedRows = r.gems.filter((x) => x.valid).sort((a, b) => a.name.localeCompare(b.name));
      })
      .catch(() => {
        if (live) imbuedRows = [];
      });
    return () => (live = false);
  });

  type TipAnchor = { left: number; right: number; top: number; bottom: number };
  let tip = $state<{ tt: Tooltip; x: number; y: number; width?: number; anchor?: TipAnchor } | null>(null);
  let tipTimer = 0;
  let tipSeq = 0;
  const tipCache = new Map<string, Tooltip>();

  $effect(() => {
    return () => {
      clearTimeout(tipTimer);
      clearTimeout(pickerTimer);
      tipSeq++;
    };
  });

  $effect(() => {
    if (sel) labelDraft = sel.label ?? "";
  });

  $effect(() => {
    const q = pickerQuery;
    const g = sel?.index;
    const open = pickerOpen;
    const dps = pickerDps;
    const uncut = pickerUncut && game.isPoe2;
    const validOnly = ui.gemValidOnly;
    const loc = gameLocale.active;
    const rev = build.rev;
    pickerRetry;
    options?.showSupportGemTypes;
    options?.showLegacyGems;
    options?.sortGemsByDPSField;
    untrack(() => {
      if (!open || g == null) return;
      clearTimeout(pickerTimer);
      const delay = q.length > 0 ? 120 : 0;
      pickerTimer = window.setTimeout(() => {
        const stamp = ++pickerStamp;
        if (pickerBusy) return;
        pickerBusy = true;
        pickerScoring = dps;
        pickerLimit = 120;
        const term = q.split(":")[0];
        const localFilter = !!loc && term.trim().length > 0;
        const dpsKey = `${g}:${rev}:${options?.sortGemsByDPSField ?? ""}`;
        const fill = dps && dpsFilledKey !== dpsKey ? gemDpsParallel(g).then(() => (dpsFilledKey = dpsKey)).catch(() => undefined) : Promise.resolve();
        fill
          .then(() => engine.gemSearch({ groupIndex: g, query: localFilter ? q.slice(term.length) : q, validOnly, limit: 2000, sortByDps: dps, sortByUncut: uncut }))
          .then((r) => {
            if (stamp !== pickerStamp) return;
            pickerBase = r.baseDps;
            if (!localFilter) {
              pickerRows = r.gems;
              return;
            }
            pickerRows = r.gems.filter(
              (row) =>
                gameLocale.matches(row.name, loc.gem(row.name), term) ||
                gameLocale.matches(row.tags, loc.gemTagList(row.tags), term),
            );
          })
          .catch(() => {})
          .finally(() => {
            pickerBusy = false;
            pickerScoring = false;
            if (stamp !== pickerStamp) pickerRetry++;
          });
      }, delay);
    });
  });

  function fmtDps(d: number | undefined): string {
    if (d == null) return "";
    const sign = d >= 0 ? "+" : "";
    if (Math.abs(d) >= 1e9) return `${sign}${(d / 1e9).toFixed(1)}B`;
    if (Math.abs(d) >= 1e6) return `${sign}${(d / 1e6).toFixed(1)}M`;
    if (Math.abs(d) >= 100000) return `${sign}${(d / 1000).toFixed(0)}k`;
    if (Math.abs(d) >= 1000) return `${sign}${(d / 1000).toFixed(1)}k`;
    return `${sign}${d.toFixed(Math.abs(d) < 10 ? 1 : 0)}`;
  }
  function fmtPct(d: number | undefined, base: number | null): string {
    if (d == null || !base || base <= 0 || d === 0) return "";
    const pct = (d / base) * 100;
    return `${pct > 0 ? "+" : ""}${pct.toFixed(Math.abs(pct) < 10 ? 1 : 0)}%`;
  }
  function setRanking(field: string) {
    pickerUncut = field === "uncut";
    pickerDps = field !== "" && !pickerUncut;
    if (pickerDps && field !== sortField) setOptions({ sortGemsByDPSField: field });
  }

  async function copyGroup() {
    if (!sel) return;
    const r = await build.run(() => engine.copySocketGroup(sel.index), { sync: false });
    if (r?.text) await writeText(r.text).catch(() => {});
  }
  async function pasteGroup() {
    const text = (await readText().catch(() => "")) ?? "";
    if (!text.trim()) return;
    const r = await build.run(() => engine.pasteSocketGroup(text));
    if (r) selectedIdx = r.socketGroups.length;
  }

  $effect(() => {
    build.rev;
    tipCache.clear();
    tip = null;
  });

  function patchGroup(index: number, patch: Record<string, unknown>) {
    build.run(() => engine.setSocketGroup(index, patch));
  }
  function toggleWeaponSet(g: SocketGroup, set: number) {
    const weaponSets = g.weaponSets!.sets.filter((s) => (s.set === set ? !s.on : s.on)).map((s) => s.set);
    if (weaponSets.length) patchGroup(g.index, { weaponSets });
  }
  function weaponSetBlock(g: SocketGroup, set: number) {
    const { sets, lock } = g.weaponSets!;
    if (lock) return lock === "item" ? m.skills_set_locked() : m.skills_set_spirit();
    return sets.find((s) => s.set === set)!.usable ? null : m.skills_set_unusable({ set: "I".repeat(set) });
  }
  function patchGem(g: number, i: number, patch: Record<string, unknown>) {
    build.run(() => engine.setGem(g, i, patch));
  }
  function patchSkill(patch: Parameters<typeof engine.setMainSkillOptions>[1]) {
    if (sel) build.run(() => engine.setMainSkillOptions(sel.index, patch));
  }

  async function addGroup() {
    const r = await build.run(() => engine.addSocketGroup());
    if (r) selectedIdx = r.groupIndex;
  }
  async function removeGroup(index = sel?.index) {
    if (index == null) return;
    const current = sel?.index;
    if (!(await build.run(() => engine.removeSocketGroup(index)))) return;
    if (current === index) selectedIdx = 1;
    else if (current != null && current > index) selectedIdx = current - 1;
  }

  let menu = $state<{ x: number; y: number; items: MenuItem[] } | null>(null);
  const onContextMenu = (handler: (e: MouseEvent) => void) => (node: HTMLElement) => {
    node.addEventListener("contextmenu", handler);
    return () => node.removeEventListener("contextmenu", handler);
  };
  function openMenu(e: MouseEvent, items: MenuItem[]) {
    e.preventDefault();
    hideTip();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const fromKeyboard = e.clientX === 0 && e.clientY === 0;
    menu = { x: fromKeyboard ? r.left + 8 : e.clientX, y: fromKeyboard ? r.bottom : e.clientY, items };
  }
  function groupMenu(e: MouseEvent, g: SocketGroup) {
    openMenu(e, [
      { label: m.skills_set_main(), disabled: g.isMainSkill, onclick: () => build.setMainSkill(g.index) },
      {
        label: m.skills_delete_group(),
        danger: true,
        disabled: !!g.source,
        title: g.source ? m.skills_delete_group_blocked() : undefined,
        onclick: () => void removeGroup(g.index),
      },
    ]);
  }
  function gemMenu(e: MouseEvent, groupIndex: number, gemIndex: number) {
    openMenu(e, [{ label: m.skills_remove_gem(), danger: true, onclick: () => build.run(() => engine.removeGem(groupIndex, gemIndex)) }]);
  }

  let listEl = $state<HTMLElement | null>(null);
  const scope = moduleScope();

  function onKey(e: KeyboardEvent) {
    if (!scope.owns()) return;
    if (e.defaultPrevented || ui.paletteOpen || e.altKey || e.shiftKey) return;
    if (e.key === "Delete" && !e.ctrlKey && sel && !sel.source && listEl?.contains(document.activeElement)) {
      e.preventDefault();
      void removeGroup();
    } else if (modKey(e) && shortcutKey(e).toLowerCase() === "n" && !isTextField(e.target)) {
      e.preventDefault();
      void addGroup();
    }
  }
  function moveGroup(from: number, dir: number) {
    const to = from + dir;
    if (to < 1 || to > groups.length) return;
    build.run(() => engine.moveSocketGroup(from, to)).then(() => (selectedIdx = to));
  }

  const DRAG_START = 5;
  const STACK_BELOW = 860;
  let pageW = $state(0);
  let drag = $state<{ from: number; to: number; startY: number; mids: number[]; moving: boolean } | null>(null);
  let dropped = false;
  const shownGroups = $derived(drag?.moving ? moved(groups, drag.from, drag.to) : groups);

  function onRowDown(e: PointerEvent, index: number) {
    dropped = false;
    if (e.button !== 0 || e.pointerType === "touch" || groups.length < 2 || build.busy > 0 || drag) return;
    if ((e.target as HTMLElement).closest(".ops, .mainmark")) return;
    const from = groups.findIndex((g) => g.index === index);
    const mids = [...listEl!.querySelectorAll(".grow-row")].map((row) => {
      const box = row.getBoundingClientRect();
      return box.top + box.height / 2 + listEl!.scrollTop;
    });
    drag = { from, to: from, startY: e.clientY, mids, moving: false };
  }
  function onRowMove(e: PointerEvent) {
    if (!drag || !listEl) return;
    if (!drag.moving) {
      if (Math.abs(e.clientY - drag.startY) < DRAG_START) return;
      drag.moving = true;
      hideTip();
    }
    const box = listEl.getBoundingClientRect();
    if (e.clientY < box.top + 24) listEl.scrollTop -= 12;
    else if (e.clientY > box.bottom - 24) listEl.scrollTop += 12;
    const y = e.clientY + listEl.scrollTop;
    drag.to = drag.mids.filter((mid, i) => i !== drag!.from && mid < y).length;
  }
  async function onRowUp() {
    if (!drag) return;
    const { from, to, moving } = drag;
    dropped = moving;
    if (moving && from !== to) {
      const order = moved(groups, from, to);
      const picked = order.findIndex((g) => g.index === sel?.index) + 1;
      if (await build.run(() => engine.moveSocketGroup(from + 1, to + 1))) selectedIdx = picked;
    }
    drag = null;
  }
  function onRowClick(e: MouseEvent) {
    if (!dropped) return;
    dropped = false;
    e.stopPropagation();
  }
  function onDragKey(e: KeyboardEvent) {
    if (e.key !== "Escape" || !drag?.moving) return;
    e.preventDefault();
    drag = null;
    dropped = true;
  }
  function addGem(row: GemSearchRow) {
    if (!sel) return;
    pickerQuery = "";
    build.run(() => engine.addGem(sel.index, row.gemId, Math.min(row.maxLevel, 20)));
  }

  function showTip(e: MouseEvent, key: string, load: () => Promise<Tooltip>, anchor?: TipAnchor) {
    clearTimeout(tipTimer);
    const seq = ++tipSeq;
    const x = Math.min(e.clientX + 16, window.innerWidth - 560);
    const y = Math.min(e.clientY + 12, window.innerHeight - 420);
    tipTimer = window.setTimeout(async () => {
      const cached = tipCache.get(key);
      if (cached) {
        if (seq === tipSeq) tip = { tt: cached, x, y, anchor };
        return;
      }
      try {
        const r = await load();
        tipCache.set(key, r);
        if (seq === tipSeq) tip = { tt: r, x, y, anchor };
      } catch {
        if (seq === tipSeq) tip = null;
      }
    }, 120);
  }
  async function pickTip(row: GemSearchRow): Promise<Tooltip> {
    const tt = await engine.gemTooltipById(row.gemId, sel?.index);
    if (row.valid) return tt;
    const line = { text: `^xDD0022${m.skills_cannot_support()}`, size: 16, center: false, sep: false, font: null };
    return { ...tt, lines: [...tt.lines, { ...line, text: "", sep: true }, line] };
  }
  // Beside the whole list at the row's height, so the tooltip never covers the rows below the pointer.
  function besideList(e: MouseEvent): TipAnchor | undefined {
    const row = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const list = (e.currentTarget as HTMLElement).closest(".picker")?.getBoundingClientRect();
    return list && { left: list.left, right: list.right, top: row.top, bottom: row.bottom };
  }
  function hideTip() {
    clearTimeout(tipTimer);
    tipSeq++;
    tip = null;
  }

  type CorruptKey = "none" | "plus" | "yes" | "minus";
  const CORRUPT: Record<CorruptKey, { corrupted: boolean; corruptLevel: number }> = {
    none: { corrupted: false, corruptLevel: 0 },
    plus: { corrupted: true, corruptLevel: 1 },
    yes: { corrupted: true, corruptLevel: 0 },
    minus: { corrupted: true, corruptLevel: -1 },
  };
  const corruptOptions = $derived<{ key: CorruptKey; label: string }[]>([
    { key: "none", label: m.skills_corrupt_none() },
    { key: "plus", label: m.skills_corrupt_plus() },
    { key: "yes", label: m.skills_corrupt_yes() },
    { key: "minus", label: m.skills_corrupt_minus() },
  ]);
  const corruptKey = (gem: GemInfo): CorruptKey =>
    gem.corruptLevel === 1 ? "plus" : gem.corruptLevel === -1 ? "minus" : gem.corrupted ? "yes" : "none";
  const corruptTag = (gem: GemInfo) =>
    gem.corrupted ? ` ^xDD0022C${gem.corruptLevel ? `${gem.corruptLevel > 0 ? "+" : ""}${gem.corruptLevel}` : ""}` : "";

  const ATTR_NAMES = { Str: m.engine_attr_strength, Dex: m.engine_attr_dexterity, Int: m.engine_attr_intelligence };
  const levelCapTitle = (gem: GemInfo, cap: NonNullable<GemInfo["levelCap"]>, source: string) =>
    [
      m.skills_gem_level_capped({ source, grants: cap.grants, level: gem.level ?? 1 }),
      ...cap.needs.map((n) =>
        n.stat === "level" ? m.skills_gem_need_level({ need: n.need, have: n.have }) : m.skills_gem_need_attr({ need: n.need, attr: ATTR_NAMES[n.stat](), have: n.have }),
      ),
    ].join("\n");

  const gemColour = (gem: GemInfo) => parsePobText(`${gem.color ?? "^7"}.`)[0]?.color ?? "var(--fg-2)";
  const groupSlot = (g: SocketGroup) => (g.slot && !g.grantedBy ? slotLabel(g.slot) : null);

  let art = $state<Record<string, string>>({});
  const artOf = (names: string[]) => names.map((n) => art[n]).find(Boolean);
  const groupArtNamesOf = (g: SocketGroup) => groupArtNames(g, stripPobText(g.displayLabel ?? g.label ?? "").replace(/\s*\(.*\)\s*$/, ""));
  const groupArt = (g: SocketGroup) => artOf(groupArtNamesOf(g));
  const gemArt = (gem: GemInfo) => artOf(gemArtNames(game.current, gem));
  $effect(() => {
    const current = game.current;
    const names = groups.flatMap((g) => [...groupArtNamesOf(g), ...g.gems.flatMap((x) => gemArtNames(current, x))]);
    let live = true;
    skillArtUrls(current, [...new Set(names)])
      .then((urls) => live && (art = urls))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  function showGroupTip(e: MouseEvent, g: SocketGroup) {
    clearTimeout(tipTimer);
    const seq = ++tipSeq;
    const x = e.clientX + 16;
    const y = e.clientY + 12;
    tipTimer = window.setTimeout(() => {
      if (seq !== tipSeq) return;
      const line = (text: string, size = 16): TooltipLine => ({ text, size, center: false, sep: false, font: null });
      const lines: TooltipLine[] = [];
      const slot = groupSlot(g);
      if (slot) lines.push(line(`^8${slot}`, 14), { ...line(""), sep: true });
      if (g.enabled && !g.slotEnabled) lines.push(line(`^8${m.skills_inactive_set()}`, 14), { ...line(""), sep: true });
      for (const gem of g.gems) {
        const off = gem.enabled ? "" : ` ^9${m.common_off()}`;
        lines.push(line(`${gem.color ?? "^7"}${gameLocale.gem(gem.name ?? gem.nameSpec ?? "?")} ^7${gem.level ?? 1}/${gem.quality ?? 0}${corruptTag(gem)}${off}`));
      }
      if (g.gems.length) tip = { tt: { lines, header: null, runic: false, uniqueGem: false }, x, y, width: 320 };
    }, 120);
  }

  const RARITY_COLOUR: Record<string, string> = { UNIQUE: "var(--c-unique)", RELIC: "var(--c-gem)", RARE: "var(--c-rare)", MAGIC: "var(--c-magic)" };
  const sourceKindLabel = (kind: GrantSource["kind"]) =>
    kind === "item" ? m.skills_source_item() : kind === "node" ? m.skills_source_node() : kind === "skill" ? m.skills_source_skill() : "";

  // Item- and node-granted groups, default attacks, and gems the game hands out
  // (Raise Shield): each gets a mark and a sentence. Mechanic groups get a tag instead.
  type Mark = { glyph: string; text: string; kind: "item" | "node" | "gem" };
  function markOf(g: SocketGroup): Mark | null {
    const by = g.grantedBy;
    if (by?.kind === "mechanic") return null;
    if (by?.kind === "attack") return { glyph: "⚔", text: by.item ? m.skills_mark_attack({ weapon: gameLocale.itemName(by.item) }) : m.skills_mark_attack_unarmed(), kind: "item" };
    if (by?.kind === "node") return { glyph: "✦", text: m.skills_mark_node({ node: by.node ? gameLocale.passive(by.node) : m.skills_mark_node_fallback() }), kind: "node" };
    if (by?.kind === "item") {
      const where = by.item ? `${gameLocale.itemName(by.item)}${by.slot ? ` (${slotLabel(by.slot)})` : ""}` : m.skills_mark_item_fallback();
      const duplicate = g.duplicateOf ? m.skills_mark_item_duplicate({ source: g.duplicateOf }) : "";
      return { glyph: "⚔", text: m.skills_mark_item({ where, duplicate }), kind: "item" };
    }
    const gem = g.gems.find((x) => !x.support && x.granted);
    if (gem) return { glyph: "⚔", text: m.skills_mark_gem({ name: gem.name ? gameLocale.gem(gem.name) : m.skills_mark_gem_fallback(), granted: grantedText(gem.granted ?? "") }), kind: "gem" };
    return null;
  }
</script>

<svelte:window onkeydown={onKey} onkeydowncapture={onDragKey} onpointermove={onRowMove} onpointerup={onRowUp} onpointercancel={() => (drag = null)} />

<div class={["page", { stacked: pageW > 0 && pageW < STACK_BELOW }]} bind:clientWidth={pageW}>
  <div class="toolbar">
    <SetPicker kind="skills" sets={skillSets} />
    <span class="vr"></span>
    <button class="btn sm" onclick={addGroup} title={osKeys(m.skills_new_group_title())}>{m.skills_new_group()}</button>
    <button class="btn sm ghost" disabled={!sel} onclick={copyGroup} title={m.skills_copy_group_title()}>{m.skills_copy_group()}</button>
    <button class="btn sm ghost" onclick={pasteGroup} title={m.skills_paste_group_title()}>{m.skills_paste_group()}</button>
    <button class={["btn sm", { on: orderOn }]} aria-pressed={orderOn} onclick={() => (orderOn = !orderOn)} title={m.skills_order_title()}>{m.skills_order()}</button>
    <span class="vr"></span>
    <label class="fld-inline" title={m.skills_default_level_title()}>
      <span class="label">{m.skills_default_level()}</span>
      <select class="select opt" value={options?.defaultGemLevel ?? "normalMaximum"} onchange={(e) => setOptions({ defaultGemLevel: (e.target as HTMLSelectElement).value })}>
        <option value="normalMaximum">{m.skills_level_max()}</option>
        <option value="corruptedMaximum">{m.skills_level_corrupted()}</option>
        <option value="characterLevel">{m.skills_level_character()}</option>
      </select>
    </label>
    <label class="fld-inline" title={m.skills_quality_title()}>
      <span class="label">{m.skills_quality()}</span>
      <input class="input opt num" type="number" min="0" max="23" value={options?.defaultGemQuality ?? 0} onchange={(e) => setOptions({ defaultGemQuality: Number((e.target as HTMLInputElement).value) })} />
    </label>
    <span class="vr"></span>
    <label class="chk small" title={m.skills_sort_by_title()}>
      <input type="checkbox" checked={options?.sortGemsByDPS ?? true} onchange={(e) => setOptions({ sortGemsByDPS: (e.target as HTMLInputElement).checked })} />
      {m.skills_sort_by()}
    </label>
    <SearchSelect
      small
      width="120px"
      title={m.skills_sort_field_title()}
      label={m.skills_sort_field_title()}
      disabled={!(options?.sortGemsByDPS ?? true)}
      value={options?.sortGemsByDPSField ?? "FullDPS"}
      options={(options?.sortFields ?? []).map((f) => ({ value: f, label: SORT_LABELS[f] ?? f }))}
      onchange={(v) => setOptions({ sortGemsByDPSField: v })}
    />
    <label class="fld-inline" title={m.skills_supports_title()}>
      <span class="label">{m.skills_supports()}</span>
      <select class="select opt" value={options?.showSupportGemTypes ?? "ALL"} onchange={(e) => setOptions({ showSupportGemTypes: (e.target as HTMLSelectElement).value })}>
        {#each options?.supportTypes ?? [] as t}
          <option value={t}>{SUPPORT_LABELS[t] ?? t}</option>
        {/each}
      </select>
    </label>
    <label class="chk small" title={m.skills_legacy_title()}>
      <input type="checkbox" checked={options?.showLegacyGems ?? false} onchange={(e) => setOptions({ showLegacyGems: (e.target as HTMLInputElement).checked })} />
      {m.skills_legacy()}
    </label>
  </div>

  <div class="cols">
    <section class="col list scroll-hint" {@attach scrollHint} {@attach keepScroll("skills:list")} bind:this={listEl}>
      {#each shownGroups as g (g.index)}
        {const gmark = $derived(markOf(g))}
        {const gslot = $derived(g.mercenary ? m.mercenary_title() : groupSlot(g))}
        {const icon = $derived(groupArt(g))}
        {const first = $derived(g.gems.find((x) => !x.support))}
        <div class={["grow-row", { sel: sel?.index === g.index, off: !g.enabled || !g.slotEnabled, dup: !!g.duplicateOf, held: drag?.moving && groups[drag.from]?.index === g.index }]} role="presentation" onpointerdown={(e) => onRowDown(e, g.index)} onclickcapture={onRowClick} {@attach onContextMenu((e) => groupMenu(e, g))}>
          <button class="gname" onclick={() => { selectedIdx = g.index; orderOn = false; }} onmouseenter={(e) => !drag?.moving && showGroupTip(e, g)} onmouseleave={hideTip}>
            <span class={["gicon", { main: g.isMainSkill }]}>
              {#if icon}
                <img src={icon} alt="" />
              {:else if first}
                <span class="gicon-dot" style:background={gemColour(first)}></span>
              {/if}
            </span>
            <span class="glabel">
              <PobText text={g.displayLabel ? gameLocale.gem(g.displayLabel) : (g.label ? gameLocale.gem(g.label) : m.skills_group_fallback({ index: g.index }))} />
              {#if gmark}
                <span class="granted mark-{gmark.kind}" title={gmark.text}>{gmark.glyph}</span>
              {/if}
              {#if g.duplicateOf}
                <span class="dim small">{m.skills_item_copy_of({ source: g.duplicateOf })}</span>
              {/if}
            </span>
          </button>
          {#if g.isMainSkill}
            <span class="mainmark" role="img" title={m.sidebar_main_skill()} aria-label={m.sidebar_main_skill()}><Icon name="star-fill" /></span>
          {:else}
            <button class="mainmark set" title={m.skills_set_main()} aria-label={m.skills_set_main()} onclick={() => build.setMainSkill(g.index)}><Icon name="star" /></button>
          {/if}
          <span class="gmeta">
            {#if g.grantedBy?.kind === "mechanic"}
              <span class="gslot">{m.skills_tag_mechanic()}</span>
            {:else}
              {#if gslot}<span class="gslot">{gslot}</span>{/if}
              {#if g.weaponSets?.sets.some((s) => !s.on)}
                {const on = $derived(g.weaponSets.sets.filter((s) => s.on).map((s) => s.set))}
                <span class="gsets" title={m.tree_in_weapon_set({ set: on.map((s) => "I".repeat(s)).join(", ") })}>
                  {#each on as set (set)}<span class="set{set}">{"I".repeat(set)}</span>{/each}
                </span>
              {/if}
              {#if g.gems.length}
                <span class="gdots" aria-hidden="true">
                  {#each g.gems as gem (gem.index)}
                    <span class={["gdot", { sup: gem.support, off: !gem.enabled }]} style:background={gemColour(gem)}></span>
                  {/each}
                </span>
              {/if}
            {/if}
          </span>
          <span class="ops">
            <button class="mini" title={m.common_move_up()} disabled={g.index <= 1} onclick={() => moveGroup(g.index, -1)}>▲</button>
            <button class="mini" title={m.common_move_down()} disabled={g.index >= groups.length} onclick={() => moveGroup(g.index, 1)}>▼</button>
          </span>
        </div>
      {/each}
      {#if groups.length === 0}
        <div class="dim pad">{m.skills_no_groups()}</div>
      {/if}
      <button class="addgroup" onclick={addGroup} title={osKeys(m.skills_new_group_title())}>
        <Icon name="plus" size={12} />
        {m.skills_new_group()}
      </button>
    </section>

    <section class="col detail scroll-hint" {@attach scrollHint} {@attach keepScroll("skills:detail")}>
      {#if orderOn}
        <GemOrder {groups} art={gemArt} />
      {:else if sel}
        <div class="dhead">
          <input
            class="input dlabel"
            placeholder={m.skills_group_label()}
            bind:value={labelDraft}
            onblur={() => labelDraft !== (sel.label ?? "") && patchGroup(sel.index, { label: labelDraft })}
            onkeydown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
          {#if sel.slot && !sel.grantedBy && !socketSlots}<span class="dim small">{m.skills_socketed_in({ slot: sel.slot })}</span>{/if}
          {#if markOf(sel)}{const sm = $derived(markOf(sel)!)}<span class="dim small">{sm.glyph} {sm.text}</span>{/if}
          <div class="dctl">
            {#if sel.weaponSets}
              <div class="fld-inline" role="group" aria-label={m.items_weapon_set()}>
                <span class="label">{m.items_weapon_set()}</span>
                <span class="wset">
                  {#each sel.weaponSets.sets as s (s.set)}
                    {const block = $derived(weaponSetBlock(sel, s.set))}
                    <button class={["btn sm", { on: s.on }]} aria-pressed={s.on} aria-label={m.tree_in_weapon_set({ set: "I".repeat(s.set) })} title={block ?? (s.on && sel.weaponSets.sets.filter((x) => x.on).length === 1 ? m.skills_set_last() : null)} disabled={!!block || build.busy > 0} onclick={() => toggleWeaponSet(sel, s.set)}
                      ><span class="set{s.set}">{"I".repeat(s.set)}</span></button
                    >
                  {/each}
                </span>
              </div>
            {/if}
            {#if sel.attackForms}
              <div class="fld-inline" role="group" aria-label={m.skills_form()} title={m.skills_form_title()}>
                <span class="label">{m.skills_form()}</span>
                <span class="wset">
                  {#each sel.attackForms as f (f.skillId)}
                    <button class={["btn sm", { on: f.on }]} aria-pressed={f.on} disabled={build.busy > 0} onclick={() => !f.on && patchGroup(sel.index, { attackForm: f.skillId })}>{gameLocale.gem(f.name)}</button>
                  {/each}
                </span>
              </div>
            {/if}
            <label class="chk small"><input type="checkbox" checked={sel.includeInFullDPS} onchange={(e) => patchGroup(sel.index, { includeInFullDPS: (e.target as HTMLInputElement).checked })} /> {m.skills_full_dps()}</label>
            <label class="chk small"><input type="checkbox" checked={sel.enabled} onchange={(e) => patchGroup(sel.index, { enabled: (e.target as HTMLInputElement).checked })} /> {m.skills_enabled()}</label>
            {#if sel.groupCount !== null && sel.groupCount !== undefined}
              <label class="fld-inline" title={m.skills_count_title()}>
                <span class="label">{m.skills_count()}</span>
                <input
                  class="input opt num"
                  type="number"
                  min="1"
                  max="99"
                  value={sel.groupCount}
                  onchange={(e) => patchGroup(sel.index, { groupCount: Number((e.target as HTMLInputElement).value) })}
                />
              </label>
            {/if}
            <button
              class="btn sm ghost danger"
              disabled={!!sel.source}
              title={sel.source ? m.skills_delete_group_blocked() : m.skills_delete_group_title()}
              onclick={() => removeGroup()}>{m.skills_delete_group()}</button>
          </div>
        </div>

        {#if socketSlots && !sel.source}
          <div class="slotrow">
            <label class="fld-inline" title={m.skills_slot_title()}>
              <span class="label">{m.skills_slot()}</span>
              <select class="select sm slotsel" value={sel.slot ?? ""} onchange={(e) => patchGroup(sel.index, { slot: (e.target as HTMLSelectElement).value })}>
                <option value="">{m.skills_slot_none()}</option>
                {#each socketSlots as s (s.slot)}
                  <option value={s.slot}>{s.item ? `${s.label}: ${s.item}` : s.label}</option>
                {/each}
              </select>
            </label>
            {#if sel.itemSockets}
              <span class="fld-inline">
                <span class="label">{m.skills_item_sockets()}</span>
                {#if sel.itemSockets.socketable}
                  <span class="sockets"><PobText text={sel.itemSockets.text ?? ""} /></span>
                  <button
                    class="btn sm ghost"
                    disabled={!sel.itemSockets.canOptimise}
                    title={m.skills_optimise_sockets_title()}
                    onclick={() => build.run(() => engine.optimiseSockets(sel.index))}>{m.skills_optimise_sockets()}</button>
                {:else}
                  <span class="dim small">{m.skills_no_sockets()}</span>
                {/if}
              </span>
            {/if}
            {#if sel.imbued}
              {const imb = $derived(sel.imbued)}
              <label class="fld-inline" title={imb.editable || !sel.slot ? m.skills_imbued_title() : m.skills_imbued_taken()}>
                <span class="label">{m.skills_imbued()}</span>
                <select
                  class="select sm imbsel"
                  value={imb.gemId ?? ""}
                  disabled={!imb.editable}
                  style:color={imb.color ? parsePobText(`${imb.color}.`)[0]?.color : undefined}
                  onchange={(e) => {
                    const id = (e.target as HTMLSelectElement).value;
                    build.run(() => engine.setImbuedSupport(sel.index, id || undefined));
                  }}
                >
                  <option value="">{m.skills_slot_none()}</option>
                  {#if imb.gemId && !imbuedRows.some((r) => r.gemId === imb.gemId)}
                    <option value={imb.gemId}>{gameLocale.gem(imb.name)}</option>
                  {/if}
                  {#each imbuedRows as row (row.gemId)}
                    <option value={row.gemId}>{gameLocale.gem(row.name)}</option>
                  {/each}
                </select>
              </label>
            {/if}
            {#if sel.enabled && !sel.slotEnabled}<span class="dim small">{m.skills_inactive_set()}</span>{/if}
          </div>
        {/if}

        {#if sel.skills.length > 0}
          <div class="skillsel">
            {#if sel.skills.length > 1}
              <label class="fld">
                <span class="label">{m.skills_skill()}</span>
                <select class="select sm" value={sel.mainActiveSkill ?? 1} onchange={(e) => patchSkill({ mainActiveSkill: Number((e.target as HTMLSelectElement).value) })}>
                  {#each sel.skills as s}
                    <option value={s.index}>{gameLocale.gem(s.name)}</option>
                  {/each}
                </select>
              </label>
            {/if}
            {#if selSkill?.statSets?.length}
              <label class="fld">
                <span class="label">{m.skills_stat_set()}</span>
                <select class="select sm" value={selSkill.statSet ?? 1} onchange={(e) => patchSkill({ statSet: Number((e.target as HTMLSelectElement).value) })}>
                  {#each selSkill.statSets as label, i}
                    {const damage = $derived(skillChoiceText(measured?.key === choiceKey ? measured?.statSets[i] : undefined))}
                    <option value={i + 1}>{damage ? `${label} (${damage})` : label}</option>
                  {/each}
                </select>
              </label>
            {/if}
            {#if selSkill?.triggerSources && selSkill.triggerSources.length > 1}
              {const sources = $derived(selSkill.triggerSources)}
              <label class="fld">
                <span class="label">{m.skills_triggered_by()}</span>
                <SearchSelect
                  small
                  width="200px"
                  value={sources.find((s) => s.id === selSkill.triggerSource)?.id ?? ""}
                  options={[{ value: "", label: m.skills_trigger_auto() }, ...sources.map((s) => ({ value: s.id, label: gameLocale.gem(s.name) }))]}
                  label={m.skills_triggered_by()}
                  title={selSkill.triggerSource ? undefined : m.skills_trigger_auto_title()}
                  onchange={(v) => patchSkill({ triggerSource: v })}
                />
              </label>
            {/if}
            {#if selSkill?.parts?.length}
              <label class="fld">
                <span class="label">{m.skills_part()}</span>
                <select class="select sm" value={selSkill.part ?? 1} onchange={(e) => patchSkill({ part: Number((e.target as HTMLSelectElement).value) })}>
                  {#each selSkill.parts as part, i}
                    {const damage = $derived(skillChoiceText(measured?.key === choiceKey ? measured?.parts[i] : undefined))}
                    <option value={i + 1}>{damage ? `${part.name} (${damage})` : part.name}</option>
                  {/each}
                </select>
              </label>
            {/if}
            {#if selSkill?.hasStages}
              <label class="fld">
                <span class="label">{m.skills_stages()}</span>
                <input class="input sm num" type="number" min="1" value={selSkill.stageCount ?? 1} onchange={(e) => patchSkill({ stageCount: Number((e.target as HTMLInputElement).value) })} />
              </label>
            {/if}
            {#if selSkill?.hasMines}
              <label class="fld">
                <span class="label">{m.skills_mines()}</span>
                <input class="input sm num" type="number" min="1" value={selSkill.mineCount ?? ""} onchange={(e) => patchSkill({ mineCount: Number((e.target as HTMLInputElement).value) })} />
              </label>
            {/if}
            {#if selSkill?.minionLibrary}
              {const kind = $derived(selSkill.minionLibrary)}
              <div class="fld">
                <span class="label">{m.skills_minion()}</span>
                <span class="fld-inline">
                  {#if selSkill.minions?.length}
                    <SearchSelect small width="200px" value={selSkill.minion ?? selSkill.minions[0].id} options={selSkill.minions.map((x) => ({ value: x.id, label: x.name }))} label={m.skills_minion()} onchange={(v) => patchSkill({ minionId: v })} />
                  {:else}
                    <span class="dim small">{kind === "beast" ? m.sidebar_no_beasts() : m.sidebar_no_spectres()}</span>
                  {/if}
                  <button class="btn sm" title={kind === "beast" ? m.sidebar_manage_beasts_title() : m.sidebar_manage_spectres_title()} onclick={() => (libraryKind = kind)}>
                    {kind === "beast" ? m.sidebar_manage_beasts() : m.sidebar_manage_spectres()}
                  </button>
                </span>
              </div>
            {:else if selSkill?.minions?.length}
              <label class="fld">
                <span class="label">{m.skills_minion()}</span>
                <SearchSelect small width="200px" value={selSkill.minion ?? selSkill.minions[0].id} options={selSkill.minions.map((x) => ({ value: x.id, label: x.name }))} label={m.skills_minion()} onchange={(v) => patchSkill({ minionId: v })} />
              </label>
            {/if}
            {#if selSkill?.minionItemSets?.length}
              <label class="fld">
                <span class="label">{m.skills_minion_item_set()}</span>
                <select class="select sm wide" value={selSkill.minionItemSet ?? selSkill.minionItemSets[0].id} disabled={selSkill.minionItemSets.length < 2} onchange={(e) => patchSkill({ minionItemSet: Number((e.target as HTMLSelectElement).value) })}>
                  {#each selSkill.minionItemSets as set}
                    <option value={set.id}>{setName(set.title)}</option>
                  {/each}
                </select>
              </label>
            {/if}
            {#if selSkill?.minionSkills?.length}
              <label class="fld">
                <span class="label">{m.skills_minion_skill()}</span>
                <SearchSelect small width="200px" value={String(selSkill.minionSkill ?? 1)} options={selSkill.minionSkills.map((name, i) => ({ value: String(i + 1), label: name }))} label={m.skills_minion_skill()} onchange={(v) => patchSkill({ minionSkill: Number(v) })} />
              </label>
            {/if}
          </div>
        {/if}

        {#if sel.grantedBy?.kind === "mechanic"}
          {const sources = $derived(sel.grantedBy.sources ?? [])}
          <div class="mech">
            <p>{sources.length ? m.skills_mechanic_from() : m.skills_mechanic_unknown()}</p>
            {#if sources.length}
              <ul>
                {#each sources as source (source.name)}
                  <li>
                    <span class="mkind">{sourceKindLabel(source.kind)}</span>
                    <span style:color={source.rarity ? RARITY_COLOUR[source.rarity] : undefined}>{source.name}</span>
                  </li>
                {/each}
              </ul>
            {/if}
            <p class="dim small">{m.skills_mechanic_note()}</p>
          </div>
        {:else}
          <div class="gems">
            <div class={["gtable", { poe2: game.isPoe2 }]}>
              <div class="gcols label"><span class="a-name">{m.skills_col_gem()}</span><span class="a-worth r" title={m.skills_col_worth_title({ stat: SORT_LABELS[sortField] ?? sortField })}>{SORT_LABELS[sortField] ?? sortField}</span><span class="a-lvl">{m.skills_col_level()}</span><span class="a-qual">{m.skills_col_quality()}</span><span class="a-cnt" title={m.skills_gem_count_title()}>{m.skills_col_count()}</span>{#if game.isPoe2}<span class="a-corr">{m.skills_col_corrupt()}</span>{/if}</div>
              {#each sel.gems as gem (gem.index)}
                {const w = $derived(worth.get(gem.index))}
                {const gicon = $derived(gemArt(gem))}
                {const fromSource = $derived(gem.index === 1 && sel.grantedBy != null)}
                <div class={["gem", { disabled: !gem.enabled }]} {@attach onContextMenu((e) => gemMenu(e, sel.index, gem.index))}>
                  <span class="ops a-ops">
                    <button class="mini" disabled={gem.index <= 1} onclick={() => build.run(() => engine.moveGem(sel.index, gem.index, gem.index - 1))}>▲</button>
                    <button class="mini" disabled={gem.index >= sel.gems.length} onclick={() => build.run(() => engine.moveGem(sel.index, gem.index, gem.index + 1))}>▼</button>
                  </span>
                  <span
                    class={["gemname a-name", { sup: gem.support }]}
                    role="note"
                    onmouseenter={(e) => showTip(e, `${sel.index}:${gem.index}`, () => engine.gemTooltip(sel.index, gem.index, true))}
                    onmouseleave={hideTip}
                  >
                    <input type="checkbox" checked={gem.enabled} onchange={(e) => patchGem(sel.index, gem.index, { enabled: (e.target as HTMLInputElement).checked })} />
                    <span class="gemicon">{#if gicon}<img src={gicon} alt="" />{/if}</span>
                    <PobText text={(gem.color ?? "^7") + gameLocale.gem(gem.name ?? gem.nameSpec ?? "?")} />
                    {#if gem.pickup}<span class="pickup num" title={m.skills_pickup_title({ place: gem.pickup })}>{gem.pickup}</span>{/if}
                    {#if gem.errMsg}<span class="err small">{gemErrorText(gem.errMsg)}</span>{/if}
                  </span>
                  <span class="worth a-worth num r" style:color={w == null || w === 0 ? "var(--fg-3)" : w > 0 ? "var(--ok)" : "var(--bad)"}>{w === 0 ? "0" : fmtDps(w)}{#if fmtPct(w, worthBase)}<span class="pct">{fmtPct(w, worthBase)}</span>{/if}</span>
                  {#if fromSource && gem.levelCap}
                    <span class="capped a-lvl num" title={levelCapTitle(gem, gem.levelCap, sel.grantedBy?.item ?? gem.name ?? "")}>{gem.level ?? 1}<span class="of">/{gem.levelCap.grants}</span></span>
                  {:else}
                    <input class="input sm a-lvl num" type="number" min="1" max={gem.maxLevel + 10} value={gem.level ?? 1} disabled={fromSource} title={fromSource ? m.skills_gem_set_by_source() : undefined} onchange={(e) => patchGem(sel.index, gem.index, { level: Number((e.target as HTMLInputElement).value) })} />
                  {/if}
                  <input class="input sm a-qual num" type="number" min="0" max="30" value={gem.quality ?? 0} disabled={fromSource} title={fromSource ? m.skills_gem_set_by_source() : undefined} onchange={(e) => patchGem(sel.index, gem.index, { quality: Number((e.target as HTMLInputElement).value) })} />
                  {#if gem.countable}
                    <input
                      class="input sm a-cnt num"
                      type="number"
                      min="0"
                      step={game.isPoe2 ? "any" : 1}
                      title={m.skills_gem_count_title()}
                      value={gem.count ?? 1}
                      onchange={(e) => patchGem(sel.index, gem.index, { count: Number((e.target as HTMLInputElement).value) })}
                    />
                  {/if}
                  {#if game.isPoe2 && gem.corruptible}
                    <select
                      class="select sm a-corr"
                      aria-label={m.skills_col_corrupt()}
                      value={corruptKey(gem)}
                      onchange={(e) => patchGem(sel.index, gem.index, CORRUPT[(e.target as HTMLSelectElement).value as CorruptKey])}
                    >
                      {#each corruptOptions as o (o.key)}
                        <option value={o.key}>{o.label}</option>
                      {/each}
                    </select>
                  {/if}
                  <button class="mini x a-del" title={m.skills_remove_gem()} onclick={() => build.run(() => engine.removeGem(sel.index, gem.index))}>✕</button>
                  {#if gem.globalEffects?.length}
                    <span class="effects">
                      {#each gem.globalEffects as effect (effect.index)}
                        <label>
                          <input
                            type="checkbox"
                            checked={effect.enabled}
                            onchange={(e) => patchGem(sel.index, gem.index, { [`enableGlobal${effect.index}`]: (e.target as HTMLInputElement).checked })}
                          />
                          {m.skills_enable_effect({ name: effect.name })}
                        </label>
                      {/each}
                    </span>
                  {/if}
                </div>
              {/each}
            </div>

            <div class={["adder", { open: pickerOpen }]}>
              <input
                class="input"
                placeholder={m.skills_add_gem()}
                bind:value={pickerQuery}
                onfocus={() => (pickerOpen = true)}
                onkeydown={(e) => {
                  if (e.key === "Escape") {
                    pickerOpen = false;
                    (e.target as HTMLInputElement).blur();
                  }
                  if (e.key === "Enter" && pickerRows[0]) addGem(pickerRows[0]);
                }}
              />
              {#if pickerOpen}
                <button class={["btn sm", { on: ui.gemValidOnly }]} aria-pressed={ui.gemValidOnly} onclick={() => ui.setGemValidOnly(!ui.gemValidOnly)} title={m.skills_valid_only_title()}>{m.skills_valid_only()}</button>
                <select class="select sm rank" aria-label={m.skills_rank_label()} title={m.skills_rank_title()} value={pickerDps ? sortField : pickerUncut && game.isPoe2 ? "uncut" : ""} onchange={(e) => setRanking(e.currentTarget.value)}>
                  <option value="">{m.skills_rank_name()}</option>
                  {#if game.isPoe2}<option value="uncut">{m.skills_rank_uncut()}</option>{/if}
                  {#each options?.sortFields ?? [] as f (f)}
                    <option value={f}>{m.skills_rank_by({ stat: SORT_LABELS[f] ?? f })}</option>
                  {/each}
                </select>
                <button class="btn sm ghost" onclick={() => (pickerOpen = false)}>{m.common_close()}</button>
              {/if}
            </div>
            {#if pickerOpen}
              <div
                class="picker scroll-hint"
                {@attach scrollHint}
                onscroll={(e) => {
                  const el = e.currentTarget;
                  if (pickerLimit < pickerRows.length && el.scrollTop + el.clientHeight >= el.scrollHeight - 240) {
                    pickerLimit += 120;
                  }
                }}
              >
                {#if pickerScoring}
                  <div class="dim small pad">{m.skills_scoring()}</div>
                {/if}
                {#each pickerRows.slice(0, pickerLimit) as row (row.gemId)}
                  <button
                    class={["prow", { invalid: !row.valid, cut: game.isPoe2 }]}
                    onclick={() => {
                      hideTip();
                      addGem(row);
                    }}
                    onmouseenter={(e) => showTip(e, `pick:${sel.index}:${row.gemId}`, () => pickTip(row), besideList(e))}
                    onmouseleave={hideTip}
                  >
                    <span class="pname"><PobText text={row.color + gameLocale.gem(row.name)} /></span>
                    <span class="ptags dim">{gameLocale.gemTagList(row.tags)}</span>
                    {#if pickerDps}
                      <span class="pdps num" style:color={row.dpsDiff == null ? "var(--fg-3)" : row.dpsDiff > 0 ? "var(--ok)" : row.dpsDiff < 0 ? "var(--bad)" : "var(--fg-2)"}>{fmtDps(row.dpsDiff)}{#if fmtPct(row.dpsDiff, pickerBase)}<span class="pct">{fmtPct(row.dpsDiff, pickerBase)}</span>{/if}</span>
                    {/if}
                    <span class="pkind dim">
                      {#if row.uncut || row.lineage}{row.uncut ? gameLocale.gem(row.uncut) : m.skills_support_lineage()}{row.support && !row.valid ? " ✕" : ""}{:else if row.support}{row.valid ? m.skills_kind_support() : m.skills_kind_support_invalid()}{:else}{m.skills_kind_active()}{/if}
                    </span>
                  </button>
                {/each}
                {#if pickerRows.length === 0 && !pickerScoring}
                  <div class="dim small pad">{m.skills_no_gems()}</div>
                {/if}
              </div>
            {/if}
          </div>
        {/if}
      {:else}
        <div class="dim pad">{m.skills_no_selection()}</div>
      {/if}
    </section>
  </div>

  {#if menu}
    <ContextMenu x={menu.x} y={menu.y} label={m.skills_menu()} items={menu.items} onclose={() => (menu = null)} />
  {/if}

  <DialogPortal>
    {#if libraryKind}
      <MinionLibrary kind={libraryKind} onclose={() => (libraryKind = null)} />
    {/if}
  </DialogPortal>

  {#if tip}
    <PobTooltip lines={tip.tt.lines} header={tip.tt.header} runic={tip.tt.runic} uniqueGem={tip.tt.uniqueGem} x={tip.x} y={tip.y} width={tip.width} anchor={tip.anchor} />
  {/if}
</div>

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    position: relative;
  }
  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .vr {
    width: 1px;
    height: 16px;
    background: var(--line-1);
    margin: 0 4px;
  }
  .cols {
    flex: 1;
    display: grid;
    grid-template-columns: 380px 1fr;
    min-height: 0;
  }
  .col {
    min-height: 0;
    overflow-y: auto;
  }
  .list {
    border-right: 1px solid var(--line-0);
  }
  .stacked .cols {
    grid-template: fit-content(40%) minmax(0, 1fr) / minmax(0, 1fr);
  }
  .stacked .list {
    border-right: 0;
    border-bottom: 1px solid var(--line-0);
  }
  .grow-row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 4px;
    border-bottom: 1px solid var(--line-0);
    padding: 0 6px 0 8px;
  }
  .grow-row.sel {
    background: var(--bg-active);
  }
  .grow-row.held {
    background: var(--bg-hover);
  }
  .grow-row.held .gname {
    cursor: grabbing;
  }
  .grow-row.sel::before {
    content: "";
    position: absolute;
    left: 2px;
    top: 50%;
    transform: translateY(-50%);
    width: 2.5px;
    height: 18px;
    border-radius: 999px;
    background: var(--focus);
  }
  .grow-row.off .gname,
  .grow-row.dup .gname {
    opacity: 0.45;
  }
  .gicon {
    flex-shrink: 0;
    width: 24px;
    height: 24px;
    border-radius: 3px;
    display: grid;
    place-items: center;
    background: var(--bg-3);
    overflow: hidden;
  }
  .gicon img,
  .gemicon img {
    width: 100%;
    height: 100%;
    object-fit: contain;
  }
  .gicon-dot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .grow-row.off .gicon,
  .grow-row.dup .gicon {
    filter: grayscale(1);
  }
  .mainmark {
    position: relative;
    z-index: 1;
    flex-shrink: 0;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 3px;
    background: none;
    color: var(--fg-0);
  }
  .mainmark.set {
    appearance: none;
    color: var(--fg-2);
    opacity: 0;
    cursor: var(--cursor-pointer, pointer);
  }
  .grow-row:hover .mainmark.set,
  .mainmark.set:focus-visible {
    opacity: 1;
  }
  .mainmark.set:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .gemicon {
    flex-shrink: 0;
    width: 20px;
    height: 20px;
  }
  .granted {
    margin-left: 8px;
    color: var(--fg-2);
    font-size: 16px;
    line-height: 1;
    vertical-align: -1px;
  }
  .gname {
    appearance: none;
    border: 0;
    background: none;
    color: var(--fg-1);
    flex: 0 1 auto;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 8px;
    text-align: left;
    padding: 6px 0;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .gname::after {
    content: "";
    position: absolute;
    inset: 0;
  }
  .gmeta {
    margin-left: auto;
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .glabel {
    flex: 0 1 auto;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  .gslot {
    flex-shrink: 0;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .gsets {
    flex-shrink: 0;
    display: inline-flex;
    gap: 4px;
    font-size: var(--fs-xs);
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
  .wset {
    display: inline-flex;
  }
  .wset .btn {
    border-radius: 0;
    font-weight: 600;
  }
  .wset .btn.on:disabled {
    opacity: 1;
  }
  .wset .btn:not(.on) span {
    color: var(--fg-3);
  }
  .wset .btn:first-child {
    border-radius: var(--r-1) 0 0 var(--r-1);
  }
  .wset .btn:last-child {
    border-radius: 0 var(--r-1) var(--r-1) 0;
  }
  .wset .btn + .btn {
    border-left: 0;
  }
  .gdots {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 3px;
  }
  .gdot {
    width: 8px;
    height: 8px;
    border-radius: 50%;
  }
  .gdot.sup {
    width: 6px;
    height: 6px;
  }
  .gdot.off {
    opacity: 0.3;
  }
  .addgroup {
    appearance: none;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 10px;
    border: 0;
    border-bottom: 1px solid var(--line-0);
    background: none;
    color: var(--fg-2);
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .addgroup:hover {
    background: var(--bg-2);
    color: var(--fg-0);
  }
  .grow-row:hover {
    background: var(--bg-2);
  }
  .ops {
    position: relative;
    z-index: 1;
    display: inline-flex;
    gap: 2px;
  }
  .mini {
    appearance: none;
    border: 1px solid transparent;
    background: none;
    color: var(--fg-2);
    font-size: 10px;
    width: 18px;
    height: 18px;
    cursor: var(--cursor-pointer, pointer);
    border-radius: 3px;
  }
  .mini:hover:not(:disabled) {
    color: var(--fg-0);
  }
  .mini:disabled {
    opacity: var(--fade-off);
  }
  .mini.x:hover {
    color: var(--bad);
  }
  .detail {
    --measure: 800px;
    display: flex;
    flex-direction: column;
  }
  .dhead {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 10px;
    padding: 10px max(12px, calc(100% - var(--measure) + 12px)) 10px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .dctl {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 10px;
    margin-left: auto;
  }
  .dlabel {
    width: 260px;
  }
  .danger:hover {
    color: var(--bad);
  }
  .slotrow {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 16px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .select.sm.slotsel {
    width: 260px;
  }
  .select.sm.imbsel {
    width: 200px;
  }
  .sockets {
    font-family: var(--font-mono);
    font-size: var(--fs-xs);
    letter-spacing: 0.04em;
  }
  .skillsel {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .fld {
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .select.sm,
  .input.sm {
    height: 22px;
    font-size: var(--fs-xs);
  }
  .select.sm {
    min-width: 140px;
  }
  .select.sm.wide {
    min-width: 200px;
  }
  .input.sm.num {
    width: 64px;
    text-align: right;
  }
  .mech {
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 10px;
    max-width: 640px;
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .mech p {
    margin: 0;
  }
  .mech ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .mech li {
    display: flex;
    align-items: baseline;
    gap: 12px;
    color: var(--fg-0);
  }
  .mkind {
    flex-shrink: 0;
    width: 56px;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .gems {
    padding: 10px 12px;
    display: flex;
    flex-direction: column;
    gap: 2px;
    max-width: var(--measure);
  }
  .gtable {
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .gcols,
  .gem {
    display: grid;
    grid-template: "ops name worth lvl qual cnt del" / 44px minmax(0, 1fr) 96px 70px 70px 64px 26px;
    gap: 8px;
    align-items: center;
  }
  .poe2 .gcols,
  .poe2 .gem {
    grid-template: "ops name worth lvl qual cnt corr del" / 44px minmax(0, 1fr) 96px 70px 70px 64px 136px 26px;
  }
  .a-ops {
    grid-area: ops;
  }
  .a-name {
    grid-area: name;
  }
  .a-worth {
    grid-area: worth;
  }
  .a-lvl {
    grid-area: lvl;
  }
  .a-qual {
    grid-area: qual;
  }
  .a-cnt {
    grid-area: cnt;
  }
  .a-corr {
    grid-area: corr;
  }
  .a-del {
    grid-area: del;
  }
  .gem .select.a-corr {
    min-width: 0;
    width: 100%;
    padding: 0 20px;
    text-align-last: center;
  }
  .gem .input.sm.num {
    width: 100%;
    max-width: 70px;
    text-align: center;
  }
  /* Chromium reserves 15px for the hidden arrows, which pushes the number off centre. */
  .gem .input.num::-webkit-inner-spin-button {
    position: relative;
    z-index: 1;
    order: -1;
    margin-right: -15px;
  }
  .gcols {
    padding: 2px 0 6px;
  }
  .gcols .a-lvl,
  .gcols .a-qual,
  .gcols .a-cnt,
  .gcols .a-corr,
  .gem .capped {
    text-align: center;
  }
  .r {
    text-align: right;
  }
  .gem {
    padding: 3px 0;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .gem.disabled .gemname {
    opacity: 0.45;
  }
  .gem .input:disabled {
    border-color: transparent;
    background: transparent;
    color: var(--fg-2);
  }
  .capped {
    color: var(--warn);
    cursor: help;
  }
  .capped .of {
    color: var(--fg-3);
  }
  .gemname {
    display: flex;
    align-items: center;
    gap: 8px;
    overflow: hidden;
    white-space: nowrap;
  }
  .pickup {
    min-width: 18px;
    padding: 0 4px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    color: var(--fg-2);
    font-size: var(--fs-xs);
    text-align: center;
  }
  .gemname.sup {
    padding-left: 14px;
  }
  .effects {
    grid-column: 2 / -1;
    display: flex;
    gap: 16px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .effects label {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  @container (max-width: 590px) {
    .gcols,
    .gem {
      grid-template: "ops name worth lvl qual del" ". . . . cnt ." / 44px minmax(0, 1fr) 96px 70px 70px 26px;
      row-gap: 0;
    }
    .a-cnt,
    .effects {
      margin-top: 4px;
    }
  }
  @container (max-width: 720px) {
    .poe2 .gcols,
    .poe2 .gem {
      grid-template: "ops name worth lvl qual del" ". . cnt corr corr ." / 44px minmax(0, 1fr) 96px 70px 70px 26px;
      row-gap: 0;
    }
    .poe2 .a-cnt {
      justify-self: end;
      width: 100%;
      max-width: 70px;
    }
    .poe2 .a-cnt,
    .poe2 .a-corr,
    .poe2 .effects {
      margin-top: 4px;
    }
  }
  @container (max-width: 520px) {
    .gtable .gcols,
    .gtable .gem {
      grid-template: "ops name name name worth del" ". lvl qual cnt corr corr" / 44px minmax(0, 1fr) minmax(0, 1fr) minmax(0, 1fr) 96px 26px;
    }
    .gem .a-lvl,
    .gem .a-qual,
    .gcols .a-lvl,
    .gcols .a-qual {
      margin-top: 4px;
    }
    .gem .input.sm.num,
    .gtable .gcols .a-cnt {
      justify-self: center;
    }
  }
  .err {
    color: var(--bad);
  }
  .adder {
    display: flex;
    gap: 6px;
    margin-top: 8px;
  }
  .adder .input {
    flex: 1;
  }
  .picker {
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    max-height: 320px;
    overflow-y: auto;
    background-color: var(--bg-1);
  }
  .fld-inline {
    display: flex;
    align-items: center;
    gap: 5px;
  }
  .select.opt {
    height: 22px;
    font-size: var(--fs-2xs);
    width: 120px;
  }
  .input.opt {
    height: 22px;
    font-size: var(--fs-2xs);
    width: 48px;
    text-align: right;
  }
  .pdps {
    text-align: right;
    font-size: var(--fs-2xs);
  }
  .pct {
    margin-left: 5px;
    opacity: 0.7;
  }
  .select.rank {
    width: auto;
  }
  .prow {
    appearance: none;
    width: 100%;
    display: grid;
    grid-template-columns: 220px 1fr auto 76px;
    gap: 10px;
    padding: 4px 10px;
    border: 0;
    border-bottom: 1px solid var(--line-0);
    background: transparent;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
    font-size: var(--fs-xs);
    align-items: baseline;
  }
  .prow.cut {
    grid-template-columns: 220px 1fr auto minmax(76px, max-content);
  }
  .prow:hover {
    background: var(--bg-2);
  }
  .prow.invalid {
    opacity: 0.4;
  }
  .pname {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ptags {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .pkind {
    text-align: right;
    white-space: nowrap;
  }
  .chk {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--fg-2);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .pad {
    padding: 10px 12px;
  }
  input[type="checkbox"] {
    accent-color: var(--fg-0);
  }
</style>
