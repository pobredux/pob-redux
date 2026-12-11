<script lang="ts">
  import { colourLabel, previewStyle, shapeLabel, type Look } from "./loot-filter";
  import { m } from "$lib/plugin-api";

  let { look, text, hidden = false }: { look: Look; text: string; hidden?: boolean } = $props();
  const beam = $derived(typeof look.beam === "object" ? look.beam : null);
  const icon = $derived(typeof look.icon === "object" ? look.icon : null);
  const sound = $derived(typeof look.sound === "object" ? look.sound : null);
  const shapes: Record<string, string> = {
    Circle: "M12 2a10 10 0 1 0 0 20 10 10 0 0 0 0-20Z",
    Diamond: "M12 1 23 12 12 23 1 12Z",
    Hexagon: "m6 2 12 0 6 10-6 10H6L0 12Z",
    Square: "M2 2h20v20H2Z",
    Star: "m12 1 3 7 8 1-6 6 2 8-7-4-7 4 2-8-6-6 8-1Z",
    Triangle: "m12 2 11 20H1Z",
    Cross: "M8 2h8v6h6v8h-6v6H8v-6H2V8h6Z",
    Moon: "M20 19A10 10 0 1 1 8 2a9 9 0 0 0 12 17Z",
    Raindrop: "M12 1C9 6 4 11 4 15a8 8 0 0 0 16 0C20 11 15 6 12 1Z",
    Kite: "M12 1 22 9 12 23 2 9Z",
    Pentagon: "m12 1 11 8-4 13H5L1 9Z",
    UpsideDownHouse: "M3 2h18v12l-9 9-9-9Z",
  };
</script>

<div class="preview">
  <div class="ground" class:hidden>
    {#if beam}
      <span
        class="beam"
        style:background={beam.colour.toLowerCase()}
        style:color={beam.colour.toLowerCase()}
        aria-hidden="true"
      ></span>
    {/if}
    <span class="drop" style={previewStyle(look, true)}>{text}</span>
    {#if icon}
      <svg
        viewBox="0 0 24 24"
        width={24 - icon.size * 4}
        height={24 - icon.size * 4}
        style:color={icon.colour.toLowerCase()}
        role="img"
        aria-label={`${m.loot_filter_icon()} · ${colourLabel(icon.colour)} ${shapeLabel(icon.shape)}`}
      >
        <path d={shapes[icon.shape]} fill="currentColor" />
      </svg>
    {/if}
  </div>
  <div class="effects">
    <span>{m.loot_filter_beam()} · {beam ? colourLabel(beam.colour) : m.loot_filter_none()}{beam?.temporary ? ` · ${m.loot_filter_temporary()}` : ""}</span>
    <span>{m.loot_filter_icon()} · {icon ? shapeLabel(icon.shape) : m.loot_filter_none()}</span>
    <span>{sound ? m.loot_filter_sound_summary({ id: String(sound.id), volume: String(sound.volume) }) : `${m.loot_filter_sound()} · ${m.loot_filter_none()}`}</span>
  </div>
</div>

<style>
  .ground {
    min-height: 96px;
    padding: 20px 12px;
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: radial-gradient(ellipse at 30% 70%, #34302055, transparent 60%),
      repeating-linear-gradient(28deg, #11130f 0 3px, #151710 4px 7px);
    position: relative;
    overflow: hidden;
  }
  .drop {
    font-family: Georgia, serif;
    line-height: 1.2;
    text-align: center;
    overflow-wrap: anywhere;
    max-width: 100%;
    z-index: 1;
  }
  .hidden .drop {
    opacity: 0.5;
    text-decoration: line-through;
  }
  .beam {
    position: absolute;
    width: 8px;
    height: 100%;
    top: 0;
    left: calc(50% - 4px);
    opacity: 0.6;
    box-shadow: 0 0 20px currentColor;
  }
  svg {
    flex: none;
    z-index: 1;
  }
  .effects {
    display: grid;
    gap: 4px;
    padding-top: 8px;
    color: var(--fg-3);
    font-size: var(--fs-xs);
  }
</style>
