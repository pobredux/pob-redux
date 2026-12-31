use std::cmp::Ordering;
use std::collections::VecDeque;

use rustc_hash::{FxHashMap, FxHashSet};

use crate::{NodeId, NodeKind, PassiveTree};

const FAR: u32 = 1000;

/// What decides the routes of a passive tree besides the tree itself.
#[derive(Clone, Debug, Default)]
pub struct Allocation {
    /// The allocated passives with their weapon set, 0 for the normal tree.
    pub taken: FxHashMap<NodeId, u8>,
    /// Passives a jewel or a passive lets the character allocate without a route.
    pub leapt: FxHashSet<NodeId>,
    pub extra_starts: Vec<NodeId>,
    pub picked_variants: FxHashMap<NodeId, u32>,
    /// Connections and passives that a jewel adds to the tree.
    pub links: FxHashMap<NodeId, Vec<NodeId>>,
}

struct Place<'a> {
    id: NodeId,
    ascendancy: Option<&'a str>,
    start: bool,
    mastery: bool,
    global: bool,
    open: bool,
    hidden: bool,
    alone: bool,
    leapt: bool,
    taken: Option<u8>,
    links: Vec<u32>,
}

impl Place<'_> {
    fn mode(&self) -> u8 {
        self.taken.unwrap_or(0)
    }

    fn joins(&self, mode: u8) -> bool {
        self.mode() == 0 || self.mode() == mode
    }
}

#[derive(Clone, Copy)]
struct Step {
    place: u32,
    before: Option<u32>,
}

#[derive(Clone, Copy, Default)]
struct Reach {
    cost: u32,
    step: Option<u32>,
    root: u32,
}

/// The shortest routes to every passive. Between equally short ones the lowest passive ids win, so only what is allocated decides.
pub struct Routes<'a> {
    places: Vec<Place<'a>>,
    steps: Vec<Step>,
    reached: Vec<Reach>,
}

impl<'a> Routes<'a> {
    pub fn new(tree: &'a PassiveTree, allocation: &Allocation) -> Self {
        let taken = |id: &NodeId| allocation.taken.contains_key(id);
        let leapt = |id: &NodeId| allocation.leapt.contains(id);
        let on_tree = |id: &NodeId| tree.node_by_id(*id).is_some_and(|node| node.is_placed && node.kind != NodeKind::OnlyImage && node.expansion_jewel.is_none_or(|own| own.parent.is_none()));
        let mut ids: Vec<NodeId> = tree.nodes().iter().map(|node| node.id).filter(on_tree).collect();
        ids.extend(allocation.links.keys().filter(|id| !on_tree(id)));
        ids.sort_unstable();
        let index: FxHashMap<NodeId, u32> = ids.iter().zip(0..).map(|(&id, at)| (id, at)).collect();
        let picked = |parent: NodeId| allocation.picked_variants.get(&parent).filter(|_| taken(&parent)).copied();
        let place = |&id: &NodeId| {
            let node = tree.node_by_id(id);
            let own = node.filter(|node| on_tree(&node.id)).into_iter().flat_map(|node| node.neighbors.iter().map(|&next| tree.node(next).id));
            let added = allocation.links.get(&id).into_iter().flatten().copied();
            let mut links: Vec<u32> = own.filter(on_tree).chain(added).filter_map(|next| index.get(&next).copied()).collect();
            links.sort_unstable();
            links.dedup();
            let kind = node.map_or(NodeKind::Normal, |node| node.kind);
            Place {
                id,
                ascendancy: node.and_then(|node| node.ascendancy.as_deref()),
                start: matches!(kind, NodeKind::ClassStart | NodeKind::AscendancyStart),
                mastery: kind == NodeKind::Mastery,
                global: matches!(kind, NodeKind::Keystone | NodeKind::Socket) || node.is_some_and(|node| node.contains_jewel_socket),
                open: node.is_none_or(|node| node.unlocked_by.iter().all(taken)),
                hidden: node.and_then(|node| node.variant_of).is_some_and(|(parent, effect)| effect.is_none() || effect != picked(parent)),
                alone: node.is_some_and(|node| node.is_free_allocate) && links.is_empty(),
                leapt: leapt(&id),
                taken: allocation.taken.get(&id).copied(),
                links,
            }
        };
        let places: Vec<Place<'a>> = ids.iter().map(place).collect();
        let mut extra: Vec<u32> = allocation.extra_starts.iter().filter_map(|id| index.get(id).copied()).collect();
        extra.sort_unstable();
        extra.dedup();
        let mut routes = Self { places, steps: Vec::new(), reached: Vec::new() };
        let joined = routes.joined(&extra);
        let unreached = |place: &Place| Reach { cost: if place.taken.is_some() && !place.leapt { 0 } else { FAR }, step: None, root: 0 };
        routes.reached = routes.places.iter().map(unreached).collect();
        for at in 0..routes.places.len() as u32 {
            if routes.place(at).alone && routes.place(at).taken.is_none() {
                routes.steps.push(Step { place: at, before: None });
                routes.reached[at as usize] = Reach { cost: 1, step: Some(routes.steps.len() as u32 - 1), root: at };
            }
        }
        let roots = (0..routes.places.len() as u32).filter(|&at| {
            let place = routes.place(at);
            place.taken.is_some() && (!place.leapt || joined[at as usize])
        });
        let roots: Vec<u32> = roots.collect();
        routes.spread(&roots);
        routes.spread(&extra);
        routes
    }

