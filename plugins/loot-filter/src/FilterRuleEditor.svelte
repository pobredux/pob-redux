<script lang="ts">
  import { untrack } from "svelte";
  import { rulePreview, type Look, type Rule } from "./loot-filter";
  import FilterLook from "./FilterLook.svelte";
  import FilterPreview from "./FilterPreview.svelte";
  import { m } from "$lib/plugin-api";

  let {
    rule = $bindable(), colours, shapes, disabled, onsave, oncancel, onremove,
  }: {
    rule: Rule;
    colours: string[];
    shapes: string[];
    disabled: boolean;
    onsave: () => void;
    oncancel: () => void;
    onremove?: () => void;
  } = $props();
  let baseText = $state("");
  let classText = $state("");

  $effect(() => {
    const current = rule;
    untrack(() => {
      baseText = current.base_types.join("\n");
      classText = current.classes.join("\n");
    });
  });

  function items(kind: "base_types" | "classes", value: string) {
    rule[kind] = value.split("\n").map((part) => part.trim()).filter(Boolean);
  }

  function level(value: string) {
    rule.min_item_level = value === "" ? null : Number(value);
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
<fieldset {disabled}>
  <label>
    {m.loot_filter_name()}
    <input class="input" bind:value={rule.name} />
  </label>
  <label>
    {m.loot_filter_action()}
    <select class="select" bind:value={rule.action}>
      <option value="show">{m.loot_filter_show()}</option>
      <option value="hide">{m.loot_filter_hide()}</option>
      <option value="highlight">{m.loot_filter_highlight()}</option>
    </select>
  </label>
  <label>
    {m.loot_filter_base_types()}
    <textarea
      class="input"
      rows="3"
      bind:value={baseText}
      oninput={(event) => items("base_types", event.currentTarget.value)}
    ></textarea>
  </label>
  <label>
    {m.loot_filter_classes()}
    <textarea
      class="input"
      rows="2"
      bind:value={classText}
      oninput={(event) => items("classes", event.currentTarget.value)}
    ></textarea>
  </label>
  <label>
    {m.loot_filter_rarity()}
    <select class="select" bind:value={rule.rarity}>
      <option value={null}>{m.loot_filter_any()}</option>
      {#each ["Normal", "Magic", "Rare", "Unique"] as rarity}
        <option>{rarity}</option>
      {/each}
    </select>
  </label>
  <label>
    {m.loot_filter_item_level()}
    <input
      class="input"
      type="number"
      min="0"
      max="255"
      value={rule.min_item_level ?? ""}
      oninput={(event) => level(event.currentTarget.value)}
    />
  </label>
  <FilterLook
    look={rule.look}
    base={rulePreview(rule)}
    {colours}
    {shapes}
    onchange={look}
    onreset={() => rule.look = {}}
  />
  <div class="actions">
    <button class="btn sm" onclick={onsave}>{m.loot_filter_apply_rule()}</button>
    <button class="btn sm ghost" onclick={oncancel}>{m.loot_filter_cancel()}</button>
    {#if onremove}
      <button class="btn sm ghost" onclick={onremove}>{m.loot_filter_remove()}</button>
    {/if}
  </div>
</fieldset>

<style>
  fieldset {
    min-width: 0;
    border: 0;
    padding: 0;
    margin: 0;
    display: grid;
    gap: 12px;
  }
  label {
    display: grid;
    gap: 6px;
    font-size: var(--fs-sm);
  }
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
</style>
