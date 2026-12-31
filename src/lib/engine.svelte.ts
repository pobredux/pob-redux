import type { MentionName } from "$lib/ai/mentions";
import { Channel, invoke } from "@tauri-apps/api/core";
import { untrack } from "svelte";
import { EngineError } from "$lib/engine-error";

/** Mirrors pob_engine::EngineStatus. */
export interface EngineStatus {
  state: "booting" | "ready" | "error" | "stopped";
  message: string | null;
  boot_ms: number | null;
  pob_root: string;
  user_dir: string;
}

export interface CallResult<T> {
  result: T;
  elapsed_ms: number;
}

/** Telemetry for the status bar: last call, its cost, and running count. */
export const telemetry = $state({
  lastMethod: "",
  lastMs: 0,
  calls: 0,
  inflight: 0,
});

export async function call<T = unknown>(method: string, params?: unknown): Promise<T> {
  // untrack: read-modify-writes of telemetry must never become dependencies of
  // whatever effect happens to be calling the engine (infinite update loops).
  untrack(() => telemetry.inflight++);
  try {
    const r = await invoke<CallResult<T>>("engine_call", { method, params: params ?? null });
    untrack(() => {
      telemetry.lastMethod = method;
      telemetry.lastMs = r.elapsed_ms;
      telemetry.calls++;
    });
    return r.result;
  } catch (e) {
    throw new EngineError(method, typeof e === "string" ? e : String(e));
  } finally {
    untrack(() => telemetry.inflight--);
  }
}

export function status(): Promise<EngineStatus> {
  return invoke<EngineStatus>("engine_status");
}

export interface AppPaths {
  game: "poe1" | "poe2";
  pob_root: string;
  user_dir: string;
  builds_dir: string;
  default_builds_dir: string;
  sync: {
    upstream_commit: string;
    upstream_commit_date: string;
    upstream_version: string;
    pinned_commit: string | null;
    synced_at_unix: number;
    files: number;
    bytes: number;
  } | null;
  open_on_start: string | null;
  chat_allow: string | null;
  chat_log: string | null;
  chat_provider: string | null;
  chat_model: string | null;
  initial_view: string | null;
  chat_open: string | null;
  chat_ask: string | null;
}

export function appPaths(): Promise<AppPaths> {
  return invoke<AppPaths>("app_paths");
}

/** Which game a build file belongs to, by its root element; null if it is not a PoB build. */
export function buildFileGame(path: string): Promise<"poe1" | "poe2" | null> {
  return invoke<"poe1" | "poe2" | null>("build_file_game", { path });
}

export function buildXmlGame(xml: string): Promise<"poe1" | "poe2" | null> {
  return invoke<"poe1" | "poe2" | null>("build_xml_game", { xml });
}

export interface BuildEntry {
  path: string;
  name: string;
  folder: string;
  class_name: string | null;
  ascend_class_name: string | null;
  level: number | null;
  modified: number;
  life?: number;
  energy_shield?: number;
  ehp?: number;
  dps?: number;
}

export function listBuilds(): Promise<BuildEntry[]> {
  return invoke<BuildEntry[]>("list_builds");
}

export interface BuildDetail {
  main_skill?: string;
  skills: string[];
  uniques: string[];
  notables: string[];
  /** PoB's hash of the account character the build came from. */
  character?: string;
  realm?: string;
}

export function indexBuilds(): Promise<Record<string, BuildDetail>> {
  return invoke<Record<string, BuildDetail>>("index_builds");
}

/** Sets the current game's builds folder, or restores the default with null. Returns the folder now in use. */
export function setBuildsDir(dir: string | null): Promise<string> {
  return invoke<string>("set_builds_dir", { dir });
}

export function readTreeJson(version: string): Promise<string> {
  return invoke<string>("read_tree_json", { version });
}

export function readTreeKeywords(version: string): Promise<string | null> {
  return invoke<string | null>("read_tree_keywords", { version });
}

export function readGameLocale(game: "poe1" | "poe2", locale: string): Promise<string | null> {
  return invoke<string | null>("read_game_locale", { game, locale });
}

export function readTextFile(path: string): Promise<string> {
  return invoke<string>("read_text_file", { path });
}

/** current: what is open; each: one file per row; levelling: one file, a level range per row. */
export type PlannerMode = "current" | "each" | "levelling";

export interface GameBuildExport {
  name: string;
  json: string;
  passives: number;
  skills: number;
  gear: number;
}

export interface GameBuildExportResult {
  files: GameBuildExport[];
  unknownGems: string[];
  droppedRows: string[];
}

export interface PlannerSetRef {
  id: number;
  title: string;
}

export interface PlannerRow {
  name: string;
  tree: PlannerSetRef;
  items: PlannerSetRef;
  skills: PlannerSetRef;
}

export interface PlannerSet extends PlannerSetRef {
  version?: string;
  unknownGems?: string[];
  path?: boolean;
}

export interface PlannerVariants {
  trees: PlannerSet[];
  itemSets: PlannerSet[];
  skillSets: PlannerSet[];
  rows: PlannerRow[];
  open: { tree: number; items: number; skills: number };
}

export function trashPlannerFiles(dir: string, paths: string[]): Promise<number> {
  return invoke<number>("trash_planner_files", { dir, paths });
}

export function writeTextFile(path: string, contents: string): Promise<void> {
  return invoke<void>("write_text_file", { path, contents });
}

export interface PoolStatus {
  size: number;
  spawned: number;
  ready: number;
}

export function poolStatus(): Promise<PoolStatus> {
  return invoke<PoolStatus>("pool_status");
}

/** Push the current build to the worker pool in the background. */
export function poolPresync(): Promise<void> {
  return invoke<void>("pool_presync");
}

/** Collect garbage in every engine; for a quiet moment after a scan. */
export function poolTrim(): Promise<void> {
  return invoke<void>("pool_trim");
}

/** Drop the worker engines if the pool has gone idle. Returns how many went. */
export function poolRelease(): Promise<number> {
  return invoke<number>("pool_release");
}

/** Node power scored across the worker pool (falls back to PoB's sequential builder). `onPartial` gets the node scores before the path scores are in. */
export function powerScanParallel(
  stat: string | null,
  maxDepth: number | null,
  onProgress?: (pct: number) => void,
  onPartial?: (power: TreePower) => void,
): Promise<{ result: TreePower; elapsed_ms: number }> {
  const channel = new Channel<number>();
  if (onProgress) channel.onmessage = onProgress;
  const partial = new Channel<TreePower>();
  if (onPartial) partial.onmessage = onPartial;
  return invoke<{ result: TreePower; elapsed_ms: number }>("power_scan_parallel", { stat, maxDepth, onProgress: channel, onPartial: partial });
}

export interface PointPlanPick {
  id: number;
  name: string | null;
  type: string | null;
  /** Points this pick allocates, travel nodes included. */
  cost: number;
  gain: number;
  path: number[];
}

export interface PointPlan {
  stat: string;
  label: string;
  base: number | null;
  budget: number;
  spent: number;
  total: number;
  picks: PointPlanPick[];
  ms: number;
}

export function planPointsParallel(stat: string, budget: number): Promise<{ result: PointPlan; elapsed_ms: number }> {
  return invoke<{ result: PointPlan; elapsed_ms: number }>("plan_points_parallel", { stat, budget });
}

/** Warm the gem DPS cache for a group across the pool; best effort. */
export function gemDpsParallel(groupIndex: number): Promise<{ result: unknown; elapsed_ms: number }> {
  return invoke<{ result: unknown; elapsed_ms: number }>("gem_dps_parallel", { groupIndex });
}

/** The site of a share link the app can read, or null. */
export async function buildLinkSite(url: string): Promise<string | null> {
  if (MOBALYTICS_BUILD.test(url.trim())) return "Mobalytics";
  if (isMaxrollGuideLink(url)) return "Maxroll";
  return invoke<string | null>("build_link_site", { url });
}

export function fetchBuildCode(url: string): Promise<{ site: string; code: string }> {
  return invoke<{ site: string; code: string }>("fetch_build_code", { url });
}

export interface MobalyticsVariant {
  id: string;
  name: string;
  /** The Build Planner file as the site produced it. */
  json: string;
  passives: number;
  skills: number;
}

export interface MobalyticsBuild {
  slug: string;
  url: string;
  /** A pobb.in link or a raw build code, when the author attached one. */
  pobCode: string | null;
  variants: MobalyticsVariant[];
}

