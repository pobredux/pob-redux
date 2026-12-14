import { convertFileSrc } from "@tauri-apps/api/core";

/** One entry of TreeData/<version>/web/manifest.json (written by pob-sync). */
export interface AssetRect {
  file: string;
  x: number;
  y: number;
  w: number;
  h: number;
  ow: number;
  oh: number;
  /** Already masked to its inscribed circle by pob-sync. */
  round?: boolean;
}

export interface Lod {
  file: string;
  scale: number;
}

export interface AssetManifest {
  version: string;
  assets: Record<string, AssetRect>;
  disabled: Record<string, AssetRect>;
  /** Smaller copies of a sheet, keyed by its file; a rect maps into one divided by `scale`. */
  lods?: Record<string, Lod[]>;
}

interface Slot {
  img: ImageBitmap | HTMLImageElement | null;
  ready: boolean;
  failed: boolean;
  wanted: boolean;
}

/**
 * Lazily loads sprite sheets through the app's `pobasset://` protocol and draws
 * named assets with PoB's `DrawAsset` semantics (centre + half extents).
 */
export class AssetStore {
  private slots = new Map<string, Slot>();
  private tinted = new Map<string, HTMLCanvasElement>();
  private disposed = false;
  onReady: () => void = () => {};
  private listeners = new Set<() => void>();

  constructor(readonly manifest: AssetManifest) {}

  static async load(version: string): Promise<AssetStore | null> {
    try {
      const res = await fetch(convertFileSrc(`TreeData/${version}/web/manifest.json`, "pobasset"));
      if (!res.ok) return null;
      return new AssetStore((await res.json()) as AssetManifest);
    } catch {
      return null;
    }
  }

  /** Called whenever another sheet finishes loading; returns the unsubscribe. */
  subscribe(fn: () => void): () => void {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  }

  has(name: string): boolean {
    return name in this.manifest.assets;
  }

  rect(name: string, disabled = false): AssetRect | undefined {
    if (disabled) return this.manifest.disabled[name] ?? this.manifest.assets[name];
    return this.manifest.assets[name];
  }

  /** A `quiet` load tells nobody when it lands, so a sheet nothing has drawn from yet repaints nothing. */
  image(file: string, quiet = false): ImageBitmap | HTMLImageElement | null {
    let s = this.slots.get(file);
    if (s && !quiet) s.wanted = true;
    if (!s) {
      const slot: Slot = { img: null, ready: false, failed: false, wanted: !quiet };
      this.slots.set(file, slot);
      const url = convertFileSrc(file, "pobasset");
      const settled = () => {
        if (!slot.wanted) return;
        this.onReady();
        for (const fn of this.listeners) fn();
      };
      const done = (img: ImageBitmap | HTMLImageElement) => {
        if (this.disposed) {
          if (typeof ImageBitmap !== "undefined" && img instanceof ImageBitmap) img.close();
          return;
        }
        slot.img = img;
        slot.ready = true;
        settled();
      };
      const fail = () => {
        slot.failed = true;
        settled();
      };
      const element = () => {
        const img = new Image();
        img.onload = () => done(img);
        img.onerror = fail;
        img.src = url;
      };
      // Decoded off the main thread; an <img> decodes on its first draw, mid-frame.
      if (typeof createImageBitmap === "function") {
        fetch(url)
          .then((r) => (r.ok ? r.blob() : null))
          .then((b) => (b ? createImageBitmap(b, { premultiplyAlpha: "premultiply" }).then(done, element) : fail()), fail);
      } else {
        element();
      }
      s = slot;
    }
    return s.ready ? s.img : null;
  }

  dispose() {
    this.disposed = true;
    for (const slot of this.slots.values()) {
      if (slot.img && typeof ImageBitmap !== "undefined" && slot.img instanceof ImageBitmap) {
        slot.img.close();
      }
      slot.img = null;
    }
    this.slots.clear();
    for (const c of this.tinted.values()) {
      c.width = 0;
      c.height = 0;
    }
    this.tinted.clear();
    this.listeners.clear();
    this.onReady = () => {};
  }

  retryFailed() {
    let cleared = false;
    for (const [file, slot] of this.slots) {
      if (!slot.failed) continue;
      this.slots.delete(file);
      cleared = true;
    }
    if (!cleared) return;
    this.onReady();
    for (const fn of this.listeners) fn();
  }

