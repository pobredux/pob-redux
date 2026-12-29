import { engine, type TimelessGain, type TimelessInfo, type TimelessMeasure, type TimelessResult, type TimelessSeed, type TimelessWant } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { m } from "$lib/paraglide/messages";
import { formatNumber } from "$lib/i18n/format";

export type TimelessGoal = "dps" | "ehp" | "both" | "weights";

export interface TimelessOutcome {
  seed: number;
  seeds: number[];
  count: number;
  weight: number;
  nodes: { id: string; name: string; weight: number; targets: string[] }[];
  gain: TimelessGain | null;
}

const EXACT = 60;
const EXACT_BATCH = 6;
const TIE = 0.001;

const worth = (goal: TimelessGoal, x: { dps: number; ehp: number }) =>
  goal === "both" ? x.dps + x.ehp : goal === "ehp" ? x.ehp + TIE * x.dps : x.dps + TIE * x.ehp;

class TimelessStore {
  private generation: number | null | undefined = undefined;
  ready = $state(false);
  info = $state.raw<TimelessInfo | null>(null);
  jewelType = $state(1);
  conqueror = $state(1);
  socket = $state(0);
  allocatedOnly = $state(false);
  reach = $state(0);
  equip = $state(false);
  wanted = $state<TimelessWant[]>([]);
  need = $state<Record<string, number>>({});
  keep = $state<string[]>([]);
  extra = $state<string[]>([]);
  private pickedGoal = $state<TimelessGoal>("dps");

  phase = $state<"measure" | "search" | "exact" | null>(null);
  progress = $state(0);
  measured = $state.raw<TimelessMeasure | null>(null);
  outcomes = $state.raw<TimelessOutcome[] | null>(null);
  selected = $state<number[]>([]);
  traded = $state(0);
  added = $state<Record<number, number>>({});
  note = $state("");

  seed = $state<number | null>(null);
  shown = $state.raw<TimelessSeed | null>(null);
  gain = $state.raw<TimelessGain | null>(null);
  seedError = $state("");
  private seedRun = 0;

  private cancelled = false;
  private saved = "";
  private saveTimer: ReturnType<typeof setTimeout> | undefined;

  readonly running = $derived(this.phase !== null);
  readonly jewel = $derived(this.info?.jewels.find((j) => j.id === this.jewelType) ?? null);
  readonly socketNode = $derived(this.info?.sockets.find((s) => s.id === this.socket) ?? null);
  readonly measurable = $derived(this.socketNode?.allocated ?? false);
  /** Reclaimed Malevolence follows the allocated path, so it does nothing from an unallocated socket. */
  readonly blocked = $derived(this.jewel?.name === "abyss_special" && !this.measurable);
  readonly goal = $derived<TimelessGoal>(this.measurable ? this.pickedGoal : "weights");
  readonly effects = $derived.by(() => {
    const out = new Map<string, { dps: number; ehp: number }>();
    for (const e of this.measured?.effects ?? []) {
      const sum = out.get(e.id) ?? { dps: 0, ehp: 0 };
      out.set(e.id, { dps: sum.dps + e.dps * e.per, ehp: sum.ehp + e.ehp * e.per });
    }
    return out;
  });
  readonly batch = $derived.by(() => {
    const conquerors = (this.jewel?.conquerors.length ?? 4) - 1;
    return this.conqueror > 1 ? 30 : Math.floor(30 / Math.max(conquerors, 1));
  });
  readonly tradePool = $derived.by(() => {
    const all = this.outcomes ?? [];
    if (this.selected.length > 1) return all.filter((o) => this.selected.includes(o.seed)).flatMap((o) => o.seeds);
    const from = Math.max(all.findIndex((o) => o.seed === this.selected[0]), 0);
    return all.slice(from).flatMap((o) => o.seeds);
  });
  readonly tradeSeeds = $derived(this.tradePool.slice(this.traded, this.traded + this.batch));

  private get current() {
    return build.info?.generation ?? null;
  }

  private request() {
    return { jewelType: this.jewelType, socket: this.socket, conqueror: this.conqueror, extra: [...this.extra] };
  }

