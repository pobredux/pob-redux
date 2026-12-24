import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import ts from "typescript";
import { CompiledGameLocale, mergeGameLocaleOverride } from "../game-locale";

const source = readFileSync(new URL("./copied-items.svelte.ts", import.meta.url), "utf8");
const code = ts.transpile(source.replace(/^import .*;\r?\n/gm, ""), { module: ts.ModuleKind.ESNext, target: ts.ScriptTarget.ES2022 });
const create = new Function("invoke", "listen", "engine", "build", "gameLocale", "IS_MAIN_WINDOW", "$state", code.replace("export const copiedItems =", "return"));
const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => { resolve = done; });
  return { promise, resolve };
};
const tick = async () => { for (let n = 0; n < 8; n++) await Promise.resolve(); };
const status = (epoch: number, items: unknown[] = []) => ({ epoch, watching: true, items, error: null });
const oldItem = { id: 1, name: "PoE2 ring", text: "Rarity: RARE" };

function setup() {
  const listeners = new Map<string, (e: { payload: unknown }) => void>();
  const initial = deferred<ReturnType<typeof status>>();
  const translation = deferred<string>();
  const preview = deferred<{ raw?: string }>();
  const added = deferred<ReturnType<typeof status>>();
  const calls: { name: string; args: unknown }[] = [];
  const parsed: unknown[][] = [];
  const invoke = (name: string, args: unknown) => {
    calls.push({ name, args });
    return name === "copied_items" ? initial.promise : added.promise;
  };
  const state = Object.assign(<T,>(v: T) => v, { raw: <T,>(v: T) => v });
  const store = create(invoke, (name: string, fn: (e: { payload: unknown }) => void) => {
    listeners.set(name, fn);
    return Promise.resolve(() => {});
  }, { prepareItemPreview: (...args: unknown[]) => { parsed.push(args); return preview.promise; } },
  { info: { generation: 5 } }, { translateClipboardToEnglish: () => translation.promise }, true, state);
  const emit = (name: string, payload: unknown) => listeners.get(name)!({ payload });
  return { store, initial, translation, preview, added, calls, parsed, emit };
}

test("a late initial status cannot restore items cleared by a game switch", async () => {
  const h = setup();
  h.emit("copied-items", status(2));
  h.initial.resolve(status(0, [oldItem]));
  await tick();
  assert.deepEqual(h.store.items, []);
});

test("a candidate still being translated is discarded when the game changes", async () => {
  const h = setup();
  h.emit("copied-items", status(1));
  h.emit("copied-items:candidate", { epoch: 1, copied: "localized item" });
  h.emit("copied-items", status(3));
  h.translation.resolve("English item");
  await tick();
  assert.deepEqual(h.parsed, []);
  assert.equal(h.calls.some((c) => c.name === "copied_items_add"), false);
});

test("a preview finishing after a game switch is not added", async () => {
  const h = setup();
  h.emit("copied-items", status(1));
  h.emit("copied-items:candidate", { epoch: 1, copied: "localized item" });
  h.translation.resolve("English item");
  await tick();
  assert.deepEqual(h.parsed, [["English item", 5, true]]);
  h.emit("copied-items", status(3));
  h.preview.resolve({ raw: "old-game item" });
  await tick();
  assert.equal(h.calls.some((c) => c.name === "copied_items_add"), false);
  assert.deepEqual(h.store.items, []);
});

test("a late add reply cannot restore the old game's items", async () => {
  const h = setup();
  h.emit("copied-items", status(1));
  h.emit("copied-items:candidate", { epoch: 1, copied: "localized item" });
  h.translation.resolve("English item");
  h.preview.resolve({ raw: "PoB item" });
  await tick();
  assert.deepEqual(h.calls.at(-1), { name: "copied_items_add", args: { epoch: 1, copied: "localized item", text: "PoB item" } });
  h.emit("copied-items", status(3));
  h.added.resolve(status(1, [oldItem]));
  await tick();
  assert.deepEqual(h.store.items, []);
});

test("new-game candidates are accepted even if the build generation repeats", async () => {
  const h = setup();
  h.emit("copied-items", status(3));
  h.emit("copied-items:candidate", { epoch: 3, copied: "new item" });
  h.translation.resolve("English item");
  h.preview.resolve({ raw: "PoB item" });
  h.added.resolve(status(3, [oldItem]));
  await tick();
  assert.deepEqual(h.calls.at(-1), { name: "copied_items_add", args: { epoch: 3, copied: "new item", text: "PoB item" } });
  assert.deepEqual(h.store.items, [oldItem]);
});

test("text PoB rejects goes to the game item check as the translated text", async () => {
  const h = setup();
  h.emit("copied-items", status(1));
  h.emit("copied-items:candidate", { epoch: 1, copied: "localized currency" });
  h.translation.resolve("English currency");
  h.preview.resolve({});
  await tick();
  assert.deepEqual(h.calls.at(-1), { name: "copied_items_add_game", args: { epoch: 1, copied: "localized currency", text: "English currency" } });
});

test("a game item rejected after a game switch is not sent", async () => {
  const h = setup();
  h.emit("copied-items", status(1));
  h.emit("copied-items:candidate", { epoch: 1, copied: "localized currency" });
  h.translation.resolve("English currency");
  await tick();
  h.emit("copied-items", status(3));
  h.preview.resolve({});
  await tick();
  assert.equal(h.calls.some((c) => c.name === "copied_items_add_game"), false);
});

test("the Turkish game header translates to the English one the backend checks", () => {
  // Terms from the PoE2 Turkish game pack.
  const pack = mergeGameLocaleOverride(
    null,
    {
      clientLabels: { "Item Class": "Eşya Sınıfı", Rarity: "Nadirlik", Currency: "Para Birimi" },
      itemClasses: { "Stackable Currency": "Biriktirilebilir Para" },
      bases: { "Scroll of Wisdom": "Bilgelik Parşömeni" },
    },
    "poe2",
    "tr",
  );
  const tr = new CompiledGameLocale(pack!);
  const copied = "Eşya Sınıfı: Biriktirilebilir Para\r\nNadirlik: Para Birimi\r\nBilgelik Parşömeni\r\n--------\r\nİstif Boyutu: 27/40";
  assert.equal(tr.looksLikeMyClipboard(copied), true);
  assert.equal(tr.translateClipboardToEnglish(copied), "Item Class: Stackable Currency\nRarity: Currency\nScroll of Wisdom\n--------\nİstif Boyutu: 27/40");
});
