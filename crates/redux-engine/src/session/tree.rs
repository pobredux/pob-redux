use redux_core::spec::AttributeChoice;
use redux_core::{Build, Game, Node, NodeId, NodeKind, PassiveSpec, PassiveTree, Result, Routes};
use rustc_hash::FxHashSet;
use serde_json::{json, Value};

use super::{failed, number, whole, Method, Session};
use crate::ReduxEngine;

pub(super) const METHODS: &[(&str, Method)] = &[
    ("list_classes", |s, _| Ok(s.classes())),
    ("select_class", select_class),
    ("class_change_check", class_change_check),
    ("tree_click", tree_click),
    ("alloc_node", alloc_node),
    ("dealloc_node", |s, p| s.tree_edit(|own| {
        let id = own.node_id(p)?;
        own.deallocate(id);
        Ok(())
    })),
    ("select_mastery", select_mastery),
    ("select_node_option", select_node_option),
    ("switch_attribute", switch_attribute),
    ("set_attribute_choice", set_attribute_choice),
    ("tree_undo", |s, _| s.tree_step(true)),
    ("tree_redo", |s, _| s.tree_step(false)),
    ("reset_tree", reset_tree),
    ("get_tree_state", |s, _| Ok(s.tree_state())),
];

const TREE_STEPS: usize = 101;

/// The trees a player went through, the newest last.
#[derive(Clone)]
pub(super) struct TreeHistory {
    past: Vec<PassiveSpec>,
    undone: Vec<PassiveSpec>,
}

impl TreeHistory {
    pub fn new(spec: &PassiveSpec) -> Self {
        Self { past: vec![spec.clone()], undone: Vec::new() }
    }

    fn add(&mut self, spec: &PassiveSpec) {
        self.past.push(spec.clone());
        if self.past.len() > TREE_STEPS {
            self.past.remove(0);
        }
    }
}

#[derive(Default)]
pub(super) struct ClassNames {
    pub name: String,
    pub ascendancy: String,
    pub secondary: Option<String>,
}

fn class_names(spec: &PassiveSpec, tree: &PassiveTree) -> Option<ClassNames> {
    let class = tree.classes.iter().find(|class| class.id == spec.class_id)?;
    let own = class.ascendancies.iter().find(|own| own.id == spec.ascend_class_id);
    let secondary = tree.secondary_ascendancies.iter().find(|own| Some(own.id) == spec.secondary_ascend_class_id);
    Some(ClassNames {
        name: class.name.clone(),
        ascendancy: own.map_or_else(|| "None".into(), |own| own.name.clone()),
        secondary: secondary.map(|own| own.name.clone()),
    })
}

pub(super) fn name_class(build: &mut Build, tree: &PassiveTree) {
    if let Some(names) = build.active_spec_ref().and_then(|spec| class_names(spec, tree)) {
        (build.class_name, build.ascend_class_name) = (names.name, names.ascendancy);
    }
}

/// A passive that lost its route loses its mastery and its weapon set. An attribute stays chosen for when it comes back.
pub(super) fn drop_lost_choices(build: &mut Build, before: &Build) {
    let index = build.active_spec.saturating_sub(1);
    let same_tree = |(new, old): &(&mut PassiveSpec, &PassiveSpec)| new.tree_version == old.tree_version;
    let Some((spec, old)) = build.specs.get_mut(index).zip(before.specs.get(index)).filter(same_tree) else { return };
    for id in old.allocated.iter().filter(|id| !spec.allocated.contains(id)) {
        spec.mastery_effects.remove(id);
        spec.variant_overrides.remove(id);
        spec.weapon_set_nodes.iter_mut().for_each(|set| {
            set.remove(id);
        });
    }
}

fn attribute(value: &Value) -> Option<AttributeChoice> {
    match whole(value)? {
        1 => Some(AttributeChoice::Str),
        2 => Some(AttributeChoice::Dex),
        3 => Some(AttributeChoice::Int),
        _ => None,
    }
}

const ATTRIBUTE_ERROR: &str = "params.attribute must be 1 (Strength), 2 (Dexterity) or 3 (Intelligence)";

fn only_main_tree(node: &Node) -> bool {
    node.ascendancy.is_some() || node.traits.campaign_reward || blocks_weapon_sets(node)
}

fn blocks_weapon_sets(node: &Node) -> bool {
    matches!(node.kind, NodeKind::Keystone | NodeKind::Socket) || node.contains_jewel_socket
}

