use std::collections::BTreeMap;
use std::sync::Arc;

use crate::data::{Base, ItemData};
use crate::item::{flag, Item, ModLine, Socket, Stats};
use crate::number::{round, round_to, to_number};
use crate::parser::{Mod, Parsed};
use crate::pattern;
use crate::range::{apply_range, is_zero_value_line, Range, RANGE};
use crate::val::Val;

const DAMAGE_TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];
const ATTACK_FLAG: u64 = 1;

pub(crate) fn ranged_mods(data: &ItemData, line: &ModLine) -> Option<Option<Arc<Parsed>>> {
    let range = line.range?;
    if !pattern::is_match(&line.line, RANGE) {
        return None;
    }
    let ranged = apply_range(data, &line.line.replace('\n', " "), &Range::One(range), line.value_scalar, line.corrupted_range);
    if is_zero_value_line(&ranged) {
        return Some(None);
    }
    let parsed = data.parse(&ranged);
    parsed.understood().then_some(Some(parsed))
}

impl Item {
    /// The lines that count for the chosen version, with their rolls filled in.
    pub fn rolled_lines(&self, data: &ItemData) -> Vec<String> {
        let lists = [&self.enchant_lines, &self.scourge_lines, &self.implicit_lines, &self.rune_lines, &self.explicit_lines, &self.crucible_lines];
        let active = lists.into_iter().flatten().filter(|line| self.line_active(data.is_poe2(), line) && !line.is(crate::item::flag::DISABLED));
        let rolled = active.map(|line| apply_range(data, &line.line.replace('\n', " "), &Range::One(line.range.unwrap_or(data.default_range)), line.value_scalar, line.corrupted_range));
        rolled.collect()
    }

    pub fn has_scaled_lines(&self) -> bool {
        let lists = [&self.enchant_lines, &self.scourge_lines, &self.implicit_lines, &self.rune_lines, &self.explicit_lines, &self.crucible_lines];
        lists.into_iter().flatten().any(|line| line.value_scalar.is_some_and(|scalar| scalar != 1.0) || line.corrupted_range.is_some())
    }
}

fn local(m: &Mod, name: &str, kind: &str, flags: u64) -> bool {
    &*m.name == name
        && &*m.kind == kind
        && m.flags == flags
        && m.keyword_flags == 0
        && m.tags.first().is_none_or(|t| t.get("type").as_str() == Some("InSlot"))
}

struct Locals {
    mods: Vec<Mod>,
}

impl Locals {
    fn take(&mut self, name: &str, kind: &str, flags: u64) -> f64 {
        let mut result = if kind == "MORE" { 1.0 } else { 0.0 };
        self.mods.retain(|m| {
            if !local(m, name, kind, flags) {
                return true;
            }
            let value = m.value.as_num().or_else(|| to_number(m.value.as_str()?)).unwrap_or(0.0);
            if kind == "MORE" {
                result *= (100.0 + value) / 100.0;
            } else {
                result += value;
            }
            false
        });
        result
    }

    fn base(&mut self, name: &str) -> f64 {
        self.take(name, "BASE", 0)
    }

    fn inc(&mut self, name: &str) -> f64 {
        self.take(name, "INC", 0)
    }

    fn more(&mut self, name: &str) -> f64 {
        self.take(name, "MORE", 0)
    }

    fn flag(&mut self, name: &str) -> bool {
        let mut result = false;
        self.mods.retain(|m| {
            let found = local(m, name, "FLAG", 0);
            result |= found && m.value.truthy();
            !found
        });
        result
    }

    fn list(&self, name: &str) -> Vec<Val> {
        self.mods.iter().filter(|m| m.is_list(name) && passes(&m.tags)).map(|m| m.value.clone()).collect()
    }
}

fn passes(tags: &[Val]) -> bool {
    tags.iter().all(|t| match t.get("type").as_str() {
        Some("Condition" | "ActorCondition" | "ItemCondition" | "StatThreshold" | "MultiplierThreshold") => t.get("neg").truthy(),
        _ => true,
    })
}

fn put(stats: &mut Stats, key: &str, value: f64) {
    stats.insert(key.to_string(), Val::Num(value));
}

fn stat(stats: &Stats, key: &str) -> Option<f64> {
    stats.get(key).and_then(Val::as_num)
}

