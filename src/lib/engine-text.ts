import type { EngineStatus } from "$lib/engine.svelte";
import { m } from "$lib/paraglide/messages";
import { getLocale } from "$lib/paraglide/runtime";
import { slotLabel, statLabel } from "$lib/pob-labels";
import { stripPobText } from "$lib/pobtext";

// The engine keeps writing English, which the assistant also reads; these
// tables translate its sentences at render time and fall back to the English.

type Params = Record<string, string>;
interface Rule {
  re: RegExp;
  to: (p: Params) => string;
}

// "{name}" matches any text, "{name:n}" a number; everything else is literal.
function rule(template: string, to: (p: Params) => string): Rule {
  const source = template
    .split(/(\{\w+(?::n)?\})/)
    .map((part) => {
      const slot = /^\{(\w+)(:n)?\}$/.exec(part);
      if (!slot) return part.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
      return slot[2] ? `(?<${slot[1]}>[+-]?\\d[\\d,.]*)` : `(?<${slot[1]}>.+?)`;
    })
    .join("");
  return { re: new RegExp(`^${source}$`, "s"), to };
}

function apply(rules: Rule[], text: string): string | null {
  for (const r of rules) {
    const g = r.re.exec(text);
    if (g) return r.to({ ...g.groups });
  }
  return null;
}

const english = () => getLocale().split("-")[0] === "en";

function pct(raw: string): string {
  const n = Number(raw.replace(/,/g, ""));
  if (!Number.isFinite(n)) return `${raw}%`;
  return new Intl.NumberFormat(getLocale(), {
    style: "percent",
    maximumFractionDigits: 2,
    useGrouping: false,
    signDisplay: raw.startsWith("+") ? "always" : "auto",
  }).format(n / 100);
}

function token(map: Record<string, () => string>, key: string): string {
  return map[key]?.() ?? key;
}

const ELEMENT: Record<string, () => string> = { fire: m.engine_fire, cold: m.engine_cold, lightning: m.engine_lightning };
const POOL: Record<string, () => string> = { mana: m.engine_pool_mana, life: m.engine_pool_life, "energy shield": m.engine_pool_es };
const ATTR: Record<string, () => string> = {
  str: m.engine_attr_str,
  dex: m.engine_attr_dex,
  int: m.engine_attr_int,
  omni: m.engine_attr_omni,
  strength: m.engine_attr_strength,
  dexterity: m.engine_attr_dexterity,
  intelligence: m.engine_attr_intelligence,
  omniscience: m.engine_attr_omniscience,
};
const POB_POOL: Record<string, () => string> = {
  Life: m.engine_pob_pool_life,
  Mana: m.engine_pob_pool_mana,
  Rage: m.engine_pob_pool_rage,
  "Energy Shield": m.engine_pob_pool_es,
  "Runic Ward": m.engine_pob_pool_ward,
  "Energy Shield and Mana": m.engine_pob_pool_es_mana,
  "Unreserved life": m.engine_pob_pool_unreserved_life,
  "Unreserved Mana": m.engine_pob_pool_unreserved_mana,
};
const attr = (key: string) => token(ATTR, key.toLowerCase());

const RESIST_PARTS = [
  rule("{element} {value:n}% (cap {cap:n}%)", (p) => m.engine_res_capped({ element: token(ELEMENT, p.element), value: pct(p.value), cap: pct(p.cap) })),
  rule("{element} {value:n}% ({keep:n}% of DoT)", (p) => m.engine_res_dot({ element: token(ELEMENT, p.element), value: pct(p.value), keep: pct(p.keep) })),
  rule("{element} {value:n}%", (p) => m.engine_res_plain({ element: token(ELEMENT, p.element), value: pct(p.value) })),
];

const FROM = [
  rule("item {name} ({slot})", (p) => m.engine_from_item({ name: p.name, slot: slotLabel(p.slot) })),
  rule("gem {name} {level:n}", (p) => m.engine_from_gem({ name: p.name, level: p.level })),
  rule("lineage support {name} (group {group:n})", (p) => m.engine_from_lineage({ name: p.name, group: p.group })),
  rule("skill {name} (tier {tier:n}, group {group:n})", (p) => m.engine_from_skill_tier({ name: p.name, tier: p.tier, group: p.group })),
  rule("support {name} (tier {tier:n}, group {group:n})", (p) => m.engine_from_support_tier({ name: p.name, tier: p.tier, group: p.group })),
  rule("skill {name} {level:n} (group {group:n})", (p) => m.engine_from_skill_level({ name: p.name, level: p.level, group: p.group })),
  rule("support {name} {level:n} (group {group:n})", (p) => m.engine_from_support_level({ name: p.name, level: p.level, group: p.group })),
  rule("{count:n} {attr} support gems (5 each, one shared source)", (p) => m.engine_from_support_gems({ count: p.count, attr: attr(p.attr) })),
];

