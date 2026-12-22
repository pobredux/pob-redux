<script lang="ts">
  import { tick } from "svelte";
  import { SvelteMap } from "svelte/reactivity";
  import { isNumeric, shortUrl, tradeLeague } from "$lib/ai/markdown";
  import { openUrl } from "$lib/engine.svelte";
  import { parseNotes, type NoteBlock, type NoteSpan } from "$lib/notes";
  import { m } from "$lib/paraglide/messages";
  import { tradeWindow } from "$lib/state/trade.svelte";

  let { text }: { text: string } = $props();
  const prefix = $props.id();
  const blocks = $derived(parseNotes(text));
  const outline = $derived(headings(blocks));
  const anchors = $derived(new Set(outline.map((heading) => heading.anchor)));
  const showOutline = $derived(outline.length > 1);
  const footnotes = $derived(blocks.find((block) => block.kind === "footnotes")?.notes ?? []);
  const noteNumbers = $derived(new Map(footnotes.map((note, i) => [note.key, i + 1])));
  const lastReference = $derived.by(() => {
    footnotes;
    return new SvelteMap<string, number>();
  });
  let root: HTMLElement;

  function headings(items: NoteBlock[]): Extract<NoteBlock, { kind: "h" }>[] {
    return items.flatMap((block) => block.kind === "h" ? [block] : block.kind === "details" ? headings(block.blocks) : []);
  }

  function label(text: string, href: string) {
    if (text) return text;
    const league = tradeLeague(href);
    return league ? m.chat_trade_link({ league }) : shortUrl(href);
  }

  // The webview would navigate away from the app on a plain link click.
  function follow(e: MouseEvent, href: string) {
    e.preventDefault();
    if (tradeLeague(href)) void tradeWindow.open(href);
    else void openUrl(href);
  }

  function fragment(href: string) {
    try {
      return decodeURIComponent(href.slice(1));
    } catch {
      return href.slice(1);
    }
  }

  async function jump(event: MouseEvent, id: string) {
    event.preventDefault();
    const target = document.getElementById(id);
    if (!target || !root.contains(target)) return;
    for (let parent = target.parentElement; parent && parent !== root; parent = parent.parentElement) {
      if (parent instanceof HTMLDetailsElement) parent.open = true;
    }
    await tick();
    target.focus({ preventScroll: true });
    target.scrollIntoView({ block: "start" });
  }
</script>

