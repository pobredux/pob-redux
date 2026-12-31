use std::collections::{BTreeMap, BTreeSet};

use redux_calc::group_skills::GroupSkill;
use redux_calc::{CalcedBase, GemStanding, GemStandings};
use redux_core::{Build, Gem, Result};
use redux_data::describe::{six_digits, LevelNumbers, SkillPartText, SkillText, SkillTexts};
use redux_data::skills::{GemQuality, GrantedEffectDef};
use serde_json::{json, Value};

use super::gems::ListedGem;
use super::sidebar::Panel;
use super::{comparison, wrong, Answer, Read};
use super::damage::changed;

pub(super) const METHODS: &[(&str, Answer)] = &[("gem_tooltip", gem_tooltip), ("skill_info", skill_info)];

const BIG: u32 = 18;
const TITLE: u32 = 24;
const SMALL_CAPS: &str = "FONTIN SC";

const MAGIC: &str = "^x8888FF";
const UNIQUE: &str = "^xAF6025";
const GEM_POE1: &str = "^x1AA29B";
const GEM_POE2: &str = "^x74CABF";
const GEM_INFO: &str = "^x6F9A98";
const GEM_DESCRIPTION: &str = "^xBAAD85";
const ENCHANTED: &str = "^xB8DAF1";
const UNSUPPORTED: &str = "^xF05050";
const WARNING: &str = "^xFF9922";
const NEGATIVE: &str = "^xDD0022";
const GREY: &str = "^x7F7F7F";
const NOT_SUPPORTED: &str = " ^8(not calculated)";

const RESERVATIONS: [(&str, &str); 4] =
    [("manaReservationFlat", "Mana"), ("manaReservationPercent", "ManaPercent"), ("lifeReservationFlat", "Life"), ("lifeReservationPercent", "LifePercent")];

/// The lines of a tooltip, in the shape the app draws.
struct Lines {
    list: Vec<Value>,
    is_centered: bool,
    /// PoE2's tooltips carry a colour over to the next line and end each coloured line with white.
    carries_colour: bool,
}

/// The last colour a text leaves on, when it is not white.
fn colour_after<'a>(text: &'a str, before: Option<&'a str>) -> Option<&'a str> {
    let mut colour = before;
    for (at, _) in text.match_indices('^') {
        match text.as_bytes().get(at + 1) {
            Some(b'x') if text.get(at + 2..at + 8).is_some_and(|code| code.bytes().all(|byte| byte.is_ascii_hexdigit())) => colour = text.get(at..at + 8),
            Some(b'7') => colour = None,
            _ => {}
        }
    }
    colour
}

impl Lines {
    fn add(&mut self, size: u32, text: &str, font: &str) {
        let mut colour: Option<String> = None;
        for line in text.split('\n') {
            let mut shown = colour.as_deref().unwrap_or_default().to_string() + line;
            if self.carries_colour {
                colour = colour_after(&shown, None).map(str::to_string);
                if colour.is_some() {
                    shown.push_str("^7");
                }
            }
            self.list.push(json!({ "size": size, "text": shown, "center": self.is_centered, "sep": false, "font": font }));
        }
    }

    fn big(&mut self, text: &str) {
        self.add(BIG, text, SMALL_CAPS);
    }

    fn separate(&mut self, size: u32) {
        if self.list.last().is_none_or(|own| own["sep"] != true) {
            self.list.push(json!({ "size": size, "text": "", "center": false, "sep": true, "font": null }));
        }
    }
}

fn at(levels: &LevelNumbers, name: &str, level: u32) -> Option<f64> {
    *levels.get(name)?.get(level.checked_sub(1)? as usize)?
}

fn whole(value: f64) -> i64 {
    value.trunc() as i64
}

fn two_places(value: f64) -> f64 {
    (value * 100.0 + 0.5).floor() / 100.0
}

/// A gem as its tooltip shows it.
struct ShownGem<'a> {
    listed: &'a ListedGem,
    gem: Gem,
    /// What the calculation makes of it, for a gem that takes part.
    standing: Option<GemStanding>,
    /// The name of the minion it brings, for a gem that is named after it.
    minion: Option<String>,
    /// The skill it gives its group, for a gem that takes part.
    skill: Option<GroupSkill>,
    is_max: bool,
    /// Its place in the group it is socketed in.
    at: Option<usize>,
}

impl ShownGem<'_> {
    fn level(&self) -> u32 {
        self.standing.map_or(self.gem.level, |own| own.level)
    }

    fn quality(&self) -> GemQuality {
        self.standing.map_or(GemQuality::from(self.gem.quality), |own| own.quality)
    }
}

