use redux_core::{Build, Game, Result};
use redux_data::display_stats::{Answered, DisplayStat};
use redux_data::sidebar_words::SidebarWords;
use rustc_hash::FxHashSet;
use serde_json::{json, Map, Value};

use super::{Answer, Read};
use crate::bridge::number_text::push_grouped;
use crate::derived::Shown;
use crate::outputs::CalcedView;

pub(super) const METHODS: &[(&str, Answer)] = &[("get_sidebar", get_sidebar)];

const DOT_CAP: f64 = 35_791_394.0;

/// A build with every number that the sidebar can show.
pub(super) struct Panel<'a> {
    game: Game,
    words: &'a SidebarWords,
    view: CalcedView,
    shown: Shown,
    full: Option<redux_calc::FullDps>,
    flags: FxHashSet<String>,
}

#[derive(Default)]
struct Rows {
    rows: Vec<Value>,
    warnings: Vec<String>,
}

impl Rows {
    fn warn(&mut self, line: String) {
        if !self.warnings.contains(&line) {
            self.warnings.push(line);
        }
    }

    fn put(&mut self, height: u32, lhs: Option<String>, rhs: Option<String>, more: Value) {
        let mut row = json!({
            "h": height, "lhs": lhs, "rhs": rhs, "breakdown": null, "hasBreakdown": false,
            "align": null, "stat": null, "actor": null, "value": null,
        });
        if let (Some(row), Value::Object(more)) = (row.as_object_mut(), more) {
            row.extend(more);
        }
        self.rows.push(row);
    }

    fn ends_with_gap(&self) -> bool {
        self.rows.last().is_some_and(|row| row["lhs"].is_null())
    }
}

/// A number the way C's `printf` writes it for a sidebar format, with a comma between thousands.
fn number_text(game: Game, format: &str, value: f64, signed: bool) -> String {
    let (plus, format) = format.strip_prefix('+').map_or((signed, format), |format| (true, format));
    let end = format.find(|letter: char| letter.is_ascii_alphabetic()).unwrap_or(format.len());
    let (width, rest) = format.split_at(end);
    let suffix = rest.get(1..).unwrap_or_default().replace("%%", "%");
    let decimals = if rest.starts_with('d') { 0 } else { width.split_once('.').map_or(6, |(_, digits)| digits.parse().unwrap_or(0)) };
    let value = if rest.starts_with('d') { value.trunc() } else { value };
    let sign = if value.is_sign_negative() && !(rest.starts_with('d') && value == 0.0) { "-" } else if plus { "+" } else { "" };
    if !value.is_finite() {
        return format!("{sign}inf{suffix}");
    }
    let digits = format!("{:.*}", decimals, value.abs());
    let (whole, fraction) = digits.split_once('.').unwrap_or((&digits, ""));
    let fraction = if game == Game::Poe1 { fraction.trim_end_matches('0') } else { fraction };
    let mut out = String::from(sign);
    push_grouped(&mut out, whole, ",");
    if !fraction.is_empty() {
        out.push('.');
        out.push_str(fraction);
    }
    out + &suffix
}


impl<'a> Panel<'a> {
    pub(super) fn new(read: &Read<'a>, build: &Build) -> Result<Self> {
        let view = read.engine.view_of(build)?;
        let full = read.engine.full_dps(build);
        let mut shown = read.engine.shown(build, &view)?;
        shown.add_full_dps(full.as_ref());
        let mut flags = FxHashSet::default();
        let place = build.main_group_index();
        if let Some(group) = build.active_skill_set_ref().and_then(|set| set.groups.get(place)) {
            let skills = read.engine.skills();
            let own = read.shown_skills(build, place, group);
            if let Some(own) = own.get(group.main_active_skill.max(1) as usize - 1) {
                let supports = own.supports.iter().filter_map(|id| skills.effects.get(id));
                flags.extend(supports.flat_map(|own| own.add_flags.iter().cloned()));
                flags.extend(skills.effects.get(&own.effect).into_iter().flat_map(|own| own.base_flags.iter().cloned()));
            }
        }
        let skill = &view.base.skill;
        for (name, is_on) in [("showAverage", skill.show_average), ("notAverage", !skill.show_average), ("attack", skill.is_attack), ("hit", skill.hits)] {
            if is_on {
                flags.insert(name.into());
            } else {
                flags.remove(name);
            }
        }
        Ok(Self { game: read.game(), words: read.engine.words().sidebar()?, view, shown, full, flags })
    }