fn overrides(stats: &mut Stats, values: Vec<Val>) {
    for value in values {
        if let Some(key) = value.get("key").as_str() {
            let given = value.get("value");
            if given.is_nil() {
                stats.remove(key);
            } else {
                stats.insert(key.to_string(), given.clone());
            }
        }
    }
}

fn scaled(data: &ItemData, m: &Mod, scale: f64) -> Mod {
    let mut out = m.clone();
    if scale == 1.0 || m.tags.iter().any(|t| t.get("unscalable").truthy()) {
        return out;
    }
    let shrink = |name: &str, kind: &str, value: f64| {
        let known = data.rest.get("highPrecisionMods").get(name).get(kind).as_num();
        let precision = known.or_else(|| if value.floor() != value { data.rest.get("defaultHighPrecision").as_num() } else { None });
        match precision {
            Some(places) => {
                let power = 10f64.powf(places);
                (value * scale * power).floor() / power
            }
            None => round_to(value * scale, 2).trunc(),
        }
    };
    if let Some(value) = m.value.as_num() {
        out.value = Val::Num(shrink(&m.name, &m.kind, value));
        return out;
    }
    let inner = m.value.get("mod");
    if inner.is_table() {
        if let (Some(name), Some(kind), Some(value)) = (inner.get("name").as_str(), inner.get("type").as_str(), inner.get("value").as_num()) {
            let mut changed = inner.clone();
            changed.set("value", Val::Num(shrink(name, kind, value)));
            out.value.set("mod", changed);
        }
    } else if let Some(key) = m.value.get("keyOfScaledMod").as_str() {
        if let Some(value) = m.value.get(key).as_num() {
            let level = m.value.get("key").as_str() == Some("level");
            out.value.set(key, Val::Num(if level { (value * scale).trunc() } else { round_to(value * scale, 2) }));
        }
    }
    out
}

impl Item {
    pub fn build(&mut self, data: &ItemData) {
        let Some(base) = self.base.clone() else {
            return;
        };
        let poe2 = data.is_poe2();
        self.weapon = [None, None];
        if !base.has("armour") {
            self.armour.retain(|_, _| !base.has("weapon"));
        }
        self.flask.clear();
        self.charm.clear();
        self.tincture.clear();
        self.jewel.clear();
        if poe2 {
            self.augment_override = None;
            self.soul_core_types.clear();
        }
        let mut mods: Vec<Mod> = Vec::new();
        let shell = self.shell();
        let displays = data.rest.get("characterSkillDisplayMods").get(&base.kind).clone();
        let display = |line: &ModLine| displays.has(&line.line.to_ascii_lowercase());
        let chosen = self.implicit_lines.iter().find(|l| display(l) && shell.line_active(poe2, l)).map(|l| l.line.to_ascii_lowercase());
        let mut class = None;
        let mut overrides = Vec::new();
        let mut tagged = false;
        {
            let mut process = |line: &mut ModLine| {
                if line.is(flag::DISABLED) {
                    return;
                }
                let count = shell.line_count(poe2, line);
                if count == 0 {
                    return;
                }
                if line.line.contains("Requires Class") {
                    class = pattern::capture(&line.line, "Requires Class (.+)").map(str::to_string);
                }
                if line.augment_override.is_some() || line.soul_core_type.is_some() {
                    overrides.push((line.augment_override.clone(), line.soul_core_type.clone()));
                }
                if line.extra.is_some() {
                    return;
                }
                if let Some(ranged) = ranged_mods(data, line) {
                    line.parsed = ranged;
                    line.set(flag::SLIDER, true);
                }
                if line.is(flag::BONDED) {
                    return;
                }
                for m in line.mods() {
                    mods.extend(std::iter::repeat_n(m, count).cloned());
                }
                tagged |= !line.mod_tags.is_empty();
            };
            self.enchant_lines.iter_mut().for_each(&mut process);
            if poe2 {
                self.rune_lines.iter_mut().for_each(&mut process);
            } else {
                self.scourge_lines.iter_mut().for_each(&mut process);
            }
            self.class_lines.iter_mut().for_each(&mut process);
            for line in &mut self.implicit_lines {
                if chosen.as_deref() != Some(&line.line.to_ascii_lowercase()) {
                    process(line);
                }
            }
            self.explicit_lines.iter_mut().for_each(&mut process);
            self.crucible_lines.iter_mut().for_each(&mut process);
        }
        self.has_mod_tags |= tagged;
        self.class_restriction = class.or(self.class_restriction.take());
        for (over, kind) in overrides {
            if let Some(over) = over {
                self.augment_override = Some(over);
            } else if let Some(kind) = kind {
                self.soul_core_types.insert(kind);
            }
        }
        let mut locals = Locals { mods };
        if poe2 {
            self.rune_scaling(data, &mut locals);
        }
        self.granted = locals.list("ExtraSkill").into_iter().filter(|s| s.get("name").as_str() != Some("Unknown")).collect();
        self.attribute_needs(&mut locals, poe2);
        if poe2 {
            self.sockets_poe2(&mut locals);
        } else {
            self.sockets_poe1(&mut locals, &base);
        }
        self.socketed_jewel_effect = 1.0 + locals.inc("SocketedJewelEffect") / 100.0;
        self.base_mods = locals.mods;
        let two_handed = base.has("weapon") || (poe2 && matches!(base.kind.as_str(), "Wand" | "Sceptre" | "Staff"));
        let slots: &[Option<f64>] = if two_handed {
            &[Some(1.0), Some(2.0)]
        } else if base.kind == "Ring" {
            &[Some(1.0), Some(2.0), Some(3.0)]
        } else {
            &[None]
        };
        for slot in slots {
            self.build_slot(data, &base, *slot);
        }
    }

