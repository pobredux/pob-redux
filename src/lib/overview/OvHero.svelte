<script lang="ts">
  import { engine } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { game } from "$lib/state/game.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { classColours } from "$lib/class-colours";
  import ClassBanner from "$lib/components/ClassBanner.svelte";
  import CharacterDialog from "$lib/components/CharacterDialog.svelte";
  import { m } from "$lib/paraglide/messages";
  import { fmt, overviewData as data } from "./data.svelte";
  import { overviewUi } from "./ui.svelte";
  import OvKv from "./OvKv.svelte";
  import OvPin from "./OvPin.svelte";

  const ui = overviewUi();
  let ascOpen = $state(false);

  const info = $derived(build.info);
  const nameColour = $derived(classColours(build.classes).get(info?.ascendClassName ?? info?.className ?? ""));
  const n = (k: string) => data.n(k);

  function skillTip(e: MouseEvent | FocusEvent, group: number, skill: string) {
    const gems = build.skills?.socketGroups.find((g) => g.index === group)?.gems.filter((x) => !x.support) ?? [];
    const name = stripPobText(skill);
    const gem = gems.find((x) => (x.name ?? x.nameSpec) === name) ?? gems[0];
    if (!gem) return;
    ui.showTip(e, () => engine.gemTooltip(group, gem.index), (e.currentTarget as HTMLElement).querySelector(".g"));
  }
</script>

