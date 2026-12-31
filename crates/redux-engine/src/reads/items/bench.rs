use std::collections::{BTreeMap, BTreeSet};

use redux_core::{Build, NodeId, NodeKind, Result};
use redux_items::bench::{Bench, Facts, Passive, WeaponRules};
use redux_items::data::ItemData;
use redux_items::item::Item;
use redux_items::load::{SavedItem, SavedPart};

use super::super::jewels::VOICES_SOCKETS;
use super::super::nodes::{Shown, ShownTree};
use super::super::tree_words::NodeType;
use super::super::Read;
use super::numbers::Numbers;
use super::slots::{slots, Open};

const VARIANTS: [&str; 5] = ["variantAlt", "variantAlt2", "variantAlt3", "variantAlt4", "variantAlt5"];
const ATTRIBUTES: [(&str, &str); 3] = [("Str", "strength"), ("Dex", "dexterity"), ("Int", "intelligence")];

/// An item as the build file holds it.
pub(in super::super) fn saved(item: &redux_core::Item) -> SavedItem {
    let chosen = |name: &str| item.unread.attrs.iter().find(|(own, _)| own == name).and_then(|(_, value)| value.parse().ok());
    let mut ranges: Vec<_> = item.mod_ranges.iter().map(|(line, range)| (*line as usize, *range)).collect();
    ranges.sort_unstable_by_key(|(line, _)| *line);
    let text = std::iter::once(SavedPart::Text(item.raw.trim().to_string()));
    SavedItem {
        id: Some(i64::from(item.id)),
        variant: chosen("variant"),
        alternates: VARIANTS.map(chosen),
        parts: text.chain(ranges.into_iter().map(|(line, range)| SavedPart::Range { line, range })).collect(),
    }
}

pub(super) fn items_of(build: &Build, data: &ItemData) -> BTreeMap<i64, Item> {
    build.items.values().filter_map(|item| Some((i64::from(item.id), Item::load(data, &saved(item))?))).collect()
}

fn shown_lines(node: &Shown) -> Vec<String> {
    let named = node.lines.is_empty() && node.kind == NodeType::Socket;
    if named { vec![node.name.clone()] } else { node.lines.clone() }
}

/// The lines of the passives that an item can grant, by name.
fn passive_stats(tree: &ShownTree) -> BTreeMap<String, Vec<String>> {
    let mut out = BTreeMap::new();
    for node in tree.tree.nodes() {
        let name = node.name.to_ascii_lowercase();
        let own = match node.kind {
            _ if node.contains_jewel_socket => Some(node),
            NodeKind::Notable => tree.tree.notable_by_name(&name),
            NodeKind::Keystone => tree.tree.keystone_by_name(&name),
            NodeKind::Socket => Some(node),
            _ => None,
        };
        let Some(own) = own.filter(|own| own.id == node.id) else { continue };
        let plain = || Some(tree.words.plain(own.id, tree.words.nodes.get(&own.id)?, true));
        if let Some(shown) = tree.node(own.id).or_else(plain) {
            out.insert(name, shown_lines(&shown));
        }
    }
    for (_, own) in tree.changed.conquered.iter().filter(|(id, _)| id.contains("_keystone_")) {
        out.entry(own.name.to_ascii_lowercase()).or_insert_with(|| own.lines.clone());
    }
    out
}

fn cluster_passives(tree: &ShownTree) -> BTreeMap<String, Passive> {
    let loose = tree.words.nodes.iter().filter(|(_, node)| node.group.is_none() && matches!(node.kind, NodeType::Notable | NodeType::Keystone));
    loose.map(|(id, node)| (node.name.clone(), Passive { name: node.name.clone(), stats: tree.words.plain(*id, node, false).lines, ..Passive::default() })).collect()
}

