use std::collections::BTreeSet;

use redux_core::{Build, Item, ItemRarity, NodeId, Result};
use super::tree_words::NodeType;
use serde_json::{json, Value};

use super::comparison::FIRST_CLUSTER_PASSIVE;
use super::gems::Socketed;
use super::skills::{weapon_set_of, ShownGroup};
use super::tree_state::WORN_ORDER;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("community_facets", community_facets)];

/// A skill that a group plays, as a summary of the build names it.
pub(super) struct PlayedSkill {
    pub name: String,
    pub press: &'static str,
    /// It comes with the weapon or an effect, and is no gem.
    pub note: Option<String>,
}

#[derive(Default)]
struct Names(Vec<String>);

impl Names {
    fn add(&mut self, name: &str) {
        if !name.is_empty() && !self.0.iter().any(|own| own == name) {
            self.0.push(name.into());
        }
    }
}

fn triggers_socketed_spells(item: &Item) -> bool {
    item.all_mod_lines().any(|line| {
        let line = line.text.to_ascii_lowercase();
        line.contains("trigger a socketed spell") || line.contains("trigger socketed spell")
    })
}

impl ShownGroup<'_> {
    pub(super) fn played(&self, read: &Read) -> Vec<PlayedSkill> {
        let mut picked = Vec::new();
        for (place, gem, own) in &self.gems {
            let is_support = own.listed.is_some_and(|listed| listed.is_support);
            if !is_support && (if read.is_poe2() { picked.is_empty() } else { gem.enabled }) {
                picked.push((*place, *gem, own));
            }
        }
        let is_granted = self.group.source.is_some();
        let label = || Some(self.display_label()).filter(|own| !own.is_empty()).unwrap_or_else(|| "granted".into());
        if picked.is_empty() && is_granted {
            return vec![PlayedSkill { name: label(), press: "granted", note: None }];
        }
        let triggers_spells = !read.is_poe2() && self.group.slot.as_deref().and_then(|slot| read.item_in(slot)).is_some_and(triggers_socketed_spells);
        let is_triggered = |own: &Socketed| triggers_spells && own.effect.is_some_and(|effect| effect.has_skill_type("Spell") && effect.has_skill_type("Triggerable"));
        let played = picked.into_iter().map(|(place, _, own)| {
            let skill = self.skills.iter().find(|skill| skill.gem == place);
            let name = own.listed.map_or(own.name.clone(), |listed| listed.row.name.clone());
            PlayedSkill {
                name: if name.is_empty() && is_granted { label() } else { name },
                press: match own.listed {
                    _ if self.group.mercenary => "mercenary",
                    _ if is_granted => "granted",
                    Some(_) if is_triggered(own) => "trigger",
                    Some(listed) => read.press_of(listed, skill),
                    None => "active",
                },
                note: own.listed.and_then(|listed| listed.granted_note()),
            }
        });
        played.filter(|own| !own.name.is_empty()).collect()
    }

    /// The supports that are on and reach a skill of the group.
    fn working_supports(&self, read: &Read) -> Names {
        let mut out = Names::default();
        for (_, gem, own) in self.gems.iter().filter(|(_, gem, _)| gem.enabled) {
            let Some(listed) = own.listed.filter(|listed| listed.is_support) else { continue };
            let reaches = |effect| self.skills.is_empty() || self.skills.iter().any(|skill| skill.accepts(read.game(), read.engine.skills(), effect, gem.imbued));
            if listed.effect(read).is_none_or(reaches) {
                out.add(&listed.row.name);
            }
        }
        out
    }
}

impl Read<'_> {
    /// Every item of the item set, with the weapons of each weapon set, in PoB's order.
    fn worn<'b>(&self, build: &'b Build) -> Vec<&'b Item> {
        let Some(set) = build.active_item_set_ref() else { return Vec::new() };
        let in_slot = |slot: &str| build.items.get(set.slots.get(slot)?);
        let kind = if self.is_poe2() { "Jewel" } else { "Abyssal" };
        let mut out = Vec::new();
        for slot in WORN_ORDER {
            let suffixes: &[&str] = if weapon_set_of(slot).is_some() { &["", " Swap", " Set 3"] } else { &[""] };
            for slot in suffixes.iter().map(|suffix| format!("{slot}{suffix}")) {
                out.extend(in_slot(&slot));
                out.extend((1..=6).filter_map(|socket| in_slot(&format!("{slot} {kind} Socket {socket}"))));
            }
        }
        out
    }
}

