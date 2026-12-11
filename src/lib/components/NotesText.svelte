<script lang="ts">
  import { isNumeric, shortUrl, tradeLeague } from "$lib/ai/markdown";
  import { openUrl } from "$lib/engine.svelte";
  import { parseNotes, type NoteSpan } from "$lib/notes";
  import { m } from "$lib/paraglide/messages";
  import { tradeWindow } from "$lib/state/trade.svelte";

  let { text }: { text: string } = $props();
  const blocks = $derived(parseNotes(text));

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
</script>

{#snippet spans(list: NoteSpan[])}{#each list as s, i (i)}{#if s.kind === "link"}<a href={s.href} title={s.href} onclick={(e) => follow(e, s.href)} onauxclick={(e) => e.preventDefault()}>{label(s.text, s.href)}</a>{:else if s.kind === "bold"}<b style:color={s.color}>{s.text}</b>{:else if s.kind === "code"}<code style:color={s.color}>{s.text}</code>{:else}<span style:color={s.color}>{s.text}</span>{/if}{/each}{/snippet}

<div class="nt">
  {#each blocks as b, i (i)}
    {#if b.kind === "line"}
      <div class="ln">{#if b.spans.length}{@render spans(b.spans)}{:else}<br />{/if}</div>
    {:else if b.kind === "h"}
      <svelte:element this={`h${b.level}`} class="h l{b.level}">{@render spans(b.spans)}</svelte:element>
    {:else if b.kind === "list"}
      <ul>
        {#each b.items as item, j (j)}
          <li style:margin-left="{item.depth * 2}ch"><span class="mk">{item.marker}</span><span class="li">{@render spans(item.spans)}</span></li>
        {/each}
      </ul>
    {:else if b.kind === "table"}
      <div class="twrap">
        <table>
          <thead>
            <tr>{#each b.head as c, j (j)}<th class:n={isNumeric(c)}>{@render spans(c)}</th>{/each}</tr>
          </thead>
          <tbody>
            {#each b.rows as row, r (r)}
              <tr>{#each row as c, j (j)}<td class:n={isNumeric(c)}>{@render spans(c)}</td>{/each}</tr>
            {/each}
          </tbody>
        </table>
      </div>
    {:else if b.kind === "pre"}
      <pre>{b.text}</pre>
    {:else}
      <div class="rule" role="separator"></div>
    {/if}
  {/each}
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
    font-size: var(--fs-xl);
    line-height: 1.3;
  }
  .h.l2 {
    font-size: var(--fs-lg);
  }
  .h.l3 {
    font-size: var(--fs-md);
  }
  ul {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  li {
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
</style>
