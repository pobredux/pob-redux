//! Planner files taken into a new build: .build files of the game and Maxroll planners.

use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::OnceLock;

use redux_core::spec::{AttributeChoice, PathStep};
use redux_core::{Build, Gem, NodeId, NodeKind, PassiveTree, Result, SocketGroup};
use redux_calc::Refit;
use redux_data::describe::ITEM_STATS;
use redux_data::skills::GemInfo;
use redux_items::bench::{item_from_hints, stat_key, HintReport};
use redux_items::item::Item;
use redux_items::number;
use redux_items::pattern::{find, gsub, is_match};
use serde_json::{json, Value};

use super::import_items::{list, text_of};
use super::progress::ExtraPoints;
use super::{failed, number as as_number, Method, Session};
use crate::imports::{self, Part};
use crate::reads::{attribute_gaps, granted_passives};

pub(super) const METHODS: &[(&str, Method)] =
    &[("import_game_build", import_game_build), ("import_game_builds", import_game_builds), ("import_maxroll_planner", import_maxroll_planner)];

pub(super) const ATTRIBUTES: [(&str, AttributeChoice); 3] =
    [("Strength", AttributeChoice::Str), ("Dexterity", AttributeChoice::Dex), ("Intelligence", AttributeChoice::Int)];
/// Maxroll's step notes name the attribute only by its colour.
const ATTRIBUTE_COLOURS: [&str; 3] = ["200,103,110", "134,189,163", "162,207,251"];
const POINTS_PER_PASSIVE: f64 = 5.0;
/// The area levels of the campaign rewards that have no choice to make.
const REWARD_LEVELS: [(&str, u32); 9] = [
    ("QuestFlagRewardPassiveCroneDropUsed", 2),
    ("QuestFlagRewardPassiveSpiritDraught1Used", 11),
    ("QuestFlagRewardPassiveManorGargoyleUsed", 15),
    ("QuestFlagRewardPassiveKinarhaShrineActivated", 30),
    ("QuestFlagRewardPassiveSpiritDraught2Used", 36),
    ("QuestFlagRewardPassiveSoulCoreConsumableUsed", 37),
    ("QuestFlagRewardPassiveNavaliCorpseActivated", 51),
    ("QuestFlagRewardPassiveWaterWheelVial-TitansHeadUsed", 61),
    ("QuestFlagRewardPassiveGemcrustSkullUsed", 61),
];
pub(super) const SLOTS: [(&str, &str); 15] = [
    ("Weapon1", "Weapon 1"),
    ("Offhand1", "Weapon 2"),
    ("Weapon2", "Weapon 1 Swap"),
    ("Offhand2", "Weapon 2 Swap"),
    ("Weapon3", "Weapon 1 Set 3"),
    ("Offhand3", "Weapon 2 Set 3"),
    ("Helm1", "Helmet"),
    ("BodyArmour1", "Body Armour"),
    ("Gloves1", "Gloves"),
    ("Boots1", "Boots"),
    ("Belt1", "Belt"),
    ("Amulet1", "Amulet"),
    ("Ring1", "Ring 1"),
    ("Ring2", "Ring 2"),
    ("Ring3", "Ring 3"),
];
const SHOWN: usize = 5;

fn rune_names() -> &'static HashMap<String, String> {
    static NAMES: OnceLock<HashMap<String, String>> = OnceLock::new();
    NAMES.get_or_init(|| serde_json::from_str(include_str!("../../data/rune_ids.json")).unwrap_or_default())
}

fn first_few(names: &[String], count: usize) -> String {
    let more = if count > names.len().min(SHOWN) { ", …" } else { "" };
    format!("{}{more}", names.iter().take(SHOWN).cloned().collect::<Vec<_>>().join(", "))
}

fn said<'v>(value: &'v Value, name: &str) -> Option<&'v str> {
    value[name].as_str().filter(|own| !own.is_empty())
}

/// The id of an entry, which is a text or an object with an id.
fn id_in<'v>(entry: &'v Value, place: &str, problems: &mut Vec<String>) -> Option<&'v str> {
    let own = entry.as_str().or_else(|| entry["id"].as_str());
    if own.is_none() {
        problems.push(format!("{place}: expected an id string or an object with an \"id\" string"));
    }
    own
}

fn is_active(entry: &Value, level: f64) -> bool {
    let (from, to) = imports::interval(entry);
    from <= level && level <= to
}

pub(super) fn plain(text: &str) -> String {
    [("%^x%x%x%x%x%x%x", ""), ("%^%d", ""), ("\r", ""), ("[{}]", "")].iter().fold(text.to_string(), |own, (from, to)| gsub(&own, from, to).into_owned())
}

/// The attribute that a note names. "Next node" names the one after it.
fn attribute_hint(text: &str) -> Option<usize> {
    let own = gsub(text, "[Nn]ext node:[^\n]*", "").into_owned();
    let mut found = BTreeSet::new();
    let mut rest = own.as_str();
    while let Some(at) = find(rest, "<rgb%(([%d%s,]+)%)>") {
        let colour = gsub(at.cap(0), "%s", "").into_owned();
        found.extend(ATTRIBUTE_COLOURS.iter().position(|known| *known == colour));
        rest = &rest[at.end..];
    }
    let words = gsub(&plain(&own), "<[^<>]*>", "").into_owned();
    found.extend(ATTRIBUTES.iter().enumerate().filter(|(_, (name, _))| words.contains(name)).map(|(at, _)| at));
    if found.len() == 1 { found.first().copied() } else { None }
}

fn attribute_of_id(id: &str) -> Option<usize> {
    let stem: String = id.chars().take_while(char::is_ascii_alphabetic).collect();
    ATTRIBUTES.iter().position(|(name, _)| name.to_lowercase() == stem)
}

fn counted(counts: &[usize; 3]) -> String {
    ATTRIBUTES.iter().zip(counts).filter(|(_, count)| **count > 0).map(|((name, _), count)| format!("{count} {name}")).collect::<Vec<_>>().join(", ")
}

