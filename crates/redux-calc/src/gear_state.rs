use redux_core::{Build, Game, Item, ItemRarity, ModLineKind, PassiveTree};
use redux_data::skills::{GrantedEffectDef, SkillDatabase};
use redux_data::{ItemBaseDef, ItemBaseIndex};
use redux_mods::{CondId, EvalContext, ModParser, ModType, Modifier};
use rustc_hash::FxHashMap;
use std::borrow::Cow;

use crate::skill_eval::config_number;
use crate::gem_level::{highest_level_at, is_default_attack, NATURAL_MAX_LEVEL};

#[derive(Clone, Copy, Debug)]
pub enum AttributeOrder {
    TwoHighestEqual,
    Higher(usize, usize),
    Highest(usize),
    SingleHighest(usize),
}

impl AttributeOrder {
    pub fn holds(self, attrs: [f64; 3]) -> bool {
        match self {
            Self::TwoHighestEqual => {
                let mut sorted = attrs;
                sorted.sort_by(f64::total_cmp);
                sorted[1] == sorted[2]
            }
            Self::Higher(a, b) => attrs[a] > attrs[b],
            Self::Highest(a) => attrs.iter().all(|&v| attrs[a] >= v),
            Self::SingleHighest(a) => attrs
                .iter()
                .enumerate()
                .all(|(i, &v)| i == a || attrs[a] > v),
        }
    }
}

pub fn attribute_conditions(parser: &ModParser) -> Vec<(AttributeOrder, CondId)> {
    const NAMES: [&str; 3] = ["Str", "Dex", "Int"];
    let mut out = Vec::new();
    let mut push = |order, name: &str| {
        if let Some(id) = parser.cond_id(name) {
            out.push((order, id));
        }
    };
    push(AttributeOrder::TwoHighestEqual, "TwoHighestAttributesEqual");
    for (a, name) in NAMES.iter().enumerate() {
        push(AttributeOrder::Highest(a), &format!("{name}HighestAttribute"));
        push(
            AttributeOrder::SingleHighest(a),
            &format!("{name}SingleHighestAttribute"),
        );
        for b in (0..3).filter(|&b| b != a) {
            push(
                AttributeOrder::Higher(a, b),
                &format!("{name}HigherThan{}", NAMES[b]),
            );
        }
    }
    out
}

struct WeaponType {
    flag: &'static str,
    one_hand: bool,
    melee: bool,
}

fn weapon_type(game: Game, class: &str) -> Option<WeaponType> {
    let (flag, one_hand, melee) = match class {
        "Bow" => ("Bow", false, false),
        "Crossbow" => ("Crossbow", false, false),
        "Claw" => ("Claw", true, true),
        "Dagger" => ("Dagger", true, true),
        "Spear" => ("Spear", true, true),
        "Flail" => ("Flail", true, true),
        "Staff" => ("Staff", false, game == Game::Poe1),
        "Quarterstaff" => ("Quarterstaff", false, true),
        "Wand" => ("Wand", true, false),
        "Sceptre" if game == Game::Poe1 => ("Mace", true, true),
        "Fishing Rod" => ("Fishing", false, true),
        "Talisman" => ("Talisman", false, true),
        "Trap" if game == Game::Poe2 => ("Trap", false, false),
        _ => {
            let one_hand = class.contains("One Hand");
            if !one_hand && !class.starts_with("Two Hand") {
                return None;
            }
            let flag = ["Axe", "Mace", "Sword"]
                .into_iter()
                .find(|f| class.ends_with(f))?;
            (flag, one_hand, true)
        }
    };
    Some(WeaponType { flag, one_hand, melee })
}

/// The number of hands a weapon class takes; none for a class that is not a weapon.
pub(crate) fn weapon_hands(game: Game, class: &str) -> Option<u32> {
    weapon_type(game, class).map(|kind| if kind.one_hand { 1 } else { 2 })
}

pub(crate) fn is_two_handed(game: Game, class: &str) -> bool {
    weapon_type(game, class).is_some_and(|kind| !kind.one_hand)
}

fn canonical_slot(slot: &str) -> &str {
    match slot {
        "Weapon 1 Swap" | "Weapon 1 Set 3" => "Weapon 1",
        "Weapon 2 Swap" | "Weapon 2 Set 3" => "Weapon 2",
        other => other,
    }
}

fn rarity_key(rarity: ItemRarity) -> &'static str {
    match rarity {
        ItemRarity::Unique | ItemRarity::Relic => "Unique",
        ItemRarity::Rare => "Rare",
        ItemRarity::Magic => "Magic",
        ItemRarity::Normal => "Normal",
    }
}

pub(crate) fn has_influence(item: &Item, names: &[&str]) -> bool {
    item.influences
        .iter()
        .any(|i| names.iter().any(|n| i.to_ascii_lowercase().contains(n)))
}

pub(crate) fn squire_can_hold(game: Game, class: &str) -> bool {
    SHIELDS.contains(&class) || class != "Talisman" && weapon_type(game, class).is_some_and(|kind| kind.melee)
}

pub(crate) fn slot_suffix(weapon_set: u32) -> &'static str {
    match weapon_set {
        2 => " Swap",
        3 => " Set 3",
        _ => "",
    }
}

pub const SHAPESHIFT_ATTACKS: [&str; 3] = ["BearMaulPlayer", "WolfShredPlayer", "WyvernRendPlayer"];

#[derive(Clone)]
pub(crate) struct Hands {
    main: String,
    off: String,
    any_one_handed: bool,
    takes_no_ammunition: bool,
    fights_as: Option<&'static str>,
    names: Vec<(&'static str, String)>,
}

impl Hands {
    pub(crate) fn of_set(build: &Build, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>, weapon_set: u32) -> Self {
        let suffix = slot_suffix(weapon_set);
        let worn = |hand: &str| {
            let id = build.active_item_set_ref()?.slots.get(&format!("{hand}{suffix}"))?;
            build.items.get(id)
        };
        let base = |hand: &str| bases?.for_item(worn(hand)?);
        let class = |hand: &str| base(hand).map(|b| b.item_class.clone()).unwrap_or_default();
        let main = Some(class("Weapon 1")).filter(|c| !c.is_empty()).unwrap_or_else(|| "None".to_string());
        let counts_as_all = |item: &Item| {
            item.all_mod_lines()
                .any(|line| line.text.to_ascii_lowercase().contains("counts as all one handed melee weapon types"))
        };
        let refuses_ammunition =
            |item: &Item| item.all_mod_lines().any(|line| line.text.eq_ignore_ascii_case("cannot load or fire ammunition"));
        let off = class("Weapon 2");
        let off = if main == "Bow" && off == "Wand" { String::new() } else { off };
        let named = |hand: &'static str| {
            let granted = |line: &str| Some((hand, line.to_ascii_lowercase().strip_prefix("grants skill: ")?.to_string()));
            let own: Vec<_> = worn(hand).into_iter().flat_map(|item| item.all_mod_lines()).filter_map(|line| granted(&line.text)).collect();
            // Imports and saved items may leave out what the base grants.
            if own.is_empty() { base(hand).into_iter().flat_map(|base| &base.implicits).filter_map(|line| granted(line)).collect() } else { own }
        };
        let names = named("Weapon 1").into_iter().chain(named("Weapon 2")).collect();
        let fights_as = (main == "None" && off.is_empty()).then(|| unarmed_style(build, tree)).flatten();
        Self {
            main,
            off,
            any_one_handed: worn("Weapon 1").is_some_and(counts_as_all),
            takes_no_ammunition: worn("Weapon 1").is_some_and(refuses_ammunition),
            fights_as,
            names,
        }
    }

