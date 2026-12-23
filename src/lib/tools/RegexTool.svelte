<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import ItemRegexBuilder from "$lib/components/ItemRegexBuilder.svelte";
  import MapsRegex from "$lib/components/regex/MapsRegex.svelte";
  import VendorRegex from "$lib/components/regex/VendorRegex.svelte";
  import AffixRegex from "$lib/components/regex/AffixRegex.svelte";
  import ChaosRegex from "$lib/components/regex/ChaosRegex.svelte";
  import UltimatumRegex from "$lib/components/regex/UltimatumRegex.svelte";
  import HeistRegex from "$lib/components/regex/HeistRegex.svelte";
  import GemsRegex from "$lib/components/regex/GemsRegex.svelte";
  import PickRegex from "$lib/components/regex/PickRegex.svelte";
  import { GAME_LANGUAGES, regexLanguages } from "$lib/regex/data";
  import { scrollHint } from "$lib/scroll-hint";
  import { wheelX } from "$lib/wheel-x";
  import { confirm } from "$lib/state/confirm.svelte";
  import { game } from "$lib/state/game.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { copyText, GAME_PAGES, regexes, type RegexPage, type SavedRegex } from "$lib/state/regex.svelte";
  import { m } from "$lib/paraglide/messages";

  let copiedId = $state<string | null>(null);
  let copyTimer = 0;
  const entry = $derived(regexes.find(regexes.editing));
  const labels: Record<RegexPage, () => string> = {
    items: m.regex_page_items,
    maps: () => gameLocale.itemClass(game.current === "poe1" ? "Maps" : "Waystones"),
    vendor: m.regex_page_vendor,
    tablets: () => gameLocale.itemClass("Tablet"),
    relics: () => gameLocale.itemClass("Relics"),
    chaos: () => gameLocale.base("Inscribed Ultimatum"),
    ultimatum: () => gameLocale.base("Inscribed Ultimatum"),
    heist: m.regex_page_heist,
    gems: m.regex_page_gems,
    cards: () => gameLocale.itemClass("Divination Cards"),
    beasts: m.regex_page_beasts,
    tattoos: m.regex_page_tattoos,
    runegrafts: m.regex_page_runegrafts,
  };
  const pages = $derived(GAME_PAGES[game.current].map((id) => ({ id, label: labels[id]() })));
  const pageLabel = $derived(labels[regexes.view]());
  const saved = $derived(regexes.list.filter((e) => e.page === regexes.view));
  const languages = $derived(regexLanguages(game.current));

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
    <button class={["new", { on: !entry }]} onclick={() => regexes.startNew()}>
      <Icon name="plus" size={12} />
      {m.regex_new()}
    </button>
    {#each saved as e (e.id)}
      <div class={["row", { on: entry?.id === e.id }]}>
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
    <div class="pagebar">
      <div class="pages" role="tablist" aria-label={m.regex_pages()} {@attach wheelX}>
        {#each pages as p (p.id)}
          <button class={["page", { on: regexes.view === p.id }]} role="tab" aria-selected={regexes.view === p.id} onclick={() => regexes.setPage(p.id)}>{p.label}</button>
        {/each}
      </div>
      {#if regexes.view !== "items" && languages.length > 1}
        <select class="select sm lang" value={regexes.lang} title={m.regex_game_language_hint()} aria-label={m.regex_game_language()} onchange={(e) => regexes.setLang(e.currentTarget.value)}>
          {#each languages as l (l)}
            <option value={l}>{GAME_LANGUAGES[l]}</option>
          {/each}
        </select>
      {/if}
      {#if entry}
        {#key entry.id}
          <input
            class="input sm rename"
            value={entry.name}
            aria-label={m.regex_save_name()}
            onchange={(e) => regexes.update(entry.id, { name: e.currentTarget.value })}
            onkeydown={(e) => e.key === "Enter" && e.currentTarget.blur()}
          />
        {/key}
      {/if}
    </div>
    {#key regexes.session}
      {#if regexes.view === "maps"}
        <MapsRegex bind:picks={regexes.pages.maps} bind:editing={regexes.editing} label={pageLabel} />
      {:else if regexes.view === "vendor"}
        <VendorRegex bind:picks={regexes.pages.vendor} bind:editing={regexes.editing} label={pageLabel} />
      {:else if regexes.view === "tablets" || regexes.view === "relics"}
        {#key regexes.view}
          <AffixRegex page={regexes.view} bind:picks={regexes.pages[regexes.view]} bind:editing={regexes.editing} label={pageLabel} />
        {/key}
      {:else if regexes.view === "chaos"}
        <ChaosRegex bind:picks={regexes.pages.chaos} bind:editing={regexes.editing} label={pageLabel} />
      {:else if regexes.view === "ultimatum"}
        <UltimatumRegex bind:picks={regexes.pages.ultimatum} bind:editing={regexes.editing} label={pageLabel} />
      {:else if regexes.view === "heist"}
        <HeistRegex bind:picks={regexes.pages.heist} bind:editing={regexes.editing} label={pageLabel} />
      {:else if regexes.view === "gems"}
        <GemsRegex bind:picks={regexes.pages.gems} bind:editing={regexes.editing} label={pageLabel} />
      {:else if regexes.view === "cards" || regexes.view === "beasts" || regexes.view === "tattoos" || regexes.view === "runegrafts"}
        {#key regexes.view}
          <PickRegex page={regexes.view} bind:picks={regexes.pages[regexes.view]} bind:editing={regexes.editing} label={pageLabel} />
        {/key}
      {:else}
        <ItemRegexBuilder bind:draft={regexes.draft} bind:editing={regexes.editing} />
      {/if}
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
  .pagebar {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 6px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-0);
  }
  .pages {
    display: flex;
    flex: 1 1 auto;
    gap: 2px;
    min-width: 0;
    overflow-x: auto;
  }
  .lang {
    flex: none;
    width: auto;
  }
  .page {
    flex: none;
    height: 24px;
    padding: 0 10px;
    border: 0;
    border-radius: var(--r-1);
    background: none;
    font: inherit;
    font-size: var(--fs-sm);
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .page:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .page.on {
    color: var(--fg-0);
    background: var(--bg-active);
  }
  .rename {
    width: min(50%, 320px);
    font-weight: 600;
  }
</style>
