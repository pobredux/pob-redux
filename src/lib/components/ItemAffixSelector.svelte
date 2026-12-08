<script lang="ts">
  import { untrack } from "svelte";
  import {
    engine,
    type AffixRollStep,
    type AffixRollTier,
    type AffixSlot,
    type ItemCustomization,
    type ItemCustomizationEdit,
    type ItemTarget,
  } from "$lib/engine.svelte";
  import { m } from "$lib/paraglide/messages";
  import { gameLocale } from "$lib/state/game-locale.svelte";
  import SearchSelect from "./SearchSelect.svelte";

  let { slot, table, target, onchange, onbegin, onend }: {
    slot: AffixSlot;
    table: "prefixes" | "suffixes";
    target: ItemTarget;
    onchange: (edit: ItemCustomizationEdit) => Promise<ItemCustomization | false | undefined>;
    onbegin: () => boolean;
    onend: () => void;
  } = $props();

  type Choice = { modId: string; affix: string | null; tier: number; step: AffixRollStep; tierIndex: number; position: number };
  const segment = 101;

  const families = $derived(slot.options);
  const selectedFamily = $derived(families.find((series) => series.modIds.includes(slot.modId)));
  const missingCurrent = $derived(slot.modId !== "None" && !selectedFamily);
  const selectedSeries = $derived(selectedFamily?.id ?? (missingCurrent ? slot.modId : ""));
  const seriesMods = $derived(selectedFamily?.modIds.join("|") ?? "");
  const missingLabel = $derived(slot.affix
    ? `${slot.affix}: ${slot.value ?? slot.label ?? slot.modId}`
    : slot.value ?? slot.label ?? slot.modId);
  const slotIndex = $derived(slot.index);
  const savedRoll = $derived(`${slot.modId}|${slot.range}|${slot.rangeIsTable}|${slot.value}`);
  let tiers = $state<AffixRollTier[]>([]);
  let loading = $state(false);
  let changing = $state(false);
  let error = $state<string | null>(null);
  let localChoice = $state<Choice | null>(null);
  let submitted: string | null = null;
  let loadedSeries = "";
  let pendingRolls: { seriesId: string; tiers: AffixRollTier[] | null } | null = null;
  let rollRefresh = $state(0);

  $effect(() => {
    rollRefresh;
    const seriesId = selectedSeries;
    const modIds = seriesMods;
    const index = slotIndex;
    const currentTarget = untrack(() => target);
    const currentRolls = untrack(() => slot.rolls);
    let active = true;
    if (pendingRolls?.seriesId === seriesId) {
      if (pendingRolls.tiers) {
        tiers = pendingRolls.tiers;
        loadedSeries = seriesId;
        pendingRolls = null;
        loading = false;
      } else {
        loading = true;
      }
      return;
    }
    if (currentRolls?.seriesId === seriesId && modIds) {
      tiers = currentRolls.tiers;
      loadedSeries = seriesId;
      loading = false;
      return;
    }
    if (loadedSeries !== seriesId || !modIds) tiers = [];
    error = null;
    loading = !!seriesId && !!modIds;
    if (seriesId && modIds) {
      engine.itemAffixRolls(currentTarget, table, index, seriesId).then(
        (result) => { if (active) { tiers = result.tiers; loadedSeries = seriesId; } },
        (e) => { if (active) error = String(e); },
      ).finally(() => { if (active) loading = false; });
    }
    return () => { active = false; };
  });

  $effect(() => {
    savedRoll;
    localChoice = null;
    submitted = null;
  });

  function restoreFocusAfterBusy(input: HTMLInputElement) {
    const fieldset = input.closest("fieldset");
    let observer: MutationObserver | null = null;
    function onFocusOut(event: FocusEvent) {
      if (event.target !== input) return;
      if (!fieldset || !input.matches(":disabled")) return;
      observer?.disconnect();
      observer = new MutationObserver(() => {
        if (!input.isConnected || input.matches(":disabled")) return;
        observer?.disconnect();
        observer = null;
        if (document.activeElement === document.body) input.focus({ preventScroll: true });
      });
      observer.observe(fieldset, { attributes: true, attributeFilter: ["disabled"] });
    }
    document.addEventListener("focusout", onFocusOut, true);
    return {
      destroy() {
        document.removeEventListener("focusout", onFocusOut, true);
        observer?.disconnect();
      },
    };
  }

  // Every roll of every tier is one evenly spaced slider stop, so the ends are the lowest and highest rolls.
  const choices: Choice[] = $derived.by(() => {
    const list: Choice[] = [];
    tiers.forEach((tier, tierIndex) => {
      for (const step of tier.steps) list.push({ modId: tier.modId, affix: tier.affix, tier: tier.tier, step, tierIndex, position: list.length });
    });
    return list;
  });
  const lastPosition = $derived(Math.max(1, choices.length - 1));
  const ticks = $derived.by(() => {
    const out: number[] = [];
    let seen = 0;
    for (const tier of tiers.slice(0, -1)) {
      seen += tier.steps.length;
      out.push((seen - 0.5) / lastPosition);
    }
    return out;
  });

  function nearest(position: number): Choice | null {
    return choices[Math.min(choices.length - 1, Math.max(0, Math.round(position)))] ?? null;
  }

  const savedChoice: Choice | null = $derived.by(() => {
    const tierIndex = tiers.findIndex((tier) => tier.modId === slot.modId);
    if (tierIndex < 0) return null;
    const tier = tiers[tierIndex];
    const range = slot.range ?? 0.5;
    const matchingStep = slot.rangeIsTable ? undefined : tier.steps.find((candidate) => candidate.value === slot.value);
    const step = matchingStep ?? tier.steps.reduce((best, candidate) =>
      Math.abs(candidate.range - range) < Math.abs(best.range - range) ? candidate : best,
    );
    return choices.find((choice) => choice.tierIndex === tierIndex && choice.step === step) ?? null;
  });
  const shownChoice = $derived(localChoice ?? savedChoice);
  const valueText = $derived(localChoice?.step.value ?? slot.value ?? shownChoice?.step.value ?? slot.label ?? "");

  async function changeFamily(seriesId: string) {
    if (changing || seriesId === selectedSeries || !onbegin()) return;
    const fraction = shownChoice && tiers.length
      ? (shownChoice.tierIndex * segment + shownChoice.step.position) / (tiers.length * segment - 1)
      : (slot.range ?? 0.5);
    changing = true;
    error = null;
    try {
      if (!seriesId) {
        await onchange({ operation: "affix", table, index: slot.index, modId: "None" });
        return;
      }
      pendingRolls = { seriesId, tiers: null };
      const updated = await onchange({ operation: "affix", table, index: slot.index, seriesId, relativePosition: fraction });
      const selected = updated && updated.affixes[table][slot.index - 1]?.rolls;
      if (selected && selected.seriesId === seriesId) {
        if (pendingRolls?.seriesId === seriesId) pendingRolls.tiers = selected.tiers;
        if (selectedSeries === seriesId) {
          tiers = selected.tiers;
          loadedSeries = seriesId;
          pendingRolls = null;
          loading = false;
        }
      } else {
        pendingRolls = null;
        if (selectedSeries === seriesId) rollRefresh++;
      }
    } catch (e) {
      pendingRolls = null;
      if (selectedSeries === seriesId) rollRefresh++;
      error = String(e);
    } finally {
      changing = false;
      onend();
    }
  }

  function choose(rawPosition: number, input: HTMLInputElement): Choice | null {
    const choice = nearest(rawPosition);
    if (choice) {
      if (localChoice?.position !== choice.position) submitted = null;
      localChoice = choice;
      input.value = String(choice.position);
    }
    return choice;
  }

  function keydown(event: KeyboardEvent & { currentTarget: EventTarget & HTMLInputElement }) {
    const direction = event.key === "ArrowRight" || event.key === "ArrowUp" ? 1
      : event.key === "ArrowLeft" || event.key === "ArrowDown" ? -1 : 0;
    if (!direction && event.key !== "Home" && event.key !== "End") return;
    event.preventDefault();
    if (!choices.length) return;
    const current = shownChoice;
    const index = current ? choices.findIndex((choice) => choice.modId === current.modId && choice.position === current.position) : -1;
    const nextIndex = event.key === "Home" ? 0 : event.key === "End" ? choices.length - 1
      : Math.max(0, Math.min(choices.length - 1, index + direction));
    choose(choices[nextIndex].position, event.currentTarget);
  }

  function keyup(event: KeyboardEvent & { currentTarget: EventTarget & HTMLInputElement }) {
    if (!["ArrowRight", "ArrowLeft", "ArrowUp", "ArrowDown", "Home", "End"].includes(event.key)) return;
    commit(Number(event.currentTarget.value), event.currentTarget);
  }

  async function commit(rawPosition: number, input: HTMLInputElement) {
    const choice = localChoice ?? choose(rawPosition, input);
    if (!choice) return;
    if (choice.modId === savedChoice?.modId && choice.step === savedChoice.step) {
      localChoice = null;
      return;
    }
    const key = `${choice.modId}:${choice.step.range}`;
    if (submitted === key) return;
    if (choice.modId !== slot.modId || Math.abs(choice.step.range - (slot.range ?? 0.5)) > 0.00001) {
      if (!onbegin()) {
        localChoice = null;
        return;
      }
      submitted = key;
      try {
        const result = await onchange({ operation: "affix", table, index: slot.index, modId: choice.modId, range: choice.step.range });
        if (result !== undefined && result !== false) return;
      } catch (e) {
        error = String(e);
      } finally {
        onend();
      }
      localChoice = null;
      submitted = null;
    }
  }
