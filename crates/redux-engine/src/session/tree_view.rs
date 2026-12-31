use redux_core::spec::AttributeChoice;
use redux_core::{Game, Node, NodeKind};
use serde_json::{json, Map, Value};

use super::{or_null, Session};

impl Session {
    /// The tree as the app reads it. The parts that need game art or cluster positions are not in it.
    pub(super) fn tree_state(&self) -> Value {
        let Ok(spec) = self.spec() else { return Value::Null };
        let tree = self.tree();
        let sorted = |ids: &rustc_hash::FxHashSet<u32>| {
            let mut ids: Vec<u32> = ids.iter().copied().collect();
            ids.sort_unstable();
            ids
        };
        let taken = |id: &u32| spec.allocated.contains(id);
        let variant_shown = |node: &Node| node.variant_of.is_none_or(|(parent, effect)| {
            effect == spec.variant_overrides.get(&parent).copied().filter(|_| taken(&parent))
        });
        let hidden = tree.nodes().iter().filter(|node| !variant_shown(node) || !node.unlocked_by.iter().all(taken));
        let mut hidden: Vec<u32> = hidden.map(|node| node.id).collect();
        hidden.sort_unstable();
        let mut overrides = Map::new();
        for node in tree.nodes() {
            let chosen = [&spec.variant_overrides, &spec.mastery_effects].into_iter().find_map(|own| own.get(&node.id));
            let (name, stats) = if let Some(own) = spec.node_overrides.get(&node.id) {
                (own.name.clone(), own.text.lines().map(str::to_string).collect())
            } else if let Some(stats) = chosen.filter(|_| taken(&node.id)).and_then(|effect| node.effect_options.get(effect)) {
                let named = node.variant_names.iter().find(|(effect, _)| Some(effect) == chosen).map(|(_, name)| name.clone());
                (named.unwrap_or_else(|| node.name.clone()), stats.clone())
            } else if let Some(choice) = spec.attribute_overrides.get(&node.id).filter(|_| taken(&node.id)) {
                let name = match choice {
                    AttributeChoice::Str => "Strength",
                    AttributeChoice::Dex => "Dexterity",
                    AttributeChoice::Int => "Intelligence",
                };
                (name.into(), vec![format!("+5 to {name}")])
            } else {
                continue;
            };
            overrides.insert(node.id.to_string(), json!({ "name": name, "stats": stats, "icon": null, "effect": null, "overlay": null }));
        }
        let is_socket = |id: u32| tree.node_by_id(id).is_none_or(|node| node.kind == NodeKind::Socket);
        let mut sockets: Vec<(u32, u32)> = spec.jewel_sockets.iter().map(|(&node, &item)| (node, item)).filter(|&(node, _)| is_socket(node)).collect();
        sockets.sort_unstable();
        let jewel = |(node, id): (u32, u32)| {
            let item = self.build.items.get(&id)?;
            let title = Some(&item.name).filter(|name| **name != item.base_name);
            let base = Some(item.base_name.clone()).filter(|name| !name.is_empty());
            Some(json!({ "nodeId": node, "itemId": id, "name": redux_calc::shown_name(item), "title": title, "baseName": base, "rarity": format!("{:?}", item.rarity).to_uppercase(), "radiusLabel": item.radius }))
        };
        let sockets: Vec<Value> = sockets.into_iter().filter_map(jewel).collect();
        let names = |line: &str| {
            let name = line.trim().strip_prefix("Allocates ")?;
            tree.notable_by_name(name).or_else(|| tree.ascendancy_notable_by_name(name)).map(|node| node.id)
        };
        let worn = self.build.equipped_items().into_iter().map(|(slot, item)| (Some(slot).filter(|slot| !slot.starts_with("Jewel")), item)).chain(self.build.active_jewels().into_iter().map(|(_, item)| (None, item)));
        let mut granted: Vec<(u32, Value)> = Vec::new();
        for (slot, item) in worn {
            for id in item.all_mod_lines().filter_map(|line| names(&line.text)) {
                if granted.iter().all(|(own, _)| *own != id) {
                    granted.push((id, json!({ "id": id, "source": item.name, "rarity": format!("{:?}", item.rarity).to_uppercase(), "slot": slot })));
                }
            }
        }
        granted.sort_by_key(|(id, _)| *id);
        let granted: Vec<Value> = granted.into_iter().map(|(_, view)| view).collect();
        let (points, extra) = (self.active_points(), self.extra_points());
        let class = self.class_names(self.active_spec_index());
        let [quest_low, quest_high, extra_low, extra_high] = self.quest_points(&extra);
        let from_level = i64::from(self.build.level.saturating_sub(1));
        let ascended = Some(class.ascendancy).filter(|name| !name.is_empty());
        json!({
            "hasPath": false,
            "treeVersion": spec.tree_version,
            "classId": spec.class_id,
            "className": class.name,
            "ascendClassId": spec.ascend_class_id,
            "ascendClassName": or_null(ascended),
            "allocatedNodes": sorted(&spec.allocated),
            "allocatedNodeCount": spec.allocated.len(),
            "grantedNodes": granted,
            "weaponSet1Nodes": sorted(&spec.weapon_set_nodes[0]),
            "weaponSet2Nodes": sorted(&spec.weapon_set_nodes[1]),
            "weaponSet3Nodes": sorted(&spec.weapon_set_nodes[2]),
            "weaponSetCount": self.weapon_set_count(),
            "pointsUsed": points.used,
            "passivePointsSpent": points.spent(),
            "mainTreePointsUsed": points.used - points.sets.iter().sum::<u32>(),
            "ascendancyPointsUsed": points.ascendancy,
            "secondaryAscendancyPointsUsed": points.secondary,
            "jewelSocketsUsed": points.sockets,
            "weaponSet1PointsUsed": points.sets[0],
            "weaponSet2PointsUsed": points.sets[1],
            "weaponSet3PointsUsed": points.sets[2],
            "weaponSetPointsAvailablePerSet": if self.game() == Game::Poe2 { 24 + extra.to_weapon_sets } else { 0 },
            "characterLevel": self.build.level,
            "pointsFromLevels": from_level,
            "questPointsMin": quest_low,
            "questPointsMax": quest_high,
            "extraPoints": extra.always,
            "pointsAvailableMin": from_level + quest_low + extra_low,
            "pointsAvailableMax": from_level + quest_high + extra_high,
            "ascendancyPointsAvailable": 8,
            "overrides": overrides,
            "hiddenNodes": hidden,
            "sockets": sockets,
            "rev": self.revision,
        })
    }
}