    /// The hand whose weapon gives this attack, by its class or by its own line.
    fn hand_that_grants(&self, weapon_set: u32, effect_id: &str, skills: &SkillDatabase) -> Option<&'static str> {
        let is_effect = |gem_id: &str| {
            let effect = skills.resolve_effect("", &format!("Metadata/Items/Gems/SkillGem{gem_id}"), None, "");
            effect.is_some_and(|effect| effect.id == effect_id)
        };
        self.default_attacks(weapon_set).into_iter().find(|(_, gem_id)| is_effect(gem_id)).map(|(hand, _)| hand)
    }

    pub(crate) fn default_attacks(&self, weapon_set: u32) -> Vec<(&'static str, &'static str)> {
        let kind = |class: &str| weapon_type(Game::Poe2, class).map(|class| class.flag);
        let (main_kind, off_kind) = (kind(&self.main), kind(&self.off));
        let paired = main_kind.is_some() && main_kind == off_kind;
        let off_in_use = off_kind.is_some() || SHIELDS.contains(&self.off.as_str());
        let two_handed = self.main.starts_with("Two Hand");
        let main = match main_kind.or(off_kind.filter(|_| self.main == "None")) {
            None if self.main != "None" || weapon_set > 1 && self.off.is_empty() => vec![],
            Some("Axe") if paired => vec!["PlayerDefaultAxeAxe"],
            Some("Axe") if two_handed => vec!["PlayerDefault2HAxe"],
            Some("Axe") => vec!["PlayerDefault1HAxe"],
            Some("Bow") => vec!["PlayerDefaultBow"],
            Some("Claw") if paired => vec!["PlayerDefaultClawClaw"],
            Some("Claw") => vec!["PlayerDefaultClaw"],
            Some("Crossbow") => vec!["PlayerDefaultCrossbow"],
            Some("Dagger") if paired => vec!["PlayerDefaultDaggerDagger"],
            Some("Dagger") => vec!["PlayerDefaultDagger"],
            Some("Flail") if main_kind.is_some() => vec!["PlayerDefaultFlail"],
            Some("Mace") if paired => vec!["PlayerDefaultMaceMace"],
            Some("Mace") if two_handed => vec!["PlayerDefault2HMace"],
            Some("Mace") => vec!["PlayerDefault1HMace"],
            Some("Quarterstaff") => vec!["PlayerDefaultQuarterstaff"],
            Some("Spear") if main_kind.is_some() && off_in_use => vec!["PlayerDefaultSpearOffHand", "PlayerDefaultSpearThrow"],
            Some("Spear") if main_kind.is_some() => vec!["PlayerDefaultSpear", "PlayerDefaultSpearThrow"],
            Some("Sword") if paired && self.off == "One Hand Sword" => vec!["PlayerDefaultSwordSword", "ParrySword"],
            Some("Sword") if paired => vec!["PlayerDefaultSwordSword"],
            Some("Sword") if two_handed => vec!["PlayerDefault2HSword"],
            Some("Sword") if main_kind.is_some() && off_in_use => vec!["PlayerDefaultSwordShield"],
            Some("Sword") => vec!["PlayerDefault1HSword"],
            Some("Talisman") => vec!["WolfShred"],
            Some("Trap") => vec!["ShrapnelTrap"],
            _ if self.main == "None" => vec!["PlayerDefaultUnarmed"],
            _ => vec![],
        };
        let says = |hand: &str, skill: &str| self.names.iter().any(|(own, line)| *own == hand && line == skill);
        let off_hand = match self.off.as_str() {
            "Targe" if says("Weapon 2", "raise shield") => Some("ShieldBlock"),
            "Tower Shield" if says("Weapon 2", "parry") => Some("Parry"),
            "Buckler" | "Targe" => Some("Parry"),
            "Crest Shield" | "Tower Shield" => Some("ShieldBlock"),
            "Dagger" if says("Weapon 2", "parry") => Some("ParryDagger"),
            _ => None,
        };
        let own = (self.main == "Two Hand Sword" && says("Weapon 1", "parry")).then_some("ParrySwordTwoHand");
        main.into_iter().chain(own).map(|gem| ("Weapon 1", gem)).chain(off_hand.map(|gem| ("Weapon 2", gem))).collect()
    }

    fn grants(&self, weapon_set: u32, effect_id: &str, skills: &SkillDatabase) -> bool {
        self.hand_that_grants(weapon_set, effect_id, skills).is_some()
    }

    pub(crate) fn can_use<'a>(
        &self,
        game: Game,
        eff: &'a GrantedEffectDef,
        supports: impl Iterator<Item = &'a GrantedEffectDef>,
    ) -> bool {
        self.why_unusable(game, eff, supports).is_none()
    }

    /// What PoB says about a skill that the held weapons cannot use.
    pub(crate) fn why_unusable<'a>(
        &self,
        game: Game,
        eff: &'a GrantedEffectDef,
        supports: impl Iterator<Item = &'a GrantedEffectDef>,
    ) -> Option<&'static str> {
        let needs_shield = ["RequiresShield", "ShieldSkill"].iter().any(|ty| eff.has_skill_type(ty)) || eff.has_base_flag("shieldAttack");
        if needs_shield && !SHIELDS.contains(&self.off.as_str()) {
            return Some("This skill requires a Shield");
        }
        if eff.has_skill_type("RequiresStaff") && self.main != "Staff" {
            return Some("This skill requires a Staff");
        }
        if self.takes_no_ammunition && ["CrossbowSkill", "CrossbowAmmoSkill"].iter().any(|ty| eff.has_skill_type(ty)) {
            return Some(UNFIT_MAIN_HAND);
        }
        let hits_with_shield = if game == Game::Poe1 { eff.has_base_flag("shieldAttack") } else { needs_shield };
        let own = std::iter::once(eff).filter(|_| !hits_with_shield);
        let limits: Vec<&[String]> =
            own.chain(supports).map(|e| e.weapon_types.as_slice()).filter(|types| !types.is_empty()).collect();
        let fits = |class: &str| limits.iter().all(|types| types.iter().any(|t| t == class));
        let held = |class| if game == Game::Poe2 && DEALS_NO_WEAPON_DAMAGE.contains(&class) { "None" } else { class };
        let main_fits = fits(held(&self.main))
            || self.any_one_handed && ONE_HANDED_MELEE.into_iter().any(fits)
            || self.fights_as.is_some_and(fits);
        let off_is_weapon = weapon_type(game, held(&self.off)).is_some();
        let off_fits = eff.has_skill_type("MainHandOnly")
            || (!off_is_weapon || fits(&self.off)) && (off_is_weapon || !eff.has_skill_type("DualWieldOnly"));
        (!main_fits).then_some(UNFIT_MAIN_HAND).or((!off_fits).then_some("Off Hand weapon is not usable with this skill"))
    }
}

