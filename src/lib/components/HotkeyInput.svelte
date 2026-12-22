<script lang="ts">
  import { acceleratorToKbd, recordAccelerator } from "$lib/keys";
  import { m } from "$lib/paraglide/messages";
  import Icon from "./Icon.svelte";
  import Kbd from "./Kbd.svelte";

  let {
    value,
    defaultValue = null,
    label,
    onchange,
    capture = (e: KeyboardEvent) => recordAccelerator(e) ?? { error: m.hotkey_needs_mod() },
    format = acceleratorToKbd,
    compact = false,
  }: {
    value: string | null;
    defaultValue?: string | null;
    label: string;
    onchange: (next: string | null) => void;
    capture?: (e: KeyboardEvent) => string | { error: string } | null;
    format?: (value: string) => string;
    compact?: boolean;
  } = $props();

  let recording = $state(false);
  let problem = $state<string | null>(null);
  let buttonEl = $state<HTMLButtonElement | null>(null);

  function stop() {
    recording = false;
    problem = null;
  }

  $effect(() => {
    if (!recording) return;
    const onKey = (e: KeyboardEvent) => {
      e.preventDefault();
      e.stopPropagation();
      e.stopImmediatePropagation();
      if (e.key === "Escape") {
        stop();
        return;
      }
      if ((e.key === "Backspace" || e.key === "Delete") && !e.ctrlKey && !e.metaKey && !e.altKey && !e.shiftKey) {
        onchange(null);
        stop();
        return;
      }
      if (e.key === "Control" || e.key === "Shift" || e.key === "Alt" || e.key === "Meta" || e.key === "OS") {
        return;
      }
      const got = capture(e);
      if (got === null) return;
      if (typeof got === "string") {
        onchange(got);
        stop();
      } else {
        problem = got.error;
      }
    };
    const onDown = (e: PointerEvent) => {
      if (buttonEl && !buttonEl.contains(e.target as Node | null)) stop();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("pointerdown", onDown, true);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("pointerdown", onDown, true);
    };
  });
</script>

<div class={["hk", { compact }]}>
  <button
    type="button"
    class={["rec", { recording }]}
    bind:this={buttonEl}
    aria-label={label}
    aria-pressed={recording}
    onclick={() => {
      recording = !recording;
      problem = null;
    }}
  >
    {#if recording}
      <span class="prompt">{problem ?? m.hotkey_press()}</span>
    {:else if value}
      <Kbd keys={format(value)} />
    {:else}
      <span class="unset">{m.hotkey_unset()}</span>
    {/if}
  </button>
  {#if value && !compact}
    <button type="button" class="act" title={m.hotkey_clear()} aria-label={m.hotkey_clear()} onclick={() => { stop(); onchange(null); }}>
      <Icon name="x" size={12} />
    </button>
  {/if}
  {#if value !== defaultValue && !compact}
    <button type="button" class="act" title={m.hotkey_reset_one()} aria-label={m.hotkey_reset_one()} onclick={() => { stop(); onchange(defaultValue); }}>
      <Icon name="arrow-counter-clockwise" size={12} />
    </button>
  {/if}
</div>

<style>
  .hk {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    flex: none;
    min-width: calc(118px + 2 * (4px + 24px));
  }
  .hk.compact {
    min-width: 0;
  }
  .rec {
    appearance: none;
    min-width: 118px;
    height: 28px;
    padding: 0 10px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
    color: var(--fg-1);
    font: inherit;
    font-size: var(--fs-xs);
    cursor: var(--cursor-pointer, pointer);
  }
  .compact .rec {
    min-width: 36px;
    padding: 0 8px;
  }
  .rec:hover {
    border-color: var(--line-2);
    background: var(--bg-hover);
  }
  .rec.recording {
    border-color: var(--focus);
    background: color-mix(in srgb, var(--focus) 12%, var(--bg-0));
    color: var(--fg-0);
  }
  .prompt {
    color: var(--focus);
    white-space: nowrap;
  }
  .unset {
    color: var(--fg-3);
  }
  .act {
    appearance: none;
    width: 24px;
    height: 24px;
    padding: 0;
    display: grid;
    place-items: center;
    border: 1px solid transparent;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .act:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
    border-color: var(--line-0);
  }
</style>
