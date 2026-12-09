<script lang="ts">
  import { effectInitials } from "./format";

  let {
    label,
    art,
    count = null,
    debuff = false,
    charge = false,
  }: { label: string; art?: string; count?: number | null; debuff?: boolean; charge?: boolean } = $props();
</script>

<div
  class="effect"
  class:debuff
  class:charge
  class:named={!art && !charge}
  role={charge ? undefined : "listitem"}
  title={count != null ? `${label} (${count})` : label}
>
  {#if art}
    <img src={art} alt={label} />
  {:else if charge}
    <span class="sigil" aria-label={label}>{effectInitials(label)}</span>
  {:else}
    <span class="ename">{label}</span>
  {/if}
  {#if count != null}
    <span class="effectcount">{count}</span>
  {/if}
</div>

<style>
  .effect {
    --effect-accent: var(--ok);
    --effect-art-border: var(--ok);
    position: relative;
    flex: 0 0 48px;
    width: 48px;
    height: 48px;
    padding: 4px;
    border: 1px solid var(--line-2);
    border-radius: 3px;
    background: color-mix(in srgb, var(--effect-accent) 14%, var(--bg-3));
    box-shadow:
      inset 0 0 0 2px var(--bg-2),
      inset 0 0 7px var(--bg-0);
  }
  .effect.debuff {
    --effect-accent: var(--bad);
    --effect-art-border: var(--bad);
  }
  .effect.named {
    flex: 0 0 auto;
    width: auto;
    max-width: 160px;
    display: grid;
    place-items: center;
    padding: 0 10px;
  }
  .effect.charge {
    position: absolute;
    top: 55%;
    right: 14px;
    transform: translateY(-50%);
    border-color: var(--line-1);
    background: var(--bg-3);
  }
  .ename {
    display: -webkit-box;
    -webkit-box-orient: vertical;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    overflow: hidden;
    color: var(--fg-0);
    font-size: var(--fs-xs);
    font-weight: 500;
    line-height: 1.25;
    text-align: center;
  }
  img,
  .sigil {
    width: 100%;
    height: 100%;
    display: grid;
    place-items: center;
    border: 1px solid var(--effect-art-border);
    background: var(--bg-0);
  }
  img {
    display: block;
    object-fit: cover;
  }
  .sigil {
    color: var(--fg-0);
    font-size: var(--fs-xs);
    font-weight: 700;
    letter-spacing: 0.03em;
  }
  .effectcount {
    position: absolute;
    left: 50%;
    bottom: -8px;
    min-width: 18px;
    padding: 0 4px;
    transform: translateX(-50%);
    border: 1px solid var(--line-2);
    border-radius: 2px;
    background: var(--bg-0);
    color: var(--fg-0);
    font-size: 11px;
    font-weight: 700;
    line-height: 14px;
    text-align: center;
    box-shadow: 0 1px 2px var(--bg-0);
  }
</style>
