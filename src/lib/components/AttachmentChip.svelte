<script lang="ts">
  import Icon from "$lib/components/Icon.svelte";
  import { readAttachment, type Attachment, type ThreadRef } from "$lib/ai/attachments";
  import { m } from "$lib/paraglide/messages";

  let { file, thread, onremove }: { file: Attachment; thread: ThreadRef; onremove?: () => void } = $props();

  const picture = $derived(file.kind === "image" ? readAttachment(thread, file.file).then((data) => `data:${file.mime};base64,${data}`) : null);
</script>

<span class={["chip", file.kind]} title={file.name}>
  {#if picture}
    {#await picture}
      <span class="ph"></span>
    {:then src}
      <img {src} alt={file.name} />
    {:catch}
      <span class="missing">{m.chat_attach_missing()}</span>
    {/await}
  {:else}
    <Icon name="file-text" size={14} />
    <span class="fname">{file.name}</span>
  {/if}
  {#if onremove}
    <button class="rm" onclick={onremove} title={m.chat_attach_remove({ name: file.name })} aria-label={m.chat_attach_remove({ name: file.name })}><Icon name="x" size={10} /></button>
  {/if}
</span>

<style>
  .chip {
    position: relative;
    display: inline-flex;
    align-items: center;
    gap: 5px;
    max-width: 200px;
    height: 48px;
    box-sizing: border-box;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    background: var(--bg-1);
    color: var(--fg-1);
    font-size: var(--fs-xs);
  }
  .chip.text {
    height: 28px;
    padding: 0 8px;
  }
  .chip.text:has(.rm) {
    padding-right: 26px;
  }
  img {
    height: 100%;
    max-width: 120px;
    object-fit: cover;
    border-radius: inherit;
  }
  .ph {
    width: 64px;
  }
  .missing {
    padding: 0 8px;
    color: var(--fg-3);
  }
  .fname {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .rm {
    position: absolute;
    top: 3px;
    right: 3px;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    border: 1px solid var(--line-2);
    border-radius: 50%;
    background: var(--bg-3);
    color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  .rm:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
</style>