    fn shell(&self) -> Item {
        Item {
            versions: self.versions.clone(),
            variants: self.variants.clone(),
            base_list: self.base_list.clone(),
            selected_version: self.selected_version,
            selected_base: self.selected_base,
            variant: self.variant,
            has_alt: self.has_alt,
            alt: self.alt,
            allow_duplicate_variants: self.allow_duplicate_variants,
            variant_groups: self.variant_groups.clone(),
            group_selections: self.group_selections.clone(),
            uses_groups: self.uses_groups,
            ..Default::default()
        }
    }

    fn rune_scaling(&mut self, data: &ItemData, locals: &mut Locals) {
        self.idols_use_bonded = locals.flag("SocketedIdolsUseBondedModifiers");
        self.soul_core_effect = locals.inc("SocketedSoulCoreEffect") / 100.0;
        self.rune_effect = locals.inc("SocketedRuneEffect") / 100.0;
        self.augment_effect = locals.inc("SocketedAugmentItemEffect") / 100.0;
        self.rune_display_scalars();
        for line in &self.rune_lines {
            let effect = self.line_rune_effect(line);
            let counts = effect != 0.0 && line.extra.is_none() && !line.is(flag::RUNE_EFFECT_APPLIED | flag::BONDED) && self.line_active(true, line);
            if counts {
                locals.mods.extend(line.mods().iter().map(|m| scaled(data, m, effect)));
            }
        }
    }

    fn line_rune_effect(&self, line: &ModLine) -> f64 {
        self.augment_effect
            + match line.augment_type.as_deref() {
                Some("SoulCore") => self.soul_core_effect,
                Some("Rune") => self.rune_effect,
                _ => 0.0,
            }
    }

    pub(crate) fn rune_display_scalars(&mut self) {
        let scalars: Vec<Option<f64>> = self
            .rune_lines
            .iter()
            .map(|l| Some(self.line_rune_effect(l)).filter(|e| *e != 0.0 && !l.is(flag::RUNE_EFFECT_APPLIED)).map(|e| 1.0 + e))
            .collect();
        for (line, scalar) in self.rune_lines.iter_mut().zip(scalars) {
            line.display_scalar = scalar;
        }
    }

