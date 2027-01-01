//! A character as pathofexile.com gives it, taken into the build.

use std::collections::BTreeMap;

use redux_core::spec::{AttributeChoice, NodeOverride};
use redux_core::{ConfigValue, Game, NodeId, PassiveSpec, PassiveTree, Result};
use redux_items::pattern::{capture, gsub};
use serde_json::{json, Value};
use sha1::{Digest, Sha1};

use super::import_items::{list, plain, text_of};
use super::import_skills::GearOptions;
use super::path::attribute;
use super::progress::ExtraPoints;
use super::{failed, whole, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("import_character", import_character),
    ("import_character_into", import_character_into),
    ("character_hashes", character_hashes),
    ("linked_character", linked_character),
];

const SECTION: &str = "<Import";
const BOSS_FACES: &str = "# broken boss faces";

fn hash(text: &str) -> String {
    Sha1::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

fn names(params: &Value) -> impl Iterator<Item = &str> {
    list(params, "names").iter().filter_map(Value::as_str)
}

fn filled(value: &Value) -> Option<&str> {
    value.as_str().filter(|text| !text.is_empty())
}

fn character_hashes(_: &mut Session, params: &Value) -> Result<Value> {
    let hashes: BTreeMap<&str, String> = names(params).map(|name| (name, hash(name))).collect();
    Ok(json!({ "hashes": hashes }))
}

fn linked_character(session: &mut Session, params: &Value) -> Result<Value> {
    let section = session.import_section();
    let own = |name: &str| section.and_then(|xml| attribute(xml, name)).filter(|own| !own.is_empty()).map(|own| own.replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"));
    let Some(linked) = own("lastCharacterHash") else {
        return Ok(json!({ "linked": false, "realm": null, "league": null, "name": null }));
    };
    let name = names(params).find(|name| hash(name) == linked);
    Ok(json!({ "linked": true, "realm": own("lastRealm").map(|realm| realm.to_lowercase()), "league": own("lastLeague"), "name": name }))
}

fn with_attribute(section: &str, name: &str, value: &str) -> String {
    let value = value.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let before = attribute(section, name).map(|old| format!(" {name}=\"{old}\""));
    let bare = before.map_or_else(|| section.to_string(), |old| section.replacen(&old, "", 1));
    bare.replacen(SECTION, &format!("{SECTION} {name}=\"{value}\""), 1)
}

/// GGG keeps both coins in one inventory, and may list them among the jewels.
fn place_coins(own: &mut Value) {
    let mut moved = Vec::new();
    for name in ["equipment", "jewels"] {
        let Some(items) = own[name].as_array_mut() else { continue };
        for at in (0..items.len()).rev() {
            let inventory = text_of(&items[at]["inventoryId"]);
            if !inventory.starts_with("AssassinCoin") && items[at]["baseType"] != "Prospero's Coin" {
                continue;
            }
            let digit = inventory.strip_prefix("AssassinCoin").filter(|own| own.len() == 1 && own.bytes().all(|b| b.is_ascii_digit())).map(str::to_string);
            let place = digit.unwrap_or_else(|| (whole(&items[at]["x"]).unwrap_or(0) + 1).to_string());
            items[at]["inventoryId"] = format!("AssassinCoin{place}").into();
            if name == "jewels" {
                moved.push(items.remove(at));
            }
        }
    }
    if let Some(items) = own["equipment"].as_array_mut() {
        items.extend(moved);
    } else if !moved.is_empty() {
        own["equipment"] = Value::Array(moved);
    }
}

fn character_of(session: &Session, params: &Value) -> Result<Value> {
    let text = params["data"].as_str().ok_or_else(|| failed("params.data is required"))?;
    let own = serde_json::from_str::<Value>(text).ok().filter(|own| own["passives"].is_object() || own["passives"].is_array());
    let mut own = own.ok_or_else(|| failed("the character data from pathofexile.com could not be read"))?;
    if session.game() == Game::Poe2 {
        place_coins(&mut own);
    }
    Ok(own)
}

fn import_character(session: &mut Session, params: &Value) -> Result<Value> {
    let own = character_of(session, params)?;
    session.start_empty()?;
    session.settle_groups();
    session.name = params["name"].as_str().or(own["name"].as_str()).unwrap_or("Imported character").into();
    let gear = GearOptions { items: true, skills: true, first_weapons_only: false };
    session.take_character(&own, params, Some(true), Some(gear))
}

fn import_character_into(session: &mut Session, params: &Value) -> Result<Value> {
    let own = character_of(session, params)?;
    let asked = |name: &str| !matches!(params[name], Value::Null | Value::Bool(false));
    if !asked("tree") && !asked("gear") {
        return Err(failed("choose the passive tree, the items and skills, or both"));
    }
    let on = |name: &str| params[name] == true;
    let gear = GearOptions { items: on("deleteEquipment"), skills: on("deleteSkills"), first_weapons_only: on("ignoreWeaponSwap") };
    session.take_character(&own, params, asked("tree").then(|| on("deleteJewels")), asked("gear").then_some(gear))
}

/// The passives of an entry list or of a map from id to value.
fn by_id(value: &Value) -> impl Iterator<Item = (NodeId, &Value)> {
    value.as_object().into_iter().flatten().filter_map(|(id, own)| Some((id.parse().ok()?, own)))
}

fn values(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten().chain(value.as_object().into_iter().flatten().map(|(_, own)| own))
}

fn number_in(value: &Value) -> Option<u32> {
    whole(value).or_else(|| value.as_str()?.parse().ok())
}

fn ids(value: &Value) -> impl Iterator<Item = NodeId> + '_ {
    value.as_array().into_iter().flatten().filter_map(whole)
}

fn attribute_named(name: &Value) -> Option<AttributeChoice> {
    match name.as_str()? {
        "Strength" => Some(AttributeChoice::Str),
        "Dexterity" => Some(AttributeChoice::Dex),
        "Intelligence" => Some(AttributeChoice::Int),
        _ => None,
    }
}

/// The class and ascendancy with this name.
pub(super) fn class_named(tree: &PassiveTree, name: &str) -> Option<(u32, u32)> {
    let class = tree.classes.iter().find(|class| class.name == name).map(|class| (class.id, 0));
    class.or_else(|| {
        let named = |by_id: bool| {
            tree.classes.iter().find_map(|class| {
                let own = class.ascendancies.iter().find(|own| if by_id { own.internal_id.as_deref() == Some(name) } else { own.name == name })?;
                Some((class.id, own.id))
            })
        };
        named(false).or_else(|| named(true))
    })
}

/// A line without its numbers, and the first of them.
fn keyed(line: &str) -> (String, f64) {
    const NUMBER: &str = "%d+%.?%d*";
    let line = plain(line).to_lowercase();
    let line = line.trim();
    let value = capture(line, "(%d+%.?%d*)").and_then(|own| own.parse().ok()).unwrap_or(0.0);
    (gsub(line, NUMBER, "#").into_owned(), value)
}

type Needs = BTreeMap<String, f64>;

fn sums<'a>(lines: impl Iterator<Item = &'a str>) -> Needs {
    let mut out = Needs::new();
    for (key, value) in lines.map(keyed) {
        *out.entry(key).or_default() += value;
    }
    out
}

