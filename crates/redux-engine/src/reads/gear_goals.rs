//! What the gear optimiser wants from an item, and how it scores a build that wears it.

use std::collections::{BTreeMap, BTreeSet};

use redux_calc::GameRules;
use redux_core::{Build, Game, Result};
use redux_data::display_stats::Answered;
use redux_items::bench::{Bench, Family, Wearer};
use serde_json::{json, Map, Value};

use crate::bridge::power::second_lowest_hit;

use super::keystones::{Profile, CHAOS, ELEMENTS};
use super::scaling::MINIONS;
use super::sidebar::Panel;
use super::{Read, Session};
use crate::ReduxEngine;

/// The numbers that a proposal lists before and after.
const HEADLINE: [&str; 28] = [
    "Life", "EnergyShield", "TotalEHP", "SecondMinimalMaximumHitTaken", "PhysicalMaximumHitTaken", "Armour", "Evasion", "Accuracy", "CombinedDPS", "FullDPS",
    "AverageDamage", "TotalDot", "MinionDPS", "Mana", "Spirit", "SpiritUnreserved", "SpellSuppressionChance", "FireResist", "ColdResist", "LightningResist",
    "ChaosResist", "Str", "Dex", "Int", "ReqStr", "ReqDex", "ReqInt", "MovementSpeedMod",
];
const UNLISTED: [&str; 3] = ["Omni", "ReqOmni", "Tribute"];
const USUAL_CAP: f64 = 75.0;
const PREFERRED: f64 = 0.35;
const LEAST_GAIN: f64 = 1e-9;
const FILLER_WORDS: [&str; 4] = ["to", "of", "the", "total"];

/// Some numbers of one version of the build.
#[derive(Clone, Debug, Default)]
pub(crate) struct Measured(BTreeMap<&'static str, f64>);

impl Measured {
    pub fn get(&self, name: &str) -> f64 {
        self.0.get(name).copied().unwrap_or(0.0)
    }

    pub fn shown(&self) -> Value {
        HEADLINE.iter().map(|&name| (name.to_string(), json!(self.get(name)))).collect::<Map<_, _>>().into()
    }

    pub fn delta(&self, after: &Measured) -> Map<String, Value> {
        let change = |name: &&str| after.get(name) - self.get(name);
        let moved = HEADLINE.iter().filter(|name| change(name).abs() > 1e-6);
        moved.map(|name| (name.to_string(), json!((change(name) * 100.0 + 0.5).floor() / 100.0))).collect()
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Worth {
    pub dps: f64,
    pub life: f64,
    pub ehp: f64,
}

impl Worth {
    pub fn of(params: &Value) -> Self {
        let own = match params["preset"].as_str() {
            Some("defence") => Self { dps: 0.5, life: 1.5, ehp: 1.5 },
            Some("damage") => Self { dps: 2.0, life: 0.6, ehp: 0.6 },
            _ => Self { dps: 1.0, life: 1.0, ehp: 1.0 },
        };
        let given = |name: &str, usual: f64| number(&params["weights"][name]).unwrap_or(usual);
        if params["weights"].is_object() { Self { dps: given("dps", own.dps), life: given("life", own.life), ehp: given("ehp", own.ehp) } } else { own }
    }

    pub fn shown(&self) -> Value {
        json!({ "dps": self.dps, "life": self.life, "ehp": self.ehp })
    }
}

pub(crate) fn number(value: &Value) -> Option<f64> {
    value.as_f64().or_else(|| value.as_str()?.trim().parse().ok())
}

/// What a run asks for, with what it knows of the build it began with.
pub(crate) struct GearGoals {
    pub worth: Worth,
    pub dps_stat: String,
    pub replaces_uniques: bool,
    pub wanted: Vec<String>,
    pub blocked: Vec<String>,
    pub bases: Value,
    pub defence: Option<String>,
    pub wants_off_hand: bool,
    pub move_speed: f64,
    resist: f64,
    chaos: f64,
    max_ehp_drop: Option<f64>,
    keeps_attributes: bool,
    keeps_spirit: bool,
    caps_suppression: bool,
    wearer: Wearer,
    profile: Profile,
    stacks: Vec<&'static str>,
    pool_is_es: bool,
    identity: [Option<&'static str>; 2],
    game: Game,
}

fn keywords(list: &Value) -> Vec<String> {
    let texts: Vec<String> = match list {
        Value::String(own) => own.split(',').map(str::to_string).collect(),
        Value::Array(own) => own.iter().map(|own| own.as_str().map_or_else(|| own.to_string(), str::to_string)).collect(),
        _ => Vec::new(),
    };
    texts.iter().map(|own| own.trim().to_lowercase()).filter(|own| !own.is_empty()).collect()
}

fn has_word_start(line: &str, word: &str) -> bool {
    line.match_indices(word).any(|(at, _)| !line[..at].ends_with(|c: char| c.is_ascii_alphabetic()))
}

/// Trade sites write "+#%" and "total", which modifier lines do not have.
pub(crate) fn names_line(keyword: &str, line: &str, group: Option<&str>) -> bool {
    let line = line.to_lowercase();
    if keyword.is_empty() {
        return false;
    }
    if line.contains(keyword) || group.is_some_and(|group| group.to_lowercase().contains(keyword)) {
        return true;
    }
    let words: Vec<&str> = keyword.split(|c: char| !c.is_ascii_alphabetic()).filter(|word| !word.is_empty() && !FILLER_WORDS.contains(word)).collect();
    let stem = |word: &str| if word.len() > 3 { word.strip_suffix('s').unwrap_or(word).to_string() } else { word.to_string() };
    !words.is_empty() && words.iter().all(|word| has_word_start(&line, &stem(word)))
}

pub(crate) fn names_family(keyword: &str, family: &Family) -> bool {
    family.label.split('/').any(|line| names_line(keyword, line, Some(&family.group)))
}

fn family_of(armour: bool, evasion: bool, es: bool) -> Option<&'static str> {
    Some(match (armour, evasion, es) {
        (true, false, false) => "Armour",
        (false, true, false) => "Evasion",
        (false, false, true) => "Energy Shield",
        (true, true, false) => "Armour/Evasion",
        (true, false, true) => "Armour/Energy Shield",
        (false, true, true) => "Evasion/Energy Shield",
        _ => return None,
    })
}

/// The defence that the attributes of a character suit.
fn suited_defence(now: &Measured) -> &'static str {
    let mut ranked = [("Armour", now.get("Str"), 0), ("Evasion", now.get("Dex"), 1), ("Energy Shield", now.get("Int"), 2)];
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1));
    if ranked[1].1 >= ranked[0].1 * 0.75 && ranked[1].1 > 20.0 {
        let has = |own: usize| ranked[..2].iter().any(|(_, _, at)| *at == own);
        return family_of(has(0), has(1), has(2)).unwrap_or(ranked[0].0);
    }
    ranked[0].0
}

