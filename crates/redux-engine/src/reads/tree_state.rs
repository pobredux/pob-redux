use redux_core::{Item, NodeId, NodeKind, Result};
use serde_json::{json, Map, Value};

use super::build_info::ExtraPoints;
use super::jewels::{keystones_named, names_of, radius_label, rarity_of};
use super::nodes::{Shown, ShownTree};
use super::tree_words::NodeType;
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("get_tree_state", get_tree_state)];

const POE2_QUEST_LEVELS: [i64; 12] = [10, 12, 21, 28, 34, 44, 47, 51, 56, 59, 63, 64];
pub(super) const WORN_ORDER: [&str; 28] = [
    "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Ring 3", "Belt", "Charm 1", "Charm 2", "Charm 3",
    "Charm 4", "Charm 5", "Charm 6", "Flask 1", "Flask 2", "Flask 3", "Flask 4", "Flask 5", "Arm 1", "Arm 2",
    "Leg 1", "Leg 2", "Prospero's Coin 1", "Prospero's Coin 2",
];

pub(super) struct QuestPoints {
    pub low: f64,
    pub high: f64,
    pub extra_low: f64,
    pub extra_high: f64,
}

impl Read<'_> {
    pub(super) fn quest_points(&self, extra: &ExtraPoints, level: i64) -> QuestPoints {
        if self.is_poe2() {
            let done = |by: i64| POE2_QUEST_LEVELS.iter().filter(|&&own| own <= by).count() as f64 * 2.0;
            let optional = if level >= 65 { extra.optional } else { 0.0 };
            return QuestPoints { low: done(level - 3), high: done(level + 3), extra_low: extra.always, extra_high: extra.always + optional };
        }
        let acts = &super::build_info::POE1_ACTS;
        let act = acts.iter().rposition(|act| act.level <= level).unwrap_or(0);
        let next = (act + 1).min(acts.len() - 1);
        let extra_at = |act: usize| extra.always - if extra.for_bandits && act < 2 { 1.0 } else { 0.0 };
        QuestPoints { low: acts[act].quest_points as f64, high: acts[next].quest_points as f64, extra_low: extra_at(act), extra_high: extra_at(next) }
    }
}

fn override_of(on: &ShownTree, node: &Shown) -> Value {
    let active = on.words.nodes.get(&node.id).filter(|_| node.kind == NodeType::Mastery).and_then(|own| own.active_icon.clone());
    let overlay = node.overlay.as_ref().filter(|own| own.get("alloc").is_some());
    json!({
        "name": node.name,
        "icon": active.or_else(|| node.icon.clone()),
        "effect": node.effect,
        "stats": node.lines,
        "overlay": overlay.map(|own| json!({ "alloc": own["alloc"], "path": own["path"], "unalloc": own["unalloc"] })),
    })
}

fn socket_row(read: &Read, on: &ShownTree, id: NodeId, jewel: &Item) -> Value {
    let (name, title) = names_of(jewel);
    let keystones: Vec<NodeId> = keystones_named(jewel).iter().filter_map(|name| on.tree.keystone_by_name(name)).map(|node| node.id).collect();
    json!({
        "nodeId": id,
        "itemId": jewel.id,
        "name": name,
        "title": title,
        "baseName": read.base_of(jewel),
        "rarity": rarity_of(jewel),
        "radiusIndex": read.radius_index(jewel),
        "radiusLabel": radius_label(jewel),
        "conqueror": conqueror_of(jewel, !read.is_poe2()),
        "radiusKeystones": (!keystones.is_empty()).then_some(keystones),
    })
}