/// The lines of a gear hint without the markup of guide sites, and whether its stats are numbered.
fn hint_lines(text: &str) -> (Vec<String>, bool) {
    let (mut lines, mut numbered) = (Vec::new(), false);
    for line in text.split('\n') {
        let steps = [("<[^<>]*>{", ""), ("}", ""), ("</?%a+>", ""), ("\r", "")];
        let own = steps.iter().fold(line.to_string(), |own, (from, to)| gsub(&own, from, to).into_owned());
        let own = own.trim();
        if own.is_empty() || own.bytes().all(|byte| byte == b'-') || own.ends_with(':') {
            continue;
        }
        numbered |= !lines.is_empty() && is_match(own, NUMBERED);
        lines.push(own.to_string());
    }
    (lines, numbered)
}

const NUMBERED: &str = "^%d+[%.%)]%s";

fn slot_of(entry: &Value) -> Option<String> {
    let id = text_of(&entry["inventory_id"]);
    let column = as_number(&entry["slot_x"]).unwrap_or(0.0);
    let known = SLOTS.iter().find(|(own, _)| *own == id).map(|(_, slot)| slot.to_string());
    known.or_else(|| match id.as_str() {
        "Flask1" => Some(format!("Flask {}", number::text(column + 1.0))),
        "Charm1" => Some(format!("Charm {}", number::text(column + 1.0))),
        // The game's own id for charms, whose columns follow the two flasks.
        "Trinket1" if column >= 2.0 => Some(format!("Charm {}", number::text(column - 1.0))),
        _ => None,
    })
}

#[derive(Default)]
struct Wanted {
    nodes: Vec<NodeId>,
    listed: BTreeSet<NodeId>,
    sets: BTreeMap<NodeId, u32>,
    texts: BTreeMap<NodeId, String>,
    attributes: BTreeMap<NodeId, usize>,
    missing: Vec<String>,
}

fn wanted_passives(tree: &PassiveTree, file: &Value, level: f64, problems: &mut Vec<String>) -> Wanted {
    let mut out = Wanted::default();
    let (mut in_base, mut in_sets): (BTreeSet<NodeId>, BTreeMap<NodeId, BTreeSet<u32>>) = Default::default();
    for (at, entry) in list(file, "passives").iter().enumerate() {
        let place = format!("passives[{}]", at + 1);
        let Some(id) = id_in(entry, &place, problems).filter(|_| is_active(entry, level)) else { continue };
        let given = entry["node"].as_u64().and_then(|id| NodeId::try_from(id).ok()).filter(|id| tree.node_by_id(*id).is_some());
        let Some(node) = given.or_else(|| tree.idx_by_string_id(id).map(|own| tree.node(own).id)) else {
            out.missing.push(id.into());
            continue;
        };
        if let Some(text) = entry["additional_text"].as_str() {
            out.texts.entry(node).or_insert_with(|| text.into());
        }
        if let Some(own) = ATTRIBUTES.iter().position(|(name, _)| entry["attribute"] == *name) {
            out.attributes.entry(node).or_insert(own);
        }
        if out.listed.insert(node) {
            out.nodes.push(node);
        }
        let set = as_number(&entry["weapon_set"]);
        if !entry["weapon_set"].is_null() && set.is_none_or(|set| !(0.0..=3.0).contains(&set) || set.fract() != 0.0) {
            problems.push(format!("{place}: \"weapon_set\" must be 0, 1, 2 or 3"));
            in_base.insert(node);
        } else if let Some(set) = set.filter(|set| *set > 0.0) {
            in_sets.entry(node).or_default().insert(set as u32);
        } else {
            in_base.insert(node);
        }
    }
    // A passive that is also listed without a set is part of the main tree.
    let only = |(node, sets): (NodeId, BTreeSet<u32>)| Some((node, *sets.first().filter(|_| sets.len() == 1 && !in_base.contains(&node))?));
    out.sets = in_sets.into_iter().filter_map(only).collect();
    out
}

/// The class and ascendancy a file is for, from its own words and from the passives it lists.
fn class_for(tree: &PassiveTree, file: &Value, wanted: &Wanted, open: u32, problems: &mut Vec<String>) -> (u32, u32) {
    let mut classes: Vec<_> = tree.classes.iter().filter(|class| tree.class_start(class.id).is_some()).collect();
    classes.sort_by_key(|class| class.id);
    let reach = |class: u32| {
        let Some(start) = tree.class_start(class) else { return 0 };
        let (mut seen, mut queue) = (BTreeSet::from([start]), vec![start]);
        while let Some(at) = queue.pop() {
            queue.extend(tree.node(at).neighbors.iter().filter(|&&next| wanted.listed.contains(&tree.node(next).id)).filter(|&&next| seen.insert(next)));
        }
        seen.len() - 1
    };
    let reached: BTreeMap<u32, usize> = classes.iter().map(|class| (class.id, reach(class.id))).collect();
    let score = |class: &redux_core::TreeClass| reached[&class.id] * 2 + usize::from(!class.ascendancies.is_empty());
    let mut best: Option<&redux_core::TreeClass> = None;
    for class in &classes {
        if best.is_none_or(|own| score(class) > score(own)) {
            best = Some(class);
        }
    }
    let name = |id: u32| tree.classes.iter().find(|class| class.id == id).map_or_else(|| id.to_string(), |class| class.name.clone());
    let mut own = None;
    if let Some(named) = file["ascendancy"].as_str().or(file["ascendancy_class"].as_str()) {
        own = super::import_character::class_named(tree, named).map(|ids| (ids, format!("\"ascendancy\" {named}")));
        if own.is_none() {
            problems.push(format!("\"ascendancy\": unknown ascendancy {named} (inferred from the tree instead)"));
        }
    }
    let of_nodes = wanted.listed.iter().find_map(|id| {
        let key = tree.node_by_id(*id)?.ascendancy.as_ref()?;
        tree.classes.iter().find_map(|class| {
            let own = class.ascendancies.iter().find(|own| own.key == *key || own.replaces.as_ref() == Some(key))?;
            Some(((class.id, own.id), own.name.clone()))
        })
    });
    if let Some((ids, ascendancy)) = own.is_none().then_some(of_nodes.as_ref()).flatten() {
        own = Some((*ids, format!("its {ascendancy} passives")));
    }
    // Guide sites export trees that need not reach the class start, so ascendancy passives settle the class.
    let pinned = own.as_ref().zip(of_nodes.as_ref()).is_some_and(|((own, _), (of_nodes, _))| own.0 == of_nodes.0);
    if let Some(((class, _), source)) = own.as_ref().filter(|_| !pinned && !wanted.nodes.is_empty()) {
        let own_reach = reached.get(class).copied().unwrap_or(0);
        if let Some(best) = best.filter(|best| own_reach * 2 < reached[&best.id]) {
            problems.push(format!(
                "{source} says {}, but the passives connect to the {} start ({own_reach} of {} reachable vs {}) — imported as {} without an ascendancy; the file's class label is wrong or the tree is",
                name(*class), best.name, wanted.nodes.len(), reached[&best.id], best.name
            ));
            return (best.id, 0);
        }
    }
    if let Some((ids, _)) = own {
        return ids;
    }
    let Some(best) = best else { return (open, 0) };
    if !wanted.nodes.is_empty() {
        let is_twin = |class: &&&redux_core::TreeClass| class.id != best.id && score(class) == score(best) && tree.class_start(class.id) == tree.class_start(best.id);
        let twins: Vec<&str> = classes.iter().filter(is_twin).map(|class| class.name.as_str()).collect();
        if !twins.is_empty() {
            problems.push(format!(
                "the file names no ascendancy and {} shares its start with {}, so it was imported as {}; change the class if the build is {}",
                best.name, twins.join(" and "), best.name, twins.join(" or ")
            ));
        }
    }
    (best.id, 0)
}

