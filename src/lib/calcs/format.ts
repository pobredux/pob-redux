import type { CalcRow, CalcSection, CalcSubSection } from "$lib/engine.svelte";
import { stripPobText } from "$lib/pobtext";
import { calcLabel } from "$lib/pob-labels";
import { CHARGE_COLOURS, ROW_COLOURS } from "$lib/calc-colours";
import { formatNumber } from "$lib/i18n/format";
import { m } from "$lib/paraglide/messages";

export const CHARGE_ART = ["Endurance Charge", "Frenzy Charge", "Power Charge"];
const TOTAL_SECTION_IDS = new Set(["Life", "Mana", "EnergyShield", "Ward", "Armour", "Evasion"]);
const ATTRIBUTE_REQUIREMENTS: Record<string, string> = {
  Strength: "Str. Required",
  Dexterity: "Dex. Required",
  Intelligence: "Int. Required",
  Omniscience: "Omni. Required",
};
const ATTRIBUTE_REQUIREMENT_LABELS = new Set(Object.values(ATTRIBUTE_REQUIREMENTS));

export function matcher(needle: string) {
  const hit = (text: string | null | undefined) => needle !== "" && stripPobText(`${text ?? ""} ${calcLabel(text ?? "")}`).toLowerCase().includes(needle);
  const sectionHit = (sec: CalcSection) => hit(sec.subSections[0]?.label);
  const subHit = (sec: CalcSection, sub: CalcSubSection) => sectionHit(sec) || hit(sub.label) || sub.rows.some((row) => hit(row.label));
  const rowShown = (sec: CalcSection, sub: CalcSubSection, row: CalcRow) => !needle || sectionHit(sec) || hit(sub.label) || hit(row.label);
  return { needle, hit, sectionHit, subHit, rowShown };
}

export type Matcher = ReturnType<typeof matcher>;

export function effectInitials(name: string) {
  return name
    .split(/\s+/)
    .slice(0, 2)
    .map((word) => word[0])
    .join("")
    .toUpperCase();
}

function cellHasMeaningfulValue(text: string) {
  const plain = stripPobText(text).trim();
  if (!plain) return false;
  const numbers = plain.match(/[-+]?\d[\d,]*(?:\.\d+)?/g);
  if (numbers) return numbers.some((number) => Math.abs(Number(number.replaceAll(",", ""))) > 0.000_001);
  return !["false", "none", "n/a", "-"].includes(plain.toLowerCase());
}

export function subsectionHasContent(subsection: CalcSubSection) {
  return subsection.rows.some((row) => Boolean(row.label) && row.cells.some((cell) => stripPobText(cell.text).trim().length > 0));
}

export function sectionHasContent(section: CalcSection) {
  return section.enabled && section.subSections.some(subsectionHasContent);
}

export function sectionTitle(section: CalcSection) {
  return stripPobText(calcLabel(section.label || section.subSections[0]?.label || section.id));
}

export function sectionIsRelevant(section: CalcSection) {
  const rows = section.subSections.flatMap((sub) => sub.rows).filter((row) => row.label);
  if (rows.length === 0) return false;

  let candidates = rows;
  if (TOTAL_SECTION_IDS.has(section.id)) {
    const totals = rows.filter((row) => stripPobText(row.label ?? "") === "Total");
    if (totals.length > 0) candidates = totals;
  } else if (section.id === "Rage") {
    candidates = rows.filter((row) => stripPobText(row.label ?? "") === "Maximum Rage");
  } else if (section.id === "Charges") {
    candidates = rows.filter((row) => stripPobText(row.label ?? "") === "Current");
  } else if (section.id === "Flasks") {
    candidates = rows.filter((row) => stripPobText(row.label ?? "") !== "Tincture Limit");
  }

  return candidates.some((row) => row.cells.some((cell) => cellHasMeaningfulValue(cell.text)));
}

export function isHitDamageHero(sec: CalcSection, row: CalcRow) {
  return sec.id === "HitDamage" && (row.label === "Skill Average Hit" || row.label === "MH Average Hit" || row.label === "Skill DPS");
}

function compactHitNumber(value: number) {
  const magnitude = Math.abs(value);
  const compact = (divisor: number, suffix: string) => `${Number((value / divisor).toPrecision(3))}${suffix}`;
  if (magnitude >= 1_000_000_000) return compact(1_000_000_000, "b");
  if (magnitude >= 1_000_000) return compact(1_000_000, "m");
  if (magnitude >= 1_000) return compact(1_000, "k");
  return formatNumber(Math.round(value));
}

// PoB writes a few English words into otherwise numeric cells and card extras.
export function calcWords(text: string) {
  return text
    .replace(/(\d%?) to (?=[-+^\d])/g, `$1 ${m.calcs_to()} `)
    .replace(/ Fuses$/, ` ${m.calcs_fuses()}`)
    .replace(/ total DoT$/, ` ${m.calcs_total_dot()}`)
    .replace(/ Avg Combined Impact/, ` ${m.calcs_avg_combined_impact()}`)
    .replace(/ Max Combined Impact/, ` ${m.calcs_max_combined_impact()}`);
}