const UNFIT_MAIN_HAND: &str = "Main Hand weapon is not usable with this skill";

const DEALS_NO_WEAPON_DAMAGE: [&str; 3] = ["Wand", "Staff", "Sceptre"];

const ONE_HANDED_MELEE: [&str; 9] = [
    "Claw",
    "Dagger",
    "Spear",
    "One Hand Axe",
    "One Hand Mace",
    "One Hand Sword",
    "One Handed Axe",
    "One Handed Mace",
    "One Handed Sword",
];

pub(crate) const SHIELDS: [&str; 5] = ["Shield", "Targe", "Buckler", "Crest Shield", "Tower Shield"];

fn unarmed_style(build: &Build, tree: Option<&PassiveTree>) -> Option<&'static str> {
    let allocated = build.active_spec_ref().into_iter().flat_map(|spec| &spec.allocated);
    let nodes = allocated.filter_map(|id| tree?.node_by_id(*id));
    let items = build.equipped_items();
    let lines = || items.iter().flat_map(|(_, item)| item.all_mod_lines()).map(|line| line.text.to_ascii_lowercase());
    if nodes.into_iter().any(|node| node.name == "Hollow Palm Technique") || lines().any(|l| l.contains("hollow palm technique") && !l.contains("in radius of")) {
        return Some("Quarterstaff");
    }
    lines().any(|l| l.contains("as though using a one hand")).then_some("One Hand Mace")
}

fn claimed_by_weapons(
    build: &Build,
    skill_set: &redux_core::SkillSet,
    hands: &[Hands],
    skills: &SkillDatabase,
) -> Vec<(usize, [bool; 3])> {
    let basic_attacks: Vec<(usize, &redux_core::SocketGroup, &GrantedEffectDef)> = skill_set
        .groups
        .iter()
        .enumerate()
        .filter_map(|(index, group)| {
            let gem = group.gems.first()?;
            let eff = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
            (eff.id.starts_with("Melee") || eff.id == "SpearThrowPlayer").then_some((index, group, eff))
        })
        .collect();
    let mut claims: Vec<(usize, [bool; 3])> = Vec::new();
    for (set, hands) in (1u32..).zip(hands) {
        let mut offered: Vec<&str> = basic_attacks
            .iter()
            .filter(|(index, group, eff)| {
                let old_grant = group.source.as_deref().is_some_and(|s| s.starts_with("Item:"));
                let saved_before = |(other, saved, same): &(usize, &redux_core::SocketGroup, &GrantedEffectDef)| {
                    other < index && saved.source.is_none() && same.id == eff.id
                };
                group.source.is_some()
                    && group.weapon_set(set) == set
                    && !(old_grant && basic_attacks.iter().any(saved_before))
            })
            .map(|(.., eff)| eff.id.as_str())
            .collect();
        for &(index, group, eff) in &basic_attacks {
            let free = group.source.is_none() && !claims.iter().any(|(claimed, _)| *claimed == index);
            let in_all = group.excluded_weapon_sets == [false; 3];
            let reachable = in_all || build.group_weapon_set(Some(group)) == set;
            if free && reachable && !offered.contains(&eff.id.as_str()) && hands.grants(set, &eff.id, skills) {
                offered.push(&eff.id);
                claims.push((index, [1, 2, 3].map(|other| other != set)));
            }
        }
    }
    claims
}

fn relevel_tree_grants(build: &mut Cow<'_, Build>, skills: &SkillDatabase) {
    let Some(skill_set) = build.active_skill_set_ref().filter(|_| build.game == Game::Poe2) else {
        return;
    };
    let levels: Vec<(usize, u32)> = skill_set
        .groups
        .iter()
        .enumerate()
        .filter(|(_, group)| group.source.as_deref().is_some_and(|source| source.starts_with("Tree:")))
        .filter_map(|(index, group)| {
            let gem = group.gems.first()?;
            let level = highest_level_at(skills.effects.get(&gem.skill_id)?, build.level).min(NATURAL_MAX_LEVEL);
            (gem.level != level).then_some((index, level))
        })
        .collect();
    if levels.is_empty() {
        return;
    }
    let id = skill_set.id;
    if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
        for (index, level) in levels {
            set.groups[index].gems[0].level = level;
        }
    }
}