fn conqueror_of(jewel: &Item, poe1: bool) -> Option<&'static str> {
    jewel.all_mod_lines().find_map(|line| {
        let name = line.text.split_whitespace().next_back()?.to_ascii_lowercase();
        Some(match name.as_str() {
            "xibaqua" | "zerphi" | "ahuana" | "doryani" => "vaal",
            "kaom" | "rakiata" | "kiloava" | "akoya" => "karui",
            "deshret" | "balbala" | "asenath" | "nasima" => "maraketh",
            "venarius" | "maxarius" | "dominus" | "avarius" => "templar",
            "cadiro" | "victario" | "chitus" | "caspiro" => "eternal",
            "vorana" | "medved" | "olroth" | "uhtred" => "kalguur",
            "tecrod" if poe1 => "abyss_murderous",
            "ulaman" if poe1 => "abyss_searching",
            "kurgal" if poe1 => "abyss_hypnotic",
            "amanamu" if poe1 => "abyss_ghastly",
            "zorath" if poe1 => "abyss_special",
            "amanamu" | "kulemak" | "kurgal" | "tecrod" | "ulaman" => "abyss",
            _ => return None,
        })
    })
}

/// Which item allocates a passive, and in which slot it is.
fn granted_rows(read: &Read, on: &ShownTree) -> Result<Vec<Value>> {
    let set = read.build.active_item_set_ref();
    let worn = WORN_ORDER.iter().filter_map(|&slot| Some((Some(slot), read.build.items.get(set?.slots.get(slot)?)?)));
    let sources: Vec<(Option<&str>, &Item)> = worn.chain(read.build.socketed_jewels().into_iter().map(|(_, jewel)| (None, jewel))).collect();
    let rows = read.granted_passives(on.tree)?.into_iter().map(|id| {
        let node = on.tree.node_by_id(id);
        let grants = |line: &str| {
            let name = line.trim().strip_prefix("Allocates ").map(|name| name.split(" if you have").next().unwrap_or(name));
            let sinister = |name: &str| node.is_some_and(|own| own.kind == NodeKind::Socket) && name.to_ascii_lowercase().contains("sinister jewel socket");
            name.is_some_and(|name| node.is_some_and(|node| node.name.eq_ignore_ascii_case(name)) || sinister(name))
        };
        let source = sources.iter().find(|(_, item)| item.all_mod_lines().any(|line| grants(&line.text)));
        json!({
            "id": id,
            "source": source.map(|(_, item)| names_of(item).1.map_or_else(|| item.name.clone(), str::to_string)),
            "rarity": source.map(|(_, item)| rarity_of(item)),
            "slot": source.and_then(|(slot, _)| *slot),
        })
    });
    Ok(rows.collect())
}

