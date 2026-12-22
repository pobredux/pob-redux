<script lang="ts">
  import { engine, type ItemInfo, type MercenarySlot, type MercenaryState, type SquireSlot } from "$lib/engine.svelte";
  import { build } from "$lib/state/build.svelte";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import { slotLabel } from "$lib/pob-labels";
  import { setName } from "$lib/set-names";
  import { m } from "$lib/paraglide/messages";
  import EquipmentGrid from "./EquipmentGrid.svelte";
  import SearchSelect from "./SearchSelect.svelte";
  import Icon from "./Icon.svelte";

  type Option = { value: string; label: string; color?: string; search?: string; detail?: string; disabled?: boolean };

  let { merc, items, busy, selectedItem, optionsFor, onstate, onselect, onitemhover, onleave }: {
    merc: MercenaryState;
    items: ItemInfo[];
    busy: boolean;
    selectedItem: number | null;
    optionsFor: (slot: SquireSlot) => Option[];
    onstate: (next: MercenaryState) => void;
    onselect: (id: number) => void;
    onitemhover: (anchor: MouseEvent | FocusEvent | HTMLElement, id: number) => void;
    onleave: () => void;
  } = $props();

  const CALL_SKILL = "Order: To me!";
  const skillName = $derived(gameLocale.gem(CALL_SKILL));
  const source = $derived(merc.grantedBy?.node ? gameLocale.passive(merc.grantedBy.node) : merc.grantedBy?.item ? gameLocale.itemName(merc.grantedBy.item) : null);
  const typeOptions = $derived<Option[]>([{ value: "", label: m.mercenary_type_none() }, ...merc.types.map((t) => ({ value: t.id, label: t.name }))]);
  const gridSlots = $derived(merc.slots.filter((s) => !s.parent));
  const rows = $derived(merc.slots.filter((s) => s.shown).map((s) => ({ ...s, label: slotLabel(s.slot) })));
  const uniqueSlots = $derived(merc.uniqueSlots.map((s) => slotLabel(s)).join(", "));
  const skillOptions = $derived<Option[]>([
    { value: "", label: m.mercenary_add_skill() },
    ...merc.skills.filter((s) => !s.added).map((s) => ({ value: s.gemId, label: gameLocale.gem(s.name) })),
  ]);
  const mainShown = $derived(merc.groups.some((g) => g.isMainSkill));

  async function act(fn: () => Promise<MercenaryState>) {
    if (busy) return;
    const next = await build.run(fn);
    if (next) onstate(next);
  }

  function setLevel(input: HTMLInputElement) {
    const level = input.value === "" ? null : Math.round(Number(input.value));
    if (level === merc.level || (level != null && !(level >= 1 && level <= 100))) {
      input.value = merc.level == null ? "" : String(merc.level);
      return;
    }
    act(() => engine.setMercenary({ level }));
  }

  function ignoredText(s: MercenarySlot) {
    return merc.uniqueSlots.includes(s.slot.replace(/ Swap$/, ""))
      ? m.mercenary_unique_banned()
      : m.mercenary_unique_blocked({ class: gameLocale.className("Luminary") });
  }

  function gearOptions(s: MercenarySlot): Option[] {
    const free = optionsFor(s.itemId ? { ...s, options: [s.itemId, ...s.options] } : s);
    const worn = optionsFor({ ...s, options: s.worn }).filter((o) => o.value !== "0");
    return [...free, ...worn.map((o) => ({ ...o, detail: m.mercenary_item_worn(), disabled: true }))];
  }

  function supportOptions(options: { gemId: string; name: string }[]): Option[] {
    return [{ value: "", label: m.mercenary_add_support() }, ...options.map((o) => ({ value: o.gemId, label: gameLocale.gem(o.name) }))];
  }
</script>

