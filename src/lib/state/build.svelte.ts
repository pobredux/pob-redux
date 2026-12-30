import { m } from "$lib/paraglide/messages";
import { withAttribution, type SourceCredit } from "$lib/build-source";
import type { CoreView } from "$lib/view-registry";
import {
  engine,
  poolPresync,
  poolTrim,
  buildFileGame,
  buildXmlGame,
  appPaths,
  type BuildInfo,
  type ClassInfo,
  type SavedBuildFile,
  type Sidebar,
  type Skills,
  type SpecInfo,
  type TreeClickResult,
  type TreeState,
  type WeaponSet,
  type WeaponSetMode,
} from "$lib/engine.svelte";
import { game } from "$lib/state/game.svelte";
import { confirm, type ConfirmRequest } from "$lib/state/confirm.svelte";
import { treeHistory } from "$lib/state/tree-history.svelte";
import { save as saveDialog } from "@tauri-apps/plugin-dialog";
import { emit } from "@tauri-apps/api/event";
import { IS_MAIN_WINDOW, WINDOW_LABEL } from "$lib/window";

const AUTOSAVE_KEY = "pob-redux:autosave";
const BLANK_KEY = "pob-redux:blank";

/** One snapshot per game; PoE2 keeps the key from before there were two. */
export function autosaveKey() {
  return game.isPoe2 ? AUTOSAVE_KEY : `${AUTOSAVE_KEY}:${game.current}`;
}

type Snapshot = { xml: string; name: string; file: string | null; fileModified: number | null; unsaved: boolean };
/** `closed`: the user closed this build, so the next start does not reopen it; the Builds tab still offers it. */
export type StoredSnapshot = Partial<Snapshot> & { at?: number; closed?: boolean };

export function readSnapshot(): StoredSnapshot | null {
  try {
    return JSON.parse(localStorage.getItem(autosaveKey()) ?? "null");
  } catch {
    return null;
  }
}

export type ViewId = CoreView | "import" | (string & {});

/**
 * The one live build. Mutations go through the engine and then re-pull the
 * derived state (build info, sidebar, tree allocation) so every view reflects
 * PoB's own numbers. Calls are serialised by the engine thread; issuing them
 * concurrently from here is safe.
 */
class BuildStore {
  info = $state.raw<BuildInfo | null>(null);
  sidebar = $state.raw<Sidebar | null>(null);
  tree = $state.raw<TreeState | null>(null);
  skills = $state.raw<Skills | null>(null);
  specs = $state.raw<SpecInfo[]>([]);
  classes = $state.raw<ClassInfo[]>([]);
  private classesTree: string | null = null;
  /** PoE1's alternate ascendancies; empty on PoE2. */
  secondaryAscendancies = $state.raw<{ id: number; name: string }[]>([]);
  /** Engine metadata (PoB version, tree versions); fetched once. */
  meta = $state.raw<{ pobVersion: string; treeVersions: string[]; latestTreeVersion: string; previewTreeVersions: string[] } | null>(null);
  view = $state<ViewId>("overview");
  busy = $state(0);
  error = $state<string | null>(null);
  /** Bumped when calc output changes; views use it to refetch their own data. */
  rev = $state(0);
  /** Set to ask the tree view to centre on the ascendancy ring; the view clears it. */
  ascendancyFocus = $state(false);
  /**
   * Mutations the user made in the app. The assistant's own writes arrive as
   * `mcp:changed` and pass `user: false`, so a Try experiment can tell whether
   * rolling back would also discard something the user did by hand.
   */
  userEdits = $state(0);

  get loaded() {
    return this.info !== null;
  }

  async credit(source: SourceCredit | null) {
    if (source) await this.run(async () => engine.setNotes(withAttribution((await engine.getNotes()).text, source)), { user: false });
  }

  async run<T>(fn: () => Promise<T>, opts: { sync?: boolean; user?: boolean } = {}): Promise<T | undefined> {
    if (opts.user !== false) this.userEdits++;
    this.busy++;
    try {
      const r = await fn();
      if (opts.sync !== false) await this.sync();
      return r;
    } catch (e) {
      this.error = String(e);
      console.error(e);
      // A method can fail after it already changed the build, so the views still follow what the engine holds.
      if (opts.sync !== false) await this.sync().catch(() => {});
      return undefined;
    } finally {
      this.busy--;
      // Every other window re-syncs; a popped-out assistant also follows the count for its Undo warning.
      if (opts.user !== false) emit("build:edited", { from: WINDOW_LABEL }).catch(() => {});
    }
  }

