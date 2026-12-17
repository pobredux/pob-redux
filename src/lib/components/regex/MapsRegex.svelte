<script lang="ts">
  import { compileMaps, emptyMaps, MAP_RARITIES, MAX_TIER, type MapRarity, type MapsData, type MapsMod, type MapsState, type Tri } from "$lib/regex/maps";
  import { regexes } from "$lib/state/regex.svelte";
  import { game, type Game } from "$lib/state/game.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";

  let { picks = $bindable(), editing = $bindable(null), label }: { picks: MapsState; editing?: string | null; label: string } = $props();

  const LOADERS: Record<Game, () => Promise<{ default: unknown }>> = {
    poe1: () => import("$lib/regex/data/poe1/maps.json"),
    poe2: () => import("$lib/regex/data/poe2/waystones.json"),
  };

  let data = $state.raw<MapsData | null>(null);
  let error = $state<string | null>(null);
  let search = $state("");
  let testerOpen = $state(false);
  let testText = $state("");

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    LOADERS[game.current]()
      .then((mod) => live && (data = mod.default as MapsData))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const compiled = $derived(data ? compileMaps(data, picks) : { query: "", terms: [] });
  const byId = $derived(new Map((data?.mods ?? []).map((x) => [x.id, x])));
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const rarityLabel: Record<MapRarity, () => string> = { normal: m.items_rarity_normal, magic: m.items_rarity_magic, rare: m.items_rarity_rare };

  const sortKey = (x: MapsMod) => x.text[0].replace(/^[^A-Za-z]+/, "");
  const columns = $derived.by(() => {
    const q = search.trim().toLowerCase();
    const list = (data?.mods ?? [])
      .filter((x) => !q || x.text.some((t) => t.toLowerCase().includes(q) || gameLocale.statLine(t).toLowerCase().includes(q)))
      .sort((a, b) => sortKey(a).localeCompare(sortKey(b)));
    return [
      { key: "prefix", title: m.regex_prefixes(), list: list.filter((x) => x.affix === "prefix") },
      { key: "suffix", title: m.regex_suffixes(), list: list.filter((x) => x.affix === "suffix") },
    ];
  });

  const dirty = $derived(
    picks.want.length > 0 ||
      picks.avoid.length > 0 ||
      Object.keys(picks.mins).length > 0 ||
      picks.rarity.length > 0 ||
      picks.corrupted !== "any" ||
      picks.unidentified !== "any" ||
      picks.tier.some((v) => v !== null) ||
      Object.values(picks.counts).some((r) => r.some((v) => v !== null)) ||
      !!picks.custom.trim(),
  );

  function toggle(id: string, kind: "want" | "avoid") {
    const other = kind === "want" ? "avoid" : "want";
    const on = picks[kind].includes(id);
    picks[kind] = on ? picks[kind].filter((x) => x !== id) : [...picks[kind], id];
    if (!on) picks[other] = picks[other].filter((x) => x !== id);
  }

  const num = (v: string) => {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) ? n : null;
  };

  function setMin(id: string, v: string) {
    const { [id]: _, ...rest } = picks.mins;
    const n = num(v);
    picks.mins = n && n > 0 ? { ...rest, [id]: n } : rest;
  }

  function setRarity(r: MapRarity) {
    picks.rarity = picks.rarity.includes(r) ? picks.rarity.filter((x) => x !== r) : [...picks.rarity, r];
  }

  function setCount(id: string, i: 0 | 1, v: string) {
    const cur = picks.counts[id] ?? [null, null];
    picks.counts = { ...picks.counts, [id]: i === 0 ? [num(v), cur[1]] : [cur[0], num(v)] };
  }

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState("maps", name, compiled.query, picks);
  }

  const also = (x: MapsMod) => (x.shares?.length ? m.regex_maps_also({ mods: x.shares.map((id) => byId.get(id)?.text.join(" / ") ?? id).join("; ") }) : undefined);
</script>

