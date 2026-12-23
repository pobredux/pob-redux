<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import { fmt, overviewData as data } from "./data.svelte";
  import { overviewUi } from "./ui.svelte";
  import OvKv from "./OvKv.svelte";
  import OvPin from "./OvPin.svelte";

  const ui = overviewUi();
  const n = (k: string) => data.n(k);
</script>

<div class="dtab">
  <span class="cap">{m.ov_largest_hit()}</span>
  {#each data.hits as h (h.key)}
    <div class="drow">
      <span style:color={h.color}>{h.label}</span>
      <span class={["v num", { low: data.weakest?.key === h.key }]} title={data.weakest?.key === h.key ? m.ov_lowest_hit() : undefined} {...ui.bd(h.key)}>{fmt(h.value)}<OvPin stat={h.key} side /></span>
    </div>
  {/each}
</div>
<div class="kv">
  {#if n("Evasion") > 0}<OvKv stat="Evasion" label={m.ov_evasion()} value={fmt(n("Evasion"))} />{/if}
  {#if n("Armour") > 0}<OvKv stat="Armour" label={m.ov_armour()} value={fmt(n("Armour"))} />{/if}
  <OvKv stat="EffectiveBlockChance" label={m.ov_block()} value={`${fmt(n("EffectiveBlockChance"))}%`} />
  <OvKv stat="EffectiveSpellBlockChance" label={m.ov_spell_block()} value={`${fmt(n("EffectiveSpellBlockChance"))}%`} />
  {#if n("EffectiveSpellSuppressionChance") > 0}<OvKv stat="EffectiveSpellSuppressionChance" label={m.ov_suppression()} value={`${fmt(n("EffectiveSpellSuppressionChance"))}%`} />{/if}
  <OvKv stat="LifeRegenRecovery" label={m.ov_life_regen()} value={`${fmt(n("LifeRegenRecovery"), 1)}/s`} />
  <OvKv stat="ManaRegenRecovery" label={m.ov_mana_regen()} value={`${fmt(n("ManaRegenRecovery"), 1)}/s`} />
  <OvKv
    stat="EffectiveMovementSpeedMod"
    label={m.ov_movement()}
    value={`${n("EffectiveMovementSpeedMod") >= 1 ? "+" : ""}${fmt((n("EffectiveMovementSpeedMod") - 1) * 100, 1)}%`}
  />
</div>

<style>
  .dtab {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 4px 28px;
    padding: 10px 12px;
    font-size: var(--fs-sm);
  }
  .cap {
    grid-column: 1 / -1;
    font-weight: 600;
    color: var(--fg-2);
  }
  .drow {
    display: grid;
    grid-column: 1 / -1;
    grid-template-columns: subgrid;
  }
  .drow .v {
    position: relative;
    color: var(--fg-0);
    text-align: right;
  }
  .drow .v.low {
    color: var(--warn);
  }
  [data-bd] {
    position: relative;
    border-radius: 3px;
    cursor: var(--cursor-pointer, pointer);
  }
  [data-bd]:hover {
    background: var(--bg-hover);
  }
  .kv {
    display: grid;
    grid-template-columns: 1fr auto;
    gap: 4px 12px;
    padding: 10px 12px;
    border-top: 1px solid var(--line-0);
    font-size: var(--fs-sm);
  }
</style>
