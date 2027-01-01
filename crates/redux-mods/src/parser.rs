use rustc_hash::{FxHashMap, FxHashSet};
use smallvec::SmallVec;

use crate::{
    CondId, KeywordFlags, ModFlags, ModTag, ModType, Modifier, StatId, StatInterner, WellKnownConds,
    WellKnownStats,
};

#[derive(Clone, Copy, Debug)]
pub enum ValueRef {
    Arg(usize),
    NegArg(usize),
    PercentOf(usize, usize),
    Difference(usize, usize),
    Fraction(usize),
    PerSecondFromEach { amount: usize, each: usize, seconds: usize },
    Const(f64),
}

impl ValueRef {
    pub fn read(self, numbers: &[f64]) -> Option<f64> {
        match self {
            ValueRef::Arg(i) => numbers.get(i).copied(),
            ValueRef::NegArg(i) => numbers.get(i).map(|v| -v),
            ValueRef::PercentOf(i, j) => Some(numbers.get(i)? * numbers.get(j)? / 100.0),
            ValueRef::Difference(i, j) => Some(numbers.get(i)? - numbers.get(j)?),
            ValueRef::Fraction(i) => numbers.get(i).map(|v| v / 100.0),
            ValueRef::PerSecondFromEach { amount, each, seconds } => {
                Some(numbers.get(amount)? / numbers.get(each)? / numbers.get(seconds)?)
            }
            ValueRef::Const(v) => Some(v),
        }
    }
}

#[derive(Clone, Debug)]
pub struct ModTemplate {
    pub stat: StatId,
    pub ty: ModType,
    pub value: ValueRef,
    pub flags: ModFlags,
    pub keyword_flags: KeywordFlags,
    pub tags: SmallVec<[ModTag; 2]>,
}

#[derive(Clone, Debug)]
pub struct ParseResult {
    pub mods: SmallVec<[Modifier; 4]>,
    pub recognized: bool,
}

#[derive(Clone, Copy, Debug)]
pub enum ConfigTarget {
    Condition(CondId, Option<(f64, f64)>),
    Fixed(StatId, f64),
    Input(StatId, f64),
    Offset { stat: StatId, min: f64, max: f64, sign: f64, offset: f64 },
}

#[derive(Clone, Debug, PartialEq)]
pub enum ItemTestKind {
    Text(String),
    Rarity(String),
    Name(String),
}

#[derive(Clone, Debug)]
pub struct ItemTest {
    pub slot: String,
    pub both_slots: bool,
    pub neg: bool,
    pub kind: ItemTestKind,
    pub cond: CondId,
}

#[derive(Clone, Debug)]
pub struct GemProperty {
    pub key: String,
    pub keywords: Vec<String>,
    pub stat: StatId,
}

/// What lines say, by the whole line and by its words without numbers.
#[derive(Default)]
struct LineTables {
    inert: FxHashSet<String>,
    exact: FxHashMap<String, SmallVec<[Modifier; 3]>>,
    leading: FxHashMap<String, SmallVec<[ModTemplate; 3]>>,
    templates: FxHashMap<String, SmallVec<[ModTemplate; 3]>>,
}

pub struct ModParser {
    pub line_scaler: crate::scaling::LineScaler,
    pub stats: WellKnownStats,
    pub conds: WellKnownConds,
    pub config_targets: FxHashMap<String, Vec<ConfigTarget>>,
    pub config_choices: FxHashMap<String, Vec<(String, ConfigTarget)>>,
    pub config_default_on: Vec<String>,
    pub config_default_values: Vec<(String, f64)>,
    pub config_default_choices: Vec<(String, String)>,
    pub item_tests: Vec<ItemTest>,
    pub gem_properties: Vec<GemProperty>,
    pub skill_type_conds: FxHashMap<String, CondId>,
    named_conds: FxHashMap<String, CondId>,
    named_multipliers: FxHashMap<String, StatId>,
    multiplier_caps: FxHashMap<String, StatId>,
    extra_stats: FxHashMap<&'static str, StatId>,
    from_hits_only: FxHashMap<StatId, StatId>,
    keystone_flags: FxHashMap<String, StatId>,
    condition_flags: FxHashMap<String, (StatId, CondId)>,
    inert: FxHashSet<String>,
    exact: FxHashMap<String, SmallVec<[Modifier; 3]>>,
    leading: FxHashMap<String, SmallVec<[ModTemplate; 3]>>,
    templates: FxHashMap<String, SmallVec<[ModTemplate; 3]>>,
    /// Modifiers that no calculation reads. They stay apart, or their line would lose what a calculation reads of it.
    notes: LineTables,
    noted_stats: FxHashSet<StatId>,
    finished: u64,
    conds_by_name: Vec<(String, CondId)>,
}

const EXTRA_STATS: &[&str] = &[
    "AreaSeal",
    "ChillBase",
    "ChillOverride",
    "ClawCritChanceAppliesToMinions",
    "ClawCritMultiplierAppliesToMinions",
    "FocusCooldownRecovery",
    "GeneralsCryDoubleMaxCount",
    "NonSpectreMinionsUseParentMainHandAttackTime",
    "ArchonEffect",
    "ArchonGrant:CritChance",
    "ArchonGrant:CritMultiplier",
    "ArchonGrant:ElementalResist",
    "ArchonGrant:MovementSpeed",
    "BoltFrequency",
    "BrineChargesMax",
    "CanGainBrineCharges",
    "CanGainElementalArchon",
    "CanGainNatureArchon",
    "CanGainUndeadArchon",
    "CanGainValour",
    "CannotFork",
    "DarknessEffect",
    "DefilerBuff",
    "CostESInsteadOfManaOrLife",
    "DoubleAdaptationEffect",
    "ForkChance",
    "ForkCountMax",
    "ForkOnce",
    "ForkRemaining",
    "ForkTwice",
    "ForkedCount",
    "GuardFromMissingEnergyShield",
    "HallowingFlameMagnitude",
    "ImpaleMaximumStacks",
    "MaximumDarkness",
    "MissingEnergyShield",
    "Mysticism",
    "MysticismEffect",
    "Multiplier:BrineCharge",
    "Multiplier:GraspingVinesCount",
    "ParryDebuffMagnitude",
    "ElementalEquilibrium",
    "PierceAllTargets",
    "PierceChance",
    "PierceCount",
    "ProjectilesCannotReturn",
    "ProjectilesPerSeal",
    "TriggerOnCrit:ElementalExpressionTriggeredPlayer",
    "TriggerOnCrit:ElementalStormPlayer",
    "ReturnChance",
    "SkillLimit",
    "SpellCostESInsteadOfMana",
    "SoulEaterMax",
    "SpiritChargesMax",
    "WildSavagery",
    "FlasksApplyToMinion",
    "QuickSilverAppliesToAllies",
];

pub fn is_minion_limit(name: &str) -> bool {
    name.starts_with("Active") && name.ends_with("Limit")
}

impl ModParser {
    pub fn new(interner: &mut StatInterner) -> Self {
        let stats = WellKnownStats::intern(interner);
        let conds = WellKnownConds::new();
        let mut p = Self {
            line_scaler: Default::default(),
            stats,
            conds,
            config_targets: FxHashMap::default(),
            config_choices: FxHashMap::default(),
            config_default_on: Vec::new(),
            config_default_values: Vec::new(),
            config_default_choices: Vec::new(),
            item_tests: Vec::new(),
            gem_properties: Vec::new(),
            skill_type_conds: FxHashMap::default(),
            named_conds: FxHashMap::default(),
            named_multipliers: FxHashMap::default(),
            multiplier_caps: FxHashMap::default(),
            extra_stats: EXTRA_STATS.iter().map(|&name| (name, interner.intern(name))).collect(),
            from_hits_only: stats.taken_as().map(|stat| (stat, interner.intern_from_hits(stat))).into_iter().collect(),
            keystone_flags: FxHashMap::default(),
            condition_flags: FxHashMap::default(),
            inert: FxHashSet::default(),
            exact: FxHashMap::default(),
            leading: FxHashMap::default(),
            templates: FxHashMap::default(),
            notes: LineTables::default(),
            noted_stats: FxHashSet::default(),
            finished: 0,
            conds_by_name: Vec::new(),
        };
        p.register_builtin_rules();
        p
    }

    pub fn cond_id(&self, var: &str) -> Option<CondId> {
        self.conds
            .by_pob_var(var)
            .or_else(|| self.named_conds.get(var).copied())
    }

    pub fn condition_name(&self, id: CondId) -> Option<&str> {
        let own = self.conds_by_name.iter().find(|(_, own)| *own == id).map(|(name, _)| name.as_str());
        own.or_else(|| crate::stats::POB_CONDITIONS.iter().copied().find(|name| self.conds.by_pob_var(name) == Some(id)))
    }

    /// Call when nothing more is registered: answers are remembered from here on.
    pub fn finish(&mut self) {
        self.conds_by_name = self.named_conds.iter().map(|(name, id)| (name.clone(), *id)).collect();
        self.conds_by_name.sort_unstable();
        self.finished = crate::memo::next_parser();
    }