    fn place(&self, at: u32) -> &Place<'a> {
        &self.places[at as usize]
    }

    fn find(&self, id: NodeId) -> Option<u32> {
        self.places.binary_search_by_key(&id, |place| place.id).ok().map(|at| at as u32)
    }

    /// The passives next to this one that a route can go through. A class or ascendancy start is none of them.
    pub fn passable_from(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let links = self.find(id).map_or(&[][..], |at| &self.place(at).links);
        links.iter().map(|&at| self.place(at)).filter(|place| !place.start).map(|place| place.id)
    }

    pub fn next_to(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let links = self.find(id).map_or(&[][..], |at| &self.place(at).links);
        links.iter().map(|&at| self.place(at).id)
    }

    fn joined(&self, extra: &[u32]) -> Vec<bool> {
        let mut joined = vec![false; self.places.len()];
        if !self.places.iter().any(|place| place.leapt && place.taken.is_some()) {
            return joined;
        }
        for mode in 0..=3 {
            let own = (0..self.places.len() as u32).filter(|&at| self.place(at).start && self.place(at).taken.is_some());
            let mut queue: Vec<u32> = own.chain(extra.iter().copied()).collect();
            let mut seen = vec![false; self.places.len()];
            queue.iter().for_each(|&at| seen[at as usize] = true);
            while let Some(at) = queue.pop() {
                joined[at as usize] |= self.place(at).mode() == mode;
                if self.place(at).mastery {
                    continue;
                }
                for &next in &self.place(at).links {
                    if self.place(next).taken.is_some() && self.place(next).joins(mode) && !seen[next as usize] {
                        seen[next as usize] = true;
                        queue.push(next);
                    }
                }
            }
        }
        joined
    }

    fn spread(&mut self, roots: &[u32]) {
        for &root in roots {
            self.reached[root as usize] = Reach { cost: 0, step: None, root };
        }
        let mut queue: VecDeque<u32> = roots.iter().copied().collect();
        while let Some(at) = queue.pop_front() {
            let place = &self.places[at as usize];
            if !place.open || place.mastery {
                continue;
            }
            let from = self.reached[at as usize];
            let normal_root = self.place(from.root).mode() == 0;
            for &next in &place.links {
                let other = &self.places[next as usize];
                let cost = from.cost + u32::from(other.taken.is_none());
                let old = self.reached[next as usize];
                let known = old.step.is_some() || self.is_root(next, old);
                let shorter = match cost.cmp(&old.cost) {
                    Ordering::Less => true,
                    Ordering::Equal => normal_root && known && self.place(old.root).mode() != 0,
                    Ordering::Greater => false,
                };
                let same_side = place.ascendancy == other.ascendancy || from.cost == 0 && other.ascendancy.is_none();
                let joins = other.taken.is_none() || other.joins(place.mode());
                if !shorter || other.start || !joins || !same_side || !other.open || other.hidden {
                    continue;
                }
                self.steps.push(Step { place: next, before: from.step });
                self.reached[next as usize] = Reach { cost, step: Some(self.steps.len() as u32 - 1), root: from.root };
                if other.taken.is_some() {
                    queue.push_front(next);
                } else {
                    queue.push_back(next);
                }
            }
        }
    }

    fn is_root(&self, at: u32, reach: Reach) -> bool {
        reach.cost == 0 && reach.root == at
    }

    fn reach(&self, id: NodeId) -> Option<(u32, Reach)> {
        let at = self.find(id)?;
        let reach = self.reached[at as usize];
        (reach.step.is_some() || self.is_root(at, reach)).then_some((at, reach))
    }

    /// The points a passive takes, counting the passives on the way.
    pub fn cost(&self, id: NodeId) -> Option<u32> {
        self.reach(id).map(|(_, reach)| reach.cost)
    }

    /// The route to a passive, the passive itself first.
    pub fn path(&self, id: NodeId) -> Option<Vec<NodeId>> {
        self.reach(id).map(|(_, reach)| self.unwind(reach).into_iter().map(|at| self.place(at).id).collect())
    }

    fn unwind(&self, reach: Reach) -> Vec<u32> {
        let step = |at: Option<u32>| at.map(|at| self.steps[at as usize]);
        std::iter::successors(step(reach.step), |last| step(last.before)).map(|step| step.place).collect()
    }

    /// The passives that become part of the given weapon set (0 for the normal tree) when the player takes `id`.
    pub fn allocation(&self, id: NodeId, mode: u8) -> Option<Vec<NodeId>> {
        let (at, reach) = self.reach(id)?;
        let mut path = self.unwind(reach);
        let root = self.place(reach.root);
        let blocked = |path: &[u32]| path.iter().any(|&at| self.place(at).taken.is_none() && self.place(at).global);
        if self.place(at).leapt {
            path = vec![at];
        } else if mode > 0 && (root.mode() != 0 && root.mode() != mode || blocked(&path)) {
            path = self.set_path(at, mode, false, None)?;
        } else if mode == 0 && root.mode() != 0 {
            for step in self.set_path(reach.root, root.mode(), true, Some(reach.root)).unwrap_or_else(|| vec![reach.root]) {
                if !path.contains(&step) {
                    path.push(step);
                }
            }
        }
        Some(path.into_iter().map(|at| self.place(at).id).collect())
    }

    fn set_path(&self, target: u32, mode: u8, only_taken: bool, skipped: Option<u32>) -> Option<Vec<u32>> {
        if self.place(target).hidden {
            return None;
        }
        let from = if only_taken { 0 } else { mode };
        let is_root = |&at: &u32| Some(at) != skipped && self.place(at).taken.is_some() && self.place(at).joins(from);
        let mut queue: VecDeque<u32> = (0..self.places.len() as u32).filter(is_root).collect();
        let mut seen = vec![false; self.places.len()];
        queue.iter().for_each(|&at| seen[at as usize] = true);
        let mut before: Vec<Option<u32>> = vec![None; self.places.len()];
        while let Some(at) = queue.pop_front() {
            if at == target {
                return Some(std::iter::successors(Some(at), |&at| before[at as usize]).filter(|&at| before[at as usize].is_some()).collect());
            }
            let place = self.place(at);
            if !place.open || place.mastery {
                continue;
            }
            for &next in &place.links {
                let other = self.place(next);
                let free = other.taken.is_none();
                let usable = if only_taken { !free && other.joins(mode) } else { (free || other.joins(mode)) && !(mode > 0 && free && other.global) };
                let same_side = place.ascendancy == other.ascendancy || before[at as usize].is_none() && other.ascendancy.is_none();
                if usable && same_side && other.open && !other.hidden && !other.start && !seen[next as usize] {
                    seen[next as usize] = true;
                    before[next as usize] = Some(at);
                    queue.push_back(next);
                }
            }
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tree(edges: &[(NodeId, NodeId)], more: &[(NodeId, &str)]) -> PassiveTree {
        let mut ids: Vec<NodeId> = edges.iter().flat_map(|&(a, b)| [a, b]).chain(more.iter().map(|&(id, _)| id)).collect();
        ids.sort_unstable();
        ids.dedup();
        let nodes: Vec<String> = ids
            .iter()
            .map(|id| {
                let to: Vec<String> = edges.iter().filter(|(from, _)| from == id).map(|(_, to)| format!(r#"{{"id":{to}}}"#)).collect();
                let more: String = more.iter().filter(|(own, _)| own == id).map(|(_, text)| format!(", {text}")).collect();
                format!(r#""{id}": {{ "skill": {id}, "name": "N{id}", "group": 1, "connections": [{}] {more} }}"#, to.join(","))
            })
            .collect();
        PassiveTree::from_json_str(&format!(r#"{{ "groups": {{ "1": {{ "x": 0, "y": 0 }} }}, "nodes": {{ {} }} }}"#, nodes.join(","))).unwrap()
    }

    fn taken(nodes: &[(NodeId, u8)]) -> Allocation {
        Allocation { taken: nodes.iter().copied().collect(), ..Default::default() }
    }

    const START: &str = r#""classStartIndex": 0"#;

    #[test]
    fn a_tie_goes_to_the_lowest_ids_whatever_the_order_of_the_clicks() {
        let tree = tree(&[(1, 5), (5, 40), (40, 30), (1, 9), (9, 20), (20, 30), (5, 9)], &[(1, START)]);
        let orders: [&[(NodeId, u8)]; 3] = [&[(1, 0), (5, 0), (9, 0)], &[(9, 0), (5, 0), (1, 0)], &[(5, 0), (1, 0), (9, 0)]];
        for order in orders {
            let routes = Routes::new(&tree, &taken(order));
            assert_eq!(routes.path(30), Some(vec![30, 40]));
            assert_eq!(routes.cost(30), Some(2));
        }
        assert_eq!(Routes::new(&tree, &taken(&[(1, 0), (9, 0)])).path(30), Some(vec![30, 20]));
    }

    #[test]
    fn a_route_does_not_leave_a_mastery_or_enter_a_start() {
        let tree = tree(&[(1, 2), (2, 3), (3, 4), (1, 5), (5, 6), (6, 7), (7, 4), (4, 8), (8, 9)], &[(1, START), (3, r#""isMastery": true"#), (8, START)]);
        let routes = Routes::new(&tree, &taken(&[(1, 0)]));
        assert_eq!(routes.path(4), Some(vec![4, 7, 6, 5]));
        assert_eq!(routes.path(3), Some(vec![3, 2]));
        assert_eq!(routes.path(9), None);
        let from_there = Allocation { extra_starts: vec![8], ..taken(&[(1, 0)]) };
        assert_eq!(Routes::new(&tree, &from_there).path(9), Some(vec![9]));
    }

    #[test]
    fn an_ascendancy_leads_out_of_itself_only_where_it_is_allocated() {
        let own = r#""ascendancyName": "A""#;
        let tree = tree(&[(1, 2), (10, 11), (11, 12), (12, 3)], &[(1, START), (10, r#""ascendancyName": "A", "isAscendancyStart": true"#), (11, own), (12, own)]);
        assert_eq!(Routes::new(&tree, &taken(&[(1, 0), (10, 0)])).path(3), None);
        assert_eq!(Routes::new(&tree, &taken(&[(1, 0), (10, 0), (11, 0), (12, 0)])).path(3), Some(vec![3]));
    }

    #[test]
    fn locked_and_unpicked_passives_block_a_route() {
        let locked = r#""unlockConstraint": {"ascendancy": "O", "nodes": [50]}"#;
        let variant = r#""variantRequirement": {"nodeId": 51, "effectId": 7}"#;
        let tree = tree(&[(1, 2), (2, 3), (1, 4), (4, 5), (1, 50), (1, 51)], &[(1, START), (2, locked), (4, variant)]);
        let routes = Routes::new(&tree, &taken(&[(1, 0), (51, 0)]));
        assert_eq!((routes.path(3), routes.path(5)), (None, None));
        let picked = Allocation { picked_variants: FxHashMap::from_iter([(51, 7)]), ..taken(&[(1, 0), (50, 0), (51, 0)]) };
        let routes = Routes::new(&tree, &picked);
        assert_eq!((routes.path(3), routes.path(5)), (Some(vec![3, 2]), Some(vec![5, 4])));
    }

    #[test]
    fn a_weapon_set_keeps_to_its_own_branch_and_off_global_passives() {
        let tree = tree(&[(1, 2), (2, 3), (3, 6), (1, 4), (4, 5), (5, 6), (1, 7), (7, 8), (8, 9), (9, 6)], &[(1, START), (5, r#""isKeystone": true"#)]);
        let routes = Routes::new(&tree, &taken(&[(1, 0), (2, 1), (3, 1)]));
        assert_eq!(routes.allocation(6, 1), Some(vec![6]));
        assert_eq!(routes.allocation(6, 2), Some(vec![6, 9, 8, 7]));
        assert_eq!(routes.allocation(6, 0), Some(vec![6, 3, 2]));
    }

    #[test]
    fn a_normal_root_wins_from_a_weapon_set_at_the_same_length() {
        let tree = tree(&[(1, 2), (2, 9), (1, 5), (5, 9)], &[(1, START)]);
        assert_eq!(Routes::new(&tree, &taken(&[(1, 0), (2, 1), (5, 0)])).allocation(9, 0), Some(vec![9]));
        assert_eq!(Routes::new(&tree, &taken(&[(1, 0), (2, 1)])).allocation(9, 0), Some(vec![9, 2]));
    }

    #[test]
    fn a_leapt_passive_needs_no_route_and_starts_none() {
        let tree = tree(&[(1, 2), (2, 3), (3, 4), (4, 5)], &[(1, START), (30, r#""isFreeAllocate": true"#)]);
        let apart = Allocation { leapt: FxHashSet::from_iter([4]), ..taken(&[(1, 0), (4, 0)]) };
        let routes = Routes::new(&tree, &apart);
        assert_eq!(routes.path(5), Some(vec![5, 4, 3, 2]));
        assert_eq!(routes.cost(5), Some(3));
        assert_eq!(routes.path(30), Some(vec![30]));
        let near = Allocation { leapt: FxHashSet::from_iter([5]), ..taken(&[(1, 0)]) };
        assert_eq!(Routes::new(&tree, &near).allocation(5, 0), Some(vec![5]));
    }
}