<div class="head">
  <span class="name">{m.mercenary_title()}</span>
  {#if source}<span class="dim small">{m.mercenary_granted_by({ source })}</span>{/if}
</div>

{#if !merc.available}
  <p class="note">{m.mercenary_none({ skill: skillName, class: gameLocale.className("Luminary"), node: gameLocale.passive("Noble Blood") })}</p>
  <div class="actions">
    <button class="btn sm" disabled={busy} onclick={() => act(() => engine.addMercenary())}>{m.mercenary_add({ skill: skillName })}</button>
  </div>
{:else}
  <div class="row">
    <span class="rname">{m.mercenary_type()}</span>
    <span class="pick">
      <SearchSelect value={merc.type ?? ""} options={typeOptions} label={m.mercenary_type()} disabled={busy} onchange={(v) => act(() => engine.setMercenary({ type: v || null }))} />
    </span>
  </div>
  <div class="row">
    <label class="rname" for="merc-level">{m.mercenary_level()}</label>
    <input
      id="merc-level"
      class="input num level"
      type="number"
      min="1"
      max="100"
      value={merc.level ?? ""}
      placeholder={String(merc.effectiveLevel ?? "")}
      disabled={busy}
      onchange={(e) => setLevel(e.currentTarget)}
    />
  </div>
  <div class="row">
    <label class="rname" for="merc-set">{m.mercenary_item_set()}</label>
    <select
      id="merc-set"
      class="select"
      value={merc.itemSet?.id}
      disabled={busy || merc.itemSets.length < 2}
      onchange={(e) => act(() => engine.setMercenary({ itemSetId: Number(e.currentTarget.value) }))}
    >
      {#each merc.itemSets as s (s.id)}
        <option value={s.id}>{setName(s.title)}</option>
      {/each}
    </select>
  </div>
  {#if merc.sharesItemSet}
    <div class="notice">
      <span>{m.mercenary_shares_set()}</span>
      <button class="btn sm" disabled={busy} onclick={() => act(() => engine.setMercenary({ newItemSet: m.mercenary_title() }))}>{m.mercenary_own_set()}</button>
    </div>
  {/if}

  <EquipmentGrid slots={gridSlots} {items} game="poe1" {selectedItem} legend={false}
    {onselect}
    onitemhover={(event, id) => onitemhover(event, id)}
    ongemhover={() => {}}
    {onleave} />
  {#each rows as s (s.slot)}
    <div class={["slot", { child: s.parent }]} role="note" onmouseenter={(e) => s.itemId !== 0 && onitemhover(e, s.itemId)} onmouseleave={onleave}>
      <span class="sname">{s.label}</span>
      <span class={["pick", { off: s.ignored }]}>
        <SearchSelect
          value={String(s.itemId)}
          options={gearOptions(s)}
          label={s.label}
          disabled={busy || merc.sharesItemSet}
          onchange={(id) => act(() => engine.setMercenaryItem(s.slot, Number(id)))}
          onhover={(id, anchor) => (anchor && Number(id) ? onitemhover(anchor, Number(id)) : onleave())}
        />
      </span>
      {#if s.ignored}<span class="why">{ignoredText(s)}</span>{/if}
    </div>
  {/each}
  {#if uniqueSlots}<p class="note">{m.mercenary_uniques({ slots: uniqueSlots })}</p>{/if}
  {#if !merc.sharesItemSet}<p class="note">{m.mercenary_equipment_hint()}</p>{/if}

  <div class="subhead">{m.mercenary_skills()}</div>
  {#if !merc.type}<p class="note">{m.mercenary_choose_type()}</p>{/if}
  {#each merc.groups as g (g.index)}
    {const skill = $derived(g.gems.find((gem) => !gem.support))}
    {const name = $derived(gameLocale.gem(skill?.name ?? ""))}
    <div class={["skill", { off: !g.enabled }]}>
      <div class="srow">
        {#if g.isMainSkill}
          <span class="mainmark" role="img" title={m.sidebar_main_skill()} aria-label={m.sidebar_main_skill()}><Icon name="star-fill" /></span>
        {:else}
          <button class="mainmark set" title={m.skills_set_main()} aria-label={m.skills_set_main()} disabled={busy} onclick={() => build.setMainSkill(g.index)}><Icon name="star" /></button>
        {/if}
        <input type="checkbox" checked={g.enabled} title={m.mercenary_skill_on()} aria-label={m.mercenary_skill_on()} disabled={busy}
          onchange={(e) => act(() => engine.setMercenaryGroup(g.index, { enabled: e.currentTarget.checked }))} />
        <span class={["sk", { bad: !g.usable }]} title={g.usable ? undefined : m.mercenary_skill_unusable()}>{name}</span>
        <button class="del" title={m.mercenary_remove({ name })} aria-label={m.mercenary_remove({ name })} disabled={busy}
          onclick={() => act(() => engine.removeMercenarySkill(g.index))}><Icon name="x" size={12} /></button>
      </div>
      <div class="sups">
        {#each g.gems.filter((gem) => gem.support) as gem (gem.index)}
          {const sup = $derived(gameLocale.gem(gem.name ?? ""))}
          <span class="sup">
            {sup}
            <button class="del" title={m.mercenary_remove({ name: sup })} aria-label={m.mercenary_remove({ name: sup })} disabled={busy}
              onclick={() => act(() => engine.removeMercenarySupport(g.index, gem.index))}><Icon name="x" size={10} /></button>
          </span>
        {/each}
        {#if g.supportOptions.length}
          <span class="addsup">
            <SearchSelect value="" options={supportOptions(g.supportOptions)} label={m.mercenary_add_support()} disabled={busy}
              onchange={(id) => id && act(() => engine.addMercenarySupport(g.index, id))} />
          </span>
        {/if}
      </div>
    </div>
  {/each}
  {#if merc.type && skillOptions.length > 1}
    <div class="row">
      <span class="pick wide">
        <SearchSelect value="" options={skillOptions} label={m.mercenary_add_skill()} disabled={busy} onchange={(id) => id && act(() => engine.addMercenarySkill(id))} />
      </span>
    </div>
  {/if}
  {#if merc.groups.length && !mainShown}<p class="note">{m.mercenary_main_hint()}</p>{/if}
  {#each merc.warnings as w (w)}<p class="note warn">{w}</p>{/each}
{/if}

<style>
  .head {
    display: flex;
    align-items: baseline;
    gap: 8px;
    padding: 8px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  .name {
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-0);
  }
  .note {
    margin: 0;
    padding: 6px 14px;
    font-size: var(--fs-xs);
    color: var(--fg-3);
  }
  .note.warn {
    color: var(--warn);
  }
  .actions {
    padding: 2px 14px 8px;
  }
  .row,
  .slot {
    display: grid;
    grid-template-columns: 104px minmax(0, 1fr);
    align-items: center;
    gap: 8px;
    padding: 3px 10px 3px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  .rname,
  .sname {
    font-size: var(--fs-xs);
    color: var(--fg-2);
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  .slot.child .sname {
    padding-left: 12px;
    color: var(--fg-3);
  }
  .pick {
    min-width: 0;
  }
  .pick.wide {
    grid-column: 1 / -1;
  }
  .pick :global(.trigger) {
    height: 24px;
  }
  .pick :global(.trigger:disabled) {
    opacity: var(--fade-off);
  }
  .pick.off :global(.trigger) {
    opacity: 0.5;
  }
  .level {
    width: 72px;
    height: 24px;
  }
  .select {
    height: 24px;
    min-width: 0;
  }
  .why {
    grid-column: 2;
    font-size: var(--fs-2xs);
    color: var(--warn);
  }
  .notice {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 14px;
    border-bottom: 1px solid var(--line-0);
    font-size: var(--fs-xs);
    color: var(--warn);
  }
  .subhead {
    padding: 10px 14px 4px;
    font-size: var(--fs-sm);
    font-weight: 600;
    color: var(--fg-2);
  }
  .skill {
    padding: 4px 10px 6px 14px;
    border-bottom: 1px solid var(--line-0);
  }
  .skill.off .sk,
  .skill.off .sups {
    opacity: var(--fade-off);
  }
  .srow {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .srow input {
    margin: 0;
  }
  .sk {
    flex: 1;
    min-width: 0;
    font-size: var(--fs-sm);
    color: var(--fg-0);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .sk.bad {
    color: var(--bad);
  }
  .mainmark {
    flex-shrink: 0;
    width: 22px;
    height: 22px;
    display: grid;
    place-items: center;
    padding: 0;
    border: 0;
    border-radius: 3px;
    background: none;
    color: var(--fg-0);
  }
  .mainmark.set {
    appearance: none;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .mainmark.set:hover {
    background: var(--bg-hover);
    color: var(--fg-0);
  }
  .sups {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 4px;
    padding: 4px 0 0 28px;
  }
  .sup {
    display: inline-flex;
    align-items: center;
    gap: 2px;
    height: 22px;
    padding: 0 2px 0 7px;
    border: 1px solid var(--line-1);
    border-radius: var(--r-1);
    font-size: var(--fs-xs);
    color: var(--fg-1);
  }
  .addsup {
    min-width: 140px;
    flex: 1;
  }
  .addsup :global(.trigger) {
    height: 22px;
    color: var(--fg-2);
  }
  .del {
    appearance: none;
    display: grid;
    place-items: center;
    width: 18px;
    height: 18px;
    padding: 0;
    border: 0;
    border-radius: 3px;
    background: none;
    color: var(--fg-3);
    cursor: var(--cursor-pointer, pointer);
  }
  .del:hover {
    background: var(--bg-hover);
    color: var(--bad);
  }
</style>
