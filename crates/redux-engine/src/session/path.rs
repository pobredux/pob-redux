//! The order in which passives and gems are taken. It is saved in a section that PoB ignores.

use redux_core::spec::PathStep;
use redux_core::{Build, NodeId, NodeKind};
use redux_core::Result;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Value};

use super::skills::socketed;
use super::{failed, number, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("start_levelling_path", |s, _| {
        let path = s.spec()?.path.clone().unwrap_or_default();
        s.set_path(Some(path))
    }),
    ("delete_levelling_path", |s, _| s.set_path(None)),
    ("record_path_refunds", |s, p| {
        s.keeps_refunds = p["on"] == true;
        Ok(json!({ "on": s.keeps_refunds }))
    }),
    ("path_take_next", path_take_next),
    ("set_gem_order", set_gem_order),
];

const SECTION: &str = "<LevellingPath";

pub(super) fn attribute<'x>(element: &'x str, name: &str) -> Option<&'x str> {
    element.split_once(&format!(" {name}=\""))?.1.split('"').next()
}

fn step_of(text: &str) -> Option<PathStep> {
    let own = text.trim_start_matches('-');
    let (id, set) = own.split_once(':').unwrap_or((own, "0"));
    Some(PathStep { id: id.parse().ok()?, set: set.parse().unwrap_or(0), remove: text.starts_with('-') })
}

fn words(step: &PathStep) -> String {
    let set = if step.set > 0 { format!(":{}", step.set) } else { String::new() };
    format!("{}{}{set}", if step.remove { "-" } else { "" }, step.id)
}

/// Reads the saved order into the trees and gems it belongs to.
pub(super) fn take_paths(build: &mut Build) {
    let sections = build.unread.get("").map(|own| own.xml.iter().filter(|xml| xml.starts_with(SECTION)).cloned().collect::<String>()).unwrap_or_default();
    for element in sections.split('<').filter(|own| own.starts_with("Tree ") || own.starts_with("Skills ")) {
        let number = |name: &str| attribute(element, name).and_then(|own| own.parse::<usize>().ok());
        if element.starts_with("Tree ") {
            let spec = number("index").and_then(|index| build.specs.get_mut(index.checked_sub(1)?));
            if let Some(spec) = spec {
                spec.path = Some(attribute(element, "steps").unwrap_or_default().split(',').filter_map(step_of).collect());
            }
            continue;
        }
        let Some(set) = number("id").and_then(|id| build.skill_sets.iter_mut().find(|set| set.id as usize == id)) else { continue };
        set.stage_level = number("level").map(|level| level as u32);
        let places = attribute(element, "gems").unwrap_or_default().split(',').filter_map(|own| own.split_once('.'));
        let mut last = 0;
        for (group, gem) in places {
            let group = group.parse::<usize>().ok().and_then(|group| set.groups.get_mut(group.checked_sub(1)?));
            let gem = group.zip(gem.parse::<usize>().ok()).and_then(|(group, gem)| group.gems.iter_mut().filter(|own| !own.imbued).nth(gem.checked_sub(1)?));
            if let Some(gem) = gem {
                last += 1;
                gem.pickup = Some(last);
            }
        }
    }
}

/// Writes the order to the build's own section, where the save and the read commands find it.
pub(super) fn put_paths(build: &mut Build) {
    let mut section = String::new();
    for (index, path) in build.specs.iter().enumerate().filter_map(|(index, spec)| Some((index, spec.path.as_ref()?))) {
        section += &format!("<Tree index=\"{}\" steps=\"{}\"/>", index + 1, path.iter().map(words).collect::<Vec<_>>().join(","));
    }
    for set in &build.skill_sets {
        let mut places: Vec<(u32, String)> = Vec::new();
        for (at, group) in set.groups.iter().enumerate() {
            let own = socketed(&group.gems).enumerate().filter(|(place, _)| *place > 0 || group.source.is_none());
            places.extend(own.filter_map(|(place, (_, gem))| Some((gem.pickup?, format!("{}.{}", at + 1, place + 1)))));
        }
        if places.is_empty() {
            continue;
        }
        places.sort();
        let level = set.stage_level.map(|level| format!(" level=\"{level}\"")).unwrap_or_default();
        section += &format!("<Skills id=\"{}\"{level} gems=\"{}\"/>", set.id, places.into_iter().map(|(_, place)| place).collect::<Vec<_>>().join(","));
    }
    let own = build.unread.entry(String::new()).or_default();
    own.xml.retain(|xml| !xml.starts_with(SECTION));
    if !section.is_empty() {
        own.xml.push(format!("{SECTION}>{section}</LevellingPath>"));
    }
}

