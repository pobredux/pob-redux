<script lang="ts">
  import { avoidFrags, compileUltimatum, emptyUltimatum, UNIQUE_REWARD, type UltimatumData, type UltimatumFamily, type UltimatumState } from "$lib/regex/ultimatum";
  import { MAX_AREA_LEVEL } from "$lib/regex/chaos";
  import { regexes } from "$lib/state/regex.svelte";
  import { loadRegexData } from "$lib/regex/data";
  import { scrollHint } from "$lib/scroll-hint";
  import RegexOutbar from "./RegexOutbar.svelte";
  import RegexTester from "./RegexTester.svelte";
  import { m } from "$lib/paraglide/messages";

  let { picks = $bindable(), editing = $bindable(null), label }: { picks: UltimatumState; editing?: string | null; label: string } = $props();

  const ROMAN = ["", "I", "II", "III", "IV", "V"];

  let data = $state.raw<UltimatumData | null>(null);
  let error = $state<string | null>(null);
  let search = $state("");
  let testerOpen = $state(false);
  let testText = $state("");

  $effect(() => {
    let live = true;
    data = null;
    error = null;
    loadRegexData<UltimatumData>("poe1", "ultimatum", regexes.lang)
      .then((d) => live && (data = d))
      .catch((e) => live && (error = String(e)));
    return () => (live = false);
  });

  const compiled = $derived(data ? compileUltimatum(data, picks) : { query: "", terms: [] });
  const entry = $derived(regexes.find(editing));
  const saved = $derived(!!entry && entry.query === compiled.query);
  const avoidChips = $derived(
    (data?.families ?? []).flatMap((f) => {
      const picked = f.tiers.filter((t) => picks.avoid.includes(t.id));
      if (f.tiers.length > 1 && picked.length === f.tiers.length) return [{ key: f.id, name: f.name, frag: f.frag, ids: picked.map((t) => t.id) }];
      return picked.map((t) => ({ key: t.id, name: t.name, frag: t.frag, ids: [t.id] }));
    }),
  );
  const families = $derived.by(() => {
    const q = search.trim().toLowerCase();
    return (data?.families ?? []).filter((f) => !q || f.name.toLowerCase().includes(q) || f.tiers.some((t) => t.text.toLowerCase().includes(q)));
  });
  const dirty = $derived(
    picks.level.some((v) => v !== null) ||
      picks.challenges.length > 0 ||
      picks.skip.length > 0 ||
      picks.rewards.length > 0 ||
      picks.sacrifices.length > 0 ||
      picks.avoid.length > 0 ||
      !!picks.custom.trim(),
  );
  const skipChips = $derived((data?.challenges ?? []).filter((c) => picks.skip.includes(c.id)));

  const flip = <T,>(list: T[], x: T) => (list.includes(x) ? list.filter((y) => y !== x) : [...list, x]);

  const num = (v: string) => {
    const n = Number.parseInt(v, 10);
    return Number.isFinite(n) && n > 0 ? Math.min(MAX_AREA_LEVEL, n) : null;
  };

  function cycleChallenge(id: string) {
    if (picks.challenges.includes(id)) {
      picks.challenges = picks.challenges.filter((x) => x !== id);
      picks.skip = [...picks.skip, id];
    } else if (picks.skip.includes(id)) picks.skip = picks.skip.filter((x) => x !== id);
    else picks.challenges = [...picks.challenges, id];
  }

  function toggleSacrifice(id: string) {
    picks.sacrifices = flip(picks.sacrifices, id);
    if (!picks.sacrifices.includes(id) && picks.amounts[id]) {
      const rest = { ...picks.amounts };
      delete rest[id];
      picks.amounts = rest;
    }
  }

  function toggleAmount(id: string, n: number) {
    const list = flip(picks.amounts[id] ?? [], n);
    picks.amounts = { ...picks.amounts, [id]: list };
  }

  function setLevel(i: 0 | 1, v: string) {
    picks.level = i === 0 ? [num(v), picks.level[1]] : [picks.level[0], num(v)];
  }

  const avoided = (f: UltimatumFamily) => f.tiers.filter((t) => picks.avoid.includes(t.id));

  function toggleFamily(f: UltimatumFamily) {
    const ids = f.tiers.map((t) => t.id);
    const all = avoided(f).length === f.tiers.length;
    picks.avoid = all ? picks.avoid.filter((id) => !ids.includes(id)) : [...picks.avoid.filter((id) => !ids.includes(id)), ...ids];
  }

  const familyFrag = (f: UltimatumFamily) => (avoided(f).length ? avoidFrags(data!, avoided(f).map((t) => t.id)).join("|") : f.frag);

  function save(name?: string) {
    if (!compiled.query) return;
    if (entry) regexes.update(entry.id, { query: compiled.query, state: picks });
    else if (name !== undefined) editing = regexes.addState("ultimatum", name, compiled.query, picks);
  }
