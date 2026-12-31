use std::collections::BTreeSet;

use redux_core::{Item, ItemRarity, NodeId, PassiveTree, Result};

use super::Read;

/// The sockets a unique opens on the PoE2 tree, in the order it opens them.
pub(super) const VOICES_SOCKETS: [NodeId; 5] = [62152, 26178, 23960, 39087, 3367];

const RINGS: [(&str, u32, u32); 8] = [
    ("very small", 5, 0),
    ("small", 6, 6),
    ("medium-small", 7, 0),
    ("medium", 8, 7),
    ("medium-large", 9, 0),
    ("large", 10, 8),
    ("very large", 11, 9),
    ("massive", 12, 10),
];

/// The name of an item as PoB writes it, and its title when it has one.
pub(super) fn names_of(item: &Item) -> (String, Option<&str>) {
    let titled = matches!(item.rarity, ItemRarity::Rare | ItemRarity::Unique | ItemRarity::Relic);
    if titled && item.name != item.base_name {
        (format!("{}, {}", item.name, item.base_name.split(" (").next().unwrap_or_default()), Some(&item.name))
    } else {
        (item.name.clone(), None)
    }
}

pub(super) fn radius_label(item: &Item) -> Option<&str> {
    let label = item.radius.as_deref()?;
    let end = label.find(|c: char| !c.is_ascii_alphabetic() && c != ' ').unwrap_or(label.len());
    Some(&label[..end])
}

/// The keystones whose surroundings a jewel affects in place of its own.
pub(super) fn keystones_named(item: &Item) -> Vec<String> {
    let text = item.all_mod_lines().map(|line| line.text.trim()).collect::<Vec<_>>().join(" ");
    let named = |start: &str| {
        let at = text.to_ascii_lowercase().find(start)? + start.len();
        text[at..].split_once(" can be Allocated").map(|(name, _)| name.to_string())
    };
    named("passives in radius of ").or_else(|| named("passive skills in radius of ")).into_iter().collect()
}

pub(super) fn rarity_of(item: &Item) -> &'static str {
    match item.rarity {
        ItemRarity::Normal => "NORMAL",
        ItemRarity::Magic => "MAGIC",
        ItemRarity::Rare => "RARE",
        ItemRarity::Unique => "UNIQUE",
        ItemRarity::Relic => "RELIC",
    }
}

impl<'a> Read<'a> {
    /// The base of an item, which the name of a magic item has more words around.
    pub(super) fn base_of<'i>(&self, item: &'i Item) -> &'i str
    where
        'a: 'i,
    {
        self.engine.bases().for_item(item).map_or(&item.base_name, |base| &base.name)
    }

    /// The place of a jewel's radius in the list of radii, counted from 1.
    pub(super) fn radius_index(&self, item: &Item) -> Option<u32> {
        let lines = || item.all_mod_lines().map(|line| line.text.trim().to_ascii_lowercase());
        let poe2 = self.is_poe2();
        let label = radius_label(item)?;
        let by_ring = || {
            lines().find_map(|line| {
                let ring = line.split_once("affects passives in ")?.1.strip_suffix(" ring")?.to_string();
                RINGS.iter().find(|(name, ..)| *name == ring).map(|&(_, new, old)| if poe2 { new } else { old })
            })
        };
        let size = |label: &str| ["Small", "Medium", "Large", "Very Large", "Massive"].iter().position(|own| *own == label).map(|at| at as u32 + 1);
        let upgraded = lines().find_map(|line| {
            let to = line.strip_prefix("upgrades radius to ")?.to_string();
            ["medium", "large", "very large"].iter().position(|own| *own == to).map(|at| at as u32 + 2)
        });
        let index = upgraded.filter(|_| poe2).or_else(|| if label.starts_with("Variable") { by_ring() } else { size(label) })?;
        let grows = poe2 && item.base_name.contains("Time-Lost") && !item.rarity.is_unique() && index <= 4;
        Some(if grows && self.time_lost_radius() >= 40.0 { index + 12 } else { index })
    }

    pub(super) fn time_lost_radius(&self) -> f64 {
        let Some(spec) = self.build.active_spec_ref() else { return 0.0 };
        let tree = self.engine.tree_for_build(self.build);
        let nodes = super::build_info::taken(spec).into_iter().filter_map(|id| tree.node_by_id(id)).filter(|node| node.ascendancy.is_some());
        let own = nodes.flat_map(|node| &node.stats).filter_map(|line| {
            line.strip_prefix("Non-Unique Time-Lost Jewels have ")?.split_once("% increased radius")?.0.parse::<f64>().ok()
        });
        own.sum()
    }

    /// The jewel sockets of the tree that worn items and jewels open.
    pub(super) fn granted_sockets(&self, tree: &PassiveTree) -> Vec<NodeId> {
        if !self.is_poe2() {
            return Vec::new();
        }
        let granted = self.granting_lines();
        let sockets = |name: &str| {
            let counted = name.split_once(' ').filter(|(_, rest)| rest.to_ascii_lowercase().starts_with("sinister jewel socket"));
            if let Some((count, _)) = counted {
                return VOICES_SOCKETS.iter().take(count.parse().unwrap_or(0)).copied().collect::<Vec<_>>();
            }
            let named = |node: &&redux_core::Node| node.kind == redux_core::NodeKind::Socket && node.name.eq_ignore_ascii_case(name);
            tree.nodes().iter().find(named).map(|node| node.id).into_iter().collect()
        };
        granted.iter().flat_map(|name| sockets(name)).collect()
    }

    /// What worn items, socketed jewels and custom modifiers say they allocate.
    fn granting_lines(&self) -> Vec<String> {
        let build = self.build;
        let worn = build.equipped_items().into_iter().map(|(_, item)| item).chain(build.active_jewels().into_iter().map(|(_, item)| item));
        let own = worn.flat_map(Item::all_mod_lines).map(|line| line.text.as_str());
        let custom = build.active_config_set_ref().into_iter().flat_map(|set| &set.custom_mods).filter(|block| block.enabled).flat_map(|block| block.text.lines());
        own.chain(custom).filter_map(|line| line.trim().strip_prefix("Allocates ")).filter(|name| !name.contains(" if you have the matching modifier")).map(str::to_string).collect()
    }

    /// Passives that count without being allocated.
    pub(super) fn granted_passives(&self, tree: &PassiveTree) -> Result<BTreeSet<NodeId>> {
        let named = |name: &String| {
            tree.notable_by_name(name).or_else(|| if self.is_poe2() { tree.keystone_by_name(name) } else { tree.ascendancy_notable_by_name(name) }).map(|node| node.id)
        };
        let mut out: BTreeSet<NodeId> = self.granting_lines().iter().filter_map(named).collect();
        out.extend(self.granted_sockets(tree));
        out.extend(redux_calc::forbidden_notable(self.build, tree).map(|node| node.id));
        Ok(out)
    }
}
