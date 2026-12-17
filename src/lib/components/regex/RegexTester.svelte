<script lang="ts">
  import { readText } from "@tauri-apps/plugin-clipboard-manager";
  import { explainItemRegexTest, type RegexTestReport } from "$lib/regex";
  import { scrollHint } from "$lib/scroll-hint";
  import { m } from "$lib/paraglide/messages";

  let {
    query,
    text = $bindable(""),
    explain = (q: string, t: string) => explainItemRegexTest(q, t),
    seed = null,
  }: {
    query: string;
    text?: string;
    explain?: (query: string, text: string) => RegexTestReport;
    seed?: { label: string; text: string } | null;
  } = $props();

  const report = $derived(query.trim() && text.trim() ? explain(query, text) : null);

  async function paste() {
    try {
      const clip = await readText();
      if (clip) text = clip;
    } catch {
      const clip = await navigator.clipboard?.readText().catch(() => "");
      if (clip) text = clip;
    }
  }
</script>

<div class="tester">
  <div class="tleft">
    <div class="tacts">
      <button type="button" class="btn xs" onclick={paste}>{m.regex_test_paste()}</button>
      {#if seed}
        <button type="button" class="btn xs" onclick={() => (text = seed.text)}>{seed.label}</button>
      {/if}
      {#if text}
        <button type="button" class="btn xs ghost" onclick={() => (text = "")}>{m.regex_test_clear()}</button>
      {/if}
    </div>
    <textarea class="textarea mono tbox" rows="6" bind:value={text} placeholder={m.regex_test_placeholder()}></textarea>
  </div>
  <div class="tright">
    {#if !report}
      <div class="dim small">{m.regex_test_empty()}</div>
    {:else}
      <div class="tstatus">
        <span class="verdict" class:ok={report.matched} class:no={!report.matched}>
          {report.matched ? m.regex_test_match() : m.regex_test_no_match()}
        </span>
        {#if report.augmentedCount > 0}
          <span class="dim tiny">{m.regex_test_simulated({ count: report.augmentedCount })}</span>
        {/if}
      </div>
      <div class="tblocks">
        {#each report.blocks as blk, bi (blk.raw + bi)}
          <span class="tblk mono" class:ok={blk.passed} class:no={!blk.passed}>
            {blk.passed ? "✓" : "✕"} {blk.raw}
          </span>
        {/each}
      </div>
      <div class="tlines scroll-hint" {@attach scrollHint}>
        {#each report.lines as line, li (li)}
          {#if line.text}
            <div class="tline mono" class:hit={line.matchedBy.length > 0 && line.excludedBy.length === 0} class:excl={line.excludedBy.length > 0}>
              {line.text}
            </div>
          {/if}
        {/each}
      </div>
    {/if}
  </div>
</div>

<style>
  .tester {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line-0);
    background: var(--bg-0);
    max-height: 210px;
  }
  .tleft,
  .tright {
    display: flex;
    flex-direction: column;
    gap: 6px;
    min-width: 0;
    min-height: 0;
  }
  .tacts {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .btn.xs {
    height: 22px;
    padding: 0 7px;
    font-size: var(--fs-xs);
  }
  .tbox {
    flex: 1;
    resize: none;
    font-size: 11px;
    line-height: 1.35;
    min-height: 120px;
  }
  .tstatus {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }
  .verdict {
    font-size: var(--fs-xs);
    font-weight: 600;
    padding: 1px 7px;
    border-radius: var(--r-1);
  }
  .verdict.ok {
    background: color-mix(in srgb, var(--ok) 18%, var(--bg-1));
    color: var(--ok);
    border: 1px solid color-mix(in srgb, var(--ok) 45%, transparent);
  }
  .verdict.no {
    background: color-mix(in srgb, var(--bad) 18%, var(--bg-1));
    color: var(--bad);
    border: 1px solid color-mix(in srgb, var(--bad) 45%, transparent);
  }
  .tiny {
    font-size: 10px;
  }
  .tblocks {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .tblk {
    font-size: 10px;
    padding: 1px 5px;
    border-radius: var(--r-1);
    border: 1px solid var(--line-1);
  }
  .tblk.ok {
    color: var(--ok);
    border-color: color-mix(in srgb, var(--ok) 40%, var(--line-1));
  }
  .tblk.no {
    color: var(--bad);
    border-color: color-mix(in srgb, var(--bad) 40%, var(--line-1));
  }
  .tlines {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    border: 1px solid var(--line-0);
    border-radius: var(--r-1);
    background: var(--bg-1);
    padding: 4px 6px;
  }
  .tline {
    font-size: 11px;
    line-height: 1.4;
    color: var(--fg-2);
    white-space: pre-wrap;
    word-break: break-word;
  }
  .tline.hit {
    color: var(--ok);
  }
  .tline.excl {
    color: var(--bad);
    text-decoration: line-through;
  }
</style>
