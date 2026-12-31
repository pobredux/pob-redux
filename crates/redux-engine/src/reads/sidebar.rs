use redux_core::{Build, Game, Result};
use redux_data::display_stats::{Answered, DisplayStat};
use redux_data::sidebar_words::SidebarWords;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Map, Value};

use super::{Answer, Read};
use crate::bridge::number_text::push_grouped;
use crate::derived::Shown;
use crate::outputs::CalcedView;

pub(super) const METHODS: &[(&str, Answer)] = &[("get_sidebar", get_sidebar), ("build_warnings", build_warnings)];

const DOT_CAP: f64 = 35_791_394.0;
const ANOINTED: [&str; 12] = ["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Ring 3", "Belt", "Graft 1"];
const SKILL_SLOTS: f64 = 9.0;

/// Rows that PoB has no explanation for.
const NOT_EXPLAINED: &[&str] = &[
    "ActiveMinionLimit", "CombinedAvg", "CombinedDPS", "CritMultiplier", "CullingDPS", "FullDPS", "FullDotDPS", "Rage", "ReservationDPS",
    "TotalDot", "TotalDotDPS", "WithBleedDPS", "WithDotDPS", "WithIgniteDPS", "WithPoisonDPS", "minion.AverageDamage",
];
const NOT_EXPLAINED_POE1: &[&str] = &[
    "CombinedAvgToMonsterLife", "Devotion", "Dex", "EnergyShieldLeechGainPerHit", "EnergyShieldLeechGainRate", "EnergyShieldRecoveryCap", "ExplodeChance",
    "Int", "LifeLeechGainPerHit", "LifeUnreserved", "LifeUnreservedPercent", "ManaLeechGainRate", "ManaUnreserved", "MineThrowCount", "MirageDPS", "Str",
    "minion.CombinedDPS", "minion.CullingDPS", "minion.LifeLeechGainRate", "minion.WithIgniteDPS",
];
const NOT_EXPLAINED_POE2: &[&str] = &["CurrentDarkness", "IgniteDamage", "PresenceRadiusMetres"];