</script>

<div class="builder">
  <RegexOutbar
    query={compiled.query}
    editing={!!entry}
    {saved}
    defaultName={() => label}
    onsave={save}
    onreset={() => (picks = emptyUltimatum())}
    canReset={dirty}
    bind:tester={testerOpen}
  >
    {#snippet chips()}
      {#each skipChips as c (c.id)}
        <span class="chip excl" title={c.frag}>
          <span class="chip-sign">!</span>
          <span class="chip-lbl">{c.name}</span>
          <button class="chip-x" aria-label={m.common_remove()} onclick={() => (picks.skip = picks.skip.filter((x) => x !== c.id))}>✕</button>
        </span>
      {/each}
      {#each avoidChips as c (c.key)}
        <span class="chip excl" title={c.frag}>
          <span class="chip-sign">!</span>
          <span class="chip-lbl">{c.name}</span>
          <button class="chip-x" aria-label={m.common_remove()} onclick={() => (picks.avoid = picks.avoid.filter((x) => !c.ids.includes(x)))}>✕</button>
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
        <div class="fld-inline">
          <span class="flbl">{m.regex_area_level()}</span>
          <input class="input xs num minval" type="number" min="1" max={MAX_AREA_LEVEL} placeholder={m.common_min()} aria-label={`${m.regex_area_level()} ${m.common_min()}`} value={picks.level[0] ?? ""} oninput={(e) => setLevel(0, e.currentTarget.value)} />
          <span class="dim">–</span>
          <input class="input xs num minval" type="number" min="1" max={MAX_AREA_LEVEL} placeholder={m.common_max()} aria-label={`${m.regex_area_level()} ${m.common_max()}`} value={picks.level[1] ?? ""} oninput={(e) => setLevel(1, e.currentTarget.value)} />
        </div>
        <span class="sep"></span>
        <div class="fld-inline" role="group" aria-label={m.regex_ult_challenge()} title={m.regex_ult_challenge_title()}>
          <span class="flbl">{m.regex_ult_challenge()}</span>
          {#each data.challenges as c (c.id)}
            {const on = $derived(picks.challenges.includes(c.id))}
            {const skipped = $derived(picks.skip.includes(c.id))}
            <button
              type="button"
              class={["tag", { on, skip: skipped }]}
              aria-label={skipped ? m.regex_ult_challenge_skipped({ name: c.name }) : c.name}
              aria-pressed={on ? "true" : skipped ? "mixed" : "false"}
              onclick={() => cycleChallenge(c.id)}>{#if skipped}<span class="sign">!</span>{/if}{c.name}</button>
          {/each}
        </div>
      </div>
      <div class="cfg-row tags" role="group" aria-label={m.regex_ult_reward()}>
        <span class="flbl">{m.regex_ult_reward()}</span>
        {#each data.rewards as r (r.id)}
          <button type="button" class={["tag", { on: picks.rewards.includes(r.id) }]} aria-pressed={picks.rewards.includes(r.id)} onclick={() => (picks.rewards = flip(picks.rewards, r.id))}>{r.name}</button>
        {/each}
        <button type="button" class={["tag", { on: picks.rewards.includes(UNIQUE_REWARD) }]} aria-pressed={picks.rewards.includes(UNIQUE_REWARD)} title={m.regex_ult_unique_title()} onclick={() => (picks.rewards = flip(picks.rewards, UNIQUE_REWARD))}>{m.regex_ult_unique()}</button>
      </div>
      <div class="cfg-row tags" role="group" aria-label={m.regex_ult_sacrifice()} title={m.regex_ult_sacrifice_title()}>
        <span class="flbl">{m.regex_ult_sacrifice()}</span>
        {#each data.sacrifices as x (x.id)}
          {const on = $derived(picks.sacrifices.includes(x.id))}
          <span class={["sac", { open: on && (x.amounts?.length ?? 0) > 1 }]}>
            <button type="button" class={["tag", { on }]} aria-pressed={on} onclick={() => toggleSacrifice(x.id)}>{x.name}</button>
            {#if on && x.amounts && x.amounts.length > 1}
              {#each x.amounts as a (a.n)}
                {const amountOn = $derived(picks.amounts[x.id]?.includes(a.n) ?? false)}
                <button type="button" class={["tier amt num", { on: amountOn }]} aria-pressed={amountOn} aria-label={m.regex_ult_amount({ name: x.name, count: a.n })} title={a.frag} onclick={() => toggleAmount(x.id, a.n)}>×{a.n}</button>
              {/each}
            {/if}
          </span>
        {/each}
      </div>
      <div class="cfg-row">
        <input class="input sm grow" type="search" placeholder={m.common_search()} aria-label={m.common_search()} bind:value={search} />
        <input class="input sm extra mono" placeholder={m.regex_maps_extra()} aria-label={m.regex_maps_extra()} bind:value={picks.custom} />
      </div>
    </div>

    <div class="colhead">
      <span class="label">{m.regex_ult_avoid()}</span>
      <span class="dim num">{families.length}</span>
    </div>
    <div class="list scroll-hint" {@attach scrollHint}>
      {#each families as f (f.id)}
        {const picked = $derived(avoided(f))}
        {const all = $derived(picked.length === f.tiers.length)}
        <div class={["mrow", { exc: picked.length > 0 }]}>
          <button type="button" class={["actbtn sub", { on: all }]} aria-pressed={all} title={m.regex_ult_avoid_all()} onclick={() => toggleFamily(f)}>−</button>
          <button type="button" class="mtxt" title={f.tiers.map((t) => `${t.name}: ${t.text}`).join("\n")} onclick={() => toggleFamily(f)}>
            <span class="tmpl">{f.name}</span>
          </button>
          {#if f.tiers.length > 1}
            <div class="tiers" role="group" aria-label={f.name}>
              {#each f.tiers as t (t.id)}
                {const on = $derived(picks.avoid.includes(t.id))}
                <button type="button" class={["tier num", { on }]} aria-pressed={on} title={`${t.name}: ${t.text}`} onclick={() => (picks.avoid = flip(picks.avoid, t.id))}>{ROMAN[t.tier] ?? t.tier}</button>
              {/each}
            </div>
          {/if}
          <span class="frag mono" title={familyFrag(f)}>{familyFrag(f)}</span>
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
  .cfg-row.tags {
    gap: 4px;
  }
  .tags .flbl {
    margin-right: 4px;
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
  .tag.skip {
    color: var(--fg-1);
    border-color: color-mix(in oklab, var(--bad) 60%, var(--line-1));
  }
  .sign {
    margin-right: 3px;
    color: var(--bad);
    font-weight: 700;
  }
  .sac {
    display: inline-flex;
    align-items: center;
    gap: 2px;
  }
  .sac.open {
    padding-right: 2px;
    border-right: 1px solid var(--line-0);
    margin-right: 2px;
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
  .mrow.exc {
    background: color-mix(in srgb, var(--bad) 10%, var(--bg-1));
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
  .tiers {
    display: inline-flex;
    gap: 2px;
    flex-shrink: 0;
  }
  .tier {
    min-width: 26px;
    padding: 1px 4px;
    font-size: var(--fs-xs);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    cursor: pointer;
  }
  .tier:hover {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .tier.on {
    background: var(--bad);
    border-color: var(--bad);
    color: var(--bg-0);
  }
  .tier.amt.on {
    background: var(--bg-3);
    border-color: var(--fg-3);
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