pub(crate) fn add_worn_item_skills(build: &mut Cow<'_, Build>, skills: &SkillDatabase) {
    let (Game::Poe1, Some(skill_set), Some(item_set)) = (build.game, build.active_skill_set_ref(), build.active_item_set_ref()) else {
        return;
    };
    let mut missing = Vec::new();
    let is_copied_ring = |slot: &str, item: &Item| item_set.slots.get(slot) != Some(&item.id);
    for (slot, item) in build.equipped_items().into_iter().filter(|(slot, item)| !is_copied_ring(slot, item)) {
        let known = |id: &str| {
            skill_set.groups.iter().any(|group| {
                let own = group.source.as_deref().and_then(|source| source.strip_prefix("Item:")?.split(':').next()?.parse::<u32>().ok());
                own == Some(item.id) && group.slot.as_deref() == Some(slot) && group.gems.first().is_some_and(|gem| gem.skill_id == id)
            })
        };
        for line in item.all_mod_lines() {
            let text = line.text.trim();
            let granted = text.strip_prefix("Grants Level ").and_then(|rest| rest.strip_suffix(" Skill")?.split_once(' '));
            let Some((level, name)) = granted else { continue };
            let usable = |eff: &&GrantedEffectDef| (!eff.hidden || eff.from_item) && !eff.id.ends_with("Mercenary");
            let named = skills.effects.values().filter(usable).filter(|eff| eff.name == name);
            let (Ok(level), Some(effect)) = (level.parse(), named.max_by_key(|eff| &eff.id)) else { continue };
            if known(&effect.id) {
                continue;
            }
            missing.push(redux_core::SocketGroup {
                source: Some(format!("Item:{}:{}", item.id, item.name)),
                slot: Some(slot.to_string()),
                enabled: true,
                main_active_skill: 1,
                gems: vec![redux_core::Gem {
                    skill_id: effect.id.clone(),
                    name_spec: effect.name.clone(),
                    level,
                    count: 1,
                    enabled: true,
                    enable_global: [true, true],
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
    }
    if missing.is_empty() {
        return;
    }
    let id = skill_set.id;
    if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
        set.groups.extend(missing);
    }
}

pub(crate) fn granted_level(build: &Build, group: &redux_core::SocketGroup, skill: &str) -> Option<u32> {
    let id = group.source.as_deref()?.strip_prefix("Item:")?.split(':').next()?.parse().ok()?;
    let levels = build.items.get(&id)?.all_mod_lines().filter_map(|line| {
        let granted = line.text.trim().strip_prefix("Grants Skill: ")?;
        let (level, name) = granted.strip_prefix("Level ").map_or(Some(("1", granted)), |rest| rest.split_once(' '))?;
        (name == skill).then(|| level.parse().ok())?
    });
    // The last line wins in PoB, and a line without a level grants level 1.
    levels.last()
}

fn link_granted_groups(build: &mut Cow<'_, Build>, skills: &SkillDatabase) {
    let Some(skill_set) = build.active_skill_set_ref().filter(|_| build.game == Game::Poe2) else {
        return;
    };
    let granted = |group: &redux_core::SocketGroup| group.source.as_deref().is_some_and(|s| s.starts_with("Item:"));
    let mut links: Vec<(usize, usize)> = Vec::new();
    for (own, group) in skill_set.groups.iter().enumerate().filter(|(_, group)| granted(group)) {
        let Some(gem) = group.gems.first() else { continue };
        let effect_of = |gem: &redux_core::Gem| skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
        let Some(grant) = effect_of(gem) else { continue };
        let item_level = granted_level(build, group, &grant.name);
        let saved = skill_set.groups.iter().enumerate().find(|(index, other)| {
            let same = |first: &redux_core::Gem| {
                if grant.support {
                    return effect_of(first).is_some_and(|eff| eff.from_item && eff.name == grant.name);
                }
                first.skill_id == gem.skill_id && (first.level == gem.level || Some(first.level) == item_level)
            };
            other.source.is_none() && other.gems.first().is_some_and(same) && links.iter().all(|(taken, _)| taken != index)
        });
        if let Some((index, _)) = saved.filter(|_| grant.from_item || grant.support) {
            links.push((index, own));
        }
    }
    if links.is_empty() {
        return;
    }
    let id = skill_set.id;
    let main = build.main_group_index();
    let owned = build.to_mut();
    if let Some((saved, _)) = links.iter().find(|(_, own)| *own == main) {
        owned.main_socket_group = *saved as u32 + 1;
    }
    let Some(set) = owned.skill_sets.iter_mut().find(|set| set.id == id) else { return };
    for (saved, own) in links {
        let merged = std::mem::take(&mut set.groups[own].gems);
        let same_skill = merged[0].skill_id == set.groups[saved].gems[0].skill_id;
        set.groups[own].enabled = false;
        let (source, slot) = (set.groups[own].source.clone(), set.groups[own].slot.clone());
        let group = &mut set.groups[saved];
        (group.source, group.slot) = (source, slot);
        if same_skill {
            group.gems[0].level = merged[0].level;
        }
        for gem in merged.into_iter().skip(1) {
            if group.gems.iter().all(|known| known.skill_id != gem.skill_id) {
                group.gems.push(gem);
            }
        }
    }
}

// Saves from before the staff had its own Lightning Bolt name the unique item's triggered skill.
fn rename_staff_lightning_bolt(build: &mut Cow<'_, Build>) {
    let Some(skill_set) = build.active_skill_set_ref().filter(|_| build.game == Game::Poe2) else {
        return;
    };
    let grants_by_level = |source: &str| {
        let id = source.strip_prefix("Item:").and_then(|rest| rest.split(':').next()).and_then(|id| id.parse::<u32>().ok());
        id.and_then(|id| build.items.get(&id)).is_some_and(|item| {
            let has = |wanted: &str| item.all_mod_lines().any(|line| line.text.ends_with(wanted));
            has(" Lightning Bolt") && !has("Trigger Lightning Bolt Skill on Critical Hit")
        })
    };
    let stale: Vec<usize> = skill_set
        .groups
        .iter()
        .enumerate()
        .filter(|(_, group)| {
            group.gems.first().is_some_and(|gem| gem.skill_id == "UniqueBreachLightningBoltPlayer")
                && group.source.as_deref().is_some_and(grants_by_level)
        })
        .map(|(index, _)| index)
        .collect();
    if stale.is_empty() {
        return;
    }
    let id = skill_set.id;
    if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
        for index in stale {
            let gem = &mut set.groups[index].gems[0];
            gem.skill_id = "LightningBoltPlayer".to_string();
            gem.gem_id = String::new();
            gem.variant_id = None;
        }
    }
}

fn lock_weapon_grants(build: &mut Cow<'_, Build>) {
    let Some(skill_set) = build.active_skill_set_ref().filter(|_| build.game == Game::Poe2) else {
        return;
    };
    let locks: Vec<(usize, [bool; 3])> = skill_set
        .groups
        .iter()
        .enumerate()
        .filter(|(_, group)| group.source.as_deref().is_some_and(|source| source.starts_with("Item:")))
        .filter_map(|(index, group)| {
            let slot = group.slot.as_deref().filter(|slot| slot.starts_with("Weapon "))?;
            let set = if slot.ends_with(" Set 3") {
                3
            } else if slot.ends_with(" Swap") {
                2
            } else {
                1
            };
            let excluded = [1, 2, 3].map(|other| other != set);
            (group.excluded_weapon_sets != excluded).then_some((index, excluded))
        })
        .collect();
    if locks.is_empty() {
        return;
    }
    let id = skill_set.id;
    if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
        for (index, excluded) in locks {
            set.groups[index].excluded_weapon_sets = excluded;
        }
    }
}

pub(crate) fn move_to_usable_sets(
    build: &mut Cow<'_, Build>,
    tree: Option<&PassiveTree>,
    bases: Option<&ItemBaseIndex>,
    skills: &SkillDatabase,
) {
    if build.weapon_sets_settled {
        return;
    }
    settle_weapon_sets(build, tree, bases, skills, None);
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum MainSkill {
    Stays,
    Left,
}

/// After an item `changed`, PoB also checks groups that do not use the active weapon set.
fn settle_weapon_sets(
    build: &mut Cow<'_, Build>,
    tree: Option<&PassiveTree>,
    bases: Option<&ItemBaseIndex>,
    skills: &SkillDatabase,
    changed: Option<MainSkill>,
) -> bool {
    let every = changed.is_some();
    rename_staff_lightning_bolt(build);
    relevel_tree_grants(build, skills);
    link_granted_groups(build, skills);
    lock_weapon_grants(build);
    let (Game::Poe2, Some(skill_set), Some(item_set)) =
        (build.game, build.active_skill_set_ref(), build.active_item_set_ref())
    else {
        return false;
    };
    let current = build.active_weapon_set();
    let has_third = item_set.weapon_set == 3 || ["Weapon 1 Set 3", "Weapon 2 Set 3"].iter().any(|slot| item_set.slots.get(*slot).is_some_and(|id| *id != 0));
    let hands: Vec<Hands> =
        (1..=if has_third { 3 } else { 2 }).map(|set| Hands::of_set(build, tree, bases, set)).collect();
    let mut moves = claimed_by_weapons(build, skill_set, &hands, skills);
    let claimed: Vec<usize> = moves.iter().map(|(index, _)| *index).collect();
    for (index, group) in skill_set.groups.iter().enumerate() {
        let from_gear = group.source.as_deref().is_some_and(|s| s == "Default Attack" || s.starts_with("Item:"));
        let locked = from_gear && group.slot.as_deref().is_some_and(|slot| slot.starts_with("Weapon"));
        if !group.enabled || locked || claimed.contains(&index) || !every && build.group_weapon_set(Some(group)) != current {
            continue;
        }
        let Some(valid) = usable_with(build.game, group, &hands, skills) else { continue };
        if !every && valid.get(current as usize - 1).is_none_or(|valid| *valid) {
            continue;
        }
        let next = excluded_after(group.excluded_weapon_sets, &valid);
        if next != group.excluded_weapon_sets {
            moves.push((index, next));
        }
    }
    if !moves.is_empty() {
        let id = skill_set.id;
        if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
            for (index, next) in moves {
                set.groups[index].excluded_weapon_sets = next;
            }
        }
    }
    let main_leaves = changed == Some(MainSkill::Left) || every && main_attack_leaves(build, &hands, skills);
    if every {
        drop_lost_default_attacks(build, &hands, skills, main_leaves);
    }
    grant_default_attacks(build, &hands, skills);
    main_leaves
}

/// Whether the main skill of a group works with each pair of hands.
pub(crate) fn usable_with(game: Game, group: &redux_core::SocketGroup, hands: &[Hands], skills: &SkillDatabase) -> Option<Vec<bool>> {
    let mut active = group.gems.iter().filter(|gem| gem.enabled).flat_map(|gem| {
        let effect = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
        effect
            .into_iter()
            .flat_map(|eff| skills.granted_effects(&gem.gem_id, gem.variant_id.as_deref(), &eff.id))
            .filter(|eff| !eff.support)
            .map(move |eff| (gem, eff))
    });
    let (gem, eff) = active.nth(group.main_active_skill.saturating_sub(1) as usize)?;
    let usable = |hands: &Hands| {
        let supports = crate::skill_scope::compatible_supports(game, skills, group, gem, eff);
        hands.can_use(game, eff, supports.map(|(_, sup)| sup))
    };
    Some(hands.iter().map(usable).collect())
}

pub(crate) fn excluded_after(excluded: [bool; 3], valid: &[bool]) -> [bool; 3] {
    let any_valid = valid.contains(&true);
    let any_allowed = valid.iter().zip(excluded).any(|(ok, out)| *ok && !out);
    let mut next = excluded;
    for (out, ok) in next.iter_mut().zip(valid) {
        *out = any_valid && !(*ok && (!*out || !any_allowed));
    }
    next
}

fn still_granted(group: &redux_core::SocketGroup, hands: &[Hands], skills: &SkillDatabase) -> bool {
    (1u32..).zip(hands).any(|(set, hands)| {
        let form = |id: &str| hands.main == "Talisman" && SHAPESHIFT_ATTACKS.contains(&id);
        group.weapon_set(set) == set && group.gems.first().is_some_and(|gem| form(&gem.skill_id) || hands.grants(set, &gem.skill_id, skills))
    })
}

fn main_attack_leaves(build: &Build, hands: &[Hands], skills: &SkillDatabase) -> bool {
    build.main_group_ref().is_some_and(|group| group.source.as_deref() == Some("Default Attack") && !still_granted(group, hands, skills))
}

/// PoB ties the player's own group for a weapon's attack to that weapon.
pub(crate) fn tie_main_attack_to_its_weapon(build: &mut Build, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>, skills: &SkillDatabase) {
    let Some(group) = build.main_group_ref().filter(|group| build.game == Game::Poe2 && group.source.is_none()) else { return };
    let Some(gem) = group.gems.first() else { return };
    let grants = |set: u32| {
        let hands = Hands::of_set(build, tree, bases, set);
        if hands.main == "Talisman" && SHAPESHIFT_ATTACKS.contains(&gem.skill_id.as_str()) {
            return Some("Weapon 1");
        }
        hands.hand_that_grants(set, &gem.skill_id, skills)
    };
    let own = (1..=3).filter(|&set| group.weapon_set(set) == set).find_map(|set| Some((set, grants(set)?)));
    let (Some((set, hand)), main) = (own, build.main_group_index()) else { return };
    let id = build.active_skill_set_ref().map(|set| set.id);
    if let Some(group) = build.skill_sets.iter_mut().find(|set| Some(set.id) == id).and_then(|set| set.groups.get_mut(main)) {
        group.source = Some("Default Attack".to_string());
        group.slot = Some(format!("{hand}{}", slot_suffix(set)));
        group.excluded_weapon_sets = [1, 2, 3].map(|other| other != set);
    }
}

/// Empties an attack that no weapon grants any more, supports included. Every place in the list stays, unless the main skill leaves too.
fn drop_lost_default_attacks(build: &mut Cow<'_, Build>, hands: &[Hands], skills: &SkillDatabase, main_leaves: bool) {
    let main = build.main_group_index();
    let Some(skill_set) = build.active_skill_set_ref() else { return };
    let lost = |(index, group): &(usize, &redux_core::SocketGroup)| {
        (main_leaves || *index != main) && group.source.as_deref() == Some("Default Attack") && !still_granted(group, hands, skills)
    };
    let lost: Vec<usize> = skill_set.groups.iter().enumerate().filter(lost).map(|(index, _)| index).collect();
    let id = skill_set.id;
    if lost.is_empty() {
        return;
    }
    if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
        for index in lost.into_iter().rev() {
            if main_leaves {
                set.groups.remove(index);
                continue;
            }
            let group = &mut set.groups[index];
            group.source = None;
            group.gems.clear();
        }
    }
}

fn grant_default_attacks(build: &mut Cow<'_, Build>, hands: &[Hands], skills: &SkillDatabase) {
    let Some(skill_set) = build.active_skill_set_ref() else { return };
    let first_effect = |group: &redux_core::SocketGroup| {
        let gem = group.gems.first()?;
        let effect = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec)?;
        Some(effect.id.clone())
    };
    let owned: Vec<(Option<String>, &redux_core::SocketGroup)> =
        skill_set.groups.iter().map(|group| (first_effect(group), group)).collect();
    let mut granted = Vec::new();
    for (set, hands) in (1u32..).zip(hands) {
        let has = |id: &str| owned.iter().any(|(own, group)| own.as_deref() == Some(id) && group.weapon_set(set) == set);
        for (hand, gem_id) in hands.default_attacks(set) {
            let Some(effect) = skills.resolve_effect("", &format!("Metadata/Items/Gems/SkillGem{gem_id}"), None, "") else {
                continue;
            };
            let chosen_form = hands.main == "Talisman" && hand == "Weapon 1" && SHAPESHIFT_ATTACKS.iter().any(|id| has(id));
            if chosen_form || has(&effect.id) {
                continue;
            }
            granted.push(redux_core::SocketGroup {
                source: Some("Default Attack".to_string()),
                slot: Some(format!("{hand}{}", slot_suffix(set))),
                enabled: true,
                main_active_skill: 1,
                excluded_weapon_sets: [1, 2, 3].map(|other| other != set),
                gems: vec![redux_core::Gem {
                    skill_id: effect.id.clone(),
                    name_spec: effect.name.clone(),
                    level: highest_level_at(effect, build.level).min(NATURAL_MAX_LEVEL),
                    count: 1,
                    enabled: true,
                    enable_global: [true, true],
                    ..Default::default()
                }],
                ..Default::default()
            });
        }
    }
    let every_set = |group: &redux_core::SocketGroup| group.excluded_weapon_sets == [false; 3];
    let grants = |group: &redux_core::SocketGroup, own: &str| {
        (1u32..).zip(hands).any(|(set, hands)| {
            (every_set(group) || group.weapon_set(set) == set)
                && hands.grants(set, own, skills)
        })
    };
    let ungranted: Vec<usize> = owned
        .iter()
        .enumerate()
        .filter(|(_, (own, group))| {
            group.source.is_none()
                && own.as_deref().is_some_and(|own| skills.effects.get(own).is_some_and(is_default_attack) && !grants(group, own))
        })
        .map(|(index, _)| index)
        .collect();
    if granted.is_empty() && ungranted.is_empty() {
        return;
    }
    let id = skill_set.id;
    if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
        for index in ungranted {
            set.groups[index].keeps_own_level = true;
        }
        set.groups.extend(granted);
    }
}