const each = (rules: Rule[], text: string, sep: string) => text.split(sep).map((part) => apply(rules, part) ?? part).join(sep);

const support = (name: string) => (name === "This support" ? m.engine_this_support() : name);
// The optional rule after the full stop is PoB's own gem description, which stays English.
const CANNOT_SUPPORT = [
  rule("{support} cannot support {skills}. {rule}", (p) => m.engine_cannot_support({ support: support(p.support), skills: p.skills, rule: ` ${p.rule}` })),
  rule("{support} cannot support {skills}.", (p) => m.engine_cannot_support({ support: support(p.support), skills: p.skills, rule: "" })),
];

const DISABLED: Record<string, () => string> = {
  "This skill requires a Shield": m.engine_d_shield,
  "This skill requires a Staff": m.engine_d_staff,
  "Main Hand weapon is not usable with this skill": m.engine_d_main_hand,
  "Off Hand weapon is not usable with this skill": m.engine_d_off_hand,
  "Weapon Types Need to be Different": m.engine_d_weapon_types,
  "No usable weapon equipped": m.engine_d_no_weapon,
  "Skills of this type are disabled": m.engine_d_type_disabled,
  "This skill is supported by more than one trigger": m.engine_d_two_triggers,
  "This skill requires reserving Mana": m.engine_d_reserve_mana,
  "No Saviour active skill found": m.engine_d_saviour,
  "No Tawhoa's Chosen active skill found": m.engine_d_tawhoa,
  "This skill is requires you to be phasing": m.engine_d_phasing,
};

const GEM_ERRORS = [
  rule("{gem} is not supported yet", (p) => m.engine_gem_unsupported({ gem: p.gem })),
  rule("{gem} cannot be used as an active skill", (p) => m.engine_gem_not_active({ gem: p.gem })),
];

// "Name: error" pairs; the name is game data.
function gemProblem(text: string): string {
  const at = text.indexOf(": ");
  if (at < 0) return text;
  const name = text.slice(0, at);
  return `${name === "gem" ? m.engine_gem_fallback() : name}: ${apply(GEM_ERRORS, text.slice(at + 2)) ?? text.slice(at + 2)}`;
}

function dpsStat(stat: string): string {
  const minion = /^Minion (.+)$/.exec(stat);
  return minion ? m.engine_w_minion_stat({ stat: statLabel(minion[1]) }) : statLabel(stat);
}

const WARNINGS = [
  rule("You have too many passive points allocated", () => m.engine_w_points()),
  rule("You have too many ascendancy points allocated", () => m.engine_w_asc()),
  rule("You have too many secondary ascendancy points allocated", () => m.engine_w_asc2()),
  rule("You have allocated {count:n} too many weapon set {set:n} passives", (p) => m.engine_w_weapon_set_over({ count: p.count, set: p.set })),
  rule("You have {count:n} Weapon set {set:n} passives available", (p) => m.engine_w_weapon_set_free({ count: p.count, set: p.set })),
  rule("You do not have enough {pool}% to use: {skills}", (p) => m.engine_w_cost_pct({ pool: token(POB_POOL, p.pool), skills: p.skills })),
  rule("You do not have enough {pool} to use: {skills}", (p) => m.engine_w_cost({ pool: token(POB_POOL, p.pool), skills: p.skills })),
  rule("You cannot pay Life costs of skills while You have Energy Shield and have Eternal Life allocated", () => m.engine_w_eternal_life()),
  rule("You may have too much cast speed or too little cooldown reduction to effectively use Vixen's Curse replacement", () => m.engine_w_vixen_speed()),
  rule("Vixen's calculation mode for Doom Blast is selected but you do not have Vixen's Entrapment Embroidered Gloves equipped", () => m.engine_w_vixen_gloves()),
  rule("You have more than one Aspect skill active", () => m.engine_w_aspect()),
  rule("You are exceeding jewel limit with the jewel {name}", (p) => m.engine_w_jewel_limit({ name: p.name })),
  rule("You are exceeding augment limit with: {name}", (p) => m.engine_w_augment_limit({ name: p.name })),
  rule("You have too many gems in your {group} socket group", (p) => m.engine_w_gems_group({ group: p.group })),
  rule("You have too many gems in your {slot} slot", (p) => m.engine_w_gems_slot({ slot: slotLabel(p.slot) })),
  rule("You have eligible items missing an anoint: {list}", (p) => m.engine_w_anoint({ list: p.list })),
  rule("You have too many {name} lineage support gems allocated. Max allowed is {max:n}. Locations: {list}", (p) => m.engine_w_lineage_at({ name: p.name, max: p.max, list: p.list.split(", ").map(slotLabel).join(", ") })),
  rule("You have too many {name} lineage support gems allocated. Max allowed is {max:n}.", (p) => m.engine_w_lineage({ name: p.name, max: p.max })),
  rule("You have too many gem groups allocated. Max allowed is {max:n}. You have {count:n} non-item/non-granted gem groups allocated.", (p) => m.engine_w_gem_groups({ max: p.max, count: p.count })),
  rule("{stat} exceeds in game limit", (p) => m.engine_w_dps_cap({ stat: dpsStat(p.stat) })),
  rule("You do not meet the {attr} requirement of your total {total} support gems.", (p) =>
    m.engine_w_attr_req({ attr: attr(p.attr), source: m.engine_w_attr_support({ attr: attr(p.total) }) }),
  ),
  rule("You do not meet the {attr} requirement of {source}", (p) => m.engine_w_attr_req({ attr: attr(p.attr), source: p.source })),
  rule("You do not have enough Accuracy for Precise Technique", () => m.engine_w_precise()),
  rule("Your unreserved Life is below 1", () => m.engine_w_life_low()),
  rule("Your unreserved Mana is negative", () => m.engine_w_mana_negative()),
  rule("Your unreserved Spirit is negative", () => m.engine_w_spirit_negative()),
];