pub(super) fn ascendancy_start(tree: &PassiveTree, key: &str) -> Option<NodeId> {
    let own = |node: &&Node| node.kind == NodeKind::AscendancyStart && node.ascendancy.as_deref() == Some(key);
    tree.nodes().iter().find(own).map(|node| node.id)
}

fn ascendancy_key(tree: &PassiveTree, class: u32, id: u32) -> Option<&str> {
    let class = tree.classes.iter().find(|own| own.id == class)?;
    let own = class.ascendancies.iter().find(|own| own.id == id)?;
    Some(own.replaces.as_deref().unwrap_or(&own.key))
}

impl ReduxEngine {
    pub(super) fn tree_for_spec(&self, spec: &PassiveSpec) -> &PassiveTree {
        self.tree_of_version(spec.tree_version.as_deref())
    }
}

impl Session {
    pub(super) fn class_names(&self, spec: usize) -> ClassNames {
        let spec = self.build.specs.get(spec);
        spec.and_then(|spec| class_names(spec, self.engine.tree_for_spec(spec))).unwrap_or_default()
    }

    pub(super) fn tree(&self) -> &PassiveTree {
        self.engine.tree_for_build(&self.build)
    }

    pub(super) fn spec(&self) -> Result<&PassiveSpec> {
        self.build.active_spec_ref().ok_or_else(|| failed("this build has no passive tree"))
    }

    pub(super) fn spec_mut(&mut self) -> Result<&mut PassiveSpec> {
        let index = self.active_spec_index();
        self.build.specs.get_mut(index).ok_or_else(|| failed("this build has no passive tree"))
    }

    pub(super) fn has(&self, id: NodeId) -> bool {
        self.build.active_spec_ref().is_some_and(|spec| spec.allocated.contains(&id))
    }

    pub(super) fn mode_of(&self, id: NodeId) -> u8 {
        let sets = self.build.active_spec_ref().map(|spec| &spec.weapon_set_nodes);
        sets.and_then(|sets| sets.iter().position(|set| set.contains(&id))).map_or(0, |set| set as u8 + 1)
    }

    fn node_id(&self, params: &Value) -> Result<NodeId> {
        let id = whole(&params["id"]).ok_or_else(|| failed("params.id (node id) is required"))?;
        let dynamic = || self.has(id) || self.routes().is_some_and(|routes| routes.path(id).is_some());
        if self.tree().node_by_id(id).is_none() && !dynamic() {
            return Err(failed(format!("unknown node id {id}")));
        }
        Ok(id)
    }

    fn label(&self, id: NodeId) -> String {
        self.tree().node_by_id(id).map_or_else(|| id.to_string(), |node| node.name.clone())
    }

