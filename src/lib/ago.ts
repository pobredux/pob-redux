export function ago(ts: number, locale: string): string {
  const fmt = new Intl.RelativeTimeFormat(locale, { numeric: "auto", style: "short" });
  const s = (ts - Date.now()) / 1000;
  for (const [unit, size] of [["year", 31_536_000], ["month", 2_592_000], ["week", 604_800], ["day", 86_400], ["hour", 3_600], ["minute", 60]] as const) {
    if (Math.abs(s) >= size) return fmt.format(Math.round(s / size), unit);
  }
  return fmt.format(0, "minute");
}
