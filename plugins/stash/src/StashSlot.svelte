<script lang="ts">
  import { itemArtUrl, m, type Game } from "$lib/plugin-api";

  interface Props {
    game: Game;
    name: string;
    qty: number;
    highlighted?: boolean;
    dimmedBySearch?: boolean;
    style?: string;
    onAdjust: (name: string, delta: number) => void;
    onSetQty: (name: string, qty: number) => void;
    onHover: (name: string | null, rect: DOMRect | null) => void;
  }

  let {
    game,
    name,
    qty,
    highlighted = false,
    dimmedBySearch = false,
    style = "",
    onAdjust,
    onSetQty,
    onHover,
  }: Props = $props();

  let slotEl = $state<HTMLDivElement | null>(null);
  let hitEl = $state<HTMLButtonElement | null>(null);
  let inputEl = $state<HTMLInputElement | null>(null);
  let editing = $state(false);
  let draft = $state("");
  let artUrl = $state<string | null>(null);
  let imgFailed = $state(false);

  $effect(() => {
    const itemName = name;
    const g = game;
    imgFailed = false;
    let alive = true;
    void itemArtUrl({ game: g, name: null, baseName: itemName, rarity: "NORMAL" }).then((u) => {
      if (alive) artUrl = u;
    });
    return () => {
      alive = false;
    };
  });

  function openEdit() {
    onHover(null, null);
    draft = qty > 0 ? String(qty) : "";
    editing = true;
    requestAnimationFrame(() => {
      inputEl?.focus();
      inputEl?.select();
    });
  }

  function commitEdit() {
    if (!editing) return;
    editing = false;
    const trimmed = String(draft ?? "").trim();
    if (trimmed === "") {
      if (qty !== 0) onSetQty(name, 0);
      return;
    }
    const parsed = Math.max(0, Math.min(999_999, Math.floor(Number(trimmed) || 0)));
    if (parsed !== qty) onSetQty(name, parsed);
  }

  function handleClick(e: MouseEvent) {
    if (editing || e.button !== 0) return;
    hitEl?.focus();
    onAdjust(name, e.shiftKey ? 10 : 1);
  }

  function handleContext(e: MouseEvent) {
    e.preventDefault();
    hitEl?.focus();
    if (editing || qty <= 0) return;
    onAdjust(name, e.shiftKey ? -10 : -1);
  }

  function handleMouseDown(e: MouseEvent) {
    if (e.button === 1) {
      e.preventDefault();
      openEdit();
    }
  }

  function handleWheel(e: WheelEvent) {
    if (editing || document.activeElement !== hitEl) return;
    e.preventDefault();
    const step = (e.deltaY < 0 ? 1 : -1) * (e.shiftKey ? 10 : 1);
    if (step < 0 && qty === 0) return;
    onAdjust(name, step);
  }

  function initials(label: string): string {
    const cleaned = label
      .replace(/^(Lesser|Greater|Perfect|Ancient|Refined|Diluted|Potent|Concentrated)\s+/i, "")
      .replace(/^(Orb|Essence|Omen|Soul Core|Liquid)\s+of\s+(the\s+)?/i, "");
    const parts = cleaned.split(/\s+/).filter(Boolean);
    if (parts.length === 0) return "?";
    if (parts.length === 1) return parts[0].slice(0, 2).toUpperCase();
    return (parts[0][0] + parts[1][0]).toUpperCase();
  }

  const owned = $derived(qty > 0);
</script>

<div
  bind:this={slotEl}
  {style}
  role="group"
  class={["slot", { owned, highlighted, "dimmed-search": dimmedBySearch }]}
  onmouseenter={() => {
    if (!editing && slotEl) onHover(name, slotEl.getBoundingClientRect());
  }}
  onmouseleave={() => onHover(null, null)}
