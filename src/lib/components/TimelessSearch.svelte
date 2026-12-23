<script lang="ts">
  import { untrack } from "svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { tradeWindow } from "$lib/state/trade.svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { engine, type TimelessInfo, type TimelessNode } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { timeless } from "$lib/state/timeless.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { timelessName, timelessOption, timelessSocketLabel, timelessStat } from "$lib/engine-text";
  import { formatNumber } from "$lib/i18n/format";
  import SearchSelect from "./SearchSelect.svelte";
  import SocketPreview from "./SocketPreview.svelte";

  let { onclose }: { onclose: () => void } = $props();

  const LEAGUE_KEY = "pob-redux:trade-league";

  function savedLeague() {
    try {
      return localStorage.getItem(LEAGUE_KEY) ?? "";
    } catch {
      return "";
    }
  }

  let info = $state<TimelessInfo | null>(null);
  let league = $state(savedLeague());
  let leagues = $state<{ id: string; text: string }[] | null>(null);

  const jewel = $derived(info?.jewels.find((j) => j.id === timeless.jewelType) ?? null);
  const socketNode = $derived(info?.sockets.find((s) => s.id === timeless.socket) ?? null);
  const socketOptions = $derived((info?.sockets ?? []).map((s) => ({ value: String(s.id), label: `${s.allocated ? "● " : ""}${timelessSocketLabel(s.label)}` })));
  const nodeNames = $derived(new Map((info?.nodes ?? []).map((n) => [n.id, n.name])));

  $effect(() => {
    void build.info?.generation;
    untrack(() => timeless.open());
  });

  $effect(() => {
    if (!timeless.ready) return;
    const t = timeless.jewelType;
    const s = timeless.socket;
    engine
      .timelessInfo(t, s || undefined)
      .then((r) => {
        info = r;
        if (r.sockets.length && !r.sockets.some((x) => x.id === s)) timeless.adoptSocket((r.sockets.find((x) => x.allocated) ?? r.sockets[0]).id);
      })
      .catch((e) => (build.error = String(e)));
  });

  $effect(() => {
    timeless.scheduleSave();
  });

  $effect(() => {
    engine
      .tradeLeagues()
      .then((r) => {
        leagues = r.leagues;
        if (!r.leagues.some((l) => l.id === league) && r.leagues.length) league = r.leagues[0].id;
      })
      .catch(() => {
        leagues = null;
        if (!league) league = "Standard";
      });
  });

  const wantedIds = $derived(new Set(timeless.wanted.map((w) => w.id)));
  const options = $derived.by(() => {
    const q = timeless.search.trim().toLowerCase();
    const loc = gameLocale.active;
    return (info?.nodes ?? []).filter(
      (n) =>
        !wantedIds.has(n.id) &&
        (!q ||
          n.name.toLowerCase().includes(q) ||
          n.stats.some((s) => s.toLowerCase().includes(q)) ||
          (loc && (loc.passive(n.name).toLowerCase().includes(q) || n.stats.some((s) => loc.statLine(s).toLowerCase().includes(q))))),
    );
  });
  const radiusNotables = $derived((info?.radius ?? []).filter((n) => n.notable || n.keystone));

  function add(n: TimelessNode) {
    timeless.wanted = [...timeless.wanted, { id: n.id, weight: 1 }];
  }
  function drop(id: string) {
    timeless.wanted = timeless.wanted.filter((w) => w.id !== id);
  }
  function setWeight(id: string, field: "weight" | "weight2" | "minWeight", value: string) {
    const n = value.trim() === "" ? undefined : Number(value);
    timeless.wanted = timeless.wanted.map((w) => (w.id === id ? { ...w, [field]: Number.isFinite(n as number) ? n : undefined } : w));
  }

  const order = $derived((timeless.result?.results ?? []).map((r) => r.seed));
  let anchor: number | null = null;
  let resultsEl = $state<HTMLDivElement>();

  function pick(seed: number, e: MouseEvent) {
    const selected = timeless.selected;
    const keep = e.ctrlKey || e.metaKey;
    const from = anchor === null ? -1 : order.indexOf(anchor);
    if (e.shiftKey && from >= 0) {
      const to = order.indexOf(seed);
      const run = order.slice(Math.min(from, to), Math.max(from, to) + 1);
      timeless.selected = keep ? Array.from(new Set([...selected, ...run])) : run;
      return;
    }
    anchor = seed;
    if (keep) timeless.selected = selected.includes(seed) ? selected.filter((s) => s !== seed) : [...selected, seed];
    else timeless.selected = [seed];
  }

  function clearPicks() {
    timeless.selected = [];
    anchor = null;
  }

  const picked = $derived(timeless.selected.length ? timeless.selected : order.slice(0, 10));

  const nextBatch = $derived.by(() => {
    const last = timeless.traded;
    const selected = timeless.selected;
    if (!last.length || last.length !== selected.length || !last.every((s) => selected.includes(s))) return null;
    const end = Math.max(...last.map((s) => order.indexOf(s)));
    const seeds = order.slice(end + 1, end + 1 + last.length);
    return seeds.length ? seeds : null;
  });

  const tradeSeeds = $derived(nextBatch ?? picked);

  async function trade() {
    const seeds = tradeSeeds;
    if (!seeds.length) return;
    try {
      localStorage.setItem(LEAGUE_KEY, league);
    } catch {}
    try {
      const r = await engine.timelessTradeUrl({ jewelType: timeless.jewelType, seeds, conqueror: timeless.conqueror, league });
      await tradeWindow.open(r.url);
      timeless.selected = seeds;
      timeless.traded = seeds;
      anchor = seeds[0];
      timeless.note = m.timeless_trade_opened({ count: r.seeds });
      resultsEl?.querySelector(`[data-seed="${seeds[0]}"]`)?.scrollIntoView({ block: "nearest" });
    } catch (e) {
      build.error = String(e);
    }
  }

  async function copySeeds() {
    if (!picked.length) return;
    try {
      await writeText(picked.join("\n"));
      timeless.note = m.timeless_seeds_copied({ count: picked.length });
    } catch (e) {
      build.error = String(e);
    }
  }
