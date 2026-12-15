<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { onMount, untrack } from "svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { engine, graphicsInfo, poolStatus, powerScanParallel, type JewelRadius, type MasteryEffect, type NodeCompare, type NodeOption, type NodeTattoos, type PowerStat, type ItemInfo, type SocketedJewel, type Tooltip, type TreePower, type WeaponSetMode } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { moduleScope } from "$lib/state/module-scope.svelte";
  import DialogPortal from "$lib/components/DialogPortal.svelte";
  import { ui, TREE_UNALLOC, type TreeUnalloc } from "$lib/state/ui.svelte";
  import { game } from "$lib/state/game.svelte";
  import { treeArt } from "$lib/state/tree-art.svelte";
  import { ascendancyShift, withAscendancyOnHub, withDynamicNodes, withHiddenNodes, NodeIndex, type TEdge, type TreeModel, type TNode } from "$lib/tree/model";
  import { LINE, OFF_SHADE, SET_LINE, SET_PATH_LINE, SET_TINT, drawCircularAsset, jewelArt, pobColor as colorOf, timelessRings, weaponSetMap, type LineState } from "$lib/tree/art";
  import type { AssetStore } from "$lib/tree/assets";
  import { DrawList, TreeGL, cssColor, type CircleShape, type Layer, type RGBA, type SpriteOpts } from "$lib/tree/gl";
  import { loadTree, warmTreeArt, warmedFiles } from "$lib/tree/load";
  import PobText from "$lib/components/PobText.svelte";
  import PobTooltip from "$lib/components/PobTooltip.svelte";
  import NodeTooltip from "$lib/components/NodeTooltip.svelte";
  import KeywordPopup from "$lib/components/KeywordPopup.svelte";
  import { loadKeywords, type TreeKeywords } from "$lib/tree/keywords";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { treeBlockedText } from "$lib/engine-text";
  import TimelessSearch from "$lib/components/TimelessSearch.svelte";
  import TreeSpeedReport from "$lib/components/TreeSpeedReport.svelte";
  import { treeSpeed } from "$lib/state/tree-speed.svelte";
  import { SPEED_STEPS, runSpeedTest, speedReport, webglRenderer, type SpeedResult, type SpeedRig } from "$lib/tree/speed";
  import CharacterDialog from "$lib/components/CharacterDialog.svelte";
  import { classColours } from "$lib/class-colours";
  import Kbd from "$lib/components/Kbd.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import MoreMenu, { type MenuItem } from "$lib/components/MoreMenu.svelte";
  import { isTextField, modKey, osKeys, shortcutKey } from "$lib/keys";
  import { attrKeyToken, attributeFor, type Attribute } from "$lib/tree/attr-keys";
  import { buildScope, recall, remember } from "$lib/view-memory";
  import { m } from "$lib/paraglide/messages";
  import { goTo } from "$lib/state/tabs.svelte";
  import { slotLabel } from "$lib/pob-labels";
  import { recipeArt } from "$lib/item-art";
  import { zoomDelta } from "$lib/wheel-x";

  let timelessOpen = $state(false);
  let ascOpen = $state(false);
  let ascBefore: string | null = null;
  let canvas = $state<HTMLCanvasElement | null>(null);
  let wrap = $state<HTMLDivElement | null>(null);
  let barH = $state(0);
  let searchEl = $state<HTMLInputElement | null>(null);
  let model = $state.raw<TreeModel | null>(null);
  /** The static tree; `model` adds PoE1 cluster jewel subgraphs and the PoE2 in-game ascendancy layout. */
  let baseModel: TreeModel | null = null;
  let modelKey = "";
  let assets: AssetStore | null = null;
  let assetsMissing = $state(false);
  const PREVIEW_DISMISSED = "pob-redux:tree-preview-dismissed";
  let previewDismissed = $state(localStorage.getItem(PREVIEW_DISMISSED));
  const onPreview = $derived(!!build.tree && !!build.meta?.previewTreeVersions.includes(build.tree.treeVersion));
  const previewOffer = $derived.by(() => {
    const latest = build.meta?.previewTreeVersions.at(-1);
    return latest && build.tree?.treeVersion === build.meta?.latestTreeVersion && previewDismissed !== latest ? latest : null;
  });
  function dismissPreview() {
    previewDismissed = previewOffer;
    if (previewOffer) localStorage.setItem(PREVIEW_DISMISSED, previewOffer);
  }
  let index: NodeIndex | null = null;
  let loadError = $state<string | null>(null);
  let jewelRadii: JewelRadius[] = [];

  // camera: world -> screen
  let cx = 0;
  let cy = 0;
  let scale = 0.12;
  let w = $state(0);
  let h = $state(0);
  let dpr = 1;

  let hover = $state<TNode | null>(null);
  let keywords = $state<TreeKeywords | null>(null);
  let keywordsFor = "";
  let altHeld = false;
  // While Alt is held the node tip stays put and takes the pointer, so its keyword links can be reached.
  let held = $state<{ node: number; jewel: number; showJewel: boolean; top: number } | null>(null);
  type KeywordPop = { key: number; id: string; x: number; y: number; up: boolean };
  let peeks = $state<KeywordPop[]>([]);
  let pins = $state<KeywordPop[]>([]);
  let popKey = 0;
  let peekTimer = 0;
  let overCanvas = false;
  // The socketed jewel's item tooltip, shown under the node tip while its socket is hovered.
  let jewelTip = $state<Tooltip | null>(null);
  let tipEl = $state<HTMLDivElement | null>(null);
  let tipW = $state(320);
  let tipH = $state(0);
  const jewelTipW = 540;
  const tipGap = 12;
  const jewelTipCache = new Map<string, Tooltip>();
  let jewelTipRev = -1;
  $effect(() => {
    const h = hover;
    const rev = build.rev;
    if (jewelTipRev !== rev) {
      jewelTipCache.clear();
      jewelTipRev = rev;
    }
    const j = h?.kind === "socket" ? sockets.get(h.id) : undefined;
    if (!j) {
      jewelTip = null;
      return;
    }
    const key = `${rev}:${j.itemId}`;
    const cached = jewelTipCache.get(key);
    if (cached) {
      jewelTip = cached;
      return;
    }
    let live = true;
    engine
      .itemTooltip({ itemId: j.itemId })
      .then((r) => {
        jewelTipCache.set(key, r);
        if (live) jewelTip = r;
      })
      .catch(() => {
        if (live) jewelTip = null;
      });
    return () => {
      live = false;
    };
  });

  // PoB's node tooltip stat comparison: what allocating or removing the
  // hovered node does to the sidebar stats. Each one costs a recalculation,
  // so it waits for the pointer to settle and keeps what it has computed.
  let statDiff = $state<NodeCompare | null>(null);
  const statDiffCache = new Map<string, NodeCompare>();
  let statDiffRev = -1;
  $effect(() => {
    const h = hover;
    const rev = build.rev;
    const ws = wsMode;
    const path = shiftDown && trace.length ? trace.slice() : null;
    if (!ui.treeStatDiff || !h) {
      statDiff = null;
      return;
    }
    if (statDiffRev !== rev) {
      statDiffCache.clear();
      statDiffRev = rev;
    }
    const key = `${ws}:${h.id}:${path?.join(",") ?? ""}`;
    const cached = statDiffCache.get(key);
    if (cached) {
      statDiff = cached;
      return;
    }
    statDiff = null;
    let live = true;
    const timer = window.setTimeout(() => {
      engine
        .nodeCompare(h.id, { weaponSet: ws, path: path ?? undefined })
        .then((r) => {
          statDiffCache.set(key, r);
          if (live) statDiff = r;
        })
        .catch(() => {
          if (live) statDiff = null;
        });
    }, 150);
    return () => {
      live = false;
      clearTimeout(timer);
    };
  });
  // Measured after every content change, so the intrinsic-sized tip stays inside the view.
  $effect(() => {
    hover;
    statDiff;
    w;
    tipW = tipEl?.offsetWidth ?? 320;
    tipH = tipEl?.offsetHeight ?? 0;
  });
  let hoverPath = $state<Set<number>>(new Set());
  let hoverDep = $state<Set<number>>(new Set());
  let hoverCost = $state<number | null>(null);
  let hoverBlocked = $state<string | null>(null);
  let mouse = $state({ x: 0, y: 0 });
  const tipPlacement = $derived.by(() => {
    const natural = Math.max(8, Math.min(mouse.x + 18, w - tipW - 8));
    if (!jewelTip || tipW + tipGap + jewelTipW > w - 16) return { node: natural, jewel: 8, showJewel: false };

    const pairW = tipW + tipGap + jewelTipW;
    const jewelRightNode = Math.max(8, Math.min(natural, w - pairW - 8));
    const jewelLeftNode = Math.max(8 + jewelTipW + tipGap, Math.min(natural, w - tipW - 8));
    return Math.abs(jewelRightNode - natural) <= Math.abs(jewelLeftNode - natural)
      ? { node: jewelRightNode, jewel: jewelRightNode + tipW + tipGap, showJewel: true }
      : { node: jewelLeftNode, jewel: jewelLeftNode - tipGap - jewelTipW, showJewel: true };
  });
  let search = $state("");
  let matches = $state<Set<number>>(new Set());

  // follow-ups requested by the engine's click handler
  let attrMenu = $state<{ id: number; x: number; y: number } | null>(null);
  let heldAttr: 1 | 2 | 3 | null = null;
  const attrCap = (a: Attribute) => (ui.treeAttrKeys[a].find((k) => k) ?? "").toUpperCase();
  let masteryMenu = $state<{ id: number; name: string; x: number; y: number; effects: MasteryEffect[]; selected: number | null } | null>(null);
  let coinMenu = $state<{ slot: string; x: number; y: number; items: ItemInfo[]; current: number } | null>(null);
  async function openCoinMenu(slot: string, x: number, y: number) {
    const r = await engine.getItems().catch(() => null);
    coinMenu = { slot, x, y, items: (r?.items ?? []).filter((i) => i.compatibleSlots.includes(slot)), current: coinSlots.get(slot)?.itemId ?? 0 };
  }
  async function pickCoin(itemId: number) {
    if (!coinMenu) return;
    const slot = coinMenu.slot;
    coinMenu = null;
    await build.run(() => engine.equipItem(slot, itemId));
  }
  let optionMenu = $state<{ id: number; name: string; x: number; y: number; options: NodeOption[]; selected: number | null } | null>(null);
  // PoE1 tattoos replace a node's modifier; reached by right-clicking the node.
  let tattooMenu = $state<{ id: number; x: number; y: number; info: NodeTattoos } | null>(null);
  let tattooLegacy = $state(false);

  async function openTattoos(id: number, x: number, y: number) {
    try {
      const info = await engine.nodeTattoos(id, tattooLegacy);
      if (info.available) tattooMenu = { id, x, y, info };
    } catch {
      /* the node takes none */
    }
  }

  async function pickTattoo(tattoo: string | null) {
    if (!tattooMenu) return;
    const id = tattooMenu.id;
    tattooMenu = null;
    await build.run(() => engine.setNodeTattoo(id, tattoo === null ? { remove: true } : { tattoo, legacy: tattooLegacy }));
  }
  let classConfirm = $state<{ id: number; className: string; ascendClassName: string | null } | null>(null);
  let urlPanel = $state<"import" | "export" | null>(null);
  let urlDraft = $state("");
  let renaming = $state(false);
  let renameDraft = $state("");

  // node power heat map (PoB "Show Node Power")
  let powerOn = $state(false);
  let power = $state.raw<TreePower | null>(null);
  let powerStat = $state<string | null>(null);
  let powerDepth = $state<number | null>(10);
  let powerStats = $state<PowerStat[]>([]);
  let powerBusy = $state(false);
  let powerProgress = $state(0);
  let powerNote = $state("");
  let showReport = $state(false);
  let reportSort = $state<"point" | "node">("point");
  let reportAnoints = $state(false);
  let powerKey = "";
  let powerRerun = false;

  const allocated = $derived(new Set(build.tree?.allocatedNodes ?? []));
  const granted = $derived(new Map((build.tree?.grantedNodes ?? []).map((g) => [g.id, g])));
  const hoverGrant = $derived(hover ? granted.get(hover.id) : undefined);
  let hoverRecipe = $state<{ word: string; name: string; url: string | null }[] | null>(null);
  $effect(() => {
    const words = hover?.recipe;
    hoverRecipe = null;
    if (!words) return;
    let live = true;
    const g = game.isPoe2 ? "poe2" : "poe1";
    Promise.all(words.map((w) => recipeArt(g, w).then((r) => ({ word: w.replace(/Oil$/, ""), ...r })))).then((list) => {
      if (live) hoverRecipe = list;
    });
    return () => (live = false);
  });
  const weaponSets = $derived(weaponSetMap(build.tree));
  const WS_COLOUR = ["", "var(--bad)", "var(--ok)", "var(--ws3)"];
  const wsCount = $derived(build.tree?.weaponSetCount ?? 2);
  const wsMode = $derived<WeaponSetMode>(game.isPoe2 && ui.treeWeaponSet <= wsCount ? ui.treeWeaponSet : 0);
  const wsMax = $derived(build.info?.points.weaponSetMax ?? 0);
  const overrides = $derived(build.tree?.overrides ?? {});
  const coinNodes = $derived(model ? [...model.nodes.values()].filter((n) => n.coin && !n.hidden) : []);
  const coinSlots = $derived(new Map((build.tree?.coins ?? []).map((c) => [c.slot, c])));
  const coinLit = $derived(new Set(coinNodes.filter((n) => coinSlots.get(n.coin!.slot)?.shown).map((n) => n.id)));
  const sockets = $derived.by(() => {
    const out = new Map<number, SocketedJewel>((build.tree?.sockets ?? []).map((s) => [s.nodeId, s]));
    for (const n of coinNodes) {
      const c = coinSlots.get(n.coin!.slot);
      if (c?.shown && c.itemId) out.set(n.id, { nodeId: n.id, itemId: c.itemId, name: c.name ?? "", title: null, baseName: n.coin!.art, rarity: c.rarity, radiusIndex: null, radiusLabel: null, conqueror: null, radiusKeystones: null });
    }
    return out;
  });

  // spec compare overlay (green = allocate to match, red = remove to match)
  let compareIdx = $state(0);
  let compareAlloc = $state<Set<number> | null>(null);
  let compareMasteries = $state<Map<number, number>>(new Map());

  // shift-hover path tracing (PoB's trace mode)
  let shiftDown = $state(false);
  let trace = $state<number[]>([]);

  // nodes inside a socketed jewel's radius, fetched lazily per socket and radius
  const socketRadius = new Map<string, Set<number>>();
  const socketRadiusKey = (nodeId: number, radiusIndex: number) => `${model?.version ?? ""}:${nodeId}:${radiusIndex}`;
  const currentAsc = $derived(build.info?.ascendClassName && build.info.ascendClassName !== "None" ? build.info.ascendClassName : null);
  /** The ascendancy the current one's nodes are tagged with; a variant borrows those of the one it replaces. */
  const currentAscNodes = $derived(model?.classes.flatMap((c) => c.ascendancies).find((a) => a.name === currentAsc)?.replace ?? currentAsc);
  const currentClass = $derived(build.info?.className ?? null);
  const ascColour = $derived(currentAsc ? classColours(build.classes).get(currentAsc) : undefined);
  const activeSpec = $derived(build.specs.find((s) => s.active) ?? null);

  let dirty = true;
  let raf = 0;
  const invalidate = () => {
    dirty = true;
    if (!raf) raf = requestAnimationFrame(frame);
  };
  // Jewel rings turn slowly while one is on screen; a timer, not every frame.
  const animate = !window.matchMedia("(prefers-reduced-motion: reduce)").matches;
  let spinning = false;
  let spinTimer = 0;
  let ringTime = 0;
  const ringCache = new Map<string, { canvas: HTMLCanvasElement; key: string }>();

  const palette = {
    bg: "#0b0b0c",
    edge: "#2a2a30",
    edgeAlloc: "#e6e6ea",
    edgePath: "#7f9dff",
    nodeFill: "#151518",
    nodeStroke: "#3b3b44",
    nodeAlloc: "#f2f2f4",
    search: "#e7b04e",
    bad: "#f06a6a",
  };
  function readPalette() {
    const cs = getComputedStyle(wrap ?? document.documentElement);
    const v = (n: string, fb: string) => cs.getPropertyValue(n).trim() || fb;
    palette.bg = v("--bg-0", palette.bg);
    palette.edge = v("--line-2", palette.edge);
    palette.edgeAlloc = v("--fg-0", palette.edgeAlloc);
    palette.edgePath = v("--focus", palette.edgePath);
    palette.nodeFill = v("--bg-2", palette.nodeFill);
    palette.nodeStroke = v("--line-2", palette.nodeStroke);
    palette.nodeAlloc = v("--fg-0", palette.nodeAlloc);
    palette.search = v("--warn", palette.search);
    palette.bad = v("--bad", palette.bad);
  }

  function toScreen(x: number, y: number): [number, number] {
    return [(x - cx) * scale + w / 2, (y - cy) * scale + h / 2];
  }
  function toWorld(sx: number, sy: number): [number, number] {
    return [(sx - w / 2) / scale + cx, (sy - h / 2) / scale + cy];
  }

  function nodeState(n: TNode, S: Scene): "alloc" | "path" | "unalloc" {
    if (S.alloc.has(n.id) || S.granted.has(n.id) || S.coinLit.has(n.id) || S.hover?.id === n.id) return "alloc";
    if (S.path.has(n.id)) return "path";
    return "unalloc";
  }

  const HEAT_OFFENCE = [255, 92, 72];
  const HEAT_DEFENCE = [84, 140, 255];
  /** PoB's heat-map strength curve, with offence leaning red and defence blue. */
  function heatOf(id: number, S: Scene): { rgb: string; k: number } | null {
    const pwr = S.heat;
    const pw = pwr?.nodes[String(id)];
    if (!pwr || !pw) return null;
    const curve = (v: number, max: number) => Math.min(1, Math.sqrt((Math.max(v, 0) / (max || 1)) * 1.5));
    const o = pwr.stat ? curve(pw.s ?? 0, pwr.max.singleStat) : curve(pw.o ?? 0, pwr.max.offence);
    const d = pwr.stat ? 0 : curve(pw.d ?? 0, pwr.max.defence);
    const k = Math.max(o, d);
    if (k < 0.05) return null;
    const t = d / (o + d);
    const c = HEAT_OFFENCE.map((v, i) => Math.round(v + (HEAT_DEFENCE[i] - v) * t));
    return { rgb: c.join(","), k };
  }

  function drawHeat(ctx: CanvasRenderingContext2D, S: Scene, V: View) {
    const M = model;
    if (!M || !S.heat) return;
    const { tx, ty, inView, bounds } = viewMath(V);
    for (const n of nodesNear(M, bounds, Math.max(gridOf(M).reach * 2.5, 12 / scale))) {
      if (n.hidden || S.alloc.has(n.id) || S.granted.has(n.id)) continue;
      const h = heatOf(n.id, S);
      if (!h) continue;
      // A mastery's art is mostly transparent around its symbol, so it gets a halo sized to the symbol.
      const inner = (n.kind === "mastery" ? n.size.base * 0.4 : n.size.overlay || n.size.base) * scale;
      const outer = Math.max(inner * (1.5 + h.k), 5 + 6 * h.k);
      if (!inView(n.x, n.y, outer / scale)) continue;
      const sx = tx(n.x);
      const sy = ty(n.y);
      const g = ctx.createRadialGradient(sx, sy, 0, sx, sy, outer);
      g.addColorStop(0, `rgba(${h.rgb},${0.15 + 0.3 * h.k})`);
      g.addColorStop(Math.min(inner / outer, 0.75), `rgba(${h.rgb},${0.35 + 0.55 * h.k})`);
      g.addColorStop(1, `rgba(${h.rgb},0)`);
      ctx.fillStyle = g;
      ctx.fillRect(sx - outer, sy - outer, outer * 2, outer * 2);
    }
  }

  async function computePower() {
    if (powerBusy) {
      powerRerun = true;
      return;
    }
    powerBusy = true;
    powerProgress = 0;
    powerNote = "";
    try {
      let scored = false;
      try {
        // worker pool: one call, all cores; the sequential builder remains the fallback
        const st = await poolStatus();
        if (st.size > 0) {
          let settled = false;
          const r = await powerScanParallel(
            powerStat,
            powerDepth,
            (p) => (powerProgress = p),
            (partial) => {
              if (settled) return;
              power = partial;
              invalidate();
            },
          );
          settled = true;
          power = r.result;
          powerNote = m.tree_power_elapsed({ ms: Math.round(r.elapsed_ms), engines: Math.max(1, st.ready) });
          scored = true;
        }
      } catch (e) {
        console.warn("parallel power scan unavailable, using PowerBuilder", e);
      }
      if (!scored) {
        const t0 = performance.now();
        let r = await engine.treePowerStart(powerStat, powerDepth);
        while (!r.done) {
          r = await engine.treePowerStep(150);
          powerProgress = r.progress;
        }
        power = await engine.treePowerResult();
        powerNote = m.tree_power_elapsed_one({ ms: Math.round(performance.now() - t0) });
      }
      powerKey = `${powerStat}|${powerDepth}|${power!.rev}`;
    } catch (e) {
      build.error = String(e);
    } finally {
      powerBusy = false;
      invalidate();
      if (powerRerun) {
        powerRerun = false;
        computePower();
      }
    }
  }

  const reportRows = $derived.by(() => {
    if (!power || !model) return [];
    const M = model;
    const byNode = reportSort === "node";
    const listed = (n: TNode | undefined): n is TNode => !!n && (!reportAnoints || n.recipe !== null);
    if (power.stat) {
      return power.report
        .filter((r) => !r.allocated && (byNode ? r.power : r.pathPower) !== 0 && listed(M.nodes.get(r.id)))
        .sort((a, b) => (byNode ? b.power - a.power : b.pathPower - a.pathPower))
        .slice(0, 60)
        .map((r) => ({ key: `${r.id}:${r.name}`, id: r.id, name: gameLocale.passive(r.name), kind: M.nodes.get(r.id)!.kind, a: r.pathPowerStr, b: r.powerStr, dist: r.pathDist ?? 0 }));
    }
    const rows: { key: string; id: number; name: string; kind: string; a: string; b: string; dist: number; score: number }[] = [];
    for (const [id, pw] of Object.entries(power.nodes)) {
      const n = M.nodes.get(Number(id));
      if (!listed(n) || allocated.has(n.id) || n.asc) continue;
      const dist = Math.max(pw.dist ?? 1, 1);
      const per = byNode ? 1 : dist;
      const o = (pw.o ?? 0) * 100;
      const d = (pw.d ?? 0) * 100;
      if (o <= 0 && d <= 0) continue;
      rows.push({ key: id, id: n.id, name: gameLocale.passive(n.name), kind: n.kind, a: `${(o / per).toFixed(2)}%`, b: `${(d / per).toFixed(2)}%`, dist, score: (o + d) / per });
    }
    return rows.sort((x, y) => y.score - x.score).slice(0, 60);
  });

  function toggleAnoints() {
    reportAnoints = !reportAnoints;
    if (!reportAnoints) return;
    reportSort = "node";
    powerDepth = null;
  }

  let focusNode = $state<number | null>(null);
  let focusT0 = 0;
  const PULSE_WAVES = 3;
  const PULSE_GAP = 280;
  const PULSE_MS = 900;

  function jumpTo(id: number) {
    const n = model?.nodes.get(id);
    if (!n) return;
    cx = n.x;
    cy = n.y;
    if (scale < 0.2) scale = 0.25;
    focusNode = id;
    focusT0 = performance.now();
    invalidate();
  }

  function clearFocus() {
    if (focusNode === null) return;
    focusNode = null;
    invalidate();
  }

  $effect(() => {
    if (!powerOn || !showReport) untrack(clearFocus);
  });

  $effect(() => {
    const j = ui.jump;
    if (j?.view !== "tree" || !model) return;
    untrack(() => {
      ui.jump = null;
      search = j.name;
      jumpTo(j.node);
    });
  });

  /** Enter in the search box: centre on the next match, nearest first. */
  let matchCursor = -1;
  function jumpToMatch() {
    if (!model || !matches.size) return;
    const ids = [...matches].sort((a, b) => {
      const na = model!.nodes.get(a)!;
      const nb = model!.nodes.get(b)!;
      return Math.hypot(na.x - cx, na.y - cy) - Math.hypot(nb.x - cx, nb.y - cy);
    });
    matchCursor = (matchCursor + 1) % ids.length;
    jumpTo(ids[matchCursor]);
  }

  function edgeState(a: TNode, b: TNode, S: Scene): LineState {
    const aa = S.alloc.has(a.id);
    const ab = S.alloc.has(b.id);
    if (S.dep.size && S.dep.has(a.id) && S.dep.has(b.id)) return "Depend";
    if (S.cmp) {
      const ca = S.cmp.has(a.id);
      const cb = S.cmp.has(b.id);
      if (ca && cb && !(aa && ab)) return "CompareGain";
      if (aa && ab && !(ca && cb)) return "CompareLoss";
    }
    const sa = S.ws.get(a.id) ?? 0;
    const sb = S.ws.get(b.id) ?? 0;
    if (promoted(a, S) && promoted(b, S)) return "Intermediate";
    if (aa && ab && (sa === 0 || sb === 0 || sa === sb)) {
      return SET_LINE[a.asc ? 0 : sa || sb];
    }
    if (S.path.size) {
      const q = (n: TNode, s: number) => n.id === S.hover?.id || S.path.has(n.id) || (S.alloc.has(n.id) && (s === 0 || s === S.mode));
      if (q(a, sa) && q(b, sb)) return SET_PATH_LINE[a.asc ? 0 : S.mode];
    }
    return "Normal";
  }

  /** A weapon set node that the hovered main tree allocation would move into the main tree. */
  function promoted(n: TNode, S: Scene): boolean {
    return S.mode === 0 && S.hover !== null && !S.alloc.has(S.hover.id) && S.path.has(n.id) && S.alloc.has(n.id) && S.ws.has(n.id);
  }

  const OTHER_SET_ALPHA = 0.3;
  /** With a weapon set chosen, a node allocated in another set. */
  function otherSet(id: number, S: Scene): boolean {
    return S.mode !== 0 && (S.ws.get(id) ?? S.mode) !== S.mode;
  }

  let levelDraft = $state("");
  $effect(() => {
    if (build.info) levelDraft = String(build.info.level);
  });
  function commitLevel() {
    const n = Number(levelDraft);
    if (build.info && Number.isFinite(n) && n !== build.info.level) build.setLevel(n);
  }

  const specMenu = $derived<MenuItem[]>([
    { label: m.tree_new_title(), onclick: () => build.createSpec() },
    { label: m.tree_copy_title(), onclick: () => build.copySpec() },
    {
      label: m.tree_rename_title(),
      onclick: () => {
        renameDraft = activeSpec?.title ?? "";
        renaming = true;
      },
    },
    { label: m.tree_delete_title(), danger: true, disabled: build.specs.length <= 1, onclick: () => activeSpec && build.deleteSpec(activeSpec.index) },
  ]);
  const linkMenu = $derived<MenuItem[]>([
    {
      label: m.tree_import_link(),
      onclick: () => {
        urlPanel = urlPanel === "import" ? null : "import";
        urlDraft = "";
      },
    },
    { label: m.tree_export_link(), onclick: exportUrl },
  ]);

  /** The weapon set whose colour a node's frame takes (PassiveTreeView's allocModeColor), or 0. */
  function tintFor(n: TNode, S: Scene): number {
    if (S.heat || S.cmp || n.kind === "socket") return 0;
    if (S.path.has(n.id) && !S.alloc.has(n.id)) return n.asc || n.kind === "keystone" ? 0 : S.mode;
    return promoted(n, S) ? 0 : (S.ws.get(n.id) ?? 0);
  }

  function iconFor(n: TNode, S: Scene, isAlloc = false): string {
    return (S.ovAny ? S.ov[String(n.id)]?.icon : undefined) ?? ((isAlloc && n.activeIcon) || n.icon);
  }

  function frameFor(n: TNode, S: Scene, st: "alloc" | "path" | "unalloc"): string | null {
    const ov = S.ovAny ? S.ov[String(n.id)]?.overlay : undefined;
    return ov?.[st] ?? n.overlay?.[st] ?? null;
  }

  // Everything a frame reads from reactive state, read once: a signal read
  // per node per frame was a fifth of the frame time.
  interface Scene {
    alloc: Set<number>;
    granted: Map<number, unknown>;
    ws: Map<number, number>;
    mode: WeaponSetMode;
    ov: typeof overrides;
    ovAny: boolean;
    sockets: typeof sockets;
    coinLit: Set<number>;
    asc: string | null;
    ascNodes: string | null;
    cls: string | null;
    hover: TNode | null;
    path: Set<number>;
    dep: Set<number>;
    match: Set<number>;
    cmp: Set<number> | null;
    heat: TreePower | null;
    radii: JewelRadius[];
    unalloc: number;
  }
  interface View {
    cx: number;
    cy: number;
    w: number;
    h: number;
  }
  const NO_IDS: Set<number> = new Set();
  let ovPlain: { from: unknown; copy: typeof overrides; any: boolean } = { from: null, copy: {}, any: false };
  function scene(): Scene {
    const ov = overrides;
    if (ovPlain.from !== ov) {
      const any = Object.keys(ov).length > 0;
      ovPlain = { from: ov, copy: any ? { ...ov } : ov, any };
    }
    return {
      alloc: allocated,
      granted,
      ws: weaponSets,
      mode: wsMode,
      ov: ovPlain.copy,
      ovAny: ovPlain.any,
      sockets,
      coinLit,
      asc: currentAsc,
      ascNodes: currentAscNodes,
      cls: currentClass,
      hover,
      path: hoverPath,
      dep: hoverDep,
      match: matches,
      cmp: compareAlloc,
      heat: powerOn && power !== null ? power : null,
      radii: jewelRadii,
      unalloc: powerOn ? 1 : UNALLOC_ALPHA[ui.treeUnalloc],
    };
  }
  const UNALLOC_ALPHA: Record<TreeUnalloc, number> = { show: 1, fade: 0.25, hide: 0 };
  const UNALLOC_LABEL: Record<TreeUnalloc, () => string> = { show: m.tree_unalloc_show, fade: m.tree_unalloc_fade, hide: m.tree_unalloc_hide };
  function kept(id: number, S: Scene): boolean {
    return S.alloc.has(id) || S.granted.has(id) || S.coinLit.has(id) || (S.cmp?.has(id) ?? false);
  }
  function keptGroups(M: TreeModel, S: Scene): Set<number> {
    const out = new Set<number>();
    for (const ids of [S.alloc, S.granted.keys(), S.cmp ?? []]) {
      for (const id of ids) {
        const n = M.nodes.get(id);
        if (n) out.add(n.group);
      }
    }
    return out;
  }
  /** The scene as it looks with nothing hovered, which is what the tiles hold. */
  function baseScene(S: Scene): Scene {
    if (S.hover === null && S.path.size === 0 && S.dep.size === 0) return S;
    return { ...S, hover: null, path: NO_IDS, dep: NO_IDS };
  }
  function viewMath(V: View) {
    // Room for strokes, dot rings and the highlight rings drawn outside a node's art.
    const margin = 10;
    const minX = V.cx - (V.w / 2 + margin) / scale;
    const maxX = V.cx + (V.w / 2 + margin) / scale;
    const minY = V.cy - (V.h / 2 + margin) / scale;
    const maxY = V.cy + (V.h / 2 + margin) / scale;
    const ox = V.w / 2 - V.cx * scale;
    const oy = V.h / 2 - V.cy * scale;
    return {
      tx: (x: number) => x * scale + ox,
      ty: (y: number) => y * scale + oy,
      toScreen: (x: number, y: number): [number, number] => [x * scale + ox, y * scale + oy],
      /** Whether anything within `r` tree units of (x, y) is on screen. */
      inView: (x: number, y: number, r = 0) => x >= minX - r && x <= maxX + r && y >= minY - r && y <= maxY + r,
      boxInView: (b: TEdge["box"]) => b[2] >= minX && b[0] <= maxX && b[3] >= minY && b[1] <= maxY,
      bounds: [minX, maxX, minY, maxY] as [number, number, number, number],
    };
  }
  /** How far a node's art, dot and outline rings reach, in tree units. */
  function nodeReach(n: TNode): number {
    return Math.max(n.size.base, n.size.overlay, n.r, 30);
  }

  // The tree without hover decoration lives in tiles; anything in the key changes the picture.
  interface Tile {
    i: number;
    j: number;
    below: HTMLCanvasElement;
    nodes: HTMLCanvasElement;
    gen: number;
  }
  interface TileSet {
    scale: number;
    dpr: number;
    key: unknown[];
    tiles: Map<string, Tile>;
  }
  const TILE = 256;
  // Tiles that something else can stand in for wait for a frame with time left; nothing moves once input stops.
  const TILE_BUDGET = { busy: 6, idle: 12 };
  let tileSet: TileSet | null = null;
  let fallbackSet: TileSet | null = null;
  // The whole tree, small, so whatever a zoom reveals has a stand-in at once.
  let overviewSet: TileSet | null = null;
  let overviewReady = false;
  const OVERVIEW_PX = 1024;
  const spare: { below: HTMLCanvasElement; nodes: HTMLCanvasElement }[] = [];
  let assetsGen = 0;
  let zooming = false;
  let zoomTimer = 0;
  let zoomAt: [number, number] | null = null;
  // Blitting tiles magnified past this looks soft, so they are redrawn.
  const ZOOM_BAND = 1.7;
  function layerKey(S: Scene): unknown[] {
    return [dpr, model, S.alloc, S.granted, S.ws, S.mode, overrides, S.sockets, S.coinLit, S.asc, S.cls, S.cmp, S.heat, S.unalloc];
  }
  // Zooming back by the same steps lands a rounding error away from the scale the old tiles were drawn at.
  function snapScale(s: number): number {
    for (const set of [tileSet, fallbackSet]) if (set && Math.abs(set.scale / s - 1) < 1e-9) return set.scale;
    return s;
  }
  function dropSet(set: TileSet | null) {
    if (!set) return;
    for (const t of set.tiles.values()) {
      if (spare.length < 64) spare.push({ below: t.below, nodes: t.nodes });
    }
    set.tiles.clear();
  }
  function tileCanvas(): HTMLCanvasElement {
    const c = document.createElement("canvas");
    c.width = TILE;
    c.height = TILE;
    return c;
  }
  function tileRange(set: TileSet, V: View, ring = 0) {
    const tw = TILE / set.dpr / set.scale;
    const hw = V.w / 2 / scale;
    const hh = V.h / 2 / scale;
    return {
      i0: Math.floor((V.cx - hw) / tw) - ring,
      i1: Math.floor((V.cx + hw) / tw) + ring,
      j0: Math.floor((V.cy - hh) / tw) - ring,
      j1: Math.floor((V.cy + hh) / tw) + ring,
    };
  }
  function renderTile(set: TileSet, i: number, j: number, S: Scene) {
    const key = `${i},${j}`;
    let t = set.tiles.get(key);
    if (!t) {
      const pair = spare.pop() ?? { below: tileCanvas(), nodes: tileCanvas() };
      t = { i, j, below: pair.below, nodes: pair.nodes, gen: -1 };
      set.tiles.set(key, t);
    }
    const css = TILE / set.dpr;
    const tw = css / set.scale;
    const V: View = { cx: (i + 0.5) * tw, cy: (j + 0.5) * tw, w: css, h: css };
    const B = baseScene(S);
    const live = scale;
    scale = set.scale;
    const below = t.below.getContext("2d", { alpha: false })!;
    below.setTransform(set.dpr, 0, 0, set.dpr, 0, 0);
    drawBelow(below, B, V, i * css, j * css);
    const nodes = t.nodes.getContext("2d")!;
    nodes.setTransform(1, 0, 0, 1, 0, 0);
    nodes.clearRect(0, 0, TILE, TILE);
    nodes.setTransform(set.dpr, 0, 0, set.dpr, 0, 0);
    drawNodes(nodes, B, V);
    scale = live;
    t.gen = assetsGen;
  }
  function covers(F: TileSet, T: TileSet, i: number, j: number): boolean {
    const tw = TILE / T.dpr / T.scale;
    const fw = TILE / F.dpr / F.scale;
    for (let fj = Math.floor((j * tw) / fw); fj * fw < (j + 1) * tw; fj++) {
      for (let fi = Math.floor((i * tw) / fw); fi * fw < (i + 1) * tw; fi++) {
        if (!F.tiles.has(`${fi},${fj}`)) return false;
      }
    }
    return true;
  }
  function coverage(set: TileSet, V: View): number {
    const r = tileRange(set, V);
    let have = 0;
    for (let j = r.j0; j <= r.j1; j++) for (let i = r.i0; i <= r.i1; i++) if (set.tiles.has(`${i},${j}`)) have++;
    return have / ((r.i1 - r.i0 + 1) * (r.j1 - r.j0 + 1));
  }
  // Rounded so neighbouring tiles share an edge and no seam shows.
  function tileRect(set: TileSet, V: View, i: number, j: number): [number, number, number, number] {
    const tw = TILE / set.dpr / set.scale;
    const sx = (x: number) => Math.round(((x - V.cx) * scale + V.w / 2) * dpr) / dpr;
    const sy = (y: number) => Math.round(((y - V.cy) * scale + V.h / 2) * dpr) / dpr;
    const x0 = sx(i * tw);
    const y0 = sy(j * tw);
    return [x0, y0, sx((i + 1) * tw) - x0, sy((j + 1) * tw) - y0];
  }
  function blitTiles(ctx: CanvasRenderingContext2D, set: TileSet, V: View, which: "below" | "nodes") {
    const r = tileRange(set, V);
    for (let j = r.j0; j <= r.j1; j++) {
      for (let i = r.i0; i <= r.i1; i++) {
        const t = set.tiles.get(`${i},${j}`);
        if (!t) continue;
        const [x, y, tw, th] = tileRect(set, V, i, j);
        ctx.drawImage(t[which], x, y, tw, th);
      }
    }
  }
  /** True when tiles are still waiting for a later frame. */
  function updateTiles(S: Scene, V: View): boolean {
    const key = layerKey(S);
    const T0 = tileSet;
    if (!T0 || T0.key.length !== key.length || T0.key.some((v, i) => v !== key[i])) {
      dropSet(tileSet);
      dropSet(fallbackSet);
      dropSet(overviewSet);
      fallbackSet = null;
      overviewSet = null;
      overviewReady = false;
      tileSet = { scale, dpr, key, tiles: new Map() };
    } else if (T0.scale !== scale) {
      const z = scale / T0.scale;
      if (!zooming || z < 1 / ZOOM_BAND || z > ZOOM_BAND) {
        if (fallbackSet?.scale === scale) {
          tileSet = fallbackSet;
          fallbackSet = T0;
        } else {
          if (fallbackSet && coverage(fallbackSet, V) > coverage(T0, V)) {
            dropSet(T0);
          } else {
            dropSet(fallbackSet);
            fallbackSet = T0;
          }
          tileSet = { scale, dpr, key, tiles: new Map() };
        }
      }
    }
    const T = tileSet!;
    const r = tileRange(T, V);
    const deadline = performance.now() + (zooming || drag?.moved ? TILE_BUDGET.busy : TILE_BUDGET.idle);
    const late: [number, number][] = [];
    for (let j = r.j0; j <= r.j1; j++) {
      for (let i = r.i0; i <= r.i1; i++) {
        const t = T.tiles.get(`${i},${j}`);
        if (t) {
          if (t.gen !== assetsGen) late.push([i, j]);
        } else if (overviewReady || (fallbackSet && covers(fallbackSet, T, i, j))) {
          late.push([i, j]);
        } else {
          renderTile(T, i, j, S);
        }
      }
    }
    const tw = TILE / T.dpr / T.scale;
    const [fx, fy] = zoomAt ?? [V.cx, V.cy];
    const away = ([i, j]: [number, number]) => ((i + 0.5) * tw - fx) ** 2 + ((j + 0.5) * tw - fy) ** 2;
    late.sort((a, b) => away(a) - away(b));
    let left = false;
    for (const [i, j] of late) {
      if (performance.now() > deadline) {
        left = true;
        break;
      }
      renderTile(T, i, j, S);
    }
    const ring = tileRange(T, V, 1);
    if (!left && T.scale === scale) {
      ahead: for (let j = ring.j0; j <= ring.j1; j++) {
        for (let i = ring.i0; i <= ring.i1; i++) {
          const t = T.tiles.get(`${i},${j}`);
          if (t && t.gen === assetsGen) continue;
          if (performance.now() > deadline) {
            left = true;
            break ahead;
          }
          renderTile(T, i, j, S);
        }
      }
    }
    if (!left) {
      const b = model!.bounds;
      overviewSet ??= { scale: OVERVIEW_PX / dpr / Math.max(b.maxX - b.minX, b.maxY - b.minY), dpr, key, tiles: new Map() };
      const O = overviewSet;
      const ow = TILE / O.dpr / O.scale;
      const [i0, i1, j0, j1] = [Math.floor(b.minX / ow), Math.floor(b.maxX / ow), Math.floor(b.minY / ow), Math.floor(b.maxY / ow)];
      whole: for (let j = j0; j <= j1; j++) {
        for (let i = i0; i <= i1; i++) {
          const t = O.tiles.get(`${i},${j}`);
          if (t && t.gen === assetsGen) continue;
          if (performance.now() > deadline) {
            left = true;
            break whole;
          }
          renderTile(O, i, j, S);
        }
      }
      overviewReady = O.tiles.size === (i1 - i0 + 1) * (j1 - j0 + 1);
    }
    const keep = (ring.i1 - ring.i0 + 1) * (ring.j1 - ring.j0 + 1) + 12;
    if (T.scale === scale && T.tiles.size > keep) {
      // From the ring's edge: by distance from its centre, a wide ring evicts its own corners and redraws them every frame.
      const beyond = (t: Tile) => Math.hypot(Math.max(ring.i0 - t.i, 0, t.i - ring.i1), Math.max(ring.j0 - t.j, 0, t.j - ring.j1));
      const far = [...T.tiles.entries()].sort(([, a], [, b]) => beyond(b) - beyond(a));
      for (const [k, t] of far.slice(0, T.tiles.size - keep)) {
        T.tiles.delete(k);
        if (spare.length < 64) spare.push({ below: t.below, nodes: t.nodes });
      }
    }
    return left;
  }

  let probe: { ms: number; frames: number } | null = null;
  function frame() {
    if (!probe) return paint();
    const t0 = performance.now();
    paint();
    probe.ms += performance.now() - t0;
    probe.frames++;
  }

  let overlayDirty = false;
  function paint() {
    raf = 0;
    if (!dirty || !canvas || !model) return;
    dirty = false;
    spinning = false;
    queueMicrotask(() => {
      if (!spinning || !animate || spinTimer || drag?.moved || zooming || document.hidden) return;
      spinTimer = window.setTimeout(() => {
        spinTimer = 0;
        if (!document.hidden) invalidate();
      }, 50);
    });
    if (gl === undefined) startGL();
    const ctx = canvas.getContext("2d", { alpha: gl !== null })!;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    const S = scene();
    if (gl && assets) {
      const V: View = { cx, cy, w, h };
      syncGL(gl, S);
      const { inView } = viewMath(V);
      spinning = glSpinRings.some((r) => inView(r.x, r.y, r.rad.outer));
      const uploading = gl.draw({ cx, cy, scale, w, h, dpr }, cssColor(palette.bg));
      const hasFocus = focusNode !== null && model.nodes.has(focusNode);
      if (overlayDirty || hasFocus) ctx.clearRect(0, 0, w, h);
      const pulsing = hasFocus ? drawFocus(ctx, V) : false;
      overlayDirty = hasFocus;
      if (pulsing || uploading) invalidate();
      return;
    }
    overlayDirty = true;
    // Snapped to device pixels so tiles at the view's scale blit unscaled.
    let V: View = { cx, cy, w, h };
    if (!zooming) {
      const ox = Math.round((w / 2 - cx * scale) * dpr) / dpr;
      const oy = Math.round((h / 2 - cy * scale) * dpr) / dpr;
      V = { cx: (w / 2 - ox) / scale, cy: (h / 2 - oy) / scale, w, h };
    }
    const more = updateTiles(S, V);
    const T = tileSet!;
    const F = fallbackSet;
    const O = overviewReady ? overviewSet : null;
    const holes: [number, number, number, number][] = [];
    if (F || O) {
      const r = tileRange(T, V);
      for (let j = r.j0; j <= r.j1; j++) for (let i = r.i0; i <= r.i1; i++) if (!T.tiles.has(`${i},${j}`)) holes.push(tileRect(T, V, i, j));
    }
    const standIn = (which: "below" | "nodes") => {
      if (!holes.length) return;
      ctx.save();
      ctx.beginPath();
      for (const [x, y, rw, rh] of holes) ctx.rect(x, y, rw, rh);
      ctx.clip();
      if (O) blitTiles(ctx, O, V, which);
      if (F) blitTiles(ctx, F, V, which);
      ctx.restore();
    };
    const H = hoverParts(S, V);
    ctx.fillStyle = palette.bg;
    ctx.fillRect(0, 0, w, h);
    standIn("below");
    blitTiles(ctx, T, V, "below");
    if (H) drawHoverEdges(ctx, V, H);
    standIn("nodes");
    blitTiles(ctx, T, V, "nodes");
    if (H) drawHoverNodes(ctx, S, V, H);
    drawMarks(ctx, S, V);
    drawRings(ctx, S, V);
    const pulsing = drawFocus(ctx, V);
    if (more || pulsing) invalidate();
  }

  // Undefined until the first frame tries WebGL2; null means the canvas tiles draw instead.
  let gl: TreeGL | null | undefined;
  let glCanvas = $state<HTMLCanvasElement | null>(null);
  let glActive = $state(false);
  let glModel: TreeModel | null = null;
  let glArt: AssetStore | null = null;
  let glKey: unknown[] | null = null;
  let glHoverKey: unknown[] | null = null;
  let glMarkKey: unknown[] | null = null;
  let glRingKey: unknown[] | null = null;
  let glSpinRings: RingDraw[] = [];
  let edgeIds: { model: TreeModel; map: Map<TEdge, number> } | null = null;
  const EVERYWHERE: View = { cx: 0, cy: 0, w: 1e12, h: 1e12 };
  const EFFECT_SCALE = 0.045;

  let gpuWarmTimer = 0;
  let gpuWarmIdle = 0;
  let gpuWarmPolls = 0;
  let unmounted = false;

  function cancelGpuWarm() {
    if (gpuWarmTimer) {
      clearTimeout(gpuWarmTimer);
      gpuWarmTimer = 0;
    }
    if (gpuWarmIdle) {
      const cic = (window as unknown as { cancelIdleCallback?: (id: number) => void }).cancelIdleCallback;
      cic?.(gpuWarmIdle);
      gpuWarmIdle = 0;
    }
  }

  function scheduleGpuWarm(delay = 80) {
    if (unmounted || gpuWarmTimer || gpuWarmIdle || !gl || gl.lost || !assets) return;
    if (treeArt.busy) {
      void treeArt.settled().then(() => scheduleGpuWarm(80));
      return;
    }
    if (treeArt.status?.state === "failed") return;
    const run = () => {
      gpuWarmTimer = 0;
      gpuWarmIdle = 0;
      if (unmounted || !gl || gl.lost || !assets) return;
      if (document.hidden || drag?.moved || zooming || speedAbort) {
        scheduleGpuWarm(250);
        return;
      }
      const files = warmedFiles(assets);
      if (!files.length) return;
      const ready: (ImageBitmap | HTMLImageElement)[] = [];
      let decoding = false;
      for (const f of files) {
        const img = assets.loaded(f);
        if (img) ready.push(img);
        else if (!assets.hasFailed(f)) decoding = true;
      }
      const more = ready.length > 0 && gl.warm(ready, 3);
      if (more) {
        gpuWarmPolls = 0;
        scheduleGpuWarm(24);
      } else if (decoding && ++gpuWarmPolls < 60) {
        scheduleGpuWarm(150);
      }
    };
    const ric = (window as unknown as { requestIdleCallback?: (cb: () => void, opts?: { timeout: number }) => number }).requestIdleCallback;
    if (delay <= 24 && typeof ric === "function") {
      gpuWarmIdle = ric(run, { timeout: 120 });
    } else {
      gpuWarmTimer = window.setTimeout(run, delay);
    }
  }

  function startGL() {
    cancelGpuWarm();
    gpuWarmPolls = 0;
    gl =
      glCanvas && ui.treeGpu
        ? TreeGL.create(
            glCanvas,
            (file, fmax, maxDim) => assets?.sheet(file, fmax, maxDim) ?? null,
            () => {
              cancelGpuWarm();
              gl = null;
              glActive = false;
              invalidate();
            },
          )
        : null;
    glActive = gl !== null;
    if (glActive) {
      spare.length = 0;
      scheduleGpuWarm();
    }
    resize();
  }

  let gpuChosen = ui.treeGpu;
  $effect(() => {
    if (ui.treeGpu === gpuChosen) return;
    gpuChosen = ui.treeGpu;
    cancelGpuWarm();
    gl?.destroy();
    gl = undefined;
    glActive = false;
    glModel = null;
    glArt = null;
    glKey = null;
    glHoverKey = null;
    glMarkKey = null;
    glRingKey = null;
    dropSet(tileSet);
    dropSet(fallbackSet);
    dropSet(overviewSet);
    spare.length = 0;
    tileSet = fallbackSet = overviewSet = null;
    overviewReady = false;
    invalidate();
  });

  function syncGL(G: TreeGL, S: Scene) {
    const M = model!;
    if (glArt !== assets) {
      cancelGpuWarm();
      gpuWarmPolls = 0;
      G.dropTextures();
      glArt = assets;
      glKey = null;
      scheduleGpuWarm();
    }
    if (glModel !== M) {
      G.setModel(M);
      glModel = M;
      glKey = null;
    }
    const key = layerKey(S);
    if (!glKey || glKey.length !== key.length || glKey.some((v, i) => v !== key[i])) {
      const B = baseScene(S);
      G.set("below", glBelow(B));
      G.set("nodes", glNodes(B));
      glKey = key;
      glHoverKey = null;
      glMarkKey = null;
      glRingKey = null;
    }
    const hoverJewel = S.hover?.kind === "socket" ? S.sockets.get(S.hover.id) : undefined;
    const hk = [S.hover, S.path, S.dep, hoverJewel?.radiusIndex ? socketRadius.get(socketRadiusKey(S.hover!.id, hoverJewel.radiusIndex)) : undefined];
    if (!glHoverKey || hk.some((v, i) => v !== glHoverKey![i])) {
      const H = hoverParts(S, EVERYWHERE);
      G.set("hoverBelow", H ? glHoverBelow(H) : null);
      G.set("hoverNodes", H ? glHoverNodes(S, H) : null);
      glHoverKey = hk;
    }
    const mk = [S.match];
    if (!glMarkKey || mk.some((v, i) => v !== glMarkKey![i])) {
      const sets = markPlan(S);
      G.set("marks", sets.length ? glMarks(sets) : null);
      glMarkKey = mk;
    }
    const t = ringAngle();
    const rk = [S.hover, S.radii, assetsGen, glSpinRings.length ? t : 0];
    if (!glRingKey || rk.some((v, i) => v !== glRingKey![i])) {
      const rings = ringPlan(S);
      glSpinRings = rings.filter(glRingArt);
      G.set("rings", rings.length ? glRings(rings, t) : null);
      glRingKey = rk;
    }
  }

  function glPut(l: Layer, name: string | null | undefined, x: number, y: number, hw: number, hh: number, o?: SpriteOpts, disabled = false) {
    const r = name ? assets?.rect(name, disabled) : undefined;
    if (r) l.sprite(r.file, r, x, y, hw, hh, o);
  }
  function glRound(l: Layer, name: string, x: number, y: number, half: number, disabled: boolean, o: SpriteOpts) {
    const r = assets?.rect(name, disabled);
    if (r) l.sprite(r.file, r, x, y, half, half, { ...o, circle: !r.round });
  }
  const glDot = (size: number): CircleShape => ({ r: size * 0.75, min: 0.5, w: size * 0.5, wMin: 0.7 });
  const withAlpha = (c: RGBA, a: number): RGBA => [c[0], c[1], c[2], c[3] * a];
  function glEdgeId(M: TreeModel, e: TEdge): number {
    if (edgeIds?.model !== M) edgeIds = { model: M, map: new Map(M.edges.map((x, i) => [x, i])) };
    return edgeIds.map.get(e) ?? -1;
  }
  function glEdges(l: Layer, buckets: number[][], k = 1) {
    for (let i = 0; i < EDGE_ORDER.length; i++) {
      for (let d = 1; d >= 0; d--) {
        const style = LINE[EDGE_ORDER[i]];
        const a = (d === 1 ? 0.45 : 1) * k;
        l.edges(buckets[i * 2 + d], [
          { color: withAlpha(cssColor(style.outer), a), w: style.ow, min: 1.2 },
          { color: withAlpha(cssColor(style.inner), a), w: style.iw, min: 0.6 },
        ]);
      }
    }
  }

  function glBelow(S: Scene): DrawList {
    const M = model!;
    const A = assets!;
    const list = new DrawList();
    const back = A.rect("Background2");
    if (back) list.layer().backdrop(back.file, back, 100);
    if (M.poe1) {
      const [area, groups, starts] = [list.layer(), list.layer(), list.layer()];
      const art = (l: Layer, name: string, x: number, y: number, mirrored = false, alpha = 1) => {
        const r = name && alpha > 0 ? A.rect(name) : undefined;
        if (!r) return;
        const hw = r.ow * 1.33;
        const hh = r.oh * 1.33;
        if (!(mirrored && r.oh * 1.5 < r.ow)) return l.sprite(r.file, r, x, y, hw, hh, { alpha });
        l.sprite(r.file, r, x, y - hh, hw, hh, { alpha });
        l.sprite(r.file, r, x, y + hh, hw, hh, { flipY: true, alpha });
      };
      const cls = M.classes.find((c) => c.name === S.cls);
      if (cls?.area) art(area, cls.area.bg, cls.area.x, cls.area.y);
      const live = S.unalloc < 1 ? keptGroups(M, S) : null;
      for (const g of M.groups) art(groups, g.bg, g.x, g.y, g.mirrored, !live || g.group < 0 || live.has(g.group) ? 1 : S.unalloc);
      for (const c of M.classes) if (c.name !== S.cls && c.startNode != null) art(starts, "PSStartNodeBackgroundInactive", c.bgX, c.bgY, false, S.unalloc);
    }
    const [hub, active, ring, ascs] = [list.layer(), list.layer(), list.layer(), list.layer()];
    const cls = M.classes.find((c) => c.name === S.cls);
    if (cls && cls.bg) {
      const ascBg = S.asc && cls.hubAsc ? cls.ascendancies.find((a) => a.name === S.asc)?.bg : null;
      glPut(hub, ascBg ?? cls.bg, cls.bgX, cls.bgY, cls.bgHalf, cls.bgHalf);
      const start = cls.startNode != null ? M.nodes.get(cls.startNode) : null;
      if (start) glPut(active, "BGTreeActive", cls.bgX, cls.bgY, cls.activeHalf, cls.activeHalf, { rot: Math.PI / 2 + Math.atan2(start.y - cls.bgY, start.x - cls.bgX) });
      glPut(ring, "BGTree", cls.bgX, cls.bgY, cls.ringHalf, cls.ringHalf);
    }
    const curAscId = M.classes.flatMap((c) => c.ascendancies).find((a) => a.name === S.asc)?.id ?? S.asc;
    for (const c of M.ascOnHub ? [] : M.classes) {
      for (const a of c.ascendancies) {
        if (a.replaceBy && (a.replaceBy === curAscId || a.replaceBy === S.asc)) continue;
        if (a.replace && a.name !== S.asc && a.id !== curAscId) continue;
        const alpha = a.name === S.asc ? 1 : 0.45 * S.unalloc;
        if (alpha > 0) glPut(ascs, a.bg, a.x, a.y, a.half, a.half, { alpha });
      }
    }
    if (S.heat === null) {
      const glow = list.layer();
      for (const n of M.nodes.values()) {
        if (n.hidden || n.kind === "classStart" || n.kind === "onlyImage") continue;
        const ov = S.ovAny ? S.ov[String(n.id)] : undefined;
        const effect = ov?.effect ?? n.effect;
        if (!effect) continue;
        let reach = n.size.effect;
        if (ov?.effect) {
          const r = A.rect(ov.effect);
          if (!r) continue;
          reach = r.ow * (M.poe1 ? 1.33 : 1);
        } else if (reach <= 0) continue;
        const lit = (!!ov?.effect && ov.effect !== n.effect) || S.alloc.has(n.id) || S.granted.has(n.id) || S.path.has(n.id);
        const dimAsc = n.asc !== null && n.asc !== S.ascNodes;
        const alpha = (lit ? 1 : 0.15 * S.unalloc) * (dimAsc ? 0.6 : 1) * (otherSet(n.id, S) ? OTHER_SET_ALPHA : 1);
        if (alpha > 0) glPut(glow, effect, n.x, n.y, reach, reach, { alpha, lo: EFFECT_SCALE });
      }
    } else {
      const heat = list.layer();
      for (const n of M.nodes.values()) {
        if (n.hidden || S.alloc.has(n.id) || S.granted.has(n.id)) continue;
        const h = heatOf(n.id, S);
        if (!h) continue;
        const [r, g, b] = h.rgb.split(",").map((v) => Number(v) / 255);
        heat.heat(n.x, n.y, n.kind === "mastery" ? n.size.base * 0.4 : n.size.overlay || n.size.base, h.k, [r, g, b, 1]);
      }
    }
    const buckets: number[][] = Array.from({ length: EDGE_ORDER.length * 2 }, () => []);
    const faded = S.unalloc < 1 ? buckets.map(() => [] as number[]) : buckets;
    M.edges.forEach((e, i) => {
      const st = edgeState(M.nodes.get(e.a)!, M.nodes.get(e.b)!, S);
      if (st === "Normal" && S.unalloc === 0) return;
      const dim = (e.asc !== null && e.asc !== S.ascNodes) || otherSet(e.a, S) || otherSet(e.b, S);
      (st === "Normal" ? faded : buckets)[EDGE_INDEX[st] * 2 + (dim ? 1 : 0)].push(i);
    });
    const lines = list.layer();
    if (faded !== buckets) glEdges(lines, faded, S.unalloc);
    glEdges(lines, buckets);
    return list;
  }

  function glNodes(S: Scene): DrawList {
    const M = model!;
    const list = new DrawList();
    const [effects, ascs, icons, shades, frames, jewels, dotLayer] = Array.from({ length: 7 }, () => list.layer());
    const shade = cssColor(M.poe1 ? OFF_SHADE.poe1 : OFF_SHADE.poe2);
    for (const n of M.nodes.values()) {
      if (n.hidden || n.kind === "classStart") continue;
      if (n.kind === "onlyImage") {
        if (n.effect && S.unalloc > 0) glPut(effects, n.effect, n.x, n.y, n.size.base, n.size.base, { alpha: 0.15 * S.unalloc, lo: EFFECT_SCALE });
        continue;
      }
      if (n.kind === "ascStart") {
        const alpha = n.asc === S.ascNodes ? 1 : 0.5 * S.unalloc;
        if (alpha > 0) glPut(ascs, n.overlay?.unalloc ?? "AscendancyMiddle", n.x, n.y, n.size.overlay, n.size.overlay, { alpha });
        continue;
      }
      const keep = kept(n.id, S);
      if (!keep && S.unalloc === 0) continue;
      const fade = keep ? 1 : S.unalloc;
      const lit = S.alloc.has(n.id) || S.granted.has(n.id) || S.coinLit.has(n.id);
      const st = nodeState(n, S);
      const alpha = (n.asc !== null && n.asc !== S.ascNodes ? 0.6 : 1) * (otherSet(n.id, S) ? OTHER_SET_ALPHA : 1) * fade;
      if (n.kind === "socket") {
        const size = n.size.base;
        const cut = DOT_PX / size;
        dotLayer.circle(n.x, n.y, glDot(size), withAlpha(cssColor(DOT_FILL[dotBucket(n, st)]), fade), 0, cut);
        glPut(frames, frameFor(n, S, st), n.x, n.y, size, size, { alpha, lo: cut });
        const jewel = S.sockets.get(n.id);
        if (jewel && lit) {
          const art = jewelArt(assets, jewel, n.overlay?.alloc === "JewelSocketAltActive");
          if (art) glRound(jewels, art, n.x, n.y, n.size.overlay, false, { alpha, lo: cut });
        }
        continue;
      }
      if (n.size.base > 0) {
        const off = !lit && !(S.heat && heatOf(n.id, S));
        const lo = ICON_PX / n.size.base;
        glRound(icons, iconFor(n, S, lit), n.x, n.y, n.size.base, off, { alpha, lo });
        if (off) shades.circle(n.x, n.y, { r: n.size.base, fill: true }, withAlpha(shade, alpha), lo);
      }
      const size = n.size.overlay;
      if (size > 0) {
        const cut = DOT_PX / size;
        const tint = tintFor(n, S);
        dotLayer.circle(n.x, n.y, glDot(size), withAlpha(cssColor(DOT_FILL[dotBucket(n, st, tint)]), fade), 0, cut);
        glPut(frames, frameFor(n, S, st), n.x, n.y, size, size, { alpha, tint: tint ? cssColor(SET_TINT[tint]) : undefined, lo: cut });
      }
    }
    return list;
  }

  function glHoverBelow(H: Hover): DrawList {
    const M = model!;
    const list = new DrawList();
    glEdges(
      list.layer(),
      H.edges.map((es) => es.map((e) => glEdgeId(M, e)).filter((i) => i >= 0)),
    );
    return list;
  }

  function glHoverNodes(S: Scene, H: Hover): DrawList {
    const M = model!;
    const list = new DrawList();
    const [icons, shades, frames, deps, rings] = [list.layer(), list.layer(), list.layer(), list.layer(), list.layer()];
    const shade = cssColor(M.poe1 ? OFF_SHADE.poe1 : OFF_SHADE.poe2);
    const B = H.base;
    for (const id of H.hot) {
      const n = M.nodes.get(id);
      if (!n || n.hidden || n.kind === "classStart" || n.kind === "onlyImage" || n.kind === "ascStart") continue;
      const st = nodeState(n, S);
      const size = n.kind === "socket" ? n.size.base : n.size.overlay;
      const tint = tintFor(n, S);
      if ((st !== nodeState(n, B) || tint !== tintFor(n, B)) && size > 0) {
        const alpha = n.asc !== null && n.asc !== S.ascNodes ? 0.6 : 1;
        if (B.unalloc < 1 && !kept(n.id, B) && n.kind !== "socket" && n.size.base > 0) {
          const lo = ICON_PX / n.size.base;
          glRound(icons, iconFor(n, S), n.x, n.y, n.size.base, true, { alpha, lo });
          shades.circle(n.x, n.y, { r: n.size.base, fill: true }, withAlpha(shade, alpha), lo);
        }
        const cut = DOT_PX / size;
        frames.circle(n.x, n.y, glDot(size), withAlpha(cssColor(DOT_FILL[dotBucket(n, st, tint)]), alpha), 0, cut);
        glPut(frames, frameFor(n, S, st), n.x, n.y, size, size, { alpha, tint: tint ? cssColor(SET_TINT[tint]) : undefined, lo: cut });
      }
      if (S.dep.has(n.id) && S.hover?.id !== n.id) deps.circle(n.x, n.y, { r: n.r, min: 3, fill: true }, cssColor("rgba(240,106,106,0.35)"));
    }
    if (H.socketSet) {
      const c = cssColor(H.socketColor);
      for (const id of H.socketSet) {
        const n = M.nodes.get(id);
        if (n) rings.circle(n.x, n.y, { r: Math.max(n.r, 30), pad: 5, wMin: 1.75 }, c);
      }
    }
    return list;
  }

  // Until a sheet loads, or if it fails, the ring falls back to a plain stroke as on the canvas.
  const glRingArt = (r: RingDraw) => {
    if (!r.art) return false;
    let ready = true;
    for (const [name, half] of r.art.parts) {
      if (half <= 0) continue;
      const rect = assets?.rect(name);
      if (!rect || !assets!.sheet(rect.file, 4)) ready = false;
    }
    return ready;
  };
  function glRings(rings: RingDraw[], t: number): DrawList {
    const list = new DrawList();
    const [art, lines] = [list.layer(), list.layer()];
    for (const r of rings) {
      if (glRingArt(r)) {
        for (const [name, half, speed] of r.art!.parts) if (half > 0) glPut(art, name, r.x, r.y, half, half, { rot: speed * t });
        continue;
      }
      const color = withAlpha(cssColor(r.color), r.alpha);
      lines.circle(r.x, r.y, { r: r.rad.outer, wMin: r.width }, color);
      if (r.rad.inner) lines.circle(r.x, r.y, { r: r.rad.inner, wMin: r.width }, color);
    }
    return list;
  }
  function glMarks(sets: MarkSet[]): DrawList {
    const list = new DrawList();
    const l = list.layer();
    for (const m of sets) {
      const color = cssColor(m.color);
      for (const n of m.nodes) l.circle(n.x, n.y, { r: Math.max(n.r, 30), pad: m.pad, wMin: m.width, dash: m.dash }, color);
    }
    return list;
  }

  /** True while the jump pulse is still running. */
  function drawFocus(ctx: CanvasRenderingContext2D, V: View): boolean {
    const n = focusNode !== null ? model?.nodes.get(focusNode) : undefined;
    if (!n) return false;
    const { tx, ty } = viewMath(V);
    const sx = tx(n.x);
    const sy = ty(n.y);
    const r = Math.max(n.r, 30) * scale + 9;
    const age = animate ? performance.now() - focusT0 : Infinity;
    const end = (PULSE_WAVES - 1) * PULSE_GAP + PULSE_MS;
    ctx.save();
    ctx.strokeStyle = palette.nodeAlloc;
    for (let k = 0; k < PULSE_WAVES; k++) {
      const p = (age - k * PULSE_GAP) / PULSE_MS;
      if (p < 0 || p >= 1) continue;
      ctx.beginPath();
      ctx.arc(sx, sy, r + p * 44, 0, Math.PI * 2);
      ctx.globalAlpha = (1 - p) * 0.85;
      ctx.lineWidth = 3 - p * 2;
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
    ctx.beginPath();
    ctx.arc(sx, sy, r, 0, Math.PI * 2);
    for (const [dx, dy] of [[1, 0], [-1, 0], [0, 1], [0, -1]]) {
      ctx.moveTo(sx + dx * (r + 5), sy + dy * (r + 5));
      ctx.lineTo(sx + dx * (r + 14), sy + dy * (r + 14));
    }
    ctx.lineCap = "round";
    ctx.strokeStyle = palette.bg;
    ctx.lineWidth = 5.5;
    ctx.stroke();
    ctx.strokeStyle = palette.nodeAlloc;
    ctx.lineWidth = 2.5;
    ctx.stroke();
    ctx.restore();
    return age < end;
  }

  const EDGE_ORDER = ["Normal", "Intermediate", "Set1Path", "Set2Path", "Set3Path", "Active", "Set1", "Set2", "Set3", "CompareGain", "CompareLoss", "Depend"] as const;
  const EDGE_INDEX = Object.fromEntries(EDGE_ORDER.map((s, i) => [s, i])) as Record<LineState, number>;
  const edgeBuckets: TEdge[][] = Array.from({ length: EDGE_ORDER.length * 2 }, () => [] as TEdge[]);
  const fadedEdgeBuckets: TEdge[][] = Array.from({ length: EDGE_ORDER.length * 2 }, () => [] as TEdge[]);
  // Below this many pixels the frame art is a smudge, so the nodes are drawn
  // as rings in one batched stroke per state instead of an image apiece.
  const DOT_PX = 3;
  // Below this radius an icon is too small to make out.
  const ICON_PX = 2;
  // The average colour of PoB's frame art at a couple of pixels across, by
  // state and by node size, so a dot reads the same as the art it replaces.
  const DOT_FILL = ["#caa371", "#806650", "#454139", "#bc9b64", "#a0754d", "#716248", "#af000f", "#28a335"];
  const dots: number[][] = [...DOT_FILL, ...DOT_FILL].map(() => []);
  function dotBucket(n: TNode, st: "alloc" | "path" | "unalloc", tint = 0): number {
    if (tint) return 5 + tint;
    const big = n.kind === "notable" || n.kind === "keystone" || n.kind === "socket";
    return (big ? 3 : 0) + (st === "alloc" ? 0 : st === "path" ? 1 : 2);
  }

  function strokeEdges(ctx: CanvasRenderingContext2D, M: TreeModel, list: TEdge[], st: LineState, dim: boolean, tx: (x: number) => number, ty: (y: number) => number, k = 1) {
    const style = LINE[st];
    ctx.beginPath();
    for (const e of list) {
      const a = M.nodes.get(e.a)!;
      const b = M.nodes.get(e.b)!;
      ctx.moveTo(tx(a.x), ty(a.y));
      if (e.arc) ctx.arc(tx(e.arc.cx), ty(e.arc.cy), e.arc.r * scale, e.arc.a1, e.arc.a2, e.arc.ccw);
      else ctx.lineTo(tx(b.x), ty(b.y));
    }
    ctx.globalAlpha = (dim ? 0.45 : 1) * k;
    ctx.strokeStyle = style.outer;
    ctx.lineWidth = Math.max(1.2, style.ow * scale);
    ctx.stroke();
    ctx.strokeStyle = style.inner;
    ctx.lineWidth = Math.max(0.6, style.iw * scale);
    ctx.stroke();
    ctx.globalAlpha = 1;
  }

  let edgeBy: { model: TreeModel; map: Map<number, TEdge[]> } | null = null;
  function edgeLookup(M: TreeModel): Map<number, TEdge[]> {
    if (edgeBy?.model === M) return edgeBy.map;
    const map = new Map<number, TEdge[]>();
    for (const e of M.edges) {
      let la = map.get(e.a);
      if (!la) map.set(e.a, (la = []));
      la.push(e);
      let lb = map.get(e.b);
      if (!lb) map.set(e.b, (lb = []));
      lb.push(e);
    }
    edgeBy = { model: M, map };
    return map;
  }

  // Nodes and connectors bucketed by area, so a tile only visits what it touches.
  interface Grid {
    nodes: TNode[];
    nodeCells: Map<number, number[]>;
    edgeCells: Map<number, number[]>;
    reach: number;
    glow: number;
  }
  const CELL = 1024;
  const grids = new WeakMap<TreeModel, Grid>();
  const cellOf = (v: number) => Math.floor(v / CELL);
  const cellKey = (i: number, j: number) => (i + 32768) * 65536 + (j + 32768);
  function gridOf(M: TreeModel): Grid {
    const known = grids.get(M);
    if (known) return known;
    const put = (cells: Map<number, number[]>, key: number, idx: number) => {
      let list = cells.get(key);
      if (!list) cells.set(key, (list = []));
      list.push(idx);
    };
    const g: Grid = { nodes: [...M.nodes.values()], nodeCells: new Map(), edgeCells: new Map(), reach: 0, glow: 0 };
    g.nodes.forEach((n, idx) => {
      put(g.nodeCells, cellKey(cellOf(n.x), cellOf(n.y)), idx);
      g.reach = Math.max(g.reach, nodeReach(n));
      g.glow = Math.max(g.glow, n.size.effect);
    });
    M.edges.forEach((e, idx) => {
      for (let i = cellOf(e.box[0]); i <= cellOf(e.box[2]); i++) {
        for (let j = cellOf(e.box[1]); j <= cellOf(e.box[3]); j++) put(g.edgeCells, cellKey(i, j), idx);
      }
    });
    grids.set(M, g);
    return g;
  }
  // In model order, so neighbouring tiles overlap art the same way.
  function gather(cells: Map<number, number[]>, b: [number, number, number, number], pad: number): number[] {
    const out: number[] = [];
    for (let i = cellOf(b[0] - pad); i <= cellOf(b[1] + pad); i++) {
      for (let j = cellOf(b[2] - pad); j <= cellOf(b[3] + pad); j++) {
        const list = cells.get(cellKey(i, j));
        if (list) for (const idx of list) out.push(idx);
      }
    }
    return out.sort((a, b) => a - b);
  }
  function nodesNear(M: TreeModel, b: [number, number, number, number], pad: number): TNode[] {
    const g = gridOf(M);
    return gather(g.nodeCells, b, pad).map((i) => g.nodes[i]);
  }
  function edgesNear(M: TreeModel, b: [number, number, number, number]): TEdge[] {
    const idx = gather(gridOf(M).edgeCells, b, 0);
    const out: TEdge[] = [];
    for (let k = 0; k < idx.length; k++) if (k === 0 || idx[k] !== idx[k - 1]) out.push(M.edges[idx[k]]);
    return out;
  }

  // The backdrop is fixed to the canvas, so it is tiled once and stamped.
  let backdrop: { canvas: HTMLCanvasElement; gen: number; dpr: number } | null = null;
  const BACKDROP = 1000;
  function drawBackdrop(ctx: CanvasRenderingContext2D, bw: number, bh: number, ox: number, oy: number) {
    const A = assets;
    if (!A || !A.has("Background2")) return;
    if (!backdrop || backdrop.gen !== assetsGen || backdrop.dpr !== dpr) {
      const c = backdrop?.canvas ?? document.createElement("canvas");
      c.width = Math.floor(BACKDROP * dpr);
      c.height = Math.floor(BACKDROP * dpr);
      const bctx = c.getContext("2d")!;
      bctx.setTransform(dpr, 0, 0, dpr, 0, 0);
      if (!A.tile(bctx, "Background2", BACKDROP, BACKDROP, 100)) return;
      backdrop = { canvas: c, gen: assetsGen, dpr };
    }
    // Stamped from the tile grid's origin so it continues across tiles.
    for (let y = -(((oy % BACKDROP) + BACKDROP) % BACKDROP); y < bh; y += BACKDROP) {
      for (let x = -(((ox % BACKDROP) + BACKDROP) % BACKDROP); x < bw; x += BACKDROP) {
        ctx.drawImage(backdrop.canvas, 0, 0, backdrop.canvas.width, backdrop.canvas.height, x, y, BACKDROP, BACKDROP);
      }
    }
  }

  function drawBelow(ctx: CanvasRenderingContext2D, S: Scene, V: View, ox: number, oy: number) {
    const M = model;
    if (!M) return;
    const { tx, ty, toScreen, inView, boxInView, bounds } = viewMath(V);
    ctx.imageSmoothingEnabled = true;
    ctx.imageSmoothingQuality = "medium";
    ctx.fillStyle = palette.bg;
    ctx.fillRect(0, 0, V.w, V.h);

    const A = assets;

    // --- background tile ---
    drawBackdrop(ctx, V.w, V.h, ox, oy);

    // --- PoE1: class illustration, group rings, inactive class starts ---
    if (A && M.poe1) {
      const store = A;
      // PoB's DrawAsset: half extents are the sheet size × 1.33 tree units.
      const drawArt = (name: string, x: number, y: number, mirrored = false, alpha = 1) => {
        const r = alpha > 0 ? store.rect(name) : undefined;
        if (!r) return;
        // 3.30+ trees exported from the game files hold the full cluster ring under PoB's half-image name.
        const half = mirrored && r.oh * 1.5 < r.ow;
        if (!inView(x, y, Math.max(r.ow, r.oh * (half ? 2 : 1)) * 1.33)) return;
        const [sx, sy] = toScreen(x, y);
        const hw = r.ow * 1.33 * scale;
        const hh = r.oh * 1.33 * scale;
        ctx.globalAlpha = alpha;
        if (!half) {
          store.draw(ctx, name, sx, sy, hw, hh);
          ctx.globalAlpha = 1;
          return;
        }
        store.draw(ctx, name, sx, sy - hh, hw, hh);
        ctx.save();
        ctx.translate(sx, sy + hh);
        ctx.scale(1, -1);
        store.draw(ctx, name, 0, 0, hw, hh);
        ctx.restore();
        ctx.globalAlpha = 1;
      };
      const cls = M.classes.find((c) => c.name === S.cls);
      if (cls?.area) drawArt(cls.area.bg, cls.area.x, cls.area.y);
      const live = S.unalloc < 1 ? keptGroups(M, S) : null;
      for (const g of M.groups) drawArt(g.bg, g.x, g.y, g.mirrored, !live || g.group < 0 || live.has(g.group) ? 1 : S.unalloc);
      for (const c of M.classes) {
        if (c.name === S.cls || c.startNode == null) continue;
        drawArt("PSStartNodeBackgroundInactive", c.bgX, c.bgY, false, S.unalloc);
      }
    }

    // --- class hub and ascendancy backgrounds ---
    if (A) {
      const cls = M.classes.find((c) => c.name === S.cls);
      if (cls && cls.bg) {
        const [bx, by] = toScreen(cls.bgX, cls.bgY);
        const ascBg = S.asc && cls.hubAsc ? cls.ascendancies.find((a) => a.name === S.asc)?.bg : null;
        A.draw(ctx, ascBg ?? cls.bg, bx, by, cls.bgHalf * scale, cls.bgHalf * scale);
        const start = cls.startNode != null ? M.nodes.get(cls.startNode) : null;
        if (start) {
          const ang = Math.PI / 2 + Math.atan2(start.y - cls.bgY, start.x - cls.bgX);
          ctx.save();
          ctx.translate(bx, by);
          ctx.rotate(ang);
          A.draw(ctx, "BGTreeActive", 0, 0, cls.activeHalf * scale, cls.activeHalf * scale);
          ctx.restore();
        }
        A.draw(ctx, "BGTree", bx, by, cls.ringHalf * scale, cls.ringHalf * scale);
      }
      // A variant plate (Abyssal Lich) covers its base (Lich) only while chosen.
      const curAscId = M.classes.flatMap((c) => c.ascendancies).find((a) => a.name === S.asc)?.id ?? S.asc;
      for (const c of M.classes) {
        for (const a of c.ascendancies) {
          if (M.ascOnHub || !inView(a.x, a.y, a.half)) continue;
          if (a.replaceBy && (a.replaceBy === curAscId || a.replaceBy === S.asc)) continue;
          if (a.replace && a.name !== S.asc && a.id !== curAscId) continue;
          const alpha = a.name === S.asc ? 1 : 0.45 * S.unalloc;
          if (alpha <= 0) continue;
          const [ax, ay] = toScreen(a.x, a.y);
          ctx.globalAlpha = alpha;
          A.draw(ctx, a.bg, ax, ay, a.half * scale, a.half * scale);
        }
      }
      ctx.globalAlpha = 1;
    }

    // --- node glows: mastery and tattoo effects sit under the connectors (PoB layer 15) ---
    if (A && scale > 0.045 && S.heat === null) {
      for (const n of S.ovAny ? M.nodes.values() : nodesNear(M, bounds, gridOf(M).glow)) {
        if (n.hidden || n.kind === "classStart" || n.kind === "onlyImage") continue;
        const ov = S.ovAny ? S.ov[String(n.id)] : undefined;
        const effect = ov?.effect ?? n.effect;
        if (!effect) continue;
        let reach = n.size.effect;
        if (ov?.effect) {
          const r = A.rect(ov.effect);
          if (!r) continue;
          reach = r.ow * (M.poe1 ? 1.33 : 1);
        } else if (reach <= 0) continue;
        if (!inView(n.x, n.y, reach)) continue;
        const half = reach * scale;
        const lit = (!!ov?.effect && ov.effect !== n.effect) || S.alloc.has(n.id) || S.granted.has(n.id) || S.path.has(n.id);
        const dimAsc = n.asc !== null && n.asc !== S.ascNodes;
        const alpha = (lit ? 1 : 0.15 * S.unalloc) * (dimAsc ? 0.6 : 1) * (otherSet(n.id, S) ? OTHER_SET_ALPHA : 1);
        if (alpha <= 0) continue;
        ctx.globalAlpha = alpha;
        A.draw(ctx, effect, tx(n.x), ty(n.y), half, half);
      }
      ctx.globalAlpha = 1;
    }

    drawHeat(ctx, S, V);

    // --- connectors, batched per state ---
    ctx.lineCap = "round";
    for (const b of edgeBuckets) b.length = 0;
    for (const b of fadedEdgeBuckets) b.length = 0;
    for (const e of edgesNear(M, bounds)) {
      if (!boxInView(e.box)) continue;
      const a = M.nodes.get(e.a)!;
      const b = M.nodes.get(e.b)!;
      const st = edgeState(a, b, S);
      if (st === "Normal" && S.unalloc === 0) continue;
      const dim = (e.asc !== null && e.asc !== S.ascNodes) || otherSet(e.a, S) || otherSet(e.b, S);
      (st === "Normal" && S.unalloc < 1 ? fadedEdgeBuckets : edgeBuckets)[EDGE_INDEX[st] * 2 + (dim ? 1 : 0)].push(e);
    }
    for (const [buckets, k] of [[fadedEdgeBuckets, S.unalloc], [edgeBuckets, 1]] as const) {
      for (let i = 0; i < EDGE_ORDER.length; i++) {
        for (let d = 1; d >= 0; d--) {
          const list = buckets[i * 2 + d];
          if (list.length) strokeEdges(ctx, M, list, EDGE_ORDER[i], d === 1, tx, ty, k);
        }
      }
    }
  }

  // The nodes are their own layer so a highlighted connector can be painted
  // between the two and still pass behind the node art, as PoB draws it.
  function drawNodes(ctx: CanvasRenderingContext2D, S: Scene, V: View) {
    const M = model;
    if (!M) return;
    const A = assets;
    const { tx, ty, inView, bounds } = viewMath(V);
    const drawEffects = scale > 0.045;
    const heat = S.heat !== null;
    const hoverJewel = S.hover?.kind === "socket" ? S.sockets.get(S.hover.id) : undefined;
    const hoverSocketSet = hoverJewel?.radiusIndex ? (socketRadius.get(socketRadiusKey(S.hover!.id, hoverJewel.radiusIndex)) ?? null) : null;
    const hoverSocketColor = hoverJewel?.radiusIndex ? pobColor(S.radii[hoverJewel.radiusIndex - 1]?.color ?? "") : palette.search;
    for (const d of dots) d.length = 0;
    for (const n of nodesNear(M, bounds, gridOf(M).reach)) {
      if (n.hidden || n.kind === "classStart") continue;
      if (!inView(n.x, n.y, nodeReach(n))) continue;
      const keep = kept(n.id, S) || n.kind === "ascStart";
      if (!keep && S.unalloc === 0) continue;
      const fade = keep ? 1 : S.unalloc;
      const sx = tx(n.x);
      const sy = ty(n.y);
      const isAlloc = S.alloc.has(n.id);
      const isGranted = S.granted.has(n.id);
      const lit = isAlloc || isGranted || S.coinLit.has(n.id);
      const st = nodeState(n, S);
      const onPath = S.path.has(n.id);
      const dimAsc = n.asc !== null && n.asc !== S.ascNodes;
      const baseAlpha = (dimAsc ? 0.6 : 1) * (otherSet(n.id, S) ? OTHER_SET_ALPHA : 1) * fade;
      const dotSet = fade < 1 ? DOT_FILL.length : 0;

      if (!A) {
        drawFallback(ctx, n, sx, sy, lit, onPath, S.hover?.id === n.id);
        continue;
      }
      // With art available, a not-yet-loaded sheet just leaves a gap for a
      // frame or two (the store repaints on load) instead of flashing wireframe.

      if (n.kind === "onlyImage") {
        if (drawEffects && n.effect) {
          ctx.globalAlpha = 0.15 * fade;
          A.draw(ctx, n.effect, sx, sy, n.size.base * scale, n.size.base * scale);
          ctx.globalAlpha = 1;
        }
        continue;
      }

      if (n.kind === "ascStart") {
        const alpha = n.asc === S.ascNodes ? 1 : 0.5 * S.unalloc;
        if (alpha <= 0) continue;
        ctx.globalAlpha = alpha;
        A.draw(ctx, n.overlay?.unalloc ?? "AscendancyMiddle", sx, sy, n.size.overlay * scale, n.size.overlay * scale);
        ctx.globalAlpha = 1;
        continue;
      }

      ctx.globalAlpha = baseAlpha;

      if (n.kind === "socket") {
        const half = n.size.base * scale;
        if (half < DOT_PX) {
          dots[dotSet + dotBucket(n, st)].push(sx, sy, half);
        } else {
          const frameName = frameFor(n, S, st);
          if (frameName) A.draw(ctx, frameName, sx, sy, half, half);
          const jewel = S.sockets.get(n.id);
          if (jewel && lit) {
            const art = jewelArt(A, jewel, n.overlay?.alloc === "JewelSocketAltActive");
            if (art) drawCircularAsset(ctx, A, art, sx, sy, n.size.overlay * scale);
          }
        }
      } else {
        if (n.size.base * scale >= ICON_PX) {
          const off = !lit && !(heat && heatOf(n.id, S));
          drawCircularAsset(ctx, A, iconFor(n, S, lit), sx, sy, n.size.base * scale, off);
          if (off) {
            ctx.beginPath();
            ctx.arc(sx, sy, n.size.base * scale, 0, Math.PI * 2);
            ctx.fillStyle = M.poe1 ? OFF_SHADE.poe1 : OFF_SHADE.poe2;
            ctx.fill();
          }
        }
        const half = n.size.overlay * scale;
        const tint = tintFor(n, S);
        if (half < DOT_PX) {
          if (n.size.overlay > 0) dots[dotSet + dotBucket(n, st, tint)].push(sx, sy, half);
        } else {
          const frameName = frameFor(n, S, st);
          if (frameName && n.size.overlay > 0) {
            if (tint) A.drawTinted(ctx, frameName, sx, sy, half, half, SET_TINT[tint]);
            else A.draw(ctx, frameName, sx, sy, half, half);
          }
        }
      }
      ctx.globalAlpha = 1;

      if (S.dep.has(n.id) && S.hover?.id !== n.id) {
        ctx.beginPath();
        ctx.arc(sx, sy, Math.max(n.r * scale, 3), 0, Math.PI * 2);
        ctx.fillStyle = "rgba(240,106,106,0.35)";
        ctx.fill();
      }
      if (hoverSocketSet?.has(n.id)) {
        ctx.beginPath();
        ctx.arc(sx, sy, Math.max(n.r, 30) * scale + 5, 0, Math.PI * 2);
        ctx.strokeStyle = hoverSocketColor;
        ctx.lineWidth = 1.75;
        ctx.stroke();
      }
    }

    for (let i = 0; i < dots.length; i++) {
      const list = dots[i];
      if (!list.length) continue;
      ctx.beginPath();
      for (let j = 0; j < list.length; j += 3) {
        const r = Math.max(list[j + 2] * 0.75, 0.5);
        ctx.moveTo(list[j] + r, list[j + 1]);
        ctx.arc(list[j], list[j + 1], r, 0, Math.PI * 2);
      }
      ctx.globalAlpha = i >= DOT_FILL.length ? S.unalloc : 1;
      ctx.strokeStyle = DOT_FILL[i % DOT_FILL.length];
      ctx.lineWidth = Math.max(list[2] * 0.5, 0.7);
      ctx.stroke();
    }
    ctx.globalAlpha = 1;
  }

  // Only the hover highlight changes as the pointer moves, so it is painted
  // over the layers rather than redrawing the tree: the connectors it restates,
  // then the nodes it restyles, the dependency marks and the radius rings.
  interface Hover {
    hot: Set<number>;
    edges: TEdge[][];
    socketSet: Set<number> | null;
    socketColor: string;
    base: Scene;
  }
  function hoverParts(S: Scene, V: View): Hover | null {
    const M = model;
    if (!M) return null;
    const hoverJewel = S.hover?.kind === "socket" ? S.sockets.get(S.hover.id) : undefined;
    const socketSet = hoverJewel?.radiusIndex ? (socketRadius.get(socketRadiusKey(S.hover!.id, hoverJewel.radiusIndex)) ?? null) : null;
    if (!S.hover && S.path.size === 0 && S.dep.size === 0 && !socketSet) return null;
    const base = baseScene(S);
    const { boxInView } = viewMath(V);

    const hot = new Set<number>(S.path);
    for (const id of S.dep) hot.add(id);
    if (S.hover) hot.add(S.hover.id);

    const edges: TEdge[][] = Array.from({ length: EDGE_ORDER.length * 2 }, () => [] as TEdge[]);
    const seen = new Set<TEdge>();
    const byNode = edgeLookup(M);
    for (const id of hot) {
      const list = byNode.get(id);
      if (!list) continue;
      for (const e of list) {
        if (seen.has(e)) continue;
        seen.add(e);
        if (!boxInView(e.box)) continue;
        const a = M.nodes.get(e.a);
        const b = M.nodes.get(e.b);
        if (!a || !b) continue;
        const st = edgeState(a, b, S);
        if (st === edgeState(a, b, base)) continue;
        edges[EDGE_INDEX[st] * 2 + (e.asc !== null && e.asc !== S.ascNodes ? 1 : 0)].push(e);
      }
    }
    const socketColor = hoverJewel?.radiusIndex ? pobColor(S.radii[hoverJewel.radiusIndex - 1]?.color ?? "") : palette.search;
    return { hot, edges, socketSet, socketColor, base };
  }

  function drawHoverEdges(ctx: CanvasRenderingContext2D, V: View, H: Hover) {
    const M = model;
    if (!M) return;
    const { tx, ty } = viewMath(V);
    ctx.lineCap = "round";
    for (let i = 0; i < EDGE_ORDER.length; i++) {
      for (let d = 1; d >= 0; d--) {
        const list = H.edges[i * 2 + d];
        if (list.length) strokeEdges(ctx, M, list, EDGE_ORDER[i], d === 1, tx, ty);
      }
    }
  }

  function drawHoverNodes(ctx: CanvasRenderingContext2D, S: Scene, V: View, H: Hover) {
    const M = model;
    if (!M) return;
    const { tx, ty, inView } = viewMath(V);
    const A = assets;
    const B = H.base;
    for (const id of H.hot) {
      const n = M.nodes.get(id);
      if (!n || n.hidden || n.kind === "classStart" || n.kind === "onlyImage" || n.kind === "ascStart") continue;
      if (!inView(n.x, n.y, nodeReach(n))) continue;
      const sx = tx(n.x);
      const sy = ty(n.y);
      if (!A) {
        drawFallback(ctx, n, sx, sy, S.alloc.has(n.id) || S.granted.has(n.id), S.path.has(n.id), S.hover?.id === n.id);
      } else {
        const st = nodeState(n, S);
        const half = (n.kind === "socket" ? n.size.base : n.size.overlay) * scale;
        const tint = tintFor(n, S);
        if ((st !== nodeState(n, B) || tint !== tintFor(n, B)) && half > 0) {
          ctx.globalAlpha = n.asc !== null && n.asc !== S.ascNodes ? 0.6 : 1;
          const icon = n.size.base * scale;
          if (B.unalloc < 1 && !kept(n.id, B) && n.kind !== "socket" && icon >= ICON_PX) {
            drawCircularAsset(ctx, A, iconFor(n, S), sx, sy, icon, true);
            ctx.beginPath();
            ctx.arc(sx, sy, icon, 0, Math.PI * 2);
            ctx.fillStyle = M.poe1 ? OFF_SHADE.poe1 : OFF_SHADE.poe2;
            ctx.fill();
          }
          if (half < DOT_PX) {
            ctx.beginPath();
            ctx.arc(sx, sy, Math.max(half * 0.75, 0.5), 0, Math.PI * 2);
            ctx.strokeStyle = DOT_FILL[dotBucket(n, st, tint)];
            ctx.lineWidth = Math.max(half * 0.5, 0.7);
            ctx.stroke();
          } else {
            const frameName = frameFor(n, S, st);
            if (frameName && tint) A.drawTinted(ctx, frameName, sx, sy, half, half, SET_TINT[tint]);
            else if (frameName) A.draw(ctx, frameName, sx, sy, half, half);
          }
          ctx.globalAlpha = 1;
        }
      }
      if (S.dep.has(n.id) && S.hover?.id !== n.id) {
        ctx.beginPath();
        ctx.arc(sx, sy, Math.max(n.r * scale, 3), 0, Math.PI * 2);
        ctx.fillStyle = "rgba(240,106,106,0.35)";
        ctx.fill();
      }
    }

    if (H.socketSet) {
      ctx.strokeStyle = H.socketColor;
      ctx.lineWidth = 1.75;
      for (const id of H.socketSet) {
        const n = M.nodes.get(id);
        if (!n || !inView(n.x, n.y, nodeReach(n))) continue;
        ctx.beginPath();
        ctx.arc(tx(n.x), ty(n.y), Math.max(n.r, 30) * scale + 5, 0, Math.PI * 2);
        ctx.stroke();
      }
    }
  }

  interface MarkSet {
    nodes: TNode[];
    pad: number;
    width: number;
    color: string;
    dash: boolean;
  }

  function markPlan(S: Scene): MarkSet[] {
    const M = model;
    const sets: MarkSet[] = [];
    if (!M) return sets;
    const add = (ids: Iterable<number>, pad: number, width: number, color: string, skip?: Set<number>, dash = false) => {
      const nodes: TNode[] = [];
      for (const id of ids) {
        if (skip?.has(id)) continue;
        const n = M.nodes.get(id);
        if (!n || n.hidden || n.kind === "classStart" || n.kind === "onlyImage" || n.kind === "ascStart") continue;
        nodes.push(n);
      }
      if (nodes.length) sets.push({ nodes, pad, width, color, dash });
    };
    add(S.granted.keys(), 3, 1.25, palette.edgeAlloc, undefined, true);
    add(S.match, 6, 1.5, palette.search);
    if (S.cmp) {
      add(S.cmp, 4, 2, "#67d38a", S.alloc);
      add(S.alloc, 4, 2, "#f06a6a", S.cmp);
    }
    return sets;
  }

  // Painted live: in a tile magnified as a zoom stand-in, their pixel offsets and widths would grow with it.
  function drawMarks(ctx: CanvasRenderingContext2D, S: Scene, V: View) {
    const { tx, ty, inView } = viewMath(V);
    ctx.save();
    ctx.lineCap = "butt";
    for (const m of markPlan(S)) {
      ctx.strokeStyle = m.color;
      ctx.lineWidth = m.width;
      if (!m.dash) ctx.beginPath();
      for (const n of m.nodes) {
        if (!inView(n.x, n.y, nodeReach(n))) continue;
        const x = tx(n.x);
        const y = ty(n.y);
        const r = Math.max(n.r, 30) * scale + m.pad;
        if (m.dash) {
          const dash = (Math.PI * r) / Math.max(4, Math.round((Math.PI * r) / 3));
          ctx.setLineDash([dash, dash]);
          ctx.beginPath();
          ctx.arc(x, y, r, 0, Math.PI * 2);
          ctx.stroke();
        } else {
          ctx.moveTo(x + r, y);
          ctx.arc(x, y, r, 0, Math.PI * 2);
        }
      }
      if (m.dash) ctx.setLineDash([]);
      else ctx.stroke();
    }
    ctx.restore();
  }

  type RingPart = [name: string, half: number, speed: number];
  interface RingDraw {
    x: number;
    y: number;
    rad: JewelRadius;
    art: { id: string; parts: RingPart[] } | null;
    color: string;
    alpha: number;
    width: number;
  }

  // The rings turn at PoB's rate (DrawImageRotated: angle × ms × 0.00003).
  // They hold still while the view moves, so a pan reuses their art.
  function ringAngle(): number {
    if (animate && !drag?.moved && !zooming) ringTime = performance.now() * 0.00003;
    return animate ? ringTime : 0;
  }

  function ringPlan(S: Scene): RingDraw[] {
    const A = assets;
    const M = model;
    const rings: RingDraw[] = [];
    if (!M || !S.radii.length) return rings;
    // --- jewel radius rings ---
    // From Nothing and Impossible Escape put their ring on the keystones they
    // name, not on their socket (PassiveTreeView.drawJewelRadius). Null means
    // an ordinary jewel, or one whose keystones this tree does not carry, and
    // either way the ring falls back to the socket.
    const keystoneCenters = (j: SocketedJewel): { x: number; y: number }[] | null => {
      if (!j.radiusKeystones?.length) return null;
      const out: { x: number; y: number }[] = [];
      for (const kid of j.radiusKeystones) {
        const k = M.nodes.get(kid);
        if (k) out.push({ x: k.x, y: k.y });
      }
      return out.length ? out : null;
    };
    // Their inner edge is a fixed 150 tree units, without the 1.06 stretch
    // every other jewel's inner ring gets.
    const KEYSTONE_INNER = 150;
    // Allocated S.sockets with a jewel show their radius persistently: PoB's
    // shaded rings, or a timeless jewel's own pair, turning slowly against
    // each other.
    for (const [nodeId, j] of S.sockets) {
      if (!j.radiusIndex || !S.alloc.has(nodeId) || S.hover?.id === nodeId) continue;
      const rad = S.radii[j.radiusIndex - 1];
      if (!rad) continue;
      let centers = keystoneCenters(j);
      const onKeystone = centers !== null;
      if (!centers) {
        const n = M.nodes.get(nodeId);
        if (!n) continue;
        centers = [n];
      }
      const inner = onKeystone ? KEYSTONE_INNER : rad.inner * 1.06;
      const radius = onKeystone ? { ...rad, inner: KEYSTONE_INNER } : rad;
      const art = timelessRings(j, A);
      const outer = rad.outer;
      const parts: RingPart[] | null = art
        ? [
            [art[0], outer, -0.7],
            [art[1], outer, 0.7],
          ]
        : A?.has("ShadedOuterRing")
          ? [
              ["ShadedOuterRing", outer, -0.7],
              ["ShadedOuterRingFlipped", outer, 0.7],
              ["ShadedInnerRing", inner, -0.7],
              ["ShadedInnerRingFlipped", inner, 0.7],
            ]
          : null;
      for (const c of centers) rings.push({ x: c.x, y: c.y, rad: radius, art: parts && { id: `${nodeId}:${c.x}:${c.y}`, parts }, color: "#e6e6ea", alpha: 0.25, width: 1 });
    }
    // Hovered socket: the socketed jewel's radius, or every radius when empty.
    if (S.hover?.kind === "socket" && !S.hover.coin) {
      const socketed = S.sockets.get(S.hover.id);
      const own = socketed?.radiusIndex ? S.radii[socketed.radiusIndex - 1] : null;
      if (own) {
        const keystones = keystoneCenters(socketed!);
        const centers = keystones ?? [{ x: S.hover.x, y: S.hover.y }];
        const rad = keystones ? { ...own, inner: KEYSTONE_INNER } : own;
        for (const c of centers) rings.push({ x: c.x, y: c.y, rad, art: null, color: pobColor(own.color), alpha: 0.9, width: 1.5 });
      } else {
        const variable = socketed?.radiusLabel === "Variable";
        for (const r of S.radii) {
          if (variable ? r.inner === 0 : r.inner !== 0) continue;
          rings.push({ x: S.hover.x, y: S.hover.y, rad: r, art: null, color: pobColor(r.color), alpha: 0.8, width: 1.25 });
        }
      }
    }
    return rings;
  }

  function drawRings(ctx: CanvasRenderingContext2D, S: Scene, V: View) {
    const { tx, ty, inView } = viewMath(V);
    const A = assets;
    const t = ringAngle();
    const rings = ringPlan(S);
    const ring = (x: number, y: number, rad: JewelRadius, color: string, alpha: number, width: number) => {
      ctx.beginPath();
      ctx.arc(x, y, rad.outer * scale, 0, Math.PI * 2);
      if (rad.inner) {
        ctx.moveTo(x + rad.inner * scale, y);
        ctx.arc(x, y, rad.inner * scale, 0, Math.PI * 2);
      }
      ctx.strokeStyle = color;
      ctx.lineWidth = width;
      ctx.globalAlpha = alpha;
      ctx.stroke();
      ctx.globalAlpha = 1;
    };
    const spin = (name: string, sx: number, sy: number, half: number, speed: number) => {
      if (!A || half <= 0) return false;
      ctx.save();
      ctx.translate(sx, sy);
      ctx.rotate(speed * t);
      const ok = A.draw(ctx, name, 0, 0, half, half);
      ctx.restore();
      return ok;
    };
    const spinSet = (id: string, parts: RingPart[], sx: number, sy: number, outer: number) => {
      if (!A || outer <= 0) return false;
      const size = Math.ceil(outer * 2 * dpr) + 2;
      if (size > 1600) {
        let ok = false;
        for (const [name, half, speed] of parts) ok = spin(name, sx, sy, half, speed) || ok;
        return ok;
      }
      const key = `${parts.map((p) => `${p[0]}:${p[1]}`).join("|")}:${t}:${assetsGen}:${dpr}`;
      let entry = ringCache.get(id);
      if (!entry || entry.key !== key) {
        const c = entry?.canvas ?? document.createElement("canvas");
        if (c.width !== size) {
          c.width = size;
          c.height = size;
        }
        const rc = c.getContext("2d")!;
        rc.setTransform(1, 0, 0, 1, 0, 0);
        rc.clearRect(0, 0, size, size);
        rc.setTransform(dpr, 0, 0, dpr, size / 2, size / 2);
        let ok = true;
        for (const [name, half, speed] of parts) {
          rc.save();
          rc.rotate(speed * t);
          ok = A.draw(rc, name, 0, 0, half, half) && ok;
          rc.restore();
        }
        entry = { canvas: c, key: ok ? key : "" };
        ringCache.set(id, entry);
      }
      ctx.drawImage(entry.canvas, sx - size / 2 / dpr, sy - size / 2 / dpr, size / dpr, size / dpr);
      return entry.key !== "";
    };
    for (const r of rings) {
      if (!inView(r.x, r.y, r.rad.outer)) continue;
      const sx = tx(r.x);
      const sy = ty(r.y);
      const drew = r.art ? spinSet(r.art.id, r.art.parts.map(([name, half, speed]): RingPart => [name, half * scale, speed]), sx, sy, r.rad.outer * scale) : false;
      if (drew) spinning = true;
      else ring(sx, sy, r.rad, r.color, r.alpha, r.width);
    }
  }

  const pobColor = (code: string) => colorOf(code, palette.search);

  function drawFallback(ctx: CanvasRenderingContext2D, n: TNode, sx: number, sy: number, isAlloc: boolean, onPath: boolean, isHover: boolean) {
    const r = Math.max((n.size.overlay || n.size.base || 30) * 0.5 * scale, 1.2);
    ctx.beginPath();
    if (n.kind === "keystone") {
      ctx.moveTo(sx, sy - r);
      ctx.lineTo(sx + r, sy);
      ctx.lineTo(sx, sy + r);
      ctx.lineTo(sx - r, sy);
      ctx.closePath();
    } else if (n.kind === "socket") {
      ctx.rect(sx - r * 0.8, sy - r * 0.8, r * 1.6, r * 1.6);
    } else {
      ctx.arc(sx, sy, r, 0, Math.PI * 2);
    }
    ctx.fillStyle = isAlloc ? palette.nodeAlloc : onPath ? "#1d2436" : palette.nodeFill;
    ctx.fill();
    ctx.lineWidth = isHover ? 2 : 1;
    ctx.strokeStyle = isHover || onPath ? palette.edgePath : isAlloc ? "#ffffff" : palette.nodeStroke;
    ctx.stroke();
  }

  let wrapRect = $state({ left: 0, top: 0 });
  function syncWrapRect() {
    if (!wrap) return;
    const r = wrap.getBoundingClientRect();
    wrapRect = { left: r.left, top: r.top };
  }

  function resize() {
    if (!canvas || !wrap) return;
    dpr = window.devicePixelRatio || 1;
    w = wrap.clientWidth;
    h = wrap.clientHeight;
    syncWrapRect();
    canvas.width = Math.floor(w * dpr);
    canvas.height = Math.floor(h * dpr);
    canvas.style.width = `${w}px`;
    canvas.style.height = `${h}px`;
    if (glCanvas && gl) {
      glCanvas.width = canvas.width;
      glCanvas.height = canvas.height;
      glCanvas.style.width = `${w}px`;
      glCanvas.style.height = `${h}px`;
    }
    overlayDirty = true;
    invalidate();
  }

  function focusClass() {
    if (!model) return;
    const id = currentClass ? model.classStart.get(currentClass) : undefined;
    const n = id != null ? model.nodes.get(id) : undefined;
    if (n) {
      cx = n.x;
      cy = n.y;
      scale = 0.13;
    } else {
      fitAll();
    }
    invalidate();
  }

  /** Centre on the current ascendancy ring, where its nodes live: the class hub in PoE2, else far from the class start. */
  function focusAscendancy() {
    if (!model || !currentAsc) return;
    const asc = model.classes.flatMap((c) => c.ascendancies).find((a) => a.name === currentAsc);
    if (!asc) return;
    const shift = ui.treeAscCentre ? ascendancyShift(model, currentAsc) : null;
    cx = asc.x + (shift?.dx ?? 0);
    cy = asc.y + (shift?.dy ?? 0);
    scale = Math.min(1.2, (Math.min(w, h) / (asc.half * 2)) * 0.85);
    invalidate();
  }

  $effect(() => {
    if (!build.ascendancyFocus || !model || !w) return;
    build.ascendancyFocus = false;
    focusAscendancy();
  });

  function openAscPicker() {
    ascBefore = currentAsc;
    ascOpen = true;
  }

  function closeAscPicker() {
    ascOpen = false;
    if (currentAsc && currentAsc !== ascBefore) focusAscendancy();
  }

  function fitAll() {
    if (!model) return;
    const b = model.bounds;
    cx = (b.minX + b.maxX) / 2;
    cy = (b.minY + b.maxY) / 2;
    scale = Math.min(w / (b.maxX - b.minX), h / (b.maxY - b.minY)) * 0.95;
    invalidate();
  }

  // --- input ---
  let drag: { sx: number; sy: number; cx0: number; cy0: number; moved: boolean; button: number } | null = null;
  let panning = $state(false);
  let hoverTimer = 0;

  function onWheel(e: WheelEvent) {
    e.preventDefault();
    if (speedStep) return;
    if (e.altKey && game.isPoe2) {
      if (e.deltaY) setWeaponSet(Math.max(0, Math.min(wsCount, wsMode + (e.deltaY < 0 ? 1 : -1))) as WeaponSetMode);
      return;
    }
    syncWrapRect();
    zoomAround(e.clientX - wrapRect.left, e.clientY - wrapRect.top, Math.exp(-zoomDelta(e) * 0.0015));
  }

  function zoomAround(sx: number, sy: number, factor: number) {
    const [wx, wy] = toWorld(sx, sy);
    scale = snapScale(Math.min(1.2, Math.max(0.012, scale * factor)));
    cx = wx - (sx - w / 2) / scale;
    cy = wy - (sy - h / 2) / scale;
    zoomAt = [wx, wy];
    zooming = true;
    if (zoomTimer) clearTimeout(zoomTimer);
    zoomTimer = window.setTimeout(() => {
      zoomTimer = 0;
      zooming = false;
      invalidate();
    }, 80);
    invalidate();
  }

  function onPointerDown(e: PointerEvent) {
    if (speedStep) return;
    attrMenu = null;
    masteryMenu = null;
    optionMenu = null;
    coinMenu = null;
    tattooMenu = null;
    if (e.button !== 0 && e.button !== 1 && e.button !== 2) return;
    canvas!.setPointerCapture(e.pointerId);
    zoomAt = null;
    drag = { sx: e.clientX, sy: e.clientY, cx0: cx, cy0: cy, moved: false, button: e.button };
  }

  function tipTop() {
    return Math.max(8, Math.min(mouse.y + 18, h - tipH - 8));
  }

  function holdTip() {
    if (held || !hover || !keywords) return;
    held = { ...tipPlacement, top: tipTop() };
  }

  function releaseTip() {
    clearTimeout(peekTimer);
    held = null;
    peeks = [];
    if (!overCanvas) setHover(null);
  }

  // Opens beside the whole tip or popup the link sits in, so the lines around the link stay reachable.
  function popAt(id: string, el: HTMLElement): KeywordPop {
    const word = el.getBoundingClientRect();
    const around = (el.closest(".tip, .kwpop") ?? el).getBoundingClientRect();
    const box = wrap!.getBoundingClientRect();
    const above = around.top - box.top;
    const up = above >= 220 || above > h - (around.bottom - box.top);
    const x = Math.max(8, Math.min(word.left - box.left, w - 388));
    return { key: ++popKey, id, x, y: up ? around.top - box.top - 6 : around.bottom - box.top + 6, up };
  }

  // A short delay, so crossing other links on the way to a popup does not replace it.
  function peekKeyword(level: number, id: string, el: HTMLElement) {
    clearTimeout(peekTimer);
    if (!held || peeks[level]?.id === id) return;
    peekTimer = window.setTimeout(() => {
      if (held) peeks = [...peeks.slice(0, level), popAt(id, el)];
    }, 120);
  }

  function cancelPeek() {
    clearTimeout(peekTimer);
  }

  function pinKeyword(id: string, el: HTMLElement) {
    if (!pins.some((p) => p.id === id)) pins = [...pins, popAt(id, el)];
  }

  function setWeaponSet(mode: WeaponSetMode) {
    if (mode === ui.treeWeaponSet) return;
    ui.treeWeaponSet = mode;
    const n = hover;
    if (n && !shiftDown && !held) {
      hover = null;
      setHover(n);
    }
    invalidate();
  }

  function setHover(n: TNode | null) {
    if (held || n?.id === hover?.id) return;
    hover = n;
    hoverBlocked = null;
    if (shiftDown) {
      // Trace mode: extend the custom path instead of previewing the shortest one.
      clearTimeout(hoverTimer);
      hoverDep = new Set();
      if (n) extendTrace(n);
      hoverPath = new Set(trace);
      hoverCost = trace.length || null;
      invalidate();
      return;
    }
    hoverPath = new Set();
    hoverDep = new Set();
    hoverCost = null;
    clearTimeout(hoverTimer);
    if (n?.kind === "socket") {
      const j = sockets.get(n.id);
      if (j?.radiusIndex) {
        const key = socketRadiusKey(n.id, j.radiusIndex);
        if (!socketRadius.has(key)) {
          engine
            .socketNodes(n.id, j.radiusIndex)
            .then((r) => {
              socketRadius.set(key, new Set(r.nodes));
              invalidate();
            })
            .catch(() => {});
        }
      }
    }
    if (n && !n.coin) {
      const reqWs = wsMode;
      const reqRev = build.rev;
      hoverTimer = window.setTimeout(async () => {
        try {
          const r = await engine.nodeHover(n.id, reqWs);
          if (hover?.id === n.id && wsMode === reqWs && build.rev === reqRev) {
            hoverPath = new Set(r.blocked ? [] : r.path);
            hoverDep = new Set(r.blocked ? [] : r.depends);
            hoverCost = r.cost ?? null;
            hoverBlocked = r.blocked ? treeBlockedText(r.blocked) : null;
            invalidate();
          }
        } catch {
          /* unreachable node */
        }
      }, 30);
    }
    invalidate();
  }

  function onPointerMove(e: PointerEvent) {
    if (speedStep) return;
    if (drag) {
      const dx = e.clientX - drag.sx;
      const dy = e.clientY - drag.sy;
      if (!drag.moved && Math.abs(dx) + Math.abs(dy) > 4) {
        drag.moved = true;
        panning = true;
        setHover(null);
      }
      if (drag.moved) {
        cx = drag.cx0 - dx / scale;
        cy = drag.cy0 - dy / scale;
        invalidate();
      }
      return;
    }
    hoverAt(e.clientX - wrapRect.left, e.clientY - wrapRect.top);
    if (index && altHeld) holdTip();
  }

  function hoverAt(sx: number, sy: number) {
    overCanvas = true;
    mouse = { x: sx, y: sy };
    if (!index) return;
    const [wx, wy] = toWorld(sx, sy);
    setHover(index.nearest(wx, wy, !powerOn && ui.treeUnalloc === "hide" ? (n) => allocated.has(n.id) || granted.has(n.id) || coinLit.has(n.id) || !!compareAlloc?.has(n.id) : undefined));
  }

  async function extendTrace(n: TNode) {
    if (!model || allocated.has(n.id) || n.coin) return;
    if (trace.length === 0) {
      try {
        const r = await engine.nodeHover(n.id, wsMode);
        if (shiftDown && hover?.id === n.id && r.path.length) {
          // node.path runs target → tree; the trace runs tree → target
          trace = r.path.slice().reverse();
          hoverPath = new Set(trace);
          hoverCost = trace.length;
          invalidate();
        }
      } catch {
        /* unreachable node */
      }
      return;
    }
    const last = trace[trace.length - 1];
    if (n.id === last) return;
    const idx = trace.indexOf(n.id);
    if (idx >= 0) {
      trace = trace.slice(0, idx + 1);
    } else if (model.nodes.get(last)?.links.includes(n.id)) {
      trace = [...trace, n.id];
    } else {
      return;
    }
    hoverPath = new Set(trace);
    hoverCost = trace.length;
    invalidate();
  }

  async function onPointerUp(e: PointerEvent) {
    if (!drag || speedStep) return;
    const wasClick = !drag.moved;
    const button = drag.button;
    drag = null;
    panning = false;
    if (wasClick) clearFocus();
    else invalidate();
    if (!wasClick || !hover || build.busy > 0 || held) return;
    const n = hover;
    if (n.coin) {
      if (coinLit.has(n.id)) await openCoinMenu(n.coin.slot, mouse.x, mouse.y);
      return;
    }
    const attribute = heldAttr ?? undefined;
    if (button === 0 && shiftDown && trace.length) {
      const ids = trace;
      trace = [];
      hoverPath = new Set();
      await build.run(() => engine.allocTrace(ids, wsMode, attribute));
      return;
    }
    if (button === 2 && !(n.isAttribute && attribute)) {
      if (n.isAttribute) attrMenu = { id: n.id, x: mouse.x, y: mouse.y };
      else if (n.isVariant && allocated.has(n.id)) {
        const info = await engine.nodeInfo(n.id).catch(() => null);
        if (info?.options.length) optionMenu = { id: n.id, name: n.name, x: mouse.x, y: mouse.y, options: info.options, selected: info.optionSelected };
      } else if (n.kind === "mastery" && allocated.has(n.id)) {
        // PoB: right-click an allocated mastery to change its effect
        const info = await engine.nodeInfo(n.id).catch(() => null);
        if (info) masteryMenu = { id: n.id, name: n.name, x: mouse.x, y: mouse.y, effects: info.masteryEffects, selected: info.masterySelected };
      } else {
        await openTattoos(n.id, mouse.x, mouse.y);
      }
      return;
    }
    if (button !== 0 && button !== 2) return;
    hoverPath = new Set();
    hoverDep = new Set();
    const r = await build.clickNode(n.id, { weaponSet: wsMode, attribute });
    if (r?.blocked) build.say(treeBlockedText(r.blocked));
    else if (r?.needsAttribute) attrMenu = { id: n.id, x: mouse.x, y: mouse.y };
    else if (r?.needsMastery) masteryMenu = { id: n.id, name: r.name ?? n.name, x: mouse.x, y: mouse.y, effects: r.effects ?? [], selected: r.selected ?? null };
    else if (r?.needsOption) optionMenu = { id: n.id, name: r.name ?? n.name, x: mouse.x, y: mouse.y, options: r.options ?? [], selected: r.selected ?? null };
    else if (r?.needsConfirm === "class_change") classConfirm = { id: n.id, className: r.className ?? "?", ascendClassName: r.ascendClassName ?? null };
  }

  async function pickMastery(effect: number) {
    if (!masteryMenu) return;
    const id = masteryMenu.id;
    masteryMenu = null;
    await build.selectMastery(id, effect);
  }

  async function pickOption(option: number) {
    if (!optionMenu) return;
    const id = optionMenu.id;
    optionMenu = null;
    if (allocated.has(id)) await build.selectNodeOption(id, option);
    else await build.clickNode(id, { option, weaponSet: wsMode });
  }

  async function pickAttribute(attr: number) {
    if (!attrMenu) return;
    const id = attrMenu.id;
    attrMenu = null;
    if (allocated.has(id)) await build.switchAttribute(id, attr);
    else await build.clickNode(id, { attribute: attr, weaponSet: wsMode });
  }

  async function confirmClass(mode: "reset" | "connect") {
    if (!classConfirm) return;
    const id = classConfirm.id;
    classConfirm = null;
    await build.clickNode(id, { confirm: mode, weaponSet: wsMode });
  }

  function onLeave() {
    if (!speedStep) clearHover();
  }

  function clearHover() {
    overCanvas = false;
    setHover(null);
  }

  function zoomBy(factor: number) {
    scale = snapScale(Math.min(1.2, Math.max(0.012, scale * factor)));
    zoomAt = null;
    invalidate();
  }

  const scope = moduleScope();

  function onKey(e: KeyboardEvent) {
    if (!scope.owns()) return;
    if (speedStep) {
      if (e.key === "Escape") speedAbort?.abort();
      return;
    }
    if (ascOpen) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA" || t.tagName === "SELECT")) return;
    const picked = attrMenu && attributeFor(ui.treeAttrKeys, attrKeyToken(e));
    if (picked) {
      e.preventDefault();
      void pickAttribute(picked);
      return;
    }
    const key = shortcutKey(e);
    if (key === "Escape" && pins.length) pins = [];
    else if (key === "Escape" && focusNode !== null) clearFocus();
    else if (key === "d" && modKey(e)) ui.setTreeStatDiff(!ui.treeStatDiff);
    else if (key === "f" && modKey(e)) searchEl?.focus();
    else if (e.ctrlKey || e.metaKey || e.altKey) return;
    else if (key === "+" || key === "=" || key === "PageUp") zoomBy(e.shiftKey ? 2.2 : 1.3);
    else if (key === "-" || key === "PageDown") zoomBy(e.shiftKey ? 1 / 2.2 : 1 / 1.3);
    else if (key === "Home" || key === "h") focusClass();
    else if (key === "a") focusAscendancy();
    else if (key === "p") powerOn = !powerOn;
    else if (key === "r" && powerOn) showReport = !showReport;
    else if (key === "u") ui.setTreeUnalloc(TREE_UNALLOC[(TREE_UNALLOC.indexOf(ui.treeUnalloc) + 1) % TREE_UNALLOC.length]);
    else if (key === "f") fitAll();
    else if (key === "/") searchEl?.focus();
    else return;
    e.preventDefault();
  }

  let speedStep = $state(0);
  let speedDone = $state<{ result: SpeedResult; report: string; gpu: boolean } | null>(null);
  let speedAbort: AbortController | null = null;
  let speedBefore: { cx: number; cy: number; scale: number } | null = null;

  function endSpeed() {
    if (!speedBefore) return;
    ({ cx, cy, scale } = speedBefore);
    speedBefore = null;
    probe = null;
    drag = null;
    zoomAt = null;
    speedStep = 0;
    clearHover();
    invalidate();
  }

  async function runSpeed() {
    if (speedStep || !model || !canvas) return;
    const M = model;
    let base = { cx, cy, scale };
    const rig: SpeedRig = {
      size: () => ({ w, h, dpr, scale: base.scale }),
      home() {
        drag = null;
        zoomAt = null;
        focusClass();
        base = { cx, cy, scale };
      },
      panTo(dx, dy) {
        // A moving drag is what puts tile work on its short budget and holds the jewel rings still.
        drag ??= { sx: 0, sy: 0, cx0: base.cx, cy0: base.cy, moved: true, button: 0 };
        cx = base.cx - dx / scale;
        cy = base.cy - dy / scale;
        invalidate();
      },
      zoomTo: (sx, sy, target) => zoomAround(sx, sy, target / scale),
      step: zoomBy,
      hoverAt,
      leave: clearHover,
      settled: () => !raf && !dirty && !zooming,
      drawn: () => ({ ms: probe?.ms ?? 0, frames: probe?.frames ?? 0 }),
    };
    const abort = new AbortController();
    speedAbort = abort;
    speedBefore = base;
    speedDone = null;
    probe = { ms: 0, frames: 0 };
    clearFocus();
    speedStep = 1;
    try {
      const [result, info] = await Promise.all([runSpeedTest(rig, abort.signal, (step) => (speedStep = step)), graphicsInfo().catch(() => [] as [string, string][])]);
      const drawing = glActive ? "GPU (WebGL2)" : ui.treeGpu ? "tiles (WebGL2 unavailable)" : "tiles (GPU setting off)";
      const facts: [string, string][] = [
        ...info,
        ["Game", game.current],
        ["Tree", `${M.version}, ${M.nodes.size} nodes`],
        ["Tree drawing", drawing],
        ["WebGL renderer", webglRenderer()],
        ["Canvas", `${canvas.width} x ${canvas.height}, scale ${dpr}`],
      ];
      speedDone = { result, report: speedReport(result, facts), gpu: glActive };
    } catch (e) {
      if (!abort.signal.aborted) console.warn("tree speed test failed", e);
    } finally {
      speedAbort = null;
      endSpeed();
    }
  }

  $effect(() => {
    if (!treeSpeed.pending || !model || !w || !scope.owns()) return;
    untrack(() => {
      if (treeSpeed.claim()) void runSpeed();
    });
  });

  async function exportUrl() {
    const r = await build.run(() => engine.exportTreeUrl(), { sync: false });
    if (r) {
      urlDraft = r.url;
      urlPanel = "export";
      await writeText(r.url).catch(() => {});
    }
  }
  async function importUrl() {
    if (!urlDraft.trim()) return;
    const r = await build.importTreeUrl(urlDraft.trim());
    if (r) urlPanel = null;
  }

  async function onSpecChange(e: Event) {
    await build.selectSpec(Number((e.target as HTMLSelectElement).value));
    focusClass();
  }
  async function commitRename() {
    renaming = false;
    if (activeSpec && renameDraft.trim() && renameDraft !== activeSpec.title) await build.renameSpec(activeSpec.index, renameDraft.trim());
  }

  $effect(() => {
    allocated;
    granted;
    weaponSets;
    wsMode;
    overrides;
    sockets;
    currentAsc;
    currentClass;
    compareAlloc;
    ui.treeUnalloc;
    powerOn;
    invalidate();
  });

  $effect(() => {
    // Fetch the compare spec's allocation; refetch after any build change.
    const idx = compareIdx;
    const rev = build.rev;
    const valid = idx > 0 && build.specs.some((s) => s.index === idx && !s.active);
    let live = true;
    untrack(() => {
      if (!valid) {
        if (compareAlloc) {
          compareAlloc = null;
          compareMasteries = new Map();
          invalidate();
        }
        return;
      }
      engine
        .specAlloc(idx)
        .then((r) => {
          if (live && compareIdx === idx && build.rev === rev) {
            compareAlloc = new Set(r.allocatedNodes);
            compareMasteries = new Map((r.masteries ?? []).map((x) => [x.id, x.effect]));
            invalidate();
          }
        })
        .catch(() => {});
    });
    return () => {
      live = false;
    };
  });

  $effect(() => {
    // Recompute node power when enabled and the build, stat or depth changed.
    // Only the inputs are tracked; computePower's own state writes must not
    // re-trigger this effect.
    const key = `${powerStat}|${powerDepth}|${build.rev}`;
    const on = powerOn;
    untrack(() => {
      if (!on) {
        invalidate();
        return;
      }
      if (key !== powerKey) queueMicrotask(computePower);
      else invalidate();
    });
  });

  $effect(() => {
    const q = search.trim().toLowerCase();
    const minLen = /[\u3040-\u9fff\uac00-\ud7af\u0e00-\u0e7f]/.test(q) ? 1 : 2;
    const loc = gameLocale.active;
    if (!model || q.length < minLen) {
      matches = new Set();
      invalidate();
      return;
    }
    const s = new Set<number>();
    for (const n of model.nodes.values()) {
      if (n.hidden || n.r <= 0) continue;
      if (
        n.name.toLowerCase().includes(q) ||
        n.stats.some((t) => t.toLowerCase().includes(q)) ||
        (n.isVariant && n.options?.some((o) => o.name.toLowerCase().includes(q) || o.stats.some((t) => t.toLowerCase().includes(q)))) ||
        (loc && (loc.passive(n.name).toLowerCase().includes(q) || n.stats.some((t) => loc.statLine(t).toLowerCase().includes(q))))
      ) {
        s.add(n.id);
      }
    }
    matches = s;
    invalidate();
  });

  /** Overlay PoE1 cluster jewel subgraphs whenever PoB regenerates them, and lay PoE2 ascendancies out as the game does. */
  function deriveModel() {
    if (!baseModel) return;
    const dyn = build.tree?.dynamicNodes ?? [];
    const dynGroups = build.tree?.dynamicGroups ?? [];
    const onHub = ui.treeAscCentre;
    const variantHidden = build.tree?.variantHidden ?? [];
    const key =
      `${onHub}:${currentAsc}:${variantHidden.join(",")}|` + dyn.map((d) => `${d.id}:${d.x.toFixed(1)}:${d.y.toFixed(1)}:${d.links.join(",")}`).join("|");
    if (key === modelKey && model) return;
    modelKey = key;
    const withDyn = withHiddenNodes(withDynamicNodes(baseModel, dyn, dynGroups), variantHidden);
    model = onHub ? withAscendancyOnHub(withDyn, currentAsc) : withDyn;
    index = new NodeIndex(model.nodes.values());
    invalidate();
  }
  $effect(() => {
    void build.tree?.dynamicNodes;
    void build.tree?.variantHidden;
    void currentAsc;
    void ui.treeAscCentre;
    deriveModel();
  });

  let loadedVersion = "";
  let loadedArt = 0;
  type TreeCamera = { version: string; spec: number | undefined; cx: number; cy: number; scale: number };
  let resumeCamera = true;
  $effect(() => {
    const v = build.tree?.treeVersion;
    const art = treeArt.generation;
    if (!v || (v === loadedVersion && art === loadedArt)) return;
    loadedVersion = v;
    loadedArt = art;
    let live = true;
    if (keywordsFor !== v) {
      keywordsFor = v;
      keywords = null;
      pins = [];
      releaseTip();
      loadKeywords(v).then((k) => {
        if (live && keywordsFor === v) keywords = k;
      });
    }
    (async () => {
      try {
        engine
          .jewelRadii()
          .then((r) => {
            if (!live || v !== loadedVersion) return;
            jewelRadii = r.radii;
            invalidate();
          })
          .catch(() => {});
        engine
          .powerStats()
          .then((r) => {
            if (!live || v !== loadedVersion) return;
            powerStats = r.stats;
          })
          .catch(() => {});
        const tree = await loadTree(v);
        if (!live || v !== loadedVersion || art !== loadedArt) return;
        const store = tree.assets;
        if (assets && assets !== store) assets.onReady = () => {};
        if (store) {
          store.onReady = () => {
            assetsGen++;
            invalidate();
          };
        }
        baseModel = tree.model;
        modelKey = "";
        deriveModel();
        assets = store;
        assetsMissing = !store;
        if (store) {
          warmTreeArt(tree.model, store, build.info?.className, build.info?.ascendClassName);
          gpuWarmPolls = 0;
          scheduleGpuWarm();
        }
        loadError = null;
        resize();
        const cam = resumeCamera ? recall<TreeCamera>("tree:camera", buildScope()) : undefined;
        resumeCamera = false;
        if (cam && cam.version === v && cam.spec === activeSpec?.index) {
          cx = cam.cx;
          cy = cam.cy;
          scale = cam.scale;
          invalidate();
        } else {
          focusClass();
        }
      } catch (e) {
        if (live) loadError = String(e);
      }
    })();
    return () => {
      live = false;
    };
  });

  onMount(() => {
    readPalette();
    const ro = new ResizeObserver(resize);
    if (wrap) ro.observe(wrap);
    resize();
    window.addEventListener("keydown", onKey);
    const onShift = (e: KeyboardEvent) => {
      if (e.key !== "Shift") return;
      const down = e.type === "keydown";
      if (shiftDown !== down) {
        shiftDown = down;
        if (!down && trace.length) {
          trace = [];
          hoverPath = new Set();
          hoverCost = null;
          invalidate();
        }
      }
    };
    window.addEventListener("keydown", onShift);
    window.addEventListener("keyup", onShift);
    const onAlt = (e: KeyboardEvent) => {
      if (e.key !== "Alt") return;
      altHeld = e.type === "keydown";
      if (altHeld) holdTip();
      else releaseTip();
    };
    const onAttrKey = (e: KeyboardEvent) => {
      if (isTextField(e.target)) return;
      const attr = attributeFor(ui.treeAttrKeys, attrKeyToken(e));
      if (e.type === "keydown") heldAttr = attr ?? heldAttr;
      else if (attr === heldAttr) heldAttr = null;
    };
    // Alt+Tab moves focus away before the keyup arrives.
    const onBlur = () => {
      altHeld = false;
      heldAttr = null;
      releaseTip();
    };
    window.addEventListener("keydown", onAlt);
    window.addEventListener("keyup", onAlt);
    window.addEventListener("keydown", onAttrKey);
    window.addEventListener("keyup", onAttrKey);
    const onVis = () => {
      if (!document.hidden && spinning) invalidate();
    };
    document.addEventListener("visibilitychange", onVis);
    window.addEventListener("blur", onBlur);
    return () => {
      unmounted = true;
      cancelGpuWarm();
      speedAbort?.abort();
      endSpeed();
      if (model && !resumeCamera) remember("tree:camera", buildScope(), { version: loadedVersion, spec: activeSpec?.index, cx, cy, scale } satisfies TreeCamera);
      ro.disconnect();
      document.removeEventListener("visibilitychange", onVis);
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keydown", onShift);
      window.removeEventListener("keyup", onShift);
      window.removeEventListener("keydown", onAlt);
      window.removeEventListener("keyup", onAlt);
      window.removeEventListener("keydown", onAttrKey);
      window.removeEventListener("keyup", onAttrKey);
      window.removeEventListener("blur", onBlur);
      if (raf) cancelAnimationFrame(raf);
      if (spinTimer) clearTimeout(spinTimer);
      if (zoomTimer) clearTimeout(zoomTimer);
      clearTimeout(hoverTimer);
      clearTimeout(peekTimer);
      if (assets) assets.onReady = () => {};
      dropSet(tileSet);
      dropSet(fallbackSet);
      dropSet(overviewSet);
      spare.length = 0;
      tileSet = fallbackSet = overviewSet = null;
      gl?.destroy();
    };
  });
</script>

<div class="page" class:dockbottom={ui.treeBarDock === "bottom"} style:--bar-h="{barH}px">
  <div class="bar" bind:offsetHeight={barH}>
    <div class="group">
      {#if renaming}
        <input
          class="input spec"
          bind:value={renameDraft}
          onblur={commitRename}
          onkeydown={(e) => {
            if (e.key === "Enter") (e.target as HTMLInputElement).blur();
            if (e.key === "Escape") renaming = false;
          }}
        />
      {:else}
        <select class="select spec" value={activeSpec?.index ?? 1} onchange={onSpecChange} disabled={build.busy > 0} title={m.tree_spec_title()}>
          {#each build.specs as s}
            <option value={s.index}>{stripPobText(s.title)} ({s.allocatedNodeCount})</option>
          {/each}
        </select>
      {/if}
      <MoreMenu label={m.tree_spec_menu()} items={specMenu} />
      <span class="vr"></span>
      <select
        class="select sm cmp"
        value={compareIdx}
        onchange={(e) => (compareIdx = Number((e.target as HTMLSelectElement).value))}
        disabled={build.specs.length <= 1}
        title={m.tree_compare_title()}
      >
        <option value={0}>{m.tree_compare_off()}</option>
        {#each build.specs.filter((s) => !s.active) as s}
          <option value={s.index}>{m.tree_compare_vs({ title: stripPobText(s.title) })}</option>
        {/each}
      </select>
    </div>
    {#if game.isPoe2}
      <div class="seg" role="group" aria-label={m.tree_allocate_into()} title={m.tree_allocate_into_title()}>
        <button class:on={wsMode === 0} onclick={() => setWeaponSet(0)}>{m.tree_set_all()}</button>
        <button class="s1" class:on={wsMode === 1} aria-label={m.tree_set_1()} onclick={() => setWeaponSet(1)}>
          <span class="rn set1">I</span><span class="num" class:over={(build.tree?.weaponSet1PointsUsed ?? 0) > wsMax}>{build.tree?.weaponSet1PointsUsed ?? 0}/{wsMax}</span>
        </button>
        <button class="s2" class:on={wsMode === 2} aria-label={m.tree_set_2()} onclick={() => setWeaponSet(2)}>
          <span class="rn set2">II</span><span class="num" class:over={(build.tree?.weaponSet2PointsUsed ?? 0) > wsMax}>{build.tree?.weaponSet2PointsUsed ?? 0}/{wsMax}</span>
        </button>
        {#if wsCount === 3}
          <button class="s3" class:on={wsMode === 3} aria-label={m.tree_set_3()} onclick={() => setWeaponSet(3)}>
            <span class="rn set3">III</span><span class="num" class:over={(build.tree?.weaponSet3PointsUsed ?? 0) > wsMax}>{build.tree?.weaponSet3PointsUsed ?? 0}/{wsMax}</span>
          </button>
        {/if}
      </div>
    {/if}
    {#if build.info}
      {@const pts = build.info.points}
      <div class="group pts num" title={pts.requiredLevelText ?? ""}>
        <button class="select ascpick" class:none={!currentAsc} title={m.ov_asc_title()} aria-haspopup="dialog" onclick={openAscPicker}>
          {#if currentAsc}<span style:color={ascColour}>{currentAsc}</span>{:else}{m.tree_asc_choose()}{/if}
        </button>
        <span class="vr"></span>
        <label class="lvl">
          <span class="dim">{m.tree_level_short()}</span>
          <input
            class="input lvlin num"
            type="number"
            min="1"
            max="100"
            bind:value={levelDraft}
            onchange={commitLevel}
            onkeydown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
          />
        </label>
        <button
          class="btn sm lvlauto"
          class:on={build.info.levelAuto}
          aria-pressed={build.info.levelAuto}
          title={build.info.levelAuto ? m.sidebar_level_auto_on() : m.sidebar_level_auto_off()}
          onclick={() => build.setLevelAuto(!build.info?.levelAuto)}>{m.sidebar_level_auto()}</button
        >
        <span class="vr"></span>
        <span class:over={pts.used > pts.max}>{pts.used}<span class="dim">/{pts.max}</span></span>
        <span class="ascpts" class:over={pts.ascUsed > pts.ascMax}>{pts.ascUsed}<span class="dim">/{pts.ascMax}</span></span>
        <span class="dim">{m.tree_points_asc()}</span>
      </div>
    {/if}
    <div class="group">
      <span class="hinted">
        <input class="input search" placeholder={m.tree_search()} bind:value={search} bind:this={searchEl} oninput={clearFocus} onkeydown={(e) => e.key === "Enter" && jumpToMatch()} />
        {#if !search}<Kbd keys="Mod+F" hint />{/if}
      </span>
      {#if matches.size}<span class="dim num">{matches.size}</span>{/if}
      <button class="btn sm ghost icon" onclick={focusClass} title={m.tree_class_title()} aria-label={m.tree_center_class()}><Icon name="crosshair-simple" size={14} /></button>
      <button class="btn sm ghost icon" onclick={focusAscendancy} disabled={!currentAsc} title={currentAsc ? m.tree_ascendancy_title() : m.tree_center_asc_none()} aria-label={m.tree_center_asc()}><Icon name="crown-simple" size={14} /></button>
      <button class="btn sm ghost icon" onclick={fitAll} title={m.tree_fit_title()} aria-label={m.tree_fit()}><Icon name="corners-out" size={14} /></button>
      <span class="vr"></span>
      <button class="btn sm ghost icon" onclick={() => build.undo()} title={osKeys(m.tree_undo_title())} aria-label={m.tree_undo()}><Icon name="arrow-counter-clockwise" size={14} /></button>
      <button class="btn sm ghost icon" onclick={() => build.redo()} title={osKeys(m.tree_redo_title())} aria-label={m.tree_redo()}><Icon name="arrow-clockwise" size={14} /></button>
      <MoreMenu label={m.tree_link_menu()} icon="link" items={linkMenu} />
      {#if game.isPoe1}
        <button class="btn sm ghost" onclick={() => (timelessOpen = true)} title={m.tree_timeless_title()}>{m.tree_timeless()}</button>
      {/if}
      <span class="vr"></span>
      <button class="btn sm" class:on={ui.treeStatDiff} aria-pressed={ui.treeStatDiff} onclick={() => ui.setTreeStatDiff(!ui.treeStatDiff)} title={osKeys(m.tree_stat_diff_title())}>
        {m.tree_stat_diff()}
      </button>
      <button class="btn sm" class:on={powerOn} aria-pressed={powerOn} onclick={() => (powerOn = !powerOn)} title={m.tree_power_title()}>
        {m.tree_power()}
      </button>
      <select class="select sm unalloc" value={ui.treeUnalloc} onchange={(e) => ui.setTreeUnalloc((e.target as HTMLSelectElement).value as TreeUnalloc)} title={m.tree_unalloc_title()} aria-label={m.tree_unalloc_title()}>
        {#each TREE_UNALLOC as v (v)}
          <option value={v}>{UNALLOC_LABEL[v]()}</option>
        {/each}
      </select>
    </div>
    {#if powerOn}
      <div class="group">
        <select class="select sm" value={powerStat ?? ""} onchange={(e) => (powerStat = (e.target as HTMLSelectElement).value || null)} title={m.tree_power_stat_title()}>
          {#each powerStats as s}
            <option value={s.stat ?? ""}>{s.label}</option>
          {/each}
        </select>
        <select class="select sm depth" value={powerDepth ?? 0} onchange={(e) => { const v = Number((e.target as HTMLSelectElement).value); powerDepth = v || null; }} title={m.tree_power_depth_title()}>
          <option value={0}>{m.tree_depth_all()}</option>
          <option value={5}>≤ 5</option>
          <option value={10}>≤ 10</option>
          <option value={15}>≤ 15</option>
        </select>
        <button class="btn sm" class:on={showReport} aria-pressed={showReport} onclick={() => (showReport = !showReport)}>{m.tree_report()}</button>
        {#if powerBusy}
          <span class="dim num small">{m.tree_power_scoring()}{powerProgress ? ` ${powerProgress}%` : ""}</span>
        {:else if powerNote}
          <span class="dim num small" title={m.tree_power_note_title()}>{powerNote}</span>
        {:else if power}
          <span class="dim num small">{m.tree_power_counts({ count: Object.keys(power.nodes).length, seconds: (power.ms / 1000).toFixed(1) })}</span>
        {/if}
      </div>
    {/if}
    {#if urlPanel}
      <div class="group">
        <input class="input url" bind:value={urlDraft} placeholder={m.tree_url_placeholder()} readonly={urlPanel === "export"} onkeydown={(e) => e.key === "Enter" && urlPanel === "import" && importUrl()} />
        {#if urlPanel === "import"}
          <button class="btn sm primary" onclick={importUrl} disabled={!urlDraft.trim()}>{m.tree_import()}</button>
        {:else}
          <span class="dim small">{m.tree_copied()}</span>
        {/if}
        <button class="btn sm ghost" onclick={() => (urlPanel = null)}>{m.common_close()}</button>
      </div>
    {/if}
    <button class="dock" title={ui.treeBarDock === "top" ? m.tree_dock_bottom() : m.tree_dock_top()} onclick={() => ui.setTreeBarDock(ui.treeBarDock === "top" ? "bottom" : "top")}>
      <svg width="12" height="12" viewBox="0 0 12 12" fill="none" stroke="currentColor" stroke-width="1"><rect x="0.5" y="0.5" width="11" height="11" rx="1.5" /><path d={ui.treeBarDock === "top" ? "M0.5 8.5h11" : "M0.5 3.5h11"} /></svg>
    </button>
  </div>
  <div class="tree scope-dark" bind:this={wrap}>
    <!-- A lost WebGL context cannot be revived and an opaque 2D one would hide it, so a switch takes fresh canvases. -->
    {#key ui.treeGpu}
      <canvas class="gl" class:off={!glActive} bind:this={glCanvas} aria-hidden="true"></canvas>
      <canvas
        bind:this={canvas}
        class:panning
        onwheel={onWheel}
        onpointerenter={syncWrapRect}
        onpointerdown={onPointerDown}
        onpointermove={onPointerMove}
        onpointerup={onPointerUp}
        onpointerleave={onLeave}
        oncontextmenu={(e) => e.preventDefault()}
      ></canvas>
    {/key}
  
  
    {#if wsMode > 0}
      <div class="wsbadge" class:set2={wsMode === 2} class:set3={wsMode === 3}>{m.tree_weapon_set_badge({ set: "I".repeat(wsMode) })}</div>
    {/if}

    {#if speedStep}
      <div class="scanning" role="status">
        <span>{m.tree_speed_running()}</span>
        <span class="num">{speedStep}/{SPEED_STEPS}</span>
        <div class="scan-track"><div class="scan-fill" style:width="{(speedStep / SPEED_STEPS) * 100}%"></div></div>
      </div>
    {:else if powerOn && powerBusy}
      <div class="scanning" role="status">
        <span>{m.tree_scoring_nodes()}</span>
        <span class="num">{powerProgress}%</span>
        <div class="scan-track"><div class="scan-fill" class:idle={powerProgress === 0} style:width="{powerProgress || 100}%"></div></div>
      </div>
    {/if}

    {#if assetsMissing}
      <div class="notice">{#if import.meta.env.DEV}{m.tree_assets_missing_before()} <span class="mono">bun run sync</span>{m.tree_assets_missing_after()}{:else}{m.tree_assets_missing()}{/if}</div>
    {/if}
  
    {#if build.tree && onPreview}
      <div class="banner">
        <span>{m.tree_preview_on({ version: build.tree.treeVersion.replace("_", ".") })}</span>
      </div>
    {:else if build.tree && previewOffer}
      <div class="banner quiet">
        <span>{m.tree_preview_offer({ version: previewOffer.replace("_", ".") })}</span>
        <button class="btn sm primary" onclick={() => build.convertTree(false, previewOffer!)}>{m.tree_preview_try()}</button>
        <button class="btn sm ghost" aria-label={m.status_dismiss()} title={m.status_dismiss()} onclick={dismissPreview}><Icon name="x" size={12} /></button>
      </div>
    {:else if build.meta && build.tree && build.tree.treeVersion !== build.meta.latestTreeVersion}
      <div class="banner">
        <span>{m.tree_version_banner({ current: build.tree.treeVersion.replace("_", "."), latest: build.meta.latestTreeVersion.replace("_", ".") })}</span>
        <button class="btn sm primary" onclick={() => build.convertTree(false)}>{m.tree_convert_one()}</button>
        {#if build.specs.length > 1}
          <button class="btn sm" onclick={() => build.convertTree(true)}>{m.tree_convert_all()}</button>
        {/if}
      </div>
    {/if}
  
    {#if powerOn && showReport}
      <aside class="report">
        <div class="report-head">
          <span class="label">{m.tree_power_report()}</span>
          <span class="dim small">{power?.label ?? ""}</span>
        </div>
        <div class="report-tools">
          <div class="seg" role="radiogroup" aria-label={m.tree_report_sort()}>
            <button role="radio" aria-checked={reportSort === "point"} class:on={reportSort === "point"} onclick={() => (reportSort = "point")}>{m.tree_col_per_point()}</button>
            <button role="radio" aria-checked={reportSort === "node"} class:on={reportSort === "node"} onclick={() => (reportSort = "node")}>{m.tree_col_node_value()}</button>
          </div>
          <button class="btn sm" class:on={reportAnoints} aria-pressed={reportAnoints} title={m.tree_report_anoints_title()} onclick={toggleAnoints}>{m.tree_report_anoints()}</button>
        </div>
        <div class="report-cols label">
          {#if power?.stat}
            <span>{m.tree_col_node()}</span><span class="r" class:sorted={reportSort === "point"}>{m.tree_col_per_point()}</span><span class="r" class:sorted={reportSort === "node"}>{m.tree_col_node_value()}</span><span class="r">{m.tree_col_points()}</span>
          {:else}
            <span>{m.tree_col_node()}</span><span class="r">{reportSort === "node" ? m.tree_col_off() : m.tree_col_off_per_point()}</span><span class="r">{reportSort === "node" ? m.tree_col_def() : m.tree_col_def_per_point()}</span><span class="r">{m.tree_col_points()}</span>
          {/if}
        </div>
        <div class="report-list scroll-hint" {@attach scrollHint} class:stale={powerBusy}>
          {#each reportRows as r (r.key)}
            <button class="report-row" class:sel={focusNode === r.id} onclick={() => jumpTo(r.id)} onmouseenter={() => { const n = model?.nodes.get(r.id); if (n) setHover(n); }}>
              <span class="rn" class:notable={r.kind === "notable"} class:keystone={r.kind === "keystone"}>{r.name}</span>
              <span class="r num"><PobText text={r.a} /></span>
              <span class="r num"><PobText text={r.b} /></span>
              <span class="r num dim">{r.dist}</span>
            </button>
          {/each}
          {#if reportRows.length === 0}
            <div class="dim small pad">{powerBusy ? m.tree_scoring_nodes() : reportAnoints ? m.tree_no_anoint_improves() : m.tree_no_node_improves()}</div>
          {/if}
        </div>
      </aside>
    {/if}
  
    {#if loadError}
      <div class="overlay err">{loadError}</div>
    {:else if !model}
      <div class="overlay dim">{m.tree_loading()}</div>
    {/if}
  
    {#if attrMenu}
      <div class="menu" style:left={`${Math.min(attrMenu.x, w - 160)}px`} style:top={`${Math.min(attrMenu.y, h - 120)}px`}>
        <div class="label">{m.tree_attribute()}</div>
        <button class="mi" onclick={() => pickAttribute(1)}><span style:color="var(--c-life)">{m.tree_strength()}</span> {#if attrCap("str")}<kbd>{attrCap("str")}</kbd>{/if}</button>
        <button class="mi" onclick={() => pickAttribute(2)}><span style:color="var(--ok)">{m.tree_dexterity()}</span> {#if attrCap("dex")}<kbd>{attrCap("dex")}</kbd>{/if}</button>
        <button class="mi" onclick={() => pickAttribute(3)}><span style:color="var(--c-mana)">{m.tree_intelligence()}</span> {#if attrCap("int")}<kbd>{attrCap("int")}</kbd>{/if}</button>
      </div>
    {/if}
  
    {#if masteryMenu}
      <div class="menu mastery" style:left={`${Math.min(masteryMenu.x, w - 360)}px`} style:top={`${Math.min(masteryMenu.y, h - 40 * (masteryMenu.effects.length + 2))}px`}>
        <div class="label">{gameLocale.passive(masteryMenu.name)}</div>
        {#each masteryMenu.effects as e (e.effect)}
          <button
            class="mi effect"
            class:on={e.effect === masteryMenu.selected}
            disabled={e.takenBy != null && e.takenBy !== masteryMenu.id}
            title={e.takenBy != null && e.takenBy !== masteryMenu.id ? m.tree_mastery_taken() : ""}
            onclick={() => pickMastery(e.effect)}
          >
            {#each e.stats as s}<span>{gameLocale.statLine(s)}</span>{/each}
            {#if e.effect === compareMasteries.get(masteryMenu.id)}<span class="cmptag">{m.tree_compare_effect_tag()}</span>{/if}
          </button>
        {/each}
        <button class="mi dim" onclick={() => (masteryMenu = null)}>{m.common_cancel()}</button>
      </div>
    {/if}

    {#if optionMenu}
      <div class="menu mastery" style:left={`${Math.min(optionMenu.x, w - 360)}px`} style:top={`${Math.max(10, Math.min(optionMenu.y, h - 56 * (optionMenu.options.length + 1)))}px`}>
        <div class="label">{gameLocale.passive(optionMenu.name)}</div>
        {#each optionMenu.options as o (o.effect)}
          <button class="mi effect" class:on={o.effect === optionMenu.selected} onclick={() => pickOption(o.effect)}>
            {#if o.name}<span class="optname">{gameLocale.passive(o.name)}</span>{/if}
            {#each o.stats as s}<span>{gameLocale.statLine(s)}</span>{/each}
          </button>
        {/each}
        <button class="mi dim" onclick={() => (optionMenu = null)}>{m.common_cancel()}</button>
      </div>
    {/if}

    {#if coinMenu}
      <div class="menu mastery" style:left={`${Math.min(coinMenu.x, w - 360)}px`} style:top={`${Math.max(10, Math.min(coinMenu.y, h - 40 * (coinMenu.items.length + 3)))}px`}>
        <div class="label">{slotLabel(coinMenu.slot)}</div>
        {#each coinMenu.items as it (it.id)}
          <button class="mi coin" class:on={it.id === coinMenu.current} onclick={() => pickCoin(it.id)}>
            <span class="rarity" data-rarity={it.rarity ?? ""}>{gameLocale.itemName(it.title ?? it.name, it.rarity)}</span>
          </button>
        {:else}
          <div class="mi dim">{m.tree_coin_none()}</div>
        {/each}
        {#if coinMenu.current}<button class="mi" onclick={() => pickCoin(0)}>{m.tree_coin_remove()}</button>{/if}
        <button class="mi" onclick={() => { coinMenu = null; goTo("items"); }}>{m.tree_coin_items()}</button>
        <button class="mi dim" onclick={() => (coinMenu = null)}>{m.common_cancel()}</button>
      </div>
    {/if}

    {#if tattooMenu}
      <div class="menu mastery" style:left={`${Math.min(tattooMenu.x, w - 380)}px`} style:top={`${Math.min(tattooMenu.y, Math.max(h - 320, 10))}px`}>
        <div class="label">
          {gameLocale.passive(tattooMenu.info.nodeName)}
          <span class="dim num">{tattooMenu.info.count}/{tattooMenu.info.limit}</span>
        </div>
        <label class="mi chk">
          <input
            type="checkbox"
            checked={tattooLegacy}
            onchange={async (e) => {
              tattooLegacy = (e.target as HTMLInputElement).checked;
              const id = tattooMenu!.id;
              const info = await engine.nodeTattoos(id, tattooLegacy).catch(() => null);
              if (info && tattooMenu) tattooMenu = { ...tattooMenu, info };
            }}
          />
          {m.tree_legacy_tattoos()}
        </label>
        <div class="tatlist scroll-hint" {@attach scrollHint}>
          {#each tattooMenu.info.options as t (t.id)}
            <button class="mi effect" class:on={t.name === tattooMenu.info.applied?.name} onclick={() => pickTattoo(t.id)}>
              <span class="tatname">{gameLocale.base(t.name)}</span>
              {#each t.stats as s}<span class="dim small">{gameLocale.statLine(s)}</span>{/each}
            </button>
          {/each}
        </div>
        {#if tattooMenu.info.applied}
          <button class="mi danger" onclick={() => pickTattoo(null)}>{m.tree_reset_node()}</button>
        {/if}
        <button class="mi dim" onclick={() => (tattooMenu = null)}>{m.common_cancel()}</button>
      </div>
    {/if}

    <DialogPortal>
      {#if timelessOpen}
        <TimelessSearch onclose={() => (timelessOpen = false)} />
      {/if}

      {#if speedDone}
        <TreeSpeedReport result={speedDone.result} report={speedDone.report} gpu={speedDone.gpu} onclose={() => (speedDone = null)} />
      {/if}

      {#if classConfirm}
        <div class="modal">
          <div class="panel dialog">
            <div class="label">{m.tree_class_change()}</div>
            <p>{m.tree_class_change_body({ ascendancy: gameLocale.className(classConfirm.ascendClassName ?? classConfirm.className), className: gameLocale.className(classConfirm.className) })}</p>
            <div class="actions">
              <button class="btn" onclick={() => confirmClass("connect")}>{m.tree_connect_path()}</button>
              <button class="btn primary" onclick={() => confirmClass("reset")}>{m.tree_reset_and_switch()}</button>
              <button class="btn ghost" onclick={() => (classConfirm = null)}>{m.common_cancel()}</button>
            </div>
          </div>
        </div>
      {/if}
    </DialogPortal>
  
    {#if hover && !attrMenu && !masteryMenu && !optionMenu && !coinMenu}
      {@const ov = overrides[String(hover.id)]}
      {@const socketed = hover.kind === "socket" ? sockets.get(hover.id) : undefined}
      {@const notCalc = new Set(build.tree?.unsupported?.[String(hover.id)] ?? [])}
      {@const linked = keywords != null && [...(ov?.stats?.length ? ov.stats : hover.stats), ...(hover.masteryEffects ?? []).flatMap((e) => e.stats)].some((s) => keywords!.lines[s])}
      {@const place = held ?? { ...tipPlacement, top: tipTop() }}
      {@const cmpEffect = hover.kind === "mastery" ? compareMasteries.get(hover.id) : undefined}
      {@const cmpStats = cmpEffect != null ? (hover.masteryEffects?.find((e) => e.effect === cmpEffect)?.stats ?? null) : null}
      {@const sameAsCompare = cmpStats != null && allocated.has(hover.id) && cmpStats.join("\n") === (ov?.stats ?? []).join("\n")}
      <NodeTooltip
        node={hover}
        bind:el={tipEl}
        left={place.node}
        top={place.top}
        {keywords}
        interactive={held != null}
        hint={linked ? (held ? m.tree_keywords_pin_hint() : m.tree_keywords_hint()) : null}
        onpeek={(id, el) => peekKeyword(0, id, el)}
        onleave={cancelPeek}
        onpin={pinKeyword}
        override={hover.coin ? { name: slotLabel(hover.coin.slot) } : ov}
        {socketed}
        grant={hoverGrant}
        {notCalc}
        showMastery={!allocated.has(hover.id)}
        compareEffect={sameAsCompare ? null : cmpStats}
        recipe={hoverRecipe}
        blocked={hoverBlocked}
        diff={ui.treeStatDiff && statDiff && statDiff.id === hover.id ? statDiff : null}
      >
        {#snippet foot()}
          {@const node = hover!}
          {@const set = allocated.has(node.id) ? weaponSets.get(node.id) : undefined}
          {#if node.coin}
            <span>{coinLit.has(node.id) ? m.tree_coin_hint() : m.tree_coin_locked()}</span>
          {:else if set}
            <span style:color={WS_COLOUR[set]}>{m.tree_in_weapon_set({ set: "I".repeat(set) })}</span>
          {:else if !allocated.has(node.id) && hoverCost != null}
            <span>{m.tree_point_cost({ count: hoverCost })}</span>
          {:else if node.isVariant}
            <span>{m.tree_option_hint()}</span>
          {:else}
            <span></span>
          {/if}
        {/snippet}
      </NodeTooltip>
      {#if socketed && jewelTip && place.showJewel}
        <PobTooltip lines={jewelTip.lines} header={jewelTip.header} itemArt={jewelTip.itemArt} x={wrapRect.left + place.jewel} y={wrapRect.top + (held ? held.top : Math.min(mouse.y + 18, h - 60))} width={jewelTipW} />
      {/if}
    {/if}
    {#if keywords}
      {@const all = (gameLocale.keywords(keywords) ?? keywords).keywords}
      {#each pins as p (p.key)}
        <KeywordPopup
          keyword={all[p.id]}
          keywords={all}
          x={p.x}
          y={p.y}
          area={{ w, h }}
          up={p.up}
          pinned
          onpeek={(id, el) => peekKeyword(0, id, el)}
          onleave={cancelPeek}
          onpin={pinKeyword}
          onclose={() => (pins = pins.filter((q) => q.key !== p.key))}
          onmove={(x, y) => {
            p.x = x;
            p.y = y;
            p.up = false;
          }}
        />
      {/each}
      {#each peeks as p, i (p.key)}
        <KeywordPopup keyword={all[p.id]} keywords={all} x={p.x} y={p.y} area={{ w, h }} up={p.up} onpeek={(id, el) => peekKeyword(i + 1, id, el)} onleave={cancelPeek} onpin={pinKeyword} />
      {/each}
    {/if}
  </div>
  {#if ascOpen}<CharacterDialog mode="ascendancy" onclose={closeAscPicker} />{/if}
</div>

<style>
  .page {
    position: relative;
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
    --clear-top: calc(var(--bar-h, 0px) + 2 * var(--gap));
    --clear-bottom: var(--gap);
  }
  .page.dockbottom {
    --clear-top: var(--gap);
    --clear-bottom: calc(var(--bar-h, 0px) + 2 * var(--gap));
  }
  .tree {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
    background: var(--bg-0);
  }
  canvas {
    position: relative;
    display: block;
    cursor: var(--cursor-arrow, default);
    touch-action: none;
  }
  canvas.gl {
    position: absolute;
    inset: 0;
    pointer-events: none;
  }
  canvas.gl.off {
    display: none;
  }
  canvas.panning {
    cursor: grabbing;
  }
  .bar {
    position: absolute;
    z-index: 5;
    top: var(--gap);
    left: calc(var(--gap) + var(--rail-left, 0px));
    right: calc(var(--gap) + var(--rail-right, 0px));
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
    padding: 6px 34px 6px 10px;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .page.dockbottom .bar {
    top: auto;
    bottom: var(--gap);
    left: var(--gap);
    right: var(--gap);
  }
  .group {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 6px;
    min-width: 0;
    max-width: 100%;
  }
  .dock {
    position: absolute;
    top: 7px;
    right: 8px;
    appearance: none;
    border: 0;
    background: transparent;
    color: var(--fg-3);
    padding: 4px;
    border-radius: var(--r-1);
    display: grid;
    place-items: center;
    cursor: var(--cursor-pointer, pointer);
  }
  .dock:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .search {
    width: 220px;
    max-width: 100%;
    height: 24px;
  }
  .hinted {
    position: relative;
    display: flex;
    min-width: 0;
    max-width: 100%;
  }
  .spec {
    width: 220px;
    max-width: 100%;
    height: 24px;
    font-size: var(--fs-xs);
  }
  .url {
    width: 420px;
    max-width: 100%;
    height: 24px;
    font-family: var(--font-mono);
    font-size: var(--fs-2xs);
  }
  .vr {
    width: 1px;
    height: 16px;
    background: var(--line-1);
    margin: 0 2px;
  }
  .seg {
    display: inline-flex;
    height: 24px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .seg button {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    padding: 0 10px;
    border: 0;
    border-right: 1px solid var(--line-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .seg button.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .seg button.s1.on {
    background: color-mix(in oklab, var(--bad) 22%, var(--bg-1));
  }
  .seg button.s2.on {
    background: color-mix(in oklab, var(--ok) 22%, var(--bg-1));
  }
  .seg button.s3.on {
    background: color-mix(in oklab, var(--ws3) 22%, var(--bg-1));
  }
  .seg .rn {
    font-family: var(--font-ui);
    font-weight: 600;
  }
  .seg .num {
    color: var(--fg-3);
  }
  .seg button.on .num {
    color: var(--fg-1);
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
  .pts {
    gap: 4px;
    font-size: var(--fs-xs);
    color: var(--fg-0);
  }
  .ascpick {
    height: 22px;
    max-width: 180px;
    overflow: hidden;
    font-family: var(--font-ui);
    font-size: var(--fs-xs);
    font-weight: 600;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .ascpick:hover {
    border-color: var(--line-2);
  }
  .ascpick.none {
    font-weight: 400;
    color: var(--fg-1);
  }
  .lvl {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .lvlin {
    width: 52px;
    height: 22px;
    padding: 0 6px;
    font-size: var(--fs-xs);
    text-align: center;
  }
  .lvlin::-webkit-inner-spin-button {
    display: none;
  }
  .lvlauto {
    font-family: var(--font-ui);
    font-size: var(--fs-xs);
  }
  .ascpts {
    margin-left: 8px;
  }
  .seg .num.over,
  .pts .over {
    color: var(--bad);
  }
  .btn.icon {
    width: 24px;
    padding: 0;
    justify-content: center;
  }
  .wsbadge {
    position: absolute;
    top: var(--clear-top);
    left: calc(var(--gap) + var(--rail-left, 0px));
    padding: 5px 10px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    background: color-mix(in srgb, var(--bg-1) 90%, transparent);
    border: 1px solid color-mix(in oklab, var(--bad) 55%, var(--line-1));
    border-radius: var(--r-1);
    pointer-events: none;
  }
  .wsbadge.set2 {
    border-color: color-mix(in oklab, var(--ok) 55%, var(--line-1));
  }
  .wsbadge.set3 {
    border-color: color-mix(in oklab, var(--ws3) 55%, var(--line-1));
  }
  .select.sm {
    height: 22px;
    font-size: var(--fs-xs);
    width: 180px;
  }
  .select.sm.depth {
    width: 72px;
  }
  .select.sm.cmp {
    width: 150px;
  }
  .select.sm.unalloc {
    width: auto;
  }
  .report {
    position: absolute;
    top: var(--clear-top);
    right: calc(var(--gap) + var(--rail-right, 0px));
    bottom: var(--clear-bottom);
    width: 400px;
    display: flex;
    flex-direction: column;
    background: color-mix(in srgb, var(--bg-1) 92%, transparent);
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    overflow: hidden;
  }
  .report-head {
    display: flex;
    justify-content: space-between;
    align-items: baseline;
    padding: 8px 10px 6px;
    border-bottom: 1px solid var(--line-0);
  }
  .report-cols,
  .report-row {
    display: grid;
    grid-template-columns: 1fr 92px 92px 28px;
    gap: 8px;
    padding: 4px 10px;
    align-items: baseline;
  }
  .report-cols {
    border-bottom: 1px solid var(--line-0);
  }
  .report-cols .sorted {
    color: var(--fg-0);
  }
  .report-tools {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--line-0);
  }
  .rn.notable {
    color: var(--c-currency);
  }
  .rn.keystone {
    color: var(--c-rare);
  }
  .report-list {
    flex: 1;
    overflow-y: auto;
  }
  .report-list.stale {
    opacity: 0.45;
  }
  .scanning {
    position: absolute;
    top: var(--clear-top);
    left: 50%;
    transform: translateX(-50%);
    display: grid;
    grid-template-columns: auto auto;
    justify-content: space-between;
    gap: 6px 16px;
    min-width: 220px;
    padding: 8px 12px;
    background: color-mix(in srgb, var(--bg-1) 92%, transparent);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    font-size: var(--fs-xs);
    color: var(--fg-0);
    pointer-events: none;
  }
  .scanning .num {
    font-family: var(--font-num);
  }
  .scan-track {
    grid-column: 1 / -1;
    height: 4px;
    border-radius: 2px;
    background: var(--bg-3);
    overflow: hidden;
  }
  .scan-fill {
    height: 100%;
    background: var(--focus);
    transition: width 120ms linear;
  }
  .scan-fill.idle {
    animation: scan-wait 1.4s ease-in-out infinite;
  }
  @keyframes scan-wait {
    0%,
    100% {
      opacity: 0.35;
    }
    50% {
      opacity: 1;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .scan-fill.idle {
      animation: none;
    }
  }
  .report-row {
    appearance: none;
    width: 100%;
    border: 0;
    border-bottom: 1px solid var(--line-0);
    background: transparent;
    color: var(--fg-1);
    font-size: var(--fs-xs);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .report-row:hover {
    background: var(--bg-2);
    color: var(--fg-0);
  }
  .report-row.sel {
    background: color-mix(in oklab, var(--focus) var(--sel-mix), var(--bg-1));
    color: var(--fg-0);
  }
  .rn {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .r {
    text-align: right;
  }
  .pad {
    padding: 10px;
  }
  .small {
    font-size: var(--fs-xs);
  }
  .banner {
    position: absolute;
    left: var(--gap);
    right: var(--gap);
    bottom: var(--clear-bottom);
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    background: color-mix(in srgb, var(--bg-1) 92%, transparent);
    border: 1px solid color-mix(in oklab, var(--warn) 55%, var(--line-1));
    border-radius: var(--r-1);
  }
  .banner.quiet {
    border-color: var(--line-1);
  }
  .banner span {
    flex: 1;
  }
  .notice {
    position: absolute;
    left: var(--gap);
    bottom: var(--clear-bottom);
    padding: 6px 10px;
    font-size: var(--fs-xs);
    color: var(--warn);
    background: color-mix(in srgb, var(--bg-1) 90%, transparent);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
  }
  .overlay {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    font-size: var(--fs-sm);
    pointer-events: none;
  }
  .overlay.err {
    color: var(--bad);
  }
  .menu {
    position: absolute;
    /* Above the hover tooltip, which would otherwise cover the menu. */
    z-index: 3;
    min-width: 150px;
    padding: 6px;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-pop);
    display: flex;
    flex-direction: column;
    gap: 2px;
  }
  .menu .label {
    padding: 2px 6px 6px;
  }
  .mi {
    appearance: none;
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 12px;
    padding: 5px 8px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-0);
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
    text-align: left;
  }
  .mi:hover {
    background: var(--bg-hover);
  }
  .menu.mastery {
    min-width: 280px;
    max-width: 380px;
  }
  .mi.effect {
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
    font-size: var(--fs-xs);
    white-space: normal;
  }
  .tatlist {
    max-height: 260px;
    overflow: auto;
  }
  .tatname {
    color: var(--fg-0);
  }
  .optname {
    font-weight: 600;
  }
  .mi.chk {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .mi.danger {
    color: var(--bad);
  }
  .mi.effect.on {
    color: var(--ok);
  }
  .cmptag {
    color: var(--ok);
    font-size: var(--fs-xs);
  }
  .mi:disabled {
    color: var(--fg-4);
    cursor: var(--cursor-arrow, default);
  }
  .mi.dim {
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
  .mi.coin.on {
    background: var(--bg-active);
  }
  .mi [data-rarity="UNIQUE"] {
    color: var(--c-unique);
  }
  .mi [data-rarity="RARE"] {
    color: var(--c-rare);
  }
  .mi [data-rarity="MAGIC"] {
    color: var(--c-magic);
  }
  .modal {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--backdrop);
  }
  .dialog {
    width: 440px;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .dialog p {
    margin: 0;
    font-size: var(--fs-sm);
    color: var(--fg-1);
    line-height: 1.45;
  }
  .actions {
    display: flex;
    gap: 6px;
    justify-content: flex-end;
    flex-wrap: wrap;
  }
</style>