/// Passives that a later tree put between two of the listed ones: up to two in a row.
fn connectors(tree: &PassiveTree, taken: impl Iterator<Item = NodeId>, listed: &BTreeSet<NodeId>) -> Vec<NodeId> {
    let mut have: BTreeSet<NodeId> = taken.filter(|id| tree.node_by_id(*id).is_some()).collect();
    let mut added = Vec::new();
    let beside = |id: NodeId| tree.node_by_id(id).into_iter().flat_map(|node| &node.neighbors).map(|&at| tree.node(at)).filter(|node| node.ascendancy.is_none());
    for _ in 0..50 {
        let mut queue: VecDeque<NodeId> = have.iter().copied().collect();
        let mut order = Vec::new();
        while let Some(id) = queue.pop_front() {
            order.push(id);
            for next in beside(id).filter(|next| listed.contains(&next.id)) {
                if have.insert(next.id) {
                    queue.push_back(next.id);
                }
            }
        }
        let mut steps: BTreeMap<NodeId, (u32, Option<NodeId>)> = order.iter().map(|id| (*id, (0, None))).collect();
        let mut at = 0;
        let mut found = None;
        while let Some(id) = order.get(at).copied().filter(|_| found.is_none()) {
            at += 1;
            let depth = steps[&id].0;
            for next in beside(id) {
                if !have.contains(&next.id) && listed.contains(&next.id) {
                    if depth > 0 {
                        found = Some(id);
                        break;
                    }
                } else if depth < 2 && !steps.contains_key(&next.id) && !listed.contains(&next.id) && !next.traits.campaign_reward && matches!(next.kind, NodeKind::Normal | NodeKind::Notable) {
                    steps.insert(next.id, (depth + 1, Some(id)));
                    order.push(next.id);
                }
            }
        }
        let Some(mut from) = found else { break };
        while let Some((_, Some(before))) = steps.get(&from).copied() {
            have.insert(from);
            added.push(from);
            from = before;
        }
    }
    added
}

#[derive(Default)]
struct Imported {
    allocated: usize,
    requested: usize,
    missing: Vec<String>,
    missing_skills: Vec<String>,
    groups: usize,
    gear: usize,
    hints: Vec<Hint>,
    hints_note: Option<String>,
}

#[derive(Clone, PartialEq)]
struct Hint {
    id: String,
    unique: Option<String>,
    text: String,
}

struct Tree {
    wanted: Wanted,
    /// The listed passives with those put between them.
    all: Vec<NodeId>,
    class: u32,
    by_id: [usize; 3],
    open: Vec<NodeId>,
}

impl Session {
    fn planner_tree(&mut self, file: &Value, level: f64, problems: &mut Vec<String>) -> Result<Tree> {
        let version = self.engine.latest_tree_version().map(str::to_string);
        let tree = self.engine.tree_of_version(version.as_deref());
        let wanted = wanted_passives(tree, file, level, problems);
        let (class, ascendancy) = class_for(tree, file, &wanted, self.spec()?.class_id, problems);
        let mut spec = self.spec()?.clone();
        (spec.class_id, spec.ascend_class_id, spec.tree_version) = (class, ascendancy, version.clone());
        spec.secondary_ascend_class_id = spec.secondary_ascend_class_id.map(|_| 0);
        super::tree_version::name_class_ids(&mut spec, tree);
        spec.allocated = self.starts_of(&spec).into_iter().collect();
        let starts = spec.allocated.clone();
        self.take_nodes(&mut spec, &wanted, &wanted.nodes);
        *self.spec_mut()? = spec.clone();
        self.drop_loose();
        let tree = self.engine.tree_of_version(version.as_deref());
        let between = connectors(tree, self.spec()?.allocated.iter().copied(), &wanted.listed);
        let mut all = wanted.nodes.clone();
        if !between.is_empty() {
            all.extend(&between);
            let names: Vec<String> = between.iter().filter_map(|id| tree.node_by_id(*id)).map(|node| node.name.clone()).collect();
            problems.push(format!(
                "Added {} passive{} the file skips between its own ({}), as the tree has changed since it was made",
                between.len(), if between.len() == 1 { "" } else { "s" }, first_few(&names, names.len())
            ));
            spec.allocated = starts;
            self.take_nodes(&mut spec, &wanted, &all);
            *self.spec_mut()? = spec;
            self.drop_loose();
        }
        Ok(Tree { wanted, all, class, by_id: [0; 3], open: Vec::new() })
    }

    /// A listed option of a passive with a choice names what was chosen.
    fn take_choices(&self, spec: &mut redux_core::PassiveSpec) {
        let tree = self.engine.tree_for_spec(spec);
        let mut chosen: BTreeMap<NodeId, BTreeSet<u32>> = BTreeMap::new();
        for (parent, option) in spec.allocated.iter().filter_map(|id| tree.node_by_id(*id)?.variant_of) {
            if spec.allocated.contains(&parent) {
                chosen.entry(parent).or_default().extend(option);
            }
        }
        let single = chosen.into_iter().filter(|(_, options)| options.len() == 1);
        spec.variant_overrides = single.filter_map(|(parent, options)| Some((parent, options.first().copied()?))).collect();
    }