    fn attribute_needs(&mut self, locals: &mut Locals, poe2: bool) {
        const NO_SHIELD: [&str; 4] =
            ["Tabula Rasa, Simple Robe", "Skin of the Loyal, Simple Robe", "Skin of the Lords, Simple Robe", "The Apostate, Cabalist Regalia"];
        let bare = NO_SHIELD.contains(&self.name.as_str());
        if bare {
            self.requirements.int = 0.0;
        }
        if bare || (poe2 && self.name == "Geofri's Sanctuary, Revered Vestments") {
            let value = Val::table([("key", Val::str("EnergyShield")), ("value", Val::Num(0.0))]);
            locals.mods.push(Mod { name: "ArmourData".into(), kind: "LIST".into(), value, ..Default::default() });
        }
        let needs = &mut self.requirements;
        if locals.flag("NoAttributeRequirements") {
            (needs.str_mod, needs.dex_mod, needs.int_mod) = (0.0, 0.0, 0.0);
            return;
        }
        let own = [needs.str, needs.dex, needs.int];
        let mut total = own;
        const NAMES: [(&str, &str); 3] = [("StrRequirement", "Strength"), ("DexRequirement", "Dexterity"), ("IntRequirement", "Intelligence")];
        if poe2 && locals.flag("AttributeRequirementsConverted") {
            let share = NAMES.map(|(_, name)| locals.base(&format!("AttributeRequirementsConvertedTo{name}")) / 100.0);
            for at in 0..3 {
                let others = (0..3).filter(|i| *i != at);
                let gained: f64 = others.clone().map(|i| own[i]).sum::<f64>() * share[at];
                let lost: f64 = own[at] * others.map(|i| share[i]).sum::<f64>();
                total[at] = gained + own[at] - lost;
            }
        }
        let mut out = [0.0; 3];
        for at in 0..3 {
            let base = total[at] + locals.base(NAMES[at].0);
            out[at] = (base * (1.0 + locals.inc(NAMES[at].0) / 100.0)).floor();
        }
        [needs.str_mod, needs.dex_mod, needs.int_mod] = out;
    }

    fn sockets_poe2(&mut self, locals: &mut Locals) {
        let count = locals.base("SocketCount");
        if self.socket_count == 0 && count > 0.0 {
            self.inferred_socket_count = Some(count.min(6.0) as usize);
            self.socket_count = count.min(6.0) as usize;
        }
        if self.socket_count > 0 {
            self.sockets = (1..=self.socket_count as u32).map(|group| Socket { color: 'S', group }).collect();
        }
    }

    fn sockets_poe1(&mut self, locals: &mut Locals, base: &Base) {
        let count = locals.base("SocketCount");
        let abyssal = locals.base("AbyssalSocketCount").max(0.0) as usize;
        self.abyssal_socket_count = abyssal;
        self.selectable_socket_count = base.raw.get("socketLimit").as_num().unwrap_or(0.0).max(self.sockets.len() as f64) - abyssal as f64;
        if locals.flag("NoSockets") {
            self.sockets.clear();
            self.selectable_socket_count = 0.0;
            self.abyssal_socket_count = 0;
        } else if count > 0.0 {
            self.selectable_socket_count = count;
            let group = self.sockets.last().map_or(0, |s| s.group);
            self.sockets.resize(count as usize, Socket { color: self.default_socket, group });
        } else if abyssal > 0 {
            let most = self.selectable_socket_count.max(0.0) as usize;
            let mut sockets: Vec<Socket> = self.sockets.iter().filter(|s| s.color != 'A').take(most).cloned().collect();
            let group = sockets.last().map_or(0, |s| s.group);
            sockets.extend((1..=abyssal as u32).map(|i| Socket { color: 'A', group: group + i }));
            self.sockets = sockets;
        }
        locals.flag("SocketAlwaysMatches");
    }

    fn build_slot(&mut self, data: &ItemData, base: &Base, slot: Option<f64>) {
        let poe2 = data.is_poe2();
        let in_slot = |m: &&Mod| m.tags.iter().all(|t| !matches!(t.get("type").as_str(), Some("SlotNumber" | "InSlot")) || t.get("num").as_num() == slot);
        let mut locals = Locals { mods: self.base_mods.iter().filter(in_slot).cloned().collect() };
        let crafted = locals.base("Quality");
        if self.crafted_quality != Some(crafted) {
            if let Some(before) = self.crafted_quality {
                self.quality = Some(self.quality.unwrap_or(0.0) - before + crafted);
            }
            self.crafted_quality = Some(crafted);
        }
        if poe2 {
            if self.spirit.is_some() {
                self.spirit = if locals.flag("NoSpirit") {
                    None
                } else {
                    let flat = base.raw.get("spirit").as_num().unwrap_or(0.0) + locals.base("Spirit");
                    Some(round(flat * (1.0 + locals.inc("Spirit") / 100.0)))
                };
            }
            if self.charm_limit.is_some() {
                self.charm_limit = Some(base.raw.get("charmLimit").as_num().unwrap_or(0.0) + locals.base("CharmLimit"));
            }
        }
        if base.has("weapon") {
            let index = if slot == Some(2.0) { 1 } else { 0 };
            self.weapon[index] = Some(self.weapon_stats(&mut locals, base, poe2));
        } else if base.has("armour") {
            if poe2 {
                self.armour_poe2(&mut locals, base);
            } else {
                self.armour_poe1(&mut locals, base);
            }
        } else if base.has("flask") {
            self.flask_stats(&mut locals, base, poe2);
        } else if base.has("charm") {
            self.charm_stats(&mut locals, base);
        } else if base.has("tincture") {
            self.tincture_stats(&mut locals, base);
        } else if base.kind == "Jewel" {
            self.jewel_stats(&mut locals, base, poe2);
        }
    }

