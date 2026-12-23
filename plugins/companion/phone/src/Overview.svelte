<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import { num, phone } from "./data.svelte";
  import Enemy from "./Enemy.svelte";
  import MainSkill from "./MainSkill.svelte";
  import Pob from "./Pob.svelte";
  import Sheet from "./Sheet.svelte";

  let sheet = $state<"stats" | "defences" | "health" | null>(null);
  let open = $state(false);
  $effect(() => phone.need("core"));
  const show = (s: typeof sheet) => {
    sheet = s;
    open = true;
  };

  const n = (k: string) => phone.n(k);
  const s = $derived(phone.summary);

  const HEADLINE: [string, string][] = [
    ["FullDPS", "DPS"],
    ["CombinedDPS", "DPS"],
    ["TotalDPS", "DPS"],
    ["Minion.CombinedDPS", "Minion DPS"],
    ["Minion.TotalDPS", "Minion DPS"],
    ["TotalDotDPS", "Damage over time per second"],
    ["AverageDamage", "Average damage"],
    ["AverageHit", "Average hit"],
  ];
  const headline = $derived(HEADLINE.map(([key, label]) => ({ key, label, value: n(key) })).find((h) => h.value > 0) ?? { key: null, label: "DPS", value: 0 });
  const playerHit = $derived(headline.key !== null && !headline.key.startsWith("Minion.") && headline.key !== "TotalDotDPS");

  const pools = $derived(
    [
      { label: "Life", color: "var(--c-life)", value: num(n("Life")), show: n("Life") > 1 },
      { label: "Energy shield", color: "var(--c-es)", value: num(n("EnergyShield")), show: n("EnergyShield") > 0 },
      { label: "Mana", color: "var(--c-mana)", value: num(n("Mana")), show: true },
      { label: "Spirit", color: "var(--c-spirit)", value: num(s?.spirit ?? 0), show: phone.game === "poe2" && (s?.spirit ?? 0) > 0 },
      { label: "Effective health", color: null, value: num(n("TotalEHP")), show: n("TotalEHP") > 0 },
    ].filter((p) => p.show),
  );
  const resist = (key: string, label: string, color: string, elemental = true) => {
    const over = n(`${key}ResistOverCap`);
    return { label, color, value: n(`${key}Resist`), over, short: elemental && over <= 0 && n(`${key}Resist`) < 75 };
  };
  const resists = $derived([
    resist("Fire", "Fire", "var(--c-fire)"),
    resist("Cold", "Cold", "var(--c-cold)"),
    resist("Lightning", "Lightning", "var(--c-lightning)"),
    resist("Chaos", "Chaos", "var(--c-chaos)", false),
  ]);
  const hits = $derived([
    { label: "Physical", color: "var(--c-physical)", value: n("PhysicalMaximumHitTaken") },
    { label: "Fire", color: "var(--c-fire)", value: n("FireMaximumHitTaken") },
    { label: "Cold", color: "var(--c-cold)", value: n("ColdMaximumHitTaken") },
    { label: "Lightning", color: "var(--c-lightning)", value: n("LightningMaximumHitTaken") },
    { label: "Chaos", color: "var(--c-chaos)", value: n("ChaosMaximumHitTaken") },
  ]);
  const weakest = $derived(hits.reduce((a, b) => (b.value > 0 && (a.value <= 0 || b.value < a.value) ? b : a), hits[0]));
  const findings = $derived((phone.sanity?.findings ?? []).filter((f) => !f.ignored));
  const health = $derived.by(() => {
    const c = phone.sanity;
    if (!c) return { text: "", tone: "" };
    const parts = [c.high && `${c.high} high`, c.medium && `${c.medium} medium`, c.low && `${c.low} low`].filter(Boolean);
    return parts.length ? { text: parts.join(", "), tone: c.high ? "bad" : c.medium ? "warn" : "" } : { text: "No issues", tone: "ok" };
  });
  const defences = $derived(
    [
      { label: "Armour", value: num(n("Armour")), show: n("Armour") > 0 },
      { label: "Evasion", value: num(n("Evasion")), show: n("Evasion") > 0 },
      { label: "Block", value: `${num(n("EffectiveBlockChance"))}%`, show: true },
      { label: "Spell block", value: `${num(n("EffectiveSpellBlockChance"))}%`, show: true },
      { label: "Spell suppression", value: `${num(n("EffectiveSpellSuppressionChance"))}%`, show: n("EffectiveSpellSuppressionChance") > 0 },
      { label: "Life regeneration", value: `${num(n("LifeRegenRecovery"), 1)} per second`, show: true },
      { label: "Mana regeneration", value: `${num(n("ManaRegenRecovery"), 1)} per second`, show: true },
      { label: "Movement speed", value: `${n("EffectiveMovementSpeedMod") >= 1 ? "+" : ""}${num((n("EffectiveMovementSpeedMod") - 1) * 100, 1)}%`, show: true },
    ].filter((d) => d.show),
  );
  const TONE: Record<string, string> = { high: "var(--bad)", medium: "var(--warn)", low: "var(--fg-3)" };
