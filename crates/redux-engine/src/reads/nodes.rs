use std::sync::Arc;

use redux_core::spec::AttributeChoice;
use redux_core::{NodeId, PassiveSpec, PassiveTree, Result};
use redux_data::words::{ChangedPassives, UnreadLines};
use redux_data::ConqueredNode;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::Value;

use super::clusters::Cluster;
use super::tree_words::{NodeType, NodeWords, TreeWords};
use super::Read;

/// A passive as the tree shows it, with everything the build changes about it.
#[derive(Clone, Debug, Default)]
pub(super) struct Shown {
    pub id: NodeId,
    pub name: String,
    pub kind: NodeType,
    pub icon: Option<String>,
    pub effect: Option<String>,
    pub lines: Vec<String>,
    pub overlay: Option<Value>,
    pub reminder: Option<Vec<String>>,
    pub ascendancy: Option<String>,
    pub conquered: bool,
    pub overridden: bool,
    /// Lists every effect or option, because none is chosen.
    pub lists_choices: bool,
    /// Where the names of the options are among the lines.
    pub option_names: Vec<usize>,
    /// How much stronger the jewel makes this passive that it adds.
    pub added_effect: Option<f64>,
}

/// The passives of the active tree with the changes the build makes to them.
pub(super) struct ShownTree<'a> {
    pub spec: &'a PassiveSpec,
    pub tree: &'a PassiveTree,
    pub words: Arc<TreeWords>,
    pub taken: FxHashSet<NodeId>,
    pub clusters: Vec<Cluster>,
    class: String,
    ascendancy: String,
    conquered: FxHashMap<NodeId, ConqueredNode>,
    pub changed: &'a ChangedPassives,
    unread: &'a UnreadLines,
    poe2: bool,
}

const MASTERY_TIP: &str = "Tip: Right click to select a different effect";

fn option_of(node: &NodeWords, wanted: impl Fn(&Value) -> bool) -> Option<&Value> {
    node.options.as_array()?.iter().find(|&own| wanted(own))
}

pub(super) fn text_in(value: &Value, name: &str) -> Option<String> {
    value.get(name)?.as_str().map(str::to_string)
}

pub(super) fn lines_in(value: &Value, name: &str) -> Option<Vec<String>> {
    Some(split(value.get(name)?.as_array()?.iter().filter_map(Value::as_str)))
}

pub(super) fn split<'l>(lines: impl Iterator<Item = &'l str>) -> Vec<String> {
    lines.flat_map(|line| line.split('\n')).filter(|line| !line.is_empty()).map(str::to_string).collect()
}

impl Shown {
    /// Takes over what an option of the passive says. An option keeps what it does not name itself.
    fn take_option(&mut self, option: &Value) {
        self.icon = text_in(option, "icon").or(self.icon.take());
        self.name = text_in(option, "name").unwrap_or_else(|| std::mem::take(&mut self.name));
        if let Some(lines) = lines_in(option, "stats") {
            self.lines = lines;
            self.reminder = Some(lines_in(option, "reminderText").unwrap_or_else(|| self.reminder.take().unwrap_or_default()));
        }
        self.lists_choices = false;
        self.option_names.clear();
    }

    fn become_passive(&mut self, own: &redux_data::words::PassiveWords, poe2: bool) {
        self.name = own.name.clone();
        self.icon = own.icon.clone();
        self.effect = own.effect.clone();
        self.lines = own.lines.clone();
        self.reminder = Some(own.reminder.clone());
        if poe2 {
            self.overlay = None;
        }
        self.lists_choices = false;
        self.option_names.clear();
    }
}

impl<'a> ShownTree<'a> {
    pub fn is_shown(&self, id: NodeId) -> bool {
        self.words.nodes.contains_key(&id) && self.tree.node_by_id(id).is_some_and(|node| node.is_placed && node.expansion_jewel.is_none_or(|own| own.parent.is_none()))
    }

