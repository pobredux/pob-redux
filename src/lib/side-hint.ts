import type { Attachment } from "svelte/attachments";

export const sideHint: Attachment<HTMLElement> = (node) => {
  const host = node.parentElement;
  const update = () => {
    host?.classList.toggle("more-left", node.scrollLeft > 1);
    host?.classList.toggle("more-right", node.scrollWidth - node.clientWidth - node.scrollLeft > 1);
  };
  const resize = new ResizeObserver(update);
  const watch = () => {
    resize.disconnect();
    resize.observe(node);
    for (const child of node.children) resize.observe(child);
    update();
  };
  const children = new MutationObserver(watch);
  children.observe(node, { childList: true });
  node.addEventListener("scroll", update, { passive: true });
  watch();
  return () => {
    resize.disconnect();
    children.disconnect();
    node.removeEventListener("scroll", update);
    host?.classList.remove("more-left", "more-right");
  };
};