    /// A passive can lose its route once the one before it is gone, so this repeats until all are joined.
    fn drop_loose(&mut self) {
        let tree = self.engine.tree_for_build(&self.build);
        super::tree::name_class(&mut self.build, tree);
        let count = |build: &Build| build.active_spec_ref().map(|spec| spec.allocated.len());
        loop {
            let before = count(&self.build);
            redux_calc::drop_orphans(&mut self.build, tree, Some(self.engine.bases()));
            if count(&self.build) == before {
                break;
            }
        }
    }

    fn take_nodes(&self, spec: &mut redux_core::PassiveSpec, wanted: &Wanted, nodes: &[NodeId]) {
        let tree = self.engine.tree_for_spec(spec);
        spec.weapon_set_nodes = Default::default();
        for id in nodes.iter().filter(|id| tree.node_by_id(**id).is_some_and(|node| node.kind != NodeKind::Mastery)) {
            spec.allocated.insert(*id);
            if let Some(set) = wanted.sets.get(id).and_then(|set| spec.weapon_set_nodes.get_mut(*set as usize - 1)) {
                set.insert(*id);
            }
        }
        self.take_choices(spec);
    }

    /// Sets the attributes that a note or an id names. The others wait for the requirements.
    fn take_attributes(&mut self, own: &mut Tree) -> Result<()> {
        for &id in &own.all {
            let node = self.tree().node_by_id(id).filter(|node| node.traits.attribute && self.has(id));
            let Some(node) = node else { continue };
            let hint = own.wanted.attributes.get(&id).copied().or_else(|| attribute_hint(own.wanted.texts.get(&id)?));
            let Some(pick) = hint.or_else(|| attribute_of_id(node.string_id.as_deref()?)) else {
                own.open.push(id);
                continue;
            };
            own.by_id[pick] += usize::from(hint.is_none());
            self.spec_mut()?.attribute_overrides.insert(id, ATTRIBUTES[pick].1);
        }
        Ok(())
    }

    fn take_rewards(&mut self) -> Result<()> {
        let level = self.build.level;
        let earned = |id: &str| REWARD_LEVELS.iter().any(|(own, at)| *own == id && *at <= level);
        let nodes = self.tree().nodes().iter().filter(|node| node.traits.campaign_reward && node.string_id.as_deref().is_some_and(earned));
        let ids: Vec<NodeId> = nodes.map(|node| node.id).collect();
        self.spec_mut()?.allocated.extend(ids);
        Ok(())
    }

    fn planner_gem(&self, id: &str) -> Option<&GemInfo> {
        let skills = self.engine.skills();
        let swapped = [id.replace("/Gems/", "/Gem/"), id.replace("/Gem/", "/Gems/")];
        std::iter::once(id).chain(swapped.iter().map(String::as_str)).find_map(|id| {
            let of_game_id = || skills.gems_by_id.values().filter(|own| own.game_id == id).min_by(|a, b| a.id.cmp(&b.id));
            skills.gems_by_id.get(id).or_else(of_game_id)
        })
    }

    /// The gem of a file. PoB's data can lack a new tier, and then the tier below stands in.
    fn gem_or_lower(&self, id: &str, stood_in: &mut BTreeSet<String>, problems: &mut Vec<String>) -> Option<GemInfo> {
        if let Some(own) = self.planner_gem(id) {
            return Some(own.clone());
        }
        // The game's row for a bound spectre names Bind Spectre as its gem.
        if id.replace("/Gem/", "/Gems/") == "Metadata/Items/Gems/SkillGemBindSpectre" {
            return self.planner_gem("Metadata/Items/Gems/SkillGemSummonSpectre").cloned();
        }
        let (stem, lower, tier) = match (id.strip_suffix("Three"), id.strip_suffix("Two")) {
            (Some(stem), _) => (stem, &["Two", ""][..], "III"),
            (_, Some(stem)) => (stem, &[""][..], "II"),
            _ => return None,
        };
        let own = lower.iter().find_map(|lower| self.planner_gem(&format!("{stem}{lower}")))?;
        if stood_in.insert(id.into()) {
            problems.push(format!("PoB has no data for {} {tier} yet, so {} stands in for it", gsub(&own.name, " I+$", ""), own.name));
        }
        Some(own.clone())
    }

    fn new_gem(&self, info: &GemInfo, from: &Value) -> Gem {
        let effect = self.engine.skills().effects.get(&info.granted_effect_id);
        let quality = as_number(&from["quality"]).unwrap_or(self.options.gem_quality);
        let mut gem = Gem { count: 1, enabled: true, enable_global: [true; 2], quality: quality.max(0.0) as u32, ..Default::default() };
        self.become_gem(&mut gem, info);
        gem.level = as_number(&from["level"]).map_or_else(|| super::skills::natural_max(info, effect), |level| level.max(1.0) as u32);
        self.check_level(&mut gem);
        gem
    }

