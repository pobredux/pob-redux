<script lang="ts">
  import { untrack } from "svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { engine, type TimelessNode, type TimelessWant } from "$lib/engine.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { build } from "$lib/state/build.svelte";
  import { timeless, type TimelessGoal, type TimelessOutcome } from "$lib/state/timeless.svelte";
  import { tradeWindow } from "$lib/state/trade.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { m } from "$lib/paraglide/messages";
  import { formatNumber } from "$lib/i18n/format";
  import { timelessName, timelessOption, timelessSocketLabel, timelessStat } from "$lib/engine-text";
  import Icon from "./Icon.svelte";
  import SearchSelect from "./SearchSelect.svelte";
  import SocketPreview from "./SocketPreview.svelte";
  import TimelessMap from "./TimelessMap.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const LEAGUE_KEY = "pob-redux:trade-league";
  const GOALS: { id: TimelessGoal; label: () => string }[] = [
    { id: "dps", label: m.timeless_goal_dps },
    { id: "ehp", label: m.timeless_goal_ehp },
    { id: "both", label: m.timeless_goal_both },
    { id: "weights", label: m.timeless_goal_weights },
  ];
  const PHASES = { measure: m.timeless_phase_measure, search: m.timeless_phase_search, exact: m.timeless_phase_exact };

  function savedLeague() {
    try {
      return localStorage.getItem(LEAGUE_KEY) ?? "";
    } catch {
      return "";
    }
  }

  let league = $state(savedLeague());
  let leagues = $state.raw<{ id: string; text: string }[] | null>(null);
  let query = $state("");

  $effect(() => {
    void build.info?.generation;
    untrack(() => void timeless.open());
  });

  $effect(() => {
    timeless.scheduleSave();
  });

  $effect(() => {
    engine
      .tradeLeagues()
      .then((r) => {
        leagues = r.leagues;
        if (!r.leagues.some((l) => l.id === untrack(() => league)) && r.leagues.length) league = r.leagues[0].id;
      })
      .catch(() => {
        leagues = null;
        if (!untrack(() => league)) league = "Standard";
      });
  });

  const info = $derived(timeless.info);
  const jewel = $derived(timeless.jewel);
  const vaal = $derived(jewel?.name === "vaal");
  const abyss = $derived(jewel?.name.startsWith("abyss_") ?? false);
  const weighing = $derived(timeless.goal === "weights");
  const socketLabel = $derived(timeless.socketNode ? timelessSocketLabel(timeless.socketNode.label) : "");
  const socketOptions = $derived(
    [...(info?.sockets ?? [])]
      .sort((a, b) => Number(b.allocated) - Number(a.allocated))
      .map((s) => ({ value: String(s.id), label: `${s.allocated ? "● " : ""}${timelessSocketLabel(s.label)}` })),
  );
  const extraOptions = $derived([
    { value: "", label: m.timeless_extra_none() },
    ...(info?.extra ?? []).map((x) => ({
      value: x.line,
      label: x.notable ? gameLocale.passive(x.name) : gameLocale.statLine(x.line),
      detail: x.stats.map((s) => gameLocale.statLine(s)).join("\n"),
      search: `${x.name} ${x.stats.join(" ")}`,
    })),
  ]);
  const radiusNotables = $derived((info?.radius ?? []).filter((n) => n.notable));
  const wants = $derived(new Map(timeless.wanted.map((w) => [w.id, w])));

  const nodeName = (n: { name: string }) => (timelessName(n.name) !== n.name ? timelessName(n.name) : gameLocale.passive(n.name));
  const byId = $derived(new Map((info?.nodes ?? []).map((n) => [n.id, n])));
  function effectName(n: { id: string; name: string }) {
    const stats = abyss ? byId.get(n.id)?.stats : undefined;
    return stats?.length === 1 ? statText(stats[0]) : nodeName(n);
  }
  const statText = (s: string) => (timelessStat(s) !== s ? timelessStat(s) : gameLocale.statLine(s));

  const effects = $derived.by(() => {
    const q = query.trim().toLowerCase();
    const found = (info?.nodes ?? []).filter(
      (n) => !q || `${n.name} ${nodeName(n)} ${n.stats.join(" ")} ${n.stats.map(statText).join(" ")}`.toLowerCase().includes(q),
    );
    const rank = (n: TimelessNode) => (weighing ? (wants.has(n.id) ? 1 : 0) : timeless.need[n.id] ? 1e6 : timeless.worth(n.id));
    return found.map((n) => ({ n, r: rank(n) })).sort((a, b) => b.r - a.r).map((x) => x.n);
  });

  const taken = $derived((timeless.shown?.nodes ?? []).filter((n) => n.allocated && !n.small));
  const smalls = $derived.by(() => {
    const out = new Map<string, { stats: string[]; names: string[] }>();
    for (const n of timeless.shown?.nodes ?? []) {
      if (!n.small || !n.allocated) continue;
      const key = n.stats.join("\n");
      const row = out.get(key) ?? { stats: n.stats, names: [] };
      row.names.push(gameLocale.passive(n.name));
      out.set(key, row);
    }
    return [...out.values()].sort((a, b) => b.names.length - a.names.length || a.stats[0].localeCompare(b.stats[0]));
  });

  function percent(v: number) {
    const rounded = Math.round(v * 10) / 10;
    return `${formatNumber(rounded, { signDisplay: "exceptZero", minimumFractionDigits: 1, maximumFractionDigits: 1 })}%`;
  }
  const tone = (v: number) => (Math.abs(v) < 0.05 ? "flat" : v > 0 ? "up" : "down");

  function toggle(n: TimelessNode) {
    if (weighing) timeless.wanted = wants.has(n.id) ? timeless.wanted.filter((w) => w.id !== n.id) : [...timeless.wanted, { id: n.id, weight: 1 }];
    else timeless.setNeed(n.id, timeless.need[n.id] ? 0 : 1);
  }

  function setWeight(id: string, field: "weight" | "weight2" | "minWeight", value: string) {
    const n = value.trim() === "" ? undefined : Number(value);
    timeless.wanted = timeless.wanted.map((w) => (w.id === id ? { ...w, [field]: Number.isFinite(n) ? n : undefined } : w));
  }

  const matters = (id: string) => {
    const e = timeless.effects.get(id);
    return weighing || !!timeless.need[id] || (!!e && Math.max(Math.abs(e.dps), Math.abs(e.ehp)) >= 0.05);
  };

  function made(o: TimelessOutcome) {
    const useful = o.nodes.filter((n) => matters(n.id));
    return [...(useful.length ? useful : o.nodes)]
      .sort((a, b) => timeless.worth(b.id) - timeless.worth(a.id));
  }

  async function trade() {
    const seeds = timeless.tradeSeeds;
    if (!seeds.length) return;
    try {
      localStorage.setItem(LEAGUE_KEY, league);
    } catch {}
    try {
      const r = await engine.timelessTradeUrl({ jewelType: timeless.jewelType, seeds, conqueror: timeless.conqueror, league });
      await tradeWindow.open(r.url);
      timeless.traded += seeds.length;
      timeless.note = m.timeless_trade_opened({ count: r.seeds });
    } catch (e) {
      build.error = String(e);
    }
  }

  async function copySeeds() {
    const seeds = timeless.tradeSeeds;
    try {
      await writeText(seeds.join("\n"));
      timeless.note = m.timeless_seeds_copied({ count: seeds.length });
    } catch (e) {
      build.error = String(e);
    }
  }

  function escape(e: KeyboardEvent) {
    if (e.key === "Escape" && !e.defaultPrevented) onclose();
  }
