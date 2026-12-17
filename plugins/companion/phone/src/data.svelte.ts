import type {
  BossEntry,
  BuildInfo,
  BuildSummary,
  ClassInfo,
  ConfigOption,
  ConfigState,
  ItemInfo,
  JewelRadius,
  SanityCheck,
  Sidebar,
  SidebarEnemy,
  SidebarRow,
  Skills,
  SlotsResponse,
  TreeState,
} from "$lib/engine.svelte";
import { auth, call, Unauthorized, watch, type Rev } from "./api";

export type Tab = "overview" | "tree" | "gear" | "skills" | "config";
export type Game = "poe1" | "poe2";
type Part = "core" | "sidebar" | "tree" | "gear" | "skills" | "config";

const FIELDS = [
  "FullDPS", "CombinedDPS", "TotalDPS", "TotalDotDPS", "AverageDamage", "AverageHit",
  "Speed", "CritChance", "CritMultiplier", "HitChance",
  "Life", "EnergyShield", "Mana", "Spirit", "TotalEHP",
  "FireResist", "ColdResist", "LightningResist", "ChaosResist",
  "PhysicalMaximumHitTaken", "FireMaximumHitTaken", "ColdMaximumHitTaken", "LightningMaximumHitTaken", "ChaosMaximumHitTaken",
  "Armour", "Evasion", "MeleeEvadeChance", "EffectiveBlockChance", "EffectiveSpellBlockChance", "EffectiveSpellSuppressionChance",
  "LifeRegenRecovery", "ManaRegenRecovery", "EnergyShieldRegenRecovery", "EffectiveMovementSpeedMod",
  "Minion.CombinedDPS", "Minion.TotalDPS",
  "FireResistOverCap", "ColdResistOverCap", "LightningResistOverCap", "ChaosResistOverCap",
];

type Change = "set_main_skill" | "set_main_skill_options" | "set_enemy";

const nf = new Map<number, Intl.NumberFormat>();
export function num(v: number, digits = 0): string {
  let f = nf.get(digits);
  if (!f) nf.set(digits, (f = new Intl.NumberFormat(undefined, { maximumFractionDigits: digits, minimumFractionDigits: digits })));
  return f.format(v);
}

class Phone {
  info = $state.raw<BuildInfo | null>(null);
  summary = $state.raw<BuildSummary | null>(null);
  stats = $state.raw<Record<string, number | string | boolean | null>>({});
  sanity = $state.raw<SanityCheck | null>(null);
  sidebar = $state.raw<SidebarRow[] | null>(null);
  enemy = $state.raw<SidebarEnemy | null>(null);
  bosses = $state.raw<BossEntry[] | null>(null);
  tree = $state.raw<TreeState | null>(null);
  slots = $state.raw<SlotsResponse | null>(null);
  items = $state.raw<ItemInfo[]>([]);
  skills = $state.raw<Skills | null>(null);
  config = $state.raw<ConfigState | null>(null);
  options = $state.raw<ConfigOption[] | null>(null);
  classes = $state.raw<ClassInfo[]>([]);
  radii = $state.raw<JewelRadius[]>([]);
  game = $state<Game>("poe2");
  latestTree = $state<string | null>(null);
  live = $state(false);
  lost = $state(false);
  failed = $state(false);
  /** A change from this phone is waiting for PoB to recalculate. */
  stale = $state(false);
  error = $state("");

  private gen = $state(0);
  private tick = $state(0);
  private loaded = new Map<Part, number>();
  private pending = new Map<Part, number>();
  private fails = 0;
  private perGame = "";
  private seen: Rev | null = null;

  n(key: string): number {
    const v = this.stats[key];
    return typeof v === "number" ? v : 0;
  }

  /** Loads a part for the current build revision; call it from an effect so a new revision reloads it. */
  need(part: Part) {
    const g = this.gen;
    void this.tick;
    if (!auth.token || this.loaded.get(part) === g || this.pending.get(part) === g) return;
    this.pending.set(part, g);
    this.load(part)
      .then(() => {
        this.loaded.set(part, g);
        this.fails = 0;
        this.failed = false;
      })
      .catch((e) => {
        if (e instanceof Unauthorized) {
          this.lost = true;
          return;
        }
        this.failed = true;
        if (++this.fails < 4) setTimeout(() => this.tick++, 1500 * this.fails);
      })
      .finally(() => {
        if (this.pending.get(part) === g) this.pending.delete(part);
      });
  }

