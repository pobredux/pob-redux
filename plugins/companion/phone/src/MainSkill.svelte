<script lang="ts">
  import type { SocketGroup } from "$lib/engine.svelte";
  import { groupArtNames } from "$lib/item-art";
  import { stripPobText } from "$lib/pobtext";
  import { skillArt } from "./art";
  import Choice, { type Option } from "./Choice.svelte";
  import { phone } from "./data.svelte";
  import Picker from "./Picker.svelte";
  import Sheet from "./Sheet.svelte";

  $effect(() => phone.need("skills"));

  let sheet = $state<"skill" | "minion" | null>(null);
  let open = $state(false);
  const show = (s: typeof sheet) => {
    sheet = s;
    open = true;
  };

  const groups = $derived((phone.skills?.socketGroups ?? []).filter((g) => g.skills.length));
  const mainIndex = $derived(phone.skills?.mainSocketGroup ?? phone.info?.mainSocketGroup ?? 0);
  const mainGroup = $derived(groups.find((g) => g.index === mainIndex));
  const skillOf = (g: SocketGroup) => g.skills.find((s) => s.index === (g.mainActiveSkill ?? 1)) ?? g.skills[0];
  const mainSkill = $derived(mainGroup && skillOf(mainGroup));

  const groupLabel = (g: SocketGroup) => stripPobText(g.displayLabel ?? g.label ?? `Skill group ${g.index}`);
  const bare = (label: string) => label.replace(/\s*\(.*\)\s*$/, "");
  const groupArt = (g: SocketGroup) => skillArt(phone.game, groupArtNames(g, bare(groupLabel(g))));
  const source = (g: SocketGroup) => {
    const by = g.grantedBy;
    if (g.mercenary) return "Mercenary";
    if (!by) return undefined;
    if (by.kind === "attack") return by.item ? `Default attack, ${by.item}` : "Default attack";
    if (by.kind === "mechanic") return "Mechanic";
    const from = by.kind === "item" ? by.item : by.node;
    return from ? `From ${from}` : undefined;
  };

  const statSet = $derived(mainSkill?.statSets?.[(mainSkill.statSet ?? 1) - 1]);
  const part = $derived(mainSkill?.parts?.[(mainSkill.part ?? 1) - 1]?.name);
  const title = $derived(mainSkill?.name ?? (mainGroup ? groupLabel(mainGroup) : "No skills"));
  const detail = $derived([mainGroup && bare(groupLabel(mainGroup)), statSet, part].filter((x): x is string => !!x && x !== title).join(", ") || "Main skill");

  const patch = (options: Record<string, unknown>) => mainGroup && phone.change("set_main_skill_options", { groupIndex: mainGroup.index, ...options });

  const skillSections = $derived.by(() => {
    const out: { title: string; options: Option[] }[] = [
      {
        title: "Skills",
        options: groups.map((g) => ({
          key: String(g.index),
          label: groupLabel(g),
          detail: [source(g), g.enabled ? null : "Off"].filter(Boolean).join(", ") || undefined,
          art: groupArt(g),
          checked: g.index === mainIndex,
          dim: !g.enabled,
          onpick: () => phone.change("set_main_skill", { index: g.index }),
        })),
      },
    ];
    const group = mainGroup;
    const skill = mainSkill;
    if (group && group.skills.length > 1) {
      out.push({
        title: "Active skill",
        options: group.skills.map((s) => ({
          key: String(s.index),
          label: s.name,
          art: skillArt(phone.game, [s.name]),
          checked: s.index === (group.mainActiveSkill ?? 1),
          onpick: () => patch({ mainActiveSkill: s.index }),
        })),
      });
    }
    if (skill?.statSets && skill.statSets.length > 1) {
      out.push({
        title: "Stat set",
        options: skill.statSets.map((label, i) => ({ key: String(i), label, checked: i + 1 === (skill.statSet ?? 1), onpick: () => patch({ statSet: i + 1 }) })),
      });
    }
    if (skill?.parts && skill.parts.length > 1) {
      out.push({
        title: "Skill part",
        options: skill.parts.map((p, i) => ({ key: String(i), label: p.name, checked: i + 1 === (skill.part ?? 1), onpick: () => patch({ part: i + 1 }) })),
      });
    }
    const sources = skill?.triggerSources ?? [];
    if (sources.length > 1) {
      const picked = sources.some((s) => s.id === skill?.triggerSource) ? skill?.triggerSource : "";
      out.push({
        title: "Triggered by",
        options: [
          { key: "", label: "Automatic", detail: "The skill PoB picks", checked: !picked, onpick: () => patch({ triggerSource: "" }) },
          ...sources.map((s) => ({ key: s.id, label: s.name, art: skillArt(phone.game, [s.name]), checked: s.id === picked, onpick: () => patch({ triggerSource: s.id }) })),
        ],
      });
    }
    return out;
  });

  const minion = $derived(mainSkill?.minions?.find((x) => x.id === (mainSkill?.minion ?? mainSkill?.minions?.[0]?.id)));
  const minionSkill = $derived(mainSkill?.minionSkills?.[(mainSkill.minionSkill ?? 1) - 1]);
  const minionSet = $derived(mainSkill?.minionItemSets?.find((x) => x.id === (mainSkill?.minionItemSet ?? mainSkill?.minionItemSets?.[0]?.id)));
  const hasMinion = $derived(!!(mainSkill?.minions?.length || mainSkill?.minionSkills?.length || mainSkill?.minionItemSets?.length || mainSkill?.minionLibrary));
  const emptyLibrary = $derived(!!mainSkill?.minionLibrary && !mainSkill.minions?.length);
  const beasts = $derived(mainSkill?.minionLibrary === "beast");
  const minionTitle = $derived(emptyLibrary ? (beasts ? "No beasts yet" : "No spectres yet") : (minionSkill ?? minion?.name ?? minionSet?.title ?? "Minion"));
  const minionDetail = $derived(
    emptyLibrary
      ? `Add ${beasts ? "beasts" : "spectres"} in PoB Redux`
      : [minion?.name, minion ? minionSet?.title : null].filter((x): x is string => !!x && x !== minionTitle).join(", ") || "Minion",
  );

  const minionSections = $derived.by(() => {
    const skill = mainSkill;
    const out: { title: string; options: Option[] }[] = [];
    if (!skill) return out;
    if (skill.minions?.length) {
      out.push({
        title: "Minion",
        options: skill.minions.map((x) => ({ key: x.id, label: x.name, art: skillArt(phone.game, [x.name]), checked: x.id === minion?.id, onpick: () => patch({ minionId: x.id }) })),
      });
    }
    if (skill.minionSkills?.length) {
      out.push({
        title: "Minion skill",
        options: skill.minionSkills.map((name, i) => ({
          key: String(i),
          label: name,
          art: skillArt(phone.game, [name, minion?.name ?? ""]),
          checked: i + 1 === (skill.minionSkill ?? 1),
          onpick: () => patch({ minionSkill: i + 1 }),
        })),
      });
    }
    if (skill.minionItemSets?.length) {
      out.push({
        title: "Minion item set",
        options: skill.minionItemSets.map((set) => ({ key: String(set.id), label: set.title, checked: set.id === minionSet?.id, onpick: () => patch({ minionItemSet: set.id }) })),
      });
    }
    return out.filter((sec) => sec.options.length > 1);
  });
</script>

<Picker
  art={mainGroup ? skillArt(phone.game, [mainSkill?.name ?? "", ...groupArtNames(mainGroup, bare(groupLabel(mainGroup)))]) : null}
  {title}
  {detail}
  label="Main skill"
  onclick={groups.length ? () => show("skill") : undefined}
/>
{#if hasMinion}
  <Picker
    art={skillArt(phone.game, [minionSkill ?? "", minion?.name ?? ""])}
    title={minionTitle}
    detail={minionDetail}
    label="Minion"
    onclick={minionSections.length ? () => show("minion") : undefined}
  />
{/if}

<Sheet bind:open title={sheet === "minion" ? "Minion" : "Main skill"}>
  {#each sheet === "minion" ? minionSections : skillSections as sec (sec.title)}
    <Choice title={sec.title} options={sec.options} />
  {/each}
  {#if phone.error}<p class="bad" role="alert">{phone.error}</p>{/if}
</Sheet>

<style>
  .bad {
    margin: 12px 0 0;
    color: var(--bad);
    font-size: 14px;
  }
</style>
