<script lang="ts">
  import SearchSelect from "$lib/components/SearchSelect.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { creditFor } from "$lib/build-source";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { keepScroll } from "$lib/view-memory";
  import { onMount, untrack } from "svelte";
  import { overAssistant } from "$lib/ai/attachments";
  import { getCurrentWebview } from "@tauri-apps/api/webview";
  import { readText, writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { open, save } from "@tauri-apps/plugin-dialog";
  import {
    engine,
    listBuilds,
    indexBuilds,
    setBuildsDir,
    listBuildFolders,
    renameBuild,
    duplicateBuild,
    moveBuild,
    deleteBuild,
    createBuildFolder,
    deleteBuildFolder,
    renameBuildFolder,
    buildLinkSite,
    fetchBuildCode,
    isMobalyticsLink,
    resolveMobalytics,
    isMaxrollGuideLink,
    resolveMaxroll,
    gggCharacter,
    saveGameBuildFiles,
    listGameBuilds,
    setGameBuildMeta,
    shareBuildCode,
    readTextFile,
    writeTextFile,
    SHARE_SITES,
    shareSitesFor,
    type ShareSite,
    type AppPaths,
    type PlannerMode,
    type PlannerRow,
    type PlannerVariants,
    type GameBuildImportResult,
    type BuildEntry,
    type BuildDetail,
    type GameBuildList,
    type MobalyticsBuild,
    type MobalyticsVariant,
    type MaxrollGuide,
    type MaxrollPlanner,
    type MaxrollPobLink,
  } from "$lib/engine.svelte";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { build, autosaveKey, readSnapshot } from "$lib/state/build.svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { app } from "$lib/state/app.svelte";
  import { checkImport, type ImportCheck } from "$lib/import-check";
  import { planner, findSet, AUTHOR_KEY, type PlannerLink } from "$lib/state/planner.svelte";
  import { game } from "$lib/state/game.svelte";
  import { ggg, CHARS_FRESH_MS, type CharRow } from "$lib/state/ggg.svelte";
  import { characterSync } from "$lib/state/character-sync.svelte";
  import { confirm } from "$lib/state/confirm.svelte";
  import AccountMenu from "$lib/components/AccountMenu.svelte";
  import ContextMenu from "$lib/components/ContextMenu.svelte";
  import Spinner from "$lib/components/Spinner.svelte";
  import type { MenuItem } from "$lib/components/MoreMenu.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import CommunityBuilds from "$lib/views/CommunityBuilds.svelte";
  import GameSwitch from "$lib/components/GameSwitch.svelte";
  import ClassIcon from "$lib/components/ClassIcon.svelte";
  import SearchClear from "$lib/components/SearchClear.svelte";
  import { modKey, shortcutKey } from "$lib/keys";
  import { stripPobText } from "$lib/pobtext";
  import { setName } from "$lib/set-names";
  import { classColours } from "$lib/class-colours";
  import { HEADLINE_DPS, headlineDps } from "$lib/dps";
  import { m } from "$lib/paraglide/messages";
  import { formatDate, formatDateTime, formatNumber } from "$lib/i18n/format";

  let { paths }: { paths: AppPaths | null } = $props();

  type GameBuild = GameBuildList["builds"][number];
  type Who = { cls: string | null; asc: string | null };
  type StatCell = { label: string; value: string | null; color: string | null };

  let code = $state("");
  let builds = $state<BuildEntry[]>([]);
  let details = $state.raw<Record<string, BuildDetail>>({});
  let folders = $state<string[]>([]);
  let filter = $state("");
  let filterEl = $state<HTMLInputElement>();
  let communitySearchEl = $state<HTMLInputElement>();
  function onFindKey(e: KeyboardEvent) {
    if (!modKey(e) || e.shiftKey || e.altKey || shortcutKey(e).toLowerCase() !== "f" || document.querySelector('[aria-modal="true"]')) return;
    e.preventDefault();
    const el = pageView === "community" ? communitySearchEl : filterEl;
    el?.focus();
    el?.select();
  }

  const VIEW_KEY = "pob-redux:builds-view";
  let pageView = $state<"mine" | "community">("mine");
  try {
    if (localStorage.getItem(VIEW_KEY) === "community") pageView = "community";
  } catch {}
  function pickView(v: "mine" | "community") {
    pageView = v;
    try {
      localStorage.setItem(VIEW_KEY, v);
    } catch {}
  }

  const RAIL_KEY = "pob-redux:builds-rail";
  const RAIL_WIDTH = 230;
  const MIN_RAIL = 200;
  const MAIN_MIN_AND_SIDE_MAX = 290 + 380;
  let railWidth = $state(RAIL_WIDTH);
  let pageWidth = $state(0);
  let railDrag = $state(false);
  try {
    const saved = Number(localStorage.getItem(RAIL_KEY));
    if (saved > 0) railWidth = saved;
  } catch {}
  const railMax = $derived(Math.max(MIN_RAIL, pageWidth - MAIN_MIN_AND_SIDE_MAX));
  const railShown = $derived(pageWidth ? Math.min(railWidth, railMax) : railWidth);

  function setRail(px: number) {
    railWidth = Math.round(Math.max(MIN_RAIL, Math.min(px, railMax)));
  }
  function saveRail() {
    try {
      localStorage.setItem(RAIL_KEY, String(railWidth));
    } catch {}
  }
  function dragRail(e: PointerEvent) {
    const grip = e.currentTarget as HTMLElement;
    const left = grip.parentElement?.getBoundingClientRect().left ?? 0;
    grip.setPointerCapture(e.pointerId);
    railDrag = true;
    const move = (ev: PointerEvent) => setRail(ev.clientX - left);
    const end = () => {
      railDrag = false;
      saveRail();
      grip.removeEventListener("pointermove", move);
      grip.removeEventListener("pointerup", end);
      grip.removeEventListener("pointercancel", end);
    };
    grip.addEventListener("pointermove", move);
    grip.addEventListener("pointerup", end);
    grip.addEventListener("pointercancel", end);
  }
  function nudgeRail(e: KeyboardEvent) {
    const dir = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
    if (!dir) return;
    e.preventDefault();
    setRail(railShown + dir * (e.shiftKey ? 40 : 12));
    saveRail();
  }
  function resetRail() {
    railWidth = RAIL_WIDTH;
    saveRail();
  }
  type SortKey = "name" | "skill" | "level" | "folder" | "opened" | "modified";
  type SortRow = Record<SortKey, string | number | null> & { name: string; modified: number };
  const SORT_KEY = "pob-redux:builds-sort";
  const SORT_DESC: Record<SortKey, boolean> = { name: false, skill: false, level: true, folder: false, opened: true, modified: true };
  let sort = $state<{ key: SortKey; desc: boolean }>({ key: "modified", desc: true });
  try {
    const saved = JSON.parse(localStorage.getItem(SORT_KEY) ?? "null");
    if (saved && saved.key in SORT_DESC) sort = { key: saved.key, desc: !!saved.desc };
  } catch {}
  function sortBy(key: SortKey) {
    sort = { key, desc: sort.key === key ? !sort.desc : SORT_DESC[key] };
    try {
      localStorage.setItem(SORT_KEY, JSON.stringify(sort));
    } catch {}
  }
  function ordered<T>(rows: T[], of: (row: T) => SortRow): T[] {
    const { key, desc } = sort;
    return rows
      .map((row) => ({ row, v: of(row) }))
      .sort((x, y) => {
        const a = x.v[key];
        const b = y.v[key];
        if (a === null || b === null) {
          if (a !== b) return a === null ? 1 : -1;
        } else {
          const c = typeof a === "string" ? a.localeCompare(String(b), undefined, { sensitivity: "base" }) : a - Number(b);
          if (c) return desc ? -c : c;
        }
        return x.v.name.localeCompare(y.v.name) || y.v.modified - x.v.modified;
      })
      .map((x) => x.row);
  }
  let flash = $state<string | null>(null);
  let fetching = $state(false);

  // The name written as `author` into exported .build files; remembered across builds.
  let author = $state("");
  try {
    author = localStorage.getItem(AUTHOR_KEY) ?? "";
  } catch {}
  function commitAuthor() {
    author = author.trim();
    try {
      localStorage.setItem(AUTHOR_KEY, author);
    } catch {}
  }

  // Share link (pobb.in and friends), as PoB's own Share button.
  const SITE_KEY = "pob-redux:share-site";
  let shareSite = $state<ShareSite>("pobb.in");
  try {
    const saved = localStorage.getItem(SITE_KEY);
    if (saved && (SHARE_SITES as readonly string[]).includes(saved)) shareSite = saved as ShareSite;
  } catch {}
  const shareSites = $derived(shareSitesFor(game.current));
  $effect(() => {
    if (!shareSites.includes(shareSite)) shareSite = "pobb.in";
  });
  let sharing = $state(false);
  let shareUrl = $state<{ path: string | null; url: string } | null>(null);

  // Editing the author of a group of game builds (one input per header),
  // and the name or author of one file (in the details panel).
  let editAuthor = $state<string | null>(null);
  let authorDraft = $state("");
  let gbEdit = $state<{ path: string; field: "name" | "author" } | null>(null);
  let gbDraft = $state("");

  // The open build's name, edited in place; Enter or blur commits.
  let nameDraft = $state<string | null>(null);
  function commitBuildName() {
    const name = nameDraft?.trim() ?? "";
    nameDraft = null;
    if (name && name !== build.info?.name) build.rename(name).then(() => refresh());
  }

  let panelAct = $state<"rename" | "move" | "move-new" | "delete" | null>(null);
  let renameDraft = $state("");
  let folderDraft = $state("");

  // recent builds (paths, most recent first)
  const RECENT_KEY = "pob-redux:recent";
  const OPENED_KEY = "pob-redux:opened";
  const OPENED_MAX = 500;
  let recent = $state<string[]>([]);
  let openedAt = $state.raw<Record<string, number>>({});
  try {
    recent = JSON.parse(localStorage.getItem(RECENT_KEY) ?? "[]");
  } catch {
    recent = [];
  }
  try {
    const saved = JSON.parse(localStorage.getItem(OPENED_KEY) ?? "{}");
    if (saved && typeof saved === "object" && !Array.isArray(saved)) openedAt = saved;
  } catch {}
  function saveRecent() {
    try {
      localStorage.setItem(RECENT_KEY, JSON.stringify(recent));
      localStorage.setItem(OPENED_KEY, JSON.stringify(openedAt));
    } catch {}
  }
  function noteRecent(path: string) {
    recent = [path, ...recent.filter((p) => p !== path)].slice(0, 8);
    const newest = Object.entries({ ...openedAt, [path]: Date.now() }).sort((a, b) => b[1] - a[1]);
    openedAt = Object.fromEntries(newest.slice(0, OPENED_MAX));
    saveRecent();
  }
  function repathRecent(moved: Map<string, string>) {
    recent = recent.map((p) => moved.get(p) ?? p);
    openedAt = Object.fromEntries(Object.entries(openedAt).map(([p, t]) => [moved.get(p) ?? p, t]));
    saveRecent();
  }
  function forgetRecent(path: string) {
    recent = recent.filter((p) => p !== path);
    openedAt = Object.fromEntries(Object.entries(openedAt).filter(([p]) => p !== path));
    saveRecent();
  }

  let autosave = $derived.by(() => {
    void build.info?.generation;
    return readSnapshot();
  });

  const ascendByKey = $derived.by(() => {
    const map = new Map<string, { cls: string; asc: string }>();
    for (const c of build.classes) {
      for (const a of c.ascendancies) {
        const v = { cls: c.name, asc: a.name };
        map.set(a.name, v);
        if (a.internalId) map.set(a.internalId, v);
      }
    }
    return map;
  });
  function whoOf(cls: string | null | undefined, asc: string | null | undefined): Who {
    const hit = ascendByKey.get(asc ?? "");
    return { cls: hit?.cls ?? cls ?? null, asc: hit?.asc ?? (asc && asc !== "None" ? asc : null) };
  }

  // The open build's version keeps its tree in loadTree's one-entry cache.
  const artVersion = $derived(build.tree?.treeVersion ?? build.meta?.latestTreeVersion ?? null);

  const welcome = $derived(app.welcome && build.info?.generation === app.welcome.generation ? app.welcome : null);

  const classColour = $derived(classColours(build.classes));
  const buildColour = (cls: string | null | undefined, asc: string | null | undefined) =>
    classColour.get(asc ?? "") ?? classColour.get(cls ?? "");

  const SOURCE_KEY = "pob-redux:builds-source";
  let source = $state("all");
  try {
    source = localStorage.getItem(SOURCE_KEY) ?? "all";
  } catch {}
  function pickSource(next: string) {
    source = next;
    try {
      localStorage.setItem(SOURCE_KEY, next);
    } catch {}
    if (next.startsWith("char:")) void findCharacters(CHARS_FRESH_MS);
  }
  const activeSource = $derived.by(() => {
    if (source === "planner") return game.isPoe2 ? source : "all";
    if (source.startsWith("char:")) {
      if (!ggg.account) return "all";
      if (!shownList) return source;
      if (charLeagues.includes(source.slice(5))) return source;
      return charLeagues.length ? `char:${charLeagues[0]}` : "all";
    }
    if (source.startsWith("dir:")) {
      const f = source.slice(4);
      return f === "" || folders.includes(f) ? source : "all";
    }
    return source === "recent" ? source : "all";
  });

  let classFilter = $state("");
  let ascFilter = $state("");
  let skillFilter = $state("");
  const skillOf = (b: BuildEntry) => details[b.path]?.main_skill ?? null;
  const present = $derived.by(() => {
    const cls = new Set<string>();
    const asc = new Set<string>();
    const skill = new Set<string>();
    const add = (w: Who) => {
      if (w.cls) cls.add(w.cls);
      if (w.asc) asc.add(w.asc);
    };
    for (const b of builds) {
      add(whoOf(b.class_name, b.ascend_class_name));
      const main = skillOf(b);
      if (main) skill.add(main);
    }
    for (const gb of gameBuilds?.builds ?? []) add(whoOf(null, gb.ascendancy));
    for (const c of shownList?.rows ?? []) add(charWho(c));
    return { cls, asc, skill };
  });
  const classOptions = $derived(build.classes.map((c) => c.name).filter((n) => present.cls.has(n) || n === classFilter));
  const ascOptions = $derived(
    (classFilter ? build.classes.filter((c) => c.name === classFilter) : build.classes)
      .flatMap((c) => c.ascendancies.map((a) => a.name))
      .filter((n) => present.asc.has(n) || n === ascFilter),
  );
  const skillOptions = $derived(
    [...new Set([...present.skill, ...(skillFilter ? [skillFilter] : [])])].sort((a, b) => gameLocale.gem(a).localeCompare(gameLocale.gem(b))),
  );
  function pickClass(name: string) {
    classFilter = name;
    if (ascFilter && ascendByKey.get(ascFilter)?.cls !== name) ascFilter = "";
  }
  function pickAscendancy(name: string) {
    ascFilter = name;
    if (name) classFilter = ascendByKey.get(name)?.cls ?? classFilter;
  }
  const classOk = (w: Who) => (!classFilter || w.cls === classFilter) && (!ascFilter || w.asc === ascFilter);
  const tokens = $derived(filter.toLowerCase().split(/\s+/).filter(Boolean));
  const filtering = $derived(!!(tokens.length || classFilter || ascFilter || skillFilter));
  function clearDropdowns() {
    classFilter = "";
    ascFilter = "";
    skillFilter = "";
  }
  function clearFilters() {
    filter = "";
    clearDropdowns();
  }
  const whoText = (w: Who) => [w.cls, w.asc, w.cls && gameLocale.className(w.cls), w.asc && gameLocale.className(w.asc)].filter(Boolean).join(" ");
  const textHas = (text: string, level: number | null) => tokens.every((t) => text.includes(t) || (level !== null && String(level) === t));

  type Hay = { shown: string; level: number | null; skills: string[]; uniques: string[]; notables: string[] };
  const hays = $derived.by(() => {
    const lower = (list: string[] | undefined) => (list ?? []).map((n) => n.toLowerCase());
    const map = new Map<string, Hay>();
    for (const b of builds) {
      const d = details[b.path];
      const main = d?.main_skill;
      map.set(b.path, {
        shown: `${b.folder}/${b.name} ${whoText(whoOf(b.class_name, b.ascend_class_name))} ${main ? `${main} ${gameLocale.gem(main)}` : ""}`.toLowerCase(),
        level: b.level,
        skills: lower(d?.skills.flatMap((n) => [n, gameLocale.gem(n)])),
        uniques: lower(d?.uniques),
        notables: lower(d?.notables),
      });
    }
    return map;
  });
  type Hit = { kind: "skill" | "unique" | "notable"; name: string };
  const HIT_LABEL: Record<Hit["kind"], () => string> = { skill: m.builds_hit_skill, unique: m.builds_hit_unique, notable: m.builds_hit_notable };
  function deepHit(b: BuildEntry, h: Hay, t: string): Hit | null {
    const d = details[b.path];
    if (!d) return null;
    const skill = h.skills.findIndex((n) => n.includes(t));
    if (skill >= 0) return { kind: "skill", name: gameLocale.gem(d.skills[skill >> 1]) };
    const unique = h.uniques.findIndex((n) => n.includes(t));
    if (unique >= 0) return { kind: "unique", name: d.uniques[unique] };
    const notable = h.notables.findIndex((n) => n.includes(t));
    return notable >= 0 ? { kind: "notable", name: d.notables[notable] } : null;
  }
  const shownHas = (h: Hay, t: string) => h.shown.includes(t) || (h.level !== null && String(h.level) === t);
  function entryMatches(b: BuildEntry) {
    if (!classOk(whoOf(b.class_name, b.ascend_class_name)) || (skillFilter && skillOf(b) !== skillFilter)) return false;
    const h = hays.get(b.path);
    return !tokens.length || (!!h && tokens.every((t) => shownHas(h, t) || deepHit(b, h, t)));
  }
  function hitNote(b: BuildEntry): Hit | null {
    const h = hays.get(b.path);
    if (!h) return null;
    const phrase = tokens.length > 1 && !h.shown.includes(tokens.join(" ")) ? deepHit(b, h, tokens.join(" ")) : null;
    if (phrase) return phrase;
    for (const t of tokens) {
      if (!shownHas(h, t)) return deepHit(b, h, t);
    }
    return null;
  }

  const buildSortRow = (b: BuildEntry): SortRow => ({
    name: b.name,
    skill: skillOf(b) && gameLocale.gem(skillOf(b)),
    level: b.level,
    folder: b.folder,
    opened: openedAt[b.path] ?? null,
    modified: b.modified,
  });
  const visible = $derived(ordered(builds.filter(entryMatches), buildSortRow));
  const recentEntries = $derived(recent.map((p) => builds.find((b) => b.path === p)).filter((b): b is BuildEntry => !!b));
  const recentShown = $derived(recentEntries.filter(entryMatches));
  const folderList = $derived(["", ...[...folders].sort((a, b) => a.localeCompare(b))]);
  const inDirCount = (f: string) => visible.filter((b) => b.folder === f).length;
  const listed = $derived(
    activeSource === "recent" ? recentShown : activeSource.startsWith("dir:") ? visible.filter((b) => b.folder === activeSource.slice(4)) : visible,
  );
  const showFolderCol = $derived(activeSource === "all" || activeSource === "recent");
  const sortable = $derived(activeSource === "all" || activeSource.startsWith("dir:"));
  const anyOpened = $derived(builds.some((b) => openedAt[b.path]));
  const rootName = $derived(paths?.builds_dir.split(/[\\/]/).filter(Boolean).pop() || m.import_top_level_group());
  const folderLabel = (f: string) => (f === "" ? rootName : f);
  const folderName = (f: string) => (f === "" ? rootName : f.slice(f.lastIndexOf("/") + 1));
  const parentFolder = (f: string) => f.slice(0, Math.max(0, f.lastIndexOf("/")));

  const EXPANDED_KEY = "pob-redux:builds-expanded";
  let expanded = $state<Set<string>>(new Set());
  try {
    expanded = new Set(JSON.parse(localStorage.getItem(EXPANDED_KEY) ?? "[]"));
  } catch {}
  function toggleFolder(f: string, open = !expanded.has(f)) {
    const next = new Set(expanded);
    open ? next.add(f) : next.delete(f);
    expanded = next;
    try {
      localStorage.setItem(EXPANDED_KEY, JSON.stringify([...next]));
    } catch {}
  }

  type DirRow = { kind: "folder"; path: string; depth: number; count: number; open: boolean } | { kind: "build"; b: BuildEntry; depth: number };
  // A filter opens every folder with a match, so it searches the whole tree below the open folder.
  const dirRows = $derived.by(() => {
    if (!activeSource.startsWith("dir:")) return [];
    const rows: DirRow[] = [];
    const walk = (dir: string, depth: number) => {
      for (const f of folderList) {
        if (f === "" || parentFolder(f) !== dir) continue;
        const count = visible.filter((b) => inFolder(b.folder, f)).length;
        if (filtering && count === 0) continue;
        const open = filtering || expanded.has(f);
        rows.push({ kind: "folder", path: f, depth, count, open });
        if (open) walk(f, depth + 1);
      }
      for (const b of visible) if (b.folder === dir) rows.push({ kind: "build", b, depth });
    };
    walk(activeSource.slice(4), 0);
    return rows;
  });
  const crumbs = $derived.by(() => {
    if (!activeSource.startsWith("dir:")) return [];
    const parts = activeSource.slice(4).split("/").filter(Boolean);
    return ["", ...parts.map((_, i) => parts.slice(0, i + 1).join("/"))];
  });

  // GGG Build Planner (*.build) files
  let gameBuilds = $state<GameBuildList | null>(null);
  let plannerDir = $state("");
  let gbCollapsed = $state<Set<string>>(new Set());
  try {
    plannerDir = localStorage.getItem("pob-redux:planner-dir") ?? "";
    gbCollapsed = new Set(JSON.parse(localStorage.getItem("pob-redux:gb-collapsed") ?? "[]"));
  } catch {}

  const plannerShown = $derived(
    (gameBuilds?.builds ?? []).filter((gb) => {
      const w = whoOf(null, gb.ascendancy);
      return classOk(w) && textHas(`${gb.name} ${gb.author ?? ""} ${whoText(w)}`.toLowerCase(), null);
    }),
  );
  const gameBuildGroups = $derived.by(() => {
    const groups = new Map<string, GameBuild[]>();
    for (const b of plannerShown) {
      const author = b.author ?? m.import_unknown_author();
      if (!groups.has(author)) groups.set(author, []);
      groups.get(author)!.push(b);
    }
    return [...groups.entries()].sort(([a], [b]) => a.localeCompare(b, undefined, { sensitivity: "base" }));
  });

  const charSource = $derived(activeSource.startsWith("char:") ? activeSource.slice(5) : null);
  const sourceTitle = $derived(
    activeSource === "all"
      ? m.builds_all()
      : activeSource === "recent"
        ? m.import_recent_title()
        : activeSource === "planner"
          ? m.import_planner()
          : charSource !== null
            ? charSource
            : folderLabel(activeSource.slice(4)),
  );
  type Item = { kind: "pob"; path: string; b: BuildEntry } | { kind: "planner"; path: string; gb: GameBuild };
  const allItems = $derived.by(() => {
    const items: Item[] = [
      ...visible.map((b) => ({ kind: "pob" as const, path: b.path, b })),
      ...(skillFilter ? [] : plannerShown).map((gb) => ({ kind: "planner" as const, path: gb.path, gb })),
    ];
    return ordered(items, (i) =>
      i.kind === "pob" ? buildSortRow(i.b) : { name: i.gb.name, skill: null, level: null, folder: null, opened: null, modified: i.gb.modified },
    );
  });
  const sourceCount = $derived.by(() =>
    activeSource === "planner" ? plannerShown.length : activeSource === "all" ? allItems.length : charSource !== null ? leagueCharacters.length : listed.length,
  );

  function toggleAuthor(author: string) {
    const s = new Set(gbCollapsed);
    s.has(author) ? s.delete(author) : s.add(author);
    gbCollapsed = s;
    try {
      localStorage.setItem("pob-redux:gb-collapsed", JSON.stringify([...s]));
    } catch {}
  }

  // The details panel follows the open build until a row is picked; loading another build hands it back.
  let selected = $state<string | null>(null);
  let seenGeneration = build.info?.generation;
  $effect(() => {
    const g = build.info?.generation;
    if (g !== seenGeneration) {
      seenGeneration = g;
      selected = null;
      panelAct = null;
    }
  });
  function select(path: string | null) {
    if (selected !== path) {
      panelAct = null;
      gbEdit = null;
    }
    selected = path;
  }
  const selPath = $derived(selected ?? build.info?.file ?? null);
  const selEntry = $derived(selPath ? (builds.find((b) => b.path === selPath) ?? null) : null);
  const selPlanner = $derived(selected ? (gameBuilds?.builds.find((g) => g.path === selected) ?? null) : null);
  const selCharacter = $derived.by(() => (selected?.startsWith("char:") ? (shownList?.rows.find((c) => `char:${c.key}` === selected) ?? null) : null));
  const panel = $derived(
    selCharacter ? "character" : selPlanner ? "planner" : selEntry && selEntry.path !== build.info?.file ? "file" : build.loaded && build.info && !build.blank ? "open" : "empty",
  );

  function startAct(b: BuildEntry, act: NonNullable<typeof panelAct>) {
    select(b.path);
    panelAct = act;
    if (act === "rename") renameDraft = b.name;
    if (act === "move-new") folderDraft = "";
  }
  function startGbEdit(gb: GameBuild, field: "name" | "author") {
    select(gb.path);
    gbDraft = field === "name" ? gb.name : (gb.author ?? "");
    gbEdit = { path: gb.path, field };
  }

  function statCells(life: string | null, es: string | null, ehp: string | null, dps: string | null): StatCell[] {
    return [
      { label: m.builds_stat_life(), value: life, color: "var(--c-life)" },
      { label: m.builds_stat_es(), value: es, color: "var(--c-es)" },
      { label: m.builds_stat_ehp(), value: ehp, color: null },
      { label: m.builds_stat_dps(), value: dps, color: null },
    ];
  }
  function fileStats(b: BuildEntry) {
    const f = (v?: number) => (v === undefined ? null : formatNumber(Math.round(v)));
    return statCells(f(b.life), f(b.energy_shield), f(b.ehp), f(b.dps));
  }
  const hasStats = (b: BuildEntry) => [b.life, b.energy_shield, b.ehp, b.dps].some((v) => v !== undefined);
  let openRaw = $state<Record<string, number> | null>(null);
  $effect(() => {
    if (!build.loaded) return;
    void `${build.info?.generation}:${build.rev}`;
    let live = true;
    engine
      .getStats([...HEADLINE_DPS, "Life", "EnergyShield", "TotalEHP"])
      .then((r) => live && (openRaw = Object.fromEntries(Object.entries(r.stats).filter(([, v]) => typeof v === "number")) as Record<string, number>))
      .catch(() => {});
    return () => {
      live = false;
    };
  });
  const openStats = $derived.by(() => {
    if (!openRaw) return null;
    const raw = openRaw;
    const f = (v?: number) => formatNumber(Math.round(v ?? 0));
    return statCells(f(raw.Life), f(raw.EnergyShield), f(raw.TotalEHP), f(headlineDps((k) => raw[k])));
  });

  let newFolder = $state<string | null>(null);
  let confirmFolder = $state<string | null>(null);

  /** Builds in a folder ignoring the filter, which is what emptiness means here. */
  function folderCount(folder: string) {
    return builds.filter((b) => b.folder === folder).length;
  }

  async function commitNewFolder() {
    const name = (newFolder ?? "").trim();
    if (!name) {
      newFolder = null;
      return;
    }
    newFolder = null;
    try {
      await createBuildFolder(name);
      say(m.import_folder_created({ name }));
      await refresh();
    } catch (e) {
      build.error = String(e);
    }
  }

  let renamingFolder = $state<string | null>(null);
  let folderRenameDraft = $state("");

  const inFolder = (rel: string, folder: string) => rel === folder || rel.startsWith(`${folder}/`);

  async function commitRenameFolder(folder: string) {
    const name = folderRenameDraft.trim();
    renamingFolder = null;
    if (!name || name === folder.split("/").pop()) return;
    const before = builds.filter((b) => inFolder(b.folder, folder));
    try {
      const next = await renameBuildFolder(folder, name);
      await refresh();
      const moved = new Map<string, string>();
      for (const b of before) {
        const now = builds.find((x) => x.folder === next + b.folder.slice(folder.length) && x.name === b.name);
        if (now) moved.set(b.path, now.path);
      }
      repathRecent(moved);
      if (source.startsWith("dir:") && inFolder(source.slice(4), folder)) pickSource(`dir:${next}${source.slice(4 + folder.length)}`);
      if (selected && moved.has(selected)) selected = moved.get(selected)!;
      const open = build.info?.file;
      if (open && moved.has(open)) await build.setFile(moved.get(open)!);
      say(m.import_folder_renamed({ name: next }));
    } catch (e) {
      build.error = String(e);
    }
  }

  let renameWhere = $state<"nav" | "list">("nav");
  function beginRenameFolder(f: string, where: "nav" | "list") {
    renamingFolder = f;
    renameWhere = where;
    folderRenameDraft = f.split("/").pop() ?? f;
  }

  const folderFull = (f: string) => folderCount(f) > 0 || folders.some((x) => parentFolder(x) === f);

  function folderPath(f: string) {
    const root = paths?.builds_dir ?? "";
    const sep = root.includes("\\") ? "\\" : "/";
    return f ? `${root}${sep}${f.replaceAll("/", sep)}` : root;
  }

  async function askDeleteFolder(f: string) {
    const ok = await confirm.ask({
      title: m.builds_folder_delete_title(),
      message: m.builds_folder_delete_message({ folder: folderName(f) }),
      ok: m.common_delete(),
      cancel: m.common_cancel(),
    });
    if (ok) await commitDeleteFolder(f);
  }

  type CtxTarget = { kind: "folder"; path: string; where: "nav" | "list" } | { kind: "build"; b: BuildEntry } | { kind: "planner"; gb: GameBuild };
  let ctx = $state<({ x: number; y: number } & CtxTarget) | null>(null);
  const ctxPath = (t: CtxTarget) => (t.kind === "build" ? t.b.path : t.kind === "planner" ? t.gb.path : null);

  function showCtx(x: number, y: number, target: CtxTarget) {
    const path = ctxPath(target);
    if (path) select(path);
    ctx = { x, y, ...target };
  }
  function openCtx(e: MouseEvent, target: CtxTarget) {
    e.preventDefault();
    let { clientX: x, clientY: y } = e;
    // The menu key and Shift+F10 open it with no pointer position.
    if (!x && !y) {
      const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
      x = r.left + 24;
      y = r.bottom;
    }
    showCtx(x, y, target);
  }
  // The menu closes itself on the press, so the click that follows must not open it again.
  let moreHeld = false;
  function holdMore(target: CtxTarget) {
    moreHeld = !!ctx && ctxPath(ctx) === ctxPath(target);
  }
  function openMore(e: MouseEvent, target: CtxTarget) {
    if (moreHeld) return;
    const r = (e.currentTarget as HTMLElement).getBoundingClientRect();
    showCtx(r.left, r.bottom + 2, target);
  }

  const ctxItems = $derived.by((): MenuItem[] => {
    const c = ctx;
    if (!c) return [];
    if (c.kind === "build") {
      const b = c.b;
      return [
        { label: m.builds_open(), disabled: build.busy > 0, onclick: () => void openBuild(b) },
        { label: m.import_copy_code(), onclick: () => void copyCode(b.path) },
        { label: m.import_show_folder(), onclick: () => reveal(b.path) },
        { label: m.common_rename(), separator: true, onclick: () => startAct(b, "rename") },
        { label: m.import_move_title(), onclick: () => startAct(b, "move") },
        { label: m.builds_duplicate(), onclick: () => void duplicate(b) },
        { label: m.common_delete(), danger: true, separator: true, onclick: () => startAct(b, "delete") },
      ];
    }
    if (c.kind === "planner") {
      const gb = c.gb;
      return [
        { label: m.builds_open_planner(), disabled: build.busy > 0, onclick: () => void importGameBuildFile(gb.path, gb.name) },
        { label: m.import_show_folder(), onclick: () => reveal(gb.path) },
        { label: m.common_rename(), separator: true, title: m.import_gb_rename_title(), onclick: () => startGbEdit(gb, "name") },
        { label: m.import_gb_author_title(), onclick: () => startGbEdit(gb, "author") },
      ];
    }
    const f = c.path;
    const items: MenuItem[] = [];
    if (c.where === "list") items.push({ label: m.builds_folder_open(), onclick: () => pickSource(`dir:${f}`) });
    items.push(
      { label: m.import_new_build(), disabled: build.busy > 0, onclick: () => newBuild(f || undefined) },
      { label: m.import_show_folder(), disabled: !paths, onclick: () => reveal(folderPath(f)) },
    );
    if (f) {
      items.push(
        { label: m.common_rename(), separator: true, onclick: () => beginRenameFolder(f, c.where) },
        { label: m.common_delete(), danger: true, disabled: folderFull(f), onclick: () => void askDeleteFolder(f) },
      );
    }
    return items;
  });

  async function commitDeleteFolder(folder: string) {
    confirmFolder = null;
    try {
      await deleteBuildFolder(folder);
      say(m.import_folder_deleted({ folder }));
      await refresh();
    } catch (e) {
      build.error = String(e);
    }
  }

  let indexRun = 0;
  let indexing: Promise<unknown> = Promise.resolve();
  async function refresh() {
    builds = await listBuilds().catch(() => []);
    const run = ++indexRun;
    indexing = indexBuilds()
      .then((d) => run === indexRun && (details = d))
      .catch(() => {});
    folders = await listBuildFolders().catch(() => []);
    // The game's Build Planner is a PoE2 feature.
    gameBuilds = game.isPoe2 ? await listGameBuilds(plannerDir || undefined).catch(() => null) : null;
  }
  onMount(refresh);

  function setPlannerDir(dir: string) {
    plannerDir = dir.trim();
    try {
      localStorage.setItem("pob-redux:planner-dir", plannerDir);
    } catch {}
    refresh();
  }

  async function browsePlannerDir() {
    const dir = await open({ directory: true, defaultPath: gameBuilds?.dir || undefined, title: m.import_browse_title() }).catch(() => null);
    if (typeof dir === "string") setPlannerDir(dir);
  }

  async function changeBuildsDir(dir: string | null) {
    try {
      await setBuildsDir(dir);
      await app.refreshPaths();
      await refresh();
    } catch (e) {
      say(String(e));
    }
  }

  async function browseBuildsDir() {
    const dir = await open({ directory: true, defaultPath: paths?.builds_dir, title: m.import_builds_browse_title() }).catch(() => null);
    if (typeof dir === "string") await changeBuildsDir(dir);
  }

  function reveal(path: string) {
    revealItemInDir(path).catch((e) => say(String(e)));
  }

  async function importGameBuildFile(path: string, name: string) {
    if (build.busy > 0) return;
    try {
      const json = await readTextFile(path);
      await importGameBuildJson(json, name);
    } catch (e) {
      build.error = String(e);
      say(m.import_failed({ error: String(e) }));
    }
  }

  async function importGameBuildJson(json: string, name: string) {
    return runGameImport(() => engine.importGameBuild(json, name));
  }

  async function importGameBuildsJson(files: { json: string; name: string }[], name?: string) {
    return runGameImport(() => engine.importGameBuilds(files, name));
  }

  async function runGameImport(load: () => Promise<GameBuildImportResult>) {
    if (!(await build.confirmReplace())) return;
    try {
      const r = await build.run(load);
      if (r) {
        const issues = [...r.warnings, ...r.missingPassives.map((p) => m.import_gb_unknown_passive({ name: p })), ...r.missingSkills.map((s) => m.import_gb_unknown_gem({ name: s }))];
        const gear = r.gearItems > 0 ? m.import_gb_gear({ count: r.gearItems }) : r.gearHints > 0 ? "" : m.import_gb_no_gear();
        const hints = r.gearHints > 0 ? m.import_gb_hints({ count: r.gearHints }) : "";
        const passives = r.allocated < r.requested ? m.import_gb_passives_partial({ allocated: r.allocated, requested: r.requested }) : m.import_gb_passives({ count: r.allocated });
        const summary = m.import_gb_summary({ passives, groups: r.skillGroups, gear, hints, issues: issues.length ? m.import_gb_issues({ count: issues.length }) : "" });
        build.say(r.loadouts > 1 ? m.import_gb_loadouts({ count: r.loadouts, summary }) : summary);
        build.view = "overview";
        return true;
      } else if (build.error) {
        say(m.import_failed({ error: build.error }));
      }
    } catch (e) {
      build.error = String(e);
      say(m.import_failed({ error: String(e) }));
    }
  }

  let combine = $state<{ author: string; files: GameBuild[]; picked: string[] } | null>(null);
  let combineBusy = $state(false);

  function startCombine(author: string, files: GameBuild[]) {
    const sorted = [...files].sort((a, b) => a.name.localeCompare(b.name, undefined, { numeric: true, sensitivity: "base" }));
    combine = { author, files: sorted, picked: sorted.map((f) => f.path) };
  }

  function togglePick(path: string, on: boolean) {
    if (combine) combine.picked = on ? [...combine.picked, path] : combine.picked.filter((p) => p !== path);
  }

  async function runCombine() {
    if (!combine || build.busy > 0) return;
    const picked = combine.files.filter((f) => combine!.picked.includes(f.path));
    if (!picked.length) return;
    combineBusy = true;
    try {
      const files = await Promise.all(picked.map(async (f) => ({ name: f.name, json: await readTextFile(f.path) })));
      combine = null;
      await importGameBuildsJson(files);
    } catch (e) {
      build.error = String(e);
      say(m.import_failed({ error: String(e) }));
    } finally {
      combineBusy = false;
    }
  }

  async function commitGroupAuthor(items: GameBuild[]) {
    const name = authorDraft.trim();
    editAuthor = null;
    try {
      for (const gb of items) await setGameBuildMeta(gb.path, { author: name });
      const n = m.import_files_count({ count: items.length });
      say(name ? m.import_author_set_on({ name, count: n }) : m.import_author_cleared_on({ count: n }));
    } catch (e) {
      build.error = String(e);
    }
    refresh();
  }

  async function commitGbEdit(gb: GameBuild) {
    const edit = gbEdit;
    const value = gbDraft.trim();
    gbEdit = null;
    if (!edit) return;
    if (edit.field === "name" && (!value || value === gb.name)) return;
    if (edit.field === "author" && value === (gb.author ?? "")) return;
    try {
      await setGameBuildMeta(gb.path, edit.field === "name" ? { name: value } : { author: value });
      say(edit.field === "name" ? m.import_renamed_to({ name: value }) : value ? m.import_author_set({ name: value }) : m.import_author_cleared());
    } catch (e) {
      build.error = String(e);
    }
    refresh();
  }

  let plannerOpen = $state(false);
  let plannerMode = $state<PlannerMode>("current");
  let plannerAuto = $state(true);
  let plannerNotes = $state(true);
  let plannerLevels = $state(true);
  let plannerBusy = $state(false);
  let plannerSets = $state<PlannerVariants | null>(null);
  let plannerRows = $state<PlannerRow[]>([]);
  const plannerLink = $derived(planner.linkFor(build.info?.file));
  const plannerSplit = $derived(
    !!plannerSets && (plannerSets.rows.length > 1 || plannerSets.trees.length > 1 || plannerSets.itemSets.length > 1 || plannerSets.skillSets.length > 1),
  );
  const plannerModes = $derived<[PlannerMode, string, string][]>([
    ["current", m.import_planner_mode_current(), m.import_planner_mode_current_hint()],
    ["each", m.import_planner_mode_each(), m.import_planner_mode_each_hint()],
    ["levelling", m.import_planner_mode_levelling(), m.import_planner_mode_levelling_hint()],
  ]);
  const rowKey = (rows: PlannerRow[]) => JSON.stringify(rows.map((r) => [r.name.trim(), r.tree.id, r.items.id, r.skills.id]));
  const plannerHasPath = $derived.by(() => {
    if (!plannerSets) return false;
    const used = plannerMode === "current" ? [plannerSets.open.tree] : plannerRows.map((r) => r.tree.id);
    return plannerSets.trees.some((t) => t.path && used.includes(t.id));
  });
  const plannerCustom = $derived(!!plannerSets && rowKey(plannerRows) !== rowKey(plannerSets.rows));
  const plannerChecks = $derived.by(() => {
    const sets = plannerSets;
    if (!sets) return [];
    const used = plannerMode === "current" ? [{ tree: sets.open.tree, skills: sets.open.skills }] : plannerRows.map((r) => ({ tree: r.tree.id, skills: r.skills.id }));
    const unknown = new Set<string>();
    const old = new Set<string>();
    for (const u of used) {
      const skills = sets.skillSets.find((s) => s.id === u.skills);
      skills?.unknownGems?.forEach((g) => unknown.add(g));
      const tree = sets.trees.find((s) => s.id === u.tree);
      if (tree?.version) old.add(setLabel(tree));
    }
    const out: string[] = [];
    if (unknown.size) out.push(m.import_planner_check_unknown({ names: [...unknown].join(", ") }));
    if (old.size) out.push(m.import_planner_check_old_tree({ names: [...old].join(", ") }));
    return out;
  });

  function storedRows(sets: PlannerVariants, rows: PlannerRow[]): PlannerRow[] {
    const out: PlannerRow[] = [];
    for (const r of rows) {
      const tree = findSet(sets.trees, r.tree);
      const items = findSet(sets.itemSets, r.items);
      const skills = findSet(sets.skillSets, r.skills);
      if (tree && items && skills) out.push({ name: r.name, tree: { id: tree.id, title: tree.title }, items: { id: items.id, title: items.title }, skills: { id: skills.id, title: skills.title } });
    }
    return out;
  }

  function pickSet(i: number, kind: "tree" | "items" | "skills", id: number) {
    if (!plannerSets) return;
    const list = kind === "tree" ? plannerSets.trees : kind === "items" ? plannerSets.itemSets : plannerSets.skillSets;
    const s = list.find((x) => x.id === id);
    if (s) plannerRows[i][kind] = { id: s.id, title: s.title };
  }

  function addPlannerRow() {
    const last = plannerRows[plannerRows.length - 1] ?? plannerSets?.rows[0];
    if (last) plannerRows.push({ name: "", tree: { ...last.tree }, items: { ...last.items }, skills: { ...last.skills } });
  }

  function setLabel(s: { title: string; version?: string }) {
    return s.version ? `${setName(s.title)} (${s.version})` : setName(s.title);
  }

  async function saveGameBuild() {
    commitAuthor();
    plannerSets = await engine.plannerVariants().catch(() => null);
    const link = plannerLink;
    const stored = plannerSets && link?.rows?.length ? storedRows(plannerSets, link.rows) : [];
    plannerRows = stored.length ? stored : $state.snapshot(plannerSets?.rows ?? []);
    plannerMode = plannerSplit ? (link?.mode ?? "current") : "current";
    plannerAuto = !!build.info?.file && (link ? planner.isAuto(link) : true);
    plannerNotes = link?.notes ?? true;
    plannerLevels = link?.levels ?? true;
    plannerOpen = true;
  }

  function stopPlannerUpdates() {
    const file = build.info?.file;
    if (!file || !plannerLink) return;
    planner.setLink(file, { ...plannerLink, auto: false });
    plannerAuto = false;
  }

  async function runPlannerExport() {
    plannerBusy = true;
    try {
      const dir = gameBuilds?.dir ?? "";
      const before = plannerLink;
      let target: string | null;
      if (plannerMode === "each") {
        const start = before?.mode === "each" ? before.target : dir;
        const picked = await open({ directory: true, defaultPath: start || undefined, title: m.import_planner_folder_title() });
        target = typeof picked === "string" ? picked : null;
      } else {
        const name = (build.info?.name ?? "build").replace(/[\\/:*?"<>|]/g, "");
        const start = before && before.mode !== "each" ? before.target : `${dir}/${name}.build`;
        target = await save({ defaultPath: start, filters: [{ name: "Game Build Planner", extensions: ["build"] }] });
        if (target && !/\.build$/i.test(target)) target += ".build";
      }
      if (!target) return;
      const link: PlannerLink = {
        mode: plannerMode,
        target,
        rows: plannerMode !== "current" && plannerCustom ? $state.snapshot(plannerRows) : null,
        notes: plannerNotes,
        levels: plannerLevels,
        auto: plannerAuto,
        written: before?.written,
      };
      const w = await planner.write(link);
      const file = build.info?.file;
      if (file) planner.setLink(file, { ...link, written: w.paths });
      const files = w.result.files;
      const f = files[0];
      say(files.length > 1 ? m.import_saved_build_files({ count: files.length }) : m.import_saved_build_file({ passives: f.passives, skills: f.skills, gear: f.gear }));
      const notes = [m.import_saved_path({ path: w.paths.length > 1 ? target : w.paths[0] })];
      if (w.trashed) notes.push(m.import_planner_trashed({ count: w.trashed }));
      if (w.result.droppedRows.length) notes.push(m.import_planner_dropped({ names: w.result.droppedRows.join(", ") }));
      build.say(notes.join(" "));
      plannerOpen = false;
      refresh();
    } catch (e) {
      build.error = m.import_planner_export_failed({ error: String(e) });
    } finally {
      plannerBusy = false;
    }
  }

  function say(msg: string) {
    flash = msg;
    setTimeout(() => (flash = null), 2500);
  }

  function openBuild(b: BuildEntry) {
    if (build.busy > 0) return;
    noteRecent(b.path);
    return build.loadFile(b.path);
  }

  function newBuild(folder?: string) {
    ui.openNewBuild(folder);
  }

  let importOpen = $state(false);
  let codeCheck = $state.raw<ImportCheck | null>(null);
  $effect(() => {
    const text = code;
    if (!importOpen || !text.trim()) {
      codeCheck = null;
      return;
    }
    let stale = false;
    const timer = setTimeout(async () => {
      const r = await checkImport(text, buildLinkSite).catch(() => null);
      if (!stale) codeCheck = r;
    }, 150);
    return () => {
      stale = true;
      clearTimeout(timer);
    };
  });
  const checkProblem = $derived(
    codeCheck?.kind !== "bad"
      ? null
      : { unknown: m.import_check_unknown, damaged: m.import_check_damaged, site: m.import_check_site, copyCode: m.import_check_copy_code, notBuild: m.import_check_not_build }[codeCheck.why](),
  );
  const fileTypes = $derived(game.isPoe2 ? ["xml", "build"] : ["xml"]);
  const fileTypesText = $derived(fileTypes.map((t) => `.${t}`).join(", "));
  let importBox = $state<HTMLElement>();
  function onWindowPointer(e: PointerEvent) {
    if (importOpen && importBox && !importBox.contains(e.target as Node)) importOpen = false;
  }

  // A Mobalytics build page: the author's PoB build, if any, plus one Build
  // Planner file per variant, offered in a dialog rather than loaded blind.
  let moba = $state<MobalyticsBuild | null>(null);
  let mobaBusy = $state(false);

  async function loadCodeOrLink(codeOrLink: string, from?: { page: string; site: string; title?: string }) {
    if (/^https?:\/\//i.test(codeOrLink)) {
      const r = await fetchBuildCode(codeOrLink);
      say(m.import_fetched_from({ site: r.site }));
      const loaded = await build.loadCode(r.code);
      if (loaded) await credit(from?.page ?? codeOrLink, { site: from?.site ?? r.site, title: from?.title, buildUrl: codeOrLink });
      return loaded;
    }
    const loaded = await build.loadCode(codeOrLink);
    if (loaded && from) await credit(from.page, { site: from.site, title: from.title, buildUrl: codeOrLink });
    return loaded;
  }

  function credit(page: string, found: Parameters<typeof creditFor>[1]) {
    return build.credit(creditFor(page, found));
  }

  async function mobaImportPob() {
    if (!moba?.pobCode) return;
    mobaBusy = true;
    try {
      const ok = await loadCodeOrLink(moba.pobCode, { page: moba.url, site: "Mobalytics" });
      if (ok) {
        moba = null;
        build.view = "overview";
      }
    } catch (e) {
      build.error = String(e);
    } finally {
      mobaBusy = false;
    }
  }

  async function mobaOpenVariant(v: MobalyticsVariant) {
    const page = moba?.url ?? "";
    mobaBusy = true;
    try {
      if (await importGameBuildJson(v.json, v.name)) await credit(page, { site: "Mobalytics", title: v.name, buildUrl: null });
      if (!build.error) moba = null;
    } finally {
      mobaBusy = false;
    }
  }

  async function mobaSaveAll() {
    if (!moba) return;
    mobaBusy = true;
    try {
      const saved = await saveGameBuildFiles(moba.variants.map((v) => ({ name: v.name, json: v.json })), plannerDir || undefined);
      const replaced = saved.filter((s) => s.replaced).length;
      say(m.import_saved_planner_files({ count: saved.length, extra: replaced ? m.import_replaced_suffix({ count: replaced }) : "", folder: gameBuilds?.dir ?? m.import_game_folder_fallback() }));
      moba = null;
      await refresh();
    } catch (e) {
      build.error = String(e);
      say(m.import_save_failed({ error: String(e) }));
    } finally {
      mobaBusy = false;
    }
  }

  async function mobaOpenAll() {
    if (!moba) return;
    const page = moba.url;
    mobaBusy = true;
    try {
      if (await importGameBuildsJson(moba.variants.map((v) => ({ name: v.name, json: v.json })))) await credit(page, { site: "Mobalytics", buildUrl: null });
      if (!build.error) moba = null;
    } finally {
      mobaBusy = false;
    }
  }

  const CHAR_KEY = "pob-redux:character-import";
  let charRealm = $state("pc");
  let charBusy = $state<string | null>(null);
  try {
    const saved = JSON.parse(localStorage.getItem(CHAR_KEY) ?? "{}");
    charRealm = saved.realm ?? "pc";
  } catch {}

  onMount(() => ggg.sync());

  async function signIn() {
    try {
      await ggg.signIn();
    } catch (e) {
      build.error = String(e);
    }
  }

  const shownList = $derived(ggg.characters(game.current, charRealm));
  const charLeagues = $derived.by(() => {
    const seen = new Map<string, number>();
    for (const c of shownList?.rows ?? []) seen.set(c.league, Math.max(seen.get(c.league) ?? 0, c.when));
    return [...seen.entries()].sort((a, b) => b[1] - a[1]).map(([l]) => l);
  });
  function charWho(c: CharRow): Who {
    return ascendByKey.get(c.className) ?? (build.classes.some((k) => k.name === c.className) ? { cls: c.className, asc: null } : { cls: null, asc: c.className });
  }
  function charMatches(c: CharRow) {
    const w = charWho(c);
    return classOk(w) && textHas(`${c.name} ${whoText(w)}`.toLowerCase(), c.level);
  }
  const charsShown = $derived((shownList?.rows ?? []).filter(charMatches).sort((a, b) => b.when - a.when || b.level - a.level || a.name.localeCompare(b.name)));
  const leagueCharacters = $derived(charSource === null ? [] : charsShown.filter((c) => c.league === charSource));

  let linkCheck = $state(0);
  let openCharacter = $state<string | null>(null);
  $effect(() => {
    const names = shownList?.rows.map((c) => c.name) ?? [];
    const realm = charRealm;
    void linkCheck;
    void build.info?.generation;
    if (!build.info?.characterLinked || names.length === 0) {
      openCharacter = null;
      return;
    }
    let live = true;
    engine.linkedCharacter({ names }).then(
      // PoE2 builds record the realm as "PoE2"; character names are unique per realm.
      (r) => live && (openCharacter = game.isPoe2 || r.realm === realm ? r.name : null),
      () => live && (openCharacter = null),
    );
    return () => (live = false);
  });

  let characterHashes = $state.raw<Record<string, string>>({});
  $effect(() => {
    const names = shownList?.rows.map((c) => c.name) ?? [];
    if (names.length === 0) return;
    let live = true;
    engine.characterHashes(names).then(
      (r) => live && (characterHashes = r.hashes),
      () => {},
    );
    return () => (live = false);
  });

  /** The newest saved build that came from this character. */
  function savedBuild(c: CharRow): BuildEntry | undefined {
    const hash = characterHashes[c.name];
    if (!hash) return undefined;
    let newest: BuildEntry | undefined;
    for (const b of builds) {
      const d = details[b.path];
      if (d?.character !== hash || (!game.isPoe2 && d.realm?.toLowerCase() !== charRealm)) continue;
      if (!newest || b.modified > newest.modified) newest = b;
    }
    return newest;
  }

  // The saved list shows without a request; only a missing list is fetched on open.
  let charFetched = "";
  $effect(() => {
    const account = ggg.account?.name;
    if (!account) charFetched = "";
    if (!account || pageView !== "mine" || shownList) return;
    const want = `${game.current}:${account}:${charRealm}`;
    if (want === charFetched) return;
    charFetched = want;
    untrack(() => void findCharacters());
  });

  function pickRealm(realm: string) {
    charRealm = realm;
    try {
      localStorage.setItem(CHAR_KEY, JSON.stringify({ realm }));
    } catch {}
  }

  async function findCharacters(maxAge = 0) {
    if (charBusy || ggg.account === null) return;
    try {
      await ggg.listCharacters(game.current, charRealm, maxAge);
    } catch (e) {
      build.error = String(e);
      await ggg.sync();
    }
  }

  async function importCharacter(c: CharRow) {
    const list = shownList;
    if (!list || charBusy || !(await build.confirmReplace())) return;
    charBusy = c.key;
    try {
      const name = [list.account.replace(/[#-]\d+$/, ""), c.name].filter(Boolean).join(" - ");
      const data = await gggCharacter(charRealm, c.name);
      const r = await build.run(() => engine.importCharacter({ data, name, realm: charRealm, account: list.account }));
      if (r) {
        build.say(m.import_imported({ name: c.name }));
        build.view = "overview";
      }
    } catch (e) {
      build.error = String(e);
      await ggg.sync();
    } finally {
      charBusy = null;
    }
  }

  const reimport = characterSync.options;

  async function reimportCharacter(c: CharRow) {
    const list = shownList;
    if (!list || charBusy) return;
    const realm = charRealm;
    await characterSync.update(async () => ({ name: c.name, data: await gggCharacter(realm, c.name), realm, account: list.account }));
    linkCheck++;
  }

  async function takeCharacter(c: CharRow) {
    if (c.name === openCharacter) return reimportCharacter(c);
    await indexing;
    const saved = savedBuild(c);
    return saved ? openBuild(saved) : importCharacter(c);
  }

  // A Maxroll page with more than one build: the user picks which to load.
  let guide = $state<MaxrollGuide | null>(null);
  let guideBusy = $state(false);

  async function guideImport(l: MaxrollPobLink) {
    guideBusy = true;
    try {
      if (await loadCodeOrLink(l.url, guide ? { page: guide.url, site: "Maxroll", title: guide.title } : undefined)) guide = null;
    } catch (e) {
      build.error = String(e);
    } finally {
      guideBusy = false;
    }
  }

  async function plannerImport(p: MaxrollPlanner, index?: number, from = guide) {
    guideBusy = true;
    try {
      const own = index === undefined ? "" : p.builds[index].name;
      if (await runGameImport(() => engine.importMaxrollPlanner(p.json, p.url, own ? `${p.name} - ${own}` : p.name, index))) {
        await credit(from?.url ?? p.url, { site: "Maxroll", title: from?.title ?? p.name, buildUrl: p.url });
      }
      if (!build.error) guide = null;
    } finally {
      guideBusy = false;
    }
  }

  async function doImport() {
    const text = code.trim();
    if (!text) return;
    if (isMobalyticsLink(text)) {
      fetching = true;
      try {
        moba = await resolveMobalytics(text);
        importOpen = false;
      } catch (e) {
        build.error = String(e);
      } finally {
        fetching = false;
      }
    } else if (isMaxrollGuideLink(text)) {
      fetching = true;
      try {
        const r = await resolveMaxroll(text);
        const builds = r.planners.reduce((n, p) => n + p.builds.length, 0);
        if (r.links.length === 1 && !builds) await loadCodeOrLink(r.links[0].url, { page: r.url, site: "Maxroll", title: r.title });
        else if (builds === 1 && !r.links.length) {
          importOpen = false;
          await plannerImport(r.planners[0], 0, r);
        } else {
          guide = r;
          importOpen = false;
        }
      } catch (e) {
        build.error = String(e);
      } finally {
        fetching = false;
      }
    } else if (/^https?:\/\//i.test(text)) {
      fetching = true;
      try {
        await loadCodeOrLink(text);
      } catch (e) {
        build.error = String(e);
      } finally {
        fetching = false;
      }
    } else if (text.startsWith("<")) {
      await build.loadXml(text);
    } else {
      await build.loadCode(text);
    }
  }

  async function pasteImport() {
    const t = (await readText().catch(() => "")) ?? "";
    if (!t) return;
    if (build.info?.unsaved) {
      const ok = await confirm.ask({
        title: m.import_paste_unsaved_title(),
        message: m.import_paste_unsaved_message(),
        ok: m.import_paste_unsaved_ok(),
        cancel: m.import_paste_unsaved_cancel(),
      });
      if (!ok) return;
    }
    code = t;
    await doImport();
  }

  async function copyToClipboard(text: string, what: string) {
    try {
      await writeText(text);
      say(m.import_copied({ what }));
    } catch (e) {
      // The clipboard can be held by another app; the code box is the fallback.
      code = text;
      importOpen = true;
      say(m.import_clipboard_failed({ error: String(e), what: what.toLowerCase() }));
    }
  }

  function buildCode(path: string | null) {
    return path
      ? build.run(() => engine.buildFileCode(path), { sync: false, user: false })
      : build.run(() => engine.saveBuildCode(), { sync: false });
  }

  async function copyCode(path: string | null) {
    const r = await buildCode(path);
    if (r) await copyToClipboard(r.code, m.import_what_code());
  }

  async function shareLink(path: string | null) {
    const r = await buildCode(path);
    if (!r) return;
    sharing = true;
    shareUrl = null;
    try {
      localStorage.setItem(SITE_KEY, shareSite);
    } catch {}
    try {
      const link = await shareBuildCode(shareSite, r.code);
      shareUrl = { path, url: link.url };
      await copyToClipboard(link.url, `${link.site} link`);
    } catch (e) {
      build.error = m.import_share_link_failed({ error: String(e) });
    } finally {
      sharing = false;
    }
  }

  async function openXml() {
    let p: string | string[] | null;
    try {
      p = await open({
        multiple: false,
        filters: [{ name: "Builds", extensions: fileTypes }],
      });
    } catch (e) {
      build.error = m.import_open_dialog_failed({ error: String(e) });
      return;
    }
    if (typeof p === "string") await openPath(p);
  }

  async function openPath(p: string) {
    if (p.toLowerCase().endsWith(".build")) {
      await importGameBuildFile(p, p.replace(/^.*[\\/]/, "").replace(/\.build$/i, ""));
    } else {
      noteRecent(p);
      await build.loadFile(p);
    }
  }

  $effect(() => {
    if (!ui.openFileAsked) return;
    untrack(() => {
      ui.openFileAsked = false;
      void openXml();
    });
  });

  let dropping = $state<{ name: string | null } | null>(null);
  function droppedBuild(paths: string[]): string | null {
    return paths.length === 1 && fileTypes.some((t) => paths[0].toLowerCase().endsWith(`.${t}`)) ? paths[0] : null;
  }
  $effect(() => {
    let held: { name: string | null } | null = null;
    const off = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "enter") {
        held = payload.paths.length ? { name: droppedBuild(payload.paths)?.replace(/^.*[\\/]/, "") ?? null } : null;
      }
      if (payload.type === "enter" || payload.type === "over") {
        dropping = overAssistant(payload.position) ? null : held;
      } else {
        dropping = null;
        const path = payload.type === "drop" && !overAssistant(payload.position) ? droppedBuild(payload.paths) : null;
        if (path && build.busy === 0) {
          importOpen = false;
          void openPath(path);
        }
      }
    });
    return () => void off.then((f) => f());
  });

  async function saveAs() {
    const r = await build.saveAs();
    if (r) {
      noteRecent(r.path);
      say(m.import_saved_path({ path: r.path }));
      refresh();
    }
  }

  async function saveCurrent() {
    const r = await build.save();
    if (r) {
      noteRecent(r.path);
      say(m.import_saved_path({ path: r.path }));
      refresh();
    }
  }

  async function exportXml() {
    const r = await build.run(() => engine.saveBuildXml(), { sync: false, user: false });
    if (!r) return;
    try {
      const p = await save({ defaultPath: `${paths?.builds_dir ?? ""}/${build.info?.name ?? "build"}.xml`, filters: [{ name: "XML", extensions: ["xml"] }] });
      if (!p) return;
      await writeTextFile(p, r.xml);
      say(m.import_exported_path({ path: p }));
      build.say(m.import_exported_path({ path: p }));
    } catch (e) {
      build.error = m.import_export_failed({ error: String(e) });
    }
  }

  async function commitRename(b: BuildEntry) {
    const name = renameDraft.trim();
    panelAct = null;
    if (!name || name === b.name) return;
    try {
      const np = await renameBuild(b.path, name);
      say(m.import_renamed_to({ name }));
      repathRecent(new Map([[b.path, np]]));
      if (selected === b.path) selected = np;
      if (build.info?.file === b.path) await build.setFile(np);
      refresh();
    } catch (e) {
      build.error = String(e);
    }
  }

  async function commitMove(b: BuildEntry, folder: string) {
    panelAct = null;
    if (folder === b.folder) return;
    try {
      const np = await moveBuild(b.path, folder);
      say(m.import_moved_to({ folder: folder || m.import_top_level_name() }));
      repathRecent(new Map([[b.path, np]]));
      if (selected === b.path) selected = np;
      if (build.info?.file === b.path) await build.setFile(np);
      refresh();
    } catch (e) {
      build.error = String(e);
    }
  }

  async function duplicate(b: BuildEntry) {
    try {
      const path = await duplicateBuild(b.path, m.builds_copy_name({ name: b.name }));
      await refresh();
      const copy = builds.find((x) => x.path === path);
      if (copy) startAct(copy, "rename");
    } catch (e) {
      build.error = String(e);
    }
  }

  async function commitDelete(b: BuildEntry) {
    panelAct = null;
    try {
      await deleteBuild(b.path);
      forgetRecent(b.path);
      if (selected === b.path) selected = null;
      say(m.import_deleted({ name: b.name }));
      refresh();
    } catch (e) {
      build.error = String(e);
    }
  }

  async function restoreAutosave() {
    if (await build.restoreSnapshot()) build.say(m.import_autosave_restored());
  }

  function fmtDate(t: number) {
    const d = new Date(t * 1000);
    return formatDate(d, { year: "2-digit", month: "short", day: "numeric" });
  }
  function fmtTime(ms: number) {
    return formatDateTime(ms, { month: "short", day: "numeric", hour: "2-digit", minute: "2-digit" });
  }
</script>

<svelte:window onkeydown={onFindKey} onpointerdown={onWindowPointer} />

{#snippet art(cls: string | null, asc: string | null, size: number)}
  {#if artVersion && cls}
    <ClassIcon game={game.current} version={artVersion} className={cls} ascendancy={asc} {size} />
  {:else}
    <span class="noart" style:width="{size}px" style:height="{size}px"></span>
  {/if}
{/snippet}

{#snippet whoLine(w: Who, level: number | null | undefined)}
  <span class="sub"
    ><span style:color={buildColour(w.cls, w.asc)}>{w.asc || w.cls ? gameLocale.className(w.asc ?? w.cls) : "?"}</span>{#if w.asc && w.cls}<span class="dim">{` ${gameLocale.className(w.cls)}`}</span>{/if}{#if level !== undefined}<span class="dim">{", "}</span><span class="num dim">{m.builds_level({ level: level ?? "?" })}</span>{/if}</span
  >
{/snippet}

{#snippet statGrid(cells: StatCell[])}
  <div class="stats">
    {#each cells as c (c.label)}
      <div class="stat">
        <span class="label">{c.label}</span>
        <span class="num sval" style:color={c.value ? c.color : undefined}>{c.value ?? "—"}</span>
      </div>
    {/each}
  </div>
{/snippet}

{#snippet navItem(id: string, label: string, count: number, title?: string)}
  <button class={["nav", { on: activeSource === id }]} aria-current={activeSource === id ? "true" : undefined} {title} onclick={() => pickSource(id)}>
    <span class="nlabel">{label}</span>
    <span class="num ncount">{count}</span>
  </button>
{/snippet}

{#snippet plannerRow(gb: GameBuild, inAll: boolean)}
  {const w = $derived(whoOf(null, gb.ascendancy))}
  <div class={["row", { gbrow: !inAll, sel: selected === gb.path }]}>
    <button
      class="name"
      aria-pressed={selected === gb.path}
      title={m.builds_open_hint()}
      onclick={() => select(gb.path)}
      ondblclick={() => importGameBuildFile(gb.path, gb.name)}
      oncontextmenu={(e) => openCtx(e, { kind: "planner", gb })}
      onkeydown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          importGameBuildFile(gb.path, gb.name);
        }
      }}
    >
      {@render art(w.cls, w.asc, 24)}
      <span class="ntext">
        <span class="nname"><span class="ntrunc">{gb.name}</span></span>
        {#if w.asc}{@render whoLine(w, undefined)}{/if}
      </span>
      {#if inAll}
        <span class="cskill"></span>
        <span class="clevel"></span>
        <span class="cfolder dim">{m.builds_planner_location()}</span>
        <span class="date copened"></span>
      {/if}
      <span class="date num dim">{fmtDate(gb.modified)}</span>
    </button>
    {@render moreButton({ kind: "planner", gb })}
  </div>
{/snippet}

{#snippet charRow(c: CharRow)}
  {const w = $derived(charWho(c))}
  {const id = $derived(`char:${c.key}`)}
  {const open = $derived(c.name === openCharacter)}
  {const saved = $derived(savedBuild(c))}
  <div class={["row", { sel: selected === id }]}>
    <button
      class="name"
      aria-pressed={selected === id}
      title={open ? m.builds_char_hint_open() : saved ? m.builds_char_hint_saved() : m.builds_char_hint()}
      onclick={() => select(id)}
      ondblclick={() => takeCharacter(c)}
      onkeydown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          takeCharacter(c);
        }
      }}
    >
      {@render art(w.cls, w.asc, 24)}
      <span class="ntext">
        <span class="nname"
          ><span class="ntrunc">{c.name}</span>{#if charBusy === c.key}<span class="openmark">{m.import_importing()}</span
            >{:else if open}<span class="openmark">{m.builds_open_mark()}</span>{:else if saved}<span class="openmark">{m.builds_saved_mark()}</span>{/if}</span
        >
        {@render whoLine(w, c.level)}
      </span>
    </button>
  </div>
{/snippet}

{#snippet folderRow(f: string, depth: number, count: number, open: boolean)}
  <div class="row dirrow" style:--depth={depth}>
    {#if renamingFolder === f && renameWhere === "list"}
      <!-- svelte-ignore a11y_autofocus -->
      <input
        class="input"
        aria-label={m.import_folder_rename_title()}
        bind:value={folderRenameDraft}
        autofocus
        onblur={() => commitRenameFolder(f)}
        onkeydown={(e) => {
          if (e.key === "Enter") (e.target as HTMLInputElement).blur();
          if (e.key === "Escape") (renamingFolder = null);
        }}
      />
    {:else}
      <button
        class="name"
        aria-expanded={open}
        title={m.builds_folder_hint()}
        onclick={() => toggleFolder(f)}
        ondblclick={() => pickSource(`dir:${f}`)}
        oncontextmenu={(e) => openCtx(e, { kind: "folder", path: f, where: "list" })}
        onkeydown={(e) => {
          if (e.key === "Enter") {
            e.preventDefault();
            pickSource(`dir:${f}`);
          } else if (e.key === "ArrowRight" || e.key === "ArrowLeft") {
            e.preventDefault();
            toggleFolder(f, e.key === "ArrowRight");
          }
        }}
      >
        <span class={["caret", { open }]}>▸</span>
        <Icon name={open ? "folder-open" : "folder"} size={16} />
        <span class="nname"><span class="ntrunc">{folderName(f)}</span></span>
        <span class="num dim fcount">{count}</span>
      </button>
    {/if}
  </div>
{/snippet}

{#snippet shareRow(path: string | null)}
  <div class="arow">
    <span class="label">{m.import_share()}</span>
    <button class="btn sm" onclick={() => copyCode(path)}>{m.import_copy_code()}</button>
    <span class="joined">
      <button class="btn sm" onclick={() => shareLink(path)} disabled={sharing} title={m.import_link_title()}>{sharing ? m.import_creating_link() : m.import_link()}</button>
      <select class="select xs" bind:value={shareSite} disabled={sharing} aria-label={m.import_link_title()}>
        {#each shareSites as site}<option value={site}>{site}</option>{/each}
      </select>
    </span>
  </div>
  {#if shareUrl && shareUrl.path === path}
    {const url = $derived(shareUrl.url)}
    <div class="arow">
      <input class="input grow mono" readonly value={url} aria-label={m.import_what_link()} onfocus={(e) => (e.target as HTMLInputElement).select()} />
      <button class="btn sm" onclick={() => copyToClipboard(url, m.import_what_link())}>{m.common_copy_button()}</button>
    </div>
  {/if}
{/snippet}

{#snippet moreButton(target: CtxTarget)}
  <button
    class={["ibtn more", { on: !!ctx && ctxPath(ctx) === ctxPath(target) }]}
    aria-haspopup="menu"
    title={target.kind === "planner" ? m.builds_planner_menu() : m.builds_build_menu()}
    aria-label={target.kind === "planner" ? m.builds_planner_menu() : m.builds_build_menu()}
    onpointerdown={() => holdMore(target)}
    onclick={(e) => openMore(e, target)}><Icon name="dots-three" size={15} /></button
  >
{/snippet}

{#snippet sortHead(key: SortKey, label: string, cls: string)}
  {#if sortable}
    <button
      class={["th", cls, { on: sort.key === key }]}
      title={m.builds_sort_by({ column: label })}
      aria-label={sort.key === key ? `${label}, ${sort.desc ? m.builds_sorted_desc() : m.builds_sorted_asc()}` : m.builds_sort_by({ column: label })}
      onclick={() => sortBy(key)}
    >
      <span class="thlabel">{label}</span>{#if sort.key === key}<Icon name={sort.desc ? "arrow-down" : "arrow-up"} size={10} />{/if}
    </button>
  {:else}
    <span class="th {cls}"><span class="thlabel">{label}</span></span>
  {/if}
{/snippet}

{#snippet buildRow(b: BuildEntry, depth = 0)}
  {const w = $derived(whoOf(b.class_name, b.ascend_class_name))}
  {const main = $derived(skillOf(b))}
  {const hit = $derived(tokens.length ? hitNote(b) : null)}
  {const opened = $derived(openedAt[b.path])}
  <div class={["row", { sel: selPath === b.path }]} style:--depth={depth}>
    <button
      class="name"
      aria-pressed={selPath === b.path}
      title={m.builds_open_hint()}
      onclick={() => select(b.path)}
      ondblclick={() => openBuild(b)}
      oncontextmenu={(e) => openCtx(e, { kind: "build", b })}
      onkeydown={(e) => {
        if (e.key === "Enter") {
          e.preventDefault();
          openBuild(b);
        }
      }}
    >
      {@render art(w.cls, w.asc, 24)}
      <span class="ntext">
        <span class="nname"><span class="ntrunc">{b.name}</span>{#if build.info?.file === b.path}<span class="openmark">{m.builds_open_mark()}</span>{/if}</span>
        <span class="subline">
          {@render whoLine(w, undefined)}
          {#if hit}<span class="hit"><span class="dim">{HIT_LABEL[hit.kind]()}</span> {hit.name}</span>{/if}
        </span>
      </span>
      <span class="cskill">{main ? gameLocale.gem(main) : ""}</span>
      <span class="clevel num">{b.level ?? ""}</span>
      {#if showFolderCol}<span class="cfolder dim">{folderLabel(b.folder)}</span>{/if}
      <span class="date copened num dim">{opened ? fmtDate(opened / 1000) : ""}</span>
      <span class="date num dim">{fmtDate(b.modified)}</span>
    </button>
    {@render moreButton({ kind: "build", b })}
  </div>
{/snippet}

{#snippet viewSwitch()}
  <div class="hcell hrail">
    <div class="seg" role="group" aria-label={m.builds_source()}>
      <button class={["segb", { on: pageView === "mine" }]} aria-pressed={pageView === "mine"} onclick={() => pickView("mine")}>{m.builds_mine()}</button>
      <button class={["segb", { on: pageView === "community" }]} aria-pressed={pageView === "community"} title={m.builds_community_title()} onclick={() => pickView("community")}>
        <Icon name="users-three" size={13} />{m.builds_community()}
      </button>
    </div>
  </div>
{/snippet}

<div
  class={["page", { resizing: railDrag }]}
  bind:clientWidth={pageWidth}
  style:grid-template-columns={`minmax(${MIN_RAIL}px, ${railShown}px) minmax(290px, 1fr) minmax(300px, 380px)`}
>
  <div
    class={["railgrip", { dragging: railDrag }]}
    role="slider"
    aria-label={m.builds_resize_rail()}
    aria-valuenow={railShown}
    aria-valuemin={MIN_RAIL}
    aria-valuemax={railMax}
    tabindex="0"
    title={m.items_resize_title()}
    onpointerdown={dragRail}
    onkeydown={nudgeRail}
    ondblclick={resetRail}
  ></div>
  {#if pageView === "community"}
  <header class="bhead">{@render viewSwitch()}</header>
  <CommunityBuilds {art} colour={buildColour} bind:searchEl={communitySearchEl} />
  {:else}
  <header class="bhead">
    {@render viewSwitch()}
    <div class="hcell hmain">
      <span class="hinted search">
        <span class="sicon"><Icon name="magnifying-glass" size={13} /></span>
        <input class="input" placeholder={m.builds_search()} aria-label={m.builds_search_label()} bind:value={filter} bind:this={filterEl} />
        <SearchClear bind:value={filter} />
      </span>
      {#if ggg.account}
        <AccountMenu />
      {:else if ggg.ready}
        <button class="btn" onclick={signIn} disabled={ggg.signingIn} aria-busy={ggg.signingIn}>
          {#if ggg.signingIn}<Spinner />{:else}<Icon name="user" size={14} />{/if}<span>{m.import_ggg_sign_in()}</span>
        </button>
      {/if}
      <div class="importwrap" bind:this={importBox}>
        <button class={["btn", { on: importOpen }]} aria-expanded={importOpen} aria-haspopup="dialog" onclick={() => (importOpen = !importOpen)}>
          <Icon name="arrow-square-in" size={14} />{m.import_title()}<Icon name="caret-down" size={11} />
        </button>
        {#if importOpen}
          <div class="pop" role="dialog" aria-label={m.import_title()} tabindex="-1" onkeydown={(e) => e.key === "Escape" && (importOpen = false)}>
            <div class="pophead">
              <span class="label">{m.builds_import_code()}</span>
              <span class="grow"></span>
              <button class="ibtn" title={m.common_close()} aria-label={m.common_close()} onclick={() => (importOpen = false)}><Icon name="x" size={13} /></button>
            </div>
            <div class="popbody">
              <!-- svelte-ignore a11y_autofocus -->
              <textarea class="textarea mono" rows="5" placeholder={m.import_code_placeholder()} aria-label={m.import_code_placeholder()} bind:value={code} autofocus aria-describedby="import-check"></textarea>
              <p id="import-check" class={["small checkline", { problem: checkProblem }]} aria-live="polite">
                {#if checkProblem}
                  {checkProblem}
                {:else if codeCheck?.kind === "link"}
                  {m.import_check_link({ site: codeCheck.site })}
                {:else if codeCheck?.kind === "build"}
                  {@render whoLine(codeCheck, codeCheck.level)}
                  {#if codeCheck.game !== game.current}<span class="dim">{codeCheck.game === "poe1" ? "Path of Exile 1" : "Path of Exile 2"}</span>{/if}
                {/if}
              </p>
              <div class="actions">
                <button class="btn primary" onclick={doImport} disabled={!code.trim() || build.busy > 0 || fetching}>
                  {fetching ? m.import_fetching() : m.import_title()}
                </button>
                <button class="btn" onclick={pasteImport} disabled={build.busy > 0 || fetching}>{m.import_paste_and_import()}</button>
              </div>
              <div class="fromfile">
                <button
                  class="btn"
                  onclick={() => {
                    importOpen = false;
                    void openXml();
                  }}
                  disabled={build.busy > 0}
                ><Icon name="folder-open" size={14} />{m.import_open_file()}</button>
                <span class="dim small">{m.import_file_hint({ types: fileTypesText })}</span>
              </div>
            </div>
          </div>
        {/if}
      </div>
      <button class="btn primary" onclick={() => newBuild()} disabled={build.busy > 0}>{m.import_new_build()}</button>
    </div>
  </header>

  {#if dropping}
    <div class={["dropzone", { problem: !dropping.name }]}>
      {dropping.name ? m.import_drop_open({ name: dropping.name }) : m.import_drop_bad({ types: fileTypesText })}
    </div>
  {/if}

  <div class="body">
    <nav class="rail scroll-hint" aria-label={m.builds_library()} {@attach scrollHint}>
      <div class="rsec"><GameSwitch /></div>
      <section class="rsec" aria-label={m.builds_library()}>
        <div class="rhead"><span class="label">{m.builds_library()}</span></div>
        {@render navItem("all", m.builds_all(), allItems.length)}
        {@render navItem("recent", m.import_recent_title(), recentShown.length, m.import_recent_desc())}
      </section>

      <section class="rsec" aria-label={m.builds_characters()}>
        <div class="rhead">
          <span class="label">{m.builds_characters()}</span>
          {#if ggg.account}
            <span class="ricons">
              <button class="ibtn" title={m.import_ggg_find()} aria-label={m.import_ggg_find()} disabled={charBusy !== null || ggg.listing} onclick={() => findCharacters()}><Icon name="arrows-clockwise" size={13} /></button>
            </span>
          {/if}
        </div>
        {#if ggg.signingIn}
          <p class="rnote" role="status">{m.import_ggg_waiting()}</p>
          <div class="rbtns">
            {#if ggg.link}
              <button class="btn sm ghost" title={m.ggg_copy_link_title()} onclick={() => ggg.copyLink().catch((e) => (build.error = String(e)))}>{ggg.linkCopied ? m.common_copied() : m.ggg_copy_link()}</button>
            {/if}
            <button class="btn sm" onclick={() => ggg.cancel()}>{m.common_cancel()}</button>
          </div>
        {:else if !ggg.account}
          {#if ggg.ready}<p class="rnote">{m.builds_characters_signed_out()}</p>{/if}
        {:else}
          {#if !game.isPoe2}
            <select class="select" value={charRealm} title={m.import_realm()} aria-label={m.import_realm()} onchange={(e) => pickRealm((e.target as HTMLSelectElement).value)}>
              <option value="pc">{m.import_realm_pc()}</option>
              <option value="xbox">{m.import_realm_xbox()}</option>
              <option value="sony">{m.import_realm_sony()}</option>
            </select>
          {/if}
          {#if shownList}
            {#each charLeagues as l (l)}
              {@render navItem(`char:${l}`, l, charsShown.filter((c) => c.league === l).length)}
            {:else}
              <p class="rnote">{m.builds_no_characters()}</p>
            {/each}
          {:else if ggg.listing}
            <p class="rnote">{m.import_finding()}</p>
          {:else}
            <div class="rbtns"><button class="btn sm" onclick={() => findCharacters()}>{m.import_ggg_find()}</button></div>
          {/if}
        {/if}
      </section>

      <section class="rsec" aria-label={m.builds_pob()}>
        <div class="rhead">
          <span class="label" title={m.import_pob_desc()}>{m.builds_pob()}</span>
          <span class="ricons">
            <button class="ibtn" title={m.import_new_folder()} aria-label={m.import_new_folder()} onclick={() => (newFolder = "")}><Icon name="plus" size={13} /></button>
            {#if paths?.builds_dir}
              <button class="ibtn" title={m.builds_show_folder_path({ path: paths.builds_dir })} aria-label={m.import_show_folder()} onclick={() => paths && reveal(paths.builds_dir)}><Icon name="arrow-square-out" size={13} /></button>
              <button class="ibtn" title={m.import_builds_dir_title()} aria-label={m.import_builds_browse_title()} onclick={browseBuildsDir}><Icon name="folder-open" size={13} /></button>
              {#if paths.builds_dir !== paths.default_builds_dir}
                <button class="ibtn" title={m.import_builds_reset_title({ path: paths.default_builds_dir })} aria-label={m.import_reset()} onclick={() => changeBuildsDir(null)}><Icon name="arrow-counter-clockwise" size={13} /></button>
              {/if}
            {/if}
          </span>
        </div>
        {#each folderList as f (f)}
          {const id = $derived(`dir:${f}`)}
          <div class="frow" style:--depth={f === "" ? 0 : f.split("/").length}>
            {#if renamingFolder === f && renameWhere === "nav"}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="input fdraft"
                aria-label={m.import_folder_rename_title()}
                bind:value={folderRenameDraft}
                autofocus
                onblur={() => commitRenameFolder(f)}
                onkeydown={(e) => {
                  if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                  if (e.key === "Escape") (renamingFolder = null);
                }}
              />
            {:else}
              <button
                class={["nav", { on: activeSource === id }]}
                aria-current={activeSource === id ? "true" : undefined}
                onclick={() => pickSource(id)}
                oncontextmenu={(e) => openCtx(e, { kind: "folder", path: f, where: "nav" })}
              >
                <span class="nlabel"><Icon name={activeSource === id ? "folder-open" : "folder"} size={13} /><span class="ftext">{f === "" ? rootName : f.split("/").pop()}</span></span>
                <span class="num ncount">{inDirCount(f)}</span>
              </button>
              {#if f !== ""}
                <span class={["facts", { open: confirmFolder === f }]}>
                  {#if confirmFolder === f}
                    <button class="act danger" onclick={() => commitDeleteFolder(f)}>{m.import_confirm()}</button>
                    <button class="act" onclick={() => (confirmFolder = null)}>{m.import_keep()}</button>
                  {:else}
                    <button class="ibtn" title={m.import_folder_new_build_title()} aria-label={m.import_folder_new_build_title()} disabled={build.busy > 0} onclick={() => newBuild(f)}><Icon name="plus-square" size={13} /></button>
                    <button
                      class="ibtn"
                      title={m.import_folder_rename_title()}
                      aria-label={m.import_folder_rename_title()}
                      onclick={() => beginRenameFolder(f, "nav")}><Icon name="pencil" size={13} /></button
                    >
                    <button
                      class="ibtn"
                      title={folderFull(f) ? m.import_folder_not_empty() : m.import_folder_delete_title()}
                      aria-label={m.import_folder_delete_title()}
                      disabled={folderFull(f)}
                      onclick={() => (confirmFolder = f)}><Icon name="trash" size={13} /></button
                    >
                  {/if}
                </span>
              {/if}
            {/if}
          </div>
        {/each}
        {#if newFolder !== null}
          <div class="newdir">
            <!-- svelte-ignore a11y_autofocus -->
            <input
              class="input"
              placeholder={m.import_folder_placeholder()}
              aria-label={m.import_new_folder()}
              value={newFolder}
              autofocus
              oninput={(e) => (newFolder = (e.target as HTMLInputElement).value)}
              onkeydown={(e) => {
                if (e.key === "Enter") commitNewFolder();
                if (e.key === "Escape") (newFolder = null);
              }}
            />
            <div class="rbtns">
              <button class="btn sm primary" disabled={!newFolder.trim()} onclick={commitNewFolder}>{m.common_create()}</button>
              <button class="btn sm ghost" onclick={() => (newFolder = null)}>{m.common_cancel()}</button>
            </div>
            <span class="hint">{m.import_folder_hint()}</span>
          </div>
        {/if}
      </section>

      {#if game.isPoe2}
        <section class="rsec" aria-label={m.builds_planners()}>
          <div class="rhead">
            <span class="label" title={m.import_planner_desc()}>{m.builds_planners()}</span>
            <span class="ricons">
              {#if gameBuilds?.exists}
                <button class="ibtn" title={m.builds_show_folder_path({ path: gameBuilds.dir })} aria-label={m.import_show_folder()} onclick={() => gameBuilds && reveal(gameBuilds.dir)}><Icon name="arrow-square-out" size={13} /></button>
              {/if}
              <button class="ibtn" title={m.import_browse_title()} aria-label={m.import_browse_title()} onclick={browsePlannerDir}><Icon name="folder-open" size={13} /></button>
              {#if plannerDir}
                <button class="ibtn" title={m.import_planner_reset_title()} aria-label={m.import_reset()} onclick={() => setPlannerDir("")}><Icon name="arrow-counter-clockwise" size={13} /></button>
              {/if}
            </span>
          </div>
          {@render navItem("planner", m.builds_planner_all(), plannerShown.length, m.import_planner_desc())}
        </section>
      {/if}

      <section class="rsec" aria-label={m.builds_filter()}>
        <div class="rhead">
          <span class="label">{m.builds_filter()}</span>
          {#if classFilter || ascFilter || skillFilter}
            <span class="ricons">
              <button class="ibtn" title={m.builds_clear_filters()} aria-label={m.builds_clear_filters()} onclick={clearDropdowns}><Icon name="x" size={12} /></button>
            </span>
          {/if}
        </div>
        <div class="fsel"><SearchSelect value={classFilter} options={[{ value: "", label: m.builds_any_class() }, ...classOptions.map((c) => ({ value: c, label: gameLocale.className(c) }))]} label={m.builds_any_class()} onchange={(v) => pickClass(v)} /></div>
        <div class="fsel"><SearchSelect value={ascFilter} options={[{ value: "", label: m.builds_any_ascendancy() }, ...ascOptions.map((a) => ({ value: a, label: gameLocale.className(a) }))]} label={m.builds_any_ascendancy()} onchange={(v) => pickAscendancy(v)} /></div>
        <div class="fsel"><SearchSelect value={skillFilter} options={[{ value: "", label: m.builds_any_skill() }, ...skillOptions.map((s) => ({ value: s, label: gameLocale.gem(s) }))]} label={m.builds_any_skill()} onchange={(v) => (skillFilter = v)} /></div>
      </section>
    </nav>

    <section class={["main", { unopened: !anyOpened }]} aria-label={sourceTitle}>
      <div class="mbar">
        {#if crumbs.length > 1}
          <nav class="crumbs" aria-label={m.builds_folder_path()}>
            {#each crumbs as c, i (c)}
              {#if i > 0}<span class="csep" aria-hidden="true">/</span>{/if}
              {#if i < crumbs.length - 1}
                <button class="crumb" onclick={() => pickSource(`dir:${c}`)}>{folderName(c)}</button>
              {:else}
                <span class="mtitle2" aria-current="page">{folderName(c)}</span>
              {/if}
            {/each}
          </nav>
        {:else}
          <span class="mtitle2">{sourceTitle}</span>
        {/if}
        <span class="num count">{sourceCount}</span>
        {#if filtering}<button class="btn sm ghost" onclick={clearFilters}>{m.builds_clear_filters()}</button>{/if}
      </div>
      <div class="list scroll-hint" {@attach scrollHint} {@attach keepScroll("builds", false)}>
        {#if welcome}
          <div class="welcome">
            <div class="whead">
              <span class="wtitle">{welcome.firstRun ? m.welcome_card_first() : m.welcome_card_empty()}</span>
              <button class="btn sm ghost" onclick={() => (app.welcome = null)}>{m.import_dismiss()}</button>
            </div>
            <ol class="wsteps">
              <li>{m.welcome_step_code()}</li>
              <li>{m.welcome_step_character()}</li>
              <li>{m.welcome_step_saved()}</li>
              {#if game.isPoe2}<li>{m.welcome_step_planner()}</li>{/if}
            </ol>
            <div class="wfoot">
              <button class="btn sm" onclick={() => newBuild()} disabled={build.busy > 0}>
                {m.welcome_start_new()}
              </button>
            </div>
          </div>
        {/if}
        {#if autosave?.xml && autosave.at && (autosave.closed || autosave.name !== build.info?.name)}
          <div class="recover">
            <span>{m.import_autosave()} <b>{autosave.name}</b>, {fmtTime(autosave.at)}</span>
            <span class="acts2">
              <button class="btn sm" onclick={restoreAutosave} disabled={build.busy > 0}>{m.import_restore()}</button>
              <button class="btn sm ghost" onclick={() => { localStorage.removeItem(autosaveKey()); autosave = null; }}>{m.import_dismiss()}</button>
            </span>
          </div>
        {/if}

        {#if activeSource === "planner"}
          {#if gameBuilds && !gameBuilds.exists}
            <div class="srcwarn">
              <span>{m.import_planner_missing()}</span>
              <button class="btn sm" onclick={browsePlannerDir}>{m.import_browse()}</button>
            </div>
          {/if}
          {#each gameBuildGroups as [group, items] (group)}
            {#if editAuthor === group}
              <div class="ahead editing">
                <span class="caret open">▸</span>
                <!-- svelte-ignore a11y_autofocus -->
                <input
                  class="input grow"
                  bind:value={authorDraft}
                  placeholder={m.import_author_placeholder()}
                  aria-label={m.import_author_group_title()}
                  autofocus
                  onblur={() => commitGroupAuthor(items)}
                  onkeydown={(e) => {
                    if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                    if (e.key === "Escape") (editAuthor = null);
                  }}
                />
              </div>
            {:else}
              <div class="ahead">
                <button class="ahead-toggle" aria-expanded={!gbCollapsed.has(group)} onclick={() => toggleAuthor(group)}>
                  <span class={["caret", { open: !gbCollapsed.has(group) }]}>▸</span>
                  <span class="aname">{group}</span>
                  <span class="dim num">{items.length}</span>
                </button>
                <button
                  class="ibtn"
                  title={m.import_author_group_title()}
                  aria-label={m.import_author_group_title()}
                  onclick={() => {
                    authorDraft = items[0]?.author ?? "";
                    editAuthor = group;
                  }}><Icon name="user" size={13} /></button
                >
                {#if items.length > 1}
                  <button class="ibtn" title={m.import_open_as_one_title()} aria-label={m.import_open_as_one_title()} onclick={() => startCombine(group, items)}
                    ><Icon name="squares-four" size={13} /></button
                  >
                {/if}
              </div>
            {/if}
            {#if !gbCollapsed.has(group)}
              {#each items as gb (gb.path)}
                {@render plannerRow(gb, false)}
              {/each}
            {/if}
          {/each}
          {#if plannerShown.length === 0}
            <div class="empty">
              <span>{filtering ? m.builds_no_match() : m.import_no_builds()}</span>
              {#if filtering}<button class="btn sm" onclick={clearFilters}>{m.builds_clear_filters()}</button>{/if}
            </div>
          {/if}
        {:else if charSource !== null}
          <div class="thead label">
            <span class="tname">{m.import_character()}</span>
          </div>
          {#each leagueCharacters as c (c.key)}
            {@render charRow(c)}
          {/each}
          {#if !shownList}
            <div class="empty">
              {#if ggg.listing}
                <span>{m.import_finding()}</span>
              {:else}
                <button class="btn sm" onclick={() => findCharacters()}>{m.import_ggg_find()}</button>
              {/if}
            </div>
          {:else if leagueCharacters.length === 0}
            <div class="empty">
              <span>{m.builds_no_match_characters()}</span>
              <button class="btn sm" onclick={clearFilters}>{m.builds_clear_filters()}</button>
            </div>
          {/if}
          <p class="charnote">{m.import_char_others()}</p>
        {:else}
          <div class="thead label">
            {@render sortHead("name", m.builds_col_build(), "tname")}
            {@render sortHead("skill", m.builds_col_skill(), "cskill")}
            {@render sortHead("level", m.builds_col_level(), "clevel")}
            {#if showFolderCol}{@render sortHead("folder", m.builds_col_folder(), "cfolder")}{/if}
            {@render sortHead("opened", m.builds_col_opened(), "date copened")}
            {@render sortHead("modified", m.builds_col_modified(), "date")}
            <span class="morepad"></span>
          </div>
          {#if activeSource === "all"}
            {#each allItems as it (it.path)}
              {#if it.kind === "pob"}{@render buildRow(it.b)}{:else}{@render plannerRow(it.gb, true)}{/if}
            {/each}
          {:else if crumbs.length}
            {#each dirRows as r (r.kind === "folder" ? `dir:${r.path}` : r.b.path)}
              {#if r.kind === "folder"}{@render folderRow(r.path, r.depth, r.count, r.open)}{:else}{@render buildRow(r.b, r.depth)}{/if}
            {/each}
          {:else}
            {#each listed as b (b.path)}
              {@render buildRow(b)}
            {/each}
          {/if}
          {#if crumbs.length ? dirRows.length === 0 : sourceCount === 0}
            <div class="empty">
              <span>{filtering ? m.builds_no_match() : activeSource.startsWith("dir:") ? m.import_empty_folder() : m.import_no_builds()}</span>
              {#if filtering}
                <button class="btn sm" onclick={clearFilters}>{m.builds_clear_filters()}</button>
              {:else}
                <span class="eacts">
                  <button class="btn sm" onclick={() => (importOpen = true)}>{m.import_title()}</button>
                  <button class="btn sm primary" onclick={() => newBuild(activeSource.startsWith("dir:") ? activeSource.slice(4) || undefined : undefined)} disabled={build.busy > 0}>{m.import_new_build()}</button>
                </span>
              {/if}
            </div>
          {/if}
        {/if}
      </div>
    </section>

    <aside class="details scroll-hint" aria-label={m.builds_details()} {@attach scrollHint}>
      {#if panel === "character" && selCharacter}
        {const c = $derived(selCharacter)}
        {const w = $derived(charWho(c))}
        {const open = $derived(c.name === openCharacter)}
        {const saved = $derived(savedBuild(c))}
        {#snippet importNew()}
          <button class={["btn wide", { primary: !open && !saved }]} onclick={() => importCharacter(c)} disabled={charBusy !== null || characterSync.busy || build.busy > 0}>
            {charBusy === c.key ? m.builds_char_importing() : m.builds_char_import()}
          </button>
        {/snippet}
        <div class="dhead">
          {@render art(w.cls, w.asc, 40)}
          <div class="dtitle">
            <h2 class="dname">{c.name}</h2>
            {@render whoLine(w, c.level)}
            <span class="dpath">{c.league}</span>
          </div>
        </div>
        {#if saved && build.info?.file !== saved.path}
          <button class={["btn wide", { primary: !open }]} onclick={() => openBuild(saved)} disabled={build.busy > 0}>{m.builds_char_open_saved()}</button>
          <span class="dim small">{m.builds_char_saved({ name: saved.name })}</span>
        {/if}
        {#if !open}{@render importNew()}{/if}
        {#if build.info}
          <div class="dedit">
            <span class="label">{m.builds_char_update()}</span>
            <div class="rpart">
              <label class="chk small"><input type="checkbox" bind:checked={reimport.tree} /> {m.import_reimport_tree()}</label>
              <label class="chk small sub"><input type="checkbox" bind:checked={reimport.deleteJewels} disabled={!reimport.tree} /> {m.import_reimport_delete_jewels()}</label>
            </div>
            <div class="rpart">
              <label class="chk small"><input type="checkbox" bind:checked={reimport.gear} /> {m.import_reimport_gear()}</label>
              <label class="chk small sub"><input type="checkbox" bind:checked={reimport.deleteEquipment} disabled={!reimport.gear} /> {m.import_reimport_delete_equipment()}</label>
              <label class="chk small sub"><input type="checkbox" bind:checked={reimport.deleteSkills} disabled={!reimport.gear} /> {m.import_reimport_delete_skills()}</label>
              <label class="chk small sub"><input type="checkbox" bind:checked={reimport.ignoreWeaponSwap} disabled={!reimport.gear} /> {m.import_reimport_ignore_swap()}</label>
            </div>
            <div class="rgo">
              <span class="dim small">{m.import_reimport_into({ name: build.info.name })}</span>
              <button
                class={["btn sm", { primary: open }]}
                title={m.import_update_open_title()}
                onclick={() => reimportCharacter(c)}
                disabled={(!reimport.tree && !reimport.gear) || charBusy !== null || characterSync.busy || build.busy > 0}
              >{characterSync.busy ? m.import_updating() : m.import_update()}</button>
            </div>
            {#if characterSync.done?.name === c.name}
              <div class="rgo">
                <span class="small">{m.import_sync_done_line({ name: c.name })}</span>
                <button class="btn sm" onclick={() => characterSync.undo()} disabled={build.busy > 0}>{m.import_sync_undo()}</button>
              </div>
            {/if}
          </div>
        {/if}
        {#if open}{@render importNew()}{/if}
      {:else if panel === "file" && selEntry}
        {const b = $derived(selEntry)}
        {const w = $derived(whoOf(b.class_name, b.ascend_class_name))}
        <div class="dhead">
          {@render art(w.cls, w.asc, 40)}
          <div class="dtitle">
            <h2 class="dname">{b.name}</h2>
            {@render whoLine(w, b.level)}
            <span class="dpath" title={b.path}>{folderLabel(b.folder)}, {fmtDate(b.modified)}</span>
          </div>
        </div>
        {#if hasStats(b)}
          {@render statGrid(fileStats(b))}
        {:else}
          <p class="dim small">{m.builds_no_stats()}</p>
        {/if}
        <button class="btn primary wide" onclick={() => openBuild(b)} disabled={build.busy > 0}>{m.builds_open()}</button>
        <div class="current">{@render shareRow(b.path)}</div>
        {#if panelAct === "rename"}
          <div class="dedit">
            <label class="label" for="rename-build">{m.common_rename()}</label>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              id="rename-build"
              class="input"
              bind:value={renameDraft}
              autofocus
              onkeydown={(e) => {
                if (e.key === "Enter") commitRename(b);
                if (e.key === "Escape") (panelAct = null);
              }}
            />
            <div class="actions">
              <button class="btn sm primary" disabled={!renameDraft.trim()} onclick={() => commitRename(b)}>{m.common_rename()}</button>
              <button class="btn sm ghost" onclick={() => (panelAct = null)}>{m.common_cancel()}</button>
            </div>
          </div>
        {:else if panelAct === "move"}
          <div class="dedit">
            <label class="label" for="move-build">{m.import_move_title()}</label>
            <select
              id="move-build"
              class="select"
              value={b.folder}
              onchange={(e) => {
                const v = (e.target as HTMLSelectElement).value;
                if (v === "__new") {
                  panelAct = "move-new";
                  folderDraft = "";
                } else commitMove(b, v);
              }}
            >
              <option value="">{m.import_top_level()}</option>
              {#each folders as f}
                <option value={f}>{f}</option>
              {/each}
              <option value="__new">{m.import_new_folder_option()}</option>
            </select>
            <div class="actions">
              <button class="btn sm ghost" onclick={() => (panelAct = null)}>{m.common_cancel()}</button>
            </div>
          </div>
        {:else if panelAct === "move-new"}
          <div class="dedit">
            <label class="label" for="move-new-folder">{m.import_folder_name()}</label>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              id="move-new-folder"
              class="input"
              bind:value={folderDraft}
              autofocus
              onkeydown={(e) => {
                if (e.key === "Enter" && folderDraft.trim()) commitMove(b, folderDraft.trim());
                if (e.key === "Escape") (panelAct = null);
              }}
            />
            <div class="actions">
              <button class="btn sm primary" disabled={!folderDraft.trim()} onclick={() => commitMove(b, folderDraft.trim())}>{m.import_move_title()}</button>
              <button class="btn sm ghost" onclick={() => (panelAct = null)}>{m.common_cancel()}</button>
            </div>
          </div>
        {:else if panelAct === "delete"}
          <div class="dedit">
            <span>{m.builds_delete_confirm({ name: b.name })}</span>
            <div class="actions">
              <button class="btn sm danger" onclick={() => commitDelete(b)}>{m.common_delete()}</button>
              <button class="btn sm ghost" onclick={() => (panelAct = null)}>{m.common_cancel()}</button>
            </div>
          </div>
        {:else}
          <div class="dacts">
            <button class="btn sm" onclick={() => startAct(b, "rename")}>{m.common_rename()}</button>
            <button class="btn sm" onclick={() => startAct(b, "move")}>{m.import_move_title()}</button>
            <button class="btn sm" onclick={() => duplicate(b)}>{m.builds_duplicate()}</button>
            <button class="btn sm" onclick={() => reveal(b.path)}>{m.import_show_folder()}</button>
            <button class="btn sm danger" onclick={() => startAct(b, "delete")}>{m.common_delete()}</button>
          </div>
        {/if}
      {:else if panel === "planner" && selPlanner}
        {const gb = $derived(selPlanner)}
        {const w = $derived(whoOf(null, gb.ascendancy))}
        <div class="dhead">
          {@render art(w.cls, w.asc, 40)}
          <div class="dtitle">
            <h2 class="dname">{gb.name}</h2>
            {#if w.asc}{@render whoLine(w, undefined)}{/if}
            <span class="sub aname">{gb.author ?? m.import_unknown_author()}</span>
            <span class="dpath" title={gb.path}><span class="mono">{gb.path.replace(/^.*[\\/]/, "")}</span>, {fmtDate(gb.modified)}</span>
          </div>
        </div>
        <p class="dim small">{m.builds_planner_note()}</p>
        <button class="btn primary wide" onclick={() => importGameBuildFile(gb.path, gb.name)} disabled={build.busy > 0}>{m.builds_open_planner()}</button>
        {#if gbEdit?.path === gb.path}
          <div class="dedit">
            <label class="label" for="planner-edit">{gbEdit.field === "name" ? m.import_build_name() : m.import_author_label()}</label>
            <!-- svelte-ignore a11y_autofocus -->
            <input
              id="planner-edit"
              class="input"
              bind:value={gbDraft}
              placeholder={gbEdit.field === "name" ? m.import_build_name() : m.import_author_placeholder()}
              autofocus
              onkeydown={(e) => {
                if (e.key === "Enter") commitGbEdit(gb);
                if (e.key === "Escape") (gbEdit = null);
              }}
            />
            <div class="actions">
              <button class="btn sm primary" onclick={() => commitGbEdit(gb)}>{m.common_save()}</button>
              <button class="btn sm ghost" onclick={() => (gbEdit = null)}>{m.common_cancel()}</button>
            </div>
          </div>
        {:else}
          <div class="dacts">
            <button class="btn sm" title={m.import_gb_rename_title()} onclick={() => startGbEdit(gb, "name")}>{m.common_rename()}</button>
            <button class="btn sm" onclick={() => startGbEdit(gb, "author")}>{m.import_gb_author_title()}</button>
            <button class="btn sm" onclick={() => reveal(gb.path)}>{m.import_show_folder()}</button>
          </div>
        {/if}
      {:else if panel === "open" && build.info}
        {const w = $derived(whoOf(build.info.className, build.info.ascendClassName))}
        <div class="dhead">
          {@render art(w.cls, w.asc, 40)}
          <div class="dtitle">
            {#if nameDraft !== null}
              <!-- svelte-ignore a11y_autofocus -->
              <input
                class="input"
                aria-label={m.import_name()}
                bind:value={nameDraft}
                autofocus
                onblur={commitBuildName}
                onkeydown={(e) => {
                  if (e.key === "Enter") (e.target as HTMLInputElement).blur();
                  if (e.key === "Escape") (nameDraft = null);
                }}
              />
            {:else}
              <button
                class="bname"
                onclick={() => (nameDraft = build.info?.name ?? "")}
                title={(build.info.file ? `${build.info.file}\n` : m.import_not_saved()) + m.import_click_rename()}
              >{build.info.name}</button>
            {/if}
            {@render whoLine(w, build.info.level)}
            <span class="dpath">
              <span class="label">{m.import_current()}</span>
              {#if build.info.unsaved}<span class="unsaved">{m.import_unsaved()}</span>{/if}
            </span>
          </div>
          <button class="btn sm ghost" onclick={() => app.closeBuild()} disabled={build.busy > 0}>{m.import_close_build()}</button>
        </div>
        {#if openStats}{@render statGrid(openStats)}{/if}
        {#if characterSync.done}
          <div class="linked">
            <span class="small">{m.import_sync_done_line({ name: characterSync.done.name })}</span>
            <button class="btn sm" onclick={() => characterSync.undo()} disabled={build.busy > 0}>{m.import_sync_undo()}</button>
          </div>
        {:else if build.info.characterLinked}
          <div class="linked">
            <span class="dim small">{ggg.account ? m.import_sync_linked() : m.import_sync_sign_in()}</span>
            {#if ggg.account}
              <button
                class="btn sm primary"
                onclick={() => characterSync.update()}
                disabled={characterSync.busy || charBusy !== null || build.busy > 0 || (!reimport.tree && !reimport.gear)}
              >{characterSync.busy ? m.import_updating() : m.import_sync_update()}</button>
            {/if}
          </div>
        {/if}
        <div class="current">
          <div class="fld">
            <label class="label" for="build-author">{m.import_author_label()}</label>
            <input id="build-author" class="input grow" bind:value={author} placeholder="—" title={m.import_author_title()} onblur={commitAuthor} />
          </div>
          <div class="arow">
            <span class="label">{m.import_save()}</span>
            <button class="btn sm" onclick={saveCurrent} title={build.info.file ?? m.import_save_title()}>{m.import_save()}</button>
            <button class="btn sm" onclick={saveAs}>{m.import_save_as()}</button>
          </div>
          {@render shareRow(null)}
          <div class="arow">
            <span class="label">{m.import_export()}</span>
            <button class="btn sm" onclick={exportXml}>{m.import_export_xml()}</button>
            {#if game.isPoe2}
              <button class="btn sm" onclick={saveGameBuild} title={m.import_export_planner_title()}>{m.import_export_planner()}</button>
            {/if}
          </div>
          {#if build.info.file}
            <span class="dpath mono" title={build.info.file}>{build.info.file}</span>
          {/if}
        </div>
      {:else}
        <div class="current idle">
          <p class="small">{m.builds_idle_hint()}</p>
          <div class="arow">
            <span class="label">{m.import_save()}</span>
            <button class="btn sm" disabled>{m.import_save()}</button>
            <button class="btn sm" disabled>{m.import_save_as()}</button>
          </div>
          <div class="arow">
            <span class="label">{m.import_share()}</span>
            <button class="btn sm" disabled>{m.import_copy_code()}</button>
            <button class="btn sm" disabled>{m.import_link()}</button>
          </div>
          <div class="arow">
            <span class="label">{m.import_export()}</span>
            <button class="btn sm" disabled>{m.import_export_xml()}</button>
            {#if game.isPoe2}<button class="btn sm" disabled>{m.import_export_planner()}</button>{/if}
          </div>
        </div>
      {/if}
      {#if (panel === "file" || panel === "planner") && build.loaded && build.info && !build.blank}
        <div class="backopen">
          <span class="label">{m.import_current()}</span>
          <span class="grow trunc">{build.info.name}</span>
          <button class="btn sm ghost" onclick={() => select(null)}>{m.builds_show()}</button>
        </div>
      {/if}
      {#if flash}<div class="flash">{flash}</div>{/if}
    </aside>
  </div>
  {/if}

  {#if plannerOpen}
    <div class="overlay" role="presentation" onclick={() => !plannerBusy && (plannerOpen = false)} onkeydown={(e) => e.key === "Escape" && !plannerBusy && (plannerOpen = false)}>
      <div class={["modal", { rows: plannerSplit && plannerMode !== "current" }]} role="dialog" aria-label={m.import_planner_dialog()} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && !plannerBusy && (plannerOpen = false)}>
        <div class="mhead">
          <span class="label">{m.import_planner_dialog()}</span>
          <button class="btn sm ghost" onclick={() => (plannerOpen = false)} disabled={plannerBusy}>{m.common_close()}</button>
        </div>
        <div class="mbody scroll-hint" {@attach scrollHint}>
          {#if plannerSplit}
            {#each plannerModes as [id, title, hint] (id)}
              <label class="mrow pmode">
                <input type="radio" name="planner-mode" value={id} bind:group={plannerMode} disabled={plannerBusy} />
                <span class="mtext"><span class="mtitle">{title}</span><span class="dim small">{hint}</span></span>
              </label>
            {/each}
          {/if}
          {#if plannerSplit && plannerMode !== "current" && plannerSets}
            {const sets = $derived(plannerSets)}
            <div class="prows" role="group" aria-label={plannerMode === "each" ? m.import_planner_rows_files() : m.import_planner_rows_stages()}>
              <div class="prow phead">
                <span>{plannerMode === "each" ? m.import_planner_col_file() : m.import_planner_col_stage()}</span>
                <span>{m.import_planner_col_tree()}</span>
                <span>{m.import_planner_col_items()}</span>
                <span>{m.import_planner_col_skills()}</span>
                <span></span>
              </div>
              {#each plannerRows as row, i (i)}
                <div class="prow">
                  <input class="input" bind:value={row.name} placeholder={setName(row.tree.title)} aria-label={m.import_planner_col_file()} disabled={plannerBusy} />
                  <select class="select" value={row.tree.id} aria-label={m.import_planner_col_tree()} disabled={plannerBusy} onchange={(e) => pickSet(i, "tree", Number(e.currentTarget.value))}>
                    {#each sets.trees as s (s.id)}<option value={s.id}>{setLabel(s)}</option>{/each}
                  </select>
                  <select class="select" value={row.items.id} aria-label={m.import_planner_col_items()} disabled={plannerBusy} onchange={(e) => pickSet(i, "items", Number(e.currentTarget.value))}>
                    {#each sets.itemSets as s (s.id)}<option value={s.id}>{setName(s.title)}</option>{/each}
                  </select>
                  <select class="select" value={row.skills.id} aria-label={m.import_planner_col_skills()} disabled={plannerBusy} onchange={(e) => pickSet(i, "skills", Number(e.currentTarget.value))}>
                    {#each sets.skillSets as s (s.id)}<option value={s.id}>{setName(s.title)}</option>{/each}
                  </select>
                  <button class="ibtn" title={m.import_planner_remove_row()} aria-label={m.import_planner_remove_row()} onclick={() => plannerRows.splice(i, 1)} disabled={plannerBusy || plannerRows.length < 2}><Icon name="x" size={12} /></button>
                </div>
              {/each}
              <div class="pacts">
                <button class="btn sm ghost" onclick={addPlannerRow} disabled={plannerBusy}><Icon name="plus" size={12} />{m.import_planner_add_row()}</button>
                {#if plannerCustom}
                  <button class="btn sm ghost" onclick={() => plannerSets && (plannerRows = $state.snapshot(plannerSets.rows))} disabled={plannerBusy}><Icon name="arrow-counter-clockwise" size={12} />{m.import_planner_reset_rows()}</button>
                {/if}
              </div>
            </div>
          {/if}
          {#if plannerChecks.length}
            <div class="mrow pchecks">
              {#each plannerChecks as line (line)}<p class="small">{line}</p>{/each}
            </div>
          {/if}
          {#if plannerHasPath}
            <label class="mrow pmode">
              <input type="checkbox" bind:checked={plannerLevels} disabled={plannerBusy} />
              <span class="mtext">
                <span class="mtitle">{m.import_planner_levels()}</span>
                <span class="dim small">{m.import_planner_levels_hint()}</span>
              </span>
            </label>
          {/if}
          <label class="mrow pmode">
            <input type="checkbox" bind:checked={plannerNotes} disabled={plannerBusy} />
            <span class="mtext">
              <span class="mtitle">{m.import_planner_notes()}</span>
              <span class="dim small">{m.import_planner_notes_hint()}</span>
            </span>
          </label>
          <label class="mrow pmode">
            <input type="checkbox" bind:checked={plannerAuto} disabled={plannerBusy || !build.info?.file} />
            <span class="mtext">
              <span class="mtitle">{m.import_planner_auto()}</span>
              <span class="dim small">{build.info?.file ? m.import_planner_auto_hint() : m.import_planner_auto_unsaved()}</span>
            </span>
          </label>
          <div class="mrow">
            <span class="mtext dim small">{planner.isAuto(plannerLink) && plannerLink ? m.import_planner_linked({ target: plannerLink.target }) : ""}</span>
            {#if planner.isAuto(plannerLink) && build.info?.file}
              <button class="btn sm ghost" onclick={stopPlannerUpdates} disabled={plannerBusy}>{m.import_planner_stop()}</button>
            {/if}
            <button class="btn primary sm" onclick={runPlannerExport} disabled={plannerBusy}>{m.import_planner_save()}</button>
          </div>
        </div>
      </div>
    </div>
  {/if}

  {#if moba}
    <div class="overlay" role="presentation" onclick={() => !mobaBusy && (moba = null)} onkeydown={(e) => e.key === "Escape" && (moba = null)}>
      <div class="modal" role="dialog" aria-label={m.import_moba_dialog()} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (moba = null)}>
        <div class="mhead">
          <span class="label">{m.import_moba()}</span>
          <span class="dim small mono">{moba.slug}</span>
          <button class="btn sm ghost" onclick={() => (moba = null)} disabled={mobaBusy}>{m.common_close()}</button>
        </div>
        <div class="mbody scroll-hint" {@attach scrollHint}>
          {#if moba.pobCode}
            <div class="mrow">
              <div class="mtext">
                <div class="mtitle">{m.import_moba_pob()}</div>
                <div class="dim small">{m.import_moba_pob_blurb()}</div>
              </div>
              <button class="btn primary sm" onclick={mobaImportPob} disabled={mobaBusy || build.busy > 0}>{m.import_title()}</button>
            </div>
          {/if}
          {#if moba.variants.length}
            <div class="mrow">
              <div class="mtext">
                <div class="mtitle">{m.import_moba_planner()} <span class="dim num">{moba.variants.length}</span></div>
                <div class="dim small">
                  {m.import_moba_planner_blurb({ folder: gameBuilds?.dir ?? m.import_moba_folder_fallback() })}
                  {#if !moba.pobCode}{m.import_moba_planner_warning()}{/if}
                </div>
              </div>
              {#if moba.variants.length > 1}
                <button class="btn sm" onclick={mobaOpenAll} disabled={mobaBusy || build.busy > 0}>{m.import_open_as_one()}</button>
              {/if}
              <button class={["btn sm", { primary: !moba.pobCode }]} onclick={mobaSaveAll} disabled={mobaBusy}>{m.import_moba_save_all()}</button>
            </div>
            <div class="mvariants">
              {#each moba.variants as v (v.id)}
                <div class="mvar">
                  <span class="mvname" title={v.name}>{v.name}</span>
                  <span class="dim small num">{m.import_moba_variant({ passives: v.passives, skills: v.skills })}</span>
                  <button class="act" onclick={() => mobaOpenVariant(v)} disabled={mobaBusy || build.busy > 0}>{m.import_moba_open_here()}</button>
                </div>
              {/each}
            </div>
          {/if}
        </div>
      </div>
    </div>
  {/if}

  {#if combine}
    {const c = $derived(combine)}
    <div class="overlay" role="presentation" onclick={() => !combineBusy && (combine = null)} onkeydown={(e) => e.key === "Escape" && !combineBusy && (combine = null)}>
      <div class="modal" role="dialog" aria-label={m.import_open_as_one_title()} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && !combineBusy && (combine = null)}>
        <div class="mhead">
          <span class="label">{m.import_open_as_one_title()}</span>
          <span class="dim small mtrunc">{c.author}</span>
          <button class="btn sm ghost" onclick={() => (combine = null)} disabled={combineBusy}>{m.common_close()}</button>
        </div>
        <div class="mbody scroll-hint" {@attach scrollHint}>
          <p class="mrow dim small">{m.import_open_as_one_hint()}</p>
          <div class="mvariants">
            {#each c.files as f (f.path)}
              <label class="mvar pick">
                <input type="checkbox" checked={c.picked.includes(f.path)} disabled={combineBusy} onchange={(e) => togglePick(f.path, e.currentTarget.checked)} />
                <span class="mvname" title={f.name}>{f.name}</span>
              </label>
            {/each}
          </div>
          <div class="mrow">
            <span class="mtext"></span>
            <button class="btn primary sm" onclick={runCombine} disabled={combineBusy || build.busy > 0 || c.picked.length < 1}>{m.import_open_as_one_count({ count: c.picked.length })}</button>
          </div>
        </div>
      </div>
    </div>
  {/if}

  {#if guide}
    <div class="overlay" role="presentation" onclick={() => !guideBusy && (guide = null)} onkeydown={(e) => e.key === "Escape" && (guide = null)}>
      <div class="modal" role="dialog" aria-label={m.import_maxroll_dialog()} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (guide = null)}>
        <div class="mhead">
          <span class="label">{m.import_maxroll()}</span>
          <span class="dim small mtrunc" title={guide.title}>{guide.title}</span>
          <button class="btn sm ghost" onclick={() => (guide = null)} disabled={guideBusy}>{m.common_close()}</button>
        </div>
        <div class="mbody scroll-hint" {@attach scrollHint}>
          {#each guide.links as l, i (l.url)}
            <div class="mrow">
              <div class="mtext">
                <div class="mtitle">{l.name}</div>
                <div class="dim small mtrunc" title={l.url}>{l.source}: <span class="mono">{l.url.replace(/^https?:\/\//, "")}</span></div>
              </div>
              <button class={["btn sm", { primary: i === 0 }]} onclick={() => guideImport(l)} disabled={guideBusy || build.busy > 0}>{m.import_title()}</button>
            </div>
          {/each}
          {#each guide.planners as p, i (p.url)}
            <div class="mrow">
              <div class="mtext">
                <div class="mtitle">{p.name}</div>
                <div class="dim small mtrunc mono" title={p.url}>{p.url.replace(/^https?:\/\//, "")}</div>
              </div>
              {#if p.builds.length > 1}
                <button class="btn sm" onclick={() => plannerImport(p)} disabled={guideBusy || build.busy > 0}>{m.import_open_as_one()}</button>
              {:else}
                <button class={["btn sm", { primary: i === 0 && !guide.links.length }]} onclick={() => plannerImport(p, 0)} disabled={guideBusy || build.busy > 0}>{m.import_title()}</button>
              {/if}
            </div>
            {#if p.builds.length > 1}
              <div class="mvariants">
                {#each p.builds as b, n (n)}
                  <div class="mvar">
                    <span class="mvname" title={b.name}>{b.name}</span>
                    <span class="dim small num">{m.import_maxroll_loadouts({ count: b.stages })}</span>
                    <button class="act" onclick={() => plannerImport(p, n)} disabled={guideBusy || build.busy > 0}>{m.import_moba_open_here()}</button>
                  </div>
                {/each}
              </div>
            {/if}
          {/each}
        </div>
      </div>
    </div>
  {/if}
</div>

{#if ctx}
  <ContextMenu
    x={ctx.x}
    y={ctx.y}
    label={ctx.kind === "build" ? m.builds_build_menu() : ctx.kind === "planner" ? m.builds_planner_menu() : m.builds_folder_menu()}
    items={ctxItems}
    onclose={() => (ctx = null)}
  />
{/if}

<style>
  .page {
    position: relative;
    flex: 1;
    display: grid;
    grid-template-rows: auto minmax(0, 1fr);
    min-height: 0;
  }
  .page.resizing {
    cursor: col-resize;
    user-select: none;
  }
  .railgrip {
    position: absolute;
    grid-column: 1 / 2;
    grid-row: 2 / 3;
    top: 0;
    bottom: 0;
    right: -3px;
    width: 7px;
    z-index: 2;
    cursor: col-resize;
    touch-action: none;
  }
  .railgrip:hover::after,
  .railgrip:focus-visible::after,
  .railgrip.dragging::after {
    content: "";
    position: absolute;
    inset: 0 3px;
    background: var(--focus);
  }
  .railgrip:focus-visible {
    outline: none;
  }
  .bhead,
  .body {
    display: contents;
  }
  .hcell {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
    height: 46px;
    box-sizing: border-box;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .hrail {
    padding: 0 8px;
  }
  .hmain {
    position: relative;
    z-index: 5;
    grid-column: 2 / -1;
    padding: 0 14px 0 12px;
  }
  .hmain > .btn,
  .hmain > .importwrap {
    flex: none;
  }
  .seg {
    display: inline-flex;
    gap: 2px;
    padding: 2px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background: var(--bg-0);
  }
  .segb {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 22px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .segb:hover:not(:disabled) {
    color: var(--fg-0);
  }
  .segb.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .segb:disabled {
    opacity: var(--fade-off);
    cursor: var(--cursor-arrow, default);
  }
  .search {
    flex: 1;
    min-width: 0;
  }
  .search .input {
    flex: 1;
    width: 100%;
    padding-left: 26px;
  }
  .sicon {
    position: absolute;
    left: 8px;
    top: 50%;
    transform: translateY(-50%);
    display: grid;
    color: var(--fg-2);
    pointer-events: none;
  }
  .importwrap {
    position: relative;
  }
  .pop {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    width: 440px;
    max-width: calc(100vw - 32px);
    max-height: calc(100vh - 140px);
    display: flex;
    flex-direction: column;
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    background: var(--bg-2);
    box-shadow: var(--shadow-pop);
    outline: none;
  }
  .pophead {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 8px 8px 10px;
    border-bottom: 1px solid var(--line-1);
  }
  .popbody {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 10px;
    overflow-y: auto;
  }
  .fromfile {
    display: flex;
    align-items: center;
    gap: 10px;
    padding-top: 10px;
    border-top: 1px solid var(--line-0);
  }
  .dropzone {
    position: absolute;
    inset: 0;
    z-index: 60;
    display: grid;
    place-items: center;
    pointer-events: none;
    background: color-mix(in oklab, var(--bg-0) 85%, transparent);
    border: 1px solid var(--focus);
    border-radius: var(--r-2);
    font-size: 16px;
    color: var(--fg-0);
  }
  .dropzone.problem {
    border-color: var(--warn);
    color: var(--warn);
  }
  .checkline {
    display: flex;
    gap: 8px;
    min-height: 1.4em;
    margin: 0;
    color: var(--fg-1);
  }
  .checkline.problem {
    color: var(--warn);
  }
  .popbody .textarea {
    height: auto;
    padding: 6px 8px;
    resize: vertical;
  }
  .rail {
    display: flex;
    flex-direction: column;
    overflow-y: auto;
    border-right: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .rsec {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 8px 14px;
  }
  .rsec + .rsec {
    border-top: 1px solid var(--line-1);
  }
  .rsec > .select,
  .fsel {
    margin: 2px 0;
  }
  .rhead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    min-height: 24px;
    padding: 0 0 6px 6px;
  }
  .rhead .label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-weight: 600;
    color: var(--fg-1);
  }
  .ricons {
    flex: none;
    display: flex;
    gap: 1px;
  }
  .rbtns {
    display: flex;
    flex-wrap: wrap;
    gap: 2px;
  }
  .rsec > .rbtns {
    gap: 6px;
    padding: 4px 6px 0;
  }
  .rnote {
    margin: 0;
    padding: 0 6px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .nav {
    appearance: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    height: 26px;
    padding: 0 6px;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .nav:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .nav.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .nlabel {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ftext {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ncount {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .frow {
    position: relative;
  }
  .frow .nav {
    padding-left: calc(6px + var(--depth, 0) * 12px);
  }
  .facts {
    position: absolute;
    top: 50%;
    right: 2px;
    transform: translateY(-50%);
    display: flex;
    align-items: center;
    gap: 1px;
    padding-left: 14px;
    background: linear-gradient(to right, transparent, var(--bg-hover) 12px);
    opacity: 0;
    pointer-events: none;
  }
  .frow:hover .facts,
  .facts:focus-within,
  .facts.open {
    opacity: 1;
    pointer-events: auto;
  }
  .fdraft {
    width: calc(100% - var(--depth, 0) * 12px);
    margin-left: calc(var(--depth, 0) * 12px);
  }
  .newdir {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 6px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
  }
  .newdir .hint {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    container-type: inline-size;
  }
  .unopened .copened {
    display: none;
  }
  @container (max-width: 900px) {
    .list .copened {
      display: none;
    }
  }
  @container (max-width: 760px) {
    .list .cfolder {
      display: none;
    }
  }
  @container (max-width: 520px) {
    .list .cskill {
      display: none;
    }
  }
  .mbar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 8px;
    min-height: 40px;
    padding: 0 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .mtitle2 {
    font-size: var(--fs-md);
    font-weight: 600;
    color: var(--fg-0);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .count {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .list {
    flex: 1;
    overflow-y: auto;
  }
  .thead {
    position: sticky;
    top: 0;
    z-index: 1;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-0);
  }
  .thead .tname {
    flex: 1;
    min-width: 0;
  }
  .th {
    appearance: none;
    display: flex;
    align-items: center;
    gap: 4px;
    padding: 0;
    border: 0;
    background: none;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    text-align: left;
  }
  button.th {
    cursor: var(--cursor-pointer, pointer);
  }
  button.th:hover,
  .th.on {
    color: var(--fg-0);
  }
  .th.date,
  .th.clevel {
    justify-content: flex-end;
  }
  .thlabel {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .morepad {
    flex: none;
    width: 24px;
  }
  .cskill,
  .cfolder {
    flex: none;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .cskill {
    width: 150px;
  }
  .cfolder {
    width: 130px;
    font-size: var(--fs-xs);
  }
  .clevel {
    flex: none;
    width: 48px;
    text-align: right;
  }
  .date {
    flex: none;
    width: 78px;
    text-align: right;
    font-size: var(--fs-xs);
  }
  .row {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 0 12px 0 0;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .row:hover {
    background: var(--bg-2);
  }
  .row.sel {
    background: var(--bg-active);
  }
  .row .name {
    appearance: none;
    border: 0;
    background: none;
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 6px 0 6px calc(12px + var(--depth, 0) * 22px);
    color: var(--fg-1);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
    font-size: var(--fs-sm);
  }
  .dirrow .name {
    gap: 8px;
  }
  .dirrow .input {
    flex: 1;
    margin: 4px 0 4px calc(12px + var(--depth, 0) * 22px);
  }
  .fcount {
    font-size: var(--fs-xs);
  }
  .crumbs {
    display: flex;
    align-items: center;
    gap: 2px;
    min-width: 0;
    margin-left: -4px;
  }
  .crumbs .mtitle2 {
    padding: 2px 4px;
  }
  .crumb {
    appearance: none;
    flex: none;
    border: 0;
    border-radius: var(--r-1);
    background: none;
    padding: 2px 4px;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-md);
    white-space: nowrap;
    cursor: var(--cursor-pointer, pointer);
  }
  .crumb:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .csep {
    color: var(--fg-3);
  }
  .row:hover .name,
  .row.sel .name {
    color: var(--fg-0);
  }
  .ntext {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .subline {
    display: flex;
    gap: 10px;
    min-width: 0;
  }
  .hit {
    min-width: 0;
    font-size: var(--fs-xs);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .nname {
    display: flex;
    align-items: center;
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ntrunc {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .openmark {
    flex: none;
    margin-left: 8px;
    padding: 0 5px;
    border: 1px solid var(--line-2);
    border-radius: 8px;
    font-size: var(--fs-2xs);
    color: var(--fg-2);
  }
  .sub {
    font-size: var(--fs-xs);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .noart {
    flex: none;
    display: inline-block;
  }
  .more {
    opacity: 0;
  }
  .row:hover .more,
  .row.sel .more,
  .more:focus-visible,
  .more.on {
    opacity: 1;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 40px 16px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .eacts {
    display: flex;
    gap: 8px;
  }
  .charnote {
    margin: 0;
    padding: 12px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .details {
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 14px;
    overflow-y: auto;
    border-left: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .dhead {
    display: flex;
    align-items: flex-start;
    gap: 12px;
  }
  .dtitle {
    display: flex;
    flex-direction: column;
    gap: 4px;
    min-width: 0;
    flex: 1;
  }
  .dname {
    margin: 0;
    font-size: var(--fs-lg);
    font-weight: 600;
    line-height: 1.3;
    overflow-wrap: anywhere;
  }
  .dpath {
    display: flex;
    align-items: center;
    gap: 8px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    overflow-wrap: anywhere;
  }
  .unsaved {
    font-size: var(--fs-xs);
    color: var(--warn);
  }
  .idle .small {
    margin: 0 0 4px;
    color: var(--fg-2);
  }
  .stats {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 1px;
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    overflow: hidden;
    background: var(--line-0);
  }
  .stat {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding: 8px 10px;
    background: var(--bg-0);
  }
  .sval {
    font-size: var(--fs-lg);
    color: var(--fg-0);
  }
  .wide {
    width: 100%;
    justify-content: center;
    height: 30px;
  }
  .dacts {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .btn.danger:hover:not(:disabled) {
    color: var(--bad);
  }
  .dedit {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
    font-size: var(--fs-sm);
  }
  .backopen {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-top: auto;
    padding-top: 10px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
  .trunc {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .srcwarn {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-xs);
    color: var(--warn);
  }
  .ibtn {
    appearance: none;
    display: grid;
    place-items: center;
    flex: none;
    width: 24px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--r-1);
    background: none;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .ibtn:hover:not(:disabled) {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .ibtn:disabled {
    opacity: var(--fade-off);
    cursor: var(--cursor-arrow, default);
  }
  .aname {
    color: var(--c-author);
  }
  .ahead {
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px 4px;
    color: var(--fg-1);
    font-size: var(--fs-xs);
    font-weight: 600;
  }
  .ahead .aname {
    font-size: var(--fs-md);
    letter-spacing: 0;
  }
  .ahead .ahead-toggle {
    appearance: none;
    flex: 1;
    display: flex;
    align-items: center;
    gap: 8px;
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
    letter-spacing: inherit;
    cursor: var(--cursor-pointer, pointer);
    text-align: left;
    padding: 0;
  }
  .ahead .ibtn {
    opacity: 0;
  }
  .ahead:hover .ibtn,
  .ahead .ibtn:focus-visible {
    opacity: 1;
  }
  .ahead.editing {
    padding-right: 10px;
  }
  .ahead:hover {
    color: var(--fg-0);
  }
  .gbrow .name {
    padding-left: 26px;
  }
  .caret {
    display: inline-block;
    width: 14px;
    font-size: 15px;
    line-height: 1;
    color: var(--fg-2);
    transition: transform 100ms;
  }
  .caret.open {
    transform: rotate(90deg);
  }
  .joined {
    display: inline-flex;
    align-items: stretch;
  }
  .joined .btn {
    border-top-right-radius: 0;
    border-bottom-right-radius: 0;
  }
  .joined .select {
    height: auto;
    border-left: 0;
    border-top-left-radius: 0;
    border-bottom-left-radius: 0;
  }
  .bname {
    appearance: none;
    align-self: flex-start;
    max-width: 100%;
    border: 1px solid transparent;
    background: none;
    margin: -3px -6px;
    padding: 2px 6px;
    border-radius: var(--r-1);
    color: var(--fg-0);
    font-size: var(--fs-lg);
    font-weight: 600;
    text-align: left;
    cursor: text;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .bname:hover {
    background: var(--bg-hover);
  }
  .welcome {
    display: flex;
    flex-direction: column;
    gap: 8px;
    margin: 8px 10px;
    padding: 10px 12px;
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    border-radius: var(--r-1);
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .whead {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
  }
  .wtitle {
    font-size: var(--fs-md);
    color: var(--fg-0);
  }
  .wsteps {
    margin: 0;
    padding-left: 20px;
    display: flex;
    flex-direction: column;
    gap: 3px;
  }
  .wfoot {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .recover {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 10px;
    margin: 8px 10px;
    padding: 7px 10px;
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    border-radius: var(--r-1);
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .acts2 {
    display: flex;
    gap: 6px;
  }
  .act {
    appearance: none;
    border: 0;
    background: none;
    color: var(--fg-3);
    font-size: var(--fs-xs);
    font-family: var(--mono);
    cursor: var(--cursor-pointer, pointer);
    padding: 2px 4px;
    border-radius: 3px;
  }
  .act:hover {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .act.danger {
    color: var(--bad);
  }
  .rpart {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px 14px;
  }
  .rpart .chk {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--fg-1);
  }
  .rpart .chk.sub {
    color: var(--fg-2);
  }
  .rgo {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
  }
  .select.xs {
    height: 20px;
    font-size: var(--fs-xs);
  }
  .grow {
    flex: 1;
  }
  .current {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .fld {
    display: grid;
    grid-template-columns: 52px 1fr;
    align-items: center;
    gap: 8px;
  }
  .fld .grow {
    min-width: 0;
  }
  .arow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .arow .label {
    width: 52px;
    flex: none;
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .linked {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 8px 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
  }
  .flash {
    padding: 6px 8px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    font-size: var(--fs-xs);
    color: var(--ok);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .overlay {
    position: fixed;
    inset: 0;
    background: var(--backdrop);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 100;
  }
  .modal {
    width: 560px;
    max-width: 90vw;
    max-height: 78vh;
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-modal);
  }
  .mhead {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .mhead .btn {
    margin-left: auto;
  }
  .mbody {
    overflow-y: auto;
    padding: 4px 0 8px;
  }
  .mrow {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 12px;
  }
  .mrow + .mrow {
    border-top: 1px solid var(--line-0);
  }
  .mtext {
    flex: 1;
    min-width: 0;
  }
  .pmode {
    align-items: flex-start;
    cursor: var(--cursor-pointer, pointer);
  }
  .pmode input {
    margin: 3px 0 0;
  }
  .pmode .mtext > span {
    display: block;
  }
  .mtitle {
    font-size: var(--fs-sm);
    color: var(--fg-0);
    margin-bottom: 2px;
  }
  .mvariants {
    display: flex;
    flex-direction: column;
    padding: 0 6px;
  }
  .mvar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 3px 6px;
    border-radius: 3px;
  }
  .mvar:hover {
    background: var(--bg-2);
  }
  .mvar .act {
    opacity: 0;
  }
  .mvar:hover .act,
  .mvar .act:focus-visible {
    opacity: 1;
  }
  .mvname {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-sm);
    color: var(--fg-1);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mtrunc {
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .modal.rows {
    width: 760px;
  }
  .prows {
    display: flex;
    flex-direction: column;
    gap: 4px;
    padding: 6px 12px 10px;
    border-top: 1px solid var(--line-0);
  }
  .prow {
    display: grid;
    grid-template-columns: minmax(0, 1.3fr) repeat(3, minmax(0, 1fr)) 22px;
    gap: 6px;
    align-items: center;
  }
  .phead {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .pacts {
    display: flex;
    gap: 6px;
    padding-top: 2px;
  }
  .pacts .btn {
    gap: 4px;
  }
  .pchecks {
    flex-direction: column;
    align-items: stretch;
    gap: 4px;
    color: var(--warn);
  }
  .pchecks p {
    margin: 0;
  }
  .mvar.pick {
    cursor: var(--cursor-pointer, pointer);
  }
</style>