struct Writer<'a, 'b> {
    read: &'a Read<'b>,
    texts: &'a SkillTexts,
    own: ShownGem<'a>,
    extra_quality: bool,
    /// Without what the app adds to PoB's tooltip.
    is_plain: bool,
    lines: Lines,
}

impl Writer<'_, '_> {
    fn cost(&self, text: &SkillText, level: u32) -> Option<String> {
        let own = self.texts.resources.iter().filter_map(|resource| {
            let value = at(&text.levels, &format!("cost.{}", resource.name), level)?;
            Some(resource.text.replace("{0}", &six_digits(two_places(value / resource.divisor))))
        });
        let own: Vec<String> = own.collect();
        (!own.is_empty()).then(|| own.join(", "))
    }

    fn stats_of(&self, effect: &GrantedEffectDef, part: u32) -> BTreeMap<String, f64> {
        let quality = GemQuality { extra_effect: self.extra_quality, ..self.own.quality() };
        let (stats, _) = self.read.engine.skills().eval_stat_set_stats(self.read.game(), effect, part, self.own.level(), quality, self.read.build.level);
        stats.into_iter().collect()
    }

    fn describe(&mut self, effect: &GrantedEffectDef, part: &SkillPartText, stats: &BTreeMap<String, f64>) {
        let enchanted: BTreeSet<&String> = effect.extra_quality_stats.iter().filter(|_| self.extra_quality && self.read.is_poe2()).map(|(stat, _)| stat).collect();
        let described = self.texts.words.describe(stats, &part.scope);
        for own in &described {
            // PoB keeps one stat for each different line.
            let is_known = part.known_stats.contains(&own.stat) || self.texts.known_stats.contains(&own.stat);
            let text = match is_known {
                true => format!("{}{}", if enchanted.contains(&own.stat) { ENCHANTED } else { MAGIC }, own.line),
                false => format!("{UNSUPPORTED}{}{NOT_SUPPORTED}", own.line),
            };
            self.lines.big(&text);
        }
    }

    fn requirements(&mut self, level: u32) {
        let is_poe2 = self.read.is_poe2();
        let held = self.read.engine.outputs().map(|own| ["Str", "Dex", "Int"].map(|name| own.player.get(name).unwrap_or(0.0))).unwrap_or_default();
        let (label, least) = if is_poe2 { ("^7", 7.0) } else { (GREY, 14.0) };
        let short = |is_short: bool| if is_short { NEGATIVE } else { "^7" };
        let mut own = Vec::new();
        if level > 0 {
            own.push(format!("{label}Level {}{level}", short(level > self.read.build.level)));
        }
        let needed = self.own.listed.needed_attributes(self.read, self.own.gem.level);
        for ((name, need), held) in ["Str", "Dex", "Int"].into_iter().zip(needed).zip(held) {
            if need > least || need > held {
                own.push(format!("{}{} {label}{name}", short(need > held), whole(need)));
            }
        }
        if own.is_empty() {
            return;
        }
        if is_poe2 {
            self.lines.big(&format!("   {GREY}Requires: {}", own.join("^7, ")));
        } else {
            self.lines.big(&format!("{GREY}Requires {}", own.join(&format!("{GREY}, "))));
            self.lines.separate(10);
        }
    }
}

/// PoE2's tooltip.
impl Writer<'_, '_> {
    fn info(&mut self, label: &str, value: &str) {
        self.lines.big(&format!("{GEM_INFO}   {label}: ^7{value}"));
    }

    fn tier(&mut self) {
        let listed = self.own.listed;
        let Some(tier) = listed.row.tier.filter(|tier| *tier > 0) else { return };
        if self.is_plain {
            return self.info("Tier", &tier.to_string());
        }
        let Some(uncut) = listed.uncut() else { return };
        self.info("Cut from", &uncut);
        if listed.is_support {
            if let Some(level) = listed.needed_level(self.read) {
                self.info("Drops from", &format!("Level {level}"));
            }
            return;
        }
        let tier = u32::try_from(tier).unwrap_or(0);
        let level = listed.level_requirement(self.read, tier).unwrap_or(0);
        let mut parts: Vec<String> = (level > 1).then(|| format!("Level {level}")).into_iter().collect();
        let needed = ["Str", "Dex", "Int"].into_iter().zip(listed.needed_attributes(self.read, tier));
        parts.extend(needed.filter(|(_, value)| *value > 0.0).map(|(name, value)| format!("{} {name}", whole(value))));
        if !parts.is_empty() {
            self.info("Minimum to use", &parts.join(", "));
        }
    }

