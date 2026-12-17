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

export type FetchAsset = (file: string) => Promise<Response>;

interface Slot {
  img: ImageBitmap | HTMLImageElement | null;
  ready: boolean;
  failed: boolean;
  wanted: boolean;
}

/**
 * Lazily loads sprite sheets through the app's `pobasset://` protocol, or `fetchAsset` when given, and draws
 * named assets with PoB's `DrawAsset` semantics (centre + half extents).
 */
export class AssetStore {
  private slots = new Map<string, Slot>();
  private tinted = new Map<string, HTMLCanvasElement>();
  private sheetExtents = new Map<string, number>();
  private retryEpoch = 0;
  private disposed = false;
  onReady: () => void = () => {};
  private listeners = new Set<() => void>();

  constructor(
    readonly manifest: AssetManifest,
    private readonly fetchAsset?: FetchAsset,
  ) {
    for (const section of [manifest.assets, manifest.disabled]) {
      for (const r of Object.values(section)) {
        const ext = Math.max(r.x + r.w, r.y + r.h);
        if (ext > (this.sheetExtents.get(r.file) ?? 0)) this.sheetExtents.set(r.file, ext);
      }
    }
  }

  get isDisposed(): boolean {
    return this.disposed;
  }

  loaded(file: string): ImageBitmap | HTMLImageElement | null {
    const s = this.slots.get(file);
    return s?.ready ? s.img : null;
  }

  hasFailed(file: string): boolean {
    return !!this.slots.get(file)?.failed;
  }

  static async load(version: string, fetchAsset?: FetchAsset): Promise<AssetStore | null> {
    try {
      const file = `TreeData/${version}/web/manifest.json`;
      const res = await (fetchAsset ? fetchAsset(file) : fetch(convertFileSrc(file, "pobasset")));
      if (!res.ok) return null;
      return new AssetStore((await res.json()) as AssetManifest, fetchAsset);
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
      const epoch = this.retryEpoch;
      const own = this.fetchAsset;
      const url = own ? "" : convertFileSrc(file, "pobasset");
      const settled = () => {
        if (!slot.wanted || this.disposed) return;
        this.onReady();
        for (const fn of this.listeners) fn();
      };
      const done = (img: ImageBitmap | HTMLImageElement) => {
        if (this.disposed || this.slots.get(file) !== slot) {
          if (typeof ImageBitmap !== "undefined" && img instanceof ImageBitmap) img.close();
          return;
        }
        slot.img = img;
        slot.ready = true;
        settled();
      };
      const fail = () => {
        if (this.disposed || this.slots.get(file) !== slot) return;
        if (epoch !== this.retryEpoch) {
          this.slots.delete(file);
          settled();
          return;
        }
        slot.failed = true;
        settled();
      };
      const element = (blob?: Blob) => {
        if (this.disposed || this.slots.get(file) !== slot) return;
        const img = new Image();
        const src = blob ? URL.createObjectURL(blob) : url;
        const settle = (then: () => void) => () => {
          if (blob) URL.revokeObjectURL(src);
          then();
        };
        img.crossOrigin = "anonymous";
        img.onload = settle(() => done(img));
        img.onerror = settle(fail);
        img.src = src;
      };
      const get = () => (own ? own(file) : fetch(url)).then((r) => (r.ok ? r.blob() : null));
      // Decoded off the main thread; an <img> decodes on its first draw, mid-frame.
      if (typeof createImageBitmap === "function") {
        get().then((b) => (b ? createImageBitmap(b, { premultiplyAlpha: "premultiply" }).then(done, () => element(own ? b : undefined)) : fail()), fail);
      } else if (own) {
        get().then((b) => (b ? element(b) : fail()), fail);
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
    this.retryEpoch++;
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
  sheet(file: string, fmax: number, maxDim = Infinity): [ImageBitmap | HTMLImageElement, number] | null {
    const fitsImg = (img: ImageBitmap | HTMLImageElement) => img.width > 0 && img.height > 0 && img.width <= maxDim && img.height <= maxDim;
    const lods = this.manifest.lods?.[file];
    if (!lods) {
      const img = this.image(file);
      return img && fitsImg(img) ? [img, 1] : null;
    }
    const baseExt = this.sheetExtents.get(file) ?? 0;
    const all = [{ file, scale: 1 }, ...lods];
    const fitsLod = (l: Lod) => {
      const s = this.slots.get(l.file);
      if (s?.ready && s.img) return fitsImg(s.img);
      return baseExt === 0 || Math.ceil(baseExt / l.scale) <= maxDim;
    };
    let want = 0;
    for (let i = 1; i < all.length; i++) if (all[i].scale <= fmax) want = i;
    let pick = -1;
    for (let i = want; i < all.length; i++) {
      if (!this.slots.get(all[i].file)?.failed && fitsLod(all[i])) {
        pick = i;
        break;
      }
    }
    // Offline copies live at lod4 while zoomed-out requests start at lod8/lod16, so walk back when smaller LODs 404.
    if (pick < 0) {
      for (let i = want - 1; i >= 0; i--) {
        if (!this.slots.get(all[i].file)?.failed && fitsLod(all[i])) {
          pick = i;
          break;
        }
      }
    }
    if (pick >= 0) {
      const img = this.image(all[pick].file);
      if (img && fitsImg(img)) return [img, all[pick].scale];
    }
    const anchor = pick >= 0 ? pick : want;
    for (const l of [...all.slice(0, anchor).reverse(), ...all.slice(anchor + 1)]) {
      const s = this.slots.get(l.file);
      if (s?.ready && s.img && fitsImg(s.img)) return [s.img, l.scale];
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
