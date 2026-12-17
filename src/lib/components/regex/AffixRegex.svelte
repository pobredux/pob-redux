<script lang="ts">
  import { compileAffix, emptyAffix, modBody, type AffixData, type AffixMod, type AffixState } from "$lib/regex/affix";
  import { RARITIES, type Rarity } from "$lib/regex/search";
  import { regexes } from "$lib/state/regex.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";

  type Page = "tablets" | "relics";
  let { page, picks = $bindable(), editing = $bindable(null), label }: { page: Page; picks: AffixState; editing?: string | null; label: string } = $props();

  const LOADERS: Record<Page, () => Promise<{ default: unknown }>> = {
    tablets: () => import("$lib/regex/data/poe2/tablets.json"),
    relics: () => import("$lib/regex/data/poe2/relics.json"),
  };

  let data = $state.raw<AffixData | null>(null);
  let error = $state<string | null>(null);
  let search = $state("");
  let testerOpen = $state(false);
  let testText = $state("");

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    LOADERS[page]()
      .then((mod) => live && (data = mod.default as AffixData))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const compiled = $derived(data ? compileAffix(data, picks) : { query: "", terms: [] });
  const byId = $derived(new Map((data?.mods ?? []).map((x) => [x.id, x])));
  const baseName = $derived(new Map((data?.bases ?? []).map((b) => [b.id, gameLocale.base(b.name)])));
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const rarityLabel: Record<Rarity, () => string> = { normal: m.items_rarity_normal, magic: m.items_rarity_magic, rare: m.items_rarity_rare };
  const hasMins = $derived((data?.mods ?? []).some((x) => x.min));

  const columns = $derived.by(() => {
    const q = search.trim().toLowerCase();
    const fits = (x: AffixMod) => !x.on || !picks.bases.length || x.on.some((b) => picks.bases.includes(b));
    const hit = (x: AffixMod) => !q || x.text.some((t) => t.toLowerCase().includes(q) || gameLocale.statLine(t).toLowerCase().includes(q));
    const order = new Map((data?.bases ?? []).map((b, i) => [b.id, i]));
    const rank = (x: AffixMod) => (x.on ? Math.min(...x.on.map((b) => order.get(b) ?? 0)) : -1);
    return (["prefix", "suffix"] as const).map((affix) => {
      const list = (data?.mods ?? []).filter((x) => x.affix === affix && fits(x) && hit(x));
      const sections = new Map<string, { title: string; rank: number; list: AffixMod[] }>();
      for (const x of list) {
        const key = x.on?.join(",") ?? "";
        const s = sections.get(key) ?? { title: x.on ? x.on.map((b) => baseName.get(b) ?? b).join(", ") : m.regex_affix_every(), rank: rank(x), list: [] };
        s.list.push(x);
        sections.set(key, s);
      }
      return {
        key: affix,
        title: affix === "prefix" ? m.regex_prefixes() : m.regex_suffixes(),
        count: list.length,
        sections: [...sections.values()].sort((a, b) => a.rank - b.rank),
      };
    });
  });

  const dirty = $derived(
    picks.want.length > 0 ||
      picks.avoid.length > 0 ||
      Object.keys(picks.mins).length > 0 ||
      picks.bases.length > 0 ||
      picks.rarity.length > 0 ||
      picks.uses !== null ||
      !!picks.custom.trim(),
  );

  const flip = <T,>(list: T[], x: T) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);

  function toggle(id: string, kind: "want" | "avoid") {
    const other = kind === "want" ? "avoid" : "want";
    const on = picks[kind].includes(id);
    picks[kind] = on ? picks[kind].filter((x) => x !== id) : [...picks[kind], id];
    if (!on) picks[other] = picks[other].filter((x) => x !== id);
  }

  const num = (v: string) => {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) && n > 0 ? n : null;
  };

  function setMin(id: string, v: string) {
    const { [id]: _, ...rest } = picks.mins;
    const n = num(v);
    picks.mins = n ? { ...rest, [id]: n } : rest;
    if (n && !picks.want.includes(id)) {
      picks.want = [...picks.want, id];
      picks.avoid = picks.avoid.filter((x) => x !== id);
    }
  }

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState(page, name, compiled.query, picks);
  }

  const chipText = (x: AffixMod) => `${gameLocale.statLine(x.text[0])}${x.min && picks.mins[x.id] ? ` ≥ ${picks.mins[x.id]}` : ""}`;
