import type { Attachment } from "svelte/attachments";

type Axis = "x" | "y";

function scrolls(el: HTMLElement, axis: Axis) {
  const style = getComputedStyle(el);
  const overflow = axis === "x" ? style.overflowX : style.overflowY;
  if (overflow !== "auto" && overflow !== "scroll") return false;
  return axis === "x" ? el.scrollWidth > el.clientWidth + 1 : el.scrollHeight > el.clientHeight + 1;
}

function scroller(from: Element | null, root: HTMLElement, axis: Axis) {
  for (let el = from; el instanceof HTMLElement; el = el.parentElement) {
    if (scrolls(el, axis)) return el;
    if (el === root) break;
  }
  return null;
}

export const panDrag: Attachment<HTMLElement> = (node) => {
  let claimed = false;
  const onDown = (e: PointerEvent) => {
    claimed = false;
    const target = e.target as Element;
    if (e.button !== 1 || target.closest("canvas, a[href]")) return;
    const x = scroller(target, node, "x");
    const y = scroller(target, node, "y");
    if (!x && !y) return;
    claimed = true;
    const from = { px: e.clientX, py: e.clientY, left: x?.scrollLeft ?? 0, top: y?.scrollTop ?? 0 };
    node.setPointerCapture(e.pointerId);
    node.style.cursor = "grabbing";
    const onMove = (ev: PointerEvent) => {
      if (x) x.scrollLeft = from.left - (ev.clientX - from.px);
      if (y) y.scrollTop = from.top - (ev.clientY - from.py);
    };
    const onUp = () => {
      node.removeEventListener("pointermove", onMove);
      node.removeEventListener("pointerup", onUp);
      node.removeEventListener("pointercancel", onUp);
      node.style.cursor = "";
    };
    node.addEventListener("pointermove", onMove);
    node.addEventListener("pointerup", onUp);
    node.addEventListener("pointercancel", onUp);
  };
  // The browser starts its own middle-button autoscroll on mousedown, which follows pointerdown.
  const onMouseDown = (e: MouseEvent) => {
    if (e.button === 1 && claimed) e.preventDefault();
  };
  node.addEventListener("pointerdown", onDown);
  node.addEventListener("mousedown", onMouseDown);
  return () => {
    node.removeEventListener("pointerdown", onDown);
    node.removeEventListener("mousedown", onMouseDown);
  };
};