pub fn with_settled_weapon_sets(
    build: &Build,
    tree: Option<&PassiveTree>,
    bases: Option<&ItemBaseIndex>,
    skills: &SkillDatabase,
) -> Build {
    let mut settled = crate::passive_radius::without_orphans(build, tree);
    crate::passive_radius::drop_items_the_tree_forbids(&mut settled, tree);
    crate::passive_radius::drop_groups_of_unworn_items(&mut settled);
    add_worn_item_skills(&mut settled, skills);
    move_to_usable_sets(&mut settled, tree, bases, skills);
    let mut settled = settled.into_owned();
    settled.weapon_sets_settled = true;
    settled
}

/// `main` is the place of the main skill before the change. The skill that follows takes it when the main skill leaves.
pub(crate) fn resettle_weapon_sets(
    build: Build,
    (main, state): (usize, MainSkill),
    tree: Option<&PassiveTree>,
    bases: Option<&ItemBaseIndex>,
    skills: &SkillDatabase,
) -> Build {
    let mut settled = Cow::Owned(build);
    let main_left = settle_weapon_sets(&mut settled, tree, bases, skills, Some(state));
    let mut settled = settled.into_owned();
    if main_left {
        settled.main_socket_group = main as u32 + 1;
    }
    settled
}

struct GearState<'a> {
    parser: &'a ModParser,
    ctx: &'a mut EvalContext,
    counts: FxHashMap<String, f64>,
}