impl Session {
    /// A start, or a passive that costs no point.
    fn is_base(&self, id: NodeId) -> bool {
        self.tree().node_by_id(id).is_some_and(|node| matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart) || node.is_free_allocate)
    }

    fn around(&self, id: NodeId, clusters: &FxHashMap<NodeId, Vec<NodeId>>) -> Vec<NodeId> {
        let tree = self.tree();
        let on_tree = tree.node_by_id(id).into_iter().flat_map(|node| &node.neighbors).map(|&at| tree.node(at).id);
        on_tree.chain(clusters.get(&id).into_iter().flatten().copied()).collect()
    }

    /// Brings the path in line with the tree. A refund is a step only while refunds are recorded.
    pub(super) fn follow_path(&mut self) -> Result<()> {
        let Some(path) = self.spec()?.path.clone() else { return Ok(()) };
        let taken = &self.spec()?.allocated;
        let mut kept: FxHashMap<NodeId, usize> = FxHashMap::default();
        for (place, step) in path.iter().enumerate() {
            if step.remove {
                kept.remove(&step.id);
            } else {
                kept.insert(step.id, place);
            }
        }
        let dropped: FxHashSet<usize> = kept.iter().filter(|(id, _)| !taken.contains(id)).map(|(_, place)| *place).collect();
        let mut added: Vec<NodeId> = taken.iter().copied().filter(|id| !kept.contains_key(id) && !self.is_base(*id)).collect();
        added.sort_unstable();
        if added.is_empty() && dropped.is_empty() {
            return Ok(());
        }
        let mut out: Vec<PathStep> = path.iter().enumerate().filter(|(place, _)| self.keeps_refunds || !dropped.contains(place)).map(|(_, step)| *step).collect();
        if self.keeps_refunds {
            out.extend(path.iter().enumerate().filter(|(place, _)| dropped.contains(place)).map(|(_, step)| PathStep { id: step.id, set: 0, remove: true }));
        }
        let clusters = redux_calc::cluster_links(&self.build, self.tree(), Some(self.engine.bases()));
        while !added.is_empty() {
            let touches = |id: &NodeId| self.around(*id, &clusters).iter().any(|other| taken.contains(other) && !added.contains(other));
            let (mut ready, mut later): (Vec<NodeId>, Vec<NodeId>) = added.iter().copied().partition(touches);
            if ready.is_empty() {
                std::mem::swap(&mut ready, &mut later);
            }
            out.extend(ready.into_iter().map(|id| PathStep { id, set: u32::from(self.mode_of(id)), remove: false }));
            added = later;
        }
        self.spec_mut()?.path = Some(out);
        Ok(())
    }

    fn set_path(&mut self, path: Option<Vec<PathStep>>) -> Result<Value> {
        self.edit(|own| {
            own.spec_mut()?.path = path;
            Ok(())
        })?;
        self.add_tree_step();
        self.answer("get_levelling_path")
    }

    /// The steps that count: those of passives on this tree, without refunds of passives never taken.
    fn path_steps(&self) -> Result<Vec<PathStep>> {
        let path = self.spec()?.path.as_ref().ok_or_else(|| failed("this tree has no path"))?;
        let mut held = FxHashSet::default();
        let on_tree = |id: NodeId| self.tree().node_by_id(id).is_some() || self.has(id);
        let counts = |step: &&PathStep| {
            on_tree(step.id) && !self.is_base(step.id) && if step.remove { held.remove(&step.id) } else { held.insert(step.id) || true }
        };
        Ok(path.iter().filter(counts).copied().collect())
    }
}

