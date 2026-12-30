<script lang="ts">
  import { onMount } from "svelte";
  import type { SocketedJewel, Tooltip } from "$lib/engine.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { pobColor, weaponSetMap } from "$lib/tree/art";
  import { AssetStore } from "$lib/tree/assets";
  import { TreeGL, cssColor } from "$lib/tree/gl";
  import { NodeIndex, parseTree, withAscendancyOnHub, withDynamicNodes, withHiddenNodes, type TNode, type TreeModel } from "$lib/tree/model";
  import { NO_IDS, glBelow, glMarks, glNodes, glRings, markPlan, ringPlan, type MarkSet, type Scene } from "$lib/tree/scene";
  import { call, get } from "./api";
  import { num, phone } from "./data.svelte";
  import Pob from "./Pob.svelte";
  import Sheet from "./Sheet.svelte";
  import Tip from "./Tip.svelte";

  $effect(() => phone.need("core"));
  $effect(() => phone.need("tree"));

  let wrap = $state<HTMLDivElement | null>(null);
  let canvas = $state<HTMLCanvasElement | null>(null);
  let base = $state.raw<TreeModel | null>(null);
  let assets = $state.raw<AssetStore | null>(null);
  let status = $state("Loading the tree…");
  let retry = $state(false);
  let assetsGen = $state(0);
  let selected = $state.raw<TNode | null>(null);

  const info = $derived(phone.info);
  const t = $derived(phone.tree);
  const asc = $derived(info?.ascendClassName && info.ascendClassName !== "None" ? info.ascendClassName : null);
  const model = $derived.by(() => {
    if (!base) return null;
    const dyn = withHiddenNodes(withDynamicNodes(base, t?.dynamicNodes ?? [], t?.dynamicGroups ?? []), t?.hiddenNodes ?? []);
    return withAscendancyOnHub(dyn, asc);
  });
  const index = $derived(model ? new NodeIndex(model.nodes.values()) : null);
  const alloc = $derived(new Set(t?.allocatedNodes ?? []));
  const granted = $derived(new Map((t?.grantedNodes ?? []).map((g) => [g.id, g])));
  const ws = $derived(weaponSetMap(t));
  const overrides = $derived(t?.overrides ?? {});
  const ovAny = $derived(Object.keys(overrides).length > 0);
  const coinNodes = $derived(model ? [...model.nodes.values()].filter((n) => n.coin && !n.hidden) : []);
  const coins = $derived(new Map((t?.coins ?? []).map((c) => [c.slot, c])));
  const coinLit = $derived(new Set(coinNodes.filter((n) => coins.get(n.coin!.slot)?.shown).map((n) => n.id)));
  const sockets = $derived.by(() => {
    const out = new Map<number, SocketedJewel>((t?.sockets ?? []).map((s) => [s.nodeId, s]));
    for (const n of coinNodes) {
      const c = coins.get(n.coin!.slot);
      if (c?.shown && c.itemId) out.set(n.id, { nodeId: n.id, itemId: c.itemId, name: c.name ?? "", title: null, baseName: n.coin!.art, rarity: c.rarity, radiusIndex: null, radiusLabel: null, conqueror: null, radiusKeystones: null });
    }
    return out;
  });
  const ascNodes = $derived(model?.classes.flatMap((c) => c.ascendancies).find((a) => a.name === asc)?.replace ?? asc);

  let query = $state("");
  let searching = $state(false);
  let hit = $state(0);
  const words = $derived(query.trim().toLowerCase());
  const matchList = $derived.by(() => {
    if (!model || words.length < 2) return [];
    const ov = overrides;
    const out: TNode[] = [];
    for (const n of model.nodes.values()) {
      if (n.hidden || n.kind === "classStart" || n.kind === "ascStart" || n.kind === "onlyImage") continue;
      if (n.asc !== null && n.asc !== ascNodes) continue;
      const o = ov[String(n.id)];
      const name = (o?.name ?? n.name).toLowerCase();
      if (name.includes(words) || (o?.stats ?? n.stats).some((s) => s.toLowerCase().includes(words))) out.push(n);
    }
    return out.sort((a, b) => Number(alloc.has(b.id)) - Number(alloc.has(a.id)) || a.y - b.y || a.x - b.x);
  });
  const match = $derived(new Set(matchList.map((n) => n.id)));

  function scene(): Scene {
    return {
      alloc,
      granted,
      ws,
      mode: 0,
      ov: overrides,
      ovAny,
      sockets,
      coinLit,
      asc,
      ascNodes,
      cls: info?.className ?? null,
      hover: null,
      path: NO_IDS,
      dep: NO_IDS,
      reveal: NO_IDS,
      match,
      cmp: null,
      heat: null,
      radii: phone.radii,
      keystoneRadii: t?.keystoneRadii ?? [],
      unalloc: 1,
    };
  }

  let G: TreeGL | null = null;
  let glModel: TreeModel | null = null;
  let kBase: unknown[] | null = null;
  let kMarks: unknown[] | null = null;
  let kRings: unknown[] | null = null;
  let cx = 0;
  let cy = 0;
  let scale = 0.05;
  let w = 0;
  let h = 0;
  let dpr = 1;
  let frame = 0;
  let fitted: TreeModel | null = null;
  const bg = () => cssColor(getComputedStyle(document.documentElement).getPropertyValue("--bg-0").trim() || "#000");
  const colors = () => {
    const cs = getComputedStyle(document.documentElement);
    return { edgeAlloc: cs.getPropertyValue("--fg-0").trim() || "#fff", search: cs.getPropertyValue("--warn").trim() || "#e7b04e", match: cs.getPropertyValue("--tree-match").trim() || "#f23fb0" };
  };
  const same = (a: unknown[] | null, b: unknown[]) => !!a && a.length === b.length && a.every((v, i) => v === b[i]);
  const ringColor = (code: string) => pobColor(code, colors().search);

  function invalidate() {
    if (!frame) frame = requestAnimationFrame(draw);
  }

  function draw() {
    frame = 0;
    const M = model;
    const A = assets;
    if (!G || !M || !A || !w || !h) return;
    if (fitted !== M) {
      fit();
      fitted = M;
    }
    const S = scene();
    if (glModel !== M) {
      G.setModel(M);
      glModel = M;
      kBase = kMarks = kRings = null;
    }
    const kb = [M, A, S.alloc, S.granted, S.ws, S.ov, S.sockets, S.coinLit, S.asc, S.cls];
    if (!same(kBase, kb)) {
      G.set("below", glBelow(M, A, S));
      G.set("nodes", glNodes(M, A, S));
      kBase = kb;
    }
    const km = [M, S.match, S.granted, selected];
    if (!same(kMarks, km)) {
      const sets: MarkSet[] = markPlan(M, S, colors());
      if (selected) sets.push({ nodes: [selected], pad: 9, width: 2, color: colors().edgeAlloc, dash: false });
      G.set("marks", sets.length ? glMarks(sets) : null);
      kMarks = km;
    }
    const kr = [M, A, S.radii, S.sockets, S.alloc, selected, assetsGen];
    if (!same(kRings, kr)) {
      const rings = ringPlan(M, A, { ...S, hover: selected?.kind === "socket" ? selected : null }, ringColor);
      G.set("rings", rings.length ? glRings(A, rings, 0) : null);
      kRings = kr;
    }
    if (G.draw({ cx, cy, scale, w, h, dpr }, bg())) invalidate();
  }

  const clamp = (s: number) => Math.min(1.2, Math.max(0.012, s));

  function fit(all = false) {
    const M = model;
    if (!M) return;
    const b = { minX: Infinity, minY: Infinity, maxX: -Infinity, maxY: -Infinity };
    const take = (n: TNode) => {
      b.minX = Math.min(b.minX, n.x);
      b.maxX = Math.max(b.maxX, n.x);
      b.minY = Math.min(b.minY, n.y);
      b.maxY = Math.max(b.maxY, n.y);
    };
    if (!all) for (const id of alloc) if (M.nodes.get(id)?.asc === null) take(M.nodes.get(id)!);
    if (!Number.isFinite(b.minX) || b.maxX - b.minX < 2000) Object.assign(b, M.bounds);
    cx = (b.minX + b.maxX) / 2;
    cy = (b.minY + b.maxY) / 2;
    scale = clamp(Math.min(w / (b.maxX - b.minX + 600), (h - 120) / (b.maxY - b.minY + 600)));
  }

  function centreOn(n: TNode) {
    cx = n.x;
    cy = n.y;
    scale = Math.max(scale, 0.25);
    invalidate();
  }

  function resize() {
    if (!canvas || !wrap) return;
    const r = wrap.getBoundingClientRect();
    dpr = Math.min(window.devicePixelRatio || 1, 3);
    w = r.width;
    h = r.height;
    canvas.width = Math.round(w * dpr);
    canvas.height = Math.round(h * dpr);
    invalidate();
  }

  async function loadVersion(v: string) {
    status = "Loading the tree…";
    retry = false;
    try {
      const res = await get(`/tree/TreeData/${v}/tree.json`);
      if (!res.ok) throw new Error(String(res.status));
      const parsed = parseTree(v, await res.text());
      const fetchAsset = (file: string) => get(`/tree/${file}`);
      const latest = phone.latestTree;
      const store = (await AssetStore.load(v, fetchAsset)) ?? (latest && latest !== v ? await AssetStore.load(latest, fetchAsset) : null);
      if (phone.tree?.treeVersion !== v) {
        store?.dispose();
        return;
      }
      assets?.dispose();
      store?.subscribe(() => {
        assetsGen++;
        invalidate();
      });
      base = parsed;
      assets = store;
      status = store ? "" : "PoB Redux has no tree art for this version.";
    } catch {
      status = "PoB Redux could not send the tree.";
      retry = true;
    }
  }

  let loading = "";
  $effect(() => {
    const v = phone.tree?.treeVersion;
    if (!v || v === loading) return;
    loading = v;
    void loadVersion(v);
  });

  $effect(() => {
    void [model, assets, alloc, granted, sockets, match, selected, phone.radii, assetsGen];
    invalidate();
  });

  onMount(() => {
    if (!canvas) return;
    G = TreeGL.create(
      canvas,
      (file, fmax, maxDim) => assets?.sheet(file, fmax, maxDim) ?? null,
      () => {
        G = null;
        status = "The browser stopped drawing the tree. Reload the page.";
      },
      true,
    );
    if (!G) status = "This browser cannot draw the tree.";
    const ro = new ResizeObserver(resize);
    if (wrap) ro.observe(wrap);
    resize();
    return () => {
      ro.disconnect();
      cancelAnimationFrame(frame);
      G?.destroy();
      G = null;
      assets?.dispose();
    };
  });

  const pts = new Map<number, { x: number; y: number }>();
  let pan: { x: number; y: number; cx: number; cy: number } | null = null;
  let pinch: { d: number; s: number; wx: number; wy: number } | null = null;
  let tap: { x: number; y: number; t: number } | null = null;
  let lastTap: { x: number; y: number; t: number } | null = null;

  const local = (e: PointerEvent | WheelEvent) => {
    const r = canvas!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  };
  const toWorld = (x: number, y: number): [number, number] => [cx + (x - w / 2) / scale, cy + (y - h / 2) / scale];
  const mid = () => {
    const [a, b] = [...pts.values()];
    return { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2, d: Math.hypot(a.x - b.x, a.y - b.y) || 1 };
  };
  function startPan() {
    const [p] = [...pts.values()];
    pan = p ? { x: p.x, y: p.y, cx, cy } : null;
  }
  function startPinch() {
    const m = mid();
    const [wx, wy] = toWorld(m.x, m.y);
    pinch = { d: m.d, s: scale, wx, wy };
    pan = null;
  }

  function down(e: PointerEvent) {
    canvas!.setPointerCapture(e.pointerId);
    pts.set(e.pointerId, local(e));
    if (pts.size === 1) {
      const p = local(e);
      tap = { ...p, t: performance.now() };
      startPan();
    } else if (pts.size === 2) {
      tap = null;
      startPinch();
    }
  }
  function move(e: PointerEvent) {
    if (!pts.has(e.pointerId)) return;
    const p = local(e);
    pts.set(e.pointerId, p);
    if (pinch && pts.size >= 2) {
      const m = mid();
      scale = clamp(pinch.s * (m.d / pinch.d));
      cx = pinch.wx - (m.x - w / 2) / scale;
      cy = pinch.wy - (m.y - h / 2) / scale;
      invalidate();
    } else if (pan) {
      if (tap && Math.hypot(p.x - tap.x, p.y - tap.y) > 8) tap = null;
      cx = pan.cx - (p.x - pan.x) / scale;
      cy = pan.cy - (p.y - pan.y) / scale;
      invalidate();
    }
  }
  function up(e: PointerEvent) {
    if (!pts.delete(e.pointerId)) return;
    if (pts.size === 1) {
      pinch = null;
      startPan();
      return;
    }
    if (pts.size > 0) return;
    pan = pinch = null;
    const p = local(e);
    if (!tap || performance.now() - tap.t > 400) return;
    tap = null;
    const [wx, wy] = toWorld(p.x, p.y);
    const n = index?.nearest(wx, wy, (x) => x.kind !== "classStart" && x.kind !== "ascStart" && (x.asc === null || x.asc === ascNodes));
    if (n) {
      lastTap = null;
      select(n);
      return;
    }
    const now = performance.now();
    if (lastTap && now - lastTap.t < 320 && Math.hypot(p.x - lastTap.x, p.y - lastTap.y) < 30) {
      lastTap = null;
      zoomAt(p.x, p.y, 2);
    } else {
      lastTap = { ...p, t: now };
    }
  }
  function zoomAt(x: number, y: number, k: number) {
    const [wx, wy] = toWorld(x, y);
    scale = clamp(scale * k);
    cx = wx - (x - w / 2) / scale;
    cy = wy - (y - h / 2) / scale;
    invalidate();
  }
  function wheel(e: WheelEvent) {
    e.preventDefault();
    const p = local(e);
    zoomAt(p.x, p.y, Math.exp(-e.deltaY * 0.0015));
  }

  let open = $state(false);
  let jewelTip = $state<Tooltip | null | "error">(null);
  function select(n: TNode) {
    selected = n;
    open = true;
    jewelTip = null;
    const j = sockets.get(n.id);
    if (j && n.kind === "socket") {
      call<Tooltip>("item_tooltip", { itemId: j.itemId, slotName: false, statDifferences: false }).then(
        (tt) => selected === n && (jewelTip = tt),
        () => selected === n && (jewelTip = "error"),
      );
    }
  }
  $effect(() => {
    if (!open) selected = null;
  });

  function step(d: number) {
    if (!matchList.length) return;
    hit = (hit + d + matchList.length) % matchList.length;
    centreOn(matchList[hit]);
  }
  $effect(() => {
    void words;
    hit = 0;
  });
  function submit(e: SubmitEvent) {
    e.preventDefault();
    if (matchList.length) centreOn(matchList[hit]);
    (document.activeElement as HTMLElement | null)?.blur();
  }

  const KIND: Record<string, string> = { normal: "Passive", notable: "Notable", keystone: "Keystone", socket: "Jewel socket", mastery: "Mastery" };
  const sel = $derived.by(() => {
    const n = selected;
    if (!n) return null;
    const o = overrides[String(n.id)];
    const g = granted.get(n.id);
    const set = ws.get(n.id);
    const state = alloc.has(n.id) ? (set ? `Allocated in weapon set ${set}` : "Allocated") : g ? `Granted by ${g.source ?? "an item"}` : coinLit.has(n.id) ? "Lit by a coin" : "Not allocated";
    const kind = n.coin ? "Coin socket" : n.asc ? `${n.asc} ascendancy` : (KIND[n.kind] ?? "Passive");
    return { name: o?.name ?? n.name, kind, state, lit: alloc.has(n.id) || !!g, stats: o?.stats?.length ? o.stats : n.stats, reminder: n.reminder, jewel: sockets.get(n.id) ?? null };
  });
  const points = $derived(info?.points);
