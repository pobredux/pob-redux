import type { Attachment } from "svelte/attachments";
import type { Side } from "$lib/state/ui.svelte";

const THRESHOLD = 6;

interface Opts {
  panel: () => HTMLElement | undefined;
  side: () => Side;
  drop: (side: Side) => void;
}

const swallow = (e: Event) => {
  e.stopPropagation();
  e.preventDefault();
};

export function dockDrag(o: Opts): Attachment<HTMLElement> {
  return (handle) => {
    const down = (e: PointerEvent) => {
      if (e.button !== 0 || (e.target as Element).closest("input, select, textarea")) return;
      const panel = o.panel();
      const body = panel?.parentElement;
      if (!panel || !body) return;
      const sx = e.clientX;
      const sy = e.clientY;
      let zone: HTMLDivElement | null = null;
      let target = o.side();

      const move = (ev: PointerEvent) => {
        const dx = ev.clientX - sx;
        if (!zone) {
          if (Math.hypot(dx, ev.clientY - sy) < THRESHOLD) return;
          handle.setPointerCapture(e.pointerId);
          zone = document.createElement("div");
          zone.className = "dockzone";
          document.body.append(zone);
          panel.classList.add("docking");
          document.documentElement.classList.add("dockdrag");
        }
        panel.style.translate = `${dx}px 0`;
        const b = body.getBoundingClientRect();
        const pad = parseFloat(getComputedStyle(body).paddingTop) || 0;
        const w = panel.offsetWidth;
        target = ev.clientX < b.left + b.width / 2 ? "left" : "right";
        zone.style.top = `${b.top + pad}px`;
        zone.style.height = `${b.height - 2 * pad}px`;
        zone.style.width = `${w}px`;
        zone.style.left = `${target === "left" ? b.left + pad : b.right - pad - w}px`;
      };
      const finish = (commit: boolean) => {
        window.removeEventListener("pointermove", move);
        window.removeEventListener("pointerup", up);
        window.removeEventListener("pointercancel", cancel);
        window.removeEventListener("keydown", key, true);
        if (!zone) return;
        zone.remove();
        panel.classList.remove("docking");
        panel.style.translate = "";
        document.documentElement.classList.remove("dockdrag");
        window.addEventListener("click", swallow, { capture: true, once: true });
        setTimeout(() => window.removeEventListener("click", swallow, true), 0);
        if (commit && target !== o.side()) o.drop(target);
      };
      const up = () => finish(true);
      const cancel = () => finish(false);
      const key = (ev: KeyboardEvent) => {
        if (ev.key !== "Escape" || !zone) return;
        ev.preventDefault();
        ev.stopPropagation();
        finish(false);
      };
      window.addEventListener("pointermove", move);
      window.addEventListener("pointerup", up);
      window.addEventListener("pointercancel", cancel);
      window.addEventListener("keydown", key, true);
    };
    handle.addEventListener("pointerdown", down);
    return () => handle.removeEventListener("pointerdown", down);
  };
}