#[derive(Clone)]
struct Choice {
    node: NodeId,
    option: Option<u32>,
    need: Needs,
}

/// Finds the rewards that explain the most of what the quests gave.
struct RewardSearch {
    choices: Vec<Vec<Choice>>,
    left: Needs,
    /// What no reward explains, and what the rewards from each place on can explain.
    floor: f64,
    reach: Vec<f64>,
    picked: Vec<(usize, usize)>,
    best: (f64, Vec<(usize, usize)>),
}

impl RewardSearch {
    fn new(choices: Vec<Vec<Choice>>, given: Needs) -> Self {
        let is_needed = |key: &String| choices.iter().flatten().any(|own| own.need.contains_key(key));
        let floor = given.iter().filter(|(key, _)| !is_needed(key)).map(|(_, value)| value).sum();
        let mut reach = vec![0.0; choices.len() + 1];
        for (at, own) in choices.iter().enumerate().rev() {
            reach[at] = reach[at + 1] + own.iter().map(|own| own.need.values().sum::<f64>()).fold(0.0, f64::max);
        }
        Self { choices, left: given, floor, reach, picked: Vec::new(), best: (f64::INFINITY, Vec::new()) }
    }

    fn search(&mut self, at: usize, left: f64) {
        if self.floor.max(left - self.reach[at]) >= self.best.0 - 0.001 {
            return;
        }
        if at == self.choices.len() {
            self.best = (left, self.picked.clone());
            return;
        }
        for place in 0..self.choices[at].len() {
            let need = self.choices[at][place].need.clone();
            if need.iter().any(|(key, value)| self.left.get(key).is_none_or(|own| *own < value - 0.001)) {
                continue;
            }
            need.iter().for_each(|(key, value)| *self.left.entry(key.clone()).or_default() -= value);
            self.picked.push((at, place));
            self.search(at + 1, left - need.values().sum::<f64>());
            self.picked.pop();
            need.iter().for_each(|(key, value)| *self.left.entry(key.clone()).or_default() += value);
        }
        self.search(at + 1, left);
    }
}

