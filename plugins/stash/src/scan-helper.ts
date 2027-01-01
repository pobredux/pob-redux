import type { Game } from "$lib/plugin-api";

export interface ScanCanvasSlot {
  name: string;
  x: number;
  y: number;
  w: number;
  h: number;
}

export interface ScanSlotResult {
  name: string;
  old_qty: number;
  detected_qty: number;
  confidence: number;
}

export interface ScanBox {
  x: number;
  y: number;
  w: number;
  h: number;
}

export function schemaBounds(slots: ScanCanvasSlot[], canvasW: number, canvasH: number) {
  if (slots.length === 0) return { minX: 0, minY: 0, spanW: canvasW || 1, spanH: canvasH || 1 };
  let minX = Infinity;
  let minY = Infinity;
  let maxX = -Infinity;
  let maxY = -Infinity;
  for (const s of slots) {
    if (s.x < minX) minX = s.x;
    if (s.y < minY) minY = s.y;
    if (s.x + s.w > maxX) maxX = s.x + s.w;
    if (s.y + s.h > maxY) maxY = s.y + s.h;
  }
  return { minX, minY, spanW: Math.max(1, maxX - minX), spanH: Math.max(1, maxY - minY) };
}

export function boxStorageKey(game: Game, tabKey: string, imgW: number, imgH: number): string {
  return `pobredux:stash:box:${game}:${tabKey}:${imgW}x${imgH}`;
}

export function loadSavedBox(game: Game, tabKey: string, imgW: number, imgH: number): ScanBox | null {
  try {
    const raw = localStorage.getItem(boxStorageKey(game, tabKey, imgW, imgH));
    if (!raw) return null;
    const p = JSON.parse(raw) as Partial<ScanBox>;
    if (typeof p.x === "number" && typeof p.y === "number" && typeof p.w === "number" && typeof p.h === "number" && p.w > 20 && p.h > 20) {
      return { x: p.x, y: p.y, w: p.w, h: p.h };
    }
  } catch {
    // Ignore corrupt localStorage entries.
  }
  return null;
}

export function saveBox(game: Game, tabKey: string, imgW: number, imgH: number, box: ScanBox) {
  try {
    localStorage.setItem(boxStorageKey(game, tabKey, imgW, imgH), JSON.stringify(box));
  } catch {
    // Ignore storage quota errors.
  }
}

function bytesToBase64(bytes: Uint8ClampedArray): string {
  let bin = "";
  const chunk = 0x8000;
  for (let i = 0; i < bytes.length; i += chunk) {
    bin += String.fromCharCode(...bytes.subarray(i, i + chunk));
  }
  return btoa(bin);
}

export function buildSlotPayload(
  sourceCanvas: HTMLCanvasElement,
  box: ScanBox,
  slots: ScanCanvasSlot[],
  canvasW: number,
  canvasH: number,
) {
  const ctx = sourceCanvas.getContext("2d", { willReadFrequently: true });
  if (!ctx) return [];
  const { minX, minY, spanW, spanH } = schemaBounds(slots, canvasW, canvasH);
  const imgW = sourceCanvas.width;
  const imgH = sourceCanvas.height;
  return slots.map((sl) => {
    const sx = box.x + ((sl.x - minX) / spanW) * box.w;
    const sy = box.y + ((sl.y - minY) / spanH) * box.h;
    const sw = (sl.w / spanW) * box.w;
    const sh = (sl.h / spanH) * box.h;
    const cx = Math.max(0, Math.round(sx - sw * 0.08));
    const cy = Math.max(0, Math.round(sy - sh * 0.08));
    const cw = Math.min(imgW - cx, Math.max(18, Math.round(sw * 0.78)));
    const ch = Math.min(imgH - cy, Math.max(18, Math.round(sh * 0.48)));
    const data = ctx.getImageData(cx, cy, cw, ch).data;
    return { name: sl.name, width: cw, height: ch, slot_w: sw, slot_h: sh, rgba_b64: bytesToBase64(data) };
  });
}

export function cropBoxPreviewUrl(sourceCanvas: HTMLCanvasElement, box: ScanBox): string | null {
  try {
    const cropCanvas = document.createElement("canvas");
    cropCanvas.width = Math.max(1, Math.round(box.w));
    cropCanvas.height = Math.max(1, Math.round(box.h));
    const ctx = cropCanvas.getContext("2d");
    if (!ctx) return null;
    ctx.drawImage(
      sourceCanvas,
      Math.round(box.x),
      Math.round(box.y),
      cropCanvas.width,
      cropCanvas.height,
      0,
      0,
      cropCanvas.width,
      cropCanvas.height,
    );
    return cropCanvas.toDataURL("image/jpeg", 0.88);
  } catch {
    return null;
  }
}
