import { getContext, setContext } from "svelte";
import type { Tooltip } from "$lib/engine.svelte";
import type { TNode } from "$lib/tree/model";
import type CalcBreakdownWindows from "$lib/components/CalcBreakdownWindows.svelte";
import { calcBreakdownKey, type StatBreakdownRef } from "$lib/calc-breakdown";
import { build } from "$lib/state/build.svelte";
import { stripPobText } from "$lib/pobtext";
import { statLabel } from "$lib/pob-labels";
import { MINION } from "./stats";

export class OverviewUi {
  tip = $state<{ tt: Tooltip; x: number; y: number } | null>(null);
  nodeTip = $state<{ node: TNode; x: number; y: number } | null>(null);
  breakdowns = $state<ReturnType<typeof CalcBreakdownWindows>>();
  pinnedKeys = $state(new Set<string>());
  private tipTimer = 0;
  private tipRequest = 0;

  readonly labels = $derived.by(() => {
    const out = new Map<string, string>();
    for (const r of build.sidebar?.rows ?? []) {
      if (!r.stat || !r.hasBreakdown) continue;
      const key = r.actor === "minion" ? MINION + r.stat : r.stat;
      if (!out.has(key)) out.set(key, statLabel(stripPobText(r.lhs ?? "").replace(/:\s*$/, "")));
    }
    return out;
  });

  pinned(stat: string | null) {
    return !!stat && this.pinnedKeys.has(calcBreakdownKey(this.ref(stat)));
  }

  bd(stat: string | null, title?: string) {
    if (!stat || !this.labels.has(stat)) return {};
    const label = title ?? (this.labels.get(stat) || stat);
    const open = (e: Event, pin: boolean) => this.breakdowns?.show(e.currentTarget as HTMLElement, this.ref(stat), label, pin);
    return {
      role: "button",
      tabindex: 0,
      "data-bd": "",
      "aria-pressed": this.pinned(stat),
      onmouseenter: (e: MouseEvent) => open(e, false),
      onmouseleave: () => this.breakdowns?.leave(),
      onclick: (e: MouseEvent) => open(e, true),
      onkeydown: (e: KeyboardEvent) => {
        if (e.key !== "Enter" && e.key !== " ") return;
        e.preventDefault();
        open(e, true);
      },
    };
  }

  showTip(e: MouseEvent | FocusEvent, fetch: () => Promise<Tooltip>, anchor?: Element | null) {
    clearTimeout(this.tipTimer);
    const request = ++this.tipRequest;
    const cell = (anchor ?? (e.currentTarget as HTMLElement | null))?.getBoundingClientRect();
    const x = cell && cell.right + 8 + 540 <= window.innerWidth ? cell.right + 8 : Math.max(8, (cell?.left ?? 8) - 548);
    const y = Math.min(cell?.top ?? 40, Math.max(window.innerHeight - 520, 40));
    this.tipTimer = window.setTimeout(async () => {
      try {
        const tt = await fetch();
        if (request === this.tipRequest) this.tip = { tt, x, y };
      } catch {}
    }, 120);
  }

  hideTip() {
    this.tipRequest++;
    clearTimeout(this.tipTimer);
    this.tip = null;
  }

  showNodeTip(e: MouseEvent | FocusEvent, node: TNode) {
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    this.nodeTip = { node, x: r.right + 10, y: r.top - 8 };
  }

  private ref(stat: string): StatBreakdownRef {
    return stat.startsWith(MINION) ? { stat: stat.slice(MINION.length), actor: "minion" } : { stat, actor: "player" };
  }
}

const KEY = Symbol("overview-ui");

export function provideOverviewUi() {
  return setContext(KEY, new OverviewUi());
}

export function overviewUi(): OverviewUi {
  return getContext(KEY);
}
