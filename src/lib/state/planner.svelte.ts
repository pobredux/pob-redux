import { engine, writeTextFile, trashPlannerFiles, type GameBuildExportResult, type PlannerMode, type PlannerRow } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { m } from "$lib/paraglide/messages";

/** Where a PoB build's Build Planner export goes: a file, or a folder for one file per row. */
export interface PlannerLink {
  mode: PlannerMode;
  target: string;
  /** Rows the user changed; absent, each export follows the suggestion. */
  rows?: PlannerRow[] | null;
  notes?: boolean;
  /** Absent means on, as links from older versions always updated. */
  auto?: boolean;
  written?: string[];
}

export interface PlannerWrite {
  paths: string[];
  result: GameBuildExportResult;
  trashed: number;
}

const LINKS_KEY = "pob-redux:planner-links";
export const AUTHOR_KEY = "pob-redux:author";

const fileName = (name: string) => name.replace(/[\\/:*?"<>|]/g, "").trim() || "build";
const folderOf = (path: string) => path.replace(/[\\/][^\\/]*$/, "");
const samePath = (a: string, b: string) => a.replace(/\\/g, "/").toLowerCase() === b.replace(/\\/g, "/").toLowerCase();

function loadLinks(): Record<string, PlannerLink> {
  try {
    return JSON.parse(localStorage.getItem(LINKS_KEY) ?? "{}");
  } catch {
    return {};
  }
}

class PlannerStore {
  links = $state<Record<string, PlannerLink>>(loadLinks());

  linkFor(buildFile: string | null | undefined): PlannerLink | null {
    return buildFile ? (this.links[buildFile] ?? null) : null;
  }

  isAuto(link: PlannerLink | null): boolean {
    return !!link && link.auto !== false;
  }

  setLink(buildFile: string, link: PlannerLink | null) {
    const next = { ...this.links };
    if (link) next[buildFile] = link;
    else delete next[buildFile];
    this.links = next;
    try {
      localStorage.setItem(LINKS_KEY, JSON.stringify(next));
    } catch {}
  }

  /** Exports the open build, writes it, and recycles files the last export wrote that this one did not. */
  async write(link: PlannerLink): Promise<PlannerWrite> {
    let author = "";
    try {
      author = localStorage.getItem(AUTHOR_KEY) ?? "";
    } catch {}
    const r = await build.run(
      () => engine.exportGameBuild({ mode: link.mode, rows: link.rows ?? undefined, notes: !!link.notes, author: author || undefined }),
      { sync: link.mode !== "current", user: false },
    );
    if (!r) throw new Error(build.error ?? "export failed");
    const paths: string[] = [];
    for (const f of r.files) {
      const path = link.mode === "each" ? `${link.target}/${fileName(f.name)}.build` : link.target;
      await writeTextFile(path, f.json);
      paths.push(path);
    }
    const folder = link.mode === "each" ? link.target : folderOf(link.target);
    const stale = (link.written ?? []).filter((old) => !paths.some((p) => samePath(p, old)));
    const trashed = stale.length ? await trashPlannerFiles(folder, stale).catch(() => 0) : 0;
    return { paths, result: r, trashed };
  }

  async sync(buildFile: string) {
    const link = this.linkFor(buildFile);
    if (!link || !this.isAuto(link)) return;
    try {
      const w = await this.write(link);
      this.setLink(buildFile, { ...link, written: w.paths });
      build.say(w.trashed ? m.import_planner_updated_trashed({ count: w.trashed }) : m.import_planner_updated());
    } catch (e) {
      build.error = m.import_planner_update_failed({ error: String(e) });
    }
  }
}

export const planner = new PlannerStore();
build.onSaved((path) => planner.sync(path));