  private setup() {
    return {
      jewelType: this.jewelType,
      conqueror: this.conqueror,
      socket: this.socket,
      socketFilter: this.allocatedOnly,
      socketFilterDistance: this.reach,
      socketAllocate: this.equip,
      wanted: this.wanted.map((w) => ({ id: w.id, weight: w.weight, weight2: w.weight2, minWeight: w.minWeight })),
    };
  }

  async open() {
    const generation = this.current;
    if (generation === this.generation) return this.refresh();
    this.generation = generation;
    this.cancelled = true;
    clearTimeout(this.saveTimer);
    this.ready = false;
    this.info = null;
    this.jewelType = 1;
    this.conqueror = 1;
    this.socket = 0;
    this.allocatedOnly = false;
    this.reach = 0;
    this.equip = false;
    this.wanted = [];
    this.need = {};
    this.keep = [];
    this.extra = [];
    this.pickedGoal = "dps";
    this.clearResults();
    this.clearSeed();
    try {
      const s = await engine.timelessSetup();
      if (generation !== this.current) return;
      if (s.jewelType) {
        this.jewelType = s.jewelType;
        this.conqueror = s.conqueror ?? 1;
        this.wanted = s.wanted.map((w) => ({ id: w.id, weight: w.weight ?? undefined, weight2: w.weight2 ?? undefined, minWeight: w.minWeight ?? undefined }));
      }
      this.socket = s.socket ?? 0;
      this.allocatedOnly = s.socketFilter;
      this.reach = s.socketFilterDistance;
      this.equip = s.socketAllocate;
      const found = await engine.timelessInfo(this.jewelType, this.socket || undefined);
      if (generation !== this.current) return;
      if (!found.sockets.some((x) => x.id === this.socket)) {
        const pick = found.sockets.find((x) => x.jewel) ?? found.sockets.find((x) => x.allocated) ?? found.sockets[0];
        this.socket = pick?.id ?? 0;
        if (pick?.jewel && !s.jewelType) {
          this.jewelType = pick.jewel.jewelType;
          this.conqueror = pick.jewel.conqueror;
        }
      }
      await this.loadInfo();
    } catch (e) {
      build.error = String(e);
    }
    this.saved = JSON.stringify(this.setup());
    this.ready = true;
    this.showSocketed();
  }

  private async refresh() {
    await this.loadInfo();
    if (this.seed !== null) await this.check(this.seed);
  }

  private async loadInfo() {
    const generation = this.generation;
    const { jewelType, socket } = this;
    try {
      const info = await engine.timelessInfo(jewelType, socket || undefined);
      if (generation === this.generation && jewelType === this.jewelType && socket === this.socket) this.info = info;
    } catch (e) {
      build.error = String(e);
    }
  }

  private showSocketed() {
    const held = this.socketNode?.jewel;
    if (held?.jewelType === this.jewelType) {
      this.extra = held.extra.filter((line) => this.info?.extra.some((x) => x.line === line));
      void this.check(held.seed);
    } else this.clearSeed();
  }

  scheduleSave() {
    if (!this.ready) return;
    const setup = this.setup();
    if (JSON.stringify(setup) === this.saved || !setup.socket) return;
    const generation = this.generation;
    clearTimeout(this.saveTimer);
    this.saveTimer = setTimeout(() => {
      if (generation !== this.current) return;
      const text = JSON.stringify(setup);
      if (text === this.saved) return;
      this.saved = text;
      void build.run(() => engine.timelessSetupSave(setup), { user: false });
    }, 500);
  }

  async setJewel(jewelType: number) {
    if (jewelType === this.jewelType) return;
    this.jewelType = jewelType;
    this.conqueror = 1;
    this.wanted = [];
    this.need = {};
    this.keep = [];
    this.extra = [];
    this.clearResults();
    this.clearSeed();
    await this.loadInfo();
    this.showSocketed();
  }

  async setSocket(socket: number) {
    if (socket === this.socket) return;
    this.socket = socket;
    this.keep = [];
    this.clearResults();
    this.clearSeed();
    await this.loadInfo();
    this.showSocketed();
  }

  setConqueror(conqueror: number) {
    this.conqueror = conqueror;
    this.traded = 0;
    if (this.info?.radius.some((n) => n.keystone && n.allocated)) this.clearResults();
    if (this.seed !== null) void this.check(this.seed);
  }

