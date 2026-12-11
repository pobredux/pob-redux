<script lang="ts">
  import ItemRegexBuilder from "./ItemRegexBuilder.svelte";
  import { emptyDraft } from "$lib/state/regex.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";

  let {
    slot,
    slotTitle,
    itemId = null,
    onclose,
  }: {
    slot: string;
    slotTitle: string;
    itemId?: number | null;
    onclose: () => void;
  } = $props();

  let draft = $state(emptyDraft());
  let editing = $state<string | null>(null);
  let wide = $state(false);
</script>

<div class="overlay" role="presentation" onclick={onclose}>
  <div
    class="modal"
    class:wide
    role="dialog"
    aria-modal="true"
    aria-label={m.regex_title()}
    tabindex="-1"
    onclick={(e) => e.stopPropagation()}
    onkeydown={(e) => e.key === "Escape" && onclose()}
  >
    <ItemRegexBuilder {slot} {itemId} bind:draft bind:editing bind:wide>
      {#snippet head(pool)}
        <div class="mhead">
          <span class="label">{m.regex_title()}</span>
          <span class="slotbadge">{slotTitle}</span>
          {#if pool?.equipped}
            <span class="iname" title={gameLocale.itemName(pool.equipped.name)}>{gameLocale.itemName(pool.equipped.name)}</span>
          {:else if pool}
            <span class="iname dim">{gameLocale.base(pool.baseName)}</span>
          {/if}
          <button class="btn sm ghost" onclick={onclose}>{m.common_close()}</button>
        </div>
      {/snippet}
    </ItemRegexBuilder>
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
    width: 980px;
    max-width: 95vw;
    height: 86vh;
    max-height: 860px;
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-modal);
    overflow: hidden;
  }
  .modal.wide {
    width: 1180px;
  }
  .mhead {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 9px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .mhead .btn {
    margin-left: auto;
  }
  .slotbadge {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    padding: 1px 6px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-2);
  }
  .iname {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--fs-sm);
    color: var(--fg-1);
  }
</style>
