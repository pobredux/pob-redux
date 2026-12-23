<script lang="ts">
  import { effectOf, gameColour, previewStyle, SHAPE_PATHS, type Beam, type Look, type MapIcon } from "./loot-filter";

  let { look, text, hidden = false }: { look: Look; text: string; hidden?: boolean } = $props();
  const beam = $derived(effectOf<Beam>(look.beam));
  const icon = $derived(effectOf<MapIcon>(look.icon));
</script>

<div class={["ground scope-dark", { hidden }]} aria-hidden="true">
  {#if beam && !hidden}
    <span class={["beam", { temporary: beam.temporary }]} style:--beam={gameColour(beam.colour)}></span>
  {/if}
  <span class="drop" style={previewStyle(look, true)}>{text}</span>
  {#if icon && !hidden}
    <span class="minimap">
      <svg viewBox="0 0 24 24" width={20 - icon.size * 5} height={20 - icon.size * 5} style:color={gameColour(icon.colour)}>
        <path d={SHAPE_PATHS[icon.shape]} fill="currentColor" stroke="rgb(0 0 0 / 0.6)" stroke-width="1.2" />
      </svg>
    </span>
  {/if}
</div>

<style>
  .ground {
    position: relative;
    min-height: 168px;
    padding: 64px 16px 22px;
    display: flex;
    align-items: flex-end;
    justify-content: center;
    overflow: hidden;
    border: 1px solid var(--line-1);
    border-radius: var(--r-2);
    background:
      radial-gradient(ellipse 70% 60% at 50% 62%, color-mix(in oklab, var(--fg-0) 5%, transparent), transparent 70%),
      var(--bg-0);
  }
  .drop {
    position: relative;
    z-index: 1;
    max-width: 100%;
    font-family: "Fontin SmallCaps", var(--font-ui);
    line-height: 1.15;
    text-align: center;
    overflow-wrap: anywhere;
  }
  .hidden .drop {
    opacity: 0.25;
    filter: grayscale(0.7);
  }
  .beam {
    position: absolute;
    left: calc(50% - 3px);
    top: 0;
    bottom: 40px;
    width: 6px;
    border-radius: 3px;
    background: linear-gradient(to top, var(--beam), transparent);
    box-shadow: 0 0 18px 2px color-mix(in oklab, var(--beam) 55%, transparent);
  }
  .beam.temporary {
    opacity: 0.45;
  }
  .minimap {
    position: absolute;
    right: 10px;
    top: 10px;
    display: grid;
    place-items: center;
    width: 32px;
    height: 32px;
    border: 1px solid var(--line-1);
    border-radius: 50%;
    background: color-mix(in oklab, var(--bg-2) 70%, transparent);
  }
</style>
