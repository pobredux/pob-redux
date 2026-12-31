<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import { keepScroll } from "$lib/view-memory";
  import { moduleScope } from "$lib/state/module-scope.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { untrack } from "svelte";
  import { ui } from "$lib/state/ui.svelte";
  import { modKey, shortcutKey } from "$lib/keys";
  import SearchClear from "$lib/components/SearchClear.svelte";
  import { m } from "$lib/paraglide/messages";
  import { configLabel } from "$lib/pob-labels";
  import { configData as data, isChanged } from "$lib/config/data.svelte";
  import SetPicker from "$lib/components/SetPicker.svelte";
  import ConfigOptions from "$lib/config/ConfigOptions.svelte";
  import ConfigCustomMods from "$lib/config/ConfigCustomMods.svelte";
  import ConfigRewards from "$lib/config/ConfigRewards.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";

  data.use();

  let filter = $state("");
  const COLLAPSED_KEY = "pob-redux:config-collapsed";
  let collapsed = $state<Set<string>>(new Set());
  try {
    collapsed = new Set(JSON.parse(localStorage.getItem(COLLAPSED_KEY) ?? "[]"));
  } catch {}

  const REWARDS = "__rewards";
  const rewards = $derived(data.rewards?.rewards ?? []);
  const rewardsShown = $derived.by(() => {
    if (!rewards.length) return false;
    const q = filter.trim().toLowerCase();
    if (!q) return true;
    const lines = rewards.flatMap((r) => [r.name, gameLocale.passive(r.name), ...[...r.stats, ...r.options.flatMap((o) => o.stats)].flatMap((s) => [s, gameLocale.statLine(s)])]);
    return [m.config_rewards(), ...lines].some((l) => l.toLowerCase().includes(q));
  });
  const sections = $derived([...(rewardsShown ? [{ name: REWARDS, key: "rewards", items: [] }] : []), ...data.groups(filter)]);

  const CARD_MIN = 380;
  const GAP = 8;
  // Measured on the scroller: observing .cards would see the height set below and loop the ResizeObserver.
  let scrollW = $state(0);
  const cardsW = $derived(Math.max(0, scrollW - 2 * GAP));
  let heights = $state<Record<string, number>>({});

  // Placed by hand: WebKitGTK does not rebalance CSS columns when the cards arrive after first layout.
  const layout = $derived.by(() => {
    const cols = Math.max(1, Math.floor((cardsW + GAP) / (CARD_MIN + GAP)));
    const width = (cardsW - GAP * (cols - 1)) / cols;
    const hs = sections.map((s) => (heights[s.name] ?? 0) + GAP);
    const fits = (cap: number) => {
      let used = 1;
      let y = 0;
      for (const h of hs) {
        if (y && y + h > cap) {
          used++;
          y = 0;
        }
        y += h;
      }
      return used <= cols;
    };
    let lo = Math.max(0, ...hs);
    let hi = hs.reduce((a, b) => a + b, 0);
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2);
      if (fits(mid)) hi = mid;
      else lo = mid + 1;
    }
    const pos: Record<string, { x: number; y: number }> = {};
    let col = 0;
    let y = 0;
    let bottom = 0;
    sections.forEach((s, i) => {
      if (y && y + hs[i] > lo) {
        col++;
        y = 0;
      }
      pos[s.name] = { x: col * (width + GAP), y };
      y += hs[i];
      bottom = Math.max(bottom, y);
    });
    return { width, pos, height: Math.max(0, bottom - GAP) };
  });

  function saveCollapsed(next: Set<string>) {
    collapsed = next;
    try {
      localStorage.setItem(COLLAPSED_KEY, JSON.stringify([...next]));
    } catch {}
  }
  function toggle(name: string) {
    const s = new Set(collapsed);
    s.has(name) ? s.delete(name) : s.add(name);
    saveCollapsed(s);
  }
  const allNames = $derived(["__custom", ...sections.map((x) => x.name)]);
  const allCollapsed = $derived(allNames.every((n) => collapsed.has(n)));
  function toggleAll() {
    saveCollapsed(allCollapsed ? new Set() : new Set(allNames));
  }

  let filterEl = $state<HTMLInputElement>();
  const scope = moduleScope();

  function onKey(e: KeyboardEvent) {
    if (!scope.owns()) return;
    if (modKey(e) && !e.shiftKey && !e.altKey && shortcutKey(e).toLowerCase() === "f") {
      e.preventDefault();
      filterEl?.focus();
      filterEl?.select();
    }
  }

  $effect(() => {
    const j = ui.jump;
    if (j?.view !== "config" || !data.options.length) return;
    untrack(() => {
      ui.jump = null;
      filter = j.label;
      const o = data.options.find((x) => stripPobText(x.label ?? x.var).replace(/:$/, "") === j.label);
      const name = o?.section ?? m.config_section_general();
      if (collapsed.has(name)) saveCollapsed(new Set([...collapsed].filter((n) => n !== name)));
    });
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="page">
  <div class="toolbar">
    <SetPicker kind="config" sets={data.sets} />
    <span class="vr"></span>
    <span class="hinted">
      <input class="input" placeholder={m.config_filter()} bind:value={filter} bind:this={filterEl} />
      <SearchClear bind:value={filter} />
    </span>
    <button class={["btn sm", { on: data.relevantOnly }]} aria-pressed={data.relevantOnly} title={m.config_relevant_only_title()} disabled={!data.visibility} onclick={() => (data.relevantOnly = !data.relevantOnly)}>{m.config_relevant_only()}</button>
    <button class="btn sm ghost" onclick={toggleAll}>{allCollapsed ? m.config_expand_all() : m.config_collapse_all()}</button>
    <span class="dim small count">
      {#if data.visibility}
        {m.config_apply_count({ shown: Object.values(data.visibility).filter(Boolean).length, total: data.options.length })}
      {/if}
    </span>
  </div>
  <div class="scroll scroll-hint" bind:clientWidth={scrollW} {@attach scrollHint} {@attach keepScroll("config")}>
    <section class="card custom">
      <button class="chead" aria-expanded={!collapsed.has("__custom")} onclick={() => toggle("__custom")}>
        <span class={["caret", { open: !collapsed.has("__custom") }]}>▸</span>
        <span class="cname">{m.config_custom_mods()}</span>
        <span class="ccount num">{data.customBlocks.length}</span>
      </button>
      {#if !collapsed.has("__custom")}<ConfigCustomMods />{/if}
    </section>

    {#if sections.length === 0}
      <p class="dim small empty">{m.config_no_match()}</p>
    {/if}
    <div class="cards" style:height={`${layout.height}px`}>
      {#each sections as sec (sec.name)}
        {const changed = $derived(sec.items.filter((o) => isChanged(o, data.config[o.var])).length)}
        {const p = $derived(layout.pos[sec.name])}
        <section class="card" bind:offsetHeight={heights[sec.name]} style:width={`${layout.width}px`} style:left={`${p.x}px`} style:top={`${p.y}px`}>
          <button class="chead" aria-expanded={!collapsed.has(sec.name)} onclick={() => toggle(sec.name)}>
            <span class={["caret", { open: !collapsed.has(sec.name) }]}>▸</span>
            <span class="cname">{sec.name === REWARDS ? m.config_rewards() : configLabel(sec.name)}</span>
            {#if sec.name === REWARDS}<span class="cset">{m.config_rewards_count({ count: rewards.filter((r) => r.taken).length, total: rewards.length })}</span>{:else if changed}<span class="cset">{m.config_set_count({ count: changed, total: sec.items.length })}</span>{:else}<span class="ccount num">{sec.items.length}</span>{/if}
          </button>
          {#if !collapsed.has(sec.name)}
            {#if sec.name === REWARDS}<ConfigRewards />{:else}<ConfigOptions items={sec.items} />{/if}
          {/if}
        </section>
      {/each}
    </div>
  </div>
</div>

<style>
  .page {
    flex: 1;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }
  .toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
  }
  .toolbar .input {
    width: 220px;
  }
  .hinted {
    position: relative;
    display: flex;
  }
  .vr {
    width: 1px;
    height: 16px;
    background: var(--line-1);
    margin: 0 4px;
  }
  .scroll {
    flex: 1;
    overflow-y: auto;
    padding: var(--gap);
  }
  .count {
    margin-left: auto;
  }
  .empty {
    margin: 4px 2px 14px;
  }
  .cards {
    position: relative;
  }
  .cards > .card {
    position: absolute;
  }
  .card {
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow: clip;
  }
  .card.custom {
    margin-bottom: var(--gap);
  }
  .chead {
    appearance: none;
    width: 100%;
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    border: 0;
    border-bottom: 1px solid var(--line-1);
    background: var(--bg-3);
    color: var(--fg-0);
    text-align: left;
  }
  .chead[aria-expanded="false"] {
    border-bottom: 0;
  }
  .chead:hover {
    background: var(--bg-hover);
  }
  .cname {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-md);
    font-weight: 600;
  }
  .ccount {
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .cset {
    color: var(--fg-1);
    font-size: var(--fs-xs);
  }
  .caret {
    display: inline-block;
    width: 10px;
    color: var(--fg-2);
    transition: transform 100ms;
  }
  .caret.open {
    transform: rotate(90deg);
  }
  .small {
    font-size: var(--fs-xs);
  }
</style>