    fn number(&self, minion: bool, name: &str) -> Answered {
        if name == "DotDpsCap" {
            return Answered::Number(DOT_CAP);
        }
        match self.shown.stat(minion, name) {
            Answered::Nothing if name.contains('.') => {
                let known = if minion { self.view.outputs.minion.as_ref() } else { Some(&self.view.outputs.player) };
                known.and_then(|own| own.get(name)).map_or(Answered::Nothing, Answered::Number)
            }
            own => own,
        }
    }

    fn colour<'b>(&'b self, name: &'b str) -> &'b str {
        self.words.colours.get(name).map_or("^7", String::as_str)
    }

    fn applies(&self, row: &DisplayStat) -> bool {
        row.flag.as_ref().is_none_or(|flag| self.flags.contains(flag)) && row.not_flag.as_ref().is_none_or(|flag| !self.flags.contains(flag))
    }

    fn text_of(&self, row: &DisplayStat, value: f64, over_cap: Option<f64>, is_wrong: bool) -> String {
        let scaled = value * if row.is_percent || row.is_multiplier { 100.0 } else { 1.0 } - if row.is_multiplier { 100.0 } else { 0.0 };
        let is_empty_pool = row.label == "Unreserved Life" && value == 0.0;
        let colour = match value >= 0.0 {
            _ if is_wrong || is_empty_pool => self.colour("NEGATIVE"),
            true => "^7",
            false if row.fades_when_negative => "^8",
            false => self.colour("NEGATIVE"),
        };
        let mut out = format!("{colour}{}", number_text(self.game, &row.format, scaled, false));
        if let Some(over_cap) = over_cap.filter(|own| *own > 0.0) {
            out += &format!("^x808080 (+{}%)", over_cap.trunc());
        }
        out
    }

    fn add(&self, out: &mut Rows, minion: bool) {
        let rows = if minion { &self.words.minion_rows } else { &self.words.player_rows };
        let actor = if minion { "minion" } else { "player" };
        let stat = |name: &str| self.number(minion, name);
        for row in rows.iter().filter(|row| self.applies(row)) {
            let label = |colour: &str| Some(format!("{colour}{}:", row.label));
            let colour = row.colour.as_deref().map_or("^7", |name| self.colour(name));
            let Some(name) = &row.stat else {
                let holds = row.shown_if.as_ref().is_some_and(|rule| rule.answer(None, &stat).holds());
                match (&row.fixed, &row.value_of) {
                    (Some(fixed), Some(of)) if holds => {
                        let value = if let Answered::Number(own) = stat(of) { own } else { 0.0 };
                        out.put(16, label(colour), Some(format!("^7{value}%^x808080 ({fixed})")), json!({ "stat": of, "actor": actor }));
                    }
                    _ if out.ends_with_gap() => {}
                    _ => out.put(6, None, None, json!({ "actor": actor })),
                }
                continue;
            };
            if name == "SkillDPS" {
                self.add_skills(out);
                continue;
            }
            let full_name = row.child.as_ref().map_or_else(|| name.clone(), |child| format!("{name}.{child}"));
            let Answered::Number(value) = stat(&full_name) else { continue };
            let answers = |rule: &redux_data::display_stats::Rule| rule.answer(Some(value), &stat);
            if !row.shown_if.as_ref().map_or(value != 0.0, |rule| answers(rule).holds()) {
                if row.shown_if.is_none() {
                    self.warn(out, row, value, &stat);
                }
                continue;
            }
            if !row.is_hidden {
                let is_wrong = stat(&format!("{name}Warning")).holds() || row.colours_warning && row.warning.as_ref().is_some_and(|rule| answers(rule).holds());
                let over_cap = row.over_cap.as_ref().filter(|_| row.over_cap_if.as_ref().is_none_or(|rule| answers(rule).holds()));
                let over_cap = over_cap.and_then(|name| if let Answered::Number(own) = stat(name) { Some(own) } else { None });
                let mut text = self.text_of(row, value, over_cap, is_wrong);
                let suffix = row.suffix.as_ref().filter(|_| row.suffix_if.as_ref().is_none_or(|rule| answers(rule).holds()));
                if let Some(Answered::Text(suffix)) = suffix.map(answers) {
                    text += &format!("^x808080 ({suffix})");
                }
                let raw = row.child.is_none().then_some(value).filter(|own| own.is_finite());
                out.put(16, label(colour), Some(text), json!({ "stat": name, "actor": actor, "value": raw }));
            }
            self.warn(out, row, value, &stat);
        }
    }

