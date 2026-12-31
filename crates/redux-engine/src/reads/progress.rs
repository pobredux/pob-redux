use std::collections::{BTreeSet, VecDeque};

use redux_core::{NodeIdx, NodeKind, Result};
use serde_json::{json, Value};

use super::build_info::taken;
use super::{wrong, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("stage_limits", stage_limits), ("class_change_check", class_change_check)];

const SKILL_TIER_LEVELS: [i64; 20] = [1, 3, 6, 10, 14, 18, 22, 26, 31, 36, 41, 46, 52, 58, 64, 66, 72, 78, 84, 90];
const SUPPORT_TIER_LEVELS: [i64; 5] = [1, 16, 33, 45, 55];
const LINEAGE_LEVEL: i64 = 65;
const JEWELLER_ORB_LEVEL: i64 = 25;

fn highest_tier(levels: &[i64], level: i64) -> usize {
    levels.iter().filter(|&&own| own <= level).count().max(1)
}

fn base_sockets(tier: usize) -> u32 {
    match tier {
        20.. => 5,
        15.. => 4,
        10.. => 3,
        _ => 2,
    }
}

pub(super) fn expected_ascendancy(poe2: bool, level: i64) -> u32 {
    let steps = if poe2 { [22, 38, 60, 75] } else { [33, 55, 68, 75] };
    2 * steps.iter().filter(|&&own| own <= level).count() as u32
}

fn stage_limits(read: &Read) -> Result<Value> {
    let level = read.param_number("level").map_or(i64::from(read.build.level), |own| own.floor() as i64).clamp(1, 100);
    let quests = read.quest_points(&read.extra_points()?, level);
    let from_levels = (level - 1) as f64;
    let mut out = json!({
        "characterLevel": level,
        "passivePointsMin": from_levels + quests.low + quests.extra_low,
        "passivePointsMax": from_levels + quests.high + quests.extra_high,
        "maxAscendancyPoints": expected_ascendancy(read.is_poe2(), level),
        "recommendedItemLevel": level.min(if read.is_poe2() { 82 } else { 86 }),
    });
    if read.is_poe2() {
        let tier = highest_tier(&SKILL_TIER_LEVELS, level);
        out["maxSkillGemTier"] = json!(tier);
        out["maxSupportTier"] = json!(highest_tier(&SUPPORT_TIER_LEVELS, level));
        out["lineageSupportsAvailable"] = json!(level >= LINEAGE_LEVEL);
        out["baseSupportSockets"] = json!(base_sockets(tier));
        out["jewellerOrbsAvailable"] = json!(level >= JEWELLER_ORB_LEVEL);
        out["expectedQuestSpirit"] = json!(match level {
            55.. => 100,
            35.. => 60,
            10.. => 30,
            _ => 0,
        });
    }
    Ok(out)
}

/// The passives that hang together with a start, over those that `passes` lets through.
fn reached(tree: &redux_core::PassiveTree, start: NodeIdx, passes: impl Fn(NodeIdx) -> bool) -> BTreeSet<NodeIdx> {
    let mut seen = BTreeSet::from([start]);
    let mut waiting = VecDeque::from([start]);
    while let Some(at) = waiting.pop_front() {
        for &next in &tree.node(at).neighbors {
            if passes(next) && seen.insert(next) {
                waiting.push_back(next);
            }
        }
    }
    seen
}

fn class_change_check(read: &Read) -> Result<Value> {
    let (spec, tree) = (read.spec()?, read.engine.tree_for_build(read.build));
    let asked = read.params.get("classId").and_then(|own| own.as_str().map(str::to_string).or_else(|| own.as_f64().map(|own| own.to_string())));
    let unknown = || wrong(format!("No class {}; list_classes gives the ids.", asked.as_deref().unwrap_or("nil")));
    let class = read.param_number("classId").map(|own| own as u32).ok_or_else(unknown)?;
    let target = read.words_of(spec)?.class(class).and_then(|_| tree.class_start(class)).ok_or_else(unknown)?;
    let points = read.points_used(spec)?;
    let mut out = json!({ "classId": class, "used": points.used, "ascUsed": points.ascendancy, "connected": true, "pathNodes": 0 });
    let own_start = tree.class_start(spec.class_id);
    let held: BTreeSet<NodeIdx> = taken(spec).into_iter().filter_map(|id| tree.idx(id)).collect();
    let is_main = |at: NodeIdx| tree.node(at).ascendancy.is_none() && !matches!(tree.node(at).kind, NodeKind::ClassStart | NodeKind::AscendancyStart);
    let connected = own_start.map(|start| reached(tree, start, |at| held.contains(&at) && is_main(at))).unwrap_or_default();
    let touches = |at: NodeIdx| connected.contains(&at) && Some(at) != own_start;
    if class == spec.class_id || points.used == 0 || tree.node(target).neighbors.iter().any(|&at| touches(at)) {
        return Ok(out);
    }
    out["connected"] = json!(false);
    // The passives of one weapon set cannot carry a way that both sets use.
    let shared: BTreeSet<NodeIdx> = spec.allocated.iter().filter_map(|&id| tree.idx(id)).collect();
    let mut way = std::collections::BTreeMap::from([(target, target)]);
    let mut waiting = VecDeque::from([target]);
    let mut found = None;
    while let Some(at) = waiting.pop_front() {
        if touches(at) && shared.contains(&at) {
            found = Some(at);
            break;
        }
        for &next in tree.node(at).neighbors.iter().filter(|&&next| is_main(next)) {
            if let std::collections::btree_map::Entry::Vacant(place) = way.entry(next) {
                place.insert(at);
                waiting.push_back(next);
            }
        }
    }
    let new_on_way = |from: NodeIdx| std::iter::successors(Some(from), |at| way.get(at).copied().filter(|next| next != at)).filter(|at| *at != target && !held.contains(at)).count();
    out["pathNodes"] = json!(found.map(new_on_way));
    Ok(out)
}
