<script lang="ts">
  import { loadTree } from "$lib/tree/load";
  import type { AssetStore } from "$lib/tree/assets";
  import { classArt, type TreeModel } from "$lib/tree/model";
  import { game, type Game } from "$lib/state/game.svelte";

  // Where the figure's face sits in each art, as fractions of its width and height; null for art with no figure.
  const FACES: Record<Game, Record<string, [number, number] | null>> = {
    poe2: {
      ClassesWitch: [0.5, 0.3],
      ClassesInfernalist: [0.453, 0.312],
      "ClassesBlood Mage": [0.51, 0.325],
      ClassesLich: [0.498, 0.306],
      "ClassesAbyssal Lich": [0.5, 0.31],
      ClassesRanger: [0.484, 0.296],
      ClassesDeadeye: [0.45, 0.282],
      ClassesPathfinder: [0.465, 0.375],
      ClassesWarrior: [0.49, 0.252],
      ClassesTitan: [0.467, 0.322],
      ClassesWarbringer: [0.562, 0.275],
      "ClassesSmith of Kitava": [0.495, 0.26],
      ClassesSorceress: [0.523, 0.271],
      ClassesStormweaver: [0.515, 0.322],
      ClassesChronomancer: [0.441, 0.265],
      "ClassesDisciple of Varashta": [0.51, 0.478],
      ClassesHuntress: [0.448, 0.29],
      ClassesAmazon: [0.467, 0.351],
      "ClassesSpirit Walker": [0.488, 0.41],
      ClassesRitualist: [0.527, 0.273],
      ClassesMercenary: [0.5, 0.28],
      ClassesTactician: [0.49, 0.285],
      ClassesWitchhunter: [0.49, 0.315],
      "ClassesGemling Legionnaire": [0.495, 0.258],
      ClassesMonk: [0.5, 0.353],
      "ClassesMartial Artist": [0.5, 0.312],
      ClassesInvoker: [0.5, 0.251],
      "ClassesAcolyte of Chayula": [0.434, 0.435],
      ClassesDruid: [0.51, 0.255],
      ClassesOracle: [0.5, 0.418],
      ClassesShaman: [0.452, 0.255],
    },
    poe1: {
      centerscion: [0.513, 0.51],
      ClassesAscendant: null,
      ClassesReliquarian: null,
      ClassesLuminary: null,
      BackgroundStr: [0.541, 0.209],
      ClassesJuggernaut: [0.285, 0.452],
      ClassesBerserker: [0.178, 0.426],
      ClassesChieftain: [0.295, 0.416],
      BackgroundDex: [0.468, 0.199],
      ClassesRaider: [0.594, 0.507],
      ClassesDeadeye: [0.745, 0.407],
      ClassesPathfinder: [0.717, 0.376],
      BackgroundInt: [0.406, 0.327],
      ClassesOccultist: [0.346, 0.285],
      ClassesElementalist: [0.483, 0.242],
      ClassesNecromancer: [0.389, 0.211],
      BackgroundStrDex: [0.57, 0.245],
      ClassesSlayer: [0.467, 0.602],
      ClassesGladiator: [0.407, 0.658],
      ClassesChampion: [0.487, 0.682],
      BackgroundStrInt: [0.56, 0.31],
      ClassesInquisitor: [0.273, 0.286],
      ClassesHierophant: [0.4, 0.19],
      ClassesGuardian: [0.323, 0.279],
      BackgroundDexInt: [0.356, 0.39],
      ClassesAssassin: [0.658, 0.187],
      ClassesTrickster: [0.758, 0.443],
      ClassesSaboteur: [0.704, 0.276],
    },
  };

  let { version, className, ascendancy = null }: { version: string; className: string; ascendancy?: string | null } = $props();

  let canvas = $state<HTMLCanvasElement>();
  let tree = $state<{ model: TreeModel; assets: AssetStore | null } | null>(null);
  let width = $state(0);
  let height = $state(0);

  $effect(() => {
    let live = true;
    loadTree(version)
      .then((t) => live && (tree = t))
      .catch(() => {});
    return () => {
      live = false;
    };
  });

  const faces = $derived(FACES[game.current]);
  const art = $derived.by(() => {
    if (!tree) return null;
    const named = classArt(tree.model, className, ascendancy);
    return named && faces[named] === null ? classArt(tree.model, className, null) : named;
  });
  const box = $derived(Math.min(width, Math.round(height * 2.4)));

  function draw() {
    const store = tree?.assets;
    const rect = art ? store?.rect(art) : undefined;
    if (!canvas || !store || !art || !rect || !box || !height) return;
    const dpr = window.devicePixelRatio || 1;
    canvas.width = Math.round(box * dpr);
    canvas.height = Math.round(height * dpr);
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.imageSmoothingQuality = "high";
    const w = box * 1.25;
    const h = (w * rect.h) / rect.w;
    const [fx, fy] = faces[art] ?? [0.5, 0.3];
    const cx = box * 0.68 + (0.5 - fx) * w;
    const cy = height * 0.3 + (0.5 - fy) * h;
    // PoE1's ascendancy plates have a stone rim; fading out inside it keeps the rim out of the banner.
    const rim = game.current === "poe1" && rect.w === rect.h ? w * 0.465 : 0;
    store.draw(ctx, art, cx, cy, w / 2, h / 2);
    if (rim) {
      const fade = ctx.createRadialGradient(cx, cy, rim * 0.8, cx, cy, rim);
      fade.addColorStop(0, "#000");
      fade.addColorStop(1, "transparent");
      ctx.globalCompositeOperation = "destination-in";
      ctx.fillStyle = fade;
      ctx.fillRect(0, 0, box, height);
      ctx.globalCompositeOperation = "source-over";
    }
    dissolve(ctx, canvas.width, canvas.height, Math.round(6 * dpr));
  }

  const clamp = (v: number) => Math.max(0, Math.min(1, v));

  function dissolve(ctx: CanvasRenderingContext2D, w: number, h: number, cell: number) {
    const mask = new OffscreenCanvas(w, h);
    const m = mask.getContext("2d");
    if (!m) return;
    for (let y = 0; y < h; y += cell) {
      for (let x = 0; x < w; x += cell) {
        const cx = x + cell / 2;
        const cy = y + cell / 2;
        const f = clamp((cx / w - 0.05) / 0.55) * clamp(1 - (cy / h - 0.25) / 0.75);
        if (f >= 0.97) {
          m.rect(x, y, cell, cell);
          continue;
        }
        const r = cell * 0.72 * Math.sqrt(f);
        if (r < 0.4) continue;
        m.moveTo(cx + r, cy);
        m.arc(cx, cy, r, 0, Math.PI * 2);
      }
    }
    m.fill();
    ctx.setTransform(1, 0, 0, 1, 0, 0);
    ctx.globalCompositeOperation = "destination-in";
    ctx.drawImage(mask, 0, 0);
    ctx.globalCompositeOperation = "source-over";
  }

  $effect(() => {
    art;
    box;
    height;
    draw();
    return tree?.assets?.subscribe(draw);
  });
</script>

<div class="banner" aria-hidden="true" bind:clientWidth={width} bind:clientHeight={height}>
  <canvas bind:this={canvas} style:width="{box}px"></canvas>
</div>

<style>
  .banner {
    position: absolute;
    inset: 0;
    z-index: -1;
    overflow: hidden;
    pointer-events: none;
  }
  canvas {
    position: absolute;
    top: 0;
    right: 0;
    height: 100%;
    mask-image: linear-gradient(90deg, transparent, rgb(0 0 0 / 0.5) 55%), linear-gradient(#000 35%, transparent);
    mask-composite: intersect;
  }
</style>
