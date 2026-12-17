<script lang="ts">
  import type { Snippet } from "svelte";
  import { POE_REGEX_LIMIT } from "$lib/regex";
  import { copyText } from "$lib/state/regex.svelte";
  import { wheelX } from "$lib/wheel-x";
  import { m } from "$lib/paraglide/messages";

  let {
    query,
    length = query.length,
    limit = POE_REGEX_LIMIT,
    editing,
    saved,
    defaultName,
    onsave,
    onreset,
    canReset,
    tester = $bindable(false),
    chips,
  }: {
    query: string;
    length?: number;
    limit?: number;
    editing: boolean;
    saved: boolean;
    defaultName: () => string;
    onsave: (name?: string) => void;
    onreset: () => void;
    canReset: boolean;
    tester?: boolean;
    chips?: Snippet;
  } = $props();

  let copied = $state(false);
  let copyTimer: ReturnType<typeof setTimeout> | null = null;
  let naming = $state<string | null>(null);
  const over = $derived(length > limit);

  async function copy() {
    if (!query) return;
    await copyText(query);
    copied = true;
    if (copyTimer) clearTimeout(copyTimer);
    copyTimer = setTimeout(() => (copied = false), 1400);
  }

  function save() {
    if (!query) return;
    if (editing) onsave();
    else naming = defaultName();
  }

  function confirmSave() {
    if (naming === null || !query) return;
    onsave(naming);
    naming = null;
  }

  const focusSelect = (node: HTMLInputElement) => {
    node.focus();
    node.select();
  };
</script>

<div class="outbar">
  <div class="outrow">
    <input
      class="input mono outinput"
      class:over
      readonly
      value={query}
      placeholder={m.regex_empty_output()}
      onclick={(e) => e.currentTarget.select()}
    />
    <span class="meter num" class:warn={length > limit - 40 && !over} class:over>
      {m.regex_char_count({ count: length, limit })}
    </span>
    <button class="btn sm primary" onclick={copy} disabled={!query}>
      {copied ? m.regex_copied() : m.regex_copy()}
    </button>
    <button class="btn sm" onclick={save} disabled={!query || saved || naming !== null} title={saved ? m.regex_saved_title() : undefined}>
      {saved ? m.regex_saved() : m.regex_save()}
    </button>
    <button type="button" class="btn sm" class:active={tester} onclick={() => (tester = !tester)}>
      {m.regex_test_toggle()}
    </button>
    <button class="btn sm ghost" onclick={onreset} disabled={!canReset}>
      {m.regex_reset()}
    </button>
  </div>
  {#if naming !== null}
    <form
      class="namerow"
      onsubmit={(e) => {
        e.preventDefault();
        confirmSave();
      }}
    >
      <input
        class="input sm grow"
        bind:value={naming}
        aria-label={m.regex_save_name()}
        placeholder={m.regex_save_name()}
        {@attach focusSelect}
        onkeydown={(e) => {
          if (e.key !== "Escape") return;
          e.stopPropagation();
          naming = null;
        }}
      />
      <button class="btn sm primary" type="submit" disabled={!naming.trim()}>{m.regex_save()}</button>
      <button class="btn sm ghost" type="button" onclick={() => (naming = null)}>{m.common_cancel()}</button>
    </form>
  {/if}
  {#if chips}
    <div class="chips" {@attach wheelX}>
      {@render chips()}
    </div>
  {/if}
</div>

<style>
  .outbar {
    display: flex;
    flex-direction: column;
    gap: 6px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-0);
  }
  .outrow,
  .namerow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .grow {
    flex: 1;
    min-width: 0;
  }
  .outinput {
    flex: 1;
    min-width: 0;
    height: 28px;
    font-size: var(--fs-xs);
    color: var(--fg-0);
  }
  .outinput.over {
    border-color: var(--bad);
  }
  .btn.active {
    background: var(--bg-3);
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .meter {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
  }
  .meter.warn {
    color: var(--warn);
  }
  .meter.over {
    color: var(--bad);
    font-weight: 600;
  }
  .chips {
    display: flex;
    align-items: center;
    gap: 5px;
    height: 22px;
    overflow-x: auto;
    overflow-y: hidden;
  }
  .chips:not(:has(*)) {
    display: none;
  }
  .chips :global(.warn-txt) {
    flex-shrink: 0;
    font-size: var(--fs-xs);
    color: var(--bad);
    white-space: nowrap;
  }
  .chips :global(.chip) {
    flex-shrink: 0;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    padding: 1px 6px;
    font-size: var(--fs-xs);
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    background: var(--bg-2);
    color: var(--fg-1);
    max-width: 300px;
  }
  .chips :global(.chip.excl) {
    border-color: var(--bad);
    color: var(--bad);
  }
  .chips :global(.chip-sign) {
    font-family: var(--font-mono);
    font-weight: 600;
  }
  .chips :global(.chip-src) {
    font-size: 10px;
    padding: 0 3px;
    border-radius: var(--r-1);
    background: var(--bg-3);
    color: var(--fg-2);
    flex-shrink: 0;
  }
  .chips :global(.chip-type) {
    flex-shrink: 0;
    font-size: 10px;
    padding: 0 4px;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
    background: var(--bg-0);
    color: var(--fg-1);
    cursor: pointer;
  }
  .chips :global(.chip-type:hover) {
    color: var(--fg-0);
    border-color: var(--fg-3);
  }
  .chips :global(.chip-lbl) {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .chips :global(.chip-x) {
    background: transparent;
    border: 0;
    color: inherit;
    opacity: 0.7;
    padding: 0 1px;
    cursor: pointer;
    font-size: 10px;
  }
  .chips :global(.chip-x:hover) {
    opacity: 1;
  }
</style>