const ANTI_RARITY: Record<string, () => string> = { NORMAL: m.items_rarity_normal, MAGIC: m.items_rarity_magic, RARE: m.items_rarity_rare, UNIQUE: m.items_rarity_unique };

const HEALTH = [
  rule("{share:n}% of hit damage bypasses Energy Shield with Chaos Inoculation (1 Life)", (p) => m.engine_anti_ci_bypass({ share: p.share })),
  rule("Precise Technique is inactive: Accuracy ({accuracy:n}) is not higher than maximum Life ({life:n})", (p) => m.engine_anti_precise({ accuracy: p.accuracy, life: p.life })),
  rule("Energy Shield ({es:n}) exceeds Evasion ({evasion:n}) with Ghost Dance", (p) => m.engine_anti_ghost_dance({ es: p.es, evasion: p.evasion })),
  rule("Energy Shield ({es:n}) exceeds Armour ({armour:n}) with {name}", (p) => m.engine_anti_armour({ es: p.es, armour: p.armour, name: p.name })),
  rule("Hollow Palm Technique is allocated while a weapon or off-hand item is equipped", () => m.engine_anti_hollow_palm()),
  rule("Smith's Masterwork requires a Normal Body Armour, but {name} is {rarity}", (p) => m.engine_anti_smith({ name: p.name === "the equipped chest" ? m.engine_anti_equipped_chest() : p.name, rarity: token(ANTI_RARITY, p.rarity) })),
  rule("Embrace the Night sets Spirit to 0, but {spirit:n} Spirit is reserved", (p) => m.engine_anti_no_spirit({ spirit: p.spirit })),
  rule("Lightning Resistance is +{resist:n}% with Doryani's Prototype", (p) => m.engine_anti_doryani({ resist: p.resist })),
  rule("{count:n} regular jewel(s) socketed in the tree do nothing under 'That didn't happen!'", (p) => m.engine_anti_jewels({ count: p.count })),
  rule("below cap: {list}", (p) => m.engine_below_cap({ list: each(RESIST_PARTS, p.list, ", ") })),
  rule("below the 75% cap: {list}", (p) => m.engine_below_75({ list: each(RESIST_PARTS, p.list, ", ") })),
  rule("hits converted, but negative resistance still applies to damage over time: {list}", (p) => m.engine_dot_only_resist({ list: each(RESIST_PARTS, p.list, ", ") })),
  rule("chaos resistance is {value:n}% ({share:n}% of elemental damage is taken as chaos)", (p) => m.engine_chaos_ele({ value: pct(p.value), share: pct(p.share) })),
  rule("chaos hits are converted, but chaos resistance is {value:n}% against chaos DoT ({keep:n}%)", (p) => m.engine_chaos_dot({ value: pct(p.value), keep: pct(p.keep) })),
  rule("chaos resistance is {value:n}%", (p) => m.engine_chaos_low({ value: pct(p.value) })),
  rule("{spent:n} passive points spent but at level {level:n} the maximum is {max:n}", (p) => m.engine_points_over({ spent: p.spent, level: p.level, max: p.max })),
  rule("{spent:n} of {available:n} available passive points spent", (p) => m.engine_points_unspent({ spent: p.spent, available: p.available })),
  rule("no ascendancy chosen", () => m.engine_no_ascendancy()),
  rule("ascendancy ({name}, {points:n} point(s)) is not obtainable at level {level:n}", (p) =>
    m.engine_ascendancy_unobtainable({ name: p.name === "chosen" ? m.engine_ascendancy_chosen() : p.name, points: p.points, level: p.level }),
  ),
  rule("{used:n} ascendancy points allocated, but level {level:n} expects at most {max:n}", (p) =>
    m.engine_ascendancy_over({ used: p.used, level: p.level, max: p.max }),
  ),
  rule("{skill} has {count:n} supports at level {level:n} (base sockets: {base:n}; Lesser Jeweller's Orbs drop around Act 3 / level 25+)", (p) =>
    m.engine_supports_at_level({ skill: p.skill, count: p.count, level: p.level, base: p.base }),
  ),
  rule("{used:n} of {expected:n} expected ascendancy points allocated (level {level:n})", (p) => m.engine_ascendancy_points({ used: p.used, expected: p.expected, level: p.level })),
  rule("main skill {skill} has {count:n} support(s) (expected {target:n}+ at level {level:n})", (p) => m.engine_supports_poe2({ skill: p.skill, count: p.count, target: p.target, level: p.level })),
  rule("main skill {skill} has {count:n} effective support(s)", (p) => m.engine_supports_poe1({ skill: p.skill, count: p.count })),
  rule("{gem} in group {group:n} does nothing: {reason}", (p) => m.engine_dead_support({ gem: p.gem, group: p.group, reason: apply(CANNOT_SUPPORT, p.reason) ?? p.reason })),
  rule("the main skill costs more {pool} than is left unreserved", (p) => m.engine_cost_over({ pool: token(POOL, p.pool) })),
  rule("PoB disables the main skill: {reason}", (p) => m.engine_main_disabled({ reason: token(DISABLED, p.reason) })),
  rule("{count:n} skills need a keypress", (p) => m.engine_keypress({ count: p.count })),
  rule("{empty:n} of {total:n} flask slots empty", (p) => m.engine_flasks_empty({ empty: p.empty, total: p.total })),
  rule("no pantheon gods chosen", () => m.engine_no_pantheon()),
  rule("spirit is over-reserved by {over:n} ({reserved:n} reserved of {spirit:n})", (p) => m.engine_spirit_over({ over: p.over, reserved: p.reserved, spirit: p.spirit })),
  rule("{free:n} of {spirit:n} spirit unreserved", (p) => m.engine_spirit_free({ free: p.free, spirit: p.spirit })),
  rule("{empty:n} of {limit:n} charm slots empty", (p) => m.engine_charms_empty({ empty: p.empty, limit: p.limit })),
  rule("{count:n} charms equipped but the character allows {limit:n} charm slot(s)", (p) => m.engine_charms_over({ count: p.count, limit: p.limit })),
  rule("energy shield {es:n} at level {level:n} (Chaos Inoculation)", (p) => m.engine_pool_ci({ es: p.es, level: p.level })),
  rule("life {life:n} at level {level:n} (Eldritch Battery moves energy shield to mana)", (p) => m.engine_pool_eb({ life: p.life, level: p.level })),
  rule("life {life:n} and energy shield {es:n} at level {level:n}", (p) => m.engine_pool_low({ life: p.life, es: p.es, level: p.level })),
  rule("Righteous Fire cannot run with Chaos Inoculation", () => m.engine_rf_ci()),
  rule("Righteous Fire outburns recovery (net {net:n}/s)", (p) => m.engine_rf_net({ net: p.net })),
  rule("movement speed is {value:n}% (Quicksilver Flask not active in PoB)", (p) => m.engine_move_quicksilver({ value: pct(p.value) })),
  rule("movement speed is {value:n}%", (p) => m.engine_move({ value: pct(p.value) })),
  rule("character level {need:n} needed, the build is level {have:n} (from {from})", (p) => m.engine_level_short({ need: p.need, have: p.have, from: apply(FROM, p.from) ?? p.from })),
  rule("{count:n} affix(es) spent on reduced attribute requirements: {list}", (p) => m.engine_reduced_attr({ count: p.count, list: p.list })),
  rule("{count:n} gem problem(s): {list}", (p) => m.engine_gem_problems({ count: p.count, list: p.list.split("; ").map(gemProblem).join("; ") })),
  rule("{attr} {need:n} needed, {have:n} available (from {from})", (p) => m.engine_attr_short({ attr: attr(p.attr), need: p.need, have: p.have, from: apply(FROM, p.from) ?? p.from })),
];