impl GearState<'_> {
    fn set(&mut self, name: &str) {
        if let Some(id) = self.parser.cond_id(name) {
            self.ctx.set_condition(id, true);
        }
    }

    fn count(&mut self, name: String, by: f64) {
        *self.counts.entry(name).or_insert(0.0) += by;
    }

    fn weapon(&mut self, game: Game, base: Option<&ItemBaseDef>) -> Option<(bool, String)> {
        let class = &base?.item_class;
        let info = weapon_type(game, class)?;
        self.set(&format!("Using{}", info.flag));
        if info.melee {
            self.set("UsingMeleeWeapon");
        }
        self.set(if info.one_hand {
            "UsingOneHandedWeapon"
        } else {
            "UsingTwoHandedWeapon"
        });
        if game == Game::Poe1 || base?.phys_max.is_some() {
            self.set("UsingMartialWeapon");
        }
        Some((info.one_hand, class.replace("Thrusting ", "")))
    }

    fn item_counts(&mut self, game: Game, slot: &str, item: &Item, worn: &Item, base: Option<&ItemBaseDef>) {
        let rarity = format!("{}Item", rarity_key(worn.rarity));
        self.set(&format!("{rarity}In{slot}"));
        self.count(rarity, 1.0);
        let corrupted = if game == Game::Poe1 { item.corrupted } else { worn.corrupted };
        self.count("CorruptedItem".to_string(), f64::from(u8::from(corrupted)));
        self.count("NonCorruptedItem".to_string(), f64::from(u8::from(!corrupted)));
        if let Some(b) = base {
            let class = b.item_class.replace(' ', "");
            let class = class.rsplit("Handed").next().unwrap_or(&class);
            self.count(format!("{class}Item"), 1.0);
            if class == "Ring" {
                self.count(format!("{}Equipped", item.base_name.replace(' ', "")), 1.0);
            }
        }
        if game != Game::Poe1 {
            self.resist_items(item);
            return;
        }
        for (name, aliases) in [
            ("ShaperItem", &["shaper"][..]),
            ("ElderItem", &["elder"][..]),
            ("WarlordItem", &["warlord", "adjudicator"][..]),
            ("HunterItem", &["hunter", "basilisk"][..]),
            ("CrusaderItem", &["crusader"][..]),
            ("RedeemerItem", &["redeemer", "eyrie"][..]),
        ] {
            let prefix = if has_influence(item, aliases) { "" } else { "Non" };
            self.count(format!("{prefix}{name}"), 1.0);
        }
        if has_influence(item, &["shaper", "elder"]) {
            self.count("ShaperOrElderItem".to_string(), 1.0);
        }
        if item.raw.lines().any(|l| l.trim().eq_ignore_ascii_case("Foulborn Unique"))
            || item.name.starts_with("Foulborn ")
        {
            self.count("FoulbornUniqueItem".to_string(), 1.0);
        }
    }

    fn resist_items(&mut self, item: &Item) {
        let s = self.parser.stats;
        let own = item.all_mod_lines().filter(|line| !matches!(line.kind, ModLineKind::Rune | ModLineKind::Enchant));
        let mods: Vec<Modifier> = own.flat_map(|line| self.parser.parse_line(&line.text, 0).mods).collect();
        for (element, stat) in [
            ("Fire", s.fire_resist),
            ("Cold", s.cold_resist),
            ("Lightning", s.lightning_resist),
            ("Chaos", s.chaos_resist),
        ] {
            let resists = mods.iter().any(|m| m.stat == stat && m.ty == ModType::Base);
            self.count(format!("{element}ResistModItem"), f64::from(u8::from(resists)));
        }
    }

    fn socketed_gems(&mut self, build: &Build, slot: &str, item: &Item) {
        let sockets = item
            .sockets
            .split(|c: char| c.is_whitespace() || c == '-')
            .filter(|t| matches!(*t, "R" | "G" | "B" | "W"))
            .count();
        let gems = build
            .active_skill_set_ref()
            .into_iter()
            .flat_map(|set| &set.groups)
            .filter(|g| g.enabled && g.source.is_none() && g.slot.as_deref() == Some(slot))
            .flat_map(|g| &g.gems)
            .filter(|g| g.enabled)
            .count();
        for (letter, colour) in [('R', "Red"), ('G', "Green"), ('B', "Blue"), ('W', "White")] {
            let count = item.sockets.chars().filter(|&c| c == letter).count();
            self.count(format!("{colour}SocketIn{slot}"), count as f64);
            let left = item.sockets.chars().filter(|c| c.is_ascii_alphabetic()).skip(gems).filter(|&c| c == letter).count();
            self.count(format!("Empty{colour}SocketsInAnySlot"), left as f64);
        }
        let unlinked = item.sockets.split_whitespace().filter(|link| matches!(*link, "R" | "G" | "B" | "W" | "A")).count();
        self.count(format!("UnlinkedSocketIn{slot}"), unlinked as f64);
        self.count(format!("SocketedGemsIn{slot}"), sockets.min(gems) as f64);
        self.count(format!("EmptySocketIn{slot}"), sockets.saturating_sub(gems) as f64);
    }

    fn abyss_jewel(&mut self, item: &Item, base_name: &str) {
        let name = base_name.replace(' ', "");
        self.set(&format!("Have{name}"));
        if !self.counts.contains_key(&name) {
            self.count("AbyssJewelType".to_string(), 1.0);
        }
        self.count(name, 1.0);
        self.count("AbyssJewel".to_string(), 1.0);
        self.count(format!("{}AbyssJewels", rarity_key(item.rarity)), 1.0);
    }

    fn flask(&mut self, game: Game, base: Option<&ItemBaseDef>, item: &Item) {
        let name = base.map_or(&item.base_name, |b| &b.name).replace(' ', "");
        if game == Game::Poe1 && recovers_instantly(item) {
            return;
        }
        self.set("UsingFlask");
        self.set(&format!("Using{name}"));
        for kind in ["Life", "Mana"] {
            if base.is_some_and(|b| b.item_class == format!("{kind} Flask"))
                || item.base_name.contains(&format!("{kind} Flask"))
                || item.base_name.contains("Hybrid Flask")
            {
                self.set(&format!("Using{kind}Flask"));
            }
        }
    }
}

