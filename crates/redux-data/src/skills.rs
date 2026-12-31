use std::path::Path;

use redux_core::Game;
use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};

use crate::Result;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GemInfo {
    pub id: String,
    pub name: String,
    pub game_id: String,
    pub variant_id: Option<String>,
    pub granted_effect_id: String,
    pub secondary_granted_effect_id: Option<String>,
    pub additional_granted_effect_id: Option<String>,
    pub further_granted_effect_ids: Vec<String>,
    pub granted_effect_display_order: Vec<usize>,
    pub natural_max_level: Option<u32>,
    pub is_support: bool,
    pub is_vaal: bool,
    pub attributes: [bool; 3],
    pub attribute_shares: [f64; 3],
    #[serde(serialize_with = "crate::stored::sorted")]
    pub tags: FxHashSet<String>,
}

impl GemInfo {
    pub fn attribute_requirement(&self, attribute: usize, level_requirement: u32) -> f64 {
        let share = self.attribute_shares[attribute];
        if share == 0.0 || self.is_support {
            return 0.0;
        }
        let base = 5.0 + (f64::from(level_requirement) - 3.0) * 1.7;
        let needed = (base * (share / 100.0).powf(0.9) + 0.5).floor() + 4.0;
        if needed < 8.0 { 0.0 } else { needed }
    }

    fn grants(&self, effect_id: &str) -> bool {
        self.granted_effect_id == effect_id
            || self.secondary_granted_effect_id.as_deref() == Some(effect_id)
            || self.additional_granted_effect_id.as_deref() == Some(effect_id)
            || self.further_granted_effect_ids.iter().any(|id| id == effect_id)
    }

    pub fn displayed_effect_ids(&self) -> Vec<&String> {
        let mut rest: Vec<Option<&String>> = std::iter::once(&self.granted_effect_id)
            .chain(&self.secondary_granted_effect_id)
            .chain(&self.additional_granted_effect_id)
            .chain(&self.further_granted_effect_ids)
            .map(Some)
            .collect();
        let mut shown = Vec::with_capacity(rest.len());
        for (slot, &index) in self.granted_effect_display_order.iter().enumerate() {
            let picked = if rest.get(index).is_some_and(Option::is_some) { index } else { slot };
            shown.extend(rest.get_mut(picked).and_then(Option::take));
        }
        shown.extend(rest.into_iter().flatten());
        shown
    }
}