const FIX_NOTE = " Note: PoB defaults to the Act 10 -60% penalty; lower it on the Config tab if still in the campaign.";

const FIXES: Record<string, () => string> = {
  "Any hit that bypasses energy shield kills a 1-life character unless Mind Over Matter or Eternal Life catches it. Remove the ES-bypass item (such as Atziri's Disdain) or drop Chaos Inoculation.": m.engine_anti_fix_ci_bypass,
  "Raise Accuracy above maximum Life (Precision, accuracy on gear or tree) to re-enable the 40% more attack damage multiplier.": m.engine_anti_fix_precise,
  "Ghost Dance prevents recovering Energy Shield above your Evasion Rating. Raise Evasion or trim excess Energy Shield.": m.engine_anti_fix_ghost_dance,
  "Hollow Palm only works while both hand slots are empty. Unequip Weapon 1 and Weapon 2, or refund Hollow Palm Technique.": m.engine_anti_fix_hollow_palm,
  "Equip a Normal (white) Body Armour so Smith's Masterwork forged bonuses apply.": m.engine_anti_fix_smith,
  "Disable spirit-reserving persistent buffs, minions or meta gems, or drop Embrace the Night.": m.engine_anti_fix_no_spirit,
  "Doryani's Prototype sets nearby enemies' Lightning Resistance equal to yours. Lower your Lightning Resistance (ideally deep negative) to multiply damage.": m.engine_anti_fix_doryani,
  "Refund those jewel sockets or replace them with cluster jewels.": m.engine_anti_fix_jewels,
  "Imported builds sometimes omit campaign quest Spirit (30 after Act 1, 60 after Act 3, 100 after Act 5). On a 1.0 tree, take the campaign rewards around the class start, or trim reservations / add Spirit on sceptre, amulet or body armour.": m.engine_anti_fix_quest_spirit,
  "Characters start at -50%. Quest rewards first, then suffixes on belt, boots, rings and body armour. An elemental rune in an armour piece is +14%.": m.engine_fix_res_poe2,
  "Your fire resistance also raises cold and lightning resistance. Stack fire resistance on gear or a Ruby Flask to cap all three.": m.engine_fix_res_fire_all,
  "The campaign leaves -60% after Act 10. Resistance suffixes on rings, amulet, belt, boots, gloves and helmet close it; a Purity aura or a resistance flask covers a gap.": m.engine_fix_res_poe1,
  "Hit damage is fully shifted away from these elements, so only matching ground effects or DoTs still use this resistance.": m.engine_fix_res_dot,
  "Elemental damage shifted to chaos uses chaos resistance instead of elemental resistance. Cap chaos resistance first.": m.engine_fix_chaos_ele,
  "Chaos hits are fully shifted away, so only chaos damage over time still uses chaos resistance.": m.engine_fix_chaos_dot,
  "Chaos damage removes twice as much energy shield, and poison bypasses it entirely.": m.engine_fix_chaos_poe2,
  "Chaos damage is blocked by energy shield on this build, but negative chaos resistance still multiplies hits against your pool.": m.engine_fix_chaos_es,
  "Chaos damage bypasses energy shield and hits life directly.": m.engine_fix_chaos_poe1,
  "Either the level is unset or the tree is over budget. Call set_level if the level is wrong.": m.engine_fix_points_over,
  "Unspent points.": m.engine_fix_points_unspent,
  "Ascendancies carry 8 points of build-defining bonuses and are usually the reason to pick a class.": m.engine_fix_ascendancy,
  "The first Trial of the Sekhemas unlocks in Act 2 around level 22. Clear the ascendancy or raise the character level.": m.engine_fix_trial_poe2,
  "The Normal Labyrinth unlocks in Act 3 around level 33. Clear the ascendancy or raise the character level.": m.engine_fix_lab_poe1,
  "Lower ascendancy points to match the trials/labyrinths available at this level, or raise character level.": m.engine_fix_ascendancy_over,
  "Trim to 2 supports per skill for Act 1\u20132, or note that extra sockets require traded Jeweller's Orbs.": m.engine_fix_supports_early,
  "Replace with an item or gem obtainable at this level (list_gems, list_valid_supports, list_bases), run set_gem_levels, or call set_level if planned for a higher level.": m.engine_fix_over_level,
  "Published builds scale supports with Jeweller's Orbs through the campaign and run 4-5 in endgame. Call list_valid_supports for the legal options.": m.engine_fix_supports_poe2,
  "246 of 324 ladder characters in our PoE1 corpus run their largest link with 5 supports, a 6-link. Call list_valid_supports for the legal options.": m.engine_fix_supports_poe1,
  "Replace it with a support from list_valid_supports for that group.": m.engine_fix_dead_support,
  "PoB counts the skill as unusable. Drop or swap a reservation, move a reservation to another pool, add reservation efficiency, or enable any reduced-cost flask or Inspiration charges on Config.": m.engine_fix_cost,
  "Path of Building shows this warning in its sidebar. Fix it before judging the numbers.": m.engine_fix_pob_warning,
  "Equip what the skill needs, or choose another main skill with set_main_skill.": m.engine_fix_main_disabled,
  "Most builds settle at 4-5. Extra power is usually better spent on a persistent buff, trigger or meta gem.": m.engine_fix_keypress_poe2,
  "Nine in ten builds in our PoE1 corpus press 10 skills or fewer. Extra power is usually better spent on an aura, a trigger setup or a guard skill.": m.engine_fix_keypress_poe1,
  "Utility flasks (resistance, armour, evasion or quicksilver) cover most gaps. Flasks with 'used when' enchants need no keypress.": m.engine_fix_flasks_ci,
  "A life flask, a resistance or armour utility flask and a quicksilver flask cover most gaps. Flasks with 'used when' enchants need no keypress.": m.engine_fix_flasks,
  "Pantheon powers are free defences unlocked in the campaign; set them on the Config tab so the calculation includes them.": m.engine_fix_pantheon,
  "Disable or trim a persistent buff, minion or meta gem, or add spirit on sceptre, amulet or body armour.": m.engine_fix_spirit_over,
  "Spirit is only useful when spent. A herald reserves 30; meta gems reserve more.": m.engine_fix_spirit_free,
  "Charms trigger automatically and are the cheapest answer to a specific ailment. Unique charms add a large rider on top.": m.engine_fix_charms_empty,
  "Oasis sets your charm limit to 0, so equipped charms do nothing.": m.engine_fix_charms_oasis,
  "The extra charms do nothing. Charm slots are a belt property; a Heavy Belt base can carry up to 3.": m.engine_fix_charms_over,
  "Chaos Inoculation sets maximum life to 1, so energy shield is your entire hit pool.": m.engine_fix_pool_ci,
  "Without Mind Over Matter, energy shield under Eldritch Battery does not protect life against hits.": m.engine_fix_pool_eb,
  "Defensive pools are very low for this level.": m.engine_fix_pool_low,
  "Righteous Fire shuts off at 1 life. Drop Chaos Inoculation or swap Righteous Fire.": m.engine_fix_rf_ci,
  "Raise maximum fire resistance, add life or energy shield regeneration, or enable active recovery buffs on the Config tab.": m.engine_fix_rf_net,
  "Toggle your Quicksilver Flask active on the Items tab to include its movement speed, or add movement speed on boots.": m.engine_fix_move_quicksilver,
  "Kaom's Roots carries no movement speed by design; rely on travel skills or a Quicksilver Flask.": m.engine_fix_move_kaom,
  "Your travel skill covers movement, though boots movement speed still speeds up dodging and Shield Charge.": m.engine_fix_move_travel,
  "57 of 63 published builds carry movement speed on boots, usually 20-35%. It shortens the campaign and is a primary avoidance layer.": m.engine_fix_move_poe2,
  "317 of 327 ladder characters in our PoE1 corpus have at least +15% and 302 at least +30%, counting their flasks as active as PoB does. It shortens the campaign and is a primary avoidance layer.": m.engine_fix_move_poe1,
  "The requirement is the highest single source, not a sum. Meet it with attribute travel nodes, an attribute affix, or a lower gem level; or swap the binding item or gem.": m.engine_fix_attr,
  "set_gem_levels lowers gems to what the level allows; swap the item for one the character can wear, or call set_level if the build is planned for a higher level.": m.engine_fix_level,
  "Usually a dead affix: the same suffix slot could carry resistance, life or an attribute, which meets the requirement and adds something. Keep it only when the item is otherwise the best available and nothing else would meet the requirement.": m.engine_fix_reduced_attr,
  "PoB sets these for a gem name it does not recognise, or a support where an active skill is needed. Fix the name, or replace the gem.": m.engine_fix_gems,
};