    fn warn(&self, out: &mut Rows, row: &DisplayStat, value: f64, stat: &dyn Fn(&str) -> Answered) {
        if let Some(Answered::Text(line)) = row.warning.as_ref().map(|rule| rule.answer(Some(value), stat)) {
            out.warn(line);
        }
    }

    fn add_skills(&self, out: &mut Rows) {
        let Some(full) = &self.full else { return };
        let mut lines: Vec<_> = full.lines.iter().collect();
        lines.sort_by(|a, b| (b.dps * b.count).total_cmp(&(a.dps * a.count)));
        let (colour, faded) = (self.colour("CUSTOM"), self.colour("WARNING"));
        let format = if self.game == Game::Poe1 { ".1f" } else { ".0f" };
        let own = json!({ "stat": "SkillDPS", "actor": "player" });
        for line in lines {
            let times = if line.count == 1.0 { String::new() } else { format!("{}x ", line.count) };
            out.put(16, Some(format!("{colour}{times}{}:", line.name)), Some(format!("^7{}", number_text(self.game, format, line.dps * line.count, false))), own.clone());
            if let Some(source) = &line.source {
                let mut own = own.clone();
                own["align"] = "CENTER_X".into();
                out.put(14, Some(format!("{faded}from {source}")), None, own);
            }
        }
    }
}

fn enemy(read: &Read) -> Result<Value> {
    let options = super::config_options::list_config_options(read)?;
    let find = |var: &str| options["options"].as_array().into_iter().flatten().find(|own| own["var"] == var).cloned().unwrap_or_default();
    let (boss_option, penalty_option) = (find("enemyIsBoss"), find("resistancePenalty"));
    let default_boss = boss_option["defaultState"].as_str().unwrap_or("None").to_string();
    let default_penalty = penalty_option["defaultState"].as_f64().unwrap_or(-60.0);
    let inputs = read.build.active_config_set_ref().map(|set| &set.inputs);
    let input = |name: &str| inputs.and_then(|own| own.get(name)).map(super::sets::json_of);
    let boss = input("enemyIsBoss").and_then(|own| own.as_str().map(str::to_string)).unwrap_or_else(|| default_boss.clone());
    let penalty = input("resistancePenalty").and_then(|own| own.as_f64()).unwrap_or(default_penalty);
    let listed = super::bosses::list_bosses(read)?;
    let describes = |own: &&Value| {
        let tier = if own["pinnacle"] == true { "Pinnacle" } else { "Boss" };
        let same = |name: &str, part: &str| input(name).and_then(|own| own.as_f64()) == own[part].as_f64();
        input("enemyIsBoss") == Some(tier.into())
            && [
                ("enemyLevel", "level"), ("enemyArmour", "armour"), ("enemyEvasion", "evasion"), ("enemyFireResist", "fire"),
                ("enemyColdResist", "cold"), ("enemyLightningResist", "lightning"), ("enemyChaosResist", "chaos"),
            ]
            .iter()
            .all(|(name, part)| same(name, part))
    };
    let bosses = listed["bosses"].as_array().map_or(&[][..], Vec::as_slice);
    let picked = bosses.iter().find(describes);
    let words = read.engine.words().sidebar()?;
    let level = i64::from(read.build.level);
    let act = words.act_starts.iter().filter(|(_, start)| **start <= level).map(|(act, _)| *act).max().unwrap_or(1);
    let campaign = (level <= words.last_story_level).then(|| {
        let penalty = if read.is_poe2() { (1 - act) * 10 } else if act <= 5 { 0 } else { -30 };
        json!({ "act": act, "penalty": penalty })
    });
    let is_untouched = campaign.is_some() && picked.is_none() && boss == default_boss && penalty == default_penalty;
    let act = match picked {
        Some(own) => own["act"].clone(),
        None if is_untouched => json!(act),
        None if read.is_poe2() => json!(if penalty <= -60.0 { 10.0 } else { 1.0 - penalty / 10.0 }),
        None => Value::Null,
    };
    let monster = picked.map(|own| {
        let part = |name: &str| (name.to_string(), own[name].clone());
        Value::Object(["id", "name", "area", "act", "pinnacle", "content"].map(part).into_iter().collect::<Map<_, _>>())
    });
    Ok(json!({
        "boss": boss,
        "monster": monster,
        "hasMonsters": !bosses.is_empty(),
        "act": act,
        "level": read.engine.with_base(|base| base.combat.enemy_level)?,
        "penalty": json!(penalty),
        "bosses": boss_option["list"],
        "penalties": penalty_option["list"],
        "campaign": campaign,
    }))
}

