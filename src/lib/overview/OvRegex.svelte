<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import { copyText, regexes, type SavedRegex } from "$lib/state/regex.svelte";
  import { goTo } from "$lib/state/tabs.svelte";
  import { m } from "$lib/paraglide/messages";

  let copiedId = $state<string | null>(null);
  let copyTimer = 0;

  async function copy(e: SavedRegex) {
    await copyText(e.query);
    copiedId = e.id;
    clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => (copiedId = null), 1400);
  }
</script>

<div class="list">
  {#each regexes.list as e (e.id)}
    {const copied = $derived(copiedId === e.id)}
    <div class="row">
      <button class="open" title={m.regex_open_title()} onclick={() => goTo("tools", { view: "tools", tool: "regex", regex: e.id })}>
        <span class="name">{e.name}</span>
        <span class="q mono">{e.query}</span>
      </button>
      <button class={["btn sm copy", { done: copied }]} onclick={() => copy(e)}>
        <Icon name={copied ? "check" : "copy"} size={12} />{copied ? m.regex_copied() : m.regex_copy()}
      </button>
    </div>
  {:else}
    <p class="empty">
      {m.regex_saved_none()}
      <button class="link" onclick={() => goTo("tools", { view: "tools", tool: "regex" })}>{m.regex_open_tool()}</button>
    </p>
  {/each}
</div>

<style>
  .list {
    display: flex;
    flex-direction: column;
  }
  .row {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 6px 12px;
    border-top: 1px solid var(--line-0);
  }
  .row:first-child {
    border-top: 0;
  }
  .open {
    appearance: none;
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    text-align: left;
    cursor: var(--cursor-pointer, pointer);
  }
  .name,
  .q {
    max-width: 100%;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .name {
    font-size: var(--fs-sm);
    color: var(--fg-0);
  }
  .open:hover .name {
    text-decoration: underline;
    text-underline-offset: 2px;
  }
  .q {
    font-size: 11px;
    color: var(--fg-3);
  }
  .copy {
    flex: none;
    gap: 5px;
  }
  .copy.done {
    color: var(--ok);
  }
  .empty {
    margin: 0;
    padding: 10px 12px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
  }
  .link {
    appearance: none;
    padding: 0;
    border: 0;
    background: none;
    font: inherit;
    color: var(--fg-1);
    text-decoration: underline;
    text-underline-offset: 2px;
    cursor: var(--cursor-pointer, pointer);
  }
  .link:hover {
    color: var(--fg-0);
  }
</style>
