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

// A trackpad swipe sends a burst of small deltas; one step per burst keeps a swipe from skipping options.
const STEP_GAP_MS = 150;

export function wheelStep(step: (dir: 1 | -1) => void): Attachment<HTMLElement> {
  return (node) => {
    let last = -Infinity;
    const onWheel = (e: WheelEvent) => {
      const dy = wheelPixels(e);
      if (e.ctrlKey || !dy || Math.abs(e.deltaX) > Math.abs(dy)) return;
      e.preventDefault();
      if (e.timeStamp - last < STEP_GAP_MS) return;
      last = e.timeStamp;
      step(dy > 0 ? 1 : -1);
    };
    node.addEventListener("wheel", onWheel, { passive: false });
    return () => node.removeEventListener("wheel", onWheel);
  };
}
