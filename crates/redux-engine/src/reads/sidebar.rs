use redux_core::{Build, Game, Result};
use redux_data::display_stats::{Answered, DisplayStat};
use redux_data::sidebar_words::SidebarWords;
use rustc_hash::{FxHashMap, FxHashSet};
use serde_json::{json, Map, Value};

use super::skills::Groups;
use super::{Answer, Read};
use crate::bridge::number_text::push_grouped;
use crate::derived::Shown;
use crate::outputs::CalcedView;

pub(super) const METHODS: &[(&str, Answer)] = &[("get_sidebar", get_sidebar), ("build_warnings", build_warnings)];

const DOT_CAP: f64 = 35_791_394.0;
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

const STARTS_OTHER_SKILLS: [&str; 4] = ["Spellslinger", "Call to Arms", "Automation", "Autoexertion"];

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
    shields_mana: bool,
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
    full_number_text(format, value, true).replace(',', "")
}

/// The same with every decimal, in both games.
pub(super) fn full_number_text(format: &str, value: f64, signed: bool) -> String {
    number_text(Game::Poe2, format, value, signed)
}

/// The numbers of a build that searches weigh, without what only the sidebar shows.
pub(crate) struct Tally {
    view: CalcedView,
    shown: Shown,
    full: Option<redux_calc::FullDps>,
}

impl Tally {
    pub(crate) fn new(engine: &crate::ReduxEngine, build: &Build) -> Result<Self> {
        let view = engine.view_of(build)?;
        let full = engine.full_dps(build);
        let mut shown = engine.shown(build, &view)?;
        shown.add_full_dps(full.as_ref());
        Ok(Self { view, shown, full })
    }

    pub(crate) fn number(&self, minion: bool, name: &str) -> f64 {
        if let Answered::Number(own) = known(&self.shown, &self.view, minion, name) { own } else { 0.0 }
    }

    pub(crate) fn full_dps(&self) -> Option<f64> {
        self.full.as_ref().map(|full| full.total)
    }
}

fn known(shown: &Shown, view: &CalcedView, minion: bool, name: &str) -> Answered {
    match shown.stat(minion, name) {
        // PoB has a hit rate only for a skill that does not hit once with each use.
        own if name == "HitSpeed" && own == shown.stat(minion, "Speed") => Answered::Nothing,
        Answered::Nothing if !shown.knows(minion, name) => {
            let known = if minion { view.outputs.minion.as_ref() } else { Some(&view.outputs.player) };
            known.and_then(|own| own.get(name)).map_or(Answered::Nothing, Answered::Number)
        }
        own => own,
    }
}

impl<'a> Panel<'a> {
    pub(super) fn new(read: &Read<'a>, build: &Build) -> Result<Self> {
        Self::with_full_dps(read, build, read.engine.full_dps(build))
    }

    /// The same, but the Full DPS stays 0.
    pub(super) fn without_full_dps(read: &Read<'a>, build: &Build) -> Result<Self> {
        Self::with_full_dps(read, build, None)
    }

