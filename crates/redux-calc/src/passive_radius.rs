use redux_core::{Allocation, Build, Game, Item, Node, NodeId, NodeKind, PassiveSpec, PassiveTree};
use redux_data::ItemBaseIndex;
use redux_mods::{ModParser, ModType, Modifier, StatId};
use rustc_hash::{FxHashMap, FxHashSet};
use std::borrow::Cow;

const DISTANCE_SCALE: f64 = 0.84;
const ANY_RADIUS_PREFIXES: [&str; 2] =
    ["Passive Skills in Radius also grant ", "Allocated Passive Skills in Radius also grant "];

fn radius_of(label: &str) -> Option<f64> {
    let units = match label.to_ascii_lowercase().as_str() {
        "small" => 1000.0,
        "medium" => 1150.0,
        "large" => 1300.0,
        "very large" => 1500.0,
        _ => return None,
    };
    Some(units * DISTANCE_SCALE)
}

fn ring_of(text: &str) -> Option<(f64, f64)> {
    let (inner, outer) = match between(text, "ffects Passives in ", " Ring")?.to_ascii_lowercase().as_str() {
        "very small" => (650.0, 950.0),
        "small" => (800.0, 1100.0),
        "medium-small" => (950.0, 1250.0),
        "medium" => (1100.0, 1400.0),
        "medium-large" => (1250.0, 1550.0),
        "large" => (1400.0, 1700.0),
        "very large" => (1650.0, 1950.0),
        "massive" => (1800.0, 2100.0),
        _ => return None,
    };
    Some((inner * DISTANCE_SCALE, outer * DISTANCE_SCALE))
}

fn joined_text(item: &Item) -> String {
    item.all_mod_lines().map(|line| line.text.trim()).collect::<Vec<_>>().join(" ")
}

fn between<'a>(text: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let from = text.find(start)? + start.len();
    let len = text[from..].find(end)?;
    Some(&text[from..from + len])
}

fn alternate_start(text: &str) -> Option<&str> {
    between(text, "llocate Passive Skills from the ", "'s starting point")
        .or_else(|| between(text, "llocate Passives from the ", "'s starting point"))
}

pub(crate) fn drop_groups_of_unworn_items(build: &mut Cow<Build>) {
    let (Some(set), Some(skill_set)) = (build.active_item_set_ref(), build.active_skill_set_ref()) else {
        return;
    };
    let socketed = build.active_spec_ref().map(|spec| &spec.jewel_sockets);
    let unworn = |group: &redux_core::SocketGroup| {
        let from_item = group.source.as_deref().and_then(|source| source.strip_prefix("Item:"));
        let id = from_item.and_then(|item| item.split(':').next()?.parse::<u32>().ok());
        id.is_some_and(|id| {
            !set.slots.values().any(|worn| *worn == id) && !socketed.is_some_and(|sockets| sockets.values().any(|own| *own == id))
        })
    };
    let kept: Vec<_> = skill_set.groups.iter().filter(|group| !unworn(group)).cloned().collect();
    if kept.len() == skill_set.groups.len() {
        return;
    }
    let id = skill_set.id;
    if let Some(set) = build.to_mut().skill_sets.iter_mut().find(|set| set.id == id) {
        set.groups = kept;
    }
}

pub(crate) fn has_third_ring(build: &Build, tree: &PassiveTree) -> bool {
    let (Some(spec), Some(set)) = (build.active_spec_ref(), build.active_item_set_ref()) else { return false };
    let mut worn = set.slots.values().chain(spec.jewel_sockets.values()).filter_map(|id| build.items.get(id));
    spec.allocated.iter().filter_map(|&id| tree.node_by_id(id)).any(|node| node.stats.iter().any(|line| line == "+1 Ring Slot"))
        || worn.any(|item| item.all_mod_lines().any(|line| line.text.contains("Unseen Hand") || line.text == "+1 Ring Slot"))
}

