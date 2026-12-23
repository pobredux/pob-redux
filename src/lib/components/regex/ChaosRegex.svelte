<script lang="ts">
  import { compileChaos, emptyChaos, MAX_AREA_LEVEL, type ChaosData, type ChaosState } from "$lib/regex/chaos";
  import { regexes } from "$lib/state/regex.svelte";
  import { loadRegexData } from "$lib/regex/data";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";

  let { picks = $bindable(), editing = $bindable(null), label }: { picks: ChaosState; editing?: string | null; label: string } = $props();

  let data = $state.raw<ChaosData | null>(null);
  let error = $state<string | null>(null);
  let testerOpen = $state(false);
  let testText = $state("");

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    loadRegexData<ChaosData>("poe2", "chaos", regexes.lang)
      .then((d) => live && (data = d))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const compiled = $derived(data ? compileChaos(data, picks) : { query: "", terms: [] });
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const dirty = $derived(picks.level.some((v) => v !== null) || picks.trials.length > 0 || picks.fates.length > 0 || !!picks.custom.trim());

  const flip = <T,>(list: T[], x: T) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);

  const num = (v: string) => {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) && n > 0 ? Math.min(MAX_AREA_LEVEL, n) : null;
  };

  function setLevel(i: 0 | 1, v: string) {
    picks.level = i === 0 ? [num(v), picks.level[1]] : [picks.level[0], num(v)];
  }

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState("chaos", name, compiled.query, picks);
  }
</script>

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyChaos())}
    canReset={dirty}
    bind:tester={testerOpen}
  />

  {#if testerOpen}
    <RegexTester query={compiled.query} bind:text={testText} />
  {/if}

  {#if error}
    <div class="dim small pad">{error}</div>
  {:else if data}
    <div class="cfg">
      <div class="cfg-row">
        <div class="fld-inline">
          <span class="flbl">{m.regex_area_level()}</span>
          <input class="input xs num minval" type="number" min="1" max={MAX_AREA_LEVEL} placeholder={m.common_min()} aria-label={`${m.regex_area_level()} ${m.common_min()}`} value={picks.level[0] ?? ""} oninput={(e) => setLevel(0, e.currentTarget.value)} />
          <span class="dim">–</span>
          <input class="input xs num minval" type="number" min="1" max={MAX_AREA_LEVEL} placeholder={m.common_max()} aria-label={`${m.regex_area_level()} ${m.common_max()}`} value={picks.level[1] ?? ""} oninput={(e) => setLevel(1, e.currentTarget.value)} />
        </div>
        <span class="sep"></span>
        <div class="fld-inline" role="group" aria-label={m.regex_chaos_trials()}>
          <span class="flbl">{m.regex_chaos_trials()}</span>
          {#each data.lengths as l (l.length)}
            <button type="button" class={["tag num", { on: picks.trials.includes(l.length) }]} aria-pressed={picks.trials.includes(l.length)} title={m.regex_chaos_trials_title({ level: l.minLevel })} onclick={() => (picks.trials = flip(picks.trials, l.length))}>{l.length}</button>
          {/each}
        </div>
        <span class="sep"></span>
        <div class="fld-inline" role="group" aria-label={m.regex_chaos_fate()} title={m.regex_chaos_fate_title()}>
          <span class="flbl">{m.regex_chaos_fate()}</span>
          {#each data.fates as f (f.id)}
            <button type="button" class={["tag", { on: picks.fates.includes(f.id) }]} aria-pressed={picks.fates.includes(f.id)} onclick={() => (picks.fates = flip(picks.fates, f.id))}>{f.name}</button>
          {/each}
        </div>
      </div>
      <div class="cfg-row">
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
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
  .sep {
    width: 1px;
    height: 16px;
    background: var(--line-1);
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
  .pad {
    padding: 12px;
  }
</style>
