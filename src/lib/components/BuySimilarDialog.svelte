<script lang="ts">
  import SearchSelect from "$lib/components/SearchSelect.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { onDestroy, onMount } from "svelte";
  import { tradeWindow } from "$lib/state/trade.svelte";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { engine, gggTradeRequest, type BuySimilarInfo, type BuySimilarTarget, type TradeResult, type TradeSort, type WeightedTradeLinkOptions } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { ggg } from "$lib/state/ggg.svelte";
  import { runTradeSearch, TradeStopped } from "$lib/trade-search";
  import { contactSeller } from "$lib/trade-listing";
  import GggSignIn from "./GggSignIn.svelte";
  import Icon from "./Icon.svelte";
  import TradeListings from "./TradeListings.svelte";
  import TradeNotice from "./TradeNotice.svelte";
  import { game } from "$lib/state/game.svelte";
  import PobText from "./PobText.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { listedLabel, tradeErrorText } from "$lib/engine-text";

  let {
    target,
    weights = null,
    onclose,
  }: {
    target: BuySimilarTarget;
    weights?: { stat: string; weightMult: number; label: string }[] | null;
    onclose: () => void;
  } = $props();

  type Row = { checked: boolean; min: string; max: string };
  const KEY = "pob-redux:buy-similar";
  const TRADE_REALM: Record<string, WeightedTradeLinkOptions["realm"]> = { PC: "pc", PS4: "sony", Xbox: "xbox", PoE2: "poe2" };

  let weighted = $state(false);
  let maxPrice = $state<number | null>(null);
  let currency = $state("");
  let currencies = $state<{ id: string; name: string }[]>([]);
  let info = $state<BuySimilarInfo | null>(null);
  let error = $state<string | null>(null);
  let note = $state<string | null>(null);
  let opening = $state(false);
  let leagues = $state<{ id: string; text: string }[]>([]);
  let realm = $state("");
  let league = $state("");
  let listed = $state(1);
  let baseType = $state(false);
  let ilvlMin = $state("");
  let ilvlMax = $state("");
  let defences = $state<Row[]>([]);
  let mods = $state<Row[]>([]);
  let found = $state<{ url: string; results: TradeResult[]; notice: string | null; signIn: boolean } | null>(null);
  let searching = $state(false);
  let waitLeft = $state(0);
  let sort = $state<TradeSort>("Weight");
  let openListing = $state<number | null>(null);
  let stopped = false;

  const live = $derived(ggg.account?.trade === true && info?.compareSlot != null);
  const byBuild = $derived(weighted && !!weights?.length && "raw" in target);
  const statWeights = $derived(weights?.length ? weights.map(({ stat, weightMult }) => ({ stat, weightMult })) : undefined);

  const prefsKey = () => `${KEY}:${game.current}`;

  function friendly(e: unknown) {
    return String(e).split("\n")[0];
  }

  const num = (s: string) => (s.trim() === "" || Number.isNaN(Number(s)) ? null : Number(s));

  onDestroy(() => (stopped = true));

  onMount(async () => {
    void ggg.sync();
    let saved: { realm?: string; league?: string; listed?: number; weighted?: boolean; maxPrice?: unknown; currency?: string } = {};
    try {
      saved = JSON.parse(localStorage.getItem(prefsKey()) ?? "{}");
      league = saved.league ?? localStorage.getItem("pob-redux:trade-league") ?? "";
    } catch {}
    if (weights?.length && "raw" in target) {
      weighted = saved.weighted ?? true;
      maxPrice = typeof saved.maxPrice === "number" && saved.maxPrice > 0 ? saved.maxPrice : null;
      engine
        .tradeOptions()
        .then((o) => {
          currencies = o.currencies;
          currency = o.currencies.some((c) => c.id === saved.currency) ? saved.currency! : (o.currencies[0]?.id ?? "");
        })
        .catch(() => {});
    }
    engine
      .tradeLeagues()
      .then((r) => {
        leagues = r.leagues;
        if (!r.leagues.some((l) => l.id === league) && r.leagues.length) league = r.leagues[0].id;
      })
      .catch(() => {
        leagues = [{ id: "Standard", text: "Standard" }];
        if (!league) league = "Standard";
      });
    try {
      const i = await engine.buySimilarInfo(target);
      realm = saved.realm && i.realms.includes(saved.realm) ? saved.realm : i.realms[0];
      listed = saved.listed && saved.listed >= 1 && saved.listed <= i.listed.length ? saved.listed : 1;
      defences = i.defences.map((d) => ({ checked: false, min: String(d.value), max: "" }));
      mods = i.mods.map((mod) => ({
        checked: "raw" in target && mod.searchable,
        min: mod.ranged && typeof mod.value === "number" && mod.value !== 0 ? String(mod.value) : "",
        max: "",
      }));
      info = i;
    } catch (e) {
      error = friendly(e);
    }
  });

  async function searchUrl(from: BuySimilarInfo): Promise<string> {
    const url =
      byBuild && "raw" in target
        ? (
            await engine.weightedTradeLink({
              item_text: target.raw,
              slot: target.slot,
              league,
              realm: TRADE_REALM[realm],
              status: from.listedStatus[listed - 1],
              currency,
              max_price: maxPrice != null && maxPrice > 0 ? maxPrice : undefined,
              stat_weights: statWeights,
            })
          ).tradeUrl
        : (
            await engine.buySimilarUrl({
              ...target,
              realm,
              league,
              listed,
              baseType,
              ilvlMin: num(ilvlMin),
              ilvlMax: num(ilvlMax),
              defences: defences.map((r) => ({ checked: r.checked, min: num(r.min), max: num(r.max) })),
              mods: mods.map((r) => ({ checked: r.checked, min: num(r.min), max: num(r.max) })),
            })
          ).url;
    try {
      const prefs = weights?.length ? { realm, league, listed, weighted, maxPrice, currency } : { realm, league, listed };
      localStorage.setItem(prefsKey(), JSON.stringify(prefs));
    } catch {}
    return url;
  }

  async function openSite() {
    if (!info || opening) return;
    opening = true;
    error = null;
    note = null;
    try {
      const url = found?.url ?? (await searchUrl(info));
      await writeText(url).catch(() => {});
      await tradeWindow.open(url);
      note = m.buy_opened();
    } catch (e) {
      error = friendly(e);
    } finally {
      opening = false;
    }
  }

  async function search() {
    if (!info?.compareSlot || searching) return;
    const slotName = info.compareSlot;
    searching = true;
    stopped = false;
    error = null;
    note = null;
    found = null;
    openListing = null;
    sort = byBuild ? "StatValue" : "Weight";
    try {
      const url = await searchUrl(info);
      const state = await runTradeSearch({
        start: () => engine.tradeResultsStart({ slotName, url, similar: true, fullSize: true, league, realm: TRADE_REALM[realm], sort, statWeights }),
        reply: engine.tradeResultsReply,
        send: gggTradeRequest,
        stopped: () => stopped,
        waiting: (seconds) => (waitLeft = seconds),
      });
      const results = state.results ?? [];
      const empty = state.error?.includes("No Matching Results") || (state.done && !state.error && !results.length);
      const notes: string[] = [];
      if (state.refusal) notes.push(m.engine_trade_auth());
      else if (empty) notes.push(m.buy_no_match());
      else if (state.error) notes.push(tradeErrorText(friendly(state.error)));
      else if (!state.done) notes.push(m.trader_stalled());
      if (state.trimmed && !state.refusal) notes.push(m.trader_trimmed(state.trimmed));
      found = { url, results, notice: notes.join("\n") || null, signIn: state.signInHelps };
    } catch (e) {
      if (e instanceof TradeStopped) return;
      await ggg.sync();
      error = friendly(e).replace(/^Error: /, "");
    } finally {
      searching = false;
    }
  }

  async function relist() {
    if (!found) return;
    try {
      if (sort === "Price" || sort === "StatValuePrice") await engine.tradeRates({ league, realm: TRADE_REALM[realm] });
      const again = await engine.tradeResults({ key: "similar", sort, statWeights });
      found = { ...found, results: again.results, notice: again.unpriced ? m.trader_unpriced() : null, signIn: false };
    } catch (e) {
      error = friendly(e);
    }
  }

  async function importResult(result: TradeResult) {
    const equipped = await build.run(() => engine.equipItemRaw(result.raw, info?.compareSlot ?? undefined));
    if (!equipped) return;
    note = m.trader_imported({ name: equipped.itemName });
    await relist();
  }

  async function contact(result: TradeResult) {
    const base = found?.url.slice(0, found.url.lastIndexOf("/"));
    try {
      if (await contactSeller("similar", result, (state) => `${base}/${state}`)) note = m.trader_whisper_copied();
    } catch (e) {
      error = friendly(e);
    }
  }