/// Takes off what an allocated passive says "Can't use", unless the player asked to keep it.
pub(crate) fn drop_items_the_tree_forbids(build: &mut Cow<Build>, tree: Option<&PassiveTree>) {
    let (Some(tree), Some(spec), Some(set)) = (tree, build.active_spec_ref(), build.active_item_set_ref()) else { return };
    let keeps_items = build.active_config_set_ref().and_then(|config| config.inputs.get("ignoreItemDisablers"));
    let keeps_items = matches!(keeps_items, Some(redux_core::ConfigValue::Bool(true)));
    let lines = || spec.allocated.iter().filter_map(|&id| tree.node_by_id(id)).flat_map(|node| &node.stats);
    let forbidden: Vec<&str> = lines()
        .filter(|_| !keeps_items)
        .filter_map(|line| match line.as_str() {
            "Can't use Amulets" => Some("Amulet"),
            "Can't use Belts" => Some("Belt"),
            _ => None,
        })
        .chain((!has_third_ring(build, tree)).then_some("Ring 3"))
        .filter(|slot| set.slots.contains_key(*slot))
        .collect();
    let id = set.id;
    if forbidden.is_empty() {
        return;
    }
    if let Some(set) = build.to_mut().item_sets.iter_mut().find(|set| set.id == id) {
        forbidden.iter().for_each(|slot| {
            set.slots.remove(*slot);
        });
    }
}

/// The build with the passives PoB would keep, and no later check, so a change to them counts even when nothing connects it.
pub fn with_settled_passives(build: &Build, tree: &PassiveTree, bases: &ItemBaseIndex) -> Build {
    let mut settled = without_orphans(build, Some(tree)).into_owned();
    let distances = settled.active_spec_ref().map(|spec| {
        let links = crate::env::cluster_links(&settled, tree, Some(bases));
        let taken = settled.active_jewels().into_iter();
        taken.map(|(socket, _)| (socket, spec.distance_to_class_start(tree, socket, &links))).collect()
    });
    settled.settled_distances = Some(distances.unwrap_or_default());
    settled
}

pub(crate) fn without_orphans<'a>(build: &'a Build, tree: Option<&PassiveTree>) -> Cow<'a, Build> {
    let mut pruned = Cow::Borrowed(build);
    if build.settled_distances.is_some() {
        return pruned;
    }
    let (Some(tree), Some(spec), Game::Poe2) = (tree, build.active_spec_ref(), build.game) else {
        return pruned;
    };
    let kept = supported_nodes(build, spec, tree);
    if spec.allocated.iter().all(|id| kept.contains(id) || tree.node_by_id(*id).is_none()) {
        return pruned;
    }
    let index = build.active_spec.saturating_sub(1);
    let index = if index < build.specs.len() { index } else { 0 };
    let spec = &mut pruned.to_mut().specs[index];
    let stays = |id: &NodeId| kept.contains(id) || tree.node_by_id(*id).is_none();
    spec.allocated.retain(stays);
    spec.weapon_set_nodes.iter_mut().for_each(|set| set.retain(stays));
    pruned
}

fn poe1_joined_nodes(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) -> FxHashSet<NodeId> {
    let Some(spec) = build.active_spec_ref() else { return FxHashSet::default() };
    let links = crate::env::cluster_links(build, tree, bases);
    let allocated = || spec.allocated.iter().filter_map(|&id| tree.node_by_id(id));
    let is_start = |node: &&Node| matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart);
    let no_class = !allocated().any(|node| node.kind == NodeKind::ClassStart);
    let starts = tree.nodes().iter().filter(is_start);
    let own = starts.filter(|node| node.kind == NodeKind::AscendancyStart || no_class || spec.allocated.contains(&node.id));
    let mut kept: FxHashSet<NodeId> = own.map(|node| node.id).collect();
    kept.extend(allocated().flat_map(|node| &node.stats).filter_map(|line| Some(tree.node(tree.class_start_by_name(alternate_start(line)?)?).id)));
    let mut queue: Vec<NodeId> = kept.iter().copied().collect();
    // The tree data also joins the sockets inside a cluster to each other. Only the socketed cluster joins them.
    let in_cluster = |node: &&Node| node.expansion_jewel.is_some_and(|own| own.parent.is_some());
    let leads_on = |node: &&Node| node.kind != NodeKind::Mastery && !in_cluster(node);
    while let Some(id) = queue.pop() {
        let around = tree.node_by_id(id).filter(leads_on).into_iter().flat_map(|node| node.neighbors.iter().map(|&index| tree.node(index)));
        let on_tree = around.filter(|node| !in_cluster(node)).map(|node| node.id);
        for next in on_tree.chain(links.get(&id).into_iter().flatten().copied()) {
            if spec.allocated.contains(&next) && kept.insert(next) {
                queue.push(next);
            }
        }
    }
    kept
}

