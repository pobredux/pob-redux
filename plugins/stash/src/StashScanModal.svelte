<script lang="ts">
  import { onMount } from "svelte";
  import { Icon, m, pluginHost, type Game } from "$lib/plugin-api";
  import {
    buildSlotPayload,
    cropBoxPreviewUrl,
    loadSavedBox,
    saveBox,
    schemaBounds,
    type ScanBox,
    type ScanCanvasSlot,
    type ScanSlotResult,
  } from "./scan-helper";

  interface Props {
    game: Game;
    tabKey: string;
    tabLabel: string;
    canvasW: number;
    canvasH: number;
    slots: ScanCanvasSlot[];
    initialCanvas?: HTMLCanvasElement | null;
    onScanned: (results: ScanSlotResult[], previewUrl: string | null, source: HTMLCanvasElement, box: ScanBox) => void;
    onClose: () => void;
  }

  let { game, tabKey, tabLabel, canvasW, canvasH, slots, initialCanvas = null, onScanned, onClose }: Props = $props();

  const host = pluginHost("stash");

  let sourceCanvas: HTMLCanvasElement | null = null;
  let imgUrl = $state<string | null>(null);
  let imgW = $state(0);
  let imgH = $state(0);
  let viewCrop = $state<ScanBox | null>(null);
  let stageEl = $state<HTMLDivElement | null>(null);
  let fileInputEl = $state<HTMLInputElement | null>(null);

  type DragMode = "draw" | "move" | "n" | "s" | "e" | "w" | "nw" | "ne" | "sw" | "se";

  let box = $state<ScanBox | null>(null);
  let drag = $state<{ mode: DragMode; start: { x: number; y: number }; orig: ScanBox } | null>(null);
  let hoverCursor = $state("crosshair");
  let scanning = $state(false);
  let autoScan = $state(true);
  let error = $state<string | null>(null);

  const bounds = $derived(schemaBounds(slots, canvasW, canvasH));
  const viewRect = $derived<ScanBox>(viewCrop ?? { x: 0, y: 0, w: Math.max(1, imgW), h: Math.max(1, imgH) });

  function persistBox(b: ScanBox) {
    saveBox(game, tabKey, imgW, imgH, b);
  }

  function renderView(crop: ScanBox | null) {
    if (!sourceCanvas) return;
    if (imgUrl) URL.revokeObjectURL(imgUrl);
    viewCrop = crop;
    const canvas = crop
      ? (() => {
          const c = document.createElement("canvas");
          c.width = Math.max(1, Math.round(crop.w));
          c.height = Math.max(1, Math.round(crop.h));
          const ctx = c.getContext("2d");
          ctx?.drawImage(
            sourceCanvas!,
            Math.round(crop.x),
            Math.round(crop.y),
            c.width,
            c.height,
            0,
            0,
            c.width,
            c.height,
          );
          return c;
        })()
      : sourceCanvas;
    canvas.toBlob((blob) => {
      if (blob) imgUrl = URL.createObjectURL(blob);
    }, "image/png");
  }

  function zoomAround(b: ScanBox) {
    const padX = Math.max(36, Math.round(b.w * 0.08));
    const padY = Math.max(36, Math.round(b.h * 0.08));
    const x = Math.max(0, Math.floor(b.x - padX));
    const y = Math.max(0, Math.floor(b.y - padY));
    const right = Math.min(imgW, Math.ceil(b.x + b.w + padX));
    const bottom = Math.min(imgH, Math.ceil(b.y + b.h + padY));
    renderView({ x, y, w: Math.max(24, right - x), h: Math.max(24, bottom - y) });
  }

  function setImageFromCanvas(canvas: HTMLCanvasElement, allowAutoScan = false) {
    sourceCanvas = canvas;
    imgW = canvas.width;
    imgH = canvas.height;
    error = null;
    const saved = loadSavedBox(game, tabKey, canvas.width, canvas.height);
    box = saved;
    if (allowAutoScan && autoScan && saved) {
      void runScan();
      return;
    }
    if (saved) zoomAround(saved);
    else renderView(null);
  }

  async function loadBlob(blob: Blob) {
    try {
      error = null;
      const bmp = await createImageBitmap(blob);
      const canvas = document.createElement("canvas");
      canvas.width = bmp.width;
      canvas.height = bmp.height;
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("2D canvas unavailable");
      ctx.drawImage(bmp, 0, 0);
      bmp.close();
      setImageFromCanvas(canvas, true);
    } catch (e) {
      error = String(e);
    }
  }

  async function captureScreen() {
    error = null;
    if (!navigator.mediaDevices?.getDisplayMedia) {
      error = m.stash_scan_no_capture();
      return;
    }
    let stream: MediaStream | null = null;
    try {
      stream = await navigator.mediaDevices.getDisplayMedia({ video: true, audio: false });
      const video = document.createElement("video");
      video.srcObject = stream;
      video.muted = true;
      await video.play();
      await new Promise<void>((resolve) => {
        if (video.videoWidth > 0) resolve();
        else video.addEventListener("loadedmetadata", () => resolve(), { once: true });
      });
      // Wait one paint frame so the video frame is populated.
      await new Promise<void>((r) => requestAnimationFrame(() => r()));
      const canvas = document.createElement("canvas");
      canvas.width = video.videoWidth;
      canvas.height = video.videoHeight;
      const ctx = canvas.getContext("2d");
      if (!ctx) throw new Error("2D canvas unavailable");
      ctx.drawImage(video, 0, 0);
      setImageFromCanvas(canvas, true);
    } catch (e) {
      if (e instanceof DOMException && e.name === "NotAllowedError") return;
      error = String(e);
    } finally {
      stream?.getTracks().forEach((t) => t.stop());
    }
  }

  function handleFileChange(e: Event) {
    const file = (e.currentTarget as HTMLInputElement).files?.[0];
    if (file) void loadBlob(file);
  }

  function handlePaste(e: ClipboardEvent) {
    const items = e.clipboardData?.items;
    if (!items) return;
    for (const item of items) {
      if (item.type.startsWith("image/")) {
        const blob = item.getAsFile();
        if (blob) {
          e.preventDefault();
          void loadBlob(blob);
          return;
        }
      }
    }
  }

  function pointInImage(e: PointerEvent): { x: number; y: number } | null {
    if (!stageEl || imgW <= 0 || imgH <= 0) return null;
    const rect = stageEl.getBoundingClientRect();
    if (rect.width <= 0 || rect.height <= 0) return null;
    const vr = viewRect;
    const x = Math.max(vr.x, Math.min(vr.x + vr.w, vr.x + ((e.clientX - rect.left) / rect.width) * vr.w));
    const y = Math.max(vr.y, Math.min(vr.y + vr.h, vr.y + ((e.clientY - rect.top) / rect.height) * vr.h));
    return { x, y };
  }

  const CURSOR_FOR: Record<DragMode, string> = {
    draw: "crosshair",
    move: "move",
    nw: "nwse-resize",
    se: "nwse-resize",
    ne: "nesw-resize",
    sw: "nesw-resize",
    n: "ns-resize",
    s: "ns-resize",
    e: "ew-resize",
    w: "ew-resize",
  };

  function hitTestBox(pt: { x: number; y: number }): DragMode {
    if (!viewCrop || !box || box.w < 10 || box.h < 10 || !stageEl) return "draw";
    const rect = stageEl.getBoundingClientRect();
    const tol = Math.max(6, (10 / Math.max(1, rect.width)) * viewRect.w);
    const left = box.x;
    const right = box.x + box.w;
    const top = box.y;
    const bottom = box.y + box.h;
    const nearL = Math.abs(pt.x - left) <= tol && pt.y >= top - tol && pt.y <= bottom + tol;
    const nearR = Math.abs(pt.x - right) <= tol && pt.y >= top - tol && pt.y <= bottom + tol;
    const nearT = Math.abs(pt.y - top) <= tol && pt.x >= left - tol && pt.x <= right + tol;
    const nearB = Math.abs(pt.y - bottom) <= tol && pt.x >= left - tol && pt.x <= right + tol;
    if (nearT && nearL) return "nw";
    if (nearT && nearR) return "ne";
    if (nearB && nearL) return "sw";
    if (nearB && nearR) return "se";
    if (nearT) return "n";
    if (nearB) return "s";
    if (nearL) return "w";
    if (nearR) return "e";
    if (pt.x > left && pt.x < right && pt.y > top && pt.y < bottom) return "move";
    return "draw";
  }

  function onPointerDown(e: PointerEvent) {
    if (e.button !== 0 || !imgUrl) return;
    const pt = pointInImage(e);
    if (!pt) return;
    const mode = hitTestBox(pt);
    stageEl?.setPointerCapture(e.pointerId);
    const orig = mode === "draw" || !box ? { x: pt.x, y: pt.y, w: 0, h: 0 } : { ...box };
    drag = { mode, start: pt, orig };
    hoverCursor = CURSOR_FOR[mode];
    if (mode === "draw") box = orig;
  }

  function onPointerMove(e: PointerEvent) {
    const pt = pointInImage(e);
    if (!pt) return;
    if (!drag) {
      hoverCursor = CURSOR_FOR[hitTestBox(pt)];
      return;
    }
    const dx = pt.x - drag.start.x;
    const dy = pt.y - drag.start.y;
    const o = drag.orig;

    if (drag.mode === "draw") {
      box = {
        x: Math.min(drag.start.x, pt.x),
        y: Math.min(drag.start.y, pt.y),
        w: Math.abs(dx),
        h: Math.abs(dy),
      };
      return;
    }

    if (drag.mode === "move") {
      box = {
        x: Math.max(0, Math.min(imgW - o.w, o.x + dx)),
        y: Math.max(0, Math.min(imgH - o.h, o.y + dy)),
        w: o.w,
        h: o.h,
      };
      return;
    }

    const minSize = 24;
    let left = o.x;
    let top = o.y;
    let right = o.x + o.w;
    let bottom = o.y + o.h;

    if (drag.mode.includes("w")) left = Math.max(0, Math.min(right - minSize, o.x + dx));
    if (drag.mode.includes("e")) right = Math.min(imgW, Math.max(left + minSize, o.x + o.w + dx));
    if (drag.mode.includes("n")) top = Math.max(0, Math.min(bottom - minSize, o.y + dy));
    if (drag.mode.includes("s")) bottom = Math.min(imgH, Math.max(top + minSize, o.y + o.h + dy));

    box = { x: left, y: top, w: right - left, h: bottom - top };
  }

  function onPointerUp() {
    if (!drag) return;
    const wasDraw = drag.mode === "draw";
    drag = null;
    if (box && box.w >= 24 && box.h >= 24) {
      persistBox(box);
      // Step 1 -> Step 2: automatically zoom into the rough crop so fitting the grid is effortless.
      if (!viewCrop && wasDraw) {
        zoomAround(box);
      }
    } else {
      box = null;
    }
  }

  async function runScan() {
    if (!sourceCanvas || !box || box.w < 24 || box.h < 24) return;
    scanning = true;
    error = null;
    try {
      const payload = buildSlotPayload(sourceCanvas, box, slots, canvasW, canvasH);
      const res = await host.invoke<ScanSlotResult[]>("scan_slots", { game, slots: payload });
      const previewUrl = cropBoxPreviewUrl(sourceCanvas, box);
      onScanned(res, previewUrl, sourceCanvas, { ...box });
      onClose();
    } catch (e) {
      error = String(e);
    } finally {
      scanning = false;
    }
  }

  onMount(() => {
    if (initialCanvas) setImageFromCanvas(initialCanvas, false);
    window.addEventListener("paste", handlePaste);
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        onClose();
        return;
      }
      if (!box) return;
      const step = e.shiftKey ? 5 : 1;
      if (e.key === "ArrowLeft") {
        e.preventDefault();
        box = { ...box, x: Math.max(0, box.x - step) };
        persistBox(box);
      } else if (e.key === "ArrowRight") {
        e.preventDefault();
        box = { ...box, x: Math.min(imgW - box.w, box.x + step) };
        persistBox(box);
      } else if (e.key === "ArrowUp") {
        e.preventDefault();
        box = { ...box, y: Math.max(0, box.y - step) };
        persistBox(box);
      } else if (e.key === "ArrowDown") {
        e.preventDefault();
        box = { ...box, y: Math.min(imgH - box.h, box.y + step) };
        persistBox(box);
      }
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("paste", handlePaste);
      window.removeEventListener("keydown", onKey);
      if (imgUrl) URL.revokeObjectURL(imgUrl);
    };
  });
