import type { Attachment } from "svelte/attachments";

// At either end the wheel passes through, so a strip inside a scrolling view never traps it.
export const wheelX: Attachment<HTMLElement> = (node) => {
  const onWheel = (e: WheelEvent) => {
    const max = node.scrollWidth - node.clientWidth;
    if (max <= 0 || !e.deltaY || e.deltaX) return;
    if ((e.deltaY < 0 && node.scrollLeft <= 0) || (e.deltaY > 0 && node.scrollLeft >= max - 1)) return;
    node.scrollLeft += e.deltaY;
    e.preventDefault();
  };
  node.addEventListener("wheel", onWheel, { passive: false });
  return () => node.removeEventListener("wheel", onWheel);
};
