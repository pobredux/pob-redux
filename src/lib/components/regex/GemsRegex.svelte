<script lang="ts">
  import { compileGems, emptyGems, GEM_KINDS, showGem, type GemKind, type GemsData, type GemsState } from "$lib/regex/gems";
  import { regexes } from "$lib/state/regex.svelte";
  import { loadRegexData } from "$lib/regex/data";
  import { scrollHint } from "$lib/scroll-hint";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";

  let { picks = $bindable(), editing = $bindable(null), label }: { picks: GemsState; editing?: string | null; label: string } = $props();

  const KIND_LABEL: Record<GemKind, () => string> = {
    skill: m.regex_gems_skill,
    support: m.regex_gems_support,
    awakened: m.regex_gems_awakened,
    transfigured: m.regex_gems_transfigured,
    vaal: m.regex_gems_vaal,
  };

  let data = $state.raw<GemsData | null>(null);
  let error = $state<string | null>(null);
  let search = $state("");
  let testerOpen = $state(false);
  let testText = $state("");

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    loadRegexData<GemsData>("poe1", "gems", regexes.lang)
      .then((d) => live && (data = d))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const compiled = $derived(data ? compileGems(data, picks) : { query: "", terms: [] });
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const byId = $derived(new Map((data?.gems ?? []).map((g) => [g.id, g])));
  const names = $derived(new Set((data?.gems ?? []).map((g) => g.name)));
  const shown = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return (data?.gems ?? []).filter((g) => showGem(g, picks.kinds) && (!q || g.name.toLowerCase().includes(q)));
  });
  const dirty = $derived(
    picks.gems.length > 0 || picks.kinds.length > 0 || picks.level.some((v) => v !== null) || picks.max || picks.quality.some((v) => v !== null) || !!picks.custom.trim(),
  );

  const flip = <T,>(list: T[], x: T) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);

  const num = (v: string, floor: number, max: number) => {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) && n >= floor ? Math.min(max, n) : null;
  };

  function setLevel(i: 0 | 1, v: string) {
    const n = num(v, 1, data!.maxLevel);
    picks.level = i === 0 ? [n, picks.level[1]] : [picks.level[0], n];
  }

  function setQuality(i: 0 | 1, v: string) {
    const n = num(v, 0, data!.maxQuality);
    picks.quality = i === 0 ? [n, picks.quality[1]] : [picks.quality[0], n];
  }

  const vaalOf = (name: string) => (names.has(`Vaal ${name}`) ? m.regex_gems_vaal_title({ name: `Vaal ${name}` }) : undefined);

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState("gems", name, compiled.query, picks);
  }
</script>

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyGems())}
    canReset={dirty}
    bind:tester={testerOpen}
  >
    {#snippet chips()}
      {#each picks.gems as id (id)}
        {const g = $derived(byId.get(id))}
        {#if g}
          <span class="chip" title={g.frag}>
            <span class="chip-sign">+</span>
            <span class="chip-lbl">{g.name}</span>
            <button class="chip-x" aria-label={m.common_remove()} onclick={() => (picks.gems = picks.gems.filter((x) => x !== id))}>✕</button>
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
        <div class="fld-inline" title={m.regex_gems_level_title()}>
          <span class="flbl">{m.regex_gems_level()}</span>
          <input class="input xs num minval" type="number" min="1" max={data.maxLevel} placeholder={m.common_min()} aria-label={`${m.regex_gems_level()} ${m.common_min()}`} value={picks.level[0] ?? ""} oninput={(e) => setLevel(0, e.currentTarget.value)} />
          <span class="dim">–</span>
          <input class="input xs num minval" type="number" min="1" max={data.maxLevel} placeholder={m.common_max()} aria-label={`${m.regex_gems_level()} ${m.common_max()}`} value={picks.level[1] ?? ""} oninput={(e) => setLevel(1, e.currentTarget.value)} />
        </div>
        <label class="chk">
          <input type="checkbox" bind:checked={picks.max} />
          {m.regex_gems_max()}
        </label>
        <span class="sep"></span>
        <div class="fld-inline">
          <span class="flbl">{m.regex_gems_quality()}</span>
          <input class="input xs num minval" type="number" min="0" max={data.maxQuality} placeholder={m.common_min()} aria-label={`${m.regex_gems_quality()} ${m.common_min()}`} value={picks.quality[0] ?? ""} oninput={(e) => setQuality(0, e.currentTarget.value)} />
          <span class="dim">–</span>
          <input class="input xs num minval" type="number" min="0" max={data.maxQuality} placeholder={m.common_max()} aria-label={`${m.regex_gems_quality()} ${m.common_max()}`} value={picks.quality[1] ?? ""} oninput={(e) => setQuality(1, e.currentTarget.value)} />
        </div>
      </div>
      <div class="cfg-row">
        <div class="fld-inline" role="group" aria-label={m.regex_affix_type()}>
          <span class="flbl">{m.regex_affix_type()}</span>
          {#each GEM_KINDS as k (k)}
            <button type="button" class={["tag", { on: picks.kinds.includes(k) }]} aria-pressed={picks.kinds.includes(k)} onclick={() => (picks.kinds = flip(picks.kinds, k))}>{KIND_LABEL[k]()}</button>
          {/each}
        </div>
      </div>
      <div class="cfg-row">
        <input class="input sm grow" type="search" placeholder={m.common_search()} aria-label={m.common_search()} bind:value={search} />
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
    </div>

    <div class="colhead">
      <span class="label">{m.regex_page_gems()}</span>
      <span class="dim num">{shown.length}</span>
    </div>
    <div class="list scroll-hint" {@attach scrollHint}>
      {#each shown as g (g.id)}
        {const on = $derived(picks.gems.includes(g.id))}
        <div class={["mrow", { inc: on }]}>
          <button type="button" class={["actbtn add", { on }]} aria-pressed={on} title={m.regex_include_title()} onclick={() => (picks.gems = flip(picks.gems, g.id))}>+</button>
          <button type="button" class="mtxt" title={vaalOf(g.name)} onclick={() => (picks.gems = flip(picks.gems, g.id))}>
            <span class="tmpl">{g.name}</span>
          </button>
          <span class="frag mono" title={g.frag}>{g.frag}</span>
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
    gap: 8px;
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
  .minval {
    width: 54px;
  }
  .chk {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    cursor: pointer;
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
    align-items: center;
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
    flex: 0 0 20ch;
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
