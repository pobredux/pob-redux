<script lang="ts">
  import { engine, type CustomModBlock } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { scrollHint } from "$lib/scroll-hint";
  import { modSourceText } from "$lib/engine-text";
  import PobText from "$lib/components/PobText.svelte";
  import { m } from "$lib/paraglide/messages";
  import { configData as data } from "./data.svelte";

  let browser = $state<number | null>(null);
  let browserMods = $state<{ text: string; sources: string[] }[] | null>(null);
  let browserQuery = $state("");

  function badLines(b: CustomModBlock) {
    return b.lines.filter((l) => l.status === "none" || l.status === "partial");
  }

  async function openBrowser(blockIndex: number) {
    browser = blockIndex;
    browserQuery = "";
    if (!browserMods) {
      try {
        browserMods = (await engine.customModBrowser()).mods;
      } catch {
        browserMods = [];
      }
    }
  }

  const browserList = $derived.by(() => {
    if (!browserMods) return [];
    const words = browserQuery.trim().toLowerCase().split(/\s+/).filter(Boolean);
    if (!words.length) return browserMods.slice(0, 200);
    return browserMods
      .filter((mod) => {
        const t = `${mod.text} ${gameLocale.statLine(mod.text)}`.toLowerCase();
        return words.every((w) => t.includes(w));
      })
      .slice(0, 200);
  });

  function addModFromBrowser(text: string) {
    if (browser == null) return;
    const block = data.customBlocks.find((b) => b.index === browser);
    if (!block) return;
    const joined = block.text && !block.text.endsWith("\n") ? block.text + "\n" + text : (block.text ?? "") + text;
    build.run(() => engine.setCustomModBlock(block.index, { text: joined }));
  }
</script>

