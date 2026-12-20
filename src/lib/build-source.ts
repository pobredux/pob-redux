export type BuildSource = { title: string; author: string; url: string; buildUrl: string; catalogue: string };
export type SourcePayload = { format: "pob" | "planner"; value: string; game: string };
export type SourcePreview = {
  kind: string; game: string; text: string; character?: Record<string, string | number>;
  skills?: string[]; trees?: { version: string; keystones: string[] }[];
  variants?: { id: string; name: string }[]; passive_count?: number; skill_count?: number;
  payload?: SourcePayload;
};

export type PreviewInput = { code: string } | { share: string } | { variant?: string };

export function previewRequest(source: BuildSource, input: PreviewInput) {
  if ("code" in input) return { command: "source_inspect_code", args: { code: input.code.trim() } } as const;
  if ("share" in input) {
    if (typeof input.share !== "string" || !/^https:\/\/pobb\.in\/[A-Za-z0-9_-]{12}$/.test(input.share)) {
      throw new Error("source_no_export");
    }
    return { command: "source_read", args: { source: input.share } } as const;
  }
  return { command: "source_read", args: { source: source.buildUrl, variant: input.variant } } as const;
}

export function plannerIssues(
  result: { warnings: string[]; missingPassives: string[]; missingSkills: string[] },
  labels: { import_gb_unknown_passive: (p: { name: string }) => string; import_gb_unknown_gem: (p: { name: string }) => string },
) {
  return [
    ...result.warnings,
    ...result.missingPassives.map(name => labels.import_gb_unknown_passive({ name })),
    ...result.missingSkills.map(name => labels.import_gb_unknown_gem({ name })),
  ];
}

export function sourceAttribution(source: BuildSource): string {
  return [...new Set([source.title, source.author, source.catalogue, source.buildUrl])].join("\n");
}

// The build's notes carry the source, so PoB saves it with the build and Share finds it after reopening.
const MARK = "== Imported build source ==";
const FIELDS = [["Title", "title"], ["Author", "author"], ["Page", "url"], ["Catalogue", "catalogue"], ["Build", "buildUrl"]] as const;
const BLOCK = /\n*== Imported build source ==(?:\n(?:Title|Author|Page|Catalogue|Build): [^\n]*)*/g;

export function withAttribution(notes: string, source: BuildSource): string {
  const kept = notes.replace(BLOCK, "").trimEnd();
  const block = [MARK, ...FIELDS.map(([label, key]) => `${label}: ${source[key].replace(/\s+/g, " ").trim()}`)].join("\n");
  return kept ? `${kept}\n\n${block}` : block;
}

export function readAttribution(notes: string): BuildSource | null {
  const at = notes.lastIndexOf(MARK);
  if (at < 0) return null;
  const lines = notes.slice(at + MARK.length).split("\n").slice(1, FIELDS.length + 1);
  const source = { title: "", author: "", url: "", catalogue: "", buildUrl: "" };
  for (const [label, key] of FIELDS) source[key] = lines.find((l) => l.startsWith(`${label}: `))?.slice(label.length + 2).trim() ?? "";
  return source.buildUrl || source.author ? source : null;
}

export async function importSource(
  source: BuildSource,
  pastedCode: string | undefined,
  io: {
    exportCode: (url: string) => Promise<string | SourcePayload>;
    inspect: (code: string) => Promise<{ game: string }>;
    game: () => string;
    load: (code: string, title: string) => Promise<unknown>;
    loadPlanner?: (json: string, title: string) => Promise<unknown>;
    annotate: (source: BuildSource) => Promise<unknown>;
  },
): Promise<BuildSource | null> {
  const exported = pastedCode?.trim() ?? await io.exportCode(source.buildUrl);
  const payload = typeof exported === "string" ? { format: "pob", value: exported, game: "" } : exported;
  const preview = payload.format === "planner" ? payload : await io.inspect(payload.value);
  if (preview.game !== io.game()) throw new Error("source_wrong_game");
  const result = payload.format === "planner" ? await io.loadPlanner?.(payload.value, source.title) : await io.load(payload.value, source.title);
  if (!result) return null;
  await io.annotate(source);
  return { ...source };
}