{#snippet spans(list: NoteSpan[], linked = true)}{#each list as s, i (i)}{#if s.kind === "link"}
  {#if !linked}{label(s.text, s.href)}
  {:else if s.href.startsWith("#")}
    {const anchor = $derived(fragment(s.href))}
    {#if anchors.has(anchor)}
      <a href="#{prefix}-heading-{anchor}" onclick={(event) => jump(event, `${prefix}-heading-${anchor}`)} onauxclick={(event) => event.preventDefault()}>{label(s.text, s.href)}</a>
    {:else}<span title={m.notes_missing_anchor({ anchor })}>{label(s.text, s.href)}</span>{/if}
  {:else}
    <a href={s.href} title={s.href} onclick={(e) => follow(e, s.href)} onauxclick={(e) => e.preventDefault()}>{label(s.text, s.href)}</a>
  {/if}
{:else if s.kind === "reference"}
  {const number = $derived(noteNumbers.get(s.key))}
  {#if linked && number !== undefined}
    <sup><a id="{prefix}-ref-{s.index}" href="#{prefix}-note-{s.key}" aria-label={m.notes_footnote({ number })} onclick={(event) => {
      lastReference.set(s.key, s.index);
      void jump(event, `${prefix}-note-${s.key}`);
    }} onauxclick={(event) => event.preventDefault()}>{number}</a></sup>
  {:else}{s.text}{/if}
{:else if s.kind === "bold"}<b style:color={s.color}>{s.text}</b>{:else if s.kind === "code"}<code style:color={s.color}>{s.text}</code>{:else}<span style:color={s.color}>{s.text}</span>{/if}{/each}{/snippet}

{#snippet renderBlocks(items: NoteBlock[])}
  {#each items as b, i (i)}
    {#if b.kind === "line"}
      <div class="ln">{#if b.spans.length}{@render spans(b.spans)}{:else}<br />{/if}</div>
    {:else if b.kind === "h"}
      <svelte:element this={`h${b.level}`} class="h l{b.level}" id="{prefix}-heading-{b.anchor}" tabindex="-1">{@render spans(b.spans)}</svelte:element>
    {:else if b.kind === "list"}
      <ul class="note-list">
        {#each b.items as item, j (j)}
          <li style:margin-left="{item.depth * 2}ch"><span class="mk">{item.marker}</span><span class="li">{@render spans(item.spans)}</span></li>
        {/each}
      </ul>
    {:else if b.kind === "table"}
      <div class="twrap">
        <table>
          <thead>
            <tr>{#each b.head as c, j (j)}<th class={{ n: isNumeric(c) }}>{@render spans(c)}</th>{/each}</tr>
          </thead>
          <tbody>
            {#each b.rows as row, r (r)}
              <tr>{#each row as c, j (j)}<td class={{ n: isNumeric(c) }}>{@render spans(c)}</td>{/each}</tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else if b.kind === "pre"}
      <pre>{b.text}</pre>
    {:else if b.kind === "details"}
      <details>
        <summary>{@render spans(b.title, false)}</summary>
        <div class="details-body">{@render renderBlocks(b.blocks)}</div>
      </details>
    {:else if b.kind === "footnotes"}
      <section class="footnotes" aria-label={m.notes_footnotes()}>
        <div class="footnotes-title">{m.notes_footnotes()}</div>
        <ol>
          {#each b.notes as note (note.key)}
            {const reference = $derived(lastReference.get(note.key) ?? note.references[0])}
            <li id="{prefix}-note-{note.key}" tabindex="-1">
              {@render spans(note.spans)}
              {#if reference !== undefined}
                <a href="#{prefix}-ref-{reference}" aria-label={m.notes_footnote_back()} onclick={(event) => jump(event, `${prefix}-ref-${reference}`)} onauxclick={(event) => event.preventDefault()}>↩</a>
              {/if}
            </li>
          {/each}
        </ol>
      </section>
    {:else}
      <div class="rule" role="separator"></div>
    {/if}
  {/each}
{/snippet}

<div class={["nt", { "with-outline": showOutline }]} bind:this={root}>
  {#if showOutline}
    <nav class="outline" aria-label={m.notes_outline()}>
      <div class="outline-title">{m.notes_outline()}</div>
      <ul>
        {#each outline as heading (heading.anchor)}
          <li>
            <a class={{ major: heading.level <= 2 }} style:--outline-indent="{(heading.level - 1) * 0.55}rem" href="#{prefix}-heading-{heading.anchor}" onclick={(event) => jump(event, `${prefix}-heading-${heading.anchor}`)} onauxclick={(event) => event.preventDefault()}>
              {heading.spans.map((span) => span.kind === "link" ? label(span.text, span.href) : span.text).join("")}
            </a>
          </li>
        {/each}
      </ul>
    </nav>
  {/if}
  <article class="document">{@render renderBlocks(blocks)}</article>
</div>

<style>
  .nt {
    word-break: break-word;
  }
  .ln,
  .h,
  .li,
  th,
  td {
    white-space: pre-wrap;
  }
  .h {
    margin: 0;
    font-size: inherit;
    font-weight: 600;
    color: var(--fg-0);
  }
  .h.l1 {
    font-size: 1.5em;
    line-height: 1.3;
  }
  .h.l2 {
    font-size: 1.3em;
  }
  .h.l3 {
    font-size: 1.15em;
  }
  .note-list {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .note-list > li {
    display: grid;
    grid-template-columns: auto 1fr;
    column-gap: 1ch;
  }
  .mk {
    color: var(--fg-3);
  }
  b {
    font-weight: 700;
  }
  code,
  pre {
    font-family: var(--font-mono);
  }
  code {
    padding: 0 3px;
    background: var(--bg-3);
    border-radius: 3px;
  }
  pre {
    margin: 0;
    padding: 6px 8px;
    background: var(--bg-3);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    overflow-x: auto;
    white-space: pre;
  }
  a {
    color: var(--focus);
    text-decoration: underline;
    text-underline-offset: 3px;
    text-decoration-color: color-mix(in oklab, currentColor 45%, transparent);
  }
  a:hover {
    text-decoration-color: currentColor;
  }
  .twrap {
    overflow-x: auto;
  }
  table {
    border-collapse: collapse;
  }
  th,
  td {
    text-align: left;
    padding: 2px 16px 2px 0;
    border-bottom: 1px solid var(--line-1);
    vertical-align: top;
  }
  th {
    font-weight: 600;
    color: var(--fg-2);
  }
  tr:last-child td {
    border-bottom: 0;
  }
  .n {
    text-align: right;
  }
  .rule {
    height: 1.55em;
    background: linear-gradient(var(--line-1), var(--line-1)) center / 100% 1px no-repeat;
  }

  .with-outline {
    display: grid;
    grid-template-columns: minmax(10rem, 14rem) minmax(0, 1fr);
    gap: 1.5rem;
  }
  .outline {
    position: sticky;
    top: 0;
    align-self: start;
    max-height: 65vh;
    overflow: auto;
    padding-inline-end: 0.75rem;
    border-inline-end: 1px solid var(--line-1);
  }
  .outline-title,
  .footnotes-title {
    color: var(--fg-2);
    font-weight: 600;
  }
  .outline-title {
    font-size: var(--fs-sm);
    padding-inline: 0.5rem;
  }
  .outline ul {
    list-style: none;
    padding: 0;
    margin: 0.35rem 0 0;
  }
  .outline a {
    display: block;
    border-radius: var(--r-2);
    padding: 0.26rem 0.5rem;
    padding-inline-start: calc(0.5rem + var(--outline-indent));
    color: var(--fg-2);
    font-size: var(--fs-md);
    line-height: 1.4;
    text-decoration: none;
  }
  .outline a.major {
    color: var(--fg-0);
    font-weight: 600;
  }
  .outline a:hover,
  .outline a:focus-visible {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .outline a:focus-visible {
    outline: 1px solid var(--focus);
    outline-offset: -1px;
  }
  .document {
    min-width: 0;
    max-inline-size: 88ch;
  }
  .h,
  .footnotes li {
    scroll-margin-block-start: 0.65rem;
  }
  details {
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    margin-block: 0.5rem;
  }
  summary {
    cursor: pointer;
    padding: 0.45rem 0.7rem;
    background: var(--bg-1);
  }
  .details-body {
    padding: 0.65rem 0.8rem;
  }
  .footnotes {
    border-top: 1px solid var(--line-1);
    margin-top: 1rem;
    padding-top: 0.45rem;
  }
  .footnotes ol {
    padding-inline-start: 1.6rem;
    margin: 0.35rem 0;
  }
  @container notes (max-width: 38rem) {
    .with-outline {
      grid-template-columns: 1fr;
      gap: 0.75rem;
    }
    .outline {
      position: static;
      max-height: 11rem;
      border-inline-end: 0;
      border-bottom: 1px solid var(--line-1);
      padding: 0 0 0.5rem;
    }
  }
</style>