    fn weapon_stats(&self, locals: &mut Locals, base: &Base, poe2: bool) -> Stats {
        let quality = self.quality.unwrap_or(0.0);
        let own = |key: &str| base.num("weapon", key);
        let mut out = Stats::new();
        out.insert("type".into(), Val::str(&base.kind));
        out.insert("name".into(), Val::str(&self.name));
        if let (Some(kind), true) = (&base.sub_type, !poe2) {
            out.insert("subType".into(), Val::str(kind));
        }
        let speed = locals.take("Speed", "INC", ATTACK_FLAG) + (quality / 8.0 * locals.inc("AlternateQualityLocalAttackSpeedPer8Quality")).floor();
        put(&mut out, "AttackSpeedInc", speed);
        let rate = round_to(own("AttackRateBase") * (1.0 + speed / 100.0), 2);
        put(&mut out, "AttackRate", rate);
        let reach = locals.base("WeaponRange") + 10.0 * locals.base("WeaponRangeMetre") + (quality / 10.0 * locals.base("AlternateQualityLocalWeaponRangePer10Quality")).floor();
        put(&mut out, "rangeBonus", reach);
        put(&mut out, "range", own("Range") + reach);
        if own("ReloadTimeBase") != 0.0 {
            let reload = locals.take("ReloadSpeed", "INC", ATTACK_FLAG) + speed;
            put(&mut out, "ReloadSpeedInc", reload);
            put(&mut out, "ReloadTime", round_to(own("ReloadTimeBase") / (1.0 + reload / 100.0), 2));
        }
        let elemental = locals.inc("LocalElementalDamage");
        let mut total = 0.0;
        for kind in DAMAGE_TYPES {
            let mut min = own(&format!("{kind}Min")) + locals.base(&format!("{kind}Min"));
            let mut max = own(&format!("{kind}Max")) + locals.base(&format!("{kind}Max"));
            if kind == "Physical" {
                let inc = locals.inc("PhysicalDamage");
                let quality = if locals.base("AlternateQualityWeapon") > 0.0 { 0.0 } else { quality };
                min = round(min * (1.0 + inc / 100.0) * (1.0 + quality / 100.0));
                max = round(max * (1.0 + inc / 100.0) * (1.0 + quality / 100.0));
            } else if kind != "Chaos" {
                let inc = locals.inc(&format!("Local{kind}Damage")) + elemental;
                min = round(min * (1.0 + inc / 100.0));
                max = round(max * (1.0 + inc / 100.0));
            }
            if min > 0.0 && max > 0.0 {
                put(&mut out, &format!("{kind}Min"), min);
                put(&mut out, &format!("{kind}Max"), max);
                let dps = (min + max) / 2.0 * rate;
                put(&mut out, &format!("{kind}DPS"), dps);
                if kind != "Physical" && kind != "Chaos" {
                    let before = stat(&out, "ElementalDPS").unwrap_or(0.0);
                    put(&mut out, "ElementalDPS", before + dps);
                }
            }
        }
        let crit = own("CritChanceBase") + locals.base("CritChance");
        let crit_inc = locals.inc("CritChance") + (quality / 4.0 * locals.inc("AlternateQualityLocalCritChancePer4Quality")).floor();
        put(&mut out, "CritChance", round_to(crit * (1.0 + crit_inc / 100.0), 2));
        overrides(&mut out, locals.list("WeaponData"));
        for kind in DAMAGE_TYPES {
            total += stat(&out, &format!("{kind}DPS")).unwrap_or(0.0);
        }
        put(&mut out, "TotalDPS", total);
        out
    }

