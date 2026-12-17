<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import Img from "./Img.svelte";

  let {
    art = null,
    src,
    title,
    detail,
    label,
    onclick,
  }: { art?: Promise<string | null> | null; src?: string; title: string; detail: string; label: string; onclick?: () => void } = $props();
</script>

<button type="button" class="pick" disabled={!onclick} aria-haspopup={onclick ? "dialog" : undefined} aria-label="{label}: {title}" {onclick}>
  {#if src}<img class="art" {src} alt="" />{:else}<Img class="art" src={art} />{/if}
  <span class="what">
    <span class="title">{title}</span>
    <span class="detail">{detail}</span>
  </span>
  {#if onclick}<Icon name="caret-up-down" size={16} />{/if}
</button>

<style>
  .pick {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 60px;
    padding: 8px 12px;
    border: 0;
    background: none;
    color: var(--fg-0);
    font: inherit;
    text-align: left;
  }
  .pick:disabled {
    cursor: default;
  }
  .pick :global(.art) {
    width: 40px;
    height: 40px;
    flex: none;
    border-radius: 6px;
    background: var(--bg-2);
    object-fit: contain;
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 2px;
    flex: 1;
    min-width: 0;
  }
  .title {
    font-size: 16px;
    font-weight: 600;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .detail {
    font-size: 13px;
    color: var(--fg-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .pick :global(svg) {
    flex: none;
    color: var(--fg-3);
  }
</style>