const ENGINE_STATES: Record<EngineStatus["state"], () => string> = {
  booting: m.status_engine_booting,
  ready: m.status_engine_ready,
  error: m.status_engine_error,
  stopped: m.status_engine_stopped,
};

export function engineStateLabel(state: EngineStatus["state"] | undefined): string {
  return state ? ENGINE_STATES[state]() : "…";
}

/** A PoB sidebar warning; colour codes are dropped once a line is translated. */
export function pobWarningText(text: string): string {
  if (english()) return text;
  return apply(WARNINGS, stripPobText(text)) ?? text;
}

/** A build health finding's message. PoB's own warnings pass through it too. */
export function healthMessage(text: string): string {
  if (english()) return text;
  return apply(HEALTH, text) ?? apply(WARNINGS, text) ?? text;
}

export function healthFix(text: string): string {
  if (english()) return text;
  if (text.endsWith(FIX_NOTE)) {
    const base = text.slice(0, -FIX_NOTE.length);
    return `${FIXES[base]?.() ?? base} ${m.engine_fix_res_note()}`;
  }
  const armour = /^(Divine Shield|Scarred Faith) prevents recovering Energy Shield above your Armour\. Raise Armour or trim excess Energy Shield\.$/.exec(text);
  if (armour) return m.engine_anti_fix_armour({ name: armour[1] });
  return FIXES[text]?.() ?? text;
}