impl Read<'_> {
    pub(crate) fn measure(&self, build: &Build, full: bool) -> Result<Measured> {
        let panel = if full { Panel::new(self, build)? } else { Panel::without_full_dps(self, build)? };
        let mut out: BTreeMap<&'static str, f64> = BTreeMap::new();
        for name in HEADLINE.into_iter().chain(UNLISTED) {
            let own = match name {
                "MinionDPS" => panel.value(true, "CombinedDPS"),
                "Accuracy" if panel.has_skill_flag("attack") => 0.0,
                "SecondMinimalMaximumHitTaken" => second_lowest_hit(&panel.view().out),
                "MovementSpeedMod" => if let Answered::Number(own) = panel.number(false, name) { own } else { 1.0 },
                "FullDPS" if !full => 0.0,
                name => panel.value(false, name),
            };
            out.insert(name, own);
        }
        Ok(Measured(out))
    }

    /// Defences by what they take off a fixed enemy of the character's level.
    fn main_defence(&self, build: &Build, bench: &Bench, now: &Measured, profile: &Profile) -> Option<&'static str> {
        let rules = GameRules::for_game(self.game());
        let level = build.level.clamp(1, if self.is_poe2() { 82 } else { 83 });
        let [evade_cut, armour_cut] = if self.is_poe2() { [29.0, 34.0] } else { [36.0, 46.0] };
        let evades = rules.evade_chance(now.get("Evasion"), rules.monster_accuracy(level)) * 100.0;
        let armour = (rules.armour_mitigation(now.get("Armour"), rules.monster_damage(level) * 1.5) * 100.0).round();
        let (mut pieces, mut with_es) = (0, 0);
        let disabled = redux_calc::disabled_slots(build);
        for slot in ["Helmet", "Body Armour", "Gloves", "Boots", "Weapon 2"] {
            let Some(base) = bench.item_in(slot).filter(|_| !disabled.iter().any(|own| own == slot)).and_then(|item| item.base.as_deref()) else { continue };
            let own = |name: &str| base.raw.get("armour").get(name).as_num().or_else(|| base.raw.get("armour").get(&format!("{name}BaseMax")).as_num()).unwrap_or(0.0);
            if own("Armour") + own("Evasion") + own("EnergyShield") > 0.0 {
                pieces += 1;
                with_es += i32::from(own("EnergyShield") > 0.0);
            }
        }
        let wears_es = pieces > 0 && with_es * 2 >= pieces;
        let (es, pool) = (now.get("EnergyShield"), now.get("Life") + now.get("EnergyShield"));
        let of_es = match () {
            () if wears_es && profile.es_to_mana > 0.0 => f64::INFINITY,
            () if pool > 0.0 => es / pool / if wears_es { 0.25 } else { 0.5 },
            () => 0.0,
        };
        let margins = [armour / armour_cut, evades / evade_cut, of_es];
        let mut has = margins.map(|own| own >= 1.0);
        if has == [true; 3] {
            let weakest = (0..3).min_by(|&a, &b| margins[a].total_cmp(&margins[b])).unwrap_or(0);
            has[weakest] = false;
        }
        family_of(has[0], has[1], has[2])
    }

    fn damage_kind(&self, build: &Build) -> &'static str {
        let is = |kinds: &[&str]| self.main_skill_is(build, kinds);
        match () {
            () if is(&MINIONS) => "minion",
            () if is(&["Attack"]) => "attack",
            () if is(&["Spell"]) => "spell",
            () => "other",
        }
    }

    fn gear_goals(&self, build: &Build, bench: &Bench, now: &Measured) -> Result<GearGoals> {
        let params = self.params;
        let panel = Panel::new(self, build)?;
        let groups = self.groups(build)?;
        let profile = Profile::of(self, build, &panel, &groups)?;
        let stacks = self.stacks(build, &panel, &profile)?;
        let damage = self.damage_kind(build);
        let crit = panel.value(damage == "minion", "CritChance");
        let info = self.item_data()?.rest.get("weaponTypes");
        let own_gems = groups.list.get(groups.main).into_iter().flat_map(|group| &group.gems);
        let first = own_gems.filter_map(|(_, _, gem)| gem.listed).find(|gem| !gem.is_support);
        let weapons = first.and_then(|gem| match gem.row.weapons.as_deref().filter(|own| !own.is_empty()) {
            Some(own) => Some(own.split(',').map(|kind| kind.trim().to_string()).collect::<Vec<_>>()),
            None => {
                let effect = self.engine.skills().effects.get(&gem.row.effect)?;
                let mut own: Vec<String> = effect.weapon_types.iter().filter(|kind| info.get(kind).is_table()).cloned().collect();
                own.sort_unstable();
                Some(own).filter(|own| !own.is_empty() && !self.is_poe2())
            }
        });
        let every_gem = groups.list.iter().flat_map(|group| &group.gems).filter_map(|(_, _, gem)| gem.listed);
        let says_shield = |text: &str| text.to_lowercase().contains("shield");
        let wants_shield = every_gem.into_iter().any(|gem| gem.row.weapons.as_deref().is_some_and(says_shield) || says_shield(&gem.row.name));
        let attributes = self.engine.base_attributes(build);
        let top = attributes.into_iter().max().unwrap_or(0);
        let region = family_of(attributes[0] == top, attributes[1] == top, attributes[2] == top);
        let giants_blood = panel_flag(self, build, &panel, "GiantsBlood");
        let wearer = Wearer {
            level: f64::from(build.level.max(1)),
            damage,
            crits: crit >= 40.0,
            giants_blood,
            hollow_palm: profile.hollow_palm,
            arcane_archery: profile.arcane_archery,
            lord_of_the_wilds: profile.lord_of_the_wilds,
            smith_masterwork: profile.smith_masterwork,
            wants_shield,
            weapons,
            ..Default::default()
        };
        let given = |name: &str, usual: f64| if params[name].is_null() { usual } else { number(&params[name]).unwrap_or(usual) };
        let defence = params["defenceProfile"].as_str().filter(|own| *own != "auto").map(str::to_string);
        Ok(GearGoals {
            worth: Worth::of(params),
            dps_stat: params["dpsStat"].as_str().unwrap_or("CombinedDPS").to_string(),
            replaces_uniques: params["replaceUniques"] == true,
            wanted: keywords(&params["requireMods"]),
            blocked: keywords(&params["blockMods"]),
            bases: params["bases"].clone(),
            wants_off_hand: wants_shield || giants_blood || profile.arcane_archery || profile.lord_of_the_wilds || self.is_poe2() && damage == "spell",
            defence,
            move_speed: given("moveSpeed", 1.0),
            resist: given("resist", USUAL_CAP),
            chaos: given("chaos", 0.0),
            max_ehp_drop: if params["maxEhpDrop"] == false { Some(100.0) } else { number(&params["maxEhpDrop"]) },
            keeps_attributes: params["keepAttributes"] != false,
            keeps_spirit: params["keepSpirit"] == true,
            caps_suppression: params["capSuppression"] == true,
            wearer,
            pool_is_es: Self::es_is_the_pool(&panel, &profile),
            identity: [self.main_defence(build, bench, now, &profile), region],
            profile,
            stacks,
            game: self.game(),
        })
    }
}