</script>

<svelte:window onkeydown={escape} />

{#snippet gainPair(gain: { dps: number; ehp: number })}
  <span class="gain num {tone(gain.dps)}">{percent(gain.dps)}</span>
  <span class="gain num {tone(gain.ehp)}">{percent(gain.ehp)}</span>
{/snippet}

{#snippet weightInput(w: TimelessWant, field: "weight" | "weight2" | "minWeight", title: string, placeholder: string)}
  <input
    class="input num wt"
    type="number"
    step="0.1"
    value={field === "weight" ? (w.weight ?? 1) : (w[field] ?? "")}
    {placeholder}
    {title}
    aria-label={title}
    disabled={timeless.running}
    oninput={(e) => setWeight(w.id, field, e.currentTarget.value)}
  />
{/snippet}

<div class="modal">
  <div class="panel dialog tl" role="dialog" aria-modal="true" aria-label={m.timeless_title()}>
    <header>
      {#if (info?.jewels.length ?? 0) <= 3}
        <div class="seg" role="radiogroup" aria-label={m.timeless_jewel_title()}>
          {#each info?.jewels ?? [] as j (j.id)}
            <button role="radio" aria-checked={j.id === timeless.jewelType} disabled={timeless.running} onclick={() => timeless.setJewel(j.id)}>{j.label}</button>
          {/each}
        </div>
      {:else}
        <select class="select" value={timeless.jewelType} onchange={(e) => timeless.setJewel(Number(e.currentTarget.value))} disabled={timeless.running} title={m.timeless_jewel_title()}>
          {#each info?.jewels ?? [] as j (j.id)}
            <option value={j.id}>{j.label}</option>
          {/each}
        </select>
      {/if}
      <div class="socket">
        <SearchSelect value={String(timeless.socket)} options={socketOptions} label={m.timeless_socket_title()} disabled={timeless.running} onchange={(v) => timeless.setSocket(Number(v))}>
          {#snippet aside(v)}
            <SocketPreview socket={Number(v)} radius={info?.radiusSize ?? 1800} ring={info?.ring} label={timelessSocketLabel(info?.sockets.find((s) => String(s.id) === v)?.label ?? "")} />
          {/snippet}
        </SearchSelect>
      </div>
      {#if (jewel?.conquerors.length ?? 0) > 1}
        <select class="select" value={timeless.conqueror} onchange={(e) => timeless.setConqueror(Number(e.currentTarget.value))} disabled={timeless.running} title={m.timeless_conqueror_title()}>
          {#each jewel?.conquerors ?? [] as c (c.id)}
            <option value={c.id}>{timelessOption(c.label)}</option>
          {/each}
        </select>
      {/if}
      <span class="sp"></span>
      <button class="btn ghost close" onclick={onclose} aria-label={m.common_close()} title={m.common_close()}><Icon name="x" size={14} /></button>
    </header>

    <div class="body">
      <section class="goals">
        <div class="seg wide" role="radiogroup" aria-label={m.timeless_goal_title()}>
          {#each GOALS as g (g.id)}
            <button
              role="radio"
              aria-checked={g.id === timeless.goal}
              disabled={timeless.running || (g.id !== "weights" && !timeless.measurable)}
              title={g.id !== "weights" && !timeless.measurable ? m.timeless_goal_locked() : undefined}
              onclick={() => timeless.setGoal(g.id)}>{g.label()}</button
            >
          {/each}
        </div>
        {#if !timeless.measurable && timeless.ready}<p class="hint">{m.timeless_goal_locked()}</p>{/if}
        <input class="input find" placeholder={m.timeless_search_placeholder()} aria-label={m.timeless_search_placeholder()} bind:value={query} />
        {#if !weighing && timeless.measured}
          <div class="cols slim">
            <span class="ttl">{m.timeless_effects()}</span>
            <span class="gain">{m.timeless_goal_dps()}</span>
            <span class="gain">{m.timeless_goal_ehp()}</span>
          </div>
        {/if}
        <div class="scroll scroll-hint" {@attach scrollHint}>
          {#each effects as n (n.id)}
            {const want = $derived(wants.get(n.id))}
            {const need = $derived(timeless.need[n.id] ?? 0)}
            {const worth = $derived(timeless.effects.get(n.id))}
            <div class={["eff", { on: weighing ? want : need }]}>
              <button class="pick" aria-pressed={weighing ? !!want : need > 0} disabled={timeless.running} onclick={() => toggle(n)} title={n.stats.map(statText).join("\n")}>
                <span class="nm">{effectName(n)}</span>
                {#if !weighing && worth}{@render gainPair(worth)}{/if}
              </button>
              {#if weighing && want}
                <div class="tune">
                  {@render weightInput(want, "weight", m.timeless_weight_title(), "")}
                  {#if vaal || n.second}{@render weightInput(want, "weight2", m.timeless_weight2_title(), m.timeless_col_second())}{/if}
                  {@render weightInput(want, "minWeight", m.timeless_min_title(), m.timeless_min_placeholder())}
                </div>
              {:else if !weighing && need}
                <div class="tune" title={m.timeless_need_title()}>
                  <button class="btn sm step" disabled={timeless.running} aria-label={m.timeless_need_less()} onclick={() => timeless.setNeed(n.id, need - 1)}>−</button>
                  <span class="num">{m.timeless_need_count({ count: need })}</span>
                  <button class="btn sm step" disabled={timeless.running || need >= 9} aria-label={m.timeless_need_more()} onclick={() => timeless.setNeed(n.id, need + 1)}>+</button>
                </div>
              {/if}
            </div>
          {:else}
            <p class="hint">{m.common_nothing_matches()}</p>
          {/each}
        </div>
        {#if weighing && timeless.measurable}
          <div class="line">
            <label class="chk" title={m.timeless_taken_only_title()}>
              <input type="checkbox" bind:checked={timeless.allocatedOnly} disabled={timeless.running} />
              {m.timeless_taken_only()}
            </label>
            {#if timeless.allocatedOnly}
              <input class="input num wt" type="number" min="0" max="20" bind:value={timeless.reach} disabled={timeless.running} title={m.timeless_reach_title()} aria-label={m.timeless_reach_title()} />
            {/if}
          </div>
        {/if}
        {#if info?.extra.length}
          <div class="extra">
            {#each [0, 1] as i (i)}
              <SearchSelect
                value={timeless.extra[i] ?? ""}
                options={extraOptions.filter((o) => !o.value || o.value !== timeless.extra[1 - i])}
                label={m.timeless_extra_title()}
                disabled={timeless.running || (i === 1 && !timeless.extra[0])}
                small
                onchange={(v) => timeless.setExtra(i, v)}
              />
            {/each}
          </div>
        {/if}
        {#if jewel?.name === "templar" && radiusNotables.length}
          <details class="keep">
            <summary>{m.timeless_keep()} {#if timeless.keep.length}<span class="num">{timeless.keep.length}</span>{/if}</summary>
            <div class="scroll short scroll-hint" {@attach scrollHint}>
              {#each radiusNotables as n (n.id)}
                <label class="chk">
                  <input
                    type="checkbox"
                    checked={timeless.keep.includes(n.name)}
                    onchange={(e) => (timeless.keep = e.currentTarget.checked ? [...timeless.keep, n.name] : timeless.keep.filter((k) => k !== n.name))}
                  />
                  {gameLocale.passive(n.name)}
                </label>
              {/each}
            </div>
          </details>
        {/if}
        <div class="go">
          {#if timeless.phase}
            <div class="prog" role="progressbar" aria-valuemin="0" aria-valuemax="100" aria-valuenow={Math.round(timeless.progress * 100)} aria-label={PHASES[timeless.phase]()}>
              <span style:width="{Math.min(timeless.progress, 1) * 100}%"></span>
              <em>{PHASES[timeless.phase]()}</em>
            </div>
            <button class="btn" onclick={() => timeless.stop()}>{m.common_stop()}</button>
          {:else}
            <button class="btn primary" onclick={() => timeless.run()} disabled={!timeless.ready || !timeless.socket || timeless.blocked || (weighing && !timeless.wanted.length)}>{m.timeless_find()}</button>
          {/if}
        </div>
      </section>

      <section class="view">
        <TimelessMap socket={timeless.socket} radius={info?.radiusSize ?? 1800} ring={info?.ring} seed={timeless.shown} label={socketLabel} />
        <div class="line seedline">
          <label class="seed">
            {m.timeless_seed_label()}
            <input
              class="input num"
              type="number"
              min={jewel?.seedMin}
              max={jewel?.seedMax}
              step={jewel?.step}
              value={timeless.seed ?? ""}
              placeholder={jewel ? `${jewel.seedMin}–${jewel.seedMax}` : ""}
              aria-invalid={!!timeless.seedError}
              onchange={(e) => e.currentTarget.value && timeless.check(e.currentTarget.valueAsNumber)}
            />
          </label>
          {#if timeless.gain}
            <span class="stat">{m.timeless_goal_dps()} <b class="num {tone(timeless.gain.dps)}">{percent(timeless.gain.dps)}</b></span>
            <span class="stat">{m.timeless_goal_ehp()} <b class="num {tone(timeless.gain.ehp)}">{percent(timeless.gain.ehp)}</b></span>
            {#if timeless.gain.tribute}<span class="stat">{m.timeless_tribute()} <b class="num">{formatNumber(timeless.gain.tribute)}</b></span>{/if}
          {/if}
          <span class="sp"></span>
          {#if timeless.shown}
            {const added = $derived(timeless.added[timeless.shown.seed] !== undefined)}
            <label class="chk" title={m.timeless_equip_title()}>
              <input type="checkbox" bind:checked={timeless.equip} />
              {m.timeless_equip()}
            </label>
            <button class="btn" disabled={timeless.running || (added && !timeless.equip)} onclick={() => timeless.add()}>
              {added ? (timeless.equip ? m.timeless_socket_again() : m.timeless_added_tag()) : m.timeless_add()}
            </button>
          {/if}
        </div>
        <div class="scroll changes scroll-hint" {@attach scrollHint}>
          {#if timeless.seedError}
            <p class="hint bad">{timeless.seedError}</p>
          {:else if timeless.shown}
            {#each taken as n (n.id)}
              <div class="chg">
                <div>
                  <span class="nm">{gameLocale.passive(n.replaced ? n.becomes : n.name)}</span>
                  {#if n.replaced}<span class="dim">{m.timeless_replaces({ name: gameLocale.passive(n.name) })}</span>{/if}
                  {#if n.desecrated}<span class="tag">{m.timeless_desecrated()}</span>{/if}
                  {#if n.keystone}<span class="tag">{m.timeless_keystone()}</span>{/if}
                </div>
                {#each n.stats as line, i (i)}<div class="st">{gameLocale.statLine(line)}</div>{/each}
              </div>
            {/each}
            {#each smalls as s (s.stats.join("\n"))}
              <div class="chg" title={s.names.join(", ")}>
                {#each s.stats as line, i (i)}
                  <div class="st">{gameLocale.statLine(line)}{#if i === 0 && s.names.length > 1}<span class="num dim"> ×{s.names.length}</span>{/if}</div>
                {/each}
              </div>
            {/each}
            {#if !taken.length && !smalls.length}<p class="hint">{m.timeless_none_taken()}</p>{/if}
          {/if}
        </div>
      </section>

      <section class="found">
        <div class="cols">
          <span class="ttl">{m.timeless_best_seeds()}</span>
          {#if timeless.outcomes?.length && timeless.measurable}
            <span class="gain">{m.timeless_goal_dps()}</span>
            <span class="gain">{m.timeless_goal_ehp()}</span>
          {/if}
        </div>
        <div class="scroll scroll-hint" {@attach scrollHint}>
          {#each timeless.outcomes ?? [] as o (o.seed)}
            <button class={["res", { on: timeless.selected.includes(o.seed) }]} aria-pressed={timeless.selected.includes(o.seed)} onclick={(e) => timeless.select(o, e.ctrlKey || e.metaKey)}>
              <span class="top">
                <span class="num sd">{o.count > 1 ? m.timeless_same_seeds({ count: o.count }) : o.seed}</span>
                {#if o.gain}{@render gainPair(o.gain)}{:else if !timeless.measurable}<span class="gain num">{formatNumber(o.weight, { maximumFractionDigits: 1 })}</span>{/if}
              </span>
              <span class="hits">
                {#each made(o) as n (n.id)}
                  <span title={n.targets.map((t) => gameLocale.passive(t)).join(", ")}>{effectName(n)}{#if n.targets.length > 1}<span class="num dim"> ×{n.targets.length}</span>{/if}</span>
                {/each}
              </span>
            </button>
          {:else}
            {#if timeless.outcomes}<p class="hint">{m.timeless_no_results()}</p>{/if}
          {/each}
        </div>
        {#if timeless.outcomes?.length}
          <div class="trade">
            {#if leagues}
              <select class="select" bind:value={league} title={m.timeless_league_title()}>
                {#each leagues as l (l.id)}
                  <option value={l.id}>{l.text}</option>
                {/each}
              </select>
            {:else}
              <input class="input" bind:value={league} title={m.timeless_league_title()} aria-label={m.timeless_league_title()} />
            {/if}
            <button class="btn ghost" onclick={copySeeds} disabled={!timeless.tradeSeeds.length}>{m.timeless_copy_seeds()}</button>
            <button class="btn" onclick={trade} disabled={!timeless.tradeSeeds.length} title={m.timeless_trade_title()}>
              {timeless.traded ? m.timeless_trade_next({ count: timeless.tradeSeeds.length }) : m.timeless_trade({ count: timeless.tradeSeeds.length })}
            </button>
          </div>
        {/if}
        <p class="note" aria-live="polite">{timeless.note}</p>
      </section>
    </div>
  </div>
</div>

<style>
  .modal {
    position: absolute;
    inset: 0;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 1fr);
    place-items: center;
    background: var(--backdrop);
    z-index: 6;
  }
  .tl {
    width: 1240px;
    height: min(820px, 92vh);
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .socket {
    width: 260px;
    min-width: 0;
  }
  .sp {
    flex: 1;
  }
  .close {
    padding: 0 6px;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template-columns: minmax(250px, 310px) minmax(320px, 1fr) minmax(260px, 340px);
  }
  section {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .goals,
  .view {
    border-right: 1px solid var(--line-0);
  }
  .goals {
    gap: 8px;
    padding: 10px 0;
  }
  .goals > :not(.scroll) {
    margin-inline: 12px;
  }
  .seg {
    display: inline-flex;
    height: 26px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .seg.wide {
    display: flex;
    flex: none;
  }
  .seg.wide button {
    flex: 1 1 auto;
  }
  .seg button {
    padding: 0 10px;
    border: 0;
    border-left: 1px solid var(--line-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-sm);
    white-space: nowrap;
    cursor: var(--cursor-pointer, pointer);
  }
  .seg button:first-child {
    border-left: 0;
  }
  .seg button:hover:not(:disabled) {
    color: var(--fg-0);
  }
  .seg button[aria-checked="true"] {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .seg button:disabled:not([aria-checked="true"]) {
    opacity: var(--fade-off);
  }
  button:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: -1px;
  }
  .scroll {
    flex: 1;
    min-height: 0;
    overflow: auto;
  }
  .scroll.short {
    max-height: 130px;
  }
  .hint {
    margin: 0;
    padding: 6px 12px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .goals > .hint {
    padding: 0;
  }
  .hint.bad {
    color: var(--bad);
  }
  .eff:hover,
  .res:hover {
    background: var(--bg-hover);
  }
  .eff.on,
  .res.on {
    background: var(--bg-active);
  }
  .pick {
    display: flex;
    align-items: baseline;
    gap: 8px;
    width: 100%;
    padding: 4px 12px;
    border: 0;
    background: none;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .eff.on .nm,
  .chg .nm {
    color: var(--fg-0);
    font-weight: 600;
  }
  .pick .nm {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .gain {
    flex: none;
    width: 54px;
    text-align: right;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .gain.up,
  b.up {
    color: var(--ok);
  }
  .gain.down,
  b.down {
    color: var(--bad);
  }
  .gain.flat {
    color: var(--fg-3);
  }
  .tune {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 0 12px 6px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .step {
    width: 22px;
    justify-content: center;
    padding: 0;
  }
  .wt {
    width: 62px;
    height: 22px;
    text-align: right;
    font-size: var(--fs-xs);
  }
  .line {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .chk {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--fg-1);
    font-size: var(--fs-sm);
  }
  .extra {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .keep summary {
    color: var(--fg-2);
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .go {
    display: flex;
    gap: 8px;
  }
  .go .primary {
    flex: 1;
    justify-content: center;
  }
  .prog {
    position: relative;
    flex: 1;
    height: 26px;
    display: grid;
    place-items: center;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .prog span {
    position: absolute;
    inset: 0 auto 0 0;
    background: var(--bg-active);
  }
  .prog em {
    position: relative;
    font-style: normal;
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .view {
    display: grid;
    grid-template-rows: minmax(200px, 1.7fr) auto minmax(90px, 1fr);
    background: var(--bg-0);
  }
  .seedline {
    flex-wrap: wrap;
    padding: 8px 12px;
    border-block: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .seed {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .seed input {
    width: 96px;
  }
  .seed input[aria-invalid="true"] {
    border-color: var(--bad);
  }
  .stat {
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .stat b {
    color: var(--fg-0);
    font-weight: 600;
  }
  .stat b.up {
    color: var(--ok);
  }
  .stat b.down {
    color: var(--bad);
  }
  .changes {
    background: var(--bg-1);
    padding-block: 6px;
  }
  .chg {
    padding: 4px 12px;
    font-size: var(--fs-sm);
  }
  .st {
    color: var(--fg-1);
    font-size: var(--fs-xs);
    line-height: 1.5;
  }
  .tag {
    margin-left: 6px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .cols {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 12px 12px 6px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .cols.slim {
    padding: 0;
  }
  .ttl {
    flex: 1;
  }
  .res {
    display: block;
    width: 100%;
    padding: 6px 12px;
    border: 0;
    border-top: 1px solid var(--line-0);
    background: none;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .top {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .sd {
    flex: 1;
    color: var(--fg-0);
    font-size: var(--fs-sm);
  }
  .res .gain {
    font-size: var(--fs-sm);
  }
  .hits {
    display: flex;
    flex-wrap: wrap;
    gap: 0 10px;
    margin-top: 2px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
    line-height: 1.5;
  }
  .trade {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 8px 12px 0;
    border-top: 1px solid var(--line-0);
  }
  .trade .select,
  .trade .input {
    flex: 1;
    width: 0;
  }
  .note {
    margin: 0;
    min-height: 1.5em;
    padding: 6px 12px 8px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
</style>
