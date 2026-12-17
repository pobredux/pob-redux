<script module lang="ts">
  export type Option = {
    key: string;
    label: string;
    detail?: string;
    art?: Promise<string | null> | null;
    src?: string;
    tag?: string;
    checked: boolean;
    dim?: boolean;
    onpick: () => void;
  };
</script>

<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import Img from "./Img.svelte";

  let { title, options }: { title?: string; options: Option[] } = $props();
</script>

{#if title}<h3>{title}</h3>{/if}
<ul class="choice">
  {#each options as o (o.key)}
    <li>
      <button type="button" class:on={o.checked} class:dim={o.dim} aria-pressed={o.checked} onclick={o.onpick}>
        {#if o.src}
          <img class="art" src={o.src} alt="" />
        {:else if o.art !== undefined}
          <Img class="art" src={o.art} />
        {/if}
        <span class="what">
          <span class="label">{o.label}{#if o.tag}<span class="tag">{o.tag}</span>{/if}</span>
          {#if o.detail}<span class="detail">{o.detail}</span>{/if}
        </span>
        <span class="mark" aria-hidden="true">{#if o.checked}<Icon name="check" size={18} />{/if}</span>
      </button>
    </li>
  {/each}
</ul>

<style>
  h3 {
    margin: 18px 0 6px;
    font-size: 13px;
    font-weight: 600;
    color: var(--fg-2);
  }
  h3:first-child {
    margin-top: 4px;
  }
  .choice {
    list-style: none;
    margin: 0;
    padding: 0;
    border: 1px solid var(--line-1);
    border-radius: 8px;
    overflow: hidden;
  }
  li + li {
    border-top: 1px solid var(--line-0);
  }
  button {
    display: flex;
    align-items: center;
    gap: 12px;
    width: 100%;
    min-height: 52px;
    padding: 6px 12px;
    border: 0;
    background: none;
    color: var(--fg-1);
    font: inherit;
    text-align: left;
  }
  button.on {
    background: var(--bg-2);
    color: var(--fg-0);
  }
  button.dim .what {
    opacity: var(--fade-off);
  }
  :global(.choice .art) {
    width: 32px;
    height: 32px;
    flex: none;
    border-radius: 4px;
    background: var(--bg-2);
    object-fit: contain;
  }
  .what {
    display: flex;
    flex-direction: column;
    gap: 1px;
    flex: 1;
    min-width: 0;
  }
  .label {
    font-size: 15px;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .tag {
    margin-left: 8px;
    padding: 0 6px;
    border: 1px solid var(--line-2);
    border-radius: 4px;
    font-size: 11px;
    line-height: 16px;
    color: var(--fg-2);
    vertical-align: 1px;
  }
  .detail {
    font-size: 13px;
    color: var(--fg-3);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .mark {
    width: 18px;
    flex: none;
    display: flex;
    color: var(--fg-0);
  }
</style>
