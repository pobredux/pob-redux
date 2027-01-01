use redux_core::{ConfigValue, Game, NodeKind, Result};
use serde_json::Value;

use super::{failed, number, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("set_level", set_level),
    ("set_level_auto", set_level_auto),
    ("undo", |s, _| s.step(true)),
    ("redo", |s, _| s.step(false)),
];

pub(super) const AUTO_LEVEL: &str = "characterLevelAutoMode";
const POE1_ACTS: [(u32, i64); 11] = [(1, 0), (12, 2), (22, 4), (32, 6), (40, 7), (44, 9), (50, 12), (54, 15), (60, 18), (64, 20), (67, 23)];
const POE2_ACTS: [(u32, i64); 7] = [(1, 0), (16, 4), (33, 8), (46, 12), (54, 16), (61, 20), (65, 24)];

#[derive(Clone, Copy, Default)]
pub(super) struct Points {
    pub used: u32,
    pub ascendancy: u32,
    pub secondary: u32,
    pub sockets: u32,
    pub sets: [u32; 3],
}

impl Points {
    pub fn spent(&self) -> u32 {
        self.used - self.shared()
    }

    /// Points that a passive in more than one weapon set costs only once.
    fn shared(&self) -> u32 {
        self.sets.iter().sum::<u32>() - self.sets.iter().max().copied().unwrap_or(0)
    }
}

#[derive(Clone, Copy, Default)]
pub(super) struct ExtraPoints {
    pub always: i64,
    pub optional: i64,
    pub to_weapon_sets: i64,
}

pub(crate) fn points_of_line(line: &str) -> Option<(i64, bool)> {
    let line = line.trim().to_ascii_lowercase();
    if let Some(rest) = line.strip_prefix("grants ") {
        let (count, rest) = rest.split_once(' ')?;
        return matches!(rest, "passive skill point" | "passive skill points").then_some(())
            .and_then(|()| Some((count.parse().ok()?, false)));
    }
    let (count, rest) = line.split_once(' ')?;
    (rest == "passive skill points become weapon set skill points").then_some(())?;
    Some((count.parse().ok()?, true))
}

/// The lines of the taken passives, the worn items and jewels, and the custom modifiers.
pub(crate) fn lines_in_use(engine: &crate::ReduxEngine, build: &redux_core::Build) -> Vec<String> {
    let tree = engine.tree_for_build(build);
    let Some(spec) = build.active_spec_ref() else { return Vec::new() };
    let from_tree = spec.resolved_stat_lines(tree, build.active_weapon_set(), &build.class_name, &build.ascend_class_name);
    let worn = build.equipped_items().into_iter().map(|(_, item)| item).chain(build.active_jewels().into_iter().map(|(_, item)| item));
    let from_items = worn.flat_map(|item| item.all_mod_lines()).map(|line| line.text.clone());
    let blocks = build.active_config_set_ref().map_or(&[][..], |set| &set.custom_mods);
    let custom = blocks.iter().filter(|block| block.enabled).flat_map(|block| block.text.lines()).map(str::to_string);
    from_tree.into_iter().map(|(_, line)| line).chain(from_items).chain(custom).collect()
}

impl Session {
    pub(super) fn points(&self, spec: usize) -> Points {
        let mut points = Points::default();
        let Some(spec) = self.build.specs.get(spec) else { return points };
        let tree = self.engine.tree_for_spec(spec);
        let secondary = |own: &str| tree.secondary_ascendancies.iter().any(|other| other.key == own);
        for &id in &spec.allocated {
            let node = tree.node_by_id(id);
            let kind = node.map_or(NodeKind::Normal, |node| node.kind);
            if matches!(kind, NodeKind::ClassStart | NodeKind::AscendancyStart) || node.is_some_and(|node| node.is_free_allocate && self.game() == Game::Poe2) {
                continue;
            }
            match node.and_then(|node| node.ascendancy.as_deref()) {
                Some(_) if node.is_some_and(|node| node.traits.choice_option) => {}
                Some(own) => {
                    let other = secondary(own);
                    points.secondary += u32::from(other);
                    points.ascendancy += u32::from(!other || self.game() == Game::Poe1);
                }
                None => points.used += 1,
            }
            points.sockets += u32::from(kind == NodeKind::Socket);
        }
        points.sets = [0, 1, 2].map(|set| spec.weapon_set_nodes[set].len() as u32);
        points
    }

