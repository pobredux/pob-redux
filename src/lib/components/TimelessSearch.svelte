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
  const SHOWN = 3;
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
  const socketNames = $derived.by(() => {
    const sockets = info?.sockets ?? [];
    return new Map(
      sockets.map((s) => [
        s.id,
        s.label.startsWith("Unknown") || sockets.some((o) => o.id !== s.id && o.keystone === s.keystone)
          ? timelessSocketLabel(s.label)
          : m.timeless_near({ name: gameLocale.passive(s.keystone) }),
      ]),
    );
  });
  const socketLabel = $derived(socketNames.get(timeless.socket) ?? "");
  const socketOptions = $derived(
    [...(info?.sockets ?? [])]
      .sort((a, b) => Number(b.allocated) - Number(a.allocated))
      .map((s) => ({ value: String(s.id), label: `${s.allocated ? "● " : ""}${socketNames.get(s.id)}` })),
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
  function effectText(n: { id: string; name: string }) {
    const node = byId.get(n.id);
    return node?.stats.length && !node.total ? node.stats.map(statText).join(", ") : nodeName(n);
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

  const held = $derived.by(() => {
    const jewel = timeless.socketNode?.jewel;
    return jewel ? { seed: jewel.seed, label: info?.jewels.find((j) => j.id === jewel.jewelType)?.label ?? "" } : null;
  });
  const seated = $derived(
    timeless.shown?.seed === timeless.socketNode?.jewel?.seed &&
      timeless.jewelType === timeless.socketNode?.jewel?.jewelType &&
      timeless.conqueror === timeless.socketNode?.jewel?.conqueror,
  );
  const worse = $derived.by(() => {
    const best = timeless.outcomes?.[0]?.gain;
    return !!best && !weighing && !timeless.running && timeless.score(best) <= 0;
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

{#snippet gains(gain: { dps: number; ehp: number }, only?: TimelessGoal)}
  {#if only !== "ehp"}<span class="gain num {tone(gain.dps)}">{percent(gain.dps)}</span>{/if}
  {#if only !== "dps"}<span class="gain num {tone(gain.ehp)}">{percent(gain.ehp)}</span>{/if}
{/snippet}

{#snippet gainHeads(only?: TimelessGoal)}
  {#if only !== "ehp"}<span class="gain">{m.timeless_goal_dps()}</span>{/if}
  {#if only !== "dps"}<span class="gain">{m.timeless_goal_ehp()}</span>{/if}
{/snippet}

{#snippet weightInput(w: TimelessWant, field: "weight" | "weight2" | "minWeight", label: string, title: string)}
  <label class="wt" {title}>
    {label}
    <input
      class="input num"
      type="number"
      step="0.1"
      value={field === "weight" ? (w.weight ?? 1) : (w[field] ?? "")}
      disabled={timeless.running}
      oninput={(e) => setWeight(w.id, field, e.currentTarget.value)}
    />
  </label>
{/snippet}

<div class="modal">
  <div class="panel dialog tl" role="dialog" aria-modal="true" aria-label={m.timeless_title()}>
    <header>
      <h2>{m.timeless_title()}</h2>
      <button class="btn ghost close" onclick={onclose} aria-label={m.common_close()} title={m.common_close()}><Icon name="x" size={14} /></button>
    </header>

    <div class="body">
      <section class="setup">
        <div class="form">
          <label for="tl-jewel">{m.timeless_jewel()}</label>
          <select id="tl-jewel" class="select" value={timeless.jewelType} onchange={(e) => timeless.setJewel(Number(e.currentTarget.value))} disabled={timeless.running}>
            {#each info?.jewels ?? [] as j (j.id)}
              <option value={j.id}>{j.label}</option>
            {/each}
          </select>
          <span>{m.timeless_socket()}</span>
          <SearchSelect value={String(timeless.socket)} options={socketOptions} label={m.timeless_socket_title()} disabled={timeless.running} onchange={(v) => timeless.setSocket(Number(v))}>
            {#snippet aside(v)}
              <SocketPreview socket={Number(v)} radius={info?.radiusSize ?? 1800} ring={info?.ring} label={socketNames.get(Number(v)) ?? ""} />
            {/snippet}
          </SearchSelect>
          {#if (jewel?.conquerors.length ?? 0) > 1}
            <label for="tl-conqueror">{m.timeless_conqueror()}</label>
            <select id="tl-conqueror" class="select" value={timeless.conqueror} onchange={(e) => timeless.setConqueror(Number(e.currentTarget.value))} disabled={timeless.running} title={m.timeless_conqueror_title()}>
              {#each jewel?.conquerors ?? [] as c (c.id)}
                <option value={c.id}>{timelessOption(c.label)}</option>
              {/each}
            </select>
          {/if}
          {#if info?.extra.length}
            <span>{m.timeless_extra()}</span>
            <div class="extra">
              {#each [0, 1] as i (i)}
                {#if i === 0 || timeless.extra[0]}
                  <SearchSelect
                    value={timeless.extra[i] ?? ""}
                    options={extraOptions.filter((o) => !o.value || o.value !== timeless.extra[1 - i])}
                    label={m.timeless_extra_title()}
                    disabled={timeless.running}
                    onchange={(v) => timeless.setExtra(i, v)}
                  />
                {/if}
              {/each}
            </div>
          {/if}
        </div>

        <div class="rank">
          <span class="ttl">{m.timeless_goal_title()}</span>
          <div class="seg" role="radiogroup" aria-label={m.timeless_goal_title()}>
            {#each GOALS as g (g.id)}
              <button role="radio" aria-checked={g.id === timeless.goal} disabled={timeless.running || (g.id !== "weights" && !timeless.measurable)} onclick={() => timeless.setGoal(g.id)}>{g.label()}</button>
            {/each}
          </div>
          {#if !timeless.measurable && timeless.ready}<p class="hint">{m.timeless_goal_locked()}</p>{/if}
        </div>

        <div class="cols">
          <span class="ttl">{weighing ? m.timeless_pick() : m.timeless_require()}</span>
          {#if !weighing && timeless.measured}{@render gainHeads(timeless.goal)}{/if}
        </div>
        <input class="input find" placeholder={m.timeless_search_placeholder()} aria-label={m.timeless_search_placeholder()} bind:value={query} />
        <div class="scroll scroll-hint" {@attach scrollHint}>
          {#each effects as n (n.id)}
            {const want = $derived(wants.get(n.id))}
            {const need = $derived(timeless.need[n.id] ?? 0)}
            {const worth = $derived(timeless.effects.get(n.id))}
            <div class={["eff", { on: weighing ? want : need }]}>
              <label class="pick">
                <input type="checkbox" checked={weighing ? !!want : need > 0} disabled={timeless.running} onchange={() => toggle(n)} />
                <span class="what" title={n.total ? n.stats.map(statText).join("\n") : undefined}>
                  {#if n.total}{nodeName(n)}{:else}{#each n.stats as s, i (i)}<span>{statText(s)}</span>{/each}{/if}
                  {#if !abyss && !n.total && !n.id.includes("_add_")}<span class="dim">{nodeName(n)}</span>{/if}
                </span>
                {#if !weighing && worth}{@render gains(worth, timeless.goal)}{/if}
              </label>
              {#if weighing && want}
                <div class="tune">
                  {@render weightInput(want, "weight", m.timeless_weight(), m.timeless_weight_title())}
                  {#if vaal || n.second}{@render weightInput(want, "weight2", m.timeless_col_second(), m.timeless_weight2_title())}{/if}
                  {@render weightInput(want, "minWeight", m.timeless_min_placeholder(), m.timeless_min_title())}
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
            {#if info}<p class="hint">{m.common_nothing_matches()}</p>{/if}
          {/each}
        </div>
        {#if weighing && timeless.measurable}
          <div class="line">
            <label class="chk" title={m.timeless_taken_only_title()}>
              <input type="checkbox" bind:checked={timeless.allocatedOnly} disabled={timeless.running} />
              {m.timeless_taken_only()}
            </label>
            {#if timeless.allocatedOnly}
              <input class="input num reach" type="number" min="0" max="20" bind:value={timeless.reach} disabled={timeless.running} title={m.timeless_reach_title()} aria-label={m.timeless_reach_title()} />
            {/if}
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

      <section class="found">
        <div class="cols">
          <span class="ttl">{m.timeless_best_seeds()}</span>
          {#if timeless.measurable && (timeless.outcomes?.length || held)}{@render gainHeads()}{/if}
        </div>
        {#if held}
          <button class="res now" onclick={() => timeless.showHeld()} disabled={timeless.running}>
            <span class="top">
              <span class="made"><span class="dim">{m.timeless_now()}</span><span>{held.label} <span class="num">{held.seed}</span></span></span>
              {#if timeless.measurable}{@render gains({ dps: 0, ehp: 0 })}{/if}
            </span>
          </button>
        {/if}
        {#if worse}<p class="hint">{m.timeless_none_better()}</p>{/if}
        <div class="scroll scroll-hint" {@attach scrollHint}>
          {#each timeless.outcomes ?? [] as o (o.seed)}
            {const list = $derived(made(o))}
            <button class={["res", { on: timeless.selected.includes(o.seed) }]} aria-pressed={timeless.selected.includes(o.seed)} onclick={(e) => timeless.select(o, e.ctrlKey || e.metaKey)}>
              <span class="top">
                <span class="made">
                  {#each list.slice(0, SHOWN) as n (n.id)}
                    <span title={n.targets.map((t) => gameLocale.passive(t)).join(", ")}>{effectText(n)}{#if n.targets.length > 1}<span class="num dim">{" ×"}{n.targets.length}</span>{/if}</span>
                  {/each}
                  <span class="dim num">
                    {o.count > 1 ? m.timeless_same_seeds({ count: o.count }) : `${m.timeless_seed_label()} ${o.seed}`}{#if list.length > SHOWN}, {m.timeless_more({ count: list.length - SHOWN })}{/if}
                  </span>
                </span>
                {#if o.gain}{@render gains(o.gain)}{:else if !timeless.measurable}<span class="gain num">{formatNumber(o.weight, { maximumFractionDigits: 1 })}</span>{/if}
              </span>
            </button>
          {:else}
            {#if timeless.outcomes}<p class="hint">{m.timeless_no_results()}</p>
            {:else if jewel && !timeless.running && !timeless.blocked}<p class="hint">{m.timeless_before({ total: formatNumber(Math.floor((jewel.seedMax - jewel.seedMin) / jewel.step) + 1) })}</p>{/if}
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

      <section class="view">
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
        </div>
        <TimelessMap socket={timeless.socket} radius={info?.radiusSize ?? 1800} ring={info?.ring} seed={timeless.shown} label={socketLabel} />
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
                  <div class="st">{gameLocale.statLine(line)}{#if i === 0 && s.names.length > 1}<span class="num dim">{" ×"}{s.names.length}</span>{/if}</div>
                {/each}
              </div>
            {/each}
            {#if !taken.length && !smalls.length}<p class="hint">{m.timeless_none_taken()}</p>{/if}
          {/if}
        </div>
        {#if timeless.shown}
          <div class="act">
            <button class="btn" disabled={timeless.running || timeless.added[timeless.shown.seed] !== undefined} onclick={() => timeless.add(false)}>
              {timeless.added[timeless.shown.seed] !== undefined ? m.timeless_added_tag() : m.timeless_add()}
            </button>
            <button class="btn" disabled={timeless.running || !timeless.measurable || seated} title={timeless.measurable ? undefined : m.timeless_put_locked()} onclick={() => timeless.add(true)}>
              {seated ? m.timeless_seated() : m.timeless_put()}
            </button>
          </div>
        {/if}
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
    container-type: inline-size;
    width: min(1280px, 100% - 16px);
    height: min(860px, 94vh);
    max-height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 8px 8px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  h2 {
    margin: 0;
    color: var(--fg-0);
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .close {
    padding: 0 6px;
  }
  .body {
    flex: 1;
    min-height: 0;
    display: grid;
    grid-template: minmax(0, 1fr) / minmax(0, 10fr) minmax(0, 10fr) minmax(0, 13fr);
  }
  section {
    min-width: 0;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }
  .setup,
  .found {
    border-right: 1px solid var(--line-0);
  }
  .setup {
    gap: 8px;
    padding: 12px 0;
  }
  .setup > :not(.scroll) {
    margin-inline: 14px;
  }
  .form {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
    gap: 6px 12px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .form .select {
    min-width: 0;
    width: 100%;
  }
  .extra {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .rank {
    display: flex;
    flex-direction: column;
    gap: 6px;
    margin-top: 6px;
  }
  .ttl {
    flex: 1;
    min-width: 0;
    color: var(--fg-0);
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .seg {
    display: flex;
    flex: none;
    height: 26px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .seg button {
    flex: 1 1 auto;
    min-width: 0;
    padding: 0 6px;
    border: 0;
    border-left: 1px solid var(--line-1);
    background: transparent;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-sm);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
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
  .seg button:focus-visible,
  .res:focus-visible {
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
    padding: 6px 14px;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .rank .hint {
    padding: 0;
  }
  .hint.bad {
    color: var(--bad);
  }
  .cols {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .setup .cols {
    margin-top: 6px;
  }
  .found .cols {
    padding: 12px 14px 8px;
  }
  .find {
    flex: none;
  }
  .eff:hover,
  .res:hover:not(:disabled) {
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
    padding: 5px 14px;
    color: var(--fg-1);
    font-size: var(--fs-sm);
    line-height: 1.4;
    cursor: var(--cursor-pointer, pointer);
  }
  .pick input {
    flex: none;
    align-self: flex-start;
    margin-top: 2px;
  }
  .what,
  .made {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
  }
  .what .dim,
  .made > .dim {
    font-size: var(--fs-xs);
  }
  .gain {
    flex: none;
    min-width: 54px;
    text-align: right;
    color: var(--fg-2);
    font-size: var(--fs-sm);
  }
  .gain.up,
  .stat b.up {
    color: var(--ok);
  }
  .gain.down,
  .stat b.down {
    color: var(--bad);
  }
  .gain.flat {
    color: var(--fg-3);
  }
  .tune {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
    padding: 0 14px 6px 36px;
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .step {
    width: 22px;
    justify-content: center;
    padding: 0;
  }
  .wt {
    display: flex;
    align-items: center;
    gap: 5px;
    color: var(--fg-2);
  }
  .wt input,
  .reach {
    width: 52px;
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
  .res {
    display: block;
    flex: none;
    width: 100%;
    padding: 7px 14px;
    border: 0;
    border-top: 1px solid var(--line-0);
    background: none;
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-sm);
    line-height: 1.4;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .res.on {
    color: var(--fg-0);
  }
  .res.now {
    border-bottom: 1px solid var(--line-1);
    background: var(--bg-2);
  }
  .top {
    display: flex;
    align-items: baseline;
    gap: 8px;
  }
  .trade {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
    padding: 8px 14px 0;
    border-top: 1px solid var(--line-0);
  }
  .trade .select,
  .trade .input {
    flex: 1 1 110px;
    min-width: 0;
    width: 110px;
  }
  .trade .btn {
    flex: 1 0 auto;
    justify-content: center;
  }
  .note {
    margin: 0;
    min-height: 1.5em;
    padding: 6px 14px 8px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .seedline {
    flex-wrap: wrap;
    gap: 6px 14px;
    padding: 9px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  .seed {
    display: flex;
    align-items: center;
    gap: 6px;
    color: var(--fg-0);
    font-size: var(--fs-sm);
    font-weight: 600;
  }
  .seed input {
    width: 96px;
    font-weight: 400;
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
  .view > :global(.map) {
    flex: 1.5;
    background: var(--bg-0);
    border-bottom: 1px solid var(--line-0);
  }
  .changes {
    padding-block: 6px;
  }
  .chg {
    padding: 4px 14px;
    font-size: var(--fs-sm);
  }
  .chg .nm {
    color: var(--fg-0);
    font-weight: 600;
  }
  .st {
    color: var(--fg-1);
    line-height: 1.5;
  }
  .tag {
    margin-left: 6px;
    color: var(--fg-2);
    font-size: var(--fs-xs);
  }
  .act {
    display: flex;
    gap: 8px;
    padding: 8px 14px;
    border-top: 1px solid var(--line-0);
  }
  .act .btn {
    flex: 1;
    justify-content: center;
  }
  @container (max-width: 940px) {
    .seg {
      display: grid;
      grid-template-columns: 1fr 1fr;
      height: auto;
    }
    .seg button {
      height: 24px;
    }
    .seg button:nth-child(odd) {
      border-left: 0;
    }
    .seg button:nth-child(n + 3) {
      border-top: 1px solid var(--line-1);
    }
    .top {
      flex-wrap: wrap;
      justify-content: flex-end;
      gap: 0 8px;
    }
    .made {
      flex-basis: 100%;
    }
  }
</style>
