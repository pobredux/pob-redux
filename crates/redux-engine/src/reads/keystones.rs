//! What the keystones, ascendancy passives and uniques of a build change about how it works.

use std::collections::BTreeSet;

use redux_core::{Build, ItemRarity, Result};
use redux_mods::{BreakdownSink, EvalContext, ModType, StatId};

use super::items::Numbers;
use super::jewels::names_of;
use super::sidebar::Panel;
use super::skills::Groups;
use super::tree_words::NodeType;
use super::Read;

/// Modifiers that only this summary counts.
pub(crate) const STATS: &[&str] = &[
    "AncestralBond", "ArcaneArchery", "CannotEvade", "CannotRecoverLifeOutsideLeech", "CharmLimit", "ChaosEnergyShieldBypass", "ColdEnergyShieldBypass", "ColdResist",
    "DamageInsteadReservesLife", "EnergyShieldProtectsMana", "EternalLife", "EvasionConvertToArmour", "FireEnergyShieldBypass",
    "FireResConvertToCold", "FireResConvertToLightning", "FireResist", "FlaskChargesGeneratedPerEmptyFlask", "GhostReaver", "IronReflexes",
    "LifeConvertToEnergyShield", "LifeFlaskAppliesToEnergyShield", "LifeLeechAppliesToEnergyShield", "LightningEnergyShieldBypass", "LightningResist",
    "NeverCrit", "NoEnergyShieldRecharge", "NoExtraCritDamage", "PhysicalEnergyShieldBypass", "SelfIgnoreChaosResistance", "SelfIgnoreColdResistance",
    "SelfIgnoreFireResistance", "SelfIgnoreLightningResistance", "Spirit", "ZealotsOath",
];

pub(super) const ELEMENTS: [&str; 4] = ["Fire", "Cold", "Lightning", "Chaos"];
const LIGHTNING: usize = 2;
pub(super) const CHAOS: usize = 3;
const USUAL_MAX: f64 = 75.0;

pub(super) struct Resist {
    pub hit_keep: f64,
    pub dot_keep: f64,
    pub is_ignored: bool,
    pub value: f64,
    pub target: f64,
    pub most: f64,
    /// The build has no use for this resistance.
    pub skip: bool,
    pub dot_only: bool,
}

pub(super) struct Profile {
    pub poe2: bool,
    pub chaos_immune: bool,
    pub no_mana: bool,
    pub es_to_mana: f64,
    pub es_protects_mana: bool,
    pub mana_first: f64,
    pub evasion_to_armour: f64,
    pub chaos_not_bypass_es: bool,
    pub fire_res_to_cold_lightning: bool,
    pub valako_max_fire_res: bool,
    pub no_life_recovery_outside_leech: bool,
    pub dissolution: bool,
    pub agnostic: bool,
    pub giants_blood: bool,
    pub empty_flask_charges: bool,
    pub ancestral_bond: bool,
    pub eternal_life: bool,
    pub omni_req: bool,
    pub ignore_attr_req: bool,
    pub charm_limit_override_zero: bool,
    pub empty_charm_scaling: bool,
    pub life_to_es: f64,
    pub life_flask_to_es: bool,
    pub life_leech_to_es: bool,
    pub zealots_oath: bool,
    pub no_es_recharge: bool,
    pub no_es: bool,
    pub no_spirit: bool,
    pub cannot_gain_spirit_from_equipment: bool,
    pub es_bypass: f64,
    pub never_crit: bool,
    pub no_extra_crit_damage: bool,
    pub no_dot: bool,
    pub cannot_evade: bool,
    pub doryani_prototype: bool,
    pub hollow_palm: bool,
    pub arcane_archery: bool,
    pub lord_of_the_wilds: bool,
    pub smith_masterwork: bool,
    pub escape_artist: bool,
    pub crimson_power_poe2: bool,
    pub amazon_crit: bool,
    pub undeniable: bool,
    pub oath_of_the_maji: bool,
    pub precursors_release: bool,
    pub delirious_no_normal_jewels: bool,
    pub avatar_of_fire: bool,
    pub resists: [Resist; 4],
    pub ele_to_chaos: f64,
    pub only_element: Option<&'static str>,
    pub names: Vec<String>,
    keystones: BTreeSet<String>,
    uniques: BTreeSet<String>,
}

struct Unseen;

impl BreakdownSink for Unseen {
    fn begin(&mut self, _: StatId, _: ModType) {}