const MOBALYTICS_BUILD = /^https?:\/\/(www\.)?mobalytics\.gg\/(poe|poe-2)\/(profile\/[^/?#]+\/)?builds\/[^/?#]+/i;

/** PoE1 pages carry only a PoB code, so they import as a share link. */
export function isMobalyticsLink(url: string): boolean {
  return MOBALYTICS_BUILD.exec(url.trim())?.[2] === "poe-2";
}

export function resolveMobalytics(url: string): Promise<MobalyticsBuild> {
  return invoke<MobalyticsBuild>("mobalytics_resolve", { url });
}

export function sessionInfo(): Promise<{ uncleanExit: boolean; safeMode: boolean }> {
  return invoke<{ uncleanExit: boolean; safeMode: boolean }>("session_info");
}

export type WebviewCrash = { reason: string; module: string | null };

export function takeWebviewCrash(): Promise<WebviewCrash | null> {
  return invoke<WebviewCrash | null>("take_webview_crash");
}

export function webviewRuntime(): Promise<{ version: string; old: boolean }> {
  return invoke<{ version: string; old: boolean }>("webview_runtime");
}

export function exportDiagnostics(path: string): Promise<void> {
  return invoke<void>("export_diagnostics", { path });
}

export function revealLogs(): Promise<string> {
  return invoke<string>("reveal_logs");
}

export interface LinkHandler {
  scheme: "pob" | "pob2";
  game: "poe1" | "poe2";
  owner: "redux" | "other" | "none";
  app: string | null;
}

/** Empty outside Windows, where the system decides which app opens links. */
export function linkHandlers(): Promise<LinkHandler[]> {
  return invoke<LinkHandler[]>("link_handlers");
}

export function setLinkHandler(scheme: LinkHandler["scheme"], on: boolean): Promise<LinkHandler[]> {
  return invoke<LinkHandler[]>("set_link_handler", { scheme, on });
}

export interface TrayStatus {
  available: boolean;
  tray: boolean;
  autostart: boolean;
}

export function trayStatus(): Promise<TrayStatus> {
  return invoke<TrayStatus>("tray_status");
}

export function setTray(on: boolean): Promise<TrayStatus> {
  return invoke<TrayStatus>("tray_set", { on });
}

export function setAutostart(on: boolean): Promise<TrayStatus> {
  return invoke<TrayStatus>("autostart_set", { on });
}

export interface NativeEngineStatus {
  on: boolean;
  forced: boolean;
}

export function nativeEngineStatus(): Promise<NativeEngineStatus> {
  return invoke<NativeEngineStatus>("native_engine_status");
}

export function setNativeEngine(on: boolean): Promise<NativeEngineStatus> {
  return invoke<NativeEngineStatus>("native_engine_set", { on });
}

export function setTrayLabels(show: string, quit: string): Promise<void> {
  return invoke("tray_labels", { show, quit });
}

export type GpuMode = "auto" | "on" | "shm" | "off";

export interface GraphicsOptions {
  cpu_paint: boolean;
  timer: boolean;
  x11: boolean;
  legacy_compositor: boolean;
}

export interface GpuStatus {
  mode: GpuMode;
  options: GraphicsOptions;
  auto_on: boolean;
  active: boolean;
  forced: boolean;
  trial: boolean;
  auto_trial: boolean;
  restart: boolean;
  wayland: boolean;
  skia_compositor: boolean;
}

/** Null outside Linux, where the webview always draws on the GPU. */
export function gpuStatus(): Promise<GpuStatus | null> {
  return invoke<GpuStatus | null>("gpu_status");
}

export function graphicsInfo(): Promise<[string, string][]> {
  return invoke<[string, string][]>("graphics_info");
}

export function setGraphics(mode: GpuMode, options: GraphicsOptions): Promise<GpuStatus> {
  return invoke<GpuStatus>("set_graphics", { mode, options });
}

export function endGpuTrial(keep: boolean): Promise<GpuStatus> {
  return invoke<GpuStatus>("end_gpu_trial", { keep });
}

/** Opens an http(s) link in the user's browser. */
export function openUrl(url: string): Promise<void> {
  return invoke<void>("open_link", { url });
}

export interface ReimportOptions {
  tree: boolean;
  gear: boolean;
  deleteJewels: boolean;
  deleteEquipment: boolean;
  deleteSkills: boolean;
  ignoreWeaponSwap: boolean;
}

export interface GameCharacter {
  name: string;
  realm: string;
  /** PoE2 sends an ascendancy's internal id here, such as "Witch2". */
  class: string;
  league?: string;
  level: number;
  current?: boolean;
  deleted?: boolean;
}

export interface GggAccount {
  name: string;
  /** Unix seconds. GGG ends the sign-in then, and the user has to sign in again. */
  endsAt: number;
  /** False for a sign-in made before the app asked for trade access. */
  trade: boolean;
}

export function gggAccount(): Promise<GggAccount | null> {
  return invoke<GggAccount | null>("ggg_account");
}

/** Resolves to null when the user cancelled the sign-in. */
export function gggSignIn(): Promise<GggAccount | null> {
  return invoke<GggAccount | null>("ggg_sign_in");
}

export function gggSignInCancel(): Promise<void> {
  return invoke<void>("ggg_sign_in_cancel");
}

export function gggSignOut(): Promise<void> {
  return invoke<void>("ggg_sign_out");
}

/** `realm` is ignored in PoE2. */
export function gggCharacters(realm: string): Promise<GameCharacter[]> {
  return invoke<GameCharacter[]>("ggg_characters", { realm });
}

/** The character as JSON text for `engine.importCharacter`. */
export function gggCharacter(realm: string, name: string): Promise<string> {
  return invoke<string>("ggg_character", { realm, name });
}

export function gggLinkedCharacter(): Promise<{ name: string; data: string }> {
  return invoke<{ name: string; data: string }>("ggg_linked_character");
}

export type CommunityGame = "poe1" | "poe2";
export type CommunitySort = "new" | "top" | "updated" | "match";

export interface CommunityBuild {
  slug: string;
  game: CommunityGame;
  /** The build's passive tree version, such as `0_5`; `patch_name` is its label, such as "0.5". */
  patch: string;
  patch_name: string;
  class: string;
  ascendancy: string | null;
  title: string;
  tags: string[];
  main_skill: string | null;
  weapon: string | null;
  author: string;
  votes: number;
  imports: number;
  rev: number;
  code_hash: string;
  level: number | null;
  tree_version: string | null;
  stats: { life: number | null; energy_shield: number | null; ehp: number | null; dps: number | null };
  created_at: string;
  updated_at: string;
  hidden?: boolean;
}

export type FacetKey = "main_skill" | "supports" | "skills" | "spirit" | "keystones" | "notables" | "anoints" | "uniques" | "weapon";
export const FACET_KEYS: FacetKey[] = ["main_skill", "supports", "skills", "spirit", "uniques", "keystones", "notables", "anoints", "weapon"];

export interface CommunityFacets {
  main_skill: string | null;
  weapon: string | null;
  supports: string[];
  skills: string[];
  spirit: string[];
  keystones: string[];
  notables: string[];
  anoints: string[];
  uniques: string[];
}

export interface CommunityFacetsInput {
  mainSkill: string | null;
  supports: string[];
  skills: string[];
  spirit: string[];
  keystones: { name: string; node: number | null }[];
  notables: { name: string; node: number | null }[];
  anoints: string[];
  uniques: string[];
  weapon: string | null;
}

export interface CommunityFacetCounts {
  total: number;
  totals: Partial<Record<FacetKey, number>>;
  facets: Record<FacetKey, { value: string; count: number }[]>;
}

export interface CommunitySuggestion {
  facet: FacetKey;
  value: string;
  count: number;
}

export interface CommunityDetail extends CommunityBuild {
  notes: string;
  revisions: { rev: number; code_hash: string; level: number | null; created_at: string }[];
  facets: CommunityFacets;
}

export interface CommunityMeta {
  games: Record<
    CommunityGame,
    { patches: { id: string; name: string; builds: number }[]; classes: { name: string; ascendancies: string[] }[] }
  >;
  tags: string[];
}

export interface CommunityQuery {
  game: CommunityGame;
  patch?: string;
  class?: string;
  ascendancy?: string;
  q?: string;
  tag?: string;
  author?: string;
  sort?: CommunitySort;
  page?: number;
  facets?: Partial<Record<FacetKey, string[]>>;
}

export interface CommunityDraft {
  game: CommunityGame;
  title: string;
  notes: string;
  tags: string[];
  code: string;
  facets?: CommunityFacetsInput;
}

export type CommunityChanges = Partial<Pick<CommunityDraft, "title" | "notes" | "tags" | "code" | "facets">>;

export function communityGameBuild(code: string, name: string, author?: string): Promise<{ files: GameBuildExport[] }> {
  return invoke<{ files: GameBuildExport[] }>("community_game_build", { code, name, author: author ?? null });
}

/** The label the API gives a tree version: `3_26_ruthless` is "3.26 Ruthless". */
export function communityPatchName(treeVersion: string): string {
  const [major, minor, ...variants] = treeVersion.split("_");
  const number = [major, minor].filter(Boolean).join(".");
  return [number, ...variants.map((v) => v.charAt(0).toUpperCase() + v.slice(1))].join(" ");
}

export class CommunityError extends Error {
  constructor(
    readonly code: string,
    message: string,
    readonly status: number,
    readonly slug?: string,
  ) {
    super(message);
  }
}

async function communityCall<T>(method: string, path: string, opts: { body?: unknown; auth?: boolean } = {}): Promise<T> {
  const r = await invoke<{ status: number; body: unknown }>("community_call", { method, path, body: opts.body ?? null, auth: opts.auth ?? false });
  if (r.status >= 200 && r.status < 300) return r.body as T;
  const error = (r.body as { error?: { code?: string; message?: string; slug?: string } } | null)?.error;
  throw new CommunityError(error?.code ?? "http", error?.message ?? `HTTP ${r.status}`, r.status, error?.slug);
}

function communityQuery(q: CommunityQuery): string {
  const params = new URLSearchParams();
  const { facets, ...rest } = q;
  for (const [k, v] of Object.entries(rest)) if (v !== undefined && v !== "" && v !== null) params.set(k, String(v));
  for (const [k, values] of Object.entries(facets ?? {})) for (const v of values ?? []) params.append(k, v);
  return params.toString();
}

export const communityApi = {
  meta: () => communityCall<CommunityMeta>("GET", "/v1/meta"),
  list: (q: CommunityQuery) => communityCall<{ builds: CommunityBuild[]; page: number; more: boolean }>("GET", `/v1/builds?${communityQuery(q)}`),
  facets: (q: CommunityQuery) =>
    communityCall<CommunityFacetCounts>("GET", `/v1/builds/facets?${communityQuery({ ...q, page: undefined, sort: undefined })}`),
  suggest: (game: CommunityGame, q: string) =>
    communityCall<{ suggestions: CommunitySuggestion[] }>("GET", `/v1/builds/suggest?${new URLSearchParams({ game, q })}`),
  /** `fresh` changes the URL so Cloudflare's cached copy is skipped. */
  detail: (slug: string, fresh = false) =>
    communityCall<CommunityDetail>("GET", `/v1/builds/${encodeURIComponent(slug)}${fresh ? `?v=${Date.now()}` : ""}`),
  code: (hash: string) => communityCall<string>("GET", `/v1/codes/${encodeURIComponent(hash)}`),
  publish: (draft: CommunityDraft) => communityCall<CommunityBuild>("POST", "/v1/builds", { body: draft, auth: true }),
  update: (slug: string, changes: CommunityChanges) =>
    communityCall<CommunityBuild>("PUT", `/v1/builds/${encodeURIComponent(slug)}`, { body: changes, auth: true }),
  remove: (slug: string) => communityCall<null>("DELETE", `/v1/builds/${encodeURIComponent(slug)}`, { auth: true }),
  vote: (slug: string, on: boolean) =>
    communityCall<{ voted: boolean; votes: number }>(on ? "PUT" : "DELETE", `/v1/builds/${encodeURIComponent(slug)}/vote`, { auth: true }),
  report: (slug: string, reason: string) =>
    communityCall<null>("POST", `/v1/builds/${encodeURIComponent(slug)}/reports`, { body: { reason }, auth: true }),
  imported: (slug: string) => communityCall<null>("POST", `/v1/builds/${encodeURIComponent(slug)}/imports`),
  mine: () => communityCall<{ builds: CommunityBuild[] }>("GET", "/v1/me/builds", { auth: true }),
  myVotes: () => communityCall<{ slugs: string[] }>("GET", "/v1/me/votes", { auth: true }),
};

export interface CharacterSource {
  realm?: string;
  account?: string;
}

export type GggTradeReply = { kind: "reply"; status: number; body: string } | { kind: "wait"; seconds: number };

/** Sends one request from `engine.tradeResultsStart`. On "wait", send it again after that many seconds. */
export function gggTradeRequest(url: string, body: string | null): Promise<GggTradeReply> {
  return invoke<GggTradeReply>("ggg_trade_request", { url, body });
}

export interface TradeRequest {
  id: number;
  kind: "search" | "fetch";
  url: string;
  body: string | null;
}

export interface TradeResult {
  /** Position in PoB's result list, which `tradeResultQuery` takes. */
  index: number;
  name: string;
  rarity: string | null;
  raw: string;
  amount: number;
  currency: string;
  priceType: string | null;
  whisper: string | null;
  trader: string | null;
  weight: number;
  /** Weighted mean of `stats`, in percent. */
  score: number | null;
  stats: { label: string; stat: string; change: number; weight: number }[];
}

export interface TradeLive {
  requests: TradeRequest[];
  done: boolean;
  error: string | null;
  results: TradeResult[] | null;
  /** A price sort fell back to stat value because PoB has no currency rates for the league. */
  unpriced: boolean;
  queryId: string | null;
  equipSlot: string | null;
  /** The trade site still refused the search at its smallest size. */
  refusal: "complex" | null;
  /** The search went out with only its most useful weighted stats. */
  trimmed: { used: number; total: number } | null;
  /** The trade site said that a sign-in raises its size limit, as it does for a signed-out search. */
  signInHelps: boolean;
}

export type TradeSort = "StatValue" | "StatValuePrice" | "Price" | "Weight";

export interface TradeWeight {
  stat: string;
  weightMult: number;
}

/** A slot row, or one of PoB's unique-item rows with the socket or ring its item would go in. */
export interface TradeTarget {
  slotName?: string;
  special?: string;
  nodeId?: number;
  ringSlot?: string;
}

export interface TradeRow {
  key: string;
  slot: string | null;
  label: string;
  itemName: string | null;
  itemRarity: string | null;
  special: string | null;
  needs: "socket" | "ring" | null;
  defaultNodeId?: number | null;
  defaultRingSlot?: string | null;
}

export interface TradeModFilter {
  tradeId: string;
  value?: number;
}

/** Null lists and false flags are options the open game's Path of Building does not have. */
export interface TradeOptions {
  currencies: { id: string; name: string }[];
  realms: string[];
  jewelTypes: string[];
  sorts: TradeSort[];
  runeBehaviours: string[] | null;
  anointBehaviours: string[] | null;
  eldritch: string[] | null;
  enchantModes: string[] | null;
  links: boolean;
  scourge: boolean;
  talisman: boolean;
}

export interface TradeQueryOptions extends TradeTarget {
  statWeights?: TradeWeight[];
  status?: string;
  includeCorrupted?: boolean;
  includeMirrored?: boolean;
  includeRunes?: boolean;
  maxLevel?: number;
  maxPrice?: number;
  maxPriceType?: string;
  sockets?: number;
  links?: number;
  jewelType?: string;
  runeBehaviour?: string;
  anointBehaviour?: string;
  includeEldritch?: string;
  copyEnchantMode?: string;
  includeScourge?: boolean;
  includeTalisman?: boolean;
  includeAllWEMods?: boolean;
  requiredMods?: TradeModFilter[];
  blockedMods?: TradeModFilter[];
}

export interface WeightedTradeLinkOptions {
  item_text: string;
  slot: string;
  league: string;
  max_price?: number;
  currency: string;
  realm?: "pc" | "xbox" | "sony" | "poe2";
  stat_weights?: TradeWeight[];
  status?: string;
  max_level?: number;
  sockets?: number;
  links?: number;
}

export interface SavedBuildFile {
  ok: boolean;
  path: string;
  unsaved: boolean;
  generation: number;
  rev: number;
  snapshot: { xml: string; fileModified: number | null; unsaved: boolean };
}

export interface MaxrollPobLink {
  name: string;
  /** The planner the link came from, or the guide text. */
  source: string;
  url: string;
}

export interface MaxrollPlanner {
  name: string;
  url: string;
  /** `level` is null when the author left it unset; each stage becomes a loadout. */
  builds: { name: string; level: number | null; stages: number }[];
  json: string;
}

export interface MaxrollGuide {
  title: string;
  url: string;
  links: MaxrollPobLink[];
  /** PoE2 planners, which carry their own gear, gems and tree. */
  planners: MaxrollPlanner[];
}

export function isMaxrollGuideLink(url: string): boolean {
  return /^https?:\/\/(www\.)?maxroll\.gg\/poe2?\/(build-guides|planner)\/[^/?#]+/i.test(url.trim());
}

/** A Maxroll build guide or planner, resolved to the PoB links and PoE2 planners it offers. */
export function resolveMaxroll(url: string): Promise<MaxrollGuide> {
  return invoke<MaxrollGuide>("maxroll_resolve", { url });
}

export interface SavedGameBuild {
  name: string;
  path: string;
  replaced: boolean;
}

/** Write Build Planner files flat into the game's folder (or `dir`). */
export function saveGameBuildFiles(files: { name: string; json: string }[], dir?: string): Promise<SavedGameBuild[]> {
  return invoke<SavedGameBuild[]>("save_game_build_files", { dir: dir || null, files });
}

export function renameBuild(path: string, newName: string): Promise<string> {
  return invoke<string>("rename_build", { path, newName });
}

export function duplicateBuild(path: string, newName: string): Promise<string> {
  return invoke<string>("duplicate_build", { path, newName });
}

export function moveBuild(path: string, folder: string): Promise<string> {
  return invoke<string>("move_build", { path, folder });
}

export function deleteBuild(path: string): Promise<void> {
  return invoke<void>("delete_build", { path });
}

export function createBuildFolder(folder: string): Promise<void> {
  return invoke<void>("create_build_folder", { folder });
}

export function deleteBuildFolder(folder: string): Promise<void> {
  return invoke<void>("delete_build_folder", { folder });
}

export function renameBuildFolder(folder: string, newName: string): Promise<string> {
  return invoke<string>("rename_build_folder", { folder, newName });
}

export function listBuildFolders(): Promise<string[]> {
  return invoke<string[]>("list_build_folders");
}

export interface GameBuildList {
  dir: string;
  exists: boolean;
  builds: { path: string; name: string; author: string | null; ascendancy: string | null; modified: number }[];
}

export function listGameBuilds(dir?: string): Promise<GameBuildList> {
  return invoke<GameBuildList>("list_game_builds", { dir: dir || null });
}

/** Set the name and/or author written inside a game Build Planner file; an empty author clears it. The file keeps its own name. */
export function setGameBuildMeta(path: string, meta: { name?: string; author?: string }): Promise<void> {
  return invoke<void>("set_game_build_meta", { path, name: meta.name ?? null, author: meta.author ?? null });
}

export const SHARE_SITES = ["pobb.in", "Maxroll", "poe.ninja", "poe2db.tw", "poedb.tw"] as const;
export type ShareSite = (typeof SHARE_SITES)[number];

/** The sites that host the active game's builds; the host uploads to that game's endpoints. */
export function shareSitesFor(game: "poe1" | "poe2"): readonly ShareSite[] {
  return game === "poe2" ? ["pobb.in", "Maxroll", "poe.ninja", "poe2db.tw"] : ["pobb.in", "Maxroll", "poe.ninja", "poedb.tw"];
}

/** Upload a build code to a sharing site and get the link back. */
export function shareBuildCode(site: ShareSite, code: string): Promise<{ site: string; url: string }> {
  return invoke<{ site: string; url: string }>("share_build_code", { site, code });
}

// ---------------------------------------------------------------------------
// Typed bridge methods (see crates/pob-engine/lua/bridge.lua)
// ---------------------------------------------------------------------------

export interface Points {
  used: number;
  max: number;
  ascUsed: number;
  ascMax: number;
  weaponSet1Used: number;
  weaponSet2Used: number;
  weaponSet3Used: number;
  weaponSetCount: WeaponSetCount;
  weaponSetMax: number;
  socketsUsed: number;
  requiredLevelText: string | null;
  act: string | null;
}

export interface BuildInfo {
  generation: number;
  /** A checkpoint made under another scope cannot be restored. */
  checkpointScope: number;
  name: string;
  file: string | null;
  level: number;
  levelAuto: boolean;
  classId: number;
  className: string;
  ascendClassId: number;
  ascendClassName: string | null;
  /** PoE1's alternate ascendancy; 0 and null on PoE2. */
  secondaryAscendClassId: number;
  secondaryAscendClassName: string | null;
  mainSocketGroup: number;
  treeVersion: string;
  rev: number;
  unsaved: boolean;
  findingsRev: number;
  title: string;
  points: Points;
  targetVersion: string;
  characterLinked: boolean;
}

export interface SidebarRow {
  h: number;
  lhs: string | null;
  rhs: string | null;
  breakdown: string | null;
  hasBreakdown: boolean;
  align: string | null;
  /** PoB's output key for the row (`Life`, `TotalDPS`); null for spacers and PoB's own headings. */
  stat: string | null;
  actor: "player" | "minion" | null;
  /** Raw numeric value from PoB's mainOutput (or Minion output), independent of display separators. */
  value?: number | null;
}

export type BreakdownLink = { row: number; col: string; itemId?: number; slot?: string | null; nodeId?: number };

export type BreakdownSection =
  | { type: "text"; size: number; lines: string[] }
  | { type: "table"; label: string | null; footer: string | null; cols: { label: string; key: string; right: boolean }[]; rows: Record<string, string>[]; links?: BreakdownLink[] }
  | { type: "radius"; radius: number };

export interface CalcCell {
  index: number;
  text: string;
  hasBreakdown: boolean;
}

export interface CalcRow {
  index: number;
  label: string | null;
  /** PoB draws wide tables (the per-damage-type rows) at 12px instead of 16. */
  textSize: number | null;
  cells: CalcCell[];
}

export interface CalcSubSection {
  index: number;
  label: string;
  extra: string | null;
  /** PoB's fixed value-column width for tables; null means one column that takes the rest. */
  colWidth: number | null;
  rows: CalcRow[];
}

export interface CalcSection {
  index: number;
  id: string;
  label: string | null;
  group: number | null;
  colour: string | null;
  enabled: boolean;
  subSections: CalcSubSection[];
}

export interface CalcSkillSelection {
  group: number | null;
  groups: { index: number; label: string }[];
  activeSkill: number | null;
  activeSkills: { index: number; label: string }[];
  hasMinion: boolean;
}

export interface CalcEffect {
  name: string;
  artName: string;
  kind: "buff" | "debuff";
  count: number | null;
}

export interface NotCounted {
  count: number;
  items: { slot: string; name: string; lines: string[] }[];
  nodes: { id: number; name: string | null; lines: string[]; choose?: boolean }[];
}

export interface BossEntry {
  id: string;
  name: string;
  area: string;
  act: number;
  level: number;
  pinnacle: boolean;
  content: string | null;
  armour: number;
  evasion: number;
  fire: number;
  cold: number;
  lightning: number;
  chaos: number;
}

export interface BossLibrary {
  version: string | null;
  bosses: BossEntry[];
}

export interface SidebarEnemy {
  boss: string;
  /** The library boss the enemy settings still match, if any. */
  monster: { id: string; name: string; area: string; act: number; pinnacle: boolean; content: string | null } | null;
  hasMonsters: boolean;
  /** The act whose bosses the picker offers first; 10 is the endgame. */
  act: number | null;
  level: number;
  penalty: number;
  bosses: { val: string; label: string }[];
  penalties: { val: number; label: string }[];
  /** Set when the character's level falls in the campaign. */
  campaign: { act: number; penalty: number } | null;
}

export interface Sidebar {
  rows: SidebarRow[];
  warnings: string[];
  notCounted?: NotCounted;
  enemy?: SidebarEnemy;
  rev: number;
}

export interface CoinSlot {
  slot: string;
  shown: boolean;
  itemId: number;
  name: string | null;
  rarity: string | null;
}

export interface SocketedJewel {
  nodeId: number;
  itemId: number;
  name: string;
  title: string | null;
  baseName: string | null;
  rarity: string | null;
  radiusIndex: number | null;
  radiusLabel: string | null;
  /** Legion of a timeless-style jewel (vaal, karui, ...), which picks its ring art. */
  conqueror: string | null;
  /** From Nothing and Impossible Escape: the keystone node ids the radius follows, instead of the socket. */
  radiusKeystones: number[] | null;
}

export interface NodeOverride {
  name: string | null;
  icon: string | null;
  /** Glow drawn under the node (a tattoo's, or a mastery's chosen effect). */
  effect: string | null;
  stats: string[];
  overlay: { alloc: string; path: string; unalloc: string } | null;
}

export interface PathStep {
  id: number;
  level: number;
  set: number;
  remove: boolean;
  ascendancy: boolean;
}

/** The order the open tree's passives are taken in; `base` nodes cost nothing and are always there. */
export interface LevellingPath {
  steps: PathStep[];
  base: number[];
  lastLevel: number;
}

export interface TreeState {
  hasPath: boolean;
  treeVersion: string;
  classId: number;
  className: string;
  ascendClassId: number;
  ascendClassName: string | null;
  allocatedNodes: number[];
  allocatedNodeCount: number;
  /** Nodes an item allocates (anoints, Megalomaniac); PoB draws them as allocated. */
  grantedNodes: { id: number; source: string | null; rarity: string | null; slot: string | null }[];
  /** Per node id, the stat lines PoB cannot calculate. */
  unsupported?: Record<string, string[]>;
  weaponSet1Nodes: number[];
  weaponSet2Nodes: number[];
  weaponSet3Nodes: number[];
  weaponSetCount: WeaponSetCount;
  /** Counts weapon-set nodes too; use passivePointsSpent against a point budget. */
  pointsUsed: number;
  /** What PoB charges the budget: main-tree nodes plus the largest weapon set. */
  passivePointsSpent: number;
  mainTreePointsUsed: number;
  ascendancyPointsUsed: number;
  secondaryAscendancyPointsUsed: number;
  jewelSocketsUsed: number;
  weaponSet1PointsUsed: number;
  weaponSet2PointsUsed: number;
  weaponSet3PointsUsed: number;
  weaponSetPointsAvailablePerSet: number;
  characterLevel: number;
  pointsFromLevels: number;
  /** Quest points depend on campaign progress, not level, so the budget is a range. */
  questPointsMin: number;
  questPointsMax: number;
  extraPoints: number;
  pointsAvailableMin: number;
  pointsAvailableMax: number;
  ascendancyPointsAvailable: number;
  /** Nodes whose live content differs from tree.json (switched attributes, ascendancy variants). */
  overrides: Record<string, NodeOverride>;
  /** Nodes PoB does not draw: another option of their multiple-choice node is picked (the Master at Arms Warbands), or the nodes that unlock them are not all allocated (Oracle's Unseen Path, secret notables such as The Hollowkeeper). */
  hiddenNodes: number[];
  sockets: SocketedJewel[];
  /** Radius indexes drawn around every allocated keystone (Oracle's Entwined Realities). */
  keystoneRadii: number[];
  /** PoB's Prospero's Coin slots; `shown` once Prospero's Blade lets coins be equipped. */
  coins: CoinSlot[];
  /** PoE1 cluster jewel subgraph nodes, generated by PoB from the socketed jewel. */
  dynamicNodes: DynamicNode[];
  /** One per cluster subgraph: its centre and the orbits in use, for the ring art. */
  dynamicGroups: DynamicGroup[];
  rev: number;
}

export interface DynamicGroup {
  x: number;
  y: number;
  orbits: number[];
}

export interface DynamicNode {
  id: number;
  name: string | null;
  type: string | null;
  stats: string[];
  x: number;
  y: number;
  icon: string | null;
  links: number[];
  expansion: boolean;
  allocated: boolean;
}

export interface MasteryEffect {
  effect: number;
  stats: string[];
  /** Node id of another mastery that already holds this effect, if any. */
  takenBy: number | null;
}

export interface NodeOption {
  effect: number;
  name: string | null;
  stats: string[];
}

export interface TreeClickResult extends Partial<TreeState> {
  needsConfirm?: "class_change";
  needsAttribute?: boolean;
  /** A 1.0 multiple-choice node needs one of its options picked before it can be allocated. */
  needsOption?: boolean;
  options?: NodeOption[];
  /** PoE1: the mastery needs an effect chosen before it can be allocated. */
  needsMastery?: boolean;
  name?: string | null;
  effects?: MasteryEffect[];
  selected?: number | null;
  className?: string;
  ascendClassName?: string | null;
  id?: number;
  /** Why the click was refused in this weapon set mode; nothing changed. */
  blocked?: string;
}

export interface NodeInfo extends Record<string, unknown> {
  id: number;
  name: string | null;
  stats: string[];
  masteryEffects: MasteryEffect[];
  masterySelected: number | null;
  options: NodeOption[];
  optionSelected: number | null;
}

export type WeaponSet = 1 | 2 | 3;
/** Set III exists only with an additional weapon set, such as Master at Arms' Manifold Master. */
export type WeaponSetCount = 2 | 3;
/** Where a tree click allocates: 0 is the main tree, 1 to 3 are the weapon sets. */
export type WeaponSetMode = 0 | WeaponSet;

export interface HoverInfo {
  id: number;
  allocated: boolean;
  path: number[];
  depends: number[];
  cost?: number;
  blocked: string | null;
  /** Hidden nodes this hover shows (Oracle's Unseen Path while The Unseen Path is unallocated). */
  reveal?: number[];
}

export interface NodeCompare {
  id: number;
  allocated: boolean;
  granted: boolean;
  pathCount: number;
  changes: number;
  lines: (TooltipLine & { head?: boolean })[];
  rev: number;
}

export interface SpecInfo {
  index: number;
  title: string;
  className: string;
  ascendClassName: string | null;
  pointsUsed: number;
  treeVersion: string;
  active: boolean;
}

export interface SpecCompare {
  index: number;
  active: boolean;
  points: number;
  sockets: number;
  gold: number | null;
  refund: number;
  refundAscendancy: number;
  lines: (TooltipLine & { head?: boolean })[];
  rev: number;
}

export interface JewelRadius {
  inner: number;
  outer: number;
  color: string;
  label: string;
}

export interface PowerStat {
  stat: string | null;
  label: string;
}

export interface NodePower {
  s: number | null;
  o: number | null;
  d: number | null;
  p: number | null;
  dist: number | null;
}

export interface PowerReportRow {
  id: number;
  name: string;
  power: number;
  powerStr: string;
  pathPower: number;
  pathPowerStr: string;
  allocated: boolean;
  pathDist: number | null;
  type: string | null;
}

export interface TreePower {
  stat: string | null;
  label: string;
  base: number | null;
  nodes: Record<string, NodePower>;
  max: { singleStat: number; offence: number; defence: number; offencePerPoint: number; defencePerPoint: number };
  report: PowerReportRow[];
  ms: number;
  rev: number;
}

export interface ClassInfo {
  id: number;
  name: string;
  ascendancies: { id: number; name: string; internalId?: string | null }[];
  str: number | null;
  dex: number | null;
  int: number | null;
}

export interface ClassChangeCheck {
  classId: number;
  used: number;
  ascUsed: number;
  connected: boolean;
  pathNodes: number | null;
}

export interface GemInfo {
  index: number;
  /** Place in the open skill set's pickup order. */
  pickup: number | null;
  nameSpec: string | null;
  name: string | null;
  gemId: string | null;
  skillId: string | null;
  level: number | null;
  /** An item's skill held below the level the item grants by the character's level or attributes. */
  levelCap?: { grants: number; needs: { stat: "level" | "Str" | "Dex" | "Int"; need: number; have: number }[] } | null;
  maxLevel: number;
  quality: number | null;
  enabled: boolean;
  support: boolean;
  /** PoB colour escape for the gem name (Str/Dex/Int). */
  color: string | null;
  /** Physical socket colour from PoB's gem data. */
  socketColour?: string | null;
  count: number | null;
  countable: boolean;
  /** PoE1 Vaal gems: the Vaal skill and its base skill, each switched on or off on its own. */
  globalEffects?: { index: 1 | 2; name: string; enabled: boolean }[] | null;
  corrupted?: boolean;
  corruptLevel?: number;
  /** PoE2 active skill gems the player socketed; PoE1 has no per-gem corruption. */
  corruptible?: boolean;
  errMsg: string | null;
  /** Set when the game hands the skill out (a weapon's default attack, Raise Shield, a unique's skill): says what it comes with. */
  granted: string | null;
}

/** Where an item-, node- or mechanic-granted socket group, or a weapon's default attack, comes from. */
export interface GrantedBy {
  kind: "item" | "node" | "mechanic" | "attack";
  item: string | null;
  node: string | null;
  slot: string | null;
  source: string;
  sources: GrantSource[] | null;
}

export interface GrantSource {
  name: string;
  kind: "item" | "node" | "skill" | "other";
  rarity: string | null;
}

/** One skill granted by a socket group; selector fields only on the chosen one. */
export interface SkillEntry {
  index: number;
  name: string;
  parts?: { name: string; stages: boolean }[];
  part?: number;
  statSets?: string[];
  statSet?: number;
  hasStages?: boolean;
  stageCount?: number;
  hasMines?: boolean;
  mineCount?: number | null;
  minions?: { id: string; name: string }[];
  minion?: string | null;
  /** Set for skills whose minion wears an item set (Animate Guardian, Animate Weapon); replaces `minions`. */
  minionItemSets?: { id: number; title: string }[];
  minionItemSet?: number | null;
  /** Set when this skill picks its minion from the player's library, so the library button belongs here. */
  minionLibrary?: "spectre" | "beast";
  minionSkills?: string[];
  minionSkill?: number;
  /** Skills PoB lets trigger this one, by granted effect id; only on the build's main skill. */
  triggerSources?: { id: string; name: string }[];
  triggerSource?: string | null;
}

export interface SkillChoiceDamage {
  index: number;
  damage: number;
  /** True when PoB shows this choice's average damage because it has no DPS. */
  perHit: boolean;
}

export interface SocketGroup {
  index: number;
  label: string | null;
  displayLabel: string | null;
  enabled: boolean;
  includeInFullDPS: boolean;
  slot: string | null;
  /** False when the group sits in the inactive weapon set, which PoB skips. */
  slotEnabled: boolean;
  /** PoE1: the socket line of the item in `slot`; null in PoE2, for granted groups, or with no item there. */
  itemSockets: { text: string | null; socketable: boolean; canOptimise: boolean } | null;
  /** PoE1: the item's imbued support as it applies to this group; null in PoE2 and for granted groups. */
  imbued: { name: string | null; gemId: string | null; color: string | null; editable: boolean } | null;
  source: string | null;
  /** How many copies of an item-granted group apply; null when the player socketed it. */
  groupCount: number | null;
  grantedBy: GrantedBy | null;
  /** On an item's copy of a skill: the socketed group that carries the same skill and its supports. */
  duplicateOf?: number;
  /** On a socketed group: the item's support-less copy of the same skill. */
  grantedCopy?: number;
  mercenary: boolean;
  /** PoE2: the weapon sets the skill is used in. `lock` says what fixes them: the weapon that grants it, or Spirit it reserves. */
  weaponSets: { sets: { set: number; on: boolean; usable: boolean }[]; lock: "item" | "spirit" | null } | null;
  /** PoE2: the Shapeshift forms' attacks a Talisman's default attack can be; null for every other group. */
  attackForms: { skillId: string; name: string; on: boolean }[] | null;
  mainActiveSkill: number | null;
  gems: GemInfo[];
  skills: SkillEntry[];
  isMainSkill: boolean;
}

export interface SkillSetInfo {
  id: number;
  title: string;
  active: boolean;
}

export interface Skills {
  socketGroups: SocketGroup[];
  mainSocketGroup: number | null;
  skillSets: SkillSetInfo[];
  activeSkillSet: number | null;
  /** PoE1: PoB's "Socketed in" choices with the item equipped in each; null in PoE2. */
  socketSlots: { slot: string; label: string; item: string | null }[] | null;
  /** The main skill each weapon set switches to; null when the build uses one set. */
  weaponSetMains: { active: WeaponSet; sets: { set: WeaponSet; group: number | null }[] } | null;
}

export interface GemSearchRow {
  gemId: string;
  name: string;
  support: boolean;
  valid: boolean;
  color: string;
  tags: string | null;
  family: string | null;
  gemType: string | null;
  maxLevel: number;
  tier: number | null;
  /** The item that cuts this gem, by its English name; null when nothing does, and always in PoE1. */
  uncut: string | null;
  lineage: boolean;
  legacy: boolean;
  dps?: number;
  dpsDiff?: number;
}

export interface SkillsOptions {
  defaultGemLevel: string;
  defaultGemQuality: number;
  sortGemsByDPS: boolean;
  sortGemsByDPSField: string;
  showSupportGemTypes: string;
  showLegacyGems: boolean;
  /** What the two dropdowns may be set to, straight from PoB's own lists. */
  sortFields: string[];
  supportTypes: string[];
}

/** Which buffs the Calcs tab assumes; the sidebar is always EFFECTIVE. */
export interface CalcMode {
  mode: string;
  modes: string[];
}

export interface TooltipLine {
  size: number;
  text: string;
  center: boolean;
  sep: boolean;
  /** "FONTIN SC" on the lines PoB draws in the game font. */
  font: string | null;
}

/** Rarity art PoB frames a tooltip with; null for plain tooltips. */
export type TooltipHeader = "UNIQUE" | "RARE" | "MAGIC" | "NORMAL" | "RELIC" | "GEM" | null;

export interface Tooltip {
  lines: TooltipLine[];
  header: TooltipHeader;
  runic: boolean;
  uniqueGem: boolean;
  itemArt?: { game: "poe1" | "poe2"; name: string | null; baseName: string | null; rarity: string | null };
}

export type GemKind = "skill" | "spirit" | "support";

export interface GemName {
  name: string;
  gemId: string;
  kind: GemKind;
}


export interface SkillRow {
  group: number;
  skill: string;
  press: "active" | "persistent" | "trigger" | "meta" | "granted";
  supports: number;
  enabled: boolean;
  main: boolean;
}

export interface BuildSummary {
  characterLevel: number;
  className: string;
  ascendancyName: string | null;
  mainSkill: string | null;
  mainSkillGroup: number;
  mainSkillSupports: number;
  activeSkills: number;
  persistentSkills: number;
  triggerSkills: number;
  metaSkills: number;
  skills: SkillRow[];
  pointsUsed: number;
  /** What PoB charges the budget: main-tree nodes plus the larger weapon set. */
  passivePointsSpent: number;
  extraPoints: number;
  pointsAvailableMin: number;
  pointsAvailableMax: number;
  ascendancyPointsUsed: number;
  jewelSocketsUsed: number;
  weaponSetPointsUsed: number;
  life: number;
  energyShield: number;
  mana: number;
  spirit: number;
  spiritReserved: number;
  spiritUnreserved: number;
  charmLimit: number;
  emptyCharms: number;
  charmsEquipped: number;
  charmsActive: number;
  fireResist: number;
  coldResist: number;
  lightningResist: number;
  chaosResist: number;
  str: number;
  dex: number;
  int: number;
  movementSpeedMod: number;
  totalDPS: number;
  keystones: string[];
  keystoneRules: string[];
  identity: BuildIdentity | null;
}

export interface BuildConstraints {
  deadStats: string[];
  valuedStats: string[];
  slotConstraints: { slot: string; rule: string }[];
  antiSynergies: { id: string; severity: "high" | "medium" | "low"; message: string; fix: string }[];
  blindSpots: string[];
}

export interface BuildIdentity {
  pool: "life" | "es" | "life+es" | "mana";
  lowLife: boolean;
  manaFirst: number;
  esToMana: number;
  defence: string | null;
  evadeChance: number;
  armourReduction: number;
  region: string | null;
  avoidance: ("block" | "deflect" | "suppress")[];
  stacks: {
    stat: "Str" | "Dex" | "Int" | "Mana" | "Life" | "EnergyShield" | "Armour" | "Evasion" | "Accuracy";
    have: number;
    need: number | null;
    damage: number;
  }[];
  damage: { kind: "attack" | "spell" | "minion" | "other"; overTime: boolean; element: string | null; crit: boolean };
  tags: string[];
  rules: string[];
  constraints?: BuildConstraints;
}

export interface SanityFinding {
  id: string;
  severity: "high" | "medium" | "low";
  area: string;
  message: string;
  fix: string | null;
  ignored: boolean;
}

export type OverviewColumnId = "offence" | "resources" | "resists" | "defences";
export type OverviewColumns = Record<OverviewColumnId, string[] | null>;
export interface OverviewStatEntry {
  key: string;
  label: string;
  fmt: string;
  pc: boolean;
  mod: boolean;
  minion: boolean;
}

export interface SanityCheck {
  findings: SanityFinding[];
  high: number;
  medium: number;
  low: number;
  ignored: number;
}

export type GearDpsStat = "CombinedDPS" | "FullDPS" | "AverageDamage" | "TotalDot";
export type GearDefenceProfile =
  | "auto"
  | "any"
  | "Armour"
  | "Evasion"
  | "Energy Shield"
  | "Armour/Evasion"
  | "Armour/Energy Shield"
  | "Evasion/Energy Shield";

export interface GearOptParams {
  preset?: "balanced" | "defence" | "damage";
  weights?: { dps: number; life: number; ehp: number };
  dpsStat?: GearDpsStat;
  slots?: string[];
  itemLevel?: number;
  range?: number;
  resist?: number;
  chaos?: number;
  moveSpeed?: number;
  maxEhpDrop?: number | false | null;
  defenceProfile?: GearDefenceProfile;
  replaceUniques?: boolean;
  keepAttributes?: boolean;
  keepSpirit?: boolean;
  capSuppression?: boolean;
  requireMods?: string[];
  blockMods?: string[];
  titlePrefix?: string;
}

export interface OptStep<P> {
  done: boolean;
  /** Another build opened or a character was imported, so the run ended without a result. */
  cancelled?: boolean;
  progress: P;
}

export interface GearOptProgress {
  done: number;
  total: number;
  slot: string | null;
  note: string;
}

export type GearOptStats = Record<string, number>;

export interface GearProposal {
  slot: string;
  base: string;
  type: string;
  title: string;
  replaces: string | null;
  baseReason: string | null;
  implicit: string | null;
  carried: string[];
  lookFor: string[];
  runes: string[];
  affixes: { slot: "Prefix" | "Suffix"; group: string; modId: string; text: string }[];
  mods: string[];
  requirements: { level: number | null; str: number | null; dex: number | null; int: number | null };
  raw: string;
  evaluations: number;
  output: GearOptStats;
  delta: GearOptStats;
}

export interface GearOptResult {
  preset: string;
  dpsStat?: GearDpsStat;
  weights: { dps: number; life: number; ehp: number };
  itemLevel: number;
  range: number;
  slots: string[];
  before: GearOptStats;
  after: GearOptStats;
  delta: GearOptStats;
  proposals: GearProposal[];
  skipped: { slot: string; reason: string }[];
  unmatchedMods: string[];
  ms: number;
}

export type SkillOptMetric =
  | "CombinedDPS"
  | "FullDPS"
  | "TotalDPS"
  | "AverageDamage"
  | "TotalDot"
  | "BleedDPS"
  | "IgniteDPS"
  | "TotalPoisonDPS"
  | "TotalEHP";

export type SkillOptSupportTypes = "ALL" | "NORMAL" | "LINEAGE" | "EXCEPTIONAL";
export type SkillOptLevelMode = "match" | "default" | "max";

export interface SkillOptParams {
  groups?: number[];
  metric?: SkillOptMetric;
  supportTypes?: SkillOptSupportTypes;
  includeLegacy?: boolean;
  gemLevelMode?: SkillOptLevelMode;
  locked?: string[];
  respectAttributes?: boolean;
  keepSustainable?: boolean;
  maxCostIncreasePct?: number | null;
  minGainPct?: number;
  preserveUtility?: boolean;
  passes?: number;
  topK?: number;
}

export interface SkillOptProgress {
  done: number;
  total: number;
  group: string | null;
  note: string;
}

export interface SkillOptCandidate {
  gemId: string;
  name: string;
  level: number;
  quality: number;
  special: boolean;
  tags: string | null;
  description: string;
  metricValue: number;
  metricDelta: number;
  metricPct: number;
  dpsDelta: number;
  ehpDelta: number;
  manaCostDelta: number;
  lifeCostDelta: number;
  spiritReservedDelta: number;
}

export interface SkillOptSwap {
  id: string;
  groupIndex: number;
  groupLabel: string;
  gemIndex: number;
  fromGemId: string | null;
  fromName: string;
  fromLevel: number;
  fromQuality: number;
  fromTags: string | null;
  fromDescription: string;
  fromUnsupported: string | null;
  fromRole?: string | null;
  utilityWarning?: string | null;
  to: SkillOptCandidate;
  alternatives: SkillOptCandidate[];
}

export interface SkillOptPreserved {
  id: string;
  groupIndex: number;
  groupLabel: string;
  gemIndex: number;
  gemId: string | null;
  name: string;
  role: string;
  reason: string;
}

export interface SkillOptHeadline {
  metric: number;
  CombinedDPS: number;
  FullDPS: number;
  TotalEHP: number;
  ManaCost: number;
  LifeCost: number;
  SpiritReserved: number;
  SpiritUnreserved: number;
}

export interface SkillOptGroupReport {
  groupIndex: number;
  label: string;
  before: SkillOptHeadline;
  after: SkillOptHeadline;
  metricDelta: number;
  metricPct: number;
  evaluations: number;
  swaps: SkillOptSwap[];
  preserved?: SkillOptPreserved[];
}

export interface SkillOptResult {
  metric: SkillOptMetric;
  supportTypes: SkillOptSupportTypes;
  gemLevelMode: SkillOptLevelMode;
  groups: SkillOptGroupReport[];
  swaps: SkillOptSwap[];
  preserved?: SkillOptPreserved[];
  skipped: { groupIndex: number; label: string; reason: string }[];
  evaluations: number;
  ms: number;
}

export interface SkillSwapApply {
  groupIndex: number;
  gemIndex: number;
  gemId: string;
  level?: number;
  quality?: number;
}

export type ItemDbName = "unique" | "rare" | "viscera";

export interface SlotInfo {
  slot: string;
  label: string | null;
  itemId: number;
  itemName: string | null;
  itemRarity: string | null;
  nodeId: number | null;
  weaponSet: number | null;
  group?: "wickerman" | null;
  shown: boolean;
  inactive: boolean;
  /** Flask and charm slots only: PoB applies the item's effect only while this is true. */
  active: boolean | null;
}

export interface SquireSlot extends SlotInfo {
  /** Items in the build that fit this slot and that the character does not wear. */
  options: number[];
}

export type SquireStatKey =
  | "Life" | "Toughness" | "EnergyShield" | "Armour" | "Evasion" | "BlockChance"
  | "FireResist" | "ColdResist" | "LightningResist" | "ChaosResist"
  | "Str" | "Dex" | "Int"
  | "TotalDPS" | "CombinedDPS" | "AverageDamage" | "Speed" | "CritChance" | "HitChance";

export interface SquireState {
  present: boolean;
  group: number | null;
  level: number | null;
  grantedBy: GrantedBy | null;
  slots: SquireSlot[];
  itemSet: { id: number; title: string } | null;
  isMainSkill: boolean;
  /** Only while Summon Squire is the main skill; `problem` is PoB's reason that no socketed skill works. */
  stats: (Record<SquireStatKey, number | null> & { level: number; skill: string | null; problem: string | null }) | null;
}

export interface MercenarySlot extends SquireSlot {
  /** Abyssal sockets: the slot whose item holds them. */
  parent: string | null;
  /** Why the Mercenary does not use the item in this slot. */
  ignored: string | null;
  /** Items that would fit this slot but that the character wears. */
  worn: number[];
}

export interface MercenaryGem {
  index: number;
  gemId: string | null;
  name: string | null;
  support: boolean;
  errMsg: string | null;
}

export interface MercenaryGroup {
  index: number;
  enabled: boolean;
  isMainSkill: boolean;
  /** False when the chosen Mercenary type cannot use the group's skill. */
  usable: boolean;
  gems: MercenaryGem[];
  supportOptions: { gemId: string; name: string }[];
}

export type MercenaryStatKey =
  | "Life" | "EnergyShield" | "Mana" | "Armour" | "Evasion"
  | "FireResist" | "ColdResist" | "LightningResist" | "ChaosResist"
  | "TotalDPS" | "CombinedDPS" | "Speed" | "CritChance" | "HitChance";

export interface MercenaryState {
  available: boolean;
  active: boolean;
  sourceGroup: number | null;
  grantedBy: GrantedBy | null;
  type: string | null;
  types: { id: string; name: string }[];
  level: number | null;
  effectiveLevel: number | null;
  itemSet: { id: number; title: string } | null;
  /** The sets it can wear: never one a character uses. */
  itemSets: { id: number; title: string }[];
  /** Only while the character has the Mercenary's set open. */
  sharesItemSet: boolean;
  uniqueSlots: string[];
  slots: MercenarySlot[];
  skills: { gemId: string; name: string; primary: boolean; added: boolean }[];
  groups: MercenaryGroup[];
  /** Only while one of the Mercenary's skills is the main skill. */
  stats: (Record<MercenaryStatKey, number | null> & { skill: string | null }) | null;
  warnings: string[];
}

export interface SlotsResponse {
  slots: SlotInfo[];
  activeItemSet: number;
  weaponSet: WeaponSet;
  weaponSetCount: WeaponSetCount;
}

export interface ItemInfo {
  id: number;
  name: string;
  title: string | null;
  baseName: string | null;
  type: string | null;
  rarity: string | null;
  raw: string;
  corrupted: boolean;
  quality: number | null;
  itemLevel: number | null;
  primarySlot: string | null;
  compatibleSlots: string[];
  equippedSlot: string | null;
  sockets?: ItemSocket[];
  runes?: string[];
}

export interface ItemDbRow {
  name: string;
  rarity: string | null;
  type: string;
  baseName: string | null;
  slot: string | null;
  league: string | null;
  implicits: string[];
  /** Mod lines at the item's current variant selection. */
  mods: string[];
  variants: number;
  /** How many variants the item takes at once (a Megalomaniac takes 3 notables). */
  variantPicks: number;
  /** The first variant names, at most 40. */
  variantNames: string[];
  selectedVariants: string[];
  upgrade: boolean;
}

export interface JewelSocketRow {
  socket: string;
  slot: string;
  nodeId: number;
  item: string | null;
  itemRarity: string | null;
  sinister: boolean;
}

export interface JewelSuggestion {
  name: string;
  item: string;
  base: string | null;
  /** "Socket #n" for a radius jewel, "any" otherwise, "n sockets" for a stack. */
  socket: string;
  slot: string | null;
  replaces: string | null;
  variants: string[];
  mods: string[];
  delta: Record<string, number>;
  score: number;
  raw: string;
  copies?: number;
  note?: string;
  alternatives?: { variants: string[]; score: number; delta: Record<string, number> }[];
}

export interface JewelSuggestions {
  summary: string;
  preset?: string;
  range?: number;
  sockets: JewelSocketRow[];
  baseline?: { Life: number; TotalEHP: number; CombinedDPS: number; Armour: number };
  suggestions: JewelSuggestion[];
  notScored: { name: string; reason: string; mods: string[] }[];
  errors: { name: string; error: string }[];
  evaluations: number;
  ms?: number;
}

export interface JewelSuggestParams {
  preset?: "balanced" | "defence" | "damage";
  sockets?: string[];
  names?: string[];
  range?: number;
  limit?: number;
}

export interface ClusterSuggestion {
  base: string;
  size: number;
  enchant: string;
  enchantText: string[];
  alsoEnchants: string[];
  notables: string[];
  socket: number;
  slot: string;
  socketAllocated: boolean;
  points: number;
  score: number;
  perPoint: number;
  delta: Record<string, number>;
  raw: string;
  nodes: number[];
}

export interface ClusterSuggestions {
  summary: string;
  before?: GearOptStats;
  suggestions: ClusterSuggestion[];
  sockets: { id: number; slot: string; size: number; allocated: boolean; points: number }[];
  errors?: string[];
  evaluations: number;
  ms: number;
}

export interface ItemSetInfo {
  id: number;
  title: string;
  active: boolean;
}

export interface CraftBase {
  id: string;
  name: string;
  label: string | null;
  subType: string | null;
}

export interface AffixSeries {
  id: string;
  label: string;
  modIds: string[];
}

export interface AffixSlot {
  index: number;
  modId: string;
  range?: number | null;
  rangeIsTable: boolean;
  label: string | null;
  value: string | null;
  affix: string | null;
  options: AffixSeries[];
  rolls: { seriesId: string; tiers: AffixRollTier[] } | null;
}

export interface AffixRollStep {
  position: number;
  range: number;
  value: string;
}

export interface AffixRollTier {
  modId: string;
  affix: string | null;
  tier: number;
  flipped: boolean;
  steps: AffixRollStep[];
}

export interface ItemAffixes {
  crafted: boolean;
  affixLimit?: number;
  prefixes: AffixSlot[];
  suffixes: AffixSlot[];
}

export interface ItemRegexTier {
  modId: string;
  tier: number;
  affix: string;
  level: number;
  lines: string[];
}

export interface ItemRegexSource {
  id: string;
  label: string;
}

export interface ItemRegexFamily {
  id: string;
  affixType: "Prefix" | "Suffix" | "Implicit";
  source: string;
  group: string;
  template: string;
  lines: string[];
  tags: string[];
  tiers: ItemRegexTier[];
}

export interface ItemRegexEquippedMod {
  line: string;
  familyId: string | null;
  modId: string | null;
  tier: number | null;
  values: number[];
}

export interface ItemRegexPool {
  game: "poe1" | "poe2";
  baseName: string;
  baseId: string;
  itemType: string;
  itemClass: string;
  itemLevel: number;
  magicOnly: boolean;
  availableSources: ItemRegexSource[];
  activeSources: string[];
  implicits: string[];
  families: ItemRegexFamily[];
  equipped: {
    itemId: number;
    name: string;
    rarity: string;
    baseName: string;
    itemLevel: number | null;
    raw: string;
    mods: ItemRegexEquippedMod[];
  } | null;
}

export interface RuneOption {
  name: string;
  label: string | null;
  lines: string[];
  req: number | null;
  type: string | null;
  limit: number | null;
}

export interface ItemRunes {
  socketCount: number;
  runes: string[];
  options: RuneOption[];
}

export interface BodyRuneSlot {
  slot: string;
  gear: string;
  index: number;
  rune: string;
  options: { name: string; lines: string[] }[];
}

export type ItemTarget = { itemId: number; raw?: never; generation?: number } | { raw: string; itemId?: never; generation: number };
export type ItemCustomizationEdit =
  | { operation: "props"; quality?: number; itemLevel?: number; corrupted?: boolean; catalyst?: number; catalystQuality?: number }
  | { operation: "affix"; table: "prefixes" | "suffixes"; index: number; modId: string; range?: number }
  | { operation: "affix"; table: "prefixes" | "suffixes"; index: number; seriesId: string; relativePosition: number }
  | { operation: "rune"; index: number; name: string }
  | { operation: "variant"; pick: number; value: number }
  | { operation: "shape"; influences?: string[]; sockets?: ItemSocket[]; clusterSkill?: string; clusterNodeCount?: number }
  | { operation: "crucible"; selected: string[] }
  | { operation: "enchant"; line?: string; remove?: boolean; slot: number; skill?: string; source?: string }
  | { operation: "anoint"; nodeId: number | null; slot: number }
  | { operation: "corruption"; modIds?: string[]; ranges?: { index: number; value: number }[] }
  | { operation: "sanctify"; rolls?: { section: string; index: number; value: number }[]; remove?: boolean }
  | { operation: "base"; value: number }
  | { operation: "vaal_modifier"; modId: string; replaces?: number }
  | { operation: "normalize" }
  | { operation: "copy_anoints" | "copy_augments"; sourceSlot?: string }
  | { operation: "rune_sockets"; count: number }
  | { operation: "add_modifier"; text?: string; source?: string; modId?: string; label?: string; implicit?: boolean }
  | { operation: "modifier"; section: string; index: number; text?: string; disabled?: boolean; remove?: boolean; range?: number };

export interface ItemCustomization {
  shape: ItemShape;
  crucible: ItemCrucible;
  anoints: AnointInfo;
  corruptions: CorruptionInfo;
  sanctify: SanctifyInfo;
  vaalModifiers: boolean;
  enchantable: boolean;
  raw: string;
  quality: number;
  canQuality: boolean;
  itemLevel: number;
  corrupted: boolean;
  runeSocketLimit: number;
  canCopyAnoints: boolean;
  canCopyAugments: boolean;
  /** PoB's "Add modifier" sources for the item, without Custom. */
  modifierSources: { id: string; label: string }[];
  /** PoB's "Add Implicit" sources, without Custom; null when PoB offers no Add Implicit for the item. */
  implicitSources: { id: string; label: string }[] | null;
  affixes: ItemAffixes;
  runes: ItemRunes;
  variants: ItemVariants;
  catalyst: { usable: boolean; names: string[]; catalyst: number; quality: number };
  modifiers: { section: string; index: number; text: string; disabled: boolean; range?: number | null; parsed: boolean }[];
}

export interface ConfigOption {
  var: string;
  label: string | null;
  type: "check" | "count" | "list" | "text" | "integer" | string | null;
  section: string | null;
  group: string | null;
  tooltip: string | null;
  defaultState: unknown;
  list?: { val: unknown; label: string }[];
  ifSkill: unknown;
  ifFlag: unknown;
  ifCond: unknown;
  ifMod: unknown;
}

export interface ConfigState {
  config: Record<string, unknown>;
  placeholder: Record<string, unknown>;
  activeConfigSet: number;
  sets: { id: number; title: string | null; active: boolean }[];
}

export interface LoadoutState {
  loadouts: string[];
  active: string | null;
  /** The open tree's plain name. */
  tree: string;
}

export type LoadoutKind = "items" | "skills" | "config";

export interface LoadoutTree {
  index: number;
  title: string;
  name: string;
  version: string | null;
  className: string | null;
  ascendancy: string | null;
  points: number;
  active: boolean;
  items: number | null;
  skills: number | null;
  config: number | null;
}

export interface LoadoutSet {
  id: number;
  title: string;
  name: string;
  /** Equipped slots or skill groups; 0 for a config set. */
  size: number;
  users: number;
  active: boolean;
  /** The skill whose minion wears this item set. */
  wornBy: string | null;
}

export interface LoadoutTable {
  trees: LoadoutTree[];
  items: LoadoutSet[];
  skills: LoadoutSet[];
  config: LoadoutSet[];
}

/** A set by id, or by the `key` of an `add` earlier in the same list. */
export type LoadoutSetRef = number | string;

export type LoadoutOp =
  | { op: "rename"; tree: number; name: string; only?: boolean }
  | ({ op: "copy"; tree: number; name: string; sets?: "own"; open?: boolean } & Partial<Record<LoadoutKind, { set: LoadoutSetRef }>>)
  | ({ op: "new"; name: string } & Partial<Record<LoadoutKind, { set: LoadoutSetRef }>>)
  | { op: "link"; tree: number; kind: LoadoutKind; set: LoadoutSetRef }
  | { op: "add"; kind: LoadoutKind; key: string; name: string; from?: LoadoutSetRef }
  | { op: "renameSet"; kind: LoadoutKind; set: number; name: string }
  | { op: "delete"; tree: number }
  | { op: "drop"; kind: "tree"; tree: number }
  | { op: "drop"; kind: LoadoutKind; set: number };

export interface LoadoutApply {
  loadouts: LoadoutState;
  table: LoadoutTable;
  trees: { from: number; to: number | null; title: string }[];
}

export interface AppOptions {
  showThousandsSeparators: boolean;
  thousandsSeparator: string;
  decimalSeparator: string;
  defaultGemQuality: number;
  defaultCharLevel: number;
  defaultItemAffixQuality: number;
  campaignRewards: string | null;
}

export interface CampaignReward {
  id: number;
  name: string;
  stats: string[];
  source: string[];
  options: { effect: number; name: string | null; stats: string[] }[];
  taken: boolean;
  effect: number | null;
}

export interface CampaignRewards {
  rewards: CampaignReward[];
  taken: string;
}

export interface GameBuildImportResult {
  info: BuildInfo;
  allocated: number;
  requested: number;
  missingPassives: string[];
  skillGroups: number;
  missingSkills: string[];
  gearItems: number;
  gearHints: number;
  warnings: string[];
  loadouts: number;
}

export interface AnointInfo {
  anointable: boolean;
  current: string[];
  slots: number;
  nodes: { id: number; name: string; stats: string[]; recipe: string[]; allocated: boolean }[];
}

export interface CorruptionInfo {
  corruptible: boolean;
  corrupted: boolean;
  enchantNum: number;
  mods: { id: string; label: string; group: string | null }[];
  specialMods: { id: string; label: string; group: string | null }[];
  ranges: { index: number; line: string; current: number }[];
}

export interface SanctifyInfo {
  available: boolean;
  sanctified: boolean;
  lines: { section: string; index: number; line: string; current: number }[];
}

export interface SharedItem {
  index: number;
  name: string;
  baseName: string | null;
  rarity: string | null;
  raw: string;
}

export interface PartyBox {
  text: string;
  summary: string;
}

export interface MinionEntry {
  id: string;
  name: string;
  category: string | null;
  recommended: boolean;
}

/** PoB's spectre and beast libraries: the monsters this build owns. */
export interface MinionLibrary {
  kind: string;
  owned: MinionEntry[];
  available: MinionEntry[];
  categories: string[];
  /** PoE1 has no beast library. */
  hasBeasts: boolean;
}

/** PoE1 enchantments: what this item can take and what is on it. */
export interface ItemEnchants {
  available: boolean;
  /** Helmets pick a skill first; other slots go straight to a source. */
  bySkill: boolean;
  skills: string[];
  skill: string | null;
  sources: string[];
  source: string | null;
  lines: string[];
  current: string[];
  slots: number;
}

/** PoE1 crucible trees: five nodes, each holding one mod from the pool. */
export interface Tattoo {
  id: string;
  name: string;
  stats: string[];
  legacy: boolean;
}

/** PoE1 tattoos: what a tree node can be replaced with, and what it carries now. */
export interface NodeTattoos {
  available: boolean;
  options: Tattoo[];
  applied: { id: string | null; name: string | null; stats: string[] } | null;
  nodeName: string;
  count: number;
  limit: number;
}

export interface TimelessJewel {
  id: number;
  label: string;
  name: string;
  seedMin: number;
  seedMax: number;
  step: number;
  conquerors: { id: number; label: string }[];
  /** The stat this jewel pools into one "Total" entry, if it has one. */
  total: string | null;
}

export interface TimelessSocket {
  id: number;
  keystone: string;
  label: string;
  allocated: boolean;
  jewel: { jewelType: number; seed: number; conqueror: number; extra: string[] } | null;
}

export interface TimelessExtra {
  line: string;
  name: string;
  stats: string[];
  notable: boolean;
}

export interface TimelessNode {
  id: string;
  name: string;
  stats: string[];
  notable: boolean;
  total: boolean;
  /** The node has a second stat with its own roll. */
  second?: boolean;
}

export interface TimelessRadiusNode {
  id: number;
  name: string;
  notable: boolean;
  keystone: boolean;
  allocated: boolean;
}

export interface TimelessInfo {
  available: boolean;
  jewelType: number;
  jewels: TimelessJewel[];
  sockets: TimelessSocket[];
  nodes: TimelessNode[];
  radius: TimelessRadiusNode[];
  radiusSize: number;
  /** False for a jewel that changes passives without a radius. */
  ring: boolean;
  devotion: { id: number; label: string }[];
  extra: TimelessExtra[];
}

export interface TimelessWant {
  id: string;
  weight?: number;
  weight2?: number;
  minWeight?: number;
  minCount?: number;
}

export interface TimelessJewelRequest {
  jewelType: number;
  socket: number;
  conqueror: number;
  extra: string[];
}

export interface TimelessMeasure {
  done: boolean;
  checked: number;
  total: number;
  /** Percent gained per unit of the effect; `per` is its highest roll. */
  effects: { id: string; second: boolean; per: number; dps: number; ehp: number }[];
  loss: { id: number; dps: number; ehp: number }[];
}

export interface TimelessGain {
  seed: number;
  dps: number;
  ehp: number;
  tribute: number;
}

export interface TimelessSeed {
  seed: number;
  jewelType: number;
  socket: number;
  nodes: {
    id: number;
    name: string;
    keystone: boolean;
    small: boolean;
    allocated: boolean;
    becomes: string;
    replaced: boolean;
    stats: string[];
    desecrated: boolean;
  }[];
}

export interface TimelessSearch {
  jewelType: number;
  socket: number;
  desired: TimelessWant[];
  protect?: string[];
  socketFilter?: boolean;
  socketFilterDistance?: number;
  totalMinWeight?: number;
  loss?: { id: number; weight: number }[];
  extra?: string[];
}

export interface TimelessProgress {
  done: boolean;
  progress: number;
  checked: number;
  found: number;
  total: number;
}

export interface TimelessResult {
  results: {
    seed: number;
    seeds: number[];
    count: number;
    weight: number;
    nodes: { id: string; name: string; weight: number; targets: string[] }[];
  }[];
  found: number;
  checked: number;
  total: number;
  jewelType: number;
  jewelName: string;
  socket: number;
  desired: { id: string; name: string; order: number }[];
}

export interface TimelessSetup {
  jewelType: number | null;
  conqueror: number | null;
  socket: number | null;
  socketFilter: boolean;
  socketFilterDistance: number;
  socketAllocate: boolean;
  wanted: TimelessWant[];
}

export interface CompareBuild {
  index: number;
  label: string;
  className: string | null;
  ascendClassName: string | null;
  level: number;
  active: boolean;
}

export interface CompareStatRow {
  stat: string;
  label: string;
  mine: number | null;
  theirs: number | null;
  mineText: string | null;
  theirsText: string | null;
  delta: number | null;
  deltaText: string | null;
  percent: number | null;
  /** Null when the two sides match. */
  better: boolean | null;
  same: boolean;
}

export interface CompareSummary {
  rows: CompareStatRow[];
  mine: { label: string; level: number };
  theirs: { label: string; className: string | null; ascendClassName: string | null; level: number };
}

export interface CompareLoadout {
  specs: { index: number; title: string; pointsUsed: number; active: boolean }[];
  itemSets: { id: number; title: string; active: boolean }[];
  skillSets: { id: number; title: string; active: boolean }[];
  socketGroups: { index: number; label: string; active: boolean }[];
}

export type BuySimilarTarget = { itemId: number } | { slot: string; side: "mine" | "theirs" } | { raw: string; slot: string };

export interface BuySimilarInfo {
  name: string;
  /** The build's slot a found item is weighed in; null when no slot takes it. */
  compareSlot: string | null;
  unique: boolean;
  category: string;
  baseName: string | null;
  realms: string[];
  listed: string[];
  /** Trade site status id of each `listed` label. */
  listedStatus: string[];
  defences: { label: string; value: number }[];
  /** `searchable` is false when the trade site has no filter for the mod; `ranged` rows take min/max. */
  mods: { lines: string[]; type: string; searchable: boolean; value: number | string | null; ranged: boolean }[];
}

export interface BuySimilarChoices {
  realm: string;
  league: string;
  /** 1-based index into `listed`. */
  listed: number;
  baseType: boolean;
  ilvlMin: number | null;
  ilvlMax: number | null;
  defences: { checked: boolean; min: number | null; max: number | null }[];
  mods: { checked: boolean; min: number | null; max: number | null }[];
}

export interface CompareItemRow {
  slot: string;
  label: string | null;
  nodeId: number | null;
  mine: { name: string; rarity: string | null } | null;
  theirs: { name: string; rarity: string | null } | null;
  same: boolean;
}

export interface CompareGem {
  name: string;
  level: number;
  quality: number;
  enabled: boolean;
}

export interface CompareSkillGroup {
  label: string;
  slot: string | null;
  enabled: boolean;
  gems: CompareGem[];
}

export interface CompareSkillRow {
  index: number;
  mine: CompareSkillGroup | null;
  theirs: CompareSkillGroup | null;
  same: boolean;
}

export interface CompareConfigRow {
  var: string;
  label: string;
  mine: string | number | boolean | null;
  theirs: string | number | boolean | null;
  same: boolean;
}

export interface CompareTree {
  mine: { nodes: number; title: string; className: string };
  theirs: { nodes: number; title: string; className: string };
  gained: number[];
  lost: number[];
  keystonesGained: string[];
  keystonesLost: string[];
}

export interface ItemCrucible {
  available: boolean;
  nodes: { id: string; label: string; tier: number; type: string | null }[][];
  /** One entry per node; an empty string means the node is clear. */
  selected: string[];
  count: number;
}

export interface ItemSocket {
  colour: string;
  group: number;
}

/** The PoE1-only shape of an item: influence, sockets and cluster jewel settings. */
export interface ItemShape {
  canBeInfluenced: boolean;
  influences: { key: string; name: string; on: boolean }[];
  sockets: ItemSocket[];
  socketLimit: number;
  colours: string[];
  abyssalSocketCount: number;
  cluster: {
    skills: { id: string; name: string }[];
    skill: string | null;
    nodeCount: number;
    minNodes: number;
    maxNodes: number;
  } | null;
}

export interface ItemVariants {
  /** The item's versions, then its variants. */
  names: string[];
  /** 1-based indexes into `names`: the version first when there is one, then each variant pick. */
  picks: { value: number | null; options: number[] }[];
  /** The unique's regular, Runeforged and Runemastered bases. */
  bases: { value: number; names: string[] } | null;
}

export interface PartyState {
  partyMemberStats: PartyBox;
  auras: PartyBox;
  warcries: PartyBox;
  links: PartyBox;
  enemyConditions: PartyBox;
  enemyMods: PartyBox;
  curses: PartyBox;
  enableExportBuffs: boolean;
  details: PartyDetails;
  given: PartyGiven;
}

export interface PartyGiven {
  auras: PartyBuff[];
  curses: PartyBuff[];
  curseLimit: number | null;
  warcries: PartyBuff[];
  links: PartyBuff[];
}

export interface PartyMod {
  name: string;
  type: string;
  value: number | boolean | string | null;
  flags: string[];
  keywordFlags: string[];
  tags: Record<string, string | number | boolean>[];
  /** The item, passive or skill the mod comes from, when PoB recorded one. */
  source: string | null;
}

export interface PartyBuff {
  kind: "aura" | "curse" | "warcry" | "link";
  /** PoB's effect type: Aura, AuraDebuff, Curse, Warcry, Link, extraAura or otherEffects. */
  group: string;
  name: string;
  effect: number | null;
  isMark: boolean;
  mods: PartyMod[];
  /** Where an aura's or link's effect on party members comes from, when the rows reproduce PoB's effect. */
  sources?: EffectSource[] | null;
}

export interface EffectSource {
  kind: "inc" | "more" | "magnitudeInc" | "magnitudeMore";
  source: string | null;
  origin: "tree" | "item" | "skill" | "other";
  value: number;
  count: number;
}

export interface PartyDetails {
  auras: PartyBuff[];
  curses: PartyBuff[];
  curseLimit: number | null;
  warcries: PartyBuff[];
  links: PartyBuff[];
  memberStats: { name: string; value: number }[];
  memberFlags: string[];
  enemyConditions: string[];
  enemyMods: PartyMod[];
}

export type PartyKind = "partyMemberStats" | "auras" | "warcries" | "links" | "enemyConditions" | "enemyMods" | "curses";

export interface CustomModBlock {
  index: number;
  title: string | null;
  enabled: boolean;
  text: string;
  lines: { text: string; status: "ok" | "partial" | "none" | "empty" }[];
}

export const engine = {
  version: () =>
    call<{
      game: "poe1" | "poe2";
      pobVersion: string;
      treeVersions: string[];
      latestTreeVersion: string;
      previewTreeVersions?: string[];
      userPath: string;
      buildPath: string;
    }>("version"),
  newBuild: (name?: string) => call<BuildInfo>("new_build", { name }),
  loadBuildXml: (xml: string, name?: string, path?: string, snapshot?: { fileModified?: number | null; unsaved?: boolean }) =>
    call<BuildInfo>("load_build_xml", { xml, name, path, ...snapshot }),
  loadBuildCode: (code: string, name?: string) => call<BuildInfo>("load_build_code", { code, name }),
  /** Which game a share code belongs to, without loading it. */
  codeGame: (code: string) => call<{ game: "poe1" | "poe2" | null }>("code_game", { code }),
  loadBuildFile: (path: string) => call<BuildInfo>("load_build_file", { path }),
  saveBuildXml: () => call<{ xml: string; fileModified: number | null; unsaved: boolean }>("save_build_xml"),
  saveBuildCode: () => call<{ code: string }>("save_build_code"),
  buildFileCode: (path: string) => call<{ code: string }>("build_file_code", { path }),
  communityFacets: () => call<CommunityFacetsInput>("community_facets"),
  saveBuildFile: (path?: string) => call<SavedBuildFile>("save_build_file", { path, snapshot: true }),
  /** Save to the build's own file, unless another build is open, nothing changed, or the file changed on disk. */
  autoSaveBuildFile: (generation: number) =>
    call<SavedBuildFile | { skipped: "current" | "changed" }>("save_build_file", { auto: true, generation, snapshot: true }),
  /** Rename the open build; a saved build's file moves with it. */
  setBuildName: (name: string) => call<BuildInfo>("set_build_name", { name }),
  setBuildFile: (path: string) => call<BuildInfo>("set_build_file", { path }),
  getBuild: () => call<BuildInfo>("get_build"),
  getSidebar: () => call<Sidebar>("get_sidebar"),
  setEnemy: (p: { boss?: string; penalty?: number; monster?: string }) => call<SidebarEnemy>("set_enemy", p),
  listBosses: () => call<BossLibrary>("list_bosses"),
  sidebarBreakdown: (rowIndex: number) => call<{ sections: BreakdownSection[]; rev: number }>("sidebar_breakdown", { rowIndex }),
  statBreakdown: (stat: string, actor?: "player" | "minion") => call<{ sections: BreakdownSection[]; rev: number }>("stat_breakdown", { stat, actor }),
  calcSections: (actor?: "player" | "minion") => call<{ sections: CalcSection[]; rev: number }>("calc_sections", { actor }),
  calcEffects: (actor?: "player" | "minion") => call<{ effects: CalcEffect[]; rev: number }>("calc_effects", { actor }),
  calcSkill: (patch?: { group?: number; activeSkill?: number }) => call<CalcSkillSelection>("calc_skill", patch ?? {}),
  calcCellBreakdown: (ref: { section: number; sub: number; row: number; col: number; actor?: string }) =>
    call<{ sections: BreakdownSection[]; rev: number }>("calc_cell_breakdown", ref),
  configVisibility: () => call<{ visibility: Record<string, boolean>; lists: Record<string, ConfigOption["list"] | null>; rev: number }>("config_visibility"),
  getStats: (fields?: string[]) => call<{ stats: Record<string, number | string | boolean>; rev: number }>("get_stats", fields ? { fields } : undefined),
  getOverviewStats: (fields: string[]) =>
    call<{ columns: OverviewColumns; stats: Record<string, number | string | boolean | null>; minion: boolean }>("get_overview_stats", { fields }),
  setOverviewStats: (columns: Partial<Record<OverviewColumnId, string[] | "default">>) => call<{ columns: OverviewColumns }>("set_overview_stats", { columns }),
  overviewStatCatalog: () => call<{ stats: OverviewStatEntry[] }>("overview_stat_catalog"),
  setLevel: (level: number) => call<BuildInfo>("set_level", { level }),
  setLevelAuto: (auto: boolean) => call<BuildInfo>("set_level_auto", { auto }),
  listClasses: (version?: string) =>
    call<{ classes: ClassInfo[]; secondaryAscendancies: { id: number; name: string }[] }>("list_classes", version ? { version } : undefined),
  selectClass: (classId?: number, ascendClassId?: number, secondaryAscendClassId?: number, connectPath?: boolean) =>
    call<BuildInfo>("select_class", { classId, ascendClassId, secondaryAscendClassId, connectPath }),
  classChangeCheck: (classId: number) => call<ClassChangeCheck>("class_change_check", { classId }),
  getTreeState: () => call<TreeState>("get_tree_state"),
  allocNode: (id: number) => call<TreeState>("alloc_node", { id }),
  deallocNode: (id: number) => call<TreeState>("dealloc_node", { id }),
  nodePath: (id: number) => call<{ id: number; path: number[]; cost: number; allocated: boolean }>("node_path", { id }),
  nodeInfo: (id: number) => call<NodeInfo>("node_info", { id }),
  selectMastery: (id: number, effect: number) => call<TreeState>("select_mastery", { id, effect }),
  selectNodeOption: (id: number, option: number) => call<TreeState>("select_node_option", { id, option }),
  nodeHover: (id: number, weaponSet: WeaponSetMode = 0) => call<HoverInfo>("node_hover", { id, weaponSet }),
  nodeCompare: (id: number, opts?: { weaponSet?: WeaponSetMode; path?: number[] }) =>
    call<NodeCompare>("node_compare", { id, ...opts }),
  treeClick: (id: number, opts?: { attribute?: number; confirm?: "reset" | "connect"; weaponSet?: WeaponSetMode; option?: number }) =>
    call<TreeClickResult>("tree_click", { id, ...opts }),
  switchAttribute: (id: number, attribute: number) => call<TreeState>("switch_attribute", { id, attribute }),
  treeUndo: () => call<TreeState>("tree_undo"),
  treeRedo: () => call<TreeState>("tree_redo"),
  exportTreeUrl: () => call<{ url: string }>("export_tree_url"),
  importTreeUrl: (url: string) => call<TreeState>("import_tree_url", { url }),
  jewelRadii: () => call<{ radii: JewelRadius[] }>("jewel_radii"),
  levellingPath: () => call<{ path: LevellingPath | null }>("get_levelling_path"),
  startLevellingPath: () => call<{ path: LevellingPath | null }>("start_levelling_path"),
  deleteLevellingPath: () => call<{ path: LevellingPath | null }>("delete_levelling_path"),
  recordPathRefunds: (on: boolean) => call<{ on: boolean }>("record_path_refunds", { on }),
  /** Moves a passive to follow the first `after` steps; the result's `after` counts it and what connects it. */
  pathTakeNext: (id: number, after: number) => call<{ path: LevellingPath; after: number }>("path_take_next", { id, after }),
  specAlloc: (index: number) =>
    call<{ index: number; allocatedNodes: number[]; masteries: { id: number; effect: number }[] }>("spec_alloc", { index }),
  allocTrace: (ids: number[], weaponSet: WeaponSetMode = 0, attribute?: number) => call<TreeState>("alloc_trace", { ids, weaponSet, attribute }),
  socketNodes: (id: number, radiusIndex: number) =>
    call<{ id: number; radiusIndex: number | null; nodes: number[] }>("socket_nodes", { id, radiusIndex }),
  powerStats: () => call<{ stats: PowerStat[] }>("power_stats"),
  powerStatValues: (stats: string[]) => call<{ values: Record<string, number | null> }>("power_stat_values", { stats }),
  treePower: (stat: string | null, maxDepth: number | null) => call<TreePower>("tree_power", { stat, maxDepth }),
  treePowerStart: (stat: string | null, maxDepth: number | null) =>
    call<{ done: boolean; progress: number }>("tree_power_start", { stat, maxDepth }),
  treePowerStep: (budgetMs = 150) => call<{ done: boolean; progress: number }>("tree_power_step", { budgetMs }),
  treePowerResult: () => call<TreePower>("tree_power_result"),
  listSpecs: () => call<{ specs: SpecInfo[]; activeSpec: number }>("list_specs"),
  specCompare: (index: number, base?: number) => call<SpecCompare>("spec_compare", { index, base }),
  selectSpec: (index: number) => call<{ specs: SpecInfo[]; activeSpec: number }>("select_spec", { index }),
  createSpec: (title?: string) => call<{ specs: SpecInfo[]; activeSpec: number }>("create_spec", { title }),
  copySpec: (index?: number, title?: string) => call<{ specs: SpecInfo[]; activeSpec: number }>("copy_spec", { index, title }),
  renameSpec: (index: number, title: string) => call<{ specs: SpecInfo[]; activeSpec: number }>("rename_spec", { index, title }),
  deleteSpec: (index: number) => call<{ specs: SpecInfo[]; activeSpec: number }>("delete_spec", { index }),
  convertTree: (opts?: { all?: boolean; replace?: boolean; version?: string }) =>
    call<{ specs: SpecInfo[]; activeSpec: number }>("convert_tree", opts ?? {}),
  getSkills: () => call<Skills>("get_skills"),
  setMainSkill: (index: number) => call<Skills>("set_main_skill", { index }),
  setMainSkillOptions: (
    groupIndex: number,
    patch: { mainActiveSkill?: number; part?: number; statSet?: number; stageCount?: number; mineCount?: number; minionId?: string; minionSkill?: number; minionItemSet?: number; triggerSource?: string },
  ) => call<Skills>("set_main_skill_options", { groupIndex, ...patch }),
  addSocketGroup: (label?: string) => call<{ ok: boolean; groupIndex: number }>("add_socket_group", { label }),
  removeSocketGroup: (index: number) => call<Skills>("remove_socket_group", { index }),
  moveSocketGroup: (from: number, to: number) => call<Skills>("move_socket_group", { from, to }),
  addGem: (groupIndex: number, gemId: string, level?: number, quality?: number) =>
    call<Skills>("add_gem", { groupIndex, gemId, level, quality }),
  removeGem: (groupIndex: number, gemIndex: number) => call<Skills>("remove_gem", { groupIndex, gemIndex }),
  setGemOrder: (order: { group: number; gem: number }[]) => call<Skills>("set_gem_order", { order }),
  moveGem: (groupIndex: number, from: number, to: number) => call<Skills>("move_gem", { groupIndex, from, to }),
  gemSearch: (opts: { groupIndex?: number; query?: string; onlySupports?: boolean; validOnly?: boolean; limit?: number; sortByDps?: boolean; sortByUncut?: boolean; imbued?: boolean }) =>
    call<{ gems: GemSearchRow[]; total: number; truncated: boolean; baseDps: number | null }>("gem_search", opts),
  mentionNames: () => call<{ names: MentionName[] }>("mention_names"),
  getSkillsOptions: () => call<SkillsOptions>("get_skills_options"),
  setSkillsOptions: (patch: Partial<SkillsOptions>) => call<SkillsOptions>("set_skills_options", patch),
  calcMode: (mode?: string) => call<CalcMode>("calc_mode", mode ? { mode } : {}),
  copySocketGroup: (index: number) => call<{ text: string }>("copy_socket_group", { index }),
  pasteSocketGroup: (text: string) => call<Skills>("paste_socket_group", { text }),
  gemTooltip: (groupIndex: number, gemIndex: number, compare = false) => call<Tooltip>("gem_tooltip", { groupIndex, gemIndex, compare }),
  /** Each socketed gem's worth in the picker's sort stat; positive when the gem helps. */
  skillChoiceDamage: (groupIndex: number) => call<{ statSets: SkillChoiceDamage[]; parts: SkillChoiceDamage[]; rev: number }>("skill_choice_damage", { groupIndex }),
  gemToggleDps: (groupIndex: number) => call<{ field: string; base: number; gems: { index: number; worth: number }[]; rev: number }>("gem_toggle_dps", { groupIndex }),
  /** The same tooltip for any gem, socketed or not, at the build's default gem level. */
  gemTooltipById: (gemId: string, groupIndex?: number) =>
    call<Tooltip>("gem_tooltip", groupIndex == null ? { gemId } : { gemId, groupIndex, compare: true }),
  /** Every gem name with its kind, for highlighting names in prose. */
  gemNames: () => call<{ gems: GemName[] }>("gem_names"),
  selectSkillSet: (id: number) => call<Skills>("select_skill_set", { id }),
  createSkillSet: (title?: string) => call<Skills>("create_skill_set", { title }),
  copySkillSet: (id?: number, title?: string) => call<Skills>("copy_skill_set", { id, title }),
  renameSkillSet: (id: number, title: string) => call<Skills>("rename_skill_set", { id, title }),
  deleteSkillSet: (id: number) => call<Skills>("delete_skill_set", { id }),
  setSocketGroup: (index: number, patch: Partial<Pick<SocketGroup, "enabled" | "includeInFullDPS" | "label" | "slot" | "mainActiveSkill" | "groupCount">> & { weaponSets?: number[]; attackForm?: string }) =>
    call<Skills>("set_socket_group", { index, ...patch }),
  /** PoE1: pass no gemId to remove it. */
  setImbuedSupport: (index: number, gemId?: string) => call<Skills>("set_imbued_support", { index, gemId }),
  optimiseSockets: (index: number) => call<Skills>("optimise_sockets", { index }),
  setGem: (
    groupIndex: number,
    gemIndex: number,
    patch: Partial<Pick<GemInfo, "level" | "quality" | "enabled" | "count" | "corrupted" | "corruptLevel">> & { enableGlobal1?: boolean; enableGlobal2?: boolean },
  ) =>
    call<Skills>("set_gem", { groupIndex, gemIndex, ...patch }),
  listSlots: () => call<SlotsResponse>("list_slots"),
  getItems: () => call<{ items: ItemInfo[] }>("get_items"),
  getSquire: () => call<SquireState>("get_squire"),
  setSquireItem: (slot: string, itemId: number) => call<SquireState>("set_squire_item", { slot, itemId }),
  getMercenary: () => call<MercenaryState>("get_mercenary"),
  addMercenary: () => call<MercenaryState>("add_mercenary"),
  setMercenary: (patch: { type?: string | null; level?: number | null; itemSetId?: number; newItemSet?: string }) =>
    call<MercenaryState>("set_mercenary", patch),
  setMercenaryItem: (slot: string, itemId: number) => call<MercenaryState>("set_mercenary_item", { slot, itemId }),
  addMercenarySkill: (gemId: string) => call<MercenaryState>("add_mercenary_skill", { gemId }),
  addMercenarySupport: (group: number, gemId: string) => call<MercenaryState>("add_mercenary_support", { group, gemId }),
  removeMercenarySupport: (group: number, gemIndex: number) => call<MercenaryState>("remove_mercenary_support", { group, gemIndex }),
  removeMercenarySkill: (group: number) => call<MercenaryState>("remove_mercenary_skill", { group }),
  setMercenaryGroup: (group: number, patch: { enabled?: boolean; main?: boolean }) =>
    call<MercenaryState>("set_mercenary_group", { group, ...patch }),
  equipItemRaw: (text: string, slot?: string, generation?: number) => call<{ ok: boolean; itemId: number; slot: string; itemName: string }>("equip_item_raw", { text, slot, generation }),
  equipItem: (slot: string, itemId: number) => call<SlotsResponse>("equip_item", { slot, itemId }),
  moveItem: (itemId: number, to: string, from: string | null, copy: boolean) =>
    call<SlotsResponse>("move_item", { itemId, to, from: from ?? undefined, copy }),
  setSlotActive: (slot: string, active: boolean) => call<SlotsResponse>("set_slot_active", { slot, active }),
  deleteItem: (itemId: number) => call<{ items: ItemInfo[] }>("delete_item", { itemId }),
  itemDbList: (opts: { db: ItemDbName; query?: string; type?: string; slot?: string; limit?: number; offset?: number }) =>
    call<{ items: ItemDbRow[]; total: number; offset: number; types: { type: string; count: number }[] }>("item_db_list", opts),
  statDifferences: (show?: boolean) => call<{ show: boolean }>("stat_differences", show === undefined ? undefined : { show }),
  itemTooltip: (opts: {
    itemId?: number;
    db?: ItemDbName;
    name?: string;
    raw?: string;
    craft?: { type: string; baseName: string; rarity: string; title?: string };
    slotName?: string | false;
    statDifferences?: boolean;
  }) =>
    call<Tooltip & { rarity: string | null }>("item_tooltip", opts),
  prepareItemPreview: (raw: string, generation: number, normalise: boolean) =>
    call<{ raw?: string }>("item_prepare_preview", { raw, generation, normalise }),
  itemPreview: (raw: string, generation: number) =>
    call<{ tooltip: Tooltip; slots: { slot: string; label: string }[]; generation: number; rev: number }>("item_preview", { raw, generation }),
  itemCustomization: (target: ItemTarget) => call<ItemCustomization>("item_customization", target),
  customizeItem: (target: ItemTarget, edit: ItemCustomizationEdit) => call<ItemCustomization>("item_customize", { ...target, ...edit }),
  itemModifierOptions: (target: ItemTarget, source: string, query: string, implicit = false) =>
    call<{ options: { id: string; label: string; level: number | null }[]; total: number }>("item_modifier_options", { ...target, source, query, implicit }),
  /** `variants`: one entry per pick, a variant's name, a substring of it, or its index. */
  itemDbEquip: (db: ItemDbName, name: string, slotName?: string, variants?: (string | number)[]) =>
    call<{ ok: boolean; itemId: number; slot: string; itemName: string; variants: string[]; mods: string[] }>("item_db_equip", { db, name, slotName, variants }),
  itemDbRaw: (db: ItemDbName, name: string) => call<{ raw: string }>("item_db_raw", { db, name }),
  itemRaw: (itemId: number) => call<{ raw: string }>("item_raw", { itemId }),
  itemEdit: (text: string, itemId?: number, generation?: number) => call<{ ok: boolean; itemId: number; name: string }>("item_edit", { text, itemId, generation }),
  setWeaponSet: (set: WeaponSet) => call<SlotsResponse>("set_weapon_set", { set }),
  /** With `slot`, only bases that fit it; `noRare` lists types PoB crafts as Magic at most (flasks, charms). */
  craftBases: (slot?: string) => call<{ types: string[]; bases: Record<string, CraftBase[]>; noRare: string[] }>("craft_bases", slot ? { slot } : undefined),
  itemRegexPool: (opts: { slot?: string; itemId?: number; type?: string; baseName?: string; itemLevel?: number; sources?: string[] }) =>
    call<ItemRegexPool>("item_regex_pool", opts),
  craftItem: (opts: { type: string; baseName: string; rarity?: string; title?: string; equip?: boolean; slotName?: string }) =>
    call<{ ok: boolean; itemId: number; name: string; crafted: boolean }>("craft_item", opts),
  itemAffixes: (itemId: number) => call<ItemAffixes>("item_affixes", { itemId }),
  itemAffixRolls: (target: ItemTarget, table: "prefixes" | "suffixes", index: number, seriesId: string) =>
    call<{ tiers: AffixRollTier[] }>("item_affix_rolls", { ...target, table, index, seriesId }),
  itemRunes: (itemId: number) => call<ItemRunes>("item_runes", { itemId }),
  setItemRune: (itemId: number, index: number, name: string) => call<ItemRunes>("set_item_rune", { itemId, index, name }),
  bodyRunes: () => call<{ slots: BodyRuneSlot[] }>("body_runes"),
  setBodyRune: (slot: string, name: string) => call<{ slots: BodyRuneSlot[] }>("set_body_rune", { slot, name }),
  bodyRuneTooltip: (slot: string, name: string) => call<Tooltip>("body_rune_tooltip", { slot, name }),
  setItemProps: (itemId: number, patch: { quality?: number; itemLevel?: number; corrupted?: boolean; catalyst?: number; catalystQuality?: number }) =>
    call<{ ok: boolean }>("set_item_props", { itemId, ...patch }),
  itemVariants: (itemId: number) => call<ItemVariants>("item_variants", { itemId }),
  setItemVariant: (itemId: number, picks: number[]) => call<ItemVariants>("set_item_variant", { itemId, picks }),
  listItemSets: () => call<{ itemSets: ItemSetInfo[]; activeItemSet: number }>("list_item_sets"),
  selectItemSet: (id: number) => call<{ itemSets: ItemSetInfo[]; activeItemSet: number }>("select_item_set", { id }),
  createItemSet: (title?: string) => call<{ itemSets: ItemSetInfo[]; activeItemSet: number }>("create_item_set", { title }),
  copyItemSet: (id?: number, title?: string) => call<{ itemSets: ItemSetInfo[]; activeItemSet: number }>("copy_item_set", { id, title }),
  renameItemSet: (id: number, title: string) => call<{ itemSets: ItemSetInfo[]; activeItemSet: number }>("rename_item_set", { id, title }),
  deleteItemSet: (id: number) => call<{ itemSets: ItemSetInfo[]; activeItemSet: number }>("delete_item_set", { id }),
  listConfigOptions: () => call<{ options: ConfigOption[] }>("list_config_options"),
  getConfig: () => call<ConfigState>("get_config"),
  setConfig: (v: string, value: unknown) => call<ConfigState>("set_config", { var: v, value }),
  selectConfigSet: (id: number) => call<ConfigState>("select_config_set", { id }),
  createConfigSet: (title?: string) => call<ConfigState>("create_config_set", title ? { title } : undefined),
  copyConfigSet: (id?: number, title?: string) => call<ConfigState>("copy_config_set", { id, title }),
  renameConfigSet: (id: number, title: string) => call<ConfigState>("rename_config_set", { id, title }),
  deleteConfigSet: (id: number) => call<ConfigState>("delete_config_set", { id }),
  getLoadouts: () => call<LoadoutState>("get_loadouts"),
  selectLoadout: (name: string) => call<LoadoutState>("select_loadout", { name }),
  newLoadout: (name: string) => call<LoadoutState>("new_loadout", { name }),
  loadoutTable: () => call<LoadoutTable>("loadout_table"),
  manageLoadouts: (ops: LoadoutOp[]) => call<LoadoutApply>("manage_loadouts", { ops }),
  catalystInfo: (itemId: number) => call<{ usable: boolean; names: string[]; catalyst: number; quality: number }>("catalyst_info", { itemId }),
  itemAnoints: (target: number | ItemTarget, withNodes = false) => call<AnointInfo>("item_anoints", { ...(typeof target === "number" ? { itemId: target } : target), withNodes }),
  setItemAnoint: (itemId: number, nodeId: number | null, slot?: number) => call<AnointInfo>("set_item_anoint", { itemId, nodeId, slot }),
  itemCorruptions: (itemId: number) => call<CorruptionInfo>("item_corruptions", { itemId }),
  corruptItem: (p: { itemId: number; modIds?: string[]; ranges?: { index: number; value: number }[] }) => call<{ ok: boolean }>("corrupt_item", p),
  getSharedItems: () => call<{ items: SharedItem[] }>("get_shared_items"),
  addSharedItem: (p: { itemId?: number; raw?: string }) => call<{ items: SharedItem[] }>("add_shared_item", p),
  removeSharedItem: (index: number) => call<{ items: SharedItem[] }>("remove_shared_item", { index }),
  equipSharedItem: (index: number, slotName?: string) =>
    call<{ ok: boolean; itemId: number; slot: string; itemName: string }>("equip_shared_item", { index, slotName }),
  tradeSearchStart: (p: TradeQueryOptions) => call<{ started: boolean }>("trade_search_start", p),
  weightedTradeLink: (p: WeightedTradeLinkOptions) =>
    call<{ tradeUrl: string; itemName: string; slot: string; realm: string; league: string; maxPrice: number; currency: string }>("weighted_trade_link", p),
  tradeSearchStep: (steps?: number) => call<{ done: boolean }>("trade_search_step", { steps }),
  /** `state` is the search as the trade site's links hold it. */
  tradeSearchResult: () => call<{ query: string; state: string }>("trade_search_result"),
  /** `query` runs a generated search; `url` prices a pasted trade link. */
  tradeResultsStart: (p: TradeTarget & { query?: string; url?: string; fullSize?: boolean; similar?: boolean; league: string; realm?: string; pages?: number; sort?: TradeSort; statWeights?: TradeWeight[] }) =>
    call<TradeLive>("trade_results_start", p),
  tradeResultsReply: (p: { id: number; status: number; body: string }) => call<TradeLive>("trade_results_reply", p),
  /** A row's listings again, weighed against the build as it is now. */
  tradeResults: (p: { key: string; sort?: TradeSort; statWeights?: TradeWeight[] }) =>
    call<{ results: TradeResult[]; unpriced: boolean }>("trade_results", p),
  tradeResultQuery: (p: { key: string; index: number }) => call<{ state: string }>("trade_result_query", p),
  tradeRows: () =>
    call<{ rows: TradeRow[]; sockets: { nodeId: number; label: string; slot: string }[]; rings: { slot: string; label: string }[] }>("trade_rows"),
  tradeOptions: () => call<TradeOptions>("trade_options"),
  tradeMods: (p: { slotName: string; jewelType?: string }) => call<{ mods: { tradeId: string; text: string; type: string }[] }>("trade_mods", p),
  /** Divine value of each currency in the league, from PoB's own exchange data. */
  tradeRates: (p: { league: string; realm?: string }) => call<{ rates: Record<string, number> | null; notice: string | null }>("trade_rates", p),
  tradeWeightsGet: () => call<{ weights: TradeWeight[] }>("trade_weights_get"),
  tradeWeightsSet: (weights: TradeWeight[]) => call<{ weights: TradeWeight[] }>("trade_weights_set", { weights }),
  tradeStatusOptions: () => call<{ options: { id: string; label: string }[] }>("trade_status_options"),
  tradeLeagues: (realm?: string) => call<{ leagues: { id: string; text: string; realm: string | null }[] }>("trade_leagues", { realm }),
  importGameBuild: (json: string, name?: string) => call<GameBuildImportResult>("import_game_build", { json, name }),
  importCharacter: (p: { data: string; name?: string } & CharacterSource) => call<BuildInfo>("import_character", p),
  importCharacterInto: (p: { data: string } & ReimportOptions & CharacterSource) => call<BuildInfo>("import_character_into", p),
  characterHashes: (names: string[]) => call<{ hashes: Record<string, string> }>("character_hashes", { names }),
  linkedCharacter: (p: { names: string[] }) =>
    call<{ linked: boolean; realm: string | null; league: string | null; name: string | null }>("linked_character", p),
  checkpoint: (label: string) => call<{ label: string; checkpoints: string[] }>("checkpoint", { label }),
  rollback: (label: string) => call<{ restored: string }>("rollback", { label }),
  mergeBuild: (p: { code: string } & ReimportOptions) => call<BuildInfo>("merge_build", p),
  exportGameBuild: (p?: { mode?: PlannerMode; rows?: PlannerRow[]; author?: string; link?: string; description?: string; notes?: boolean; levels?: boolean }) =>
    call<GameBuildExportResult>("export_game_build", p ?? {}),
  plannerVariants: () => call<PlannerVariants>("planner_variants"),
  /** One build of a Maxroll planner by index, or all of them as loadouts. */
  importMaxrollPlanner: (json: string, link: string, name: string, profile?: number) =>
    call<GameBuildImportResult>("import_maxroll_planner", { json, link, name, profile }),
  importGameBuilds: (files: { json: string; name: string }[], name?: string) => call<GameBuildImportResult>("import_game_builds", { files, name }),
  getParty: () => call<PartyState>("get_party"),
  setPartyText: (kind: PartyKind, text: string) => call<PartyState>("set_party_text", { kind, text }),
  partyImport: (p: { code?: string; xml?: string; append?: boolean; only?: string }) => call<PartyState>("party_import", p),
  itemEnchants: (target: number | ItemTarget, skill?: string, source?: string) => call<ItemEnchants>("item_enchants", { ...(typeof target === "number" ? { itemId: target } : target), skill, source }),
  setItemEnchant: (itemId: number, p: { line?: string; remove?: boolean; slot?: number; skill?: string; source?: string }) =>
    call<ItemEnchants>("set_item_enchant", { itemId, ...p }),
  compareList: () => call<{ entries: CompareBuild[]; active: number }>("compare_list"),
  compareAdd: (p: { xml?: string; code?: string; path?: string; label?: string }) =>
    call<{ entries: CompareBuild[]; active: number }>("compare_add", p),
  compareSelect: (index: number) => call<{ entries: CompareBuild[]; active: number }>("compare_select", { index }),
  compareRemove: (index?: number) => call<{ entries: CompareBuild[]; active: number }>("compare_remove", { index }),
  compareClear: () => call<{ entries: CompareBuild[]; active: number }>("compare_clear"),
  compareSummary: (onlyDifferences?: boolean) => call<CompareSummary>("compare_summary", { onlyDifferences }),
  compareLoadouts: () => call<{ mine: CompareLoadout; theirs: CompareLoadout }>("compare_loadouts"),
  compareSetLoadout: (p: { spec?: number; itemSet?: number; skillSet?: number; socketGroup?: number }) =>
    call<{ mine: CompareLoadout; theirs: CompareLoadout }>("compare_set_loadout", p),
  compareItems: (onlyDifferences?: boolean) => call<{ rows: CompareItemRow[] }>("compare_items", { onlyDifferences }),
  compareItemText: (slot: string, side: "mine" | "theirs") =>
    call<{ text: string | null; name: string | null }>("compare_item_text", { slot, side }),
  compareCopyItem: (slot: string) => call<{ ok: boolean; slot: string; itemName: string }>("compare_copy_item", { slot }),
  buySimilarInfo: (target: BuySimilarTarget) => call<BuySimilarInfo>("buy_similar_info", target),
  buySimilarUrl: (p: BuySimilarTarget & BuySimilarChoices) => call<{ url: string }>("buy_similar_url", p),
  compareSkills: (onlyDifferences?: boolean) => call<{ rows: CompareSkillRow[] }>("compare_skills", { onlyDifferences }),
  compareConfig: (onlyDifferences?: boolean) => call<{ rows: CompareConfigRow[] }>("compare_config", { onlyDifferences }),
  compareCopyConfig: () => call<{ changed: number }>("compare_copy_config"),
  compareTree: () => call<CompareTree>("compare_tree"),
  compareCopyTree: () => call<{ ok: boolean; index: number; title: string }>("compare_copy_tree"),
  timelessInfo: (jewelType?: number, socket?: number) => call<TimelessInfo>("timeless_info", { jewelType, socket }),
  timelessSearchStart: (p: TimelessSearch) => call<TimelessProgress>("timeless_search_start", p),
  timelessSearchStep: (budgetMs?: number) => call<TimelessProgress>("timeless_search_step", { budgetMs }),
  timelessSearchResult: (limit?: number) => call<TimelessResult>("timeless_search_result", { limit }),
  timelessMeasureStart: (p: TimelessJewelRequest) => call<TimelessMeasure>("timeless_measure_start", p),
  timelessMeasureStep: (budgetMs?: number) => call<TimelessMeasure>("timeless_measure_step", { budgetMs }),
  timelessMeasureSeeds: (p: TimelessJewelRequest & { seeds: number[] }) => call<{ results: TimelessGain[] }>("timeless_measure_seeds", p),
  timelessSeed: (p: TimelessJewelRequest & { seed: number }) => call<TimelessSeed>("timeless_seed", p),
  timelessTradeUrl: (p: { jewelType: number; seeds: number[]; conqueror?: number; devotion?: number[]; league?: string; realm?: string; status?: string }) =>
    call<{ url: string; seeds: number; jewelType: number }>("timeless_trade_url", p),
  timelessSetup: () => call<TimelessSetup>("timeless_setup"),
  timelessSetupSave: (p: Omit<TimelessSetup, "jewelType" | "conqueror" | "socket"> & { jewelType: number; conqueror: number; socket: number }) =>
    call<{ changed: boolean }>("timeless_setup_save", p),
  timelessAddSeed: (p: { jewelType: number; conqueror: number; seed: number; weight: number; socket: number; equip: boolean; itemId?: number; extra?: string[] }) =>
    call<{ itemId: number; name: string; added: boolean; socketed: boolean; allocated: boolean }>("timeless_add_seed", p),
  nodeTattoos: (node: number, legacy?: boolean) => call<NodeTattoos>("node_tattoos", { node, legacy }),
  setNodeTattoo: (node: number, p: { tattoo?: string; remove?: boolean; legacy?: boolean }) => call<NodeTattoos>("set_node_tattoo", { node, ...p }),
  itemCrucible: (itemId: number) => call<ItemCrucible>("item_crucible", { itemId }),
  setItemCrucible: (itemId: number, selected: string[]) => call<ItemCrucible>("set_item_crucible", { itemId, selected }),
  itemShape: (itemId: number) => call<ItemShape>("item_shape", { itemId }),
  setItemShape: (
    itemId: number,
    patch: { influences?: string[]; sockets?: ItemSocket[]; clusterSkill?: string; clusterNodeCount?: number },
  ) => call<ItemShape>("set_item_shape", { itemId, ...patch }),
  minionLibrary: (kind?: string) => call<MinionLibrary>("minion_library", { kind }),
  setMinionLibrary: (kind: string, ids: string[]) => call<MinionLibrary>("set_minion_library", { kind, ids }),
  partyClear: () => call<PartyState>("party_clear"),
  partyDisable: () => call<PartyState>("party_disable"),
  partyRebuild: () => call<PartyState>("party_rebuild"),
  partySetExport: (enabled: boolean) => call<PartyState>("party_set_export", { enabled }),
  getAppOptions: () => call<{ options: AppOptions }>("get_app_options"),
  setAppOptions: (options: Partial<AppOptions>) => call<{ options: AppOptions }>("set_app_options", options),
  getCampaignRewards: () => call<CampaignRewards>("get_campaign_rewards"),
  setCampaignRewards: (taken: string) => call<CampaignRewards>("set_campaign_rewards", { taken }),
  getCustomMods: () => call<{ blocks: CustomModBlock[] }>("get_custom_mods"),
  setCustomModBlock: (index: number, patch: { title?: string; enabled?: boolean; text?: string }) =>
    call<{ blocks: CustomModBlock[] }>("set_custom_mod_block", { index, ...patch }),
  addCustomModBlock: (title?: string) => call<{ blocks: CustomModBlock[] }>("add_custom_mod_block", title ? { title } : undefined),
  deleteCustomModBlock: (index: number) => call<{ blocks: CustomModBlock[] }>("delete_custom_mod_block", { index }),
  customModBrowser: () => call<{ mods: { text: string; sources: string[] }[] }>("custom_mod_browser"),
  getNotes: () => call<{ text: string }>("get_notes"),
  setNotes: (text: string) => call<{ ok: boolean }>("set_notes", { text }),
  takeClipboard: () => call<{ text: string | null }>("take_clipboard"),
  // Deterministic build tools (no assistant needed)
  buildSummary: (p?: { identity?: boolean }) => call<BuildSummary>("build_summary", p),
  sanityCheck: () => call<SanityCheck>("sanity_check"),
  ignoreFinding: (id: string, severity: SanityFinding["severity"]) => call<SanityCheck>("ignore_finding", { id, severity }),
  restoreFinding: (id: string) => call<SanityCheck>("restore_finding", { id }),
  gearOptStart: (p: GearOptParams) => call<OptStep<GearOptProgress>>("gear_opt_start", p),
  gearOptStep: (budgetMs = 150) => call<OptStep<GearOptProgress>>("gear_opt_step", { budgetMs }),
  gearOptResult: () => call<GearOptResult>("gear_opt_result"),
  gearOptCancel: () => call<{ cancelled: boolean }>("gear_opt_cancel"),
  skillOptStart: (p: SkillOptParams) => call<OptStep<SkillOptProgress>>("skill_opt_start", p),
  skillOptStep: (budgetMs = 150) => call<OptStep<SkillOptProgress>>("skill_opt_step", { budgetMs }),
  skillOptResult: () => call<SkillOptResult>("skill_opt_result"),
  skillOptCancel: () => call<{ cancelled: boolean }>("skill_opt_cancel"),
  applySkillSwaps: (swaps: SkillSwapApply[]) => call<Skills>("apply_skill_swaps", { swaps }),
  /** Every unique jewel scored in every allocated socket, one engine; the assistant's tool runs it across the pool. */
  suggestUniqueJewels: (p: JewelSuggestParams = {}) => call<JewelSuggestions>("suggest_unique_jewels", p),
  suggestClusterJewels: (preset?: "balanced" | "defence" | "damage", limit?: number) => call<ClusterSuggestions>("suggest_cluster_jewels", { preset, limit }),
  applyClusterJewel: (s: Pick<ClusterSuggestion, "socket" | "raw" | "notables">) =>
    call<{ ok: boolean; itemId: number; slot: string }>("apply_cluster_jewel", { socket: s.socket, raw: s.raw, notables: s.notables }),
};