  private autosaveTimer: ReturnType<typeof setTimeout> | undefined;
  private lastAutosave: Snapshot | null = null;
  private presyncTimer: ReturnType<typeof setTimeout> | undefined;
  private trimTimer: ReturnType<typeof setTimeout> | undefined;

  /** Keep the worker engines on the current build so parallel scans skip their sync. */
  private schedulePresync() {
    clearTimeout(this.presyncTimer);
    this.presyncTimer = setTimeout(() => {
      if (this.busy === 0) poolPresync().catch(() => {});
    }, 400);
    this.scheduleTrim();
  }

  /** A scan leaves every engine full of dead calc state; collect it once things go quiet. */
  private scheduleTrim() {
    clearTimeout(this.trimTimer);
    this.trimTimer = setTimeout(() => {
      if (this.busy === 0) poolTrim().catch(() => {});
    }, 6_000);
  }

  /**
   * Snapshot the build XML to localStorage a few seconds after the last change.
   * It is what the app reopens on the next start, so it has to be close to the
   * state the user last saw rather than minutes behind it.
   */
  private scheduleAutosave() {
    clearTimeout(this.autosaveTimer);
    this.autosaveTimer = setTimeout(() => void this.autosave(), 3_000);
  }

  private blankAt = $state<{ generation: number; rev: number } | null>(null);

  /** Boot's blank fallback is not autosaved until it changes, so an untouched start greets the user again. */
  markBlank(blank: boolean) {
    this.blankAt = blank && this.info ? { generation: this.info.generation, rev: this.info.rev } : null;
    sessionStorage.setItem(BLANK_KEY, JSON.stringify(this.blankAt));
  }

  /** After a renderer crash the engine still holds the build: bring back whether it is the untouched blank. */
  resumeBlank() {
    try {
      this.blankAt = JSON.parse(sessionStorage.getItem(BLANK_KEY) ?? "null");
    } catch {}
  }

  /** The untouched blank from boot or from closing a build: nothing to close or save. */
  get blank() {
    return !!this.blankAt && this.info?.generation === this.blankAt.generation && this.info.rev === this.blankAt.rev;
  }

  private async autosave(saved?: SavedBuildFile): Promise<boolean> {
    const info = this.info;
    if (!info || this.busy > 0) {
      this.scheduleAutosave();
      return !info;
    }
    if (saved && (info.generation !== saved.generation || info.rev !== saved.rev || info.file !== saved.path)) return false;
    if (!saved && this.blankAt && info.generation === this.blankAt.generation && info.rev === this.blankAt.rev) return true;
    const key = autosaveKey();
    try {
      const { xml, fileModified, unsaved } = saved?.snapshot ?? await engine.saveBuildXml();
      if (info !== this.info || key !== autosaveKey() || this.busy > 0) return false;
      const snapshot: Snapshot = { xml, name: info.name, file: info.file ?? null, fileModified, unsaved };
      const last = this.lastAutosave;
      if (!saved && last && (Object.keys(snapshot) as (keyof Snapshot)[]).every((k) => last[k] === snapshot[k])) return true;
      localStorage.setItem(key, JSON.stringify({ ...snapshot, at: Date.now() }));
      this.lastAutosave = snapshot;
      if (saved) clearTimeout(this.autosaveTimer);
      return true;
    } catch {
      // engine busy or storage full; the next change retries
      return false;
    }
  }

  /** Store the open build's snapshot now; false if it could not be stored. */
  flushAutosave(): Promise<boolean> {
    clearTimeout(this.autosaveTimer);
    return this.autosave();
  }

  /**
   * Reopen whatever was open when the app last ran, from the snapshot. A saved
   * build keeps its file so Save still writes there. Returns false when there
   * is nothing to reopen or the snapshot no longer loads.
   */
  async reopenLast(): Promise<boolean> {
    const saved = readSnapshot();
    if (!saved?.xml || saved.closed) return false;
    try {
      await engine.loadBuildXml(saved.xml, saved.name, saved.file ?? undefined, {
        fileModified: saved.fileModified,
        unsaved: saved.unsaved,
      });
      await this.sync();
      return true;
    } catch (e) {
      console.warn("could not reopen the last build", e);
      const reason = String(e).split("\n")[0];
      this.error = m.app_reopen_failed({ build: saved.name ? `"${saved.name}"` : m.app_recover_build_fallback(), reason });
      return false;
    }
  }

