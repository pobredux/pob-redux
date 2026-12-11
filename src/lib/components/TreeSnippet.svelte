<script module lang="ts">
  import { engine, type JewelRadius } from "$lib/engine.svelte";

  const radiiFor = new Map<string, Promise<JewelRadius[]>>();
  function loadRadii(version: string): Promise<JewelRadius[]> {
    let p = radiiFor.get(version);
    if (!p) {
      p = engine.jewelRadii().then(
        (r) => r.radii,
        () => [],
      );
      radiiFor.set(version, p);
    }
    return p;
  }
</script>

<script lang="ts">
  import { build } from "$lib/state/build.svelte";
  import { loadTree, type LoadedTree } from "$lib/tree/load";
  import { withDynamicNodes, type TEdge, type TreeModel } from "$lib/tree/model";
  import type { AssetStore } from "$lib/tree/assets";
  import { LINE, OFF_SHADE, SET_TINT, drawCircularAsset, jewelArt, timelessRings, type LineState } from "$lib/tree/art";

  let { nodeId, width, height }: { nodeId: number; width: number; height: number } = $props();

  let canvas = $state<HTMLCanvasElement>();
  let tree = $state<LoadedTree | null>(null);
  let radii = $state<JewelRadius[]>([]);

  $effect(() => {
    const v = build.tree?.treeVersion;
    if (!v) return;
    let live = true;
    Promise.all([loadTree(v), loadRadii(v)])
      .then(([t, r]) => {
        if (!live) return;
        tree = t;
        radii = r;
      })
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  const model = $derived(tree ? withDynamicNodes(tree.model, build.tree?.dynamicNodes ?? [], build.tree?.dynamicGroups ?? []) : null);

  // PoB's socket viewer (ItemSlotHelper.DrawViewer) frames the tree at this fixed zoom.
  const ZOOM = 17;
  const EDGE_ORDER: LineState[] = ["Normal", "Active", "Set1", "Set2"];
  const KEYSTONE_INNER = 150;

  function draw() {
    const M = model;
    const T = build.tree;
    const centre = M?.nodes.get(nodeId);
    if (!canvas || !M || !T || !centre) return;
    const A = tree?.assets ?? null;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(width * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.imageSmoothingQuality = "high";
    const css = getComputedStyle(canvas);
    ctx.fillStyle = css.getPropertyValue("--bg-0").trim() || "#000";
    ctx.fillRect(0, 0, width, height);

    const k = (Math.min(width, height) * ZOOM) / (Math.min(M.bounds.maxX - M.bounds.minX, M.bounds.maxY - M.bounds.minY) * 1.1);
    const hw = width / 2 / k;
    const hh = height / 2 / k;
    const tx = (x: number) => (x - centre.x) * k + width / 2;
    const ty = (y: number) => (y - centre.y) * k + height / 2;
    const near = (x: number, y: number, pad: number) => Math.abs(x - centre.x) <= hw + pad && Math.abs(y - centre.y) <= hh + pad;

    const alloc = new Set(T.allocatedNodes);
    const granted = new Set(T.grantedNodes.map((g) => g.id));
    const lit = (id: number) => alloc.has(id) || granted.has(id);
    const sets = new Map<number, number>([...T.weaponSet1Nodes.map((id) => [id, 1] as const), ...T.weaponSet2Nodes.map((id) => [id, 2] as const)]);
    const ov = T.overrides;
    const sockets = new Map(T.sockets.map((s) => [s.nodeId, s]));

    if (A) {
      A.tile(ctx, "Background2", width, height, 100);
      drawPlates(ctx, A, M, T.className, T.ascendClassName, k, tx, ty, near);
      for (const n of M.nodes.values()) {
        if (n.hidden || n.asc || n.kind === "classStart" || n.kind === "onlyImage") continue;
        const o = ov[String(n.id)];
        const effect = o?.effect ?? n.effect;
        if (!effect) continue;
        let reach = n.size.effect;
        if (o?.effect) {
          const r = A.rect(o.effect);
          if (!r) continue;
          reach = r.ow * (M.poe1 ? 1.33 : 1);
        } else if (reach <= 0) continue;
        if (!near(n.x, n.y, reach)) continue;
        ctx.globalAlpha = (o?.effect && o.effect !== n.effect) || lit(n.id) ? 1 : 0.15;
        A.draw(ctx, effect, tx(n.x), ty(n.y), reach * k, reach * k);
      }
      ctx.globalAlpha = 1;
    }

    const buckets = new Map<LineState, TEdge[]>(EDGE_ORDER.map((s) => [s, []]));
    for (const e of M.edges) {
      const [x0, y0, x1, y1] = e.box;
      if (e.asc || x1 < centre.x - hw || x0 > centre.x + hw || y1 < centre.y - hh || y0 > centre.y + hh) continue;
      let st: LineState = "Normal";
      if (alloc.has(e.a) && alloc.has(e.b)) {
        const sa = sets.get(e.a) ?? 0;
        const sb = sets.get(e.b) ?? 0;
        if (sa === 0 || sb === 0 || sa === sb) st = (sa || sb) === 1 ? "Set1" : (sa || sb) === 2 ? "Set2" : "Active";
      }
      buckets.get(st)!.push(e);
    }
    ctx.lineCap = "round";
    for (const [st, list] of buckets) {
      if (!list.length) continue;
      ctx.beginPath();
      for (const e of list) {
        const a = M.nodes.get(e.a)!;
        const b = M.nodes.get(e.b)!;
        ctx.moveTo(tx(a.x), ty(a.y));
        if (e.arc) ctx.arc(tx(e.arc.cx), ty(e.arc.cy), e.arc.r * k, e.arc.a1, e.arc.a2, e.arc.ccw);
        else ctx.lineTo(tx(b.x), ty(b.y));
      }
      ctx.strokeStyle = LINE[st].outer;
      ctx.lineWidth = Math.max(1.2, LINE[st].ow * k);
      ctx.stroke();
      ctx.strokeStyle = LINE[st].inner;
      ctx.lineWidth = Math.max(0.6, LINE[st].iw * k);
      ctx.stroke();
    }

    for (const n of M.nodes.values()) {
      if (n.hidden || n.asc || n.kind === "classStart" || n.kind === "ascStart") continue;
      if (!near(n.x, n.y, Math.max(n.size.base, n.size.overlay, 30))) continue;
      const sx = tx(n.x);
      const sy = ty(n.y);
      const on = lit(n.id);
      const st = on ? "alloc" : "unalloc";
      const o = ov[String(n.id)];
      const frame = o?.overlay?.[st] ?? n.overlay?.[st] ?? null;
      if (!A) {
        ctx.beginPath();
        ctx.arc(sx, sy, Math.max(n.size.overlay * 0.5 * k, 1.5), 0, Math.PI * 2);
        ctx.fillStyle = on ? "#d9b256" : "#454139";
        ctx.fill();
        continue;
      }
      if (n.kind === "onlyImage") {
        if (n.effect) {
          ctx.globalAlpha = 0.15;
          A.draw(ctx, n.effect, sx, sy, n.size.base * k, n.size.base * k);
          ctx.globalAlpha = 1;
        }
        continue;
      }
      if (n.kind === "socket") {
        if (frame) A.draw(ctx, frame, sx, sy, n.size.base * k, n.size.base * k);
        const jewel = sockets.get(n.id);
        const art = jewel && on ? jewelArt(A, jewel, n.overlay?.alloc === "JewelSocketAltActive") : null;
        if (art) drawCircularAsset(ctx, A, art, sx, sy, n.size.overlay * k);
        continue;
      }
      drawCircularAsset(ctx, A, o?.icon ?? ((on && n.activeIcon) || n.icon), sx, sy, n.size.base * k, !on);
      if (!on) {
        ctx.beginPath();
        ctx.arc(sx, sy, n.size.base * k, 0, Math.PI * 2);
        ctx.fillStyle = M.poe1 ? OFF_SHADE.poe1 : OFF_SHADE.poe2;
        ctx.fill();
      }
      if (frame && n.size.overlay > 0) {
        const tint = sets.get(n.id) ?? 0;
        const half = n.size.overlay * k;
        if (tint) A.drawTinted(ctx, frame, sx, sy, half, half, SET_TINT[tint]);
        else A.draw(ctx, frame, sx, sy, half, half);
      }
    }

    for (const [id, j] of sockets) {
      const rad = j.radiusIndex ? radii[j.radiusIndex - 1] : undefined;
      if (!rad || !alloc.has(id)) continue;
      const keystones = (j.radiusKeystones ?? []).map((kid) => M.nodes.get(kid)).filter((n) => n !== undefined);
      const centres = keystones.length ? keystones : [M.nodes.get(id)].filter((n) => n !== undefined);
      const outer = rad.outer * k;
      const inner = (keystones.length ? KEYSTONE_INNER : rad.inner * 1.06) * k;
      const rings = timelessRings(j, A);
      for (const c of centres) {
        if (!near(c.x, c.y, rad.outer)) continue;
        const sx = tx(c.x);
        const sy = ty(c.y);
        if (A && rings) {
          A.draw(ctx, rings[0], sx, sy, outer, outer);
          A.draw(ctx, rings[1], sx, sy, outer, outer);
        } else if (A?.has("ShadedOuterRing")) {
          A.draw(ctx, "ShadedOuterRing", sx, sy, outer, outer);
          A.draw(ctx, "ShadedOuterRingFlipped", sx, sy, outer, outer);
          if (rad.inner || keystones.length) {
            A.draw(ctx, "ShadedInnerRing", sx, sy, inner, inner);
            A.draw(ctx, "ShadedInnerRingFlipped", sx, sy, inner, inner);
          }
        } else {
          ctx.beginPath();
          ctx.arc(sx, sy, outer, 0, Math.PI * 2);
          ctx.strokeStyle = "rgba(230, 230, 234, 0.25)";
          ctx.lineWidth = 1;
          ctx.stroke();
        }
      }
    }

    ctx.fillStyle = "rgba(255, 255, 255, 0.2)";
    ctx.fillRect(Math.floor(width / 2) - 0.5, 0, 1, height);
    ctx.fillRect(0, Math.floor(height / 2) - 0.5, width, 1);
  }

  function drawPlates(
    ctx: CanvasRenderingContext2D,
    A: AssetStore,
    M: TreeModel,
    className: string,
    ascName: string | null,
    k: number,
    tx: (x: number) => number,
    ty: (y: number) => number,
    near: (x: number, y: number, pad: number) => boolean,
  ) {
    const cls = M.classes.find((c) => c.name === className);
    if (M.poe1) {
      // PoB's DrawAsset: half extents are the sheet size × 1.33 tree units.
      const art = (name: string, x: number, y: number, mirrored = false) => {
        const r = A.rect(name);
        if (!r) return;
        const half = mirrored && r.oh * 1.5 < r.ow;
        if (!near(x, y, Math.max(r.ow, r.oh * (half ? 2 : 1)) * 1.33)) return;
        const sx = tx(x);
        const sy = ty(y);
        const w = r.ow * 1.33 * k;
        const h = r.oh * 1.33 * k;
        if (!half) {
          A.draw(ctx, name, sx, sy, w, h);
          return;
        }
        A.draw(ctx, name, sx, sy - h, w, h);
        ctx.save();
        ctx.translate(sx, sy + h);
        ctx.scale(1, -1);
        A.draw(ctx, name, 0, 0, w, h);
        ctx.restore();
      };
      if (cls?.area) art(cls.area.bg, cls.area.x, cls.area.y);
      for (const g of M.groups) art(g.bg, g.x, g.y, g.mirrored);
      for (const c of M.classes) if (c !== cls && c.startNode != null) art("PSStartNodeBackgroundInactive", c.bgX, c.bgY);
    }
    if (!cls?.bg || !near(cls.bgX, cls.bgY, Math.max(cls.bgHalf, cls.activeHalf, cls.ringHalf))) return;
    const bx = tx(cls.bgX);
    const by = ty(cls.bgY);
    const ascBg = ascName && cls.hubAsc ? cls.ascendancies.find((a) => a.name === ascName)?.bg : null;
    A.draw(ctx, ascBg ?? cls.bg, bx, by, cls.bgHalf * k, cls.bgHalf * k);
    const start = cls.startNode != null ? M.nodes.get(cls.startNode) : null;
    if (start) {
      ctx.save();
      ctx.translate(bx, by);
      ctx.rotate(Math.PI / 2 + Math.atan2(start.y - cls.bgY, start.x - cls.bgX));
      A.draw(ctx, "BGTreeActive", 0, 0, cls.activeHalf * k, cls.activeHalf * k);
      ctx.restore();
    }
    A.draw(ctx, "BGTree", bx, by, cls.ringHalf * k, cls.ringHalf * k);
  }

  $effect(() => {
    void [model, radii, width, height, nodeId, build.tree];
    draw();
    return tree?.assets?.subscribe(draw);
  });
</script>

<canvas bind:this={canvas} style:width="{width}px" style:height="{height}px" aria-hidden="true"></canvas>

<style>
  canvas {
    display: block;
  }
</style>