export function gemErrorText(text: string): string {
  if (english()) return text;
  return apply(GEM_ERRORS, text) ?? text;
}

export function unsupportedText(text: string): string {
  if (english()) return text;
  return apply(CANNOT_SUPPORT, text) ?? text;
}

const GRANTED = [
  rule("default attack of {weapon}; comes with the weapon, not a gem", (p) =>
    m.engine_granted_default({ weapon: p.weapon === "the weapon" ? m.engine_granted_weapon_fallback() : p.weapon }),
  ),
  rule("comes with {weapon}, not a gem", (p) => m.engine_granted_weapon({ weapon: p.weapon })),
  rule("granted by an item or effect, not a gem", () => m.engine_granted_item()),
];

export function grantedText(text: string): string {
  if (english()) return text;
  return apply(GRANTED, text) ?? text;
}

const OPTIMISER_NOTES = [
  rule("starting", () => m.engine_opt_starting()),
  rule("done", () => m.engine_opt_done()),
  rule("{slot}: affix {step:n} of {steps:n}, {count:n} candidates scored", (p) =>
    m.engine_opt_gear_step({ slot: slotLabel(p.slot), step: p.step, steps: p.steps, count: p.count }),
  ),
  rule("{skill}: slot {group:n}, pass {pass:n}/{passes:n} ({done:n}/{total:n} supports)", (p) =>
    m.engine_opt_skill_step({ skill: p.skill, group: p.group, pass: p.pass, passes: p.passes, done: p.done, total: p.total }),
  ),
];

