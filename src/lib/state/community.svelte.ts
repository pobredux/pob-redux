import {
  communityApi,
  CommunityError,
  type CommunityBuild,
  type CommunityChanges,
  type CommunityDetail,
  type CommunityDraft,
  type CommunityFacetCounts,
  type CommunityFacets,
  type CommunityGame,
  type CommunityMeta,
  type CommunityQuery,
  type CommunitySort,
  type CommunitySuggestion,
  type FacetKey,
} from "$lib/engine.svelte";
import { game } from "$lib/state/game.svelte";
import { ggg } from "$lib/state/ggg.svelte";
import { m } from "$lib/paraglide/messages";

const CACHE_MS = 5 * 60_000;
const MAX_FACET_VALUES = 20;
const SUGGEST_MIN = 2;
const NO_FACETS: CommunityFacets = {
  main_skill: null,
  weapon: null,
  supports: [],
  skills: [],
  spirit: [],
  keystones: [],
  notables: [],
  anoints: [],
  uniques: [],
};

export function communityMessage(e: unknown): string {
  if (!(e instanceof CommunityError)) return e instanceof Error ? e.message : String(e);
  switch (e.code) {
    case "rate_limited":
      return m.community_error_rate_limited();
    case "banned":
      return m.community_error_banned();
    case "ggg_rejected":
    case "unauthorized":
      return m.community_error_sign_in();
    case "ggg_unavailable":
    case "unavailable":
      return m.community_error_unavailable();
    case "not_found":
      return m.community_error_not_found();
    default:
      return e.message;
  }
}

class CommunityStore {
  meta = $state<CommunityMeta | null>(null);
  view = $state<"browse" | "mine">("browse");
  patch = $state("");
  cls = $state("");
  asc = $state("");
  tag = $state("");
  q = $state("");
  sort = $state<CommunitySort>("new");
  searchSort = $state<CommunitySort>("match");
  facets =$state<Partial<Record<FacetKey, string[]>>>({});
  counts = $state<CommunityFacetCounts | null>(null);
  countsLoading = $state(false);
  builds = $state<CommunityBuild[]>([]);
  page = $state(1);
  more = $state(false);
  loading = $state(false);
  loadingMore = $state(false);
  error = $state<string | null>(null);
  selected = $state<CommunityDetail | null>(null);
  selecting = $state<string | null>(null);
  selectError = $state<string | null>(null);
  mine = $state<CommunityBuild[] | null>(null);
  mineLoading = $state(false);
  voted = $state<string[]>([]);
  #cache = new Map<string, { at: number; value: unknown }>();
  #game: CommunityGame | null = null;
  #seq = 0;

  get gameMeta() {
    return this.meta?.games[game.current] ?? null;
  }

  get searching() {
    return this.q.trim().length > 0;
  }

  get activeSort() {
    return this.searching ? this.searchSort : this.sort;
  }

  setSort(sort: CommunitySort) {
    if (this.searching) this.searchSort = sort;
    else this.sort = sort;
    void this.search();
  }

  get facetCount() {
    return Object.values(this.facets).reduce((n, v) => n + (v?.length ?? 0), 0);
  }

  get filtered() {
    return !!(this.patch || this.cls || this.asc || this.tag || this.q.trim() || this.facetCount);
  }

  get facetsFull() {
    return this.facetCount >= MAX_FACET_VALUES;
  }

  hasFacet(key: FacetKey, value: string) {
    return this.facets[key]?.includes(value) ?? false;
  }

  clearFacet(key: FacetKey) {
    const { [key]: _, ...others } = this.facets;
    this.facets = others;
    void this.search();
  }

  toggleFacet(key: FacetKey, value: string) {
    const current = this.facets[key] ?? [];
    if (current.includes(value)) {
      const rest = current.filter((v) => v !== value);
      const { [key]: _, ...others } = this.facets;
      this.facets = rest.length ? { ...others, [key]: rest } : others;
    } else {
      if (this.facetCount >= MAX_FACET_VALUES) return;
      this.facets = { ...this.facets, [key]: [...current, value] };
    }
    void this.search();
  }

  owns(slug: string) {
    return this.mine?.some((b) => b.slug === slug) ?? false;
  }

