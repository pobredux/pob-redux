import { tick } from "svelte";
import { engine, type BreakdownSection } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { statLabelText } from "$lib/pob-labels";
import { m } from "$lib/paraglide/messages";

type Shown = { sections: BreakdownSection[]; row: number; title: string; y: number; left: number; width: number; ready: boolean };

const GAP = 8;
const MIN_WIDTH = 360;
const MAX_WIDTH = 720;

function beside(anchor: DOMRect) {
  const right = innerWidth - anchor.right - GAP * 2;
  if (right >= MIN_WIDTH) return { left: anchor.right + GAP, width: Math.min(MAX_WIDTH, right) };
  const left = anchor.left - GAP * 2;
  if (left >= MIN_WIDTH) {
    const width = Math.min(MAX_WIDTH, left);
    return { left: anchor.left - GAP - width, width };
  }
  return { left: GAP, width: Math.min(MAX_WIDTH, innerWidth - GAP * 2) };
}

export const rowTitle = (lhs: string | null) => statLabelText(lhs).replace(/:\s*$/, "") || m.sidebar_breakdown();

export class SidebarBreakdown {
  pinned = $state.raw<Shown | null>(null);
  hover = $state.raw<Shown | null>(null);
  shown = $derived(this.hover ?? this.pinned);
  isPinned = $derived(this.shown !== null && this.shown === this.pinned);
  pop = $state<HTMLElement>();
  #timer = 0;
  #request = 0;
  #cache = new Map<string, BreakdownSection[]>();
  #anchor: () => HTMLElement | undefined;

  constructor(anchor: () => HTMLElement | undefined) {
    this.#anchor = anchor;
    $effect(() => {
      build.rev;
      this.#cache.clear();
      this.pinned = null;
      this.hover = null;
    });
  }

  async #place(shown: Shown, clientY: number) {
    await tick();
    if (this.shown !== shown || !this.pop) return;
    const height = this.pop.getBoundingClientRect().height;
    const placed = { ...shown, y: Math.max(40, Math.min(clientY - 40, innerHeight - height - 12)), ready: true };
    if (this.pinned === shown) this.pinned = placed;
    if (this.hover === shown) this.hover = placed;
  }

  show(clientY: number, row: number, title: string, pin: boolean) {
    clearTimeout(this.#timer);
    const request = ++this.#request;
    if (this.pinned?.row === row) {
      this.hover = null;
      if (pin) this.pinned = null;
      return;
    }
    const key = `${row}:${build.rev}`;
    const apply = (sections: BreakdownSection[]) => {
      if (!pin && request !== this.#request) return;
      const rect = this.#anchor()?.getBoundingClientRect();
      const x = rect ? beside(rect) : { left: GAP, width: MAX_WIDTH };
      const next = { sections, row, title, y: Math.max(40, clientY - 40), ...x, ready: false };
      if (pin) {
        this.pinned = next;
        this.hover = null;
      } else {
        this.hover = next;
      }
      void this.#place(next, clientY);
    };
    const cached = this.#cache.get(key);
    // While a breakdown is pinned, the pointer crosses other rows on its way to it.
    const delay = pin ? 0 : this.pinned ? 250 : cached ? 0 : 140;
    if (cached && delay === 0) {
      apply(cached);
      return;
    }
    this.#timer = window.setTimeout(async () => {
      try {
        const sections = cached ?? (await engine.sidebarBreakdown(row)).sections;
        this.#cache.set(key, sections);
        apply(sections);
      } catch {
        /* row changed under us */
      }
    }, delay);
  }

  leave() {
    clearTimeout(this.#timer);
    this.#request++;
    this.hover = null;
  }

  unpin() {
    this.pinned = null;
  }
}