fn weapon(read: &Read, build: &Build) -> Option<String> {
    let set = build.active_item_set_ref()?;
    let kind = |slot: &str| {
        let item = build.items.get(set.slots.get(slot)?)?;
        Some(read.engine.bases().for_item(item)?.item_class.clone())
    };
    match (kind("Weapon 1"), kind("Weapon 2")) {
        (Some(first), Some(second)) => Some(format!("{first} / {second}")),
        (first, second) => first.or(second),
    }
}

/// What a build plays, for a search among shared builds.
fn community_facets(read: &Read) -> Result<Value> {
    let build = read.settled();
    let groups = read.groups(&build)?;
    let (mut skills, mut spirit, mut supports, mut main_skill) = (Names::default(), Names::default(), Names::default(), None);
    for shown in &groups.list {
        let played = shown.played(read);
        if shown.index == groups.main {
            supports = shown.working_supports(read);
            let chosen = (shown.group.main_active_skill as usize).clamp(1, played.len().max(1));
            main_skill = played.get(chosen - 1).map(|own| own.name.clone());
        }
        for own in played.iter().filter(|own| shown.group.enabled && own.press != "granted" && own.note.is_none()) {
            skills.add(&own.name);
            if read.is_poe2() && matches!(own.press, "persistent" | "meta") {
                spirit.add(&own.name);
            }
        }
    }
    let on = &groups.on;
    let mut taken: Vec<NodeId> = on.taken.iter().copied().collect();
    taken.sort_unstable();
    let mut notables: Vec<(String, NodeId)> = Vec::new();
    let mut keystones: Vec<(String, Option<NodeId>)> = Vec::new();
    for node in taken.into_iter().filter_map(|id| on.node(id)) {
        match node.kind {
            NodeType::Notable if node.ascendancy.is_none() => match notables.iter_mut().find(|(name, _)| *name == node.name) {
                Some(own) if node.id >= FIRST_CLUSTER_PASSIVE => own.1 = node.id,
                Some(_) => {}
                None => notables.push((node.name, node.id)),
            },
            NodeType::Keystone if !keystones.iter().any(|(name, _)| *name == node.name) => keystones.push((node.name, Some(node.id))),
            _ => {}
        }
    }
    let lines = read.active_lines(&build)?;
    let named = lines.iter().filter_map(|line| on.tree.keystone_by_name(line)).map(|node| node.id);
    let given: BTreeSet<NodeId> = read.granted_passives(on.tree)?.into_iter().chain(named).collect();
    for node in given.into_iter().filter_map(|id| on.node(id)).filter(|node| node.kind == NodeType::Keystone) {
        if !keystones.iter().any(|(name, _)| *name == node.name) {
            keystones.push((node.name, None));
        }
    }
    notables.sort();
    keystones.sort();
    let named = |list: Vec<(String, Value)>| list.into_iter().map(|(name, node)| json!({ "name": name, "node": node })).collect::<Vec<_>>();
    let mut anoints = Names::default();
    let amulet = build.active_item_set_ref().and_then(|set| build.items.get(set.slots.get("Amulet")?));
    for line in amulet.into_iter().flat_map(Item::all_mod_lines) {
        if let Some(name) = line.text.trim().strip_prefix("Allocates ") {
            anoints.add(name);
        }
    }
    let mut uniques = Names::default();
    let jewels = build.active_jewels();
    for item in read.worn(&build).into_iter().chain(jewels.into_iter().map(|(_, item)| item)) {
        if matches!(item.rarity, ItemRarity::Unique | ItemRarity::Relic) {
            uniques.add(&item.name);
        }
    }
    Ok(json!({
        "mainSkill": main_skill,
        "supports": supports.0,
        "skills": skills.0,
        "spirit": spirit.0,
        "keystones": named(keystones.into_iter().map(|(name, node)| (name, json!(node))).collect()),
        "notables": named(notables.into_iter().map(|(name, node)| (name, json!(node))).collect()),
        "anoints": anoints.0,
        "uniques": uniques.0,
        "weapon": weapon(read, &build),
    }))
}
