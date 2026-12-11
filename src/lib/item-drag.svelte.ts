import { isMac } from "$lib/keys";

type DragArt = { name: string; baseName: string | null; rarity: string | null };

export type ItemDragSource = {
  itemId: number;
  art: DragArt;
  from: string | null;
  fits: readonly string[];
  start?: () => void;
  drop: (to: string, copy: boolean) => void;
};

type Drag = { itemId: number; art: DragArt; from: string | null; fits: ReadonlySet<string>; x: number; y: number; copy: boolean; over: string | null };

export const itemDrag = $state<{ current: Drag | null }>({ current: null });

// Ctrl+click is a right-click on macOS, so Option copies there, as in Finder.
export const copyKeyLabel = isMac ? "⌥" : "Ctrl";
const copyHeld = (e: KeyboardEvent | MouseEvent) => (isMac ? e.altKey : e.ctrlKey);

const THRESHOLD = 5;

function slotAt(x: number, y: number): string | null {
  return document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-drop-slot]")?.dataset.dropSlot ?? null;
}

export function canDrop(drag: Drag, slot: string): boolean {
  return drag.fits.has(slot) && slot !== drag.from;
}

export function startItemDrag(event: PointerEvent, source: ItemDragSource) {
  if (event.button !== 0 || itemDrag.current) return;
  const pointerId = event.pointerId;
  const startX = event.clientX;
  const startY = event.clientY;
  const handle = event.currentTarget as HTMLElement;
  let drag: Drag | null = null;

  const onMove = (e: PointerEvent) => {
    if (e.pointerId !== pointerId) return;
    if (!drag) {
      if (Math.hypot(e.clientX - startX, e.clientY - startY) < THRESHOLD) return;
      source.start?.();
      if (handle.isConnected) handle.setPointerCapture(pointerId);
      document.documentElement.classList.add("item-dragging");
      itemDrag.current = { itemId: source.itemId, art: source.art, from: source.from, fits: new Set(source.fits), x: 0, y: 0, copy: false, over: null };
      drag = itemDrag.current;
    }
    drag.x = e.clientX;
    drag.y = e.clientY;
    drag.copy = copyHeld(e);
    drag.over = slotAt(e.clientX, e.clientY);
  };
  const onKey = (e: KeyboardEvent) => {
    if (!drag) return;
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      finish(false);
      return;
    }
    drag.copy = copyHeld(e);
  };
  const onUp = (e: PointerEvent) => {
    if (e.pointerId === pointerId) finish(true);
  };
  const onCancel = () => finish(false);
  const blockNative = (e: DragEvent) => e.preventDefault();
  const swallowClick = (e: MouseEvent) => {
    e.preventDefault();
    e.stopPropagation();
    window.removeEventListener("pointerdown", disarm, true);
  };
  const disarm = () => window.removeEventListener("click", swallowClick, true);

  function finish(commit: boolean) {
    window.removeEventListener("pointermove", onMove);
    window.removeEventListener("pointerup", onUp);
    window.removeEventListener("pointercancel", onCancel);
    window.removeEventListener("keydown", onKey, true);
    window.removeEventListener("keyup", onKey, true);
    window.removeEventListener("blur", onCancel);
    window.removeEventListener("dragstart", blockNative, true);
    if (!drag) return;
    const done = drag;
    itemDrag.current = null;
    document.documentElement.classList.remove("item-dragging");
    // The release still sends a click to the dragged button; a stale guard goes at the next press.
    window.addEventListener("click", swallowClick, { capture: true, once: true });
    window.addEventListener("pointerdown", disarm, { capture: true, once: true });
    if (commit && done.over && canDrop(done, done.over)) source.drop(done.over, done.copy);
  }

  window.addEventListener("pointermove", onMove);
  window.addEventListener("pointerup", onUp);
  window.addEventListener("pointercancel", onCancel);
  window.addEventListener("keydown", onKey, true);
  window.addEventListener("keyup", onKey, true);
  window.addEventListener("blur", onCancel);
  // The item art is an <img>, whose native drag would cancel the pointer stream.
  window.addEventListener("dragstart", blockNative, true);
}