fn rewards(tree: &PassiveTree, given: &[Value]) -> Vec<(NodeId, Option<u32>)> {
    let given = sums(given.iter().filter_map(Value::as_str).flat_map(str::lines).filter(|line| !line.is_empty()));
    let mut nodes: Vec<_> = tree.nodes().iter().filter(|node| node.traits.campaign_reward).collect();
    nodes.sort_unstable_by_key(|node| node.id);
    let choices = nodes.iter().map(|node| {
        let of_lines = |option: Option<u32>, lines: &[String]| Choice { node: node.id, option, need: sums(lines.iter().map(String::as_str)) };
        let all = if node.variant_names.is_empty() {
            vec![of_lines(None, &node.stats)]
        } else {
            node.variant_names.iter().map(|(effect, _)| of_lines(Some(*effect), node.effect_options.get(effect).map_or(&[], Vec::as_slice))).collect()
        };
        all.into_iter().filter(|own| !own.need.is_empty() && own.need.keys().all(|key| given.contains_key(key))).collect()
    });
    let all = given.values().sum();
    let mut search = RewardSearch::new(choices.collect(), given);
    search.search(0, all);
    search.best.1.iter().map(|&(at, place)| &search.choices[at][place]).map(|own| (own.node, own.option)).collect()
}

impl Session {
    fn import_section(&self) -> Option<&str> {
        self.build.unread.get("")?.xml.iter().find(|xml| xml.starts_with("<Import ") || xml.starts_with("<Import/")).map(String::as_str)
    }

    fn link_character(&mut self, own: &Value, params: &Value) {
        let Some(name) = own["name"].as_str() else { return };
        let realm = if self.game() == Game::Poe2 { Some("PoE2".to_string()) } else { filled(&params["realm"]).map(str::to_uppercase) };
        let known = [
            ("lastCharacterHash", Some(hash(name))),
            ("lastLeague", own["league"].as_str().map(str::to_string)),
            ("lastRealm", realm),
            ("lastAccountHash", filled(&params["account"]).map(hash)),
        ];
        let own_text = if self.game() == Game::Poe2 { " useGeneratedItemText=\"true\"" } else { "" };
        let fresh = || format!("<Import exportParty=\"false\"{own_text}/>");
        let mut section = self.import_section().map_or_else(fresh, str::to_string);
        for (name, value) in known {
            if let Some(value) = value {
                section = with_attribute(&section, name, &value);
            }
        }
        let sections = &mut self.build.unread.entry(String::new()).or_default().xml;
        match sections.iter_mut().find(|xml| xml.starts_with("<Import ") || xml.starts_with("<Import/")) {
            Some(own) => *own = section,
            None => sections.push(section),
        }
    }

    fn take_character(&mut self, own: &Value, params: &Value, tree: Option<bool>, gear: Option<GearOptions>) -> Result<Value> {
        self.edit(|session| {
            if let Some(clear) = tree {
                let extra = session.extra_points();
                session.take_character_tree(own, clear, extra)?;
            }
            if let Some(options) = gear {
                session.take_character_gear(own, options)?;
            }
            session.drop_misfits();
            session.link_character(own, params);
            Ok(())
        })?;
        if tree.is_some() {
            self.add_tree_step();
        }
        self.answer("get_build")
    }

