import assert from "node:assert/strict";
import { afterEach, describe, test } from "node:test";
import { AssetStore, type AssetManifest } from "./assets";

const origFetch = globalThis.fetch;
const origCreateImageBitmap = globalThis.createImageBitmap;
const origImage = globalThis.Image;
const origWindow = (globalThis as { window?: unknown }).window;

function installEnv(opts: {
  responses: Record<string, { ok: boolean; w: number; h: number }>;
  rejectBitmap?: boolean;
  onImage?: (img: FakeImage) => void;
}) {
  (globalThis as { window?: unknown }).window = {
    __TAURI_INTERNALS__: {
      convertFileSrc: (file: string, protocol: string) => `${protocol}://localhost/${file}`,
    },
  };
  const pending = new Map<string, () => void>();
  globalThis.fetch = ((url: string) => {
    const file = url.replace("pobasset://localhost/", "");
    const spec = opts.responses[file];
    return new Promise((resolve) => {
      const finish = () =>
        resolve({
          ok: Boolean(spec?.ok),
          blob: async () => ({ __w: spec?.w ?? 0, __h: spec?.h ?? 0 }),
        } as unknown as Response);
      pending.set(file, finish);
    });
  }) as unknown as typeof fetch;

  globalThis.createImageBitmap = (async (blob: unknown) => {
    if (opts.rejectBitmap) throw new Error("decode failed");
    const b = blob as { __w: number; __h: number };
    return { width: b.__w, height: b.__h, close() {} } as unknown as ImageBitmap;
  }) as unknown as typeof createImageBitmap;

  class FakeImage {
    crossOrigin: string | null = null;
    width = 0;
    height = 0;
    onload: (() => void) | null = null;
    onerror: (() => void) | null = null;
    set src(url: string) {
      const file = url.replace("pobasset://localhost/", "");
      const spec = opts.responses[file];
      opts.onImage?.(this);
      queueMicrotask(() => {
        if (spec?.ok) {
          this.width = spec.w;
          this.height = spec.h;
          this.onload?.();
        } else {
          this.onerror?.();
        }
      });
    }
  }
  globalThis.Image = FakeImage as unknown as typeof Image;

  return {
    flush: async (file?: string) => {
      if (file) {
        const fn = pending.get(file);
        pending.delete(file);
        fn?.();
      } else {
        const all = [...pending.values()];
        pending.clear();
        for (const fn of all) fn();
      }
      for (let i = 0; i < 6; i++) await Promise.resolve();
    },
  };
}

type FakeImage = { crossOrigin: string | null; width: number; height: number };

afterEach(() => {
  globalThis.fetch = origFetch;
  globalThis.createImageBitmap = origCreateImageBitmap;
  globalThis.Image = origImage;
  (globalThis as { window?: unknown }).window = origWindow;
});

const manifest: AssetManifest = {
  version: "1_0",
  assets: {
    Icon: { file: "TreeData/1_0/web/skills.webp", x: 0, y: 0, w: 3000, h: 3000, ow: 128, oh: 128 },
  },
  disabled: {},
  lods: {
    "TreeData/1_0/web/skills.webp": [
      { file: "TreeData/1_0/web/lod2/skills.webp", scale: 2 },
      { file: "TreeData/1_0/web/lod4/skills.webp", scale: 4 },
      { file: "TreeData/1_0/web/lod8/skills.webp", scale: 8 },
    ],
  },
};

describe("AssetStore", () => {
  test("falls back to bundled lod4 when zoomed-out lod8 404s", async () => {
    const env = installEnv({
      responses: {
        "TreeData/1_0/web/lod8/skills.webp": { ok: false, w: 0, h: 0 },
        "TreeData/1_0/web/lod4/skills.webp": { ok: true, w: 750, h: 750 },
      },
    });
    const store = new AssetStore(manifest);
    assert.equal(store.sheet("TreeData/1_0/web/skills.webp", 8), null);
    await env.flush("TreeData/1_0/web/lod8/skills.webp");

    assert.equal(store.sheet("TreeData/1_0/web/skills.webp", 8), null);
    await env.flush("TreeData/1_0/web/lod4/skills.webp");

    const got = store.sheet("TreeData/1_0/web/skills.webp", 8);
    assert.ok(got);
    assert.equal(got[1], 4);
    assert.equal(got[0].width, 750);
  });

  test("skips LODs larger than maxDim", async () => {
    const env = installEnv({
      responses: {
        "TreeData/1_0/web/skills.webp": { ok: true, w: 3000, h: 3000 },
        "TreeData/1_0/web/lod2/skills.webp": { ok: true, w: 1500, h: 1500 },
      },
    });
    const store = new AssetStore(manifest);
    assert.equal(store.sheet("TreeData/1_0/web/skills.webp", 1, 2048), null);
    await env.flush("TreeData/1_0/web/lod2/skills.webp");

    const got = store.sheet("TreeData/1_0/web/skills.webp", 1, 2048);
    assert.ok(got);
    assert.equal(got[1], 2);
    assert.equal(got[0].width, 1500);
  });

  test("sets crossOrigin anonymous on HTMLImageElement fallback", async () => {
    const seen: FakeImage[] = [];
    const env = installEnv({
      responses: {
        "TreeData/1_0/web/skills.webp": { ok: true, w: 512, h: 512 },
      },
      rejectBitmap: true,
      onImage: (img) => seen.push(img),
    });
    const store = new AssetStore(manifest);
    store.image("TreeData/1_0/web/skills.webp");
    await env.flush("TreeData/1_0/web/skills.webp");

    assert.equal(seen.length, 1);
    assert.equal(seen[0]!.crossOrigin, "anonymous");
    assert.equal(store.image("TreeData/1_0/web/skills.webp")?.width, 512);
  });

  test("clears an in-flight 404 that settles after retryFailed", async () => {
    const responses = {
      "TreeData/1_0/web/skills.webp": { ok: false, w: 0, h: 0 },
    };
    const env = installEnv({ responses });
    const store = new AssetStore(manifest);
    store.image("TreeData/1_0/web/skills.webp");
    store.retryFailed();
    await env.flush("TreeData/1_0/web/skills.webp");

    responses["TreeData/1_0/web/skills.webp"] = { ok: true, w: 1024, h: 1024 };
    store.image("TreeData/1_0/web/skills.webp");
    await env.flush("TreeData/1_0/web/skills.webp");

    assert.equal(store.image("TreeData/1_0/web/skills.webp")?.width, 1024);
  });

  test("loaded and hasFailed inspect slots without starting fetches", async () => {
    const env = installEnv({
      responses: {
        "TreeData/1_0/web/skills.webp": { ok: true, w: 512, h: 512 },
        "TreeData/1_0/web/lod8/skills.webp": { ok: false, w: 0, h: 0 },
      },
    });
    const store = new AssetStore(manifest);
    assert.equal(store.loaded("TreeData/1_0/web/skills.webp"), null);
    assert.equal(store.hasFailed("TreeData/1_0/web/lod8/skills.webp"), false);

    store.image("TreeData/1_0/web/skills.webp", true);
    store.image("TreeData/1_0/web/lod8/skills.webp", true);
    await env.flush();

    assert.equal(store.loaded("TreeData/1_0/web/skills.webp")?.width, 512);
    assert.equal(store.hasFailed("TreeData/1_0/web/lod8/skills.webp"), true);
  });
});
