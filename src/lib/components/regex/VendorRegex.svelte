<script lang="ts">
  import { COLOURS, compileVendor, emptyVendor, linkLabel, linkPick, MAX_SOCKETS, wantBody, type LevelSpan, type VendorData, type VendorState, type VendorStat } from "$lib/regex/vendor";
  import { RARITIES, type Rarity } from "$lib/regex/search";
  import { regexes } from "$lib/state/regex.svelte";
  import { loadRegexData } from "$lib/regex/data";
  import { game } from "$lib/state/game.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";

  let { picks = $bindable(), editing = $bindable(null), label }: { picks: VendorState; editing?: string | null; label: string } = $props();

  let data = $state.raw<VendorData | null>(null);
  let error = $state<string | null>(null);
  let search = $state("");
  let testerOpen = $state(false);
  let testText = $state("");
  let link = $state({ size: 3, r: 0, g: 0, b: 0 });

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    loadRegexData<VendorData>(game.current, "vendor", regexes.lang)
      .then((d) => live && (data = d))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const compiled = $derived(data ? compileVendor(data, picks) : { query: "", terms: [] });
  const byId = $derived(new Map((data?.stats.flat() ?? []).map((x) => [x.id, x])));
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const rarityLabel: Record<Rarity, () => string> = { normal: m.items_rarity_normal, magic: m.items_rarity_magic, rare: m.items_rarity_rare };

  const groups = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return (data?.stats ?? []).map((g) => g.filter((x) => !q || x.text.toLowerCase().includes(q) || gameLocale.statLine(x.text).toLowerCase().includes(q))).filter((g) => g.length);
  });

  const dirty = $derived(
    picks.want.length > 0 ||
      Object.keys(picks.mins).length > 0 ||
      picks.links.length > 0 ||
      picks.sockets !== null ||
      picks.quality !== null ||
      picks.rarity.length > 0 ||
      picks.classes.length > 0 ||
      picks.names ||
      [...picks.itemLevel, ...picks.reqLevel].some((v) => v !== null) ||
      !!picks.custom.trim(),
  );

  const num = (v: string) => {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) && n > 0 ? n : null;
  };

  const cap = (v: string, max: number) => {
    const n = num(v);
    return n === null ? null : Math.min(max, n);
  };

  const flip = <T,>(list: T[], x: T) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);

  function toggle(id: string) {
    picks.want = flip(picks.want, id);
  }

  function setMin(id: string, v: string) {
    const { [id]: _, ...rest } = picks.mins;
    const n = num(v);
    picks.mins = n ? { ...rest, [id]: n } : rest;
    if (n && !picks.want.includes(id)) picks.want = [...picks.want, id];
  }

  function setSpan(key: "itemLevel" | "reqLevel", i: 0 | 1, v: string) {
    const cur = picks[key];
    picks[key] = (i === 0 ? [num(v), cur[1]] : [cur[0], num(v)]) as LevelSpan;
  }

  function addLink() {
    const p = linkPick(link.size, link.r, link.g, link.b);
    if (!picks.links.some((x) => linkLabel(x) === linkLabel(p))) picks.links = [...picks.links, p];
  }

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState("vendor", name, compiled.query, picks);
  }

  const chipText = (x: VendorStat) => `${gameLocale.statLine(x.text)}${x.min && picks.mins[x.id] ? ` ≥ ${picks.mins[x.id]}` : ""}`;
</script>