    fn with_full_dps(read: &Read<'a>, build: &Build, full: Option<redux_calc::FullDps>) -> Result<Self> {
        let view = read.engine.view_of(build)?;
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
                let effect = skills.effects.get(&own.effect);
                flags.extend(effect.into_iter().flat_map(|own| own.base_flags.iter().cloned()));
                if view.out.mirage_hit_dps + view.out.mirage_dot_dps > 0.0 {
                    let helpers = [("SupportSacredWisps", "wisp"), ("SupportMirageArcher", "mirageArcher")];
                    flags.extend(helpers.into_iter().filter(|(support, _)| own.supports.iter().any(|id| id == support)).map(|(_, flag)| flag.to_string()));
                }
                if effect.is_some_and(|own| STARTS_OTHER_SKILLS.contains(&own.name.as_str())) {
                    flags.insert("skipEffectiveRate".into());
                }
                let limit = effect.filter(|_| shown.has_minion()).and_then(|own| match own.id.starts_with("RaiseSpectre") {
                    true => Some("ActiveSpectreLimit"),
                    false => own.minion_list.iter().find_map(|kind| skills.minions.get(kind)?.limit.as_deref()),
                });
                if let Some(limit) = limit {
                    shown.add_minion_limit(&view, read.engine.parser(), limit);
                }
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
        for (flag, is_on) in [("poison", view.out.poison_dps > 0.0), ("removesDecay", view.base.skill.removes_decay)] {
            if is_on {
                flags.insert(flag.into());
            }
        }
        let decay = view.outputs.player.character_context.as_ref().and_then(|settled| redux_calc::decay_of_build(build, read.engine.skills(), read.engine.parser(), &view.base, settled));
        if let Some(decay) = decay {
            flags.insert("decayInteraction".into());
            shown.add_decay(decay);
        }
        if shown.is_unusable() {
            flags.clear();
        }
        let mut own = from_the_tree(read, build, &view);
        own.extend(unreserved_spirit(read, build, &view));
        if let Some(guard) = read.engine.parser().cond_id("AffectedByGuardSkill") {
            own.insert("GuardSkillActive", Answered::Is(view.base.ctx.condition(guard)));
        }
        let numbers = super::items::Numbers::new(read.engine, &view, build);
        let needs = read.attribute_needs(build, &numbers)?;
        own.extend(needs.iter().flat_map(super::requirements::Highest::answers));
        let precise = "Precise Technique";
        let is_taken = read.engine.tree_for_build(build).keystone_by_name(precise).is_some_and(|node| build.active_spec_ref().is_some_and(|spec| spec.allocated.contains(&node.id)));
        if skill.is_attack && (is_taken || numbers.flag(&format!("{}{precise}", redux_data::mod_cache::KEYSTONE))) {
            own.insert("PreciseTechnique", Answered::Is(true));
        }
        let shields_mana = read.game() == Game::Poe1 && numbers.flag("EnergyShieldProtectsMana");
        let mut panel = Self { game: read.game(), words: read.engine.words().sidebar()?, view, shown, full, flags, own, shields_mana };
        for (pool, cost, warning) in [("Life", "LifeCost", "LifeCostWarning"), ("Mana", "ManaCost", "ManaCostWarning")] {
            if panel.value(false, cost) > panel.left_to_pay(pool) {
                panel.own.insert(warning, Answered::Is(true));
            }
        }
        Ok(panel)
    }

    pub(super) fn shields_mana(&self) -> bool {
        self.shields_mana
    }

    pub(super) fn skill_slots(&self) -> f64 {
        SKILL_SLOTS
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

    pub(super) fn flags(&self) -> &FxHashSet<String> {
        &self.flags
    }

    pub(super) fn view(&self) -> &CalcedView {
        &self.view
    }

    pub(super) fn shows_average(&self) -> bool {
        self.view.base.skill.show_average
    }

    pub(super) fn has_skill_flag(&self, name: &str) -> bool {
        self.flags.contains(name)
    }

    pub(super) fn has_full_dps(&self) -> bool {
        self.full.is_some()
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
            ("ManaUnreservedPercent", _) if !minion && self.view.out.mana == 0.0 => Answered::Nothing,
            ("WardRecovery", Answered::Nothing) => Answered::Number(0.0),
            ("MaximumRage", Answered::Number(0.0)) => Answered::Nothing,
            ("Rage", Answered::Nothing) if self.number(minion, "MaximumRage") != Answered::Nothing => Answered::Number(0.0),
            ("HitChance", Answered::Nothing) if minion && self.known(true, "Speed") != Answered::Nothing => Answered::Number(100.0),
            (_, own) => own,
        }
    }

