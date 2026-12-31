use redux_core::{ConfigValue, Game, NodeKind, Result};
use serde_json::{json, Value};

use super::{failed, number, or_null, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("get_build", |s, _| Ok(s.summary())),
    ("set_level", set_level),
    ("set_level_auto", set_level_auto),
    ("undo", |s, _| s.step(true)),
    ("redo", |s, _| s.step(false)),
];

const AUTO_LEVEL: &str = "characterLevelAutoMode";
const POE1_ACTS: [(u32, i64); 11] = [(1, 0), (12, 2), (22, 4), (32, 6), (40, 7), (44, 9), (50, 12), (54, 15), (60, 18), (64, 20), (67, 23)];
const POE2_ACTS: [(u32, i64); 7] = [(1, 0), (16, 4), (33, 8), (46, 12), (54, 16), (61, 20), (65, 24)];
const POE2_QUEST_LEVELS: [i64; 12] = [10, 12, 21, 28, 34, 44, 47, 51, 56, 59, 63, 64];
const ASCENDANCY_POINTS: u32 = 8;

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

pub(super) struct Progress {
    pub level: u32,
    act: Value,
    required: String,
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

    pub(super) fn progress(&self) -> Progress {
        let (points, extra) = (self.active_points(), self.extra_points());
        let acts: &[(u32, i64)] = if self.game() == Game::Poe1 { &POE1_ACTS } else { &POE2_ACTS };
        let (mut level, mut act, mut added) = (1, 0, 0);
        for (index, &(area_level, quests)) in acts.iter().enumerate() {
            let last = index + 1 == acts.len();
            added = match self.game() {
                Game::Poe1 if index < 2 => 0,
                Game::Poe1 => extra.always,
                Game::Poe2 => extra.always + if last { extra.optional } else { 0 },
            };
            let needed = i64::from(points.spent()) + 1 - quests - added;
            level = needed.max(i64::from(area_level)).min(100) as u32;
            act = index;
            if acts.get(index + 1).is_none_or(|&(next, _)| level <= next) {
                break;
            }
        }
        let at_end = match self.game() {
            Game::Poe1 => level >= 90 || act >= 10,
            Game::Poe2 => act + 1 == acts.len(),
        };
        let lab = match level {
            0..=32 => "",
            33..=54 => "\nLabyrinth: Normal Lab",
            55..=67 => "\nLabyrinth: Cruel Lab",
            68..=74 => "\nLabyrinth: Merciless Lab",
            75..=89 => "\nLabyrinth: Uber Lab",
            _ => "",
        };
        let required = match self.game() {
            Game::Poe1 => {
                let name = if at_end { "Endgame".into() } else { (act + 1).to_string() };
                format!("Required Level: {level}\nEstimated Progress:\nAct: {name}\nQuestpoints: {}\nExtra Skillpoints: {added}{lab}", acts[act].1)
            }
            Game::Poe2 => {
                let name = if at_end { "Endgame".into() } else { format!("Act {}", act + 1) };
                format!("Required Level: {level}\nEstimated Progress:\nAct: {name}\nExtra Skillpoints: {added}{lab}")
            }
        };
        let act = if at_end { json!("Endgame") } else { json!(format!("Act {}", act + 1)) };
        Progress { level, act, required }
    }

    pub(super) fn summary(&self) -> Value {
        let (points, extra, progress) = (self.active_points(), self.extra_points(), self.progress());
        let quests: i64 = if self.game() == Game::Poe1 { 23 } else { 24 };
        let set_points = if self.game() == Game::Poe1 { 0 } else { quests };
        let class = self.class_names(self.active_spec_index());
        let spec = self.build.active_spec_ref();
        let linked = self.build.unread.get("").into_iter().flat_map(|root| &root.xml);
        let linked = linked.filter(|section| section.starts_with("<Import")).any(|section| section.contains("lastCharacterHash=\"") && !section.contains("lastCharacterHash=\"\""));
        let ascended = spec.is_some_and(|spec| spec.ascend_class_id != 0);
        json!({
            "points": {
                "used": points.spent(),
                "max": 99 + quests + extra.always + extra.optional,
                "ascUsed": points.ascendancy,
                "ascMax": ASCENDANCY_POINTS,
                "weaponSet1Used": points.sets[0],
                "weaponSet2Used": points.sets[1],
                "weaponSet3Used": points.sets[2],
                "weaponSetCount": self.weapon_set_count(),
                "weaponSetMax": set_points + extra.to_weapon_sets,
                "socketsUsed": points.sockets,
                "requiredLevelText": progress.required,
                "act": progress.act,
            },
            "name": self.name,
            "file": or_null(self.file.as_ref().map(|path| path.to_string_lossy().into_owned())),
            "level": self.build.level,
            "levelAuto": self.level_is_auto(),
            "classId": spec.map_or(0, |spec| spec.class_id),
            "className": class.name,
            "ascendClassId": spec.map_or(0, |spec| spec.ascend_class_id),
            "ascendClassName": class.ascendancy,
            "secondaryAscendClassId": spec.and_then(|spec| spec.secondary_ascend_class_id).unwrap_or(0),
            "secondaryAscendClassName": or_null(class.secondary.clone()),
            "mainSocketGroup": self.build.main_socket_group,
            "treeVersion": or_null(spec.and_then(|spec| spec.tree_version.clone())),
            "rev": self.revision,
            "generation": self.generation,
            "checkpointScope": self.generation,
            "unsaved": self.unsaved,
            "findingsRev": 0,
            "title": format!("{} ({})", self.name, if ascended { &class.ascendancy } else { &class.name }),
            "targetVersion": self.build.target_version,
            "characterLinked": linked,
        })
    }

    /// The quest points a character of this level can have, from the fewest to the most.
    pub(super) fn quest_points(&self, extra: &ExtraPoints) -> [i64; 4] {
        let level = i64::from(self.build.level);
        if self.game() == Game::Poe2 {
            let within = |margin: i64| 2 * POE2_QUEST_LEVELS.iter().filter(|&&area| area <= level + margin).count() as i64;
            let optional = if level >= 65 { extra.optional } else { 0 };
            return [within(-3), within(3), extra.always, extra.always + optional];
        }
        let act = POE1_ACTS.iter().rposition(|&(area, _)| level >= i64::from(area)).unwrap_or(0);
        let high = (act + 1).min(POE1_ACTS.len() - 1);
        let at = |act: usize| extra.always - i64::from(self.kills_all_bandits() && act < 2);
        [POE1_ACTS[act].1, POE1_ACTS[high].1, at(act), at(high)]
    }
}

fn set_level(session: &mut Session, params: &Value) -> Result<Value> {
    let level = number(&params["level"]).ok_or_else(|| failed("params.level is required"))?;
    session.edit(|own| {
        own.build.level = level.floor().clamp(1.0, 100.0) as u32;
        own.set_auto(false);
        Ok(())
    })?;
    Ok(session.summary())
}

fn set_level_auto(session: &mut Session, params: &Value) -> Result<Value> {
    session.edit(|own| {
        own.set_auto(params["auto"] == true);
        Ok(())
    })?;
    Ok(session.summary())
}
