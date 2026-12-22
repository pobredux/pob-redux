<script lang="ts" module>
  const loadedUrls = new Set<string>();
</script>

<script lang="ts">
  import type { Tooltip } from "$lib/engine.svelte";
  import { cachedItemArtUrl, itemArtUrl } from "$lib/item-art";

  let { item, fallback = "", supportGem = false }: { item: NonNullable<Tooltip["itemArt"]>; fallback?: string; supportGem?: boolean } = $props();
  let asyncSrc = $state<string | null>(null);
  let loadedFor = $state<string | null>(null);
  let failedFor = $state<string | null>(null);
  const cached = $derived(cachedItemArtUrl(item, supportGem));
  const src = $derived(cached !== undefined ? cached : asyncSrc);
  const loaded = $derived(!!src && failedFor !== src && (loadedFor === src || loadedUrls.has(src)));
  $effect(() => {
    if (cached !== undefined) {
      asyncSrc = null;
      return;
    }
    let live = true;
    asyncSrc = null;
    itemArtUrl(item, supportGem)
      .then((url) => { if (live) asyncSrc = url; })
      .catch(() => {});
    return () => { live = false; };
  });
</script>

{#if src}
  {#key src}
    <img
      src={src}
      alt=""
      decoding="sync"
      class={{ loaded }}
      onload={() => {
        loadedUrls.add(src);
        failedFor = null;
        loadedFor = src;
      }}
      onerror={() => {
        loadedUrls.delete(src);
        loadedFor = null;
        failedFor = src;
      }}
    />
  {/key}
{/if}
{#if !loaded}<span class="fallback">{fallback}</span>{/if}

<style>
  img { display: none; width: 100%; height: 100%; object-fit: contain; }
  img.loaded { display: block; }
  .fallback { font-size: clamp(9px, 26cqi, var(--fs-2xs)); line-height: 1.25; color: var(--fg-2); overflow-wrap: anywhere; }
</style>
