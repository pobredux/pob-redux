<script lang="ts">
  import { fade } from "svelte/transition";
  import { build } from "$lib/state/build.svelte";
  import Icon from "$lib/components/Icon.svelte";
  import { m } from "$lib/paraglide/messages";

  let heldFor = $state<string | null>(null);

  const readingTime = (text: string) => Math.min(20_000, Math.max(6_000, 2_000 + text.split(/\s+/).length * 300));

  $effect(() => {
    const error = build.error;
    if (!error || heldFor === error) return;
    const timer = setTimeout(() => {
      if (build.error === error) build.clearError();
    }, readingTime(error));
    return () => clearTimeout(timer);
  });

  const hold = () => (heldFor = build.error);
  const release = () => (heldFor = null);
</script>

{#if build.error}
  <div
    class="toast error"
    role="alert"
    transition:fade={{ duration: 150 }}
    onpointerenter={hold}
    onpointerleave={release}
    onfocusin={hold}
    onfocusout={release}
  >
    <p class="text">{build.error}</p>
    <button class="toast-close" aria-label={m.status_dismiss()} title={m.status_dismiss()} onclick={() => build.clearError()}>
      <Icon name="x" size={12} />
    </button>
  </div>
{/if}

<style>
  .error {
    grid-template-columns: 1fr auto;
    align-items: start;
    border-color: color-mix(in oklab, var(--bad) 55%, var(--line-1));
  }
  .text {
    margin: 0;
    max-height: 40vh;
    overflow: auto;
    color: var(--fg-0);
    white-space: pre-wrap;
    overflow-wrap: anywhere;
    user-select: text;
  }
</style>
