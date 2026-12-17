<script lang="ts">
  import type { Snippet } from "svelte";

  let { open = $bindable(false), title, children }: { open?: boolean; title: string; children: Snippet } = $props();

  let dlg = $state<HTMLDialogElement | null>(null);
  const id = `sheet-${Math.random().toString(36).slice(2, 8)}`;

  $effect(() => {
    if (!dlg) return;
    if (open && !dlg.open) {
      dlg.showModal();
      dlg.focus();
    }
    else if (!open && dlg.open) dlg.close();
  });
</script>

<dialog bind:this={dlg} tabindex="-1" aria-labelledby={id} onclose={() => (open = false)} onclick={(e) => e.target === dlg && (open = false)}>
  <header>
    <h2 {id}>{title}</h2>
    <button type="button" onclick={() => (open = false)}>Done</button>
  </header>
  <div class="body">
    {#if open}{@render children()}{/if}
  </div>
</dialog>

<style>
  dialog {
    margin: auto 0 0;
    padding: 0;
    width: 100%;
    max-width: 100%;
    max-height: 86dvh;
    border: 0;
    border-top: 1px solid var(--line-2);
    border-radius: 14px 14px 0 0;
    background: var(--bg-1);
    color: var(--fg-1);
    overscroll-behavior: contain;
  }
  dialog[open] {
    display: flex;
    flex-direction: column;
    animation: rise 180ms cubic-bezier(0.2, 0.8, 0.2, 1);
  }
  dialog:focus {
    outline: none;
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 6px 8px 6px 16px;
    border-bottom: 1px solid var(--line-0);
    flex: none;
  }
  h2 {
    margin: 0;
    font-size: 16px;
    font-weight: 600;
    color: var(--fg-0);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  header button {
    min-height: 44px;
    padding: 0 12px;
    border: 0;
    background: none;
    color: var(--fg-0);
    font: inherit;
    font-size: 15px;
    font-weight: 600;
  }
  .body {
    overflow-y: auto;
    padding: 12px 16px calc(16px + env(safe-area-inset-bottom));
  }
  @keyframes rise {
    from {
      transform: translateY(24px);
      opacity: 0;
    }
  }
  @media (prefers-reduced-motion: reduce) {
    dialog[open] {
      animation: none;
    }
  }
</style>