    fn routes(&self) -> Option<Routes<'_>> {
        self.engine.routes(&self.build)
    }

    fn tree_edit(&mut self, change: impl FnOnce(&mut Self) -> Result<()>) -> Result<Value> {
        self.edit(change)?;
        self.add_tree_step();
        Ok(self.tree_state())
    }

    pub(super) fn add_tree_step(&mut self) {
        let index = self.active_spec_index();
        if let Some((history, spec)) = self.trees.get_mut(index).zip(self.build.specs.get(index)) {
            history.add(spec);
            history.undone.clear();
        }
    }

    fn tree_step(&mut self, back: bool) -> Result<Value> {
        let index = self.active_spec_index();
        let Some(history) = self.trees.get(index) else { return Ok(self.tree_state()) };
        let mut history = history.clone();
        let next = if back {
            if history.past.len() < 2 {
                return Ok(self.tree_state());
            }
            history.undone.extend(history.past.pop());
            history.past.pop()
        } else {
            history.undone.pop()
        };
        let Some(next) = next else { return Ok(self.tree_state()) };
        self.edit(|own| {
            let spec = own.spec_mut()?;
            let kept = std::mem::replace(spec, next);
            spec.title = kept.title;
            spec.jewel_sockets = kept.jewel_sockets;
            spec.unread = kept.unread;
            Ok(())
        })?;
        history.add(&self.build.specs[index]);
        self.trees[index] = history;
        Ok(self.tree_state())
    }

    fn deallocate(&mut self, id: NodeId) {
        let is_start = self.tree().node_by_id(id).is_some_and(|node| matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart));
        if is_start {
            return;
        }
        let with = redux_calc::dependents(&self.build, self.tree(), id);
        let mut spec = self.spec_mut().ok();
        for own in with.into_iter().chain([id]) {
            remove(spec.as_deref_mut(), own);
        }
    }

    fn allocate(&mut self, id: NodeId, mode: u8) -> Result<()> {
        let tree = self.engine.tree_for_build(&self.build);
        let Some(allocation) = redux_calc::allocation(&self.build, tree, Some(self.engine.bases())) else { return Ok(()) };
        let leapt = allocation.leapt.contains(&id);
        let Some(path) = Routes::new(tree, &allocation).allocation(id, mode) else { return Ok(()) };
        let (choice, poe2, index) = (self.attribute, self.game() == Game::Poe2, self.active_spec_index());
        let Some(spec) = self.build.specs.get_mut(index) else { return Ok(()) };
        for step in path {
            spec.allocated.insert(step);
            spec.weapon_set_nodes.iter_mut().for_each(|set| {
                set.remove(&step);
            });
            let Some(node) = tree.node_by_id(step).filter(|_| poe2) else { continue };
            if let Some(set) = spec.weapon_set_nodes.get_mut(usize::from(mode).wrapping_sub(1)).filter(|_| !only_main_tree(node)) {
                set.insert(step);
            }
            if node.traits.attribute && !leapt {
                spec.attribute_overrides.insert(step, choice);
            } else if let Some(first) = node.traits.first_variant {
                spec.variant_overrides.entry(step).or_insert(first);
            }
        }
        if let Some(node) = tree.node_by_id(id).filter(|node| node.traits.choice_option) {
            let beside = |node: &Node| node.neighbors.iter().map(|&next| tree.node(next)).collect::<Vec<_>>();
            let parent = beside(node).into_iter().find(|other| spec.allocated.contains(&other.id) && (other.traits.choice || !poe2));
            let others = parent.map(beside).unwrap_or_default();
            for other in others.into_iter().filter(|other| other.traits.choice_option && other.id != id) {
                remove(Some(&mut *spec), other.id);
            }
        }
        Ok(())
    }

    /// The passives a new tree of this class starts with.
    pub(super) fn starts_of(&self, spec: &PassiveSpec) -> Vec<NodeId> {
        let tree = self.engine.tree_for_spec(spec);
        let class = tree.class_start(spec.class_id).map(|start| tree.node(start).id);
        let ascendancy = ascendancy_key(tree, spec.class_id, spec.ascend_class_id).and_then(|key| ascendancy_start(tree, key));
        class.into_iter().chain(ascendancy).collect()
    }

    fn choose_class(&mut self, class: u32) -> Result<()> {
        let old = self.spec()?.class_id;
        let start = |tree: &PassiveTree, class| tree.class_start(class).map(|start| tree.node(start).id);
        let (old, new) = (start(self.tree(), old), start(self.tree(), class));
        self.choose_ascendancy(0)?;
        let spec = self.spec_mut()?;
        remove(Some(&mut *spec), old.unwrap_or_default());
        spec.allocated.extend(new);
        spec.class_id = class;
        Ok(())
    }

    fn choose_ascendancy(&mut self, id: u32) -> Result<()> {
        let spec = self.spec()?;
        let tree = self.tree();
        let old = ascendancy_key(tree, spec.class_id, spec.ascend_class_id).map(str::to_string);
        let new = ascendancy_key(tree, spec.class_id, id).map(str::to_string);
        self.swap_ascendancy(old, new)?;
        self.spec_mut()?.ascend_class_id = id;
        Ok(())
    }

    fn choose_secondary(&mut self, id: u32) -> Result<()> {
        let tree = self.tree();
        if tree.secondary_ascendancies.is_empty() {
            return Ok(());
        }
        let key = |id: u32| tree.secondary_ascendancies.iter().find(|own| own.id == id).map(|own| own.key.clone());
        let (old, new) = (key(self.spec()?.secondary_ascend_class_id.unwrap_or(0)), key(id));
        self.swap_ascendancy(old, new)?;
        self.spec_mut()?.secondary_ascend_class_id = Some(id);
        Ok(())
    }

    fn swap_ascendancy(&mut self, old: Option<String>, new: Option<String>) -> Result<()> {
        let tree = self.tree();
        let of_old = |id: &&NodeId| old != new && old.is_some() && tree.node_by_id(**id).is_some_and(|node| node.ascendancy == old);
        let lost: Vec<NodeId> = self.spec()?.allocated.iter().filter(of_old).copied().collect();
        let start = new.and_then(|key| ascendancy_start(tree, &key));
        let spec = self.spec_mut()?;
        lost.into_iter().for_each(|id| remove(Some(&mut *spec), id));
        spec.allocated.extend(start);
        Ok(())
    }

    /// The passives next to the start of another class that the tree already reaches.
    fn reaches_class(&self, class: u32) -> bool {
        let tree = self.tree();
        let Some(start) = tree.class_start(class) else { return false };
        let supported = self.main_tree_from_start();
        tree.node(start).neighbors.iter().any(|&next| supported.contains(&tree.node(next).id))
    }

    fn main_tree_from_start(&self) -> FxHashSet<NodeId> {
        let tree = self.tree();
        let Ok(spec) = self.spec() else { return FxHashSet::default() };
        let Some(start) = tree.class_start(spec.class_id) else { return FxHashSet::default() };
        let mut seen = FxHashSet::from_iter([tree.node(start).id]);
        let mut queue = vec![start];
        while let Some(at) = queue.pop() {
            for &next in &tree.node(at).neighbors {
                let node = tree.node(next);
                if spec.allocated.contains(&node.id) && node.kind != NodeKind::Mastery && node.kind != NodeKind::ClassStart && seen.insert(node.id) {
                    queue.push(next);
                }
            }
        }
        seen
    }

    /// The free passives between the tree and the start of another class.
    fn path_to_class(&self, class: u32) -> Option<Vec<NodeId>> {
        let tree = self.tree();
        let start = tree.class_start(class)?;
        let reached = self.main_tree_from_start();
        let mut before = rustc_hash::FxHashMap::default();
        let mut queue = std::collections::VecDeque::from([start]);
        while let Some(at) = queue.pop_front() {
            if at != start && reached.contains(&tree.node(at).id) {
                let steps = std::iter::successors(before.get(&at).copied(), |at| before.get(at).copied());
                return Some(steps.filter(|&at| at != start).map(|at| tree.node(at).id).filter(|&id| !self.has(id)).collect());
            }
            for &next in &tree.node(at).neighbors {
                let node = tree.node(next);
                let open = node.ascendancy.is_none() && !matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart);
                if open && next != start && !before.contains_key(&next) {
                    before.insert(next, at);
                    queue.push_back(next);
                }
            }
        }
        None
    }

    fn connect_to_class(&mut self, class: u32) -> Result<usize> {
        let path = self.path_to_class(class).ok_or_else(|| failed("no path connects the tree to that class"))?;
        let choice = self.attribute;
        let attributes: Vec<NodeId> = path.iter().copied().filter(|&id| self.tree().node_by_id(id).is_some_and(|node| node.traits.attribute)).collect();
        let spec = self.spec_mut()?;
        spec.allocated.extend(path.iter().copied());
        spec.attribute_overrides.extend(attributes.into_iter().map(|id| (id, choice)));
        Ok(path.len())
    }

    fn classes(&self) -> Value {
        let tree = self.tree();
        let ascendancies = |list: &[redux_core::TreeAscendancy]| {
            list.iter().map(|own| json!({ "id": own.id, "name": own.name, "internalId": own.internal_id })).collect::<Vec<_>>()
        };
        let class = |class: &redux_core::TreeClass| {
            let [strength, dexterity, intelligence] = class.attributes;
            json!({ "id": class.id, "name": class.name, "ascendancies": ascendancies(&class.ascendancies), "str": strength, "dex": dexterity, "int": intelligence })
        };
        let secondary = tree.secondary_ascendancies.iter().map(|own| json!({ "id": own.id, "name": own.name }));
        json!({ "classes": tree.classes.iter().map(class).collect::<Vec<_>>(), "secondaryAscendancies": secondary.collect::<Vec<_>>() })
    }

    fn weapon_set(&self, params: &Value) -> u8 {
        let own = whole(&params["weaponSet"]).filter(|_| self.game() == Game::Poe2).unwrap_or(0);
        if (1..=self.weapon_set_count()).contains(&own) { own as u8 } else { 0 }
    }

    fn checked_weapon_set(&self, params: &Value) -> Result<u8> {
        if params["weaponSet"].is_null() {
            return Ok(0);
        }
        let mode = whole(&params["weaponSet"]).filter(|mode| *mode <= 3).ok_or_else(|| failed("params.weaponSet must be 0, 1, 2 or 3"))?;
        if mode > 0 && self.game() == Game::Poe1 {
            return Err(failed("weapon set passives are only supported in Path of Exile 2"));
        }
        let count = self.weapon_set_count();
        if mode > count {
            return Err(failed(format!("weapon set {mode} is not available (this build has {count} weapon sets)")));
        }
        Ok(mode as u8)
    }

    fn touches_weapon_set(&self, id: NodeId) -> bool {
        let path = self.routes().and_then(|routes| routes.path(id)).unwrap_or_default();
        let tree = self.tree();
        let beside = tree.node_by_id(id).into_iter().flat_map(|node| node.neighbors.iter().map(|&next| tree.node(next).id));
        path.into_iter().skip(1).chain(beside).any(|id| self.mode_of(id) > 0)
    }

    fn weapon_set_block(&self, id: NodeId, mode: u8) -> Option<String> {
        let node = self.tree().node_by_id(id).filter(|node| self.game() == Game::Poe2 && blocks_weapon_sets(node))?;
        let kind = if node.kind == NodeKind::Keystone { "keystones" } else { "jewel sockets" };
        if self.has(id) {
            let locked = self.mode_of(id) == 0 && mode > 0;
            return locked.then(|| format!("Cannot remove main tree {kind} while weapon set {mode} is selected"));
        }
        self.routes()?.path(id)?;
        if mode > 0 {
            return Some(format!("Cannot allocate {kind} while weapon set {mode} is selected"));
        }
        self.touches_weapon_set(id).then(|| format!("Cannot allocate {kind} connected to weapon set passives"))
    }

    fn mastery_options(&self, id: NodeId) -> Vec<Value> {
        let Some(node) = self.tree().node_by_id(id).filter(|node| node.kind == NodeKind::Mastery) else { return Vec::new() };
        let taken = self.build.active_spec_ref().map(|spec| &spec.mastery_effects);
        let holder = |effect: u32| taken.and_then(|taken| taken.iter().find(|(own, held)| **held == effect && **own != id).map(|(own, _)| *own));
        let mut options: Vec<(&u32, &Vec<String>)> = node.effect_options.iter().collect();
        options.sort_unstable_by_key(|(effect, _)| **effect);
        options.into_iter().map(|(&effect, stats)| json!({ "effect": effect, "stats": stats, "takenBy": holder(effect) })).collect()
    }

    fn variant(&self, id: NodeId, choice: &Value) -> Result<u32> {
        let node = self.tree().node_by_id(id).filter(|node| node.traits.first_variant.is_some());
        let node = node.ok_or_else(|| failed(format!("{} has no options to choose", self.label(id))))?;
        let wanted = whole(choice).filter(|effect| node.effect_options.contains_key(effect));
        let named = || node.variant_names.iter().find(|(_, name)| choice.as_str().is_some_and(|own| own.eq_ignore_ascii_case(name))).map(|(effect, _)| *effect);
        wanted.or_else(named).ok_or_else(|| {
            let names: Vec<String> = node.variant_names.iter().map(|(effect, name)| format!("{effect} ({name})")).collect();
            failed(format!("{} has no option {choice}; pass option as one of {}", node.name, names.join(", ")))
        })
    }

    fn variant_options(&self, id: NodeId) -> (Vec<Value>, Option<u32>) {
        let Some(node) = self.tree().node_by_id(id) else { return Default::default() };
        let option = |(effect, name): &(u32, String)| json!({ "effect": effect, "name": name, "stats": node.effect_options.get(effect) });
        let chosen = self.build.active_spec_ref().and_then(|spec| spec.variant_overrides.get(&id)).copied();
        (node.variant_names.iter().map(option).collect(), chosen)
    }

    /// Opens the ascendancy a clicked passive belongs to. Gives a question back when that would change the class.
    fn open_ascendancy(&mut self, id: NodeId, confirm: &Value) -> Result<Option<Value>> {
        let tree = self.tree();
        let spec = self.spec()?;
        let Some(key) = tree.node_by_id(id).and_then(|node| node.ascendancy.clone()) else { return Ok(None) };
        let secondary = tree.secondary_ascendancies.iter().find(|own| Some(own.id) == spec.secondary_ascend_class_id);
        if ascendancy_key(tree, spec.class_id, spec.ascend_class_id) == Some(&key) || secondary.is_some_and(|own| own.key == key) {
            return Ok(None);
        }
        let mut classes: Vec<_> = tree.classes.iter().collect();
        classes.sort_by_key(|class| class.id != spec.class_id);
        let found = classes.into_iter().find_map(|class| Some((class, class.ascendancies.iter().find(|own| own.key == key)?)));
        let Some((class, own)) = found else { return Ok(None) };
        let (class_id, class_name, own) = (class.id, class.name.clone(), own.id);
        if class_id != spec.class_id {
            let free = self.active_points().used == 0 || self.reaches_class(class_id);
            if !free && confirm == "connect" {
                self.connect_to_class(class_id)?;
            } else if !free && confirm != "reset" {
                return Ok(Some(json!({ "needsConfirm": "class_change", "className": class_name, "ascendClassName": key, "id": id })));
            }
            self.choose_class(class_id)?;
        }
        self.choose_ascendancy(own)?;
        let before = self.build.clone();
        self.follow_from(&before);
        Ok(None)
    }
}