  #fresh<T>(key: string): T | undefined {
    const hit = this.#cache.get(key);
    return hit && Date.now() - hit.at < CACHE_MS ? (hit.value as T) : undefined;
  }

  async #cached<T>(key: string, load: () => Promise<T>): Promise<T> {
    const hit = this.#fresh<T>(key);
    if (hit !== undefined) return hit;
    const value = await load();
    this.#cache.set(key, { at: Date.now(), value });
    return value;
  }

  async open() {
    if (this.#game !== game.current) {
      this.#game = game.current;
      this.patch = this.cls = this.asc = this.tag = this.q = "";
      this.facets = {};
      this.counts = null;
      this.selected = null;
      this.view = "browse";
      this.builds = [];
    }
    this.loading = true;
    this.error = null;
    try {
      this.meta ??= await this.#cached("meta", () => communityApi.meta());
    } catch (e) {
      this.error = communityMessage(e);
      this.loading = false;
      return;
    }
    await Promise.all([this.search(), this.loadMine()]);
  }

  clearFilters() {
    this.patch = this.cls = this.asc = this.tag = this.q = "";
    this.facets = {};
    void this.search();
  }

  #query(page: number): CommunityQuery {
    return {
      game: game.current,
      patch: this.patch,
      class: this.cls,
      ascendancy: this.asc,
      q: this.q.trim(),
      tag: this.tag,
      sort: this.activeSort,
      page,
      facets: this.facets,
    };
  }

  async #loadCounts(query: CommunityQuery, seq: number) {
    this.countsLoading = true;
    try {
      const counts = await this.#cached(`facets:${JSON.stringify({ ...query, page: 1, sort: "" })}`, () => communityApi.facets(query));
      if (seq === this.#seq) this.counts = counts;
    } catch {
      if (seq === this.#seq) this.counts = null;
    } finally {
      if (seq === this.#seq) this.countsLoading = false;
    }
  }

  async search(next = false) {
    const page = next ? this.page + 1 : 1;
    const query = this.#query(page);
    const seq = ++this.#seq;
    this.loading = true;
    this.loadingMore = next;
    this.error = null;
    if (!next) void this.#loadCounts(query, seq);
    try {
      const r = await this.#cached(`list:${JSON.stringify(query)}`, () => communityApi.list(query));
      if (seq !== this.#seq) return;
      this.builds = next ? [...this.builds, ...r.builds] : r.builds;
      this.page = page;
      this.more = r.more;
    } catch (e) {
      if (seq === this.#seq) this.error = communityMessage(e);
    } finally {
      if (seq === this.#seq) this.loading = this.loadingMore = false;
    }
  }

  async suggest(text: string): Promise<CommunitySuggestion[]> {
    const q = text.trim();
    if (q.length < SUGGEST_MIN) return [];
    try {
      const r = await this.#cached(`suggest:${game.current}:${q.toLowerCase()}`, () => communityApi.suggest(game.current, q));
      return r.suggestions;
    } catch {
      return [];
    }
  }

  // A cached build is shown synchronously so the details skeleton never flashes.
  async select(slug: string | null, fresh = false) {
    this.selectError = null;
    if (!slug) {
      this.selected = this.selecting = null;
      return;
    }
    const hit = fresh ? undefined : this.#fresh<CommunityDetail>(`build:${slug}`);
    if (hit) {
      this.selected = hit;
      this.selecting = null;
      return;
    }
    this.selecting = slug;
    try {
      const detail = fresh ? await communityApi.detail(slug, true) : await this.#cached(`build:${slug}`, () => communityApi.detail(slug));
      if (this.selecting === slug) this.selected = detail;
    } catch (e) {
      if (this.selecting !== slug) return;
      const own = this.mine?.find((b) => b.slug === slug);
      if (own && e instanceof CommunityError && e.code === "not_found") this.selected = { ...own, notes: "", revisions: [], facets: NO_FACETS };
      else this.selectError = communityMessage(e);
    } finally {
      if (this.selecting === slug) this.selecting = null;
    }
  }

  async loadMine() {
    if (!ggg.account) {
      this.mine = null;
      this.voted = [];
      return;
    }
    this.mineLoading = true;
    try {
      const [mine, votes] = await Promise.all([communityApi.mine(), communityApi.myVotes()]);
      this.mine = mine.builds.filter((b) => b.game === game.current);
      this.voted = votes.slugs;
    } catch {
      this.mine = null;
    } finally {
      this.mineLoading = false;
    }
  }

  #patch(slug: string, change: Partial<CommunityBuild>) {
    this.builds = this.builds.map((b) => (b.slug === slug ? { ...b, ...change } : b));
    if (this.selected?.slug === slug) this.selected = { ...this.selected, ...change };
  }

  async vote(slug: string) {
    const on = !this.voted.includes(slug);
    const r = await communityApi.vote(slug, on);
    this.voted = on ? [...this.voted, slug] : this.voted.filter((s) => s !== slug);
    this.#patch(slug, { votes: r.votes });
    this.#cache.clear();
  }

  async publish(draft: CommunityDraft) {
    const b = await communityApi.publish(draft);
    this.#cache.clear();
    await this.loadMine();
    await this.select(b.slug, true);
    void this.search();
    return b;
  }

  async update(slug: string, changes: CommunityChanges) {
    const b = await communityApi.update(slug, changes);
    this.#cache.clear();
    this.#patch(slug, b);
    await this.loadMine();
    await this.select(slug, true);
    return b;
  }

  async remove(slug: string) {
    await communityApi.remove(slug);
    this.#cache.clear();
    if (this.selected?.slug === slug) this.selected = null;
    this.builds = this.builds.filter((b) => b.slug !== slug);
    await this.loadMine();
  }

  report(slug: string, reason: string) {
    return communityApi.report(slug, reason);
  }

  imported(slug: string) {
    void communityApi.imported(slug).catch(() => {});
  }

  code(hash: string) {
    return this.#cached(`code:${hash}`, () => communityApi.code(hash));
  }
}

export const community = new CommunityStore();