/// Strength, dexterity and intelligence on the passives that a jewel reads.
fn attributes_near(tree: &ShownTree, data: &ItemData, item: &Item, socket: NodeId) -> Option<[f64; 3]> {
    let ring = data.rest.get("jewelRadius").items().get(item.jewel_radius_index?.checked_sub(1)?)?;
    let (inner, outer) = (ring.get("innerSquared").as_num()?, ring.get("outerSquared").as_num()?);
    let lines = item.implicit_lines.iter().chain(&item.explicit_lines).filter(|line| item.line_active(data.is_poe2(), line));
    let reader = lines.filter_map(|line| {
        let kind = line.parsed.as_ref()?.mods.as_ref()?.iter().find(|m| &*m.name == "JewelFunc")?.value.get("type").as_str()?.to_string();
        Some((kind, line.line.to_ascii_lowercase()))
    });
    let (kind, text) = reader.last().unwrap_or_else(|| ("Self".into(), String::new()));
    let reads = |name: &str| text.is_empty() || kind != "Other" && text.contains("radius") && text.contains(name);
    let mut out = [0.0; 3];
    for node in tree.tree.nodes().iter().filter(|node| node.id != socket && node.ascendancy.is_none()) {
        let near = tree.tree.node_distance(node.id, socket).is_some_and(|apart| (inner..=outer).contains(&(apart * apart)));
        let taken = tree.taken.contains(&node.id);
        if !near || kind == "Self" && !taken || kind == "SelfUnalloc" && taken {
            continue;
        }
        let Some(shown) = tree.node(node.id).filter(|shown| !shown.lists_choices) else { continue };
        for line in shown.lines.iter().map(|line| line.to_ascii_lowercase()) {
            let Some((value, what)) = line.strip_prefix('+').and_then(|line| line.split_once(" to ")) else { continue };
            let Ok(value) = value.parse::<f64>() else { continue };
            for (total, (_, name)) in out.iter_mut().zip(ATTRIBUTES) {
                if reads(name) && (what == "all attributes" || what.split([' ', ',']).any(|word| word == name)) {
                    *total += value;
                }
            }
        }
    }
    Some(out)
}

fn squire_set(build: &Build) -> Option<u32> {
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let gem = groups.iter().flat_map(|group| &group.gems).find(|gem| gem.skill_id == "SquireCompanionPlayer")?;
    gem.skill_minion_item_set.or_else(|| build.item_sets.first().map(|set| set.id))
}