    fn level_sources(&mut self) {
        let own = i64::from(self.own.gem.level);
        let standing = self.own.standing;
        let global = standing.map_or(0, |own| whole(own.level_parts.global + own.level_parts.item));
        let corrupted = if standing.is_some() || self.own.gem.corrupted { i64::from(self.own.gem.corrupt_level) } else { 0 };
        let shown = i64::from(self.own.level());
        let total = shown.max(own + corrupted);
        let is_max = if self.own.is_max { " (Max)" } else { "" };
        if corrupted == 0 && global <= 0 && shown - own - corrupted <= 0 {
            self.info("Level", &format!("{total}{is_max}"));
            return;
        }
        self.info("Level", &format!("{MAGIC}{total}"));
        self.lines.big(&format!("   ^7{own} Levels from Gem{is_max}"));
        if corrupted != 0 {
            self.lines.big(&format!("{MAGIC}   {corrupted:+} Level from Corruption"));
        }
        let left = total - own - corrupted;
        if global > 0 {
            self.lines.big(&format!("{MAGIC}   +{global} Levels from Global Modifiers"));
        }
        let supports = left - global.max(0);
        if supports > 0 {
            self.lines.big(&format!("{MAGIC}   +{supports} Levels from Supports"));
        }
    }

    fn quality_sources(&mut self) {
        let shown = i64::from(self.own.quality().percent);
        if shown <= 0 {
            return;
        }
        let own = i64::from(self.own.gem.quality);
        let global = self.own.standing.map_or(0, |own| (own.quality_parts.global + own.quality_parts.item).floor() as i64);
        if own > 0 {
            self.info("Quality", &format!("{MAGIC}+{own}%"));
        }
        if global > 0 {
            self.lines.big(&format!("{MAGIC}   +{global}% Quality from Global Modifiers"));
        }
        if shown - global - own > 0 {
            self.lines.big(&format!("{MAGIC}   +{}% Quality from Supports", shown - global - own));
        }
    }

    fn effect_info(&mut self, effect: &GrantedEffectDef, text: &SkillText, is_first: bool) {
        let level = self.own.level();
        let row = |name: &str| at(&text.levels, name, level);
        if !effect.hidden && !self.own.listed.is_lineage(self.read) {
            self.tier();
        }
        if is_first && !effect.support {
            self.level_sources();
            self.quality_sources();
        }
        let minion = self.own.gem.skill_minion.as_ref().and_then(|id| self.read.engine.skills().minions.get(id));
        let name = &self.own.gem.name_spec;
        let spirit = minion.filter(|_| name.starts_with("Spectre:")).and_then(|own| own.spectre_reservation).or_else(|| row("spiritReservationFlat"));
        let spirit_share = minion.filter(|_| name.starts_with("Companion:")).and_then(|own| own.companion_reservation).or_else(|| row("spiritReservationPercent"));
        if effect.support {
            let share = |value: f64| format!("{}%", whole(value + 100.0));
            match (row("manaMultiplier"), row("reservationMultiplier")) {
                (Some(mana), Some(reservation)) if mana == reservation => self.info("Cost & Reservation Multiplier", &share(mana)),
                (_, Some(reservation)) => self.info("Reservation Multiplier", &share(reservation)),
                (Some(mana), None) => self.info("Cost Multiplier", &share(mana)),
                (None, None) => {}
            }
            if let Some(spirit) = row("spiritReservationFlat") {
                self.info("Additional Reservation", &format!("{} Spirit", whole(spirit)));
            }
        } else {
            if let Some(spirit) = spirit {
                self.info("Reservation", &format!("{} Spirit", whole(spirit)));
            }
            if let Some(share) = spirit_share {
                self.info("Reservation", &format!("{share:.1}% Spirit"));
            }
            if let Some(cost) = self.cost(text, level) {
                self.info("Cost", &cost);
            }
        }
        if let Some(cooldown) = row("cooldown") {
            let uses = row("storedUses").filter(|uses| *uses > 1.0).map(|uses| format!(" ({} uses)", whole(uses))).unwrap_or_default();
            self.info("Cooldown Time", &format!("{cooldown:.2} sec{uses}"));
        }
        if self.own.listed.row.tags.iter().any(|tag| tag == "attack") {
            if let Some(speed) = row("attackSpeedMultiplier") {
                self.info("Attack Speed", &format!("{}% of base", whole(speed + 100.0)));
            }
            if let Some(time) = row("attackTime") {
                self.info("Attack Time", &format!("{:.2} sec", time / 1000.0));
            }
            if let Some(damage) = row("baseMultiplier") {
                self.info("Attack Damage", &format!("{}% of base", six_digits(damage * 100.0)));
            }
        } else if !effect.hidden {
            match text.cast_time.filter(|time| *time > 0.0) {
                Some(time) => self.info("Cast Time", &format!("{time:.2} sec")),
                None => self.info("Cast Time", "Instant"),
            }
        }
        if let Some(chance) = row("critChance") {
            self.info("Critical Hit Chance", &format!("{chance:.2}%"));
        }
        if is_first {
            self.requirements(effect.levels.get(&self.own.gem.level).map_or(1, |own| own.level_requirement));
        }
        if let Some(weapons) = self.own.listed.row.weapons.as_ref().filter(|_| !effect.hidden) {
            self.lines.big(&format!("   {GREY}Requires: ^7{weapons}"));
        }
        self.lines.is_centered = true;
        if let Some(description) = &text.description {
            self.lines.separate(10);
            self.lines.add(BIG, &format!("{GEM_DESCRIPTION}{description}"), "FONTIN ITALIC");
        }
        if self.own.gem.corrupted && !(self.own.standing.is_some() && self.own.listed.is_support) {
            self.lines.separate(10);
            self.lines.big(&format!("{NEGATIVE}Corrupted"));
        }
    }