    /// Takes the passives and jewels. The points from gear are those of before, which is when PoB counts them.
    fn take_character_tree(&mut self, own: &Value, clear: bool, extra: ExtraPoints) -> Result<()> {
        if clear {
            let held: Vec<u32> = self.spec()?.jewel_sockets.values().copied().filter(|id| *id != 0).collect();
            held.into_iter().for_each(|id| self.lose_item(id));
        }
        let arrived = {
            let reader = self.item_reader(false)?;
            let read = |own: &Value| reader.read(own, &reader.place_of(own)?);
            list(own, "jewels").iter().filter_map(read).flatten().collect()
        };
        self.receive(arrived, None)?;
        let passives = &own["passives"];
        let spec = match self.game() {
            Game::Poe2 => self.poe2_tree(own, passives)?,
            Game::Poe1 => self.poe1_tree(own, passives)?,
        };
        *self.spec_mut()? = spec;
        self.take_cluster_passives(passives)?;
        // Passives out of reach leave before their points are counted. The skills they grant come with the items.
        let (before, refit) = (self.build.clone(), self.refit);
        self.settle_groups();
        let settled = self.spec()?.clone();
        (self.build, self.refit) = (before, refit);
        *self.spec_mut()? = settled;
        let level = whole(&own["level"]).unwrap_or(100).clamp(1, 100);
        self.build.level = level;
        self.set_auto(false);
        let (act, needed) = self.progress(extra);
        let penalty = match self.game() {
            Game::Poe2 => 10.0 - 10.0 * act as f64,
            Game::Poe1 if needed < 90 && act < 5 => 0.0,
            Game::Poe1 if needed < 90 && (6..11).contains(&act) => -30.0,
            Game::Poe1 => -60.0,
        };
        let faces = list(passives, "quest_stats").iter().filter_map(Value::as_str).map(keyed).find(|(key, _)| key == BOSS_FACES);
        let poe1 = self.game() == Game::Poe1;
        let set = self.config_set_mut()?;
        set.inputs.insert("resistancePenalty".into(), ConfigValue::Number(penalty));
        if let Some((_, count)) = faces {
            set.placeholders.insert("configBossFaceBroken".into(), ConfigValue::Number(count));
        }
        if poe1 {
            let bandit = passives["bandit_choice"].as_str().filter(|own| *own != "Eramir").unwrap_or("None");
            let gods = ["pantheon_major", "pantheon_minor"].map(|name| passives[name].as_str().unwrap_or("None"));
            // PoB leaves its older name for the choice that helps no bandit.
            let kept = bandit == "None" && matches!(set.inputs.get("bandit"), Some(ConfigValue::String(own)) if own == "Eramir");
            let bandit = if kept { "Eramir" } else { bandit };
            for (name, value) in [("bandit", bandit), ("pantheonMajorGod", gods[0]), ("pantheonMinorGod", gods[1])] {
                set.inputs.insert(name.into(), ConfigValue::String(value.into()));
            }
        }
        Ok(())
    }

    /// A tree of this version for the character's class, with what stays from the open one.
    fn tree_of_class(&self, version: &str, own: &Value, secondary: u32) -> Result<PassiveSpec> {
        let held = self.spec()?;
        let tree = self.engine.tree_of_version(Some(version));
        let class = own["class"].as_str().unwrap_or_default();
        let (class_id, ascend_class_id) = class_named(tree, class).ok_or_else(|| failed(format!("the passive tree has no class {class}")))?;
        let mut spec = PassiveSpec {
            title: held.title.clone(),
            tree_version: Some(version.into()),
            class_id,
            ascend_class_id,
            secondary_ascend_class_id: held.secondary_ascend_class_id,
            jewel_sockets: held.jewel_sockets.clone(),
            unread: held.unread.clone(),
            path: held.path.clone(),
            ..Default::default()
        };
        spec.unread.xml.retain(|xml| !xml.starts_with("<URL"));
        spec.jewel_sockets.retain(|id, _| *id >= 1 << 16 || tree.node_by_id(*id).is_some());
        if self.game() == Game::Poe2 {
            super::tree_version::name_class_ids(&mut spec, tree);
        }
        spec.allocated.extend(self.starts_of(&spec));
        if let Some(own) = tree.secondary_ascendancies.iter().find(|own| own.id == secondary) {
            spec.allocated.extend(super::tree::ascendancy_start(tree, &own.key));
        }
        if !tree.secondary_ascendancies.is_empty() {
            spec.secondary_ascend_class_id = Some(secondary);
        }
        Ok(spec)
    }