{#snippet span(name: string, value: LevelSpan, set: (i: 0 | 1, v: string) => void)}
  <div class="fld-inline">
    <span class="flbl">{name}</span>
    <input class="input xs num minval" type="number" min="1" max="100" placeholder={m.common_min()} aria-label={`${name} ${m.common_min()}`} value={value[0] ?? ""} oninput={(e) => set(0, e.currentTarget.value)} />
    <span class="dim">–</span>
    <input class="input xs num minval" type="number" min="1" max="100" placeholder={m.common_max()} aria-label={`${name} ${m.common_max()}`} value={value[1] ?? ""} oninput={(e) => set(1, e.currentTarget.value)} />
  </div>
{/snippet}

{#snippet count(name: string, value: number | null, max: number, set: (v: string) => void)}
  <label class="fld-inline">
    <span class="flbl">{name}</span>
    <input class="input xs num minval" type="number" min="1" {max} placeholder={m.common_min()} value={value ?? ""} oninput={(e) => set(e.currentTarget.value)} />
  </label>
{/snippet}

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyVendor())}
    canReset={dirty}
    bind:tester={testerOpen}
  >
    {#snippet chips()}
      {#each picks.want as id (id)}
        {const x = $derived(byId.get(id))}
        {#if x}
          <span class="chip" title={wantBody(x, picks)}>
            <span class="chip-sign">+</span>
            <span class="chip-lbl">{chipText(x)}</span>
            <button class="chip-x" aria-label={m.common_remove()} onclick={() => toggle(id)}>✕</button>
          </span>
        {/if}
      {/each}
      {#each picks.links as p, i (linkLabel(p))}
        <span class="chip">
          <span class="chip-sign">+</span>
          <span class="chip-lbl mono">{linkLabel(p)}</span>
          <button class="chip-x" aria-label={m.common_remove()} onclick={() => (picks.links = picks.links.filter((_, j) => j !== i))}>✕</button>
        </span>
      {/each}
    {/snippet}
  </RegexOutbar>

  {#if testerOpen}
    <RegexTester query={compiled.query} bind:text={testText} />
  {/if}

  {#if error}
    <div class="dim small pad">{error}</div>
  {:else if data}
    <div class="cfg">
      <div class="cfg-row">
        <div class="fld-inline" role="group" aria-label={m.regex_filter_rarity()}>
          <span class="flbl">{m.regex_filter_rarity()}</span>
          {#each RARITIES as r (r)}
            <button type="button" class={["tag", { on: picks.rarity.includes(r) }]} aria-pressed={picks.rarity.includes(r)} onclick={() => (picks.rarity = flip(picks.rarity, r))}>{rarityLabel[r]()}</button>
          {/each}
        </div>
        {#if data.labels.itemLevel}
          <span class="sep"></span>
          {@render span(m.items_item_level(), picks.itemLevel, (i, v) => setSpan("itemLevel", i, v))}
        {/if}
        {#if data.labels.reqLevel}
          <span class="sep"></span>
          {@render span(m.regex_vendor_req_level(), picks.reqLevel, (i, v) => setSpan("reqLevel", i, v))}
        {/if}
        <span class="sep"></span>
        {@render count(m.items_sockets(), picks.sockets, MAX_SOCKETS, (v) => (picks.sockets = cap(v, MAX_SOCKETS)))}
        {@render count(m.items_quality(), picks.quality, 100, (v) => (picks.quality = cap(v, 100)))}
        <span class="sep"></span>
        <button type="button" class={["tag", { on: picks.names }]} aria-pressed={picks.names} title={m.regex_vendor_names_title()} onclick={() => (picks.names = !picks.names)}>{m.regex_vendor_names()}</button>
        {#if picks.names && !data.labels.itemLevel}
          <label class="fld-inline" title={m.regex_vendor_names_level_title()}>
            <span class="flbl">{m.items_item_level()}</span>
            <input class="input xs num minval" type="number" min="1" max="100" placeholder={m.common_max()} value={picks.itemLevel[1] ?? ""} oninput={(e) => setSpan("itemLevel", 1, e.currentTarget.value)} />
          </label>
        {/if}
      </div>

      {#if data.links}
        <div class="cfg-row">
          <div class="fld-inline" role="group" aria-label={m.regex_vendor_links()}>
            <span class="flbl">{m.regex_vendor_links()}</span>
            <div class="seg sm">
              {#each [2, 3, 4, 5, 6] as n (n)}
                <button type="button" class={{ on: link.size === n }} aria-pressed={link.size === n} onclick={() => (link.size = n)}>{n}</button>
              {/each}
            </div>
            {#each COLOURS as c (c)}
              <label class="fld-inline">
                <span class="plbl mono">{c.toUpperCase()}</span>
                <input class="input xs num colour" type="number" min="0" max={MAX_SOCKETS} value={link[c] || ""} placeholder="0" oninput={(e) => (link[c] = cap(e.currentTarget.value, MAX_SOCKETS) ?? 0)} />
              </label>
            {/each}
            <button type="button" class="tag" title={m.regex_vendor_add_title()} onclick={addLink}>
              {m.regex_vendor_add()} <span class="mono">{linkLabel(linkPick(link.size, link.r, link.g, link.b))}</span>
            </button>
          </div>
        </div>
      {/if}

      <div class="cfg-row classes" role="group" aria-label={m.regex_filter_class()}>
        <span class="flbl">{m.regex_filter_class()}</span>
        {#each data.classes as c (c.id)}
          <button type="button" class={["tag", { on: picks.classes.includes(c.id) }]} aria-pressed={picks.classes.includes(c.id)} onclick={() => (picks.classes = flip(picks.classes, c.id))}>{gameLocale.itemClass(c.name)}</button>
        {/each}
      </div>

      <div class="cfg-row search-row">
        <input class="input sm grow" type="search" placeholder={m.common_search()} aria-label={m.common_search()} bind:value={search} />
        <div class="fld-inline">
          <span class="flbl">{m.regex_maps_wanted()}</span>
          <div class="seg sm" role="group" aria-label={m.regex_maps_wanted()}>
            <button type="button" class={{ on: picks.wantAll }} onclick={() => (picks.wantAll = true)}>{m.regex_match_all()}</button>
            <button type="button" class={{ on: !picks.wantAll }} onclick={() => (picks.wantAll = false)}>{m.regex_match_any()}</button>
          </div>
        </div>
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
    </div>

    <div class="stats scroll-hint" {@attach scrollHint}>
      {#each groups as g, gi (gi)}
        <div class="group">
          {#each g as x (x.id)}
            {const want = $derived(picks.want.includes(x.id))}
            {const body = $derived(wantBody(x, picks))}
            <div class={["srow", { inc: want }]}>
              <button type="button" class={["actbtn add", { on: want }]} aria-pressed={want} title={m.regex_include_title()} onclick={() => toggle(x.id)}>+</button>
              <button type="button" class="stxt" title={gameLocale.statLine(x.text)} onclick={() => toggle(x.id)}>{gameLocale.statLine(x.text)}</button>
              {#if x.min}
                <input class="input xs num minval" type="number" min="1" placeholder={m.common_min()} aria-label={`${gameLocale.statLine(x.text)} ${m.common_min()}`} value={picks.mins[x.id] ?? ""} oninput={(e) => setMin(x.id, e.currentTarget.value)} />
              {/if}
              <span class="frag mono" title={body}>{body}</span>
            </div>
          {/each}
        </div>
      {:else}
        <div class="dim small pad">{m.regex_no_mods()}</div>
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
    gap: 8px;
  }
  .cfg-row.classes {
    gap: 4px;
  }
  .classes .flbl {
    margin-right: 4px;
  }
  .fld-inline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .flbl,
  .plbl {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
  }
  .plbl {
    color: var(--fg-1);
  }
  .minval {
    width: 54px;
  }
  .colour {
    width: 42px;
  }
  .sep {
    width: 1px;
    height: 16px;
    background: var(--line-1);
  }
  .grow {
    flex: 1;
    min-width: 190px;
  }
  .extra {
    flex: 1;
    min-width: 150px;
  }
  .seg {
    display: inline-flex;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .seg button {
    padding: 2px 7px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-right: 1px solid var(--line-1);
    cursor: pointer;
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button.on {
    color: var(--fg-0);
    background: var(--bg-3);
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
  .stats {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(340px, 1fr));
    align-content: start;
  }
  .group {
    display: flex;
    flex-direction: column;
    border-right: 1px solid var(--line-0);
    border-bottom: 1px solid var(--line-1);
  }
  .srow {
    display: flex;
    align-items: center;
    gap: 6px;
    min-width: 0;
    padding: 4px 8px;
    border-bottom: 1px solid var(--line-0);
  }
  .srow:last-child {
    border-bottom: 0;
  }
  .srow.inc {
    background: var(--bg-2);
  }
  .actbtn {
    flex-shrink: 0;
    width: 20px;
    height: 20px;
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
  .stxt {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    text-align: left;
    background: transparent;
    border: 0;
    padding: 0;
    color: var(--fg-1);
    font-size: var(--fs-xs);
    cursor: pointer;
  }
  .stxt:hover {
    color: var(--fg-0);
  }
  .frag {
    flex: 0 0 14ch;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 11px;
    color: var(--fg-3);
    white-space: pre;
  }
  .pad {
    padding: 12px;
  }
</style>