</script>

<div class="modal">
  <div class="panel dialog tldlg">
    <div class="head">
      <span class="label">{m.timeless_title()}</span>
      {#if socketNode}
        <span class="dim small">{m.timeless_in_range({ count: info?.radius.length ?? 0, socket: timelessSocketLabel(socketNode.label) })}</span>
      {/if}
    </div>

    <div class="filters">
      <select class="select sm" value={timeless.jewelType} onchange={(e) => timeless.setJewel(Number(e.currentTarget.value))} disabled={timeless.running} title={m.timeless_jewel_title()}>
        {#each info?.jewels ?? [] as j}
          <option value={j.id}>{j.label}</option>
        {/each}
      </select>
      <select class="select sm" bind:value={timeless.conqueror} disabled={timeless.running} title={m.timeless_conqueror_title()}>
        {#each jewel?.conquerors ?? [] as c}
          <option value={c.id}>{timelessOption(c.label)}</option>
        {/each}
      </select>
      <div class="grow">
        <SearchSelect value={String(timeless.socket)} options={socketOptions} label={m.timeless_socket_title()} disabled={timeless.running} onchange={(v) => (timeless.socket = Number(v))}>
          {#snippet aside(v)}
            <SocketPreview socket={Number(v)} radius={info?.radiusSize ?? 1800} label={info?.sockets.find((s) => String(s.id) === v)?.label ?? ""} />
          {/snippet}
        </SearchSelect>
      </div>
      <label class="chk small" title={m.timeless_taken_only_title()}>
        <input type="checkbox" bind:checked={timeless.allocatedOnly} disabled={timeless.running} />
        {m.timeless_taken_only()}
      </label>
      {#if timeless.allocatedOnly}
        <input class="input num sm" type="number" min="0" max="20" bind:value={timeless.reach} disabled={timeless.running} title={m.timeless_reach_title()} />
      {/if}
    </div>

    <div class="cols">
      <section class="side">
        <div class="shead">
          {m.timeless_wanted_source()}
          <span class="dim num">{options.length}</span>
        </div>
        <input class="input sm srch" placeholder={m.timeless_search_placeholder()} bind:value={timeless.search} />
        <div class="scroll scroll-hint" {@attach scrollHint}>
          {#each options as n (n.id)}
            <button class="row" onclick={() => add(n)} title={n.stats.map((s) => (timelessStat(s) !== s ? timelessStat(s) : gameLocale.statLine(s))).join("\n")}>
              <span class="nm">{timelessName(n.name) !== n.name ? timelessName(n.name) : gameLocale.passive(n.name)}</span>
              {#if n.total}<span class="tag">{m.timeless_pooled()}</span>{/if}
            </button>
          {:else}
            <div class="dim small pad">{m.common_nothing_matches()}</div>
          {/each}
        </div>
      </section>

      <section class="side">
        <div class="shead">
          {m.timeless_wanted()}
          <span class="dim num">{timeless.wanted.length}</span>
          {#if timeless.wanted.length}
            <span class={["dim small cols3", { three: timeless.jewelType === 1 }]}>
              <span>{m.timeless_col_weight()}</span>{#if timeless.jewelType === 1}<span>{m.timeless_col_second()}</span>{/if}<span>{m.timeless_col_minimum()}</span>
            </span>
          {/if}
        </div>
        <div class="scroll scroll-hint" {@attach scrollHint}>
          {#each timeless.wanted as w (w.id)}
            <div class="want">
              <span class="nm" title={w.id}>{gameLocale.passive(nodeNames.get(w.id) ?? w.id)}</span>
              <input
                class="input num xs"
                type="number"
                step="0.1"
                value={w.weight ?? 1}
                oninput={(e) => setWeight(w.id, "weight", (e.target as HTMLInputElement).value)}
                title={m.timeless_weight_title()}
              />
              {#if timeless.jewelType === 1}
                <input
                  class="input num xs"
                  type="number"
                  step="0.1"
                  value={w.weight2 ?? ""}
                  placeholder={m.timeless_col_second()}
                  oninput={(e) => setWeight(w.id, "weight2", (e.target as HTMLInputElement).value)}
                  title={m.timeless_weight2_title()}
                />
              {/if}
              <input
                class="input num xs"
                type="number"
                step="0.1"
                value={w.minWeight ?? ""}
                placeholder={m.timeless_min_placeholder()}
                oninput={(e) => setWeight(w.id, "minWeight", (e.target as HTMLInputElement).value)}
                title={m.timeless_min_title()}
              />
              <button class="x" onclick={() => drop(w.id)} title={m.common_remove()}>✕</button>
            </div>
          {:else}
            <div class="dim small pad">{m.timeless_wanted_empty()}</div>
          {/each}
        </div>
        {#if timeless.jewelType === 4 && radiusNotables.length}
          <div class="shead">{m.timeless_keep()}</div>
          <div class="scroll short scroll-hint" {@attach scrollHint}>
            {#each radiusNotables as n (n.id)}
              <label class="chk small keeprow">
                <input
                  type="checkbox"
                  checked={timeless.keep.includes(n.name)}
                  onchange={(e) =>
                    (timeless.keep = (e.target as HTMLInputElement).checked
                      ? [...timeless.keep, n.name]
                      : timeless.keep.filter((k) => k !== n.name))}
                />
                {gameLocale.passive(n.name)}
                {#if n.keystone}<span class="tag">{m.timeless_keystone()}</span>{/if}
              </label>
            {/each}
          </div>
        {/if}
      </section>
    </div>

    <div class="runbar">
      <button class="btn primary" onclick={() => timeless.run()} disabled={timeless.running || !timeless.wanted.length || !timeless.socket}>
        {timeless.running ? m.timeless_searching() : m.timeless_search()}
      </button>
      {#if timeless.running}
        <button class="btn ghost sm" onclick={() => timeless.stop()}>{m.common_stop()}</button>
        <div class="prog"><span style:width={`${Math.round(timeless.progress * 100)}%`}></span></div>
        <span class="dim num small">{formatNumber(timeless.checked)} / {formatNumber(timeless.total)}</span>
      {:else if timeless.note}
        <span class="dim small">{timeless.note}</span>
      {:else if jewel}
        <span class="dim num small">{m.timeless_seed_range({ min: formatNumber(jewel.seedMin), max: formatNumber(jewel.seedMax) })}</span>
      {/if}
    </div>

    {#if timeless.result}
      <div class="side results">
        <div class="shead">
          {m.timeless_best_seeds()}
          <span class="dim num">{timeless.result.results.length}</span>
          {#if timeless.selected.length}
            <button class="clear" onclick={clearPicks}>{m.timeless_clear_picks()}</button>
          {/if}
          <span class="dim small">{m.timeless_pick_hint()}</span>
          <label class="chk small equip" title={m.timeless_equip_title()}>
            <input type="checkbox" bind:checked={timeless.equip} />
            {m.timeless_equip()}
          </label>
        </div>
        <div class="scroll scroll-hint" {@attach scrollHint} bind:this={resultsEl}>
          {#each timeless.result.results as r (r.seed)}
            {const added = $derived(timeless.added[r.seed] !== undefined)}
            <div class={["res", { on: timeless.selected.includes(r.seed), added }]} data-seed={r.seed}>
              <button class="pick" onclick={(e) => pick(r.seed, e)} ondblclick={() => timeless.add(r.seed)}>
                <span class="seed num">{formatNumber(r.seed)}</span>
                <span class="score num">{r.weight.toFixed(1)}</span>
                <span class="hits">
                  {#each r.nodes as n}
                    <span class="hit" title={n.targets.map((t) => gameLocale.passive(t)).join(", ")}>{gameLocale.passive(n.name)} <span class="dim num">×{n.targets.length}</span></span>
                  {/each}
                </span>
              </button>
              <button
                class="btn sm ghost add"
                onclick={() => timeless.add(r.seed)}
                disabled={added && !timeless.equip}
                title={added ? m.timeless_equip_title() : m.timeless_add_title()}
              >
                {added ? (timeless.equip ? m.timeless_socket_again() : m.timeless_added_tag()) : m.timeless_add()}
              </button>
            </div>
          {:else}
            <div class="dim small pad">{m.timeless_no_results()}</div>
          {/each}
        </div>
      </div>
    {/if}

    <div class="acts">
      {#if timeless.result && timeless.result.results.length}
        {#if leagues}
          <select class="select sm lg" bind:value={league} title={m.timeless_league_title()}>
            {#each leagues as l (l.id)}
              <option value={l.id}>{l.text}</option>
            {/each}
          </select>
        {:else}
          <input class="input sm lg" bind:value={league} title={m.timeless_league_title()} />
        {/if}
        <button class="btn sm ghost" onclick={copySeeds}>{m.timeless_copy_seeds()}</button>
        <button class="btn sm" onclick={trade} title={m.timeless_trade_title()}>
          {nextBatch ? m.timeless_trade_next({ count: tradeSeeds.length }) : m.timeless_trade({ count: tradeSeeds.length })}
        </button>
        <span class="sp"></span>
      {/if}
      <button class="btn ghost" onclick={onclose}>{m.common_close()}</button>
    </div>
  </div>
</div>

<style>
  .modal {
    position: absolute;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--backdrop);
    z-index: 6;
  }
  .tldlg {
    width: 900px;
    max-height: 88vh;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  .head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 10px;
  }
  .filters {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .filters .grow {
    flex: 1;
    min-width: 0;
  }
  .cols {
    display: grid;
    grid-template-columns: 1fr 1.25fr;
    gap: 10px;
    min-height: 0;
  }
  .side {
    display: flex;
    flex-direction: column;
    min-height: 0;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
  }
  .shead {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 6px 10px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    border-bottom: 1px solid var(--line-0);
    font-weight: 600;
  }
  .shead .small {
    margin-left: auto;
    text-transform: none;
    letter-spacing: 0;
  }
  .cols3 {
    display: grid;
    grid-template-columns: repeat(2, 60px);
    padding-right: 16px;
    text-align: right;
  }
  .cols3.three {
    grid-template-columns: repeat(3, 60px);
  }
  .srch {
    margin: 6px 6px 0;
  }
  .scroll {
    overflow: auto;
    height: 30vh;
  }
  .scroll.short {
    height: 12vh;
  }
  .row {
    display: flex;
    align-items: baseline;
    gap: 8px;
    width: 100%;
    padding: 4px 10px;
    background: none;
    border: 0;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .row:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .nm {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    color: var(--c-spirit);
    font-size: var(--fs-xs);
  }
  .want {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 3px 10px;
  }
  .want:hover {
    background: var(--bg-hover);
  }
  .want .x {
    background: none;
    border: 0;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
    font: inherit;
  }
  .want .x:hover {
    color: var(--bad);
  }
  .keeprow {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px 10px;
  }
  .num.xs {
    width: 54px;
    text-align: right;
  }
  .num.sm {
    width: 64px;
    text-align: right;
  }
  .pad {
    padding: 8px 10px;
  }
  .runbar {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .prog {
    flex: 1;
    height: 4px;
    background: var(--bg-2);
    border-radius: 2px;
    overflow: hidden;
  }
  .prog span {
    display: block;
    height: 100%;
    background: var(--accent);
    transition: width 80ms linear;
  }
  .results .scroll {
    height: 26vh;
  }
  .shead .clear {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    color: var(--fg-2);
    font: inherit;
    font-size: var(--fs-xs);
    font-weight: 400;
    cursor: var(--cursor-pointer, pointer);
  }
  .shead .clear:hover {
    color: var(--fg-0);
    text-decoration: underline;
  }
  .shead .equip {
    display: flex;
    align-items: center;
    gap: 6px;
    margin-left: 12px;
    font-weight: 400;
  }
  .res {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-right: 6px;
    color: var(--fg-1);
  }
  .res:hover {
    background: var(--bg-hover);
  }
  .res.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .res.added .seed {
    color: var(--fg-3);
  }
  .pick {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: baseline;
    gap: 10px;
    padding: 3px 0 3px 10px;
    background: none;
    border: 0;
    color: inherit;
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .res .add {
    opacity: 0;
  }
  .res:hover .add,
  .res:focus-within .add,
  .res.added .add {
    opacity: 1;
  }
  .res .seed {
    width: 72px;
    text-align: right;
  }
  .res .score {
    width: 56px;
    text-align: right;
    color: var(--fg-2);
  }
  .hits {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-wrap: wrap;
    gap: 4px 10px;
    font-size: var(--fs-xs);
  }
  .acts {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 8px;
  }
  .acts .lg {
    width: 150px;
  }
  .acts .sp {
    flex: 1;
  }
</style>