    fn effect_parts(&mut self, effect: &GrantedEffectDef, text: &SkillText, has_labels: bool) {
        for (place, part) in text.parts.iter().enumerate() {
            if !(place == 0 && part.label == text.name) && !part.label.is_empty() && has_labels {
                self.lines.separate(10);
                self.lines.add(TITLE, &format!("{GEM_POE2}{}", part.label), SMALL_CAPS);
                self.lines.separate(10);
            }
            let row = |name: &str| at(&part.levels, name, self.own.level()).or_else(|| at(&part.levels, name, 1));
            let (crit, damage) = (row("critChance"), row("baseMultiplier"));
            if let Some(chance) = crit {
                self.lines.big(&format!("{GEM_INFO}Critical Hit Chance: ^7{chance:.2}%"));
            }
            if let Some(damage) = damage {
                self.lines.big(&format!("{GEM_INFO}Attack Damage: ^7{}%", whole(damage * 100.0)));
            }
            if has_labels {
                self.lines.separate(10);
            }
            let stats = self.stats_of(effect, place as u32 + 1);
            self.describe(effect, part, &stats);
        }
    }

    fn write_poe2(&mut self, effect: &GrantedEffectDef, text: &SkillText, more: &[(&GrantedEffectDef, &SkillText)]) {
        let listed = self.own.listed;
        let indent = if effect.support { "    " } else { "            " };
        let name = self.own.minion.as_ref().filter(|_| self.own.standing.is_some()).unwrap_or(&listed.row.name);
        self.lines.add(TITLE, &format!("{GEM_POE2}{indent}{name}"), SMALL_CAPS);
        let indent = if effect.support { "      " } else { "                  " };
        self.lines.big(&format!("{GEM_INFO}{indent}{}", listed.row.kind.as_deref().unwrap_or_default()));
        self.lines.separate(8);
        if listed.is_legacy {
            self.lines.big(&format!("{WARNING}   Legacy Gem"));
            self.lines.big(&format!("{WARNING}   Gem only exists in Standard League"));
        }
        if let Some(tags) = listed.row.tag_text.as_ref().filter(|tags| !tags.is_empty()) {
            self.lines.add(BIG, &format!("   {GREY}{tags}"), "FONTIN");
        }
        if let Some(family) = &listed.row.family {
            self.info("Category", family);
        }
        self.effect_info(effect, text, true);
        self.effect_parts(effect, text, true);
        for (effect, text) in more {
            if effect.support {
                self.effect_parts(effect, text, false);
                continue;
            }
            if !text.name.is_empty() {
                self.lines.separate(10);
                self.lines.add(TITLE, &format!("{GEM_POE2}{}", text.name), SMALL_CAPS);
            }
            self.lines.separate(10);
            self.effect_info(effect, text, false);
            self.effect_parts(effect, text, true);
        }
    }
}

/// PoE1's tooltip.
impl Writer<'_, '_> {
    fn grey(&mut self, label: &str, value: &str) {
        self.lines.big(&format!("{GREY}{label}: ^7{value}"));
    }