/// The passives a PoE1 character keeps: joined to a start, or close to a jewel that needs no path.
pub(crate) fn poe1_supported_nodes(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) -> FxHashSet<NodeId> {
    let Some(spec) = build.active_spec_ref() else { return FxHashSet::default() };
    let mut kept = poe1_joined_nodes(build, tree, bases);
    let allocated = || spec.allocated.iter().filter_map(|&id| tree.node_by_id(id));
    // PoB keeps the passives of every such jewel, past the jewel's own limit too.
    let sockets = spec.jewel_sockets.iter().filter(|(socket, _)| spec.allocated.contains(socket));
    for zone in sockets.filter_map(|(&socket, id)| poe1_zone(socket, build.items.get(id)?, tree)) {
        kept.extend(allocated().filter(|node| zone.reaches(node, tree)).map(|node| node.id));
    }
    kept
}

/// Where passives need no route to the tree.
struct Zone {
    centres: Vec<NodeId>,
    inner: f64,
    outer: f64,
    only_keystones: bool,
}

impl Zone {
    fn reaches(&self, node: &Node, tree: &PassiveTree) -> bool {
        let near = |&centre: &NodeId| tree.node_distance(node.id, centre).is_some_and(|d| (self.inner..=self.outer).contains(&d));
        node.ascendancy.is_none() && (!self.only_keystones || node.kind == NodeKind::Keystone) && self.centres.iter().any(near)
    }
}

fn poe1_zone(socket: NodeId, jewel: &Item, tree: &PassiveTree) -> Option<Zone> {
    let text = joined_text(jewel).to_ascii_lowercase();
    let (before, _) = text.split_once(" can be allocated without being connected to your tree")?;
    let ring = between(&text, "ffects passives in ", " ring").and_then(poe1_ring_of);
    let (inner, outer) = ring.unwrap_or_else(|| (0.0, crate::env::poe1_radius(jewel.radius.as_deref())));
    let around = before.rsplit_once(" in radius of ").map(|(_, name)| name);
    let centres: Vec<NodeId> = match around {
        Some(name) => tree.nodes().iter().filter(|n| n.kind == NodeKind::Keystone && n.name.eq_ignore_ascii_case(name)).map(|n| n.id).collect(),
        None => vec![socket],
    };
    let only_keystones = before.ends_with("keystone passive skills in radius");
    Some(Zone { centres, inner, outer, only_keystones })
}

fn poe2_zone(socket: NodeId, jewel: &Item, tree: &PassiveTree) -> Option<Zone> {
    let text = joined_text(jewel);
    let circle = || jewel.radius.as_deref().and_then(radius_of).map(|radius| (0.0, radius));
    let (inner, outer) = ring_of(&text).or_else(circle)?;
    let centres = if let Some(name) = between(&text, "Passives in Radius of ", " can be Allocated") {
        let is_named = |n: &&Node| n.kind == NodeKind::Keystone && n.name.eq_ignore_ascii_case(name);
        tree.nodes().iter().filter(is_named).map(|n| n.id).collect()
    } else if text.contains("Passives in Radius can be Allocated without") {
        vec![socket]
    } else {
        return None;
    };
    Some(Zone { centres, inner, outer, only_keystones: false })
}

fn around_keystones(line: &str) -> Option<f64> {
    between(line, "Non-Keystone Passive Skills in ", " Radius of allocated Keystone").and_then(radius_of)
}

/// Passives that a jewel with a radius could change. It can name some that the jewel does not reach.
pub fn near_radius_jewels(build: &Build, tree: &PassiveTree) -> FxHashSet<NodeId> {
    const WIDEST: f64 = 2880.0;
    let mut out = FxHashSet::default();
    for (socket, jewel) in build.active_jewels() {
        let text = joined_text(jewel);
        if jewel.radius.is_none() && !text.contains("adius") && !text.contains(" Ring") {
            continue;
        }
        let keystones = tree.nodes().iter().filter(|node| node.kind == NodeKind::Keystone && text.contains(node.name.as_str()));
        for centre in std::iter::once(socket).chain(keystones.map(|node| node.id)) {
            let near = |node: &&Node| tree.node_distance(node.id, centre).is_none_or(|far| far <= WIDEST);
            out.extend(tree.nodes().iter().filter(near).map(|node| node.id));
        }
    }
    out
}

