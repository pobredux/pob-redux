import { anyOf, atLeast, between, joinTerms, term } from "./search";

export type HeistChoice = { id: string; name: string; frag: string };
export type HeistRogue = { id: string; name: string; jobs: Record<string, number> };
export type HeistData = {
  version: string;
  types: HeistChoice[];
  level: [string, string];
  maxJob: number;
  jobs: HeistChoice[];
  values: HeistChoice[];
  rogues: HeistRogue[];
};

export type JobSpan = [number | null, number | null];

export interface HeistState {
  types: string[];
  level: [number | null, number | null];
  jobs: Record<string, JobSpan>;
  bonus: boolean;
  values: string[];
  both: boolean;
  custom: string;
}

export function emptyHeist(): HeistState {
  return { types: [], level: [null, null], jobs: {}, bonus: false, values: [], both: true, custom: "" };
}

const positive = (v: unknown) => (typeof v === "number" && Number.isInteger(v) && v > 0 ? v : null);
const ids = (v: unknown) => (Array.isArray(v) ? v.filter((x): x is string => typeof x === "string") : []);

export function parseHeist(raw: unknown): HeistState {
  const s = emptyHeist();
  if (!raw || typeof raw !== "object") return s;
  const r = raw as Record<string, unknown>;
  s.types = ids(r.types);
  if (Array.isArray(r.level)) s.level = [positive(r.level[0]), positive(r.level[1])];
  if (r.jobs && typeof r.jobs === "object" && !Array.isArray(r.jobs)) {
    for (const [job, span] of Object.entries(r.jobs as Record<string, unknown>)) {
      if (!Array.isArray(span)) continue;
      const v: JobSpan = [positive(span[0]), positive(span[1])];
      if (v[0] !== null || v[1] !== null) s.jobs[job] = v;
    }
  }
  s.bonus = r.bonus === true;
  s.values = ids(r.values);
  s.both = r.both !== false;
  if (typeof r.custom === "string") s.custom = r.custom;
  return s;
}

export function jobRange(data: HeistData, s: HeistState, job: string): [number, number] | null {
  const span = s.jobs[job];
  if (!span || (span[0] === null && span[1] === null)) return null;
  const lo = Math.max(1, span[0] ?? 1);
  const hi = Math.min(data.maxJob, (span[1] ?? data.maxJob) + (s.bonus ? 1 : 0));
  return lo <= hi ? [lo, hi] : null;
}

export function rogueJobs(rogue: HeistRogue): Record<string, JobSpan> {
  return Object.fromEntries(Object.entries(rogue.jobs).map(([job, level]) => [job, [null, level] as JobSpan]));
}

const digits = (lo: number, hi: number) => (lo === hi ? `${lo}` : hi === lo + 1 ? `[${lo}${hi}]` : `[${lo}-${hi}]`);

export function jobPiece(data: HeistData, s: HeistState, job: HeistChoice): string | null {
  const range = jobRange(data, s, job.id);
  if (!range) return null;
  return range[0] === 1 && range[1] === data.maxJob ? job.frag : `${job.frag}.*${digits(range[0], range[1])}`;
}

function levelBody(data: HeistData, [lo, hi]: HeistState["level"]): string {
  if (lo === null && hi === null) return "";
  const from = lo ?? 1;
  if (hi !== null && hi < from) return "";
  return `${data.level[0]}${hi === null ? atLeast(from) : between(from, hi)}${data.level[1]}`;
}

export function compileHeist(data: HeistData, s: HeistState): { query: string; terms: string[] } {
  const jobs = data.jobs.map((j) => jobPiece(data, s, j)).filter((p): p is string => p !== null);
  const values = data.values.filter((v) => s.values.includes(v.id)).map((v) => v.frag);
  const filters = [
    ...(s.both || !jobs.length || !values.length ? [term(anyOf(jobs)), term(anyOf(values))] : [term(anyOf([...jobs, ...values]))]),
    term(levelBody(data, s.level)),
  ].filter(Boolean);
  const types = data.types.filter((t) => s.types.includes(t.id));
  const scope = term(anyOf((types.length ? types : data.types).map((t) => t.frag)));
  const terms = [...(filters.length || types.length ? [scope, ...filters] : []), s.custom.trim()].filter(Boolean);
  return { query: joinTerms(terms), terms };
}
