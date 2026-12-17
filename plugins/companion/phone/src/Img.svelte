<script lang="ts">
  let { src, alt = "", class: cls = "" }: { src: Promise<string | null> | null; alt?: string; class?: string } = $props();

  let url = $state<string | null>(null);
  $effect(() => {
    const p = src;
    let live = true;
    url = null;
    void p?.then((u) => live && (url = u));
    return () => (live = false);
  });
</script>

{#if url}
  <img class={cls} src={url} {alt} draggable="false" />
{:else}
  <span class="{cls} ph" aria-hidden="true"></span>
{/if}

<style>
  img {
    object-fit: contain;
  }
  .ph {
    display: block;
  }
</style>