fn not_counted(read: &Read, build: &Build) -> Result<Value> {
    let tree = read.shown_tree()?;
    let mut count = 0;
    let mut ids: Vec<_> = tree.taken.iter().copied().collect();
    ids.sort_unstable();
    let mut nodes = Vec::new();
    for id in ids {
        let Some(node) = tree.node(id) else { continue };
        let lines = tree.unread_in(read, &node);
        if !lines.is_empty() {
            count += lines.len();
            nodes.push(json!({ "id": id, "name": node.name, "lines": lines }));
        }
    }
    let mut worn = build.equipped_items();
    worn.sort_by(|a, b| a.0.cmp(b.0));
    let mut items = Vec::new();
    for (slot, item) in worn {
        let lines: Vec<&str> = item.all_mod_lines().filter(|line| read.is_unread(&line.text)).map(|line| line.text.as_str()).collect();
        if !lines.is_empty() {
            count += lines.len();
            items.push(json!({ "slot": slot, "name": item.name, "lines": lines }));
        }
    }
    Ok(json!({ "count": count, "items": items, "nodes": nodes }))
}

fn get_sidebar(read: &Read) -> Result<Value> {
    let build = read.settled();
    let panel = Panel::new(read, &build)?;
    let mut out = Rows::default();
    if panel.view.outputs.minion.is_some() {
        out.put(18, Some("^7Minion:".into()), None, Value::Null);
        panel.add(&mut out, true);
        out.put(10, None, None, Value::Null);
        out.put(18, Some("^7Player:".into()), None, Value::Null);
    }
    panel.add(&mut out, false);
    Ok(json!({ "rows": out.rows, "warnings": out.warnings, "notCounted": not_counted(read, &build)?, "enemy": enemy(read)?, "rev": read.session.rev }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_numbers_in_the_format_of_a_row() {
        assert_eq!(number_text(Game::Poe2, ".1f", 12345.67, false), "12,345.7");
        assert_eq!(number_text(Game::Poe2, "d%%", -12.9, false), "-12%");
        assert_eq!(number_text(Game::Poe2, "+d%%", 25.0, false), "+25%");
        assert_eq!(number_text(Game::Poe2, ".2f", 3.0, false), "3.00");
        assert_eq!(number_text(Game::Poe1, ".2f", 3.0, false), "3");
        assert_eq!(number_text(Game::Poe1, ".0f", f64::INFINITY, false), "inf");
        assert_eq!(number_text(Game::Poe2, ".3fs", 0.25, false), "0.250s");
    }
}