/// What the item commands read of the open build.
pub(super) fn bench(read: &Read, build: &Build, data: &ItemData, numbers: &Numbers) -> Result<Bench> {
    let tree = read.shown_tree()?;
    let poe2 = read.is_poe2();
    let set = build.active_item_set_ref();
    let items = items_of(build, data);
    let weapon_set = set.map_or(1, |set| set.weapon_set);
    let coins = tree.spec.allocated.iter().filter_map(|id| tree.tree.node_by_id(*id)).any(|node| node.stats.iter().any(|line| line.trim().eq_ignore_ascii_case("You can equip up to 2 Prospero's Coins")));
    let open = Open { weapon_set, charms: numbers.view.base.charm_slots(), third_ring: numbers.flag("AdditionalRingSlot"), coins };
    let slots = slots(read, build, &items, &tree.taken, &open);
    let mut nodes: Vec<_> = tree.words.nodes.iter().collect();
    nodes.sort_unstable_by_key(|(id, _)| **id);
    let anoints = nodes.iter().filter(|(_, node)| !node.recipe.is_empty()).map(|(id, node)| Passive {
        id: **id,
        name: node.name.clone(),
        stats: tree.words.plain(**id, node, poe2).lines,
        recipe: node.recipe.clone(),
    });
    let mut facts = Facts {
        used_weapon_set: poe2.then(|| read.settled().active_weapon_set()),
        stonefist: numbers.flag("WayOfTheStonefist"),
        time_lost_radius: read.time_lost_radius() + 0.0,
        ..Facts::default()
    };
    if numbers.flag("OmniscienceRequirements") {
        facts.omniscience = Some((numbers.increased("OmniAttributeRequirements"), numbers.stat("Omni")));
    }
    for tag in data.rest.get("affinities").entries().filter_map(|(_, own)| own.get("tag").as_str()) {
        let count = read.engine.stat_id(&format!("AffinityItem{tag}")).map_or(0.0, |stat| numbers.view.base.ctx.stat_value(stat));
        facts.affinity_items.insert(tag.to_string(), count);
    }
    for slot in &slots {
        let Some(item) = items.get(&slot.item) else { continue };
        if let Some(node) = slot.node_id.filter(|_| !slot.socket.is_some_and(|own| own.sinister)) {
            if item.jewel_radius_index.is_some() {
                facts.radius_attributes.insert((slot.item, node), attributes_near(&tree, data, item, node).unwrap_or_default());
            }
        }
        if slot.name.starts_with("Charm ") {
            let name = if item.is_unique() { item.title.clone() } else { item.base_name.clone() };
            facts.charm_empowerments.extend(name);
        }
    }
    facts.charm_empowerments.sort_unstable();
    facts.charm_empowerments.dedup();
    for node in tree.tree.nodes().iter().filter(|node| node.contains_jewel_socket) {
        let effect = node.stats.iter().filter_map(|line| line.split_once("% increased ")).filter(|(_, what)| what.to_ascii_lowercase().contains("effect of") && what.to_ascii_lowercase().contains("jewel"));
        facts.socket_effect.insert(node.id, effect.filter_map(|(value, _)| value.trim().parse::<f64>().ok()).sum());
    }
    let sockets_open = poe2 && numbers.flag("SocketRunesOnCharacter");
    let worn_runes: BTreeMap<&str, &str> = set.into_iter().flat_map(|set| &set.body_runes).map(|(slot, rune)| (slot.as_str(), rune.as_str())).collect();
    let points = read.points_used(tree.spec)?;
    let others: Vec<_> = build.item_sets.iter().filter(|own| set.is_none_or(|set| set.id != own.id)).collect();
    let squire = squire_set(build).filter(|_| poe2);
    Ok(Bench {
        order: build.item_order.iter().map(|id| i64::from(*id)).filter(|id| items.contains_key(id)).collect(),
        item_set: set.map_or(1, |set| i64::from(set.id)),
        weapon_set,
        weapon_set_count: read.weapon_set_count(&points)?,
        slots,
        other_sets: others.iter().map(|own| own.slots.iter().filter(|(_, id)| **id != 0).map(|(slot, id)| (slot.clone(), i64::from(*id))).collect()).collect(),
        squire_set: others.iter().position(|own| Some(own.id) == squire),
        level: f64::from(build.level),
        class: read.class_names(tree.spec)?.0.unwrap_or_default(),
        attributes: Some(ATTRIBUTES.map(|(name, _)| numbers.stat(name))),
        weapon_rules: WeaponRules {
            giants_blood: numbers.flag("GiantsBlood"),
            instruments_of_power: numbers.flag("InstrumentsOfPower"),
            lord_of_the_wilds: numbers.flag("LordOfTheWilds"),
            arcane_archery: numbers.flag("ArcaneArchery"),
        },
        anoints: anoints.collect(),
        node_names: nodes.iter().map(|(id, node)| (**id, node.name.clone())).collect(),
        cluster_passives: cluster_passives(&tree),
        passive_stats: passive_stats(&tree),
        sinister_sockets: if poe2 { VOICES_SOCKETS.iter().filter_map(|id| tree.node(*id)).map(|node| shown_lines(&node)).collect() } else { Vec::new() },
        allocated: tree.taken.iter().copied().collect::<BTreeSet<_>>(),
        body_sockets: redux_items::bench::body_socket_names().filter(|_| sockets_open).map(|slot| (slot.to_string(), worn_runes.get(slot).unwrap_or(&"None").to_string())).collect(),
        facts,
        items,
    })
}