    /// The game numbers the passives of cluster jewels in its own way, so they are found by their place.
    fn take_cluster_passives(&mut self, passives: &Value) -> Result<()> {
        let taken: Vec<String> = ids(&passives["hashes_ex"]).map(|id| id.to_string()).collect();
        if taken.is_empty() || self.game() == Game::Poe2 {
            return Ok(());
        }
        let graphs: Vec<&Value> = values(&passives["jewel_data"]).map(|own| &own["subgraph"]).filter(|own| own.is_object()).collect();
        let mut wanted: Vec<(NodeId, Option<u32>)> = Vec::new();
        for graph in &graphs {
            for (name, group) in graph["groups"].as_object().into_iter().flatten() {
                let Some(proxy) = number_in(&group["proxy"]) else { continue };
                let held: Vec<String> = values(&group["nodes"]).map(text_of).filter(|id| taken.contains(id)).collect();
                let of_group = |(id, own): &(&String, &Value)| held.contains(id) && text_of(&own["group"]) == *name && own["isMastery"] != true;
                let nodes = graph["nodes"].as_object().into_iter().flatten().filter(of_group);
                wanted.extend(nodes.filter_map(|(_, own)| Some((proxy, if own["isKeystone"] == true { None } else { Some(number_in(&own["orbitIndex"])?) }))));
            }
        }
        // A jewel in a cluster adds its passives once its socket is taken.
        loop {
            let places = crate::reads::cluster_places(&self.engine, &self.build)?;
            let is_wanted = |own: &crate::reads::ClusterPlace| wanted.contains(&(own.proxy, (!own.is_keystone).then_some(own.orbit_index)));
            let held = &mut self.spec_mut()?.allocated;
            let before = held.len();
            held.extend(places.iter().filter(|own| is_wanted(own)).map(|own| own.id));
            if held.len() == before {
                return Ok(());
            }
        }
    }

    fn take_masteries(spec: &mut PassiveSpec, passives: &Value) {
        spec.mastery_effects = by_id(&passives["mastery_effects"]).filter_map(|(id, effect)| Some((id, whole(effect).filter(|own| *own < 1 << 16)?))).collect();
    }

    fn poe2_tree(&self, own: &Value, passives: &Value) -> Result<PassiveSpec> {
        let version = self.engine.latest_tree_version().ok_or_else(|| failed("no passive tree is known"))?.to_string();
        let mut spec = self.tree_of_class(&version, own, whole(&passives["alternate_ascendancy"]).unwrap_or(0))?;
        let tree = self.engine.tree_of_version(Some(&version));
        let on_tree = |id: &NodeId| tree.node_by_id(*id).is_some();
        spec.allocated.extend(ids(&passives["hashes"]).filter(on_tree));
        for (name, nodes) in passives["specialisations"].as_object().into_iter().flatten() {
            let set = name.strip_prefix("set").and_then(|own| own.get(..1)?.parse::<usize>().ok());
            let held = set.and_then(|set| spec.weapon_set_nodes.get_mut(set.checked_sub(1)?));
            if let Some(held) = held {
                held.extend(ids(nodes).filter(on_tree));
            }
            spec.allocated.extend(ids(nodes).filter(on_tree));
        }
        Self::take_masteries(&mut spec, passives);
        for (id, chosen) in by_id(&passives["skill_overrides"]) {
            let Some(node) = tree.node_by_id(id) else { continue };
            if node.traits.first_variant.is_some() {
                let own = node.variant_names.iter().find(|(_, name)| chosen["name"] == name.as_str());
                spec.variant_overrides.extend(own.map(|(effect, _)| (id, *effect)));
            } else if node.traits.attribute {
                spec.attribute_overrides.extend(attribute_named(&chosen["name"]).map(|own| (id, own)));
            }
        }
        for (id, option) in rewards(tree, list(passives, "quest_stats")) {
            spec.allocated.insert(id);
            spec.variant_overrides.extend(option.map(|own| (id, own)));
        }
        Ok(spec)
    }

