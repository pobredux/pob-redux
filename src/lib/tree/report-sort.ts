export type ReportColumn = "name" | "a" | "b" | "dist";
export type ReportSort = { column: ReportColumn; reverse: boolean };

export interface ReportEntry {
  name: string;
  /** The first and second value columns. */
  a: number;
  b: number;
  dist: number;
  /** Orders rows that tie, and every row while no column is picked. */
  score: number;
}

const names = new Intl.Collator(undefined, { numeric: true });

/** Names run A to Z and points from the shortest path; values run from the highest. */
const ORDER: Record<ReportColumn, (x: ReportEntry, y: ReportEntry) => number> = {
  name: (x, y) => names.compare(x.name, y.name),
  a: (x, y) => y.a - x.a,
  b: (x, y) => y.b - x.b,
  dist: (x, y) => x.dist - y.dist,
};

export const pointsUp = (s: ReportSort) => (s.column === "name" || s.column === "dist") !== s.reverse;

export function sortReport<T extends ReportEntry>(rows: T[], sort: ReportSort | null): T[] {
  const sign = sort?.reverse ? -1 : 1;
  return [...rows].sort((x, y) => (sort ? sign * ORDER[sort.column](x, y) : 0) || y.score - x.score || ORDER.name(x, y));
}

/** The sort after a click: a new column, then the same one reversed, then `rest` when the report has an order of its own. */
export function nextSort<R extends ReportSort | null>(now: ReportSort | null, column: ReportColumn, rest?: R): ReportSort | R {
  if (now?.column !== column) return { column, reverse: false };
  if (now.reverse && rest !== undefined) return rest;
  return { column, reverse: !now.reverse };
}