    fn levels_poe1(&mut self) {
        let own = self.own.gem.level;
        let is_max = if self.own.is_max { " (Max)" } else { "" };
        let parts = self.own.standing.map(|own| own.level_parts).unwrap_or_default();
        let sources = [(whole(parts.item), "Item"), (whole(parts.global), "Global Modifiers"), (whole(parts.support), "Supports")];
        if sources.iter().all(|(value, _)| *value == 0) {
            self.grey("Level", &format!("{own}{is_max}"));
            return;
        }
        let shown = self.own.level();
        self.lines.big(&format!("{GREY}Level: {MAGIC}{shown}"));
        self.lines.big(&format!("^7{own} Levels from Gem{is_max}"));
        self.sources(&sources, " Levels");
        if i64::from(shown) != i64::from(own) + sources.iter().map(|(value, _)| value).sum::<i64>() {
            self.lines.big(&format!("{GREY}Limited to Level {shown}"));
        }
    }

    fn sources(&mut self, sources: &[(i64, &str)], what: &str) {
        for (value, source) in sources.iter().filter(|(value, _)| *value != 0) {
            let colour = if *value > 0 { MAGIC } else { WARNING };
            self.lines.big(&format!("{colour}{value:+}{what} from {source}"));
        }
    }

    fn reservation(&self, text: &SkillText, level: u32) -> Option<String> {
        let own = RESERVATIONS.iter().filter_map(|(name, resource)| {
            let value = at(&text.levels, name, level)?;
            let resource = self.texts.resources.iter().find(|own| own.name == *resource)?;
            Some(resource.text.replace("{0}", &whole(value).to_string()))
        });
        let own: Vec<String> = own.collect();
        (!own.is_empty()).then(|| own.join(", "))
    }

    fn effect_poe1(&mut self, effect: &GrantedEffectDef, text: &SkillText, is_first: bool, merged: Option<&GrantedEffectDef>) {
        let level = self.own.level();
        let row = |name: &str| at(&text.levels, name, level);
        if is_first {
            self.levels_poe1();
        }
        let cooldown = row("cooldown").map(|own| {
            let uses = row("storedUses").filter(|uses| *uses > 1.0).map(|uses| format!(" ({} uses)", whole(uses))).unwrap_or_default();
            format!("{own:.2} sec{uses}")
        });
        let reservation = self.reservation(text, level);
        if effect.support {
            if let Some(mana) = row("manaMultiplier") {
                self.grey("Cost & Reservation Multiplier", &format!("{}%", whole(mana + 100.0)));
            }
            if let Some(own) = reservation {
                self.grey("Reservation Override", &own);
            }
            if let Some(own) = cooldown {
                self.grey("Cooldown Time", &own);
            }
        } else {
            if let Some(own) = reservation {
                self.grey("Reservation", &own);
            }
            if let Some(cost) = self.cost(text, level) {
                self.grey("Cost", &cost);
            }
            if let Some(own) = cooldown {
                self.grey("Cooldown Time", &own);
            }
            if let Some(uses) = row("vaalStoredUses") {
                let souls = uses * row("cost.Soul").unwrap_or(0.0);
                self.lines.big(&format!("{GREY}Can Store ^7{} {GREY}Use ({} Souls)", whole(uses), whole(souls)));
            }
            if let Some(time) = row("soulPreventionDuration") {
                self.grey("Soul Gain Prevention", &format!("{} sec", whole(time)));
            }
            if self.own.listed.row.tags.iter().any(|tag| tag == "attack") {
                if let Some(speed) = row("attackSpeedMultiplier") {
                    self.grey("Attack Speed", &format!("{}% of base", whole(speed + 100.0)));
                }
                if let Some(time) = row("attackTime") {
                    self.grey("Attack Time", &format!("{:.2} sec", time / 1000.0));
                }
                if let Some(damage) = row("baseMultiplier") {
                    self.grey("Attack Damage", &format!("{}% of base", six_digits(damage * 100.0)));
                }
            } else {
                match text.cast_time.filter(|time| *time > 0.0) {
                    Some(time) => self.grey("Cast Time", &format!("{time:.2} sec")),
                    None => self.grey("Cast Time", "Instant"),
                }
            }
            if let Some(chance) = row("critChance") {
                self.grey("Critical Strike Chance", &format!("{chance:.2}%"));
            }
            if let Some(share) = row("damageEffectiveness") {
                self.grey("Effectiveness of Added Damage", &format!("{}%", whole(share * 100.0)));
            }
        }
        if is_first {
            if self.own.gem.quality > 0 {
                self.lines.big(&format!("{GREY}Quality: +{MAGIC}{}%", self.own.gem.quality));
            }
            let parts = self.own.standing.map(|own| own.quality_parts).unwrap_or_default();
            let sources =
                [(whole(parts.item), "Item"), (whole(parts.global), "Global Modifiers"), (whole(parts.support), "Supports"), (whole(parts.socket), "Socket Colour")];
            self.sources(&sources, "% Quality");
        }
        self.lines.separate(10);
        if is_first {
            self.requirements(effect.levels.get(&self.own.gem.level).map_or(1, |own| own.level_requirement));
        }
        if let Some(description) = &text.description {
            self.lines.big(&format!("{GEM_POE1}{description}"));
        }
        self.lines.separate(10);
        let mut stats = self.stats_of(effect, 1);
        for (stat, value) in merged.map(|own| self.stats_of(own, 1)).unwrap_or_default() {
            *stats.entry(stat).or_insert(0.0) += value;
        }
        if let Some(part) = text.parts.first() {
            self.describe(effect, part, &stats);
        }
    }