    pub fn ids(&self) -> impl Iterator<Item = NodeId> + '_ {
        let grown = self.clusters.iter().flat_map(|own| own.nodes.iter().map(|node| node.shown.id));
        let base = self.tree.nodes().iter().map(|node| node.id).filter(|&id| self.is_shown(id));
        base.filter(|id| !self.clusters.iter().any(|own| own.nodes.iter().any(|node| node.shown.id == *id))).chain(grown)
    }

    pub fn node(&self, id: NodeId) -> Option<Shown> {
        if let Some(node) = self.clusters.iter().flat_map(|own| &own.nodes).find(|node| node.shown.id == id) {
            return Some(node.shown.clone());
        }
        if !self.is_shown(id) {
            return None;
        }
        let words = self.words.nodes.get(&id)?;
        let mut out = self.words.plain(id, words, self.poe2);
        if words.is_switchable {
            let own = [&self.class, &self.ascendancy].into_iter().find_map(|name| words.options.get(name));
            own.into_iter().for_each(|own| out.take_option(own));
        }
        self.apply_choices(words, &mut out);
        if let Some(change) = self.conquered.get(&id) {
            out.conquered = true;
            self.conquer(change, &mut out);
            out.reminder.get_or_insert_default();
        }
        if out.kind == NodeType::Mastery && !words.mastery_effects.is_empty() {
            let effect = self.spec.mastery_effects.get(&id).filter(|_| self.taken.contains(&id));
            if let Some(effect) = effect.and_then(|own| words.mastery_effects.iter().find(|effect| effect.effect == *own)) {
                if !out.overridden {
                    out.lines = split(effect.stats.iter().map(String::as_str));
                }
                out.reminder = Some(vec![MASTERY_TIP.to_string()]);
            } else if !out.overridden {
                out.lines = split(words.mastery_effects.iter().flat_map(|effect| &effect.stats).map(String::as_str));
                out.lists_choices = true;
            }
        }
        Some(out)
    }

    fn apply_choices(&self, words: &NodeWords, out: &mut Shown) {
        let id = out.id;
        if let Some(effect) = self.spec.variant_overrides.get(&id) {
            if let Some(own) = option_of(words, |own| own.get("effectId").and_then(Value::as_u64) == Some(u64::from(*effect))) {
                out.take_option(own);
                out.overridden = true;
            }
        }
        if let Some(choice) = self.spec.attribute_overrides.get(&id) {
            let name = match choice {
                AttributeChoice::Str => "Strength",
                AttributeChoice::Dex => "Dexterity",
                AttributeChoice::Int => "Intelligence",
            };
            if let Some(own) = option_of(words, |own| own.get("name").and_then(Value::as_str) == Some(name)) {
                out.take_option(own);
                out.overridden = true;
            }
        }
        let tattoo = self.spec.node_overrides.get(&id).and_then(|over| {
            let own = |name: &str| over.unread.iter().find(|(key, _)| key == name).map(|(_, value)| value.as_str());
            let looks_the_same = |tattoo: &&redux_data::words::PassiveWords| {
                tattoo.icon.as_deref() == own("icon") && tattoo.effect.as_deref() == own("activeEffectImage")
            };
            self.changed.tattoos.get(&over.name).or_else(|| self.changed.tattoos.values().find(looks_the_same))
        });
        if let Some(tattoo) = tattoo {
            out.become_passive(tattoo, self.poe2);
            out.overridden = true;
        }
    }

    fn conquer(&self, change: &ConqueredNode, out: &mut Shown) {
        let own = change.becomes.as_ref().and_then(|id| self.changed.conquered.get(id));
        if let Some(own) = own {
            let (overlay, effect) = (out.overlay.clone(), out.effect.clone());
            out.become_passive(own, self.poe2);
            if self.poe2 {
                (out.overlay, out.effect) = (overlay, out.effect.take().or(effect));
            }
            out.lines = change.lines.iter().take(change.own_lines).cloned().collect();
        }
        for line in change.lines.iter().skip(change.own_lines) {
            // What a PoE2 jewel itself adds is not part of the passive.
            if self.poe2 && line != "+3 to Tribute" {
                break;
            }
            out.lines.extend([" ".to_string(), line.clone()]);
        }
    }

    /// The lines of a passive that calculations do not read in full.
    pub fn unread_in<'l>(&self, read: &Read, node: &'l Shown) -> Vec<&'l str> {
        let mut out = Vec::new();
        let mut from = 0;
        for end in node.option_names.iter().copied().chain([node.lines.len()]) {
            out.extend(self.unread.among(&node.lines[from..end], |line| line != " " && read.is_unread(line)));
            from = (end + 1).min(node.lines.len());
        }
        out
    }

    /// Whether the build cannot see the passive yet: its option is not chosen, or what unlocks it is not taken.
    pub fn is_hidden(&self, id: NodeId) -> bool {
        self.is_other_option(id) || self.locks(id).next().is_some()
    }

    pub fn is_other_option(&self, id: NodeId) -> bool {
        let chosen = |parent: NodeId| self.spec.variant_overrides.get(&parent).filter(|_| self.taken.contains(&parent)).copied();
        self.tree.node_by_id(id).and_then(|node| node.variant_of).is_some_and(|(parent, option)| chosen(parent) != option)
    }

    /// The passives that must be taken before the build can see this one.
    pub fn locks(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.tree.node_by_id(id).into_iter().flat_map(|node| node.unlocked_by.iter().copied()).filter(|id| !self.taken.contains(id))
    }

    pub fn weapon_set(&self, id: NodeId) -> u32 {
        self.spec.weapon_set_nodes.iter().zip(1..).find(|(nodes, _)| nodes.contains(&id)).map_or(0, |(_, set)| set)
    }
}