</script>

<div class="tree" bind:this={wrap}>
  <canvas bind:this={canvas} onpointerdown={down} onpointermove={move} onpointerup={up} onpointercancel={up} onwheel={wheel} aria-label="Passive tree"></canvas>

  {#if status}
    <div class="status">
      <p>{status}</p>
      {#if retry && phone.tree}<button type="button" onclick={() => loadVersion(phone.tree!.treeVersion)}>Try again</button>{/if}
    </div>
  {/if}

  {#if searching}
    <form class="bar search" role="search" onsubmit={submit}>
      <Icon name="magnifying-glass" size={16} />
      <!-- svelte-ignore a11y_autofocus -->
      <input type="search" bind:value={query} placeholder="Search passives…" enterkeyhint="search" autocomplete="off" spellcheck="false" aria-label="Search passives" autofocus />
      {#if words.length >= 2}<span class="count num" aria-live="polite">{matchList.length ? `${hit + 1} of ${matchList.length}` : "None"}</span>{/if}
      <button type="button" aria-label="Previous match" disabled={!matchList.length} onclick={() => step(-1)}><Icon name="arrow-up" size={18} /></button>
      <button type="button" aria-label="Next match" disabled={!matchList.length} onclick={() => step(1)}><Icon name="arrow-down" size={18} /></button>
      <button type="button" aria-label="Close search" onclick={() => ((searching = false), (query = ""))}><Icon name="x" size={18} /></button>
    </form>
  {:else}
    <div class="bar">
      {#if points}
        <span class="pill num">
          {num(points.used)} / {num(points.max)} points
          {#if points.ascMax}<span class="asc">{points.ascUsed} / {points.ascMax} ascendancy</span>{/if}
        </span>
      {/if}
      <span class="spacer"></span>
      <button type="button" class="round" aria-label="Search the tree" onclick={() => (searching = true)}><Icon name="magnifying-glass" size={18} /></button>
      <button type="button" class="round" aria-label="Show the whole build" onclick={() => (fit(), invalidate())}><Icon name="corners-out" size={18} /></button>
    </div>
  {/if}
</div>

<Sheet bind:open title={sel?.name ?? ""}>
  {#if sel}
    <p class="kind">{sel.kind}<span class={{ lit: sel.lit }}>{sel.state}</span></p>
    {#if sel.stats.length}
      <ul class="stats">
        {#each sel.stats as line, i (i)}<li><Pob text={line} /></li>{/each}
      </ul>
    {/if}
    {#if sel.reminder?.length}
      {#each sel.reminder as r, i (i)}<p class="reminder">{r}</p>{/each}
    {/if}
    {#if sel.jewel}
      <div class="jewel"><Tip tip={jewelTip} /></div>
    {:else if selected?.kind === "socket" && !selected.coin}
      <p class="reminder">No jewel in this socket.</p>
    {/if}
  {/if}
</Sheet>

<style>
  .tree {
    position: relative;
    height: 100%;
    overflow: hidden;
    background: var(--bg-0);
  }
  canvas {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    touch-action: none;
    display: block;
  }
  .status {
    position: absolute;
    inset: 45% 16px auto;
    margin: 0;
    display: grid;
    justify-items: center;
    gap: 12px;
    text-align: center;
    color: var(--fg-3);
    pointer-events: none;
  }
  .status p {
    margin: 0;
  }
  .status button {
    pointer-events: auto;
    min-height: 44px;
    padding: 0 18px;
    border: 1px solid var(--line-2);
    border-radius: 999px;
    background: var(--bg-1);
    color: var(--fg-1);
    font: inherit;
  }
  .bar {
    position: absolute;
    top: 10px;
    left: 10px;
    right: 10px;
    display: flex;
    align-items: center;
    gap: 8px;
    pointer-events: none;
  }
  .bar > * {
    pointer-events: auto;
  }
  .spacer {
    flex: 1;
    pointer-events: none !important;
  }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 10px;
    min-height: 36px;
    padding: 0 14px;
    border: 1px solid var(--line-2);
    border-radius: 18px;
    background: color-mix(in oklab, var(--bg-1) 88%, transparent);
    color: var(--fg-0);
    font-size: 14px;
    white-space: nowrap;
  }
  .asc {
    padding-left: 10px;
    border-left: 1px solid var(--line-2);
    color: var(--fg-2);
  }
  .round,
  .search button {
    display: grid;
    place-items: center;
    width: 40px;
    height: 40px;
    border: 1px solid var(--line-2);
    border-radius: 20px;
    background: color-mix(in oklab, var(--bg-1) 88%, transparent);
    color: var(--fg-0);
    flex: none;
  }
  .search {
    min-height: 44px;
    padding: 0 4px 0 12px;
    border: 1px solid var(--line-2);
    border-radius: 22px;
    background: var(--bg-1);
    color: var(--fg-2);
    pointer-events: auto;
  }
  .search input {
    flex: 1;
    min-width: 0;
    height: 40px;
    border: 0;
    background: none;
    color: var(--fg-0);
    font: inherit;
    font-size: 16px;
    outline: none;
  }
  .search button {
    width: 36px;
    height: 36px;
    border: 0;
    background: none;
  }
  .search button:disabled {
    color: var(--fg-4);
  }
  .count {
    color: var(--fg-2);
    font-size: 13px;
    white-space: nowrap;
  }
  .kind {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 4px 12px;
    margin: 0 0 10px;
    color: var(--fg-2);
    font-size: 14px;
  }
  .kind span {
    color: var(--fg-3);
  }
  .kind span.lit {
    color: var(--fg-0);
  }
  .stats {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .stats li {
    padding: 5px 0;
    border-top: 1px solid var(--line-0);
    color: var(--c-magic);
    font-size: 15px;
    line-height: 1.4;
  }
  .reminder {
    margin: 10px 0 0;
    color: var(--fg-3);
    font-size: 13px;
  }
  .jewel {
    margin-top: 14px;
    padding-top: 12px;
    border-top: 1px solid var(--line-1);
  }
</style>