/** A gear or skill optimiser progress note; a bare slot name is a slot label. */
export function optimiserNote(text: string): string {
  if (english()) return text;
  return apply(OPTIMISER_NOTES, text) ?? slotLabel(text);
}

const OPTIMISER_REASONS = [
  rule("kept empty for Hollow Palm Technique", () => m.engine_skip_hollow_palm()),
  rule("kept Normal for Smith's Masterwork", () => m.engine_skip_smith()),
  rule("not a gear slot", () => m.engine_skip_not_gear()),
  rule("the current item scores higher once the new one is equipped", () => m.engine_skip_scores_higher_equipped()),
  rule("no such slot", () => m.engine_skip_no_slot()),
  rule("unique kept", () => m.engine_skip_unique()),
  rule("base not found: {name}", (p) => m.engine_skip_base_missing({ name: p.name })),
  rule("base takes no affixes", () => m.engine_skip_no_affixes()),
  rule("no affix improved the build", () => m.engine_skip_no_improvement()),
  rule("the current item scores higher", () => m.engine_skip_scores_higher()),
  rule("no weapon base for the main skill at level {level:n}", (p) => m.engine_skip_no_weapon({ level: p.level })),
  rule("two-handed weapon in Weapon 1", () => m.engine_skip_two_handed()),
  rule("no skill needs a shield", () => m.engine_skip_no_shield_need()),
  rule("no shield base at level {level:n}", (p) => m.engine_skip_no_shield({ level: p.level })),
  rule("no {kind} base at level {level:n}", (p) => m.engine_skip_no_base({ kind: p.kind.replace(/^[^:]+/, slotLabel), level: p.level })),
  rule("slot is not optimized", () => m.engine_skip_not_optimised()),
  rule("group is disabled", () => m.engine_skip_group_disabled()),
  rule("no active skill in group", () => m.engine_skip_no_active()),
  rule("no unlocked support gems", () => m.engine_skip_no_supports()),
];

export function optimiserReason(text: string): string {
  if (english()) return text;
  return apply(OPTIMISER_REASONS, text) ?? text;
}

/** The engine's "Group N" fallback for an unlabelled socket group. */
export function groupLabel(text: string): string {
  if (english()) return text;
  const g = /^Group (\d+)$/.exec(text);
  return g ? m.engine_opt_group({ n: g[1] }) : text;
}

const TREE_KIND: Record<string, () => string> = { keystones: m.engine_tree_keystones, "jewel sockets": m.engine_tree_sockets };
const TREE_BLOCKS = [
  rule("Cannot allocate {kind} while weapon set {set:n} is selected", (p) => m.engine_tree_block_set({ kind: token(TREE_KIND, p.kind), set: p.set })),
  rule("Cannot allocate {kind} connected to weapon set passives", (p) => m.engine_tree_block_connected({ kind: token(TREE_KIND, p.kind) })),
  rule("Cannot remove main tree {kind} while weapon set {set:n} is selected", (p) => m.engine_tree_block_remove({ kind: token(TREE_KIND, p.kind), set: p.set })),
  rule("No path reaches this node in weapon set {set:n}", (p) => m.engine_tree_no_path({ set: p.set })),
];

export function treeBlockedText(text: string): string {
  if (english()) return text;
  return apply(TREE_BLOCKS, text) ?? text;
}

const TRADE_ERRORS = [
  rule("Invalid URL", () => m.engine_trade_invalid_url()),
  rule("Response code: {code}", (p) => m.engine_trade_response_code({ code: p.code })),
  rule("this row has no trade results", () => m.engine_trade_no_results()),
  rule("that trade request is no longer wanted", () => m.engine_trade_not_wanted()),
  rule("Failed to Get Trade response", () => m.engine_trade_failed_response()),
  rule("Encountered unknown error, check console for details.", () => m.engine_trade_unknown()),
  rule("Authorization is invalid. Please Re-Log and reset", () => m.engine_trade_auth()),
  rule("JSON Parse Error: {detail}", (p) => m.engine_trade_json({ detail: p.detail })),
  rule("Failed to Get Trade Items: {detail}", (p) => m.engine_trade_items_failed({ detail: p.detail })),
  rule("Failed to parse trade leagues JSON", () => m.engine_trade_leagues()),
  rule("Please re-authenticate", () => m.engine_trade_reauth()),
];

