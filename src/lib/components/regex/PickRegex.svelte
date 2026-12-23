<script lang="ts">
  import { compilePicks, emptyPicks, showPick, type PickData, type PickState } from "$lib/regex/picks";
  import { regexes, type PickPage } from "$lib/state/regex.svelte";
  import { loadRegexData } from "$lib/regex/data";
  import { scrollHint } from "$lib/scroll-hint";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";
  import { economy, type PriceKind } from "$lib/state/economy.svelte";
  import { locale } from "$lib/state/locale.svelte";
  import { ago } from "$lib/ago";

  let { page, picks = $bindable(), editing = $bindable(null), label }: { page: PickPage; picks: PickState; editing?: string | null; label: string } = $props();

  const KIND_LABEL: Record<string, () => string> = {
    currency: m.regex_pick_currency,
    unique: m.regex_pick_unique,
    gem: m.regex_pick_gem,
    item: m.regex_pick_item,
    card: m.regex_pick_card,
    other: m.regex_pick_other,
    red: m.regex_pick_red,
    harvest: m.regex_pick_harvest,
  };
  const FACET_LABEL: Record<string, () => string> = {
    family: m.regex_pick_family,
    group: m.regex_pick_group,
    genus: m.regex_pick_genus,
    target: m.regex_pick_target,
  };

  let data = $state.raw<PickData | null>(null);
  let error = $state<string | null>(null);
  let search = $state("");
  let testerOpen = $state(false);
  let testText = $state("");

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    loadRegexData<PickData>("poe1", page, regexes.lang)
      .then((d) => live && (data = d))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const VIEW_KEY = "pob-redux:regex-price-view";
  type PriceView = { min: number; sort: boolean };
  let views = $state<Record<string, PriceView>>(readViews());
  const view = $derived(views[page] ?? { min: 0, sort: false });

  function readViews(): Record<string, PriceView> {
    try {
      const v = JSON.parse(localStorage.getItem(VIEW_KEY) ?? "{}");
      return v && typeof v === "object" ? v : {};
    } catch {
      return {};
    }
  }

  function setView(next: Partial<PriceView>) {
    views = { ...views, [page]: { ...view, ...next } };
    localStorage.setItem(VIEW_KEY, JSON.stringify(views));
  }

  let english = $state.raw<Map<string, string> | null>(null);

  void economy.load();

  $effect(() => {
    let live = true;
    english = null;
    if (regexes.lang !== "en")
      loadRegexData<PickData>("poe1", page, "en")
        .then((d) => live && (english = new Map(d.items.map((x) => [x.id, x.name]))))
        .catch(() => {});
    return () => (live = false);
  });

  const league = $derived(
    economy.leagues.some((l) => l.id === economy.league) ? economy.league : (economy.data?.league ?? economy.leagues[0]?.id ?? ""),
  );
  const current = $derived(economy.data?.league === league ? economy.data : null);
  const priceList = $derived(current?.prices[page as PriceKind]);
  const priceOf = (x: PickData["items"][number]) => priceList?.[regexes.lang === "en" ? x.name : (english?.get(x.id) ?? "")];

  function formatPrice(chaos: number) {
    const divine = current?.divine;
    if (divine && chaos >= divine) return m.regex_price_divine({ value: (chaos / divine).toLocaleString(locale.current, { maximumFractionDigits: 1 }) });
    return m.regex_price_chaos({ value: chaos.toLocaleString(locale.current, { maximumFractionDigits: chaos < 10 ? 1 : 0 }) });
  }

  const compiled = $derived(data ? compilePicks(data, picks) : { query: "", terms: [], parts: 1, part: 0 });
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const byId = $derived(new Map((data?.items ?? []).map((x) => [x.id, x])));
  const facetValues = $derived(
    Object.fromEntries((data?.facets ?? []).map((f) => [f, Object.entries(data?.labels[f] ?? {}).sort((a, b) => a[1].localeCompare(b[1], regexes.lang))])),
  );
  const shown = $derived.by(() => {
    const q = search.trim().toLowerCase();
    const min = priceList ? view.min : 0;
    const list = (data?.items ?? []).filter(
      (x) => showPick(data!, x, picks) && (!q || x.name.toLowerCase().includes(q) || !!x.note?.toLowerCase().includes(q)) && (!min || (priceOf(x) ?? 0) >= min),
    );
    return priceList && view.sort ? list.sort((a, b) => (priceOf(b) ?? -1) - (priceOf(a) ?? -1)) : list;
  });
  const unpicked = $derived(shown.filter((x) => !picks.picks.includes(x.id)));
  const step = (by: number) => (picks.part = Math.min(compiled.parts - 1, Math.max(0, compiled.part + by)));
  const dirty = $derived(picks.picks.length > 0 || picks.kinds.length > 0 || Object.values(picks.facets).some(Boolean) || !!picks.custom.trim());

  const flip = <T,>(list: T[], x: T) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);

  function setFacet(f: string, v: string) {
    const next = { ...picks.facets };
    if (v) next[f] = v;
    else delete next[f];
    picks.facets = next;
  }

  const hint = (x: PickData["items"][number]) =>
    [x.also?.length ? m.regex_pick_also({ names: x.also.join(", ") }) : "", x.shared ? m.regex_pick_shared() : ""].filter(Boolean).join(" ") || undefined;

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState(page, name, compiled.query, picks);
  }