pub fn apply_gear_state(
    build: &Build,
    bases: Option<&ItemBaseIndex>,
    parser: &ModParser,
    ctx: &mut EvalContext,
) {
    let mut state = GearState {
        parser,
        ctx,
        counts: FxHashMap::default(),
    };
    let equipped = build.equipped_items();
    let mut main: Option<(bool, String)> = None;
    let mut off: Option<(bool, String)> = None;
    let mut slots: FxHashMap<&str, &Item> = FxHashMap::default();
    let primordial = equipped.iter().filter(|(_, item)| item.explicits.iter().any(|line| line.text == "Primordial"));
    state.count("PrimordialItem".to_string(), primordial.count() as f64);
    let worn_flasks = build.active_item_set_ref().into_iter().flat_map(|set| &set.slots).filter(|(slot, _)| slot.starts_with("Flask") && *slot != crate::item_swap::UNWORN_FLASK);
    for flask in worn_flasks.filter_map(|(_, id)| build.items.get(id)) {
        let name = bases.and_then(|b| b.for_item(flask)).map_or(&flask.base_name, |b| &b.name).replace(' ', "");
        state.set(&format!("Have{name}"));
    }
    for &(raw_slot, item) in &equipped {
        let base = bases.and_then(|b| b.for_item(item));
        let slot = canonical_slot(raw_slot);
        if slot.starts_with("Flask") {
            if base.is_some_and(|b| b.item_class == "Tincture") {
                state.set("UsingTincture");
            } else {
                state.flask(build.game, base, item);
            }
            continue;
        }
        if slot.starts_with("Charm") {
            state.set("UsingCharm");
            continue;
        }
        if slot.contains("Jewel") || slot.contains("Abyssal") || item.base_name.ends_with("Jewel") {
            let base_name = base.map_or(&item.base_name, |b| &b.name);
            if base_name.ends_with("Eye Jewel") {
                state.abyss_jewel(item, base_name);
            } else if slot == "Jewel" {
                state.set(&format!("{}SocketedInTree", item.base_name));
            }
            continue;
        }
        slots.insert(slot, item);
        state.count(format!("StrRequirementsOn{slot}"), base.map_or(0.0, |b| strength_needed(item, b)));
        let worn = build.active_item_set_ref().and_then(|set| build.items.get(set.slots.get(raw_slot)?)).unwrap_or(item);
        if base.is_none_or(|b| b.item_class != "Viscera") {
            state.item_counts(build.game, slot, item, worn, base);
        }
        match slot {
            "Weapon 1" => main = state.weapon(build.game, base),
            "Weapon 2" => {
                off = state.weapon(build.game, base);
                if base.is_some_and(|b| b.item_class == "Focus") {
                    state.set("UsingFocus");
                }
            }
            "Helmet" | "Body Armour" | "Gloves" | "Boots" => state.set(&format!("Using{slot}")),
            _ => {}
        }
        if build.game == Game::Poe1 {
            state.socketed_gems(build, slot, item);
        }
        if !item.runes.is_empty() {
            let augments = item.runes.iter().filter(|rune| *rune != "None");
            state.count(format!("RunesSocketedIn{slot}"), augments.clone().count() as f64);
            let (idols, others): (Vec<&String>, Vec<&String>) = augments.partition(|rune| is_idol(rune));
            state.count("IdolsInEquipment".to_string(), idols.len() as f64);
            state.count("NonIdolAugmentsInEquipment".to_string(), others.len() as f64);
        }
    }
    if !slots.contains_key("Weapon 2") {
        state.set("OffHandIsEmpty");
    }
    if !slots.contains_key("Helmet") {
        state.set("NoHelmet");
    }
    match (&main, &off) {
        (Some(a), Some(b)) => {
            if a.0 && b.0 && a.1 != b.1 {
                state.set("WieldingDifferentWeaponTypes");
            }
            for class in ["Claw", "Dagger"] {
                if a.1 == class && b.1 == class {
                    state.set(&format!("DualWielding{class}s"));
                }
            }
        }
        (None, _) if !slots.contains_key("Weapon 1") => {
            state.set("Unarmed");
            if !slots.contains_key("Weapon 2") && !slots.contains_key("Gloves") {
                state.set("Unencumbered");
            }
        }
        _ => {}
    }
    for test in &parser.item_tests {
        let items: Vec<&Item> = if test.both_slots {
            let pair = [1, 2].map(|n| slots.get(format!("{} {n}", test.slot).as_str()).copied());
            match pair {
                [Some(a), Some(b)] => vec![a, b],
                _ => Vec::new(),
            }
        } else {
            slots.get(test.slot.as_str()).copied().into_iter().collect()
        };
        let holds = if items.is_empty() {
            test.neg
        } else {
            items.iter().all(|i| item_matches(i, &test.slot, &test.kind) != test.neg)
        };
        state.ctx.set_condition(test.cond, holds);
    }
    let GearState { ctx, mut counts, .. } = state;
    for colour in ["Red", "Green", "Blue", "White"] {
        if let Some(chosen) = config_number(build, &format!("overrideEmpty{colour}Sockets")) {
            counts.insert(format!("Empty{colour}SocketsInAnySlot"), chosen);
        }
    }
    for (name, n) in counts {
        if let Some(stat) = parser.named_multiplier(&name) {
            ctx.set_stat_value(stat, n);
        }
    }
}