</script>

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyAffix())}
    canReset={dirty}
    bind:tester={testerOpen}
  >
    {#snippet chips()}
      {#each [...picks.want.map((id) => ["want", id] as const), ...picks.avoid.map((id) => ["avoid", id] as const)] as [kind, id] (kind + id)}
        {@const x = byId.get(id)}
        {#if x}
          <span class="chip" class:excl={kind === "avoid"} title={modBody(x, picks.mins[id], picks.round)}>
            <span class="chip-sign">{kind === "avoid" ? "!" : "+"}</span>
            <span class="chip-lbl">{chipText(x)}</span>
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
      <div class="cfg-row tags" role="group" aria-label={m.regex_affix_type()}>
        <span class="flbl">{m.regex_affix_type()}</span>
        {#each data.bases as b (b.id)}
          <button type="button" class="tag" class:on={picks.bases.includes(b.id)} aria-pressed={picks.bases.includes(b.id)} onclick={() => (picks.bases = flip(picks.bases, b.id))}>{baseName.get(b.id)}</button>
        {/each}
      </div>

      {#if data.fixed || data.uses}
        <div class="cfg-row">
          {#if data.fixed}
            <div class="fld-inline" role="group" aria-label={m.regex_filter_rarity()}>
              <span class="flbl">{m.regex_filter_rarity()}</span>
              {#each RARITIES as r (r)}
                <button type="button" class="tag" class:on={picks.rarity.includes(r)} aria-pressed={picks.rarity.includes(r)} onclick={() => (picks.rarity = flip(picks.rarity, r))}>{rarityLabel[r]()}</button>
              {/each}
            </div>
          {/if}
          {#if data.fixed && data.uses}
            <span class="sep"></span>
          {/if}
          {#if data.uses}
            <label class="fld-inline">
              <span class="flbl">{m.regex_affix_uses()}</span>
              <input class="input xs num minval" type="number" min="1" max="99" placeholder={m.common_min()} value={picks.uses ?? ""} oninput={(e) => (picks.uses = num(e.currentTarget.value))} />
            </label>
          {/if}
        </div>
      {/if}

      <div class="cfg-row search-row">
        <input class="input sm grow" type="search" placeholder={m.common_search()} aria-label={m.common_search()} bind:value={search} />
        <div class="fld-inline">
          <span class="flbl">{m.regex_maps_wanted()}</span>
          <div class="seg sm" role="group" aria-label={m.regex_maps_wanted()}>
            <button type="button" class:on={picks.wantAll} onclick={() => (picks.wantAll = true)}>{m.regex_match_all()}</button>
            <button type="button" class:on={!picks.wantAll} onclick={() => (picks.wantAll = false)}>{m.regex_match_any()}</button>
          </div>
        </div>
        {#if hasMins}
          <label class="chk small" title={m.regex_maps_round_title()}>
            <input type="checkbox" bind:checked={picks.round} />
            {m.regex_maps_round()}
          </label>
        {/if}
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
    </div>

    <div class="cols">
      {#each columns as col (col.key)}
        <div class="col">
          <div class="colhead">
            <span class="label">{col.title}</span>
            <span class="dim num">{col.count}</span>
          </div>
          <div class="list scroll-hint" {@attach scrollHint}>
            {#each col.sections as s (s.title)}
              <div class="sect">{s.title}</div>
              {#each s.list as x (x.id)}
                {@const want = picks.want.includes(x.id)}
                {@const avoid = picks.avoid.includes(x.id)}
                <div class="mrow" class:inc={want} class:exc={avoid}>
                  <div class="mbtns">
                    <button type="button" class="actbtn add" class:on={want} aria-pressed={want} title={m.regex_include_title()} onclick={() => toggle(x.id, "want")}>+</button>
                    <button type="button" class="actbtn sub" class:on={avoid} aria-pressed={avoid} title={m.regex_exclude_title()} onclick={() => toggle(x.id, "avoid")}>−</button>
                  </div>
                  <button type="button" class="mtxt" onclick={() => toggle(x.id, "want")}>
                    {#each x.text as line, li (li)}
                      <span class="tmpl" title={gameLocale.statLine(line)}>{gameLocale.statLine(line)}</span>
                    {/each}
                  </button>
                  {#if x.min}
                    <input class="input xs num minval" type="number" min="1" placeholder={m.common_min()} aria-label={`${gameLocale.statLine(x.text[0])} ${m.common_min()}`} value={picks.mins[x.id] ?? ""} oninput={(e) => setMin(x.id, e.currentTarget.value)} />
                  {/if}
                  <span class="frag mono" title={modBody(x, picks.mins[x.id], picks.round)}>{modBody(x, picks.mins[x.id], picks.round)}</span>
                </div>
              {/each}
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
  .cfg-row.tags {
    gap: 4px;
  }
  .tags .flbl {
    margin-right: 4px;
  }
  .fld-inline {
    display: inline-flex;
    align-items: center;
    gap: 5px;
  }
  .flbl {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
  }
  .minval {
    width: 54px;
    flex-shrink: 0;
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
  .sect {
    padding: 8px 10px 4px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    border-bottom: 1px solid var(--line-0);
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
    flex: 0 0 14ch;
    overflow: hidden;
    text-overflow: ellipsis;
    font-size: 11px;
    color: var(--fg-3);
    white-space: pre;
    text-align: right;
  }
  .pad {
    padding: 12px;
  }
</style>