    fn take_planned_skills(&mut self, file: &Value, level: f64, problems: &mut Vec<String>, out: &mut Imported) -> Result<()> {
        let (mut stood_in, mut seen) = (BTreeSet::new(), BTreeSet::new());
        let mut groups = Vec::new();
        for (at, entry) in list(file, "skills").iter().enumerate() {
            let place = format!("skills[{}]", at + 1);
            let Some(id) = id_in(entry, &place, problems).filter(|_| is_active(entry, level)) else { continue };
            let Some(info) = self.gem_or_lower(id, &mut stood_in, problems) else {
                out.missing_skills.push(id.into());
                continue;
            };
            let supports = list(entry, "support_skills");
            // Planners often list a gem twice: in its setup, and once more alone.
            if !seen.insert(info.id.clone()) && supports.is_empty() {
                continue;
            }
            let mut group = SocketGroup { enabled: true, main_active_skill: 1, gems: vec![self.new_gem(&info, entry)], ..Default::default() };
            if !entry["support_skills"].is_null() && !entry["support_skills"].is_array() {
                problems.push(format!("{place}: \"support_skills\" must be an array"));
            }
            for (at, own) in supports.iter().enumerate() {
                let Some(id) = id_in(own, &format!("{place}.support_skills[{}]", at + 1), problems).filter(|_| is_active(own, level)) else { continue };
                match self.gem_or_lower(id, &mut stood_in, problems) {
                    Some(info) => group.gems.push(self.new_gem(&info, own)),
                    None => out.missing_skills.push(id.into()),
                }
            }
            groups.push(group);
        }
        out.groups = groups.len();
        self.groups_mut()?.extend(groups);
        if file["gemOrder"].is_object() {
            let mut order = Vec::new();
            for id in list(&file["gemOrder"], "gems") {
                order.push(self.gem_or_lower(&text_of(id), &mut stood_in, problems).map(|own| own.game_id));
            }
            let mut gems: Vec<&mut Gem> = self.groups_mut()?.iter_mut().flat_map(|group| &mut group.gems).collect();
            for (at, id) in order.into_iter().enumerate() {
                let own = id.and_then(|id| gems.iter_mut().find(|gem| gem.gem_id == id && gem.pickup.is_none()));
                if let Some(gem) = own {
                    gem.pickup = Some(at as u32 + 1);
                }
            }
            let (open, stage) = (self.build.active_skill_set, as_number(&file["gemOrder"]["level"]));
            if let Some(set) = self.build.skill_sets.iter_mut().find(|set| set.id == open) {
                set.stage_level = stage.map(|level| level as u32);
            }
        }
        if out.groups > 0 {
            self.build.main_socket_group = 1;
        }
        Ok(())
    }

    fn hinted_item(&self, entry: &Value, lines: &[String], numbered: bool, report: &mut HintReport) -> Result<Option<Item>> {
        let data = self.engine.words().items(self.game())?;
        let of_mod = |line: &String| (!numbered || is_match(line, NUMBERED)).then(|| gsub(line, "^%d+[%.%)]%s+", "").into_owned());
        let mods: Vec<String> = lines.iter().skip(1).filter_map(of_mod).collect();
        let valued = mods.iter().filter(|line| !line.contains('#')).cloned().collect::<Vec<_>>().join("\n");
        let read = |raw: String| Some(Item::from_raw(data, &raw)).filter(|item| item.base.is_some());
        if let Some(name) = said(entry, "unique_name") {
            // Authors sometimes put a note after the name, as in "Darkness Enthroned (gloves)".
            let bare = gsub(name, "%s*%b()%s*$", "").to_lowercase();
            if let Some(own) = data.unique_titled(&name.to_lowercase()).or_else(|| data.unique_titled(&bare)) {
                return Ok(read(own.text(data)));
            }
            return Ok(lines.first().and_then(|base| read(format!("Rarity: UNIQUE\n{name}\n{base}\n{valued}"))));
        }
        let Some(base) = lines.first() else { return Ok(None) };
        let rare = |base: &str| read(format!("Rarity: RARE\nImported {base}\n{base}\n{valued}"));
        let level = f64::from(self.build.level.max(1));
        let own = item_from_hints(data, base, &mods, level, report).or_else(|| rare(base));
        Ok(own.or_else(|| rare(&gsub(base, "%s*%b()%s*$", "")).filter(|_| base.contains('('))))
    }

    fn take_hints(&mut self, file: &Value, level: f64, problems: &mut Vec<String>, out: &mut Imported) -> Result<Vec<(u32, String)>> {
        let mut report = HintReport::default();
        let mut off_hands = Vec::new();
        for (at, entry) in list(file, "inventory_slots").iter().enumerate() {
            if !entry.is_object() {
                problems.push(format!("inventory_slots[{}]: expected an object", at + 1));
                continue;
            }
            if !is_active(entry, level) {
                continue;
            }
            let text = text_of(&entry["additional_text"]);
            let (lines, numbered) = hint_lines(&text);
            let slot = slot_of(entry);
            if let Some(mut item) = self.hinted_item(entry, &lines, numbered, &mut report)? {
                let id = self.store(&mut item)?;
                match slot {
                    Some(slot) if slot.starts_with("Weapon 2") => off_hands.push((id, slot)),
                    Some(slot) if self.has_slot(&slot) && self.build.items.get(&id).is_some_and(|item| self.fits(item, &slot)) => self.wear(&slot, id),
                    _ => {}
                }
                out.gear += 1;
            } else if !lines.is_empty() || said(entry, "unique_name").is_some() {
                out.hints.push(Hint { id: text_of(&entry["inventory_id"]), unique: said(entry, "unique_name").map(str::to_string), text });
            }
        }
        if report.wanted > 0 {
            out.hints_note = Some(format!(
                "The gear lists stats without values, so its {} items are example rares: {} of {} listed stats, each at its best tier for item level {} and rolled in the middle{}",
                report.items, report.resolved, report.wanted, self.build.level.max(1),
                if report.skipped.is_empty() { String::new() } else { format!(". Not matched: {}", first_few(&report.skipped, report.skipped.len())) }
            ));
        }
        Ok(off_hands)
    }

    fn stat_lines(&self, stats: &Value) -> Result<Vec<String>> {
        let stats: BTreeMap<String, f64> = stats.as_object().into_iter().flatten().filter_map(|(name, value)| Some((name.clone(), as_number(value)?))).collect();
        Ok(self.engine.words().item_stats()?.describe(&stats, ITEM_STATS).into_iter().map(|own| own.line).collect())
    }

    /// Maxroll leaves the name off some uniques. The one of this base that shares the most lines is it.
    fn unique_on(&self, base: &str, lines: &[String]) -> Result<Option<String>> {
        let data = self.engine.words().items(self.game())?;
        let mut best: Option<(&Item, usize)> = None;
        for item in data.uniques().values().filter(|item| item.base_name.as_deref() == Some(base)) {
            let keys: BTreeSet<String> = item.explicit_lines.iter().map(|line| stat_key(&line.line)).collect();
            let score = lines.iter().filter(|line| keys.contains(&stat_key(line))).count();
            if best.is_none_or(|(_, most)| score > most) {
                best = Some((item, score));
            }
        }
        Ok(best.and_then(|(item, _)| item.title.clone()))
    }

