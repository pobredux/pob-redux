use redux_core::{Build, Error, NodeId, Result};
use redux_data::display_stats::Answered;
use serde_json::{json, Value};

use super::sidebar::{number_text, plain_number_text, Panel};
use super::{wrong, Answer, Read};
use crate::bridge::power::Change;

pub(super) const METHODS: &[(&str, Answer)] = &[("node_compare", node_compare), ("spec_compare", spec_compare)];

pub(super) const LINE: u32 = 14;

struct Lines {
    list: Vec<Value>,
}

impl Lines {
    fn put(&mut self, text: &str, is_head: bool) {
        for (at, piece) in text.split('\n').filter(|piece| !piece.is_empty()).enumerate() {
            let mut line = json!({ "size": LINE, "text": piece, "center": false, "sep": false, "font": "VAR" });
            if is_head && at == 0 {
                line["head"] = true.into();
            }
            self.list.push(line);
        }
    }
}

impl Panel<'_> {
    fn worth(&self, minion: bool, name: &str) -> f64 {
        if let Answered::Number(own) = self.number(minion, name) { own } else { 0.0 }
    }

    pub(super) fn differences(&self, after: &Self, minion: bool, points: Option<usize>) -> Vec<String> {
        let mut out = Vec::new();
        for row in self.rows(minion).iter().filter(|row| self.applies(row) && row.child.is_none()) {
            let Some(name) = row.stat.as_deref().filter(|name| *name != "SkillDPS" && !name.starts_with("Spec:")) else { continue };
            let (from, to) = (self.worth(minion, name), after.worth(minion, name));
            let change = to - from;
            let shows = |panel: &Self, value: f64| {
                row.shown_if.as_ref().is_none_or(|rule| rule.answer(Some(value), &|name: &str| panel.number(minion, name)).holds())
            };
            if change.abs() <= 0.001 || change.is_nan() || !(shows(after, to) || shows(self, from)) {
                continue;
            }
            let colour = self.colour(if (change > 0.0) != row.lower_is_better { "POSITIVE" } else { "NEGATIVE" });
            let scaled = change * if row.is_percent || row.is_multiplier { 100.0 } else { 1.0 };
            let mut line = format!("{colour}{} {}", number_text(self.game(), &row.format, scaled, true), row.label);
            let percent = (row.compares_percent && from != 0.0 && to != 0.0).then(|| to / from * 100.0 - 100.0);
            if let Some(percent) = percent {
                line += &format!(" ({percent:+.1}%)");
            }
            if let Some(points) = points.map(|own| own as f64) {
                let share = percent.map(|own| format!(" ({:+.1}%)", own / points)).unwrap_or_default();
                line += &format!(" ^8[{}{share} per point]", plain_number_text(&row.format, scaled / points));
            }
            out.push(line);
        }
        out
    }

    /// PoB's list of what changes from this build to another, and how many numbers it names.
    fn compare(&self, after: &Self, header: &str, points: Option<usize>, out: &mut Lines) -> usize {
        let mut count = 0;
        let mut header = header.to_string();
        if self.has_minion() && after.has_minion() {
            let lines = self.differences(after, true, points);
            count += lines.len();
            if lines.is_empty() {
                header += "\n^7Player:";
            } else {
                out.put(&format!("{header}\n^7Minion:"), true);
                lines.iter().for_each(|line| out.put(line, false));
                header = "^7Player:".into();
            }
        }
        let lines = self.differences(after, false, points);
        if !lines.is_empty() {
            out.put(&header, count == 0);
        }
        lines.iter().for_each(|line| out.put(line, false));
        count + lines.len()
    }
}

pub(super) fn rows_between(before: &Panel, after: &Panel, header: &str) -> Vec<Value> {
    let mut lines = Lines { list: Vec::new() };
    before.compare(after, header, None, &mut lines);
    lines.list
}

/// The list as a tooltip shows it.
pub(super) fn lines_between(before: &Panel, after: &Panel, header: &str) -> Vec<String> {
    rows_between(before, after, header).iter().filter_map(|line| line["text"].as_str()).map(str::to_string).collect()
}