impl GemInfo {
    pub fn is_type(&self, kind: &str) -> bool {
        let tag = |t: &str| self.tags.contains(t);
        match kind {
            "all" => true,
            "elemental" => tag("fire") || tag("cold") || tag("lightning"),
            "aoe" => tag("area"),
            "trap or mine" => tag("trap") || tag("mine"),
            "active skill" | "grants_active_skill" | "skill" => {
                tag("grants_active_skill") && !tag("support")
            }
            "non-vaal" => !tag("vaal"),
            "non-exceptional" => !tag("exceptional"),
            "tamed companion" => self.name.eq_ignore_ascii_case("companion: {0}"),
            "summon spectre" => self.name.eq_ignore_ascii_case("spectre: {0}"),
            "reqStr" => self.attributes[0],
            "reqDex" => self.attributes[1],
            "reqInt" => self.attributes[2],
            _ => {
                let same = |text: Option<&str>, lower: &str| {
                    text.is_some_and(|text| text.bytes().map(|b| b.to_ascii_lowercase()).eq(lower.bytes()))
                };
                let name = self.name.as_str();
                let base = if same(name.get(..5), "vaal ") { &name[5..] } else { name };
                let rest = || base.get(kind.len()..).filter(|_| same(base.get(..kind.len()), kind));
                same(Some(name), kind)
                    || same(Some(base), kind)
                    || rest().is_some_and(|rest| same(rest.get(..4), " of "))
                    || tag("vaal")
                        && self
                            .secondary_granted_effect_id
                            .as_ref()
                            .is_some_and(|id| id.eq_ignore_ascii_case(&kind.replace(' ', "")))
                    || tag(kind)
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SkillModTag {
    Condition { var: String, neg: bool },
    AnyCondition { vars: Vec<String>, neg: bool },
    AnySkillType(Vec<String>),
    Multiplier { var: String, div: f64, limit: Option<f64> },
    PerStat { stat: String, div: f64, div_var: Option<String> },
    TotalLimit(f64),
    LimitVar { var: String, total: bool },
    InverseMultiplier { var: String },
    PercentStat { stat: String, percent: f64 },
    MultiplierThreshold { var: String, threshold: f64, upper: bool },
    StatThreshold { stat: String, threshold: f64, upper: bool },
    DistanceRamp { from: (f32, f32), to: (f32, f32) },
    SkillType { name: String, neg: bool },
    WarcryPower { div: f64, limit: Option<f64> },
    ConsumedCharge { power: bool },
    MinionSide,
    SkillPart { parts: Vec<u32>, neg: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum SkillModMapping {
    Mod {
        name: String,
        ty: String,
        value: Option<f64>,
        flags: u64,
        keyword_flags: u64,
        global_effect: Option<String>,
        buff_name: Option<String>,
        unscalable: bool,
        div: f64,
        mult: f64,
        added: f64,
        tags: Vec<SkillModTag>,
    },
    Flag {
        name: String,
        global_effect: Option<String>,
        tags: Vec<SkillModTag>,
    },
    SkillData {
        key: String,
        value: Option<f64>,
        div: f64,
        tags: Vec<SkillModTag>,
    },
    GemProperty {
        quality: bool,
        gate: GemPropertyGate,
    },
}

fn consumed_charge_scalar(tag: &str) -> Option<SkillModTag> {
    match extract_str_field(tag, "scalar = \"")?.as_str() {
        "ConsumedPowerChargeEffect" => Some(SkillModTag::ConsumedCharge { power: true }),
        "ConsumedFrenzyChargeEffect" => Some(SkillModTag::ConsumedCharge { power: false }),
        _ => None,
    }
}

pub fn mapped_value(value: Option<f64>, stat: f64, mult: f64, div: f64, added: f64) -> f64 {
    value.unwrap_or(stat * mult / div.max(1e-9) + added)
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum GemPropertyGate {
    Always,
    AnyGemTag(Vec<String>),
    AnySkillType(Vec<String>),
    SupportCount { count: usize, exact: bool },
}

pub const COSTS: [&str; 17] = [
    "Mana",
    "Life",
    "ES",
    "Ward",
    "Soul",
    "Rage",
    "ManaPercent",
    "LifePercent",
    "ESPercent",
    "WardPercent",
    "ManaPerMinute",
    "LifePerMinute",
    "ESPerMinute",
    "WardPerMinute",
    "ManaPercentPerMinute",
    "LifePercentPerMinute",
    "ESPercentPerMinute",
];

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillLevelDef {
    pub values: Vec<f64>,
    pub stat_interpolation: Vec<u8>,
    pub level_requirement: u32,
    pub actor_level: Option<f64>,
    pub crit_chance: Option<f64>,
    pub damage_effectiveness: Option<f64>,
    pub base_multiplier: Option<f64>,
    pub attack_speed_multiplier: Option<f64>,
    pub attack_time: Option<f64>,
    pub additional_attack_time: Option<f64>,
    pub cooldown: Option<f64>,
    pub stored_uses: Option<f64>,
    pub mana_reservation_percent: Option<f64>,
    pub mana_reservation_flat: Option<f64>,
    pub spirit_reservation_flat: Option<f64>,
    pub reservation_multiplier: Option<f64>,
    pub life_reservation_percent: Option<f64>,
    pub life_reservation_flat: Option<f64>,
    pub mana_multiplier: Option<f64>,
    pub mana_cost: Option<f64>,
    pub life_cost: Option<f64>,
    pub mana_cost_per_minute: Option<f64>,
    /// Every cost by its place in `COSTS`.
    pub costs: [f64; COSTS.len()],
    pub has_cost: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatSetDef {
    pub label: String,
    pub base_effectiveness: f64,
    pub incremental_effectiveness: f64,
    pub damage_incremental_effectiveness: f64,
    pub base_flags: Vec<String>,
    pub stats: Vec<String>,
    pub constant_stats: Vec<(String, f64)>,
    pub levels: FxHashMap<u32, SkillLevelDef>,
    pub local_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub base_mods: Vec<SkillModMapping>,
    pub dps_mult: Option<f64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MinionDef {
    pub id: String,
    pub name: String,
    pub life: f64,
    pub life_per_level: Option<f64>,
    pub life_scaling: Option<String>,
    pub energy_shield: f64,
    pub armour: f64,
    pub evasion: f64,
    pub resists: [f64; 4],
    pub companion_resists: [f64; 4],
    pub damage: f64,
    pub damage_spread: f64,
    pub attack_time: f64,
    pub crit_chance: f64,
    pub limit: Option<String>,
    pub weapon_type: Option<String>,
    pub damage_ignores_attack_speed: bool,
    pub hostile: bool,
    pub mercenary: bool,
    pub mana_per_level: f64,
    pub accuracy_per_level: f64,
    pub permanent_damage_penalty: f64,
    pub companion_reservation: Option<f64>,
    pub spectre_reservation: Option<f64>,
    pub hidden: bool,
    pub skills: Vec<String>,
    pub mods: Vec<SkillModMapping>,
    pub umbral_well_buff: Option<SkillModMapping>,
    pub player_buffs: Vec<SkillModMapping>,
    pub minion_buffs: Vec<SkillModMapping>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GrantedEffectDef {
    pub id: String,
    pub name: String,
    pub support: bool,
    pub cast_time: f64,
    pub skill_types: Vec<String>,
    pub minion_skill_types: Vec<String>,
    pub ignore_minion_types: bool,
    pub is_trigger: bool,
    pub support_gems_only: bool,
    pub minion_list: Vec<String>,
    pub added_minions: Vec<String>,
    pub minion_uses: Vec<String>,
    pub minion_has_item_set: bool,
    pub minion_skill_support: Option<String>,
    pub minion_unarmed_class: Option<String>,
    pub minion_checks_weapons: bool,
    pub minion_hollow_palm: bool,
    pub base_flags: Vec<String>,
    pub add_flags: Vec<String>,
    pub add_skill_types: Vec<String>,
    pub require_skill_types: Vec<String>,
    pub exclude_skill_types: Vec<String>,
    pub gem_families: Vec<String>,
    pub weapon_types: Vec<String>,
    pub cannot_be_supported: bool,
    pub color: u8,
    pub hidden: bool,
    pub from_item: bool,
    pub from_tree: bool,
    pub totem_id: u32,
    pub base_effectiveness: f64,
    pub incremental_effectiveness: f64,
    pub damage_incremental_effectiveness: f64,
    pub stats: Vec<String>,
    pub constant_stats: Vec<(String, f64)>,
    pub quality_stats: Vec<(String, f64)>,
    pub extra_quality_stats: Vec<(String, f64)>,
    pub levels: FxHashMap<u32, SkillLevelDef>,
    pub stat_set_levels: FxHashMap<u32, SkillLevelDef>,
    pub local_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub extra_stat_sets: Vec<StatSetDef>,
    pub first_part_area: Option<bool>,
    pub first_part_dps_mult: f64,
    pub parts_area: Vec<Option<bool>>,
    pub parts_melee: Vec<Option<bool>>,
    pub parts_projectile: Vec<Option<bool>>,
    pub parts_spell: Vec<Option<bool>>,
    pub parts_dps_mult: Vec<f64>,
    pub base_mod_flags: Vec<String>,
    pub base_mods: Vec<SkillModMapping>,
    pub mercenary: bool,
    pub base_skill: Option<String>,
    pub mercenary_supports: Vec<String>,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct GemQuality {
    pub percent: u32,
    pub extra_effect: bool,
}

impl From<u32> for GemQuality {
    fn from(percent: u32) -> Self {
        Self { percent, extra_effect: false }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct ActorLevel {
    level: u32,
    minion: bool,
}

impl ActorLevel {
    pub fn minion(level: u32) -> Self {
        Self { level, minion: true }
    }

    fn resolve(self, game: Game, rows: usize, row: &SkillLevelDef, granted: Option<&SkillLevelDef>) -> f64 {
        let own = self.level.max(1) as f64;
        if self.minion && (game == Game::Poe1 || rows < 5) {
            return own;
        }
        row.actor_level
            .filter(|&l| l > 0.0)
            .or_else(|| granted.map(|g| g.level_requirement as f64).filter(|&l| l > 0.0))
            .unwrap_or(own)
    }
}

impl From<u32> for ActorLevel {
    fn from(level: u32) -> Self {
        Self { level, minion: false }
    }
}

struct MonsterRows<'a> {
    low: &'a SkillLevelDef,
    high: Option<&'a SkillLevelDef>,
    level: f64,
}

impl<'a> MonsterRows<'a> {
    fn find(
        game: Game,
        eff: &GrantedEffectDef,
        rows: &'a FxHashMap<u32, SkillLevelDef>,
        actor: ActorLevel,
    ) -> Option<Self> {
        let unlevelled = eff.levels.len() == 1
            || eff.levels.len() == 2 && eff.levels.get(&2).is_some_and(|row| row.level_requirement == 0);
        if game != Game::Poe2 || !actor.minion || rows.len() <= 1 || !unlevelled {
            return None;
        }
        let level = f64::from(actor.level);
        let mut ordered: Vec<_> = rows.iter().collect();
        ordered.sort_by_key(|(index, _)| **index);
        let above = |row: &SkillLevelDef| row.actor_level.unwrap_or(0.0) > level;
        let first = ordered.first()?.1;
        let low = ordered.iter().map(|(_, row)| *row).rfind(|row| !above(row)).unwrap_or(first);
        let high = ordered.iter().skip(1).map(|(_, row)| *row).find(|row| above(row));
        Some(Self { low, high, level })
    }

    fn value(&self, index: usize) -> Option<f64> {
        let low = *self.low.values.get(index)?;
        if self.low.stat_interpolation.get(index) != Some(&1) {
            return None;
        }
        let Some(high) = self.high else {
            return Some(low);
        };
        let from = self.low.actor_level.unwrap_or(0.0);
        let share = (self.level - from).max(0.0) / (high.actor_level.unwrap_or(0.0) - from);
        Some((low + (high.values.get(index).copied().unwrap_or(low) - low) * share).floor())
    }
}

fn between_rows(rows: &FxHashMap<u32, SkillLevelDef>, own: &SkillLevelDef, index: usize, actor_level: f64) -> Option<f64> {
    let mut ordered: Vec<_> = rows.iter().collect();
    ordered.sort_by_key(|(level, _)| **level);
    let at = ordered.iter().position(|(_, row)| std::ptr::eq(*row, own))?;
    let next = (at + 1).min(ordered.len() - 1);
    let (low, high) = (ordered[next.checked_sub(1)?].1, ordered[next].1);
    let (from, to) = (*low.values.get(index)?, *high.values.get(index)?);
    let span = f64::from(high.level_requirement) - f64::from(low.level_requirement);
    let share = (actor_level - f64::from(low.level_requirement)) / span;
    share.is_finite().then(|| (from + (to - from) * share).round())
}

fn add_quality_stats(out: &mut FxHashMap<String, f64>, eff: &GrantedEffectDef, quality: GemQuality) {
    let extra = quality.extra_effect.then_some(&eff.extra_quality_stats);
    for (key, per_percent) in eff.quality_stats.iter().chain(extra.into_iter().flatten()) {
        let v = (per_percent * f64::from(quality.percent)).trunc();
        if v != 0.0 {
            *out.entry(key.clone()).or_insert(0.0) += v;
        }
    }
}

pub fn type_expression_matches(expression: &[String], has_type: impl Fn(&str) -> bool) -> bool {
    let mut stack: Vec<bool> = Vec::new();
    for token in expression {
        match token.as_str() {
            "OR" | "AND" => {
                let (Some(b), Some(a)) = (stack.pop(), stack.pop()) else {
                    return false;
                };
                stack.push(if token == "OR" { a || b } else { a && b });
            }
            "NOT" => {
                let Some(a) = stack.pop() else {
                    return false;
                };
                stack.push(!a);
            }
            ty => stack.push(has_type(ty)),
        }
    }
    stack.contains(&true)
}

fn deals_damage(base_flags: &[String], stats: &[String], constant_stats: &[(String, f64)]) -> bool {
    let mut names = stats.iter().chain(constant_stats.iter().map(|(name, _)| name));
    if names.clone().any(|name| name == "base_deal_no_damage") {
        return false;
    }
    base_flags.iter().any(|flag| flag == "attack")
        || names.any(|name| {
            name.split_once("_minimum_").is_some_and(|(_, rest)| rest.contains("damage"))
                || name.contains("damage_to_deal_per_minute")
                || name.starts_with("corpse_explosion_monster_life")
                || name.ends_with("of_current_life_consumed")
        })
}

impl SkillModMapping {
    fn is_global(&self) -> bool {
        matches!(self, Self::Mod { global_effect: Some(_), .. } | Self::Flag { global_effect: Some(_), .. })
    }
}

impl GrantedEffectDef {
    /// The player skill whose rules a mercenary's skill follows, or its own id.
    pub fn rule_id(&self) -> &str {
        self.base_skill.as_deref().unwrap_or(&self.id)
    }

    pub fn has_skill_type(&self, ty: &str) -> bool {
        self.skill_types.iter().any(|t| t == ty)
    }

    pub fn has_base_flag(&self, f: &str) -> bool {
        self.base_flags.iter().any(|t| t == f)
    }

    pub fn is_awakened_form_of(&self, other: &Self) -> bool {
        self.id != other.id && self.id.replacen("Awakened", "", 1) == other.id
    }

    pub fn has_global_effect(&self) -> bool {
        // The stats of these skills map to nothing here: their own rule reads them, or no number depends on them.
        matches!(self.id.as_str(), "MoltenShell" | "VaalMoltenShell" | "VaalDiscipline" | "RallyingCry")
            || std::iter::once(&self.local_stat_map)
            .chain(self.extra_stat_sets.iter().map(|set| &set.local_stat_map))
            .flat_map(|map| map.values().flatten())
            .chain(&self.base_mods)
            .chain(self.extra_stat_sets.iter().flat_map(|set| &set.base_mods))
            .any(|m| {
                matches!(
                    m,
                    SkillModMapping::Mod { global_effect: Some(_), .. } | SkillModMapping::Flag { global_effect: Some(_), .. }
                )
            })
    }

    pub fn accepts_socketed(&self, active: &GrantedEffectDef) -> bool {
        !active.from_item
            && type_expression_matches(&self.require_skill_types, |ty| active.has_skill_type(ty))
            && !type_expression_matches(&self.exclude_skill_types, |ty| active.has_skill_type(ty))
    }

    pub fn can_support(&self, game: Game, active: &GrantedEffectDef) -> bool {
        self.can_support_as(game, active, &active.skill_types)
    }

    /// As `can_support`, with the skill types `active` has once other supports added theirs.
    pub fn can_support_as(&self, game: Game, active: &GrantedEffectDef, types: &[String]) -> bool {
        if self.mercenary || active.mercenary {
            return !active.cannot_be_supported && active.mercenary_supports.contains(&self.id);
        }
        let has = |ty: &str| types.iter().any(|t| t == ty);
        let has_or_minion = |ty: &str| has(ty) || !self.ignore_minion_types && active.minion_skill_types.iter().any(|t| t == ty);
        let supports_totem_using = || {
            active.has_skill_type("UsedByTotem")
                && !active.from_item
                && type_expression_matches(&self.require_skill_types, |ty| ty == "SummonsTotem" || has_or_minion(ty))
        };
        !active.cannot_be_supported
            && !type_expression_matches(&self.exclude_skill_types, has)
            && (game == Game::Poe2 || self.shares_weapon_type(active, has("SkillGrantedBySupport")))
            && (self.require_skill_types.is_empty()
                || type_expression_matches(&self.require_skill_types, has_or_minion)
                || game == Game::Poe2 && supports_totem_using())
    }

    fn shares_weapon_type(&self, active: &GrantedEffectDef, granted_by_support: bool) -> bool {
        self.weapon_types.is_empty()
            || active.weapon_types.is_empty() && granted_by_support
            || self.weapon_types.iter().any(|ty| active.weapon_types.contains(ty))
    }

    pub fn is_attack(&self) -> bool {
        self.has_skill_type("Attack") || self.has_base_flag("attack")
    }

    pub fn is_spell(&self) -> bool {
        self.has_skill_type("Spell") || self.has_base_flag("spell")
    }

    pub fn is_aura(&self) -> bool {
        self.has_skill_type("Aura") || self.has_base_flag("aura")
    }

    pub fn is_curse(&self) -> bool {
        self.has_skill_type("Curse")
            || self.has_skill_type("Hex")
            || self.has_skill_type("AppliesCurse")
            || self.has_base_flag("curse")
    }

    pub fn is_mark(&self) -> bool {
        self.has_skill_type("Mark")
    }

    pub fn is_herald(&self) -> bool {
        self.has_skill_type("Herald")
    }

    pub fn is_minion(&self) -> bool {
        self.has_skill_type("Minion") || self.has_base_flag("minion")
    }

    pub fn default_stat_set(&self) -> u32 {
        if self.extra_stat_sets.is_empty() || deals_damage(&self.base_flags, &self.stats, &self.constant_stats) {
            return 1;
        }
        if self.id == "RollingSlamPlayer" {
            return 3;
        }
        let set_deals = |index: u32| {
            self.extra_stat_set(index).is_some_and(|set| deals_damage(&set.base_flags, &set.stats, &set.constant_stats))
        };
        self.constant_stats
            .iter()
            .filter(|(stat, _)| stat == "dps_display_statset_index")
            .map(|&(_, index)| index as u32)
            .rfind(|&index| set_deals(index))
            .or_else(|| (2..=self.extra_stat_sets.len() as u32 + 1).find(|&index| set_deals(index)))
            .unwrap_or(1)
    }

    pub fn extra_stat_set(&self, index: u32) -> Option<&StatSetDef> {
        self.extra_stat_sets.get(index.checked_sub(2)? as usize)
    }

    pub fn base_mods_of(&self, stat_set: u32) -> impl Iterator<Item = &SkillModMapping> {
        let extra = self.extra_stat_set(stat_set);
        let own = extra.map_or(&self.base_mods, |ss| &ss.base_mods);
        let shared = extra.map_or(&[][..], |_| &self.base_mods[..]);
        own.iter()
            .chain(shared.iter().filter(|m| matches!(m, SkillModMapping::Mod { global_effect: Some(_), .. })))
    }

    pub fn hits_for_player(&self) -> bool {
        ["attack", "area", "melee", "projectile", "hit"].iter().any(|f| self.has_base_flag(f))
    }
}

/// The part of a skill that the game files do not hold.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SkillRules {
    pub base_flags: Vec<String>,
    pub add_flags: Vec<String>,
    pub base_mod_flags: Vec<String>,
    pub base_mods: Vec<SkillModMapping>,
    pub local_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub minion_list: Vec<String>,
    pub added_minions: Vec<String>,
    pub minion_uses: Vec<String>,
    pub minion_has_item_set: bool,
    pub minion_skill_support: Option<String>,
    pub minion_unarmed_class: Option<String>,
    pub minion_checks_weapons: bool,
    pub minion_hollow_palm: bool,
    pub first_part_area: Option<bool>,
    pub first_part_dps_mult: Option<f64>,
    pub parts_area: Vec<Option<bool>>,
    pub parts_melee: Vec<Option<bool>>,
    pub parts_projectile: Vec<Option<bool>>,
    pub parts_spell: Vec<Option<bool>>,
    pub parts_dps_mult: Vec<f64>,
    pub stat_sets: Vec<StatSetRules>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct StatSetRules {
    pub base_flags: Vec<String>,
    pub base_mods: Vec<SkillModMapping>,
    pub local_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub dps_mult: Option<f64>,
}

impl SkillRules {
    fn exchange(&mut self, skill: &mut GrantedEffectDef) {
        use std::mem::swap;
        swap(&mut self.base_flags, &mut skill.base_flags);
        swap(&mut self.add_flags, &mut skill.add_flags);
        swap(&mut self.base_mod_flags, &mut skill.base_mod_flags);
        swap(&mut self.base_mods, &mut skill.base_mods);
        swap(&mut self.local_stat_map, &mut skill.local_stat_map);
        swap(&mut self.minion_list, &mut skill.minion_list);
        swap(&mut self.added_minions, &mut skill.added_minions);
        swap(&mut self.minion_uses, &mut skill.minion_uses);
        swap(&mut self.minion_has_item_set, &mut skill.minion_has_item_set);
        swap(&mut self.minion_skill_support, &mut skill.minion_skill_support);
        swap(&mut self.minion_unarmed_class, &mut skill.minion_unarmed_class);
        swap(&mut self.minion_checks_weapons, &mut skill.minion_checks_weapons);
        swap(&mut self.minion_hollow_palm, &mut skill.minion_hollow_palm);
        swap(&mut self.first_part_area, &mut skill.first_part_area);
        swap(&mut self.parts_area, &mut skill.parts_area);
        swap(&mut self.parts_melee, &mut skill.parts_melee);
        swap(&mut self.parts_projectile, &mut skill.parts_projectile);
        swap(&mut self.parts_spell, &mut skill.parts_spell);
        swap(&mut self.parts_dps_mult, &mut skill.parts_dps_mult);
        for (own, set) in self.stat_sets.iter_mut().zip(&mut skill.extra_stat_sets) {
            swap(&mut own.base_flags, &mut set.base_flags);
            swap(&mut own.base_mods, &mut set.base_mods);
            swap(&mut own.local_stat_map, &mut set.local_stat_map);
            swap(&mut own.dps_mult, &mut set.dps_mult);
        }
    }

    /// Takes the rules out of `skill` and leaves what the game files hold.
    pub fn take_from(skill: &mut GrantedEffectDef) -> Self {
        let mut rules = Self { stat_sets: vec![StatSetRules::default(); skill.extra_stat_sets.len()], ..Self::default() };
        rules.exchange(skill);
        rules.first_part_dps_mult = Some(std::mem::take(&mut skill.first_part_dps_mult)).filter(|&mult| mult != 1.0);
        if rules.stat_sets.iter().all(|set| *set == StatSetRules::default()) {
            rules.stat_sets.clear();
        }
        rules
    }

    pub fn give_to(mut self, skill: &mut GrantedEffectDef) {
        self.exchange(skill);
        skill.first_part_dps_mult = self.first_part_dps_mult.unwrap_or(1.0);
    }
}

/// The part of a minion that the game files do not hold.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MinionRules {
    pub hidden: bool,
    pub mods: Vec<SkillModMapping>,
    pub umbral_well_buff: Option<SkillModMapping>,
    pub player_buffs: Vec<SkillModMapping>,
    pub minion_buffs: Vec<SkillModMapping>,
}

impl MinionRules {
    fn exchange(&mut self, minion: &mut MinionDef) {
        use std::mem::swap;
        swap(&mut self.hidden, &mut minion.hidden);
        swap(&mut self.mods, &mut minion.mods);
        swap(&mut self.umbral_well_buff, &mut minion.umbral_well_buff);
        swap(&mut self.player_buffs, &mut minion.player_buffs);
        swap(&mut self.minion_buffs, &mut minion.minion_buffs);
    }

    pub fn take_from(minion: &mut MinionDef) -> Self {
        let mut rules = Self::default();
        rules.exchange(minion);
        rules
    }

    pub fn give_to(mut self, minion: &mut MinionDef) {
        self.exchange(minion);
    }
}

/// Everything a `SkillDatabase` is built from, in the order it was read.
#[derive(Clone, Debug, Default)]
pub struct SkillParts {
    pub gems: Vec<GemInfo>,
    pub skills: Vec<GrantedEffectDef>,
    pub mercenary_skills: Vec<GrantedEffectDef>,
    pub minions: Vec<MinionDef>,
    pub stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub monster_levels: MonsterLevels,
    pub mercenary_builds: FxHashMap<String, crate::MercenaryStats>,
    pub mercenary_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub skill_type_ids: FxHashMap<String, u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MonsterLevels {
    pub damage: Vec<f64>,
    pub ally_damage: Vec<f64>,
    pub life: [Vec<f64>; 3],
    pub ally_life: Vec<f64>,
    pub armour: Vec<f64>,
    pub evasion: Vec<f64>,
}

#[derive(Clone, Debug, Default)]
pub struct SkillDatabase {
    pub gems_by_id: FxHashMap<String, GemInfo>,
    pub gems_by_name: FxHashMap<String, String>,
    pub effects: FxHashMap<String, GrantedEffectDef>,
    pub global_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub minions: FxHashMap<String, MinionDef>,
    pub monster_damage: Vec<f64>,
    pub ally_damage: Vec<f64>,
    pub monster_life: [Vec<f64>; 3],
    pub ally_life: Vec<f64>,
    pub monster_armour: Vec<f64>,
    pub monster_evasion: Vec<f64>,
    pub mercenary_builds: FxHashMap<String, crate::MercenaryStats>,
    pub mercenary_stat_map: FxHashMap<String, Vec<SkillModMapping>>,
    pub skill_type_ids: FxHashMap<String, u32>,
    gem_by_effect: FxHashMap<String, String>,
    gem_by_variant: FxHashMap<String, String>,
    gems_by_game_id: FxHashMap<String, Vec<String>>,
}

impl SkillDatabase {
    pub fn load_from_data_dir(data_dir: &Path) -> Result<Self> {
        Ok(Self::from_parts(SkillParts::read_pob(data_dir)?))
    }

    pub fn from_parts(parts: SkillParts) -> Self {
        let levels = parts.monster_levels;
        let mut db = Self {
            skill_type_ids: parts.skill_type_ids,
            mercenary_builds: parts.mercenary_builds,
            mercenary_stat_map: parts.mercenary_stat_map,
            global_stat_map: parts.stat_map,
            monster_damage: levels.damage,
            ally_damage: levels.ally_damage,
            monster_life: levels.life,
            ally_life: levels.ally_life,
            monster_armour: levels.armour,
            monster_evasion: levels.evasion,
            minions: parts.minions.into_iter().map(|minion| (minion.id.clone(), minion)).collect(),
            effects: parts.skills.into_iter().map(|skill| (skill.id.clone(), skill)).collect(),
            ..Self::default()
        };
        for g in parts.gems {
            db.gems_by_name
                .entry(g.name.to_ascii_lowercase())
                .or_insert_with(|| g.granted_effect_id.clone());
            if let Some(vid) = &g.variant_id {
                db.gem_by_variant.entry(vid.clone()).or_insert_with(|| g.id.clone());
                db.gems_by_name
                    .entry(vid.to_ascii_lowercase())
                    .or_insert_with(|| g.granted_effect_id.clone());
            }
            for effect in std::iter::once(&g.granted_effect_id)
                .chain(&g.secondary_granted_effect_id)
                .chain(&g.additional_granted_effect_id)
                .chain(&g.further_granted_effect_ids)
            {
                db.gem_by_effect
                    .entry(effect.clone())
                    .or_insert_with(|| g.id.clone());
            }
            db.gems_by_game_id.entry(g.game_id.clone()).or_default().push(g.id.clone());
            db.gems_by_id.insert(g.id.clone(), g);
        }
        for eff in crate::mercenary_skills::with_player_rules(parts.mercenary_skills, &db.effects, &db.global_stat_map) {
            let gem = GemInfo {
                id: format!("Mercenary/{}", eff.id),
                name: eff.name.clone(),
                game_id: "Mercenary".to_string(),
                variant_id: Some(eff.id.clone()),
                granted_effect_id: eff.id.clone(),
                is_support: eff.support,
                tags: ["mercenary", if eff.support { "support" } else { "grants_active_skill" }].map(str::to_string).into_iter().collect(),
                ..Default::default()
            };
            db.gem_by_variant.insert(eff.id.clone(), gem.id.clone());
            db.gem_by_effect.insert(eff.id.clone(), gem.id.clone());
            db.gems_by_id.insert(gem.id.clone(), gem);
            db.effects.insert(eff.id.clone(), eff);
        }
        db.add_type_synonyms();
        db
    }

    /// PoB gives some skill types two names, and data uses either one.
    fn add_type_synonyms(&mut self) {
        let mut by_id: FxHashMap<u32, Vec<&String>> = FxHashMap::default();
        for (name, id) in &self.skill_type_ids {
            by_id.entry(*id).or_default().push(name);
        }
        by_id.retain(|_, names| names.len() > 1);
        for effect in self.effects.values_mut() {
            for types in [&mut effect.skill_types, &mut effect.add_skill_types, &mut effect.minion_skill_types] {
                let used = by_id.values().filter(|names| names.iter().any(|name| types.contains(*name))).flatten();
                let missing: Vec<String> = used.filter(|name| !types.contains(**name)).map(|name| name.to_string()).collect();
                types.extend(missing);
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.effects.is_empty()
    }

    pub fn resolve_effect(
        &self,
        skill_id: &str,
        gem_id: &str,
        variant_id: Option<&str>,
        name_spec: &str,
    ) -> Option<&GrantedEffectDef> {
        let same_game_id = self.gems_by_game_id.get(gem_id).map_or(&[][..], Vec::as_slice);
        let mut variants = same_game_id.iter().filter_map(|id| self.gems_by_id.get(id));
        let saved_variant = variants.clone().find(|gem| variant_id.is_some() && gem.variant_id.as_deref() == variant_id);
        if let Some(eff) = saved_variant.and_then(|gem| self.effects.get(&gem.granted_effect_id)) {
            return Some(eff);
        }
        if !skill_id.is_empty() {
            let renamed = !same_game_id.is_empty() && !self.gem_by_effect.contains_key(skill_id);
            if let Some(eff) = self.effects.get(skill_id).filter(|_| !renamed) {
                return Some(eff);
            }
        }
        if let Some(eff) = variants.find_map(|gem| self.effects.get(&gem.granted_effect_id)) {
            return Some(eff);
        }
        if !gem_id.is_empty() {
            if let Some(g) = self.gems_by_id.get(gem_id) {
                if let Some(eff) = self.effects.get(&g.granted_effect_id) {
                    return Some(eff);
                }
            }
        }
        if let Some(vid) = variant_id {
            if let Some(eff) = self.effects.get(vid) {
                return Some(eff);
            }
            if let Some(gid) = self.gems_by_name.get(&vid.to_ascii_lowercase()) {
                if let Some(eff) = self.effects.get(gid) {
                    return Some(eff);
                }
            }
        }
        if !name_spec.is_empty() {
            if let Some(gid) = self.gems_by_name.get(&name_spec.to_ascii_lowercase()) {
                if let Some(eff) = self.effects.get(gid) {
                    return Some(eff);
                }
            }
        }
        None
    }

    pub fn resolve_non_vaal_effect(
        &self,
        skill_id: &str,
        gem_id: &str,
        variant_id: Option<&str>,
        name_spec: &str,
    ) -> Option<&GrantedEffectDef> {
        let by_effect = |id: &str| {
            let gem = self.gems_by_id.get(self.gem_by_effect.get(id)?)?;
            (gem.granted_effect_id == id).then_some(gem)
        };
        by_effect(variant_id.unwrap_or(skill_id))
            .or_else(|| self.gems_by_id.get(gem_id))
            .filter(|gem| gem.is_vaal)
            .and_then(|gem| {
                let own = gem.secondary_granted_effect_id.as_ref()?;
                let transfigured = variant_id
                    .and_then(|v| v.strip_prefix(gem.granted_effect_id.as_str()))
                    .and_then(|suffix| self.effects.get(&format!("{own}{suffix}")));
                transfigured.or_else(|| self.effects.get(own))
            })
            .or_else(|| self.resolve_effect(skill_id, gem_id, variant_id, name_spec))
    }

    pub fn gem_for_variant(&self, variant_id: Option<&str>, effect_id: &str) -> Option<&GemInfo> {
        self.gems_by_id
            .get(self.gem_by_variant.get(variant_id?)?)
            .filter(|g| g.grants(effect_id))
    }

    pub fn gem_for_effect(&self, gem_id: &str, effect_id: &str) -> Option<&GemInfo> {
        let by_id = self.gems_by_id.get(gem_id);
        by_id
            .filter(|g| g.grants(effect_id))
            .or_else(|| self.gems_by_id.get(self.gem_by_effect.get(effect_id)?))
            .or(by_id)
    }

    pub fn granted_effects<'a>(
        &'a self,
        gem_id: &str,
        variant_id: Option<&'a str>,
        effect_id: &str,
    ) -> impl Iterator<Item = &'a GrantedEffectDef> + use<'a> {
        variant_id
            .and_then(|v| self.gems_by_id.get(self.gem_by_variant.get(v)?))
            .filter(|g| g.granted_effect_id == effect_id)
            .or_else(|| self.gem_for_effect(gem_id, effect_id))
            .into_iter()
            .flat_map(GemInfo::displayed_effect_ids)
            .filter_map(move |id| {
                variant_id
                    .and_then(|v| v.strip_prefix("Vaal"))
                    .filter(|v| v.strip_prefix(id.as_str()).is_some_and(|alt| alt.starts_with("Alt")))
                    .and_then(|v| self.effects.get(v))
                    .or_else(|| self.effects.get(id))
            })
    }

    pub fn mod_tags(&self) -> impl Iterator<Item = &SkillModTag> {
        let local = self.effects.values().flat_map(|e| {
            std::iter::once(&e.local_stat_map).chain(e.extra_stat_sets.iter().map(|ss| &ss.local_stat_map))
        });
        std::iter::once(&self.global_stat_map)
            .chain(local)
            .flat_map(|map| map.values().flatten())
            .filter_map(|m| match m {
                SkillModMapping::Mod { tags, .. } => Some(tags),
                _ => None,
            })
            .flatten()
    }

    pub fn stat_mappings<'a>(
        &'a self,
        eff: &'a GrantedEffectDef,
        stat: &str,
    ) -> Option<&'a [SkillModMapping]> {
        eff.local_stat_map
            .get(stat)
            .or_else(|| self.global_stat_map.get(stat))
            .or_else(|| {
                let maps = eff.extra_stat_sets.iter().filter_map(|set| set.local_stat_map.get(stat));
                maps.into_iter().find(|mappings| mappings.iter().any(SkillModMapping::is_global))
            })
            .map(Vec::as_slice)
    }

    pub fn add_global_stats(
        &self,
        game: Game,
        eff: &GrantedEffectDef,
        level: u32,
        actor: ActorLevel,
        stats: &mut FxHashMap<String, f64>,
    ) {
        for index in 2..=eff.extra_stat_sets.len() as u32 + 1 {
            let (extra, _) = self.eval_stat_set_stats(game, eff, index, level, 0u32, actor);
            for (stat, value) in extra {
                if self.stat_mappings(eff, &stat).unwrap_or(&[]).iter().any(SkillModMapping::is_global) {
                    stats.entry(stat).or_insert(value);
                }
            }
        }
    }

    pub fn eval_skill_stats(
        &self,
        game: Game,
        eff: &GrantedEffectDef,
        level: u32,
        quality: impl Into<GemQuality>,
        actor: impl Into<ActorLevel>,
    ) -> (FxHashMap<String, f64>, Option<SkillLevelDef>) {
        let mut out: FxHashMap<String, f64> = FxHashMap::default();
        add_quality_stats(&mut out, eff, quality.into());
        for (k, v) in &eff.constant_stats {
            *out.entry(k.clone()).or_insert(0.0) += *v;
        }

        let ge_lvl = closest_level(&eff.levels, level);
        let ss_lvl = if eff.stat_set_levels.is_empty() {
            ge_lvl
        } else {
            closest_level(&eff.stat_set_levels, level).or(ge_lvl)
        };

        let merged = match (ge_lvl, ss_lvl) {
            (Some(g), Some(s)) => Some(SkillLevelDef {
                values: if !s.values.is_empty() { s.values.clone() } else { g.values.clone() },
                stat_interpolation: if !s.stat_interpolation.is_empty() {
                    s.stat_interpolation.clone()
                } else {
                    g.stat_interpolation.clone()
                },
                level_requirement: if g.level_requirement > 0 { g.level_requirement } else { s.level_requirement },
                actor_level: s.actor_level.or(g.actor_level),
                crit_chance: s.crit_chance.or(g.crit_chance),
                damage_effectiveness: s.damage_effectiveness.or(g.damage_effectiveness),
                base_multiplier: s.base_multiplier.or(g.base_multiplier),
                attack_speed_multiplier: s.attack_speed_multiplier.or(g.attack_speed_multiplier),
                attack_time: s.attack_time.or(g.attack_time),
                additional_attack_time: s.additional_attack_time.or(g.additional_attack_time),
                cooldown: s.cooldown.or(g.cooldown),
                stored_uses: s.stored_uses.or(g.stored_uses),
                mana_reservation_percent: s.mana_reservation_percent.or(g.mana_reservation_percent),
                mana_reservation_flat: s.mana_reservation_flat.or(g.mana_reservation_flat),
                spirit_reservation_flat: s.spirit_reservation_flat.or(g.spirit_reservation_flat),
                reservation_multiplier: s.reservation_multiplier.or(g.reservation_multiplier),
                life_reservation_percent: s.life_reservation_percent.or(g.life_reservation_percent),
                life_reservation_flat: s.life_reservation_flat.or(g.life_reservation_flat),
                mana_multiplier: s.mana_multiplier.or(g.mana_multiplier),
                mana_cost: s.mana_cost.or(g.mana_cost),
                life_cost: s.life_cost.or(g.life_cost),
                mana_cost_per_minute: s.mana_cost_per_minute.or(g.mana_cost_per_minute),
                costs: if s.has_cost { s.costs } else { g.costs },
                has_cost: s.has_cost || g.has_cost,
            }),
            (Some(g), None) => Some(g.clone()),
            (None, Some(s)) => Some(s.clone()),
            (None, None) => None,
        };

        let Some(lvl_row) = ss_lvl else {
            return (out, merged);
        };

        let actor: ActorLevel = actor.into();
        let rows = if eff.stat_set_levels.is_empty() { &eff.levels } else { &eff.stat_set_levels };
        let actor_level = actor.resolve(game, rows.len(), lvl_row, ge_lvl);
        let monster_rows = MonsterRows::find(game, eff, rows, actor);

        let mut avail_eff: Option<f64> = None;
        for (idx, stat_name) in eff.stats.iter().enumerate() {
            let raw = lvl_row.values.get(idx).copied().unwrap_or(1.0);
            let interp = lvl_row.stat_interpolation.get(idx).copied().unwrap_or(1);
            let val = if interp == 3 {
                let e = *avail_eff.get_or_insert_with(|| match game {
                    Game::Poe1 => {
                        let base = 3.885209 + 0.360246 * (actor_level - 1.0);
                        base * eff.base_effectiveness
                            * (1.0 + eff.incremental_effectiveness).powf(actor_level - 1.0)
                    }
                    Game::Poe2 => {
                        3.885209
                            * eff.base_effectiveness
                            * (1.0 + eff.incremental_effectiveness * (actor_level - 1.0))
                            * (1.0 + eff.damage_incremental_effectiveness).powf(actor_level - 1.0)
                    }
                });
                (e * raw).round()
            } else if interp == 2 && game == Game::Poe1 {
                between_rows(rows, lvl_row, idx, actor_level).unwrap_or(raw)
            } else {
                monster_rows.as_ref().and_then(|rows| rows.value(idx)).unwrap_or(raw)
            };
            *out.entry(stat_name.clone()).or_insert(0.0) += val;
        }

        (out, merged)
    }

    pub fn eval_stat_set_stats(
        &self,
        game: Game,
        eff: &GrantedEffectDef,
        stat_set_index: u32,
        level: u32,
        quality: impl Into<GemQuality>,
        actor: impl Into<ActorLevel>,
    ) -> (FxHashMap<String, f64>, Option<SkillLevelDef>) {
        if stat_set_index <= 1 {
            return self.eval_skill_stats(game, eff, level, quality, actor);
        }
        let Some(ss) = eff.extra_stat_sets.get((stat_set_index - 2) as usize) else {
            return self.eval_skill_stats(game, eff, level, quality, actor);
        };
        let mut out: FxHashMap<String, f64> = FxHashMap::default();
        add_quality_stats(&mut out, eff, quality.into());
        for (k, v) in &ss.constant_stats {
            *out.entry(k.clone()).or_insert(0.0) += *v;
        }
        let ge_lvl = closest_level(&eff.levels, level);
        let ss_lvl = closest_level(&ss.levels, level).or(ge_lvl);
        let merged = match (ge_lvl, ss_lvl) {
            (Some(g), Some(s)) => Some(SkillLevelDef {
                values: if !s.values.is_empty() { s.values.clone() } else { g.values.clone() },
                stat_interpolation: if !s.stat_interpolation.is_empty() {
                    s.stat_interpolation.clone()
                } else {
                    g.stat_interpolation.clone()
                },
                level_requirement: if g.level_requirement > 0 { g.level_requirement } else { s.level_requirement },
                actor_level: s.actor_level.or(g.actor_level),
                crit_chance: s.crit_chance.or(g.crit_chance),
                damage_effectiveness: s.damage_effectiveness.or(g.damage_effectiveness),
                base_multiplier: s.base_multiplier.or(g.base_multiplier),
                attack_speed_multiplier: s.attack_speed_multiplier.or(g.attack_speed_multiplier),
                attack_time: s.attack_time.or(g.attack_time),
                additional_attack_time: s.additional_attack_time.or(g.additional_attack_time),
                cooldown: s.cooldown.or(g.cooldown),
                stored_uses: s.stored_uses.or(g.stored_uses),
                mana_reservation_percent: s.mana_reservation_percent.or(g.mana_reservation_percent),
                mana_reservation_flat: s.mana_reservation_flat.or(g.mana_reservation_flat),
                spirit_reservation_flat: s.spirit_reservation_flat.or(g.spirit_reservation_flat),
                reservation_multiplier: s.reservation_multiplier.or(g.reservation_multiplier),
                life_reservation_percent: s.life_reservation_percent.or(g.life_reservation_percent),
                life_reservation_flat: s.life_reservation_flat.or(g.life_reservation_flat),
                mana_multiplier: s.mana_multiplier.or(g.mana_multiplier),
                mana_cost: s.mana_cost.or(g.mana_cost),
                life_cost: s.life_cost.or(g.life_cost),
                mana_cost_per_minute: s.mana_cost_per_minute.or(g.mana_cost_per_minute),
                costs: if s.has_cost { s.costs } else { g.costs },
                has_cost: s.has_cost || g.has_cost,
            }),
            (Some(g), None) => Some(g.clone()),
            (None, Some(s)) => Some(s.clone()),
            (None, None) => None,
        };
        let Some(lvl_row) = ss_lvl else {
            return (out, merged);
        };
        let actor: ActorLevel = actor.into();
        let actor_level = actor.resolve(game, ss.levels.len(), lvl_row, ge_lvl);
        let monster_rows = MonsterRows::find(game, eff, &ss.levels, actor);
        let mut avail_eff: Option<f64> = None;
        for (idx, stat_name) in ss.stats.iter().enumerate() {
            let raw = lvl_row.values.get(idx).copied().unwrap_or(1.0);
            let interp = lvl_row.stat_interpolation.get(idx).copied().unwrap_or(1);
            let val = if interp == 3 {
                let e = *avail_eff.get_or_insert_with(|| match game {
                    Game::Poe1 => {
                        let base = 3.885209 + 0.360246 * (actor_level - 1.0);
                        base * ss.base_effectiveness
                            * (1.0 + ss.incremental_effectiveness).powf(actor_level - 1.0)
                    }
                    Game::Poe2 => {
                        3.885209
                            * ss.base_effectiveness
                            * (1.0 + ss.incremental_effectiveness * (actor_level - 1.0))
                            * (1.0 + ss.damage_incremental_effectiveness).powf(actor_level - 1.0)
                    }
                });
                (e * raw).round()
            } else {
                monster_rows.as_ref().and_then(|rows| rows.value(idx)).unwrap_or(raw)
            };
            *out.entry(stat_name.clone()).or_insert(0.0) += val;
        }
        (out, merged)
    }
}

impl SkillParts {
    pub fn read_pob(data_dir: &Path) -> Result<Self> {
        let read = |file: &str| -> Result<String> {
            let path = data_dir.join(file);
            Ok(if path.is_file() { std::fs::read_to_string(path)? } else { String::new() })
        };
        let mut parts = Self {
            gems: parse_gems_lua(&read("Gems.lua")?),
            stat_map: parse_stat_map_block(&read("SkillStatMap.lua")?, false),
            skill_type_ids: crate::config_options::load_skill_type_ids(&data_dir.join("Global.lua"))?,
            mercenary_builds: crate::mercenary_builds::load_mercenary_builds(data_dir),
            mercenary_stat_map: crate::mercenary_builds::load_mercenary_stat_map(data_dir),
            mercenary_skills: crate::mercenary_skills::read_mercenary_skills(&read("Skills/mercenary.lua")?),
            ..Self::default()
        };
        for (file, limit) in [("Minions.lua", None), ("Spectres.lua", Some("ActiveSpectreLimit"))] {
            for mut m in parse_minions_lua(&read(file)?) {
                m.limit = limit.map(str::to_string).or(m.limit);
                parts.minions.push(m);
            }
        }
        let misc = read("Misc.lua")?;
        parts.monster_levels = MonsterLevels {
            damage: number_table(&misc, "data.monsterDamageTable = {"),
            ally_damage: number_table(&misc, "data.monsterAllyDamageTable = {"),
            life: ["", "2", "3"].map(|table| number_table(&misc, &format!("data.monsterLifeTable{table} = {{"))),
            ally_life: number_table(&misc, "data.monsterAllyLifeTable = {"),
            armour: number_table(&misc, "data.monsterArmourTable = {"),
            evasion: number_table(&misc, "data.monsterEvasionTable = {"),
        };
        let skills_dir = data_dir.join("Skills");
        if skills_dir.is_dir() {
            let mut files: Vec<_> = std::fs::read_dir(&skills_dir)?.map(|entry| Ok(entry?.path())).collect::<Result<_>>()?;
            files.retain(|path| path.extension().is_some_and(|ext| ext == "lua"));
            files.sort();
            for path in files {
                parts.skills.extend(parse_skills_lua(&std::fs::read_to_string(&path)?));
            }
        }
        Ok(parts)
    }
}

fn closest_level(map: &FxHashMap<u32, SkillLevelDef>, level: u32) -> Option<&SkillLevelDef> {
    if let Some(exact) = map.get(&level) {
        return Some(exact);
    }
    let mut best_below: Option<(u32, &SkillLevelDef)> = None;
    let mut smallest: Option<(u32, &SkillLevelDef)> = None;
    for (&k, v) in map {
        if k <= level && best_below.is_none_or(|(bk, _)| k > bk) {
            best_below = Some((k, v));
        }
        if smallest.is_none_or(|(sk, _)| k < sk) {
            smallest = Some((k, v));
        }
    }
    best_below.or(smallest).map(|(_, v)| v)
}

fn parse_gems_lua(src: &str) -> Vec<GemInfo> {
    let mut out = Vec::new();
    let mut cur: Option<GemInfo> = None;
    let mut in_tags = false;

    for raw in src.lines() {
        let line = raw.trim();
        if line.starts_with("[\"") && line.ends_with("] = {") {
            if let Some(prev) = cur.take() {
                if !prev.granted_effect_id.is_empty() {
                    out.push(prev);
                }
            }
            if let Some(id) = extract_between(line, "[\"", "\"]") {
                cur = Some(GemInfo {
                    id: id.to_string(),
                    ..Default::default()
                });
            }
            continue;
        }
        let Some(g) = cur.as_mut() else {
            continue;
        };
        if let Some(v) = extract_str_field(line, "name = \"") {
            g.name = plain_letters(&v);
        } else if let Some(v) = extract_str_field(line, "gameId = \"") {
            g.game_id = v;
        } else if let Some(v) = extract_str_field(line, "variantId = \"") {
            g.variant_id = Some(v);
        } else if let Some(v) = extract_str_field(line, "grantedEffectId = \"") {
            g.granted_effect_id = v;
        } else if let Some(v) = extract_str_field(line, "secondaryGrantedEffectId = \"") {
            g.secondary_granted_effect_id = Some(v);
        } else if let Some(v) = extract_str_field(line, "additionalGrantedEffectId1 = \"") {
            g.additional_granted_effect_id = Some(v);
        } else if let Some(v) = ["2", "3", "4"]
            .iter()
            .find_map(|n| extract_str_field(line, &format!("additionalGrantedEffectId{n} = \"")))
        {
            g.further_granted_effect_ids.push(v);
        } else if let Some(order) = line.strip_prefix("grantedEffectDisplayOrder = {") {
            g.granted_effect_display_order =
                order.split(['}', ',']).filter_map(|index| index.trim().parse().ok()).collect();
        } else if let Some(v) = extract_num_field(line, "naturalMaxLevel = ") {
            g.natural_max_level = Some(v as u32);
        } else if let Some(v) = extract_num_field(line, "reqStr = ") {
            g.attributes[0] = v > 0.0;
            g.attribute_shares[0] = v;
        } else if let Some(v) = extract_num_field(line, "reqDex = ") {
            g.attributes[1] = v > 0.0;
            g.attribute_shares[1] = v;
        } else if let Some(v) = extract_num_field(line, "reqInt = ") {
            g.attributes[2] = v > 0.0;
            g.attribute_shares[2] = v;
        } else if line.starts_with("tags = {") {
            in_tags = true;
        } else if in_tags {
            if line.starts_with('}') {
                in_tags = false;
            } else if let Some(tag) = line.strip_suffix(" = true,") {
                g.tags.insert(tag.trim_matches(['[', ']', '"']).to_string());
            }
        } else if line.starts_with("vaalGem = true") {
            g.is_vaal = true;
        } else if line.starts_with("support = true") {
            g.is_support = true;
        }
    }
    if let Some(prev) = cur {
        if !prev.granted_effect_id.is_empty() {
            out.push(prev);
        }
    }
    out
}

fn follow_table_references(src: &str) -> String {
    let lines = src.split_inclusive('\n').map(|line| {
        let table = line.trim().strip_suffix(',').and_then(|assignment| {
            let (field, target) = assignment.split_once(" = skills.")?;
            let (skill, same_field) = target.split_once('.')?;
            let owner = &src[src.find(&format!("skills[\"{skill}\"] = {{"))?..];
            let table = &owner[owner.find(&format!("\n\t{field} = {{"))? + 1..];
            (field == same_field).then_some(&table[..table.find("\n\t},")? + 5])
        });
        table.unwrap_or(line)
    });
    lines.collect()
}

fn parse_skills_lua(src: &str) -> Vec<GrantedEffectDef> {
    let src = src.replace("type= \"", "type = \"").replace("type=\"", "type = \"").replace("var=\"", "var = \"");
    let src = &follow_table_references(&src);
    let mut out = Vec::new();
    let bytes = src.as_bytes();
    let mut starts: Vec<(usize, String)> = Vec::new();
    let mut pos = 0usize;
    while let Some(rel) = src[pos..].find("skills[\"") {
        let abs = pos + rel;
        let after = &src[abs + 8..];
        if let Some(end_q) = after.find("\"] = {") {
            let id = after[..end_q].to_string();
            starts.push((abs, id));
            pos = abs + 8 + end_q + 6;
        } else {
            pos = abs + 8;
        }
    }

    for i in 0..starts.len() {
        let (start, ref id) = starts[i];
        let end = if i + 1 < starts.len() {
            starts[i + 1].0
        } else {
            bytes.len()
        };
        let chunk = &src[start..end];
        out.push(parse_single_skill(id, chunk));
    }
    out
}

pub(crate) fn plain_letters(name: &str) -> String {
    name.replace('ä', "a").replace('ö', "o")
}

fn parse_single_skill(id: &str, chunk: &str) -> GrantedEffectDef {
    let mut eff = GrantedEffectDef {
        id: id.to_string(),
        cast_time: 1.0,
        totem_id: 0,
        base_effectiveness: 1.0,
        first_part_dps_mult: 1.0,
        ..Default::default()
    };

    let mut in_stat_sets = false;
    let mut stat_sets_depth = 0i32;
    let mut cur_stat_set_idx: u32 = 0;
    let mut cur_stat_set_depth = 0i32;
    let mut cur_extra_ss: Option<StatSetDef> = None;
    let mut in_stats = false;
    let mut in_const_stats = false;
    let mut in_qual_stats = false;
    let mut in_extra_qual_stats = false;
    let mut in_base_flags = false;
    let mut in_add_flags = false;
    let mut in_weapon_types = false;
    let mut in_minion_list = false;
    let mut in_added_minions = false;
    let mut in_minion_uses = false;
    let mut in_levels = false;
    let mut in_parts = false;
    let mut parts_seen = 0u32;
    let mut in_base_mods = false;
    let mut base_mods_depth = 0i32;
    let mut in_stat_map = false;
    let mut stat_map_buf = String::new();
    let mut brace_depth = 0i32;
    let mut stat_map_depth = 0i32;

    for raw in chunk.lines() {
        let line = raw.trim();
        let opens = line.bytes().filter(|&b| b == b'{').count() as i32;
        let closes = line.bytes().filter(|&b| b == b'}').count() as i32;
        let prev_depth = brace_depth;
        brace_depth += opens - closes;

        if in_stat_map {
            stat_map_buf.push_str(line);
            stat_map_buf.push('\n');
            if brace_depth <= stat_map_depth {
                in_stat_map = false;
                let parsed = parse_stat_map_block(&stat_map_buf, true);
                if let Some(ss) = cur_extra_ss.as_mut() {
                    for (k, v) in parsed {
                        ss.local_stat_map.entry(k).or_insert(v);
                    }
                } else {
                    for (k, v) in parsed {
                        eff.local_stat_map.entry(k).or_insert(v);
                    }
                }
                stat_map_buf.clear();
            }
            continue;
        }

        if in_stat_sets && cur_stat_set_idx > 0 && brace_depth <= cur_stat_set_depth {
            if let Some(ss) = cur_extra_ss.take() {
                eff.extra_stat_sets.push(ss);
            }
            cur_stat_set_idx = 0;
            in_stats = false;
            in_const_stats = false;
            in_base_flags = false;
            in_levels = false;
        }
        if in_stat_sets && brace_depth <= stat_sets_depth {
            in_stat_sets = false;
            continue;
        }

        if line == "statSets = {" {
            in_stat_sets = true;
            stat_sets_depth = prev_depth;
            continue;
        }
        if in_stat_sets && cur_stat_set_idx == 0 && line.starts_with('[') && line.ends_with("] = {") {
            if let Ok(idx) = line[1..line.len() - 5].trim().parse::<u32>() {
                cur_stat_set_idx = idx;
                cur_stat_set_depth = prev_depth;
                if idx >= 2 {
                    cur_extra_ss = Some(StatSetDef {
                        base_effectiveness: 1.0,
                        ..Default::default()
                    });
                }
                continue;
            }
        }

        if line.strip_prefix("statMap =").is_some_and(|rest| rest.trim() == "{") {
            in_stat_map = true;
            stat_map_depth = prev_depth;
            stat_map_buf.clear();
            continue;
        }
        if line == "stats = {" {
            in_stats = true;
            continue;
        }
        if line == "constantStats = {" {
            in_const_stats = true;
            continue;
        }
        if line == "qualityStats = {" || line == "altQualityStats = {" {
            in_qual_stats = true;
            in_extra_qual_stats = line.starts_with("alt");
            continue;
        }
        if line == "baseFlags = {" {
            in_base_flags = true;
            continue;
        }
        if line == "weaponTypes = {" {
            in_weapon_types = true;
            continue;
        }
        if in_weapon_types {
            if line.starts_with('}') {
                in_weapon_types = false;
            } else if let Some(ty) = extract_between(line, "[\"", "\"]") {
                eff.weapon_types.push(ty.to_string());
            }
            continue;
        }
        if line == "addFlags = {" {
            in_add_flags = true;
            continue;
        }
        if line == "minionList = {" {
            in_minion_list = true;
            continue;
        }
        if line == "minionUses = {" {
            in_minion_uses = true;
            continue;
        }
        if line.starts_with("minionSkillSupport = ") {
            eff.minion_skill_support = extract_between(line, "\"", "\"").map(str::to_string);
            continue;
        }
        if line.starts_with("minionUnarmedClass = ") {
            eff.minion_unarmed_class = extract_between(line, "\"", "\"").map(str::to_string);
            continue;
        }
        if line == "minionChecksWeapons = true," {
            eff.minion_checks_weapons = true;
            continue;
        }
        if line == "minionHollowPalm = true," {
            eff.minion_hollow_palm = true;
            continue;
        }
        if line == "minionHasItemSet = true," {
            eff.minion_has_item_set = true;
            continue;
        }
        if line == "addMinionList = {" {
            in_added_minions = true;
            continue;
        }
        if line == "levels = {" {
            in_levels = true;
            continue;
        }
        if in_base_mods {
            if let Some(ss) = cur_extra_ss.as_mut() {
                if let Some(rest) = line.strip_prefix("skill(\"dpsMultiplier\",") {
                    ss.dps_mult = rest.trim().trim_end_matches([')', ',']).parse().ok();
                } else if let Some(inner) = line.strip_prefix("mod(") {
                    ss.base_mods.extend(parse_mod_call(inner));
                } else if let Some(inner) = line.strip_prefix("skill(") {
                    ss.base_mods.extend(parse_skill_data_call(inner));
                }
            } else if let Some(rest) = line.strip_prefix("skill(\"dpsMultiplier\",") {
                let tok = rest.trim().split(',').next().unwrap_or("").trim().trim_end_matches(')');
                if let Ok(v) = tok.parse::<f64>() {
                    if v > 0.0 {
                        if let Some(sp_idx) = rest.find("skillPart = ") {
                            let num_s: String = rest[sp_idx + 12..]
                                .chars()
                                .take_while(|c| c.is_ascii_digit())
                                .collect();
                            if let Ok(part_no) = num_s.parse::<usize>() {
                                if part_no >= 1 {
                                    if eff.parts_dps_mult.len() < part_no {
                                        eff.parts_dps_mult.resize(part_no, 1.0);
                                    }
                                    eff.parts_dps_mult[part_no - 1] = v;
                                    if part_no == 1 {
                                        eff.first_part_dps_mult = v;
                                    }
                                }
                            }
                        } else {
                            eff.first_part_dps_mult = v;
                        }
                    }
                }
            } else if let Some(inner) = line.strip_prefix("flag(") {
                if extract_global_effect(inner).as_deref() == Some("Buff") {
                    eff.base_mods.extend(extract_between(inner, "\"", "\"").map(|name| SkillModMapping::Flag {
                        name: name.to_string(),
                        global_effect: Some("Buff".to_string()),
                        tags: part_and_condition_tags(inner),
                    }));
                } else if !inner.contains("GlobalEffect") && !has_unhandled_skill_tag(inner) {
                    if let Some(fname) = extract_between(inner, "\"", "\"") {
                        eff.base_mod_flags.push(fname.to_string());
                    }
                }
            } else if let Some(inner) = line.strip_prefix("mod(") {
                eff.base_mods.extend(parse_mod_call(inner));
            } else if let Some(inner) = line.strip_prefix("skill(") {
                eff.base_mods.extend(parse_skill_data_call(inner));
            }
            if brace_depth <= base_mods_depth {
                in_base_mods = false;
            }
            continue;
        }
        if line == "baseMods = {" {
            in_base_mods = true;
            base_mods_depth = prev_depth;
            continue;
        }
        if line == "parts = {" && !in_stat_sets {
            in_parts = true;
            parts_seen = 0;
            continue;
        }
        if in_parts {
            if line == "{" {
                parts_seen += 1;
                eff.parts_area.push(None);
                eff.parts_melee.push(None);
                eff.parts_projectile.push(None);
                eff.parts_spell.push(None);
            } else if parts_seen >= 1 {
                for (key, parts) in [
                    ("melee = ", &mut eff.parts_melee),
                    ("projectile = ", &mut eff.parts_projectile),
                    ("spell = ", &mut eff.parts_spell),
                ] {
                    if let (Some(value), Some(part)) = (line.strip_prefix(key), parts.last_mut()) {
                        *part = Some(value.starts_with("true"));
                    }
                }
                if line.starts_with("area = false") {
                    if let Some(slot) = eff.parts_area.last_mut() {
                        *slot = Some(false);
                    }
                    if parts_seen == 1 {
                        eff.first_part_area = Some(false);
                    }
                } else if line.starts_with("area = true") {
                    if let Some(slot) = eff.parts_area.last_mut() {
                        *slot = Some(true);
                    }
                    if parts_seen == 1 {
                        eff.first_part_area = Some(true);
                    }
                }
            }
            if brace_depth <= 1 {
                in_parts = false;
            }
            continue;
        }
        if line == "}," || line == "}" {
            in_stats = false;
            in_const_stats = false;
            in_qual_stats = false;
            in_base_flags = false;
            in_add_flags = false;
            in_minion_list = false;
            in_added_minions = false;
            in_minion_uses = false;
            in_levels = false;
            continue;
        }

        if in_stats {
            if let Some(s) = extract_between(line, "\"", "\"") {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.stats.push(s.to_string());
                } else {
                    eff.stats.push(s.to_string());
                }
            }
            continue;
        }
        if in_const_stats {
            if let Some((k, v)) = parse_stat_pair_line(line) {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.constant_stats.push((k, v));
                } else {
                    eff.constant_stats.push((k, v));
                }
            }
            continue;
        }
        if in_qual_stats {
            if let Some((k, v)) = parse_stat_pair_line(line) {
                if in_extra_qual_stats {
                    eff.extra_quality_stats.push((k, v));
                } else {
                    eff.quality_stats.push((k, v));
                }
            }
            continue;
        }
        if in_base_flags {
            if line.starts_with("hit = false") {
                cur_extra_ss.as_mut().map_or(&mut eff.base_flags, |ss| &mut ss.base_flags).push("noHit".to_string());
            } else if let Some((k, _)) = line.split_once(" = true") {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.base_flags.push(k.trim().to_string());
                } else {
                    eff.base_flags.push(k.trim().to_string());
                }
            }
            continue;
        }
        if in_add_flags {
            if let Some((k, _)) = line.split_once(" = true") {
                eff.add_flags.push(k.trim().to_string());
            }
            continue;
        }
        if in_minion_list || in_added_minions || in_minion_uses {
            if let Some(m) = extract_between(line, "\"", "\"") {
                let list = if in_minion_list {
                    &mut eff.minion_list
                } else if in_added_minions {
                    &mut eff.added_minions
                } else {
                    &mut eff.minion_uses
                };
                list.push(m.to_string());
            }
            continue;
        }
        if in_levels {
            if let Some((lvl, row)) = parse_level_line(line) {
                if let Some(ss) = cur_extra_ss.as_mut() {
                    ss.levels.insert(lvl, row);
                } else if cur_stat_set_idx == 1 {
                    eff.stat_set_levels.insert(lvl, row);
                } else {
                    eff.levels.insert(lvl, row);
                }
            }
            continue;
        }

        if let Some(ss) = cur_extra_ss.as_mut() {
            if let Some(v) = extract_str_field(line, "label = \"") {
                ss.label = v;
            } else if let Some(v) = extract_num_field(line, "baseEffectiveness = ") {
                ss.base_effectiveness = v;
            } else if let Some(v) = extract_num_field(line, "incrementalEffectiveness = ") {
                ss.incremental_effectiveness = v;
            } else if let Some(v) = extract_num_field(line, "damageIncrementalEffectiveness = ") {
                ss.damage_incremental_effectiveness = v;
            }
            continue;
        }

        if !in_stat_sets {
            if let Some(v) = extract_str_field(line, "name = \"") {
                eff.name = plain_letters(&v);
            } else if line == "support = true," {
                eff.support = true;
            } else if line.starts_with("fromItem = true,") {
                eff.from_item = true;
            } else if line.starts_with("fromTree = true,") {
                eff.from_tree = true;
            } else if line == "hidden = true," {
                eff.hidden = true;
            } else if let Some(v) = extract_num_field(line, "color = ") {
                eff.color = v as u8;
            } else if let Some(v) = extract_num_field(line, "castTime = ") {
                eff.cast_time = v;
            } else if line == "cannotBeSupported = true," {
                eff.cannot_be_supported = true;
            } else if line.starts_with("skillTypes = {") {
                eff.skill_types = skill_type_names(line);
            } else if line.starts_with("minionSkillTypes = {") {
                eff.minion_skill_types = skill_type_names(line);
            } else if line == "isTrigger = true," {
                eff.is_trigger = true;
            } else if line == "ignoreMinionTypes = true," {
                eff.ignore_minion_types = true;
            } else if line == "supportGemsOnly = true," {
                eff.support_gems_only = true;
            } else if line.starts_with("addSkillTypes = {") {
                eff.add_skill_types = skill_type_names(line);
            } else if line.starts_with("requireSkillTypes = {") {
                eff.require_skill_types = skill_type_names(line);
            } else if let Some(v) = extract_num_field(line, "skillTotemId = ") {
                eff.totem_id = v as u32;
            } else if line.starts_with("excludeSkillTypes = {") {
                eff.exclude_skill_types = skill_type_names(line);
            } else if line.starts_with("gemFamily = {") {
                eff.gem_families = line.split('"').skip(1).step_by(2).map(str::to_string).collect();
            }
        }
        if let Some(v) = extract_num_field(line, "baseEffectiveness = ") {
            eff.base_effectiveness = v;
        } else if let Some(v) = extract_num_field(line, "incrementalEffectiveness = ") {
            eff.incremental_effectiveness = v;
        } else if let Some(v) = extract_num_field(line, "damageIncrementalEffectiveness = ") {
            eff.damage_incremental_effectiveness = v;
        }
    }

    eff
}

fn parse_stat_pair_line(line: &str) -> Option<(String, f64)> {
    let key = extract_between(line, "\"", "\"")?.to_string();
    let after_key = line.split_once(&format!("\"{key}\""))?.1;
    let after_comma = after_key.split_once(',')?.1.trim();
    let num_tok: String = after_comma
        .chars()
        .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-' || *c == 'e' || *c == 'E')
        .collect();
    let val = num_tok.parse::<f64>().ok()?;
    Some((key, val))
}

fn skill_type_names(line: &str) -> Vec<String> {
    line.split("SkillType.")
        .skip(1)
        .map(|s| {
            s.chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect::<String>()
        })
        .filter(|s| !s.is_empty())
        .collect()
}

fn parse_level_line(line: &str) -> Option<(u32, SkillLevelDef)> {
    if !line.starts_with('[') {
        return None;
    }
    let close_br = line.find("] = {")?;
    let lvl: u32 = line[1..close_br].trim().parse().ok()?;
    let body = line[close_br + 5..].trim_end_matches("},").trim_end_matches('}');
    let mut row = SkillLevelDef::default();

    let mut pos = 0usize;
    while pos < body.len() {
        let rest = body[pos..].trim_start();
        if rest.is_empty() {
            break;
        }
        let first = rest.as_bytes()[0];
        if first.is_ascii_digit() || first == b'-' {
            let end = rest.find(',').unwrap_or(rest.len());
            if let Ok(n) = rest[..end].trim().parse::<f64>() {
                row.values.push(n);
            }
            pos = body.len() - rest.len() + end + if end < rest.len() { 1 } else { 0 };
        } else {
            break;
        }
    }

    row.level_requirement = extract_num_field(body, "levelRequirement = ")
        .map(|v| v.max(0.0) as u32)
        .unwrap_or(0);
    row.actor_level = extract_num_field(body, "actorLevel = ").filter(|&v| v > 0.0);
    row.crit_chance = extract_num_field(body, "critChance = ");
    row.damage_effectiveness = extract_num_field(body, "damageEffectiveness = ");
    row.base_multiplier = extract_num_field(body, "baseMultiplier = ");
    row.attack_speed_multiplier = extract_num_field(body, "attackSpeedMultiplier = ");
    row.attack_time = extract_num_field(body, "attackTime = ");
    row.additional_attack_time = extract_num_field(body, "additionalAttackTime = ");
    row.cooldown = extract_num_field(body, "cooldown = ");
    row.stored_uses = extract_num_field(body, "storedUses = ");
    row.mana_reservation_percent = extract_num_field(body, "manaReservationPercent = ");
    row.mana_reservation_flat = extract_num_field(body, "manaReservationFlat = ");
    row.reservation_multiplier = extract_num_field(body, "reservationMultiplier = ");
    row.spirit_reservation_flat = extract_num_field(body, "spiritReservationFlat = ");
    row.life_reservation_percent = extract_num_field(body, "lifeReservationPercent = ");
    row.life_reservation_flat = extract_num_field(body, "lifeReservationFlat = ");
    row.mana_multiplier = extract_num_field(body, "manaMultiplier = ");
    let costs = extract_between(body, "cost = { ", "}").unwrap_or_default();
    row.mana_cost = extract_num_field(costs, "Mana = ");
    row.life_cost = extract_num_field(costs, "Life = ");
    row.mana_cost_per_minute = extract_num_field(body, "ManaPerMinute = ");
    row.costs = COSTS.map(|name| {
        let named = |cost: &&str| cost.trim().split_once(" = ").is_some_and(|(key, _)| key == name);
        costs.split(',').find(named).and_then(|cost| cost.split_once('=')?.1.trim().parse().ok()).unwrap_or(0.0)
    });
    row.has_cost = body.contains("cost = { ");

    if let Some(si_idx) = body.find("statInterpolation = {") {
        let after = &body[si_idx + 21..];
        if let Some(end) = after.find('}') {
            for tok in after[..end].split(',') {
                if let Ok(n) = tok.trim().parse::<u8>() {
                    row.stat_interpolation.push(n);
                }
            }
        }
    }
    Some((lvl, row))
}

pub(crate) fn read_stat_map(src: &str) -> FxHashMap<String, Vec<SkillModMapping>> {
    parse_stat_map_block(src, true)
}

fn parse_stat_map_block(src: &str, keep_empty: bool) -> FxHashMap<String, Vec<SkillModMapping>> {
    let mut map: FxHashMap<String, Vec<SkillModMapping>> = FxHashMap::default();
    let mut current_key: Option<String> = None;
    let mut current_items: Vec<SkillModMapping> = Vec::new();
    let mut cur_div = 1.0f64;
    let mut cur_mult = 1.0f64;
    let mut cur_added = 0.0f64;
    let mut cur_val: Option<f64> = None;
    let mut group_start = 0;
    let mut in_group = false;

    let mut lines = src.lines().flat_map(|line| {
        let text = line.trim();
        match text.strip_prefix("{ mod(").filter(|call| call.ends_with("),")) {
            Some(_) => vec!["{", &text[2..]],
            None => match text.strip_suffix(" },").filter(|scale| scale.starts_with("div = ")) {
                Some(scale) => vec![scale, "},"],
                None => vec![line],
            },
        }
    });
    while let Some(first) = lines.next() {
        let mut raw = first.to_string();
        while raw.trim_start().starts_with("mod(") && raw.matches('(').count() > raw.matches(')').count() {
            let Some(next) = lines.next() else { break };
            raw.push(' ');
            raw.push_str(next.trim());
        }
        let raw = raw
            .replace("] =  {", "] = {")
            .replace("limitVar = \"StoicismCap\"", "limit = 30")
            .replace("var = \"Intensity\", limitVar", "var = \"CappedIntensity\", limitVar")
            .replace("var = \"Intensity\" , limitVar", "var = \"CappedIntensity\", limitVar")
            .replace(", limitVar = \"InevitableCritCap\", limitTotal = true", "")
            .replace(", limitVar = \"InevitableCritMultCap\", limitNegTotal = true", "");
        let requoted;
        let line = match raw.trim().strip_prefix("['").and_then(|rest| rest.split_once("']")) {
            Some((key, rest)) => {
                requoted = format!("[\"{key}\"]{rest}");
                requoted.as_str()
            }
            None => raw.trim(),
        };
        if line.starts_with("[\"") && line.ends_with("\"] = hitTimeOverride,") {
            if let Some(key) = extract_between(line, "[\"", "\"]") {
                map.insert(
                    key.to_string(),
                    vec![SkillModMapping::SkillData {
                        key: "hitTimeOverride".to_string(),
                        value: None,
                        div: 1000.0,
                        tags: Vec::new(),
                    }],
                );
            }
            continue;
        }
        if line.starts_with("[\"") && line.contains("\"] = {") {
            if let Some(k) = current_key.take() {
                apply_stat_scale(&mut current_items[group_start..], [cur_div, cur_mult, cur_added], cur_val);
                finish_stat_map_entry(&mut map, k, &mut current_items, keep_empty);
            }
            group_start = 0;
            in_group = false;
            current_key = extract_between(line, "[\"", "\"]").map(str::to_string);
            current_items.clear();
            cur_div = 1.0;
            cur_mult = 1.0;
            cur_added = 0.0;
            cur_val = None;
            continue;
        }
        if current_key.is_none() {
            continue;
        }
        if line == "{" {
            apply_stat_scale(&mut current_items[group_start..], [cur_div, cur_mult, cur_added], cur_val);
            group_start = current_items.len();
            in_group = true;
            [cur_div, cur_mult, cur_added] = [1.0, 1.0, 0.0];
            cur_val = None;
            continue;
        }
        if in_group && (line == "}," || line == "}") {
            apply_stat_scale(&mut current_items[group_start..], [cur_div, cur_mult, cur_added], cur_val);
            group_start = current_items.len();
            in_group = false;
            [cur_div, cur_mult, cur_added] = [1.0, 1.0, 0.0];
            cur_val = None;
            continue;
        }
        if line == "}," || line == "}" {
            if let Some(k) = current_key.take() {
                apply_stat_scale(&mut current_items[group_start..], [cur_div, cur_mult, cur_added], cur_val);
                finish_stat_map_entry(&mut map, k, &mut current_items, keep_empty);
            }
            continue;
        }
        if let Some(inner) = line.strip_prefix("mod(") {
            if let Some(m) = parse_mod_call(inner) {
                current_items.push(m);
            }
        } else if line.starts_with("flag(") {
            for inner in line.split("flag(").skip(1) {
                let name = extract_between(inner, "\"", "\"")
                    .filter(|&name| matches!(name, "InflictExposure" | "LuckyHits" | "MaxBoostedUptimeRatio") || name.starts_with("DealNo") || is_conditional_buff(inner) || !has_unhandled_skill_tag(inner));
                current_items.extend(name.map(|name| SkillModMapping::Flag {
                    name: name.to_string(),
                    global_effect: extract_global_effect(inner),
                    tags: part_and_condition_tags(inner),
                }));
            }
        } else if let Some(inner) = line.strip_prefix("skill(") {
            current_items.extend(parse_skill_data_call(inner));
        } else if let Some(d) = extract_num_field(line, "div = ") {
            cur_div = d;
        } else if let Some(m) = extract_num_field(line, "mult = ") {
            cur_mult = m;
        } else if let Some(added) = extract_num_field(line, "base = ") {
            cur_added = added;
        } else if let Some(v) = extract_num_field(line, "value = ") {
            cur_val = Some(v);
        }
    }
    if let Some(k) = current_key.take() {
        apply_stat_scale(&mut current_items[group_start..], [cur_div, cur_mult, cur_added], cur_val);
        finish_stat_map_entry(&mut map, k, &mut current_items, keep_empty);
    }
    map
}

fn finish_stat_map_entry(
    map: &mut FxHashMap<String, Vec<SkillModMapping>>,
    key: String,
    items: &mut Vec<SkillModMapping>,
    keep_empty: bool,
) {
    if keep_empty || !items.is_empty() {
        map.insert(key, std::mem::take(items));
    }
}

fn apply_stat_scale(items: &mut [SkillModMapping], [div, mult, added]: [f64; 3], override_val: Option<f64>) {
    // Readers divide by at least a tiny positive number, so the sign belongs to the multiplier.
    let (div, mult) = if div < 0.0 { (-div, -mult) } else { (div, mult) };
    for item in items.iter_mut() {
        match item {
            SkillModMapping::Mod {
                value,
                div: d,
                mult: m,
                added: a,
                ..
            } => {
                *d = div;
                *m = mult;
                *a = added;
                if value.is_none() && override_val.is_some() {
                    *value = override_val;
                }
            }
            SkillModMapping::SkillData { value, div: d, .. } => {
                *d = div;
                if value.is_none() && override_val.is_some() {
                    *value = override_val;
                }
            }
            SkillModMapping::Flag { .. } | SkillModMapping::GemProperty { .. } => {}
        }
    }
}

fn parse_gem_property(inner: &str) -> Option<SkillModMapping> {
    let words = |marker: &str| -> Vec<String> {
        inner
            .match_indices(marker)
            .map(|(at, _)| {
                inner[at + marker.len()..]
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric())
                    .collect()
            })
            .collect()
    };
    let gate = if let Some((_, list)) = inner.split_once("gemTagList = {") {
        let list = list.split('}').next().unwrap_or("");
        GemPropertyGate::AnyGemTag(
            list.split(',')
                .map(|t| t.trim().trim_matches('"').to_ascii_lowercase())
                .collect(),
        )
    } else if let Some(tag) = extract_str_field(inner, "gemTag = \"") {
        GemPropertyGate::AnyGemTag(vec![tag.to_ascii_lowercase()])
    } else if inner.contains("var = \"SupportCount\"") {
        GemPropertyGate::SupportCount {
            count: extract_num_field(inner, "threshold = ")? as usize,
            exact: inner.contains("equals = true"),
        }
    } else if inner.contains("SkillType.") {
        GemPropertyGate::AnySkillType(words("SkillType."))
    } else if inner.contains("KeywordFlag.Curse") {
        GemPropertyGate::AnySkillType(vec!["AppliesCurse".to_string()])
    } else if inner.contains("KeywordFlag.") {
        GemPropertyGate::AnySkillType(words("KeywordFlag."))
    } else {
        GemPropertyGate::Always
    };
    Some(SkillModMapping::GemProperty {
        quality: inner.contains("key = \"quality\""),
        gate,
    })
}

fn parse_skill_data_call(inner: &str) -> Option<SkillModMapping> {
    let args = split_top_level_args(inner);
    let key = extract_between(args.first()?, "\"", "\"")?.to_string();
    let token = args.get(1).map_or("nil", |arg| arg.trim().trim_end_matches([')', ',', ' ']));
    let value = match token {
        "nil" => None,
        "true" => Some(1.0),
        "false" => Some(0.0),
        number => parse_number(number),
    };
    Some(SkillModMapping::SkillData {
        key,
        value,
        div: 1.0,
        tags: part_and_condition_tags(inner),
    })
}

fn parse_number(token: &str) -> Option<f64> {
    token.parse().ok().or_else(|| {
        token.split('*').try_fold(1.0, |product, factor| {
            let mut parts = factor.split('/').map(|part| part.trim().parse::<f64>());
            let first = parts.next()?.ok()?;
            parts.try_fold(product * first, |value, divisor| Some(value / divisor.ok()?))
        })
    })
}

fn part_and_condition_tags(inner: &str) -> Vec<SkillModTag> {
    split_top_level_args(inner)
        .iter()
        .map(|arg| arg.trim())
        .filter(|arg| arg.starts_with('{'))
        .flat_map(|arg| {
            let limits = ["limitTotal = true", "limitVar = \""].iter().all(|field| arg.contains(field));
            let limit = extract_str_field(arg, "limitVar = \"").filter(|_| limits).map(|var| SkillModTag::LimitVar { var, total: true });
            [part_or_condition_tag(arg), limit].into_iter().flatten()
        })
        .collect()
}

fn part_or_condition_tag(arg: &str) -> Option<SkillModTag> {
    match extract_str_field(arg, "type = \"")?.as_str() {
            "SkillPart" => parse_skill_part(arg),
            "Condition" if !arg.contains("AffectedByVaal") => Some(SkillModTag::Condition {
                var: extract_str_field(arg, "var = \"")?,
                neg: arg.contains("neg = true"),
            }),
            "SkillType" if arg.contains("skillTypeList") && !arg.contains("neg = true") => {
                let names = arg.split("SkillType.").skip(1);
                let ident = |name: &str| name.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                Some(SkillModTag::AnySkillType(names.map(ident).collect()))
            }
            "SkillType" => {
                let name = arg.split_once("SkillType.")?.1;
                Some(SkillModTag::SkillType {
                    name: name
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect(),
                    neg: arg.contains("neg = true"),
                })
            }
            "Multiplier" => Some(SkillModTag::Multiplier {
                var: extract_str_field(arg, "var = \"")?,
                div: extract_num_field(arg, "div = ").unwrap_or(1.0),
                limit: extract_num_field(arg, "limit = "),
            }),
            "PerStat" => Some(SkillModTag::PerStat {
                stat: extract_str_field(arg, "stat = \"")?,
                div: extract_num_field(arg, "div = ").unwrap_or(1.0),
                div_var: None,
            }),
            "PercentStat" => Some(SkillModTag::PercentStat {
                stat: extract_str_field(arg, "stat = \"")?,
                percent: extract_num_field(arg, "percent = ")?,
            }),
            "Skill" => parse_skill_part(arg),
            _ => None,
    }
}

fn parse_skill_part(arg: &str) -> Option<SkillModTag> {
    let list = match arg.split_once("skillPartList =") {
        Some((_, rest)) => rest.trim_start().strip_prefix('{')?.split('}').next()?,
        None => arg.split_once("skillPart = ")?.1,
    };
    let parts: Vec<u32> = list
        .split(|c: char| !c.is_ascii_digit())
        .filter_map(|n| n.parse().ok())
        .collect();
    (!parts.is_empty()).then(|| SkillModTag::SkillPart {
        parts,
        neg: arg.contains("neg = true"),
    })
}

fn number_table(src: &str, start: &str) -> Vec<f64> {
    extract_between(src, start, "}")
        .map(|list| list.split(',').filter_map(|n| n.trim().parse().ok()).collect())
        .unwrap_or_default()
}

fn call_arguments(text: &str) -> Option<&str> {
    let mut depth = 1;
    let end = text.find(|c| {
        depth += match c {
            '(' => 1,
            ')' => -1,
            _ => 0,
        };
        depth == 0
    })?;
    Some(&text[..end])
}

fn parse_minion_modifier(inner: &str) -> Option<SkillModMapping> {
    let args = split_top_level_args(inner);
    let table = args.get(2)?.trim();
    let (head, call, is_flag) = match table.split_once("mod = mod(") {
        Some((head, call)) => (head, call, false),
        None => table.split_once("mod = flag(").map(|(head, call)| (head, call, true))?,
    };
    let own = split_top_level_args(call_arguments(call)?);
    let (summoner, own): (Vec<&str>, Vec<&str>) =
        own.iter().map(|arg| arg.trim()).partition(|arg| arg.starts_with('{') && arg.contains("actor = \"parent\""));
    let own = match (is_flag, own.as_slice()) {
        (true, [name, tags @ ..]) => [&[*name, "\"FLAG\"", "true", "0", "0"], tags].concat(),
        _ => own,
    };
    let SkillModMapping::Mod { name, ty, value, flags, keyword_flags, tags: own_tags, .. } =
        parse_mod_call(&format!("{})", own.join(", ")))?
    else {
        return None;
    };
    let outer: Vec<String> = ["\"MinionModifier\"", "\"FLAG\"", "true", "0", "0"]
        .into_iter()
        .map(str::to_string)
        .chain(args.iter().skip(3).map(|arg| arg.trim()).filter(|arg| arg.starts_with('{')).map(str::to_string))
        .chain(summoner.iter().map(|tag| tag.replace("actor = \"parent\", ", "").replace("ActorCondition", "Condition")))
        .collect();
    let SkillModMapping::Mod { mut tags, global_effect, buff_name, unscalable, .. } = parse_mod_call(&format!("{})", outer.join(", ")))? else {
        return None;
    };
    tags.push(SkillModTag::MinionSide);
    if let Some(kind) = extract_str_field(head, "type = \"") {
        tags.push(SkillModTag::Condition { var: format!("MinionType:{kind}"), neg: false });
    }
    tags.extend(own_tags);
    Some(SkillModMapping::Mod {
        name: format!("Minion:{name}"),
        ty,
        value,
        flags,
        keyword_flags,
        global_effect,
        buff_name,
        unscalable,
        div: 1.0,
        mult: 1.0,
        added: 0.0,
        tags,
    })
}

fn own_side(shared: &SkillModMapping) -> Option<SkillModMapping> {
    let mut own = shared.clone();
    let SkillModMapping::Mod { name, tags, .. } = &mut own else {
        return None;
    };
    *name = name.strip_prefix("Minion:")?.to_string();
    let side = tags.iter().position(|tag| matches!(tag, SkillModTag::MinionSide))?;
    tags.drain(..=side);
    Some(own)
}

fn parse_mod_call(inner: &str) -> Option<SkillModMapping> {
    if inner.starts_with("\"MinionModifier\", \"LIST\"") {
        return parse_minion_modifier(inner);
    }
    if inner.starts_with("\"SupportedGemProperty\"") {
        return parse_gem_property(inner);
    }
    let decay = inner.starts_with("\"SkillData\", \"LIST\", { key = \"decay\"").then_some("\"SkillDecay\", \"BASE\", nil)");
    let inner = decay.unwrap_or(inner);
    if (inner.contains("effectType = \"Guard\"") && !inner.contains("DamageTaken\""))
        || inner.contains("type = \"SkillName\"")
        || inner.contains("type = \"SkillId\"")
        || inner.contains("SkillType.RequiresShield")
    {
        return None;
    }
    let args = split_top_level_args(inner.trim_end_matches("),").trim_end_matches(')'));
    let name = args.first()?.trim().trim_matches('"').to_string();
    let ty = args.get(1)?.trim().trim_matches('"').to_string();
    if !matches!(ty.as_str(), "BASE" | "INC" | "MORE" | "FLAG" | "OVERRIDE" | "MAX" | "MIN" | "CHANCE") {
        return None;
    }
    let val_tok = args.get(2).map(|s| s.trim()).unwrap_or("nil");
    let value = if val_tok == "nil" {
        None
    } else if val_tok == "true" {
        Some(1.0)
    } else {
        parse_number(val_tok)
    };
    let flags = args.get(3).map(|s| eval_flag_expr(s, false)).unwrap_or(0);
    let keyword_flags = args.get(4).map(|s| eval_flag_expr(s, true)).unwrap_or(0);
    let global_effect = extract_global_effect(inner);
    if global_effect.as_deref() == Some("Buff") && inner.contains("actor = \"parent\"") {
        return None;
    }

    let mut tags = Vec::new();
    for raw_arg in args.iter().skip(5) {
        let arg = raw_arg.trim();
        if !arg.starts_with('{') {
            continue;
        }
        let Some(tag_ty) = extract_str_field(arg, "type = \"") else {
            continue;
        };
        match tag_ty.as_str() {
            "GlobalEffect" => {
                if let Some(var) = extract_str_field(arg, "effectCond = \"") {
                    tags.push(SkillModTag::Condition { var, neg: false });
                }
                let applied_elsewhere = |var: &String| var.starts_with("Pride") || var.starts_with("PlagueBearer");
                if let Some(var) = extract_str_field(arg, "modCond = \"").filter(|var| !applied_elsewhere(var)) {
                    tags.push(SkillModTag::Condition { var, neg: false });
                }
                if let Some(var) = extract_str_field(arg, "effectStackVar = \"") {
                    let limit = extract_num_field(arg, "effectStackLimit = ");
                    tags.push(SkillModTag::Multiplier { var, div: 1.0, limit });
                }
                if global_effect.as_deref() == Some("Warcry") {
                    if let Some(div) = extract_num_field(arg, "div = ").filter(|d| *d > 0.0) {
                        let limit = extract_num_field(arg, "limit = ");
                        tags.push(SkillModTag::WarcryPower { div, limit });
                    }
                }
            }
            "ModFlagOr" if name == "RepeatCount" => {
                tags.push(SkillModTag::SkillType { name: "Attack".to_string(), neg: false });
            }
            "ModFlagOr" => {}
            "SkillType" if arg.contains("skillTypeList") && !arg.contains("neg = true") => {
                let names = arg.split("SkillType.").skip(1);
                let ident = |name: &str| name.chars().take_while(|c| c.is_ascii_alphanumeric() || *c == '_').collect();
                tags.push(SkillModTag::AnySkillType(names.map(ident).collect()));
            }
            "SkillType" => {
                let name = arg.split_once("SkillType.")?.1;
                tags.push(SkillModTag::SkillType {
                    name: name
                        .chars()
                        .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                        .collect(),
                    neg: arg.contains("neg = true"),
                });
            }
            "Condition" | "ActorCondition" => {
                if arg.contains("AffectedByVaal") {
                    continue;
                }
                if arg.contains("varList") {
                    if arg.contains("\"UsingBow\", \"UsingWand\"") {
                        continue;
                    }
                    if arg.contains("averageRepeat") {
                        tags.push(SkillModTag::Condition {
                            var: "averageRepeat".to_string(),
                            neg: false,
                        });
                        continue;
                    }
                    let prefix = match extract_str_field(arg, "actor = \"").as_deref() {
                        None | Some("player") => "",
                        Some("enemy") => "Enemy",
                        Some(_) => return None,
                    };
                    let list = extract_between(arg.split_once("varList")?.1, "{", "}")?;
                    let vars = list.split('"').skip(1).step_by(2).map(|v| format!("{prefix}{v}")).collect();
                    tags.push(SkillModTag::AnyCondition { vars, neg: arg.contains("neg = true") });
                    continue;
                }
                let var = extract_str_field(arg, "var = \"")?;
                let actor = extract_str_field(arg, "actor = \"");
                let is_enemy = actor.as_deref() == Some("enemy");
                if actor.is_some() && actor.as_deref() != Some("player") && !is_enemy {
                    return None;
                }
                let neg = arg.contains("neg = true");
                let norm_var = if is_enemy && !var.starts_with("Enemy") {
                    format!("Enemy{var}")
                } else {
                    var
                };
                tags.push(SkillModTag::Condition { var: norm_var, neg });
            }
            "Multiplier" if arg.contains("invert = true") => {
                let var = extract_str_field(arg, "var = \"")?;
                tags.push(SkillModTag::InverseMultiplier { var });
            }
            "Multiplier" => {
                let var = extract_str_field(arg, "var = \"")?;
                let default_div = if arg.contains("divVar = \"RagePerRadius\"") { 2.0 } else { 1.0 };
                let div = extract_num_field(arg, "div = ").unwrap_or(default_div).max(1e-9);
                let limit = extract_num_field(arg, "limit = ");
                let per_modifier = arg.contains("limitTotal = true");
                tags.push(SkillModTag::Multiplier { var, div, limit: limit.filter(|_| !per_modifier) });
                tags.extend(limit.filter(|_| per_modifier).map(SkillModTag::TotalLimit));
                let cap = extract_str_field(arg, "limitVar = \"").filter(|_| !arg.contains("CappedIntensity") && !arg.contains("limitNegTotal"));
                tags.extend(cap.map(|var| SkillModTag::LimitVar { var, total: per_modifier }));
                tags.extend(consumed_charge_scalar(arg));
            }
            "PerStat" => {
                let div = extract_num_field(arg, "div = ").unwrap_or(1.0).max(1e-9);
                if let Some(stat) = extract_str_field(arg, "stat = \"") {
                    let div_var = extract_str_field(arg, "divVar = \"");
                    tags.push(SkillModTag::PerStat { stat, div, div_var });
                    let limit = extract_num_field(arg, "limit = ").filter(|_| arg.contains("limitTotal = true"));
                    tags.extend(limit.map(SkillModTag::TotalLimit));
                } else if arg.contains("ArmourOnWeapon 2") && arg.contains("EvasionOnWeapon 2") {
                    tags.push(SkillModTag::PerStat {
                        stat: "ArmourPlusEvasionOnShield".to_string(),
                        div,
                        div_var: None,
                    });
                } else {
                    return None;
                }
            }
            "PercentStat" => {
                let stat = extract_str_field(arg, "stat = \"")?;
                let current = match extract_str_field(arg, "percentVar = \"").as_deref() {
                    Some("CurrentLifePercentage") => Some("CurrentLifeShare"),
                    Some("CurrentManaPercentage") => Some("CurrentManaShare"),
                    _ => None,
                };
                tags.extend(current.map(|var| SkillModTag::InverseMultiplier { var: var.to_string() }));
                let percent = extract_num_field(arg, "percent = ").or(current.map(|_| 100.0))?;
                tags.push(SkillModTag::PercentStat { stat, percent });
            }
            "MultiplierThreshold" => {
                let any_charge = arg.contains("varList = { \"FrenzyCharge\", \"PowerCharge\", \"EnduranceCharge\" }");
                let var = if any_charge { "TotalCharges".to_string() } else { extract_str_field(arg, "var = \"")? };
                if arg.contains("RefractionMinimumValour") {
                    continue;
                }
                if var == "SigilOfPowerStage" {
                    continue;
                }
                if var.ends_with("Stage") && arg.contains("MaxStages\"") {
                    tags.push(SkillModTag::Condition { var: "AtMaximumStages".to_string(), neg: false });
                    continue;
                }
                let threshold = extract_num_field(arg, "threshold = ")?;
                let upper = arg.contains("upper = true");
                tags.push(SkillModTag::MultiplierThreshold {
                    var,
                    threshold,
                    upper,
                });
                tags.extend(consumed_charge_scalar(arg));
            }
            "StatThreshold" => {
                let stat = extract_str_field(arg, "stat = \"")?;
                let threshold = extract_num_field(arg, "threshold = ")?;
                let upper = arg.contains("upper = true");
                tags.push(SkillModTag::StatThreshold {
                    stat,
                    threshold,
                    upper,
                });
            }
            "DistanceRamp" => {
                let points = parse_ramp(arg);
                tags.push(SkillModTag::DistanceRamp {
                    from: *points.first()?,
                    to: *points.last()?,
                });
            }
            "MeleeProximity" => {
                let closest = extract_num_field(arg, "ramp = {")? as f32;
                tags.push(SkillModTag::DistanceRamp { from: (15.0, closest), to: (40.0, 0.0) });
            }
            "Limit" => tags.push(SkillModTag::TotalLimit(extract_num_field(arg, "limit = ")?)),
            "SkillPart" => tags.push(parse_skill_part(arg)?),
            _ => return None,
        }
    }

    Some(SkillModMapping::Mod {
        name,
        ty,
        value,
        flags,
        keyword_flags,
        global_effect,
        buff_name: extract_str_field(inner, "effectName = \""),
        unscalable: inner.contains("unscalable = true"),
        div: 1.0,
        mult: 1.0,
        added: 0.0,
        tags,
    })
}

fn parse_ramp(arg: &str) -> Vec<(f32, f32)> {
    let Some((_, ramp)) = arg.split_once("ramp = {") else {
        return Vec::new();
    };
    ramp.split('{')
        .filter_map(|p| p.split('}').next()?.split_once(','))
        .filter_map(|(x, y)| Some((x.trim().parse().ok()?, y.trim().parse().ok()?)))
        .collect()
}

fn is_conditional_buff(s: &str) -> bool {
    let handled = ["Condition", "SkillType", "GlobalEffect"];
    extract_global_effect(s).as_deref() == Some("Buff")
        && s.split("type = \"").skip(1).all(|tag| handled.iter().any(|kind| tag.starts_with(&format!("{kind}\""))))
}

fn has_unhandled_skill_tag(s: &str) -> bool {
    let has_cond = s.contains("type = \"Condition\"") && !s.contains("AffectedByVaal");
    has_cond
        || s.contains("type = \"ActorCondition\"")
        || s.contains("type = \"PerStat\"")
        || s.contains("type = \"Multiplier\"")
        || s.contains("type = \"SkillName\"")
        || s.contains("type = \"SkillId\"")
        || s.contains("type = \"StatThreshold\"")
        || s.contains("effectType = \"Guard\"")
}

fn extract_global_effect(s: &str) -> Option<String> {
    if !s.contains("GlobalEffect") {
        return None;
    }
    if s.contains("applyMinions = true") && s.contains("applyNotPlayer = true") && s.contains("effectType = \"Buff\"") {
        return Some("MinionBuff".to_string());
    }
    if s.contains("applyNotPlayer = true") {
        return Some("NotPlayer".to_string());
    }
    extract_str_field(s, "effectType = \"")
}

fn eval_flag_expr(expr: &str, is_kw: bool) -> u64 {
    if let Ok(bits) = expr.trim().parse() {
        return bits;
    }
    let is_and = expr.contains("bit.band(") && !expr.contains("bit.bor(");
    let mut acc = if is_and { u64::MAX } else { 0u64 };
    let mut found = false;
    let prefix = if is_kw { "KeywordFlag." } else { "ModFlag." };
    let mut rest = expr;
    while let Some(idx) = rest.find(prefix) {
        let after = &rest[idx + prefix.len()..];
        let name: String = after
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric())
            .collect();
        let bit = if is_kw {
            kw_flag_bit(&name)
        } else {
            mod_flag_bit(&name)
        };
        if is_and {
            acc &= bit;
        } else {
            acc |= bit;
        }
        found = true;
        rest = after;
    }
    if found { acc } else { 0 }
}

fn mod_flag_bit(name: &str) -> u64 {
    match name {
        "Attack" => 0x0001,
        "Spell" => 0x0002,
        "Hit" => 0x0004,
        "Dot" => 0x0008,
        "Cast" => 0x0010,
        "Thorns" => 0x0020,
        "Melee" => 0x0100,
        "Area" => 0x0200,
        "Projectile" => 0x0400,
        "Ailment" => 0x0800,
        "MeleeHit" => 0x1000,
        "Weapon" => 0x2000,
        "Axe" => 0x1_0000,
        "Bow" => 0x2_0000,
        "Claw" => 0x4_0000,
        "Dagger" => 0x8_0000,
        "Mace" => 0x10_0000,
        "Staff" => 0x20_0000,
        "Sword" => 0x40_0000,
        "Wand" => 0x80_0000,
        "Unarmed" => 0x100_0000,
        "Crossbow" => 0x400_0000,
        "Flail" => 0x800_0000,
        "Spear" => 0x1000_0000,
        "Quarterstaff" => 0x2000_0000,
        "Talisman" => 0x4000_0000,
        "WeaponMelee" => 0x1_0000_0000,
        "WeaponRanged" => 0x2_0000_0000,
        "Weapon1H" => 0x4_0000_0000,
        "Weapon2H" => 0x8_0000_0000,
        _ => 0,
    }
}

fn kw_flag_bit(name: &str) -> u64 {
    match name {
        "Aura" => 0x0001,
        "Curse" => 0x0002,
        "Warcry" => 0x0004,
        "Movement" => 0x0008,
        "Physical" => 0x0010,
        "Fire" => 0x0020,
        "Cold" => 0x0040,
        "Lightning" => 0x0080,
        "Chaos" => 0x0100,
        "Vaal" => 0x0200,
        "Bow" => 0x0400,
        "Arrow" => 0x0800,
        "Trap" => 0x1000,
        "Mine" => 0x2000,
        "Totem" => 0x4000,
        "Minion" => 0x8000,
        "Attack" => 0x1_0000,
        "Spell" => 0x2_0000,
        "Hit" => 0x4_0000,
        "Ailment" => 0x8_0000,
        "Brand" => 0x10_0000,
        "Poison" => 0x20_0000,
        "Bleed" => 0x40_0000,
        "Ignite" => 0x80_0000,
        "PhysicalDot" => 0x0100_0000,
        "LightningDot" => 0x0200_0000,
        "ColdDot" => 0x0400_0000,
        "FireDot" => 0x0800_0000,
        "ChaosDot" => 0x1000_0000,
        "MatchAll" => 0x4000_0000,
        _ => 0,
    }
}

fn split_top_level_args(s: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut depth = 0i32;
    let mut in_str = false;
    let mut start = 0usize;
    let bytes = s.as_bytes();
    for i in 0..bytes.len() {
        let b = bytes[i];
        if b == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_str = !in_str;
        } else if !in_str {
            match b {
                b'(' | b'{' | b'[' => depth += 1,
                b')' | b'}' | b']' => depth -= 1,
                b',' if depth == 0 => {
                    out.push(&s[start..i]);
                    start = i + 1;
                }
                _ => {}
            }
        }
    }
    if start < s.len() {
        out.push(&s[start..]);
    }
    out
}

fn extract_between<'a>(s: &'a str, open: &str, close: &str) -> Option<&'a str> {
    let i = s.find(open)?;
    let rest = &s[i + open.len()..];
    let j = rest.find(close)?;
    Some(&rest[..j])
}

fn extract_str_field(line: &str, prefix: &str) -> Option<String> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

fn extract_num_field(line: &str, prefix: &str) -> Option<f64> {
    let idx = line.find(prefix)?;
    let rest = &line[idx + prefix.len()..];
    let number = |text: &str| -> Option<(f64, usize)> {
        let len = text
            .find(|c: char| !(c.is_ascii_digit() || matches!(c, '.' | '-' | 'e' | 'E')))
            .unwrap_or(text.len());
        text[..len].parse().ok().map(|n| (n, len))
    };
    let (first, len) = number(rest)?;
    let tail = rest[len..].trim_start();
    let second = |tail: &str| number(tail[1..].trim_start()).map(|(n, _)| n);
    Some(match tail.chars().next() {
        Some('/') => first / second(tail).filter(|&n| n != 0.0).unwrap_or(1.0),
        Some('*') => first * second(tail).unwrap_or(1.0),
        _ => first,
    })
}

fn parse_minions_lua(src: &str) -> Vec<MinionDef> {
    let mut out = Vec::new();
    let mut cur: Option<MinionDef> = None;
    let mut in_skills = false;
    for raw in src.lines() {
        let line = raw.trim();
        if let Some(after) = line.strip_prefix("minions[\"") {
            if let Some(prev) = cur.take() {
                if !prev.id.is_empty() {
                    out.push(prev);
                }
            }
            if let Some((id, _)) = after.split_once("\"]") {
                cur = Some(MinionDef {
                    id: id.to_string(),
                    armour: 1.0,
                    evasion: 1.0,
                    damage: 1.0,
                    damage_spread: 0.2,
                    attack_time: 1.0,
                    crit_chance: 5.0,
                    ..Default::default()
                });
            }
            continue;
        }
        let Some(m) = cur.as_mut().filter(|_| !line.starts_with("--")) else {
            continue;
        };
        if line.contains("\"HiddenMonster\"") {
            m.hidden = true;
        } else if line == "skillList = {" {
            in_skills = true;
        } else if line.starts_with('}') {
            in_skills = false;
        } else if in_skills {
            m.skills.extend(extract_between(line, "\"", "\"").map(str::to_string));
        } else if let Some(inner) = line.strip_prefix("mod(").filter(|call| call.contains("Modifier\", \"LIST\"")) {
            if inner.contains("MonsterTag") {
                continue;
            }
            let Some(shared) = parse_minion_modifier(inner) else {
                continue;
            };
            if !inner.starts_with("\"MinionModifier\"") {
                m.player_buffs.extend(own_side(&shared));
            }
            if !inner.starts_with("\"PlayerModifier\"") {
                m.minion_buffs.push(shared);
            }
        } else if let Some(inner) = line.strip_prefix("mod(") {
            m.mods.extend(call_arguments(inner).and_then(|args| parse_mod_call(&format!("{args})"))));
        } else if let Some(call) = line.strip_prefix("umbralWellBuff = mod(") {
            m.umbral_well_buff = parse_mod_call(call);
        } else if let Some(v) = extract_str_field(line, "weaponType1 = \"") {
            m.weapon_type = Some(v);
        } else if line == "baseDamageIgnoresAttackSpeed = true," {
            m.damage_ignores_attack_speed = true;
        } else if line == "hostile = true," {
            m.hostile = true;
        } else if line == "mercenary = true," {
            m.mercenary = true;
        } else if let Some(v) = extract_str_field(line, "name = \"") {
            m.name = v;
        } else if let Some(v) = extract_num_field(line, "life = ") {
            m.life = v;
        } else if let Some(v) = extract_num_field(line, "lifePerLevel = ") {
            m.life_per_level = Some(v);
        } else if let Some(v) = extract_num_field(line, "manaPerLevel = ") {
            m.mana_per_level = v;
        } else if let Some(v) = extract_num_field(line, "accuracyPerLevel = ") {
            m.accuracy_per_level = v;
        } else if let Some(v) = extract_num_field(line, "permanentDamagePenalty = ") {
            m.permanent_damage_penalty = v;
        } else if let Some(v) = extract_num_field(line, "companionReservation = ") {
            m.companion_reservation = Some(v);
        } else if let Some(v) = extract_num_field(line, "spectreReservation = ") {
            m.spectre_reservation = Some(v);
        } else if let Some(v) = extract_str_field(line, "lifeScaling = \"") {
            m.life_scaling = Some(v);
        } else if let Some(v) = extract_num_field(line, "energyShield = ") {
            m.energy_shield = v;
        } else if let Some(v) = extract_num_field(line, "armour = ") {
            m.armour = v;
        } else if let Some(v) = extract_num_field(line, "evasion = ") {
            m.evasion = v;
        } else if let Some((resists, field)) = line
            .strip_prefix("companion")
            .map(|rest| (&mut m.companion_resists, rest))
            .or(Some((&mut m.resists, line)))
            .filter(|(_, field)| field.contains("Resist = "))
        {
            for (i, element) in ["fire", "cold", "lightning", "chaos"].into_iter().enumerate() {
                if field.to_ascii_lowercase().starts_with(element) {
                    resists[i] = extract_num_field(field, "Resist = ").unwrap_or(0.0);
                }
            }
        } else if let Some(v) = extract_num_field(line, "damage = ") {
            m.damage = v;
        } else if let Some(v) = extract_num_field(line, "damageSpread = ") {
            m.damage_spread = v;
        } else if let Some(v) = extract_num_field(line, "attackTime = ") {
            m.attack_time = v;
        } else if let Some(v) = extract_num_field(line, "critChance = ") {
            m.crit_chance = v;
        } else if let Some(v) = extract_str_field(line, "limit = \"") {
            m.limit = Some(v);
        }
    }
    if let Some(prev) = cur {
        if !prev.id.is_empty() {
            out.push(prev);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_in_a_comment_does_not_change_a_monster() {
        let src = "minions[\"Elemental\"] = {\n\tname = \"Cinder Elemental\",\n\tdamage = 2.55,\n\tmodList = {\n\t\t-- MonsterImmuneToLava [immune_to_lava_damage = 1]\n\t},\n}\n";
        let minions = parse_minions_lua(src);
        assert_eq!(minions.iter().map(|minion| minion.damage).collect::<Vec<_>>(), [2.55]);
    }

    #[test]
    fn loads_real_poe1_and_poe2_skill_databases_without_lua() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let poe1_data = root.join("src-tauri/resources/pob1/Data");
        if poe1_data.is_dir() {
            let db = SkillDatabase::load_from_data_dir(&poe1_data).unwrap();
            assert!(db.gems_by_id.len() > 600);
            assert!(db.effects.len() > 600);
            assert!(db.global_stat_map.len() > 400);

            let det = db.effects.get("Determination").unwrap();
            assert!(det.is_aura());
            let (stats, _) = db.eval_skill_stats(Game::Poe1, det, 20, 0, 90);
            assert_eq!(stats.get("base_physical_damage_reduction_rating").copied(), Some(1026.0));

            let arc = db.effects.get("Arc").unwrap();
            assert!(arc.is_spell());
            let (arc_stats, lvl) = db.eval_skill_stats(Game::Poe1, arc, 20, 0, 90);
            let lo = arc_stats.get("spell_minimum_base_lightning_damage").copied().unwrap_or(0.0);
            let hi = arc_stats.get("spell_maximum_base_lightning_damage").copied().unwrap_or(0.0);
            assert!(lo > 100.0 && hi > 500.0, "Arc lv20 dmg {lo}-{hi}");
            assert_eq!(lvl.and_then(|l| l.crit_chance), Some(6.0));
        }

        let poe2_data = root.join("src-tauri/resources/pob/Data");
        if poe2_data.is_dir() {
            let db = SkillDatabase::load_from_data_dir(&poe2_data).unwrap();
            assert!(db.gems_by_id.len() > 500);
            assert!(db.effects.len() > 500);
            assert!(db.global_stat_map.len() > 400);

            let la = db.effects.get("LightningArrowPlayer").unwrap();
            assert!(la.is_attack());
            let (_, lvl) = db.eval_skill_stats(Game::Poe2, la, 20, 0, 90);
            assert!((lvl.and_then(|l| l.base_multiplier).unwrap_or(0.0) - 2.5).abs() < 1e-6);

            let shred = db.effects.get("WolfShredPlayer").unwrap();
            assert_eq!(shred.first_part_dps_mult, 1.0);
            assert!(shred.extra_stat_sets.iter().any(|set| set.dps_mult == Some(2.0)));
        }
    }
}
