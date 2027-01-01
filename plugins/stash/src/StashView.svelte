<script lang="ts">
  import { onMount, untrack } from "svelte";
  import { confirm } from "@tauri-apps/plugin-dialog";
  import { Icon, ItemFrame, MoreMenu, currentGame, m, pluginHost, type MenuItem, type TooltipLine } from "$lib/plugin-api";
  import rawSchemaPoe1 from "./stashSchemaPoe1.json";
  import rawSchemaPoe2 from "./stashSchema.json";
  import rawTooltipsPoe1 from "./stashTooltipsPoe1.json";
  import rawTooltipsPoe2 from "./stashTooltips.json";
  import StashScanModal from "./StashScanModal.svelte";
  import {
    buildSlotPayload,
    cropBoxPreviewUrl,
    saveBox,
    schemaBounds,
    type ScanBox,
    type ScanSlotResult,
  } from "./scan-helper";
  import StashSlot from "./StashSlot.svelte";

  interface CanvasSlot {
    name: string;
    x: number;
    y: number;
    w: number;
    h: number;
  }

  interface SchemaSection {
    id: string;
    title: string;
    layout: "canvas";
    canvasW: number;
    canvasH: number;
    slots: CanvasSlot[];
  }

  interface SchemaTab {
    id: string;
    label: string;
    shortLabel: string;
    accent: string;
    layout: "canvas" | "subpages";
    canvasW?: number;
    canvasH?: number;
    slots?: CanvasSlot[];
    sections: SchemaSection[];
  }

  interface StashInventory {
    updated_epoch: number;
    active_profile: string;
    profiles: Record<string, { updated_epoch: number; items: Record<string, number> }>;
    items: Record<string, number>;
  }

  interface TooltipItem {
    stack_size?: number;
    description?: string;
    directions?: string;
  }

  const host = pluginHost("stash");
  const poe1Tabs = (rawSchemaPoe1 as { tabs: SchemaTab[] }).tabs;
  const poe2Tabs = (rawSchemaPoe2 as { tabs: SchemaTab[] }).tabs;
  const poe1Tooltips = rawTooltipsPoe1 as Record<string, TooltipItem>;
  const poe2Tooltips = rawTooltipsPoe2 as Record<string, TooltipItem>;

  const activeGame = $derived(currentGame.id);
  const tabs = $derived(activeGame === "poe1" ? poe1Tabs : poe2Tabs);
  const tooltips = $derived(activeGame === "poe1" ? poe1Tooltips : poe2Tooltips);

  const emptyStash = (): StashInventory => ({
    updated_epoch: 0,
    active_profile: "Default",
    profiles: { Default: { updated_epoch: 0, items: {} } },
    items: {},
  });

  let inv = $state<StashInventory>(emptyStash());
  let lastSaved = emptyStash();
  let activeTabId = $state("currency");
  let activeSubpageId = $state("runes");
  let search = $state("");
  let notice = $state<string | null>(null);
  let profileMode = $state<"none" | "new" | "rename">("none");
  let profileDraft = $state("");
  let confirmReset = $state(false);
  let scanOpen = $state(false);
  let scanInitialCanvas = $state<HTMLCanvasElement | null>(null);
  let lastScanCanvas = $state<HTMLCanvasElement | null>(null);
  let lastScanBox = $state<ScanBox | null>(null);
  let pendingScan = $state<Record<string, number>>({});
  let scanPreviewUrl = $state<string | null>(null);
  let rescanning = $state(false);
  let scanInfo = $state<string | null>(null);
  let resetTimer: ReturnType<typeof setTimeout> | null = null;
  let pending = 0;
  let queue: Promise<unknown> = Promise.resolve();

  let hovered = $state<{ name: string; rect: DOMRect } | null>(null);
  let tipEl = $state<HTMLDivElement | null>(null);
  let tipPos = $state({ left: 0, top: 0 });

  function tabNames(tab: SchemaTab): string[] {
    const out: string[] = [];
    if (tab.slots) for (const s of tab.slots) out.push(s.name);
    for (const sec of tab.sections) for (const s of sec.slots) out.push(s.name);
    return out;
  }

  function nearWordPrefix(tok: string, word: string): boolean {
    if (tok.length < 4 || word.length < tok.length - 1) return false;
    const prefix = word.slice(0, tok.length + 1);
    let i = 0;
    let j = 0;
    let edits = 0;
    while (i < tok.length && j < prefix.length) {
      if (tok[i] === prefix[j]) {
        i++;
        j++;
      } else {
        if (++edits > 1) return false;
        if (tok[i + 1] === prefix[j + 1]) {
          i++;
          j++;
        } else if (tok[i + 1] === prefix[j]) {
          i++;
        } else if (tok[i] === prefix[j + 1]) {
          j++;
        } else {
          return false;
        }
      }
    }
    return edits + (tok.length - i) <= 1;
  }

  function fuzzyMatch(query: string, name: string, desc = ""): boolean {
    const q = query.trim().toLowerCase();
    if (!q) return true;
    const hay = `${name} ${desc}`.toLowerCase();
    const nameWords = name.toLowerCase().split(/[^a-z0-9]+/).filter(Boolean);
    for (const tok of q.split(/\s+/).filter(Boolean)) {
      if (hay.includes(tok)) continue;
      if (!nameWords.some((w) => nearWordPrefix(tok, w))) return false;
    }
    return true;
  }

  const activeTab = $derived(tabs.find((t) => t.id === activeTabId) ?? tabs[0]);
  const activeSec = $derived(
    activeTab.layout === "subpages"
      ? activeTab.sections.find((s) => s.id === activeSubpageId) ?? activeTab.sections[0]
      : null,
  );
  const scanTarget = $derived(
    activeSec
      ? {
          key: `${activeTab.id}:${activeSec.id}`,
          label: `${activeTab.label} — ${activeSec.title}`,
          canvasW: activeSec.canvasW,
          canvasH: activeSec.canvasH,
          slots: activeSec.slots,
        }
      : {
          key: activeTab.id,
          label: activeTab.label,
          canvasW: activeTab.canvasW ?? 900,
          canvasH: activeTab.canvasH ?? 800,
          slots: activeTab.slots ?? [],
        },
  );
  const profileNames = $derived(Object.keys(inv.profiles).sort());
  const totalTracked = $derived(Object.keys(inv.items).length);
  const pendingCount = $derived(Object.keys(pendingScan).length);
  const searchActive = $derived(search.trim().length > 0);
  const profileMenu: MenuItem[] = $derived([
    {
      label: m.stash_profile_new(),
      onclick: () => {
        profileMode = "new";
        profileDraft = "";
      },
    },
    {
      label: m.stash_profile_rename(),
      onclick: () => {
        profileMode = "rename";
        profileDraft = inv.active_profile;
      },
    },
    {
      label: m.stash_profile_delete(),
      onclick: () => void deleteProfile(),
      danger: true,
      separator: true,
      disabled: profileNames.length <= 1,
    },
  ]);

  $effect(() => {
    if (!hovered || !tipEl) return;
    const rect = tipEl.getBoundingClientRect();
    const pad = 12;
    let left = hovered.rect.right + 10;
    if (left + rect.width > window.innerWidth - pad) {
      left = hovered.rect.left - rect.width - 10;
    }
    left = Math.max(pad, Math.min(left, window.innerWidth - rect.width - pad));
    let top = hovered.rect.top;
    if (top + rect.height > window.innerHeight - pad) {
      top = window.innerHeight - rect.height - pad;
    }
    tipPos = { left, top: Math.max(pad, top) };
  });

  $effect(() => {
    void activeGame;
    untrack(() => {
      hovered = null;
      profileMode = "none";
      confirmReset = false;
      pendingScan = {};
      scanPreviewUrl = null;
      lastScanCanvas = null;
      lastScanBox = null;
      scanInfo = null;
      if (!tabs.some((t) => t.id === activeTabId)) {
        activeTabId = tabs[0]?.id ?? "currency";
      }
      lastSaved = emptyStash();
      inv = lastSaved;
      void run("load");
    });
  });

  onMount(() => {
    const unlisten = host.listen<{ game: string; stash: StashInventory }>("updated", ({ game, stash }) => {
      if (game !== activeGame) return;
      lastSaved = stash;
      if (pending === 0) inv = stash;
    });
    return () => {
      if (resetTimer) clearTimeout(resetTimer);
      void unlisten.then((fn) => fn());
    };
  });

  function run(command: string, args: Record<string, unknown> = {}): Promise<boolean> {
    const game = activeGame;
    pending++;
    const done = queue.then(async () => {
      let ok = true;
      try {
        const saved = await host.invoke<StashInventory>(command, { ...args, game });
        if (game === activeGame) lastSaved = saved;
        if (command !== "load") notice = null;
      } catch (e) {
        ok = false;
        notice = String(e);
      }
      pending--;
      if (pending === 0 && game === activeGame) inv = lastSaved;
      return ok;
    });
    queue = done;
    return done;
  }

  function adjustItem(name: string, delta: number) {
    const cur = inv.items[name] ?? 0;
    const nextQty = Math.max(0, Math.min(999_999, cur + delta));
    const nextItems = { ...inv.items };
    if (nextQty === 0) delete nextItems[name];
    else nextItems[name] = nextQty;
    inv = { ...inv, items: nextItems };
    void run("adjust", { name, delta });
  }

  function setItemQty(name: string, qty: number) {
    const nextItems = { ...inv.items };
    if (qty <= 0) delete nextItems[name];
    else nextItems[name] = qty;
    inv = { ...inv, items: nextItems };
    void run("set", { name, qty });
  }

  function selectProfile(name: string) {
    void run("select_profile", { name });
  }

  async function submitProfile(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = profileDraft.trim();
    if (!trimmed) return;
    const saved =
      profileMode === "new"
        ? await run("create_profile", { name: trimmed })
        : await run("rename_profile", { oldName: inv.active_profile, newName: trimmed });
    if (!saved) return;
    profileMode = "none";
    profileDraft = "";
  }

  async function deleteProfile() {
    const name = inv.active_profile;
    const game = activeGame;
    if (!(await confirm(m.stash_profile_delete_confirm({ name }), { kind: "warning" })) || game !== activeGame) return;
    await run("delete_profile", { name });
  }

  function toggleResetMenu() {
    confirmReset = !confirmReset;
    if (resetTimer) {
      clearTimeout(resetTimer);
      resetTimer = null;
    }
    if (confirmReset) {
      resetTimer = setTimeout(() => {
        confirmReset = false;
        resetTimer = null;
      }, 6000);
    }
  }

  async function resetCurrentTab() {
    confirmReset = false;
    if (resetTimer) {
      clearTimeout(resetTimer);
      resetTimer = null;
    }
    const entries = scanTarget.slots
      .filter((s) => (inv.items[s.name] ?? 0) > 0)
      .map((s) => ({ name: s.name, qty: 0 }));
    if (entries.length === 0) return;
    await run("apply_scan", { entries });
  }

  async function resetAllProfile() {
    confirmReset = false;
    if (resetTimer) {
      clearTimeout(resetTimer);
      resetTimer = null;
    }
    await run("reset_profile");
  }

  function onHover(name: string | null, rect: DOMRect | null) {
    hovered = name && rect ? { name, rect } : null;
  }

  const previewBounds = $derived(schemaBounds(scanTarget.slots, scanTarget.canvasW, scanTarget.canvasH));

  function handleScanned(results: ScanSlotResult[], previewUrl: string | null, source: HTMLCanvasElement, box: ScanBox) {
    lastScanCanvas = source;
    lastScanBox = box;
    const next: Record<string, number> = { ...pendingScan };
    let changes = 0;
    for (const r of results) {
      const cur = inv.items[r.name] ?? 0;
      if (r.detected_qty !== cur) {
        next[r.name] = r.detected_qty;
        changes++;
      } else {
        delete next[r.name];
      }
    }
    pendingScan = next;
    scanPreviewUrl = previewUrl;
    scanInfo = changes === 0 ? m.stash_scan_no_changes() : null;
  }

  async function nudgeScanBox(dx: number, dy: number, dw: number, dh: number) {
    if (!lastScanCanvas || !lastScanBox || rescanning) return;
    const imgW = lastScanCanvas.width;
    const imgH = lastScanCanvas.height;
    const nextW = Math.max(24, Math.min(imgW, lastScanBox.w + dw));
    const nextH = Math.max(24, Math.min(imgH, lastScanBox.h + dh));
    const nextBox: ScanBox = {
      x: Math.max(0, Math.min(imgW - nextW, lastScanBox.x + dx)),
      y: Math.max(0, Math.min(imgH - nextH, lastScanBox.y + dy)),
      w: nextW,
      h: nextH,
    };
    lastScanBox = nextBox;
    saveBox(activeGame, scanTarget.key, imgW, imgH, nextBox);
    scanPreviewUrl = cropBoxPreviewUrl(lastScanCanvas, nextBox);
    rescanning = true;
    try {
      const payload = buildSlotPayload(lastScanCanvas, nextBox, scanTarget.slots, scanTarget.canvasW, scanTarget.canvasH);
      const res = await host.invoke<ScanSlotResult[]>("scan_slots", { game: activeGame, slots: payload });
      const next: Record<string, number> = {};
      let changes = 0;
      for (const r of res) {
        const cur = inv.items[r.name] ?? 0;
        if (r.detected_qty !== cur) {
          next[r.name] = r.detected_qty;
          changes++;
        }
      }
      pendingScan = next;
      scanInfo = changes === 0 ? m.stash_scan_no_changes() : null;
    } catch (e) {
      notice = String(e);
    } finally {
      rescanning = false;
    }
  }

  function openNewScan() {
    scanInitialCanvas = null;
    scanOpen = true;
  }

  function adjustLastScan() {
    if (!lastScanCanvas) return;
    scanInitialCanvas = lastScanCanvas;
    scanOpen = true;
  }

  function acceptPendingItem(name: string) {
    const qty = pendingScan[name];
    if (qty === undefined) return;
    const next = { ...pendingScan };
    delete next[name];
    pendingScan = next;
    if (Object.keys(next).length === 0) scanPreviewUrl = null;
    setItemQty(name, qty);
  }

  function rejectPendingItem(name: string) {
    const next = { ...pendingScan };
    delete next[name];
    pendingScan = next;
    if (Object.keys(next).length === 0) scanPreviewUrl = null;
  }

  function editPendingItem(name: string, qty: number) {
    pendingScan = { ...pendingScan, [name]: qty };
  }

  async function acceptAllPending() {
    const entries = Object.entries(pendingScan).map(([name, qty]) => ({ name, qty }));
    if (entries.length === 0) return;
    pendingScan = {};
    scanPreviewUrl = null;
    scanInfo = null;
    await run("apply_scan", { entries });
  }

  function discardAllPending() {
    pendingScan = {};
    scanPreviewUrl = null;
    scanInfo = null;
  }

  function buildTooltipLines(name: string, qty: number, tipItem?: TooltipItem): TooltipLine[] {
    const line = (text: string, size = 16, font: string | null = "FONTIN SC"): TooltipLine => ({
      size,
      text,
      center: true,
      sep: false,
      font,
    });
    const sep = (): TooltipLine => ({ size: 0, text: "", center: false, sep: true, font: null });

    const lines: TooltipLine[] = [
      line(`^xAA9E82${name}`, 20, "FONTIN SC"),
      sep(),
      line(`^x7F7F7F${m.stash_stack_size()}: ^7${qty}/${tipItem?.stack_size ?? 20}`, 16, "FONTIN SC"),
    ];
    if (tipItem?.description) {
      lines.push(sep());
      for (const descLine of tipItem.description.split("\n")) {
        if (descLine.trim()) lines.push(line(`^x8888FF${descLine}`, 16, "FONTIN SC"));
      }
    }
    if (tipItem?.directions) {
      lines.push(sep());
      lines.push(line(`^x7F7F7F${tipItem.directions}`, 15, "FONTIN ITALIC"));
    }
    return lines;
  }