impl TreeWords {
    /// A passive as the tree itself has it.
    pub fn plain(&self, id: NodeId, words: &NodeWords, poe2: bool) -> Shown {
        let overlay = words.node_overlay.clone().or_else(|| self.overlays.get(words.kind.name()).cloned());
        let mut out = Shown {
            id,
            name: words.name.clone(),
            kind: words.kind,
            icon: words.icon.clone(),
            effect: words.active_effect_image.clone(),
            lines: split(words.stats.iter().map(String::as_str)),
            overlay,
            reminder: words.reminder_text.clone(),
            ascendancy: words.ascendancy_name.clone(),
            ..Shown::default()
        };
        if poe2 && words.is_multiple_choice_variant {
            let own = out.lines.clone();
            for option in words.options.as_array().into_iter().flatten() {
                out.option_names.push(out.lines.len());
                out.lines.extend(text_in(option, "name"));
                out.lines.extend(lines_in(option, "stats").into_iter().flatten().filter(|line| !own.contains(line)));
            }
            out.lists_choices = true;
        }
        out
    }
}

impl<'a> Read<'a> {
    pub(super) fn shown_tree(&self) -> Result<ShownTree<'a>> {
        let build = self.build;
        let spec = build.active_spec_ref().ok_or_else(|| super::wrong("the build has no passive tree"))?;
        let tree = self.engine.tree_for_build(build);
        let words = self.words_of(spec)?;
        let (class, ascendancy) = self.class_names(spec)?;
        let taken: FxHashSet<NodeId> = super::build_info::taken(spec).into_iter().chain(self.granted_sockets(tree)).collect();
        let conquered = redux_calc::conquered_passives(build, tree, self.engine.bases());
        let mut out = ShownTree {
            spec,
            tree,
            words,
            taken,
            clusters: Vec::new(),
            class: class.unwrap_or_default(),
            ascendancy,
            conquered,
            changed: self.engine.words().changed_passives()?,
            unread: self.engine.words().unread_lines()?,
            poe2: self.is_poe2(),
        };
        if !self.is_poe2() {
            out.clusters = super::clusters::clusters(self, &out)?;
        }
        Ok(out)
    }
}