<div class="blocks">
  {#each data.customBlocks as b (b.index)}
    <div class={["block", { off: !b.enabled }]}>
      <div class="bhead">
        <input
          type="checkbox"
          checked={b.enabled}
          title={m.config_block_enable()}
          onchange={(e) => build.run(() => engine.setCustomModBlock(b.index, { enabled: (e.target as HTMLInputElement).checked }))}
        />
        <input
          class="input btitle"
          value={b.title ?? ""}
          placeholder={m.config_block_name()}
          onchange={(e) => build.run(() => engine.setCustomModBlock(b.index, { title: (e.target as HTMLInputElement).value }))}
        />
        <button class="btn sm ghost" onclick={() => openBrowser(b.index)} title={m.config_browse_title()}>{m.config_browse()}</button>
        <button class="btn sm ghost" disabled={data.customBlocks.length <= 1 && !b.text} onclick={() => build.run(() => engine.deleteCustomModBlock(b.index))}>{m.common_delete()}</button>
      </div>
      <textarea
        class="bmods mono"
        rows={Math.max(3, b.lines.length + 1)}
        value={b.text}
        placeholder={m.config_mods_placeholder()}
        spellcheck="false"
        onchange={(e) => build.run(() => engine.setCustomModBlock(b.index, { text: (e.target as HTMLTextAreaElement).value }))}
      ></textarea>
      {#if badLines(b).length}
        <div class="bstatus">
          {#each badLines(b) as l}
            <div class={["bline", { partial: l.status === "partial" }]}>
              <span class="mark">{l.status === "partial" ? "~" : "✕"}</span>
              <span class="mono"><PobText text={l.text.trim()} /></span>
              <span class="dim">{l.status === "partial" ? m.config_line_partial() : m.config_line_unknown()}</span>
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {/each}
  <button class="btn sm ghost addblock" onclick={() => build.run(() => engine.addCustomModBlock())}>{m.config_add_block()}</button>
</div>

{#if browser != null}
  <div class="overlay" role="presentation" onclick={() => (browser = null)} onkeydown={(e) => e.key === "Escape" && (browser = null)}>
    <div class="modal" role="dialog" aria-label={m.config_browser_title()} tabindex="-1" onclick={(e) => e.stopPropagation()} onkeydown={(e) => e.key === "Escape" && (browser = null)}>
      <div class="mhead">
        <span class="label">{m.config_browser_title()}</span>
        <button class="btn sm ghost" onclick={() => (browser = null)}>{m.common_close()}</button>
      </div>
      <!-- svelte-ignore a11y_autofocus -->
      <input class="input msearch" placeholder={m.config_browser_search()} bind:value={browserQuery} autofocus />
      <div class="mlist scroll-hint" {@attach scrollHint}>
        {#if !browserMods}
          <div class="dim small pad">{m.common_loading()}</div>
        {:else if !browserList.length}
          <div class="dim small pad">{m.config_browser_none()}</div>
        {:else}
          {#each browserList as mod}
            <button class="mrow" title={mod.sources.map(modSourceText).join(", ")} onclick={() => addModFromBrowser(mod.text)}>{gameLocale.statLine(mod.text)}</button>
          {/each}
          {#if browserMods.length > browserList.length && !browserQuery.trim()}
            <div class="dim small pad">{m.config_browser_more({ count: browserMods.length - browserList.length })}</div>
          {/if}
        {/if}
      </div>
    </div>
  </div>
{/if}

<style>
  .blocks {
    display: flex;
    flex-wrap: wrap;
    gap: 10px;
    padding: 10px 12px;
    align-items: flex-start;
  }
  .block {
    width: 380px;
    background: var(--bg-0);
    border: 1px solid var(--line-0);
    border-radius: var(--r-2);
    padding: 8px;
    display: flex;
    flex-direction: column;
    gap: 6px;
  }
  .block.off {
    opacity: 0.55;
  }
  .bhead {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .btitle {
    flex: 1;
    height: 22px;
    font-size: var(--fs-xs);
  }
  .bmods {
    background: var(--bg-0);
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    color: var(--fg-0);
    font-size: var(--fs-xs);
    line-height: 1.5;
    padding: 6px 8px;
    resize: vertical;
    min-height: 60px;
  }
  .bmods:focus {
    outline: none;
    border-color: var(--focus);
  }
  .bstatus {
    display: flex;
    flex-direction: column;
    gap: 2px;
    font-size: var(--fs-xs);
  }
  .bline {
    display: flex;
    gap: 6px;
    align-items: baseline;
    color: var(--bad);
  }
  .bline.partial {
    color: var(--warn);
  }
  .bline .mark {
    width: 10px;
    text-align: center;
  }
  .bline .dim {
    margin-left: auto;
  }
  .addblock {
    align-self: flex-start;
  }
  .small {
    font-size: var(--fs-xs);
  }
  input[type="checkbox"] {
    accent-color: var(--fg-0);
  }
  .overlay {
    position: fixed;
    inset: 0;
    background: var(--backdrop);
    display: flex;
    align-items: center;
    justify-content: center;
    z-index: 100;
  }
  .modal {
    width: 640px;
    max-width: 90vw;
    max-height: 78vh;
    display: flex;
    flex-direction: column;
    background: var(--bg-1);
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    box-shadow: var(--shadow-modal);
  }
  .mhead {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 12px;
    border-bottom: 1px solid var(--line-0);
  }
  .mhead .btn {
    margin-left: auto;
  }
  .msearch {
    margin: 10px 12px 0;
  }
  .mlist {
    flex: 1;
    overflow-y: auto;
    display: flex;
    flex-direction: column;
    padding: 8px 6px 10px;
  }
  .mrow {
    appearance: none;
    border: 0;
    background: none;
    text-align: left;
    padding: 3px 8px;
    font-size: var(--fs-xs);
    color: var(--c-magic);
    cursor: var(--cursor-pointer, pointer);
    border-radius: 3px;
    white-space: normal;
  }
  .mrow:hover {
    background: var(--bg-active);
    color: var(--fg-0);
  }
  .pad {
    padding: 6px 10px;
  }
</style>