fn node_compare(read: &Read) -> Result<Value> {
    let build = read.settled();
    let subject = read.compared_node()?;
    if subject.is_granted {
        return Err(Error::Backend("a passive that an item grants cannot be compared yet".into()));
    }
    let base = Panel::new(read, &build)?;
    let with = |nodes: &[NodeId]| {
        let nodes = nodes.to_vec();
        let change = if subject.is_taken { Change { remove: nodes, ..Change::default() } } else { Change { add: nodes, ..Change::default() } };
        Panel::new(read, &change.apply(&build))
    };
    let mut lines = Lines { list: Vec::new() };
    let (one, all) = if subject.is_taken {
        ("^7Unallocating this node will give you:", "^7Unallocating this node and all nodes depending on it will give you:")
    } else {
        ("^7Allocating this node will give you:", "^7Allocating this node and all nodes leading to it will give you:")
    };
    // A socket without its cluster is the second list.
    let holds_cluster = subject.is_taken && subject.path.iter().any(|id| *id >= FIRST_CLUSTER_PASSIVE);
    let mut changes = if holds_cluster && subject.is_socket { 0 } else { base.compare(&with(&[subject.id])?, one, None, &mut lines) };
    let steps = subject.path.len();
    if steps > 1 && !(subject.stands_alone && !subject.is_taken) {
        changes += base.compare(&with(&subject.path)?, all, Some(steps), &mut lines);
    }
    Ok(json!({
        "id": subject.id,
        "allocated": subject.is_taken,
        "granted": subject.is_granted,
        "pathCount": steps,
        "changes": changes,
        "lines": lines.list,
        "rev": read.session.rev,
    }))
}

const SWITCHING: &str = "^7Switching to this tree will give you:";
/// Passives of small clusters have numbers from here on, and are never refunded.
pub(super) const FIRST_CLUSTER_PASSIVE: NodeId = 65_536;

fn on_tree(build: &Build, index: usize) -> Build {
    Build { active_spec: index, ..build.clone() }
}

fn spec_compare(read: &Read) -> Result<Value> {
    let build = read.settled();
    let place = |name: &str| read.param_number(name).filter(|own| own.fract() == 0.0 && *own >= 1.0 && *own as usize <= build.specs.len()).map(|own| own as usize);
    let index = place("index").ok_or_else(|| wrong("unknown tree index"))?;
    let active = build.active_spec.clamp(1, build.specs.len());
    let spec = &build.specs[index - 1];
    let points = read.points_used(spec)?;
    let mut lines = Lines { list: Vec::new() };
    let (mut gold, mut refund, mut of_ascendancy) = (Value::Null, 0, 0);
    let from = place("base").filter(|base| *base != index);
    if from.is_some() || index != active {
        let before = Panel::new(read, &on_tree(&build, from.unwrap_or(active)))?;
        let after = Panel::new(read, &on_tree(&build, index))?;
        before.compare(&after, SWITCHING, None, &mut lines);
        for (at, line) in lines.list.iter_mut().enumerate() {
            line["head"] = json!(at == 0);
        }
    }
    let own = &build.specs[active - 1];
    if from.is_none() && index != active && own.class_id == spec.class_id {
        let tree = read.engine.tree_for_build(&build);
        for node in own.allocated.iter().filter(|id| **id < FIRST_CLUSTER_PASSIVE && !spec.allocated.contains(id)).filter_map(|id| tree.node_by_id(*id)) {
            if node.kind == redux_core::NodeKind::ClassStart || node.kind == redux_core::NodeKind::AscendancyStart {
                continue;
            }
            *(if node.ascendancy.is_some() { &mut of_ascendancy } else { &mut refund }) += 1;
        }
        let prices = &read.engine.words().sidebar()?.refund_prices;
        if let Some(price) = prices.get(build.level.max(1) as usize - 1).filter(|_| refund + of_ascendancy > 0) {
            gold = json!(f64::from(refund) * price + f64::from(of_ascendancy) * price * 5.0);
        }
    }
    Ok(json!({
        "index": index,
        "active": index == active,
        "points": points.used,
        "sockets": points.sockets,
        "gold": gold,
        "refund": refund,
        "refundAscendancy": of_ascendancy,
        "lines": lines.list,
        "rev": read.session.rev,
    }))
}
