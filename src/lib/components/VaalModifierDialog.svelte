<script lang="ts">
  import { engine, type ItemCustomization, type ItemCustomizationEdit, type ItemTarget } from "$lib/engine.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import SearchSelect from "./SearchSelect.svelte";

  let { target, modifiers, busy, onchange, onclose }: {
    target: ItemTarget;
    modifiers: ItemCustomization["modifiers"];
    busy: boolean;
    onchange: (edit: ItemCustomizationEdit) => unknown;
    onclose: () => void;
  } = $props();

  const explicit = $derived(modifiers.filter((mod) => mod.section === "explicit"));
  let options = $state<{ id: string; label: string }[]>([]);
  let modId = $state("");
  let replaces = $state("");
  let error = $state<string | null>(null);

  $effect(() => {
    let active = true;
    engine
      .itemModifierOptions(target, "VAAL", "")
      .then((r) => { if (active) options = r.options; })
      .catch((e) => { if (active) error = String(e); });
    return () => { active = false; };
  });

  async function apply() {
    if (busy || !modId) return;
    const edit: ItemCustomizationEdit = { operation: "vaal_modifier", modId, replaces: replaces ? Number(replaces) : undefined };
    onclose();
    await onchange(edit);
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") onclose(); }} />

<div class="modal" role="dialog" aria-modal="true" aria-label={m.items_vaal_modifier()} tabindex="-1">
  <div class="panel dialog">
    <div class="label">{m.items_vaal_modifier()}</div>
    {#if error}<p class="err" role="alert">{error}</p>{/if}
    <SearchSelect
      value={modId}
      options={options.map((o) => ({ value: o.id, label: o.label.split(" / ").map((l) => gameLocale.statLine(l)).join(" / "), search: o.label }))}
      label={m.items_vaal_modifier()}
      placeholder={m.items_vaal_pick()}
      onchange={(id) => (modId = id)}
    />
    <label>
      <span class="dim">{m.items_vaal_replaces()}</span>
      <select class="select" bind:value={replaces}>
        <option value="">{m.items_vaal_replaces_none()}</option>
        {#each explicit as mod (mod.index)}<option value={String(mod.index)}>{gameLocale.statLine(mod.text)}</option>{/each}
      </select>
    </label>
    <p class="dim">{m.items_vaal_hint()}</p>
    <div class="actions">
      <button class="btn ghost" onclick={onclose}>{m.common_cancel()}</button>
      <button class="btn primary" disabled={busy || !modId} onclick={apply}>{m.items_vaal_apply()}</button>
    </div>
  </div>
</div>

<style>
  .modal {
    position: fixed;
    inset: 0;
    display: grid;
    place-items: center;
    background: var(--backdrop);
    z-index: 6;
  }
  .dialog {
    width: min(560px, 95vw);
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }
  label {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }
  .select {
    width: 100%;
    min-width: 0;
  }
  p {
    margin: 0;
    font-size: var(--fs-xs);
  }
  .err {
    color: var(--bad);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