    fn write_poe1(&mut self, effect: &GrantedEffectDef, text: &SkillText, second: Option<(&GrantedEffectDef, &SkillText)>) {
        self.lines.is_centered = true;
        let tags = self.own.listed.row.tag_text.clone();
        let own_name = self.own.listed.row.second_name.clone();
        self.lines.add(TITLE, &format!("{GEM_POE1}{}", text.name), SMALL_CAPS);
        self.lines.separate(10);
        if let Some((second, second_text)) = second.filter(|(second, _)| !second.support || own_name.is_some()) {
            self.lines.big(&format!("{GREY}{}", tags.unwrap_or_default()));
            self.effect_poe1(effect, text, true, None);
            self.lines.separate(10);
            self.lines.add(TITLE, &format!("{GEM_POE1}{}", own_name.as_ref().unwrap_or(&second_text.name)), SMALL_CAPS);
            self.lines.separate(10);
            self.effect_poe1(second, second_text, false, None);
            return;
        }
        if self.own.listed.is_legacy {
            self.lines.add(TITLE, &format!("{WARNING}Legacy Gem"), SMALL_CAPS);
            self.lines.big(&format!("{WARNING}Gem only exists in Standard League"));
            self.lines.separate(10);
        }
        if let Some(tags) = tags {
            self.lines.big(&format!("{GREY}{tags}"));
        }
        self.effect_poe1(effect, text, true, second.map(|(second, _)| second));
    }
}

impl<'b> Read<'b> {
    /// The level that the Skills tab gives a gem when it is added.
    pub(super) fn default_level(&self, listed: &ListedGem) -> u32 {
        let most = listed.max_level;
        let is_plus = || self.gem_book().is_ok_and(|book| book.skills.get(&listed.row.effect).is_some_and(|own| own.plus_version_of.is_some()));
        match self.unread_attr("Skills", "defaultGemLevel").unwrap_or("normalMaximum") {
            "levelOne" if !self.is_poe2() => 1,
            "awakenedMaximum" => most + 1,
            "corruptedMaximum" if !self.is_poe2() && !is_plus() => most + 1,
            "corruptedMaximum" | "normalMaximum" => most,
            _ => {
                let Some(effect) = self.engine.skills().effects.get(&listed.row.effect) else { return 1 };
                let most = if effect.levels.contains_key(&most) { most } else { effect.levels.len() as u32 };
                (1..=most).rev().find(|level| effect.levels.get(level).is_some_and(|own| own.level_requirement <= self.build.level)).unwrap_or(1)
            }
        }
    }

    pub(super) fn default_quality(&self) -> u32 {
        self.unread_attr("Skills", "defaultGemQuality").and_then(|own| own.parse::<f64>().ok()).unwrap_or(0.0).clamp(0.0, 23.0) as u32
    }