    pub fn conditions_starting_with<'a>(&'a self, prefix: &'a str) -> impl Iterator<Item = (&'a str, CondId)> {
        let from = self.conds_by_name.partition_point(|(name, _)| name.as_str() < prefix);
        let sorted = self.conds_by_name[from..].iter().map_while(move |(name, id)| Some((name.strip_prefix(prefix)?, *id)));
        let unsorted = self.named_conds.iter().filter(|_| self.finished == 0);
        sorted.chain(unsorted.filter_map(move |(name, id)| Some((name.strip_prefix(prefix)?, *id))))
    }

    pub fn ensure_cond(&mut self, var: &str) -> CondId {
        if let Some(id) = self.cond_id(var) {
            return id;
        }
        let id = CondId(self.conds.unknown_false.0 + 1 + self.named_conds.len() as u32);
        self.named_conds.insert(var.to_string(), id);
        id
    }

    pub fn enemy_conds(&self) -> Vec<CondId> {
        let named = self.named_conds.iter().filter(|(name, _)| name.starts_with("Enemy")).map(|(_, &id)| id);
        self.conds.enemy_side().into_iter().chain(named).collect()
    }

    pub fn ensure_item_test(
        &mut self,
        slot: &str,
        both_slots: bool,
        neg: bool,
        kind: ItemTestKind,
    ) -> CondId {
        let name = format!("Item:{slot}:{both_slots}:{neg}:{kind:?}");
        if let Some(id) = self.cond_id(&name) {
            return id;
        }
        let cond = self.ensure_cond(&name);
        self.item_tests.push(ItemTest {
            slot: slot.to_string(),
            both_slots,
            neg,
            kind,
            cond,
        });
        cond
    }

    pub fn named_multiplier(&self, var: &str) -> Option<StatId> {
        self.named_multipliers.get(var).copied()
    }

    pub fn ensure_condition_flag(&mut self, name: &str, interner: &mut StatInterner) {
        let var = match (name.strip_prefix("Enemy:Condition:"), name.strip_prefix("Condition:")) {
            (Some(var), _) if !var.starts_with("Enemy") => format!("Enemy{var}"),
            (Some(var), _) | (_, Some(var)) => var.to_string(),
            _ => return,
        };
        if self.condition_flags.contains_key(name) || !self.resolve_pob_stat(name, None).is_empty() {
            return;
        }
        let entry = (interner.intern(name), self.ensure_cond(&var));
        self.condition_flags.insert(name.to_string(), entry);
    }

    pub fn ensure_keystone_flag(&mut self, name: &str, interner: &mut StatInterner) {
        self.keystone_flags.entry(name.to_string()).or_insert_with(|| interner.intern(name));
    }

    pub fn keystone_flags(&self) -> impl Iterator<Item = (&str, StatId)> {
        self.keystone_flags.iter().map(|(name, &stat)| (name.as_str(), stat))
    }

    pub fn condition_flags(&self) -> Vec<(StatId, CondId)> {
        let mut flags: Vec<_> = self.condition_flags.values().copied().collect();
        flags.sort_unstable();
        flags
    }

    pub fn ensure_multiplier(&mut self, var: &str, interner: &mut StatInterner) -> StatId {
        let id = interner.intern(&format!("Multiplier:{var}"));
        self.named_multipliers.insert(var.to_string(), id);
        id
    }

    pub fn ensure_multiplier_cap(&mut self, var: &str, interner: &mut StatInterner) {
        let id = self.ensure_multiplier(var, interner);
        self.multiplier_caps.insert(var.to_string(), id);
    }

    pub fn multiplier_caps(&self) -> impl Iterator<Item = (&str, StatId)> {
        self.multiplier_caps.iter().map(|(var, &stat)| (var.as_str(), stat))
    }

    pub fn ensure_gem_property(&mut self, name: &str, interner: &mut StatInterner) -> Option<StatId> {
        let (key, keywords) = name.strip_prefix("GemProperty:")?.split_once(':')?;
        let stat = interner.intern(name);
        if !self.gem_properties.iter().any(|p| p.stat == stat) {
            self.gem_properties.push(GemProperty {
                key: key.to_string(),
                keywords: keywords.split('|').map(str::to_string).collect(),
                stat,
            });
        }
        Some(stat)
    }

    pub fn register_inert(&mut self, text: &str) {
        let key = text.trim().trim_end_matches('.').to_ascii_lowercase();
        let (norm, _) = normalize_numbers(&key);
        if !self.templates.contains_key(&norm) && !self.exact.contains_key(&key) {
            self.inert.insert(norm);
        }
    }

    pub fn register_exact(&mut self, text: &str, mods: SmallVec<[Modifier; 3]>) {
        let key = text.trim().trim_end_matches('.').to_ascii_lowercase();
        self.exact.entry(key).or_insert(mods);
    }

    pub fn register_leading(&mut self, text: &str, count: usize, tmpls: SmallVec<[ModTemplate; 3]>) {
        if let Some((key, _)) = split_leading_numbers(text, count) {
            self.leading.entry(key).or_insert(tmpls);
        }
    }

    pub fn register_one(&mut self, pattern: &str, tmpl: ModTemplate) {
        self.templates
            .entry(pattern.to_ascii_lowercase())
            .or_default()
            .push(tmpl);
    }

    pub fn register_many(&mut self, pattern: &str, tmpls: &[ModTemplate]) {
        let entry = self
            .templates
            .entry(pattern.to_ascii_lowercase())
            .or_default();
        for t in tmpls {
            entry.push(t.clone());
        }
    }

    pub fn register_template(&mut self, pattern: &str, tmpls: SmallVec<[ModTemplate; 3]>) {
        self.templates.insert(pattern.to_ascii_lowercase(), tmpls);
    }

    pub fn register_template_if_absent(&mut self, pattern: &str, tmpls: SmallVec<[ModTemplate; 3]>) {
        let key = pattern.to_ascii_lowercase();
        self.templates.entry(key).or_insert(tmpls);
    }

    pub fn has_template(&self, pattern: &str) -> bool {
        self.templates.contains_key(pattern)
    }

    pub fn extra_stat(&self, name: &str) -> StatId {
        self.extra_stats[name]
    }

    /// Keeps modifiers of these PoB names that no calculation reads. Returns the names that were not known before.
    pub fn keep_stats(&mut self, interner: &mut StatInterner, names: impl IntoIterator<Item = &'static str>) -> FxHashSet<&'static str> {
        let mut added = FxHashSet::default();
        for name in names {
            if self.resolve_pob_stat(name, None).is_empty() {
                self.extra_stats.insert(name, interner.intern(name));
                added.insert(name);
            }
        }
        added
    }

    pub fn is_only_noted(&self, stat: StatId) -> bool {
        self.noted_stats.contains(&stat)
    }

    /// Whether a calculation reads any of these modifiers.
    pub fn any_counts(&self, mods: &[Modifier]) -> bool {
        mods.iter().any(|m| !self.is_only_noted(m.stat))
    }

    /// Whether a calculation knows the line, also when it does nothing.
    pub fn knows(&self, line: &str, parsed: &ParseResult) -> bool {
        parsed.recognized && (parsed.mods.is_empty() || self.any_counts(&parsed.mods) || self.read_line(line, 0).recognized)
    }

    /// Lines that `register` teaches add to what the parser already reads of them.
    pub fn take_notes(&mut self, names: &FxHashSet<&'static str>, register: impl FnOnce(&mut Self)) {
        self.noted_stats.extend(names.iter().map(|name| self.extra_stats[name]));
        let mut notes = std::mem::take(&mut self.notes);
        self.swap_tables(&mut notes);
        register(self);
        self.swap_tables(&mut notes);
        self.notes = notes;
    }

    fn swap_tables(&mut self, other: &mut LineTables) {
        std::mem::swap(&mut self.inert, &mut other.inert);
        std::mem::swap(&mut self.exact, &mut other.exact);
        std::mem::swap(&mut self.leading, &mut other.leading);
        std::mem::swap(&mut self.templates, &mut other.templates);
    }

    fn noted(&self, raw: &str, source_id: u32) -> SmallVec<[Modifier; 3]> {
        let lower = raw.trim().trim_end_matches('.').to_ascii_lowercase();
        let lower = if lower.ends_with("passive skill points") { lower[..lower.len() - 1].to_string() } else { lower };
        if let Some(own) = self.notes.exact.get(&lower) {
            return own.iter().map(|m| m.clone().with_source(source_id)).collect();
        }
        let from = |tmpls: &SmallVec<[ModTemplate; 3]>, numbers: &[f64]| {
            let filled = tmpls.iter().filter_map(|t| {
                let mut m = Modifier::new(t.stat, t.ty, t.value.read(numbers)?).with_flags(t.flags, t.keyword_flags).with_source(source_id);
                m.tags = t.tags.clone();
                Some(m)
            });
            filled.collect()
        };
        let leading = (1..=MAX_LEADING_NUMBERS).find_map(|count| {
            let (key, values) = split_leading_numbers(&lower, count)?;
            Some(from(self.notes.leading.get(&key)?, &values))
        });
        leading.unwrap_or_else(|| {
            let (norm, numbers) = normalize_numbers(&lower);
            self.notes.templates.get(&norm).map(|tmpls| from(tmpls, &numbers)).unwrap_or_default()
        })
    }

    pub fn condition_flag(&self, name: &str) -> Option<StatId> {
        self.condition_flags.get(name).map(|&(stat, _)| stat)
    }

    pub fn template_count(&self) -> usize {
        self.templates.len()
    }

    pub fn exact_count(&self) -> usize {
        self.exact.len()
    }

    /// The part of a "taken as" stat that damage over time does not share.
    pub fn from_hits_only(&self, stat: StatId) -> Option<StatId> {
        self.from_hits_only.get(&stat).copied()
    }

    pub fn resolve_pob_stat(&self, name: &str, slot: Option<&str>) -> SmallVec<[StatId; 3]> {
        match slot {
            None if self.finished != 0 => crate::memo::stats(self.finished, name, || self.find_pob_stat(name, None)),
            _ => self.find_pob_stat(name, slot),
        }
    }

    fn find_pob_stat(&self, name: &str, slot: Option<&str>) -> SmallVec<[StatId; 3]> {
        let mut found = self.resolve_shared_stat(name, slot);
        if name.contains("DamageFromHitsTakenAs") {
            let own: SmallVec<[StatId; 3]> = found.iter().filter_map(|&stat| self.from_hits_only(stat)).collect();
            found.extend(own);
        }
        found
    }

    fn resolve_shared_stat(&self, name: &str, slot: Option<&str>) -> SmallVec<[StatId; 3]> {
        if let Some(inner) = name.strip_prefix("Minion:") {
            if let Some(id) = inner.strip_prefix("Condition:").filter(|&var| var != "CanWither").and_then(|var| self.cond_id(var)) {
                return smallvec::smallvec![StatId::grants_condition(id).on_minion()];
            }
            return self.resolve_pob_stat(inner, None).into_iter().map(StatId::on_minion).collect();
        }
        if let Some(inner) = name.strip_prefix("Mercenary:") {
            return self.resolve_pob_stat(inner, None).into_iter().map(StatId::on_mercenary).collect();
        }
        if let Some(inner) = name.strip_prefix("AuraGrant:") {
            return self.resolve_pob_stat(inner, None).into_iter().map(StatId::granted_by_auras).collect();
        }
        if let Some(&stat) = self.extra_stats.get(name) {
            return smallvec::smallvec![stat];
        }
        let s = self.stats;
        if let Some(gate) = s.typed_stat(name) {
            return smallvec::smallvec![gate];
        }
        let mut out = SmallVec::new();
        if let Some(slot_name) = slot {
            match (slot_name, name) {
                ("Body Armour", "Armour") => { out.push(s.armour_from_body); return out; }
                ("Body Armour", "Evasion") => { out.push(s.evasion_from_body); return out; }
                ("Body Armour", "EnergyShield") => { out.push(s.es_from_body); return out; }
                ("Body Armour", "ArmourAndEvasion") => {
                    out.extend([s.armour_from_body, s.evasion_from_body]);
                    return out;
                }
                ("Body Armour" | "Helmet" | "Gloves" | "Boots", "Ward") => {
                    out.push(s.ward_from_armour_items);
                    return out;
                }
                ("Body Armour", "Defences") => {
                    out.extend([s.armour_from_body, s.evasion_from_body, s.es_from_body]);
                    return out;
                }
                ("Helmet", "Armour") => { out.push(s.armour_from_helmet); return out; }
                ("Helmet", "Evasion") => { out.push(s.evasion_from_helmet); return out; }
                ("Helmet", "EnergyShield") => { out.push(s.es_from_helmet); return out; }
                ("Helmet", "ArmourAndEvasion") => {
                    out.extend([s.armour_from_helmet, s.evasion_from_helmet]);
                    return out;
                }
                ("Helmet", "Defences") => {
                    out.extend([s.armour_from_helmet, s.evasion_from_helmet, s.es_from_helmet]);
                    return out;
                }
                ("Gloves", "Armour") => { out.push(s.armour_from_gloves); return out; }
                ("Gloves", "Evasion") => { out.push(s.evasion_from_gloves); return out; }
                ("Gloves", "EnergyShield") => { out.push(s.es_from_gloves); return out; }
                ("Gloves", "ArmourAndEvasion") => {
                    out.extend([s.armour_from_gloves, s.evasion_from_gloves]);
                    return out;
                }
                ("Gloves", "Defences") => {
                    out.extend([s.armour_from_gloves, s.evasion_from_gloves, s.es_from_gloves]);
                    return out;
                }
                ("Boots", "Armour") => { out.push(s.armour_from_boots); return out; }
                ("Boots", "Evasion") => { out.push(s.evasion_from_boots); return out; }
                ("Boots", "EnergyShield") => { out.push(s.es_from_boots); return out; }
                ("Boots", "ArmourAndEvasion") => {
                    out.extend([s.armour_from_boots, s.evasion_from_boots]);
                    return out;
                }
                ("Boots", "Defences") => {
                    out.extend([s.armour_from_boots, s.evasion_from_boots, s.es_from_boots]);
                    return out;
                }
                ("Weapon 2" | "Shield" | "Focus", "Armour") => { out.push(s.armour_from_shield); return out; }
                ("Weapon 2" | "Shield" | "Focus", "Evasion") => { out.push(s.evasion_from_shield); return out; }
                ("Weapon 2" | "Shield" | "Focus", "EnergyShield") => { out.push(s.es_from_shield); return out; }
                ("Weapon 2" | "Shield", "Ward") => { out.push(s.ward_from_shield); return out; }
                ("Weapon 2" | "Shield" | "Focus", "ArmourAndEvasion") => {
                    out.extend([s.armour_from_shield, s.evasion_from_shield]);
                    return out;
                }
                ("Weapon 2" | "Shield" | "Focus", "Defences") => {
                    out.extend([s.armour_from_shield, s.evasion_from_shield, s.es_from_shield, s.ward_from_shield]);
                    return out;
                }
                ("Weapon 2" | "Shield", "BlockChance") => { out.push(s.block_from_shield); return out; }
                _ => return out,
            }
        }
        match name {
            "Str" => out.push(s.str_stat),
            "Condition:CanGainRage" => out.push(s.can_gain_rage),
            "RageRegen" => out.push(s.rage_regen),
            "Multiplier:IntensityLimit" => out.push(s.intensity_limit),
            "EvasionAppliesToSpellDamage" => out.push(s.evasion_applies_to_spell_damage),
            "MissingElementalResist" => out.push(s.missing_ele_resist),
            "MissingFireResist" => out.push(s.missing_fire_resist),
            "MissingColdResist" => out.push(s.missing_cold_resist),
            "MissingLightningResist" => out.push(s.missing_lightning_resist),
            "Dex" => out.push(s.dex_stat),
            "Int" => out.push(s.int_stat),
            "Life" => out.push(s.life),
            "LifeUnreserved" => out.push(s.life_unreserved),
            "Mana" => out.push(s.mana),
            "ManaUnreserved" => out.push(s.mana_unreserved),
            "LifeAndMana" => out.extend([s.life, s.mana]),
            "EnergyShield" => out.push(s.energy_shield),
            "Spirit" => out.push(s.spirit),
            "Ward" => out.push(s.ward),
            "LifeRegen" => out.push(s.life_regen),
            "LifeRegenPercent" => out.push(s.life_regen_pct),
            "ManaRegen" => out.push(s.mana_regen),
            "ManaRegenPercent" => out.push(s.mana_regen_pct),
            "EnergyShieldRegen" => out.push(s.es_regen),
            "EnergyShieldRegenPercent" => out.push(s.es_regen_pct),
            "EnergyShieldRecharge" => out.push(s.es_recharge_rate),
            "EnergyShieldRechargeFaster" => out.push(s.es_recharge_faster),
            "Armour" => out.push(s.armour),
            "Evasion" => out.push(s.evasion),
            "ArmourAndEvasion" => out.extend([s.armour, s.evasion, s.armour_with_evasion]),
            "Body ArmourESAndArmour" => out.extend([s.armour_from_body, s.es_from_body]),
            "Defences" => {
                out.extend([s.armour, s.evasion, s.energy_shield, s.ward, s.global_defences, s.armour_with_evasion]);
            }
            "DeflectionRating" => out.push(s.deflection),
            "EvasionGainAsDeflection" => out.push(s.deflection_from_evasion_pct),
            "DeflectEffect" => out.push(s.deflect_effect),
            "BlockChance" => out.push(s.block_chance),
            "BlockEffect" => out.push(s.block_effect_taken),
            "ResistanceAddedToMinions" => out.push(s.resists_to_minions),
            "YourFortifyEqualToParent" => out.push(s.fortification_from_summoner),
            "AllyGainArmourFromItems" => out.push(s.ally_armour_from_items),
            "AllyGainArmourFromBody" => out.push(s.ally_armour_from_body),
            "AllyGainEvasionFromItems" => out.push(s.ally_evasion_from_items),
            "AllyGainEvasionFromBody" => out.push(s.ally_evasion_from_body),
            "SpellBlockChance" => out.push(s.spell_block_chance),
            "SpellSuppressionChance" => out.push(s.spell_suppression),
            "SpellSuppressionEffect" => out.push(s.spell_suppression_effect),
            "SpellSuppressionChanceIsLucky" => out.push(s.spell_suppression_lucky),
            "AttackDodgeChance" => out.push(s.attack_dodge),
            "SpellDodgeChance" => out.push(s.spell_dodge),
            "AvoidAllDamageFromHitsChance" => out.push(s.avoid_all_damage),
            "FireResist" => out.push(s.fire_resist),
            "ColdResist" => out.push(s.cold_resist),
            "LightningResist" => out.push(s.lightning_resist),
            "ChaosResist" => out.push(s.chaos_resist),
            "ElementalResist" => {
                out.extend([s.fire_resist, s.cold_resist, s.lightning_resist, s.shared_elemental_resist]);
            }
            "FireResistMax" => out.push(s.fire_resist_max),
            "ColdResistMax" => out.push(s.cold_resist_max),
            "LightningResistMax" => out.push(s.lightning_resist_max),
            "ChaosResistMax" => out.push(s.chaos_resist_max),
            "ElementalResistMax" => out.extend([
                    s.fire_resist_max,
                    s.cold_resist_max,
                    s.lightning_resist_max,
                    s.shared_elemental_resist_max,
                ]),
            "PhysicalDamageReduction" => out.push(s.phys_damage_reduction),
            "ElementalDamageReduction" => out.push(s.ele_damage_reduction),
            "DamageTaken" => out.push(s.damage_taken),
            "PhysicalDamageTaken" | "PhysicalDamageTakenWhenHit" => out.push(s.phys_damage_taken),
            "FireDamageTaken" | "FireDamageTakenWhenHit" => out.push(s.fire_damage_taken),
            "ColdDamageTaken" | "ColdDamageTakenWhenHit" => out.push(s.cold_damage_taken),
            "LightningDamageTaken" | "LightningDamageTakenWhenHit" => out.push(s.lightning_damage_taken),
            "ChaosDamageTaken" | "ChaosDamageTakenWhenHit" => out.push(s.chaos_damage_taken),
            "ElementalDamageTaken" | "ElementalDamageTakenWhenHit" => {
                out.extend([s.fire_damage_taken, s.cold_damage_taken, s.lightning_damage_taken]);
            }
            "PhysicalDamageTakenAsFire" | "PhysicalDamageFromHitsTakenAsFire" => out.push(s.phys_taken_as_fire),
            "PhysicalDamageTakenAsCold" | "PhysicalDamageFromHitsTakenAsCold" => out.push(s.phys_taken_as_cold),
            "PhysicalDamageTakenAsLightning" | "PhysicalDamageFromHitsTakenAsLightning" => out.push(s.phys_taken_as_lightning),
            "PhysicalDamageTakenAsChaos" | "PhysicalDamageFromHitsTakenAsChaos" => out.push(s.phys_taken_as_chaos),
            "ManaGainAsEnergyShield" => out.push(s.mana_gain_as_es),
            "LifeGainAsEnergyShield" => out.push(s.life_gain_as_es),
            "HalvesLifeFromStrength" => out.push(s.halves_life_from_strength),
            "DoubledInherentAttributeBonuses" => out.push(s.doubled_attribute_bonuses),
            "LifeConvertToEnergyShield" => out.push(s.life_convert_to_es),
            "ManaGainAsArmour" => out.push(s.mana_gain_as_armour),
            "LifeGainAsArmour" => out.push(s.life_gain_as_armour),
            "LifeGainAsWard" => out.push(s.life_gain_as_ward),
            "EvasionGainAsArmour" => out.push(s.eva_as_extra_armour),
            "DamageTakenFromManaBeforeLife" => out.push(s.damage_taken_from_mana),
            "FireDamageTakenFromManaBeforeLife" => out.push(s.fire_taken_from_mana),
            "ColdDamageTakenFromManaBeforeLife" => out.push(s.cold_taken_from_mana),
            "LightningDamageTakenFromManaBeforeLife" => out.push(s.lightning_taken_from_mana),
            "ChaosDamageTakenFromManaBeforeLife" => out.push(s.chaos_taken_from_mana),
            "TotemLife" => out.push(s.totem_life),
            "AegisValue" => out.push(s.aegis_value),
            "ElementalAegisValue" => out.push(s.ele_aegis_value),
            "ArmourAppliesToFireDamage" | "ArmourAppliesToFireDamageTaken" => out.push(s.armour_applies_to_fire_pct),
            "ArmourAppliesToColdDamage" | "ArmourAppliesToColdDamageTaken" => out.push(s.armour_applies_to_cold_pct),
            "ArmourAppliesToLightningDamage" | "ArmourAppliesToLightningDamageTaken" => out.push(s.armour_applies_to_light_pct),
            "RemnantEffect" => out.push(s.remnant_effect),
            "ArmourBreakEffect" | "FullyBrokenArmourEffect" => out.push(s.fully_broken_armour_effect),
            "Battlemage" => out.push(s.battlemage),
            "Condition:CeremonialAblution" => out.push(s.ceremonial_ablution),
            "MovementSpeed" => out.push(s.movement_speed),
            "ActionSpeed" => out.push(s.action_speed),
            "Accuracy" => out.push(s.accuracy),
            "Damage" => out.push(s.damage),
            "PhysicalDamage" => out.push(s.phys_damage),
            "FireDamage" => out.push(s.fire_damage),
            "ColdDamage" => out.push(s.cold_damage),
            "LightningDamage" => out.push(s.lightning_damage),
            "ChaosDamage" => out.push(s.chaos_damage),
            "ElementalDamage" => out.push(s.elemental_damage),
            "PhysicalMin" => out.push(s.phys_min),
            "PhysicalMax" => out.push(s.phys_max),
            "FireMin" => out.push(s.fire_min),
            "FireMax" => out.push(s.fire_max),
            "ColdMin" => out.push(s.cold_min),
            "ColdMax" => out.push(s.cold_max),
            "LightningMin" => out.push(s.lightning_min),
            "LightningMax" => out.push(s.lightning_max),
            "ChaosMin" => out.push(s.chaos_min),
            "ChaosMax" => out.push(s.chaos_max),
            "SpellDamageAppliesToAttacks" => out.push(s.spell_damage_applies_to_attacks),
            "CastSpeedAppliesToAttacks" => out.push(s.cast_speed_applies_to_attacks),
            "ImprovedCastSpeedAppliesToAttacks" => out.push(s.improved_cast_speed_applies_to_attacks),
            "ImprovedSpellDamageAppliesToAttacks" => out.push(s.improved_spell_damage_applies_to_attacks),
            "ThornsDamageApplyToAttackDamage" => out.push(s.thorns_damage_applies_to_attacks),
            "Speed" => out.push(s.speed),
            "CritChance" => out.push(s.crit_chance),
            "CritMultiplier" => out.push(s.crit_multiplier),
            "FirePenetration" => out.push(s.fire_penetration),
            "ColdPenetration" => out.push(s.cold_penetration),
            "LightningPenetration" => out.push(s.lightning_penetration),
            "ChaosPenetration" => out.push(s.chaos_penetration),
            "ElementalPenetration" => out.push(s.elemental_penetration),
            "HitsInvertEleResChance" | "InvertEleResChance" => out.push(s.invert_ele_res_chance),
            "IgnoreFireResistance" => out.push(s.ignore_fire_res),
            "IgnoreColdResistance" => out.push(s.ignore_cold_res),
            "Enemy:SelfIgnoreFireResistance" => out.push(s.enemy_ignored_fire_res),
            "Enemy:SelfIgnoreColdResistance" => out.push(s.enemy_ignored_cold_res),
            "Enemy:SelfIgnoreLightningResistance" => out.push(s.enemy_ignored_lightning_res),
            "IgnoreLightningResistance" => out.push(s.ignore_lightning_res),
            "IgnoreElementalResistances" => out.push(s.ignore_ele_res),
            "TransfigurationOfBody" => out.push(s.transfig_body),
            "TransfigurationOfMind" => out.push(s.transfig_mind),
            "TransfigurationOfSoul" => out.push(s.transfig_soul),
            "TrapThrowingSpeed" => out.push(s.trap_throwing_speed),
            "MineLayingSpeed" => out.push(s.mine_laying_speed),
            "ActiveTotemLimit" => out.push(s.active_totem_limit),
            "ActiveMineLimit" => out.push(s.active_mine_limit),
            "ActiveTrapLimit" => out.push(s.active_trap_limit),
            "GuardAbsorbLimit" => out.push(s.guard_absorb_limit),
            "GuardAbsorbRate" => out.push(s.guard_absorb_rate),
            "MinDamage" => out.push(s.min_damage),
            "MaxDamage" => out.push(s.max_damage),
            "SupportedByNightblade" => out.push(s.supported_by_nightblade),
            "NightbladeElusiveCritMultiplier" => out.push(s.nightblade_elusive_crit_mult),
            "ElusiveEffect" => out.push(s.elusive_effect),
            "ElusiveEffectMinThreshold" => out.push(s.elusive_effect_min),
            "ElusiveEffectIncreaseDuration" => out.push(s.elusive_rise_time),
            "ElusiveEffectLossSlower" => out.push(s.elusive_loss_slower),
            "PointBlank" => out.push(s.point_blank),
            "ArmourPlusEvasionOnShield" => out.push(s.armour_plus_evasion_on_shield),
            "AreaOfEffect" => out.push(s.area_of_effect),
            "Duration" => out.push(s.duration),
            "CooldownRecovery" => out.push(s.cooldown_recovery),
            "DPS" => out.push(s.dps),
            "AftershockChance" => out.push(s.aftershock_chance),
            "AftershockDamage" => out.push(s.aftershock_damage),
            "AllAftershockDamage" => out.push(s.all_aftershock_damage),
            "EmpoweredIncrease" => out.push(s.empowered_increase),
            "WarcrySpeed" => out.push(s.warcry_speed),
            "FortificationStacksOver20" => out.push(s.fortification_above_20),
            "MinimumActionSpeed" => out.push(s.minimum_action_speed),
            "SpellSuppressionAppliesToAilmentAvoidance" => out.push(s.suppression_avoids_ailments),
            "SkitterbotsCannotChill" => out.push(s.skitterbots_cannot_chill),
            "ChillImmune" => out.push(s.chill_immune),
            "AvoidAilments" => out.push(s.avoid_ailments),
            "AvoidElementalAilments" => out.push(s.avoid_elemental_ailments),
            "AvoidChill" => out.push(s.avoid_chill),
            "Condition:CanGainConvergence" => out.push(s.can_gain_convergence),
            "CriticalCullPercent" => out.push(s.critical_cull_percent),
            "MinionDamage" => out.push(s.minion_damage),
            "MinionSpeed" => out.push(s.minion_speed),
            "CannotMultiplePoison" => out.push(s.cannot_multiple_poison),
            "PoisonStackLimit" => out.push(s.poison_stack_limit),
            "Condition:NonPoisonedOnly" => out.push(s.non_poisoned_flag),
            "PoisonDpsAsCausticGround" => out.push(s.poison_as_ground),
            "IgniteDpsAsBurningGround" => out.push(s.ignite_as_ground),
            "WeaponBaseCritChance" => out.push(s.weapon_base_crit),
            "ConsecratedGroundAlsoAccuracy" => out.push(s.consecrated_accuracy),
            "DexAccBonusOverride" => out.push(s.dex_accuracy_bonus),
            "SacredWispsMaxCount" => out.push(s.sacred_wisps_count),
            "SacredWispsLessDamage" => out.push(s.sacred_wisps_less_damage),
            "MirageArcherMaxCount" => out.push(s.mirage_archer_count),
            "MirageArcherLessAttackSpeed" => out.push(s.mirage_archer_less_speed),
            "MirageArcherLessDamage" => out.push(s.mirage_archer_less_damage),
            "AdditionalRingSlot" => out.push(s.additional_ring_slot),
            "EffectOfBonusesFromBoots" => out.push(s.boot_bonus_effect),
            "EffectOfBonusesFromGloves" => out.push(s.glove_bonus_effect),
            "GhostReaver" => out.push(s.ghost_reaver),
            "CanLeechEnergyShieldOnFullEnergyShield" => out.push(s.leech_es_on_full),
            "CanLeechLifeOnFullLife" => out.push(s.leech_life_on_full),
            "WeaponPhysAppliesToSpellsPercent" => out.push(s.weapon_phys_to_spells_pct),
            "PhysicalDamageGainAsColdOrLightning" => out.push(s.phys_as_cold_or_lightning),
            "MagicUtilityFlaskEffect" => out.push(s.flask_effect_magic_utility),
            "ExtraTrauma" => out.push(s.extra_trauma),
            "MagicTinctureEffect" => out.push(s.tincture_effect_magic),
            "TinctureLimit" => out.push(s.tincture_limit),
            "TinctureRangedWeapons" => out.push(s.tincture_ranged_weapons),
            "GemlingQuality" => out.push(s.extra_quality_effect),
            "EnemyLightningResistEqualToYours" => out.push(s.enemy_lightning_resist_equals_yours),
            "EnemyColdResistEqualToYours" => out.push(s.enemy_cold_resist_equals_yours),
            "EnemyFireResistEqualToYours" => out.push(s.enemy_fire_resist_equals_yours),
            "ImprovedMinionDamageAppliesToPlayer" => out.push(s.improved_minion_damage_applies_to_player),
            "CoveredInAshEffect" => out.push(s.covered_in_ash),
            "CoveredInFrostEffect" => out.push(s.covered_in_frost),
            "FrostGlobeHealth" => out.push(s.frost_shield_life),
            "EnduranceChargesConvertToBrutalCharges" => out.push(s.endurance_to_brutal),
            "FrenzyChargesConvertToAfflictionCharges" => out.push(s.frenzy_to_affliction),
            "UtilityFlasksDoNotApplyToPlayer" => out.push(s.utility_flasks_disabled),
            "ActiveGolemLimit" => out.push(s.active_golem_limit),
            "ActiveBallistaLimit" => out.push(s.active_ballista_limit),
            "BeamChainCountMax" => out.push(s.beam_chain_count_max),
            "ChainRemaining" => out.push(s.chain_remaining),
            "LightRadiusInc" => out.push(s.light_radius_inc),
            "LightRadius" => out.push(s.light_radius),
            "LightRadiusAppliesToDamage" => out.push(s.light_radius_applies_to_damage),
            "LightRadiusAppliesToAreaOfEffect" => out.push(s.light_radius_applies_to_area),
            "Enemy:TrapMineDamageTaken" => out.push(s.enemy_trap_mine_taken),
            "ProjectileSpeed" => out.push(s.projectile_speed),
            "TotemsSummoned" => out.push(s.totems_summoned),
            "ReplaceShieldBlock" => out.push(s.shield_base_block_override),
            "Unexciting" => out.push(s.unexciting),
            "ExtremeLuck" => out.push(s.extreme_luck),
            "PhysicalLuckyHitsChance" => out.push(s.lucky_phys_chance),
            "ColdLuckyHits" => out.push(s.lucky_cold_hits),
            "FireLuckyHits" => out.push(s.lucky_fire_hits),
            "ChaosLuckyHits" => out.push(s.lucky_chaos_hits),
            "LightningLuckHits" => out.push(s.lucky_lightning_hits),
            "ElementalLuckHits" => out.push(s.lucky_ele_hits),
            "LightningNoCritLucky" => out.push(s.lucky_lightning_non_crits),
            "CritLucky" => out.push(s.lucky_crits),
            "UnluckyHits" => out.push(s.unlucky_hits),
            "LuckyHits" => out.push(s.lucky_hits),
            "EvasionRatingIncreasedByOvercappedColdRes" => out.push(s.evasion_by_overcapped_cold),
            "ArmourIncreasedByOvercappedFireRes" => out.push(s.armour_by_overcapped_fire),
            "Enemy:PhysicalDamageReduction" => out.push(s.enemy_own_phys_reduction),
            "EnemyPhysicalDamageReduction" => out.push(s.enemy_phys_reduction),
            "ChanceToIgnoreEnemyPhysicalDamageReduction" => out.push(s.ignore_phys_reduction_chance),
            "ChanceToIgnoreFireResistance" => out.push(s.ignore_fire_res_chance),
            "ChanceToIgnoreColdResistance" => out.push(s.ignore_cold_res_chance),
            "ChanceToIgnoreLightningResistance" => out.push(s.ignore_lightning_res_chance),
            "ChanceToIgnoreChaosResistance" => out.push(s.ignore_chaos_res_chance),
            "ChanceToIgnoreElementalResistances" => out.push(s.ignore_ele_res_chance),
            "Every3UseCrit" => out.push(s.every_3_use_crit),
            "Every4UseCrit" => out.push(s.every_4_use_crit),
            "Every5UseCrit" => out.push(s.every_5_use_crit),
            "Every6UseCrit" => out.push(s.every_6_use_crit),
            "TincturesNotInflictManaBurn" => out.push(s.tinctures_no_mana_burn),
            "Condition:WeepingWoundsInsteadOfManaBurn" => out.push(s.weeping_wounds_tinctures),
            "ExertDoubleDamageChance" => out.push(s.exert_double_damage),
            "ChillEffectIncDamageTaken" => out.push(s.chill_all_taken),
            "LifeCost" => out.push(s.life_cost),
            "ConvertArmourESToLife" => out.push(s.armour_es_to_life),
            "LifeCostOrPerSecond" => out.push(s.any_life_cost),
            "CostLifeInsteadOfMana" => out.push(s.cost_life_instead_of_mana),
            "HybridManaAndLifeCost_Life" => out.push(s.hybrid_life_cost),
            "BaseManaCostAsLifeCost" | "ManaCostAsLifeCost" => out.push(s.mana_cost_as_extra_life),
            "Cost" => out.push(s.cost),
            "ManaCostBase" => out.push(s.mana_cost_base),
            "CostEfficiency" => out.push(s.cost_efficiency),
            "ManaCostEfficiency" => out.push(s.mana_cost_efficiency),
            "LifeCostEfficiency" => out.push(s.life_cost_efficiency),
            "IronGrip" => out.push(s.iron_grip),
            "DexIntToMeleeBonus" => out.push(s.dex_int_to_melee),
            "StrDmgBonusRatioOverride" => out.push(s.str_bonus_ratio),
            "ConsecratedGroundEffect" => out.push(s.consecrated_effect),
            "Enemy:DamageTakenConsecratedGround" => out.push(s.enemy_consecrated_taken),
            "Devotion" => out.push(s.devotion),
            "Enemy:SelfIgniteDuration" | "Enemy:SelfElementalAilmentDuration" => out.push(s.enemy_self_ignite_duration),
            "ExtraLightningExposure" => out.push(s.extra_lightning_exposure),
            "Enemy:LightningExposure" => out.push(s.enemy_lightning_exposure),
            "ExtraColdExposure" => out.push(s.extra_cold_exposure),
            "Enemy:ColdExposure" => out.push(s.enemy_cold_exposure),
            "ExtraFireExposure" => out.push(s.extra_fire_exposure),
            "Enemy:FireExposure" => out.push(s.enemy_fire_exposure),
            "PresenceArea" => out.push(s.presence_aoe),
            "ChillEffectIncColdDamageTaken" => out.push(s.chill_cold_taken),
            "EnemyChillEffect" | "EnemyChillMagnitude" => out.push(s.enemy_chill_effect),
            "SandsOfTime" => out.push(s.sands_of_time),
            "SkitterbotAffectPlayer" => out.push(s.skitterbots_affect_player),
            "ChillMax" => out.push(s.chill_max),
            "SelfChillEffectIsReversed" => out.push(s.self_chill_reversed),
            "SelfChillEffect" => out.push(s.self_chill_effect),
            "AccuracyVsEnemy" => out.push(s.accuracy_vs_enemy),
            "Chain" => out.push(s.chained_count),
            "ImpaleStacks" => out.push(s.impale_stacks_on_enemy),
            "PiercedCount" => out.push(s.pierced_count),
            "TotalCharges" => out.push(s.mult_total_charges),
            "FortificationStacks" => out.push(s.mult_fortification),
            "LowestOfArmourAndEvasion" => out.push(s.lowest_armour_evasion),
            "LowestOfMaximumLifeAndMaximumMana" => out.push(s.lowest_life_mana),
            "Multiplier:RemovableTotalCharges" => out.push(s.mult_removable_total),
            "Multiplier:RemovableEnduranceCharge" => out.push(s.mult_removable_endurance),
            "Multiplier:RemovableFrenzyCharge" => out.push(s.mult_removable_frenzy),
            "Multiplier:RemovablePowerCharge" => out.push(s.mult_removable_power),
            "ChanceToNotConsumeAmmo" => out.push(s.ammo_not_consumed_chance),
            "InstantReloadChance" => out.push(s.instant_reload_chance),
            "NoCritMultiplier" => out.push(s.no_crit_extra_damage),
            "TailwindEffectOnSelf" => out.push(s.tailwind_effect_on_self),
            "NightbladeSupportedElusiveEffect" => out.push(s.nightblade_elusive_effect),
            "ChainCountMax" => out.push(s.chain_count_max),
            "MineThrowCount" => out.push(s.mine_throw_count),
            "TrapThrowCount" => out.push(s.trap_throw_count),
            "LightningDotMultiplier" => out.push(s.lightning_dot_multiplier),
            "HitChance" => out.push(s.hit_chance_mod),
            "CannotBeEvaded" | "Enemy:CannotEvade" => out.push(s.cannot_be_evaded),
            "ColdResistOverCap" => out.push(s.cold_resist_overcap),
            "FireResistTotal" => out.push(s.fire_resist_total),
            "ColdResistTotal" => out.push(s.cold_resist_total),
            "LightningResistTotal" => out.push(s.lightning_resist_total),
            "FireResistOverCap" => out.push(s.fire_resist_overcap),
            "ManaReservedPercent" => out.push(s.mana_reserved_pct),
            "LifeReservedPercent" => out.push(s.life_reserved_pct),
            "BlockChanceOverCap" => out.push(s.block_overcap),
            "ProjectileBlockChance" => out.push(s.projectile_block),
            "CannotEvade" => out.push(s.cannot_evade),
            "EvadeChance" => out.push(s.evade_chance),
            "Enemy:BlindEffect" => out.push(s.enemy_blind_effect),
            "Enemy:EnemyAilmentThreshold" => out.push(s.enemy_ailment_threshold),
            "Enemy:SelfBleedFaster" => out.push(s.enemy_self_bleed_faster),
            "Enemy:SelfPoisonFaster" => out.push(s.enemy_self_poison_faster),
            "Enemy:SelfIgniteFaster" => out.push(s.enemy_self_ignite_faster),
            "Enemy:Evasion" => out.push(s.enemy_evasion_mod),
            "Enemy:Accuracy" => out.push(s.enemy_accuracy_mod),
            "MagicCharmEffect" => out.push(s.magic_charm_effect),
            "CharmEffect" => out.push(s.charm_effect),
            "ManaReserved" => out.push(s.mana_reserved),
            "LifeReserved" => out.push(s.life_reserved),
            "SpellBlockChanceMaxIsBlockChanceMax" => out.push(s.spell_block_max_is_block_max),
            "SpellBlockChanceIsBlockChance" => out.push(s.spell_block_is_block),
            "EnergyShieldAppliesToChaosDamageTaken" => out.push(s.es_applies_chaos),
            "EvasionAppliesToChaosDamageTaken" => out.push(s.evasion_applies_chaos),
            "EnergyShieldAppliesToLightningDamageTaken" => out.push(s.es_applies_lightning),
            "EvasionAppliesToLightningDamageTaken" => out.push(s.evasion_applies_lightning),
            "EnergyShieldAppliesToColdDamageTaken" => out.push(s.es_applies_cold),
            "EvasionAppliesToColdDamageTaken" => out.push(s.evasion_applies_cold),
            "EnergyShieldAppliesToFireDamageTaken" => out.push(s.es_applies_fire),
            "EvasionAppliesToFireDamageTaken" => out.push(s.evasion_applies_fire),
            "EnergyShieldAppliesToPhysicalDamageTaken" => out.push(s.es_applies_physical),
            "EvasionAppliesToPhysicalDamageTaken" => out.push(s.evasion_applies_physical),
            "PhysicalDamageTakenFromProjectileAttacks" => out.push(s.flat_taken_projectiles),
            "DamageTakenFromSpells" => out.push(s.flat_taken_spells),
            "CannotRecoverLifeOutsideLeech" => out.push(s.no_life_outside_leech),
            "EnemyUnluckyDamageChance" => out.push(s.enemy_unlucky_damage),
            "ArmourAppliesToElementalDamageTaken" => out.push(s.armour_applies_to_ele_pct),
            "ArmourAppliesToChaosDamageTaken" => out.push(s.armour_applies_to_chaos_pct),
            "HitsTakenFromManaWhileAboveLife" => out.push(s.mana_before_life),
            "ArmourDefenseAgainstCrits" => out.push(s.armour_defence_crits),
            "ArmourDefense" => out.push(s.armour_defence),
            "SlowEffectOnSelf" => out.push(s.slow_effect_on_self),
            "PhysicalDamageReductionWhenHit" => out.push(s.phys_reduction_when_hit),
            "DamageReductionMax" => out.push(s.damage_reduction_max),
            "EnemyCritChance" => out.push(s.enemy_crit_inc),
            "Enemy:CritChance" => out.push(s.enemy_own_crit_inc),
            "MissingManaBeforeEnemyHit" => out.push(s.missing_mana_before_hit),
            "WardAvoidBreakChance" => out.push(s.ward_keep),
            "WardBypass" => out.push(s.ward_bypass),
            "ManaOnBlock" => out.push(s.mana_on_block),
            "LifeOnSuppress" => out.push(s.life_on_suppress),
            "EnergyShieldOnSuppress" => out.push(s.es_on_suppress),
            "EnergyShieldOnSpellBlock" => out.push(s.es_on_spell_block),
            "AvoidProjectilesChance" => out.push(s.avoid_projectiles),
            "AvoidChaosDamageChance" => out.push(s.avoid_chaos),
            "AvoidLightningDamageChance" => out.push(s.avoid_lightning),
            "AvoidColdDamageChance" => out.push(s.avoid_cold),
            "AvoidFireDamageChance" => out.push(s.avoid_fire),
            "AvoidPhysicalDamageChance" => out.push(s.avoid_phys),
            "ReduceCritExtraDamage" => out.push(s.reduce_crit_damage),
            "AttackDamageTaken" => out.push(s.attack_damage_taken),
            "SpellDamageTaken" => out.push(s.spell_damage_taken),
            "ColdDamageTakenAsFire" | "ColdDamageFromHitsTakenAsFire" => out.push(s.cold_taken_as_fire),
            "LightningDamageTakenAsFire" | "LightningDamageFromHitsTakenAsFire" => out.push(s.light_taken_as_fire),
            "ElementalDamageTakenAsChaos" | "ElementalDamageFromHitsTakenAsChaos" => out.push(s.ele_taken_as_chaos),
            "ElementalDamageFromHitsTakenAsPhysical" | "ElementalDamageTakenAsPhysical" => {
                out.extend([s.fire_taken_as_phys, s.cold_taken_as_phys, s.lightning_taken_as_phys]);
            }
            "ChaosDamageTakenAsLightning" | "ChaosDamageFromHitsTakenAsLightning" => out.push(s.chaos_taken_as_lightning),
            "ChaosDamageTakenAsCold" | "ChaosDamageFromHitsTakenAsCold" => out.push(s.chaos_taken_as_cold),
            "ChaosDamageTakenAsFire" | "ChaosDamageFromHitsTakenAsFire" => out.push(s.chaos_taken_as_fire),
            "ChaosDamageTakenAsPhysical" | "ChaosDamageFromHitsTakenAsPhysical" => out.push(s.chaos_taken_as_phys),
            "LightningDamageTakenAsChaos" | "LightningDamageFromHitsTakenAsChaos" => out.push(s.lightning_taken_as_chaos),
            "LightningDamageTakenAsCold" | "LightningDamageFromHitsTakenAsCold" => out.push(s.lightning_taken_as_cold),
            "LightningDamageTakenAsPhysical" | "LightningDamageFromHitsTakenAsPhysical" => out.push(s.lightning_taken_as_phys),
            "ColdDamageTakenAsChaos" | "ColdDamageFromHitsTakenAsChaos" => out.push(s.cold_taken_as_chaos),
            "ColdDamageTakenAsLightning" | "ColdDamageFromHitsTakenAsLightning" => out.push(s.cold_taken_as_lightning),
            "ColdDamageTakenAsPhysical" | "ColdDamageFromHitsTakenAsPhysical" => out.push(s.cold_taken_as_phys),
            "FireDamageTakenAsChaos" | "FireDamageFromHitsTakenAsChaos" => out.push(s.fire_taken_as_chaos),
            "FireDamageTakenAsLightning" | "FireDamageFromHitsTakenAsLightning" => out.push(s.fire_taken_as_lightning),
            "FireDamageTakenAsCold" | "FireDamageFromHitsTakenAsCold" => out.push(s.fire_taken_as_cold),
            "FireDamageTakenAsPhysical" | "FireDamageFromHitsTakenAsPhysical" => out.push(s.fire_taken_as_phys),
            "CannotGainWarcryBuffs" => out.push(s.cannot_gain_warcry_buffs),
            "NoDexBonusToEvasion" => out.push(s.no_dex_evasion),
            "TakenFromCompanionBeforeYouFromDeflected" => out.push(s.companion_taken_deflected),
            _ if crate::Ally::from_redirect(name).is_some() => {
                out.extend(crate::Ally::from_redirect(name).map(|ally| s.ally_redirects[ally as usize]));
            }
            "EnergyShieldTotal" => out.push(s.energy_shield_total),
            "GuardMaximumBasedOnEnergyShield" => out.push(s.guard_max_from_es),
            "GuardFromLifeFlaskRecovery" => out.push(s.guard_from_life_flask),
            "GuardFromManaFlaskRecovery" => out.push(s.guard_from_mana_flask),
            "ManaRegenAppliesToFlaskMana" => out.push(s.mana_regen_to_flask_mana),
            "CharmLimit" => out.push(s.charm_limit),
            "PhysicalDamageTakenFromAttacks" => out.push(s.flat_taken_attacks),
            "ShrineBuffEffect" => out.push(s.shrine_buff_effect),
            "Enemy:ElementalDamage" => out.push(s.enemy_ele_damage),
            "Enemy:PhysicalDamage" => out.push(s.enemy_phys_damage),
            "Enemy:Damage" => out.push(s.enemy_damage),
            "Condition:NoInherentBlock" => out.push(s.no_inherent_block),
            "CannotBlockSpells" => out.push(s.cannot_block_spells),
            "CannotBlockAttacks" => out.push(s.cannot_block_attacks),
            "SkitterbotAilmentEffect" => out.push(s.skitterbot_ailment_effect),
            "ScorchCanStack" => out.push(s.scorch_can_stack),
            "ScorchingSkitterbot" => out.push(s.scorching_skitterbot),
            "EnemyScorchEffect" => out.push(s.enemy_scorch_effect),
            "EnemyBrittleEffect" => out.push(s.enemy_brittle_effect),
            "ScorchOverride" => out.push(s.scorch_override),
            "ScorchBase" => out.push(s.scorch_base),
            "BrittleBase" => out.push(s.brittle_base),
            "Gigantic" => out.push(s.gigantic),
            "StrengthAddedToMinions" => out.push(s.str_to_minions),
            "HalfStrengthAddedToMinions" => out.push(s.half_str_to_minions),
            "StrengthAddedToCompanions" => out.push(s.str_to_companions),
            "DexterityAddedToMinions" => out.push(s.dex_to_minions),
            "DexterityAddedToCompanions" => out.push(s.dex_to_companions),
            "Multiplier:UnholyMightMagnitude" => out.push(s.unholy_might_magnitude),
            "GainMainHandDmgFromParent" => out.push(s.gains_parent_weapon),
            "Multiplier:MainHandDamageToAllies" => out.push(s.parent_weapon_share),
            "PowerCharges" => out.push(s.mult_power_charge),
            "FrenzyCharges" => out.push(s.mult_frenzy_charge),
            "EnduranceCharges" => out.push(s.mult_endurance_charge),
            "ElementalDamageUsesLowestResistance" => out.push(s.ele_uses_lowest_res),
            "PhysicalDamageConvertToRandom" => out.push(s.phys_to_random),
            "PhysicalDamageGainAsRandom" => out.push(s.phys_as_random),
            "DamageGainAsRandom" => out.push(s.all_as_random),
            "ProjectileSpeedAppliesToProjectileDamage" => out.push(s.proj_speed_applies_to_proj_dmg),
            "CritChanceCap" => out.push(s.crit_chance_cap),
            "RepeatPerRepeatDamage" => out.push(s.repeat_per_dmg),
            "RepeatFinalDamage" => out.push(s.repeat_final_dmg),
            "BloodChargesMax" => out.push(s.blood_charges_max),
            "MomentumStacksExtra" => out.push(s.momentum_extra),
            "MomentumStacksMax" => out.push(s.momentum_max),
            "DealNoChaos" => out.push(s.deal_no_chaos),
            "DealNoFire" => out.push(s.deal_no_fire),
            "DealNoCold" => out.push(s.deal_no_cold),
            "DealNoLightning" => out.push(s.deal_no_light),
            "DealNoPhysical" => out.push(s.deal_no_phys),
            "MaxLightningDamage" => out.push(s.max_light_damage),
            "MinLightningDamage" => out.push(s.min_light_damage),
            "StaticStrikeFrequency" | "StormRainBeamFrequency" | "VoidSphereFrequency" | "HeraldStormFrequency"
            | "HydroSphereFrequency" | "SeismicPulseFrequency" => out.push(s.skill_cadence),
            "SingleProjectile" | "NoAdditionalProjectiles" => out.push(s.single_projectile),
            "ProjectileCount" => out.push(s.projectile_count),
            "AdditionalPoisonStacks" => out.push(s.additional_poison_stacks),
            "ChaosPoisonChance" => out.push(s.chaos_poison_chance),
            "Enemy:BuffExpireFaster" => out.push(s.enemy_buff_expire),
            "Enemy:DamageTakenOverTime" => out.push(s.enemy_dot_taken),
            "Enemy:SelfPoisonChance" => out.push(s.enemy_self_poison_chance),
            "Enemy:SelfIgniteChance" => out.push(s.enemy_self_ignite_chance),
            "Enemy:SelfBleedChance" => out.push(s.enemy_self_bleed_chance),
            "Enemy:ElementalAilmentImmune" => out.push(s.enemy_elemental_ailment_immune),
            "DotMultiplierIsCritMultiplier" => out.push(s.dot_multi_is_crit_multi),
            "CannotBleed" => out.push(s.cannot_bleed),
            "CannotPoison" => out.push(s.cannot_poison),
            "CannotIgnite" => out.push(s.cannot_ignite),
            "CritsDontAlwaysIgnite" => out.push(s.crits_dont_always_ignite),
            "AilmentsOnlyFromCrit" => out.push(s.ailments_only_from_crit),
            "AilmentsAreNeverFromCrit" => out.push(s.ailments_never_from_crit),
            "LightningCanPoison" => out.push(s.lightning_can_poison),
            "ColdCanPoison" => out.push(s.cold_can_poison),
            "FireCanPoison" => out.push(s.fire_can_poison),
            "ChaosCanIgnite" => out.push(s.chaos_can_ignite),
            "LightningCanIgnite" => out.push(s.lightning_can_ignite),
            "ColdCanIgnite" => out.push(s.cold_can_ignite),
            "PhysicalCanIgnite" => out.push(s.phys_can_ignite),
            "IgniteStacks" => out.push(s.ignite_stacks),
            "IgniteCanStack" => out.push(s.ignite_can_stack),
            "BleedStacksMax" => out.push(s.bleed_stacks_max),
            "EnemyElementalAilmentDuration" => out.push(s.ele_ailment_duration),
            "BleedDuration" | "EnemyBleedDuration" => out.push(s.bleed_duration),
            "IgniteDuration" | "EnemyIgniteDuration" => out.push(s.ignite_duration),
            "PoisonDuration" | "EnemyPoisonDuration" => out.push(s.poison_duration),
            "IgniteBurnFaster" | "IgniteFaster" => out.push(s.ignite_faster),
            "AuraEffectOnSelf" => out.push(s.aura_effect_on_self),
            "MaximumFortification" => out.push(s.max_fortification),
            "OnslaughtEffect" => out.push(s.onslaught_effect),
            "WarcryInfinitePower" => out.push(s.warcry_infinite_power),
            "SapBase" => out.push(s.sap_base),
            "EnemySapEffect" => out.push(s.enemy_sap_effect),
            "SkillAuraEffectOnSelf" => out.push(s.own_aura_effect_on_self),
            "ShockMax" => out.push(s.shock_max),
            "ShockOverride" => out.push(s.shock_override),
            "ShockBase" => out.push(s.shock_base),
            "ShockMinimum" => out.push(s.shock_minimum),
            "IronWill" => out.push(s.iron_will),
            "EnemyShockEffect" | "EnemyShockMagnitude" => out.push(s.enemy_shock_effect),
            "Enemy:HasMalediction" => out.push(s.enemy_malediction),
            "Enemy:HasMaddeningPresence" => out.push(s.enemy_maddening_presence),
            "ChillEffectLessDamageDealt" => out.push(s.chill_less_damage_dealt),
            "MinimumFortification" => out.push(s.min_fortification),
            "MaxBoostedUptimeRatio" => out.push(s.max_boosted_uptime),
            "Multiplier:AncestralBoostEffect" => out.push(s.ancestral_boost_effect),
            "AncestralBoostDamage" => out.push(s.ancestral_boost_damage),
            "AncestralEmpowerment" => out.push(s.ancestral_empowerment),
            "AncestralBoostRate" => out.push(s.ancestral_boost_rate),
            "FistOfWarCooldown" => out.push(s.fist_of_war_cooldown),
            "MinPhysicalDamage" => out.push(s.min_phys_damage),
            "MaxPhysicalDamage" => out.push(s.max_phys_damage),
            "TripleDamageChance" => out.push(s.triple_damage_chance),
            "TripleDamageChanceOnCrit" => out.push(s.triple_damage_on_crit),
            "DoubleDamageChanceOnCrit" => out.push(s.double_damage_on_crit),
            "MaximumValour" => out.push(s.maximum_valour),
            "AdditionalCooldownUses" => out.push(s.additional_cooldown_uses),
            "ExtraExertedAttacks" => out.push(s.extra_exerted_attacks),
            "FireAreaSkillsAreDetonators" => out.push(s.fire_areas_detonate),
            "Multiplier:ConsumedFrenzyChargeEffect" => out.push(s.consumed_frenzy_charge_effect),
            "Multiplier:ConsumedPowerChargeEffect" => out.push(s.consumed_power_charge_effect),
            "AttackCritIsEqualToParentMainHand" => out.push(s.attack_crit_from_summoner),
            "MaxLifeLeechRate" => out.push(s.max_life_leech_rate),
            "MaxLifeLeechRatePercent" => out.push(s.max_life_leech_rate_pct),
            "TotalAttr" => out.push(s.total_attr),
            "ManaReservationPercentForced" => out.push(s.mana_reservation_forced),
            "Enemy:LightningMin" => out.push(s.enemy_added_lightning_min),
            "Enemy:LightningMax" => out.push(s.enemy_added_lightning_max),
            "Enemy:ColdMin" => out.push(s.enemy_added_cold_min),
            "Enemy:ColdMax" => out.push(s.enemy_added_cold_max),
            "Enemy:FireMin" => out.push(s.enemy_added_fire_min),
            "Enemy:FireMax" => out.push(s.enemy_added_fire_max),
            "Enemy:ChaosMin" => out.push(s.enemy_added_chaos_min),
            "Enemy:ChaosMax" => out.push(s.enemy_added_chaos_max),
            "WardBypassBelowPercent" => out.push(s.ward_bypass_below),
            "MinionLifeAppliesToPlayer" => out.push(s.minion_life_applies_to_player),
            "ImprovedMinionLifeAppliesToPlayer" => out.push(s.improved_minion_life_applies_to_player),
            "SharedElementalResistMax" => out.push(s.shared_elemental_resist_max),
            "TotemPlacementSpeed" => out.push(s.totem_placement_speed),
            "GlobalAttributeRequirements" => out.push(s.attribute_requirements),
            "GlobalItemAttributeRequirements" => out.push(s.item_attribute_requirements),
            "DamageTakenWhenHit" => out.push(s.hit_damage_taken),
            "IntimidateEffect" => out.push(s.intimidate_effect),
            "DeflectChance" => out.push(s.stat_deflect_chance),
            "Reserved" => out.push(s.reserved),
            "Enemy:PoiseThreshold" => out.push(s.enemy_poise_threshold),
            "Enemy:FreezeBuildup" => out.push(s.enemy_freeze_buildup),
            "Enemy:ImmobilisationBuildup" => out.push(s.enemy_immobilisation_buildup),
            "GrantedRequirementStr" => out.push(s.granted_req_str),
            "GrantedRequirementDex" => out.push(s.granted_req_dex),
            "GrantedRequirementInt" => out.push(s.granted_req_int),
            "CooldownRecoveryFromTemporalis" => out.push(s.cooldown_from_temporalis),
            "TriggerChance" => out.push(s.trigger_chance),
            "LifeCostBase" => out.push(s.life_cost_base),
            "RepeatsPerSeal" => out.push(s.repeats_per_seal),
            "ProjectilesAddRepeats" => out.push(s.projectiles_add_repeats),
            "TwoAdditionalProjectilesChance" => out.push(s.two_projectiles_chance),
            "SurpassingProjectileChance" => out.push(s.surpassing_projectile_chance),
            "FireGroundBoostChance" => out.push(s.fire_ground_boost_chance),
            "ColdGroundBoostChance" => out.push(s.cold_ground_boost_chance),
            "LightningGroundBoostChance" => out.push(s.lightning_ground_boost_chance),
            "LifeFlaskRecovery" => out.push(s.life_flask_recovery),
            "SkillDamageIncreasedPerRedSupport" => out.push(s.damage_per_red_support),
            "SkillSpeedIncreasedPerGreenSupport" => out.push(s.speed_per_green_support),
            "SkillCritChanceIncreasedPerBlueSupport" => out.push(s.crit_chance_per_blue_support),
            "Tribute" => out.push(s.tribute),
            "LightRadiusAppliesToIgniteMagnitude" => out.push(s.light_radius_applies_to_ignite),
            "LightRadiusAppliesToAccuracy" => out.push(s.light_radius_applies_to_accuracy),
            "LightRadiusAppliesToLifeRegen" => out.push(s.light_radius_applies_to_life_regen),
            "Enemy:TemporalChainsActionSpeed" => out.push(s.enemy_temporal_chains),
            "SlowMagnitude" => out.push(s.slow_magnitude),
            "Enemy:ActionSpeed" => out.push(s.enemy_action_speed),
            "Enemy:MovementSpeed" => out.push(s.enemy_movement_speed),
            "HitsInvertChaosResChance" => out.push(s.invert_chaos_res_chance),
            "RemnantsAffectAllies" => out.push(s.remnants_only_allies),
            "RemnantsAlsoAffectAllies" => out.push(s.remnants_reach_allies),
            "BreachFlameOnlyBlue" => out.push(s.breach_effect_blue),
            "BreachFlameOnlyRed" => out.push(s.breach_effect_red),
            "CannotGainSpiritFromEquipment" => out.push(s.no_gear_spirit),
            "AllAddedDamageAsCold" => out.push(s.added_damage_as_cold),
            "AllAddedDamageAsLightning" => out.push(s.added_damage_as_lightning),
            "MinimumRage" => out.push(s.minimum_rage),
            "ManaAppliesToShockEffect" => out.push(s.mana_applies_to_shock),
            "ImprovedManaAppliesToShockEffect" => out.push(s.mana_shock_share),
            "ChecksHighestDamage" => out.push(s.checks_highest_damage),
            "CastSpeedAppliesToTrapThrowingSpeed" => out.push(s.cast_speed_applies_to_traps),
            "SkillMineThrowingTime" => out.push(s.mine_throwing_time),
            "SkillTrapThrowingTime" => out.push(s.trap_throwing_time),
            "HaveTriggerBots" => out.push(s.have_trigger_bots),
            "SpellCastTimeAddedToCooldownIfTriggered" => out.push(s.cast_time_adds_cooldown),
            "IgnoreEnemyImpalePhysicalDamageReduction" => out.push(s.ignore_impale_reduction),
            "StrDex" | "StrInt" | "DexInt" => out.push(s.attribute_overlap),
            "All" => out.extend([s.attribute_overlap; 2]),
            "AdditionalProjectilesAddChainsInstead" => out.push(s.projectiles_become_chains),
            "CritChanceIncreasedByOvercappedLightningRes" => out.push(s.crit_by_overcapped_lightning),
            "Multiplier:GainedIntensity" => out.push(s.mult_gained_intensity),
            "SkillDecay" => out.push(s.skill_decay),
            "ChaosNotBypassEnergyShield" => out.push(s.chaos_not_bypass),
            "DealNoDamage" => out.push(s.deal_no_damage),
            "NoIntBonusToES" => out.push(s.no_int_bonus_to_es),
            "NoStrengthAttributeBonuses" => out.push(s.no_str_bonuses),
            "NoDexterityAttributeBonuses" => out.push(s.no_dex_bonuses),
            "NoIntelligenceAttributeBonuses" => out.push(s.no_int_bonuses),
            "AlwaysEvade" => out.push(s.always_evade),
            "ManaConvertToArmour" => out.push(s.mana_convert_to_armour),
            "PhysicalDamageTakenFromManaBeforeLife" => out.push(s.phys_taken_from_mana),
            "PowerChargesConvertToAbsorptionCharges" => out.push(s.power_to_absorption),
            "IgniteDurationBase" => out.push(s.ignite_duration_base),
            "HitsInvertFireResChance" => out.push(s.invert_fire_res_chance),
            "HitsInvertColdResChance" => out.push(s.invert_cold_res_chance),
            "HitsInvertLightningResChance" => out.push(s.invert_lightning_res_chance),
            "IgnoreEnemyPhysicalDamageReduction" => out.push(s.ignore_phys_reduction),
            "IgniteBurnSlower" => out.push(s.ignite_burn_slower),
            "Enemy:AlwaysCrit" => out.push(s.enemy_always_crit),
            "DisableSkill" => out.push(s.disable_skill),
            "EnableSkill" => out.push(s.enable_skill),
            "MovementSpeedFromEvasion" => out.push(s.speed_from_evasion),
            "EnergyShieldIncreasedByUncappedColdRes" => out.push(s.es_by_uncapped_cold),
            "EnergyShieldIncreasedByOvercappedColdRes" => out.push(s.es_by_overcapped_cold),
            "EnergyShieldIncreasedByChanceToBlockSpellDamage" => out.push(s.es_inc_by_spell_block),
            "EnergyShieldIncreasedByChaosResistance" => out.push(s.es_by_chaos),
            "ArmourIncreasedByUncappedFireRes" => out.push(s.armour_by_uncapped_fire),
            "EvasionRatingIncreasedByUncappedColdRes" => out.push(s.evasion_by_uncapped_cold),
            "EvasionRatingIncreasedByUncappedLightningRes" => out.push(s.evasion_by_uncapped_lightning),
            "EvasionRatingIncreasedByOvercappedLightningRes" => out.push(s.evasion_by_overcapped_lightning),
            "CannotHaveES" => out.push(s.no_es),
            "OnlySprintingModifiesMovementSpeed" => out.push(s.only_sprint_speed),
            "DealNoDamageOverTime" => out.push(s.deal_no_dot),
            "CritLuckyChance" => out.push(s.crit_lucky_chance),
            "EffectOfBonusesFromWand" => out.push(s.wand_bonus_effect),
            "HulkingFormCoin" => out.push(s.hulking_form),
            "EnemyPhysicalUnluckyDamageChance" => out.push(s.enemy_unlucky_phys),
            "EnemyLightningUnluckyDamageChance" => out.push(s.enemy_unlucky_lightning),
            "EnemyColdUnluckyDamageChance" => out.push(s.enemy_unlucky_cold),
            "EnemyFireUnluckyDamageChance" => out.push(s.enemy_unlucky_fire),
            "EnemyChaosUnluckyDamageChance" => out.push(s.enemy_unlucky_chaos),
            "ZealotsOath" => out.push(s.zealots_oath),
            "ArcaneSurgeAlsoLifeRegen" => out.push(s.arcane_surge_also_life_regen),
            "FlaskRecoveryRate" => out.push(s.flask_recovery_rate),
            "FlaskLifeRecoveryRate" => out.push(s.flask_life_recovery_rate),
            "FlaskManaRecoveryRate" => out.push(s.flask_mana_recovery_rate),
            "FlaskLifeRecoveryLowLife" => out.push(s.flask_life_recovery_low_life),
            "LifeFlaskEffectNotRemoved" => out.push(s.life_flask_not_removed),
            "ManaFlaskEffectNotRemoved" => out.push(s.mana_flask_not_removed),
            "LifeFlaskRecoveryNotInstant" => out.push(s.life_flask_not_instant),
            "LifeFlaskInstantRecovery" => out.push(s.life_flask_instant),
            "ManaFlaskInstantRecovery" => out.push(s.mana_flask_instant),
            "NonUniqueLifeFlasksConstant" => out.push(s.life_flasks_constant),
            "LifeFlaskAppliesToEnergyShield" => out.push(s.life_flask_to_es),
            "LifeFlaskDoesNotApply" => out.push(s.life_flask_not_life),
            "ManaFlaskAppliesToLife" => out.push(s.mana_flask_to_life),
            "LifeFlaskRecoveryAppliesToMana" => out.push(s.life_flask_pct_to_mana),
            "ManaFlaskRecoveryAppliesToLife" => out.push(s.mana_flask_pct_to_life),
            "NoManaRegen" => out.push(s.no_mana_regen),
            "NoEnergyShieldRegen" => out.push(s.no_es_regen),
            "CannotGainMana" => out.push(s.cannot_gain_mana),
            "CannotGainEnergyShield" => out.push(s.cannot_gain_es),
            "UnaffectedByManaRegen" => out.push(s.unaffected_by_mana_regen),
            "UnaffectedByEnergyShieldRegen" => out.push(s.unaffected_by_es_regen),
            "ManaRecoveryRate" => out.push(s.mana_recovery_rate),
            "EnergyShieldRecoveryRate" => out.push(s.es_recovery_rate),
            "ManaDegen" => out.push(s.mana_degen),
            "ManaDegenPercent" => out.push(s.mana_degen_pct),
            "ManaDegenPercentTincture" => out.push(s.mana_degen_pct_tincture),
            "EnergyShieldDegen" => out.push(s.es_degen),
            "EnergyShieldDegenPercent" => out.push(s.es_degen_pct),
            "ManaRecovery" => out.push(s.mana_recovery),
            "EnergyShieldRecovery" => out.push(s.es_recovery),
            "ManaRecoveryPerRegen" => out.push(s.mana_recovery_per_regen),
            "EnergyShieldRecoveryPerRegen" => out.push(s.es_recovery_per_regen),
            "OverflowManaRecovery" => out.push(s.overflow_mana_recovery),
            "OverflowEnergyShieldRecovery" => out.push(s.overflow_es_recovery),
            "ManaRegenToEnergyShieldRegen" => out.push(s.mana_regen_to_es_regen),
            "ManaRegenerationRecoversLife" => out.push(s.mana_regen_recovers_life),
            "ManaRegenerationRecoversEnergyShield" => out.push(s.mana_regen_recovers_es),
            "LifeRegenerationRecoversEnergyShield" => out.push(s.life_regen_recovers_es),
            "LifeRegenAppliesToEnergyShield" => out.push(s.life_regen_applies_to_es),
            "ArcaneSurgeLifeRegen" => out.push(s.arcane_surge_life_regen),
            "LifeRecoveryRate" => out.push(s.life_recovery_rate),
            "LifeDegen" => out.push(s.life_degen),
            "LifeDegenPercent" => out.push(s.life_degen_pct),
            "LifeDegenPercentTincture" => out.push(s.life_degen_pct_tincture),
            "LifeRecovery" => out.push(s.life_recovery),
            "NoLifeRegen" => out.push(s.no_life_regen),
            "CannotGainLife" => out.push(s.cannot_gain_life),
            "UnaffectedByLifeRegen" => out.push(s.unaffected_by_life_regen),
            "LifeRecoveryPerRegen" => out.push(s.life_recovery_per_regen),
            "LifeRegenToEnergyShieldRegen" => out.push(s.life_regen_to_es_regen),
            "ManaRegenToLifeRegen" => out.push(s.mana_regen_to_life_regen),
            "OverflowLifeRecovery" => out.push(s.overflow_life_recovery),
            "ChaosDamageUsesHighestResistance" => out.push(s.chaos_uses_highest_res),
            "ChaosDamageUsesLowestResistance" => out.push(s.chaos_uses_lowest_res),
            "Multiplier:RageSacrificed" => out.push(s.rage_sacrificed),
            "ManaCostNoMult" => out.push(s.mana_cost_no_mult),
            "LifeCostNoMult" => out.push(s.life_cost_no_mult),
            "HasNoCost" => out.push(s.has_no_cost),
            "CostESInsteadOfManaOrLife" => out.push(s.cost_es_instead),
            "AccuracyPenalty" => out.push(s.accuracy_penalty),
            "NoAccuracyDistancePenalty" => out.push(s.no_accuracy_distance_penalty),
            "Shadowcloak" => out.push(s.shadowcloak),
            "Condition:CanArmourBreakBelowZero" => out.push(s.arm_break_below_zero),
            "Condition:NoInherentManaRegen" => out.push(s.no_inherent_mana_regen),
            "ArmourWithEvasion" => out.push(s.armour_with_evasion),
            "EnergyShieldToWard" => out.push(s.es_to_ward),
            "ConvertBodyArmourArmourEvasionToWard" => out.push(s.body_defences_to_ward),
            "BodyArmourArmourEvasionToWardPercent" => out.push(s.body_defences_to_ward_percent),
            "GainNoArmourFromBody Armour" => out.push(s.no_body_armour_rating),
            "SpellSuppressionAppliesToAilmentAvoidancePercent" => out.push(s.suppression_avoid_share),
            "SpellSuppressionAppliesToChanceToDefendWithArmour" => out.push(s.suppression_defends),
            "SpellSuppressionAppliesToChanceToDefendWithArmourPercent" => out.push(s.suppression_defends_share),
            "SpellSuppressionAppliesToChanceToDefendWithArmourPercentArmour" => out.push(s.suppression_defends_armour),
            "ArmourDoesNotApplyToPhysicalDamageTaken" => out.push(s.armour_skips_phys),
            "ConvertSpellSuppressionToSpellDodge" => out.push(s.suppression_to_dodge),
            "EnemyCannotPenFireResistance" => out.push(s.no_fire_pen),
            "EnemyCannotPenColdResistance" => out.push(s.no_cold_pen),
            "EnemyCannotPenLightningResistance" => out.push(s.no_lightning_pen),
            "SelfIgnoreLightningResistance" => out.push(s.lightning_res_ignored),
            "PhysicalAegisValue" => out.push(s.phys_aegis_value),
            "FireAegisValue" => out.push(s.fire_aegis_value),
            "ColdAegisValue" => out.push(s.cold_aegis_value),
            "LightningAegisValue" => out.push(s.lightning_aegis_value),
            "ArmourESRecoveryCap" => out.push(s.armour_caps_es),
            "EvasionESRecoveryCap" => out.push(s.evasion_caps_es),
            "UnblockedDamageDoesBypassES" => out.push(s.unblocked_bypasses_es),
            "SelfAurasOnlyAffectYou" => out.push(s.self_auras_only_you),
            "SelfAurasCannotAffectAllies" => out.push(s.self_auras_not_allies),
            "SelfAurasAffectYouAndLinkedTarget" => out.push(s.self_auras_linked_only),
            "Enemy:NeverCrit" => out.push(s.enemy_never_crit),
            "CrabBarriersMax" => out.push(s.crab_barriers_max),
            "AurasAffectEnemies" => out.push(s.auras_affect_enemies),
            "WardFromShield" => out.push(s.ward_from_shield),
            "AvoidShock" => out.push(s.avoid_shock),
            "AvoidScorch" => out.push(s.avoid_scorch),
            "ShockImmune" => out.push(s.shock_immune),
            "ScorchImmune" => out.push(s.scorch_immune),
            "ElementalAilmentImmune" => out.push(s.elemental_ailment_immune),
            "SelfShockEffect" => out.push(s.self_shock_effect),
            "SelfScorchEffect" => out.push(s.self_scorch_effect),
            "ShockAvoidAppliesToElementalAilments" => out.push(s.shock_avoid_is_shared),
            "BlockChanceIsUnlucky" => out.push(s.block_unlucky),
            "SpellBlockChanceIsLucky" => out.push(s.spell_block_lucky),
            "SpellBlockChanceIsUnlucky" => out.push(s.spell_block_unlucky),
            "MaxSpellBlockIfNotBlockedRecently" => out.push(s.max_spell_block_if_not_blocked),
            "Enemy:PhysicalDamageConvertToLightning" => out.push(s.enemy_phys_convert_to_lightning),
            "Enemy:PhysicalDamageConvertToCold" => out.push(s.enemy_phys_convert_to_cold),
            "Enemy:PhysicalDamageConvertToFire" => out.push(s.enemy_phys_convert_to_fire),
            "Enemy:PhysicalDamageConvertToChaos" => out.push(s.enemy_phys_convert_to_chaos),
            "EvadeChanceMax" => out.push(s.evade_chance_cap),
            "PhysicalDamageReductionMax" => out.push(s.phys_reduction_cap),
            "Enemy:DamageGainAsLightning" => out.push(s.enemy_gain_as_lightning),
            "Enemy:DamageGainAsCold" => out.push(s.enemy_gain_as_cold),
            "Enemy:DamageGainAsFire" => out.push(s.enemy_gain_as_fire),
            "Enemy:DamageGainAsChaos" => out.push(s.enemy_gain_as_chaos),
            "Enemy:PhysicalDamageGainAsLightning" => out.push(s.enemy_phys_gain_as_lightning),
            "Enemy:PhysicalDamageGainAsCold" => out.push(s.enemy_phys_gain_as_cold),
            "Enemy:PhysicalDamageGainAsFire" => out.push(s.enemy_phys_gain_as_fire),
            "Enemy:PhysicalDamageGainAsChaos" => out.push(s.enemy_phys_gain_as_chaos),
            "Enemy:PhysicalMin" => out.push(s.enemy_added_phys_min),
            "Enemy:PhysicalMax" => out.push(s.enemy_added_phys_max),
            "EnemyUnluckyCrit" => out.push(s.enemy_crit_unlucky),
            "Enemy:CritMultiplier" => out.push(s.enemy_crit_bonus),
            "DeflectIsLucky" => out.push(s.deflect_lucky),
            "AlwaysDeflect" => out.push(s.always_deflect),
            "DeflectEffectAgainstCrits" => out.push(s.deflect_effect_vs_crits),
            "UnluckyEvade" => out.push(s.evade_unlucky),
            "ArmourGainAsDeflection" => out.push(s.deflection_from_armour_pct),
            "SharedElementalResist" => out.push(s.shared_elemental_resist),
            "ArmourConvertToEvasion" => out.push(s.armour_convert_to_evasion),
            "EvasionConvertToArmour" => out.push(s.evasion_convert_to_armour),
            "LifeConvertToArmour" => out.push(s.life_convert_to_armour),
            "VampiricBoostRate" => out.push(s.vampiric_boost_rate),
            "HolyflameBoostRate" => out.push(s.holyflame_boost_rate),
            "Multiplier:ExtraConsumablePowerCharges" => out.push(s.extra_consumable_power_charges),
            "BlindEffectReversed" => out.push(s.blind_effect_reversed),
            "IgnoreBlindHitChance" => out.push(s.ignore_blind_hit_chance),
            "UnaffectedByBlind" => out.push(s.unaffected_by_blind),
            "BlindEffect" => out.push(s.blind_effect),
            "IgniteToChaos" => out.push(s.ignite_to_chaos),
            "BleedToFire" => out.push(s.bleed_to_fire),
            "AbyssalWastingEffect" => out.push(s.abyssal_wasting_effect),
            "AbyssalScaled:Enemy:FireResist" => out.push(s.abyssal_fire_resist),
            "AbyssalScaled:Enemy:ColdResist" => out.push(s.abyssal_cold_resist),
            "AbyssalScaled:Enemy:LightningResist" => out.push(s.abyssal_lightning_resist),
            "BleedDurationBase" => out.push(s.bleed_duration_base),
            "CanPoison" => out.push(s.can_poison),
            "CanBleed" => out.push(s.can_bleed),
            "LightningCanBleed" => out.push(s.lightning_can_bleed),
            "ColdCanBleed" => out.push(s.cold_can_bleed),
            "FireCanBleed" => out.push(s.fire_can_bleed),
            "ChaosCanBleed" => out.push(s.chaos_can_bleed),
            "HazardRearmChance" => out.push(s.hazard_rearm_chance),
            "CanCreateHazards" => out.push(s.can_create_hazards),
            "BlockChancePerTenPercentMana" => out.push(s.block_per_ten_pct_mana),
            "ManaHeldPercent" => out.push(s.mana_held_percent),
            "MaxBlockIfNotBlockedRecently" => out.push(s.max_block_if_not_blocked),
            "Enemy:Condition:Crushed" => out.push(s.enemy_crushed),
            "Condition:RageSpellDamage" => out.push(s.rage_spell_damage),
            "UseFacebreakerItemDamage" => out.push(s.use_facebreaker_damage),
            "FacebreakerPhysicalMin" => out.push(s.facebreaker_phys_min),
            "FacebreakerPhysicalMax" => out.push(s.facebreaker_phys_max),
            "FacebreakerFireMin" => out.push(s.facebreaker_fire_min),
            "FacebreakerFireMax" => out.push(s.facebreaker_fire_max),
            "Enemy:LifeReservationPercent" => out.push(s.enemy_life_reserved),
            "CannotUseCharms" => out.push(s.cannot_use_charms),
            "Enemy:IgnoreArmour" => out.push(s.enemy_ignored_armour),
            "Enemy:Armour" => out.push(s.enemy_armour),
            "PartialIgnoreEnemyPhysicalDamageReduction" => out.push(s.partial_ignore_phys_reduction),
            "ChanceToIgnoreEnemyArmour" => out.push(s.ignore_armour_chance),
            "AncestralCallCooldown" => out.push(s.ancestral_call_cooldown),
            "EverySecondStrikeBoosted" => out.push(s.every_second_strike_boosted),
            "PhysicalHeavyStunBuildup" => out.push(s.physical_stun_buildup),
            "EnemyImmobilisationBuildup" => out.push(s.immobilisation_buildup),
            "EnemyStunDuration" => out.push(s.enemy_stun_duration),
            "DoubleEnemyStunDurationChance" => out.push(s.double_enemy_stun_duration),
            "CrushingBlows" => out.push(s.crushing_blows),
            "AncestralBoostOnHeavyStun" => out.push(s.boost_on_heavy_stun),
            "Enemy:EnemyStunThreshold" => out.push(s.enemy_stun_threshold),
            "CannotHeavyStun" => out.push(s.cannot_heavy_stun),
            "CanCull" => out.push(s.can_cull),
            "CritCanCull" => out.push(s.crit_can_cull),
            "EnemyPoisonStacks" => out.push(s.enemy_poison_stacks),
            "Enemy:BleedExpireRate" => out.push(s.enemy_bleed_expire_rate),
            "Multiplier:BoltsReloadedPastFourSeconds" => out.push(s.bolts_past_four_seconds),
            "Multiplier:BoltsReloadedPastEightSeconds" => out.push(s.bolts_past_eight_seconds),
            "Condition:UnholyMight" => out.push(s.unholy_might_flag),
            "TotalAttackTime" => out.push(s.total_attack_time),
            "HasSeals" => out.push(s.has_seals),
            "DamageSeal" => out.push(s.damage_seal),
            "SealCount" => out.push(s.seal_count),
            "SealGainFrequency" => out.push(s.seal_gain_frequency),
            "SealGainInterval" => out.push(s.seal_gain_interval),
            "SealRepeatPenalty" => out.push(s.seal_repeat_penalty),
            "UseMaxUnleash" => out.push(s.use_max_unleash),
            "IgnoreNonNegativeEleRes" => out.push(s.ignore_non_negative_ele_res),
            "CannotElePenIgnore" => out.push(s.cannot_ele_pen_ignore),
            "GrenadeActivateTwice" => out.push(s.grenade_activate_twice),
            "UnleashRepeats" => out.push(s.unleash_repeats),
            "UnleashCastTimeCooldown" => out.push(s.unleash_cast_time_cooldown),
            "ElementalPenetrationMinimum" => out.push(s.elemental_penetration_minimum),
            "ExtraEmpoweredAttacks" => out.push(s.extra_empowered_attacks),
            "CountedWarcryPower" => out.push(s.counted_warcry_power),
            "MinimumWarcryPower" => out.push(s.minimum_warcry_power),
            "EmpowermentNotCountedChance" => out.push(s.empowerment_not_counted),
            "InstantWarcry" => out.push(s.instant_warcry),
            "ManaReservationEfficiency" => out.push(s.reservation_efficiency),
            "LifeReservationEfficiency" => out.push(s.life_reservation_efficiency),
            "ReservationEfficiency" => out.push(s.generic_reservation_efficiency),
            "ExtraLifeReserved" => out.push(s.extra_life_reserved),
            "ExtraManaReserved" => out.push(s.extra_mana_reserved),
            "LifeLossPrevented" => out.push(s.life_loss_prevented),
            "LifeLossBelowHalfPrevented" => out.push(s.life_loss_below_half_prevented),
            "EternalLife" => out.push(s.eternal_life),
            "PhysicalEnergyShieldBypass" => out.push(s.es_bypass),
            "LightningEnergyShieldBypass" => out.push(s.elemental_es_bypass[0]),
            "ColdEnergyShieldBypass" => out.push(s.elemental_es_bypass[1]),
            "FireEnergyShieldBypass" => out.push(s.elemental_es_bypass[2]),
            "ChaosEnergyShieldBypass" => out.push(s.chaos_es_bypass),
            "ChaosNotDoubleESDamage" => out.push(s.chaos_not_double_es),
            "BloodMagicReserved" => out.push(s.blood_magic_reserved),
            "DamageInsteadReservesLife" => out.push(s.damage_reserves_life),
            "DotMultiplier" => out.push(s.dot_multiplier),
            "FireDotMultiplier" => out.push(s.fire_dot_multiplier),
            "ColdDotMultiplier" => out.push(s.cold_dot_multiplier),
            "ChaosDotMultiplier" => out.push(s.chaos_dot_multiplier),
            "PhysicalDotMultiplier" => out.push(s.phys_dot_multiplier),
            "EffectOfBonusesFromRings" => out.push(s.ring_bonus_effect),
            "EffectOfBonusesFromRing 1" => out.push(s.each_ring_bonus_effect[0]),
            "EffectOfBonusesFromRing 2" => out.push(s.each_ring_bonus_effect[1]),
            "EffectOfBonusesFromRing 3" => out.push(s.each_ring_bonus_effect[2]),
            "EmptyCharms" => out.push(s.empty_charms),
            "EffectOfBonusesFromAmulet" => out.push(s.amulet_bonus_effect),
            "EffectOfBonusesFromQuiver" => out.push(s.quiver_bonus_effect),
            "FlaskEffect" => out.push(s.flask_effect),
            "FlaskDuration" => out.push(s.flask_duration),
            "FlaskLifeRecovery" => out.push(s.flask_life_recovery),
            "FlaskManaRecovery" => out.push(s.flask_mana_recovery),
            "FlaskChargesGained" => out.push(s.flask_charges_gained),
            "AuraEffect" => out.push(s.aura_effect),
            "BuffEffect" => out.push(s.buff_effect),
            "BuffEffectOnSelf" | "BuffEffectOnPlayer" => out.push(s.buff_effect_on_self),
            "Magnitude" => out.push(s.skill_magnitude),
            "DebuffEffect" => out.push(s.debuff_effect),
            "InevitableCriticalHits" => out.push(s.inevitable_crits),
            "LowLifePercentage" => out.push(s.low_life_percentage),
            "LowManaPercentage" => out.push(s.low_mana_percentage),
            "SurroundedMinimum" => out.push(s.surrounded_minimum),
            "EvasionOnAllArmourItems" => out.push(s.evasion_on_all),
            "ArmourOnAllArmourItems" => out.push(s.armour_on_all),
            "EnergyShieldOnAllArmourItems" => out.push(s.es_on_all),
            "LifeReservePercentPerSpirit" => out.push(s.life_reserve_per_spirit),
            "ExtraExposure" => out.push(s.extra_exposure),
            "FireExposureEffect" => out.push(s.fire_exposure_effect),
            "FireExposureChance" => out.push(s.exposure_chances[0]),
            "ColdExposureChance" => out.push(s.exposure_chances[1]),
            "LightningExposureChance" => out.push(s.exposure_chances[2]),
            "ColdExposureEffect" => out.push(s.cold_exposure_effect),
            "LightningExposureEffect" => out.push(s.lightning_exposure_effect),
            "WarcryPower" => out.push(s.warcry_power),
            "BreachFlameEffectDoubled" => out.push(s.breach_effect_doubled),
            "CurseEffect" | "Enemy:CurseEffectOnSelf" => out.push(s.curse_effect),
            "ExposureEffect" => out.push(s.exposure_effect),
            "EnemyCurseLimit" => out.push(s.curse_limit),
            "ManaCost" => out.push(s.mana_cost),
            "Condition:ArcaneSurge" => out.push(s.arcane_surge_flag),
            "EnemyIgniteChance" | "IgniteChance" => out.push(s.ignite_chance),
            "EnemyShockChance" | "ShockChance" => out.push(s.shock_chance),
            "EnemyFreezeBuildup" => out.push(s.freeze_buildup),
            "EnemyHeavyStunBuildup" => out.push(s.stun_buildup),
            "EnergyGenerated" => out.push(s.energy_generated),
            "EnergyGeneratedFromSkill" => out.push(s.energy_generated_from_skill),
            "EnergyRefundChance" => out.push(s.energy_refund_chance),
            "EnergyConsumeHalfChance" => out.push(s.energy_consume_half_chance),
            "DodgeRollDistance" => out.push(s.dodge_roll_distance),
            "DodgeRollSpeed" => out.push(s.dodge_roll_speed),
            "DodgeRollTime" => out.push(s.dodge_roll_time),
            "MaximumEnergy" => out.push(s.maximum_energy),
            "TotalCastTime" => out.push(s.total_cast_time),
            "EnemyFreezeDuration" => out.push(s.freeze_duration),
            "CannotFreeze" => out.push(s.cannot_freeze),
            "CannotShock" => out.push(s.cannot_shock),
            "AllDamageContributesToElementalAilments" => out.push(s.all_damage_elemental_ailments),
            "BleedChance" => out.push(s.bleed_chance),
            "PoisonChance" => out.push(s.poison_chance),
            "DoubleDamageChance" => out.push(s.double_damage_chance),
            "RepeatCount" => out.push(s.repeat_count),
            "RepeatOneDamage" => out.push(s.repeat_one_dmg),
            "RepeatTwoDamage" => out.push(s.repeat_two_dmg),
            "RepeatThreeDamage" => out.push(s.repeat_three_dmg),
            "Condition:HitChanceCanExceed100" => out.push(s.hit_chance_can_exceed_100),
            "RevealsWeaknesses" => out.push(s.reveals_weaknesses),
            "WeaponAccuracyAsPhysicalDamage" => out.push(s.weapon_acc_as_phys_pct),
            "SpellEchoChance" => out.push(s.spell_echo_chance),
            "RepeatChance" => out.push(s.repeat_chance),
            "GuaranteedRepeats" => out.push(s.guaranteed_repeats),
            "ReadyStanceEchoChance" => out.push(s.ready_stance_echo_chance),
            "DamageGainIsOnlyCold" => out.push(s.damage_gain_is_only_cold),
            "HitRate" => out.push(s.hit_rate),
            "ImpaleChance" => out.push(s.impale_chance),
            "ImpaleEffect" => out.push(s.impale_effect),
            "ImpaleEffectOnBleed" => out.push(s.impale_effect_on_bleed),
            "ImpaleStacksMax" => out.push(s.impale_stacks_max),
            "ImpaleAdditionalDurationChance" => out.push(s.impale_extra_duration_chance),
            "EnemyImpalePhysicalDamageReduction" => out.push(s.enemy_impale_phys_reduction),
            "CullPercent" => out.push(s.cull_percent),
            "TinctureEffect" => out.push(s.tincture_effect),
            "ExertIncrease" => out.push(s.exert_increase),
            "ExertAttackIncrease" => out.push(s.exert_attack_increase),
            "OverexertionExertAverageIncrease" => out.push(s.overexertion_more),
            "EchoesExertAverageIncrease" => out.push(s.echoes_exert_more),
            "FistOfWarDamageMultiplier" => out.push(s.fist_of_war_more),
            "AilmentChance" => out.extend([s.bleed_chance, s.poison_chance, s.ignite_chance, s.shock_chance]),
            "AilmentMagnitude" | "AilmentEffect" => out.push(s.ailment_magnitude),
            "AilmentDuration" | "EnemyAilmentDuration" => out.push(s.ailment_duration),
            "DamagingAilmentDuration" => out.extend([s.bleed_duration, s.poison_duration, s.ignite_duration]),
            "PoisonStacks" | "PoisonStacksMax" | "MaximumPoisons" => {
                out.push(s.poison_stacks_max)
            }
            "WitherEffect" | "WitheredEffect" => out.push(s.wither_effect),
            "CountAsMaxPowerCharges" => out.push(s.count_max_power_charges),
            "CountAsMaxFrenzyCharges" => out.push(s.count_max_frenzy_charges),
            "CountAsMaxEnduranceCharges" => out.push(s.count_max_endurance_charges),
            "EnduranceChargesMaxEqualToFrenzy" => out.push(s.max_end_eq_frenzy),
            "FrenzyChargesMaxEqualToPower" => out.push(s.max_frenzy_eq_power),
            "MaximumRage" => out.push(s.rage_max),
            "RageEffect" => out.push(s.rage_effect),
            "ArcaneSurgeEffect" => out.push(s.arcane_surge_effect),
            "ArcaneSurgeDamage" => out.push(s.arcane_surge_damage),
            "ArcaneSurgeCastSpeed" => out.push(s.arcane_surge_cast_speed),
            "ArcaneSurgeManaRegen" => out.push(s.arcane_surge_mana_regen),
            "ArcaneSurgeCastSpeedToMovementSpeed" => out.push(s.arcane_surge_moves),
            "FlaskEffectToArcaneSurgeEffect" => out.push(s.flask_effect_to_arcane_surge),
            "CurseEffectOnSelf" => out.push(s.curse_effect_on_self),
            "AvoidCurse" => out.push(s.avoid_curse),
            "CurseImmune" => out.push(s.curse_immune),
            "EnergyBladeMinLightning" => out.push(s.energy_blade_min),
            "EnergyBladeMaxLightning" => out.push(s.energy_blade_max),
            "EnergyBladeDamage" => out.push(s.energy_blade_damage),
            "PowerChargesMax" => out.push(s.power_charges_max),
            "FrenzyChargesMax" => out.push(s.frenzy_charges_max),
            "EnduranceChargesMax" => out.push(s.endurance_charges_max),
            "PowerChargesMin" => out.push(s.power_charges_min),
            "FrenzyChargesMin" => out.push(s.frenzy_charges_min),
            "EnduranceChargesMin" => out.push(s.endurance_charges_min),
            "ArmourOnBody Armour" | "ArmourOnBodyArmour" => out.push(s.armour_on_body),
            "EvasionOnBody Armour" | "EvasionOnBodyArmour" => out.push(s.evasion_on_body),
            "ArmourAndEvasionOnBody Armour" => out.push(s.armour_and_evasion_on_body),
            "EnergyShieldOnBody Armour" | "EnergyShieldOnBodyArmour" => out.push(s.es_on_body),
            "ArmourOnHelmet" => out.push(s.armour_on_helmet),
            "LowestOfArmourAndEvasionOnHelmet" => out.push(s.lowest_defence_on_helmet),
            "LowestOfArmourAndEvasionOnBoots" => out.push(s.lowest_defence_on_boots),
            "EvasionOnHelmet" => out.push(s.evasion_on_helmet),
            "EnergyShieldOnHelmet" => out.push(s.es_on_helmet),
            "ArmourOnGloves" => out.push(s.armour_on_gloves),
            "EvasionOnGloves" => out.push(s.evasion_on_gloves),
            "EnergyShieldOnGloves" => out.push(s.es_on_gloves),
            "ArmourOnBoots" => out.push(s.armour_on_boots),
            "EvasionOnBoots" => out.push(s.evasion_on_boots),
            "EnergyShieldOnBoots" => out.push(s.es_on_boots),
            "ArmourOnShield" | "ArmourOnWeapon 2" => out.push(s.armour_on_shield),
            "EvasionOnShield" | "EvasionOnWeapon 2" => out.push(s.evasion_on_shield),
            "EnergyShieldOnShield" | "EnergyShieldOnWeapon 2" => out.push(s.es_on_shield),
            "LightningLuckyHitsChance" => out.push(s.lucky_lightning_chance),
            "LuckyHitsChance" => out.push(s.lucky_hits_chance),
            "CritChanceIsLucky" | "CritChanceLucky" => out.push(s.crit_is_lucky),
            "SpellCritChanceIsLucky" => out.push(s.spell_crit_is_lucky),
            "BifurcateCrit" => out.push(s.bifurcate_crit),
            "CompanionDamage" => out.push(s.companion_damage),
            "CompanionDamageAppliesToPlayer" => out.push(s.companion_damage_applies_to_player),
            "UmbralWell" => out.push(s.umbral_well),
            "UmbralWellBuffValue" => out.push(s.umbral_well_buff),
            "PlagueBearerMaxDamage" => out.push(s.plague_bearer_capacity),
            "PlagueBearerStorageRate" => out.push(s.plague_bearer_storage_rate),
            "ManaCurrent" => out.push(s.mana_current),
            "MinionDamageAppliesToPlayer" => out.push(s.minion_dmg_applies_to_player),
            "ChaosInoculation" => out.push(s.chaos_inoculation),
            "BloodMagic" => out.push(s.blood_magic),
            "MindOverMatter" => out.push(s.mind_over_matter),
            "EldritchBattery" | "EnergyShieldProtectsMana" => out.push(s.eldritch_battery),
            "IronReflexes" => out.push(s.iron_reflexes),
            "ResoluteTechnique" => out.push(s.resolute_technique),
            "NeverCrit" => out.push(s.never_crit),
            "ElementalOverload" => out.push(s.elemental_overload),
            "GlancingBlows" => out.push(s.glancing_blows),
            "OneHandWeaponDamageAppliesToSpells" => out.push(s.spellblade_pct),
            "PoisonFaster" | "DamagingAilmentsDealDamageFaster" => out.push(s.poison_faster),
            "Acrobatics" => out.push(s.acrobatics),
            "CanUseBonded" => out.push(s.can_use_bonded),
            "NoStrBonusToLife" => out.push(s.no_str_bonus_to_life),
            "NoIntBonusToMana" => out.push(s.no_int_bonus_to_mana),
            "NoAttributeBonuses" => out.push(s.no_attribute_bonuses),
            "BlockChanceMax" => out.push(s.block_chance_max),
            "SpellBlockChanceMax" => out.push(s.spell_block_chance_max),
            "BlockChanceIsLucky" => out.push(s.block_is_lucky),
            "LifeOnBlock" => out.push(s.life_on_block),
            "EnergyShieldOnBlock" => out.push(s.es_on_block),
            "ReloadSpeed" => out.push(s.reload_speed),
            "DecayInflicted" => out.push(s.decay_inflicted),
            "DecayInflictedPerSecond" => out.push(s.decay_inflicted_per_second),
            "CrossbowBoltCount" => out.push(s.crossbow_bolt_count),
            "BleedDamage" => out.push(s.bleed_damage),
            "IgniteDamage" => out.push(s.ignite_damage),
            "PoisonDamage" => out.push(s.poison_damage),
            "BurningDamage" => out.push(s.burning_damage),
            "BrandActivationFrequency" => out.push(s.brand_activation_freq),
            "RuthlessBlowHitMultiplier" => out.push(s.ruthless_hit_more),
            "RuthlessBlowAilmentMultiplier" => out.push(s.ruthless_ailment_more),
            "BleedFaster" => out.push(s.bleed_faster),
            "FarShot" => out.push(s.far_shot),
            "Omni" => out.push(s.omni),
            "Omniscience" => out.push(s.omni_enabled),
            "Onslaught" | "Condition:Onslaught" => out.push(s.onslaught_flag),
            "Condition:CanWither" => out.push(s.can_wither),
            "WitheredAddsChaosHitDamageTaken" => out.push(s.withered_adds_chaos_hit_taken),
            "WitheredAddsFireHitDamageTaken" => out.push(s.withered_adds_fire_hit_taken),
            "Enemy:DamageTaken" => out.push(s.enemy_damage_taken),
            "Enemy:PhysicalDamageTaken" => out.push(s.enemy_phys_taken),
            "Enemy:FireDamageTaken" => out.push(s.enemy_fire_taken),
            "Enemy:ColdDamageTaken" => out.push(s.enemy_cold_taken),
            "Enemy:LightningDamageTaken" => out.push(s.enemy_lightning_taken),
            "Enemy:ChaosDamageTaken" => out.push(s.enemy_chaos_taken),
            "Enemy:ElementalDamageTaken" => {
                out.extend([s.enemy_fire_taken, s.enemy_cold_taken, s.enemy_lightning_taken]);
            }
            "Enemy:ProjectileDamageTaken" => out.push(s.enemy_proj_taken),
            "Enemy:FireResist" => out.push(s.enemy_fire_resist),
            "Enemy:ColdResist" => out.push(s.enemy_cold_resist),
            "Enemy:LightningResist" => out.push(s.enemy_lightning_resist),
            "Enemy:ChaosResist" => out.push(s.enemy_chaos_resist),
            "Enemy:ElementalResist" => {
                out.extend([s.enemy_fire_resist, s.enemy_cold_resist, s.enemy_lightning_resist]);
            }
            other => {
                if let Some(aff) = s.affinity_stat(other).or_else(|| s.damage_shift_stat(other)) {
                    out.push(aff);
                } else if let Some(&(flag, _)) = self.condition_flags.get(other) {
                    out.push(flag);
                } else if let Some(&flag) = self.keystone_flags.get(other) {
                    out.push(flag);
                } else if let Some(tattoo) = other.strip_prefix("Multiplier:").filter(|var| var.starts_with("JourneyTattoo")) {
                    out.extend(self.named_multiplier(tattoo));
                } else if let Some(cap) = other.strip_prefix("Multiplier:").and_then(|var| self.multiplier_caps.get(var)) {
                    out.push(*cap);
                } else if other.ends_with("Limit") {
                    out.extend(self.named_multiplier(other));
                }
            }
        }
        out
    }

    pub fn parse_line(&self, raw: &str, source_id: u32) -> ParseResult {
        match self.finished {
            0 => self.read_whole(raw, source_id),
            finished => crate::memo::line(finished, raw, source_id, || self.read_whole(raw, source_id)),
        }
    }

    fn read_whole(&self, raw: &str, source_id: u32) -> ParseResult {
        let mut out = self.read_line(raw, source_id);
        if !self.notes.exact.is_empty() && raw.len() <= LONGEST_LINE {
            let noted = self.noted(raw, source_id);
            out.recognized |= !noted.is_empty();
            out.mods.extend(noted);
        }
        out
    }

    fn read_line(&self, raw: &str, source_id: u32) -> ParseResult {
        if raw.contains('\n') || raw.contains('\r') {
            let joined = raw.split_whitespace().collect::<Vec<_>>().join(" ");
            let whole = self.parse_single_line(&joined, source_id);
            if whole.recognized {
                return whole;
            }
            let mut combined = SmallVec::new();
            let mut any = false;
            for part in raw.lines() {
                let sub = self.parse_single_line(part, source_id);
                if sub.recognized {
                    any = true;
                    combined.extend(sub.mods);
                }
            }
            return ParseResult {
                mods: combined,
                recognized: any,
            };
        }
        let whole = self.parse_single_line(raw, source_id);
        if whole.recognized {
            return whole;
        }
        self.parse_skill_line(raw, source_id)
            .or_else(|| self.parse_without_to(raw, source_id))
            .or_else(|| self.parse_spectre_line(raw, source_id))
            .or_else(|| self.parse_tribute_line(raw, source_id))
            .or_else(|| self.parse_rolled_tag(raw, source_id))
            .unwrap_or(whole)
    }

    fn parse_tribute_line(&self, raw: &str, source_id: u32) -> Option<ParseResult> {
        let rest = raw.trim().strip_suffix(" Tribute")?;
        let stat = self.stats.tribute;
        let (base, tag) = if let Some((base, count)) = rest.rsplit_once(" if you have at least ") {
            (base, ModTag::StatThreshold { stat, threshold: count.parse().ok()?, upper: false })
        } else {
            let (base, div) = rest.rsplit_once(" per ")?;
            (base, ModTag::Multiplier { stat, div: div.parse().ok()?, limit: None })
        };
        let mut inner = self.parse_single_line(base, source_id);
        inner.mods.iter_mut().for_each(|m| m.tags.push(tag));
        (!inner.mods.is_empty()).then_some(inner)
    }

    /// PoB's cache holds these wordings for a few rolls only.
    fn parse_rolled_tag(&self, raw: &str, source_id: u32) -> Option<ParseResult> {
        let lower = raw.trim().to_ascii_lowercase();
        let (stat, ty, tags): (_, _, SmallVec<[ModTag; 2]>) = if let Some(rest) = lower.strip_prefix("recover ") {
            let percent = rest.strip_suffix("% of mana when you kill an enemy during effect")?.parse().ok()?;
            let mana = *self.resolve_pob_stat("Mana", None).first()?;
            let used = ModTag::Condition { id: self.conds.using_flask, neg: false };
            ("ManaOnKill", ModType::Base, smallvec::smallvec![ModTag::PercentStat { stat: mana, percent }, used])
        } else {
            let (amount, needed) = lower.strip_prefix("gain ")?.split_once(" rage when any life flask effect ends if you have at least ")?;
            amount.parse::<f64>().ok()?;
            let threshold = needed.strip_suffix(" strength")?.parse().ok()?;
            let needs = ModTag::StatThreshold { stat: self.stats.str_stat, threshold, upper: false };
            ("Condition:CanGainRage", ModType::Flag, smallvec::smallvec![needs])
        };
        let mut only = Modifier::new(*self.resolve_pob_stat(stat, None).first()?, ty, 1.0).with_source(source_id);
        only.tags = tags;
        Some(ParseResult { mods: smallvec::smallvec![only], recognized: true })
    }

    fn parse_spectre_line(&self, raw: &str, source_id: u32) -> Option<ParseResult> {
        let rest = raw.trim().strip_prefix("Spectres have ")?;
        let raised = self.parse_single_line(&format!("Raised Spectres have {rest}"), source_id);
        raised.recognized.then_some(raised)
    }

    fn parse_without_to(&self, raw: &str, source_id: u32) -> Option<ParseResult> {
        let (amount, rest) = raw.trim().split_once(' ')?;
        let flat = amount.starts_with(['+', '-']) && amount[1..].trim_end_matches('%').parse::<f64>().is_ok();
        if !flat || rest.to_ascii_lowercase().starts_with("to ") {
            return None;
        }
        let spelled = self.parse_single_line(&format!("{amount} to {rest}"), source_id);
        spelled.recognized.then_some(spelled)
    }

    fn parse_skill_line(&self, raw: &str, source_id: u32) -> Option<ParseResult> {
        let lower = raw.trim().to_ascii_lowercase();
        let (skill, rest) = lower.split_once(" deals ").or_else(|| lower.split_once(" has "))?;
        let id = self.cond_id(&format!("SkillName:{skill}"))?;
        let mut inner = self.parse_single_line(rest, source_id);
        if !inner.recognized {
            inner = self.parse_single_line(rest.strip_suffix(" with hits")?, source_id);
            inner.mods.iter_mut().for_each(|m| m.flags |= ModFlags::HIT);
        }
        inner.mods.iter_mut().for_each(|m| m.tags.insert(0, ModTag::Condition { id, neg: false }));
        inner.recognized.then_some(inner)
    }

    fn parse_single_line(&self, raw: &str, source_id: u32) -> ParseResult {
        let cleaned = raw.trim().trim_end_matches('.');
        if cleaned.is_empty() || cleaned.len() > LONGEST_LINE {
            return ParseResult {
                mods: SmallVec::new(),
                recognized: false,
            };
        }
        let lower = cleaned.to_ascii_lowercase();
        if let Some(cached) = self.exact.get(&lower) {
            let mut mods = SmallVec::with_capacity(cached.len());
            for m in cached {
                let mut copy = m.clone();
                copy.source_id = source_id;
                mods.push(copy);
            }
            return ParseResult {
                mods,
                recognized: true,
            };
        }

        let leading = (1..=MAX_LEADING_NUMBERS).find_map(|count| {
            let (key, values) = split_leading_numbers(&lower, count)?;
            Some((self.leading.get(&key)?, values))
        });
        if let Some((tmpls, values)) = leading {
            let mods = tmpls
                .iter()
                .map(|t| {
                    let value = t.value.read(&values).unwrap_or(0.0);
                    let mut m = Modifier::new(t.stat, t.ty, value)
                        .with_flags(t.flags, t.keyword_flags)
                        .with_source(source_id);
                    m.tags = t.tags.clone();
                    m
                })
                .collect();
            return ParseResult { mods, recognized: true };
        }

        for (prefix, enemy) in ENEMY_PRESENCE {
            let Some(rest) = lower.strip_prefix(prefix) else {
                continue;
            };
            let id = self.cond_id(enemy).unwrap_or(self.conds.enemy_rare_or_unique);
            let mut inner = self.parse_single_line(rest, source_id);
            if inner.recognized {
                for m in &mut inner.mods {
                    m.tags.insert(0, ModTag::Condition { id, neg: false });
                }
                return inner;
            }
        }

        // Try direct normalized template lookup before clause peeling (handles full ModCache templates).
        let (raw_norm, raw_nums) = normalize_numbers(&lower);
        if let Some(tmpls) = self.templates.get(&raw_norm) {
            let mut mods = SmallVec::new();
            for t in tmpls {
                let Some(val) = t.value.read(&raw_nums) else {
                    continue;
                };
                let mut m = Modifier::new(t.stat, t.ty, val)
                    .with_flags(t.flags, t.keyword_flags)
                    .with_source(source_id);
                for &tag in &t.tags {
                    m = m.with_tag(tag);
                }
                mods.push(m);
            }
            if !mods.is_empty() {
                return ParseResult {
                    mods,
                    recognized: true,
                };
            }
        }

        if let Some(rest) = shared_aura_effect(&lower) {
            let shared = self.parse_single_line(&rest, source_id);
            if shared.recognized {
                return shared;
            }
        }

        if self.inert.contains(&raw_norm) {
            return ParseResult {
                mods: SmallVec::new(),
                recognized: false,
            };
        }

        let (body, extra_flags, extra_kw, extra_tags) = self.peel_clauses(&lower);
        let (norm, nums) = normalize_numbers(body);

        if let Some(tmpls) = self.templates.get(&norm) {
            let mut mods = SmallVec::new();
            for t in tmpls {
                let Some(val) = t.value.read(&nums) else {
                    continue;
                };
                let mut m = Modifier::new(t.stat, t.ty, val)
                    .with_flags(t.flags | extra_flags, t.keyword_flags | extra_kw)
                    .with_source(source_id);
                for &tag in &t.tags {
                    m = m.with_tag(tag);
                }
                for &tag in &extra_tags {
                    m = m.with_tag(tag);
                }
                mods.push(m);
            }
            if !mods.is_empty() {
                return ParseResult {
                    mods,
                    recognized: true,
                };
            }
        }

        // Handle "reduced" / "less" symmetrically by flipping sign and matching "increased" / "more".
        if norm.contains(" reduced ") {
            let flipped = norm.replace(" reduced ", " increased ");
            if let Some(tmpls) = self.templates.get(&flipped) {
                let mut mods = SmallVec::new();
                for t in tmpls {
                    let Some(val) = t.value.read(&nums).map(|v| -v) else {
                        continue;
                    };
                    let mut m = Modifier::new(t.stat, t.ty, val)
                        .with_flags(t.flags | extra_flags, t.keyword_flags | extra_kw)
                        .with_source(source_id);
                    for &tag in &extra_tags {
                        m = m.with_tag(tag);
                    }
                    mods.push(m);
                }
                if !mods.is_empty() {
                    return ParseResult {
                        mods,
                        recognized: true,
                    };
                }
            }
        }
        if norm.contains(" less ") {
            let flipped = norm.replace(" less ", " more ");
            if let Some(tmpls) = self.templates.get(&flipped) {
                let mut mods = SmallVec::new();
                for t in tmpls {
                    let Some(val) = t.value.read(&nums).map(|v| -v) else {
                        continue;
                    };
                    let mut m = Modifier::new(t.stat, t.ty, val)
                        .with_flags(t.flags | extra_flags, t.keyword_flags | extra_kw)
                        .with_source(source_id);
                    for &tag in &extra_tags {
                        m = m.with_tag(tag);
                    }
                    mods.push(m);
                }
                if !mods.is_empty() {
                    return ParseResult {
                        mods,
                        recognized: true,
                    };
                }
            }
        }

        ParseResult {
            mods: SmallVec::new(),
            recognized: false,
        }
    }

    fn peel_clauses<'a>(
        &self,
        mut text: &'a str,
    ) -> (&'a str, ModFlags, KeywordFlags, SmallVec<[ModTag; 2]>) {
        let mut flags = ModFlags::empty();
        let mut kw = KeywordFlags::empty();
        let mut tags = SmallVec::new();

        let cond_suffixes: &[(&str, crate::CondId, bool)] = &[
            (" while affected by no flasks", self.conds.using_flask, true),
            (" if you've killed recently", self.conds.killed_recently, false),
            (" if you have killed recently", self.conds.killed_recently, false),
            (" if you've dealt a critical strike recently", self.conds.crit_recently, false),
            (" if you have dealt a critical strike recently", self.conds.crit_recently, false),
            (" if you've crit recently", self.conds.crit_recently, false),
            (" if you've been hit recently", self.conds.been_hit_recently, false),
            (" if you haven't been hit recently", self.conds.been_hit_recently, true),
            (" while on full life", self.conds.full_life, false),
            (" while on low life", self.conds.low_life, false),
            (" when on low life", self.conds.low_life, false),
            (" while on low mana", self.conds.low_mana, false),
            (" when on low mana", self.conds.low_mana, false),
            (" while not on low mana", self.conds.low_mana, true),
            (" when on full life", self.conds.full_life, false),
            (" while on full energy shield", self.conds.full_es, false),
            (" while on low energy shield", self.conds.low_es, false),
            (" while moving", self.conds.moving, false),
            (" while stationary", self.conds.stationary, false),
            (" while leeching", self.conds.leeching, false),
            (" while fortified", self.conds.fortified, false),
            (" against bleeding enemies", self.conds.enemy_bleeding, false),
            (" against ignited enemies", self.conds.enemy_ignited, false),
            (" against chilled enemies", self.conds.enemy_chilled, false),
            (" against frozen enemies", self.conds.enemy_frozen, false),
            (" against shocked enemies", self.conds.enemy_shocked, false),
            (" against poisoned enemies", self.conds.enemy_poisoned, false),
            (" with hits against enemies that are on low life", self.conds.enemy_low_life, false),
            (" against enemies that are on full life", self.conds.enemy_full_life, false),
            (" while you have onslaught", self.conds.onslaught, false),
            (" while wielding a staff", self.conds.using_staff, false),
            (" while holding a shield", self.conds.using_shield, false),
            (" while dual wielding", self.conds.dual_wielding, false),
            (" if you have blocked recently", self.conds.blocked_recently, false),
            (" if you've blocked recently", self.conds.blocked_recently, false),
            (" while affected by purity of elements", self.conds.affected_by_purity_of_elements, false),
            (" while affected by purity of fire", self.conds.affected_by_purity_of_fire, false),
            (" while affected by purity of ice", self.conds.affected_by_purity_of_ice, false),
            (" while affected by purity of lightning", self.conds.affected_by_purity_of_lightning, false),
            (" while affected by determination", self.conds.affected_by_determination, false),
            (" while affected by grace", self.conds.affected_by_grace, false),
            (" while affected by discipline", self.conds.affected_by_discipline, false),
            (" while affected by hatred", self.conds.affected_by_hatred, false),
            (" while affected by wrath", self.conds.affected_by_wrath, false),
            (" while affected by anger", self.conds.affected_by_anger, false),
            (" while affected by zealotry", self.conds.affected_by_zealotry, false),
            (" while affected by malevolence", self.conds.affected_by_malevolence, false),
            (" while affected by precision", self.conds.affected_by_precision, false),
            (" while affected by pride", self.conds.affected_by_pride, false),
            (" while using pride", self.conds.affected_by_pride, false),
            (" while affected by vitality", self.conds.affected_by_vitality, false),
            (" while affected by clarity", self.conds.affected_by_clarity, false),
            (" if there are no life modifiers on equipped body armour", self.conds.no_life_on_body_armour, false),
        ];

        let flag_prefixes: &[(&str, ModFlags, KeywordFlags)] = &[
            ("attack skills deal ", ModFlags::ATTACK, KeywordFlags::empty()),
            ("spell skills deal ", ModFlags::SPELL, KeywordFlags::empty()),
            ("attacks with two handed melee weapons deal ", ModFlags::ATTACK | ModFlags::TWO_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            ("attacks with one handed melee weapons deal ", ModFlags::ATTACK | ModFlags::ONE_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            ("attacks with melee weapons deal ", ModFlags::ATTACK | ModFlags::MELEE, KeywordFlags::empty()),
            ("mace or sceptre attacks deal ", ModFlags::ATTACK | ModFlags::MACE, KeywordFlags::empty()),
            ("axe attacks deal ", ModFlags::ATTACK | ModFlags::AXE, KeywordFlags::empty()),
            ("sword attacks deal ", ModFlags::ATTACK | ModFlags::SWORD, KeywordFlags::empty()),
            ("claw attacks deal ", ModFlags::ATTACK | ModFlags::CLAW, KeywordFlags::empty()),
            ("dagger attacks deal ", ModFlags::ATTACK | ModFlags::DAGGER, KeywordFlags::empty()),
            ("staff attacks deal ", ModFlags::ATTACK | ModFlags::STAFF, KeywordFlags::empty()),
            ("bow attacks deal ", ModFlags::ATTACK | ModFlags::BOW, KeywordFlags::empty()),
            ("attacks have ", ModFlags::ATTACK, KeywordFlags::empty()),
            ("spells have ", ModFlags::SPELL, KeywordFlags::empty()),
        ];

        let flag_suffixes: &[(&str, ModFlags, KeywordFlags)] = &[
            (" with attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" of attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" to attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" for attacks", ModFlags::ATTACK, KeywordFlags::empty()),
            (" with attack skills", ModFlags::empty(), KeywordFlags::ATTACK),
            (" with spells", ModFlags::SPELL, KeywordFlags::empty()),
            (" to spells", ModFlags::SPELL, KeywordFlags::empty()),
            (" for spells", ModFlags::SPELL, KeywordFlags::empty()),
            (" with spell skills", ModFlags::empty(), KeywordFlags::SPELL),
            (" of aura skills", ModFlags::empty(), KeywordFlags::AURA),
            (" with hits", ModFlags::HIT, KeywordFlags::empty()),
            (" with hits and ailments", ModFlags::empty(), KeywordFlags::HIT | KeywordFlags::AILMENT),
            (" with ailments", ModFlags::AILMENT, KeywordFlags::empty()),
            (" with bows", ModFlags::BOW, KeywordFlags::empty()),
            (" with bow skills", ModFlags::BOW, KeywordFlags::empty()),
            (" with axes", ModFlags::AXE, KeywordFlags::empty()),
            (" with swords", ModFlags::SWORD, KeywordFlags::empty()),
            (" with maces", ModFlags::MACE, KeywordFlags::empty()),
            (" with maces or sceptres", ModFlags::MACE, KeywordFlags::empty()),
            (" with staves", ModFlags::STAFF, KeywordFlags::empty()),
            (" with wands", ModFlags::WAND, KeywordFlags::empty()),
            (" with daggers", ModFlags::DAGGER, KeywordFlags::empty()),
            (" with claws", ModFlags::CLAW, KeywordFlags::empty()),
            (" with crossbows", ModFlags::CROSSBOW, KeywordFlags::empty()),
            (" with spears", ModFlags::SPEAR, KeywordFlags::empty()),
            (" with quarterstaves", ModFlags::QUARTERSTAFF, KeywordFlags::empty()),
            (" with flails", ModFlags::FLAIL, KeywordFlags::empty()),
            (" with two handed melee weapons", ModFlags::TWO_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            (" with two handed weapons", ModFlags::TWO_HAND, KeywordFlags::empty()),
            (" with one handed melee weapons", ModFlags::ONE_HAND | ModFlags::MELEE, KeywordFlags::empty()),
            (" with one handed weapons", ModFlags::ONE_HAND, KeywordFlags::empty()),
            (" with melee weapons", ModFlags::MELEE, KeywordFlags::empty()),
            (" with fire skills", ModFlags::empty(), KeywordFlags::FIRE),
            (" with cold skills", ModFlags::empty(), KeywordFlags::COLD),
            (" with lightning skills", ModFlags::empty(), KeywordFlags::LIGHTNING),
            (" with chaos skills", ModFlags::empty(), KeywordFlags::CHAOS),
            (" with physical skills", ModFlags::empty(), KeywordFlags::PHYSICAL),
        ];

        loop {
            let mut changed = false;
            for &(pre, f, k) in flag_prefixes {
                if let Some(rest) = text.strip_prefix(pre) {
                    text = rest.trim_start();
                    flags |= f;
                    kw |= k;
                    changed = true;
                }
            }
            for &(suf, id, neg) in cond_suffixes {
                if let Some(rest) = text.strip_suffix(suf) {
                    text = rest.trim_end();
                    tags.push(ModTag::Condition { id, neg });
                    changed = true;
                }
            }
            for &(suf, f, k) in flag_suffixes {
                if let Some(rest) = text.strip_suffix(suf) {
                    text = rest.trim_end();
                    flags |= f;
                    kw |= k;
                    changed = true;
                }
            }
            if let Some(idx) = text.rfind(" per ") {
                let tail = &text[idx + 5..];
                let parsed = parse_per_stat(tail, &self.stats);
                if let Some(tag) = parsed {
                    text = text[..idx].trim_end();
                    tags.push(tag);
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }

        (text, flags, kw, tags)
    }

    fn register_builtin_rules(&mut self) {
        let s = self.stats;
        let m = |stat: StatId, ty: ModType, value: ValueRef| ModTemplate {
            stat,
            ty,
            value,
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            tags: SmallVec::new(),
        };
        let mf = |stat: StatId, ty: ModType, value: ValueRef, flags: ModFlags| ModTemplate {
            stat,
            ty,
            value,
            flags,
            keyword_flags: KeywordFlags::empty(),
            tags: SmallVec::new(),
        };
        let arg0 = ValueRef::Arg(0);
        let arg1 = ValueRef::Arg(1);

        self.register_one("# to strength", m(s.str_stat, ModType::Base, arg0));
        self.register_one("# to dexterity", m(s.dex_stat, ModType::Base, arg0));
        self.register_one("# to intelligence", m(s.int_stat, ModType::Base, arg0));
        self.register_many(
            "also grants # guard",
            &[
                m(s.guard_absorb_rate, ModType::Base, ValueRef::Const(100.0)),
                m(s.guard_absorb_limit, ModType::Override, arg0),
            ],
        );
        self.register_many(
            "# to strength and dexterity",
            &[
                m(s.str_stat, ModType::Base, arg0),
                m(s.dex_stat, ModType::Base, arg0),
                m(s.attribute_overlap, ModType::Base, arg0),
            ],
        );
        self.register_many(
            "# to strength and intelligence",
            &[
                m(s.str_stat, ModType::Base, arg0),
                m(s.int_stat, ModType::Base, arg0),
                m(s.attribute_overlap, ModType::Base, arg0),
            ],
        );
        self.register_many(
            "# to dexterity and intelligence",
            &[
                m(s.dex_stat, ModType::Base, arg0),
                m(s.int_stat, ModType::Base, arg0),
                m(s.attribute_overlap, ModType::Base, arg0),
            ],
        );
        self.register_many(
            "# to all attributes",
            &[
                m(s.str_stat, ModType::Base, arg0),
                m(s.dex_stat, ModType::Base, arg0),
                m(s.int_stat, ModType::Base, arg0),
                m(s.attribute_overlap, ModType::Base, arg0),
                m(s.attribute_overlap, ModType::Base, arg0),
            ],
        );
        self.register_one("#% increased strength", m(s.str_stat, ModType::Inc, arg0));
        self.register_one("#% increased dexterity", m(s.dex_stat, ModType::Inc, arg0));
        self.register_one("#% increased intelligence", m(s.int_stat, ModType::Inc, arg0));
        self.register_many(
            "#% increased attributes",
            &[
                m(s.str_stat, ModType::Inc, arg0),
                m(s.dex_stat, ModType::Inc, arg0),
                m(s.int_stat, ModType::Inc, arg0),
                m(s.attribute_overlap, ModType::Inc, arg0),
                m(s.attribute_overlap, ModType::Inc, arg0),
            ],
        );
        self.register_many(
            "#% increased all attributes",
            &[
                m(s.str_stat, ModType::Inc, arg0),
                m(s.dex_stat, ModType::Inc, arg0),
                m(s.int_stat, ModType::Inc, arg0),
                m(s.attribute_overlap, ModType::Inc, arg0),
                m(s.attribute_overlap, ModType::Inc, arg0),
            ],
        );

        self.register_one("# to maximum life", m(s.life, ModType::Base, arg0));
        self.register_one("#% increased maximum life", m(s.life, ModType::Inc, arg0));
        self.register_one("#% more maximum life", m(s.life, ModType::More, arg0));
        self.register_one("# to maximum mana", m(s.mana, ModType::Base, arg0));
        self.register_one("#% increased maximum mana", m(s.mana, ModType::Inc, arg0));
        self.register_one("#% more maximum mana", m(s.mana, ModType::More, arg0));
        self.register_one("# to maximum energy shield", m(s.energy_shield, ModType::Base, arg0));
        self.register_one("# to energy shield", m(s.energy_shield, ModType::Base, arg0));
        self.register_one("#% increased maximum energy shield", m(s.energy_shield, ModType::Inc, arg0));
        self.register_one("#% increased energy shield", m(s.energy_shield, ModType::Inc, arg0));
        self.register_one("#% more maximum energy shield", m(s.energy_shield, ModType::More, arg0));
        self.register_one("# to spirit", m(s.spirit, ModType::Base, arg0));
        self.register_one("# to maximum spirit", m(s.spirit, ModType::Base, arg0));
        self.register_one("#% increased spirit", m(s.spirit, ModType::Inc, arg0));
        self.register_one("# to ward", m(s.ward, ModType::Base, arg0));
        self.register_one("#% increased ward", m(s.ward, ModType::Inc, arg0));

        self.register_one("regenerate # life per second", m(s.life_regen, ModType::Base, arg0));
        self.register_one("# life regeneration per second", m(s.life_regen, ModType::Base, arg0));
        self.register_one("regenerate #% of life per second", m(s.life_regen_pct, ModType::Base, arg0));
        self.register_one("#% increased life regeneration rate", m(s.life_regen, ModType::Inc, arg0));
        self.register_one("regenerate # mana per second", m(s.mana_regen, ModType::Base, arg0));
        self.register_one("regenerate #% of mana per second", m(s.mana_regen_pct, ModType::Base, arg0));
        self.register_one("#% increased mana regeneration rate", m(s.mana_regen, ModType::Inc, arg0));
        self.register_one("regenerate #% of energy shield per second", m(s.es_regen_pct, ModType::Base, arg0));
        self.register_one("#% faster start of energy shield recharge", m(s.es_recharge_faster, ModType::Inc, arg0));
        self.register_one("#% increased energy shield recharge rate", m(s.es_recharge_rate, ModType::Inc, arg0));

        self.register_one("# to armour", m(s.armour, ModType::Base, arg0));
        self.register_one("#% increased armour", m(s.armour, ModType::Inc, arg0));
        self.register_one("#% more armour", m(s.armour, ModType::More, arg0));
        self.register_one("# to evasion rating", m(s.evasion, ModType::Base, arg0));
        self.register_one("#% increased evasion rating", m(s.evasion, ModType::Inc, arg0));
        self.register_one("#% increased evasion", m(s.evasion, ModType::Inc, arg0));
        self.register_one("#% more evasion rating", m(s.evasion, ModType::More, arg0));
        self.register_many(
            "#% increased armour and evasion rating",
            &[m(s.armour, ModType::Inc, arg0), m(s.evasion, ModType::Inc, arg0), m(s.armour_with_evasion, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased armour and evasion",
            &[m(s.armour, ModType::Inc, arg0), m(s.evasion, ModType::Inc, arg0), m(s.armour_with_evasion, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased evasion rating and armour",
            &[m(s.evasion, ModType::Inc, arg0), m(s.armour, ModType::Inc, arg0), m(s.armour_with_evasion, ModType::Inc, arg0)],
        );
        self.register_many(
            "#% increased armour and energy shield",
            &[],
        );
        self.register_many(
            "#% increased evasion and energy shield",
            &[],
        );
        self.register_many(
            "#% increased evasion rating and energy shield",
            &[],
        );
        self.register_many(
            "#% increased armour, evasion and energy shield",
            &[
                m(s.armour, ModType::Inc, arg0),
                m(s.evasion, ModType::Inc, arg0),
                m(s.energy_shield, ModType::Inc, arg0),
                m(s.armour_with_evasion, ModType::Inc, arg0),
            ],
        );
        self.register_many(
            "#% increased armour, evasion rating and energy shield",
            &[
                m(s.armour, ModType::Inc, arg0),
                m(s.evasion, ModType::Inc, arg0),
                m(s.energy_shield, ModType::Inc, arg0),
                m(s.armour_with_evasion, ModType::Inc, arg0),
            ],
        );
        self.register_many(
            "#% increased global armour, evasion and energy shield",
            &[
                m(s.armour, ModType::Inc, arg0),
                m(s.evasion, ModType::Inc, arg0),
                m(s.energy_shield, ModType::Inc, arg0),
                m(s.armour_with_evasion, ModType::Inc, arg0),
            ],
        );
        self.register_many(
            "#% increased global defences",
            &[
                m(s.global_defences, ModType::Inc, arg0),
                m(s.armour, ModType::Inc, arg0),
                m(s.evasion, ModType::Inc, arg0),
                m(s.energy_shield, ModType::Inc, arg0),
                m(s.ward, ModType::Inc, arg0),
                m(s.armour_with_evasion, ModType::Inc, arg0),
            ],
        );
        self.register_one("#% increased global evasion rating", m(s.evasion, ModType::Inc, arg0));
        self.register_one("#% increased global armour", m(s.armour, ModType::Inc, arg0));
        self.register_one("#% increased global energy shield", m(s.energy_shield, ModType::Inc, arg0));
        self.register_one("# to deflection rating", m(s.deflection, ModType::Base, arg0));
        self.register_one("#% increased deflection rating", m(s.deflection, ModType::Inc, arg0));
        self.register_one(
            "gain deflection rating equal to #% of evasion rating",
            m(s.deflection_from_evasion_pct, ModType::Base, arg0),
        );
        self.register_one(
            "#% of armour also applies to elemental damage",
            m(s.armour_applies_to_ele_pct, ModType::Base, arg0),
        );
        self.register_one("#% chance to block attack damage", m(s.block_chance, ModType::Base, arg0));
        self.register_one("#% chance to block", m(s.block_chance, ModType::Base, arg0));
        self.register_one("#% to block chance", m(s.block_chance, ModType::Base, arg0));
        self.register_one("#% increased block chance", m(s.block_chance, ModType::Inc, arg0));
        self.register_one("#% chance to block spell damage", m(s.spell_block_chance, ModType::Base, arg0));
        self.register_one(
            "#% chance to block spell damage while holding a staff or shield",
            m(s.spell_block_chance, ModType::Base, arg0),
        );
        self.register_one("#% to maximum chance to block attack damage", m(s.block_chance_max, ModType::Base, arg0));
        self.register_one("#% to maximum chance to block spell damage", m(s.spell_block_chance_max, ModType::Base, arg0));
        self.register_many(
            "#% to maximum chance to block",
            &[
                m(s.block_chance_max, ModType::Base, arg0),
                m(s.spell_block_chance_max, ModType::Base, arg0),
            ],
        );
        self.register_one("#% to maximum block chance", m(s.block_chance_max, ModType::Base, arg0));
        self.register_one("#% more block chance", m(s.block_chance, ModType::More, arg0));
        self.register_one("chance to block is lucky", m(s.block_is_lucky, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("block chance is lucky", m(s.block_is_lucky, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("chance to block attack damage is lucky", m(s.block_is_lucky, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("chance to block spell damage is lucky", m(s.spell_block_lucky, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("recover energy shield equal to #% of armour when you block", m(s.es_on_block_armour_pct, ModType::Base, arg0));
        self.register_one("recover #% of energy shield when you block", m(s.es_on_block_pct, ModType::Base, arg0));
        self.register_one("recover #% of life when you block", m(s.life_on_block_pct, ModType::Base, arg0));
        self.register_one("recover # life when you block", m(s.life_on_block, ModType::Base, arg0));
        self.register_one("recover # energy shield when you block", m(s.es_on_block, ModType::Base, arg0));
        self.register_one("#% increased reload speed", m(s.reload_speed, ModType::Inc, arg0));
        self.register_one("#% increased crossbow reload speed", m(s.reload_speed, ModType::Inc, arg0));
        self.register_one("#% more reload speed", m(s.reload_speed, ModType::More, arg0));
        self.register_one("crossbows load # additional bolt", m(s.crossbow_bolt_count, ModType::Base, arg0));
        self.register_one("crossbows load # additional bolts", m(s.crossbow_bolt_count, ModType::Base, arg0));
        self.register_one("loads # additional bolt", m(s.crossbow_bolt_count, ModType::Base, arg0));
        self.register_one("loads # additional bolts", m(s.crossbow_bolt_count, ModType::Base, arg0));
        self.register_one("#% increased attack fire damage", mf(s.fire_damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% increased attack cold damage", mf(s.cold_damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% increased attack lightning damage", mf(s.lightning_damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% increased attack physical damage", mf(s.phys_damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% increased attack chaos damage", mf(s.chaos_damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% increased attack elemental damage", mf(s.elemental_damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% to critical damage bonus", m(s.crit_multiplier, ModType::Base, arg0));
        self.register_one("#% increased burning damage", m(s.burning_damage, ModType::Inc, arg0));
        self.register_one("#% more burning damage", m(s.burning_damage, ModType::More, arg0));
        self.register_one("#% increased bleeding damage", m(s.bleed_damage, ModType::Inc, arg0));
        self.register_one("#% increased damage with bleeding", m(s.bleed_damage, ModType::Inc, arg0));
        self.register_one("#% more damage with bleeding", m(s.bleed_damage, ModType::More, arg0));
        self.register_one("#% increased poison damage", m(s.poison_damage, ModType::Inc, arg0));
        self.register_one("#% increased damage with poison", m(s.poison_damage, ModType::Inc, arg0));
        self.register_one("#% more damage with poison", m(s.poison_damage, ModType::More, arg0));
        self.register_one("#% increased ignite damage", m(s.ignite_damage, ModType::Inc, arg0));
        self.register_one("#% increased damage with ignite", m(s.ignite_damage, ModType::Inc, arg0));
        self.register_one("#% more damage with ignite", m(s.ignite_damage, ModType::More, arg0));
        self.register_one("#% increased damage with ailments", mf(s.damage, ModType::Inc, arg0, ModFlags::AILMENT));
        self.register_one("#% more damage with ailments", mf(s.damage, ModType::More, arg0, ModFlags::AILMENT));
        self.register_one(
            "#% increased damage with ailments from attack skills",
            ModTemplate {
                keyword_flags: KeywordFlags::ATTACK,
                ..mf(s.damage, ModType::Inc, arg0, ModFlags::AILMENT)
            },
        );
        self.register_one(
            "#% more damage with ailments from attack skills",
            ModTemplate {
                keyword_flags: KeywordFlags::ATTACK,
                ..mf(s.damage, ModType::More, arg0, ModFlags::AILMENT)
            },
        );
        self.register_one("#% increased brand activation frequency", m(s.brand_activation_freq, ModType::Inc, arg0));
        self.register_one("#% more brand activation frequency", m(s.brand_activation_freq, ModType::More, arg0));
        self.register_one("#% chance to suppress spell damage", m(s.spell_suppression, ModType::Base, arg0));
        self.register_one("#% additional physical damage reduction", m(s.phys_damage_reduction, ModType::Base, arg0));
        self.register_one("#% increased movement speed", m(s.movement_speed, ModType::Inc, arg0));

        self.register_one("#% to fire resistance", m(s.fire_resist, ModType::Base, arg0));
        self.register_one("#% to cold resistance", m(s.cold_resist, ModType::Base, arg0));
        self.register_one("#% to lightning resistance", m(s.lightning_resist, ModType::Base, arg0));
        self.register_one("#% to chaos resistance", m(s.chaos_resist, ModType::Base, arg0));
        self.register_many(
            "#% to fire and cold resistances",
            &[m(s.fire_resist, ModType::Base, arg0), m(s.cold_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to fire and lightning resistances",
            &[m(s.fire_resist, ModType::Base, arg0), m(s.lightning_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to cold and lightning resistances",
            &[m(s.cold_resist, ModType::Base, arg0), m(s.lightning_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to fire and chaos resistances",
            &[m(s.fire_resist, ModType::Base, arg0), m(s.chaos_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to cold and chaos resistances",
            &[m(s.cold_resist, ModType::Base, arg0), m(s.chaos_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to lightning and chaos resistances",
            &[m(s.lightning_resist, ModType::Base, arg0), m(s.chaos_resist, ModType::Base, arg0)],
        );
        self.register_many(
            "#% to all elemental resistances",
            &[
                m(s.fire_resist, ModType::Base, arg0),
                m(s.cold_resist, ModType::Base, arg0),
                m(s.lightning_resist, ModType::Base, arg0),
                m(s.shared_elemental_resist, ModType::Base, arg0),
            ],
        );
        self.register_one("#% to maximum fire resistance", m(s.fire_resist_max, ModType::Base, arg0));
        self.register_one("#% to maximum cold resistance", m(s.cold_resist_max, ModType::Base, arg0));
        self.register_one("#% to maximum lightning resistance", m(s.lightning_resist_max, ModType::Base, arg0));
        self.register_one("#% to maximum chaos resistance", m(s.chaos_resist_max, ModType::Base, arg0));
        self.register_many(
            "#% to all maximum elemental resistances",
            &[
                m(s.shared_elemental_resist_max, ModType::Base, arg0),
                m(s.fire_resist_max, ModType::Base, arg0),
                m(s.cold_resist_max, ModType::Base, arg0),
                m(s.lightning_resist_max, ModType::Base, arg0),
            ],
        );

        self.register_one("#% increased damage", m(s.damage, ModType::Inc, arg0));
        self.register_one("#% more damage", m(s.damage, ModType::More, arg0));
        self.register_one("#% increased attack damage", mf(s.damage, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% more attack damage", mf(s.damage, ModType::More, arg0, ModFlags::ATTACK));
        self.register_one("#% increased spell damage", mf(s.damage, ModType::Inc, arg0, ModFlags::SPELL));
        self.register_one("#% more spell damage", mf(s.damage, ModType::More, arg0, ModFlags::SPELL));
        self.register_one("#% increased melee damage", mf(s.damage, ModType::Inc, arg0, ModFlags::MELEE));
        self.register_one("#% increased projectile damage", mf(s.damage, ModType::Inc, arg0, ModFlags::PROJECTILE));
        self.register_one("#% increased area damage", mf(s.damage, ModType::Inc, arg0, ModFlags::AREA));
        self.register_one("#% increased attack area damage", mf(s.damage, ModType::Inc, arg0, ModFlags::ATTACK | ModFlags::AREA));
        self.register_one("#% increased damage over time", mf(s.damage, ModType::Inc, arg0, ModFlags::DOT));
        self.register_one("#% to damage over time multiplier", m(s.dot_multiplier, ModType::Base, arg0));
        self.register_one("#% increased totem damage", mf(s.damage, ModType::Inc, arg0, ModFlags::TOTEM));
        self.register_one("#% increased totem life", m(s.totem_life, ModType::Inc, arg0));
        self.register_one("#% increased trap damage", ModTemplate {
            keyword_flags: KeywordFlags::TRAP,
            ..m(s.damage, ModType::Inc, arg0)
        });
        self.register_one("#% increased mine damage", mf(s.damage, ModType::Inc, arg0, ModFlags::MINE));
        self.register_one("#% increased trap throwing speed", m(s.trap_throwing_speed, ModType::Inc, arg0));
        self.register_one("#% increased mine laying speed", m(s.mine_laying_speed, ModType::Inc, arg0));
        self.register_one("#% increased mine throwing speed", m(s.mine_laying_speed, ModType::Inc, arg0));
        let skill_speeds = [s.speed, s.warcry_speed, s.totem_placement_speed];
        self.register_many("#% increased skill speed", &skill_speeds.map(|stat| m(stat, ModType::Inc, arg0)));
        self.register_many("#% more skill speed", &skill_speeds.map(|stat| m(stat, ModType::More, arg0)));
        self.register_one("#% increased spell critical strike chance", mf(s.crit_chance, ModType::Inc, arg0, ModFlags::SPELL));
        self.register_one("#% increased critical spell damage bonus", mf(s.crit_multiplier, ModType::Inc, arg0, ModFlags::SPELL));
        self.register_one("#% increased presence area of effect", m(s.presence_aoe, ModType::Inc, arg0));
        self.register_one("#% increased projectile speed", m(s.projectile_speed, ModType::Inc, arg0));
        self.register_one("#% increased life recovery from flasks", m(s.flask_life_recovery, ModType::Inc, arg0));
        self.register_one("#% increased mana recovery from flasks", m(s.flask_mana_recovery, ModType::Inc, arg0));
        self.register_one("#% increased flask charges gained", m(s.flask_charges_gained, ModType::Inc, arg0));
        self.register_one(
            "every # seconds, recover # life for every # life recovery per second from regeneration",
            m(s.life_recovery_per_regen, ModType::Base, ValueRef::PerSecondFromEach { amount: 1, each: 2, seconds: 0 }),
        );
        self.register_one("#% increased flask effect duration", m(s.flask_duration, ModType::Inc, arg0));
        self.register_one("flasks applied to you have #% increased effect", m(s.flask_effect, ModType::Inc, arg0));
        self.register_one("#% increased effect of non-curse auras from your skills", m(s.aura_effect, ModType::Inc, arg0));
        self.register_one("non-curse auras from your skills have #% increased effect", m(s.aura_effect, ModType::Inc, arg0));
        self.register_one("#% increased effect of auras on you", m(s.aura_effect, ModType::Inc, arg0));
        self.register_one("#% increased effect of your curses", m(s.curse_effect, ModType::Inc, arg0));
        self.register_one("#% of damage taken recouped as life", m(s.life_recoup, ModType::Base, arg0));
        self.register_one("#% increased amount of life leeched", m(s.life_leech, ModType::Inc, arg0));
        self.register_one("#% of attack damage leeched as life", mf(s.life_leech, ModType::Base, arg0, ModFlags::ATTACK));
        self.register_one("#% increased bleeding duration", m(s.bleed_duration, ModType::Inc, arg0));
        self.register_one("#% increased poison duration", m(s.poison_duration, ModType::Inc, arg0));
        self.register_one("#% increased elemental ailment threshold", m(s.ailment_threshold, ModType::Inc, arg0));
        self.register_one("break #% increased armour", m(s.armour_break, ModType::Inc, arg0));
        self.register_one("#% chance to cause bleeding", m(s.bleed_chance, ModType::Base, arg0));
        self.register_one("#% chance to impale enemies on hit", m(s.impale_chance, ModType::Base, arg0));
        self.register_one("#% increased cost efficiency", m(s.cost_efficiency, ModType::Inc, arg0));
        self.register_one("#% increased mana cost efficiency", m(s.mana_cost_efficiency, ModType::Inc, arg0));
        self.register_one("#% increased physical damage", m(s.phys_damage, ModType::Inc, arg0));
        self.register_one("#% more physical damage", m(s.phys_damage, ModType::More, arg0));
        self.register_one("#% increased fire damage", m(s.fire_damage, ModType::Inc, arg0));
        self.register_one("#% more fire damage", m(s.fire_damage, ModType::More, arg0));
        self.register_one("#% increased cold damage", m(s.cold_damage, ModType::Inc, arg0));
        self.register_one("#% more cold damage", m(s.cold_damage, ModType::More, arg0));
        self.register_one("#% increased lightning damage", m(s.lightning_damage, ModType::Inc, arg0));
        self.register_one("#% more lightning damage", m(s.lightning_damage, ModType::More, arg0));
        self.register_one("#% increased chaos damage", m(s.chaos_damage, ModType::Inc, arg0));
        self.register_one("#% more chaos damage", m(s.chaos_damage, ModType::More, arg0));
        self.register_one("#% increased elemental damage", m(s.elemental_damage, ModType::Inc, arg0));
        self.register_one("#% more elemental damage", m(s.elemental_damage, ModType::More, arg0));

        self.register_many(
            "adds # to # physical damage",
            &[m(s.phys_min, ModType::Base, arg0), m(s.phys_max, ModType::Base, arg1)],
        );
        let on_traps_and_mines = |stat, value| ModTemplate { keyword_flags: KeywordFlags::TRAP | KeywordFlags::MINE, ..m(stat, ModType::Base, value) };
        self.register_many(
            "traps and mines deal # to # added physical damage",
            &[on_traps_and_mines(s.phys_min, arg0), on_traps_and_mines(s.phys_max, arg1)],
        );
        self.register_many(
            "adds # to # fire damage",
            &[m(s.fire_min, ModType::Base, arg0), m(s.fire_max, ModType::Base, arg1)],
        );
        self.register_many(
            "adds # to # cold damage",
            &[m(s.cold_min, ModType::Base, arg0), m(s.cold_max, ModType::Base, arg1)],
        );
        self.register_many(
            "adds # to # lightning damage",
            &[m(s.lightning_min, ModType::Base, arg0), m(s.lightning_max, ModType::Base, arg1)],
        );
        self.register_many(
            "adds # to # chaos damage",
            &[m(s.chaos_min, ModType::Base, arg0), m(s.chaos_max, ModType::Base, arg1)],
        );

        self.register_one("#% of physical damage converted to fire damage", m(s.phys_to_fire, ModType::Base, arg0));
        self.register_one("#% of physical damage converted to cold damage", m(s.phys_to_cold, ModType::Base, arg0));
        self.register_one("#% of physical damage converted to lightning damage", m(s.phys_to_lightning, ModType::Base, arg0));
        self.register_one("#% of physical damage converted to chaos damage", m(s.phys_to_chaos, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra fire damage", m(s.phys_as_extra_fire, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra cold damage", m(s.phys_as_extra_cold, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra lightning damage", m(s.phys_as_extra_lightning, ModType::Base, arg0));
        self.register_one("gain #% of physical damage as extra chaos damage", m(s.phys_as_extra_chaos, ModType::Base, arg0));
        self.register_one("gain #% of damage as extra fire damage", m(s.all_as_extra_fire, ModType::Base, arg0));
        self.register_one("gain #% of damage as extra cold damage", m(s.all_as_extra_cold, ModType::Base, arg0));
        self.register_one("gain #% of damage as extra lightning damage", m(s.all_as_extra_lightning, ModType::Base, arg0));
        self.register_one("gain #% of damage as extra chaos damage", m(s.all_as_extra_chaos, ModType::Base, arg0));
        self.register_many(
            "gain #% of damage as extra damage of all elements",
            &[
                m(s.all_as_extra_fire, ModType::Base, arg0),
                m(s.all_as_extra_cold, ModType::Base, arg0),
                m(s.all_as_extra_lightning, ModType::Base, arg0),
            ],
        );
        self.register_one("gain #% of elemental damage as extra fire damage", m(s.ele_as_extra_fire, ModType::Base, arg0));
        self.register_one("gain #% of elemental damage as extra cold damage", m(s.ele_as_extra_cold, ModType::Base, arg0));
        self.register_one("gain #% of elemental damage as extra lightning damage", m(s.ele_as_extra_lightning, ModType::Base, arg0));
        self.register_one("gain #% of elemental damage as extra chaos damage", m(s.ele_as_extra_chaos, ModType::Base, arg0));
        self.register_one("#% of lightning damage converted to cold damage", m(s.lightning_to_cold, ModType::Base, arg0));
        self.register_one("#% of cold damage converted to fire damage", m(s.cold_to_fire, ModType::Base, arg0));
        self.register_one("#% of fire damage converted to chaos damage", m(s.fire_to_chaos, ModType::Base, arg0));
        self.register_one("#% to fire damage over time multiplier", m(s.fire_dot_multiplier, ModType::Base, arg0));
        self.register_one("#% to cold damage over time multiplier", m(s.cold_dot_multiplier, ModType::Base, arg0));
        self.register_one("#% to chaos damage over time multiplier", m(s.chaos_dot_multiplier, ModType::Base, arg0));
        self.register_one("#% to physical damage over time multiplier", m(s.phys_dot_multiplier, ModType::Base, arg0));


        self.register_one("#% increased effect of small passive skills", m(s.small_passive_effect, ModType::Inc, arg0));
        self.register_one("#% increased bonuses gained from equipped rings", m(s.ring_bonus_effect, ModType::Inc, arg0));
        self.register_one("#% increased bonuses gained from equipped amulet", m(s.amulet_bonus_effect, ModType::Inc, arg0));
        self.register_one("#% increased bonuses gained from equipped quiver", m(s.quiver_bonus_effect, ModType::Inc, arg0));
        self.register_many(
            "#% increased bonuses gained from equipped rings and amulet",
            &[
                m(s.ring_bonus_effect, ModType::Inc, arg0),
                m(s.amulet_bonus_effect, ModType::Inc, arg0),
            ],
        );

        self.register_one("#% increased attack speed", mf(s.speed, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% more attack speed", mf(s.speed, ModType::More, arg0, ModFlags::ATTACK));
        self.register_one("#% increased cast speed", mf(s.speed, ModType::Inc, arg0, ModFlags::CAST));
        self.register_one("#% more cast speed", mf(s.speed, ModType::More, arg0, ModFlags::CAST));
        self.register_many(
            "#% increased attack and cast speed",
            &[
                mf(s.speed, ModType::Inc, arg0, ModFlags::ATTACK),
                mf(s.speed, ModType::Inc, arg0, ModFlags::CAST),
            ],
        );
        self.register_one("# to accuracy rating", m(s.accuracy, ModType::Base, arg0));
        self.register_one("#% increased accuracy rating", m(s.accuracy, ModType::Inc, arg0));
        self.register_one("#% increased global accuracy rating", m(s.accuracy, ModType::Inc, arg0));
        self.register_one("# to maximum rage", m(s.rage_max, ModType::Base, arg0));
        self.register_one("#% increased effect of arcane surge on you", m(s.arcane_surge_effect, ModType::Inc, arg0));
        self.register_one("arcane surge grants #% more spell damage", m(s.arcane_surge_damage, ModType::Base, arg0));
        self.register_one("attacks with this weapon deal double damage", m(s.double_damage_chance, ModType::Base, ValueRef::Const(100.0)));
        self.register_one("attacks with this weapon penetrate #% elemental resistances", m(s.elemental_penetration, ModType::Base, arg0));
        for tmpl in [
            m(s.avatar_of_fire, ModType::Flag, ValueRef::Const(1.0)),
            m(s.phys_to_fire, ModType::Base, ValueRef::Const(50.0)),
            m(s.lightning_to_fire, ModType::Base, ValueRef::Const(50.0)),
            m(s.cold_to_fire, ModType::Base, ValueRef::Const(50.0)),
        ] {
            self.register_one(
                "50% of physical, cold and lightning damage converted to fire damage deal no non-fire damage",
                tmpl,
            );
        }
        self.register_one(
            "#% chance to block attack damage while dual wielding or holding a shield",
            ModTemplate {
                stat: s.block_chance,
                ty: ModType::Base,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.using_shield_or_dw,
                    neg: false,
                }]),
            },
        );
        self.register_many(
            "#% elemental resistances while holding a shield",
            &[
                ModTemplate {
                    stat: s.fire_resist,
                    ty: ModType::Base,
                    value: arg0,
                    flags: ModFlags::empty(),
                    keyword_flags: KeywordFlags::empty(),
                    tags: SmallVec::from_slice(&[ModTag::Condition {
                        id: self.conds.using_shield,
                        neg: false,
                    }]),
                },
                ModTemplate {
                    stat: s.cold_resist,
                    ty: ModType::Base,
                    value: arg0,
                    flags: ModFlags::empty(),
                    keyword_flags: KeywordFlags::empty(),
                    tags: SmallVec::from_slice(&[ModTag::Condition {
                        id: self.conds.using_shield,
                        neg: false,
                    }]),
                },
                ModTemplate {
                    stat: s.lightning_resist,
                    ty: ModType::Base,
                    value: arg0,
                    flags: ModFlags::empty(),
                    keyword_flags: KeywordFlags::empty(),
                    tags: SmallVec::from_slice(&[ModTag::Condition {
                        id: self.conds.using_shield,
                        neg: false,
                    }]),
                },
            ],
        );
        self.register_one(
            "#% increased damage per endurance, frenzy or power charge",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_total_charges,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_one("#% increased critical strike chance", m(s.crit_chance, ModType::Inc, arg0));
        self.register_one("#% increased critical hit chance", m(s.crit_chance, ModType::Inc, arg0));
        self.register_one("#% increased global critical strike chance", m(s.crit_chance, ModType::Inc, arg0));
        self.register_one("#% to critical strike multiplier", m(s.crit_multiplier, ModType::Base, arg0));
        self.register_one("#% to global critical strike multiplier", m(s.crit_multiplier, ModType::Base, arg0));
        self.register_one(
            "#% to critical strike multiplier for spell damage",
            mf(s.crit_multiplier, ModType::Base, arg0, ModFlags::SPELL),
        );
        self.register_one("#% increased critical damage bonus", m(s.crit_multiplier, ModType::Inc, arg0));
        self.register_one("#% more critical damage bonus", m(s.crit_multiplier, ModType::More, arg0));
        self.register_one("#% less critical damage bonus", m(s.crit_multiplier, ModType::More, ValueRef::NegArg(0)));
        self.register_one("#% increased critical damage bonus for attack damage", mf(s.crit_multiplier, ModType::Inc, arg0, ModFlags::ATTACK));
        self.register_one("#% of cold damage taken as fire damage", m(s.cold_taken_as_fire, ModType::Base, arg0));
        self.register_one("#% of lightning damage taken as fire damage", m(s.light_taken_as_fire, ModType::Base, arg0));
        self.register_many(
            "#% less physical and chaos damage taken while sane",
            &[
                m(s.phys_damage_taken, ModType::More, ValueRef::NegArg(0)),
                m(s.chaos_damage_taken, ModType::More, ValueRef::NegArg(0)),
            ],
        );
        self.register_many(
            "#% less physical and chaos damage taken",
            &[
                m(s.phys_damage_taken, ModType::More, ValueRef::NegArg(0)),
                m(s.chaos_damage_taken, ModType::More, ValueRef::NegArg(0)),
            ],
        );
        self.register_one(
            "nearby enemy monsters' fire resistance against damage over time is #% while you are stationary",
            ModTemplate {
                stat: s.ramako_fire_dot_res,
                ty: ModType::Flag,
                value: ValueRef::Const(1.0),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.stationary,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "enemy monsters within # metres have fire resistance against damage over time is #% while you are stationary",
            ModTemplate {
                stat: s.ramako_fire_dot_res,
                ty: ModType::Flag,
                value: ValueRef::Const(1.0),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.stationary,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "inflict fire exposure on hit, applying #% to fire resistance",
            m(s.enemy_fire_exposure, ModType::Base, arg0),
        );
        self.register_one(
            "inflict cold exposure on hit, applying #% to cold resistance",
            m(s.enemy_cold_exposure, ModType::Base, arg0),
        );
        self.register_one(
            "inflict lightning exposure on hit, applying #% to lightning resistance",
            m(s.enemy_lightning_exposure, ModType::Base, arg0),
        );
        self.register_one(
            "consecrated ground you create applies #% increased damage taken to enemies",
            m(s.enemy_damage_taken, ModType::Inc, arg0),
        );
        self.register_one(
            "enemies take #% increased damage for each of your brands attached to them",
            m(s.enemy_damage_taken, ModType::Inc, arg0),
        );
        self.register_one(
            "#% increased cast speed with brand skills",
            mf(s.speed, ModType::Inc, arg0, ModFlags::SPELL),
        );
        self.register_one(
            "projectiles gain damage as they travel farther, dealing up to #% more damage with hits and ailments",
            mf(s.damage, ModType::More, arg0, ModFlags::PROJECTILE),
        );
        self.register_one("damage penetrates #% fire resistance", m(s.fire_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% cold resistance", m(s.cold_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% lightning resistance", m(s.lightning_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% chaos resistance", m(s.chaos_penetration, ModType::Base, arg0));
        self.register_one("damage penetrates #% elemental resistances", m(s.elemental_penetration, ModType::Base, arg0));
        self.register_one(
            "hits have #% chance to treat enemy monster elemental resistance values as inverted",
            m(s.invert_ele_res_chance, ModType::Base, arg0),
        );

        self.register_one("#% increased area of effect", m(s.area_of_effect, ModType::Inc, arg0));
        self.register_one("#% increased skill effect duration", m(s.duration, ModType::Inc, arg0));
        self.register_one("#% increased cooldown recovery rate", m(s.cooldown_recovery, ModType::Inc, arg0));
        self.register_one("#% increased mana reservation efficiency of skills", m(s.reservation_efficiency, ModType::Inc, arg0));
        self.register_one("#% increased life reservation efficiency of skills", m(s.life_reservation_efficiency, ModType::Inc, arg0));
        self.register_one("#% increased reservation efficiency of skills", m(s.generic_reservation_efficiency, ModType::Inc, arg0));
        self.register_one(
            "when hit during effect, #% of life loss from damage taken occurs over 4 seconds instead",
            m(s.life_loss_prevented, ModType::Base, arg0),
        );
        self.register_one(
            "#% of life loss from damage taken occurs over 4 seconds instead",
            m(s.life_loss_prevented, ModType::Base, arg0),
        );
        self.register_one(
            "#% of chaos damage does not bypass energy shield",
            m(s.chaos_es_bypass, ModType::Base, ValueRef::NegArg(0)),
        );
        self.register_one(
            "chaos damage does not bypass energy shield",
            m(s.chaos_es_bypass, ModType::Override, ValueRef::Const(0.0)),
        );
        self.register_one(
            "chaos damage taken does not bypass energy shield",
            m(s.chaos_es_bypass, ModType::Override, ValueRef::Const(0.0)),
        );
        self.register_one(
            "chaos damage is taken from mana before life",
            m(s.chaos_taken_from_mana, ModType::Base, ValueRef::Const(100.0)),
        );
        self.register_one(
            "your life cannot change while you have energy shield",
            m(s.eternal_life, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "adds physical damage equal to #% of weapon accuracy rating",
            m(s.weapon_acc_as_phys_pct, ModType::Base, arg0),
        );
        self.register_one(
            "attacks using your weapons have added physical damage equal to #% of the accuracy rating on the weapon",
            m(s.weapon_acc_as_phys_pct, ModType::Base, arg0),
        );
        self.register_one(
            "projectiles deal #% increased damage with hits against enemies further than #m",
            mf(s.damage, ModType::Inc, arg0, ModFlags::PROJECTILE),
        );
        self.register_one(
            "projectiles have #% increased critical hit chance against enemies further than #m",
            mf(s.crit_chance, ModType::Inc, arg0, ModFlags::PROJECTILE),
        );
        self.register_one(
            "arrows gain critical damage bonus as they travel farther, up to #% increased critical damage bonus after # metres",
            mf(s.crit_multiplier, ModType::Inc, arg0, ModFlags::BOW),
        );
        self.register_one(
            "chance to hit with attacks can exceed 100%",
            m(s.hit_chance_can_exceed_100, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "reveal weaknesses against rare and unique enemies",
            m(s.reveals_weaknesses, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain additional critical hit chance equal to #% of excess chance to hit with attacks",
            ModTemplate {
                stat: s.crit_chance,
                ty: ModType::Base,
                value: arg0,
                flags: ModFlags::ATTACK,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::UnroundedPercentStat {
                    stat: s.mult_excess_hit_chance,
                    percent: 1.0,
                }]),
            },
        );
        self.register_one("#% increased effect of tinctures", m(s.tincture_effect, ModType::Inc, arg0));
        self.register_one("tinctures applied to you have #% increased effect", m(s.tincture_effect, ModType::Inc, arg0));
        self.register_one("#% increased impale effect", m(s.impale_effect, ModType::Inc, arg0));
        self.register_one("impales you inflict last # additional hit", m(s.impale_stacks_max, ModType::Base, arg0));
        self.register_one("impales you inflict last # additional hits", m(s.impale_stacks_max, ModType::Base, arg0));
        self.register_one(
            "critical strikes ignore enemy monster elemental resistances",
            ModTemplate {
                stat: s.ignore_ele_res,
                ty: ModType::Flag,
                value: ValueRef::Const(1.0),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.crit_cond,
                    neg: false,
                }]),
            },
        );
        self.register_one("exerted attacks deal #% increased damage", m(s.exert_increase, ModType::Inc, arg0));
        self.register_one("exerted attacks deal #% more damage", m(s.exert_increase, ModType::More, arg0));
        self.register_one("exerted attacks deal #% more attack damage", m(s.exert_attack_increase, ModType::More, arg0));
        self.register_one(
            "skills deal #% more damage for each warcry exerting them",
            m(s.echoes_exert_more, ModType::More, arg0),
        );
        self.register_one(
            "supported skills gain all extra damage as cold damage instead",
            m(s.damage_gain_is_only_cold, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "count as having maximum number of power charges",
            m(s.count_max_power_charges, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "count as having maximum number of frenzy charges",
            m(s.count_max_frenzy_charges, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "count as having maximum number of endurance charges",
            m(s.count_max_endurance_charges, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "your maximum endurance charges is equal to your maximum frenzy charges",
            m(s.max_end_eq_frenzy, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "your maximum frenzy charges is equal to your maximum power charges",
            m(s.max_frenzy_eq_power, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "3% more spell damage per power charge",
            ModTemplate {
                stat: s.damage,
                ty: ModType::More,
                value: ValueRef::Const(3.0),
                flags: ModFlags::SPELL,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_power_charge,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_one("#% increased withered magnitude", m(s.wither_effect, ModType::Inc, arg0));
        self.register_one("#% increased effect of withered", m(s.wither_effect, ModType::Inc, arg0));
        self.register_one(
            "targets can be affected by +# of your poisons at the same time",
            m(s.poison_stacks_max, ModType::Base, arg0),
        );
        self.register_one(
            "targets can be affected by # of your poisons at the same time",
            m(s.poison_stacks_max, ModType::Base, arg0),
        );
        self.register_one(
            "can inflict # additional poison on an enemy",
            m(s.poison_stacks_max, ModType::Base, arg0),
        );
        self.register_one(
            "can inflict # additional poisons on an enemy",
            m(s.poison_stacks_max, ModType::Base, arg0),
        );
        let with_this_hand = ModTag::Condition { id: self.ensure_cond("{Hand}Attack"), neg: false };
        self.register_one(
            "any number of poisons from this weapon can affect a target at the same time",
            ModTemplate {
                tags: SmallVec::from_slice(&[with_this_hand]),
                ..m(s.poison_stacks_max, ModType::Override, ValueRef::Const(f64::INFINITY))
            },
        );
        let damaging = [s.bleed_duration, s.poison_duration, s.ignite_duration];
        self.register_many("#% increased duration of damaging ailments on enemies", &damaging.map(|stat| m(stat, ModType::Inc, arg0)));
        self.register_one("#% increased chance to shock", m(s.shock_chance, ModType::Inc, arg0));
        self.register_one("#% chance to shock", m(s.shock_chance, ModType::Base, arg0));
        self.register_one("#% chance to ignite", m(s.ignite_chance, ModType::Base, arg0));
        self.register_one("#% chance to bleed", m(s.bleed_chance, ModType::Base, arg0));
        self.register_one("#% chance to poison on hit", m(s.poison_chance, ModType::Base, arg0));
        self.register_one("#% increased freeze buildup", m(s.freeze_buildup, ModType::Inc, arg0));
        self.register_one("#% increased stun buildup", m(s.stun_buildup, ModType::Inc, arg0));
        self.register_one("#% increased stun threshold", m(s.stun_threshold, ModType::Inc, arg0));
        self.register_one("# to stun threshold", m(s.stun_threshold, ModType::Base, arg0));
        self.register_one("#% of physical attack damage leeched as life", mf(s.life_leech, ModType::Base, arg0, ModFlags::ATTACK));
        self.register_one("#% of physical attack damage leeched as mana", mf(s.mana_leech, ModType::Base, arg0, ModFlags::ATTACK));
        self.register_one("# to maximum power charges", m(s.power_charges_max, ModType::Base, arg0));
        self.register_one("# to maximum frenzy charges", m(s.frenzy_charges_max, ModType::Base, arg0));
        self.register_one("# to maximum endurance charges", m(s.endurance_charges_max, ModType::Base, arg0));
        self.register_one("minions deal #% increased damage", m(s.minion_damage, ModType::Inc, arg0));
        self.register_one("nearby enemies deal #% less damage", m(s.enemy_damage, ModType::More, ValueRef::NegArg(0)));
        self.register_one("chaos resistance is doubled", m(s.chaos_resist, ModType::More, ValueRef::Const(100.0)));
        self.register_one("minions deal #% increased damage", m(s.damage.on_minion(), ModType::Inc, arg0));
        for stat in [s.minion_speed, s.speed.on_minion()] {
            self.register_one("minions have #% increased attack and cast speed", m(stat, ModType::Inc, arg0));
            self.register_one("minions have #% increased attack speed", mf(stat, ModType::Inc, arg0, ModFlags::ATTACK));
            self.register_one("minions have #% increased cast speed", mf(stat, ModType::Inc, arg0, ModFlags::CAST));
        }
        for chance in ["hit", "strike"] {
            self.register_one(&format!("minions have #% increased critical {chance} chance"), m(s.crit_chance.on_minion(), ModType::Inc, arg0));
        }
        self.register_one("minions have #% increased critical damage bonus", m(s.crit_multiplier.on_minion(), ModType::Inc, arg0));

        self.register_one("maximum life becomes 1, immune to chaos damage", m(s.chaos_inoculation, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("maximum life is 1", m(s.chaos_inoculation, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("immune to chaos damage and bleeding", m(s.chaos_inoculation, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("chaos inoculation", m(s.chaos_inoculation, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("removes all mana", m(s.blood_magic, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("removes all mana. spend life instead of mana for skills", m(s.blood_magic, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("blood magic", m(s.blood_magic, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("converts all energy shield to mana", m(s.eldritch_battery, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("convert #% of maximum energy shield to maximum mana", m(s.eldritch_battery, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("eldritch battery", m(s.eldritch_battery, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("gain the benefits of bonded modifiers on runes and idols", m(s.can_use_bonded, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("gain no inherent bonus from strength", m(s.no_str_bonus_to_life, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("gain no inherent bonus from intelligence", m(s.no_int_bonus_to_mana, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("gain no inherent bonuses from attributes", m(s.no_attribute_bonuses, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("modifiers to attributes instead apply to omniscience", m(s.omni_enabled, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("chance to block attack damage is doubled", m(s.glancing_blows, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("onslaught", m(s.onslaught_flag, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("converts all evasion rating to armour", m(s.iron_reflexes, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("your hits can't be evaded", m(s.resolute_technique, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("never deal critical strikes", m(s.resolute_technique, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("elemental overload", m(s.elemental_overload, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one(
            "40% more elemental damage with hits and ailments if you've dealt a critical strike in the past 8 seconds",
            m(s.elemental_overload, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "critical strikes do not deal extra damage",
            m(s.no_crit_extra_damage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "increases and reductions to projectile speed also apply to damage with bows",
            m(s.proj_speed_applies_to_bow_dmg, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "maximum energy shield is increased by chance to block spell damage",
            m(s.es_inc_by_spell_block, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain tailwind on skill use",
            m(s.gathering_winds, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% chance for lightning damage with hits to be lucky",
            m(s.lucky_lightning_chance, ModType::Base, arg0),
        );
        self.register_one(
            "#% increased damage with hits against enemies affected by ailments",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::HIT,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_has_ailment,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased damage with hits against rare and unique enemies",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::HIT,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_rare_or_unique,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased damage for each type of elemental ailment on enemy",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_ele_ailments_on_enemy,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "enemies you mark take #% increased damage",
            ModTemplate {
                stat: s.enemy_damage_taken,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_marked,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased evasion rating while you have energy shield",
            ModTemplate {
                stat: s.evasion,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.have_energy_shield,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased movement speed while you have energy shield",
            ModTemplate {
                stat: s.movement_speed,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.have_energy_shield,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased damage while affected by a herald",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.affected_by_herald,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased lightning damage while affected by herald of thunder",
            ModTemplate {
                stat: s.lightning_damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.affected_by_herald_of_thunder,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased cold damage while affected by herald of ice",
            ModTemplate {
                stat: s.cold_damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.affected_by_herald_of_ice,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "#% increased fire damage while affected by herald of ash",
            ModTemplate {
                stat: s.fire_damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.affected_by_herald_of_ash,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "ally: nearby allies' damage with hits is lucky",
            m(s.lucky_hits.on_minion(), ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "your hits always ignite",
            m(s.always_ignite, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "all damage with hits can ignite",
            m(s.all_damage_can_ignite, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "all damage can ignite",
            m(s.all_damage_can_ignite, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one("#% chance to deal double damage", m(s.double_damage_chance, ModType::Base, arg0));
        self.register_one("gain #% of maximum mana as extra maximum energy shield", m(s.mana_gain_as_es, ModType::Base, arg0));
        self.register_one("gain #% of maximum life as extra maximum energy shield", m(s.life_gain_as_es, ModType::Base, arg0));
        self.register_one("#% of maximum life converted to energy shield", m(s.life_convert_to_es, ModType::Base, arg0));
        self.register_one("your maximum energy shield is equal to #% of your maximum life", m(s.es_equal_to_life_pct, ModType::Base, arg0));
        self.register_one("#% of damage is taken from mana before life", m(s.damage_taken_from_mana, ModType::Base, arg0));
        self.register_many(
            "#% of elemental damage is taken from mana before life",
            &[
                m(s.fire_taken_from_mana, ModType::Base, arg0),
                m(s.cold_taken_from_mana, ModType::Base, arg0),
                m(s.lightning_taken_from_mana, ModType::Base, arg0),
            ],
        );
        self.register_one(
            "sorcery ward's barrier can also take physical and chaos damage from hits",
            m(s.ceremonial_ablution, ModType::Flag, ValueRef::Const(1.0)),
        );
        for (pattern, stat) in [
            ("#% of physical damage from hits taken as fire damage", s.phys_taken_as_fire),
            ("#% of physical damage from hits taken as cold damage", s.phys_taken_as_cold),
            ("#% of physical damage from hits taken as lightning damage", s.phys_taken_as_lightning),
            ("#% of physical damage from hits taken as chaos damage", s.phys_taken_as_chaos),
            ("body armour grants #% of physical damage from hits taken as fire damage", s.phys_taken_as_fire),
            ("#% of elemental damage from hits taken as chaos damage", s.ele_taken_as_chaos),
        ] {
            for stat in [Some(stat), self.from_hits_only(stat)].into_iter().flatten() {
                self.register_one(pattern, m(stat, ModType::Base, arg0));
            }
        }
        self.register_one("#% of physical damage taken as fire damage", m(s.phys_taken_as_fire, ModType::Base, arg0));
        self.register_one("#% of physical damage taken as cold damage", m(s.phys_taken_as_cold, ModType::Base, arg0));
        self.register_one("#% of physical damage taken as lightning damage", m(s.phys_taken_as_lightning, ModType::Base, arg0));
        self.register_one("#% of physical damage taken as chaos damage", m(s.phys_taken_as_chaos, ModType::Base, arg0));
        self.register_one("#% increased action speed", m(s.action_speed, ModType::Inc, arg0));
        self.register_one("your critical strike chance is lucky", m(s.crit_is_lucky, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("your critical hit chance is lucky", m(s.crit_is_lucky, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("#% reduced damage taken", m(s.damage_taken, ModType::Inc, ValueRef::NegArg(0)));
        self.register_one("#% less damage taken", m(s.damage_taken, ModType::More, ValueRef::NegArg(0)));
        for (element, stat) in [
            ("physical", s.phys_damage_taken),
            ("fire", s.fire_damage_taken),
            ("cold", s.cold_damage_taken),
            ("lightning", s.lightning_damage_taken),
            ("chaos", s.chaos_damage_taken),
        ] {
            self.register_one(&format!("#% less {element} damage taken"), m(stat, ModType::More, ValueRef::NegArg(0)));
        }
        for wording in [
            "you count as on low life while at #% of maximum life or below",
            "you count as on low life while at #% of maximum mana or below",
            "you are considered on low life while at #% of maximum life or below instead",
        ] {
            self.register_one(wording, m(s.low_life_percentage, ModType::Base, ValueRef::Fraction(0)));
        }
        self.register_one("#% increased damage taken", m(s.damage_taken, ModType::Inc, arg0));
        self.register_one("#% more damage taken", m(s.damage_taken, ModType::More, arg0));
        self.register_one(
            "enemies in your presence have no elemental resistances",
            m(s.ignore_ele_res, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one("transfiguration of body", m(s.transfig_body, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("transfiguration of mind", m(s.transfig_mind, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one("transfiguration of soul", m(s.transfig_soul, ModType::Flag, ValueRef::Const(1.0)));
        self.register_many(
            "#% increased maximum life, mana and global energy shield",
            &[
                m(s.life, ModType::Inc, arg0),
                m(s.mana, ModType::Inc, arg0),
                m(s.energy_shield, ModType::Inc, arg0),
            ],
        );
        self.register_one(
            "exposure you inflict applies at least #% to the affected resistance",
            m(s.exposure_min, ModType::Override, arg0),
        );
        self.register_one("#% increased exposure effect", m(s.exposure_effect, ModType::Inc, arg0));
        self.register_one("you can apply an additional curse", m(s.curse_limit, ModType::Base, ValueRef::Const(1.0)));
        self.register_one("you can apply # additional curses", m(s.curse_limit, ModType::Base, arg0));
        self.register_one("you have arcane surge", m(s.arcane_surge_flag, ModType::Flag, ValueRef::Const(1.0)));
        self.register_one(
            "#% more maximum lightning damage",
            ModTemplate {
                stat: s.max_light_damage,
                ty: ModType::More,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::new(),
            },
        );
        self.register_one(
            "nearby enemies have #% to fire resistance",
            m(s.enemy_fire_resist, ModType::Base, arg0),
        );
        self.register_one(
            "nearby enemies have #% to cold resistance",
            m(s.enemy_cold_resist, ModType::Base, arg0),
        );
        self.register_one(
            "nearby enemies have #% to lightning resistance",
            m(s.enemy_lightning_resist, ModType::Base, arg0),
        );
        self.register_one(
            "nearby enemies have #% to chaos resistance",
            m(s.enemy_chaos_resist, ModType::Base, arg0),
        );
        self.register_one(
            "damage penetrates fire resistance equal to your overcapped fire resistance, up to a maximum of #%",
            m(s.fire_pen_overcap, ModType::Override, arg0),
        );
        self.register_one(
            "marked enemy takes #% increased damage",
            ModTemplate {
                stat: s.enemy_damage_taken,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_marked,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "triggered spells deal #% increased spell damage",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::SPELL,
                keyword_flags: KeywordFlags::TRIGGERED,
                tags: SmallVec::new(),
            },
        );
        self.register_one(
            "deal up to #% more melee damage to enemies, based on proximity",
            mf(s.damage, ModType::More, arg0, ModFlags::MELEE),
        );
        self.register_one(
            "consecrated ground created during effect applies #% increased damage taken to enemies",
            m(s.enemy_damage_taken, ModType::Inc, arg0),
        );
        self.register_one("# to maximum runic ward", m(s.ward, ModType::Base, arg0));
        self.register_one("#% increased runic ward", m(s.ward, ModType::Inc, arg0));
        self.register_one("#% increased maximum runic ward", m(s.ward, ModType::Inc, arg0));
        self.register_one(
            "gain #% of maximum life as extra maximum runic ward",
            m(s.life_gain_as_ward, ModType::Base, arg0),
        );
        self.register_one(
            "modifiers to maximum fire resistance also grant maximum cold and lightning resistance",
            m(s.forged_in_flame, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "modifiers to maximum fire resistance also apply to maximum cold and lightning resistances",
            m(s.forged_in_flame, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "modifiers to fire resistance also grant cold and lightning resistance at #% of their value",
            m(s.coal_stoker, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "modifiers to fire resistance also apply to cold and lightning resistances at #% of their value",
            m(s.coal_stoker, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% chance to block spell damage for each #% overcapped chance to block attack damage",
            m(s.versatile_combatant, ModType::Base, arg0),
        );
        self.register_one(
            "#% chance to block attack damage per #% chance to block on equipped shield",
            m(s.block_per_5_shield_block, ModType::Base, arg0),
        );
        self.register_one(
            "#% chance to block spell damage per #% chance to block attack damage",
            m(s.spell_block_per_5_block, ModType::Base, arg0),
        );
        self.register_one(
            "bleeding you inflict deals damage #% faster",
            m(s.bleed_faster, ModType::Inc, arg0),
        );
        self.register_one(
            "nearby enemies are covered in ash",
            m(s.covered_in_ash, ModType::Base, ValueRef::Const(20.0)),
        );
        let mut ash_on_ignite = m(s.covered_in_ash, ModType::Base, ValueRef::Const(20.0));
        ash_on_ignite.tags.push(ModTag::Condition { id: self.conds.enemy_ignited, neg: false });
        self.register_one("cover enemies in ash for # seconds when you ignite them", ash_on_ignite);
        self.register_one(
            "far shot",
            m(s.far_shot, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% more maximum life if you have at least # life masteries allocated",
            m(s.life, ModType::More, arg0),
        );
        self.register_one(
            "#% increased physical attack damage while holding a shield",
            ModTemplate {
                stat: s.phys_damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::ATTACK,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.using_shield,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "projectile attack skills have #% increased critical strike chance",
            mf(s.crit_chance, ModType::Inc, arg0, ModFlags::ATTACK | ModFlags::PROJECTILE),
        );
        self.register_one(
            "projectile attack skills have #% to critical strike multiplier",
            mf(s.crit_multiplier, ModType::Base, arg0, ModFlags::ATTACK | ModFlags::PROJECTILE),
        );
        self.register_one(
            "#% increased damage for each time you've warcried recently",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_warcries_recently,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "#% increased damage for each of your aura or herald skills affecting you",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_auras_heralds,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "#% increased elemental damage with hits and ailments for each type of elemental ailment on enemy",
            ModTemplate {
                stat: s.elemental_damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::HIT | KeywordFlags::AILMENT,
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_ele_ailments_on_enemy,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_many(
            "adds # to # lightning damage for each shocked enemy youve killed recently",
            &[
                ModTemplate {
                    stat: s.lightning_min,
                    ty: ModType::Base,
                    value: arg0,
                    flags: ModFlags::empty(),
                    keyword_flags: KeywordFlags::empty(),
                    tags: SmallVec::from_slice(&[ModTag::Multiplier {
                        stat: s.mult_shocked_killed_recently,
                        div: 1.0,
                        limit: None,
                    }]),
                },
                ModTemplate {
                    stat: s.lightning_max,
                    ty: ModType::Base,
                    value: ValueRef::Arg(1),
                    flags: ModFlags::empty(),
                    keyword_flags: KeywordFlags::empty(),
                    tags: SmallVec::from_slice(&[ModTag::Multiplier {
                        stat: s.mult_shocked_killed_recently,
                        div: 1.0,
                        limit: None,
                    }]),
                },
            ],
        );
        self.register_one(
            "enemies take #% increased damage for each type of ailment you have inflicted on them",
            ModTemplate {
                stat: s.enemy_damage_taken,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_ailments_on_enemy,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_many(
            "#% increased armour from equipped helmet and gloves",
            &[
                m(s.armour_from_helmet, ModType::Inc, arg0),
                m(s.armour_from_gloves, ModType::Inc, arg0),
            ],
        );
        self.register_one(
            "base spell critical strike chance of spells is equal to that of main hand weapon",
            m(s.spell_crit_eq_weapon, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "spell critical strike chance bifurcates",
            mf(s.bifurcate_crit, ModType::Flag, ValueRef::Const(1.0), ModFlags::SPELL),
        );
        self.register_one(
            "critical strike chance bifurcates",
            m(s.bifurcate_crit, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "increases and reductions to minion damage also affect you",
            m(s.minion_dmg_applies_to_player, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "skills supported by nightblade have #% increased effect of elusive",
            m(s.nightblade_elusive_effect, ModType::Inc, arg0),
        );
        self.register_one(
            "#% more damage while there is at most one rare or unique enemy nearby",
            ModTemplate {
                stat: s.damage,
                ty: ModType::More,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_rare_or_unique,
                    neg: false,
                }]),
            },
        );
        self.register_many(
            "enemies ignited or chilled by you have #% to elemental resistances",
            &[
                m(s.enemy_fire_resist, ModType::Base, arg0),
                m(s.enemy_cold_resist, ModType::Base, arg0),
                m(s.enemy_lightning_resist, ModType::Base, arg0),
            ],
        );
        self.register_one(
            "#% increased critical strike chance for each mine detonated recently, up to #%",
            m(s.crit_chance, ModType::Inc, ValueRef::Arg(1)),
        );
        self.register_one(
            "#% to critical strike multiplier for each mine detonated recently, up to #%",
            m(s.crit_multiplier, ModType::Base, ValueRef::Arg(1)),
        );
        self.register_one(
            "enemies permanently take #% increased damage for each second they've ever been chilled by you, up to a maximum of #%",
            ModTemplate {
                stat: s.enemy_damage_taken,
                ty: ModType::Inc,
                value: ValueRef::Arg(1),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_chilled,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "body armour grants #% to fire resistance",
            m(s.fire_resist, ModType::Base, arg0),
        );
        self.register_one(
            "body armour grants #% increased maximum life",
            m(s.life, ModType::Inc, arg0),
        );
        self.register_one(
            "#% increased attack damage per # armour or evasion rating on shield",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::ATTACK,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.armour_plus_evasion_on_shield,
                    div: 75.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "you take #% of damage from blocked hits",
            m(s.block_effect_taken, ModType::Base, arg0),
        );
        self.register_one(
            "gain #% of missing unreserved life before being hit by an enemy",
            m(s.missing_life_before_hit, ModType::Base, arg0),
        );
        self.register_one(
            "you can have an additional brand attached to an enemy",
            m(s.brands_attached_max, ModType::Base, ValueRef::Const(1.0)),
        );
        self.register_one(
            "nearby enemies have #% increased effect of curses on them",
            m(s.curse_effect, ModType::Inc, arg0),
        );
        self.register_one(
            "#% increased damage with shield skills",
            m(s.shield_skill_damage, ModType::Inc, arg0),
        );
        self.register_one(
            "#% increased damage with shield skills per #% chance to block attack damage",
            m(s.shield_skill_dmg_per_2_block, ModType::Base, arg0),
        );
        self.register_one(
            "#% increased grenade damage",
            m(s.grenade_damage, ModType::Inc, arg0),
        );
        self.register_one(
            "#% increased cooldown recovery rate for grenade skills",
            m(s.grenade_cdr, ModType::Inc, arg0),
        );
        self.register_one(
            "never deal critical hits",
            m(s.never_crit, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "accuracy rating is doubled",
            m(s.accuracy, ModType::More, ValueRef::Const(100.0)),
        );
        self.register_one(
            "chaos resistance is doubled",
            m(s.chaos_res_doubled, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% increased elemental damage per #% fire, cold, or lightning resistance above #%",
            m(s.ele_dmg_per_res_above_75, ModType::Base, arg0),
        );
        self.register_one(
            "damage penetrates #% fire resistance per #% overcapped fire resistance",
            m(s.fire_pen_per_overcap_fire_res, ModType::Base, arg0),
        );
        self.register_many(
            "# to # added attack chaos damage per # maximum mana",
            &[
                m(s.atk_chaos_min_per_100_mana, ModType::Base, arg0),
                m(s.atk_chaos_max_per_100_mana, ModType::Base, ValueRef::Arg(1)),
            ],
        );
        self.register_one(
            "#% increased effect of herald buffs on you",
            m(s.herald_buff_effect, ModType::Inc, arg0),
        );
        self.register_one(
            "#% increased damage for each herald affecting you",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_heralds,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "projectiles deal #% more hit damage to targets in the first # metres of their movement, scaling down with distance travelled to reach #% after # metres",
            mf(s.damage, ModType::More, arg0, ModFlags::PROJECTILE | ModFlags::HIT),
        );
        self.register_one(
            "enemies frozen by you have #% to cold resistance",
            ModTemplate {
                stat: s.enemy_cold_resist,
                ty: ModType::Base,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_frozen,
                    neg: false,
                }]),
            },
        );
        let mut one_hand_speed = m(s.speed, ModType::More, arg0);
        for var in ["UsingOneHandedWeapon", "OffHandIsEmpty"] {
            let id = self.ensure_cond(var);
            one_hand_speed.tags.push(ModTag::Condition { id, neg: false });
        }
        self.register_one(
            "#% more skill speed while off hand is empty and you have a one-handed martial weapon equipped in your main hand",
            one_hand_speed,
        );
        self.register_one(
            "enemies within # metres are intimidated while you have rage",
            m(s.intimidate_while_rage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain # rage on melee hit",
            m(s.can_gain_rage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain # rage on attack hit",
            m(s.can_gain_rage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain # rage on hit",
            m(s.can_gain_rage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain # rage on hit with axes",
            m(s.can_gain_rage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain # rage on melee axe hit",
            m(s.can_gain_rage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "gain # rage when hit by an enemy",
            m(s.can_gain_rage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "attacks with this weapon have added maximum lightning damage equal to #% of player's maximum energy shield",
            m(s.weapon_max_light_pct_of_es, ModType::Base, arg0),
        );
        self.register_one(
            "gain #% of damage as fire damage per #% chance to block",
            m(s.all_as_extra_fire_per_block, ModType::Base, arg0),
        );
        self.register_one(
            "gain #% of damage as extra physical damage",
            m(s.all_as_extra_phys, ModType::Base, arg0),
        );
        self.register_one(
            "repeatable attacks with this bow repeat # times if no enemies are in your presence",
            m(s.guaranteed_repeats, ModType::Base, arg0),
        );
        self.register_one(
            "recover #% of missing life before being hit by an enemy",
            m(s.missing_life_before_hit, ModType::Base, arg0),
        );
        self.register_one(
            "attacks with this weapon have #% chance to deal triple damage",
            mf(s.triple_damage_chance, ModType::Base, arg0, ModFlags::ATTACK),
        );
        self.register_one(
            "#% chance to deal triple damage",
            m(s.triple_damage_chance, ModType::Base, arg0),
        );
        self.register_one(
            "enemies ignited by you during effect take #% increased damage",
            ModTemplate {
                stat: s.enemy_damage_taken,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Condition {
                    id: self.conds.enemy_ignited,
                    neg: false,
                }]),
            },
        );
        self.register_one(
            "strength's damage bonus applies to all spell damage as well",
            m(s.iron_will, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% of lightning damage converted to chaos damage",
            m(s.lightning_to_chaos, ModType::Base, arg0),
        );
        self.register_one(
            "poisons you inflict deal damage #% faster",
            m(s.poison_faster, ModType::Inc, arg0),
        );
        self.register_one(
            "#% chance to inflict an additional poison on the same target when you inflict poison",
            m(s.additional_poison_chance, ModType::Base, arg0),
        );
        self.register_one(
            "curse enemies with temporal chains on hit",
            m(s.temporal_chains_on_hit, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "your movement speed is #% of its base value",
            m(s.movement_speed, ModType::Override, ValueRef::Fraction(0)),
        );
        for wording in [
            "nearby enemy monsters have at least #% of life reserved",
            "enemy monsters within 3 metres have at least #% of life reserved",
            "reserves #% of nearby enemy monsters' life",
        ] {
            self.register_one(wording, m(s.enemy_life_reserved, ModType::Base, arg0));
        }
        self.register_one(
            "#% increased damage with poison if you have at least # dexterity",
            ModTemplate {
                stat: s.poison_damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::StatThreshold {
                    stat: s.dex_stat,
                    threshold: 300.0,
                    upper: false,
                }]),
            },
        );
        self.register_one(
            "#% increased poison duration if you have at least # intelligence",
            ModTemplate {
                stat: s.duration,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::AILMENT,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::StatThreshold {
                    stat: s.int_stat,
                    threshold: 150.0,
                    upper: false,
                }]),
            },
        );
        self.register_one("# to maximum endurance charge", m(s.endurance_charges_max, ModType::Base, arg0));
        self.register_one("# to maximum frenzy charge", m(s.frenzy_charges_max, ModType::Base, arg0));
        self.register_one("# to maximum power charge", m(s.power_charges_max, ModType::Base, arg0));
        self.register_one(
            "you count as on low life",
            m(s.count_as_low_life, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "deal up to #% more damage to enemies based on their missing concentration",
            m(s.damage, ModType::More, arg0),
        );
        self.register_one(
            "#% increased damage per # of your lowest attribute",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.lowest_attr,
                    div: 5.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "projectiles deal #% increased damage with hits against enemies within #m",
            mf(s.damage, ModType::Inc, arg0, ModFlags::PROJECTILE | ModFlags::HIT),
        );
        self.register_one(
            "projectiles have #% increased critical damage bonus against enemies within #m",
            mf(s.crit_multiplier, ModType::Inc, arg0, ModFlags::PROJECTILE),
        );
        self.register_one(
            "gain #% of evasion rating as extra armour",
            m(s.eva_as_extra_armour, ModType::Base, arg0),
        );
        self.register_one(
            "gain #% base chance to block from equipped shield instead of the shield's value",
            m(s.shield_base_block_override, ModType::Override, arg0),
        );
        self.register_one(
            "if you've attacked recently, you and allies within # metres have #% chance to block attack damage",
            m(s.block_chance, ModType::Base, ValueRef::Arg(1)),
        );
        self.register_one(
            "if you've cast a spell recently, you and allies within # metres have #% chance to block spell damage",
            m(s.spell_block_chance, ModType::Base, ValueRef::Arg(1)),
        );
        self.register_one(
            "#% of damage from hits is taken from your sentinel of radiance's life before you",
            m(s.damage_taken, ModType::More, ValueRef::NegArg(0)),
        );
        for line in ["your offering skills also affect you", "offering skills triggered this way also affect you"] {
            self.register_one(line, m(s.offerings_affect_player, ModType::Flag, ValueRef::Const(1.0)));
        }
        self.register_one("your offerings have #% increased effect on you", m(s.offering_effect_on_player, ModType::Inc, arg0));
        self.register_one(
            "your offerings have #% reduced effect on you",
            m(s.offering_effect_on_player, ModType::Inc, ValueRef::NegArg(0)),
        );
        self.register_one(
            "increases and reductions to minion attack speed also affect you",
            m(s.minion_speed_applies_to_player, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% more accuracy rating at close range",
            m(s.accuracy, ModType::More, arg0),
        );
        self.register_one(
            "#% increased accuracy rating while you have an ally within # metres",
            m(s.accuracy, ModType::Inc, arg0),
        );
        self.register_one(
            "remnants you create have #% increased effect",
            m(s.remnant_effect, ModType::Inc, arg0),
        );
        self.register_one(
            "all flames of chayula that you manifest are purple",
            m(s.purple_flames_only, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% increased effect of fully broken armour",
            m(s.fully_broken_armour_effect, ModType::Inc, arg0),
        );
        self.register_one(
            "fully broken armour you inflict increases all damage taken from hits instead",
            m(s.fully_broken_armour_all_hits, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% of armour also applies to fire damage",
            m(s.armour_applies_to_fire_pct, ModType::Base, arg0),
        );
        self.register_one(
            "#% of armour also applies to cold damage",
            m(s.armour_applies_to_cold_pct, ModType::Base, arg0),
        );
        self.register_one(
            "#% of armour also applies to lightning damage",
            m(s.armour_applies_to_light_pct, ModType::Base, arg0),
        );
        self.register_one(
            "battlemage",
            m(s.battlemage, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "enemies chilled by your hits have cold damage taken increased by chill effect",
            m(s.chill_cold_taken, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "auras from your skills have #% increased effect on you",
            m(s.own_aura_effect_on_self, ModType::Inc, arg0),
        );
        self.register_one(
            "chance to suppress spell damage is lucky",
            m(s.spell_suppression_lucky, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "enemies take #% increased damage for each elemental ailment type among your ailments on them",
            ModTemplate {
                stat: s.enemy_damage_taken,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.mult_ele_hit_ailments,
                    div: 1.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "#% increased attack damage per # item armour and evasion on equipped shield",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: arg0,
                flags: ModFlags::ATTACK,
                keyword_flags: KeywordFlags::empty(),
                tags: SmallVec::from_slice(&[ModTag::Multiplier {
                    stat: s.armour_plus_evasion_on_shield,
                    div: 75.0,
                    limit: None,
                }]),
            },
        );
        self.register_one(
            "elemental resistances are capped by your highest maximum elemental resistance instead",
            m(s.melding_of_the_flesh, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% of elemental damage taken as chaos damage",
            m(s.ele_taken_as_chaos, ModType::Base, arg0),
        );
        self.register_many(
            "#% of cold and lightning damage taken as fire damage",
            &[
                m(s.cold_taken_as_fire, ModType::Base, arg0),
                m(s.light_taken_as_fire, ModType::Base, arg0),
            ],
        );
        self.register_one(
            "chance to evade hits is based off of #% of your ward instead of your evasion rating",
            m(s.evade_from_ward, ModType::Base, arg0),
        );
        self.register_one(
            "physical damage reduction from hits is based off of #% of your ward instead of your armour",
            m(s.phys_reduction_from_ward, ModType::Base, arg0),
        );
        self.register_one(
            "armour applies to fire, cold and lightning damage taken from hits instead of physical damage",
            m(s.armour_applies_to_ele_instead, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "#% less cold resistance",
            m(s.cold_resist, ModType::More, ValueRef::NegArg(0)),
        );
        self.register_one(
            "#% less lightning resistance",
            m(s.lightning_resist, ModType::More, ValueRef::NegArg(0)),
        );
        self.register_many(
            "#% less armour and evasion rating",
            &[
                m(s.armour, ModType::More, ValueRef::NegArg(0)),
                m(s.evasion, ModType::More, ValueRef::NegArg(0)),
            ],
        );
        self.register_many(
            "#% additional elemental resistances",
            &[
                m(s.fire_resist, ModType::Base, arg0),
                m(s.cold_resist, ModType::Base, arg0),
                m(s.lightning_resist, ModType::Base, arg0),
                m(s.shared_elemental_resist, ModType::Base, arg0),
            ],
        );
        self.register_one(
            "#% more melee physical damage",
            mf(s.phys_damage, ModType::More, arg0, ModFlags::MELEE),
        );
        self.register_one(
            "#% more maximum physical attack damage",
            mf(s.max_phys_damage, ModType::More, arg0, ModFlags::ATTACK),
        );
        self.register_one(
            "#% less minimum physical attack damage",
            mf(s.min_phys_damage, ModType::More, ValueRef::NegArg(0), ModFlags::ATTACK),
        );
        self.register_one(
            "life that would be lost by taking damage is instead reserved until you take no damage to life for # seconds",
            m(s.damage_reserves_life, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "you have your maximum fortification",
            m(s.always_max_fortification, ModType::Flag, ValueRef::Const(1.0)),
        );
        self.register_one(
            "# to maximum fortification",
            m(s.max_fortification, ModType::Base, arg0),
        );
        self.register_one(
            "#% more armour and evasion rating per fortification above 20",
            m(s.armour_eva_more_per_fort_above_20, ModType::Base, arg0),
        );
        self.register_one(
            "#% increased attack speed per fortification above 20",
            m(s.atk_speed_per_fort_above_20, ModType::Base, arg0),
        );
        self.register_one(
            "if you've impaled an enemy recently, you and nearby allies have # to armour",
            m(s.armour_if_impaled_recently, ModType::Base, arg0),
        );
        self.register_one(
            "pride has #% increased aura effect",
            m(s.pride_aura_effect, ModType::Inc, arg0),
        );
        self.register_one(
            "impales you inflict last # additional hits while using pride",
            m(s.pride_impale_stacks, ModType::Base, arg0),
        );
        self.register_one(
            "base critical hit chance for spells is #%",
            m(s.spell_base_crit_override, ModType::Override, arg0),
        );
        self.register_one(
            "meta skills gain #% increased energy",
            m(s.energy_generated, ModType::Inc, arg0),
        );
        self.register_one(
            "lightning damage with non-critical strikes is lucky",
            m(s.lucky_lightning_chance, ModType::Base, ValueRef::Const(100.0)),
        );
        self.register_one(
            "#% increased global physical damage",
            m(s.phys_damage, ModType::Inc, arg0),
        );
        self.register_one(
            "2% increased damage per 5 of your lowest attribute",
            ModTemplate {
                stat: s.damage,
                ty: ModType::Inc,
                value: ValueRef::Const(2.0),
                flags: ModFlags::empty(),
                keyword_flags: KeywordFlags::empty(),
                tags: smallvec::smallvec![ModTag::Multiplier {
                    stat: s.lowest_attr,
                    div: 5.0,
                    limit: None,
                }],
            },
        );
    }
}

fn parse_per_stat(tail: &str, stats: &WellKnownStats) -> Option<ModTag> {
    let mut parts = tail.split_whitespace();
    let div_tok = parts.next()?;
    let div: f64 = div_tok.parse().ok()?;
    let stat_word = parts.next()?;
    if parts.next().is_some() {
        return None;
    }
    let stat = match stat_word {
        "strength" => stats.str_stat,
        "dexterity" => stats.dex_stat,
        "intelligence" => stats.int_stat,
        _ => return None,
    };
    Some(ModTag::Multiplier {
        stat,
        div,
        limit: None,
    })
}

// A line is read again without its first words, so its length bounds the stack a pasted item can use.
const LONGEST_LINE: usize = 4096;

const ENEMY_PRESENCE: [(&str, &str); 2] = [
    ("while a unique enemy is in your presence, ", "EnemyRareOrUnique"),
    ("while a pinnacle atlas boss is in your presence, ", "EnemyPinnacleBoss"),
];
const MAX_LEADING_NUMBERS: usize = 2;

fn split_leading_numbers(text: &str, count: usize) -> Option<(String, SmallVec<[f64; 4]>)> {
    let mut key = String::with_capacity(text.len());
    let mut values = SmallVec::new();
    let mut rest = text;
    for _ in 0..count {
        let (head, value, tail) = split_leading_number(rest)?;
        key.push_str(head);
        key.push('#');
        values.push(value);
        rest = tail;
    }
    key.push_str(rest);
    Some((key, values))
}

fn split_leading_number(text: &str) -> Option<(&str, f64, &str)> {
    let bytes = text.as_bytes();
    let digit = bytes.iter().position(u8::is_ascii_digit)?;
    let start = if digit > 0 && matches!(bytes[digit - 1], b'+' | b'-') { digit - 1 } else { digit };
    let len = bytes[digit..]
        .iter()
        .position(|b| !b.is_ascii_digit() && *b != b'.')
        .unwrap_or(bytes.len() - digit);
    let value = text[start..digit + len].parse().ok()?;
    Some((&text[..start], value, &text[digit + len..]))
}

pub fn normalize_numbers(text: &str) -> (String, SmallVec<[f64; 4]>) {
    let bytes = text.as_bytes();
    let mut out = String::with_capacity(text.len());
    let mut nums = SmallVec::new();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        let is_signed_num = (b == b'+' || b == b'-')
            && i + 1 < bytes.len()
            && bytes[i + 1].is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());
        let is_unsigned_num = b.is_ascii_digit()
            && (i == 0 || !bytes[i - 1].is_ascii_alphanumeric());

        if is_signed_num || is_unsigned_num {
            let start = i;
            if b == b'+' || b == b'-' {
                i += 1;
            }
            while i < bytes.len() && bytes[i].is_ascii_digit() {
                i += 1;
            }
            if i + 1 < bytes.len() && bytes[i] == b'.' && bytes[i + 1].is_ascii_digit() {
                i += 1;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
            }
            if let Ok(v) = text[start..i].parse::<f64>() {
                nums.push(v);
                out.push('#');
                continue;
            }
            out.push_str(&text[start..i]);
        } else {
            let ch = text[i..].chars().next().unwrap_or('\0');
            out.push(ch);
            i += ch.len_utf8();
        }
    }
    (out, nums)
}

fn shared_aura_effect(lower: &str) -> Option<String> {
    let rest = lower.strip_prefix("you and ")?;
    let rest = match rest.strip_prefix("nearby allies ") {
        Some(rest) => rest,
        None => rest.strip_prefix("allies within ")?.split_once(" metres ")?.1,
    };
    let effect = ["have ", "gain ", "deal ", "grant "].iter().find_map(|verb| rest.strip_prefix(verb))?;
    Some(match effect.split_once(" additional ") {
        Some((range, kind)) if kind.ends_with(" damage") => format!("adds {range} {kind}"),
        _ => effect.to_string(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{EvalContext, ModDb, NoopBreakdown};

    #[test]
    fn a_note_adds_to_its_line_and_does_not_count() {
        let mut interner = StatInterner::new();
        let mut parser = ModParser::new(&mut interner);
        let added = parser.keep_stats(&mut interner, ["OnlyShownStat"]);
        let stat = parser.extra_stats["OnlyShownStat"];
        let note = || smallvec::smallvec![Modifier::new(stat, ModType::Base, 1.0)];
        parser.take_notes(&added, |parser| {
            parser.register_exact("+45 to maximum life", note());
            parser.register_exact("a line that is only shown", note());
        });
        let life = parser.parse_line("+45 to maximum Life", 1);
        assert_eq!(life.mods.len(), 2);
        assert!(parser.any_counts(&life.mods) && parser.knows("+45 to maximum Life", &life));
        let shown = parser.parse_line("A line that is only shown", 1);
        assert_eq!(shown.mods.len(), 1);
        assert!(shown.recognized && !parser.any_counts(&shown.mods) && !parser.knows("A line that is only shown", &shown));
    }

    #[test]
    fn a_very_long_line_does_not_use_up_the_stack() {
        let read = |repeats: usize| {
            let line = format!("{}+45 to maximum Life", ENEMY_PRESENCE[0].0.repeat(repeats));
            let parser = ModParser::new(&mut StatInterner::new());
            let thread = std::thread::Builder::new().stack_size(2 << 20);
            thread.spawn(move || parser.parse_line(&line, 1).recognized).unwrap().join().unwrap()
        };
        assert!(read(1) && read(90));
        assert!(!read(200_000));
    }

    #[test]
    fn parses_positive_negative_conditional_and_per_stat_mods() {
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);

        let r1 = parser.parse_line("+45 to maximum Life", 1);
        assert!(r1.recognized);
        assert_eq!(r1.mods[0].value, 45.0);
        assert_eq!(r1.mods[0].ty, ModType::Base);

        let r2 = parser.parse_line("15% reduced Attack Speed", 2);
        assert!(r2.recognized);
        assert_eq!(r2.mods[0].value, -15.0);
        assert!(r2.mods[0].flags.contains(ModFlags::ATTACK));

        let r3 = parser.parse_line("Adds 14 to 25 Physical Damage to Attacks", 3);
        assert!(r3.recognized);
        assert_eq!(r3.mods.len(), 2);
        assert_eq!(r3.mods[0].value, 14.0);
        assert_eq!(r3.mods[1].value, 25.0);
        assert!(r3.mods[0].flags.contains(ModFlags::ATTACK));

        let r4 = parser.parse_line("60% increased Damage with Hits against Enemies that are on Low Life", 4);
        assert!(r4.recognized);
        assert_eq!(r4.mods[0].value, 60.0);
        assert_eq!(r4.mods[0].tags.len(), 1);

        let r5 = parser.parse_line("2% increased Armour per 10 Strength", 5);
        assert!(r5.recognized);
        let mut db = ModDb::with_stat_capacity(interner.len());
        db.extend(r5.mods);
        let mut ctx = EvalContext::default();
        ctx.set_stat_value(parser.stats.str_stat, 250.0);
        let inc = db
            .overlay(&[])
            .sum(ModType::Inc, parser.stats.armour, &ctx, &mut NoopBreakdown);
        assert!((inc - 50.0).abs() < 1e-9);
    }

    #[test]
    fn parses_high_share_of_real_poe2_and_poe1_passive_tree_stats() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);

        for (label, rel) in [
            ("poe2", "trees/poe2/1_0/tree.json"),
            ("poe1", "src-tauri/resources/pob1/TreeData/3_30/tree.json"),
        ] {
            let path = root.join(rel);
            if !path.is_file() {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            let v: serde_json::Value = serde_json::from_str(&text).unwrap();
            let nodes = v["nodes"].as_object().unwrap();
            let (mut total, mut hit) = (0usize, 0usize);
            for node in nodes.values() {
                if let Some(stats) = node.get("stats").and_then(|s| s.as_array()) {
                    for s in stats {
                        if let Some(line) = s.as_str() {
                            total += 1;
                            if parser.parse_line(line, 0).recognized {
                                hit += 1;
                            }
                        }
                    }
                }
            }
            let pct = (hit as f64 / total.max(1) as f64) * 100.0;
            assert!(
                pct >= 45.0,
                "{label} tree parse coverage too low: {hit}/{total} ({pct:.1}%)"
            );
        }
    }
}