  /** The Builds tab's Restore: the snapshot reopens with its file and unsaved state, as at startup. */
  async restoreSnapshot() {
    const saved = readSnapshot();
    const xml = saved?.xml;
    if (!saved || !xml) return undefined;
    const r = await this.run(() =>
      engine.loadBuildXml(xml, saved.name, saved.file ?? undefined, { fileModified: saved.fileModified, unsaved: saved.unsaved }),
    );
    if (r) {
      this.newBuildFolder = null;
      this.view = "overview";
      // Clears the closed mark now, so quitting within the autosave delay still reopens it next time.
      void this.autosave();
    }
    return r;
  }

  /** Put a blank build in its place. Unsaved work stays in the snapshot, marked closed, for the Builds tab to restore. */
  async close() {
    const info = this.info;
    if (!info) return undefined;
    clearTimeout(this.autosaveTimer);
    const key = autosaveKey();
    const r = await this.run(async () => {
      const { xml, fileModified, unsaved } = await engine.saveBuildXml();
      if (unsaved) {
        const snapshot: StoredSnapshot = { xml, name: info.name, file: info.file ?? null, fileModified, unsaved, closed: true, at: Date.now() };
        localStorage.setItem(key, JSON.stringify(snapshot));
      } else localStorage.removeItem(key);
      return engine.newBuild();
    });
    if (!r) return undefined;
    this.lastAutosave = null;
    this.newBuildFolder = null;
    this.markBlank(true);
    return r;
  }

  /** The build summary only, for the popped-out assistant: no views, no autosave. */
  async mirror() {
    const [info, sidebar] = await Promise.all([engine.getBuild(), engine.getSidebar()]);
    this.info = info;
    this.sidebar = sidebar;
  }

  private syncSeq = 0;

  /** Re-pull everything derived from the engine's current build. */
  async sync() {
    const seq = ++this.syncSeq;
    if (IS_MAIN_WINDOW) this.scheduleAutosave();
    const [info, sidebar, tree, skills, specs] = await Promise.all([
      engine.getBuild(),
      engine.getSidebar(),
      engine.getTreeState(),
      engine.getSkills(),
      engine.listSpecs(),
    ]);
    if (seq !== this.syncSeq) return;
    this.info = info;
    this.sidebar = sidebar;
    this.tree = tree;
    this.skills = skills;
    this.specs = specs.specs;
    this.rev = info.rev;
    treeHistory.observe(info, tree, sidebar, specs.specs);
    if (IS_MAIN_WINDOW) this.schedulePresync();
    if (this.classes.length === 0 || this.classesTree !== tree.treeVersion) {
      const list = await engine.listClasses();
      if (seq !== this.syncSeq) return;
      this.classes = list.classes;
      this.secondaryAscendancies = list.secondaryAscendancies ?? [];
      this.classesTree = tree.treeVersion;
    }
    if (!this.meta) {
      const v = await engine.version();
      if (seq !== this.syncSeq) return;
      this.meta = { pobVersion: v.pobVersion, treeVersions: v.treeVersions, latestTreeVersion: v.latestTreeVersion, previewTreeVersions: v.previewTreeVersions ?? [] };
    }
  }

  clearError() {
    this.error = null;
  }

  notice = $state<string | null>(null);
  private noticeTimer: ReturnType<typeof setTimeout> | undefined;

  say(msg: string) {
    this.notice = msg;
    clearTimeout(this.noticeTimer);
    this.noticeTimer = setTimeout(() => (this.notice = null), 4_000);
  }

  private savedHooks: ((path: string) => unknown)[] = [];
  /** Where Save As opens for a build started from a folder in the Builds tab, until its first save. */
  private newBuildFolder: string | null = null;

  /** Runs after every successful save of the build file. */
  onSaved(fn: (path: string) => unknown) {
    this.savedHooks.push(fn);
  }

  private async saved(result: SavedBuildFile, quiet = false) {
    await this.autosave(result);
    const { path } = result;
    this.newBuildFolder = null;
    if (!quiet) this.say(m.build_saved({ path }));
    for (const fn of this.savedHooks) void fn(path);
  }

  async save() {
    if (!this.info) return undefined;
    if (!this.info.file) return this.saveAs();
    const r = await this.run(() => engine.saveBuildFile(), { user: false });
    if (r) await this.saved(r);
    return r;
  }

  /** The last auto-save problem shown, so a repeat stays quiet until a save works. */
  private autoSaveProblem: string | null = null;