    fn record(&mut self, _: StatId, _: ModType, _: f64, _: u32) {}
}

impl Numbers<'_> {
    /// The value a modifier sets a stat to.
    fn set_to(&self, name: &str) -> Option<f64> {
        let store = self.view.base.mod_db.overlay(&[]);
        let context: &EvalContext = self.context();
        self.engine.parser().resolve_pob_stat(name, None).iter().find_map(|&stat| store.override_val(stat, context, &mut Unseen))
    }
}

impl Groups<'_> {
    /// The keystones that the build has, taken or granted, by name.
    fn keystones(&self, read: &Read, build: &Build) -> Result<Vec<String>> {
        let on = &self.on;
        let lines = read.active_lines(build)?;
        let named = lines.iter().filter_map(|line| on.tree.keystone_by_name(line)).map(|node| node.id);
        let ids = on.taken.iter().copied().chain(read.granted_passives(on.tree)?).chain(named);
        let own: BTreeSet<String> = ids.filter_map(|id| on.node(id)).filter(|node| node.kind == NodeType::Keystone).map(|node| node.name).collect();
        Ok(own.into_iter().collect())
    }
}

impl Profile {
    pub(super) fn of(read: &Read, build: &Build, panel: &Panel, groups: &Groups) -> Result<Self> {
        let poe2 = read.is_poe2();
        let numbers = Numbers::new(read.engine, panel.view(), build);
        let base = |name: &str| numbers.base(name);
        let flag = |name: &str| numbers.flag(name);
        let stat = |name: &str| panel.value(false, name);
        let names = groups.keystones(read, build)?;
        let keystones: BTreeSet<String> = names.iter().cloned().collect();
        let on = &groups.on;
        let taken = on.taken.iter().filter_map(|&id| on.node(id)).filter(|node| node.ascendancy.is_some() && node.kind == NodeType::Notable);
        let ascendancy: BTreeSet<String> = taken.map(|node| node.name).collect();
        let disabled = redux_calc::disabled_slots(build);
        let slots = build.active_item_set_ref().into_iter().flat_map(|set| &set.slots);
        let slots = slots.filter(|(slot, _)| !slot.contains("Swap") && !slot.contains("Set 3") && !disabled.contains(slot)).filter_map(|(_, id)| build.items.get(id));
        let worn = slots.chain(build.socketed_jewels().into_iter().map(|(_, item)| item));
        let worn = worn.filter(|item| matches!(item.rarity, ItemRarity::Unique | ItemRarity::Relic)).map(names_of);
        let uniques: BTreeSet<String> = worn.map(|(name, title)| title.map_or(name, str::to_string)).collect();
        let holds = |name: &str| keystones.contains(name);
        let wears = |name: &str| uniques.contains(name);
        let ascended = |name: &str| ascendancy.contains(name);

        let chaos_immune = holds("Chaos Inoculation");
        let taken_as = |from: usize, to: &str, on_hit: bool| {
            let past_hits = |name: &str| base(name) - numbers.for_hits(name);
            let mut own = past_hits(&format!("{}DamageTakenAs{to}", ELEMENTS[from]));
            if from != CHAOS {
                own += past_hits(&format!("ElementalDamageTakenAs{to}"));
            }
            if on_hit { stat(&format!("Step{}TakenAs{to}", ELEMENTS[from])) * 100.0 } else { own }
        };
        let kept = |from: usize, on_hit: bool| {
            let others = ["Physical", "Lightning", "Cold", "Fire", "Chaos"].into_iter().filter(|to| *to != ELEMENTS[from]);
            (100.0 - others.map(|to| taken_as(from, to, on_hit)).sum::<f64>()).max(0.0)
        };
        let resists = std::array::from_fn(|at| {
            let name = format!("{}Resist", ELEMENTS[at]);
            let (hit_keep, dot_keep) = (kept(at, true), kept(at, false));
            let is_ignored = flag(&format!("SelfIgnore{}Resistance", ELEMENTS[at]));
            let value = stat(&name);
            let max = if panel.has(false, &format!("Missing{name}")) { value + stat(&format!("Missing{name}")) } else { USUAL_MAX };
            let skip = at == CHAOS && chaos_immune || is_ignored || numbers.set_to(&name).is_some() || hit_keep <= 0.0 && dot_keep <= 0.0;
            Resist { hit_keep, dot_keep, is_ignored, value, target: max.min(USUAL_MAX), most: max, skip, dot_only: !skip && hit_keep <= 0.0 && dot_keep > 0.0 }
        });
        let ele_to_chaos = (0..CHAOS).flat_map(|from| [taken_as(from, "Chaos", true), taken_as(from, "Chaos", false)]).fold(0.0, f64::max);
        let bypassed = ["Physical", "Fire", "Cold", "Lightning", "Chaos"].into_iter().filter(|kind| !(chaos_immune && *kind == "Chaos"));
        let es_bypass = bypassed.map(|kind| base(&format!("{kind}EnergyShieldBypass"))).fold(0.0, f64::max);
        let es_to_mana = if poe2 && flag("EldritchBattery") { 100.0 } else { 0.0 };
        let mana_first = base("DamageTakenFromManaBeforeLife").min(100.0);
        let evasion_to_armour = match poe2 {
            true => base("EvasionConvertToArmour").min(100.0),
            false if flag("IronReflexes") => 100.0,
            false => 0.0,
        };
        let empty_charm_scaling = poe2 && read.active_lines(build)?.iter().any(|line| line.to_ascii_lowercase().contains("empty charm slot"));
        let doryani_prototype = wears("Doryani's Prototype");
        let avatar_of_fire = holds("Avatar of Fire");
        let only_element = match () {
            () if avatar_of_fire || holds("Voracious Flame") => Some("Fire"),
            () if holds("Bitter Frost") => Some("Cold"),
            () if holds("Roiling Tempest") || doryani_prototype => Some("Lightning"),
            () => None,
        };
        Ok(Self {
            poe2,
            chaos_immune,
            no_mana: stat("Mana") <= 0.0,
            es_to_mana,
            es_protects_mana: !poe2 && flag("EnergyShieldProtectsMana"),
            mana_first,
            evasion_to_armour,
            chaos_not_bypass_es: flag("ChaosNotBypassEnergyShield"),
            fire_res_to_cold_lightning: base("FireResConvertToCold") > 0.0 && base("FireResConvertToLightning") > 0.0,
            valako_max_fire_res: !poe2 && ascended("Valako, Storm's Embrace"),
            no_life_recovery_outside_leech: flag("CannotRecoverLifeOutsideLeech") || holds("Vaal Pact"),
            dissolution: flag("DamageInsteadReservesLife"),
            agnostic: holds("The Agnostic"),
            giants_blood: holds("Giant's Blood"),
            empty_flask_charges: base("FlaskChargesGeneratedPerEmptyFlask") > 0.0 || !poe2 && ascended("Intensifying Suffusion"),
            ancestral_bond: flag("AncestralBond") || holds("Ancestral Bond"),
            eternal_life: flag("EternalLife") || poe2 && ascended("Eternal Life"),
            omni_req: flag("OmniscienceRequirements"),
            ignore_attr_req: flag("IgnoreAttributeRequirements") || holds("Supreme Ostentation"),
            charm_limit_override_zero: poe2 && (numbers.set_to("CharmLimit") == Some(0.0) || holds("Oasis")),
            empty_charm_scaling,
            life_to_es: if poe2 { base("LifeConvertToEnergyShield").max(if wears("Ghostwrithe") { 50.0 } else { 0.0 }) } else { 0.0 },
            life_flask_to_es: flag("LifeFlaskAppliesToEnergyShield") || holds("Supreme Decadence") || wears("Shavronne's Satchel"),
            life_leech_to_es: flag("LifeLeechAppliesToEnergyShield") || flag("GhostReaver") || holds("Ghost Reaver") || wears("Essentia Sanguis"),
            zealots_oath: flag("ZealotsOath") || holds("Zealot's Oath"),
            no_es_recharge: flag("NoEnergyShieldRecharge") || ["Zealot's Oath", "Ghost Reaver", "Scarred Faith", "Eternal Youth"].into_iter().any(holds),
            no_es: holds("The Agnostic") || holds("Divine Flesh") || !poe2 && ascended("Crimson Power"),
            no_spirit: poe2 && (holds("Embrace the Night") || numbers.set_to("Spirit") == Some(0.0)),
            cannot_gain_spirit_from_equipment: poe2 && ascended("Lead me through Grace..."),
            es_bypass,
            never_crit: flag("NeverCrit") || holds("Resolute Technique") || holds("Precise Technique"),
            no_extra_crit_damage: flag("NoExtraCritDamage") || holds("Elemental Overload") || holds("Perfect Agony"),
            no_dot: poe2 && holds("Withering Disintegration"),
            cannot_evade: !poe2 && holds("Unwavering Stance") || flag("CannotEvade"),
            doryani_prototype,
            hollow_palm: holds("Hollow Palm Technique"),
            arcane_archery: poe2 && (flag("ArcaneArchery") || holds("Arcane Archery")),
            lord_of_the_wilds: poe2 && holds("Lord of the Wilds"),
            smith_masterwork: poe2 && ascended("Smith's Masterwork"),
            escape_artist: !poe2 && ascended("Escape Artist"),
            crimson_power_poe2: poe2 && ascended("Crimson Power"),
            amazon_crit: poe2 && ascended("Critical Strike"),
            undeniable: !poe2 && ascended("Undeniable"),
            oath_of_the_maji: !poe2 && ascended("Oath of the Maji"),
            precursors_release: !poe2 && ascended("Precursor's Release"),
            delirious_no_normal_jewels: !poe2 && ascended("That didn't happen!"),
            avatar_of_fire,
            resists,
            ele_to_chaos,
            only_element,
            names,
            keystones,
            uniques,
        })
    }

