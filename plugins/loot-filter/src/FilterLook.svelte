<script lang="ts">
  import {
    colourLabel, effectOf, gameColour, shapeLabel, SHAPE_PATHS,
    type Beam, type Colour, type Look, type MapIcon, type Sound,
  } from "./loot-filter";
  import { Icon, m } from "$lib/plugin-api";
  import { playSound } from "./sounds";

  type ColourField = "text" | "border" | "background";
  type Props = {
    look: Look;
    base?: Look;
    colours: string[];
    shapes: string[];
    onchange: (patch: Look) => void;
    onreset: () => void;
    disabled?: boolean;
  };

  let { look, base = {}, colours, shapes, onchange, onreset, disabled = false }: Props = $props();
  const colourFields = $derived<[ColourField, string][]>([
    ["text", m.loot_filter_text()],
    ["border", m.loot_filter_border()],
    ["background", m.loot_filter_background()],
  ]);
  const beam = $derived(effectOf<Beam>(look.beam === undefined || look.beam === null ? base.beam : look.beam));
  const icon = $derived(effectOf<MapIcon>(look.icon === undefined || look.icon === null ? base.icon : look.icon));
  const sound = $derived(effectOf<Sound>(look.sound === undefined || look.sound === null ? base.sound : look.sound));
  const lastBeam = $derived(beam ?? effectOf<Beam>(base.beam) ?? { colour: "White", temporary: false });
  const lastIcon = $derived(icon ?? effectOf<MapIcon>(base.icon) ?? { size: 1, colour: "White", shape: "Circle" });
  const lastSound = $derived(sound ?? effectOf<Sound>(base.sound) ?? { id: 1, volume: 100 });
  const size = $derived(look.font_size ?? base.font_size ?? 32);
  const changed = $derived(Object.values(look).some((value) => value != null));
  const iconSizes = $derived<[number, string][]>([[0, m.loot_filter_large()], [1, m.loot_filter_medium()], [2, m.loot_filter_small()]]);

  function colourOf(field: ColourField): Colour {
    return look[field] ?? base[field] ?? (field === "text" ? [200, 200, 200, 255] : [0, 0, 0, field === "border" ? 0 : 210]);
  }

  const hex = (colour: Colour) => "#" + colour.slice(0, 3).map((n) => n.toString(16).padStart(2, "0")).join("");
  const rgba = (colour: Colour) => `rgba(${colour[0]},${colour[1]},${colour[2]},${colour[3] / 255})`;

  function setColour(field: ColourField, value: string) {
    const alpha = colourOf(field)[3];
    onchange({ [field]: [1, 3, 5].map((at) => parseInt(value.slice(at, at + 2), 16)).concat(alpha === 0 ? 255 : alpha) as Colour });
  }

  function setSound(next: Sound) {
    onchange({ sound: next });
    playSound(next);
  }

  function setAlpha(field: ColourField, value: string) {
    const colour = [...colourOf(field)] as Colour;
    colour[3] = Number(value);
    onchange({ [field]: colour });
  }
</script>

