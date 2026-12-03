export const HEADLINE_DPS = ["FullDPS", "CombinedDPS", "TotalDPS"] as const;

export function headlineDps(stat: (key: string) => number | undefined): number | undefined {
  for (const key of HEADLINE_DPS) {
    const v = stat(key);
    if (v !== undefined && v > 0) return v;
  }
  return undefined;
}
