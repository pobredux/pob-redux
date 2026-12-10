import { getContext, setContext } from "svelte";
import type CalcBreakdownWindows from "$lib/components/CalcBreakdownWindows.svelte";
import type { CalcSection } from "$lib/engine.svelte";
import { calcBreakdownKey, type CalcBreakdownRef } from "$lib/calc-breakdown";
import { calcsData } from "./data.svelte";

export class CalcsUi {
  breakdowns = $state<ReturnType<typeof CalcBreakdownWindows>>();
  pinnedKeys = $state(new Set<string>());

  ref(sec: CalcSection, sub: number, row: number, col: number): CalcBreakdownRef {
    return { section: sec.index, sub, row, col, actor: calcsData.actor };
  }

  pinned(sec: CalcSection, sub: number, row: number, col: number) {
    return this.pinnedKeys.has(calcBreakdownKey(this.ref(sec, sub, row, col)));
  }

  show(node: HTMLElement, sec: CalcSection, sub: number, row: number, col: number, title: string, pin: boolean) {
    this.breakdowns?.show(node, this.ref(sec, sub, row, col), title, pin);
  }

  leave() {
    this.breakdowns?.leave();
  }
}

const KEY = Symbol("calcs-ui");

export function provideCalcsUi() {
  return setContext(KEY, new CalcsUi());
}

export function calcsUi(): CalcsUi {
  return getContext(KEY);
}