</script>

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyPicks())}
    canReset={dirty}
    bind:tester={testerOpen}
  >
    {#snippet chips()}
      {#each picks.picks as id (id)}
        {const x = $derived(byId.get(id))}
        {#if x}
          <span class="chip" title={x.frag}>
            <span class="chip-sign">+</span>
            <span class="chip-lbl">{x.name}</span>
            <button class="chip-x" aria-label={m.common_remove()} onclick={() => (picks.picks = picks.picks.filter((y) => y !== id))}>✕</button>
          </span>
        {/if}
      {/each}
    {/snippet}
  </RegexOutbar>

  {#if compiled.parts > 1}
    <div class="parts">
      <span class="dim small">{m.regex_pick_parts_hint()}</span>
      <span class="pager">
        <button type="button" class="actbtn" aria-label={m.regex_pick_part_prev()} disabled={compiled.part === 0} onclick={() => step(-1)}>‹</button>
        <span class="small num">{m.regex_pick_part({ part: compiled.part + 1, parts: compiled.parts })}</span>
        <button type="button" class="actbtn" aria-label={m.regex_pick_part_next()} disabled={compiled.part >= compiled.parts - 1} onclick={() => step(1)}>›</button>
      </span>
    </div>
  {/if}

  {#if testerOpen}
    <RegexTester query={compiled.query} bind:text={testText} />
  {/if}

  {#if error}
    <div class="dim small pad">{error}</div>
  {:else if data}
    <div class="cfg">
      {#if data.kinds.length || data.facets.length}
        <div class="cfg-row">
          {#if data.kinds.length}
            <div class="fld-inline" role="group" aria-label={m.regex_affix_type()}>
              <span class="flbl">{m.regex_affix_type()}</span>
              {#each data.kinds as k (k)}
                <button type="button" class={["tag", { on: picks.kinds.includes(k) }]} aria-pressed={picks.kinds.includes(k)} onclick={() => (picks.kinds = flip(picks.kinds, k))}>{KIND_LABEL[k]?.() ?? k}</button>
              {/each}
            </div>
          {/if}
          {#each data.facets as f (f)}
            <label class="fld-inline">
              <span class="flbl">{FACET_LABEL[f]?.() ?? f}</span>
              <select class="select sm" value={data.labels[f]?.[picks.facets[f] ?? ""] ? picks.facets[f] : ""} onchange={(e) => setFacet(f, e.currentTarget.value)}>
                <option value="">{m.regex_pick_all()}</option>
                {#each facetValues[f] ?? [] as [v, text] (v)}
                  <option value={v}>{text}</option>
                {/each}
              </select>
            </label>
          {/each}
        </div>
      {/if}
      {#if economy.leagues.length || economy.error}
        <div class="cfg-row">
          {#if economy.leagues.length}
            <label class="fld-inline">
              <span class="flbl">{m.regex_price_league()}</span>
              <select class="select sm" value={league} onchange={(e) => economy.setLeague(e.currentTarget.value)}>
                {#each economy.leagues as l (l.id)}
                  <option value={l.id}>{l.name}</option>
                {/each}
              </select>
            </label>
            {#if priceList}
              <label class="fld-inline">
                <span class="flbl">{m.regex_price_min()}</span>
                <input
                  class="input sm num minp"
                  type="number"
                  min="0"
                  step="1"
                  inputmode="decimal"
                  placeholder="0"
                  value={view.min || ""}
                  oninput={(e) => setView({ min: Math.max(0, Number(e.currentTarget.value) || 0) })}
                />
                <span class="flbl">{m.regex_price_min_unit()}</span>
              </label>
              <button type="button" class={["tag", { on: view.sort }]} aria-pressed={view.sort} onclick={() => setView({ sort: !view.sort })}>{m.regex_price_sort()}</button>
            {/if}
          {/if}
          {#if current}
            <span class="dim small source">{m.regex_price_source({ age: ago(Date.parse(current.updated), locale.current) })}</span>
          {:else if economy.error}
            <span class="dim small source" title={economy.error}>{m.regex_price_unavailable()}</span>
          {/if}
        </div>
      {/if}
      <div class="cfg-row">
        <input class="input sm grow" type="search" placeholder={m.common_search()} aria-label={m.common_search()} bind:value={search} />
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
    </div>

    <div class="colhead">
      <span class="label">{label}</span>
      <span class="head-r">
        {#if unpicked.length && shown.length < data.items.length}
          <button type="button" class="linkbtn" onclick={() => (picks.picks = [...picks.picks, ...unpicked.map((x) => x.id)])}>{m.regex_pick_add_shown()}</button>
        {/if}
        <span class="dim num">{shown.length}</span>
      </span>
    </div>
    <div class="list scroll-hint" {@attach scrollHint}>
      {#each shown as x (x.id)}
        {const on = $derived(picks.picks.includes(x.id))}
        <div class={["mrow", { inc: on }]}>
          <button type="button" class={["actbtn add", { on }]} aria-pressed={on} title={m.regex_include_title()} onclick={() => (picks.picks = flip(picks.picks, x.id))}>+</button>
          <button type="button" class="mtxt" title={hint(x)} onclick={() => (picks.picks = flip(picks.picks, x.id))}>
            <span class="tmpl">{x.name}</span>
            {#if x.also?.length || x.shared}<span class="mark" aria-hidden="true">*</span>{/if}
            {#if x.note}<span class="note">{x.note}</span>{/if}
          </button>
          {#if priceList}
            {const price = $derived(priceOf(x))}
            <span class="price num" title={price ? m.regex_price_chaos({ value: price.toLocaleString(locale.current) }) : undefined}>{price ? formatPrice(price) : ""}</span>
          {/if}
          <span class="frag mono" title={x.frag}>{x.frag}</span>
        </div>
      {:else}
        <div class="dim small pad">{m.common_no_matches()}</div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .builder {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .cfg {
    display: flex;
    flex-direction: column;
    gap: 7px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .cfg-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px 14px;
  }
  .fld-inline {
    display: inline-flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 5px;
  }
  .flbl {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
  }
  .grow {
    flex: 1;
    min-width: 190px;
  }
  .extra {
    flex: 1;
    min-width: 150px;
  }
  .tag {
    padding: 2px 7px;
    font-size: var(--fs-xs);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    cursor: pointer;
  }
  .tag:hover {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .tag.on {
    color: var(--fg-0);
    background: var(--bg-3);
    border-color: var(--fg-3);
  }
  .colhead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .head-r {
    display: inline-flex;
    align-items: center;
    gap: 10px;
  }
  .linkbtn {
    padding: 0;
    border: 0;
    background: transparent;
    color: var(--fg-2);
    font-size: var(--fs-xs);
    cursor: pointer;
  }
  .linkbtn:hover {
    color: var(--fg-0);
  }
  .list {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
  }
  .mrow {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 5px 8px;
    border-bottom: 1px solid var(--line-0);
  }
  .mrow.inc {
    background: var(--bg-2);
  }
  .actbtn {
    width: 20px;
    height: 20px;
    flex-shrink: 0;
    padding: 0;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    background: transparent;
    color: var(--fg-2);
    font-size: 12px;
    line-height: 1;
    cursor: pointer;
  }
  .actbtn:hover {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .actbtn.add.on {
    background: var(--ok);
    border-color: var(--ok);
    color: var(--bg-0);
    font-weight: 700;
  }
  .mtxt {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 8px;
    text-align: left;
    background: transparent;
    border: 0;
    padding: 0;
    color: var(--fg-1);
    font-size: var(--fs-xs);
    cursor: pointer;
  }
  .mtxt:hover {
    color: var(--fg-0);
  }
  .tmpl {
    flex-shrink: 0;
    max-width: 60%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mark {
    margin-left: -6px;
    color: var(--fg-3);
  }
  .note {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    color: var(--fg-3);
  }
  .price {
    flex: 0 0 8ch;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    text-align: right;
    white-space: nowrap;
  }
  .minp {
    width: 7ch;
  }
  .source {
    margin-left: auto;
  }
  .frag {
    flex: 0 0 20ch;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 11px;
    color: var(--fg-3);
    white-space: pre;
    text-align: right;
  }
  .parts {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 10px;
    padding: 5px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .pager {
    display: inline-flex;
    align-items: center;
    gap: 6px;
  }
  .actbtn:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .pad {
    padding: 12px;
  }
</style>