/// What the build says about routes on its tree.
pub fn allocation(build: &Build, tree: &PassiveTree, bases: Option<&ItemBaseIndex>) -> Option<Allocation> {
    let spec = build.active_spec_ref()?;
    let mut taken: FxHashMap<NodeId, u8> = spec.allocated.iter().map(|&id| (id, 0)).collect();
    for (set, mode) in spec.weapon_set_nodes.iter().zip(1..) {
        taken.extend(set.iter().map(|&id| (id, mode)));
    }
    let is_start = |id: &NodeId| tree.node_by_id(*id).is_some_and(|node| node.kind == NodeKind::ClassStart);
    if !taken.keys().any(is_start) {
        taken.extend(tree.class_start(spec.class_id).map(|start| (tree.node(start).id, 0)));
    }
    let nodes = || taken.keys().filter_map(|&id| tree.node_by_id(id));
    let jewels = build.active_jewels();
    let own = |start: &str| Some(tree.node(tree.class_start_by_name(start)?).id);
    let mut extra_starts: Vec<NodeId> = nodes().flat_map(|node| &node.stats).filter_map(|line| own(alternate_start(line)?)).collect();
    let mut leapt: FxHashSet<NodeId> = FxHashSet::default();
    let zone = |&(socket, jewel): &(NodeId, &Item)| match build.game {
        Game::Poe1 => poe1_zone(socket, jewel, tree),
        Game::Poe2 => poe2_zone(socket, jewel, tree),
    };
    let mut zones: Vec<Zone> = jewels.iter().filter_map(zone).collect();
    let mut links = FxHashMap::default();
    match build.game {
        Game::Poe1 => {
            links = crate::env::cluster_links(build, tree, bases);
            for (socket, jewel) in &jewels {
                if jewel.base_name == "Mycelium Core" {
                    link_growths(*socket, tree, &mut links);
                }
            }
        }
        Game::Poe2 => {
            extra_starts.extend(build.socketed_jewels().iter().filter_map(|(_, jewel)| own(alternate_start(&joined_text(jewel))?)));
            let lines = || nodes().filter(|node| node.ascendancy.is_some()).flat_map(|node| &node.stats);
            if let Some(outer) = lines().find_map(|line| around_keystones(line)) {
                let centres = nodes().filter(|node| node.kind == NodeKind::Keystone).map(|node| node.id).collect();
                let zone = Zone { centres, inner: 0.0, outer, only_keystones: false };
                let small = |node: &&Node| matches!(node.kind, NodeKind::Notable | NodeKind::Normal) && zone.reaches(node, tree) && !zone.centres.contains(&node.id);
                leapt.extend(tree.nodes().iter().filter(small).map(|node| node.id));
            }
        }
    }
    zones.retain(|zone| !zone.centres.is_empty());
    let leaps = |node: &&Node| {
        !matches!(node.kind, NodeKind::ClassStart | NodeKind::Socket | NodeKind::Mastery) && zones.iter().any(|zone| !zone.centres.contains(&node.id) && zone.reaches(node, tree))
    };
    if !zones.is_empty() {
        leapt.extend(tree.nodes().iter().filter(leaps).map(|node| node.id));
    }
    Some(Allocation { taken, leapt, extra_starts, picked_variants: spec.variant_overrides.clone(), links })
}

/// Joins the passives that a Putrid Seed grows from its socket.
fn link_growths(socket: NodeId, tree: &PassiveTree, links: &mut FxHashMap<NodeId, Vec<NodeId>>) {
    let next_to = |node: &Node| node.neighbors.iter().map(|&at| tree.node(at)).collect::<Vec<_>>();
    let Some(own) = tree.node_by_id(socket) else { return };
    let is_growth = |node: &&&Node| node.proxy_key.as_deref().is_some_and(|key| key.starts_with("Blightcore"));
    let Some(key) = next_to(own).iter().find(is_growth).and_then(|node| node.proxy_key.clone()) else { return };
    for node in tree.nodes().iter().filter(|node| node.proxy_key.as_deref() == Some(&key)) {
        for other in next_to(node) {
            if other.id == socket {
                links.entry(socket).or_default().push(node.id);
            }
            if other.id == socket || other.proxy_key.as_deref() == Some(&key) {
                links.entry(node.id).or_default().push(other.id);
            }
        }
    }
}

