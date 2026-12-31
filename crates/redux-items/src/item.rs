use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use crate::data::{Affix, Base, ItemData, Pool, RareLike};
use crate::number::{text, to_number};
use crate::parser::{Mod, Parsed};
use crate::pattern;
use crate::range::Range;
use crate::val::Val;

pub type Ids = BTreeSet<u32>;
pub type Stats = BTreeMap<String, Val>;

pub mod flag {
    pub const CRAFTED: u32 = 1;
    pub const CUSTOM: u32 = 1 << 1;
    pub const DISABLED: u32 = 1 << 2;
    pub const ENCHANT: u32 = 1 << 3;
    pub const FRACTURED: u32 = 1 << 4;
    pub const IMPLICIT: u32 = 1 << 5;
    pub const DESECRATED: u32 = 1 << 6;
    pub const MUTATED: u32 = 1 << 7;
    pub const RUNE: u32 = 1 << 8;
    pub const UNSCALABLE: u32 = 1 << 9;
    pub const PREFIX: u32 = 1 << 10;
    pub const SUFFIX: u32 = 1 << 11;
    pub const CRUCIBLE: u32 = 1 << 12;
    pub const EATER: u32 = 1 << 13;
    pub const EXARCH: u32 = 1 << 14;
    pub const SCOURGE: u32 = 1 << 15;
    pub const SYNTHESIS: u32 = 1 << 16;
    pub const UNVEILED: u32 = 1 << 17;
    pub const VESTIGIAL: u32 = 1 << 18;
    pub const BONDED: u32 = 1 << 19;
    pub const FROM_IDOL_UNLOCK: u32 = 1 << 20;
    pub const RUNE_EFFECT_APPLIED: u32 = 1 << 21;
    pub const ADDED_FROM_BASE: u32 = 1 << 22;
    pub const SLIDER: u32 = 1 << 23;
    pub const RANGE_FROM_VALUE: u32 = 1 << 24;