fn strength_needed(item: &Item, base: &ItemBaseDef) -> f64 {
    let (mut added, mut increased) = (0.0, 0.0);
    let [str_needed, dex_needed, int_needed] = [base.req_str, base.req_dex, base.req_int].map(f64::from);
    for line in item.all_mod_lines() {
        let text = line.text.trim().to_ascii_lowercase();
        if text == "no attribute requirements" || text == "has no attribute requirements" {
            return 0.0;
        }
        let converted = text.strip_prefix("convert ").and_then(|line| line.split_once("% of requirements to "));
        if let Some((share, attribute)) = converted.and_then(|(share, attribute)| Some((share.parse::<f64>().ok()? / 100.0, attribute))) {
            added += if attribute == "strength" { share * (dex_needed + int_needed) } else { -share * str_needed };
            continue;
        }
        let Some((amount, rest)) = text.split_once(' ') else { continue };
        let number = |s: &str| s.trim_start_matches('+').trim_end_matches('%').parse::<f64>().unwrap_or(0.0);
        match rest {
            "increased attribute requirements" | "increased strength requirement" => increased += number(amount),
            "reduced attribute requirements" | "reduced strength requirement" => increased -= number(amount),
            "strength requirement" => added += number(amount),
            _ => {}
        }
    }
    ((str_needed + added) * (1.0 + increased / 100.0)).floor()
}

pub(crate) fn recovers_instantly(flask: &Item) -> bool {
    let instant: f64 = flask
        .all_mod_lines()
        .map(|line| match line.text.trim().to_ascii_lowercase().as_str() {
            "instant recovery" => 100.0,
            text => text
                .strip_suffix("% of recovery applied instantly")
                .and_then(|pct| pct.parse().ok())
                .unwrap_or(0.0),
        })
        .sum();
    instant >= 100.0
}

const LIFE_LINE_EXCEPTIONS: [(&str, &[&str]); 9] = [
    ("Amulet", &["lower life on hit", "spectres' life"]),
    (
        "Body Armour",
        &[
            "life as physical damage",
            "life as extra maximum energy shield",
            "maximum life as fire damage",
            "while on full life",
            "while you are on full life",
            "void spawns' life",
            "^socketed gems are supported by level",
        ],
    ),
    ("Boots", &["enemy's life", "^enemies cannot leech life", "their life as chaos damage"]),
    (
        "Belt",
        &["life as extra maximum energy shield", "life recovery from flasks is applied to nearby allies", "life flasks gain"],
    ),
    ("Gloves", &["maximum life as physical damage", "traps cost life"]),
    (
        "Helmet",
        &[
            "recouped as life",
            "life when you suppress",
            "leech when on low life",
            "while no life is reserved",
            "^socketed gems are supported by level",
        ],
    ),
    ("Ring", &["energy shield instead of life", "increased damage while leeching life"]),
    (
        "Weapon 1",
        &[
            "^socketed gems are supported by level",
            "maximum life as chaos damage",
            "total maximum life and energy shield as fire damage",
            "life as physical damage",
            "maximum life as fire damage",
        ],
    ),
    (
        "Weapon 2",
        &[
            "maximum life as chaos damage",
            "^socketed gems cost and reserve life",
            "increased damage while leeching life",
            "life as physical damage",
            "maximum life as fire damage",
        ],
    ),
];
const BODY_LIFE_KEYSTONES: [&str; 7] =
    ["blood magic", "eternal youth", "ghost reaver", "mind over matter", "the agnostic", "vaal pact", "zealot's oath"];

fn counts_as_life_line(slot: &str, line: &str) -> bool {
    let has = |part: &str| part.strip_prefix('^').map_or_else(|| line.contains(part), |start| line.starts_with(start));
    let excluded = ["when on full life", "when on low life", "^allocates"].into_iter().any(has)
        || LIFE_LINE_EXCEPTIONS
            .iter()
            .any(|(name, parts)| slot.starts_with(name) && parts.iter().any(|part| has(part)));
    (line.contains("life") && !line.contains("life modifier") && !excluded)
        || (slot == "Body Armour" && (line == "cannot leech" || BODY_LIFE_KEYSTONES.into_iter().any(has)))
}

pub(crate) fn has_life_line(slot: &str, item: &Item) -> bool {
    item.all_mod_lines().any(|l| counts_as_life_line(slot, &l.text.to_ascii_lowercase()))
}

/// Settles a condition on the other worn items, such as the one on Utula's Hunger. PoB names the item's own slot `{SlotName}` there.
pub(crate) fn other_items_allow(
    modifier: &mut redux_mods::Modifier,
    parser: &ModParser,
    equipped: &[(&str, &Item)],
    own_slot: &str,
) -> bool {
    let looks_elsewhere = |test: &&redux_mods::ItemTest| {
        test.slot.eq_ignore_ascii_case("{SlotName}") && matches!(test.kind, redux_mods::ItemTestKind::Text(_))
    };
    for test in parser.item_tests.iter().filter(looks_elsewhere) {
        let is_test = |tag: &redux_mods::ModTag| matches!(tag, redux_mods::ModTag::Condition { id, .. } if *id == test.cond);
        if !modifier.tags.iter().any(is_test) {
            continue;
        }
        let counted = |slot: &str, item: &Item| {
            slot != own_slot && !["Jewel", "Abyssal", "Flask", "Graft"].iter().any(|part| slot.contains(part)) && !item.base_name.ends_with("Jewel")
        };
        let mut others = equipped.iter().filter(|(slot, item)| counted(slot, item));
        if others.any(|(slot, item)| item_matches(item, canonical_slot(slot), &test.kind) == test.neg) {
            return false;
        }
        modifier.tags.retain(|tag| !is_test(tag));
    }
    true
}

fn item_matches(item: &Item, slot: &str, kind: &redux_mods::ItemTestKind) -> bool {
    use redux_mods::ItemTestKind::{Name, Rarity, Text};
    match kind {
        Rarity(r) => rarity_key(item.rarity).eq_ignore_ascii_case(r),
        Name(n) => format!("{}, {}", item.name, item.base_name).eq_ignore_ascii_case(n),
        Text(search) if search == "life" => has_life_line(slot, item),
        Text(search) => {
            let (needle, explicit_only) = match search.strip_prefix("explicit ") {
                Some(rest) => (rest, true),
                None => (search.as_str(), false),
            };
            let modifier_ref = format!("{needle} modifier");
            item.explicits
                .iter()
                .chain(item.implicits.iter().filter(|_| !explicit_only))
                .map(|l| l.text.to_ascii_lowercase())
                .any(|l| l.contains(needle) && !l.contains(&modifier_ref))
        }
    }
}

fn is_idol(augment: &str) -> bool {
    const CARVED_IDOLS: [&str; 4] = ["Carved Majesty", "Carved Tenacity", "Carved Mischief", "Carved Cunning"];
    augment.contains("Idol") || CARVED_IDOLS.contains(&augment)
}
