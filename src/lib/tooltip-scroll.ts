import type { Attachment } from "svelte/attachments";
import { modKey } from "$lib/keys";

export const wheelScroll = (_resetOn?: unknown): Attachment<HTMLElement> => (node) => {
  const overflows = () => node.scrollHeight > node.clientHeight + 1;
  const sync = () => node.toggleAttribute("data-overflowing", overflows());
  // Tooltips take no pointer events, so the wheel is caught at the window before the view under them.
  const onWheel = (e: WheelEvent) => {
    if (!modKey(e) || !overflows()) return;
    e.preventDefault();
    e.stopPropagation();
    node.scrollTop += e.deltaMode === 1 ? e.deltaY * 16 : e.deltaY;
  };
  const observer = new ResizeObserver(sync);
  observer.observe(node);
  node.scrollTop = 0;
  sync();
  window.addEventListener("wheel", onWheel, { capture: true, passive: false });
  return () => {
    observer.disconnect();
    window.removeEventListener("wheel", onWheel, { capture: true });
  };
};