fn remove(spec: Option<&mut PassiveSpec>, id: NodeId) {
    let Some(spec) = spec else { return };
    spec.allocated.remove(&id);
    spec.weapon_set_nodes.iter_mut().for_each(|set| {
        set.remove(&id);
    });
    spec.mastery_effects.remove(&id);
    spec.variant_overrides.remove(&id);
    spec.attribute_overrides.remove(&id);
}

fn select_class(session: &mut Session, params: &Value) -> Result<Value> {
    let before = session.spec()?.allocated.len();
    let current = session.spec()?.class_id;
    let wanted = number(&params["classId"]).map(|id| id as u32);
    if !params["classId"].is_null() && !session.tree().classes.iter().any(|class| Some(class.id) == wanted) {
        return Err(failed(format!("No class {}; list_classes gives the ids.", params["classId"])));
    }
    let changed = wanted.filter(|class| *class != current);
    let apart = changed.filter(|&class| before > 1 && !session.reaches_class(class));
    let is_set = |name: &str| !matches!(params[name], Value::Null | Value::Bool(false));
    if let Some(class) = apart.filter(|_| is_set("strict") && !is_set("resetTree") && !is_set("connectPath")) {
        let name = session.tree().classes.iter().find(|own| own.id == class).map(|own| own.name.clone()).unwrap_or_default();
        return Err(failed(format!("{name} starts away from the allocated tree, so the allocated nodes it cannot reach would be dropped. Pass connect_path to allocate a path to its start first, or reset_tree to drop them; nodesDropped then says how many went.")));
    }
    let connected = session.edit(|own| {
        let connected = apart.filter(|_| is_set("connectPath")).map(|class| own.connect_to_class(class)).transpose()?;
        if let Some(class) = changed {
            own.choose_class(class)?;
        }
        if let Some(id) = whole(&params["ascendClassId"]) {
            own.choose_ascendancy(id)?;
        }
        if let Some(id) = whole(&params["secondaryAscendClassId"]) {
            own.choose_secondary(id)?;
        }
        Ok(connected)
    })?;
    session.add_tree_step();
    let mut answer = session.summary();
    if is_set("strict") {
        answer["nodesDropped"] = json!((before + connected.unwrap_or(0)).saturating_sub(session.spec()?.allocated.len()));
    }
    answer["nodesConnected"] = json!(connected);
    Ok(answer)
}

