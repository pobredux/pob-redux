import type { OverviewColumnId, OverviewColumns, OverviewStatEntry } from "$lib/engine.svelte";

export const OVERVIEW_COLUMNS: OverviewColumnId[] = ["offence", "resources", "resists", "defences"];
export const MAX_OVERVIEW_STATS = 6;
export const MINION = "Minion.";

export type ColumnLists = Record<OverviewColumnId, string[]>;
type Value = (key: string) => number | null;
type DefaultStat = { key: string; hideZero: boolean; also?: string };

const OFFENCE = ["Speed", "CritChance", "CritMultiplier", "HitChance"];

export function defaultStats(column: OverviewColumnId, opts: { minion: boolean; poe2: boolean }): DefaultStat[] {
  const stat = (key: string, hideZero = false, also?: string): DefaultStat => ({ key, hideZero, also });
  switch (column) {
    case "offence":
      return OFFENCE.map((k) => stat(opts.minion ? MINION + k : k, true));
    case "resources":
      return [
        stat("Life"),
        stat("EnergyShield", true),
        stat("Mana"),
        ...(opts.poe2 ? [stat("Spirit")] : []),
        stat("Rage", true, "MaximumRage"),
        stat("CurrentDarkness", true, "MaximumDarkness"),
        stat("Nightguard", true),
        stat("Ward", true),
      ];
    case "resists":
      return ["FireResist", "ColdResist", "LightningResist", "ChaosResist"].map((k) => stat(k));
    case "defences":
      return [stat("Armour", true), stat("Evasion", true), stat("LifeRegenRecovery"), stat("EnergyShieldRegenRecovery", true), stat("ManaRegenRecovery")];
  }
}

export function columnKeys(column: OverviewColumnId, columns: OverviewColumns | null, opts: { minion: boolean; poe2: boolean }, value: Value): string[] {
  const own = columns?.[column];
  if (own) return own;
  const has = (key: string | undefined) => !!key && (value(key) ?? 0) !== 0;
  return defaultStats(column, opts)
    .filter((s) => !s.hideZero || has(s.key) || has(s.also))
    .map((s) => s.key);
}

export function formatSpec(v: number, entry: Pick<OverviewStatEntry, "fmt" | "pc" | "mod">, num: (v: number, digits: number) => string): string {
  const x = entry.mod ? v * 100 - 100 : entry.pc ? v * 100 : v;
  const spec = /^(\+?)(?:\.(\d+))?([dfg])(.*)$/.exec(entry.fmt);
  if (!spec) return num(x, 0);
  const digits = spec[3] === "d" ? 0 : Number(spec[2] ?? 0);
  return `${spec[1] && x >= 0 ? "+" : ""}${num(x, digits)}${spec[4].replace(/%%/g, "%")}`;
}

export function moveStat(lists: ColumnLists, key: string, to: OverviewColumnId, index: number): ColumnLists | null {
  const from = OVERVIEW_COLUMNS.find((c) => lists[c].includes(key));
  if (from !== to && lists[to].length >= MAX_OVERVIEW_STATS) return null;
  const out = { ...lists };
  if (from) out[from] = lists[from].filter((k) => k !== key);
  const target = [...out[to]];
  target.splice(Math.max(0, Math.min(index, target.length)), 0, key);
  out[to] = target;
  return out;
}