fn poe1_ring_of(size: &str) -> Option<(f64, f64)> {
    Some(match size {
        "small" => (960.0, 1320.0),
        "medium" => (1320.0, 1680.0),
        "large" => (1680.0, 2040.0),
        "very large" => (2040.0, 2400.0),
        "massive" => (2400.0, 2880.0),
        _ => return None,
    })
}

fn supported_nodes(build: &Build, spec: &PassiveSpec, tree: &PassiveTree) -> FxHashSet<NodeId> {
    let mut lost = FxHashSet::default();
    loop {
        let kept = supported_without(build, spec, tree, |id, keystone| keystone || !lost.contains(&id));
        let before = lost.len();
        lost.extend(build.socketed_jewels().into_iter().map(|(socket, _)| socket).filter(|socket| !kept.contains(socket)));
        if lost.len() == before {
            return kept;
        }
    }
}

/// The passives that go with this one: those that lose their route, or the jewel or keystone they are close to.
pub fn dependents(build: &Build, tree: &PassiveTree, id: NodeId) -> Vec<NodeId> {
    let Some(spec) = build.active_spec_ref().filter(|_| build.game == Game::Poe2) else { return Vec::new() };
    let held = |spec: &PassiveSpec| {
        let mut kept = FxHashSet::default();
        loop {
            let next = supported_without(build, spec, tree, |id, _| kept.contains(&id));
            if next.len() <= kept.len() {
                return kept;
            }
            kept = next;
        }
    };
    let before = held(spec);
    let mut without = spec.clone();
    without.allocated.remove(&id);
    let after = held(&without);
    before.into_iter().filter(|own| *own != id && spec.allocated.contains(own) && !after.contains(own)).collect()
}

/// `counts` says whether the jewel in a socket, or a keystone, holds the passives around it.
fn supported_without(build: &Build, spec: &PassiveSpec, tree: &PassiveTree, counts: impl Fn(NodeId, bool) -> bool) -> FxHashSet<NodeId> {
    let allocated = || spec.allocated.iter().filter_map(|&id| tree.node_by_id(id));
    let is_start = |node: &&Node| matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart);
    let mut starts: Vec<&Node> = allocated().filter(is_start).collect();
    if starts.is_empty() {
        starts = tree.nodes().iter().filter(is_start).collect();
    }
    let mut zones: Vec<Zone> = Vec::new();
    let mut alternate_starts = Vec::new();
    // PoB rebuilds the tree before it marks the jewels past their limit.
    for (socket, jewel) in build.socketed_jewels().into_iter().filter(|(socket, _)| counts(*socket, false)) {
        let text = joined_text(jewel);
        alternate_starts.extend(alternate_start(&text).and_then(|class| tree.class_start_by_name(class)));
        zones.extend(poe2_zone(socket, jewel, tree));
    }
    for line in allocated().flat_map(|node| &node.stats) {
        alternate_starts.extend(alternate_start(line).and_then(|class| tree.class_start_by_name(class)));
        if let Some(outer) = around_keystones(line) {
            // PoB keeps passives near any keystone, taken or not.
            let centres = tree.nodes().iter().filter(|n| n.kind == NodeKind::Keystone && counts(n.id, true)).map(|n| n.id).collect();
            zones.push(Zone { centres, inner: 0.0, outer, only_keystones: false });
        }
    }
    starts.extend(alternate_starts.into_iter().map(|index| tree.node(index)));

    let mut kept: FxHashSet<NodeId> = allocated()
        .filter(|node| node.is_free_allocate || zones.iter().any(|zone| zone.reaches(node, tree)))
        .map(|node| node.id)
        .collect();
    let set_only = |id: &NodeId| spec.weapon_set_nodes.iter().any(|set| set.contains(id));
    for set in std::iter::once(None).chain(spec.weapon_set_nodes.iter().map(Some)) {
        let in_set = |id: &NodeId| set.is_some_and(|set| set.contains(id));
        let is_other_set = |id: &NodeId| !in_set(id) && set_only(id);
        let mut reached: FxHashSet<NodeId> = starts.iter().map(|node| node.id).collect();
        let mut queue = starts.clone();
        while let Some(node) = queue.pop() {
            for next in node.neighbors.iter().map(|&index| tree.node(index)) {
                if spec.allocated.contains(&next.id) && !is_other_set(&next.id) && reached.insert(next.id) {
                    queue.push(next);
                }
            }
        }
        kept.extend(reached.into_iter().filter(|id| set.is_none() || in_set(id)));
    }
    kept
}