    fn known(&self, minion: bool, name: &str) -> Answered {
        known(&self.shown, &self.view, minion, name)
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
                let is_open = breakdown.is_some() || row.mod_names.is_some();
                out.put(16, label(colour), Some(text), json!({ "stat": name, "actor": actor, "value": raw, "breakdown": breakdown, "hasBreakdown": is_open }));
            }
            self.warn(out, row, value, &stat);
        }
    }

    pub(super) fn breakdown(&self, row: &DisplayStat, name: &str, minion: bool) -> Option<String> {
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

/// Passives with an increase to several defences at once, which PoB does not add to the increase of each.
fn shared_defences(read: &Read, build: &Build) -> Result<Vec<(u32, f64, String)>> {
    let data = read.engine.words().items(read.game())?;
    let Some(spec) = build.active_spec_ref() else { return Ok(Vec::new()) };
    let lines = spec.resolved_stat_lines(read.engine.tree_for_build(build), build.active_weapon_set(), &build.class_name, &build.ascend_class_name);
    let of_line = |(node, line): (u32, String)| {
        let parsed = data.parse(&line);
        let shared = parsed.mods.iter().flatten().filter(|m| &*m.kind == "INC" && matches!(&*m.name, "Defences" | "ArmourAndEnergyShield" | "EvasionAndEnergyShield"));
        shared.filter_map(|m| Some((node, m.value.as_num()?, m.name.to_string()))).collect::<Vec<_>>()
    };
    Ok(lines.into_iter().flat_map(of_line).collect())
}

/// Increases that come from passives.
fn from_the_tree(read: &Read, build: &Build, view: &CalcedView) -> FxHashMap<&'static str, Answered> {
    let Some(context) = view.outputs.player.character_context.as_ref() else { return FxHashMap::default() };
    let store = view.base.mod_db.overlay(&[]);
    let shared = shared_defences(read, build).unwrap_or_default();
    let tree = read.engine.tree_for_build(build);
    let is_cluster_notable = |source: u32| !read.is_poe2() && source.checked_sub(250_000).and_then(|id| tree.node_by_id(id)).is_some_and(|node| node.kind == redux_core::NodeKind::Notable);
    let sum = |names: &[&str], everywhere: bool| {
        let covers = |name: &str| names.iter().any(|own| ["Armour", "Evasion", "EnergyShield"].contains(own) && (name == "Defences" || name.contains(own)));
        let mut sum = 0.0;
        for stat in names.iter().flat_map(|name| read.engine.parser().resolve_pob_stat(name, None)) {
            store.for_each_matching(stat, redux_mods::ModType::Inc, context, |value, source| {
                let left_out = shared.iter().any(|(node, own, name)| *node == source && *own == value && covers(name));
                sum += if everywhere || !left_out && (crate::bridge::breakdown::is_passive(source) || is_cluster_notable(source)) { value } else { 0.0 };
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
    let Some(shares) = redux_calc::skill_reservations(build, Some(tree), engine.skills(), engine.bases(), engine.parser(), &view.base, context) else {
        return Vec::new();
    };
    let most = view.out.spirit;
    let of = |percent: bool| shares.iter().filter(|own| own.pool == redux_calc::Pool::Spirit && own.is_percent == percent).map(|own| own.reserved).sum::<f64>();
    let left = most - of(false) - (most * of(true) / 100.0).ceil();
    let percent = if most == 0.0 { Answered::Nothing } else { Answered::Number(left / most * 100.0) };
    vec![("SpiritUnreserved", Answered::Number(left)), ("SpiritUnreservedPercent", percent), ("SpiritReserved", Answered::Number((most - left).min(most)))]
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

fn add_gear_warnings(read: &Read, build: &Build, panel: &Panel, out: &mut Rows) {
    if !read.is_poe2() {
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
}

pub(super) fn enemy(read: &Read) -> Result<Value> {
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
    const DESCRIBED: [(&str, &str); 7] = [
        ("enemyLevel", "level"), ("enemyArmour", "armour"), ("enemyEvasion", "evasion"), ("enemyFireResist", "fire"),
        ("enemyColdResist", "cold"), ("enemyLightningResist", "lightning"), ("enemyChaosResist", "chaos"),
    ];
    // A save leaves out what equals its default.
    let set = read.build.active_config_set_ref();
    let default = |name: &str| {
        let shown = set.and_then(|set| set.placeholders.get(name)).map(super::sets::json_of);
        shown.or_else(|| read.engine.words().config().ok()?.default_of(name).cloned())?.as_f64()
    };
    let shown = DESCRIBED.map(|(name, _)| input(name).map_or_else(|| default(name), |own| own.as_f64()));
    let describes = |own: &&Value| {
        let tier = if own["pinnacle"] == true { "Pinnacle" } else { "Boss" };
        boss == tier && DESCRIBED.iter().zip(shown).all(|((_, part), shown)| shown == own[*part].as_f64())
    };
    let bosses = listed["bosses"].as_array().map_or(&[][..], Vec::as_slice);
    let is_picked = DESCRIBED.iter().any(|(name, _)| input(name).is_some());
    let picked = bosses.iter().find(describes).filter(|_| is_picked);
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
    let mut ids: std::collections::BTreeSet<_> = tree.taken.iter().copied().collect();
    ids.extend(read.granted_passives(tree.tree)?);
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
    let mut worn: Vec<(String, &redux_core::Item)> = build.equipped_items().into_iter().filter(|(slot, _)| *slot != "Jewel").map(|(slot, item)| (super::skills::used_slot(slot).to_string(), item)).collect();
    worn.retain(|(slot, _)| !slot.starts_with("Flask") && !slot.starts_with("Charm"));
    worn.extend(build.active_jewels().into_iter().map(|(node, item)| (format!("Jewel {node}"), item)));
    worn.sort_by(|a, b| a.0.cmp(&b.0));
    let mut items = Vec::new();
    for (slot, item) in worn {
        let Some(item) = read.read_item(item)? else { continue };
        let lines = item.lines_not_counted(read.is_poe2());
        if !lines.is_empty() {
            count += lines.len();
            items.push(json!({ "slot": slot, "name": item.name, "lines": lines }));
        }
    }
    Ok(json!({ "count": count, "items": items, "nodes": nodes }))
}

fn add_warnings(read: &Read, build: &Build, panel: &Panel, groups: &Groups, out: &mut Rows) -> Result<()> {
    for line in read.cost_warnings(build, panel, groups)? {
        out.warn(line);
    }
    add_gear_warnings(read, build, panel, out);
    for line in read.item_warnings(build, panel, groups)? {
        out.warn(line);
    }
    add_point_warnings(read, out)?;
    for line in read.mercenary_warnings(groups)? {
        out.warn(line);
    }
    Ok(())
}

/// The warnings of the sidebar.
pub(super) fn warnings(read: &Read, build: &Build, panel: &Panel, groups: &Groups) -> Result<Vec<String>> {
    let mut out = Rows::default();
    if panel.view.outputs.minion.is_some() {
        panel.add(&mut out, true);
    }
    panel.add(&mut out, false);
    add_warnings(read, build, panel, groups, &mut out)?;
    Ok(out.warnings)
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

fn build_warnings(read: &Read) -> Result<Value> {
    let build = read.settled();
    let panel = Panel::new(read, &build)?;
    let warnings: Vec<String> = warnings(read, &build, &panel, &read.groups(&build)?)?.iter().map(|line| plain(line)).collect();
    let index = build.main_group_index();
    let group = build.active_skill_set_ref().and_then(|set| set.groups.get(index));
    let main = group.and_then(|group| read.shown_skills(&build, index, group).into_iter().nth(group.main_active_skill.max(1) as usize - 1));
    Ok(json!({ "warnings": warnings, "mainSkillDisabled": main.and_then(|own| own.why_disabled) }))
}

pub(super) fn get_sidebar(read: &Read) -> Result<Value> {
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
    add_warnings(read, &build, &panel, &read.groups(&build)?, &mut out)?;
    Ok(json!({ "rows": out.rows, "warnings": out.warnings, "notCounted": not_counted(read, &build)?, "enemy": enemy(read)?, "rev": read.session.rev }))
}

pub(super) use super::gem_tooltip::without_colours;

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