  /** Save to the build's file on the auto-save timer. A build without a file waits for its first Save. */
  async autoSaveFile() {
    const info = this.info;
    if (!info?.file || !info.unsaved || this.busy > 0) return;
    let problem: string | null = null;
    try {
      const r = await engine.autoSaveBuildFile(info.generation);
      if ("skipped" in r) {
        if (r.skipped === "changed") problem = m.build_autosave_changed({ build: `"${info.name}"` });
      } else {
        await this.run(async () => {}, { user: false });
        await this.saved(r, true);
      }
    } catch (e) {
      problem = m.build_autosave_failed({ error: String(e) });
    }
    const key = problem && `${info.file} ${problem}`;
    if (key && key !== this.autoSaveProblem) this.error = problem;
    this.autoSaveProblem = key;
  }

  async saveAs() {
    if (!this.info) return undefined;
    let picked: string | null;
    try {
      const root = this.info.file ? "" : (await appPaths()).builds_dir;
      const dir = root && this.newBuildFolder ? `${root}/${this.newBuildFolder}` : root;
      picked = await saveDialog({
        defaultPath: this.info.file ?? `${dir}/${this.info.name}.xml`,
        filters: [{ name: "Path of Building", extensions: ["xml"] }],
      });
    } catch (e) {
      this.error = m.build_save_dialog_failed({ error: String(e) });
      return undefined;
    }
    if (!picked) return undefined;
    const path = /\.xml$/i.test(picked) ? picked : `${picked}.xml`;
    const r = await this.run(() => engine.saveBuildFile(path), { user: false });
    if (r) await this.saved(r);
    return r;
  }

  /** Forget the engine's state: the engine is being replaced (game switch). */
  reset() {
    this.syncSeq++;
    clearTimeout(this.autosaveTimer);
    clearTimeout(this.presyncTimer);
    clearTimeout(this.trimTimer);
    this.info = null;
    this.rev = 0;
    this.sidebar = null;
    this.tree = null;
    treeHistory.reset();
    this.skills = null;
    this.specs = [];
    this.classes = [];
    this.classesTree = null;
    this.secondaryAscendancies = [];
    this.meta = null;
    this.error = null;
    this.lastAutosave = null;
  }

  private optimiserRuns = new Set<{ stop: () => void; done: Promise<void> }>();

  /** Registers a run on the open build, for `confirmLoss` to ask about and `stop`. Call the returned function once the run has let go of the build. */
  trackOptimiser(stop: () => void): () => void {
    let finish = () => {};
    const run = { stop, done: new Promise<void>((resolve) => (finish = resolve)) };
    this.optimiserRuns.add(run);
    return () => {
      this.optimiserRuns.delete(run);
      finish();
    };
  }

  /**
   * Ask before something replaces the open build or imports into it. `unsaved` is the question about unsaved changes,
   * or null when there are none; a running optimiser is asked about in the same dialog, and stopped on a yes.
   */
  async confirmLoss(unsaved: ConfirmRequest | null): Promise<boolean> {
    if (this.optimiserRuns.size === 0) return !unsaved || confirm.ask(unsaved);
    const ok = await confirm.ask({
      title: m.opt_stop_title(),
      message: unsaved ? `${unsaved.message} ${m.opt_stop_message()}` : m.opt_stop_message(),
      ok: m.opt_stop_ok(),
      cancel: m.opt_stop_cancel(),
    });
    if (!ok) return false;
    const runs = [...this.optimiserRuns];
    for (const run of runs) run.stop();
    await Promise.all(runs.map((run) => run.done));
    return true;
  }

  async confirmReplace(): Promise<boolean> {
    const info = this.info;
    const ok = await this.confirmLoss(
      info?.unsaved && !this.blank
        ? {
            title: m.build_replace_title(),
            message: m.build_replace_message({ build: `"${info.name}"` }),
            ok: m.build_replace_ok(),
            cancel: m.build_replace_cancel(),
          }
        : null,
    );
    return ok && this.info?.generation === info?.generation;
  }

  /** A build from the other game switches to it first, and switching asks about unsaved changes itself; false if the user declined. */
  private async ensureGameFor(sniff: () => Promise<"poe1" | "poe2" | null>, ask: boolean): Promise<boolean> {
    const g = await sniff().catch(() => null);
    if (g && g !== game.current) return game.choose(g);
    return !ask || this.confirmReplace();
  }