    pub(super) fn active_points(&self) -> Points {
        self.points(self.active_spec_index())
    }

    pub(super) fn active_spec_index(&self) -> usize {
        Some(self.build.active_spec.saturating_sub(1)).filter(|&index| index < self.build.specs.len()).unwrap_or(0)
    }

    pub(super) fn weapon_set_count(&self) -> u32 {
        if self.game() == Game::Poe1 {
            return 2;
        }
        let worn = self.build.active_item_set_ref().is_some_and(|set| set.weapon_set == 3);
        let granted = self.granting_lines().iter().any(|line| redux_calc::adds_weapon_set(line));
        if worn || granted || self.active_points().sets[2] > 0 { 3 } else { 2 }
    }

    pub(super) fn granting_lines(&self) -> Vec<String> {
        lines_in_use(&self.engine, &self.build)
    }

    pub(super) fn extra_points(&self) -> ExtraPoints {
        let mut extra = ExtraPoints::default();
        for (count, for_sets) in self.granting_lines().iter().filter_map(|line| points_of_line(line)) {
            *if for_sets { &mut extra.to_weapon_sets } else { &mut extra.always } += count;
        }
        let input = |name: &str| self.build.active_config_set_ref().and_then(|set| set.inputs.get(name));
        let is_on = |name: &str, default: bool| input(name).map_or(default, |value| matches!(value, ConfigValue::Bool(true)));
        match self.game() {
            Game::Poe1 => extra.always += i64::from(self.kills_all_bandits()),
            Game::Poe2 => {
                extra.optional += i64::from(is_on("martyrPassivePoint", true));
                let logbook = i64::from(is_on("logbookPassivePoint", false));
                extra.always += logbook + i64::from(is_on("fishPassivePoint", false));
                extra.to_weapon_sets += logbook;
            }
        }
        extra
    }

    fn kills_all_bandits(&self) -> bool {
        let chosen = self.build.active_config_set_ref().and_then(|set| match set.inputs.get("bandit") {
            Some(ConfigValue::String(own)) => Some(own.as_str()),
            _ => None,
        });
        !matches!(chosen.or(self.build.bandit.as_deref()), Some("Oak" | "Kraityn" | "Alira"))
    }

    pub(super) fn level_is_auto(&self) -> bool {
        let attrs = self.build.unread.get("Build").map_or(&[][..], |unread| &unread.attrs);
        attrs.iter().any(|(name, value)| name == AUTO_LEVEL && value == "true")
    }

    pub(super) fn set_auto(&mut self, auto: bool) {
        let attrs = &mut self.build.unread.entry("Build".into()).or_default().attrs;
        attrs.retain(|(name, _)| name != AUTO_LEVEL);
        attrs.push((AUTO_LEVEL.into(), auto.to_string()));
    }

    /// The level the passives of this tree need.
    pub(super) fn needed_level(&self) -> u32 {
        self.progress(self.extra_points()).1
    }

    /// The act and level a character with these passives is at.
    pub(super) fn progress(&self, extra: ExtraPoints) -> (usize, u32) {
        let points = self.active_points();
        let acts: &[(u32, i64)] = if self.game() == Game::Poe1 { &POE1_ACTS } else { &POE2_ACTS };
        let mut reached = (1, 1);
        for (index, &(area_level, quests)) in acts.iter().enumerate() {
            let last = index + 1 == acts.len();
            let added = match self.game() {
                Game::Poe1 if index < 2 => 0,
                Game::Poe1 => extra.always,
                Game::Poe2 => extra.always + if last { extra.optional } else { 0 },
            };
            let needed = i64::from(points.spent()) + 1 - quests - added;
            let level = needed.max(i64::from(area_level)).min(100) as u32;
            reached = (index + 1, level);
            if acts.get(index + 1).is_none_or(|&(next, _)| level <= next) {
                break;
            }
        }
        reached
    }
}

fn set_level(session: &mut Session, params: &Value) -> Result<Value> {
    let level = number(&params["level"]).ok_or_else(|| failed("params.level is required"))?;
    session.edit(|own| {
        own.build.level = level.floor().clamp(1.0, 100.0) as u32;
        own.set_auto(false);
        Ok(())
    })?;
    session.answer("get_build")
}

fn set_level_auto(session: &mut Session, params: &Value) -> Result<Value> {
    session.edit(|own| {
        own.set_auto(params["auto"] == true);
        Ok(())
    })?;
    session.answer("get_build")
}
