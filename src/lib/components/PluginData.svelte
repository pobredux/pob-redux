<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import { plugins } from "$lib/state/plugins.svelte";

  let { id }: { id: string } = $props();

  const s = $derived(plugins.data(id));
  const mb = (n: number) => (n / 1048576).toFixed(1);
</script>

<div class="wait" role="status">
  {#if s?.state === "failed"}
    <p>{m.plugin_data_failed({ error: s.error ?? "" })}</p>
    <button class="btn sm" onclick={() => void plugins.retry(id)}>{m.download_retry()}</button>
  {:else if s?.state === "downloading"}
    <p class="num">{m.plugin_data_downloading({ done: mb(s.done), total: mb(s.total) })}</p>
    <div class="track"><div class="fill" style:width="{s.total ? (s.done / s.total) * 100 : 0}%"></div></div>
  {:else}
    <p class="dim">{m.plugin_data_checking()}</p>
  {/if}
</div>

<style>
  .wait {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 10px;
    height: 100%;
    padding: 24px;
    text-align: center;
  }
  p {
    margin: 0;
    max-width: 480px;
  }
  .dim {
    color: var(--fg-2);
  }
  .track {
    width: 200px;
    height: 4px;
    border-radius: 2px;
    background: var(--bg-3);
    overflow: hidden;
  }
  .fill {
    height: 100%;
    background: var(--focus);
    transition: width 120ms linear;
  }
</style>