fn panel_flag(read: &Read, build: &Build, panel: &Panel, name: &str) -> bool {
    super::items::Numbers::new(read.engine, panel.view(), build).flag(name)
}

pub(crate) fn goals(engine: &ReduxEngine, session: &Session, params: &Value, build: &Build, bench: &Bench, now: &Measured) -> Result<GearGoals> {
    Read { engine, build, session, method: "gear_opt_start", params }.gear_goals(build, bench, now)
}

pub(crate) fn measure(engine: &ReduxEngine, session: &Session, build: &Build, full: bool) -> Result<Measured> {
    Read { engine, build, session, method: "gear_opt_step", params: &Value::Null }.measure(build, full)
}

pub(crate) fn bench_of(engine: &ReduxEngine, session: &Session, build: &Build) -> Result<Bench> {
    let read = Read { engine, build, session, method: "", params: &Value::Null };
    super::items::bench_of(&read, build, &engine.view_of(build)?)
}

pub(crate) fn granted_passives(engine: &ReduxEngine, session: &Session, build: &Build) -> Result<BTreeSet<redux_core::NodeId>> {
    Read { engine, build, session, method: "", params: &Value::Null }.granted_passives(engine.tree_for_build(build))
}

pub(crate) fn settled(engine: &ReduxEngine, session: &Session, build: &Build) -> Build {
    Read { engine, build, session, method: "", params: &Value::Null }.settled()
}