fn class_change_check(session: &mut Session, params: &Value) -> Result<Value> {
    let class = whole(&params["classId"]).filter(|id| session.tree().classes.iter().any(|class| class.id == *id));
    let class = class.ok_or_else(|| failed(format!("No class {}; list_classes gives the ids.", params["classId"])))?;
    let points = session.active_points();
    let connected = class == session.spec()?.class_id || points.used == 0 || session.reaches_class(class);
    let path = if connected { Some(0) } else { session.path_to_class(class).map(|path| path.len()) };
    Ok(json!({ "classId": class, "used": points.used, "ascUsed": points.ascendancy, "connected": connected, "pathNodes": path }))
}

fn tree_click(session: &mut Session, params: &Value) -> Result<Value> {
    let id = session.node_id(params)?;
    let mode = session.weapon_set(params);
    if let Some(blocked) = session.weapon_set_block(id, mode) {
        return Ok(json!({ "blocked": blocked, "id": id }));
    }
    let choice = attribute(&params["attribute"]);
    if !params["attribute"].is_null() && choice.is_none() {
        return Err(failed(ATTRIBUTE_ERROR));
    }
    let node = session.tree().node_by_id(id).cloned();
    let traits = node.as_ref().map(|node| node.traits).unwrap_or_default();
    let is_path = |session: &Session| session.routes().is_some_and(|routes| routes.path(id).is_some());
    let mastery = node.as_ref().is_some_and(|node| node.kind == NodeKind::Mastery && !node.effect_options.is_empty());
    if session.game() == Game::Poe1 && mastery && !session.has(id) {
        if !params["effect"].is_null() {
            return select_mastery(session, params);
        }
        if is_path(session) {
            let selected = session.spec()?.mastery_effects.get(&id);
            return Ok(json!({ "needsMastery": true, "id": id, "name": session.label(id), "effects": session.mastery_options(id), "selected": selected }));
        }
    }
    if session.has(id) {
        return session.tree_edit(|own| {
            match choice.filter(|_| traits.attribute) {
                Some(choice) => {
                    own.attribute = choice;
                    own.spec_mut()?.attribute_overrides.insert(id, choice);
                }
                None => own.deallocate(id),
            }
            Ok(())
        });
    }
    let mut question = None;
    session.edit(|own| {
        question = own.open_ascendancy(id, &params["confirm"])?;
        if question.is_some() || !is_path(own) {
            return Ok(());
        }
        if let Some(choice) = choice {
            own.attribute = choice;
        }
        if traits.attribute && choice.is_none() {
            question = Some(json!({ "needsAttribute": true, "id": id }));
            return Ok(());
        }
        if let Some(choice) = choice.filter(|_| traits.attribute) {
            own.spec_mut()?.attribute_overrides.insert(id, choice);
        }
        if traits.first_variant.is_some() {
            if params["option"].is_null() {
                let (options, selected) = own.variant_options(id);
                question = Some(json!({ "needsOption": true, "id": id, "name": own.label(id), "options": options, "selected": selected }));
                return Ok(());
            }
            let effect = own.variant(id, &params["option"])?;
            own.spec_mut()?.variant_overrides.insert(id, effect);
        }
        own.allocate(id, mode)
    })?;
    if let Some(question) = question {
        return Ok(question);
    }
    session.add_tree_step();
    Ok(session.tree_state())
}