/// Moves a passive, and what connects it, to follow the first `after` steps.
fn path_take_next(session: &mut Session, params: &Value) -> Result<Value> {
    let steps = session.path_steps()?;
    let (id, after) = number(&params["id"]).zip(number(&params["after"])).ok_or_else(|| failed("params.id and params.after are required"))?;
    let (id, after) = (id as NodeId, after.clamp(0.0, steps.len() as f64) as usize);
    let (mut held, mut later) = (FxHashSet::default(), FxHashMap::default());
    for (place, step) in steps.iter().enumerate() {
        match (place < after, step.remove) {
            (true, true) => drop(held.remove(&step.id)),
            (true, false) => drop(held.insert(step.id)),
            (false, true) => {}
            (false, false) => drop(later.entry(step.id).or_insert(place)),
        }
    }
    if held.contains(&id) || !later.contains_key(&id) {
        return Err(failed("that passive is not later in the path"));
    }
    let clusters = redux_calc::cluster_links(session.build(), session.tree(), Some(session.engine.bases()));
    let mut from: FxHashMap<NodeId, Option<NodeId>> = FxHashMap::from_iter([(id, None)]);
    let (mut queue, mut at, mut nearest) = (vec![id], 0, None);
    while let Some(&here) = queue.get(at).filter(|_| nearest.is_none()) {
        at += 1;
        for other in session.around(here, &clusters) {
            if held.contains(&other) || session.has(other) && session.is_base(other) {
                nearest = Some(here);
                break;
            }
            if later.contains_key(&other) && !from.contains_key(&other) {
                from.insert(other, Some(here));
                queue.push(other);
            }
        }
    }
    let mut out = steps[..after].to_vec();
    let (mut moved, mut next) = (FxHashSet::default(), Some(nearest.unwrap_or(id)));
    while let Some(own) = next {
        moved.insert(later[&own]);
        out.push(steps[later[&own]]);
        next = from.get(&own).copied().flatten();
    }
    let cursor = out.len();
    out.extend(steps.iter().enumerate().skip(after).filter(|(place, _)| !moved.contains(place)).map(|(_, step)| *step));
    let mut answer = session.set_path(Some(out))?;
    if answer.is_object() {
        answer["after"] = json!(cursor);
    }
    Ok(answer)
}

fn set_gem_order(session: &mut Session, params: &Value) -> Result<Value> {
    let order = params["order"].as_array().ok_or_else(|| failed("params.order is required"))?;
    let mut places = Vec::new();
    for (index, entry) in order.iter().enumerate() {
        let group = session.group_place(&entry["group"], &Value::Null)?;
        let own = &session.skill_set()?.groups[group];
        let place = number(&entry["gem"]).map(|gem| gem as usize).filter(|&gem| gem > usize::from(own.source.is_some()));
        let gem = place.and_then(|gem| socketed(&own.gems).nth(gem - 1)).map(|(at, _)| at);
        let gem = gem.ok_or_else(|| failed(format!("order[{}] is not a gem you socketed", index + 1)))?;
        if places.contains(&(group, gem)) {
            return Err(failed(format!("order[{}] is listed twice", index + 1)));
        }
        places.push((group, gem));
    }
    session.skill_edit(|own| {
        let groups = own.groups_mut()?;
        groups.iter_mut().flat_map(|group| &mut group.gems).for_each(|gem| gem.pickup = None);
        for (index, (group, gem)) in places.into_iter().enumerate() {
            groups[group].gems[gem].pickup = Some(index as u32 + 1);
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_order_reads_and_writes_the_same() {
        let xml = r#"<PathOfBuilding2><Build level="5"/><Tree activeSpec="1"><Spec nodes="1,2"/></Tree><Skills activeSkillSet="1"><SkillSet id="1"><Skill enabled="true"><Gem nameSpec="A" level="1"/><Gem nameSpec="B" level="1"/></Skill></SkillSet></Skills><LevellingPath><Tree index="1" steps="2:1,1,-2"/><Skills id="1" level="8" gems="1.2,1.1"/></LevellingPath></PathOfBuilding2>"#;
        let mut build = redux_core::parse_build_xml(xml).unwrap();
        take_paths(&mut build);
        let path = build.specs[0].path.clone().unwrap();
        assert_eq!(path.iter().map(words).collect::<Vec<_>>(), ["2:1", "1", "-2"]);
        assert_eq!(build.skill_sets[0].groups[0].gems.iter().map(|gem| gem.pickup).collect::<Vec<_>>(), [Some(2), Some(1)]);
        put_paths(&mut build);
        let own = &build.unread[""].xml;
        assert_eq!(own.as_slice(), [r#"<LevellingPath><Tree index="1" steps="2:1,1,-2"/><Skills id="1" level="8" gems="1.2,1.1"/></LevellingPath>"#]);
    }
}