    fn defence_sums(&self, locals: &mut Locals, base: &Base, suffix: &str) -> (BTreeMap<&'static str, (f64, f64)>, f64) {
        let mut flat = |name: &str| locals.base(name);
        let (armour, armour_evasion, evasion) = (flat("Armour"), flat("ArmourAndEvasion"), flat("Evasion"));
        let (evasion_shield, shield, armour_shield, ward) = (flat("EvasionAndEnergyShield"), flat("EnergyShield"), flat("ArmourAndEnergyShield"), flat("Ward"));
        let mut inc = |name: &str| locals.inc(name);
        let (i_armour, i_armour_evasion, i_evasion) = (inc("Armour"), inc("ArmourAndEvasion"), inc("Evasion"));
        let (i_evasion_shield, i_shield, i_ward) = (inc("EvasionAndEnergyShield"), inc("EnergyShield"), inc("Ward"));
        let (i_armour_shield, i_all) = (inc("ArmourAndEnergyShield"), inc("Defences"));
        let quality = if locals.base("AlternateQualityArmour") > 0.0 { 0.0 } else { self.quality.unwrap_or(0.0) };
        let own = |name: &str| base.num("armour", &format!("{name}{suffix}"));
        let more = 1.0 + quality / 100.0;
        let scale = |inc: f64| 1.0 + (inc + i_all) / 100.0;
        let sums = BTreeMap::from([
            ("Armour", (own("Armour") + armour + armour_evasion + armour_shield, scale(i_armour + i_armour_evasion + i_armour_shield))),
            ("Evasion", (own("Evasion") + evasion + armour_evasion + evasion_shield, scale(i_evasion + i_armour_evasion + i_evasion_shield))),
            ("EnergyShield", (own("EnergyShield") + shield + evasion_shield + armour_shield, scale(i_shield + i_armour_shield + i_evasion_shield))),
            ("Ward", (own("Ward") + ward, scale(i_ward))),
        ]);
        (sums, more)
    }

    fn armour_poe2(&mut self, locals: &mut Locals, base: &Base) {
        let per_level = ["Evasion", "EnergyShield", "Ward"].map(|name| (name, locals.base(&format!("{name}PerLevel"))));
        let (sums, more) = self.defence_sums(locals, base, "");
        for (name, (flat, scale)) in &sums {
            put(&mut self.armour, &format!("{name}Base"), base.num("armour", name));
            put(&mut self.armour, name, round(flat * (scale * more)));
            if *name == "Armour" {
                put(&mut self.armour, name, round(flat * scale * more));
            } else {
                put(&mut self.armour, &format!("{name}Flat"), *flat);
                put(&mut self.armour, &format!("{name}Scale"), scale * more);
            }
        }
        for (name, amount) in per_level {
            put(&mut self.armour, &format!("{name}PerLevel"), amount);
        }
        self.block_chance(locals, base);
        for value in locals.list("ArmourData") {
            if let Some(key) = value.get("key").as_str() {
                self.armour.remove(&format!("{key}PerLevel"));
            }
            overrides(&mut self.armour, vec![value]);
        }
    }

    fn block_chance(&mut self, locals: &mut Locals, base: &Base) {
        if let Some(block) = base.raw.get("armour").get("BlockChance").as_num() {
            let flat = block + locals.base("BlockChance");
            put(&mut self.armour, "BlockChance", (flat * (1.0 + locals.inc("BlockChance") / 100.0)).floor());
        }
    }

    fn armour_poe1(&mut self, locals: &mut Locals, base: &Base) {
        let (sums, more) = self.defence_sums(locals, base, "BaseMin");
        for (name, (flat, scale)) in &sums {
            let own = base.num("armour", &format!("{name}BaseMin"));
            let variance = base.num("armour", &format!("{name}BaseMax")) - own;
            let key = format!("{name}BasePercentile");
            let shown = stat(&self.armour, name).filter(|v| *v > 0.0);
            if let (Some(shown), None) = (shown, stat(&self.armour, &key)) {
                let before = self.percentile_base(name, *flat, base);
                let share = (shown / (scale * more) - before) / variance;
                put(&mut self.armour, &key, round_to(if share.is_nan() { 0.0 } else { share.clamp(0.0, 1.0) }, 4));
            }
            let share = stat(&self.armour, &key);
            let rolled = variance * share.unwrap_or(1.0);
            put(&mut self.armour, &format!("{name}Base"), round(own + rolled));
            let value = round((flat + rolled) * scale * more);
            put(&mut self.armour, name, value);
            if share.is_none() && value > 0.0 {
                put(&mut self.armour, &key, 1.0);
            }
        }
        self.block_chance(locals, base);
        overrides(&mut self.armour, locals.list("ArmourData"));
    }

