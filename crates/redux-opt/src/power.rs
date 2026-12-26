use std::time::Instant;

use rayon::prelude::*;
use redux_calc::{calculate, CalcOutput, CalcedBase};
use redux_core::{NodeId, NodeKind, PassiveSpec, PassiveTree};
use redux_mods::{ModParser, Modifier, NoopBreakdown};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum PowerStat {
    Life,
    EnergyShield,
    Mana,
    Armour,
    Evasion,
    TotalEhp,
    CombinedDps,
}

impl PowerStat {
    #[inline]
    pub fn read(self, out: &CalcOutput) -> f64 {
        match self {
            PowerStat::Life => out.life,
            PowerStat::EnergyShield => out.energy_shield,
            PowerStat::Mana => out.mana,
            PowerStat::Armour => out.armour,
            PowerStat::Evasion => out.evasion,
            PowerStat::TotalEhp => out.total_ehp,
            PowerStat::CombinedDps => out.combined_dps,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct NodeScore {
    pub node_id: NodeId,
    pub name: String,
    pub dist: u32,
    pub single_gain: f64,
    pub path_gain: f64,
    pub gain_per_point: f64,
    pub path: Vec<NodeId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PowerScanResult {
    pub stat: PowerStat,
    pub base_value: f64,
    pub evaluated_nodes: usize,
    pub elapsed_ms: f64,
    pub nodes: Vec<NodeScore>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PointPick {
    pub node_id: NodeId,
    pub name: String,
    pub cost: u32,
    pub gain: f64,
    pub path: Vec<NodeId>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PointPlan {
    pub stat: PowerStat,
    pub base_value: f64,
    pub budget: u32,
    pub spent: u32,
    pub total_gain: f64,
    pub elapsed_ms: f64,
    pub picks: Vec<PointPick>,
}

pub fn scan_node_power(
    tree: &PassiveTree,
    spec: &PassiveSpec,
    base: &CalcedBase,
    parser: &ModParser,
    stat: PowerStat,
    max_depth: u32,
) -> PowerScanResult {
    let t0 = Instant::now();
    let base_out = calculate(base, &[], &mut NoopBreakdown);
    let base_val = stat.read(&base_out);

    let allocated = spec.allocated_indices(tree);
    let reachable = tree.reachable_within_depth(&allocated, max_depth);

    let parsed_by_idx: Vec<Vec<Modifier>> = tree
        .nodes()
        .iter()
        .map(|n| {
            let mut mods = Vec::new();
            for line in &n.stats {
                mods.extend(parser.parse_line(line, n.id).mods);
            }
            mods
        })
        .collect();

    let mut scored: Vec<NodeScore> = reachable
        .par_iter()
        .filter_map(|&(idx, dist)| {
            let node = tree.node(idx);
            if matches!(
                node.kind,
                NodeKind::ClassStart | NodeKind::AscendancyStart | NodeKind::OnlyImage | NodeKind::Mastery
            ) {
                return None;
            }
            let single_mods = &parsed_by_idx[idx.0 as usize];
            let single_out = calculate(base, single_mods, &mut NoopBreakdown);
            let single_gain = stat.read(&single_out) - base_val;

            let path_idx = tree.shortest_path(&allocated, idx)?;
            let mut path_mods = Vec::new();
            let mut path_ids = Vec::with_capacity(path_idx.len());
            for &p in &path_idx {
                path_ids.push(tree.node(p).id);
                path_mods.extend_from_slice(&parsed_by_idx[p.0 as usize]);
            }
            let path_out = calculate(base, &path_mods, &mut NoopBreakdown);
            let path_gain = stat.read(&path_out) - base_val;
            let cost = path_ids.len().max(1) as f64;

            Some(NodeScore {
                node_id: node.id,
                name: node.name.clone(),
                dist,
                single_gain,
                path_gain,
                gain_per_point: path_gain / cost,
                path: path_ids,
            })
        })
        .collect();

    scored.sort_by(|a, b| {
        b.gain_per_point
            .partial_cmp(&a.gain_per_point)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| a.node_id.cmp(&b.node_id))
    });

    PowerScanResult {
        stat,
        base_value: base_val,
        evaluated_nodes: scored.len(),
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        nodes: scored,
    }
}

pub fn plan_points(
    tree: &PassiveTree,
    spec: &PassiveSpec,
    base: &CalcedBase,
    parser: &ModParser,
    stat: PowerStat,
    budget: u32,
) -> PointPlan {
    let t0 = Instant::now();
    let initial_val = stat.read(&calculate(base, &[], &mut NoopBreakdown));
    let mut work_spec = spec.clone();
    let mut work_base = base.clone();
    let mut remaining = budget;
    let mut picks = Vec::new();
    let mut total_gain = 0.0;

    while remaining > 0 {
        let scan = scan_node_power(tree, &work_spec, &work_base, parser, stat, remaining);
        let best = scan.nodes.into_iter().find(|n| {
            let node = tree.node_by_id(n.node_id);
            let is_keystone = node.is_some_and(|nd| nd.kind == NodeKind::Keystone);
            !is_keystone && n.path_gain > 0.0 && (n.path.len() as u32) <= remaining
        });
        let Some(pick) = best else {
            break;
        };
        let cost = pick.path.len() as u32;
        for &id in &pick.path {
            work_spec.allocated.insert(id);
            if let Some(node) = tree.node_by_id(id) {
                for line in &node.stats {
                    work_base.mod_db.extend(parser.parse_line(line, id).mods);
                }
            }
        }
        remaining -= cost;
        total_gain += pick.path_gain;
        picks.push(PointPick {
            node_id: pick.node_id,
            name: pick.name,
            cost,
            gain: pick.path_gain,
            path: pick.path,
        });
    }

    PointPlan {
        stat,
        base_value: initial_val,
        budget,
        spent: budget - remaining,
        total_gain,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
        picks,
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use redux_calc::SkillInput;
    use redux_core::{parse_build_xml, PassiveTree};
    use redux_mods::StatInterner;

    #[test]
    fn scans_real_poe2_and_poe1_trees_in_milliseconds() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);

        let poe2_path = root.join("trees/poe2/1_0/tree.json");
        if poe2_path.is_file() {
            let tree = PassiveTree::from_json_file(&poe2_path).unwrap();
            let start = tree.class_start(0).or_else(|| tree.class_start(1)).or_else(|| tree.class_start(2)).unwrap();
            let start_id = tree.node(start).id;
            let build = parse_build_xml(&format!(
                r#"<PathOfBuilding2><Build level="80"/><Tree activeSpec="1"><Spec classId="0" nodes="{start_id}"/></Tree></PathOfBuilding2>"#
            ))
            .unwrap();
            let base = CalcedBase::compile(&build, Some(&tree), &parser, interner.len(), (20, 20, 20), SkillInput::default());
            let spec = build.active_spec_ref().unwrap();
            let res = scan_node_power(&tree, spec, &base, &parser, PowerStat::CombinedDps, 12);
            assert!(res.evaluated_nodes > 50);
            assert!(res.nodes.iter().any(|n| n.path_gain > 0.0));
        }

        let poe1_path = root.join("src-tauri/resources/pob1/TreeData/3_30/tree.json");
        if poe1_path.is_file() {
            let tree = PassiveTree::from_json_file(&poe1_path).unwrap();
            let start = tree.class_start(1).unwrap();
            let start_id = tree.node(start).id;
            let build = parse_build_xml(&format!(
                r#"<PathOfBuilding><Build level="90"/><Tree activeSpec="1"><Spec classId="1" nodes="{start_id}"/></Tree></PathOfBuilding>"#
            ))
            .unwrap();
            let base = CalcedBase::compile(&build, Some(&tree), &parser, interner.len(), (32, 14, 14), SkillInput::default());
            let spec = build.active_spec_ref().unwrap();
            let plan = plan_points(&tree, spec, &base, &parser, PowerStat::Life, 8);
            assert!(plan.spent > 0);
            assert!(plan.total_gain > 0.0);
        }
    }
}
