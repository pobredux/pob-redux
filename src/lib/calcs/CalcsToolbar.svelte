<script lang="ts">
  import type { Snippet } from "svelte";
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { stripPobText } from "$lib/pobtext";
  import { m } from "$lib/paraglide/messages";
  import { calcsData as data } from "./data.svelte";

  let { lead }: { lead?: Snippet } = $props();

  const BUFF_LABELS = $derived<Record<string, string>>({
    UNBUFFED: m.calcs_buff_unbuffed(),
    BUFFED: m.calcs_buff_buffed(),
    COMBAT: m.calcs_buff_combat(),
    EFFECTIVE: m.calcs_buff_effective(),
  });
</script>

<div class="toolbar">
  {@render lead?.()}
  <label class="fld-inline skill-picker">
    <span class="label">{m.calcs_socket_group()}</span>
    <select
      class="select"
      value={data.skill.group ?? ""}
      disabled={build.busy > 0 || data.skill.groups.length === 0}
      onchange={(e) => data.setSkill({ group: Number((e.target as HTMLSelectElement).value) })}
    >
      {#each data.skill.groups as group}
        <option value={group.index}>{gameLocale.gem(stripPobText(group.label))}</option>
      {/each}
    </select>
  </label>
  {#if data.skill.activeSkills.length > 1}
    <label class="fld-inline skill-picker active-skill">
      <span class="label">{m.calcs_active_skill()}</span>
      <select
        class="select"
        value={data.skill.activeSkill ?? ""}
        disabled={build.busy > 0}
        onchange={(e) => data.setSkill({ activeSkill: Number((e.target as HTMLSelectElement).value) })}
      >
        {#each data.skill.activeSkills as skill}
          <option value={skill.index}>{gameLocale.gem(stripPobText(skill.label))}</option>
        {/each}
      </select>
    </label>
  {/if}
  <label class="fld-inline" title={m.calcs_buff_help()}>
    <span class="label">{m.calcs_assuming()}</span>
    <select class="select sm" value={data.mode} disabled={build.busy > 0} onchange={(e) => data.setMode((e.target as HTMLSelectElement).value)}>
      {#each data.modes as cm}
        <option value={cm}>{BUFF_LABELS[cm] ?? cm}</option>
      {/each}
    </select>
  </label>
  {#if data.skill.hasMinion}
    <span class="vr"></span>
    <span class="tabs2">
      <button class={["t2", { on: data.view === "player" }]} aria-pressed={data.view === "player"} onclick={() => (data.view = "player")}>{m.calcs_player()}</button>
      <button class={["t2", { on: data.view === "minion" }]} aria-pressed={data.view === "minion"} onclick={() => (data.view = "minion")}>{m.calcs_minion()}</button>
      <button class={["t2", { on: data.view === "both" }]} aria-pressed={data.view === "both"} onclick={() => (data.view = "both")} title={m.calcs_both_title()}>{m.calcs_both()}</button>
    </span>
  {/if}
</div>

<style>
  .toolbar {
    flex: none;
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-1);
    overflow-x: auto;
  }
  .fld-inline {
    display: inline-flex;
    align-items: center;
    gap: 7px;
    flex: none;
  }
  .skill-picker .select {
    width: clamp(150px, 24cqi, 260px);
  }
  .skill-picker.active-skill .select {
    width: clamp(130px, 21cqi, 230px);
  }
  .tabs2 {
    display: inline-flex;
    gap: 2px;
  }
  .t2 {
    appearance: none;
    border: 0;
    background: none;
    color: var(--fg-2);
    font-size: var(--fs-sm);
    font-weight: 600;
    cursor: var(--cursor-pointer, pointer);
    padding: 2px 6px;
    border-radius: 3px;
  }
  .t2.on {
    color: var(--fg-0);
    background: var(--bg-active);
  }
  .vr {
    width: 1px;
    height: 16px;
    background: var(--line-1);
  }
</style>