fn alloc_node(session: &mut Session, params: &Value) -> Result<Value> {
    let id = session.node_id(params)?;
    let taken = session.has(id);
    let node = session.tree().node_by_id(id).cloned();
    if session.game() == Game::Poe1 && node.as_ref().is_some_and(|node| node.kind == NodeKind::Mastery && !node.effect_options.is_empty()) {
        if !params["effect"].is_null() {
            return select_mastery(session, params);
        }
        if !taken {
            let free = session.mastery_options(id).into_iter().filter(|option| option["takenBy"].is_null());
            let text = |option: Value| {
                let stats: Vec<&str> = option["stats"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
                format!("{} ({})", option["effect"], stats.join(" / "))
            };
            return Err(failed(format!("mastery {id} needs an effect: pass effect as one of {}", free.map(text).collect::<Vec<_>>().join("; "))));
        }
    }
    if node.as_ref().is_some_and(|node| node.traits.first_variant.is_some()) {
        if !params["option"].is_null() {
            return select_node_option(session, params);
        }
        if params["requireOption"] == true && !taken {
            let names: Vec<String> = node.iter().flat_map(|node| &node.variant_names).map(|(effect, name)| format!("{effect} ({name})")).collect();
            return Err(failed(format!("{} needs an option: pass option as one of {}", session.label(id), names.join(", "))));
        }
    }
    let mode = session.checked_weapon_set(params)?;
    let mut blocked = session.weapon_set_block(id, mode);
    if blocked.is_none() && mode > 0 && node.as_ref().is_some_and(|node| node.traits.campaign_reward) {
        blocked = Some("Campaign reward nodes stay on the main tree".into());
    }
    let own = session.mode_of(id);
    if blocked.is_none() && taken && own != mode && session.game() == Game::Poe2 {
        let place = |mode: u8| if mode == 0 { "the main tree".into() } else { format!("weapon set {mode}") };
        let (from, to) = (place(own), place(mode));
        blocked = Some(format!("{} is already allocated in {from} (deallocate it first to move it to {to})", session.label(id)));
    }
    if let Some(blocked) = blocked {
        return Err(failed(blocked));
    }
    if !taken {
        let routes = session.routes();
        let route = routes.as_ref().and_then(|routes| routes.allocation(id, mode));
        let has_path = routes.as_ref().is_some_and(|routes| routes.path(id).is_some());
        if mode > 0 && !has_path {
            return Err(failed(format!("{} has no path from the allocated tree", session.label(id))));
        }
        if mode > 0 && route.is_none() {
            return Err(failed(format!("No path reaches {} in weapon set {mode}", session.label(id))));
        }
        let path = route.unwrap_or_default();
        let moved = path.iter().filter(|&&step| session.mode_of(step) > 0).count();
        if mode == 0 && params["promote"] != true && moved > 0 {
            return Err(failed(format!(
                "{} is reached through {moved} weapon set passive{}. Allocating it in the main tree moves them into the main tree, so it costs {} main tree points, not {}. Pass promote to do that anyway.",
                session.label(id),
                if moved == 1 { "" } else { "s" },
                path.len(),
                path.len() - moved
            )));
        }
    }
    session.tree_edit(|own| own.allocate(id, mode))
}

fn select_mastery(session: &mut Session, params: &Value) -> Result<Value> {
    let id = session.node_id(params)?;
    let node = session.tree().node_by_id(id).filter(|node| node.kind == NodeKind::Mastery && !node.effect_options.is_empty());
    let node = node.ok_or_else(|| failed("params.id must be a mastery node"))?;
    let effect = whole(&params["effect"]).ok_or_else(|| failed(format!("unknown mastery effect {}", params["effect"])))?;
    if !node.effect_options.contains_key(&effect) {
        return Err(failed(format!("effect {effect} belongs to another mastery; node_info lists mastery {id}'s own effects")));
    }
    if let Some((other, _)) = session.spec()?.mastery_effects.iter().find(|(own, held)| **held == effect && **own != id) {
        return Err(failed(format!("that effect is already taken by mastery {other}")));
    }
    session.tree_edit(|own| {
        own.spec_mut()?.mastery_effects.insert(id, effect);
        if own.has(id) { Ok(()) } else { own.allocate(id, 0) }
    })
}

fn select_node_option(session: &mut Session, params: &Value) -> Result<Value> {
    let id = session.node_id(params)?;
    let effect = session.variant(id, &params["option"])?;
    if !session.has(id) && session.routes().is_none_or(|routes| routes.path(id).is_none()) {
        return Err(failed(format!("{} has no path from the allocated tree", session.label(id))));
    }
    session.tree_edit(|own| {
        own.spec_mut()?.variant_overrides.insert(id, effect);
        if own.has(id) { Ok(()) } else { own.allocate(id, 0) }
    })
}

fn switch_attribute(session: &mut Session, params: &Value) -> Result<Value> {
    let id = session.node_id(params)?;
    let is_attribute = session.tree().node_by_id(id).is_some_and(|node| node.traits.attribute);
    let choice = attribute(&params["attribute"]).filter(|_| is_attribute);
    let choice = choice.ok_or_else(|| failed("params.id must be an attribute node and params.attribute 1..3"))?;
    session.tree_edit(|own| {
        own.attribute = choice;
        own.spec_mut()?.attribute_overrides.insert(id, choice);
        Ok(())
    })
}

fn set_attribute_choice(session: &mut Session, params: &Value) -> Result<Value> {
    let choice = attribute(&params["attribute"]).ok_or_else(|| failed(ATTRIBUTE_ERROR))?;
    let tree = session.tree();
    let is_attribute = |id: &&NodeId| params["apply_to_allocated"] == true && tree.node_by_id(**id).is_some_and(|node| node.traits.attribute);
    let switched: Vec<NodeId> = session.spec()?.allocated.iter().filter(is_attribute).copied().collect();
    let count = switched.len();
    let mut state = session.tree_edit(|own| {
        own.attribute = choice;
        own.spec_mut()?.attribute_overrides.extend(switched.into_iter().map(|id| (id, choice)));
        Ok(())
    })?;
    state["attribute_index"] = params["attribute"].clone();
    state["switched"] = json!(count);
    Ok(state)
}

fn reset_tree(session: &mut Session, _: &Value) -> Result<Value> {
    let tree = session.tree();
    let stays = |id: &NodeId| {
        let node = tree.node_by_id(*id);
        node.is_some_and(|node| matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart) || node.traits.campaign_reward)
    };
    let lost: Vec<NodeId> = session.spec()?.allocated.iter().copied().filter(|id| !stays(id)).collect();
    session.tree_edit(|own| {
        let spec = own.spec_mut()?;
        lost.into_iter().for_each(|id| remove(Some(&mut *spec), id));
        spec.mastery_effects.clear();
        Ok(())
    })
}