</script>

<div class="stash-root">
  <!-- Toolbar -->
  <div class="toolbar">
    <div class="toolbar-group">
      <span class="title">{m.stash_view()}</span>

      {#if profileMode === "none"}
        <select
          class="select profile-select"
          value={inv.active_profile}
          aria-label={m.stash_profile_select()}
          onchange={(e) => selectProfile((e.currentTarget as HTMLSelectElement).value)}
          title={m.stash_profile_select()}
        >
          {#each profileNames as p (p)}
            <option value={p}>{p}</option>
          {/each}
        </select>

        <MoreMenu label={m.stash_profile_actions()} items={profileMenu} />

        {#if confirmReset}
          <button type="button" class="btn danger" onclick={() => void resetCurrentTab()}>
            {m.stash_profile_reset_tab({ tab: scanTarget.label })}
          </button>
          <button type="button" class="btn danger" onclick={() => void resetAllProfile()}>
            {m.stash_profile_reset_all()}
          </button>
          <button type="button" class="btn" onclick={toggleResetMenu}>
            <Icon name="x" size={14} />
          </button>
        {:else}
          <button type="button" class="btn" onclick={toggleResetMenu}>
            {m.stash_profile_reset()}
          </button>
        {/if}
      {:else}
        <form class="inline-form" onsubmit={submitProfile}>
          <input
            type="text"
            class="input"
            bind:value={profileDraft}
            placeholder={profileMode === "new" ? m.stash_profile_new_placeholder() : m.stash_profile_rename_placeholder()}
          />
          <button type="submit" class="btn">{m.stash_save()}</button>
          <button type="button" class="btn" onclick={() => (profileMode = "none")}>
            <Icon name="x" size={14} />
          </button>
        </form>
      {/if}

      <span class="pill">{m.stash_tracked({ count: totalTracked })}</span>

      <button type="button" class="btn" onclick={openNewScan}>
        {m.stash_scan_btn()}
      </button>

      <input
        type="text"
        class="input search"
        bind:value={search}
        placeholder={m.stash_search_placeholder()}
      />
      {#if search}
        <button type="button" class="btn" onclick={() => (search = "")}>
          <Icon name="x" size={14} />
        </button>
      {/if}
    </div>
  </div>

  {#if notice}
    <div class="notice">{notice}</div>
  {/if}

  {#if pendingCount > 0}
    <div class="pending-bar">
      <span>{m.stash_scan_pending_bar({ count: pendingCount })}</span>
      <div class="toolbar-group">
        {#if lastScanCanvas}
          <button type="button" class="btn" onclick={adjustLastScan}>
            {m.stash_scan_adjust()}
          </button>
        {/if}
        <button type="button" class="btn primary" onclick={() => void acceptAllPending()}>
          {m.stash_scan_accept_all()}
        </button>
        <button type="button" class="btn" onclick={discardAllPending}>
          {m.stash_scan_discard_all()}
        </button>
      </div>
    </div>
  {:else if scanInfo}
    <div class="scan-info">
      <span>{scanInfo}</span>
      <div class="toolbar-group">
        {#if lastScanCanvas}
          <button type="button" class="btn" onclick={adjustLastScan}>
            {m.stash_scan_adjust()}
          </button>
        {/if}
        <button type="button" class="btn" onclick={() => (scanInfo = null)}>
          <Icon name="x" size={14} />
        </button>
      </div>
    </div>
  {/if}

  <!-- Affinity Sub-Tab Strip -->
  <div class="tab-strip">
    {#each tabs as tab (tab.id)}
      {const names = $derived(tabNames(tab))}
      {const ownedKinds = $derived(names.filter((n) => (inv.items[n] ?? 0) > 0).length)}
      {const matches = $derived(searchActive
        ? names.filter((n) => fuzzyMatch(search, n, tooltips[n]?.description ?? "")).length
        : 0)}
      <button
        type="button"
        class={["tab-btn", { active: tab.id === activeTab.id, "has-hits": searchActive && matches > 0 }]}
        style:--tab-accent={tab.accent}
        onclick={() => (activeTabId = tab.id)}
      >
        <span class="dot" style:background={tab.accent}></span>
        <span>{tab.shortLabel}</span>
        {#if searchActive && matches > 0}
          <span class="badge">{matches}</span>
        {:else if !searchActive && ownedKinds > 0}
          <span class="badge">{ownedKinds}</span>
        {/if}
      </button>
    {/each}
  </div>

  <!-- Board Viewport -->
  <div class="board-shell">
    {#if activeTab.layout === "canvas"}
      {const cw = $derived(activeTab.canvasW ?? 900)}
      {const ch = $derived(activeTab.canvasH ?? 800)}
      <div
        class="canvas"
        style:max-width={`${Math.min(Math.round(cw * 0.8), 740)}px`}
        style:aspect-ratio={`${cw} / ${ch}`}
      >
        {#each activeTab.slots ?? [] as slot, idx (`${slot.name}-${idx}`)}
          {const matched = $derived(searchActive && fuzzyMatch(search, slot.name, tooltips[slot.name]?.description ?? ""))}
          <StashSlot
            game={activeGame}
            name={slot.name}
            qty={inv.items[slot.name] ?? 0}
            pendingQty={pendingScan[slot.name] ?? null}
            highlighted={matched}
            dimmedBySearch={searchActive && !matched}
            style={`left:${(slot.x / cw) * 100}%;top:${(slot.y / ch) * 100}%;width:${(slot.w / cw) * 100}%;height:${(slot.h / ch) * 100}%`}
            onAdjust={adjustItem}
            onSetQty={setItemQty}
            onAcceptPending={acceptPendingItem}
            onRejectPending={rejectPendingItem}
            onEditPending={editPendingItem}
            {onHover}
          />
        {/each}
      </div>
    {:else}
      {const activeSec = $derived(activeTab.sections.find((s) => s.id === activeSubpageId) ?? activeTab.sections[0])}
      <div class="subpages">
        {#each activeTab.sections as sec (sec.id)}
          {const subOwned = $derived(sec.slots.filter((s) => (inv.items[s.name] ?? 0) > 0).length)}
          {const subMatches = $derived(searchActive
            ? sec.slots.filter((s) => fuzzyMatch(search, s.name, tooltips[s.name]?.description ?? "")).length
            : 0)}
          <button
            type="button"
            class={["sub-btn", { active: sec.id === activeSec.id, "has-hits": searchActive && subMatches > 0 }]}
            onclick={() => (activeSubpageId = sec.id)}
          >
            <span>{sec.title}</span>
            {#if searchActive && subMatches > 0}
              <span class="badge">{subMatches}</span>
            {:else if !searchActive && subOwned > 0}
              <span class="badge">{subOwned}</span>
            {/if}
          </button>
        {/each}
      </div>
      <div
        class="canvas"
        style:max-width={`${Math.min(Math.round(activeSec.canvasW * 0.8), 740)}px`}
        style:aspect-ratio={`${activeSec.canvasW} / ${activeSec.canvasH}`}
      >
        {#each activeSec.slots as slot, idx (`${slot.name}-${idx}`)}
          {const matched = $derived(searchActive && fuzzyMatch(search, slot.name, tooltips[slot.name]?.description ?? ""))}
          <StashSlot
            game={activeGame}
            name={slot.name}
            qty={inv.items[slot.name] ?? 0}
            pendingQty={pendingScan[slot.name] ?? null}
            highlighted={matched}
            dimmedBySearch={searchActive && !matched}
            style={`left:${(slot.x / activeSec.canvasW) * 100}%;top:${(slot.y / activeSec.canvasH) * 100}%;width:${(slot.w / activeSec.canvasW) * 100}%;height:${(slot.h / activeSec.canvasH) * 100}%`}
            onAdjust={adjustItem}
            onSetQty={setItemQty}
            onAcceptPending={acceptPendingItem}
            onRejectPending={rejectPendingItem}
            onEditPending={editPendingItem}
            {onHover}
          />
        {/each}
      </div>
    {/if}

    <div class="legend">
      <span>{m.stash_legend()}</span>
      <span>{m.stash_legend_hover()}</span>
    </div>

    {#if scanPreviewUrl}
      <div class="scan-preview">
        <div class="scan-preview-hdr">
          <span>{m.stash_scan_reference()}</span>
          <div class="toolbar-group">
            {#if lastScanCanvas && lastScanBox}
              <button type="button" class="btn nudge" disabled={rescanning} title="Move left" onclick={() => void nudgeScanBox(-2, 0, 0, 0)}>←</button>
              <button type="button" class="btn nudge" disabled={rescanning} title="Move right" onclick={() => void nudgeScanBox(2, 0, 0, 0)}>→</button>
              <button type="button" class="btn nudge" disabled={rescanning} title="Move up" onclick={() => void nudgeScanBox(0, -2, 0, 0)}>↑</button>
              <button type="button" class="btn nudge" disabled={rescanning} title="Move down" onclick={() => void nudgeScanBox(0, 2, 0, 0)}>↓</button>
              <button type="button" class="btn nudge" disabled={rescanning} title="Narrower" onclick={() => void nudgeScanBox(0, 0, -4, 0)}>W−</button>
              <button type="button" class="btn nudge" disabled={rescanning} title="Wider" onclick={() => void nudgeScanBox(0, 0, 4, 0)}>W+</button>
              <button type="button" class="btn nudge" disabled={rescanning} title="Shorter" onclick={() => void nudgeScanBox(0, 0, 0, -4)}>H−</button>
              <button type="button" class="btn nudge" disabled={rescanning} title="Taller" onclick={() => void nudgeScanBox(0, 0, 0, 4)}>H+</button>
              <button type="button" class="btn" onclick={adjustLastScan}>
                {m.stash_scan_adjust()}
              </button>
            {/if}
            <button type="button" class="btn" onclick={() => (scanPreviewUrl = null)}>
              <Icon name="x" size={14} />
            </button>
          </div>
        </div>
        <div class="scan-preview-stage">
          <img src={scanPreviewUrl} alt={m.stash_scan_reference()} class="scan-preview-img" />
          {#each scanTarget.slots as sl, idx (`${sl.name}-${idx}`)}
            <div
              class="preview-guide"
              style:left={`${((sl.x - previewBounds.minX) / previewBounds.spanW) * 100}%`}
              style:top={`${((sl.y - previewBounds.minY) / previewBounds.spanH) * 100}%`}
              style:width={`${(sl.w / previewBounds.spanW) * 100}%`}
              style:height={`${(sl.h / previewBounds.spanH) * 100}%`}
            ></div>
          {/each}
        </div>
      </div>
    {/if}
  </div>
</div>

{#if scanOpen}
  <StashScanModal
    game={activeGame}
    tabKey={scanTarget.key}
    tabLabel={scanTarget.label}
    canvasW={scanTarget.canvasW}
    canvasH={scanTarget.canvasH}
    slots={scanTarget.slots}
    initialCanvas={scanInitialCanvas}
    onScanned={handleScanned}
    onClose={() => (scanOpen = false)}
  />
{/if}

{#if hovered}
  {const tipItem = $derived(tooltips[hovered.name])}
  {const qty = $derived(inv.items[hovered.name] ?? 0)}
  <div
    bind:this={tipEl}
    class="tooltip"
    style:left={`${tipPos.left}px`}
    style:top={`${tipPos.top}px`}
  >
    <ItemFrame
      header="NORMAL"
      lines={buildTooltipLines(hovered.name, qty, tipItem)}
      itemArt={{ game: activeGame, name: null, baseName: hovered.name, rarity: "NORMAL" }}
    />
  </div>
{/if}

<style>
  .stash-root {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px 16px;
    height: 100%;
    overflow-y: auto;
    color: var(--fg-0);
  }

  .toolbar {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 8px 12px;
    border-radius: var(--r-2, 6px);
    border: 1px solid var(--line-0);
    background: var(--bg-1);
  }

  .toolbar-group,
  .inline-form {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }

  .title {
    font-weight: 600;
    font-size: var(--fs-sm);
    color: var(--fg-0);
    margin-right: 4px;
  }

  .profile-select {
    width: 180px;
    max-width: 100%;
    height: 28px;
    font-size: var(--fs-xs);
  }

  .input,
  .btn {
    height: 28px;
    padding: 0 8px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    color: var(--fg-0);
    font-size: var(--fs-xs);
  }

  .btn {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    cursor: pointer;
  }

  .btn:hover {
    background: var(--bg-hover);
    border-color: var(--line-2);
  }

  .btn.danger:hover {
    border-color: var(--bad);
    color: var(--bad);
  }

  .input.search {
    width: 200px;
  }

  .pill {
    padding: 2px 8px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--line-0);
    background: var(--bg-2);
    color: var(--fg-2);
    font-family: var(--font-mono);
    font-size: var(--fs-2xs);
  }

  .notice {
    padding: 6px 10px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--bad);
    color: var(--bad);
    font-size: var(--fs-xs);
  }

  .pending-bar,
  .scan-info {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--warn, #e5b567);
    background: color-mix(in srgb, var(--warn, #e5b567) 10%, var(--bg-1));
    color: var(--fg-0);
    font-size: var(--fs-xs);
  }

  .scan-info {
    border-color: var(--line-1);
    background: var(--bg-2);
    color: var(--fg-2);
  }

  .btn.primary {
    border-color: var(--focus);
    background: color-mix(in srgb, var(--focus) 20%, var(--bg-2));
  }

  .tab-strip {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    border-bottom: 1px solid var(--line-0);
    padding-bottom: 6px;
  }

  .tab-btn,
  .sub-btn {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 6px 11px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--line-0);
    background: var(--bg-2);
    color: var(--fg-2);
    font-size: var(--fs-xs);
    cursor: pointer;
  }

  .tab-btn:hover,
  .sub-btn:hover {
    color: var(--fg-0);
    border-color: var(--line-1);
  }

  .tab-btn.active {
    background: var(--bg-1);
    color: var(--fg-0);
    border-color: var(--line-1);
    border-top: 2px solid var(--tab-accent);
  }

  .sub-btn.active {
    background: var(--bg-1);
    color: var(--fg-0);
    border-color: var(--line-2);
  }

  .tab-btn.has-hits,
  .sub-btn.has-hits {
    border-color: var(--focus);
    color: var(--fg-0);
    background: var(--bg-hover);
  }

  .dot {
    width: 7px;
    height: 7px;
    border-radius: 999px;
  }

  .badge {
    padding: 0 5px;
    border-radius: 3px;
    background: rgba(0, 0, 0, 0.35);
    font-family: var(--font-mono);
    font-size: 10px;
    color: var(--fg-1);
  }

  .board-shell {
    padding: 16px;
    border-radius: var(--r-2, 6px);
    border: 1px solid var(--line-0);
    background: var(--bg-1);
  }

  .canvas {
    position: relative;
    width: 100%;
    margin: 0 auto;
  }

  .subpages {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 6px;
    margin-bottom: 12px;
  }

  .legend {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 8px;
    margin-top: 14px;
    padding-top: 8px;
    border-top: 1px solid var(--line-0);
    color: var(--fg-3);
    font-size: var(--fs-2xs);
  }

  .scan-preview {
    max-width: 740px;
    margin: 12px auto 0;
    padding: 8px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--line-1);
    background: var(--bg-0);
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .scan-preview-hdr {
    display: flex;
    align-items: center;
    justify-content: space-between;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }

  .scan-preview-img {
    display: block;
    width: 100%;
    height: auto;
    border-radius: 3px;
  }

  .scan-preview-stage {
    position: relative;
    width: 100%;
  }

  .preview-guide {
    position: absolute;
    border: 1px dashed color-mix(in srgb, var(--warn, #e5b567) 80%, transparent);
    box-sizing: border-box;
    pointer-events: none;
  }

  .btn.nudge {
    padding: 0 6px;
    font-family: var(--font-mono);
  }

  .tooltip {
    position: fixed;
    z-index: 9999;
    width: max-content;
    max-width: min(480px, calc(100vw - 16px));
    pointer-events: none;
    box-shadow: var(--shadow-pop);
  }

  .tooltip :global(.frame) {
    --c-normal: #7f858e;
  }

  .tooltip :global(.head .line) {
    white-space: nowrap;
  }
</style>