    fn percentile_base(&self, name: &str, flat: f64, base: &Base) -> f64 {
        let shared: f64 = self
            .base_mods
            .iter()
            .filter(|m| &*m.kind == "BASE" && matches!(&*m.name, "ArmourAndEvasion" | "EvasionAndEnergyShield" | "ArmourAndEnergyShield") && m.name.contains(name))
            .filter(|m| local(m, &m.name, "BASE", 0) && base.has("armour"))
            .filter_map(|m| m.value.as_num())
            .sum();
        flat - shared
    }

    fn flask_stats(&mut self, locals: &mut Locals, base: &Base, poe2: bool) {
        let own = |key: &str| base.raw.get("flask").get(key).as_num();
        let mut out = Stats::new();
        let (inc, more) = (locals.inc("Duration"), locals.more("Duration"));
        let duration = own("duration").unwrap_or(0.0);
        let quality = 1.0 + self.quality.unwrap_or(0.0) / 100.0;
        if own("life").is_some() || own("mana").is_some() {
            let instant = locals.base("FlaskInstantRecovery");
            put(&mut out, "instantPerc", instant);
            if !poe2 {
                put(&mut out, "instantLowLifePerc", locals.base("FlaskLowLifeInstantRecovery"));
            }
            let mut recovery = 1.0 + locals.inc("FlaskRecovery") / 100.0;
            if poe2 {
                recovery *= locals.more("FlaskRecovery");
            }
            let rate = 1.0 + locals.inc("FlaskRecoveryRate") / 100.0;
            put(&mut out, "duration", round_to(duration * (1.0 + inc / 100.0) / rate * more, 1));
            for (kind, shown) in [("life", "Life"), ("mana", "Mana")] {
                let Some(amount) = own(kind) else {
                    continue;
                };
                let total = amount * quality * recovery;
                let at_once = total * instant / 100.0;
                let slowly = total * (1.0 - instant / 100.0);
                put(&mut out, &format!("{kind}Base"), total);
                put(&mut out, &format!("{kind}Instant"), at_once);
                put(&mut out, &format!("{kind}Gradual"), slowly);
                put(&mut out, &format!("{kind}Total"), at_once + slowly);
                if kind == "life" {
                    put(&mut out, "lifeAdditional", locals.base("FlaskAdditionalLifeRecovery"));
                } else if poe2 {
                    out.insert("constantEffect".into(), Val::Bool(locals.flag("FlaskConstantlyApplies")));
                }
                out.insert(format!("{kind}EffectNotRemoved"), Val::Bool(locals.flag(&format!("{shown}FlaskEffectNotRemoved"))));
            }
        } else {
            put(&mut out, "duration", round_to(duration * (1.0 + inc / 100.0) * quality * more, 1));
        }
        self.charge_stats(&mut out, locals, base, "flask", poe2);
        put(&mut out, "effectInc", locals.inc("FlaskEffect") + locals.inc("LocalEffect"));
        overrides(&mut out, locals.list("FlaskData"));
        self.flask = out;
    }

    fn charge_stats(&self, out: &mut Stats, locals: &mut Locals, base: &Base, group: &str, poe2: bool) {
        let mut most = base.num(group, "chargesMax") + locals.base("FlaskCharges");
        if poe2 {
            most *= 1.0 + locals.inc("FlaskCharges") / 100.0;
            put(out, "gainBase", locals.base("FlaskChargesGenerated"));
            put(out, "gainInc", locals.inc("FlaskChargesGained"));
        }
        put(out, "chargesMax", most);
        put(out, "chargesUsed", (base.num(group, "chargesUsed") * (1.0 + locals.inc("FlaskChargesUsed") / 100.0)).floor());
        put(out, "gainMod", 1.0 + locals.inc("FlaskChargeRecovery") / 100.0);
    }