>
  <button
    bind:this={hitEl}
    type="button"
    aria-label={`${name}: ${qty}`}
    class="slot-hit"
    onclick={handleClick}
    oncontextmenu={handleContext}
    onmousedown={handleMouseDown}
    onwheel={handleWheel}
    onkeydown={(e) => {
      if (editing) return;
      if (e.key === "Enter" || e.key === " ") {
        e.preventDefault();
        openEdit();
      } else if (e.key === "+" || e.key === "=" || e.key === "ArrowUp") {
        e.preventDefault();
        onAdjust(name, e.shiftKey ? 10 : 1);
      } else if (e.key === "-" || e.key === "ArrowDown") {
        e.preventDefault();
        if (qty > 0) onAdjust(name, e.shiftKey ? -10 : -1);
      }
    }}
  >
    {#if artUrl && !imgFailed}
      <img
        src={artUrl}
        alt={name}
        draggable="false"
        loading="lazy"
        class={["art", { "art-dim": !owned }]}
        onerror={() => {
          imgFailed = true;
        }}
      />
    {:else}
      <span class={["fallback", { "art-dim": !owned }]}>{initials(name)}</span>
    {/if}
  </button>

  {#if editing}
    <input
      bind:this={inputEl}
      type="text"
      inputmode="numeric"
      bind:value={draft}
      class="qty-input"
      onclick={(e) => e.stopPropagation()}
      onmousedown={(e) => e.stopPropagation()}
      onblur={commitEdit}
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === "Enter") {
          e.preventDefault();
          commitEdit();
        }
        if (e.key === "Escape") editing = false;
      }}
    />
  {:else}
    <button
      type="button"
      class={["qty-badge", { "qty-zero": !owned }]}
      title={m.stash_qty_title()}
      onclick={openEdit}
    >
      {owned ? qty : "0"}
    </button>
  {/if}
</div>

<style>
  .slot {
    position: absolute;
    display: flex;
    align-items: center;
    justify-content: center;
    border-radius: var(--r-1, 4px);
    border: 1px solid var(--line-0);
    background: var(--bg-2);
    user-select: none;
    transition: border-color 0.12s, background 0.12s, opacity 0.12s;
  }

  .slot-hit {
    width: 100%;
    height: 100%;
    padding: 0;
    border: 0;
    background: transparent;
    display: flex;
    align-items: center;
    justify-content: center;
    cursor: pointer;
    color: inherit;
  }

  .slot:hover {
    border-color: var(--line-2);
    background: var(--bg-hover);
  }

  .slot.owned {
    border-color: color-mix(in srgb, var(--warn, #e5b567) 55%, var(--line-1));
    background: color-mix(in srgb, var(--bg-1) 88%, var(--warn, #e5b567) 12%);
  }

  .slot.highlighted {
    border-color: var(--focus);
    box-shadow: 0 0 0 1px var(--focus), 0 0 10px color-mix(in srgb, var(--focus) 45%, transparent);
  }

  .slot.dimmed-search {
    opacity: 0.2;
  }

  .qty-badge {
    position: absolute;
    top: 2px;
    left: 2px;
    z-index: 2;
    min-width: 24px;
    padding: 2px 5px;
    border-radius: 3px;
    border: 1px solid rgba(255, 255, 255, 0.16);
    background: rgba(0, 0, 0, 0.85);
    color: #fff;
    font-family: var(--font-mono);
    font-size: 13px;
    font-weight: 700;
    line-height: 1;
    cursor: pointer;
  }

  .qty-badge:hover {
    background: var(--focus);
    color: #000;
    border-color: var(--focus);
  }

  .qty-badge.qty-zero {
    opacity: 0;
    color: var(--fg-2);
    background: var(--bg-1);
    border-color: var(--line-1);
  }

  .slot:hover .qty-badge.qty-zero {
    opacity: 1;
  }

  .qty-input {
    position: absolute;
    top: 2px;
    left: 2px;
    right: 2px;
    z-index: 5;
    padding: 2px 4px;
    border-radius: 3px;
    border: 1px solid var(--focus);
    background: var(--bg-0);
    color: var(--fg-0);
    font-family: var(--font-mono);
    font-size: 13px;
    font-weight: 700;
    text-align: center;
    outline: none;
  }

  .art {
    max-width: 82%;
    max-height: 82%;
    object-fit: contain;
    pointer-events: none;
    transition: opacity 0.12s, filter 0.12s;
  }

  .art-dim {
    opacity: 0.28;
    filter: grayscale(75%) brightness(0.8);
  }

  .fallback {
    font-size: 11px;
    font-weight: 600;
    color: var(--fg-2);
    pointer-events: none;
  }
</style>