{#snippet tri(value: Tri, set: (v: Tri) => void, name: string)}
  <div class="seg sm" role="group" aria-label={name}>
    <button type="button" class:on={value === "any"} onclick={() => set("any")}>{m.regex_rarity_any()}</button>
    <button type="button" class:on={value === "yes"} onclick={() => set("yes")}>{m.regex_maps_yes()}</button>
    <button type="button" class:on={value === "no"} onclick={() => set("no")}>{m.regex_maps_no()}</button>
  </div>
{/snippet}

{#snippet span(name: string, value: [number | null, number | null], max: number, set: (i: 0 | 1, v: string) => void, min = 0)}
  <div class="fld-inline">
    <span class="flbl">{name}</span>
    <input class="input xs num minval" type="number" {min} {max} placeholder={m.common_min()} aria-label={`${name} ${m.common_min()}`} value={value[0] ?? ""} oninput={(e) => set(0, e.currentTarget.value)} />
    <span class="dim">–</span>
    <input class="input xs num minval" type="number" {min} {max} placeholder={m.common_max()} aria-label={`${name} ${m.common_max()}`} value={value[1] ?? ""} oninput={(e) => set(1, e.currentTarget.value)} />
  </div>
{/snippet}

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyMaps())}
    canReset={dirty}
    bind:tester={testerOpen}
  >
    {#snippet chips()}
      {#each [...picks.want.map((id) => ["want", id] as const), ...picks.avoid.map((id) => ["avoid", id] as const)] as [kind, id] (kind + id)}
        {@const x = byId.get(id)}
        {#if x}
          <span class="chip" class:excl={kind === "avoid"} title={x.frag}>
            <span class="chip-sign">{kind === "avoid" ? "!" : "+"}</span>
            <span class="chip-lbl">{gameLocale.statLine(x.text[0])}</span>
            <button class="chip-x" aria-label={m.common_remove()} onclick={() => toggle(id, kind)}>✕</button>
          </span>
        {/if}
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
          {#each MAP_RARITIES as r (r)}
            <button type="button" class="tag" class:on={picks.rarity.includes(r)} aria-pressed={picks.rarity.includes(r)} onclick={() => setRarity(r)}>{rarityLabel[r]()}</button>
          {/each}
        </div>
        <span class="sep"></span>
        {@render span(m.regex_maps_tier(), picks.tier, MAX_TIER, (i, v) => (picks.tier = i === 0 ? [num(v), picks.tier[1]] : [picks.tier[0], num(v)]), 1)}
        {#each data.counts ?? [] as c (c.id)}
          <span class="sep"></span>
          {@render span(c.id === "revives" ? m.regex_maps_revives() : c.label, picks.counts[c.id] ?? [null, null], 9, (i, v) => setCount(c.id, i, v))}
        {/each}
        <span class="sep"></span>
        <div class="fld-inline">
          <span class="flbl">{m.items_custom_corrupted()}</span>
          {@render tri(picks.corrupted, (v) => (picks.corrupted = v), m.items_custom_corrupted())}
        </div>
        {#if game.current === "poe1"}
          <div class="fld-inline">
            <span class="flbl">{m.regex_maps_unidentified()}</span>
            {@render tri(picks.unidentified, (v) => (picks.unidentified = v), m.regex_maps_unidentified())}
          </div>
        {/if}
      </div>

      <div class="cfg-row sub">
        <span class="flbl">{m.regex_maps_at_least()}</span>
        {#each data.props as p (p.id)}
          <label class="fld-inline">
            <span class="plbl">{p.label}</span>
            <input class="input xs num minval" type="number" min="0" max="999" value={picks.mins[p.id] ?? ""} oninput={(e) => setMin(p.id, e.currentTarget.value)} />
          </label>
        {/each}
        <div class="seg sm" role="group" aria-label={m.regex_maps_at_least()}>
          <button type="button" class:on={picks.minsAll} onclick={() => (picks.minsAll = true)}>{m.regex_match_all()}</button>
          <button type="button" class:on={!picks.minsAll} onclick={() => (picks.minsAll = false)}>{m.regex_match_any()}</button>
        </div>
        <label class="chk small" title={m.regex_maps_round_title()}>
          <input type="checkbox" bind:checked={picks.round} />
          {m.regex_maps_round()}
        </label>
      </div>

      <div class="cfg-row search-row">
        <input class="input sm grow" type="search" placeholder={m.common_search()} aria-label={m.common_search()} bind:value={search} />
        <div class="fld-inline">
          <span class="flbl">{m.regex_maps_wanted()}</span>
          <div class="seg sm" role="group" aria-label={m.regex_maps_wanted()}>
            <button type="button" class:on={picks.wantAll} onclick={() => (picks.wantAll = true)}>{m.regex_match_all()}</button>
            <button type="button" class:on={!picks.wantAll} onclick={() => (picks.wantAll = false)}>{m.regex_match_any()}</button>
          </div>
        </div>
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
    </div>

    <div class="cols">
      {#each columns as col (col.key)}
        <div class="col">
          <div class="colhead">
            <span class="label">{col.title}</span>
            <span class="dim num">{col.list.length}</span>
          </div>
          <div class="list scroll-hint" {@attach scrollHint}>
            {#each col.list as x (x.id)}
              {@const want = picks.want.includes(x.id)}
              {@const avoid = picks.avoid.includes(x.id)}
              <div class="mrow" class:inc={want} class:exc={avoid}>
                <div class="mbtns">
                  <button type="button" class="actbtn add" class:on={want} aria-pressed={want} title={m.regex_include_title()} onclick={() => toggle(x.id, "want")}>+</button>
                  <button type="button" class="actbtn sub" class:on={avoid} aria-pressed={avoid} title={m.regex_exclude_title()} onclick={() => toggle(x.id, "avoid")}>−</button>
                </div>
                <button type="button" class="mtxt" title={also(x)} onclick={() => toggle(x.id, "avoid")}>
                  {#each x.text as line, li (li)}
                    <span class="tmpl">{gameLocale.statLine(line)}</span>
                  {/each}
                </button>
                <span class="frag mono">{x.frag}</span>
              </div>
            {:else}
              <div class="dim small pad">{m.regex_no_mods()}</div>
            {/each}
          </div>
        </div>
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
  .cfg-row.sub {
    gap: 6px 10px;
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
  .chk {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    color: var(--fg-1);
    cursor: pointer;
  }
  .cols {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .col {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
    border-right: 1px solid var(--line-0);
  }
  .col:last-child {
    border-right: 0;
  }
  .colhead {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 6px 10px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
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
  .mrow.exc {
    background: color-mix(in srgb, var(--bad) 10%, var(--bg-1));
  }
  .mbtns {
    display: inline-flex;
    gap: 2px;
    flex-shrink: 0;
  }
  .actbtn {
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
  .actbtn.sub.on {
    background: var(--bad);
    border-color: var(--bad);
    color: var(--bg-0);
    font-weight: 700;
  }
  .mtxt {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 1px;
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
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .frag {
    flex-shrink: 0;
    font-size: 11px;
    color: var(--fg-3);
    white-space: pre;
  }
  .pad {
    padding: 12px;
  }
</style>