export function compactHitDamage(text: string) {
  return stripPobText(calcWords(text)).replace(/-?\d[\d,]*(?:\.\d+)?/g, (match) => compactHitNumber(Number(match.replaceAll(",", ""))));
}

export function isSkillHitDamageRow(sec: CalcSection, row: CalcRow) {
  return sec.id === "HitDamage" && row.label === "Skill Hit Damage";
}

export type DamageHero = { key: string; label: string; value: string; sub: number; row: number; col: number; hasBreakdown: boolean };

export function damageTakenHeroes(section: CalcSection) {
  if (section.id !== "DamageTaken") return [];
  const heroes: DamageHero[] = [];

  const ehpSub = section.subSections.find((sub) => sub.label === 'Effective "Health" Pool');
  const ehpRow = ehpSub?.rows.find((row) => row.label === "Effective Hit Pool");
  const ehpCell = ehpRow?.cells[0];
  if (ehpSub && ehpRow && ehpCell) {
    heroes.push({
      key: "ehp",
      label: m.calcs_ehp(),
      value: ehpCell.text,
      sub: ehpSub.index,
      row: ehpRow.index,
      col: ehpCell.index,
      hasBreakdown: ehpCell.hasBreakdown,
    });
  }

  const maxHitSub = section.subSections.find((sub) => sub.label === "Maximum Hit Taken");
  const typeRow = maxHitSub?.rows.find((row) => !row.label);
  const valueRow = maxHitSub?.rows.find((row) => row.label === "Maximum Hit Taken");
  if (maxHitSub && typeRow && valueRow) {
    for (const cell of valueRow.cells) {
      const type = typeRow.cells.find((header) => header.index === cell.index);
      const rawType = type?.text.replace(/:$/, "");
      heroes.push({
        key: `max-hit-${cell.index}`,
        label: `${rawType ? calcLabel(rawType) : m.calcs_maximum()} ${m.calcs_hit()}`,
        value: cell.text,
        sub: maxHitSub.index,
        row: valueRow.index,
        col: cell.index,
        hasBreakdown: cell.hasBreakdown,
      });
    }
  }
  return heroes;
}

export function isPromotedDamageTakenSubsection(section: CalcSection, label: string) {
  return section.id === "DamageTaken" && label === "Maximum Hit Taken";
}

export function cardHeaderExtra(section: CalcSection, extra: string | null) {
  if (!extra) return extra;
  if (section.id === "Resist") return extra.replace(/[+-]\d+(?=\^7|\/|$)/g, "");
  return calcWords(extra);
}

export function calcRowLabel(section: CalcSection, label: string | null) {
  if (!label) return label;
  const colour = ROW_COLOURS[section.id]?.[label];
  return colour ? `${colour}${calcLabel(label)}` : calcLabel(label);
}

export function isAttributeRequirementRow(section: CalcSection, row: CalcRow) {
  return section.id === "Attributes" && ATTRIBUTE_REQUIREMENT_LABELS.has(row.label ?? "");
}

export function calcCellText(section: CalcSection, subsection: CalcSubSection, row: CalcRow, cellIndex: number, cellText: string) {
  if (!row.label) return calcLabel(cellText);
  // A cell without digits is one of PoB's fixed format words ("True", "Shared", "Projectiles").
  const text = /\d/.test(stripPobText(cellText)) ? calcWords(cellText) : calcLabel(cellText);
  if (section.id !== "Attributes") return text;
  const requirementLabel = ATTRIBUTE_REQUIREMENTS[row.label];
  if (!requirementLabel) return text;
  const requirement = subsection.rows.find((candidate) => candidate.label === requirementLabel)?.cells.find((cell) => cell.index === cellIndex)?.text;
  return requirement ? `${text} (${m.calcs_required({ value: requirement })})` : text;
}

export function calcSubsectionLabel(section: CalcSection, label: string) {
  if (section.id !== "Charges") return calcLabel(label);
  return CHARGE_COLOURS[label] ? `${CHARGE_COLOURS[label]}${calcLabel(label)}` : calcLabel(label);
}

export function chargeArtName(section: CalcSection, label: string) {
  if (section.id !== "Charges" || !Object.hasOwn(CHARGE_COLOURS, label)) return null;
  return `${label} Charge`;
}

export function currentChargeCount(subsection: CalcSubSection) {
  const text = subsection.rows.find((row) => row.label === "Current")?.cells[0]?.text;
  const count = text ? Number(stripPobText(text).replaceAll(",", "")) : 0;
  return Number.isFinite(count) ? count : 0;
}
