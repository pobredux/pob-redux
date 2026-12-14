import type { Attachment } from "svelte/attachments";

export function wheelPixels(e: WheelEvent): number {
  const dy = e.deltaMode === 1 ? e.deltaY * 33 : e.deltaMode === 2 ? e.deltaY * 300 : e.deltaY;
  return dy;
}

export function zoomDelta(e: WheelEvent): number {
  const px = wheelPixels(e);
  if (e.ctrlKey) return Math.max(-240, Math.min(240, px * 5));
  return Math.max(-400, Math.min(400, px));
}

// At either end the wheel passes through, so a strip inside a scrolling view never traps it.
export const wheelX: Attachment<HTMLElement> = (node) => {
  const onWheel = (e: WheelEvent) => {
    if (e.ctrlKey) return;
    const max = node.scrollWidth - node.clientWidth;
    const dy = wheelPixels(e);
    if (max <= 0 || !dy || e.deltaX) return;
    if ((dy < 0 && node.scrollLeft <= 0) || (dy > 0 && node.scrollLeft >= max - 1)) return;
    node.scrollLeft += dy;
    e.preventDefault();
  };
  node.addEventListener("wheel", onWheel, { passive: false });
  return () => node.removeEventListener("wheel", onWheel);
};
