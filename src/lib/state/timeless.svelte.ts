import { engine, type TimelessResult, type TimelessWant } from "$lib/engine.svelte";
import { build } from "$lib/state/build.svelte";
import { m } from "$lib/paraglide/messages";
import { formatNumber } from "$lib/i18n/format";

class TimelessStore {
  private generation: number | null | undefined = undefined;
  ready = $state(false);
  jewelType = $state(2);
  conqueror = $state(1);
  socket = $state(0);
  allocatedOnly = $state(false);
  reach = $state(0);
  equip = $state(false);
  search = $state("");
  wanted = $state<TimelessWant[]>([]);
  keep = $state<string[]>([]);

  running = $state(false);
  progress = $state(0);
  checked = $state(0);
  total = $state(0);
  result = $state<TimelessResult | null>(null);
  selected = $state<number[]>([]);
  traded = $state<number[]>([]);
  /** Seed to the item id of its added jewel. */
  added = $state<Record<number, number>>({});
  note = $state("");

  private cancelled = false;
  private saved = "";
  private saveTimer: ReturnType<typeof setTimeout> | undefined;

  private get current() {
    return build.info?.generation ?? null;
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
    if (generation === this.generation) return;
    this.generation = generation;
    this.cancelled = true;
    clearTimeout(this.saveTimer);
    this.ready = false;
    this.jewelType = 2;
    this.conqueror = 1;
    this.socket = 0;
    this.allocatedOnly = false;
    this.reach = 0;
    this.equip = false;
    this.search = "";
    this.wanted = [];
    this.keep = [];
    this.clearResults();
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
    } catch (e) {
      build.error = String(e);
    }
    this.saved = JSON.stringify(this.setup());
    this.ready = true;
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

  /** A socket picked for the user, not by them, so it does not count as a change to the build. */
  adoptSocket(socket: number) {
    this.socket = socket;
    if (this.ready) this.saved = JSON.stringify({ ...JSON.parse(this.saved), socket });
  }

  setJewel(jewelType: number) {
    if (jewelType === this.jewelType) return;
    this.jewelType = jewelType;
    this.wanted = [];
    this.keep = [];
    this.clearResults();
  }

  private clearResults() {
    this.result = null;
    this.selected = [];
    this.traded = [];
    this.added = {};
    this.note = "";
  }

  async run() {
    if (!this.wanted.length || !this.socket || this.running) return;
    const generation = this.generation;
    this.running = true;
    this.cancelled = false;
    this.clearResults();
    this.progress = 0;
    this.checked = 0;
    const started = performance.now();
    try {
      let st = await engine.timelessSearchStart({
        jewelType: this.jewelType,
        socket: this.socket,
        desired: this.wanted.map((w) => ({ id: w.id, weight: w.weight, weight2: w.weight2, minWeight: w.minWeight })),
        protect: this.jewelType === 4 ? this.keep : undefined,
        socketFilter: this.allocatedOnly,
        socketFilterDistance: this.allocatedOnly ? this.reach : 0,
      });
      this.total = st.total;
      while (!st.done && !this.cancelled && generation === this.current) {
        st = await engine.timelessSearchStep(120);
        this.progress = st.progress;
        this.checked = st.checked;
        this.total = st.total;
      }
      if (generation !== this.current) return;
      const result = await engine.timelessSearchResult(200);
      this.result = result;
      const ms = performance.now() - started;
      const took = ms < 1000 ? `${Math.round(ms)}ms` : `${(ms / 1000).toFixed(1)}s`;
      this.note = m.timeless_summary({ found: formatNumber(result.found), total: formatNumber(result.total), took });
    } catch (e) {
      build.error = String(e);
    } finally {
      this.running = false;
    }
  }

  stop() {
    this.cancelled = true;
  }

  /** A seed already added is socketed again instead of copied; PoB refuses it. */
  async add(seed: number) {
    const result = this.result;
    const known = this.added[seed];
    if (!result || (known !== undefined && !this.equip)) return;
    const hit = result.results.find((r) => r.seed === seed);
    const out = await build.run(() =>
      engine.timelessAddSeed({
        jewelType: result.jewelType,
        conqueror: this.conqueror,
        seed,
        weight: hit?.weight ?? 0,
        socket: result.socket,
        equip: this.equip,
        itemId: known,
      }),
    );
    if (!out || result !== this.result) return;
    this.added = { ...this.added, [seed]: out.itemId };
    const name = `${result.jewelName} ${formatNumber(seed)}`;
    if (!out.added) this.note = out.socketed ? m.timeless_socketed({ name }) : m.timeless_not_socketed({ name });
    else
      this.note = out.socketed
        ? m.timeless_added_socketed({ name })
        : this.equip && !out.allocated
          ? m.timeless_added_unallocated({ name })
          : m.timeless_added({ name });
  }
}

export const timeless = new TimelessStore();