    /// The item as pathofexile.com would give it.
    fn maxroll_item(&self, entry: &Value) -> Result<Option<Value>> {
        let own = &entry["item"];
        let data = self.engine.words().items(self.game())?;
        let rarity = own["rarity"].as_str().unwrap_or_default();
        let frame = ["normal", "magic", "rare", "unique"].iter().position(|name| *name == rarity);
        let Some((base, frame)) = own["base"].as_str().and_then(|id| data.bases.get(id)).zip(frame) else { return Ok(None) };
        let mut mods: BTreeMap<&str, Vec<Value>> = BTreeMap::new();
        let mut lines: BTreeMap<&str, Vec<String>> = BTreeMap::new();
        for (group, list) in own["mods"].as_object().into_iter().flatten() {
            let kind = ["implicit", "enchant"].into_iter().find(|own| own == group).unwrap_or("explicit");
            for (id, stats) in list.as_object().into_iter().flatten() {
                mods.entry(group).or_default().push(json!({ "id": id, "stats": stats }));
                lines.entry(kind).or_default().extend(self.stat_lines(stats)?);
            }
        }
        let mut name = said(own, "name").map(str::to_string);
        if rarity == "unique" && name.is_none() {
            name = self.unique_on(&base.name, lines.get("explicit").map_or(&[], Vec::as_slice))?;
        }
        let shown = match rarity {
            "magic" | "normal" => String::new(),
            "rare" => name.unwrap_or_else(|| "Imported".into()),
            _ => name.unwrap_or_default(),
        };
        let held = own["sockets"].as_array().map_or(&[][..], Vec::as_slice);
        let rune = |(at, id): (usize, &Value)| {
            let id = text_of(id);
            let rune = rune_names().get(id.rsplit('/').next()?)?;
            Some(json!({ "socket": at, "baseType": rune }))
        };
        let mut out = json!({
            "id": entry["uid"], "frameType": frame, "name": shown, "typeLine": base.name, "baseType": base.name,
            "ilvl": as_number(&own["ilvl"]).unwrap_or(0.0), "mods": mods,
            "sockets": vec![json!({ "type": "rune" }); held.len()],
            "socketedItems": held.iter().enumerate().filter_map(rune).collect::<Vec<_>>(),
            "runeMods": self.stat_lines(&own["stats"]["rune"])?,
        });
        for (kind, name) in [("implicit", "implicitMods"), ("explicit", "explicitMods"), ("enchant", "enchantMods")] {
            out[name] = json!(lines.remove(kind).unwrap_or_default());
        }
        if let Some(quality) = as_number(&own["quality"]).filter(|own| *own > 0.0) {
            out["properties"] = json!([{ "name": "Quality", "values": [[format!("+{}%", number::text(quality))]] }]);
        }
        if as_number(&own["flags"]).unwrap_or(0.0) % 2.0 == 1.0 {
            out["corrupted"] = true.into();
        }
        Ok(Some(out))
    }

    fn has_slot(&self, slot: &str) -> bool {
        self.slot_name(&slot.into()).is_ok_and(|own| own == slot)
    }

    fn take_items(&mut self, file: &Value, problems: &mut Vec<String>, out: &mut Imported) -> Result<()> {
        for entry in list(file, "items") {
            let slot = entry["slot"].as_str().unwrap_or_default();
            let own = self.maxroll_item(entry)?.filter(|_| self.has_slot(slot));
            let arrived = match own {
                Some(own) => self.item_reader(false)?.read(&own, slot),
                None => None,
            };
            let before = self.held(slot);
            if let Some(arrived) = arrived {
                self.receive(arrived, None)?;
            }
            if ![0, before].contains(&self.held(slot)) {
                out.gear += 1;
            } else {
                problems.push(format!("PoB could not read the item in {slot}"));
            }
        }
        Ok(())
    }

    /// A flask or charm that arrives stays switched off.
    fn wear(&mut self, slot: &str, item: u32) {
        self.put(slot, item);
        let open = self.build.active_item_set;
        self.build.item_sets.iter_mut().filter(|set| set.id == open).for_each(|set| set.active_slots.retain(|own, _| own != slot));
    }

    /// An off-hand is valid only beside its main hand, and a passive may allow more.
    fn take_off_hands(&mut self, off_hands: Vec<(u32, String)>, problems: &mut Vec<String>) {
        if !off_hands.is_empty() {
            self.regroup(Refit::InUse);
        }
        for (id, slot) in off_hands {
            let Some(item) = self.build.items.get(&id) else { continue };
            if self.fits(item, &slot) {
                self.wear(&slot, id);
                continue;
            }
            let main = self.build.items.get(&self.held(&slot.replacen("Weapon 2", "Weapon 1", 1)));
            let main = main.map_or_else(|| "an empty main hand".to_string(), |own| self.item_name(own));
            problems.push(format!("{} cannot be held beside {main}, so it is in your items but not equipped", self.item_name(item)));
        }
    }

    fn item_name(&self, item: &redux_core::Item) -> String {
        let data = self.engine.words().items(self.game()).ok();
        let read = data.and_then(|data| self.engine.words().read_item(data, item).ok().flatten());
        read.map_or_else(|| item.name.clone(), |own| own.name.clone())
    }

    /// Gives the open passives to the attribute that gems and gear lack the most.
    fn give_attributes(&mut self, own: &Tree) -> Result<[usize; 3]> {
        let mut given = [0; 3];
        if own.open.is_empty() {
            return Ok(given);
        }
        self.regroup(Refit::InUse);
        self.hand_over()?;
        let gaps = attribute_gaps(&self.engine, &self.counted())?;
        let mut short = gaps.map(|own| own.need - own.have);
        let mut fallback = 0;
        for at in 1..3 {
            if own.by_id[at] > own.by_id[fallback] || own.by_id[at] == own.by_id[fallback] && gaps[at].have > gaps[fallback].have {
                fallback = at;
            }
        }
        for &id in &own.open {
            let (mut pick, mut gap) = (fallback, 0.0);
            for (at, short) in short.iter().enumerate() {
                if *short > gap {
                    (pick, gap) = (at, *short);
                }
            }
            self.spec_mut()?.attribute_overrides.insert(id, ATTRIBUTES[pick].1);
            short[pick] -= POINTS_PER_PASSIVE;
            given[pick] += 1;
        }
        Ok(given)
    }