fn get_tree_state(read: &Read) -> Result<Value> {
    let on = read.shown_tree()?;
    let (spec, poe2) = (on.spec, read.is_poe2());
    let (mut overrides, mut unread) = (Map::new(), Map::new());
    let (mut hidden, mut sockets) = (Vec::new(), Vec::new());
    let mut ids: Vec<NodeId> = on.ids().collect();
    ids.sort_unstable();
    for &id in &ids {
        let Some(node) = on.node(id) else { continue };
        let lines = on.unread_in(read, &node);
        if !lines.is_empty() {
            unread.insert(id.to_string(), json!(lines));
        }
        if on.is_hidden(id) {
            hidden.push(id);
        }
        let own = on.words.nodes.get(&id);
        let chosen_mastery = node.kind == NodeType::Mastery && on.taken.contains(&id) && spec.mastery_effects.contains_key(&id);
        let differs = own.is_some_and(|own| own.is_switchable || node.conquered || node.overridden || own.name != node.name);
        if chosen_mastery || differs {
            overrides.insert(id.to_string(), override_of(&on, &node));
        }
        if node.kind == NodeType::Socket {
            let jewel = spec.jewel_sockets.get(&id).and_then(|item| read.build.items.get(item));
            sockets.extend(jewel.map(|jewel| socket_row(read, &on, id, jewel)));
        }
    }
    let mut allocated: Vec<NodeId> = on.taken.iter().copied().filter(|id| ids.binary_search(id).is_ok()).collect();
    allocated.sort_unstable();
    let in_set = |set: usize| {
        let mut own: Vec<NodeId> = if poe2 { spec.weapon_set_nodes[set].iter().copied().collect() } else { Vec::new() };
        own.sort_unstable();
        own
    };
    let coins: Vec<Value> = if poe2 {
        let shown = read.has_flag("EnableProsperosCoins")?;
        let slots = ["Prospero's Coin 1", "Prospero's Coin 2"].iter().map(|&slot| {
            let item = read.build.active_item_set_ref().and_then(|set| read.build.items.get(set.slots.get(slot)?));
            json!({ "slot": slot, "shown": shown, "itemId": item.map_or(0, |own| own.id), "name": item.map(|own| names_of(own).0), "rarity": item.map(rarity_of) })
        });
        slots.collect()
    } else {
        Vec::new()
    };
    let grown = on.clusters.iter().flat_map(|own| &own.nodes).map(|node| {
        json!({
            "id": node.shown.id,
            "name": node.shown.name,
            "type": node.shown.kind.name(),
            "stats": node.shown.lines,
            "x": node.at.0,
            "y": node.at.1,
            "icon": node.shown.icon,
            "links": node.links,
            "expansion": node.is_socket,
            "allocated": on.taken.contains(&node.shown.id),
        })
    });
    let groups = on.clusters.iter().map(|own| json!({ "x": own.centre.0, "y": own.centre.1, "orbits": own.orbits }));
    let points = read.points_used(spec)?;
    let extra = read.extra_points()?;
    let quests = read.quest_points(&extra, i64::from(read.build.level.max(1)));
    let level = read.build.level.max(1);
    let from_levels = f64::from(level - 1);
    let (class, ascendancy) = read.class_names(spec)?;
    let sets: i64 = points.weapon_sets.iter().map(|&own| i64::from(own)).sum();
    Ok(json!({
        "hasPath": read.has_path(read.build.active_spec),
        "treeVersion": read.version_of(spec),
        "classId": spec.class_id,
        "className": class,
        "ascendClassId": spec.ascend_class_id,
        "ascendClassName": ascendancy,
        "allocatedNodeCount": allocated.len(),
        "allocatedNodes": allocated,
        "grantedNodes": granted_rows(read, &on)?,
        "unsupported": unread,
        "weaponSet1Nodes": in_set(0),
        "weaponSet2Nodes": in_set(1),
        "weaponSet3Nodes": in_set(2),
        "weaponSetCount": read.weapon_set_count(&points)?,
        "pointsUsed": points.used,
        "passivePointsSpent": points.spent(),
        "mainTreePointsUsed": i64::from(points.used) - sets,
        "ascendancyPointsUsed": points.ascendancy,
        "secondaryAscendancyPointsUsed": points.secondary,
        "jewelSocketsUsed": points.sockets,
        "weaponSet1PointsUsed": points.weapon_sets[0],
        "weaponSet2PointsUsed": points.weapon_sets[1],
        "weaponSet3PointsUsed": points.weapon_sets[2],
        "weaponSetPointsAvailablePerSet": if poe2 { super::build_info::POE2_WEAPON_SET_POINTS + extra.to_weapon_sets } else { 0.0 },
        "characterLevel": level,
        "pointsFromLevels": from_levels,
        "questPointsMin": quests.low,
        "questPointsMax": quests.high,
        "extraPoints": extra.always,
        "pointsAvailableMin": from_levels + quests.low + quests.extra_low,
        "pointsAvailableMax": from_levels + quests.high + quests.extra_high,
        "ascendancyPointsAvailable": 8,
        "overrides": overrides,
        "hiddenNodes": hidden,
        "sockets": sockets,
        "keystoneRadii": keystone_radii(&on),
        "coins": coins,
        "dynamicNodes": grown.collect::<Vec<_>>(),
        "dynamicGroups": groups.collect::<Vec<_>>(),
        "rev": read.session.rev,
    }))
}

/// The radii around allocated keystones in which passives need no path.
fn keystone_radii(on: &ShownTree) -> Vec<u32> {
    let lines = on.taken.iter().filter_map(|&id| on.tree.node_by_id(id)).filter(|node| node.ascendancy.is_some()).flat_map(|node| &node.stats);
    lines
        .filter_map(|line| line.split_once("Non-Keystone Passive Skills in ")?.1.split_once(" Radius of allocated Keystone").map(|(size, _)| size.to_ascii_lowercase()))
        .filter_map(|size| ["small", "medium", "large", "very large"].iter().position(|own| *own == size).map(|at| at as u32 + 1))
        .collect()
}