/// A build with every number that the sidebar can show.
pub(super) struct Panel<'a> {
    game: Game,
    words: &'a SidebarWords,
    view: CalcedView,
    shown: Shown,
    full: Option<redux_calc::FullDps>,
    flags: FxHashSet<String>,
    /// Numbers that only the sidebar has.
    own: FxHashMap<&'static str, Answered>,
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
pub(super) fn number_text(game: Game, format: &str, value: f64, signed: bool) -> String {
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

/// The same without a comma between thousands, and with every decimal.
pub(super) fn plain_number_text(format: &str, value: f64) -> String {
    number_text(Game::Poe2, format, value, true).replace(',', "")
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
        let mut own = from_the_tree(read, &view);
        own.extend(unreserved_spirit(read, build, &view));
        if let Some(guard) = read.engine.parser().cond_id("AffectedByGuardSkill") {
            own.insert("GuardSkillActive", Answered::Is(view.base.ctx.condition(guard)));
        }
        Ok(Self { game: read.game(), words: read.engine.words().sidebar()?, view, shown, full, flags, own })
    }

    pub(super) fn game(&self) -> Game {
        self.game
    }

    /// Every name with a number or a flag, in PoB's output or in the sidebar only.
    pub(super) fn names(&self) -> Vec<String> {
        let mut out: Vec<String> = self.shown.names().chain(self.own.keys().copied()).map(str::to_string).collect();
        out.extend(self.view.outputs.player.iter().map(|(name, _)| name).filter(|name| !name.contains('.') && !name.starts_with("Step")));
        out.sort_unstable();
        out.dedup();
        out
    }

    pub(super) fn has_minion(&self) -> bool {
        self.shown.has_minion()
    }

    pub(super) fn rows(&self, minion: bool) -> &'a [DisplayStat] {
        if minion { &self.words.minion_rows } else { &self.words.player_rows }
    }

    pub(super) fn number(&self, minion: bool, name: &str) -> Answered {
        if name == "DotDpsCap" {
            return Answered::Number(DOT_CAP);
        }
        if let Some(own) = self.own.get(name).filter(|_| !minion) {
            return own.clone();
        }
        match (name, self.known(minion, name)) {
            // PoB counts rage only for a build that gains it, and a minion's spells always hit.
            ("MaximumRage", Answered::Number(0.0)) => Answered::Nothing,
            ("Rage", Answered::Nothing) if self.number(minion, "MaximumRage") != Answered::Nothing => Answered::Number(0.0),
            ("HitChance", Answered::Nothing) if minion && self.known(true, "Speed") != Answered::Nothing => Answered::Number(100.0),
            (_, own) => own,
        }
    }

    fn known(&self, minion: bool, name: &str) -> Answered {
        match self.shown.stat(minion, name) {
            // PoB has a hit rate only for a skill that does not hit once with each use.
            own if name == "HitSpeed" && own == self.shown.stat(minion, "Speed") => Answered::Nothing,
            Answered::Nothing if !self.shown.knows(minion, name) => {
                let known = if minion { self.view.outputs.minion.as_ref() } else { Some(&self.view.outputs.player) };
                known.and_then(|own| own.get(name)).map_or(Answered::Nothing, Answered::Number)
            }
            own => own,
        }
    }

    pub(super) fn colour<'b>(&'b self, name: &'b str) -> &'b str {
        self.words.colours.get(name).map_or("^7", String::as_str)
    }

    pub(super) fn applies(&self, row: &DisplayStat) -> bool {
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
        let actor = if minion { "minion" } else { "player" };
        let stat = |name: &str| self.number(minion, name);
        for row in self.rows(minion).iter().filter(|row| self.applies(row)) {
            let label = |colour: &str| Some(format!("{colour}{}:", row.label));
            let colour = row.colour.as_deref().map_or("^7", |name| self.colour(name));
            let Some(name) = &row.stat else {
                let holds = row.shown_if.as_ref().is_some_and(|rule| rule.answer(None, &stat).holds());
                match (&row.fixed, &row.value_of) {
                    (Some(fixed), Some(of)) if holds => {
                        let value = if let Answered::Number(own) = stat(of) { own } else { 0.0 };
                        out.put(16, label(colour), Some(format!("^7{value}%^x808080 ({fixed})")), json!({ "stat": of, "actor": actor, "value": value }));
                    }
                    _ if out.ends_with_gap() => {}
                    (_, of) => {
                        let value = of.as_ref().and_then(|of| if let Answered::Number(own) = stat(of) { Some(own) } else { None });
                        out.put(6, None, None, json!({ "stat": of, "actor": actor, "value": value }));
                    }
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
                let breakdown = self.breakdown(row, name, minion);
                let is_open = breakdown.is_some() || row.lists_mods;
                out.put(16, label(colour), Some(text), json!({ "stat": name, "actor": actor, "value": raw, "breakdown": breakdown, "hasBreakdown": is_open }));
            }
            self.warn(out, row, value, &stat);
        }
    }

    fn breakdown(&self, row: &DisplayStat, name: &str, minion: bool) -> Option<String> {
        let actor = if minion { "minion." } else { "" };
        let game = if self.game == Game::Poe1 { NOT_EXPLAINED_POE1 } else { NOT_EXPLAINED_POE2 };
        let is_plain = |list: &[&str]| list.iter().any(|own| own.strip_prefix(actor) == Some(name));
        let is_certain = match name {
            "AverageDamage" => matches!(self.number(minion, "HitChance"), Answered::Number(own) if own < 100.0),
            "PhysicalDamageReduction" => self.number(minion, name) != Answered::Number(0.0),
            _ => true,
        };
        if !is_certain || name.starts_with("Spec:") || is_plain(NOT_EXPLAINED) || is_plain(game) {
            return None;
        }
        let own = row.breakdown.clone().or_else(|| row.child.as_ref().map(|child| format!("{name}.{child}")));
        Some(own.unwrap_or_else(|| name.to_string()))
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

/// Increases that come from passives.
fn from_the_tree(read: &Read, view: &CalcedView) -> FxHashMap<&'static str, Answered> {
    let Some(context) = view.outputs.player.context.as_ref() else { return FxHashMap::default() };
    let store = view.base.mod_db.overlay(&[]);
    let sum = |names: &[&str], everywhere: bool| {
        let mut sum = 0.0;
        for stat in names.iter().flat_map(|name| read.engine.parser().resolve_pob_stat(name, None)) {
            store.for_each_matching(stat, redux_mods::ModType::Inc, context, |value, source| {
                sum += if everywhere || crate::bridge::breakdown::is_passive(source) { value } else { 0.0 };
            });
        }
        Answered::Number(sum)
    };
    [
        ("Spec:LifeInc", sum(&["Life"], read.is_poe2())),
        ("Spec:ManaInc", sum(&["Mana"], false)),
        ("Spec:ArmourInc", sum(&["Armour"], false)),
        ("Spec:EvasionInc", sum(&["Evasion"], false)),
        ("Spec:EnergyShieldInc", sum(&["EnergyShield"], false)),
    ]
    .into_iter()
    .collect()
}

fn unreserved_spirit(read: &Read, build: &Build, view: &CalcedView) -> Vec<(&'static str, Answered)> {
    if !read.is_poe2() {
        return Vec::new();
    }
    let engine = read.engine;
    let tree = engine.tree_for_build(build);
    let Some(context) = view.outputs.player.character_context.as_ref() else { return Vec::new() };
    let shares = redux_calc::skill_reservations(build, Some(tree), engine.skills(), engine.bases(), engine.parser(), &view.base, context);
    let most = view.out.spirit;
    let of = |percent: bool| shares.iter().flatten().filter(|own| own.pool == redux_calc::Pool::Spirit && own.is_percent == percent).map(|own| own.reserved).sum::<f64>();
    let left = most - of(false) - (most * of(true) / 100.0).ceil();
    let percent = if most == 0.0 { Answered::Nothing } else { Answered::Number(left / most * 100.0) };
    vec![("SpiritUnreserved", Answered::Number(left)), ("SpiritUnreservedPercent", percent)]
}

fn add_point_warnings(read: &Read, out: &mut Rows) -> Result<()> {
    let points = &super::build_info::get_build(read)?["points"];
    let number = |name: &str| points[name].as_f64().unwrap_or(0.0);
    for (used, most, what) in [("used", "max", "passive"), ("ascUsed", "ascMax", "ascendancy")] {
        if number(used) > number(most) {
            out.warn(format!("You have too many {what} points allocated"));
        }
    }
    if !read.is_poe2() {
        return Ok(());
    }
    let sets = number("weaponSetCount") as usize;
    let used: Vec<f64> = (1..=sets).map(|set| number(&format!("weaponSet{set}Used"))).collect();
    let most = number("weaponSetMax");
    let (highest, too_many) = (used.iter().copied().fold(0.0, f64::max), used.iter().any(|own| *own > most));
    for (set, own) in used.iter().enumerate().map(|(place, own)| (place + 1, *own)) {
        if own > most {
            out.warn(format!("You have allocated {} too many weapon set {set} passives", own - most));
        } else if !too_many && own < highest {
            out.warn(format!("You have {} Weapon set {set} passives available", highest - own));
        }
    }
    Ok(())
}

/// The slot, and how many more passives the item in it can be anointed with.
fn missing_anoints(read: &Read, build: &Build, slot: &str) -> Option<String> {
    let (_, item) = build.equipped_items().into_iter().find(|(own, _)| *own == slot)?;
    let base = read.engine.bases().for_item(item);
    let lines: Vec<String> = item.all_mod_lines().map(|line| line.text.to_ascii_lowercase()).collect();
    let is_amulet = base.is_some_and(|own| own.item_class == "Amulet");
    if item.base_name.ends_with("Talisman") || !(is_amulet || lines.iter().any(|line| line.contains("can be anointed"))) {
        return None;
    }
    let more = |line: &String| match line.as_str() {
        "can have a second enchantment modifier" => Some(1),
        line => line.strip_prefix("can have ")?.strip_suffix(" additional enchantment modifiers")?.parse::<usize>().ok(),
    };
    let most = 1 + lines.iter().filter_map(more).max().unwrap_or(0);
    let held = lines.iter().filter(|line| line.contains("allocates ") || line.starts_with("1 added passive skill is ") && base.is_some_and(|own| own.sub_type.as_deref() == Some("Blightcore"))).count();
    match most.saturating_sub(held) {
        0 => None,
        1 => Some(slot.into()),
        own => Some(format!("{slot} ({own} missing)")),
    }
}

fn add_gear_warnings(read: &Read, build: &Build, panel: &Panel, out: &mut Rows) {
    if !read.is_poe2() {
        let missing: Vec<String> = ANOINTED.iter().filter_map(|slot| missing_anoints(read, build, slot)).collect();
        if !missing.is_empty() {
            out.warn(format!("You have eligible items missing an anoint: {}", missing.join(", ")));
        }
        return;
    }
    let is_worn_charm = |slot: &str, id: u32| build.items.get(&id).is_some_and(|item| item.base_name.contains("Charm")) && slot.starts_with("Charm");
    let charms = build.active_item_set_ref().map_or(0, |set| {
        set.slots.iter().filter(|(slot, id)| is_worn_charm(slot, **id) && set.active_slots.get(*slot) == Some(&true)).count()
    });
    if let Answered::Number(most) = panel.number(false, "CharmLimit") {
        if charms as f64 > most {
            out.warn(format!("Enabled charms exceed available charm slots ({charms} enabled, {most} available)."));
        }
    }
    let skills = read.engine.skills();
    let takes_a_slot = |gem: &redux_core::Gem| {
        let effect = skills.resolve_effect(&gem.skill_id, &gem.gem_id, gem.variant_id.as_deref(), &gem.name_spec);
        gem.enabled && !effect.is_some_and(|own| own.support || own.from_item || own.from_tree)
    };
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    let used = groups.iter().filter(|group| group.enabled && group.source.is_none() && group.gems.iter().any(takes_a_slot)).count();
    let most = SKILL_SLOTS + read.total("SkillSlots").unwrap_or(0.0);
    if used as f64 > most {
        out.warn(format!("You have too many gem groups allocated. Max allowed is {most}. You have {used} non-item/non-granted gem groups allocated."));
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
        if node.lists_choices && read.is_poe2() {
            count += 1;
            nodes.push(json!({ "id": id, "name": node.name, "lines": [], "choose": true }));
        } else if !lines.is_empty() {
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

fn rows(read: &Read, build: &Build) -> Result<Rows> {
    let panel = Panel::new(read, build)?;
    let mut out = Rows::default();
    if panel.view.outputs.minion.is_some() {
        out.put(18, Some("^7Minion:".into()), None, Value::Null);
        panel.add(&mut out, true);
        out.put(10, None, None, Value::Null);
        out.put(18, Some("^7Player:".into()), None, Value::Null);
    }
    panel.add(&mut out, false);
    add_gear_warnings(read, build, &panel, &mut out);
    add_point_warnings(read, &mut out)?;
    Ok(out)
}

fn plain(text: &str) -> String {
    let mut parts = text.split('^');
    let mut out = parts.next().unwrap_or_default().to_string();
    for part in parts {
        let colour = part.strip_prefix('x').and_then(|rest| rest.split_at_checked(6)).filter(|(code, _)| code.bytes().all(|c| c.is_ascii_hexdigit()));
        match (colour, part.strip_prefix(|c: char| c.is_ascii_digit())) {
            (Some((_, rest)), _) | (None, Some(rest)) => out += rest,
            _ => out.extend(["^", part]),
        }
    }
    out
}

/// The pool each cost is paid from, by the name a warning gives it.
const COSTS: [(&str, &str, &str); 7] = [
    ("Life", "LifeCost", "LifeUnreserved"),
    ("Mana", "ManaCost", "ManaUnreserved"),
    ("Runic Ward", "WardCost", "Ward"),
    ("Rage", "RageCost", "Rage"),
    ("Energy Shield", "ESCost", "EnergyShield"),
    ("Unreserved life%", "LifePercentCost", "LifeUnreservedPercent"),
    ("Unreserved Mana%", "ManaPercentCost", "ManaUnreservedPercent"),
];

/// Names the skills that cost more than the character has. Every skill of the build is calculated for it.
fn cost_warnings(read: &Read, build: &Build) -> Result<Vec<String>> {
    let panel = Panel::new(read, build)?;
    let pool = |name: &str| match panel.number(false, name) {
        Answered::Number(own) => own,
        _ => 0.0,
    };
    let names = read.engine.parser();
    let is_on = |name: &str| names.resolve_pob_stat(name, None).into_iter().any(|stat| panel.view.base.mod_db.overlay(&[]).flag(stat, &panel.view.base.ctx));
    let shielded = !read.is_poe2() && is_on("EnergyShieldProtectsMana");
    let mut lacking: [Vec<String>; COSTS.len()] = Default::default();
    let groups = build.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
    for (index, group) in groups.iter().enumerate() {
        for (place, skill) in read.shown_skills(build, index, group).iter().enumerate().filter(|(_, skill)| !skill.is_disabled) {
            let Some(effect) = read.engine.skills().effects.get(&skill.effect) else { continue };
            let mut chosen = build.clone();
            chosen.main_socket_group = index as u32 + 1;
            let active = build.active_skill_set_ref().map(|set| set.id);
            if let Some(own) = chosen.skill_sets.iter_mut().find(|set| Some(set.id) == active).and_then(|set| set.groups.get_mut(index)) {
                own.main_active_skill = place as u32 + 1;
            }
            let view = read.engine.view_of(&chosen)?;
            let level = group.gems.get(skill.gem).and_then(|gem| effect.levels.get(&gem.level));
            let reserved = |cost: &str| match cost {
                "ManaCost" => level.and_then(|own| own.mana_reservation_percent).map(|share| (pool("Mana") * share / 100.0).ceil()),
                "LifeCost" => level.and_then(|own| own.life_reservation_percent).map(|share| (pool("Life") * share / 100.0).ceil()),
                _ => None,
            };
            let costs = &view.outputs.player;
            for ((_, cost, from), out) in COSTS.iter().zip(&mut lacking) {
                let shield = if shielded && *cost == "ManaCost" { pool("EnergyShield") } else { 0.0 };
                // PoB gives a share of the pool as a cost of zero to every skill with a cost.
                let needs = costs.get(cost).or_else(|| cost.strip_suffix("PercentCost").and_then(|pool| costs.get(&format!("{pool}Cost"))).map(|_| 0.0));
                if needs.is_some_and(|needs| shield + pool(from) + reserved(cost).unwrap_or(0.0) < needs) {
                    out.push(effect.name.clone());
                }
            }
        }
    }
    let line = |((name, ..), skills): (&(&str, &str, &str), Vec<String>)| {
        let name = if shielded && *name == "Mana" { "Energy Shield and Mana" } else { name };
        (!skills.is_empty()).then(|| format!("You do not have enough {name} to use: {}", skills.join(", ")))
    };
    Ok(COSTS.iter().zip(lacking).filter_map(line).collect())
}

fn build_warnings(read: &Read) -> Result<Value> {
    let build = read.settled();
    let mut warnings: Vec<String> = rows(read, &build)?.warnings.iter().map(|line| plain(line)).collect();
    warnings.extend(cost_warnings(read, &build)?);
    let index = build.main_group_index();
    let group = build.active_skill_set_ref().and_then(|set| set.groups.get(index));
    let main = group.and_then(|group| read.shown_skills(&build, index, group).into_iter().nth(group.main_active_skill.max(1) as usize - 1));
    Ok(json!({ "warnings": warnings, "mainSkillDisabled": main.and_then(|own| own.why_disabled) }))
}

fn get_sidebar(read: &Read) -> Result<Value> {
    let build = read.settled();
    let out = rows(read, &build)?;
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