/** A trade row error; PoB puts a hint on its own line after some of them. */
export function tradeErrorText(text: string): string {
  if (english()) return text;
  return text
    .split("\n")
    .map((line) => apply(TRADE_ERRORS, line) ?? line)
    .join("\n");
}

const LISTED: Record<string, () => string> = {
  "Instant Buyout": m.engine_listed_instant,
  "Instant Buyout & In Person": m.engine_listed_instant_person,
  "In Person (Online)": m.engine_listed_person,
  Any: m.engine_listed_any,
};

export function listedLabel(text: string): string {
  return english() ? text : token(LISTED, text);
}

/** "Keystone: socket id"; class and keystone names are game data. */
export function timelessSocketLabel(text: string): string {
  if (english()) return text;
  return text.replace(/^Unknown: /, `${m.engine_timeless_unknown()}: `);
}

export function timelessOption(text: string): string {
  return !english() && text === "Any" ? m.engine_timeless_any() : text;
}

const TIMELESS_STAT: Record<string, () => string> = {
  Strength: m.engine_attr_strength,
  Dexterity: m.engine_attr_dexterity,
  Devotion: m.engine_timeless_devotion,
};

export function timelessName(text: string): string {
  if (english()) return text;
  const g = /^Total (Strength|Dexterity|Devotion)$/.exec(text);
  return g ? m.engine_timeless_total({ stat: token(TIMELESS_STAT, g[1]) }) : text;
}

export function timelessStat(text: string): string {
  if (english()) return text;
  const g = /^Every addition to (Strength|Dexterity|Devotion) around the socket, counted together$/.exec(text);
  return g ? m.engine_timeless_total_stats({ stat: token(TIMELESS_STAT, g[1]) }) : text;
}

const NODE_TYPE: Record<string, () => string> = {
  Normal: m.engine_node_normal,
  Notable: m.engine_node_notable,
  Keystone: m.engine_node_keystone,
  Mastery: m.engine_node_mastery,
};
const MOD_SOURCES = [
  rule("Bloodline {type} Node", (p) => m.engine_source_bloodline_node({ type: token(NODE_TYPE, p.type) })),
  rule("Ascendancy {type} Node", (p) => m.engine_source_ascendancy_node({ type: token(NODE_TYPE, p.type) })),
  rule("{type} Node", (p) => m.engine_source_node({ type: token(NODE_TYPE, p.type) })),
  rule("Crafted mod", () => m.engine_source_crafted()),
  rule("Item mod", () => m.engine_source_item()),
  rule("Veiled mod", () => m.engine_source_veiled()),
];

export function modSourceText(text: string): string {
  if (english()) return text;
  return apply(MOD_SOURCES, text) ?? text;
}

/** Fallback names the party tab uses for a passive without a name of its own. */
export function partySourceText(text: string): string {
  if (english()) return text;
  if (text === "Cluster jewel passive") return m.engine_party_cluster_passive();
  return text === "Passive skill" ? m.engine_party_passive() : text;
}

export function compareLabel(text: string): string {
  return !english() && text === "This build" ? m.engine_compare_this_build() : text;
}

const UTILITY_SUPPORT: Record<string, () => string> = {
  "trigger": m.engine_utility_trigger,
  "coverage": m.engine_utility_coverage,
  "sustain": m.engine_utility_sustain,
  "defence": m.engine_utility_defence,
  "uptime": m.engine_utility_uptime,
  "enables triggers, totems, traps, mines, brands, curses, or reservations": m.engine_utility_reason_trigger,
  "provides clear coverage (projectiles, chain, fork, pierce, area, or proliferation) not captured by single-target DPS": m.engine_utility_reason_coverage,
  "provides resource or recovery sustain (cost reduction, leech, or regeneration)": m.engine_utility_reason_sustain,
  "provides defensive or crowd-control utility (fortify, blind, maim, minion survival, or culling)": m.engine_utility_reason_defence,
  "provides buff duration, cooldown recovery, charge generation, or rarity utility": m.engine_utility_reason_uptime,
  "changes how the skill is delivered (trigger, totem, trap, mine, brand, or aura)": m.engine_utility_reason_conversion,
};

const UTILITY_WARNINGS = [
  rule("Replaces {role} support ({name}): {reason}. Verify clear, uptime, or feel before applying.", (p) =>
    m.engine_utility_replace_warning({ role: token(UTILITY_SUPPORT, p.role), name: p.name, reason: token(UTILITY_SUPPORT, p.reason) }),
  ),
];

export function utilitySupportText(text: string): string {
  if (english()) return text;
  return apply(UTILITY_WARNINGS, text) ?? token(UTILITY_SUPPORT, text);
}