  setExtra(index: number, line: string) {
    const lines = [this.extra[0] ?? "", this.extra[1] ?? ""];
    lines[index] = line;
    this.extra = lines.filter(Boolean);
    this.clearResults();
    if (this.seed !== null) void this.check(this.seed);
  }

  setGoal(goal: TimelessGoal) {
    if (goal === this.pickedGoal) return;
    this.pickedGoal = goal;
    this.outcomes = null;
    this.selected = [];
    this.traded = 0;
    this.note = "";
  }

  setNeed(id: string, count: number) {
    const { [id]: _, ...rest } = this.need;
    this.need = count > 0 ? { ...rest, [id]: count } : rest;
  }

  worth(id: string): number {
    const e = this.effects.get(id);
    return e ? worth(this.goal, e) : 0;
  }

  score(gain: { dps: number; ehp: number }) {
    return worth(this.goal, gain);
  }

  async showHeld() {
    const held = this.socketNode?.jewel;
    if (!held) return;
    if (held.jewelType !== this.jewelType) return this.setJewel(held.jewelType);
    this.selected = [];
    this.traded = 0;
    if (held.conqueror !== this.conqueror) this.setConqueror(held.conqueror);
    await this.check(held.seed);
  }

  private clearResults() {
    this.measured = null;
    this.outcomes = null;
    this.selected = [];
    this.traded = 0;
    this.added = {};
    this.note = "";
  }

  private clearSeed() {
    this.seedRun++;
    this.seed = null;
    this.shown = null;
    this.gain = null;
    this.seedError = "";
  }

  async check(seed: number, known: TimelessGain | null = null) {
    const run = ++this.seedRun;
    const { jewel, measurable } = this;
    this.seed = seed;
    this.gain = known;
    this.seedError = "";
    if (!jewel || !this.socket || this.blocked) return;
    const outside = !Number.isInteger(seed) || seed < jewel.seedMin || seed > jewel.seedMax;
    if (outside || seed % jewel.step !== 0) {
      this.shown = null;
      this.seedError = outside
        ? m.timeless_seed_invalid({ jewel: jewel.label, min: jewel.seedMin, max: jewel.seedMax })
        : m.timeless_seed_step({ jewel: jewel.label, step: jewel.step });
      return;
    }
    const request = this.request();
    try {
      const shown = await engine.timelessSeed({ ...request, seed });
      if (run !== this.seedRun) return;
      this.shown = shown;
      if (!measurable || known) return;
      const { results } = await engine.timelessMeasureSeeds({ ...request, seeds: [seed] });
      if (run === this.seedRun) this.gain = results[0] ?? null;
    } catch (e) {
      if (run === this.seedRun) this.seedError = String(e);
    }
  }

  select(outcome: TimelessOutcome, more: boolean) {
    this.traded = 0;
    if (more) {
      const on = this.selected.includes(outcome.seed);
      this.selected = on ? this.selected.filter((s) => s !== outcome.seed) : [...this.selected, outcome.seed];
      if (on) return;
    } else this.selected = [outcome.seed];
    void this.check(outcome.seed, outcome.gain);
  }

  private desired(goal: TimelessGoal): TimelessWant[] {
    if (goal === "weights") return this.wanted.map((w) => ({ id: w.id, weight: w.weight, weight2: w.weight2, minWeight: w.minWeight }));
    const out = new Map<string, TimelessWant>();
    for (const e of this.measured?.effects ?? []) {
      const want = out.get(e.id) ?? { id: e.id, weight: 0, weight2: 0, minCount: this.need[e.id] };
      want[e.second ? "weight2" : "weight"] = worth(goal, e);
      out.set(e.id, want);
    }
    return [...out.values()];
  }

