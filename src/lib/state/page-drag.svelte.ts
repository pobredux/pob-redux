import { getContext, setContext } from "svelte";
import type { ModuleId, Path, Zone } from "$lib/layout";

export type DropTarget = { path: Path; zone: Zone; box: { x: number; y: number; w: number; h: number } };

const KEY = Symbol("page-drag");
const EDGE = 0.25;

export class PageDrag {
  moving = $state<ModuleId | null>(null);
  target = $state<DropTarget | null>(null);
  host: HTMLElement | null = null;

  /** The pane under the pointer and the part of it a drop would fill. */
  aim(x: number, y: number) {
    const pane = document.elementFromPoint(x, y)?.closest<HTMLElement>("[data-pane]");
    if (!pane || !this.host?.contains(pane)) return (this.target = null);
    const r = pane.getBoundingClientRect();
    const h = this.host.getBoundingClientRect();
    const rx = (x - r.left) / r.width;
    const ry = (y - r.top) / r.height;
    const edges: [Zone, number][] = [
      ["left", rx],
      ["right", 1 - rx],
      ["top", ry],
      ["bottom", 1 - ry],
    ];
    const [edge, d] = edges.reduce((a, b) => (b[1] < a[1] ? b : a));
    const zone: Zone = d < EDGE ? edge : "center";
    const half = { w: r.width / 2, h: r.height / 2 };
    const box = {
      x: r.left - h.left + (zone === "right" ? half.w : 0),
      y: r.top - h.top + (zone === "bottom" ? half.h : 0),
      w: zone === "left" || zone === "right" ? half.w : r.width,
      h: zone === "top" || zone === "bottom" ? half.h : r.height,
    };
    const attr = pane.dataset.pane ?? "";
    this.target = { path: attr ? attr.split(".").map(Number) : [], zone, box };
  }

  end() {
    this.moving = null;
    this.target = null;
  }
}

export function providePageDrag() {
  const drag = new PageDrag();
  setContext(KEY, drag);
  return drag;
}

export function pageDrag() {
  return getContext<PageDrag>(KEY);
}
