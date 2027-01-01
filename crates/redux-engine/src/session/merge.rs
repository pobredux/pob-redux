//! Parts of another build copied into the open one.

use redux_core::{parse_build_xml, share_code, Build, Game, Item, Result, SocketGroup};
use rustc_hash::FxHashMap;
use serde_json::Value;

use super::tree::TreeHistory;
use super::{failed, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[("merge_build", merge_build)];

pub(super) fn unique_id(item: &Item) -> Option<&str> {
    item.raw.lines().find_map(|line| line.trim().strip_prefix("Unique ID: "))
}

fn same_gems(group: &SocketGroup) -> (String, Vec<String>) {
    (group.slot.clone().unwrap_or_default(), group.gems.iter().map(|gem| gem.name_spec.clone()).collect())
}

/// The other build's items by id, and the ids their copies got.
struct Copies<'a> {
    from: &'a FxHashMap<u32, Item>,
    bases: Vec<u32>,
}

impl Copies<'_> {
    fn copy(&self, build: &mut Build, id: u32) -> Option<u32> {
        let item = self.from.get(&id).filter(|_| self.bases.contains(&id))?;
        let held = unique_id(item).and_then(|own| build.items.values().filter(|item| unique_id(item) == Some(own)).map(|item| item.id).min());
        let new = held.or_else(|| (1..).find(|id| !build.items.contains_key(id)))?;
        build.items.insert(new, Item { id: new, ..item.clone() });
        if held.is_none() {
            build.item_order.push(new);
        }
        Some(new)
    }
}

fn merge_build(session: &mut Session, params: &Value) -> Result<Value> {
    let asked = |name: &str| params[name] == true;
    if !asked("tree") && !asked("gear") {
        return Err(failed("choose the passive tree, the items and skills, or both"));
    }
    let given = |name: &str| params[name].as_str().filter(|text| !text.is_empty());
    let xml = match (given("xml"), given("code")) {
        (Some(xml), _) => xml.to_string(),
        (None, Some(code)) => share_code::decode(code)?,
        (None, None) => return Err(failed("params.code or params.xml is required")),
    };
    let mut other = parse_build_xml(&xml).map_err(|e| failed(format!("could not read that build: {e}")))?;
    if other.game != session.game() {
        let game = if session.game() == Game::Poe2 { "Path of Exile 2" } else { "Path of Exile 1" };
        return Err(failed(format!("that build is not a {game} build")));
    }
    super::file::fill_gaps(&mut other, session.engine.latest_tree_version());
    let bases = other.items.values().filter(|item| session.engine.bases().for_item(item).is_some()).map(|item| item.id).collect();
    let copies = Copies { from: &other.items, bases };
    session.edit(|own| {
        if other.level > 0 {
            own.build.level = other.level;
            own.set_auto(false);
        }
        if asked("tree") {
            own.take_tree(&other, &copies, asked("deleteJewels"))?;
        }
        if asked("gear") {
            if asked("deleteEquipment") {
                let worn: Vec<u32> = own.build.active_item_set_ref().into_iter().flat_map(|set| set.slots.values().copied()).filter(|id| *id != 0).collect();
                worn.into_iter().for_each(|id| own.lose_item(id));
            }
            own.take_gear(&other, &copies, asked("ignoreWeaponSwap"));
            own.take_skills(&other, asked("deleteSkills"))?;
        }
        own.drop_misfits();
        Ok(())
    })?;
    if asked("tree") {
        let index = session.active_spec_index();
        if let Some((history, spec)) = session.trees.get_mut(index).zip(session.build.specs.get(index)) {
            *history = TreeHistory::new(spec);
        }
    }
    session.answer("get_build")
}

impl Session {
    fn take_tree(&mut self, other: &Build, copies: &Copies, clear: bool) -> Result<()> {
        if clear {
            let held: Vec<u32> = self.spec()?.jewel_sockets.values().copied().filter(|id| *id != 0).collect();
            held.into_iter().for_each(|id| self.lose_item(id));
        }
        let mut spec = other.active_spec_ref().ok_or_else(|| failed("that build has no passive tree"))?.clone();
        let mut sockets: Vec<_> = spec.jewel_sockets.iter().map(|(socket, id)| (*socket, *id)).collect();
        sockets.sort_unstable();
        spec.jewel_sockets = sockets.into_iter().filter_map(|(socket, id)| Some((socket, copies.copy(&mut self.build, id)?))).collect();
        let own = self.spec()?;
        spec.title.clone_from(&own.title);
        if spec.tree_version.is_none() {
            spec.tree_version.clone_from(&own.tree_version);
        }
        *self.spec_mut()? = spec;
        Ok(())
    }

    fn take_gear(&mut self, other: &Build, copies: &Copies, one_set: bool) {
        let Some(theirs) = other.active_item_set_ref() else { return };
        let mut slots: Vec<(&String, u32)> = theirs.slots.iter().map(|(slot, id)| (slot, *id)).collect();
        slots.sort_unstable();
        for (slot, id) in slots {
            if one_set && (slot.contains("Swap") || slot.contains("Set 3")) {
                continue;
            }
            if let Some(new) = copies.copy(&mut self.build, id) {
                self.put(slot, new);
            }
        }
    }

    fn take_skills(&mut self, other: &Build, clear: bool) -> Result<()> {
        let groups = self.groups_mut()?;
        if clear {
            groups.clear();
        }
        let known: Vec<_> = groups.iter().map(same_gems).collect();
        let theirs = other.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        groups.extend(theirs.iter().filter(|group| !known.contains(&same_gems(group))).cloned());
        let count = groups.len() as u32;
        if clear {
            self.build.main_socket_group = other.main_socket_group.min(count).max(1);
        }
        redux_calc::number_groups(&mut self.build);
        Ok(())
    }
}
