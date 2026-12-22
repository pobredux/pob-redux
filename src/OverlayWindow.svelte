<script lang="ts">
  import { onMount } from "svelte";
  import { emitTo, listen } from "@tauri-apps/api/event";
  import { getCurrentWindow } from "@tauri-apps/api/window";
  import { engine, status as engineStatus, type Tooltip as ItemTip } from "$lib/engine.svelte";
  import { build, type ViewId } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { overlays, rememberOverlayBounds } from "$lib/state/overlays.svelte";
  import { followOtherWindows } from "$lib/state/tabs.svelte";
  import { tooltip } from "$lib/state/tooltip.svelte";
  import type { Jump } from "$lib/state/ui.svelte";
  import { OVERLAY_KIND, type OverlayKind } from "$lib/window";
  import { scrollHint } from "$lib/scroll-hint";
  import { overviewData as data } from "$lib/overview/data.svelte";
  import EquipmentGrid from "$lib/components/EquipmentGrid.svelte";
  import SkillSummaryList from "$lib/components/SkillSummaryList.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import Tooltip from "$lib/components/Tooltip.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import { regexes, regexTarget } from "$lib/state/regex.svelte";
  import { m } from "$lib/paraglide/messages";

  const kind: OverlayKind = OVERLAY_KIND ?? "gear";
  const win = getCurrentWindow();
  const nativeOpacity = typeof navigator !== "undefined" && /Windows|Macintosh|Mac OS/i.test(navigator.userAgent);

  let ready = $state(false);
  let engineError = $state<string | null>(null);
  let syncError = $state<string | null>(null);
  const summary = $derived(data.summary);

  const cfg = $derived(overlays.configs[kind]);
  const hotkey = $derived(overlays.hotkey);
  const clickThroughBlocked = $derived(!hotkey && !!overlays.hotkeyErrors.clickThrough);
  const title = $derived(kind === "gear" ? m.ov_gear() : m.ov_skills());

  $effect(() => {
    const name = build.info?.name;
    win.setTitle(`${title}${name ? ` — ${name}` : ""} — PoB Redux`).catch(() => {});
  });

  $effect(() => {
    if (cfg.clickThrough) hideTip();
  });

  if (kind === "gear") data.use("gear");
  else {
    data.use("summary");
    data.useArt(null);
  }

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

  let menu = $state<{ x: number; y: number; slot: string } | null>(null);

  function openMenu(e: MouseEvent, slot: string) {
    if (cfg.clickThrough) return;
    hideTip();
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    const fromKeyboard = e.clientX === 0 && e.clientY === 0;
    menu = { x: fromKeyboard ? r.left + 8 : e.clientX, y: fromKeyboard ? r.bottom : e.clientY, slot };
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
      if (s?.state === "error" || s?.state === "stopped") {
        throw new Error(s.message || m.boot_failed());
      }
      await new Promise((r) => setTimeout(r, 100));
    }
  }

  async function closeOverlay() {
    await rememberOverlayBounds(kind);
    await overlays.close(kind);
  }

  onMount(() => {
    if (!nativeOpacity) {
      document.documentElement.style.background = "transparent";
      document.body.style.background = "transparent";
    }
    const offTips = tooltip.install();
    overlays.init();
    const offs: (() => void)[] = [];
    let boundsTimer = 0;
    const keepBounds = () => {
      clearTimeout(boundsTimer);
      boundsTimer = window.setTimeout(() => void rememberOverlayBounds(kind), 350);
    };
    void (async () => {
      try {
        offs.push(await followOtherWindows());
        offs.push(await listen("game:changed", () => location.reload()));
        offs.push(await win.onMoved(keepBounds));
        offs.push(await win.onResized(keepBounds));
        void rememberOverlayBounds(kind);
        await game.init().catch(() => {});
        await engineReady();
        await build.sync().catch((e) => (syncError = e instanceof Error ? e.message : String(e)));
        ready = true;
      } catch (e) {
        engineError = e instanceof Error ? e.message : String(e);
      }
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
  class={["shell", { locked: cfg.clickThrough }]}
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
          class={["cbtn", { on: cfg.alwaysOnTop }]}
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
          disabled={clickThroughBlocked}
          title={clickThroughBlocked ? overlays.hotkeyErrors.clickThrough ?? m.ov_overlay_lock() : hotkey ? m.ov_overlay_lock_key({ hotkey }) : m.ov_overlay_lock()}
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
    {#if engineError}
      <div class="center">
        <div class="boot err">
          <div class="label" style:color="var(--bad)">{m.boot_failed()}</div>
          <pre class="mono small selectable">{engineError}</pre>
        </div>
      </div>
    {:else if !ready || !build.loaded}
      {#if syncError}
        <div class="center">
          <div class="boot err">
            <pre class="mono small selectable">{syncError}</pre>
          </div>
        </div>
      {:else}
        <div class="dim small pad">{m.boot_engine()}</div>
      {/if}
    {:else if kind === "gear"}
      <EquipmentGrid
        slots={data.slots}
        items={data.items}
        game={game.current}
        groups={build.skills?.socketGroups ?? []}
        selectedItem={null}
        legend={false}
        framed
        weaponSet={data.weaponSet}
        weaponSetCount={data.weaponSetCount}
        weaponSetDisabled={build.busy > 0 || cfg.clickThrough}
        onweaponset={(set) => data.swapWeaponSet(set)}
        onselect={(id) => jumpTo("items", { view: "items", item: id })}
        onslotmenu={openMenu}
        onitemhover={(e, id) => showTip(e, () => engine.itemTooltip({ itemId: id, statDifferences: false }))}
        ongemhover={(e, g, i) => showTip(e, () => engine.gemTooltip(g, i))}
        onleave={hideTip}
      />
    {:else}
      <div class="skills-wrap">
        <SkillSummaryList
          rows={data.skillRows}
          groups={build.skills?.socketGroups ?? []}
          art={data.art}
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
  {#if menu}
    {const slot = $derived(menu.slot)}
    <ContextMenu
      x={menu.x}
      y={menu.y}
      label={m.items_slot_menu()}
      items={[{ label: m.items_create_regex(), onclick: () => regexes.openDialog(regexTarget(slot, data.slots)) }]}
      onclose={() => (menu = null)}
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
  .center {
    min-height: 100%;
    display: grid;
    place-items: center;
    padding: 10px;
  }
  .boot {
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 640px;
    padding: 22px 26px;
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    background: var(--bg-1);
  }
  .boot.err pre {
    margin: 0;
    white-space: pre-wrap;
    color: var(--fg-1);
    max-height: 40vh;
    overflow: auto;
  }
  .small {
    font-size: var(--fs-xs);
  }
  .skills-wrap {
    min-height: 100%;
    background: var(--bg-1);
  }
</style>
