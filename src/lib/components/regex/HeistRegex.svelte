<script lang="ts">
  import { compileHeist, emptyHeist, jobPiece, jobRange, type HeistData, type HeistRogue, type HeistState } from "$lib/regex/heist";
  import { MAX_AREA_LEVEL } from "$lib/regex/chaos";
  import { regexes } from "$lib/state/regex.svelte";
  import { loadRegexData } from "$lib/regex/data";
  import { scrollHint } from "$lib/scroll-hint";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";

  let { picks = $bindable(), editing = $bindable(null), label }: { picks: HeistState; editing?: string | null; label: string } = $props();

  let data = $state.raw<HeistData | null>(null);
  let error = $state<string | null>(null);
  let testerOpen = $state(false);
  let testText = $state("");

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    loadRegexData<HeistData>("poe1", "heist", regexes.lang)
      .then((d) => live && (data = d))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const compiled = $derived(data ? compileHeist(data, picks) : { query: "", terms: [] });
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const jobName = $derived(new Map((data?.jobs ?? []).map((j) => [j.id, j.name])));
  const active = $derived(data ? data.jobs.filter((j) => jobRange(data!, picks, j.id)).length : 0);
  const dirty = $derived(
    picks.types.length > 0 || picks.level.some((v) => v !== null) || Object.keys(picks.jobs).length > 0 || picks.bonus || picks.values.length > 0 || !picks.both || !!picks.custom.trim(),
  );

  const flip = <T,>(list: T[], x: T) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);

  const num = (v: string, max: number) => {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) && n > 0 ? Math.min(max, n) : null;
  };

  function setLevel(i: 0 | 1, v: string) {
    picks.level = i === 0 ? [num(v, MAX_AREA_LEVEL), picks.level[1]] : [picks.level[0], num(v, MAX_AREA_LEVEL)];
  }

  function setJob(job: string, i: 0 | 1, v: string) {
    const old = picks.jobs[job] ?? [null, null];
    const next: [number | null, number | null] = i === 0 ? [num(v, data!.maxJob), old[1]] : [old[0], num(v, data!.maxJob)];
    const { [job]: _drop, ...rest } = picks.jobs;
    picks.jobs = next[0] === null && next[1] === null ? rest : { ...rest, [job]: next };
  }

  function applyRogue(r: HeistRogue) {
    const jobs = { ...picks.jobs };
    for (const [job, level] of Object.entries(r.jobs)) {
      const old = jobs[job];
      jobs[job] = [old?.[0] ?? null, Math.max(old?.[1] ?? 0, level)];
    }
    picks.jobs = jobs;
  }

  const rogueTitle = (r: HeistRogue) => Object.entries(r.jobs).map(([job, level]) => `${jobName.get(job) ?? job} ${level}`).join(", ");

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState("heist", name, compiled.query, picks);
  }
</script>

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyHeist())}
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
        <div class="fld-inline" role="group" aria-label={m.regex_affix_type()}>
          <span class="flbl">{m.regex_affix_type()}</span>
          {#each data.types as t (t.id)}
            <button type="button" class={["tag", { on: picks.types.includes(t.id) }]} aria-pressed={picks.types.includes(t.id)} onclick={() => (picks.types = flip(picks.types, t.id))}>{t.name}</button>
          {/each}
        </div>
        <span class="sep"></span>
        <div class="fld-inline">
          <span class="flbl">{m.regex_area_level()}</span>
          <input class="input xs num minval" type="number" min="1" max={MAX_AREA_LEVEL} placeholder={m.common_min()} aria-label={`${m.regex_area_level()} ${m.common_min()}`} value={picks.level[0] ?? ""} oninput={(e) => setLevel(0, e.currentTarget.value)} />
          <span class="dim">–</span>
          <input class="input xs num minval" type="number" min="1" max={MAX_AREA_LEVEL} placeholder={m.common_max()} aria-label={`${m.regex_area_level()} ${m.common_max()}`} value={picks.level[1] ?? ""} oninput={(e) => setLevel(1, e.currentTarget.value)} />
        </div>
      </div>
      <div class="cfg-row">
        <div class="fld-inline" role="group" aria-label={m.regex_heist_value()}>
          <span class="flbl">{m.regex_heist_value()}</span>
          {#each data.values as v (v.id)}
            <button type="button" class={["tag", { on: picks.values.includes(v.id) }]} aria-pressed={picks.values.includes(v.id)} onclick={() => (picks.values = flip(picks.values, v.id))}>{v.name}</button>
          {/each}
        </div>
        <span class="sep"></span>
        <div class="fld-inline">
          <span class="flbl">{m.regex_heist_match()}</span>
          <div class="seg sm" role="group" aria-label={m.regex_heist_match()}>
            <button type="button" class={{ on: picks.both }} onclick={() => (picks.both = true)}>{m.regex_match_all()}</button>
            <button type="button" class={{ on: !picks.both }} onclick={() => (picks.both = false)}>{m.regex_match_any()}</button>
          </div>
        </div>
      </div>
      <div class="cfg-row">
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
    </div>

    <div class="colhead">
      <span class="label">{m.regex_heist_jobs()}</span>
      <span class="dim num">{active}</span>
    </div>
    <div class="rogues" role="group" aria-label={m.regex_heist_rogues()}>
      <span class="flbl">{m.regex_heist_rogues()}</span>
      {#each data.rogues as r (r.id)}
        <button type="button" class="tag" title={rogueTitle(r)} onclick={() => applyRogue(r)}>{r.name}</button>
      {/each}
      <span class="sep"></span>
      <label class="chk" title={m.regex_heist_bonus_title()}>
        <input type="checkbox" bind:checked={picks.bonus} />
        {m.regex_heist_bonus()}
      </label>
    </div>
    <div class="list scroll-hint" {@attach scrollHint}>
      {#each data.jobs as j (j.id)}
        {const span = $derived(picks.jobs[j.id] ?? [null, null])}
        {const piece = $derived(jobPiece(data, picks, j) ?? j.frag)}
        <div class={["jrow", { on: !!jobRange(data, picks, j.id) }]}>
          <span class="jname">{j.name}</span>
          <input class="input xs num minval" type="number" min="1" max={data.maxJob} placeholder={m.common_min()} aria-label={`${j.name} ${m.common_min()}`} value={span[0] ?? ""} oninput={(e) => setJob(j.id, 0, e.currentTarget.value)} />
          <span class="dim">–</span>
          <input class="input xs num minval" type="number" min="1" max={data.maxJob} placeholder={m.common_max()} aria-label={`${j.name} ${m.common_max()}`} value={span[1] ?? ""} oninput={(e) => setJob(j.id, 1, e.currentTarget.value)} />
          <span class="frag mono" title={piece}>{piece}</span>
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
  .cfg-row,
  .rogues {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 8px;
  }
  .rogues {
    gap: 4px;
    padding: 6px 10px;
    border-bottom: 1px solid var(--line-0);
  }
  .chk {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    cursor: pointer;
  }
  .rogues .flbl {
    margin-right: 4px;
  }
  .rogues .sep {
    margin: 0 4px;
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
  .sep {
    width: 1px;
    height: 16px;
    background: var(--line-1);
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
  .jrow {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 5px 10px;
    border-bottom: 1px solid var(--line-0);
  }
  .jrow.on {
    background: var(--bg-2);
  }
  .jname {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-xs);
    color: var(--fg-1);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .jrow.on .jname {
    color: var(--fg-0);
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