struct TimeLostJewel {
    socket: NodeId,
    radius: f64,
    small_effect: f64,
    notable_effect: f64,
    small: Vec<Modifier>,
    notable: Vec<Modifier>,
    attribute: Vec<Modifier>,
}

#[derive(Default)]
pub(crate) struct PassiveEffects {
    small_effect: f64,
    jewels: Vec<TimeLostJewel>,
    fine_bases: Vec<(StatId, i32)>,
}

impl PassiveEffects {
    pub(crate) fn new(build: &Build, tree: &PassiveTree, parser: &ModParser, small_effect: f64) -> Self {
        let mut effects = Self { small_effect, jewels: Vec::new(), fine_bases: fine_bases(parser) };
        let (Some(spec), Game::Poe2) = (build.active_spec_ref(), build.game) else {
            return effects;
        };
        let widened: f64 = spec
            .allocated
            .iter()
            .filter_map(|&id| tree.node_by_id(id))
            .flat_map(|node| &node.stats)
            .filter_map(|line| between(line, "Non-Unique Time-Lost Jewels have ", "% increased radius")?.parse::<f64>().ok())
            .sum();
        let active_jewels = build.active_jewels();
        for &(socket, jewel) in &active_jewels {
            if !jewel.base_name.contains("Time-Lost") {
                continue;
            }
            let upgraded = jewel.all_mod_lines().find_map(|line| line.text.trim().strip_prefix("Upgrades Radius to "));
            let label = upgraded.or(jewel.radius.as_deref());
            let Some(mut radius) = label.and_then(radius_of) else {
                continue;
            };
            if !jewel.rarity.is_unique() && widened >= 40.0 {
                radius *= 1.4;
            }
            let mut read = TimeLostJewel {
                socket,
                radius,
                small_effect: 0.0,
                notable_effect: 0.0,
                small: Vec::new(),
                notable: Vec::new(),
                attribute: Vec::new(),
            };
            for line in jewel.all_mod_lines().map(|line| line.text.trim()) {
                read.add_line(line, parser, 270_000 + jewel.id);
            }
            let scale = 1.0 + crate::env::corrupted_jewel_effect(build, Some(tree), &active_jewels, socket, jewel);
            if scale != 1.0 {
                for granted in [&mut read.small, &mut read.notable, &mut read.attribute].into_iter().flatten() {
                    let digits = effects.fine_bases.iter().find(|(stat, _)| granted.ty == ModType::Base && *stat == granted.stat).map(|&(_, digits)| digits);
                    granted.value = scaled(granted.value, scale, digits);
                }
            }
            effects.jewels.push(read);
        }
        effects
    }