  async run() {
    const goal = this.goal;
    if (!this.socket || this.running || this.blocked || (goal === "weights" && !this.wanted.length)) return;
    const generation = this.generation;
    const request = this.request();
    const live = () => !this.cancelled && generation === this.current;
    this.cancelled = false;
    this.clearResults();
    this.progress = 0;
    this.phase = goal === "weights" ? "search" : "measure";
    const started = performance.now();
    try {
      if (goal !== "weights") {
        let step = await engine.timelessMeasureStart(request);
        while (!step.done && live()) {
          step = await engine.timelessMeasureStep(200);
          this.progress = step.checked / Math.max(step.total, 1);
        }
        if (!live()) return;
        this.measured = step;
      }
      this.phase = "search";
      this.progress = 0;
      const taken = goal !== "weights" || this.allocatedOnly;
      let st = await engine.timelessSearchStart({
        jewelType: request.jewelType,
        socket: request.socket,
        extra: request.extra,
        desired: this.desired(goal),
        loss: goal === "weights" ? undefined : (this.measured?.loss ?? []).map((l) => ({ id: l.id, weight: worth(goal, l) })),
        protect: this.jewel?.name === "templar" ? this.keep : undefined,
        socketFilter: taken,
        socketFilterDistance: goal === "weights" && this.allocatedOnly ? this.reach : 0,
      });
      while (!st.done && live()) {
        st = await engine.timelessSearchStep(120);
        this.progress = st.progress;
      }
      if (generation !== this.current) return;
      const result: TimelessResult = await engine.timelessSearchResult(200);
      let outcomes: TimelessOutcome[] = result.results.map((r) => ({ ...r, gain: null }));
      this.outcomes = outcomes;

      if (this.measurable && outcomes.length) {
        this.phase = "exact";
        this.progress = 0;
        const top = outcomes.slice(0, EXACT);
        for (let i = 0; i < top.length && live(); i += EXACT_BATCH) {
          const { results } = await engine.timelessMeasureSeeds({ ...request, seeds: top.slice(i, i + EXACT_BATCH).map((o) => o.seed) });
          const gains = new Map(results.map((g) => [g.seed, g]));
          outcomes = outcomes.map((o) => (gains.has(o.seed) ? { ...o, gain: gains.get(o.seed)! } : o));
          this.outcomes = outcomes;
          this.progress = (i + EXACT_BATCH) / top.length;
        }
        if (goal !== "weights") {
          const known = outcomes.filter((o) => o.gain).sort((a, b) => worth(goal, b.gain!) - worth(goal, a.gain!));
          this.outcomes = outcomes = [...known, ...outcomes.filter((o) => !o.gain)];
        }
      }
      if (generation !== this.current) return;
      if (outcomes[0]) this.select(outcomes[0], false);
      const ms = performance.now() - started;
      const took = ms < 1000 ? `${Math.round(ms)}ms` : `${(ms / 1000).toFixed(1)}s`;
      this.note = m.timeless_summary({ found: formatNumber(result.found), total: formatNumber(result.total), took });
    } catch (e) {
      build.error = String(e);
    } finally {
      this.phase = null;
    }
  }

  stop() {
    this.cancelled = true;
  }

  /** A seed already added is socketed again instead of copied; PoB refuses it. */
  async add(equip: boolean) {
    const seed = this.seed;
    if (seed === null || !this.shown) return;
    const known = this.added[seed];
    if (known !== undefined && !equip) return;
    const request = this.request();
    const label = this.jewel?.label ?? "";
    const base = this.gain;
    const out = await build.run(() =>
      engine.timelessAddSeed({
        ...request,
        seed,
        weight: this.outcomes?.find((o) => o.seed === seed)?.weight ?? 0,
        equip,
        itemId: known,
      }),
    );
    if (!out) return;
    this.added = { ...this.added, [seed]: out.itemId };
    const name = `${label} ${formatNumber(seed)}`;
    if (!out.added) this.note = out.socketed ? m.timeless_socketed({ name }) : m.timeless_not_socketed({ name });
    else
      this.note = out.socketed
        ? m.timeless_added_socketed({ name })
        : equip && !out.allocated
          ? m.timeless_added_unallocated({ name })
          : m.timeless_added({ name });
    if (!out.socketed) return;
    const against = (v: number, now: number) => (now > -100 ? ((100 + v) / (100 + now)) * 100 - 100 : v);
    if (base && this.outcomes) {
      this.outcomes = this.outcomes.map((o) => (o.gain ? { ...o, gain: { ...o.gain, dps: against(o.gain.dps, base.dps), ehp: against(o.gain.ehp, base.ehp) } } : o));
    }
    await this.refresh();
  }
}

export const timeless = new TimelessStore();
