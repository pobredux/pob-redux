<script lang="ts">
  import { onMount, untrack, type Snippet } from "svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { save } from "@tauri-apps/plugin-dialog";
  import {
    engine,
    communityGameBuild,
    communityPatchName,
    listGameBuilds,
    writeTextFile,
    CommunityError,
    FACET_KEYS,
    type CommunityBuild,
    type CommunityFacets,
    type CommunitySort,
    type CommunitySuggestion,
    type FacetKey,
  } from "$lib/engine.svelte";
  import { community, communityMessage } from "$lib/state/community.svelte";
  import { build } from "$lib/state/build.svelte";
  import { ggg } from "$lib/state/ggg.svelte";
  import { game, GAME_LABEL } from "$lib/state/game.svelte";
  import { confirm } from "$lib/state/confirm.svelte";
  import CardHead from "$lib/components/CardHead.svelte";
  import GameSwitch from "$lib/components/GameSwitch.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import Spinner from "$lib/components/Spinner.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { m } from "$lib/paraglide/messages";
  import { pluginList } from "$lib/view-registry";
  import { plugins } from "$lib/state/plugins.svelte";
  import { readAttribution, sourceAttribution, type BuildSource } from "$lib/build-source";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { formatDate, formatNumber } from "$lib/i18n/format";

  let {
    art,
    colour,
    searchEl = $bindable(),
  }: {
    art: Snippet<[string | null, string | null, number]>;
    colour: (cls: string | null, asc: string | null) => string | undefined;
    searchEl?: HTMLInputElement;
  } = $props();

  const MAX_TAGS = 5;
  const MAX_FACET_VALUES = 20;
  const FACET_SHOWN = 6;
  const DETAIL_SHOWN = 12;
  const SINGLE_FACETS: FacetKey[] = ["main_skill", "weapon"];
  const FACET_LABEL: Record<FacetKey, () => string> = {
    main_skill: m.community_facet_main_skill,
    supports: m.community_facet_supports,
    skills: m.community_facet_skills,
    spirit: m.community_facet_spirit,
    uniques: m.community_facet_uniques,
    keystones: m.community_facet_keystones,
    notables: m.community_facet_notables,
    anoints: m.community_facet_anoints,
    weapon: m.community_facet_weapon,
  };

  let flash = $state<string | null>(null);
  let flashTimer: ReturnType<typeof setTimeout> | undefined;
  function say(msg: string) {
    flash = msg;
    clearTimeout(flashTimer);
    flashTimer = setTimeout(() => (flash = null), 2500);
  }

  type Action = "open" | "copy" | "planner" | "vote" | "publish" | "save" | "replace" | "delete" | "report";

  let panel = $state<"detail" | "share" | "edit">("detail");
  let pending = $state<Action | null>(null);
  const busy = $derived(pending !== null);
  let error = $state<string | null>(null);
  let duplicate = $state<string | null>(null);
  let title = $state("");
  let tags = $state<string[]>([]);
  let notes = $state("");
  let rights = $state(false);
  let provenance = $state<BuildSource | null>(null);
  let sourceId = $state("");
  const sources = $derived(pluginList().filter((p) => plugins.on(p.id) && p.games.includes(game.current)).flatMap((p) =>
    (p.communitySources ?? []).filter((s) => !s.game || s.game === game.current).map((s) => ({ ...s, key: `${p.id}:${s.id}` }))));
  const activeSource = $derived(sources.find((s) => s.key === sourceId));
  $effect(() => { if (sourceId && !activeSource) sourceId = ""; });
  let reporting = $state(false);
  let reason = $state("");
  let expanded = $state<Partial<Record<FacetKey, boolean>>>({});
  let facetFind = $state<Partial<Record<FacetKey, string>>>({});
  let detailOpen = $state<FacetKey[]>([]);

  onMount(() => void community.open());

  let signedIn = !!ggg.account;
  $effect(() => {
    const now = !!ggg.account;
    untrack(() => {
      if (now !== signedIn) void community.loadMine();
      signedIn = now;
    });
  });

  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let suggestTimer: ReturnType<typeof setTimeout> | undefined;
  let remote = $state<CommunitySuggestion[]>([]);
  let suggestOpen = $state(false);
  let suggestActive = $state(-1);
  let suggestSeq = 0;

  function onSearchInput() {
    clearTimeout(searchTimer);
    clearTimeout(suggestTimer);
    suggestOpen = true;
    suggestActive = -1;
    searchTimer = setTimeout(() => community.search(), 300);
    suggestTimer = setTimeout(loadSuggestions, 150);
  }

  async function loadSuggestions() {
    const seq = ++suggestSeq;
    const found = await community.suggest(community.q);
    if (seq === suggestSeq) remote = found;
  }

  type Suggestion = { kind: "facet"; key: FacetKey; value: string } | { kind: "class" | "ascendancy" | "tag"; value: string };
  const SUGGEST_SHOWN = 8;

  function startsWord(value: string, text: string) {
    const v = value.toLowerCase();
    return v.startsWith(text) || v.includes(` ${text}`) || v.includes(`-${text}`);
  }

  // Older answers stay valid while typing on: a longer text only narrows them.
  const suggestions = $derived.by((): Suggestion[] => {
    const text = community.q.trim().toLowerCase();
    if (text.length < 2) return [];
    const local: Suggestion[] = [
      ...classes.filter((c) => c.name !== community.cls && startsWord(c.name, text)).map((c) => ({ kind: "class" as const, value: c.name })),
      ...classes
        .flatMap((c) => c.ascendancies)
        .filter((a) => a !== community.asc && startsWord(a, text))
        .map((a) => ({ kind: "ascendancy" as const, value: a })),
      ...(community.meta?.tags ?? []).filter((t) => t !== community.tag && startsWord(t, text)).map((t) => ({ kind: "tag" as const, value: t })),
    ];
    const facets = remote
      .filter((s) => startsWord(s.value, text) && !community.hasFacet(s.facet, s.value))
      .map((s) => ({ kind: "facet" as const, key: s.facet, value: s.value }));
    return [...local, ...facets].slice(0, SUGGEST_SHOWN);
  });
  const suggestShown = $derived(suggestOpen && suggestions.length > 0);

  const suggestKey = (s: Suggestion) => `${s.kind === "facet" ? s.key : s.kind}:${s.value}`;
  function suggestKind(s: Suggestion) {
    if (s.kind === "facet") return FACET_LABEL[s.key]();
    if (s.kind === "class") return m.community_suggest_class();
    if (s.kind === "ascendancy") return m.community_suggest_ascendancy();
    return m.community_suggest_tag();
  }

  function pickSuggestion(s: Suggestion) {
    if (s.kind === "facet" && community.facetsFull) {
      say(m.community_facet_limit({ count: MAX_FACET_VALUES }));
      return;
    }
    clearTimeout(searchTimer);
    clearTimeout(suggestTimer);
    suggestOpen = false;
    suggestActive = -1;
    community.q = "";
    community.view = "browse";
    if (s.kind === "facet") community.toggleFacet(s.key, s.value);
    else if (s.kind === "class") pickClass(s.value);
    else if (s.kind === "ascendancy") pickAscendancy(s.value);
    else pickTag(s.value);
  }

  function onSearchKey(e: KeyboardEvent) {
    const list = suggestShown ? suggestions : [];
    if ((e.key === "ArrowDown" || e.key === "ArrowUp") && list.length) {
      e.preventDefault();
      const n = list.length;
      suggestActive = e.key === "ArrowDown" ? (suggestActive + 1) % n : suggestActive <= 0 ? n - 1 : suggestActive - 1;
    } else if (e.key === "Enter") {
      e.preventDefault();
      const s = list[suggestActive];
      if (s) pickSuggestion(s);
      else {
        clearTimeout(searchTimer);
        suggestOpen = false;
        void community.search();
      }
    } else if (e.key === "Escape" && list.length) {
      e.preventDefault();
      e.stopPropagation();
      suggestOpen = false;
    }
  }

  const meta = $derived(community.gameMeta);
  const classes = $derived(meta?.classes ?? []);
  const patches = $derived(meta?.patches ?? []);
  const openPatch = $derived(build.info?.treeVersion ? communityPatchName(build.info.treeVersion) : null);
  const ascendancies = $derived(community.cls ? (classes.find((c) => c.name === community.cls)?.ascendancies ?? []) : classes.flatMap((c) => c.ascendancies));
  const shown = $derived(community.view === "mine" ? (community.mine ?? []) : community.builds);
  const listBusy = $derived(community.view === "mine" ? community.mineLoading : community.loading);
  const firstLoad = $derived(listBusy && shown.length === 0);
  const refreshing = $derived(listBusy && shown.length > 0 && !community.loadingMore);
  const sel = $derived(community.selected);
  const active = $derived(community.selecting ?? sel?.slug);
  const own = $derived(sel ? community.owns(sel.slug) : false);
  const voted = $derived(sel ? community.voted.includes(sel.slug) : false);
  const total = $derived(community.counts?.total ?? 0);

  function facetDisplay(key: FacetKey, value: string): string {
    if (key === "main_skill" || key === "supports" || key === "skills" || key === "spirit") return gameLocale.gem(value);
    if (key === "keystones" || key === "notables" || key === "anoints") return gameLocale.passive(value);
    if (key === "uniques") return gameLocale.unique(value);
    if (key === "weapon") return gameLocale.itemClass(value);
    return value;
  }

  const facetGroups = $derived(
    FACET_KEYS.map((key) => {
      const counted = community.counts?.facets[key] ?? [];
      const picked = community.facets[key] ?? [];
      const values = [...picked.filter((v) => !counted.some((c) => c.value === v)).map((value) => ({ value, count: 0 })), ...counted];
      const find = (facetFind[key] ?? "").trim();
      const matched = find ? values.filter((v) => gameLocale.matches(v.value, facetDisplay(key, v.value), find)) : values;
      const open = !!expanded[key];
      const shown = open ? matched : matched.filter((v, i) => i < FACET_SHOWN || picked.includes(v.value));
      return { key, values, shown, open, total: community.counts?.totals?.[key] ?? total };
    }).filter((g) => g.values.length > 0),
  );

  function facetList(f: CommunityFacets, key: FacetKey): string[] {
    const v = f[key];
    return Array.isArray(v) ? v : v ? [v] : [];
  }

  type FacetCard = "skills" | "passives" | "items";
  type CardKey = "stats" | "notes" | FacetCard | "versions";
  const CARD_FACETS: Record<FacetCard, FacetKey[]> = {
    skills: ["main_skill", "supports", "skills", "spirit"],
    passives: ["keystones", "notables", "anoints"],
    items: ["uniques", "weapon"],
  };
  const CARD_LABEL: Record<FacetCard, () => string> = {
    skills: m.community_card_skills,
    passives: m.community_card_passives,
    items: m.community_card_items,
  };
  const CARDS_KEY = "pob-redux:community-cards";
  const CLOSED_FIRST: CardKey[] = ["versions"];

  let toggledCards = $state<CardKey[]>(loadCards());
  function loadCards(): CardKey[] {
    try {
      const saved = JSON.parse(localStorage.getItem(CARDS_KEY) ?? "[]");
      return Array.isArray(saved) ? saved.filter((k): k is CardKey => typeof k === "string") : [];
    } catch {
      return [];
    }
  }
  const cardOpen = (key: CardKey) => toggledCards.includes(key) === CLOSED_FIRST.includes(key);
  function toggleCard(key: CardKey) {
    toggledCards = toggledCards.includes(key) ? toggledCards.filter((k) => k !== key) : [...toggledCards, key];
    try {
      localStorage.setItem(CARDS_KEY, JSON.stringify(toggledCards));
    } catch {}
  }

  const detailCards = $derived(
    sel?.facets
      ? (Object.keys(CARD_FACETS) as FacetCard[])
          .map((card) => ({ card, groups: CARD_FACETS[card].map((key) => ({ key, values: facetList(sel.facets, key) })).filter((g) => g.values.length > 0) }))
          .filter((c) => c.groups.length > 0)
      : [],
  );

  type NoteBlock = { kind: "p" | "ul" | "ol"; lines: string[] };
  const BULLET = /^\s*[-*•]\s+/;
  const NUMBERED = /^\s*\d+[.)]\s+/;
  function noteBlocks(text: string): NoteBlock[] {
    const blocks: NoteBlock[] = [];
    for (const chunk of text.replace(/\r\n/g, "\n").split(/\n\s*\n/)) {
      const start = blocks.length;
      for (const raw of chunk.split("\n")) {
        if (!raw.trim()) continue;
        const kind: NoteBlock["kind"] = BULLET.test(raw) ? "ul" : NUMBERED.test(raw) ? "ol" : "p";
        const line = raw.replace(kind === "ul" ? BULLET : kind === "ol" ? NUMBERED : /^\s+/, "").trimEnd();
        const last = blocks.length > start ? blocks[blocks.length - 1] : undefined;
        if (last?.kind === kind) last.lines.push(line);
        else blocks.push({ kind, lines: [line] });
      }
    }
    return blocks;
  }
  const noteView = $derived(sel?.notes ? noteBlocks(sel.notes) : []);

  function percent(count: number, of: number) {
    if (!of || !count) return "0%";
    const p = (count / of) * 100;
    return p < 1 ? "<1%" : `${Math.round(p)}%`;
  }

  function pickFacet(key: FacetKey, value: string) {
    community.view = "browse";
    if (!community.hasFacet(key, value) && community.facetsFull) {
      say(m.community_facet_limit({ count: MAX_FACET_VALUES }));
      return;
    }
    community.toggleFacet(key, value);
  }

  function toggleExpanded(key: FacetKey) {
    expanded = { ...expanded, [key]: !expanded[key] };
    if (!expanded[key]) facetFind = { ...facetFind, [key]: "" };
  }

  function pickPatch(p: string) {
    community.view = "browse";
    community.patch = p;
    void community.search();
  }
  function clearDropdowns() {
    community.patch = community.cls = community.asc = "";
    void community.search();
  }
  function pickClass(c: string) {
    community.cls = c;
    if (c && community.asc && !classes.find((x) => x.name === c)?.ascendancies.includes(community.asc)) community.asc = "";
    void community.search();
  }
  function pickAscendancy(a: string) {
    community.asc = a;
    const parent = a ? classes.find((c) => c.ascendancies.includes(a)) : null;
    if (parent) community.cls = parent.name;
    void community.search();
  }
  function pickTag(t: string) {
    community.view = "browse";
    community.tag = community.tag === t ? "" : t;
    void community.search();
  }
  function pickSort(s: CommunitySort) {
    community.setSort(s);
  }
  function pickView(v: "browse" | "mine") {
    community.view = v;
    if (v === "mine") void community.loadMine();
  }

  function select(b: CommunityBuild) {
    panel = "detail";
    reporting = false;
    error = null;
    detailOpen = [];
    void community.select(b.slug);
  }

  const fmtDate = (iso: string) => formatDate(iso, { year: "2-digit", month: "short", day: "numeric" });
  const who = (b: CommunityBuild) => gameLocale.className(b.ascendancy ?? b.class);

  function statCells(b: CommunityBuild) {
    const f = (v: number | null) => (v === null ? null : formatNumber(Math.round(v)));
    return [
      { label: m.builds_stat_life(), value: f(b.stats.life), color: "var(--c-life)" },
      { label: m.builds_stat_es(), value: f(b.stats.energy_shield), color: "var(--c-es)" },
      { label: m.builds_stat_ehp(), value: f(b.stats.ehp), color: null },
      { label: m.builds_stat_dps(), value: f(b.stats.dps), color: null },
    ];
  }

  async function signedInOrAsk() {
    if (ggg.account) return true;
    try {
      return await ggg.signIn();
    } catch (e) {
      error = String(e);
      return false;
    }
  }

  async function run(action: Action, task: () => Promise<unknown>) {
    pending = action;
    error = null;
    try {
      await task();
    } catch (e) {
      error = communityMessage(e);
    } finally {
      pending = null;
    }
  }

  async function openSelected() {
    const b = sel;
    if (!b || build.busy > 0) return;
    if (
      build.info?.unsaved &&
      !(await confirm.ask({
        title: m.community_open_unsaved_title(),
        message: m.community_open_unsaved_message(),
        ok: m.community_open_unsaved_ok(),
        cancel: m.common_cancel(),
      }))
    )
      return;
    await run("open", async () => {
      const code = await community.code(b.code_hash);
      if (await build.loadCode(code, b.title, false)) community.imported(b.slug);
    });
  }

  function copyCode() {
    const b = sel;
    if (!b) return;
    void run("copy", async () => {
      await writeText(await community.code(b.code_hash));
      say(m.community_code_copied());
    });
  }

  async function saveBuildFile() {
    const b = sel;
    if (!b) return;
    let dir = "";
    try {
      dir = (await listGameBuilds(localStorage.getItem("pob-redux:planner-dir") || undefined)).dir;
    } catch {}
    const name = b.title.replace(/[\\/:*?"<>|]/g, "").trim() || "build";
    const picked = await save({ defaultPath: dir ? `${dir}/${name}.build` : `${name}.build`, filters: [{ name: "Game Build Planner", extensions: ["build"] }] });
    if (!picked) return;
    const target = /\.build$/i.test(picked) ? picked : `${picked}.build`;
    await run("planner", async () => {
      const r = await communityGameBuild(await community.code(b.code_hash), b.title, b.author.replace(/#\d+$/, ""));
      const f = r.files[0];
      if (!f) throw new Error(m.community_build_file_failed());
      await writeTextFile(target, f.json);
      say(m.import_saved_build_file({ passives: f.passives, skills: f.skills, gear: f.gear }));
    });
  }

  async function vote() {
    const b = sel;
    if (!b || !(await signedInOrAsk())) return;
    await run("vote", () => community.vote(b.slug));
  }

  async function openCode() {
    const r = await build.run(() => engine.saveBuildCode(), { sync: false });
    if (!r) throw new Error(m.community_share_needs_build());
    return r.code;
  }

  async function openFacets() {
    try {
      return await engine.communityFacets();
    } catch {
      return undefined;
    }
  }

  async function startShare() {
    provenance = readAttribution((await engine.getNotes()).text);
    sourceId = "";
    panel = "share";
    error = null;
    duplicate = null;
    title = build.info?.name ?? "";
    tags = [];
    notes = provenance ? sourceAttribution(provenance).split("\n").map(l => l.length > 470 ? `${l.slice(0, 469)}…` : l).join("\n") : "";
    rights = false;
  }

  function startEdit() {
    if (!sel) return;
    panel = "edit";
    error = null;
    title = sel.title;
    tags = [...sel.tags];
    notes = sel.notes;
  }

  function toggleTag(t: string) {
    if (tags.includes(t)) tags = tags.filter((x) => x !== t);
    else if (tags.length < MAX_TAGS) tags = [...tags, t];
  }

  async function publish() {
    if (provenance && !rights) return;
    if (!(await signedInOrAsk())) return;
    duplicate = null;
    await run("publish", async () => {
      try {
        await community.publish({ game: game.current, title, notes, tags, code: await openCode(), facets: await openFacets() });
        panel = "detail";
        say(m.community_published());
      } catch (e) {
        if (e instanceof CommunityError && e.code === "duplicate" && e.slug) {
          duplicate = e.slug;
          throw new Error(m.community_duplicate());
        }
        throw e;
      }
    });
  }

  async function showDuplicate() {
    if (!duplicate) return;
    panel = "detail";
    community.view = "mine";
    await community.select(duplicate, true);
    duplicate = null;
  }

  async function saveEdit() {
    const b = sel;
    if (!b) return;
    await run("save", async () => {
      await community.update(b.slug, { title, tags, notes });
      panel = "detail";
      say(m.community_updated());
    });
  }

  async function replaceCode() {
    const b = sel;
    if (!b) return;
    await run("replace", async () => {
      await community.update(b.slug, { code: await openCode(), facets: await openFacets() });
      say(m.community_updated());
    });
  }

  async function remove() {
    const b = sel;
    if (!b) return;
    const ok = await confirm.ask({
      title: m.community_delete_confirm_title(),
      message: m.community_delete_confirm_message({ title: b.title }),
      ok: m.common_delete(),
      cancel: m.common_cancel(),
    });
    if (ok) await run("delete", async () => {
      await community.remove(b.slug);
      say(m.community_deleted());
    });
  }

  async function sendReport() {
    const b = sel;
    if (!b || !reason.trim() || !(await signedInOrAsk())) return;
    await run("report", async () => {
      await community.report(b.slug, reason.trim());
      reporting = false;
      reason = "";
      say(m.community_reported());
    });
  }
</script>

{#snippet signInBox(message: string)}
  <div class="signin" aria-live="polite">
    {#if ggg.signingIn}
      <span class="waiting"><Spinner />{m.import_ggg_waiting()}</span>
      <button class="btn sm" onclick={() => ggg.cancel()}>{m.common_cancel()}</button>
    {:else}
      <span>{message}</span>
      <button class="btn sm primary" onclick={signedInOrAsk}>{m.community_sign_in()}</button>
    {/if}
  </div>
{/snippet}

{#snippet skeletonRows(count: number)}
  {#each Array.from({ length: count }, (_, i) => i) as i (i)}
    <div class="row skeleton" aria-hidden="true">
      <span class="name">
        <span class="skel round"></span>
        <span class="ntext"><span class="skel" style:width="{45 + ((i * 17) % 35)}%"></span><span class="skel thin" style:width="{28 + ((i * 11) % 25)}%"></span></span>
      </span>
      <span class="votes"><span class="skel tiny"></span></span>
      <span class="date"><span class="skel tiny"></span></span>
    </div>
  {/each}
{/snippet}

{#snippet cardHead(key: CardKey, label: string, summary: string)}
  {const open = $derived(cardOpen(key))}
  {#snippet name()}{label}{/snippet}
  {#snippet extra()}<span class="csum">{summary}</span>{/snippet}
  <CardHead {open} onclick={() => toggleCard(key)} {name} extra={!open && summary ? extra : undefined} />
{/snippet}

{#snippet busyLabel(action: Action, idle: string, working: string)}
  {#if pending === action}<Spinner />{working}{:else}{idle}{/if}
{/snippet}

{#snippet form(mode: "share" | "edit")}
  <div class="dhead">
    <div class="dtitle">
      <h2 class="dname">{mode === "share" ? m.community_share_title() : m.community_edit()}</h2>
      {#if mode === "share"}<span class="dim small">{m.community_share_hint()}</span>{/if}
    </div>
  </div>
  {#if mode === "share" && !build.info}
    <p class="dim small">{m.community_share_needs_build()}</p>
  {:else}
    {#if !ggg.account}{@render signInBox(m.community_sign_in_needed())}{/if}
    <label class="field">
      <span class="label">{m.community_title()}</span>
      <input class="input" bind:value={title} maxlength="80" disabled={busy} />
    </label>
    <div class="field">
      <span class="label">{m.community_patch()}</span>
      <span class="small dim">{m.community_patch_from_tree({ patch: (mode === "share" ? openPatch : sel?.patch_name) ?? "?" })}</span>
    </div>
    <div class="field">
      <span class="label">{m.community_tags()} <span class="dim">{m.community_tags_hint({ count: MAX_TAGS })}</span></span>
      <div class="chips">
        {#each community.meta?.tags ?? [] as t (t)}
          <button class={["chip", { on: tags.includes(t) }]} aria-pressed={tags.includes(t)} disabled={busy || (!tags.includes(t) && tags.length >= MAX_TAGS)} onclick={() => toggleTag(t)}>{t}</button>
        {/each}
      </div>
    </div>
    <label class="field">
      <span class="label">{m.community_notes()}</span>
      <textarea class="textarea" rows="6" maxlength="2000" placeholder={m.community_notes_placeholder()} bind:value={notes} disabled={busy}></textarea>
    </label>
    {#if mode === "share" && provenance}
      <p class="dim small">{m.source_attribution()}: {sourceAttribution(provenance)}</p>
      <label class="field"><span><input type="checkbox" bind:checked={rights} disabled={busy} /> {m.source_rights()}</span></label>
    {/if}
    {#if error}
      <div class="err">
        <span>{error}</span>
        {#if duplicate}<button class="btn sm" onclick={showDuplicate}>{m.community_show_existing()}</button>{/if}
      </div>
    {/if}
    <div class="dacts">
      {#if mode === "share"}
        <button class="btn primary" onclick={publish} disabled={busy || (!!provenance && !rights) || ggg.signingIn || build.busy > 0 || title.trim().length < 3}>
          {#if pending !== "publish"}<Icon name="paper-plane" size={13} />{/if}{@render busyLabel("publish", m.community_publish(), m.community_publishing())}
        </button>
      {:else}
        <button class="btn primary" onclick={saveEdit} disabled={busy || title.trim().length < 3}>
          {@render busyLabel("save", m.common_save(), m.community_saving())}
        </button>
      {/if}
      <button class="btn ghost" onclick={() => ((panel = "detail"), (error = null))} disabled={busy}>{m.common_cancel()}</button>
    </div>
  {/if}
{/snippet}

<div class="hcell hmain">
  {#if sources.length}
    <div class="source-tabs" role="group" aria-label={m.builds_source()}>
      {#if activeSource}<GameSwitch />{/if}
      <button class="btn sm ghost" class:on={!activeSource} onclick={() => sourceId = ""}>PoB Redux</button>
      {#each sources as s (s.key)}<button class="btn sm ghost" class:on={sourceId === s.key} onclick={() => sourceId = s.key}>{s.label()}</button>{/each}
    </div>
  {/if}
  {#if !activeSource}
  <span class="hinted search">
    <span class="sicon"><Icon name="magnifying-glass" size={13} /></span>
    <input
      class="input"
      placeholder={m.community_search()}
      aria-label={m.community_search()}
      role="combobox"
      aria-autocomplete="list"
      aria-expanded={suggestShown}
      aria-controls="community-suggest"
      aria-activedescendant={suggestShown && suggestActive >= 0 ? `community-suggest-${suggestActive}` : undefined}
      bind:value={community.q}
      bind:this={searchEl}
      oninput={onSearchInput}
      onkeydown={onSearchKey}
      onfocus={() => ((suggestOpen = true), void loadSuggestions())}
      onblur={() => (suggestOpen = false)}
    />
    {#if suggestShown}
      <div class="suggest" id="community-suggest" role="listbox" aria-label={m.community_suggestions()}>
        {#each suggestions as s, i (suggestKey(s))}
          <button
            type="button"
            id="community-suggest-{i}"
            role="option"
            aria-selected={i === suggestActive}
            class={["sopt", { hot: i === suggestActive }]}
            tabindex="-1"
            onpointerdown={(e) => e.preventDefault()}
            onpointermove={() => (suggestActive = i)}
            onclick={() => pickSuggestion(s)}
          >
            <span class="soval">{s.value}</span><span class="sokind">{suggestKind(s)}</span>
          </button>
        {/each}
      </div>
    {/if}
  </span>
  {/if}
</div>
<div class="hcell hside">
  <button class="btn primary" onclick={startShare} disabled={!build.info} title={build.info ? m.community_share_hint() : m.community_share_needs_build()}>
    <Icon name="paper-plane" size={14} />{m.community_share()}
  </button>
</div>

{#if activeSource}
  <div class="external-source">
    {#key activeSource.key + game.current}
      {#await activeSource.component()}
        <Spinner />
      {:then module}
        <module.default source={activeSource.id} />
      {:catch}
        <p role="alert">{m.source_unavailable()}</p>
      {/await}
    {/key}
  </div>
{:else}
<nav class="rail scroll-hint" aria-label={m.builds_community()} {@attach scrollHint}>
  <div class="rsec"><GameSwitch /></div>
  <section class="rsec" aria-label={m.builds_community()}>
    <div class="rhead"><span class="label">{m.builds_community()}</span></div>
    <button class={["nav", { on: community.view === "browse" }]} aria-current={community.view === "browse" ? "true" : undefined} onclick={() => pickView("browse")}>
      <span class="nlabel">{m.community_browse()}</span>
    </button>
    <button
      class={["nav", { on: community.view === "mine" }]}
      aria-current={community.view === "mine" ? "true" : undefined}
      title={ggg.account ? undefined : m.community_sign_in_needed()}
      onclick={() => pickView("mine")}
    >
      <span class="nlabel">{m.community_mine()}</span>
      {#if community.mineLoading && !community.mine}<span class="ncount"><Spinner size={10} /></span>{:else if community.mine}<span class="num ncount">{community.mine.length}</span>{/if}
    </button>
  </section>

  <section class="rsec" aria-label={m.builds_filter()}>
    <div class="rhead">
      <span class="label">{m.builds_filter()}</span>
      {#if community.patch || community.cls || community.asc}
        <span class="ricons">
          <button class="ibtn" title={m.builds_clear_filters()} aria-label={m.builds_clear_filters()} onclick={clearDropdowns}><Icon name="x" size={12} /></button>
        </span>
      {/if}
    </div>
    <select class="select" value={community.patch} aria-label={m.community_all_patches()} disabled={!meta} onchange={(e) => pickPatch((e.target as HTMLSelectElement).value)}>
      <option value="">{m.community_all_patches()}</option>
      {#each patches as p (p.id)}<option value={p.id}>{m.community_patch_option({ patch: p.name, count: p.builds })}</option>{/each}
    </select>
    <select class="select" value={community.cls} aria-label={m.builds_any_class()} disabled={!meta} onchange={(e) => pickClass((e.target as HTMLSelectElement).value)}>
      <option value="">{m.builds_any_class()}</option>
      {#each classes as c (c.name)}<option value={c.name}>{gameLocale.className(c.name)}</option>{/each}
    </select>
    <select class="select" value={community.asc} aria-label={m.builds_any_ascendancy()} disabled={!meta} onchange={(e) => pickAscendancy((e.target as HTMLSelectElement).value)}>
      <option value="">{m.builds_any_ascendancy()}</option>
      {#each ascendancies as a (a)}<option value={a}>{gameLocale.className(a)}</option>{/each}
    </select>
  </section>

  <section class="rsec" aria-label={m.community_tags()}>
    <div class="rhead"><span class="label">{m.community_tags()}</span></div>
    <div class="chips">
      {#each community.meta?.tags ?? [] as t (t)}
        <button class={["chip", { on: community.tag === t }]} aria-pressed={community.tag === t} onclick={() => pickTag(t)}>{t}</button>
      {/each}
      {#if !community.meta && !community.error}
        {#each [70, 52, 60, 44, 66, 50] as w, i (i)}<span class="skel chipskel" style:width="{w}px" aria-hidden="true"></span>{/each}
      {/if}
    </div>
  </section>

  {#if !community.counts && community.countsLoading}
    {#each [0, 1] as g (g)}
      <section class="rsec" aria-hidden="true">
        <span class="skel fskelhead"></span>
        {#each [86, 70, 58, 44] as w, i (i)}<span class="skel fskel" style:width="{w}%"></span>{/each}
      </section>
    {/each}
  {/if}
  {#each facetGroups as g (g.key)}
    {const label = $derived(FACET_LABEL[g.key]())}
    <section class={["rsec", { stale: community.countsLoading }]} aria-label={label}>
      <div class="rhead">
        <span class="label" title={SINGLE_FACETS.includes(g.key) ? m.community_facet_any() : m.community_facet_all()}>{label}</span>
        {#if community.facets[g.key]?.length}
          <span class="ricons">
            <button class="ibtn" title={m.community_facet_clear({ facet: label })} aria-label={m.community_facet_clear({ facet: label })} onclick={() => community.clearFacet(g.key)}
              ><Icon name="x" size={12} /></button
            >
          </span>
        {/if}
      </div>
      {#if g.open && g.values.length > FACET_SHOWN}
        <input class="input fsearch" placeholder={m.community_facet_find({ facet: label })} aria-label={m.community_facet_find({ facet: label })} bind:value={facetFind[g.key]} />
      {/if}
      {#each g.shown as v (v.value)}
        {const on = $derived(community.hasFacet(g.key, v.value))}
        {const share = $derived(percent(v.count, g.total))}
        {const shownVal = $derived(facetDisplay(g.key, v.value))}
        <button
          class={["fval", { on }]}
          aria-pressed={on}
          style:--pct={g.total ? `${(v.count / g.total) * 100}%` : "0%"}
          title={m.community_facet_count({ value: shownVal, count: v.count, total: g.total })}
          onclick={() => pickFacet(g.key, v.value)}
        >
          <span class="fname">{shownVal}</span><span class="num fpct">{share}</span>
        </button>
      {/each}
      {#if g.open && g.shown.length === 0}<span class="dim small fnone">{m.community_facet_none()}</span>{/if}
      {#if g.values.length > FACET_SHOWN}
        <button class="fmore" onclick={() => toggleExpanded(g.key)}>{g.open ? m.community_facet_show_less() : m.community_facet_show_all({ count: g.values.length })}</button>
      {/if}
    </section>
  {/each}
</nav>

<section class="main" aria-label={m.builds_community()}>
  <div class="mbar">
    <span class="mtitle2">{community.view === "mine" ? m.community_mine() : m.community_game_builds({ game: GAME_LABEL[game.current] })}</span>
    {#if community.view === "browse" && community.filtered}<button class="btn sm ghost" onclick={() => community.clearFilters()}>{m.builds_clear_filters()}</button>{/if}
    <span class="grow"></span>
    {#if community.view === "browse"}
      <select class="select" value={community.activeSort} aria-label={m.import_sort()} title={m.import_sort()} onchange={(e) => pickSort((e.target as HTMLSelectElement).value as CommunitySort)}>
        <option value="match" hidden={!community.searching}>{m.community_sort_match()}</option>
        <option value="new">{m.community_sort_new()}</option>
        <option value="top">{m.community_sort_top()}</option>
        <option value="updated">{m.community_sort_updated()}</option>
      </select>
    {/if}
    {#if refreshing}<span class="lbar" role="progressbar" aria-label={m.community_loading()}></span>{/if}
  </div>
  {#if community.view === "browse" && community.facetCount}
    <div class="fbar" role="group" aria-label={m.community_active_filters()}>
      {#each FACET_KEYS as key (key)}
        {#each community.facets[key] ?? [] as v (v)}
          <button class="chip on fchip" title={m.community_facet_remove({ value: v })} aria-label={m.community_facet_remove({ value: v })} onclick={() => community.toggleFacet(key, v)}>
            <span class="dim">{FACET_LABEL[key]()}</span><span class="fchipv">{v}</span><Icon name="x" size={10} />
          </button>
        {/each}
      {/each}
    </div>
  {/if}
  <div class={["list scroll-hint", { stale: refreshing }]} aria-busy={listBusy} {@attach scrollHint}>
    <div class="thead label">
      <span class="tname">{m.builds_col_build()}</span>
      <span class="votes">{m.community_col_votes()}</span>
      <span class="date">{m.community_col_updated()}</span>
    </div>
    {#if community.view === "mine" && !ggg.account}
      <div class="empty">{@render signInBox(m.community_sign_in_needed())}</div>
    {:else}
      {#each shown as b (b.slug)}
        <div class={["row", { sel: active === b.slug }]}>
          <button class="name" aria-pressed={active === b.slug} onclick={() => select(b)} ondblclick={() => sel?.slug === b.slug && openSelected()}>
            {@render art(b.class, b.ascendancy, 24)}
            <span class="ntext">
              <span class="nname"><span class="ntrunc">{b.title}</span>{#if b.hidden}<span class="mark warn">{m.community_hidden_mark()}</span>{/if}</span>
              <span class="sub"
                ><span style:color={colour(b.class, b.ascendancy)}>{who(b)}</span>{#if b.main_skill}<span class="skill">{`, ${gameLocale.gem(b.main_skill)}`}</span>{/if}<span class="dim"
                  >{`, ${m.builds_level({ level: b.level ?? "?" })}, ${b.author}, ${m.community_patch_short({ patch: b.patch_name })}`}</span
                ></span
              >
            </span>
          </button>
          <span class={["votes num", { mine: community.voted.includes(b.slug) }]}><Icon name="arrow-up" size={11} />{b.votes}</span>
          <span class="date num dim">{fmtDate(b.updated_at)}</span>
        </div>
      {/each}
      {#if firstLoad}
        {@render skeletonRows(8)}
      {:else if community.error && community.view === "browse"}
        <div class="empty">
          <span>{community.error}</span>
          <button class="btn sm" onclick={() => community.open()}>{m.community_retry()}</button>
        </div>
      {:else if shown.length === 0}
        <div class="empty">
          <span>{community.view === "mine" ? m.community_no_mine() : community.filtered ? m.builds_no_match() : m.community_no_builds()}</span>
          {#if community.view === "browse" && community.filtered}<button class="btn sm" onclick={() => community.clearFilters()}>{m.builds_clear_filters()}</button>{/if}
        </div>
      {:else if community.view === "browse" && community.more}
        <div class="more">
          <button class="btn sm" onclick={() => community.search(true)} disabled={community.loading}>
            {#if community.loadingMore}<Spinner />{m.community_loading()}{:else}{m.community_load_more()}{/if}
          </button>
        </div>
      {/if}
    {/if}
  </div>
</section>

<aside class="details scroll-hint" aria-label={m.builds_details()} {@attach scrollHint}>
  {#if panel === "share"}
    {@render form("share")}
  {:else if panel === "edit" && sel}
    {@render form("edit")}
  {:else if community.selecting && community.selecting !== sel?.slug}
    <div class="dskel" role="status" aria-label={m.community_loading_build()}>
      <div class="dhead">
        <span class="skel avatar"></span>
        <div class="dtitle">
          <span class="skel title"></span>
          <span class="skel" style:width="55%"></span>
          <span class="skel thin" style:width="70%"></span>
        </div>
      </div>
      <div class="stats">
        {#each [0, 1, 2, 3] as i (i)}
          <div class="stat"><span class="skel thin" style:width="40%"></span><span class="skel title" style:width="60%"></span></div>
        {/each}
      </div>
      <span class="skel button"></span>
    </div>
  {:else if community.selectError}
    <div class="empty">
      <span>{community.selectError}</span>
      {#if active}<button class="btn sm" onclick={() => active && community.select(active)}>{m.community_retry()}</button>{/if}
    </div>
  {:else if sel}
    {const cells = $derived(statCells(sel))}
    <div class="dhead">
      {@render art(sel.class, sel.ascendancy, 40)}
      <div class="dtitle">
        <h2 class="dname">{sel.title}</h2>
        <span class="sub"
          ><span style:color={colour(sel.class, sel.ascendancy)}>{who(sel)}</span>{#if sel.ascendancy}<span class="dim">{` ${gameLocale.className(sel.class)}`}</span>{/if}<span class="dim">{`, ${m.builds_level({ level: sel.level ?? "?" })}`}</span></span
        >
        <span class="dpath">{m.community_by({ author: sel.author })}, {m.community_patch_short({ patch: sel.patch_name })}, {fmtDate(sel.updated_at)}</span>
      </div>
    </div>
    {#if sel.hidden}<p class="small warntext">{m.community_hidden()}</p>{/if}
    {#if sel.tags.length}
      <div class="chips">
        {#each sel.tags as t (t)}<span class="chip static">{t}</span>{/each}
      </div>
    {/if}
    <button class="btn primary wide" onclick={openSelected} disabled={busy || build.busy > 0}>
      {@render busyLabel("open", m.community_open(), m.community_opening())}
    </button>
    <div class="dacts">
      <button
        class={["btn", { on: voted }]}
        aria-pressed={voted}
        title={own ? m.community_vote_own() : voted ? m.community_unvote() : m.community_vote()}
        disabled={busy || own}
        onclick={vote}
      >
        {#if pending === "vote"}<Spinner />{:else}<Icon name="arrow-up" size={13} />{/if}<span class="num">{sel.votes}</span>
      </button>
      <button class="btn" onclick={copyCode} disabled={busy}>
        {#if pending === "copy"}<Spinner />{:else}<Icon name="copy" size={13} />{/if}{m.community_copy_code()}
      </button>
      {#if sel.game === "poe2"}
        <button class="btn" onclick={saveBuildFile} disabled={busy} title={m.community_build_file_title()}>
          {#if pending === "planner"}<Spinner />{m.community_saving()}{:else}<Icon name="arrow-square-out" size={13} />{m.import_export_planner()}{/if}
        </button>
      {/if}
      {#if !own}
        <button class="btn ghost" onclick={() => (reporting = !reporting)} disabled={busy}>{m.community_report()}</button>
      {/if}
    </div>
    {#if reporting}
      <div class="dedit">
        <span class="label">{m.community_report_reason()}</span>
        <!-- svelte-ignore a11y_autofocus -->
        <textarea class="textarea" rows="3" maxlength="500" bind:value={reason} autofocus></textarea>
        <div class="dacts">
          <button class="btn sm primary" onclick={sendReport} disabled={busy || !reason.trim()}>
            {@render busyLabel("report", m.community_report_send(), m.community_sending())}
          </button>
          <button class="btn sm ghost" onclick={() => (reporting = false)}>{m.common_cancel()}</button>
        </div>
      </div>
    {/if}
    {#if own}
      <div class="owner">
        <span class="label">{m.community_yours()}</span>
        <div class="dacts">
          <button class="btn" onclick={replaceCode} disabled={busy || !build.info || build.busy > 0} title={build.info ? undefined : m.community_share_needs_build()}>
            {#if pending !== "replace"}<Icon name="arrows-clockwise" size={13} />{/if}{@render busyLabel("replace", m.community_update_code(), m.community_updating())}
          </button>
          <button class="btn" onclick={startEdit} disabled={busy}><Icon name="pencil" size={13} />{m.community_edit()}</button>
          <button class="btn ghost danger" onclick={remove} disabled={busy}>
            {#if pending !== "delete"}<Icon name="trash" size={13} />{/if}{@render busyLabel("delete", m.common_delete(), m.community_deleting())}
          </button>
        </div>
      </div>
    {/if}
    {#if error}<div class="err"><span>{error}</span></div>{/if}
    <div class="cards">
      <section class="dcard" aria-label={m.community_card_stats()}>
        {@render cardHead(
          "stats",
          m.community_card_stats(),
          [(sel.stats.energy_shield ?? 0) > (sel.stats.life ?? 0) ? cells[1] : cells[0], cells[3]]
            .filter((c) => c.value)
            .map((c) => `${c.label} ${c.value}`)
            .join(", "),
        )}
        {#if cardOpen("stats")}
          <div class="stats">
            {#each cells as c (c.label)}
              <div class="stat">
                <span class="label">{c.label}</span>
                <span class="num sval" style:color={c.value ? c.color : undefined}>{c.value ?? "—"}</span>
              </div>
            {/each}
          </div>
          <p class="dim small cnote">{m.community_reported_stats()}</p>
        {/if}
      </section>
      {#if noteView.length || own}
        <section class="dcard" aria-label={m.community_notes()}>
          {@render cardHead("notes", m.community_notes(), noteView[0]?.lines[0] ?? "")}
          {#if cardOpen("notes")}
            <div class="cbody notetext selectable">
              {#each noteView as block, i (i)}
                {#if block.kind === "p"}
                  <p>{block.lines.join("\n")}</p>
                {:else if block.kind === "ul"}
                  <ul>{#each block.lines as line, j (j)}<li>{line}</li>{/each}</ul>
                {:else}
                  <ol>{#each block.lines as line, j (j)}<li>{line}</li>{/each}</ol>
                {/if}
              {:else}
                <p class="dim">{m.community_no_notes()}</p>
              {/each}
            </div>
          {/if}
        </section>
      {/if}
      {#each detailCards as c (c.card)}
        <section class="dcard" aria-label={CARD_LABEL[c.card]()}>
          {@render cardHead(c.card, CARD_LABEL[c.card](), c.groups[0].values.map((v) => facetDisplay(c.groups[0].key, v)).join(", "))}
          {#if cardOpen(c.card)}
            <div class="cbody">
              {#each c.groups as g (g.key)}
                {const open = $derived(detailOpen.includes(g.key))}
                <div class="fgroup">
                  <span class="glabel">{FACET_LABEL[g.key]()}</span>
                  <div class="chips">
                    {#each open ? g.values : g.values.slice(0, DETAIL_SHOWN) as v (v)}
                      {const on = $derived(community.hasFacet(g.key, v))}
                      {const shownVal = $derived(facetDisplay(g.key, v))}
                      <button class={["chip", { on }]} aria-pressed={on} title={on ? m.community_facet_remove({ value: shownVal }) : m.community_facet_add({ value: shownVal })} onclick={() => pickFacet(g.key, v)}>{shownVal}</button>
                    {/each}
                    {#if !open && g.values.length > DETAIL_SHOWN}
                      <button class="chip more" onclick={() => (detailOpen = [...detailOpen, g.key])}>{m.community_facet_more({ count: g.values.length - DETAIL_SHOWN })}</button>
                    {/if}
                  </div>
                </div>
              {/each}
            </div>
          {/if}
        </section>
      {/each}
      {#if sel.revisions.length > 1}
        <section class="dcard" aria-label={m.community_versions()}>
          {@render cardHead("versions", m.community_versions(), String(sel.revisions.length))}
          {#if cardOpen("versions")}
            <div class="cbody versions">
              {#each sel.revisions as r (r.rev)}
                <span class="dim small num">{m.community_revision({ rev: r.rev, date: fmtDate(r.created_at) })}</span>
              {/each}
            </div>
          {/if}
        </section>
      {/if}
    </div>
  {:else}
    <p class="dhint">{m.community_select_hint()}</p>
    {#if !ggg.account && community.view !== "mine"}{@render signInBox(m.community_sign_in_needed())}{/if}
  {/if}
  {#if flash}<div class="flash">{flash}</div>{/if}
</aside>
{/if}

<style>
  .external-source { grid-column: 1 / -1; min-height: 0; min-width: 0; overflow: auto; container-type: inline-size; }
  .source-tabs { display: flex; align-items: center; overflow-x: auto; min-width: 0; max-width: 100%; }
  .source-tabs .on { color: var(--accent); background: var(--bg-active); box-shadow: inset 0 -2px var(--accent); }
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
  .hmain {
    padding: 0 12px;
  }
  .hside {
    justify-content: flex-end;
    padding: 0 14px;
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
  .suggest {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    z-index: 60;
    display: flex;
    flex-direction: column;
    width: min(100%, 420px);
    box-sizing: border-box;
    padding: 4px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-2);
    background: var(--bg-2);
    box-shadow: var(--shadow-pop);
  }
  .sopt {
    display: flex;
    align-items: baseline;
    gap: 12px;
    width: 100%;
    padding: 5px 8px;
    border: 0;
    border-radius: var(--r-1);
    background: none;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
  }
  .sopt.hot {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .soval {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sokind {
    flex: none;
    color: var(--fg-2);
    font-size: var(--fs-xs);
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
  .rsec > .select {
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
    font-weight: 600;
    color: var(--fg-1);
  }
  .ricons {
    display: flex;
    gap: 1px;
  }
  .ibtn {
    appearance: none;
    display: grid;
    place-items: center;
    width: 24px;
    height: 22px;
    padding: 0;
    border: 0;
    border-radius: var(--r-1);
    background: none;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .ibtn:hover {
    background: var(--bg-active);
    color: var(--fg-0);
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
    min-width: 0;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .ncount {
    flex: none;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 0 2px;
  }
  .chip {
    appearance: none;
    height: 22px;
    padding: 0 8px;
    border: 1px solid var(--line-1);
    border-radius: 11px;
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .chip:hover:not(:disabled):not(.static) {
    color: var(--fg-0);
    border-color: var(--line-2);
  }
  .chip.on {
    border-color: var(--fg-2);
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .chip:disabled {
    opacity: var(--fade-off);
    cursor: var(--cursor-arrow, default);
  }
  .chip.static {
    display: inline-flex;
    align-items: center;
    cursor: default;
  }
  .chip.more {
    border-style: dashed;
  }
  .rsec.stale {
    opacity: 0.6;
    transition: opacity 120ms linear;
  }
  .fsearch {
    width: 100%;
    box-sizing: border-box;
    height: 24px;
    margin: 0 0 4px;
    font-size: var(--fs-xs);
  }
  .fval {
    appearance: none;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    width: 100%;
    min-height: 24px;
    padding: 0 6px;
    border: 0;
    border-radius: var(--r-1);
    background: linear-gradient(to right, var(--bg-2) var(--pct), transparent var(--pct));
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-xs);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .fval:hover {
    background: linear-gradient(to right, var(--bg-active) var(--pct), var(--bg-hover) var(--pct));
    color: var(--fg-0);
  }
  .fval.on {
    background: linear-gradient(to right, var(--bg-active) var(--pct), var(--bg-hover) var(--pct));
    color: var(--fg-0);
    font-weight: 600;
  }
  .fname {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .fpct {
    flex: none;
    color: var(--fg-2);
  }
  .fval.on .fpct {
    color: var(--fg-1);
  }
  .fmore {
    appearance: none;
    align-self: flex-start;
    margin-top: 2px;
    padding: 2px 6px;
    border: 0;
    background: none;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .fmore:hover {
    color: var(--fg-0);
  }
  .fnone {
    padding: 2px 6px;
  }
  .skel.fskelhead {
    width: 45%;
    margin: 4px 6px 10px;
  }
  .skel.fskel {
    height: 16px;
    margin: 4px 0;
  }
  .fbar {
    flex: none;
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .fchip {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    max-width: 100%;
  }
  .fchipv {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sub .skill {
    color: var(--fg-1);
  }
  .cards {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }
  .dcard {
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: clip;
  }
  .dcard .stats {
    border: 0;
    border-radius: 0;
    border-bottom: 1px solid var(--line-0);
  }
  .cnote {
    margin: 0;
    padding: 8px 10px 10px;
  }
  .cbody {
    display: flex;
    flex-direction: column;
    gap: 12px;
    padding: 10px;
  }
  .csum {
    color: var(--fg-2);
    text-transform: none;
    letter-spacing: 0;
  }
  .glabel {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .versions {
    gap: 4px;
  }
  .notetext {
    gap: 8px;
    font-size: var(--fs-sm);
    line-height: 1.6;
    color: var(--fg-1);
  }
  .notetext p,
  .notetext ul,
  .notetext ol {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .notetext p {
    white-space: pre-line;
  }
  .notetext ul,
  .notetext ol {
    display: flex;
    flex-direction: column;
    gap: 3px;
    padding-left: 18px;
  }
  .notetext li::marker {
    color: var(--fg-3);
  }
  .fgroup {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .fgroup .chips {
    padding: 0;
  }
  .main {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    container-type: inline-size;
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
  }
  .votes {
    flex: none;
    width: 48px;
    display: inline-flex;
    align-items: center;
    justify-content: flex-end;
    gap: 3px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .votes.mine {
    color: var(--ok);
  }
  .date {
    flex: none;
    width: 78px;
    text-align: right;
    font-size: var(--fs-xs);
  }
  @container (max-width: 420px) {
    .votes {
      display: none;
    }
  }
  .row {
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
    padding: 6px 12px;
    color: var(--fg-1);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
    font-size: var(--fs-sm);
  }
  .row:hover .name,
  .row.sel .name {
    color: var(--fg-0);
  }
  .ntext {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }
  .nname {
    display: flex;
    align-items: center;
    min-width: 0;
    white-space: nowrap;
  }
  .ntrunc {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .mark {
    flex: none;
    margin-left: 8px;
    padding: 0 5px;
    border: 1px solid var(--line-2);
    border-radius: 8px;
    font-size: var(--fs-2xs);
  }
  .mark.warn,
  .warntext {
    color: var(--warn);
  }
  .sub {
    font-size: var(--fs-xs);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .empty {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 10px;
    padding: 40px 16px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
    text-align: center;
  }
  .more {
    display: flex;
    justify-content: center;
    padding: 12px;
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
  .details > * {
    flex: none;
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
    font-size: var(--fs-xs);
    color: var(--fg-2);
    overflow-wrap: anywhere;
  }
  .dhint {
    margin: auto 0;
    text-align: center;
    color: var(--fg-2);
    font-size: var(--fs-sm);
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
  .dedit,
  .owner,
  .signin {
    display: flex;
    flex-direction: column;
    gap: 8px;
    padding: 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
    font-size: var(--fs-sm);
  }
  .signin {
    align-items: flex-start;
    color: var(--fg-1);
  }
  .empty .signin {
    align-items: center;
    max-width: 320px;
  }
  .field {
    display: flex;
    flex-direction: column;
    gap: 5px;
  }
  .field .chips {
    padding: 0;
  }
  .err {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
    font-size: var(--fs-sm);
    color: var(--bad);
  }
  .small {
    font-size: var(--fs-xs);
  }
  .flash {
    padding: 6px 8px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    font-size: var(--fs-xs);
    color: var(--ok);
  }
  .waiting {
    display: inline-flex;
    align-items: center;
    gap: 8px;
  }
  .skel {
    display: block;
    height: 9px;
    border-radius: 3px;
    background: var(--bg-active);
    animation: pulse 1.4s ease-in-out infinite;
  }
  .skel.thin {
    height: 7px;
  }
  .skel.tiny {
    width: 24px;
    height: 7px;
    margin-left: auto;
  }
  .skel.round {
    flex: none;
    width: 24px;
    height: 24px;
    border-radius: 50%;
  }
  .skel.avatar {
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 50%;
  }
  .skel.title {
    width: 70%;
    height: 14px;
  }
  .skel.button {
    width: 100%;
    height: 30px;
    border-radius: var(--r-1);
  }
  .skel.chipskel {
    display: inline-block;
    height: 22px;
    border-radius: 11px;
  }
  .row.skeleton {
    min-height: 46px;
  }
  .row.skeleton:hover {
    background: none;
  }
  .row.skeleton .name {
    cursor: default;
  }
  .row.skeleton .ntext {
    flex: 1;
    gap: 7px;
  }
  .dskel {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .list.stale .row {
    opacity: 0.55;
    transition: opacity 120ms linear;
  }
  .mbar {
    position: relative;
  }
  .lbar {
    position: absolute;
    left: 0;
    right: 0;
    bottom: -1px;
    height: 2px;
    overflow: hidden;
  }
  .lbar::after {
    content: "";
    position: absolute;
    top: 0;
    bottom: 0;
    width: 30%;
    background: var(--focus);
    animation: lbar-slide 1.1s ease-in-out infinite;
  }
  @keyframes lbar-slide {
    from {
      transform: translateX(-100%);
    }
    to {
      transform: translateX(340%);
    }
  }
  @media (prefers-reduced-motion: reduce) {
    .skel {
      animation: none;
    }
    .lbar::after {
      width: 100%;
      animation: pulse 1.4s ease-in-out infinite;
    }
  }
</style>