</script>

<div class="overlay" role="presentation" onclick={onclose}>
  <div
    class={["modal", { wide: found }]}
    role="dialog"
    aria-modal="true"
    aria-label={m.buy_title()}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === "Escape" && onclose()}
  >
    <div class="mhead">
      <span class="label">{m.buy_title()}</span>
      {#if info}<span class="iname" title={info.name}>{info.name}</span>{/if}
      <button class="btn sm ghost" onclick={onclose}>{m.common_close()}</button>
    </div>

    <div class="mbody scroll-hint" {@attach scrollHint}>
      {#if !info && !error}
        <div class="dim small">{m.buy_reading()}</div>
      {:else if found}
        <div class="bar">
          <button class="btn sm ghost" onclick={() => (found = null)}><Icon name="caret-left" size={10} />{m.buy_edit()}</button>
          {#if found.results.length}
            <span class="dim small">{m.trader_found({ count: found.results.length })}</span>
            <label class="fld sortby">
              <span class="label">{m.trader_sort()}</span>
              <select class="select sm" bind:value={sort} onchange={relist}>
                <option value="StatValue">{m.trader_sort_value()}</option>
                <option value="StatValuePrice">{m.trader_sort_value_price()}</option>
                <option value="Price">{m.trader_sort_price()}</option>
                <option value="Weight">{m.trader_sort_site()}</option>
              </select>
            </label>
          {/if}
        </div>
        {#if found.notice}<TradeNotice text={found.notice} signIn={found.signIn} onsignedin={search} />{/if}
        {#if found.results.length}
          <div>
            <TradeListings
              results={found.results}
              slot={info?.compareSlot ?? null}
              open={openListing}
              onopen={(index) => (openListing = index)}
              onimport={importResult}
              oncontact={contact}
            />
          </div>
        {/if}
      {:else if info}
        {#if weights?.length && "raw" in target}
          <div class="seg" role="radiogroup" aria-label={m.buy_title()}>
            <button role="radio" aria-checked={weighted} class={{ on: weighted }} onclick={() => (weighted = true)}>{m.buy_mode_weighted()}</button>
            <button role="radio" aria-checked={!weighted} class={{ on: !weighted }} onclick={() => (weighted = false)}>{m.buy_mode_exact()}</button>
          </div>
        {/if}
        <div class="row">
          {#if info.realms.length > 1}
            <label class="fld">
              <span class="label">{m.buy_realm()}</span>
              <select class="select sm" bind:value={realm}>
                {#each info.realms as r}<option value={r}>{r}</option>{/each}
              </select>
            </label>
          {/if}
          <label class="fld">
            <span class="label">{m.buy_league()}</span>
            <select class="select sm" bind:value={league} disabled={leagues.length === 0}>
              {#if leagues.length === 0}<option value={league}>{m.common_loading()}</option>{/if}
              {#each leagues as l (l.id)}<option value={l.id}>{l.text}</option>{/each}
            </select>
          </label>
          <label class="fld">
            <span class="label">{m.buy_listed()}</span>
            <select class="select sm" bind:value={listed}>
              {#each info.listed as l, i}<option value={i + 1}>{listedLabel(l)}</option>{/each}
            </select>
          </label>
          {#if weighted}
            <label class="fld">
              <span class="label">{m.buy_max_price()}</span>
              <input class="input sm num price" type="number" min="0" placeholder={m.buy_any_price()} bind:value={maxPrice} />
              <SearchSelect small width="160px" value={currency} options={currencies.map((c) => ({ value: c.id, label: c.name }))} label={m.buy_max_price()} disabled={currencies.length === 0} onchange={(v) => (currency = v)} />
            </label>
          {/if}
        </div>

        {#if weighted && weights?.length}
          <div class="small">
            <span class="dim">{m.buy_weighs()}</span>
            {#each weights as w, i (w.stat)}{#if i > 0}<span class="dim">{", "}</span>{/if}{w.label} <span class="num">×{w.weightMult}</span>{/each}
          </div>
          <div class="dim small">{m.buy_weighted_hint()}</div>
        {:else if info.unique}
          <div class="dim small">{m.buy_unique_note({ name: gameLocale.unique(info.name) })}</div>
        {:else}
          <div class="grid">
            <span class="dim small">{m.buy_category()}</span>
            <span class="small">{gameLocale.itemClass(info.category)}</span>
            <span></span>
            <span></span>
            {#if info.baseName}
              <label class="chk small span2"><input type="checkbox" bind:checked={baseType} /> {m.buy_only_base({ base: gameLocale.base(info.baseName) })}</label>
              <span></span>
              <span></span>
            {/if}
            <span class="small">{m.buy_item_level()}</span>
            <span></span>
            <input class="input sm num" placeholder={m.common_min()} bind:value={ilvlMin} />
            <input class="input sm num" placeholder={m.common_max()} bind:value={ilvlMax} />
            {#each info.defences as d, i}
              <label class="chk small span2"><input type="checkbox" bind:checked={defences[i].checked} /> {d.label}</label>
              <input class="input sm num" placeholder={m.common_min()} bind:value={defences[i].min} />
              <input class="input sm num" placeholder={m.common_max()} bind:value={defences[i].max} />
            {/each}
          </div>
        {/if}

        <div class="grid mods" hidden={weighted}>
          {#each info.mods as mod, i}
            <label class={["chk small span2", { off: !mod.searchable }]} title={mod.searchable ? "" : m.buy_mod_unsearchable()}>
              <input type="checkbox" bind:checked={mods[i].checked} disabled={!mod.searchable} />
              <span class="lines">{#each mod.lines as l}<span class="line"><PobText text={gameLocale.statLine(l)} /></span>{/each}</span>
            </label>
            {#if mod.ranged && mod.searchable}
              <input class="input sm num" placeholder={m.common_min()} bind:value={mods[i].min} />
              <input class="input sm num" placeholder={m.common_max()} bind:value={mods[i].max} />
            {:else}
              <span></span>
              <span></span>
            {/if}
          {:else}
            <div class="dim small">{m.buy_no_mods()}</div>
          {/each}
        </div>
      {/if}
    </div>

    <div class="foot">
      {#if error}<span class="err small">{error}</span>{:else if note}<span class="dim small">{note}</span>{/if}
      {#if searching}
        <span class={["small", waitLeft > 0 ? "warn" : "dim"]} role="status">{waitLeft > 0 ? m.trader_waiting({ seconds: waitLeft }) : m.trader_searching()}</span>
        <button class="btn sm ghost push" onclick={() => (stopped = true)}>{m.common_stop()}</button>
      {:else}
        {#if ggg.ready && !ggg.account?.trade}
          <span class="dim small">{ggg.account ? m.trader_note_again() : m.trader_note_sign_in()}</span>
          <GggSignIn />
        {/if}
        <button class={["btn sm push", live ? "ghost" : "primary"]} onclick={openSite} disabled={!info || opening || !league} title={m.trader_open_site_title()}>
          {m.trader_open_site()}<Icon name="arrow-square-out" size={11} />
        </button>
        {#if live && !found}
          <button class="btn sm primary" onclick={search} disabled={!league}>{m.buy_search()}</button>
        {/if}
      {/if}
    </div>
  </div>
</div>

<style>
  .overlay {
    position: fixed;
    inset: 0;
    background: var(--backdrop);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 110;
  }
  .modal {
    width: 660px;
    max-width: 92vw;
    max-height: 84vh;
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-modal);
  }
  .mhead {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .mhead .btn {
    margin-left: auto;
  }
  .iname {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
  .mbody {
    overflow-y: auto;
    padding: 12px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    gap: 12px;
  }
  .fld {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .grid {
    display: grid;
    grid-template-columns: 1fr auto 72px 72px;
    align-items: center;
    gap: 6px 8px;
  }
  .span2 {
    grid-column: span 2;
  }
  .grid[hidden] {
    display: none;
  }
  .price {
    width: 80px;
  }
  .seg {
    display: inline-flex;
    align-self: flex-start;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: hidden;
  }
  .seg button {
    padding: 3px 10px;
    font-size: var(--fs-xs);
    color: var(--fg-2);
    background: transparent;
    border: 0;
    border-right: 1px solid var(--line-1);
  }
  .seg button:last-child {
    border-right: 0;
  }
  .seg button.on {
    color: var(--fg-0);
    background: var(--bg-3);
  }
  .chk {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    color: var(--fg-1);
  }
  .chk input {
    margin-top: 2px;
  }
  .chk.off {
    opacity: var(--fade-off);
  }
  .lines {
    display: flex;
    flex-direction: column;
  }
  .foot {
    display: flex;
    align-items: center;
    justify-content: flex-end;
    gap: 10px;
    padding: 8px 12px 10px;
    border-top: 1px solid var(--line-0);
  }
  .foot .push {
    margin-left: auto;
  }
  .warn {
    color: var(--warn);
  }
  .modal.wide {
    width: 860px;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 10px;
  }
  .sortby {
    margin-left: auto;
  }
  .err {
    color: var(--bad);
  }
</style>