impl GearGoals {
    pub fn wearer(&self, slot: &str, now: &Measured) -> Wearer {
        let given = self.defence.as_deref().filter(|own| *own != "any");
        Wearer { defence: given.unwrap_or_else(|| self.suited(slot, now)).to_string(), ..self.wearer.clone() }
    }

    fn suited(&self, slot: &str, now: &Measured) -> &'static str {
        let own = &self.profile;
        match slot {
            "Helmet" if own.escape_artist => return "Energy Shield",
            "Body Armour" if own.escape_artist => return "Evasion",
            "Body Armour" if own.crimson_power_poe2 => return "Energy Shield",
            "Body Armour" if own.cannot_gain_spirit_from_equipment => return "Evasion/Energy Shield",
            _ if own.hollow_palm => return "Evasion/Energy Shield",
            _ => {}
        }
        let by_pool = self.pool_is_es.then_some("Energy Shield");
        self.identity[0].or(by_pool).or(self.identity[1]).unwrap_or_else(|| suited_defence(now))
    }

    /// Words of modifier groups that do nothing for the build in a slot.
    fn unwanted(&self, slot: &str, before: &Measured) -> Vec<&'static str> {
        let own = &self.profile;
        let mut out = Vec::new();
        let mut defence = self.defence.clone().unwrap_or_else(|| self.suited(slot, before).to_string());
        if own.evasion_to_armour > 0.0 && matches!(defence.as_str(), "Armour" | "Evasion") {
            defence = "Armour/Evasion".into();
        }
        if defence != "any" {
            let names = [("Evasion", "evasion"), ("Energy Shield", "energyshield"), ("Armour", "armour")];
            out.extend(names.into_iter().filter(|(name, _)| !defence.contains(name)).map(|(_, word)| word));
        }
        if before.get("Mana") <= 0.0 || own.no_mana {
            out.push("mana");
        }
        if own.no_es {
            out.push("energyshield");
        }
        if own.cannot_evade && own.evasion_to_armour == 0.0 {
            out.push("evasion");
        }
        out
    }

    fn is_dead(&self, group: &str, label: &str) -> bool {
        let own = &self.profile;
        let has = |word: &str| group.contains(word);
        if own.chaos_immune {
            if has("chaosresistance") && !has("all") || self.game == Game::Poe2 && has("bleed") && label.contains("avoid") {
                return true;
            }
            if own.life_to_es <= 0.0 && has("life") {
                let keeps = own.zealots_oath && (has("regen") || label.contains("regenerate")) || own.life_leech_to_es && has("leech");
                let mixed = ["minion", "allies", "nolife", "beforelife", "energyshield", "armour", "evasion", "mana", "spirit"].into_iter().any(has);
                if !keeps && !mixed {
                    return true;
                }
            }
        }
        own.no_es_recharge && (has("energyshieldrecharge") || has("energyshielddelay"))
            || own.no_life_recovery_outside_leech && (has("liferegen") || has("liferecoup"))
            || own.never_crit && (has("critical") || label.contains("critical"))
            || own.no_extra_crit_damage && own.holds("Elemental Overload") && (has("criticalstrikemultiplier") || has("criticaldamage"))
            || (own.no_spirit || own.cannot_gain_spirit_from_equipment) && has("spirit")
            || own.doryani_prototype && has("lightningresistance") && !has("all")
    }

    /// Whether an affix is worth a try in a slot. Notes which of the caller's keywords it meets.
    pub fn tries<'a>(&'a self, slot: &str, before: &Measured, matched: &'a mut BTreeSet<String>) -> impl FnMut(&Family) -> bool + 'a {
        let unwanted = self.unwanted(slot, before);
        move |family| {
            let group = family.group.to_lowercase().replace("physicaldamagereductionrating", "armour");
            let mut drop = self.is_dead(&group, &family.label.to_lowercase()) || family.is_elevated();
            let mut note = |list: &[String]| {
                let own: Vec<&String> = list.iter().filter(|keyword| names_family(keyword, family)).collect();
                matched.extend(own.iter().map(|own| own.to_string()));
                !own.is_empty()
            };
            let is_wanted = note(&self.wanted);
            drop |= !is_wanted && !group.contains("applies") && unwanted.iter().any(|word| group.contains(word));
            drop |= note(&self.blocked);
            !drop
        }
    }

    /// What an affix is worth for the caller's own keywords that the item does not meet yet.
    pub fn bonus(&self, family: &Family, met: &BTreeSet<usize>) -> f64 {
        self.met_by(family).filter(|at| !met.contains(at)).count() as f64 * PREFERRED
    }

    pub fn met_by<'a>(&'a self, family: &'a Family) -> impl Iterator<Item = usize> + 'a {
        self.wanted.iter().enumerate().filter(|(_, keyword)| names_family(keyword, family)).map(|(at, _)| at)
    }

    /// How much better a new item meets the caller's keywords than the worn one.
    pub fn preferred_gain(&self, met: &BTreeSet<usize>, worn: &[String]) -> f64 {
        let has = |keyword: &str| worn.iter().any(|line| names_line(keyword, line, None));
        self.wanted.iter().enumerate().map(|(at, keyword)| (f64::from(met.contains(&at)) - f64::from(has(keyword))) * PREFERRED).sum()
    }

    fn dps(&self, own: &Measured) -> f64 {
        match self.dps_stat.as_str() {
            "FullDPS" if own.get("FullDPS") > 0.0 => return own.get("FullDPS"),
            "AverageDamage" => return own.get("AverageDamage"),
            "TotalDot" => return own.get("TotalDot"),
            _ => {}
        }
        own.get("CombinedDPS").max(own.get("MinionDPS"))
    }

    /// Gains as logarithms of ratios, less what broken rules cost. Ten points of missing resistance cost about as much as a fifth of the damage.
    pub fn score(&self, own: &Measured, base: &Measured) -> f64 {
        let ratio = |a: f64, b: f64| ((a.max(0.0) + 1.0) / (b.max(0.0) + 1.0)).ln();
        let (keys, worth) = (&self.profile, self.worth);
        let shields_only_mana = keys.es_protects_mana && keys.mana_first == 0.0;
        let pays_with_mana = keys.es_to_mana > 0.0 || keys.mana_first > 0.0;
        let pool = |own: &Measured| own.get("Life") + if shields_only_mana { 0.0 } else { own.get("EnergyShield") } + if pays_with_mana { own.get("Mana") } else { 0.0 };
        let weakest = |own: &Measured| Some(own.get("SecondMinimalMaximumHitTaken")).filter(|hit| *hit > 0.0).unwrap_or(own.get("PhysicalMaximumHitTaken"));
        let mut out = worth.dps * ratio(self.dps(own), self.dps(base)) + worth.life * ratio(pool(own), pool(base)) + worth.ehp * ratio(own.get("TotalEHP"), base.get("TotalEHP"));
        if weakest(base) > 0.0 && weakest(own) > 0.0 {
            out += 0.35 * worth.ehp * ratio(weakest(own), weakest(base));
        }
        out += self.stacks.iter().filter(|stat| base.get(stat) > 0.0).map(|stat| 0.15 * worth.dps * ratio(own.get(stat), base.get(stat))).sum::<f64>();
        let most_drop = self.max_ehp_drop.or((worth.ehp >= worth.dps).then_some(5.0)).filter(|drop| *drop < 100.0);
        if let Some(drop) = most_drop.filter(|_| base.get("TotalEHP") > 0.0) {
            out -= ((1.0 - drop.max(0.0) / 100.0) - own.get("TotalEHP") / base.get("TotalEHP")).max(0.0) * 50.0;
        }
        let es = own.get("EnergyShield");
        if keys.chaos_immune && base.get("EnergyShield") > 0.0 && worth.ehp >= worth.dps {
            out -= (0.9 - es / base.get("EnergyShield")).max(0.0) * 20.0;
        }
        if keys.holds("Precise Technique") && !keys.chaos_immune && base.get("Accuracy") > base.get("Life") && own.get("Accuracy") <= own.get("Life") {
            out -= 5.0;
        }
        let too_much_es = |most: f64| if es > most && es > 100.0 { 0.25 * ratio(es, most.max(1.0)) } else { 0.0 };
        if keys.holds("Ghost Dance") {
            out -= too_much_es(own.get("Evasion"));
        }
        if keys.holds("Divine Shield") || keys.holds("Scarred Faith") {
            out -= too_much_es(own.get("Armour"));
        }
        if keys.doryani_prototype {
            out -= (own.get("LightningResist") - base.get("LightningResist")).max(0.0) * 0.04;
        }
        for (at, element) in ELEMENTS.iter().enumerate().take(CHAOS) {
            let known = &keys.resists[at];
            if !(known.skip || known.dot_only) {
                out -= (self.resist.min(known.most) - own.get(&format!("{element}Resist"))).max(0.0) * 0.02;
            }
        }
        if !keys.chaos_immune && !keys.resists[CHAOS].skip {
            let takes_chaos = keys.ele_to_chaos >= 25.0;
            let target = if takes_chaos { self.chaos.max(keys.resists[CHAOS].target) } else { self.chaos };
            out -= (target - own.get("ChaosResist")).max(0.0) * if takes_chaos { 0.02 } else { 0.01 };
        }
        if self.keeps_attributes && !keys.ignore_attr_req {
            let needs = [("Str", "ReqStr"), ("Dex", "ReqDex"), ("Int", "ReqInt")].into_iter().chain(keys.omni_req.then_some(("Omni", "ReqOmni")));
            out -= needs.map(|(have, need)| (own.get(need) - own.get(have)).max(0.0) * 0.05).sum::<f64>();
        }
        if self.move_speed > 0.0 {
            out -= (self.move_speed - own.get("MovementSpeedMod")).max(0.0) * 2.0;
        }
        if self.game == Game::Poe2 && self.keeps_spirit && !keys.no_spirit {
            out += own.get("SpiritUnreserved").min(0.0) * 0.08 - (base.get("Spirit") - own.get("Spirit")).max(0.0) * 0.05;
        }
        if self.game == Game::Poe1 && self.caps_suppression {
            out -= (100.0 - own.get("SpellSuppressionChance").min(100.0)) * 0.025;
        }
        out
    }

    pub fn pays_mana_with_es(&self) -> bool {
        self.profile.es_to_mana > 0.0
    }

    pub fn is_chaos_immune(&self) -> bool {
        self.profile.chaos_immune
    }

    pub fn beats(&self, new: f64, old: f64) -> bool {
        new > old + LEAST_GAIN
    }
}