    /// A gem that is in no group.
    fn loose_gem(&self, name: &str) -> Result<ShownGem<'b>> {
        let book = self.gem_book()?;
        let is_shown = |own: &&ListedGem| self.engine.skills().effects.get(&own.row.effect).is_some_and(|effect| !effect.hidden);
        let named = || book.gems.values().filter(is_shown).find(|own| own.row.name.eq_ignore_ascii_case(name));
        let listed = book.gems.get(name).or_else(named).ok_or_else(|| wrong(format!("unknown gem {name}; see list_gems")))?;
        let level = self.default_level(listed);
        let quality = self.default_quality();
        let gem = Gem { level, quality, name_spec: listed.row.name.clone(), skill_id: listed.row.effect.clone(), enabled: true, count: 1, ..Gem::default() };
        Ok(ShownGem { listed, is_max: level >= listed.max_level, gem, standing: None, minion: None, skill: None, at: None })
    }

    fn gem_in_group(&self) -> Result<ShownGem<'b>> {
        let build = self.settled();
        let index = self.param_number("groupIndex").ok_or_else(|| wrong("group_index, skill or gem_id is required"))?;
        let unknown = || wrong(format!("unknown group index {index}"));
        let place = (index as usize).checked_sub(1).ok_or_else(unknown)?;
        let group = build.active_skill_set_ref().and_then(|set| set.groups.get(place)).ok_or_else(unknown)?;
        let gems: Vec<(usize, &Gem)> = group.gems.iter().enumerate().filter(|(_, gem)| !gem.imbued).collect();
        let at = match self.param_number("gemIndex") {
            Some(own) => (own as usize).checked_sub(1),
            None => gems.iter().enumerate().find_map(|(at, (_, gem))| self.socketed(group, at, gem).ok()?.listed.filter(|own| !own.is_support).map(|_| at)),
        };
        let (at, &(own_place, gem)) = at.and_then(|at| Some((at, gems.get(at)?))).ok_or_else(|| wrong("unknown gem index"))?;
        let socketed = self.socketed(group, at, gem)?;
        let listed = socketed.listed.ok_or_else(|| wrong("gem is not resolved to any gem data"))?;
        let is_active = place == build.main_group_index() || group.enabled && self.is_slot_active(&build, group);
        let skills = self.engine.skills();
        let shown = self.shown_skills(&build, place, group);
        let of_skill = shown.iter().rev().find(|own| own.gem == own_place).and_then(|own| skills.effects.get(&own.effect));
        let as_support = || listed.effects.iter().rev().filter_map(|id| skills.effects.get(id)).find(|own| own.support);
        let effect = of_skill.or_else(as_support).filter(|_| gem.enabled && is_active);
        let standing = effect.map(|effect| {
            let tree = Some(self.engine.tree_for_build(&build));
            let of = |base: &CalcedBase| GemStandings { build: &build, tree, skills, parser: self.engine.parser(), base }.of(group, gem, effect);
            let active = build.active_weapon_set();
            if self.is_poe2() && group.weapon_set(active) != active {
                return Ok(of(&self.engine.base_of(&Build { main_socket_group: place as u32 + 1, ..build.clone() })));
            }
            self.engine.with_base(of)
        });
        let minion = gem.skill_minion.as_ref().and_then(|id| skills.minions.get(id)).map(|own| own.name.clone());
        let minion = minion.zip(gem.name_spec.split_once(": ").map(|(kind, _)| kind).filter(|kind| matches!(*kind, "Spectre" | "Companion")));
        Ok(ShownGem {
            listed,
            is_max: gem.level >= listed.max_level,
            gem: gem.clone(),
            standing: standing.transpose()?,
            skill: shown.into_iter().find(|own| own.gem == own_place).filter(|_| gem.enabled && is_active),
            minion: minion.map(|(name, kind)| format!("{kind}: {name}")),
            at: Some(own_place),
        })
    }
}

/// How a player uses a PoE1 skill: these stay on and have no type that says so.
const TOGGLED: [&str; 6] = ["Righteous Fire", "Righteous Fire of Arcane Devotion", "Blood Rage", "Arctic Armour", "Tempest Shield", "Petrified Blood"];

impl Read<'_> {
    pub(super) fn press_of(&self, listed: &ListedGem, skill: Option<&GroupSkill>) -> &'static str {
        if self.is_poe2() {
            let tag = |name: &str| listed.row.tags.iter().any(|tag| tag == name);
            return match () {
                () if tag("warcry") => "active",
                () if tag("meta") => "meta",
                () if tag("trigger") => "trigger",
                () if tag("persistent") => "persistent",
                () => "active",
            };
        }
        let effects = &self.engine.skills().effects;
        let supports: Vec<&GrantedEffectDef> = skill.iter().flat_map(|skill| &skill.supports).filter_map(|id| effects.get(id)).collect();
        let effect = effects.get(skill.map_or(&listed.row.effect, |skill| &skill.effect));
        if skill.is_some() && supports.iter().copied().chain(effect).any(|own| matches!(own.name.as_str(), "Automation" | "Autoexertion")) {
            return "trigger";
        }
        let has = |kind: &str| effect.is_some_and(|own| own.has_skill_type(kind)) || supports.iter().any(|own| own.add_skill_types.iter().any(|added| added == kind));
        match () {
            () if TOGGLED.contains(&effect.map_or(listed.row.name.as_str(), |own| own.name.as_str())) => "persistent",
            () if has("Triggered") => "trigger",
            () if has("HasReservation") || has("Stance") => "persistent",
            () => "active",
        }
    }

    fn asked_gem(&self) -> Result<ShownGem<'_>> {
        match self.param_text("gemId") {
            Some(name) => self.loose_gem(name),
            None => self.gem_in_group(),
        }
    }
}