</script>

{#if !s}
  <p class="wait">Loading the build…</p>
{:else}
  <section class="picks" aria-label="What the build is calculated for">
    <MainSkill />
    <Enemy />
  </section>
  {#if phone.error && !open}<p class="bad" role="alert">{phone.error}</p>{/if}

  <section class={["hero", { stale: phone.stale }]} aria-label="Damage" aria-busy={phone.stale}>
    <p class="big num">{num(headline.value)}</p>
    <p class="cap">{headline.label}</p>
    {#if playerHit}
      <dl class="minor">
        <div><dt>Speed</dt><dd class="num">{num(n("Speed"), 2)}/s</dd></div>
        <div><dt>Critical chance</dt><dd class="num">{num(n("CritChance"), 1)}%</dd></div>
        <div><dt>Hit chance</dt><dd class="num">{num(n("HitChance"))}%</dd></div>
      </dl>
    {/if}
  </section>

  <section class="grid pools" aria-label="Pools">
    {#each pools as p (p.label)}
      <div class="cell">
        <span class="label" style:color={p.color}>{p.label}</span>
        <span class="value num">{p.value}</span>
      </div>
    {/each}
  </section>

  <section class="grid resists" aria-label="Resistances">
    {#each resists as r (r.label)}
      <div class="cell">
        <span class="label" style:color={r.color}>{r.label}</span>
        <span class={["value num", { short: r.short }]}>{num(r.value)}%</span>
        {#if r.over > 0}<span class="over num">+{num(r.over)}% over</span>{/if}
      </div>
    {/each}
  </section>

  <nav class="rows" aria-label="More">
    <button type="button" onclick={() => show("stats")}>
      <span>All stats</span>
      <Icon name="caret-right" size={16} />
    </button>
    <button type="button" onclick={() => show("defences")}>
      <span>Defences</span>
      <span class="aside num">Lowest hit {num(weakest.value)}</span>
      <Icon name="caret-right" size={16} />
    </button>
    <button type="button" onclick={() => show("health")}>
      <span>Build health</span>
      <span class="aside {health.tone}">{health.text}</span>
      <Icon name="caret-right" size={16} />
    </button>
  </nav>
{/if}

<Sheet bind:open title={sheet === "stats" ? "All stats" : sheet === "defences" ? "Defences" : "Build health"}>
  {#if sheet === "stats"}
    {#if !phone.sidebar}
      <p class="wait">Loading…</p>
    {:else}
      <div class="sidebar">
        {#each phone.sidebar as r, i (i)}
          {#if !r.lhs && !r.rhs}
            <div class="gap"></div>
          {:else if !r.rhs}
            <p class="head"><Pob text={r.lhs} /></p>
          {:else}
            <div class="kv">
              <span><Pob text={r.lhs} /></span>
              <span class="num"><Pob text={r.rhs} /></span>
            </div>
          {/if}
        {/each}
      </div>
    {/if}
  {:else if sheet === "defences"}
    <h3>Largest hit taken</h3>
    {#each hits as h (h.label)}
      <div class="kv">
        <span style:color={h.color}>{h.label}</span>
        <span class={["num", { low: h === weakest }]}>{num(h.value)}</span>
      </div>
    {/each}
    <h3>Mitigation and recovery</h3>
    {#each defences as d (d.label)}
      <div class="kv"><span>{d.label}</span><span class="num">{d.value}</span></div>
    {/each}
  {:else}
    {#if !findings.length}
      <p class="wait">PoB Redux found nothing to fix in this build.</p>
    {/if}
    <ul class="findings">
      {#each findings as f (f.id)}
        <li>
          <span class="sev" style:background={TONE[f.severity]} aria-label="{f.severity} severity"></span>
          <div>
            <p>{f.message}</p>
            {#if f.fix}<p class="fix">{f.fix}</p>{/if}
          </div>
        </li>
      {/each}
    </ul>
    {#if phone.sanity?.ignored}<p class="wait">{phone.sanity.ignored} ignored in PoB Redux</p>{/if}
  {/if}
</Sheet>

<style>
  .wait {
    color: var(--fg-3);
    margin: 16px 0;
  }
  .picks {
    margin-top: 14px;
    border: 1px solid var(--line-1);
    border-radius: 10px;
    background: var(--bg-1);
    overflow: hidden;
  }
  .picks > :global(.pick ~ .pick) {
    border-top: 1px solid var(--line-0);
  }
  .bad {
    margin: 8px 0 0;
    color: var(--bad);
    font-size: 14px;
  }
  .hero {
    padding: 22px 2px 18px;
    transition: opacity 120ms;
  }
  .hero.stale {
    opacity: 0.45;
  }
  .big {
    margin: 0;
    font-size: clamp(38px, 12vw, 52px);
    line-height: 1;
    font-weight: 650;
    color: var(--fg-0);
    letter-spacing: -0.01em;
  }
  .cap {
    margin: 6px 0 0;
    color: var(--fg-2);
    font-size: 14px;
  }
  .minor {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin: 16px 0 0;
    border-top: 1px solid var(--line-0);
  }
  .minor div {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 0 0;
  }
  .minor div + div {
    padding-left: 12px;
    border-left: 1px solid var(--line-0);
  }
  .minor dt {
    font-size: 12px;
    color: var(--fg-3);
  }
  .minor dd {
    margin: 0;
    font-size: 15px;
    color: var(--fg-0);
  }
  .grid {
    display: grid;
    gap: 1px;
    border: 1px solid var(--line-1);
    border-radius: 10px;
    background: var(--line-1);
    overflow: hidden;
  }
  .pools {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .pools .cell:last-child:nth-child(odd) {
    grid-column: span 2;
  }
  .resists {
    grid-template-columns: repeat(4, minmax(0, 1fr));
    margin-top: 10px;
  }
  .cell {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 10px 12px;
    background: var(--bg-0);
    min-width: 0;
  }
  .label {
    font-size: 13px;
    color: var(--fg-2);
  }
  .value {
    font-size: 20px;
    font-weight: 600;
    color: var(--fg-0);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .resists .value {
    font-size: 17px;
  }
  .value.short {
    color: var(--warn);
  }
  .over {
    font-size: 11px;
    color: var(--fg-3);
    white-space: nowrap;
  }
  .rows {
    display: flex;
    flex-direction: column;
    margin-top: 16px;
    border: 1px solid var(--line-1);
    border-radius: 10px;
    overflow: hidden;
  }
  .rows button {
    display: flex;
    align-items: center;
    gap: 10px;
    min-height: 52px;
    padding: 0 12px;
    border: 0;
    background: none;
    color: var(--fg-0);
    font: inherit;
    font-size: 15px;
    text-align: left;
  }
  .rows button + button {
    border-top: 1px solid var(--line-0);
  }
  .rows button > span:first-child {
    flex: 1;
  }
  .rows button :global(svg) {
    color: var(--fg-3);
    flex: none;
  }
  .aside {
    color: var(--fg-2);
    font-size: 14px;
  }
  .aside.bad {
    color: var(--bad);
  }
  .aside.warn {
    color: var(--warn);
  }
  .aside.ok {
    color: var(--ok);
  }
  h3 {
    margin: 4px 0 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-2);
  }
  h3:not(:first-child) {
    margin-top: 18px;
  }
  .kv {
    display: flex;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 0;
    border-bottom: 1px solid var(--line-0);
    font-size: 14px;
  }
  .kv span:last-child {
    text-align: right;
    color: var(--fg-0);
  }
  .low {
    color: var(--bad) !important;
  }
  .sidebar .kv {
    padding: 4px 0;
  }
  .head {
    margin: 10px 0 2px;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-2);
  }
  .gap {
    height: 8px;
  }
  .findings {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  .findings li {
    display: flex;
    gap: 10px;
    padding: 10px 0;
    border-bottom: 1px solid var(--line-0);
  }
  .sev {
    width: 8px;
    height: 8px;
    margin-top: 7px;
    border-radius: 50%;
    flex: none;
  }
  .findings p {
    margin: 0;
    font-size: 14px;
    line-height: 1.4;
    color: var(--fg-1);
  }
  .findings .fix {
    margin-top: 4px;
    color: var(--fg-3);
  }
</style>