  private async load(part: Part) {
    switch (part) {
      case "core": {
        const [info, summary, stats, sanity] = await Promise.all([
          call<BuildInfo>("get_build"),
          call<BuildSummary>("build_summary"),
          call<{ stats: Phone["stats"] }>("get_overview_stats", { fields: FIELDS }),
          call<SanityCheck>("sanity_check"),
        ]);
        this.info = info;
        this.summary = summary;
        this.stats = stats.stats;
        this.sanity = sanity;
        this.stale = false;
        await this.loadPerGame();
        return;
      }
      case "sidebar": {
        const side = await call<Sidebar>("get_sidebar");
        this.sidebar = side.rows;
        this.enemy = side.enemy ?? null;
        if (this.enemy?.hasMonsters && !this.bosses) this.bosses = (await call<{ bosses: BossEntry[] }>("list_bosses")).bosses;
        return;
      }
      case "tree":
        this.tree = await call<TreeState>("get_tree_state");
        return;
      case "gear": {
        const [slots, items] = await Promise.all([call<SlotsResponse>("list_slots"), call<{ items: ItemInfo[] }>("get_items")]);
        this.slots = slots;
        this.items = items.items;
        return;
      }
      case "skills":
        this.skills = await call<Skills>("get_skills");
        return;
      case "config": {
        const [config, options] = await Promise.all([
          call<ConfigState>("get_config"),
          this.options ? Promise.resolve(null) : call<{ options: ConfigOption[] }>("list_config_options"),
        ]);
        this.config = config;
        if (options) this.options = options.options;
        return;
      }
    }
  }

  private async loadPerGame() {
    const v = await call<{ game: string; latestTreeVersion: string }>("version");
    const game: Game = v.game === "poe1" ? "poe1" : "poe2";
    const key = `${game}:${v.latestTreeVersion}`;
    if (key === this.perGame) return;
    const [classes, radii] = await Promise.all([
      call<{ classes: ClassInfo[] }>("list_classes"),
      call<{ radii: JewelRadius[] }>("jewel_radii"),
    ]);
    this.game = game;
    this.latestTree = v.latestTreeVersion;
    this.classes = classes.classes;
    this.radii = radii.radii;
    this.options = null;
    this.bosses = null;
    this.perGame = key;
  }

  async change(method: Change, params: unknown): Promise<boolean> {
    this.stale = true;
    this.error = "";
    const gen = this.gen;
    try {
      const result = await call<unknown>(method, params);
      if (method === "set_enemy") this.enemy = result as SidebarEnemy;
      else this.skills = result as Skills;
      const rev = await call<Rev>("build_rev");
      if (!this.seen || rev.rev !== this.seen.rev || rev.build !== this.seen.build) this.gen++;
      else if (this.gen === gen) this.stale = false;
      this.seen = rev;
      return true;
    } catch (e) {
      if (e instanceof Unauthorized) this.lost = true;
      else this.error = e instanceof Error ? e.message : String(e);
      this.stale = false;
      return false;
    }
  }

  connect(): () => void {
    const stop = new AbortController();
    void (async () => {
      let wait = 1000;
      while (!stop.signal.aborted && !this.lost && auth.token) {
        try {
          await watch((r) => {
            this.live = true;
            const last = this.seen;
            if (last && (r.rev !== last.rev || r.build !== last.build || r.game !== last.game)) this.gen++;
            this.seen = r;
            wait = 1000;
          }, stop.signal);
        } catch (e) {
          if (e instanceof Unauthorized) this.lost = true;
        }
        this.live = false;
        if (stop.signal.aborted || this.lost) break;
        await new Promise((r) => setTimeout(r, wait));
        wait = Math.min(wait * 2, 15000);
      }
    })();
    return () => stop.abort();
  }
}

export const phone = new Phone();
