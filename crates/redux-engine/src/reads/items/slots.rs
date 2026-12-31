use redux_core::{Build, Game, NodeId, NodeKind};
use redux_items::bench::{Slot, Socket};
use redux_items::item::Item;
use rustc_hash::FxHashSet;
use std::collections::BTreeMap;

use super::super::jewels::VOICES_SOCKETS;
use super::super::Read;

const POE1: [&str; 18] = [
    "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Ring 3", "Belt", "Graft 1", "Graft 2", "Flask 1",
    "Flask 2", "Flask 3", "Flask 4", "Flask 5",
];
const POE1_WICKERMAN: [&str; 4] = ["Head", "Body", "Arm", "Leg"];
const POE1_HOLDERS: [&str; 5] = ["Helmet", "Gloves", "Body Armour", "Boots", "Belt"];
const POE2: [&str; 25] = [
    "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Ring 3", "Belt", "Charm 1", "Charm 2", "Charm 3",
    "Charm 4", "Charm 5", "Charm 6", "Flask 1", "Flask 2", "Arm 1", "Arm 2", "Leg 1", "Leg 2", "Prospero's Coin 1", "Prospero's Coin 2",
];
const POE2_HOLDERS: [&str; 8] = ["Helmet", "Gloves", "Body Armour", "Boots", "Belt", "Ring 1", "Ring 2", "Ring 3"];

struct Names {
    out: Vec<Slot>,
    kind: &'static str,
}

impl Names {
    fn put(&mut self, name: String, label: String, weapon_set: Option<u32>) {
        self.out.push(Slot { name, label: Some(label), weapon_set, ..Slot::default() });
    }

    fn sockets(&mut self, holder: &str, weapon_set: Option<u32>) {
        let kind = self.kind;
        (1..=6).for_each(|at| self.put(format!("{holder} {kind} Socket {at}"), format!("{kind} #{at}"), weapon_set));
    }
}

fn worn_slots(game: Game) -> Vec<Slot> {
    let (names, holders, kind): (&[&str], &[&str], _) = if game == Game::Poe1 { (&POE1, &POE1_HOLDERS, "Abyssal") } else { (&POE2, &POE2_HOLDERS, "Jewel") };
    let sets: &[(&str, u32)] = if game == Game::Poe1 { &[("", 1), (" Swap", 2)] } else { &[("", 1), (" Swap", 2), (" Set 3", 3)] };
    let mut own = Names { out: Vec::new(), kind };
    for name in names {
        if name.starts_with("Weapon") {
            sets.iter().for_each(|(ending, set)| own.put(format!("{name}{ending}"), name.to_string(), Some(*set)));
            let mut order = sets.to_vec();
            if game == Game::Poe1 {
                order.reverse();
            }
            order.iter().for_each(|(ending, set)| own.sockets(&format!("{name}{ending}"), Some(*set)));
        } else {
            own.put(name.to_string(), name.to_string(), None);
            if holders.contains(name) {
                own.sockets(name, None);
            }
        }
    }
    if game == Game::Poe1 {
        POE1_WICKERMAN.iter().for_each(|name| own.put(name.to_string(), name.to_string(), None));
    }
    own.out
}

/// What decides whether a slot is on the Items tab.
pub(super) struct Open {
    pub weapon_set: u32,
    pub charms: usize,
    pub third_ring: bool,
    pub coins: bool,
}

/// Every slot of the Items tab in its order, with what each one holds.
pub(super) fn slots(read: &Read, build: &Build, items: &BTreeMap<i64, Item>, taken: &FxHashSet<NodeId>, open: &Open) -> Vec<Slot> {
    let (spec, set, tree) = (build.active_spec_ref(), build.active_item_set_ref(), read.engine.tree_for_build(build));
    let version = spec.and_then(|spec| spec.tree_version.as_deref()).unwrap_or_default();
    let held = |id: Option<&u32>| id.map(|id| i64::from(*id)).filter(|id| items.contains_key(id)).unwrap_or(0);
    let worn = |slot: &str| held(set.and_then(|set| set.slots.get(slot)));
    let mut out = worn_slots(read.game());
    for slot in &mut out {
        slot.item = worn(&slot.name);
        let holder = slot.name.split_once(" Jewel Socket ").or_else(|| slot.name.split_once(" Abyssal Socket "));
        slot.inactive = holder.is_some_and(|(holder, at)| {
            let count = items.get(&worn(holder)).map_or(0, |item| if read.is_poe2() { item.jewel_socket_count } else { item.abyssal_socket_count });
            at.parse::<usize>().is_ok_and(|at| at > count)
        });
        let own = slot.name.rsplit_once(' ').map_or(slot.name.as_str(), |(kind, _)| kind);
        let place = slot.name.rsplit_once(' ').and_then(|(_, at)| at.parse::<usize>().ok());
        slot.group = POE1_WICKERMAN.contains(&slot.name.as_str()).then(|| "wickerman".into());
        slot.shown = !slot.inactive
            && slot.weapon_set.is_none_or(|own| own == open.weapon_set)
            && (open.third_ring || !slot.name.starts_with("Ring 3"))
            && match own {
                "Charm" => place.is_none_or(|at| at <= 3 || at <= open.charms),
                "Graft" => version.contains("3_27"),
                "Prospero's Coin" => open.coins,
                _ => slot.group.is_none() || version.contains("3_30"),
            };
        slot.active = matches!(own, "Flask" | "Charm").then(|| set.and_then(|set| set.active_slots.get(&slot.name)).copied().unwrap_or(false));
    }
    let mut sockets: Vec<NodeId> = read.engine.tree().nodes().iter().filter(|node| node.kind == NodeKind::Socket && (read.is_poe2() || node.ascendancy.is_none()) || node.contains_jewel_socket).map(|node| node.id).collect();
    sockets.sort_unstable();
    let mut open_sockets = 0;
    for id in sockets {
        let is_open = taken.contains(&id);
        open_sockets += u32::from(is_open);
        out.push(Slot {
            name: format!("Jewel {id}"),
            label: Some(if is_open { format!("Socket #{open_sockets}") } else { "Socket".into() }),
            node_id: Some(id),
            socket: tree.node_by_id(id).map(|node| Socket {
                id,
                charm: node.name == "Charm Socket",
                sinister: read.is_poe2() && (VOICES_SOCKETS.contains(&id) || node.stats.iter().any(|line| line == "Sinister Jewel Socket")),
                contains_jewel: node.contains_jewel_socket,
                expansion: node.expansion_jewel.map(|own| own.size),
            }),
            inactive: !is_open,
            shown: is_open,
            item: held(spec.and_then(|spec| spec.jewel_sockets.get(&id))),
            ..Slot::default()
        });
    }
    out
}
