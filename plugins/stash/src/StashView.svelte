<script lang="ts">
  import { onMount } from "svelte";
  import { confirm } from "@tauri-apps/plugin-dialog";
  import { Icon, ItemFrame, MoreMenu, currentGame, m, pluginHost, type MenuItem, type TooltipLine } from "$lib/plugin-api";
  import rawSchemaPoe1 from "./stashSchemaPoe1.json";
  import rawSchemaPoe2 from "./stashSchema.json";
  import rawTooltipsPoe1 from "./stashTooltipsPoe1.json";
  import rawTooltipsPoe2 from "./stashTooltips.json";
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

  let inv = $state<StashInventory>({
    updated_epoch: 0,
    active_profile: "Default",
    profiles: { Default: { updated_epoch: 0, items: {} } },
    items: {},
  });
  let activeTabId = $state("currency");
  let activeSubpageId = $state("runes");
  let search = $state("");
  let notice = $state<string | null>(null);
  let profileMode = $state<"none" | "new" | "rename">("none");
  let profileDraft = $state("");
  let confirmReset = $state(false);
  let resetTimer: ReturnType<typeof setTimeout> | null = null;
  let pendingWrites = 0;
  let writeChain: Promise<void> = Promise.resolve();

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
  const profileNames = $derived(Object.keys(inv.profiles).sort());
  const totalTracked = $derived(Object.keys(inv.items).length);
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
    const _game = activeGame;
    hovered = null;
    profileMode = "none";
    confirmReset = false;
    if (!tabs.some((t) => t.id === activeTabId)) {
      activeTabId = tabs[0]?.id ?? "currency";
    }
    let alive = true;
    void host
      .invoke<StashInventory>("load")
      .then((loaded) => {
        if (alive) inv = loaded;
      })
      .catch((e) => {
        if (alive) notice = String(e);
      });
    return () => {
      alive = false;
    };
  });

  onMount(() => {
    const unlisten = host.listen<StashInventory>("updated", (next) => {
      if (pendingWrites === 0) inv = next;
    });
    return () => {
      if (resetTimer) clearTimeout(resetTimer);
      void unlisten.then((fn) => fn());
    };
  });

  function enqueueWrite(op: () => Promise<StashInventory>) {
    pendingWrites++;
    writeChain = writeChain
      .then(async () => {
        try {
          const saved = await op();
          if (pendingWrites === 1) inv = saved;
          notice = null;
        } catch (e) {
          notice = String(e);
        } finally {
          pendingWrites--;
        }
      });
  }

  function adjustItem(name: string, delta: number) {
    const cur = inv.items[name] ?? 0;
    const nextQty = Math.max(0, Math.min(999_999, cur + delta));
    const nextItems = { ...inv.items };
    if (nextQty === 0) delete nextItems[name];
    else nextItems[name] = nextQty;
    inv = { ...inv, items: nextItems };
    enqueueWrite(() => host.invoke<StashInventory>("adjust", { name, delta }));
  }

  function setItemQty(name: string, qty: number) {
    const nextItems = { ...inv.items };
    if (qty <= 0) delete nextItems[name];
    else nextItems[name] = qty;
    inv = { ...inv, items: nextItems };
    enqueueWrite(() => host.invoke<StashInventory>("set", { name, qty }));
  }

  async function selectProfile(name: string) {
    try {
      inv = await host.invoke<StashInventory>("select_profile", { name });
      notice = null;
    } catch (e) {
      notice = String(e);
    }
  }

  async function submitProfile(e: SubmitEvent) {
    e.preventDefault();
    const trimmed = profileDraft.trim();
    if (!trimmed) return;
    try {
      inv =
        profileMode === "new"
          ? await host.invoke<StashInventory>("create_profile", { name: trimmed })
          : await host.invoke<StashInventory>("rename_profile", {
              oldName: inv.active_profile,
              newName: trimmed,
            });
      profileMode = "none";
      profileDraft = "";
      notice = null;
    } catch (err) {
      notice = String(err);
    }
  }

  async function deleteProfile() {
    if (!(await confirm(m.stash_profile_delete_confirm({ name: inv.active_profile }), { kind: "warning" }))) return;
    try {
      inv = await host.invoke<StashInventory>("delete_profile", { name: inv.active_profile });
      notice = null;
    } catch (e) {
      notice = String(e);
    }
  }

  async function resetProfile() {
    if (!confirmReset) {
      confirmReset = true;
      if (resetTimer) clearTimeout(resetTimer);
      resetTimer = setTimeout(() => {
        confirmReset = false;
        resetTimer = null;
      }, 3000);
      return;
    }
    confirmReset = false;
    if (resetTimer) {
      clearTimeout(resetTimer);
      resetTimer = null;
    }
    try {
      inv = await host.invoke<StashInventory>("reset_profile");
      notice = null;
    } catch (e) {
      notice = String(e);
    }
  }

  function onHover(name: string | null, rect: DOMRect | null) {
    hovered = name && rect ? { name, rect } : null;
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
          onchange={(e) => void selectProfile((e.currentTarget as HTMLSelectElement).value)}
          title={m.stash_profile_select()}
        >
          {#each profileNames as p (p)}
            <option value={p}>{p}</option>
          {/each}
        </select>

        <MoreMenu label={m.stash_profile_actions()} items={profileMenu} />

        <button type="button" class="btn" class:danger={confirmReset} onclick={() => void resetProfile()}>
          {confirmReset ? m.stash_profile_reset_confirm() : m.stash_profile_reset()}
        </button>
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
    </div>

    <div class="toolbar-group">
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

  <!-- Affinity Sub-Tab Strip -->
  <div class="tab-strip">
    {#each tabs as tab (tab.id)}
      {@const names = tabNames(tab)}
      {@const ownedKinds = names.filter((n) => (inv.items[n] ?? 0) > 0).length}
      {@const matches = searchActive
        ? names.filter((n) => fuzzyMatch(search, n, tooltips[n]?.description ?? "")).length
        : 0}
      <button
        type="button"
        class="tab-btn"
        class:active={tab.id === activeTab.id}
        class:has-hits={searchActive && matches > 0}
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
      {@const cw = activeTab.canvasW ?? 900}
      {@const ch = activeTab.canvasH ?? 800}
      <div
        class="canvas"
        style:max-width={`${Math.min(Math.round(cw * 0.8), 740)}px`}
        style:aspect-ratio={`${cw} / ${ch}`}
      >
        {#each activeTab.slots ?? [] as slot, idx (`${slot.name}-${idx}`)}
          {@const matched = searchActive && fuzzyMatch(search, slot.name, tooltips[slot.name]?.description ?? "")}
          <StashSlot
            game={activeGame}
            name={slot.name}
            qty={inv.items[slot.name] ?? 0}
            highlighted={matched}
            dimmedBySearch={searchActive && !matched}
            style={`left:${(slot.x / cw) * 100}%;top:${(slot.y / ch) * 100}%;width:${(slot.w / cw) * 100}%;height:${(slot.h / ch) * 100}%`}
            onAdjust={adjustItem}
            onSetQty={setItemQty}
            {onHover}
          />
        {/each}
      </div>
    {:else}
      {@const activeSec = activeTab.sections.find((s) => s.id === activeSubpageId) ?? activeTab.sections[0]}
      <div class="subpages">
        {#each activeTab.sections as sec (sec.id)}
          {@const subOwned = sec.slots.filter((s) => (inv.items[s.name] ?? 0) > 0).length}
          {@const subMatches = searchActive
            ? sec.slots.filter((s) => fuzzyMatch(search, s.name, tooltips[s.name]?.description ?? "")).length
            : 0}
          <button
            type="button"
            class="sub-btn"
            class:active={sec.id === activeSec.id}
            class:has-hits={searchActive && subMatches > 0}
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
          {@const matched = searchActive && fuzzyMatch(search, slot.name, tooltips[slot.name]?.description ?? "")}
          <StashSlot
            game={activeGame}
            name={slot.name}
            qty={inv.items[slot.name] ?? 0}
            highlighted={matched}
            dimmedBySearch={searchActive && !matched}
            style={`left:${(slot.x / activeSec.canvasW) * 100}%;top:${(slot.y / activeSec.canvasH) * 100}%;width:${(slot.w / activeSec.canvasW) * 100}%;height:${(slot.h / activeSec.canvasH) * 100}%`}
            onAdjust={adjustItem}
            onSetQty={setItemQty}
            {onHover}
          />
        {/each}
      </div>
    {/if}

    <div class="legend">
      <span><strong>LMB</strong> +1 · <strong>RMB</strong> −1 · <strong>Wheel</strong> ±1 · <strong>Shift</strong> ±10 · <strong>Click number / Middle-click</strong> type exact</span>
      <span>{m.stash_legend_hover()}</span>
    </div>
  </div>
</div>

{#if hovered}
  {@const tipItem = tooltips[hovered.name]}
  {@const qty = inv.items[hovered.name] ?? 0}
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