</script>

<SearchSelect
  label={table === "prefixes" ? m.items_prefix_number({ index: slot.index }) : m.items_suffix_number({ index: slot.index })}
  value={selectedSeries}
  disabled={changing}
  options={[
    { value: "", label: table === "prefixes" ? m.items_empty_prefix() : m.items_empty_suffix() },
    ...(missingCurrent ? [{ value: slot.modId, label: gameLocale.statLine(missingLabel), search: missingLabel }] : []),
    ...families.map((family) => ({ value: family.id, label: gameLocale.statLine(family.label), search: family.label })),
  ]}
  onchange={(seriesId) => void changeFamily(seriesId)}
/>
{#if slot.modId !== "None"}
  <div class="affix-roll">
    <div class="affix-detail">
      <span>{shownChoice ? [shownChoice.affix, m.items_affix_tier({ tier: shownChoice.tier })].filter(Boolean).join(" - ") : slot.affix}</span>
      <span class="value">{gameLocale.statLine(valueText)}</span>
    </div>
    {#if choices.length > 1 && shownChoice}
      <div class="slider-wrap" style:--fill={shownChoice.position / lastPosition}>
        <span class="track" aria-hidden="true"><span class="fill"></span></span>
        {#each ticks as at}
          <span class="tick" style:--at={at} aria-hidden="true"></span>
        {/each}
        <input use:restoreFocusAfterBusy type="range" min="0" max={lastPosition} step="1" value={shownChoice.position} disabled={changing}
          aria-label={m.items_affix_roll()}
          aria-valuetext={`${valueText}, ${shownChoice.affix ?? ""}, ${m.items_affix_tier({ tier: shownChoice.tier })}`}
          oninput={(e) => choose(Number(e.currentTarget.value), e.currentTarget)}
          onpointerup={(e) => commit(Number(e.currentTarget.value), e.currentTarget)}
          onkeydown={keydown}
          onkeyup={keyup}
          onchange={(e) => commit(Number(e.currentTarget.value), e.currentTarget)} />
      </div>
    {:else if loading}
      <span class="dim">{m.items_mod_loading()}</span>
    {/if}
  </div>
{/if}
{#if error}<span class="error" role="alert">{error}</span>{/if}

<style>
  .affix-roll { display: flex; flex-direction: column; gap: 4px; min-width: 0; }
  .affix-detail { display: flex; flex-wrap: wrap; gap: 4px 10px; color: var(--fg-2); }
  .value { color: var(--fg-1); }
  .slider-wrap { --thumb: 14px; position: relative; min-width: 100px; height: 18px; }
  .track { position: absolute; left: calc(var(--thumb) / 2); right: calc(var(--thumb) / 2); top: 7px; height: 4px; border-radius: 2px; background: var(--line-2); pointer-events: none; }
  .fill { position: absolute; top: 0; bottom: 0; left: 0; width: calc(var(--fill) * 100%); border-radius: inherit; background: var(--fg-1); }
  .tick { position: absolute; top: 4px; bottom: 4px; width: 2px; margin-left: -1px; left: calc(var(--thumb) / 2 + (100% - var(--thumb)) * var(--at)); background: var(--fg-3); pointer-events: none; }
  input[type="range"] { appearance: none; position: relative; z-index: 1; display: block; width: 100%; height: 18px; margin: 0; background: transparent; }
  input[type="range"]::-webkit-slider-runnable-track { height: 18px; background: transparent; }
  input[type="range"]::-webkit-slider-thumb { appearance: none; width: var(--thumb); height: var(--thumb); margin-top: 2px; border-radius: 50%; background: var(--fg-0); box-shadow: 0 0 0 2px var(--bg-1); cursor: var(--cursor-pointer, pointer); }
  input[type="range"]:focus-visible { outline: none; }
  input[type="range"]:focus-visible::-webkit-slider-thumb { box-shadow: 0 0 0 2px var(--bg-1), 0 0 0 4px var(--fg-0); }
  input[type="range"]:disabled { opacity: 0.6; }
  .error { color: var(--bad); }
</style>