  async newBuild(name?: string, folder?: string, switchView = true) {
    if (!(await this.confirmReplace())) return undefined;
    return this.run(() => engine.newBuild(name)).then((r) => {
      if (r) {
        if (switchView) this.view = "tree";
        this.newBuildFolder = folder ?? null;
      }
      return r;
    });
  }

  async loadCode(code: string, name?: string, ask = true) {
    if (!(await this.ensureGameFor(() => engine.codeGame(code.trim()).then((r) => r.game), ask))) return undefined;
    this.newBuildFolder = null;
    return this.run(() => engine.loadBuildCode(code.trim(), name)).then((r) => {
      if (r) this.view = "overview";
      return r;
    });
  }

  async loadXml(xml: string, name?: string, ask = true) {
    if (!(await this.ensureGameFor(() => buildXmlGame(xml), ask))) return undefined;
    this.newBuildFolder = null;
    return this.run(() => engine.loadBuildXml(xml, name)).then((r) => {
      if (r) this.view = "overview";
      return r;
    });
  }

  async loadFile(path: string, ask = true) {
    if (!(await this.ensureGameFor(() => buildFileGame(path), ask))) return undefined;
    this.newBuildFolder = null;
    return this.run(() => engine.loadBuildFile(path)).then((r) => {
      if (r) this.view = "overview";
      return r;
    });
  }

  setLevel(level: number) {
    return this.run(() => engine.setLevel(level));
  }

  setLevelAuto(auto: boolean) {
    return this.run(() => engine.setLevelAuto(auto));
  }

  rename(name: string) {
    return this.run(() => engine.setBuildName(name));
  }

  /** Point the open build at its file's new path after a move on disk; unsaved changes stay. */
  setFile(path: string) {
    return this.run(() => engine.setBuildFile(path));
  }

  selectClass(classId?: number, ascendClassId?: number, secondaryAscendClassId?: number, connectPath?: boolean) {
    return this.run(() => engine.selectClass(classId, ascendClassId, secondaryAscendClassId, connectPath));
  }

  /** Pick an ascendancy and show its ring, so the points can be spent right away. */
  async chooseAscendancy(ascendClassId: number) {
    await this.selectClass(undefined, ascendClassId);
    if (ascendClassId > 0) {
      this.view = "tree";
      this.ascendancyFocus = true;
    }
  }

  setWeaponSet(set: WeaponSet) {
    return this.run(() => engine.setWeaponSet(set));
  }

  setMainSkill(index: number) {
    return this.run(() => engine.setMainSkill(index));
  }

  allocNode(id: number) {
    return this.run(() => engine.allocNode(id));
  }

  deallocNode(id: number) {
    return this.run(() => engine.deallocNode(id));
  }

  toggleNode(id: number) {
    const allocated = this.tree?.allocatedNodes.includes(id) ?? false;
    return allocated ? this.deallocNode(id) : this.allocNode(id);
  }

  /** PoB's click semantics; the result may ask the UI for a follow-up. */
  clickNode(id: number, opts?: { attribute?: number; confirm?: "reset" | "connect"; weaponSet?: WeaponSetMode; option?: number }): Promise<TreeClickResult | undefined> {
    return this.run(() => engine.treeClick(id, opts));
  }

  switchAttribute(id: number, attribute: number) {
    return this.run(() => engine.switchAttribute(id, attribute));
  }

  /** PoE1: allocate a mastery with an effect, or change an allocated one's effect. */
  selectMastery(id: number, effect: number) {
    return this.run(() => engine.selectMastery(id, effect));
  }

  selectNodeOption(id: number, option: number) {
    return this.run(() => engine.selectNodeOption(id, option));
  }

  selectSpec(index: number) {
    return this.run(() => engine.selectSpec(index));
  }
  createSpec(title?: string) {
    return this.run(() => engine.createSpec(title));
  }
  copySpec(index?: number, title?: string) {
    return this.run(() => engine.copySpec(index, title));
  }
  renameSpec(index: number, title: string) {
    return this.run(() => engine.renameSpec(index, title));
  }
  deleteSpec(index: number) {
    return this.run(() => engine.deleteSpec(index));
  }
  importTreeUrl(url: string) {
    return this.run(() => engine.importTreeUrl(url));
  }
  convertTree(all = false, version?: string, replace = false) {
    return this.run(() => engine.convertTree({ all, version, replace }));
  }

  classesOf(version: string) {
    return engine.listClasses(version).then((r) => r.classes);
  }

  undo() {
    return this.run(() => engine.treeUndo());
  }

  redo() {
    return this.run(() => engine.treeRedo());
  }
}

export const build = new BuildStore();
