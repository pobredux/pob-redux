<script lang="ts">
  import { onMount } from "svelte";
  import { emitTo, listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { engine, status as engineStatus, type BuildSummary, type ItemInfo, type SlotInfo, type Tooltip as ItemTip } from "$lib/engine.svelte";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { overlays, rememberOverlayBounds } from "$lib/state/overlays.svelte";
  import { followOtherWindows } from "$lib/state/tabs.svelte";
  import { tooltip } from "$lib/state/tooltip.svelte";
  import type { Jump } from "$lib/state/ui.svelte";
  import { OVERLAY_KIND, type OverlayKind } from "$lib/window";
  import { scrollHint } from "$lib/scroll-hint";
  import { stripPobText } from "$lib/pobtext";
  import { gemArtNames, skillArtUrls } from "$lib/item-art";
  import EquipmentGrid from "$lib/components/EquipmentGrid.svelte";
  import SkillSummaryList from "$lib/components/SkillSummaryList.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import Tooltip from "$lib/components/Tooltip.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";

  const kind: OverlayKind = OVERLAY_KIND ?? "gear";
  const win = getCurrentWindow();
  const nativeOpacity = typeof navigator !== "undefined" && /Windows/i.test(navigator.userAgent);

  let ready = $state(false);
  let slots = $state<SlotInfo[]>([]);
  let useSecondWeaponSet = $state(false);
  let items = $state<ItemInfo[]>([]);
  let summary = $state<BuildSummary | null>(null);
  let loadedKey = "";
  let loadSeq = 0;

  const cfg = $derived(overlays.configs[kind]);
  const hotkey = $derived(overlays.hotkey);
  const title = $derived(kind === "gear" ? m.ov_gear() : m.ov_skills());

  $effect(() => {
    const name = build.info?.name;
    win.setTitle(`${title}${name ? ` — ${name}` : ""} — PoB Redux`).catch(() => {});
  });

  $effect(() => {
    if (cfg.clickThrough) hideTip();
  });

  $effect(() => {
    const key = `${build.info?.generation}:${build.rev}`;
    if (!ready || !build.loaded || key === loadedKey) return;
    loadedKey = key;
    const seq = ++loadSeq;
    if (kind === "gear") {
      Promise.all([engine.listSlots(), engine.getItems()])
        .then(([l, i]) => {
          if (seq !== loadSeq) return;
          slots = l.slots;
          useSecondWeaponSet = l.useSecondWeaponSet;
          items = i.items;
        })
        .catch(() => {});
    } else {
      engine
        .buildSummary()
        .then((s) => {
          if (seq === loadSeq) summary = s;
        })
        .catch(() => {});
    }
  });

  async function swapWeaponSet(set: 1 | 2) {
    const prevSet = useSecondWeaponSet;
    const prevSlots = slots;
    useSecondWeaponSet = set === 2;
    slots = slots.map((s) => (s.weaponSet === 1 || s.weaponSet === 2 ? { ...s, shown: s.weaponSet === set, inactive: s.weaponSet !== set } : s));
    const res = await build.run(async () => {
      const r = await engine.setWeaponSet(set);
      slots = r.slots;
      useSecondWeaponSet = r.useSecondWeaponSet;
      return r;
    });
    if (!res) {
      useSecondWeaponSet = prevSet;
      slots = prevSlots;
    }
  }

  const ORDER: Record<string, number> = { active: 0, trigger: 1, meta: 2, persistent: 3, granted: 4 };
  const skillRows = $derived(
    (summary?.skills ?? [])
      .filter((r) => r.enabled)
      .slice()
      .sort((a, b) => Number(b.main) - Number(a.main) || ORDER[a.press] - ORDER[b.press] || a.group - b.group),
  );

  const artNames = (group: number, skill: string | null | undefined) =>
    [
      skill && stripPobText(skill),
      ...(build.skills?.socketGroups.find((g) => g.index === group)?.gems.filter((x) => !x.support).map((x) => x.nameSpec ?? x.name) ?? []),
    ].filter((x): x is string => !!x);

  let art = $state<Record<string, string>>({});

  $effect(() => {
    if (kind !== "skills") return;
    const current = game.current;
    const supportNames = skillRows.flatMap((r) =>
      (build.skills?.socketGroups.find((g) => g.index === r.group)?.gems ?? [])
        .filter((x) => x.support && x.enabled !== false)
        .flatMap((x) => gemArtNames(current, x)),
    );
    const names = [...skillRows.flatMap((r) => artNames(r.group, r.skill)), ...supportNames];
    if (!names.length) return;
    let live = true;
    skillArtUrls(current, [...new Set(names)])
      .then((urls) => live && (art = urls))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  type Anchor = { left: number; right: number; top: number; bottom: number };
  let tip = $state<{ tt: ItemTip; x: number; y: number; anchor: Anchor | null } | null>(null);
  let tipTimer = 0;
  let tipRequest = 0;

  function showTip(e: MouseEvent | FocusEvent, fetch: () => Promise<ItemTip>, anchorEl?: Element | null) {
    if (cfg.clickThrough) return;
    clearTimeout(tipTimer);
    const request = ++tipRequest;
    const cell = (anchorEl ?? (e.currentTarget as HTMLElement | null))?.getBoundingClientRect();
    const anchor: Anchor | null = cell ? { left: cell.left, right: cell.right, top: cell.top, bottom: cell.bottom } : null;
    const x = cell?.left ?? 8;
    const y = (cell?.bottom ?? 34) + 6;
    tipTimer = window.setTimeout(async () => {
      try {
        const tt = await fetch();
        if (request === tipRequest && !cfg.clickThrough) tip = { tt, x, y, anchor };
      } catch {}
    }, 120);
  }

  function hideTip() {
    tipRequest++;
    clearTimeout(tipTimer);
    tip = null;
  }

  function jumpTo(view: ViewId, jump: Jump) {
    if (cfg.clickThrough) return;
    hideTip();
    void emitTo("main", "tab:goto", { view, jump }).catch(() => {});
  }

  async function engineReady() {
    for (;;) {
      const s = await engineStatus().catch(() => null);
      if (s?.state === "ready") return;
      await new Promise((r) => setTimeout(r, 100));
    }
  }

  async function closeOverlay() {
    await rememberOverlayBounds(kind);
    await overlays.close(kind);
  }

  onMount(() => {
    const offTips = tooltip.install();
    overlays.init();
    const offs: (() => void)[] = [];
    let boundsTimer = 0;
    const keepBounds = () => {
      clearTimeout(boundsTimer);
      boundsTimer = window.setTimeout(() => void rememberOverlayBounds(kind), 350);
    };
    void (async () => {
      offs.push(await followOtherWindows());
      offs.push(await listen("game:changed", () => location.reload()));
      offs.push(await win.onMoved(keepBounds));
      offs.push(await win.onResized(keepBounds));
      void rememberOverlayBounds(kind);
      await game.init().catch(() => {});
      await engineReady();
      await build.sync().catch(() => {});
      ready = true;
    })();
    return () => {
      clearTimeout(boundsTimer);
      clearTimeout(tipTimer);
      offTips();
      for (const off of offs) off();
    };
  });
</script>

<div
  class="shell"
  class:locked={cfg.clickThrough}
  style:opacity={!nativeOpacity ? cfg.opacity : undefined}
>
  <header class="bar" data-tauri-drag-region>
    <span class="title" data-tauri-drag-region>{title}</span>
    {#if build.info?.name}
      <span class="bname dim" data-tauri-drag-region>{build.info.name}</span>
    {/if}
    {#if cfg.clickThrough}
      <span class="lockpill">
        <Icon name="lock-simple" size={10} />
        {hotkey ? `${m.ov_overlay_locked()} · ${hotkey}` : m.ov_overlay_locked()}
      </span>
    {:else}
      <div class="ctrls">
        <button
          type="button"
          class="cbtn"
          class:on={cfg.alwaysOnTop}
          aria-pressed={cfg.alwaysOnTop}
          title={m.ov_overlay_pin()}
          onclick={() => overlays.setAlwaysOnTop(kind, !cfg.alwaysOnTop)}
        >
          <Icon name="push-pin" size={11} />
        </button>
        <input
          class="opac"
          type="range"
          min="0.35"
          max="1"
          step="0.05"
          value={cfg.opacity}
          aria-label={m.ov_overlay_opacity({ pct: Math.round(cfg.opacity * 100) })}
          title={m.ov_overlay_opacity({ pct: Math.round(cfg.opacity * 100) })}
          oninput={(e) => overlays.setOpacity(kind, Number((e.currentTarget as HTMLInputElement).value))}
        />
        <button
          type="button"
          class="cbtn"
          title={hotkey ? m.ov_overlay_lock_key({ hotkey }) : m.ov_overlay_lock()}
          onclick={() => overlays.setClickThrough(kind, true)}
        >
          <Icon name="lock-simple" size={11} />
        </button>
        <button
          type="button"
          class="cbtn close"
          title={m.ov_overlay_close()}
          onclick={closeOverlay}
        >
          <Icon name="x" size={11} />
        </button>
      </div>
    {/if}
  </header>

  <div class="content scroll-hint" {@attach scrollHint}>
    {#if !ready || !build.loaded}
      <div class="dim small pad">{m.boot_engine()}</div>
    {:else if kind === "gear"}
      <EquipmentGrid
        {slots}
        {items}
        game={game.current}
        groups={build.skills?.socketGroups ?? []}
        selectedItem={null}
        legend={false}
        framed
        weaponSet={useSecondWeaponSet ? 2 : 1}
        weaponSetDisabled={build.busy > 0 || cfg.clickThrough}
        onweaponset={swapWeaponSet}
        onselect={(id) => jumpTo("items", { view: "items", item: id })}
        onitemhover={(e, id) => showTip(e, () => engine.itemTooltip({ itemId: id, statDifferences: false }))}
        ongemhover={(e, g, i) => showTip(e, () => engine.gemTooltip(g, i))}
        onleave={hideTip}
      />
    {:else}
      <div class="skills-wrap">
        <SkillSummaryList
          rows={skillRows}
          groups={build.skills?.socketGroups ?? []}
          {art}
          game={game.current}
          spirit={summary ? { used: summary.spirit - summary.spiritUnreserved, total: summary.spirit, unreserved: summary.spiritUnreserved } : null}
          compact
          onselect={(group) => jumpTo("skills", { view: "skills", group })}
          ongemhover={(e, g, i, anchor) => showTip(e, () => engine.gemTooltip(g, i), anchor)}
          onleave={hideTip}
        />
      </div>
    {/if}
  </div>

  {#if tip}
    <PobTooltip
      lines={tip.tt.lines}
      header={tip.tt.header}
      runic={tip.tt.runic}
      uniqueGem={tip.tt.uniqueGem}
      itemArt={tip.tt.itemArt}
      x={tip.x}
      y={tip.y}
      anchor={tip.anchor}
      width={420}
      topMargin={30}
      compact
    />
  {/if}
  <Tooltip />
</div>

<style>
  .shell {
    height: 100vh;
    display: flex;
    flex-direction: column;
    background: var(--bg-0);
    border: 1px solid var(--line-1);
    overflow: hidden;
  }
  .shell.locked {
    border-color: color-mix(in srgb, var(--focus) 55%, var(--line-1));
  }
  .bar {
    flex: none;
    height: 26px;
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 5px 0 9px;
    background: var(--bg-2);
    border-bottom: 1px solid var(--line-0);
    user-select: none;
  }
  .title {
    font-size: var(--fs-xs);
    font-weight: 600;
    color: var(--fg-0);
    white-space: nowrap;
  }
  .bname {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-2xs);
  }
  .lockpill {
    margin-left: auto;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    font-size: 10px;
    color: var(--focus);
    white-space: nowrap;
  }
  .ctrls {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: 3px;
  }
  .opac {
    width: 46px;
    height: 12px;
    accent-color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  .cbtn {
    width: 20px;
    height: 20px;
    padding: 0;
    display: grid;
    place-items: center;
    border: 1px solid transparent;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .cbtn:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .cbtn.on {
    color: var(--fg-0);
    background: var(--bg-3);
    border-color: var(--line-1);
  }
  .cbtn.close:hover {
    color: var(--bad);
  }
  .content {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    background: var(--bg-0);
  }
  .pad {
    padding: 10px;
  }
  .skills-wrap {
    min-height: 100%;
    background: var(--bg-1);
  }
</style>