{#if info}
  <div class="hero">
    {#if build.tree}<ClassBanner version={build.tree.treeVersion} className={info.className} ascendancy={info.ascendClassName} />{/if}
    <div class="who">
      <span class="nm">{info.name}</span>
      <button class="cl" title={m.ov_asc_title()} onclick={() => (ascOpen = true)}>
        {m.ov_level()} <span class="num">{info.level}</span>
        <b style:color={nameColour}>{gameLocale.className(info.ascendClassName ?? info.className)}</b>{#if info.ascendClassName}<span class="dim">{gameLocale.className(info.className)}</span>{/if}
      </button>
      {#if data.summary?.mainSkill}
        {@const main = data.summary.mainSkill}
        {@const icon = data.artFor(info.mainSocketGroup, main)}
        <button
          class="skilllink"
          onclick={() => {
            ui.hideTip();
            goTo("skills", { view: "skills", group: info.mainSocketGroup });
          }}
          onmouseenter={(e) => skillTip(e, info.mainSocketGroup, main)}
          onmouseleave={() => ui.hideTip()}
          onfocus={(e) => skillTip(e, info.mainSocketGroup, main)}
          onblur={() => ui.hideTip()}
        >{#if icon}<img src={icon} alt="" />{/if}{gameLocale.gem(stripPobText(main))}</button>
      {/if}
      <div class="heads">
        <div class="dps">
          <span class="big num" {...ui.bd(data.headline.key, data.headline.label)}>{fmt(data.headline.value)}<OvPin stat={data.headline.key} /></span>
          <span class="dim">{data.headline.label}</span>
        </div>
        <div class="dps def">
          <span class="big num" {...ui.bd("TotalEHP", m.ov_ehp())}>{fmt(n("TotalEHP"))}<OvPin stat="TotalEHP" /></span>
          <span class="dim">{m.ov_ehp()}</span>
        </div>
        <div class="kv ledger">
          {#if n("Speed") > 0}<OvKv stat="Speed" label={m.ov_speed()} value={`${fmt(n("Speed"), 2)}/s`} />{/if}
          {#if n("CritChance") > 0}<OvKv stat="CritChance" label={m.ov_crit()} value={`${fmt(n("CritChance"), 2)}%`} />{/if}
          {#if n("CritMultiplier") > 0}<OvKv stat="CritMultiplier" label={m.ov_crit_multi()} value={`${fmt(n("CritMultiplier") * 100)}%`} />{/if}
          {#if n("HitChance") > 0}<OvKv stat="HitChance" label={m.ov_hit()} value={`${fmt(n("HitChance"))}%`} />{/if}
        </div>
        <div class="kv ledger">
          <OvKv stat="Life" label={m.ov_life()} value={fmt(n("Life"))} />
          {#if n("EnergyShield") > 0}<OvKv stat="EnergyShield" label={m.ov_es()} value={fmt(n("EnergyShield"))} />{/if}
          <OvKv stat="Mana" label={m.ov_mana()} value={fmt(n("Mana"))} />
          {#if game.isPoe2 && data.summary}<OvKv stat="Spirit" label={m.ov_spirit()} value={fmt(data.summary.spirit)} />{/if}
        </div>
        <div class="kv ledger">
          {#each data.hits.filter((h) => h.resist) as h (h.key)}
            {@const k = h.resist as string}
            <OvKv stat={k} label={h.label} value={`${fmt(n(k))}%`} title={ui.labels.get(k)} />
          {/each}
        </div>
        <div class="kv ledger">
          {#if n("Armour") > 0}<OvKv stat="Armour" label={m.ov_armour()} value={fmt(n("Armour"))} />{/if}
          {#if n("Evasion") > 0}<OvKv stat="Evasion" label={m.ov_evasion()} value={fmt(n("Evasion"))} />{/if}
          <OvKv stat="LifeRegenRecovery" label={m.ov_life_regen()} value={`${fmt(n("LifeRegenRecovery"), 1)}/s`} />
          {#if n("EnergyShieldRegenRecovery") > 0}<OvKv stat="EnergyShieldRegenRecovery" label={m.ov_es_regen()} value={`${fmt(n("EnergyShieldRegenRecovery"), 1)}/s`} />{/if}
          <OvKv stat="ManaRegenRecovery" label={m.ov_mana_regen()} value={`${fmt(n("ManaRegenRecovery"), 1)}/s`} />
        </div>
      </div>
    </div>
  </div>
  {#if ascOpen}<CharacterDialog mode="ascendancy" onclose={() => (ascOpen = false)} />{/if}
{/if}

<style>
  .hero {
    position: relative;
    isolation: isolate;
    padding: 18px 20px 16px;
  }
  .who {
    display: flex;
    flex-direction: column;
    gap: 3px;
    min-width: 0;
    max-width: 860px;
  }
  .nm {
    font-size: 20px;
    font-weight: 600;
    color: var(--fg-0);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .dim {
    color: var(--fg-2);
  }
  .cl {
    appearance: none;
    align-self: start;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    font-size: var(--fs-sm);
    color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  .cl:hover {
    text-decoration: underline;
    text-underline-offset: 3px;
  }
  .cl b {
    margin-left: 4px;
    font-weight: 500;
    color: var(--c-class);
  }
  .cl .dim {
    margin-left: 6px;
  }
  .heads {
    display: grid;
    grid-template-columns: minmax(0, max-content) 56px minmax(0, max-content) 32px minmax(0, max-content) 32px minmax(0, max-content);
    row-gap: 3px;
    margin-top: 18px;
  }
  .dps.def {
    grid-column: 3 / -1;
  }
  .kv {
    display: grid;
    gap: 4px 12px;
    font-size: var(--fs-sm);
  }
  .kv.ledger {
    grid-row: 2;
    grid-template-columns: minmax(0, max-content) auto;
    column-gap: 24px;
    align-content: start;
    margin-top: 10px;
  }
  .ledger + .ledger {
    grid-column: 3;
  }
  .ledger + .ledger + .ledger {
    grid-column: 5;
  }
  .ledger + .ledger + .ledger + .ledger {
    grid-column: 7;
  }
  .dps {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    gap: 10px;
  }
  .big {
    font-size: 30px;
    color: var(--fg-0);
    letter-spacing: -0.02em;
  }
  [data-bd] {
    position: relative;
    border-radius: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  [data-bd]:hover {
    background: var(--bg-hover);
  }
  .skilllink {
    appearance: none;
    display: inline-flex;
    align-items: center;
    gap: 7px;
    align-self: start;
    margin-top: 8px;
    padding: 3px 10px 3px 4px;
    border: 1px solid color-mix(in oklab, var(--c-gem) 35%, transparent);
    border-radius: 4px;
    background: color-mix(in oklab, var(--bg-0) 70%, transparent);
    color: var(--c-gem);
    font: inherit;
    font-size: var(--fs-sm);
    cursor: var(--cursor-pointer, pointer);
  }
  .skilllink:not(:has(img)) {
    padding-left: 10px;
  }
  .skilllink img {
    width: 18px;
    height: 18px;
    border-radius: 3px;
  }
  .skilllink:hover {
    border-color: color-mix(in oklab, var(--c-gem) 60%, transparent);
  }
</style>