    /// Finds what became of passives out of reach: an anoint, a grant of gear, or gone.
    fn settle_lost(&mut self, lost: &[NodeId], own: &Tree, problems: &mut Vec<String>, out: &mut Imported) -> Result<()> {
        self.regroup(Refit::InUse);
        self.hand_over()?;
        let state = crate::reads::ItemState::of(&self.engine, &self.known())?;
        let anoints: Vec<NodeId> = lost.iter().copied().filter(|id| state.bench.anoints.iter().any(|own| own.id == *id && !own.recipe.is_empty())).collect();
        let amulet = self.held("Amulet");
        let is_bare = self.build.items.get(&amulet).is_some_and(|item| !item.all_mod_lines().any(|line| line.text.trim().starts_with("Allocates ")));
        // poe.ninja lists the anoint of the amulet as a passive.
        if let [node] = anoints[..] {
            if is_bare {
                let data = self.engine.words().items(self.game())?;
                let answer = redux_items::bench::answer(data, &state.bench, "set_item_anoint", &json!({ "itemId": amulet, "nodeId": node }));
                if let Some(Ok(redux_items::bench::Answer { change: redux_items::bench::Change::Item(item), .. })) = answer {
                    self.build.items.insert(amulet, super::items::saved(&item, data)?);
                    let name = self.tree().node_by_id(node).map(|node| node.name.clone()).unwrap_or_default();
                    problems.push(format!("Anointed the amulet with {name}, which the file lists as a passive"));
                    self.regroup(Refit::InUse);
                    self.hand_over()?;
                    self.dress_companion();
                    self.drop_misfits();
                    self.drop_charms()?;
                }
            }
        }
        let granted = granted_passives(&self.engine, &self.build)?;
        let gone: Vec<NodeId> = lost.iter().copied().filter(|id| !granted.contains(id)).collect();
        out.allocated += lost.len() - gone.len();
        if gone.is_empty() {
            return Ok(());
        }
        let node = |id: &NodeId| self.tree().node_by_id(*id);
        let names: Vec<String> = gone.iter().map(|id| node(id).map_or_else(|| id.to_string(), |node| node.name.clone())).collect();
        let grantable = gone.iter().filter_map(node).any(|node| node.kind != NodeKind::Socket);
        let class = self.tree().classes.iter().find(|class| class.id == own.class).map_or_else(|| own.class.to_string(), |class| class.name.clone());
        problems.push(format!(
            "{} of {} passives could not be connected to the tree from the {class} start and were dropped by PoB ({}).{}",
            gone.len(), own.wanted.nodes.len(), first_few(&names, names.len()),
            if grantable { " An anoint or a jewel such as Megalomaniac may grant them; add that item to get them back." } else { "" }
        ));
        Ok(())
    }

    /// The format names no main skill, so the group with the most damage is it.
    fn choose_main_group(&mut self) -> Result<()> {
        self.regroup(Refit::InUse);
        let groups = &self.skill_set()?.groups;
        let own: Vec<usize> = groups.iter().enumerate().filter(|(_, group)| group.enabled && group.source.is_none()).map(|(at, _)| at).collect();
        let mut best = own.first().map(|at| (*at, -1.0));
        if own.len() > 1 {
            for at in own {
                let mut trial = self.counted();
                trial.main_socket_group = at as u32 + 1;
                let view = self.engine.view_of(&trial)?;
                let damage = ["CombinedDPS", "TotalDPS"].iter().find_map(|name| view.outputs.player.get(name)).unwrap_or(0.0);
                if best.is_none_or(|(_, most)| damage > most) {
                    best = Some((at, damage));
                }
            }
        }
        if let Some((at, _)) = best {
            self.build.main_socket_group = at as u32 + 1;
        }
        Ok(())
    }

    fn take_part(&mut self, file: &Value, level: f64, extra: ExtraPoints, problems: &mut Vec<String>) -> Result<Imported> {
        let mut out = Imported::default();
        let mut own = self.planner_tree(file, level, problems)?;
        let (kept, lost): (Vec<NodeId>, Vec<NodeId>) = own.wanted.nodes.iter().partition(|id| self.has(**id));
        (out.allocated, out.requested) = (kept.len(), own.wanted.nodes.len());
        out.missing = std::mem::take(&mut own.wanted.missing);
        if let Some(level) = as_number(&file["characterLevel"]) {
            self.build.level = level.clamp(1.0, 100.0) as u32;
            self.set_auto(false);
        } else if out.allocated > 0 {
            self.set_auto(true);
            self.build.level = self.progress(extra).1;
        }
        self.take_attributes(&mut own)?;
        self.take_rewards()?;
        let by_string = |id: &str| self.tree().idx_by_string_id(id).map(|at| self.tree().node(at).id);
        let path = match file["path"].as_array() {
            Some(steps) => Some(steps.iter().filter_map(|own| Some(PathStep { id: own["id"].as_u64()?.try_into().ok()?, set: own["set"].as_u64().unwrap_or(0) as u32, remove: own["remove"] == true })).collect()),
            None => imports::path_in(file, level, by_string).map(|steps| steps.into_iter().map(|own| PathStep { id: own.id, set: own.weapon_set, remove: own.remove }).collect()),
        };
        self.spec_mut()?.path = path;
        self.take_planned_skills(file, level, problems, &mut out)?;
        let off_hands = self.take_hints(file, level, problems, &mut out)?;
        self.take_items(file, problems, &mut out)?;
        self.take_off_hands(off_hands, problems);
        problems.extend(out.hints_note.take());
        let given = self.give_attributes(&own)?;
        let (by_id, given) = (counted(&own.by_id), counted(&given));
        let told = [(&by_id, "follow their node names"), (&given, "go to the gems' and gear's attribute requirements")];
        let told: Vec<String> = told.iter().filter(|(counts, _)| !counts.is_empty()).map(|(counts, words)| format!("{counts} {words}")).collect();
        if !told.is_empty() {
            problems.push(format!("The file does not say which attribute its \"+5 to any Attribute\" passives take, so {}", told.join(" and ")));
        }
        if out.groups > 0 {
            redux_calc::number_groups(&mut self.build);
            self.regroup(Refit::InUse);
            if self.merge_granted()? {
                self.regroup(Refit::InUse);
            }
        }
        if !lost.is_empty() {
            self.settle_lost(&lost, &own, problems, &mut out)?;
        }
        if out.groups > 0 {
            self.choose_main_group()?;
        }
        self.follow_path()?;
        Ok(out)
    }