{#snippet reset(on: boolean, clear: () => void)}
  <button class="reset" class:on type="button" title={m.loot_filter_reset()} aria-label={m.loot_filter_reset()} tabindex={on ? 0 : -1} onclick={clear}>
    <Icon name="arrow-counter-clockwise" size={12} />
  </button>
{/snippet}

{#snippet off(active: boolean, set: () => void)}
  <button class="btn sm off" class:on={active} type="button" aria-pressed={active} onclick={set}>{m.loot_filter_off()}</button>
{/snippet}

{#snippet dots(current: string | null, pick: (colour: string) => void)}
  <div class="dots" role="group">
    {#each colours as colour}
      <button
        class="dot"
        class:on={current === colour}
        type="button"
        style:--dot={gameColour(colour)}
        title={colourLabel(colour)}
        aria-label={colourLabel(colour)}
        aria-pressed={current === colour}
        onclick={() => pick(colour)}
      ></button>
    {/each}
  </div>
{/snippet}

<div class="look">
  <fieldset {disabled}>
    <legend>{m.loot_filter_colours()}</legend>
    {#each colourFields as [field, label]}
      {@const colour = colourOf(field)}
      <div class="colour">
        <label class="swatch" style:--swatch={rgba(colour)} title={label}>
          <input type="color" value={hex(colour)} aria-label={label} oninput={(event) => setColour(field, event.currentTarget.value)} />
        </label>
        <span class="name">{label}</span>
        <input
          class="alpha"
          type="range"
          min="0"
          max="255"
          value={colour[3]}
          style:--fill={hex(colour)}
          aria-label={`${label}, ${m.loot_filter_opacity()}`}
          oninput={(event) => setAlpha(field, event.currentTarget.value)}
        />
        <output class="num value">{Math.round((colour[3] / 255) * 100)}%</output>
        {@render reset(look[field] != null, () => onchange({ [field]: null }))}
      </div>
    {/each}
  </fieldset>

  <fieldset {disabled}>
    <legend>{m.loot_filter_size()}</legend>
    <div class="colour">
      <input
        class="size"
        type="range"
        min="18"
        max="45"
        value={size}
        aria-label={m.loot_filter_size()}
        oninput={(event) => onchange({ font_size: Number(event.currentTarget.value) })}
      />
      <output class="num value">{size}</output>
      {@render reset(look.font_size != null, () => onchange({ font_size: null }))}
    </div>
  </fieldset>

  <fieldset {disabled}>
    <legend>{m.loot_filter_beam()}</legend>
    <div class="head">
      {@render off(!beam, () => onchange({ beam: "none" }))}
      <label class="check">
        <input type="checkbox" checked={lastBeam.temporary} onchange={(event) => onchange({ beam: { ...lastBeam, temporary: event.currentTarget.checked } })} />
        {m.loot_filter_temporary()}
      </label>
      {@render reset(look.beam != null, () => onchange({ beam: null }))}
    </div>
    {@render dots(beam?.colour ?? null, (colour) => onchange({ beam: { ...lastBeam, colour } }))}
  </fieldset>

  <fieldset {disabled}>
    <legend>{m.loot_filter_icon()}</legend>
    <div class="head">
      {@render off(!icon, () => onchange({ icon: "none" }))}
      <div class="segments" role="group" aria-label={m.loot_filter_size()}>
        {#each iconSizes as [value, label]}
          <button
            class="btn sm"
            class:on={icon?.size === value}
            type="button"
            aria-pressed={icon?.size === value}
            onclick={() => onchange({ icon: { ...lastIcon, size: value } })}
          >{label}</button>
        {/each}
      </div>
      {@render reset(look.icon != null, () => onchange({ icon: null }))}
    </div>
    {@render dots(icon?.colour ?? null, (colour) => onchange({ icon: { ...lastIcon, colour } }))}
    <div class="shapes" role="group" aria-label={m.loot_filter_shape()}>
      {#each shapes as shape}
        <button
          class="shape"
          class:on={icon?.shape === shape}
          type="button"
          title={shapeLabel(shape)}
          aria-label={shapeLabel(shape)}
          aria-pressed={icon?.shape === shape}
          style:color={icon ? gameColour(icon.colour) : undefined}
          onclick={() => onchange({ icon: { ...lastIcon, shape } })}
        >
          <svg viewBox="0 0 24 24" width="14" height="14" aria-hidden="true"><path d={SHAPE_PATHS[shape]} fill="currentColor" /></svg>
        </button>
      {/each}
    </div>
  </fieldset>

  <fieldset {disabled}>
    <legend>{m.loot_filter_sound()}</legend>
    <div class="head">
      {@render off(!sound, () => onchange({ sound: "none" }))}
      <select
        class="select"
        aria-label={m.loot_filter_sound_id()}
        value={sound?.id ?? ""}
        onchange={(event) => setSound({ ...lastSound, id: Number(event.currentTarget.value) })}
      >
        {#if !sound}<option value="" disabled>{m.loot_filter_sound_id()}</option>{/if}
        {#each Array.from({ length: 16 }, (_, i) => i + 1) as id}
          <option value={id}>{m.loot_filter_sound_n({ n: String(id) })}</option>
        {/each}
      </select>
      <button
        class="play"
        type="button"
        title={m.loot_filter_play_sound()}
        aria-label={m.loot_filter_play_sound()}
        disabled={!sound}
        onclick={() => sound && playSound(sound)}
      >
        <Icon name="speaker-high" size={14} />
      </button>
      {@render reset(look.sound != null, () => onchange({ sound: null }))}
    </div>
    <div class="colour">
      <span class="name">{m.loot_filter_volume()}</span>
      <input
        class="size"
        type="range"
        min="0"
        max="300"
        step="10"
        value={lastSound.volume}
        aria-label={m.loot_filter_volume()}
        onchange={(event) => setSound({ ...lastSound, volume: Number(event.currentTarget.value) })}
      />
      <output class="num value">{lastSound.volume}</output>
    </div>
  </fieldset>

  {#if changed}
    <button class="btn sm reset-all" type="button" {disabled} onclick={onreset}>
      <Icon name="arrow-counter-clockwise" size={12} />
      {m.loot_filter_reset_tier()}
    </button>
  {/if}
</div>

<style>
  .look {
    display: grid;
    gap: 18px;
    min-width: 0;
  }
  fieldset {
    min-width: 0;
    margin: 0;
    padding: 0;
    border: 0;
    display: grid;
    gap: 8px;
  }
  legend {
    padding: 0 0 8px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-1);
  }
  .colour,
  .head {
    display: flex;
    align-items: center;
    gap: 8px;
    min-width: 0;
  }
  .name {
    flex: none;
    width: 76px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
  }
  .swatch {
    position: relative;
    flex: none;
    width: 30px;
    height: 20px;
    border: 1px solid var(--line-2);
    border-radius: var(--r-1);
    overflow: hidden;
    cursor: var(--cursor-pointer, pointer);
    background:
      linear-gradient(var(--swatch), var(--swatch)),
      repeating-conic-gradient(var(--bg-3) 0 25%, var(--fg-3) 0 50%) 0 0 / 8px 8px;
  }
  .swatch:focus-within {
    outline: 2px solid var(--focus);
    outline-offset: 1px;
  }
  .swatch input {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    opacity: 0;
    cursor: inherit;
  }
  .alpha,
  .size {
    flex: 1;
    min-width: 60px;
    accent-color: var(--fg-1);
  }
  .value {
    flex: none;
    width: 38px;
    text-align: right;
    font-size: var(--fs-xs);
    color: var(--fg-2);
  }
  .reset {
    flex: none;
    display: grid;
    place-items: center;
    width: 22px;
    height: 22px;
    margin-left: auto;
    padding: 0;
    border: 0;
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-2);
    visibility: hidden;
    cursor: var(--cursor-pointer, pointer);
  }
  .reset.on {
    visibility: visible;
  }
  .play {
    flex: none;
    display: grid;
    place-items: center;
    width: 26px;
    height: 26px;
    padding: 0;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: transparent;
    color: var(--fg-1);
    cursor: var(--cursor-pointer, pointer);
  }
  .play:hover:not(:disabled) {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .play:disabled {
    opacity: 0.4;
    cursor: default;
  }
  .reset:hover {
    color: var(--fg-0);
    background: var(--bg-hover);
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
    font-size: var(--fs-sm);
    color: var(--fg-2);
  }
  .segments {
    display: flex;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    overflow: hidden;
  }
  .segments .btn {
    border: 0;
    border-radius: 0;
  }
  .segments .btn + .btn {
    border-left: 1px solid var(--line-1);
  }
  .dots {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
  }
  .dot {
    width: 18px;
    height: 18px;
    padding: 0;
    border: 1px solid rgb(0 0 0 / 0.5);
    border-radius: 50%;
    background: var(--dot);
    cursor: var(--cursor-pointer, pointer);
  }
  .dot:hover {
    box-shadow: 0 0 0 2px var(--bg-1), 0 0 0 3px var(--fg-3);
  }
  .dot.on {
    box-shadow: 0 0 0 2px var(--bg-1), 0 0 0 3px var(--fg-0);
  }
  .shapes {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(26px, 1fr));
    gap: 4px;
  }
  .shape {
    display: grid;
    place-items: center;
    height: 26px;
    padding: 0;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    background: var(--bg-0);
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .shape:hover {
    border-color: var(--line-2);
  }
  .shape.on {
    border-color: var(--fg-1);
    background: var(--bg-active);
  }
  .reset-all {
    justify-self: start;
  }
</style>