    fn charm_stats(&mut self, locals: &mut Locals, base: &Base) {
        let mut out = Stats::new();
        let (inc, more) = (locals.inc("Duration"), locals.more("Duration"));
        let quality = 1.0 + self.quality.unwrap_or(0.0) / 100.0;
        put(&mut out, "duration", round_to(base.num("charm", "duration") * (1.0 + inc / 100.0) * quality * more, 1));
        self.charge_stats(&mut out, locals, base, "charm", true);
        put(&mut out, "effectInc", locals.inc("CharmEffect") + locals.inc("LocalEffect"));
        overrides(&mut out, locals.list("CharmData"));
        self.charm = out;
    }

    fn tincture_stats(&mut self, locals: &mut Locals, base: &Base) {
        let mut out = Stats::new();
        let burn = (base.num("tincture", "manaBurn") + 0.01) / (1.0 + locals.inc("TinctureManaBurnRate") / 100.0);
        put(&mut out, "manaBurn", burn / (1.0 + locals.more("TinctureManaBurnRate") / 100.0));
        let faster = locals.inc("TinctureCooldownRecovery") + locals.inc("CooldownRecovery");
        put(&mut out, "cooldownInc", faster);
        put(&mut out, "cooldown", base.num("tincture", "cooldown") / (1.0 + faster / 100.0));
        put(&mut out, "effectInc", locals.inc("TinctureEffect") + locals.inc("LocalEffect"));
        overrides(&mut out, locals.list("TinctureData"));
        self.tincture = out;
    }

    fn jewel_stats(&mut self, locals: &mut Locals, base: &Base, poe2: bool) {
        overrides(&mut self.jewel, locals.list("JewelData"));
        if let Some(class) = locals.list("AlternateClassStart").pop() {
            self.jewel.insert("alternateClassStart".into(), class);
        }
        let notables = locals.list("ConqueredNotableOverride");
        if !notables.is_empty() {
            self.jewel.insert("conqueredNotableOverrides".into(), Val::list(notables));
        }
        let mut keystones = Stats::new();
        overrides(&mut keystones, locals.list("FromNothingKeystones"));
        let mut names = Val::table([]);
        keystones.into_iter().for_each(|(k, v)| names.set(&k, v));
        self.jewel.insert("fromNothingKeystones".into(), names);
        if base.sub_type.as_deref() == Some("Blightcore") {
            self.jewel.insert("blightcoreNotables".into(), Val::list(locals.list("BlightcoreNotable")));
        }
        if !self.cluster.is_table() {
            return;
        }
        let jewel = &mut self.jewel;
        jewel.insert("clusterJewelNotables".into(), Val::list(locals.list("ClusterJewelNotable")));
        jewel.insert("clusterJewelAddedMods".into(), Val::list(locals.list("AddToClusterJewelNode")));
        let text = |jewel: &Stats, key: &str| jewel.get(key).and_then(Val::as_str).map(str::to_string);
        let mut skill = text(jewel, "clusterJewelSkill");
        let size = self.cluster.get("size").as_str().unwrap_or("");
        if !poe2 {
            skill = match (size, skill.as_deref()) {
                ("Small", Some("affliction_curse_effect")) => Some("affliction_curse_effect_small".into()),
                ("Medium", Some("affliction_curse_effect_small")) => Some("affliction_curse_effect".into()),
                _ => skill,
            };
        }
        let skill = skill.filter(|s| self.cluster.get("skills").has(s));
        let bounds = self.cluster.get("minNodes").as_num().zip(self.cluster.get("maxNodes").as_num());
        let count = stat(jewel, "clusterJewelNodeCount").zip(bounds).map(|(n, (least, most))| n.max(least).min(most));
        match &skill {
            Some(skill) => jewel.insert("clusterJewelSkill".into(), Val::str(skill)),
            None => jewel.remove("clusterJewelSkill"),
        };
        if let Some(count) = count {
            put(jewel, "clusterJewelNodeCount", count);
        }
        let on = |key: &str| jewel.get(key).is_some_and(Val::truthy);
        let valid = on("clusterJewelKeystone")
            || (skill.is_some() || on("clusterJewelSmallsAreNothingness")) && count.is_some()
            || on("clusterJewelSocketCountOverride") && on("clusterJewelNothingnessCount");
        jewel.insert("clusterJewelValid".into(), Val::Bool(valid));
        self.cluster_skill = self.cluster_skill.take().or(skill);
        self.cluster_node_count = self.cluster_node_count.or(count);
    }
}