    pub(crate) fn apply(&self, node: &Node, tree: &PassiveTree, mods: &mut Vec<Modifier>) {
        let is_attribute = node.name.eq_ignore_ascii_case("Attribute");
        let jewel = self.jewels.iter().find(|jewel| {
            jewel.socket != node.id
                && tree.node_distance(node.id, jewel.socket).is_some_and(|distance| distance <= jewel.radius)
        });
        let (granted, mut effect) = match (node.kind, jewel) {
            (NodeKind::Normal, Some(jewel)) if is_attribute => (jewel.attribute.as_slice(), 0.0),
            (NodeKind::Normal, _) if is_attribute => (&[][..], 0.0),
            (NodeKind::Normal, Some(jewel)) => (jewel.small.as_slice(), self.small_effect + jewel.small_effect),
            (NodeKind::Normal, None) => (&[][..], self.small_effect),
            (NodeKind::Notable, Some(jewel)) => (jewel.notable.as_slice(), jewel.notable_effect),
            _ => return,
        };
        mods.extend(granted.iter().cloned());
        if node.ascendancy.is_some() || node.is_free_allocate {
            effect = 0.0;
        }
        if effect != 0.0 {
            let numeric = |m: &&mut Modifier| matches!(m.ty, ModType::Base | ModType::Inc | ModType::More);
            mods.iter_mut().filter(numeric).for_each(|m| {
                let fine = self.fine_bases.iter().find(|(stat, _)| m.ty == ModType::Base && *stat == m.stat.minion_stat().unwrap_or(m.stat));
                m.value = scaled(m.value, 1.0 + effect / 100.0, fine.map(|(_, digits)| *digits));
            });
        }
    }
}

impl TimeLostJewel {
    fn add_line(&mut self, line: &str, parser: &ModParser, source: u32) {
        let effect = |suffix: &str| {
            let (value, direction) = line.strip_suffix(suffix)?.split_once("% ")?;
            let value: f64 = value.parse().ok()?;
            Some(if direction == "reduced" { -value } else { value })
        };
        if let Some(value) = effect(" Effect of Small Passive Skills in Radius") {
            self.small_effect += value;
        } else if let Some(value) = effect(" Effect of Notable Passive Skills in Radius") {
            self.notable_effect += value;
        } else if let Some(rest) = line.strip_prefix("Notable Passive Skills in Radius also grant ") {
            self.notable.extend(parser.parse_line(rest, source).mods);
        } else if let Some(rest) = line.strip_prefix("Small Passive Skills in Radius also grant ") {
            self.small.extend(parser.parse_line(rest, source).mods);
        } else if let Some(rest) = line.strip_prefix("Attribute Passive Skills in Radius also grant ") {
            self.attribute.extend(parser.parse_line(rest, source).mods);
        } else if let Some(rest) = ANY_RADIUS_PREFIXES.iter().find_map(|prefix| line.strip_prefix(prefix)) {
            let mods = parser.parse_line(rest, source).mods;
            self.small.extend(mods.iter().cloned());
            self.notable.extend(mods);
        }
    }
}

pub(crate) fn fine_bases(parser: &ModParser) -> Vec<(StatId, i32)> {
    let s = parser.stats;
    let leech = s.leech.iter().flat_map(|own| own.of_type.into_iter().chain([own.of_damage, own.of_elements]));
    let hundredths = [s.crit_chance, s.life_regen_pct, s.mana_regen_pct, s.es_regen_pct];
    let tenths = [s.life_regen, s.mana_regen, s.es_regen];
    hundredths.into_iter().chain(leech).map(|stat| (stat, 2)).chain(tenths.map(|stat| (stat, 1))).collect()
}

pub(crate) fn scaled(value: f64, scale: f64, digits: Option<i32>) -> f64 {
    match digits.or((value.fract() != 0.0).then_some(1)) {
        Some(digits) => {
            let power = 10f64.powi(digits);
            (value * scale * power).floor() / power
        }
        None => ((value * scale * 100.0).round() / 100.0).trunc(),
    }
}