  prefetch(name: string, disabled = false, px?: number) {
    const r = this.rect(name, disabled);
    if (!r) return;
    if (px != null) this.source(r, px);
    else this.image(r.file);
  }

  /** Draws `name` centred on (cx, cy) with the given half extents in screen px. */
  draw(ctx: CanvasRenderingContext2D, name: string, cx: number, cy: number, halfW: number, halfH: number, disabled = false): boolean {
    const r = this.rect(name, disabled);
    if (!r) return false;
    const src = this.source(r, 2 * Math.max(halfW, halfH) * devicePixelRatio);
    if (!src) return false;
    const [img, f] = src;
    ctx.drawImage(img, r.x / f, r.y / f, r.w / f, r.h / f, cx - halfW, cy - halfH, halfW * 2, halfH * 2);
    return true;
  }

  /** The smallest copy with twice `px` (just enough resamples soft); until it loads, the nearest loaded one. */
  private source(r: AssetRect, px: number): [ImageBitmap | HTMLImageElement, number] | null {
    return this.sheet(r.file, Math.max(r.w, r.h) / (2 * px));
  }

  /** The smallest copy of `file` shrunk at most `fmax` times; until it loads, the nearest loaded one. */
  sheet(file: string, fmax: number): [ImageBitmap | HTMLImageElement, number] | null {
    const lods = this.manifest.lods?.[file];
    if (!lods) {
      const img = this.image(file);
      return img ? [img, 1] : null;
    }
    const all = [{ file, scale: 1 }, ...lods];
    let want = 0;
    for (let i = 1; i < all.length; i++) if (all[i].scale <= fmax) want = i;
    // Without the downloaded art only the offline copies exist, so a missing file falls back to a smaller one.
    while (want < all.length - 1 && this.slots.get(all[want].file)?.failed) want++;
    const img = this.image(all[want].file);
    if (img) return [img, all[want].scale];
    for (const l of [...all.slice(0, want).reverse(), ...all.slice(want + 1)]) {
      const s = this.slots.get(l.file);
      if (s?.ready && s.img) return [s.img, l.scale];
    }
    return null;
  }

  /** `draw` with the art multiplied by `color`, as PoB's SetDrawColor tints an image. */
  drawTinted(ctx: CanvasRenderingContext2D, name: string, cx: number, cy: number, halfW: number, halfH: number, color: string): boolean {
    const key = `${name}|${color}`;
    let c = this.tinted.get(key);
    if (!c) {
      const r = this.rect(name);
      const img = r && this.image(r.file);
      if (!r || !img) return false;
      c = document.createElement("canvas");
      c.width = r.w;
      c.height = r.h;
      const t = c.getContext("2d")!;
      t.drawImage(img, r.x, r.y, r.w, r.h, 0, 0, r.w, r.h);
      t.globalCompositeOperation = "multiply";
      t.fillStyle = color;
      t.fillRect(0, 0, r.w, r.h);
      t.globalCompositeOperation = "destination-in";
      t.drawImage(img, r.x, r.y, r.w, r.h, 0, 0, r.w, r.h);
      this.tinted.set(key, c);
    }
    ctx.drawImage(c, cx - halfW, cy - halfH, halfW * 2, halfH * 2);
    return true;
  }

  /**
   * Tiles `name` over a w×h area at `size` px per tile, one drawImage per
   * tile. A repeating CanvasPattern would be the natural tool, but filling
   * with one while the window is being resized crashes WebView2's renderer
   * (STATUS_INTEGER_DIVIDE_BY_ZERO) after roughly a hundred resize steps.
   */
  tile(ctx: CanvasRenderingContext2D, name: string, w: number, h: number, size: number): boolean {
    const r = this.rect(name);
    if (!r) return false;
    const src = this.source(r, size * devicePixelRatio);
    if (!src) return false;
    const [img, f] = src;
    for (let y = 0; y < h; y += size) {
      for (let x = 0; x < w; x += size) {
        ctx.drawImage(img, r.x / f, r.y / f, r.w / f, r.h / f, x, y, size, size);
      }
    }
    return true;
  }
}
