<script lang="ts">
  import { scrollHint } from "$lib/scroll-hint";
  import type { ItemCustomizationEdit, SanctifyInfo } from "$lib/engine.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";

  let { info, busy, onchange, onclose }: {
    info: SanctifyInfo;
    busy: boolean;
    onchange: (edit: ItemCustomizationEdit) => unknown;
    onclose: () => void;
  } = $props();

  // svelte-ignore state_referenced_locally
  let rolls = $state(info.lines.map((l) => Math.round(l.current * 100)));
  let all = $state(100);

  async function apply(remove: boolean) {
    if (busy) return;
    const edit: ItemCustomizationEdit = remove
      ? { operation: "sanctify", remove }
      : { operation: "sanctify", rolls: info.lines.map((l, i) => ({ section: l.section, index: l.index, value: rolls[i] / 100 })) };
    onclose();
    await onchange(edit);
  }
</script>

<svelte:window onkeydown={(e) => { if (e.key === "Escape") onclose(); }} />

{#snippet slider(label: string, value: number, set: (value: number) => void)}
  <label class="line">
    <span class="text">{label}</span>
    <input type="range" min="78" max="122" step="1" {value} oninput={(e) => set(Number(e.currentTarget.value))} />
    <span class="num">{value}%</span>
  </label>
{/snippet}

<div class="modal" role="dialog" aria-modal="true" aria-label={m.items_sanctify_title()} tabindex="-1">
  <div class="panel dialog">
    <div class="label">{m.items_sanctify_title()}</div>
    {#if info.sanctified && info.lines.every((l) => l.current === 1)}<p class="dim">{m.items_sanctify_included()}</p>{/if}
    <div class="all">
      {@render slider(m.items_sanctify_all(), all, (value) => { all = value; rolls = rolls.map(() => value); })}
    </div>
    <div class="lines scroll-hint" {@attach scrollHint}>
      {#each info.lines as l, i (`${l.section}:${l.index}`)}
        {@render slider(gameLocale.statLine(l.line), rolls[i], (value) => (rolls[i] = value))}
      {/each}
    </div>
    <div class="actions">
      <button class="btn ghost" onclick={onclose}>{m.common_cancel()}</button>
      {#if info.sanctified}
        <button class="btn" disabled={busy} onclick={() => apply(true)}>{m.items_sanctify_remove()}</button>
      {/if}
      <button class="btn primary" disabled={busy} onclick={() => apply(false)}>{m.items_sanctify_apply()}</button>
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
    width: min(620px, 95vw);
    max-height: 85vh;
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  p {
    margin: 0;
    font-size: var(--fs-xs);
  }
  .all {
    padding-bottom: 10px;
    border-bottom: 1px solid var(--line-1);
  }
  .lines {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
    overflow-y: auto;
  }
  .line {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 180px 44px;
    align-items: center;
    gap: 12px;
    font-size: var(--fs-sm);
  }
  .text {
    white-space: pre-line;
  }
  .line input {
    width: 100%;
    accent-color: var(--fg-1);
  }
  .num {
    text-align: right;
    color: var(--fg-2);
  }
  .actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
  }
</style>