    pub(super) fn holds(&self, keystone: &str) -> bool {
        self.keystones.contains(keystone)
    }

    pub(super) fn wears(&self, unique: &str) -> bool {
        self.uniques.contains(unique)
    }

    /// What someone who changes the build has to know, in sentences.
    pub(super) fn rules(&self) -> Vec<String> {
        let k = self;
        let mut rules: Vec<String> = Vec::new();
        if k.chaos_immune {
            let kept: Vec<&str> = [
                (k.life_to_es > 0.0, "maximum life (converted to energy shield by Ghostwrithe)"),
                (k.zealots_oath, "life regeneration (applied to energy shield by Zealot's Oath)"),
                (k.life_flask_to_es, "life flask recovery (applied to energy shield)"),
                (k.life_leech_to_es, "life leech (converted to energy shield leech)"),
            ]
            .into_iter()
            .filter_map(|(is_on, what)| is_on.then_some(what))
            .collect();
            let rule = if k.poe2 {
                "Maximum life is 1 (Chaos Inoculation): immune to chaos damage and bleeding, so chaos resistance and bleed avoidance do nothing, and energy shield is the main pool."
            } else {
                "Maximum life is 1 (Chaos Inoculation): immune to chaos damage (NOT bleeding), so chaos resistance does nothing and energy shield is the main pool."
            };
            rules.push(if kept.is_empty() {
                format!("{rule} Life lines and life recovery do nothing.")
            } else {
                format!("{rule} Most life lines do nothing, EXCEPT {}.", kept.join(", "))
            });
        }
        if k.es_to_mana > 0.0 {
            rules.push(format!("{:.0}% of energy shield becomes mana (Eldritch Battery): energy shield lines and ES gear raise mana, even though energy shield reads 0.", k.es_to_mana));
        }
        if k.es_protects_mana {
            rules.push(if k.mana_first > 0.0 { "Energy shield protects mana instead of life (Eldritch Battery + Mind Over Matter): energy shield backs the Mind Over Matter buffer and pays skill costs." } else { "Energy shield protects mana instead of life (Eldritch Battery without Mind Over Matter): energy shield pays skill costs and does not protect life against hits." }.into());
        }
        if k.mana_first > 0.0 {
            rules.push(format!("{:.0}% of damage is taken from mana before life (Mind Over Matter): mana and mana recovery are defensive stats.", k.mana_first));
        }
        if k.no_mana {
            rules.push("The build has no mana (Blood Magic): skills cost life, so mana and mana regeneration lines do nothing.".into());
        }
        if k.evasion_to_armour > 0.0 {
            rules.push("Evasion becomes armour (Iron Reflexes): evasion lines and evasion bases raise armour.".into());
        } else if k.cannot_evade {
            rules.push("Cannot evade enemy attacks (Unwavering Stance): evasion lines and evasion flasks do nothing.".into());
        }
        if k.no_es_recharge {
            let by: Vec<&str> = ["Zealot's Oath", "Ghost Reaver", "Scarred Faith", "Eternal Youth"].into_iter().filter(|name| k.holds(name)).collect();
            let by = if by.is_empty() { "active modifier".into() } else { by.join(", ") };
            let moved = if k.holds("Eternal Youth") { " (Eternal Youth moves recharge to life)" } else { "" };
            rules.push(format!("Energy shield does not recharge ({by}): ES recharge rate and faster start of recharge do nothing for ES{moved}."));
        }
        if k.no_es {
            rules.push("The build removes or bypasses all energy shield: energy shield lines do nothing.".into());
        }
        if k.no_life_recovery_outside_leech {
            rules.push("Cannot recover life outside leech (Vaal Pact): life regeneration, life recoup and life flasks do nothing.".into());
        }
        if k.holds("Ghost Dance") {
            rules.push("Ghost Dance caps energy shield recovery at Evasion Rating: keep Evasion at or above maximum energy shield.".into());
        }
        if k.holds("Divine Shield") || k.holds("Scarred Faith") {
            rules.push(format!("{} caps energy shield recovery at Armour: keep Armour at or above maximum energy shield.", if k.holds("Scarred Faith") { "Scarred Faith" } else { "Divine Shield" }));
        }
        if k.holds("Versatile Combatant") {
            rules.push("Versatile Combatant turns overcapped attack block into spell block (2:1) with lower caps: attack block past the cap is useful.".into());
        }
        if k.never_crit {
            rules.push(if k.holds("Precise Technique") { "Precise Technique (never crit; 40% more attack damage while Accuracy > Max Life): critical strike chance and multiplier do nothing, and raising life above accuracy breaks the 40% multiplier." } else { "Never deal critical strikes: critical strike chance and critical damage multiplier do nothing." }.into());
        } else if k.no_extra_crit_damage {
            rules.push(if k.holds("Elemental Overload") { "Elemental Overload: critical strikes deal no extra damage, so critical multiplier does nothing (only enough crit chance to proc every 8 seconds matters)." } else { "Perfect Agony: critical strike multiplier scales ailment DoT multiplier instead of hit crit damage, and non-crits cannot inflict ailments." }.into());
        }
        if k.avatar_of_fire {
            rules.push("Only Fire damage is dealt. Added damage of other types can contribute through conversion to Fire.".into());
        } else if let Some(only) = k.only_element {
            rules.push(format!("Can only deal {only} damage: flat added damage and supports of other damage types do nothing."));
        }
        if k.no_dot {
            rules.push("Withering Disintegration disables all damage over time: ignite, bleeding, poison and DoT modifiers do nothing.".into());
        }
        if k.no_spirit {
            rules.push("Embrace the Night removes all Spirit and grants a Nightguard pool: spirit lines and spirit reservations do nothing. PoB does not add Nightguard to EHP yet.".into());
        } else if k.cannot_gain_spirit_from_equipment {
            rules.push("Lead me through Grace grants Spirit from Body Armour Evasion and Energy Shield and blocks Spirit from equipment: Spirit affixes on gear do nothing.".into());
        }
        if k.hollow_palm {
            rules.push("Hollow Palm Technique requires BOTH weapon slots empty: never equip a weapon or shield. Local Evasion (attack speed) and local Energy Shield (crit chance) on armour are primary DPS stats.".into());
        }
        if k.giants_blood {
            rules.push("Giant's Blood triples martial weapon attribute requirements and halves inherent life from Strength (+1/Str): reduced attribute requirements on weapons is useful, not dead.".into());
        }
        if k.arcane_archery {
            rules.push("Arcane Archery allows equipping a Wand in the off-hand alongside a Bow (at 50% less bonuses from the wand).".into());
        }
        if k.lord_of_the_wilds {
            rules.push("Lord of the Wilds allows a non-Unique Sceptre alongside a Talisman, at 50% less Spirit and 50% less non-minion reservation efficiency.".into());
        }
        if k.holds("Wildsurge Incantation") {
            rules.push("Wildsurge Incantation gives Storm and Plant spells 50% more damage and 50% less cost at 75% less duration: duration scaling matters.".into());
        }
        if k.holds("Indomitable Will") {
            rules.push("Indomitable Will shifts ES stun/ailment threshold modifiers to maximum Mana. PoB does not calculate this swap yet.".into());
        }
        if k.charm_limit_override_zero {
            rules.push("Charm limit is 0 (Oasis): charms do nothing; rely on flasks for recovery and ailment answers.".into());
        }
        if k.smith_masterwork {
            rules.push("Smith's Masterwork requires a Normal (white) Body Armour: never replace it with a rare or unique body armour.".into());
        }
        if k.crimson_power_poe2 {
            rules.push("Crimson Power (Blood Mage) adds 100% of equipped Body Armour Energy Shield to maximum Life: prefer a high-ES Body Armour even on a life build.".into());
        }
        if k.eternal_life {
            rules.push("Eternal Life (Lich): life cannot change while you have Energy Shield, blocking ES-bypass damage while ES holds.".into());
        }
        if k.amazon_crit {
            rules.push("Critical Strike (Amazon): excess accuracy past 100% hit chance converts to critical hit chance, so accuracy past cap is a damage stat.".into());
        }
        if k.escape_artist {
            rules.push("Escape Artist (Trickster): Helmet ES grants Evasion and Body Armour Evasion grants ES. Prefer a pure ES Helmet and pure Evasion Body Armour.".into());
        }
        if k.undeniable {
            rules.push("Undeniable (Juggernaut): Strength grants double Accuracy and Accuracy grants Attack Speed.".into());
        }
        if k.fire_res_to_cold_lightning {
            rules.push("Tasalio (Chieftain): Fire Resistance also applies to Cold and Lightning Resistance at 50% value; stack Fire Resistance to cap all three.".into());
        }
        if k.valako_max_fire_res {
            rules.push("Valako (Chieftain): modifiers to maximum Fire Resistance also apply to maximum Cold and Lightning Resistance.".into());
        }
        if k.oath_of_the_maji || k.precursors_release {
            rules.push("Empty-socket bonus active (Oath of the Maji / Precursor's Release): leaving specific armour slots with zero socketed gems is intentional.".into());
        }
        if k.delirious_no_normal_jewels {
            rules.push("That didn't happen! (Delirious Bloodline) disables non-cluster/passage/mycelium jewels in tree sockets: regular jewels do nothing.".into());
        }
        if k.doryani_prototype {
            rules.push("Doryani's Prototype sets nearby enemies' Lightning Resistance equal to yours and applies Armour to Lightning hits: negative Lightning Resistance is a major DPS multiplier and adding Lightning Resistance lowers damage.".into());
        }
        if k.wears("Plaguefinger") {
            rules.push("Plaguefinger makes all hit damage contribute to Poison magnitude (and disables elemental ailments): elemental flat damage and elemental supports scale Poison.".into());
        }
        if k.wears("Aegis Aurora") {
            rules.push("Aegis Aurora recovers Energy Shield equal to 2% of Armour on Block: Armour, Block and Energy Shield scale survival together.".into());
        }
        if k.wears("Whispers of Infinity") {
            rules.push("Whispers of Infinity makes skills cost Energy Shield instead of Mana or Life and adds Chaos attack damage per 100 max Mana.".into());
        }
        if k.wears("Coward's Legacy") {
            rules.push("Coward's Legacy makes the character count as on Low Life (even with Chaos Inoculation): 'while on Low Life' lines apply.".into());
        }
        if k.ignore_attr_req {
            rules.push("Attribute requirements are ignored (Supreme Ostentation): attributes give no inherent bonuses and are not needed for gear or gem requirements.".into());
        }
        let named = |matches: &dyn Fn(usize, &Resist) -> bool| {
            let own = k.resists.iter().take(3).enumerate().filter(|(at, own)| matches(*at, own)).map(|(at, _)| ELEMENTS[at].to_lowercase());
            own.collect::<Vec<_>>().join(" and ")
        };
        let is_ignored = |at: usize, own: &Resist| own.is_ignored && !(k.doryani_prototype && at == LIGHTNING);
        let shifted = named(&|at, own| !is_ignored(at, own) && own.hit_keep <= 0.0 && own.dot_keep <= 0.0);
        let ignored = named(&is_ignored);
        if !shifted.is_empty() {
            rules.push(format!("100% of {shifted} damage is converted to other types: {shifted} resistance does not apply."));
        }
        if !ignored.is_empty() {
            rules.push(format!("{ignored} resistance does not affect {ignored} damage taken: low or negative resistance is intentional."));
        }
        if k.ele_to_chaos >= 25.0 {
            rules.push(format!("{:.0}% of elemental damage is taken as chaos: chaos resistance mitigates elemental damage and should be capped.", k.ele_to_chaos));
        }
        if k.empty_flask_charges {
            rules.push("Empty flask slots power an active bonus (The Traitor / Intensifying Suffusion): leaving flask slots empty is intentional.".into());
        }
        rules
    }
}
