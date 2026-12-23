<script lang="ts">
  import { m } from "$lib/paraglide/messages";
  import Icon from "$lib/components/Icon.svelte";
  import Kbd from "$lib/components/Kbd.svelte";

  let { value = $bindable(), hint = true, onclear }: { value: string; hint?: boolean; onclear?: () => void } = $props();

  function clear(e: MouseEvent & { currentTarget: HTMLButtonElement }) {
    const input = e.currentTarget.parentElement?.querySelector("input");
    value = "";
    input?.focus();
    onclear?.();
  }
</script>

{#if value}
  <button type="button" class="clear" title={m.common_clear()} aria-label={m.common_clear()} onmousedown={(e) => e.preventDefault()} onclick={clear}><Icon name="x" size={12} /></button>
{:else if hint}
  <Kbd keys="Mod+F" hint />
{/if}

<style>
  .clear {
    position: absolute;
    top: 50%;
    right: 3px;
    display: grid;
    place-items: center;
    width: 20px;
    height: 20px;
    padding: 0;
    transform: translateY(-50%);
    border: 0;
    border-radius: var(--r-1);
    background: none;
    color: var(--fg-2);
    cursor: var(--cursor-pointer, pointer);
  }
  .clear:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .clear:focus-visible {
    outline: 1px solid var(--focus);
  }
</style>