    fn name_first(&mut self, name: &str) {
        let build = &mut self.build;
        build.specs.iter_mut().for_each(|spec| spec.title = Some(name.into()));
        build.item_sets.iter_mut().for_each(|set| set.title = name.into());
        build.skill_sets.iter_mut().for_each(|set| set.title = Some(name.into()));
        build.config_sets.iter_mut().for_each(|set| set.title = name.into());
    }

    fn take_parts(&mut self, parts: Vec<Part>, name: String) -> Result<Value> {
        self.start_empty()?;
        self.name = name;
        let several = parts.len() > 1;
        let (mut used, mut raised): (BTreeSet<String>, Vec<(String, Vec<String>)>) = Default::default();
        let (mut missing, mut missing_skills, mut hints) = (Vec::new(), Vec::new(), Vec::new());
        let (count, first) = (parts.len(), parts.first().map(|part| part.file.clone()).unwrap_or_default());
        let told = self.edit(|own| {
            let mut last = Imported::default();
            for (at, part) in parts.into_iter().enumerate() {
                let bare: String = part.name.chars().filter(|letter| !matches!(letter, '{' | '}')).collect();
                let numbered = (2..).map(|n: u32| format!("{bare} {n}"));
                let name = std::iter::once(bare.clone()).chain(numbered).find(|name| !several || used.insert(name.clone())).unwrap_or_default();
                let extra = own.extra_points();
                if several && at == 0 {
                    own.name_first(&name);
                } else if several {
                    own.manage_within(&[json!({ "op": "new", "name": name, "sets": "own", "open": true })])?;
                }
                let mut problems = part.problems;
                last = own.take_part(&part.file, part.level, extra, &mut problems)?;
                for problem in problems {
                    match raised.iter_mut().find(|(own, _)| *own == problem) {
                        Some((_, names)) if names.last() == Some(&name) => {}
                        Some((_, names)) => names.push(name.clone()),
                        None => raised.push((problem, vec![name.clone()])),
                    }
                }
                add_new(&mut missing, &last.missing);
                add_new(&mut missing_skills, &last.missing_skills);
                add_new(&mut hints, &last.hints);
            }
            let issues: Vec<String> = raised.iter().map(|(own, names)| if names.len() == count { own.clone() } else { format!("{}: {own}", names.join(", ")) }).collect();
            own.build.notes = notes(&first, &hints, &issues, &missing, &missing_skills);
            own.drop_misfits();
            super::calcs::start_on_main_skill(&mut own.build);
            Ok(json!({
                "allocated": last.allocated,
                "requested": last.requested,
                "missingPassives": missing,
                "skillGroups": last.groups,
                "missingSkills": missing_skills,
                "gearItems": last.gear,
                "gearHints": hints.len(),
                "warnings": issues,
                "loadouts": count,
            }))
        })?;
        self.trees = self.build.specs.iter().map(super::tree::TreeHistory::new).collect();
        let mut out = told;
        out["info"] = self.answer("get_build")?;
        Ok(out)
    }
}

fn add_new<T: Clone + PartialEq>(all: &mut Vec<T>, own: &[T]) {
    for one in own {
        if !all.contains(one) {
            all.push(one.clone());
        }
    }
}

fn notes(file: &Value, hints: &[Hint], issues: &[String], missing: &[String], missing_skills: &[String]) -> String {
    let told = |name: &str| Some(&file[name]).filter(|own| !own.is_null()).map(text_of);
    let mut out: Vec<String> = [told("author").map(|own| format!("Author: {own}")), told("link").map(|own| format!("Link: {own}")), told("description")].into_iter().flatten().collect();
    if !hints.is_empty() {
        out.extend([String::new(), "== Gear hints that could not be turned into items ==".into()]);
        for hint in hints {
            out.extend([String::new(), format!("[{}]", hint.id)]);
            out.extend(hint.unique.clone());
            out.push(hint.text.clone());
        }
    }
    let passives = missing.iter().map(|own| format!("Unknown passive: {own}"));
    let gems = missing_skills.iter().map(|own| format!("Unknown gem: {own}"));
    let all: Vec<String> = issues.iter().cloned().chain(passives).chain(gems).map(|own| format!("- {own}")).collect();
    if !all.is_empty() {
        out.extend([String::new(), "== Import issues ==".into()]);
        out.extend(all);
    }
    out.join("\n")
}

fn import_game_build(session: &mut Session, params: &Value) -> Result<Value> {
    let text = params["json"].as_str().ok_or_else(|| failed("params.json is required"))?;
    let (file, problems) = imports::read_planner_file(text, None)?;
    let name = said(params, "name").or(file["name"].as_str()).unwrap_or("Imported build").to_string();
    let stages = if params["stages"] == false { Vec::new() } else { imports::stages(&file) };
    let parts = if stages.len() < 2 {
        vec![Part { name: name.clone(), level: imports::final_level(&file), file, problems }]
    } else {
        let at_end = imports::follows_path(&file);
        let part = |(at, stage): (usize, imports::Stage)| Part {
            name: stage.name,
            level: if at_end { stage.to } else { stage.from },
            file: file.clone(),
            problems: if at == 0 { problems.clone() } else { Vec::new() },
        };
        stages.into_iter().enumerate().map(part).collect()
    };
    session.take_parts(parts, name)
}

fn import_game_builds(session: &mut Session, params: &Value) -> Result<Value> {
    let files: Vec<(&str, Option<&str>)> = list(params, "files").iter().map(|own| (own["json"].as_str().unwrap_or_default(), own["name"].as_str())).collect();
    let (parts, name) = imports::planner_files(&files, params["name"].as_str())?;
    session.take_parts(parts, name)
}

fn import_maxroll_planner(session: &mut Session, params: &Value) -> Result<Value> {
    if session.game() != redux_core::Game::Poe2 {
        return Err(failed("Maxroll planners load in PoE2 only"));
    }
    let text = params["json"].as_str().ok_or_else(|| failed("params.json is required"))?;
    let only = super::whole(&params["profile"]).map(|own| own as usize);
    let (parts, name) = imports::maxroll_planner(text, params["link"].as_str(), only, params["name"].as_str())?;
    session.take_parts(parts, name)
}