</script>

<div class="backdrop" role="dialog" aria-modal="true" aria-label={m.stash_scan_title({ tab: tabLabel })}>
  <div class="modal">
    <div class="modal-hdr">
      <span class="modal-title">{m.stash_scan_title({ tab: tabLabel })}</span>
      <div class="hdr-actions">
        <label class="auto-toggle">
          <input type="checkbox" bind:checked={autoScan} />
          <span>{m.stash_scan_auto()}</span>
        </label>
        <button type="button" class="btn" onclick={() => void captureScreen()}>
          {m.stash_scan_capture()}
        </button>
        <button type="button" class="btn" onclick={() => fileInputEl?.click()}>
          {m.stash_scan_open_image()}
        </button>
        <input
          bind:this={fileInputEl}
          type="file"
          accept="image/*"
          class="hidden-file"
          onchange={handleFileChange}
        />
        <button type="button" class="btn" onclick={onClose} aria-label={m.stash_scan_close()}>
          <Icon name="x" size={14} />
        </button>
      </div>
    </div>

    {#if error}
      <div class="notice">{error}</div>
    {/if}

    {#if !imgUrl}
      <div class="empty-stage">
        <p>{m.stash_scan_hint()}</p>
      </div>
    {:else}
      <div class="stage-bar">
        <span>{viewCrop ? m.stash_scan_fit_hint() : m.stash_scan_crop_hint()}</span>
        <div class="hdr-actions">
          {#if viewCrop}
            <button type="button" class="btn" onclick={() => renderView(null)}>
              {m.stash_scan_zoom_out()}
            </button>
          {/if}
          <button
            type="button"
            class="btn primary"
            disabled={!box || box.w < 24 || box.h < 24 || scanning}
            onclick={() => void runScan()}
          >
            {scanning ? m.stash_scan_scanning() : m.stash_scan_run()}
          </button>
        </div>
      </div>
      <div class="stage-wrap">
        <div
          bind:this={stageEl}
          class={["stage", { zoomed: viewCrop !== null }]}
          style:cursor={hoverCursor}
          role="application"
          onpointerdown={onPointerDown}
          onpointermove={onPointerMove}
          onpointerup={onPointerUp}
        >
          <img src={imgUrl} alt="" class="shot" draggable="false" />
          {#if box && box.w > 2 && box.h > 2}
            <div
              class="sel-box"
              style:left={`${((box.x - viewRect.x) / viewRect.w) * 100}%`}
              style:top={`${((box.y - viewRect.y) / viewRect.h) * 100}%`}
              style:width={`${(box.w / viewRect.w) * 100}%`}
              style:height={`${(box.h / viewRect.h) * 100}%`}
            >
              {#if viewCrop}
                {#each slots as sl, idx (`${sl.name}-${idx}`)}
                  <div
                    class="slot-guide"
                    style:left={`${((sl.x - bounds.minX) / bounds.spanW) * 100}%`}
                    style:top={`${((sl.y - bounds.minY) / bounds.spanH) * 100}%`}
                    style:width={`${(sl.w / bounds.spanW) * 100}%`}
                    style:height={`${(sl.h / bounds.spanH) * 100}%`}
                  ></div>
                {/each}
                {#each ["nw", "n", "ne", "e", "se", "s", "sw", "w"] as dir (dir)}
                  <span class={`handle h-${dir}`}></span>
                {/each}
              {/if}
            </div>
          {/if}
        </div>
      </div>
    {/if}
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 200;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 12px;
    background: rgba(0, 0, 0, 0.78);
  }

  .modal {
    display: flex;
    flex-direction: column;
    gap: 10px;
    width: min(1360px, 96vw);
    max-height: 95vh;
    padding: 12px 14px;
    border-radius: var(--r-2, 6px);
    border: 1px solid var(--line-1);
    background: var(--bg-1);
    color: var(--fg-0);
    box-shadow: var(--shadow-pop);
  }

  .modal-hdr,
  .stage-bar,
  .hdr-actions {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
  }

  .modal-title {
    font-weight: 600;
    font-size: var(--fs-sm);
  }

  .auto-toggle {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    cursor: pointer;
    user-select: none;
  }

  .hidden-file {
    display: none;
  }

  .btn {
    height: 28px;
    padding: 0 10px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    color: var(--fg-0);
    font-size: var(--fs-xs);
    display: inline-flex;
    align-items: center;
    gap: 5px;
    cursor: pointer;
  }

  .btn:hover:not(:disabled) {
    background: var(--bg-hover);
    border-color: var(--line-2);
  }

  .btn.primary {
    border-color: var(--focus);
    background: color-mix(in srgb, var(--focus) 20%, var(--bg-2));
  }

  .btn:disabled {
    opacity: 0.45;
    cursor: not-allowed;
  }

  .notice {
    padding: 6px 10px;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--bad);
    color: var(--bad);
    font-size: var(--fs-xs);
  }

  .empty-stage {
    padding: 36px 16px;
    text-align: center;
    color: var(--fg-2);
    font-size: var(--fs-xs);
    border: 1px dashed var(--line-1);
    border-radius: var(--r-1, 4px);
  }

  .stage-bar {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }

  .stage-wrap {
    overflow: auto;
    max-height: 82vh;
    border: 1px solid var(--line-0);
    border-radius: var(--r-1, 4px);
    background: #000;
  }

  .stage {
    position: relative;
    display: inline-block;
    width: 100%;
    cursor: crosshair;
    user-select: none;
    touch-action: none;
  }

  .stage.zoomed {
    display: block;
    max-width: 780px;
    margin: 0 auto;
  }

  .shot {
    display: block;
    width: 100%;
    height: auto;
    pointer-events: none;
  }

  .sel-box {
    position: absolute;
    border: 2px solid var(--focus);
    background: color-mix(in srgb, var(--focus) 10%, transparent);
    pointer-events: none;
  }

  .slot-guide {
    position: absolute;
    border: 1px dashed color-mix(in srgb, var(--warn, #e5b567) 75%, transparent);
    box-sizing: border-box;
    pointer-events: none;
  }

  .handle {
    position: absolute;
    width: 10px;
    height: 10px;
    border-radius: 2px;
    border: 1px solid #000;
    background: var(--focus);
    transform: translate(-50%, -50%);
    pointer-events: none;
  }

  .h-nw { left: 0; top: 0; }
  .h-n  { left: 50%; top: 0; }
  .h-ne { left: 100%; top: 0; }
  .h-e  { left: 100%; top: 50%; }
  .h-se { left: 100%; top: 100%; }
  .h-s  { left: 50%; top: 100%; }
  .h-sw { left: 0; top: 100%; }
  .h-w  { left: 0; top: 50%; }
</style>