fn skill_info(read: &Read) -> Result<Value> {
    let own = read.asked_gem()?;
    let (listed, level, press) = (own.listed, own.gem.level, read.press_of(own.listed, own.skill.as_ref()));
    let lines = lines_of(read, own, true, &[])?;
    let plain = lines.iter().filter_map(|line| line["text"].as_str()).map(|text| without_colours(text).trim_start().to_string());
    let mut tags = listed.row.tags.clone();
    tags.sort_unstable();
    Ok(json!({
        "name": listed.row.name,
        "gemId": listed.id,
        "level": level,
        "support": listed.is_support,
        "press": press,
        "tags": tags,
        "lines": plain.filter(|text| !text.is_empty()).collect::<Vec<_>>(),
    }))
}

pub(crate) fn without_colours(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('^') {
        out.push_str(before);
        let hex = after.strip_prefix('x').and_then(|own| own.get(..6)).filter(|own| own.bytes().all(|b| b.is_ascii_hexdigit()));
        let skipped = match hex {
            Some(_) => 7,
            None if after.starts_with(|next: char| next.is_ascii_digit()) => 1,
            None => 0,
        };
        if skipped == 0 {
            out.push('^');
        }
        rest = &after[skipped..];
    }
    out.push_str(rest);
    out
}

fn gem_tooltip(read: &Read) -> Result<Value> {
    let own = read.asked_gem()?;
    let compares = read.params.get("compare").and_then(Value::as_bool) == Some(true);
    let changes = if compares { gem_changes(read, &own)? } else { Vec::new() };
    let is_lineage = read.gem_book()?.skills.get(&own.listed.row.effect).is_some_and(|own| own.is_lineage);
    Ok(json!({ "lines": lines_of(read, own, false, &changes)?, "header": "GEM", "runic": false, "uniqueGem": is_lineage }))
}

/// What switching a socketed gem, or adding a new one to a group, changes.
fn gem_changes(read: &Read, own: &ShownGem) -> Result<Vec<String>> {
    let build = read.settled();
    if own.at.is_none() && read.param_number("groupIndex").is_none() {
        return Ok(Vec::new());
    }
    let place = read.group_place(&build)?;
    let (header, after) = if let Some(at) = own.at {
        let is_on = own.gem.enabled;
        let header = if is_on { "^7Disabling this gem will give you:" } else { "^7Enabling this gem will give you:" };
        (header, changed(&build, place, |group| group.gems.iter_mut().skip(at).take(1).for_each(|gem| gem.enabled = !is_on)))
    } else {
        ("^7Selecting this gem will give you:", changed(&build, place, |group| group.gems.push(read.new_gem(own.listed))))
    };
    Ok(comparison::lines_between(&Panel::new(read, &build)?, &Panel::new(read, &after)?, header))
}

fn lines_of(read: &Read, own: ShownGem, is_plain: bool, changes: &[String]) -> Result<Vec<Value>> {
    let texts = read.engine.words().skill_texts()?;
    let skills = read.engine.skills();
    let of = |id: &str| {
        let effect = skills.effects.get(id)?;
        Some((effect, texts.skills.get(id).or_else(|| texts.skills.get(effect.base_skill.as_ref()?))?))
    };
    let (effect, text) = of(&own.listed.row.effect).ok_or_else(|| wrong(format!("no words for the skill {}", own.listed.row.effect)))?;
    let told = skills.gems_by_id.get(&own.listed.id).map(|gem| gem.additional_granted_effect_id.iter().chain(&gem.further_granted_effect_ids).collect::<Vec<_>>());
    let mut ids = told.unwrap_or_default();
    ids.extend(own.listed.effects.iter().filter(|id| **id != own.listed.row.effect && !ids.contains(id)).collect::<Vec<_>>());
    let more: Vec<_> = ids.into_iter().filter_map(|id| of(id)).collect();
    let extra_quality = read.is_poe2() && read.has_flag("GemlingQuality")?;
    let mut writer = Writer { read, texts, own, extra_quality, is_plain, lines: Lines { list: Vec::new(), is_centered: false, carries_colour: read.is_poe2() } };
    if read.is_poe2() {
        writer.write_poe2(effect, text, &more);
    } else {
        writer.write_poe1(effect, text, more.first().copied());
    }
    if !text.flavour.is_empty() {
        writer.lines.separate(10);
        for line in &text.flavour {
            writer.lines.add(BIG, &format!("{UNIQUE}{line}"), "FONTIN SC ITALIC");
        }
    }
    if !changes.is_empty() {
        writer.lines.separate(10);
        changes.iter().for_each(|line| writer.lines.add(comparison::LINE, line, "VAR"));
    }
    Ok(writer.lines.list)
}