    fn poe1_tree(&self, own: &Value, passives: &Value) -> Result<PassiveSpec> {
        let latest = self.engine.latest_tree_version().ok_or_else(|| failed("no passive tree is known"))?;
        let class = own["class"].as_str().unwrap_or_default();
        let ruthless = if own["league"].as_str().is_some_and(|own| own.contains("Ruthless")) { "_ruthless" } else { "" };
        let newest = self.engine.tree_of_version(Some(latest));
        let is_known = newest.classes.iter().any(|own| own.name == class || own.ascendancies.iter().any(|own| own.name == class));
        let version = format!("{latest}{ruthless}{}", if is_known { "" } else { "_alternate" });
        if !self.engine.has_tree_version(&version) {
            return Err(failed(format!("the passive tree {version} is not known")));
        }
        let alternate = &passives["alternate_ascendancy"];
        let named = alternate.as_str().and_then(|name| newest.secondary_ascendancies.iter().find(|own| own.name == name || own.key == name)).map(|own| own.id);
        let mut spec = self.tree_of_class(&version, own, named.or_else(|| whole(alternate)).unwrap_or(0))?;
        let tree = self.engine.tree_of_version(Some(&version));
        Self::take_masteries(&mut spec, passives);
        let chosen = |id: &NodeId| tree.node_by_id(*id).is_some_and(|node| node.kind != redux_core::NodeKind::Mastery || spec.mastery_effects.contains_key(id));
        let taken: Vec<NodeId> = ids(&passives["hashes"]).filter(chosen).collect();
        spec.allocated.extend(taken);
        spec.mastery_effects.retain(|id, _| tree.node_by_id(*id).is_some());
        let tattoos = &self.engine.words().changed_passives()?.tattoos;
        for (id, own) in by_id(&passives["skill_overrides"]) {
            let name = text_of(&own["name"]);
            let lines: Vec<&str> = list(own, "stats").iter().filter_map(Value::as_str).collect();
            let known = tattoos.get(&name);
            let art = |name: &str, value: Option<&str>| (name.to_string(), value.unwrap_or("nil").to_string());
            let icon = known.and_then(|own| own.icon.as_deref()).or(own["icon"].as_str());
            let effect = known.and_then(|own| own.effect.as_deref()).or(own["activeEffectImage"].as_str());
            let text = known.map_or_else(|| lines.join("\n"), |own| own.lines.join("\n"));
            spec.node_overrides.insert(id, NodeOverride { name, text, unread: vec![art("icon", icon), art("activeEffectImage", effect)] });
        }
        Ok(spec)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rewards_that_explain_the_most_are_found() {
        let need = |lines: &[&str]| sums(lines.iter().copied());
        let choice = |node, option, lines: &[&str]| Choice { node, option, need: need(lines) };
        let choices = vec![
            vec![choice(1, Some(1), &["+10 to Spirit"]), choice(1, Some(2), &["+30 to Spirit"])],
            vec![choice(2, None, &["+30 to [Spirit|Spirit]"])],
        ];
        let given = need(&["+40 to Spirit", "3 broken boss faces"]);
        let all = given.values().sum();
        let mut search = RewardSearch::new(choices, given);
        search.search(0, all);
        assert_eq!(search.best, (3.0, vec![(0, 0), (1, 0)]));
    }

    #[test]
    fn a_link_replaces_only_its_own_fields() {
        let section = with_attribute("<Import exportParty=\"false\" lastRealm=\"PC\"/>", "lastRealm", "a \"b\"");
        assert_eq!(section, "<Import lastRealm=\"a &quot;b&quot;\" exportParty=\"false\"/>");
        assert_eq!(hash("abc"), "a9993e364706816aba3e25717850c26c9cd0d89d");
    }

    #[test]
    fn a_coin_among_the_jewels_goes_to_its_own_slot() {
        let mut own = json!({ "equipment": [], "jewels": [{ "inventoryId": "AssassinCoin", "x": 1 }, { "inventoryId": "PassiveJewels", "x": 3 }] });
        place_coins(&mut own);
        assert_eq!(own["equipment"][0]["inventoryId"], "AssassinCoin2");
        assert_eq!(own["jewels"].as_array().map(Vec::len), Some(1));
    }
}