/// The allocated passives that go when this one goes.
pub fn lost_without(build: &Build, tree: &PassiveTree, bases: &ItemBaseIndex, id: NodeId) -> std::collections::BTreeSet<NodeId> {
    let is_start = tree.node_by_id(id).is_some_and(|node| matches!(node.kind, NodeKind::ClassStart | NodeKind::AscendancyStart));
    let index = build.active_spec.saturating_sub(1);
    let index = if index < build.specs.len() { index } else { 0 };
    let Some(active) = build.specs.get(index).filter(|_| !is_start) else { return Default::default() };
    let mut without = build.clone();
    // PoB only looks at the normal tree and the weapon set of the passive itself.
    let own = active.weapon_set_nodes.iter().position(|set| set.contains(&id));
    let joined = |build: &Build| match (build.game, build.active_spec_ref()) {
        (Game::Poe2, Some(spec)) => supported_without(build, spec, tree, |_, keystone| keystone),
        _ => poe1_joined_nodes(build, tree, Some(bases)),
    };
    if active.weapon_set_nodes.iter().any(|set| !set.is_empty()) {
        let joined = joined(build);
        let spec = &mut without.specs[index];
        for (_, set) in active.weapon_set_nodes.iter().enumerate().filter(|(at, _)| Some(*at) != own) {
            spec.allocated.retain(|taken| !set.contains(taken) || !joined.contains(taken));
        }
        spec.weapon_set_nodes.iter_mut().for_each(|set| set.clear());
        spec.allocated.extend(own.into_iter().flat_map(|own| &active.weapon_set_nodes[own]));
    }
    let kept = |build: &Build| match (build.game, build.active_spec_ref()) {
        (Game::Poe1, _) => poe1_supported_nodes(build, tree, Some(bases)),
        (Game::Poe2, Some(spec)) => supported_nodes(build, spec, tree),
        (Game::Poe2, None) => FxHashSet::default(),
    };
    let before = kept(&without);
    without.specs[index].allocated.remove(&id);
    let taken = without.specs[index].allocated.clone();
    let after = loop {
        // A jewel never holds a socket without a way to it, so its passives go with that way.
        let joined = joined(&without);
        let spec = &mut without.specs[index];
        let sockets: Vec<NodeId> = spec.jewel_sockets.keys().copied().filter(|socket| spec.allocated.contains(socket) && !joined.contains(socket)).collect();
        if sockets.is_empty() {
            break kept(&without);
        }
        spec.allocated.retain(|taken| !sockets.contains(taken));
    };
    before.into_iter().filter(|own| !after.contains(own) && taken.contains(own)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn effect_scaling_follows_pob_precision() {
        assert_eq!(scaled(8.0, 1.25, None), 10.0);
        assert_eq!(scaled(15.0, 1.25, None), 18.0);
        assert_eq!(scaled(-10.0, 1.25, None), -12.0);
        assert_eq!(scaled(1.5, 1.25, None), 1.8);
    }

    #[test]
    fn radius_labels_use_the_tree_distance_scale() {
        assert_eq!(radius_of("Very Large"), Some(1260.0));
        assert_eq!(radius_of("Variable"), None);
    }

    #[test]
    fn alternate_starts_are_read_from_either_wording() {
        assert_eq!(alternate_start("Can Allocate Passives from the Warrior's starting point"), Some("Warrior"));
        assert_eq!(alternate_start("Can Allocate Passive Skills from the Shadow's starting point"), Some("Shadow"));
    }

    #[test]
    fn only_a_socketed_cluster_joins_the_sockets_inside_it() {
        let json = r#"{ "nodes": {
            "1": { "skill": 1, "name": "Start", "classStartIndex": 0, "x": 0, "y": 0, "out": ["2"] },
            "2": { "skill": 2, "name": "Path", "x": 0, "y": 100, "out": ["3"] },
            "3": { "skill": 3, "name": "Large", "isJewelSocket": true, "x": 0, "y": 200, "out": ["4"], "expansionJewel": { "size": 2, "index": 0, "proxy": "9" } },
            "4": { "skill": 4, "name": "Medium", "isJewelSocket": true, "x": 0, "y": 300, "out": [], "expansionJewel": { "size": 1, "index": 0, "proxy": "8", "parent": "3" } },
            "5": { "skill": 5, "name": "Alone", "x": 9000, "y": 0, "out": [] }
        } }"#;
        let tree = PassiveTree::from_json_str(json).unwrap();
        let mut build = Build::empty(redux_core::Game::Poe1);
        build.specs = vec![PassiveSpec { allocated: [1, 2, 3, 4, 5].into_iter().collect(), ..Default::default() }];
        build.active_spec = 1;
        let mut kept: Vec<_> = poe1_supported_nodes(&build, &tree, None).into_iter().collect();
        kept.sort_unstable();
        assert_eq!(kept, [1, 2, 3]);
    }

    #[test]
    fn massive_rings_reach_past_very_large_ones() {
        assert_eq!(crate::env::poe1_radius(Some("Very Large")), 2400.0);
        assert_eq!(crate::env::poe1_radius(Some("Massive")), 2880.0);
        assert_eq!(poe1_ring_of("massive"), Some((2400.0, 2880.0)));
    }
}
