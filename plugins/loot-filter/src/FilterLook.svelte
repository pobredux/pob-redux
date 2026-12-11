<script lang="ts">
  import { colourLabel, shapeLabel, type Colour, type Look, type Beam, type MapIcon, type Sound } from "./loot-filter";
  import { m } from "$lib/plugin-api";

  type ColourField = "text" | "border" | "background";
  type EffectField = "beam" | "icon" | "sound";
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
  const beam = $derived<Beam>(
    typeof look.beam === "object" && look.beam ? look.beam :
    typeof base.beam === "object" && base.beam ? base.beam : { colour: "White", temporary: false },
  );
  const icon = $derived<MapIcon>(
    typeof look.icon === "object" && look.icon ? look.icon :
    typeof base.icon === "object" && base.icon ? base.icon : { size: 0, colour: "White", shape: "Star" },
  );
  const sound = $derived<Sound>(
    typeof look.sound === "object" && look.sound ? look.sound :
    typeof base.sound === "object" && base.sound ? base.sound : { id: 1, volume: 100 },
  );

  function colourOf(field: ColourField): Colour {
    return look[field] ?? base[field] ?? [255, 255, 255, 255];
  }

  function hex(colour: Colour) {
    return "#" + colour.slice(0, 3).map((n) => n.toString(16).padStart(2, "0")).join("");
  }

  function setColour(field: ColourField, value: string) {
    const colour: Colour = [
      parseInt(value.slice(1, 3), 16),
      parseInt(value.slice(3, 5), 16),
      parseInt(value.slice(5, 7), 16),
      colourOf(field)[3],
    ];
    onchange({ [field]: colour });
  }

  function setOpacity(field: ColourField, value: string) {
    const colour = [...colourOf(field)] as Colour;
    colour[3] = Number(value);
    onchange({ [field]: colour });
  }

  function mode(value: unknown) {
    if (value == null) return "inherit";
    return value === "none" ? "none" : "on";
  }

  function setMode(field: EffectField, value: string) {
    if (value === "inherit") {
      onchange({ [field]: null });
    } else if (value === "none") {
      onchange({ [field]: "none" });
    } else {
      onchange({ [field]: field === "beam" ? beam : field === "icon" ? icon : sound });
    }
  }
</script>

<fieldset class="editor" {disabled}>
  {#each colourFields as [field, label]}
    {@const colour = colourOf(field)}
    <div class="opt colour-row">
      <label>
        <input
          type="checkbox"
          checked={look[field] != null}
          onchange={(e) => onchange({ [field]: e.currentTarget.checked ? colour : null })}
        />
        {label}
      </label>
      <input
        type="color"
        value={hex(colour)}
        aria-label={label}
        oninput={(e) => setColour(field, e.currentTarget.value)}
      />
      <label>
        {m.loot_filter_opacity()}
        <input
          class="input number"
          type="number"
          min="0"
          max="255"
          value={colour[3]}
          onchange={(e) => setOpacity(field, e.currentTarget.value)}
        />
      </label>
    </div>
  {/each}
  <label class="opt">
    {m.loot_filter_size()}
    <input
      class="size"
      type="range"
      min="18"
      max="45"
      value={look.font_size ?? base.font_size ?? 32}
      oninput={(e) => onchange({ font_size: Number(e.currentTarget.value) })}
    />
    <output>{look.font_size ?? base.font_size ?? 32}</output>
  </label>
  <div class="opt">
    <label>
      {m.loot_filter_beam()}
      <select class="select" value={mode(look.beam)} onchange={(e) => setMode("beam", e.currentTarget.value)}>
        <option value="inherit">{m.loot_filter_inherit()}</option>
        <option value="none">{m.loot_filter_none()}</option>
        <option value="on">{m.loot_filter_on()}</option>
      </select>
    </label>
    <select
      class="select"
      aria-label={m.loot_filter_colour()}
      value={beam.colour}
      onchange={(e) => onchange({ beam: { ...beam, colour: e.currentTarget.value } })}
    >
      {#each colours as colour}
        <option value={colour}>{colourLabel(colour)}</option>
      {/each}
    </select>
    <label>
      <input
        type="checkbox"
        checked={beam.temporary}
        onchange={(e) => onchange({ beam: { ...beam, temporary: e.currentTarget.checked } })}
      />
      {m.loot_filter_temporary()}
    </label>
  </div>
  <div class="opt">
    <label>
      {m.loot_filter_icon()}
      <select class="select" value={mode(look.icon)} onchange={(e) => setMode("icon", e.currentTarget.value)}>
        <option value="inherit">{m.loot_filter_inherit()}</option>
        <option value="none">{m.loot_filter_none()}</option>
        <option value="on">{m.loot_filter_on()}</option>
      </select>
    </label>
    <label>
      {m.loot_filter_size()}
      <select
        class="select"
        value={icon.size}
        onchange={(e) => onchange({ icon: { ...icon, size: Number(e.currentTarget.value) } })}
      >
        {#each [0, 1, 2] as size}
          <option value={size}>{size}</option>
        {/each}
      </select>
    </label>
    <select
      class="select"
      aria-label={m.loot_filter_colour()}
      value={icon.colour}
      onchange={(e) => onchange({ icon: { ...icon, colour: e.currentTarget.value } })}
    >
      {#each colours as colour}
        <option value={colour}>{colourLabel(colour)}</option>
      {/each}
    </select>
    <select
      class="select"
      aria-label={m.loot_filter_shape()}
      value={icon.shape}
      onchange={(e) => onchange({ icon: { ...icon, shape: e.currentTarget.value } })}
    >
      {#each shapes as shape}
        <option value={shape}>{shapeLabel(shape)}</option>
      {/each}
    </select>
  </div>
  <div class="opt">
    <label>
      {m.loot_filter_sound()}
      <select class="select" value={mode(look.sound)} onchange={(e) => setMode("sound", e.currentTarget.value)}>
        <option value="inherit">{m.loot_filter_inherit()}</option>
        <option value="none">{m.loot_filter_none()}</option>
        <option value="on">{m.loot_filter_on()}</option>
      </select>
    </label>
    <label>
      {m.loot_filter_sound_id()}
      <input
        class="input number"
        type="number"
        min="1"
        max="16"
        value={sound.id}
        onchange={(e) => onchange({ sound: { ...sound, id: Number(e.currentTarget.value) } })}
      />
    </label>
    <label>
      {m.loot_filter_volume()}
      <input
        class="input number"
        type="number"
        min="0"
        max="300"
        value={sound.volume}
        onchange={(e) => onchange({ sound: { ...sound, volume: Number(e.currentTarget.value) } })}
      />
    </label>
  </div>
  <button class="btn sm ghost" onclick={onreset}>{m.loot_filter_reset()}</button>
</fieldset>

<style>
  .editor {
    min-width: 0;
    border: 0;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 12px;
  }
  .opt,
  label {
    display: flex;
    align-items: center;
    gap: 6px;
    flex-wrap: wrap;
    font-size: var(--fs-sm);
  }
  .opt {
    justify-content: space-between;
  }
  .colour-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) 28px auto;
    gap: 4px;
  }
  .number {
    width: 64px;
  }
  .size {
    flex: 1;
    min-width: 80px;
  }
  input[type="color"] {
    width: 28px;
    height: 24px;
    padding: 0;
    border: 0;
    background: transparent;
  }
</style>