    pub fn named(name: &str, poe2: bool) -> Option<u32> {
        Some(match name {
            "crafted" => CRAFTED,
            "custom" => CUSTOM,
            "disabled" => DISABLED,
            "enchant" => ENCHANT,
            "fractured" => FRACTURED,
            "implicit" => IMPLICIT,
            "mutated" => MUTATED,
            "unscalable" => UNSCALABLE,
            "prefix" => PREFIX,
            "suffix" => SUFFIX,
            "desecrated" if poe2 => DESECRATED,
            "rune" if poe2 => RUNE,
            "crucible" if !poe2 => CRUCIBLE,
            "eater" if !poe2 => EATER,
            "exarch" if !poe2 => EXARCH,
            "scourge" if !poe2 => SCOURGE,
            "synthesis" if !poe2 => SYNTHESIS,
            "unveiled" if !poe2 => UNVEILED,
            "vestigial" if !poe2 => VESTIGIAL,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Default)]
pub struct ModLine {
    pub line: String,
    pub flags: u32,
    pub mod_tags: Vec<String>,
    pub range: Option<f64>,
    pub corrupted_range: Option<f64>,
    pub value_scalar: Option<f64>,
    pub display_scalar: Option<f64>,
    pub order: Option<f64>,
    pub parsed: Option<Arc<Parsed>>,
    pub extra: Option<String>,
    pub variants: Option<Ids>,
    pub versions: Option<Ids>,
    pub groups: Option<Ids>,
    pub bases: Option<Ids>,
    pub mod_group: Option<String>,
    pub mod_id: Option<String>,
    pub new_mod_id: Option<String>,
    pub augment_type: Option<String>,
    pub augment_override: Option<String>,
    pub soul_core_type: Option<String>,
}

impl ModLine {
    pub fn is(&self, bits: u32) -> bool {
        self.flags & bits != 0
    }

    pub fn set(&mut self, bits: u32, on: bool) {
        if on {
            self.flags |= bits;
        } else {
            self.flags &= !bits;
        }
    }

    pub fn mods(&self) -> &[Mod] {
        self.parsed.as_ref().and_then(|p| p.mods.as_deref()).unwrap_or(&[])
    }

    pub fn from_text(data: &ItemData, line: &str) -> Self {
        let parsed = data.parse(line);
        ModLine { line: line.to_string(), extra: parsed.extra.clone(), parsed: Some(parsed), ..Default::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AffixSlot {
    pub mod_id: String,
    pub range: Option<Range>,
    pub flags: u32,
}

impl AffixSlot {
    pub fn none() -> Self {
        AffixSlot { mod_id: "None".into(), ..Default::default() }
    }

    pub fn is_none(&self) -> bool {
        self.mod_id == "None"
    }
}

#[derive(Clone, Debug, Default)]
pub struct AffixList {
    pub slots: Vec<AffixSlot>,
    pub limit: Option<f64>,
}

#[derive(Clone, Debug)]
pub struct Magnitude {
    pub tags: Vec<String>,
    pub any_tags: Option<[&'static str; 2]>,
    pub quality: f64,
    pub multiplier: Option<f64>,
    pub kind: Option<String>,
    pub source: ModLine,
}

#[derive(Clone, Debug, Default)]
pub struct Requirements {
    pub level: Option<f64>,
    pub natural_level: Option<f64>,
    pub rune_level: f64,
    pub str: f64,
    pub dex: f64,
    pub int: f64,
    pub str_mod: f64,
    pub dex_mod: f64,
    pub int_mod: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Socket {
    pub color: char,
    pub group: u32,
}

pub const INFLUENCES: [(&str, &str); 8] = [
    ("shaper", "Shaper"),
    ("elder", "Elder"),
    ("adjudicator", "Warlord"),
    ("basilisk", "Hunter"),
    ("crusader", "Crusader"),
    ("eyrie", "Redeemer"),
    ("cleansing", "Searing Exarch"),
    ("tangle", "Eater of Worlds"),
];

pub const AFFIX_FLAGS: [(&str, u32); 3] = [("fractured", flag::FRACTURED), ("desecrated", flag::DESECRATED), ("crafted", flag::CRAFTED)];

const POE2_CATALYSTS: [(&str, &str, &[&str]); 13] = [
    ("Flesh", "Life", &["life"]),
    ("Neural", "Mana", &["mana"]),
    ("Carapace", "Defence", &["defences", "armour", "evasion", "energy_shield"]),
    ("Uul-Netol's", "Physical", &["physical"]),
    ("Xoph's", "Fire", &["fire"]),
    ("Tul's", "Cold", &["cold"]),
    ("Esh's", "Lightning", &["lightning"]),
    ("Chayula's", "Chaos", &["chaos"]),
    ("Reaver", "Attack", &["attack"]),
    ("Sibilant", "Caster", &["caster"]),
    ("Skittering", "Speed", &["speed"]),
    ("Adaptive", "Attribute", &["attribute"]),
    ("Necrotic", "Minion", &["minion"]),
];

const POE1_CATALYSTS: [(&str, &str, &[&str]); 12] = [
    ("Abrasive", "Attack", &["attack"]),
    ("Accelerating", "Speed", &["speed"]),
    ("Dextral", "Suffix", &["suffix"]),
    ("Fertile", "Life and Mana", &["life", "mana", "resource"]),
    ("Imbued", "Caster", &["caster"]),
    ("Intrinsic", "Attribute", &["jewellery_attribute", "attribute"]),
    ("Noxious", "Physical and Chaos", &["physical_damage", "chaos_damage"]),
    ("Prismatic", "Resistance", &["jewellery_resistance", "resistance"]),
    ("Sinistral", "Prefix", &["prefix"]),
    ("Tempering", "Defence", &["jewellery_defense", "defences", "armour", "evasion", "energyshield"]),
    ("Turbulent", "Elemental", &["jewellery_elemental", "elemental_damage"]),
    ("Unstable", "Critical", &["critical"]),
];

pub fn catalysts(poe2: bool) -> &'static [(&'static str, &'static str, &'static [&'static str])] {
    if poe2 {
        &POE2_CATALYSTS
    } else {
        &POE1_CATALYSTS
    }
}

pub fn catalyst_scalar(poe2: bool, catalyst: Option<usize>, line: &ModLine, quality: Option<f64>) -> f64 {
    if line.is(flag::UNSCALABLE) || line.mod_tags.is_empty() {
        return 1.0;
    }
    let Some((_, _, tags)) = catalyst.and_then(|c| catalysts(poe2).get(c.checked_sub(1)?)) else {
        return 1.0;
    };
    let matches = tags.iter().any(|tag| {
        line.mod_tags.iter().any(|t| t == tag) || (*tag == "prefix" && line.is(flag::PREFIX)) || (*tag == "suffix" && line.is(flag::SUFFIX))
    });
    if matches {
        (100.0 + quality.unwrap_or(20.0)) / 100.0
    } else {
        1.0
    }
}

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: Option<i64>,
    pub raw: String,
    pub name: String,
    pub title: Option<String>,
    pub name_prefix: String,
    pub name_suffix: String,
    pub rarity: String,
    pub base: Option<Arc<Base>>,
    pub base_name: Option<String>,
    pub kind: Option<String>,
    pub foil: Option<String>,
    pub quality: Option<f64>,
    pub crafted_quality: Option<f64>,
    pub catalyst: Option<usize>,
    pub catalyst_quality: Option<f64>,
    pub item_level: Option<f64>,
    pub talisman_tier: Option<f64>,
    pub memory_strands: Option<f64>,
    pub intangibility: Option<f64>,
    pub limit: Option<f64>,
    pub charm_limit: Option<f64>,
    pub spirit: Option<f64>,
    pub unique_id: Option<String>,
    pub league: Option<String>,
    pub source: Option<String>,
    pub note: Option<String>,
    pub class_restriction: Option<String>,
    pub unreleased: bool,
    pub upgrade_paths: Vec<String>,
    pub corrupted: bool,
    pub double_corrupted: bool,
    pub mirrored: bool,
    pub sanctified: bool,
    pub split: bool,
    pub fractured: bool,
    pub synthesised: bool,
    pub desecrated: bool,
    pub mutated: bool,
    pub foulborn: bool,
    pub vestigial: bool,
    pub veiled: bool,
    pub scourge: bool,
    pub crucible: bool,
    pub implicit: bool,
    pub crafted: bool,
    pub has_mod_tags: bool,
    pub runic: bool,
    pub corruptible: bool,
    pub can_be_influenced: bool,
    pub advanced_copy: bool,
    pub influences: [bool; 8],
    pub sockets: Vec<Socket>,
    pub socket_count: usize,
    pub inferred_socket_count: Option<usize>,
    pub jewel_socket_count: usize,
    pub abyssal_socket_count: usize,
    pub socketed_jewel_effect: f64,
    pub selectable_socket_count: f64,
    pub runes: Vec<String>,
    pub rune_lines: Vec<ModLine>,
    pub enchant_lines: Vec<ModLine>,
    pub scourge_lines: Vec<ModLine>,
    pub class_lines: Vec<ModLine>,
    pub implicit_lines: Vec<ModLine>,
    pub explicit_lines: Vec<ModLine>,
    pub crucible_lines: Vec<ModLine>,
    pub buff_lines: Vec<ModLine>,
    pub base_lines: Vec<(String, ModLine)>,
    pub prefixes: AffixList,
    pub suffixes: AffixList,
    pub affix_limit: f64,
    pub affixes: Option<Arc<Pool>>,
    pub rare_like: Option<Arc<RareLike>>,
    pub requirements: Requirements,
    pub versions: Option<Vec<String>>,
    pub variants: Option<Vec<String>>,
    pub base_list: Option<Vec<String>>,
    pub base_type_ids: BTreeMap<u32, String>,
    pub selected_version: Option<u32>,
    pub selected_base: Option<u32>,
    pub variant: Option<u32>,
    pub has_alt: [bool; 5],
    pub alt: [Option<u32>; 5],
    pub allow_duplicate_variants: bool,
    pub variant_groups: BTreeMap<u32, BTreeMap<u32, Ids>>,
    pub group_selections: BTreeMap<u32, u32>,
    pub uses_groups: bool,
    pub magnitudes: Vec<Magnitude>,
    pub augment_override: Option<String>,
    pub soul_core_types: BTreeSet<String>,
    pub augment_effect: f64,
    pub soul_core_effect: f64,
    pub rune_effect: f64,
    pub idols_use_bonded: bool,
    pub jewel_radius_label: Option<String>,
    pub jewel_radius_index: Option<usize>,
    pub cluster: Val,
    pub cluster_skill: Option<String>,
    pub cluster_node_count: Option<f64>,
    pub default_socket: char,
    pub implicits_locked: bool,
    pub can_be_anointed: bool,
    pub can_have_catalyst: bool,
    pub extra_enchants: u8,
    pub crucible_tree: Option<&'static str>,
    pub eldritch: bool,
    pub all_influences: bool,
    pub no_caster: bool,
    pub no_attack: bool,
    pub only_damage: BTreeSet<&'static str>,
    pub armour: Stats,
    pub weapon: [Option<Stats>; 2],
    pub flask: Stats,
    pub charm: Stats,
    pub tincture: Stats,
    pub jewel: Stats,
    pub base_mods: Vec<Mod>,
    pub granted: Vec<Val>,
    pub from_database: bool,
    pub(crate) pending: Vec<(String, bool)>,
}

impl Item {
    pub fn is_unique(&self) -> bool {
        self.rarity == "UNIQUE" || self.rarity == "RELIC"
    }

    pub fn is_plain(&self) -> bool {
        self.rarity == "NORMAL" || self.rarity == "MAGIC"
    }

    pub fn kind(&self) -> &str {
        self.kind.as_deref().unwrap_or("")
    }

    pub fn has_groups(&self) -> bool {
        !self.variant_groups.is_empty()
    }

    pub fn grouped(&self, poe2: bool) -> bool {
        if poe2 {
            self.versions.is_some() || self.has_groups()
        } else {
            self.uses_groups
        }
    }

    pub fn independent_variants(&self) -> bool {
        self.versions.is_some() && self.variants.is_some() && !self.has_groups()
    }

    pub fn base_line(&self) -> Option<&ModLine> {
        let name = self.base_name.as_ref()?;
        self.base_lines.iter().find(|(n, _)| n == name).map(|(_, l)| l)
    }

    fn group_option_allowed(&self, group: u32, variant: u32) -> bool {
        let Some(versions) = self.variant_groups.get(&group).and_then(|g| g.get(&variant)) else {
            return false;
        };
        versions.contains(&0) || self.selected_version.is_some_and(|v| versions.contains(&v))
    }

    pub fn group_options(&self, group: u32, exclude_selected: bool) -> Vec<u32> {
        if !self.variant_groups.contains_key(&group) {
            return Vec::new();
        }
        let mut used = BTreeSet::new();
        if exclude_selected {
            for other in self.variant_groups.keys().filter(|g| **g != group) {
                if let Some(selected) = self.group_selections.get(other).filter(|v| self.group_option_allowed(*other, **v)) {
                    used.insert(*selected);
                }
            }
        }
        let count = self.variants.as_ref().map_or(0, Vec::len) as u32;
        (1..=count).filter(|v| self.group_option_allowed(group, *v) && !used.contains(v)).collect()
    }

    pub fn normalise_variants(&mut self, poe2: bool) {
        self.selected_version = match self.versions.as_ref().map_or(0, Vec::len) as u32 {
            0 => None,
            count => Some(self.selected_version.unwrap_or(count).min(count).max(1)),
        };
        if poe2 && self.independent_variants() {
            let count = self.variants.as_ref().map_or(0, Vec::len) as u32;
            self.variant = Some(self.variant.unwrap_or(count).min(count).max(1));
        }
        let groups = &self.variant_groups;
        self.group_selections.retain(|g, _| groups.contains_key(g));
        let (mut used, mut open) = (BTreeSet::new(), Vec::new());
        for group in self.variant_groups.keys() {
            if self.group_options(*group, false).is_empty() {
                continue;
            }
            match self.group_selections.get(group) {
                Some(selected) if self.group_option_allowed(*group, *selected) && !used.contains(selected) => {
                    used.insert(*selected);
                }
                _ => open.push(*group),
            }
        }
        for group in open {
            match self.group_options(group, false).into_iter().find(|v| !used.contains(v)) {
                Some(selected) => {
                    self.group_selections.insert(group, selected);
                    used.insert(selected);
                }
                None => {
                    self.group_selections.remove(&group);
                }
            }
        }
    }

    fn chosen_variants(&self) -> impl Iterator<Item = u32> + '_ {
        self.variant.into_iter().chain(self.has_alt.iter().zip(&self.alt).filter(|(has, _)| **has).filter_map(|(_, v)| *v))
    }

    pub fn line_active(&self, poe2: bool, line: &ModLine) -> bool {
        let selected = |list: &Option<Ids>, choice: Option<u32>| match list {
            Some(ids) => choice.is_some_and(|c| ids.contains(&c)),
            None => true,
        };
        if self.grouped(poe2) {
            if !selected(&line.versions, self.selected_version) {
                return false;
            }
            if poe2 && !selected(&line.bases, self.selected_base) {
                return false;
            }
            if let Some(groups) = &line.groups {
                let Some(variants) = &line.variants else {
                    return false;
                };
                if poe2 && line.line.is_empty() {
                    return false;
                }
                return groups.iter().any(|g| self.group_selections.get(g).is_some_and(|v| variants.contains(v)));
            }
            if !poe2 || !self.independent_variants() {
                return line.variants.is_none();
            }
        } else if poe2 && self.base_list.is_some() && !selected(&line.bases, self.selected_base) {
            return false;
        }
        match &line.variants {
            None => true,
            Some(ids) => self.chosen_variants().any(|v| ids.contains(&v)),
        }
    }

    pub fn line_count(&self, poe2: bool, line: &ModLine) -> usize {
        if poe2 && !self.line_active(poe2, line) {
            return 0;
        }
        match &line.variants {
            Some(ids) if self.allow_duplicate_variants && !(poe2 && self.has_groups()) => self.chosen_variants().filter(|v| ids.contains(v)).count(),
            _ => self.line_active(poe2, line) as usize,
        }
    }

    pub fn augment_types(&self) -> (String, String) {
        let Some(base) = &self.base else {
            return Default::default();
        };
        if let Some(over) = &self.augment_override {
            return ("armour".into(), over.clone());
        }
        let broad = if base.has("weapon") {
            "weapon"
        } else if base.has("armour") {
            "armour"
        } else if base.is_caster_weapon() {
            "caster"
        } else {
            ""
        };
        (broad.into(), base.kind.to_ascii_lowercase())
    }

    pub fn primary_slot(&self, poe2: bool) -> String {
        let Some(base) = &self.base else {
            return String::new();
        };
        let kind = base.kind.as_str();
        if base.has("weapon") || (poe2 && matches!(kind, "Wand" | "Sceptre" | "Staff")) {
            return "Weapon 1".into();
        }
        if kind == "Quiver" || (poe2 && base.tag("shield")) || (!poe2 && kind == "Shield") {
            return "Weapon 2".into();
        }
        match kind {
            "Ring" => "Ring 1".into(),
            "Flask" => "Flask 1".into(),
            "Tincture" if !poe2 => "Flask 1".into(),
            "Graft" if !poe2 => "Graft 1".into(),
            "Viscera" if !poe2 => {
                let part = base.tags.iter().find_map(|t| t.strip_prefix("viscera_")).unwrap_or("");
                crate::parser::first_upper(part)
            }
            _ => match base.sub_type.as_deref() {
                Some("Transcendent Leg") if poe2 => "Leg 1".into(),
                Some("Transcendent Arm") if poe2 => "Arm 1".into(),
                _ => kind.to_string(),
            },
        }
    }

    pub fn affix_list(&self, suffix: bool) -> &AffixList {
        if suffix {
            &self.suffixes
        } else {
            &self.prefixes
        }
    }

    pub fn affix_list_mut(&mut self, suffix: bool) -> &mut AffixList {
        if suffix {
            &mut self.suffixes
        } else {
            &mut self.prefixes
        }
    }

    pub fn spawn_weight(&self, affix: &Affix, include: &[&str], exclude: &[&str], base_tags: Option<&BTreeSet<String>>) -> f64 {
        let Some(base) = &self.base else {
            return 0.0;
        };
        if self.no_caster && affix.mod_tags.iter().any(|t| t == "caster") || self.no_attack && affix.mod_tags.iter().any(|t| t == "attack") {
            return 0.0;
        }
        if !self.only_damage.is_empty() {
            let blocked = ["fire", "cold", "lightning", "chaos", "physical"];
            if affix.mod_tags.iter().any(|t| blocked.contains(&t.as_str()) && !self.only_damage.contains(t.as_str())) {
                return 0.0;
            }
        }
        let tags = base_tags.unwrap_or(&base.tags);
        let influence_tags = base.raw.get("influenceTags");
        let influenced = |key: &str| INFLUENCES.iter().zip(&self.influences).any(|((name, _), on)| *on && influence_tags.get(name).as_str() == Some(key));
        let applies = |key: &str| (tags.contains(key) || include.contains(&key) || influenced(key)) && !exclude.contains(&key);
        let mut weight = 0.0;
        if let Some(at) = affix.weight_key.iter().position(|k| applies(k)) {
            weight = if influenced(&affix.weight_key[at]) && affix.affix.contains("Elevated") {
                1000.0
            } else {
                affix.weight_val.get(at).copied().unwrap_or(0.0)
            };
        }
        if let Some(at) = affix.weight_multiplier_key.iter().position(|k| applies(k)) {
            weight = weight * affix.weight_multiplier_val.get(at).copied().unwrap_or(100.0) / 100.0;
        }
        weight
    }

    pub fn can_have(&self, data: &ItemData, affix: &Affix, include: &[&str]) -> bool {
        if data.is_poe2() {
            return self.spawn_weight(affix, include, &[], None) > 0.0;
        }
        let mut include = include.to_vec();
        let title = self.title.as_deref().unwrap_or("");
        if data.rest.get("casterTagCrucibleUniques").has(title) {
            include.push("caster_unique_weapon");
        }
        if data.rest.get("minionTagCrucibleUniques").has(title) {
            include.push("minion_unique_weapon");
        }
        if let Some(rare) = self.rare_like.as_ref().filter(|r| !r.base_tags.is_empty()) {
            return rare.base_tags.iter().any(|tags| self.spawn_weight(affix, &include, &[], Some(tags)) > 0.0);
        }
        match self.crucible_tree {
            Some("support") => affix
                .weight_key
                .iter()
                .rposition(|k| k == "crucible_unique_staff")
                .is_some_and(|at| affix.weight_val.get(at).is_some_and(|w| *w != 0.0)),
            Some("shield") => self.spawn_weight(affix, &["crucible_unique_helmet", "shield"], &[], None) > 0.0,
            Some("sword") => self.spawn_weight(affix, &["two_hand_weapon"], &["one_hand_weapon"], None) > 0.0,
            _ => self.spawn_weight(affix, &include, &[], None) > 0.0,
        }
    }

    pub fn normalise_quality(&mut self, data: &ItemData) {
        let Some(base) = &self.base else {
            return;
        };
        if data.is_poe2() {
            let Some(most) = base.raw.get("quality").as_num() else {
                return;
            };
            match self.quality {
                None => self.quality = Some(0.0),
                Some(quality) if self.unique_id.is_none() && !self.corrupted && !self.mirrored && base.kind != "Charm" && quality < most => {
                    self.quality = Some(data.default_quality);
                }
                _ => {}
            }
        } else if ["armour", "weapon", "flask", "tincture"].iter().any(|k| base.has(k)) {
            match self.quality {
                None => self.quality = Some(0.0),
                Some(quality) if self.unique_id.is_none() && !self.corrupted && !self.split && !self.mirrored && quality < 20.0 => {
                    self.quality = Some(20.0);
                }
                _ => {}
            }
        }
    }

    pub fn all_lines(&self) -> impl Iterator<Item = &ModLine> {
        self.rune_lines
            .iter()
            .chain(&self.enchant_lines)
            .chain(&self.scourge_lines)
            .chain(&self.class_lines)
            .chain(&self.implicit_lines)
            .chain(&self.explicit_lines)
            .chain(&self.crucible_lines)
    }
}

pub fn spec_number(text: &str) -> Option<f64> {
    pattern::capture(text, "^([%+%-]?[%d%.]+)").and_then(to_number)
}

pub fn spec_index(text: &str) -> Option<u32> {
    spec_number(text).filter(|n| *n >= 0.0).map(|n| n as u32)
}

pub fn number_text(value: f64) -> String {
    text(value)
}

pub fn affix_limit_change(line: &str) -> Option<(bool, f64)> {
    let found = pattern::find(line, "([+-]%d+) (%a+) modifiers? allowed")?;
    let suffix = match found.cap(1) {
        "prefix" => false,
        "suffix" => true,
        _ => return None,
    };
    Some((suffix, to_number(found.cap(0))?))
}

pub fn sort_crafted_lines(lines: &mut [ModLine]) {
    let key = |line: &ModLine| {
        let group = if line.is(flag::CRAFTED | flag::CUSTOM) {
            3
        } else if line.is(flag::FRACTURED) {
            1
        } else {
            2
        };
        (group, if group < 3 { line.order.unwrap_or(f64::INFINITY) } else { 0.0 })
    };
    lines.sort_by(|a, b| {
        let (a, b) = (key(a), key(b));
        a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
    });
}
