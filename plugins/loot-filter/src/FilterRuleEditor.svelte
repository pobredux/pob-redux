<script lang="ts">
  import { rulePreview, type Look, type Rule } from "./loot-filter";
  import ChipInput from "./ChipInput.svelte";
  import FilterLook from "./FilterLook.svelte";
  import FilterPreview from "./FilterPreview.svelte";
  import { m } from "$lib/plugin-api";

  let {
    rule = $bindable(), colours, shapes, baseTypes, classes, added, nameTaken, disabled, onremove,
  }: {
    rule: Rule;
    colours: string[];
    shapes: string[];
    baseTypes: string[];
    classes: string[];
    added: boolean;
    nameTaken: boolean;
    disabled: boolean;
    onremove: () => void;
  } = $props();

  const actions = $derived<[Rule["action"], string][]>([
    ["show", m.loot_filter_show()], ["highlight", m.loot_filter_highlight()], ["hide", m.loot_filter_hide()],
  ]);
  const rarities = $derived<[string | null, string, string][]>([
    [null, m.loot_filter_any(), "var(--fg-1)"],
    ["Normal", m.loot_filter_normal(), "var(--c-normal)"],
    ["Magic", m.loot_filter_magic(), "var(--c-magic)"],
    ["Rare", m.loot_filter_rare(), "var(--c-rare)"],
    ["Unique", m.loot_filter_unique(), "var(--c-unique)"],
  ]);

  const matches = $derived(rule.base_types.length > 0 || rule.classes.length > 0 || rule.rarity !== null || rule.min_item_level !== null);

  function level(value: string) {
    rule.min_item_level = value === "" ? null : Math.max(0, Math.min(100, Number(value)));
  }

  function look(patch: Look) {
    rule.look = { ...rule.look, ...patch };
  }
</script>

<FilterPreview
  look={rulePreview(rule)}
  text={rule.base_types[0] || rule.name || m.loot_filter_rule_preview()}
  hidden={rule.action === "hide"}
/>
<fieldset class="rule" {disabled}>
  <label class="field">
    <span>{m.loot_filter_name()}</span>
    <input
      class="input"
      autocomplete="off"
      value={rule.name}
      aria-invalid={!rule.name.trim() || nameTaken}
      oninput={(event) => rule.name = event.currentTarget.value.replace(/["\\\n]/g, "")}
    />
    {#if !rule.name.trim()}
      <small class="note bad">{m.loot_filter_rule_needs_name()}</small>
    {:else if nameTaken}
      <small class="note bad">{m.loot_filter_rule_name_taken()}</small>
    {/if}
  </label>
  <div class="field">
    <span id="rule-action">{m.loot_filter_action()}</span>
    <div class="segments" role="group" aria-labelledby="rule-action">
      {#each actions as [value, label]}
        <button class="btn sm" class:on={rule.action === value} type="button" aria-pressed={rule.action === value} onclick={() => rule.action = value}>{label}</button>
      {/each}
    </div>
  </div>
  <div class="field">
    <span>{m.loot_filter_base_types()}</span>
    <ChipInput
      values={rule.base_types}
      suggestions={baseTypes}
      label={m.loot_filter_base_types()}
      placeholder={m.loot_filter_base_types_hint()}
      unknown={m.loot_filter_unknown_names()}
      onchange={(values) => rule.base_types = values}
    />
  </div>
  <div class="field">
    <span>{m.loot_filter_classes()}</span>
    <ChipInput
      values={rule.classes}
      suggestions={classes}
      label={m.loot_filter_classes()}
      placeholder={m.loot_filter_classes_hint()}
      unknown={m.loot_filter_unknown_classes()}
      onchange={(values) => rule.classes = values}
    />
  </div>
  <div class="field">
    <span id="rule-rarity">{m.loot_filter_rarity()}</span>
    <div class="segments" role="group" aria-labelledby="rule-rarity">
      {#each rarities as [value, label, colour]}
        <button
          class="btn sm"
          class:on={rule.rarity === value}
          type="button"
          style:color={colour}
          aria-pressed={rule.rarity === value}
          onclick={() => rule.rarity = value}
        >{label}</button>
      {/each}
    </div>
  </div>
  <label class="field">
    <span>{m.loot_filter_item_level()}</span>
    <input
      class="input num level"
      type="number"
      min="0"
      max="100"
      placeholder={m.loot_filter_any()}
      value={rule.min_item_level ?? ""}
      oninput={(event) => level(event.currentTarget.value)}
    />
  </label>
  {#if !matches}
    <p class="note">{m.loot_filter_rule_needs_condition()}</p>
  {/if}
</fieldset>
{#if rule.action !== "hide"}
  <FilterLook
    look={rule.look}
    base={rulePreview(rule)}
    {colours}
    {shapes}
    {disabled}
    onchange={look}
    onreset={() => rule.look = {}}
  />
{/if}
<div class="actions">
  <button class="btn ghost remove" type="button" {disabled} onclick={onremove}>
    {added ? m.loot_filter_remove_rule() : m.loot_filter_discard()}
  </button>
</div>

<style>
  .rule {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
    display: grid;
    gap: 12px;
  }
  .field {
    display: grid;
    gap: 6px;
    min-width: 0;
  }
  .field > span {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-1);
  }
  .segments {
    display: flex;
    flex-wrap: wrap;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
    justify-self: start;
  }
  .segments .btn {
    border: 0;
    border-radius: 0;
  }
  .segments .btn + .btn {
    border-left: 1px solid var(--line-1);
  }
  .level {
    width: 90px;
  }
  .note {
    margin: 0;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .note.bad {
    color: var(--bad);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
  }
  .remove {
    color: var(--bad);
  }
</style>
