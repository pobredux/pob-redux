<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import ItemRegexBuilder from "$lib/components/ItemRegexBuilder.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { confirm } from "$lib/state/confirm.svelte";
  import { copyText, regexes, type SavedRegex } from "$lib/state/regex.svelte";
  import { m } from "$lib/paraglide/messages";

  let copiedId = $state<string | null>(null);
  let copyTimer = 0;
  const entry = $derived(regexes.find(regexes.editing));

  async function copy(e: SavedRegex) {
    await copyText(e.query);
    copiedId = e.id;
    clearTimeout(copyTimer);
    copyTimer = window.setTimeout(() => (copiedId = null), 1400);
  }

  async function remove(e: SavedRegex) {
    const ok = await confirm.ask({ title: m.regex_delete_title({ name: e.name }), message: m.regex_delete_message(), ok: m.common_delete() });
    if (ok) regexes.remove(e.id);
  }
</script>

<div class="regex">
  <nav class="saved scroll-hint" aria-label={m.regex_saved_list()} {@attach scrollHint}>
    <button class="new" class:on={!entry} onclick={() => regexes.startNew()}>
      <Icon name="plus" size={12} />
      {m.regex_new()}
    </button>
    {#each regexes.list as e (e.id)}
      <div class="row" class:on={entry?.id === e.id}>
        <button class="pick" aria-current={entry?.id === e.id} onclick={() => regexes.edit(e.id)}>
          <span class="name">{e.name}</span>
          <span class="q mono">{e.query}</span>
        </button>
        <button class="act" title={copiedId === e.id ? m.regex_copied() : m.regex_copy()} aria-label={m.regex_copy()} onclick={() => copy(e)}>
          <Icon name={copiedId === e.id ? "check" : "copy"} size={12} />
        </button>
        <button class="act del" title={m.common_delete()} aria-label={m.common_delete()} onclick={() => remove(e)}>
          <Icon name="trash" size={12} />
        </button>
      </div>
    {:else}
      <p class="empty">{m.regex_saved_empty()}</p>
    {/each}
  </nav>
  <section class="work">
    {#key regexes.session}
      <ItemRegexBuilder bind:draft={regexes.draft} bind:editing={regexes.editing}>
        {#snippet head()}
          {#if entry}
            <div class="namebar">
              <input
                class="input sm rename"
                value={entry.name}
                aria-label={m.regex_save_name()}
                onchange={(e) => regexes.update(entry.id, { name: e.currentTarget.value })}
                onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
              />
            </div>
          {/if}
        {/snippet}
      </ItemRegexBuilder>
    {/key}
  </section>
</div>

<style>
  .regex {
    flex: 1;
    min-height: 0;
    min-width: 0;
    display: grid;
    grid-template-columns: 240px minmax(0, 1fr);
    background: var(--bg-1);
  }
  .saved {
    display: flex;
    flex-direction: column;
    gap: 2px;
    padding: 6px;
    min-height: 0;
    overflow-y: auto;
    border-right: 1px solid var(--line-0);
  }
  .work {
    display: flex;
    flex-direction: column;
    min-width: 0;
    min-height: 0;
  }
  .new,
  .pick,
  .act {
    appearance: none;
    border: 0;
    background: none;
    font: inherit;
    cursor: var(--cursor-pointer, pointer);
  }
  .new {
    display: flex;
    align-items: center;
    gap: 7px;
    padding: 6px 8px;
    border-radius: var(--r-1);
    color: var(--fg-1);
    font-size: var(--fs-sm);
    text-align: left;
  }
  .new :global(svg) {
    color: var(--fg-3);
  }
  .new:hover,
  .row:hover {
    background: var(--bg-hover);
  }
  .new.on,
  .row.on {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .row {
    display: flex;
    align-items: center;
    gap: 1px;
    padding-right: 3px;
    border-radius: var(--r-1);
  }
  .pick {
    flex: 1;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 1px;
    padding: 5px 8px;
    text-align: left;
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
  .q {
    font-size: 11px;
    color: var(--fg-3);
  }
  .act {
    flex: none;
    width: 24px;
    height: 24px;
    display: grid;
    place-items: center;
    border-radius: var(--r-1);
    color: var(--fg-3);
  }
  .act:hover,
  .act:focus-visible {
    color: var(--fg-0);
    background: var(--bg-3);
  }
  .act.del:hover {
    color: var(--bad);
  }
  .empty {
    margin: 4px 8px;
    font-size: var(--fs-xs);
    line-height: 1.45;
    color: var(--fg-3);
  }
  .namebar {
    display: flex;
    padding: 8px 12px 0;
    background: var(--bg-0);
  }
  .rename {
    width: min(100%, 360px);
    font-weight: 600;
  }
</style>
