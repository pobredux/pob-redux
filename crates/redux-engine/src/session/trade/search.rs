//! Writes a search of the trade site that weighs each modifier by what it does for the build.

use std::collections::{BTreeMap, BTreeSet};

use rayon::prelude::*;
use redux_calc::ItemChange;
use redux_core::{share_code, Build, CustomModBlock, Game, NodeKind, Result};
use redux_data::describe::six_digits;
use redux_data::trade_words::{TradeMod, TradeWords};
use redux_items::data::ItemData;
use redux_items::item::{flag, Item, ModLine};
use redux_items::pattern::{capture, gsub, is_match};
use serde_json::{json, Map, Value};

use super::{category, currencies, failed, jewel_types, lua_number, number, table, text, values, weighted, with_passives, Adjust, Method, Needs, Session, Target, Weight, STATUSES};
use crate::reads::Tally;
use crate::trade_ids::stat_hash;
use crate::ReduxEngine;

pub(in crate::session) const METHODS: &[(&str, Method)] = &[
    ("trade_search_start", start),
    ("trade_search_step", step),
    ("trade_search_result", result),
    ("weighted_trade_link", weighted_link),
];

pub(super) const POE2_SITE: &str = "https://pathofexile2.com/trade/search/";
const POE1_SITE: &str = "https://www.pathofexile.com/trade/search/";
const NOTHING_FOUND: &str = "Could not generate search, found no mods to search for";
/// The least difference, in thousandths, for which a modifier is worth a place in the search.
const LEAST_DIFFERENCE: f64 = 0.01;
/// The complexity the site allows, less the weighted sum, the category with the rarity and the group of needed stats.
const COMPLEXITY: i32 = 200 - 54 - 4 - 4;
/// Kept free for the name and the price of the search that finds one listing again.
const COMPLEXITY_KEPT: i32 = 8;
const CANDIDATES_PER_STEP: usize = 4;
const PEARL_STAT: &str = "4089743927";
const PEARL_SLOTS: [&str; 4] = ["Socketed in your Helmet", "Socketed in your Gloves", "Socketed in your Boots", "granted by your Passive Tree"];

/// Resistances and attributes in PoE1, which the site also sums over a whole item.
const SUMMED_STATS: [(&str, &str); 7] = [
    ("3372524247", "pseudo.pseudo_total_fire_resistance"),
    ("4220027924", "pseudo.pseudo_total_cold_resistance"),
    ("1671376347", "pseudo.pseudo_total_lightning_resistance"),
    ("2923486259", "pseudo.pseudo_total_chaos_resistance"),
    ("4080418644", "pseudo.pseudo_total_strength"),
    ("3261801346", "pseudo.pseudo_total_dexterity"),
    ("328541901", "pseudo.pseudo_total_intelligence"),
];
/// All resistances and all attributes.
const WHOLE_SETS: [&str; 3] = ["2901986750", "1379411836", "2897413282"];

#[derive(Clone, Debug)]
enum Gives {
    Line(String),
    Passive(u32),
    Lines(Vec<String>),
}

#[derive(Clone, Debug)]
struct Candidate {
    id: String,
    gives: Gives,
    value: f64,
    inverted: bool,
}

#[derive(Clone, Debug)]
struct Found {
    id: String,
    weight: f64,
    difference: f64,
}

#[derive(Clone, Debug, Default)]
struct Options {
    corrupted: bool,
    mirrored: bool,
    max_level: Option<f64>,
    max_price: Option<f64>,
    price_in: Option<String>,
    needed: Vec<(String, Option<f64>)>,
    blocked: Vec<(String, Option<f64>)>,
    jewel: String,
    every_eye_mod: bool,
    sockets: Option<f64>,
    links: Option<f64>,
    runes: bool,
    talisman: bool,
    scourge: bool,
    eldritch: Option<String>,
    status: &'static str,
}

/// A search on its way: what is left to try and what was found.
pub(super) struct Search {
    target: Target,
    options: Options,
    weights: Vec<Weight>,
    site_category: Option<&'static str>,
    blank: Item,
    worn: Option<Item>,
    base: Vec<f64>,
    sums_skills: bool,
    /// The score of the build with a blank item in the slot.
    blank_score: f64,
    candidates: Vec<Candidate>,
    tried: usize,
    found: Vec<Found>,
    /// Modifiers that are listed even where they do nothing for the build.
    always: Vec<String>,
    query: Option<std::result::Result<Value, String>>,
}

fn stat_filters(list: &Value) -> Vec<(String, Option<f64>)> {
    let row = |own: &Value| Some((own["tradeId"].as_str().filter(|own| !own.is_empty())?.to_string(), number(&own["value"])));
    list.as_array().into_iter().flatten().filter_map(row).collect()
}

fn whole_text(value: f64) -> String {
    if value.fract() == 0.0 { format!("{}", value as i64) } else { six_digits(value) }
}

fn opposite(line: &str) -> String {
    let words = [("increased", "reduced"), ("reduced", "increased"), ("more", "less"), ("less", "more")];
    for (own, other) in words {
        if line.contains(own) {
            return gsub(line, &format!("([^ ]+) {own}"), &format!("%1 {other}")).into_owned();
        }
    }
    for (own, other) in [("slower", "faster"), ("faster", "slower")] {
        if is_match(line, &format!("expires ([^ ]+) {own}")) {
            return gsub(line, &format!("([^ ]+) {own}"), &format!("%1 {other}")).into_owned();
        }
    }
    line.into()
}

/// The line of a modifier with a roll between its least and its most.
fn line_of(game: Game, own: &TradeMod, value: f64) -> String {
    let is_one = value == 1.0 || game == Game::Poe2 && value == -1.0;
    let special = if is_one { own.line_for_one.as_ref() } else { own.line_for_more.as_ref().filter(|_| game == Game::Poe2) };
    let line = special.or(own.line.as_ref()).unwrap_or(&own.text);
    if game == Game::Poe1 {
        return line.replace('#', &format!("{}{}", own.sign.as_deref().unwrap_or_default(), whole_text(value)));
    }
    let (line, value) = if own.inverts && value < 0.0 { (opposite(line), -value) } else { (line.clone(), value) };
    let shown = whole_text(value);
    let line = match value >= 0.0 {
        true if line.contains("+#") => line.replace('#', &shown),
        true if own.shows_plus => line.replace('#', &format!("+{shown}")),
        _ => line.replace("+#", "#").replace('#', &shown),
    };
    line.replace("(Local)", "")
}

struct Pool<'a> {
    game: Game,
    words: &'a TradeWords,
    category: String,
    quality: f64,
    talisman: bool,
    seen: BTreeSet<&'a str>,
    out: Vec<Candidate>,
}

impl<'a> Pool<'a> {
    fn add(&mut self, group: &str, wanted: impl Fn(&TradeMod) -> bool) {
        for own in self.words.mods.get(group).into_iter().flatten().filter(|own| wanted(own)) {
            let Some(rolls) = own.on.get(&self.category) else { continue };
            if !self.talisman && rolls.sub_type.as_deref() == Some("Talisman") || !self.seen.insert(&own.id) {
                continue;
            }
            let value = ((rolls.max - rolls.min) * self.quality + rolls.min).ceil() + 0.0;
            let line = line_of(self.game, own, value);
            self.out.push(Candidate { id: own.id.clone(), gives: Gives::Line(line), value, inverted: self.game == Game::Poe1 && own.sign.as_deref() == Some("-") });
        }
    }

    fn add_all(&mut self, group: &str) {
        self.add(group, |_| true);
    }
}

/// The build with more modifiers of its own, such as those of a passive that is not on its tree.
pub(super) fn with_modifiers(build: &Build, title: &str, lines: &[String]) -> Option<Build> {
    let mut build = build.clone();
    let own = build.active_config_set;
    let set = build.config_sets.iter_mut().find(|set| set.id == own)?;
    set.custom_mods.push(CustomModBlock { title: title.into(), enabled: true, text: lines.join("\n") });
    Some(build)
}

fn blank_item(data: &ItemData, game: Game, base: Option<&str>, options: &Options, target: &Target) -> Item {
    let raw = match game {
        Game::Poe2 if options.jewel == "Radius" || target.special.is_some() => "Rarity: RARE\nStat Tester\nTime-Lost Sapphire\nRadius: Small\nImplicits: 0".into(),
        Game::Poe1 if target.is("Pearl of Tsoatha") => "Rarity: RARE\nStat Tester\nPrismatic Ring".into(),
        _ => format!("Rarity: RARE\nStat Tester\n{}", base.unwrap_or(if game == Game::Poe2 { "Diamond" } else { "Unset Amulet" })),
    };
    Item::from_raw(data, &raw)
}

impl Search {
    /// The build with the item of a slot replaced by the blank one, with more lines on it.
    fn with_lines(&self, engine: &ReduxEngine, data: &ItemData, lines: Vec<ModLine>) -> Result<Build> {
        let mut item = self.blank.clone();
        item.explicit_lines = lines;
        item.reread(data);
        let item = item.text(data);
        engine.changed(ItemChange::Replace { slot: self.target.slot_name(), item: Some(&item), edits: false })
    }

    fn build_with(&self, engine: &ReduxEngine, data: &ItemData, gives: &Gives) -> Result<Build> {
        match gives {
            Gives::Line(line) => self.with_lines(engine, data, vec![ModLine { line: line.clone(), flags: flag::CUSTOM, ..ModLine::default() }]),
            Gives::Passive(id) => Ok(with_passives(engine, &engine.current_build()?, vec![*id])),
            Gives::Lines(lines) => with_modifiers(&engine.current_build()?, "Passive", lines).ok_or_else(|| failed("this build has no configuration")),
        }
    }

    fn score(&self, engine: &ReduxEngine, build: &Build) -> Result<f64> {
        let own = values(&self.weights, &Tally::new(engine, build)?, self.sums_skills);
        Ok(weighted(&self.weights, &self.base, &own) * 1000.0)
    }

    /// Tries the next candidates, and writes the search after the last one.
    fn advance(&mut self, engine: &ReduxEngine, data: &ItemData, count: usize) -> Result<bool> {
        let next = &self.candidates[self.tried..(self.tried + count).min(self.candidates.len())];
        let found: Vec<Option<Found>> = engine.with_calc_threads(|| {
            let score = |own: &Candidate| {
                let build = self.build_with(engine, data, &own.gives).ok()?;
                let difference = self.score(engine, &build).ok()? - self.blank_score;
                let weight = difference / own.value * if own.inverted { -1.0 } else { 1.0 };
                (difference > LEAST_DIFFERENCE && weight.is_finite()).then(|| Found { id: own.id.clone(), weight, difference })
            };
            next.par_iter().map(score).collect()
        })?;
        self.tried += next.len();
        self.found.extend(found.into_iter().flatten());
        if self.tried < self.candidates.len() {
            return Ok(false);
        }
        let missing: Vec<&String> = self.always.iter().filter(|id| !self.found.iter().any(|own| own.id == **id)).collect();
        let missing: Vec<Found> = missing.into_iter().map(|id| Found { id: id.clone(), weight: 0.0, difference: 0.0 }).collect();
        self.found.extend(missing);
        self.query = Some(self.finish(engine, data)?);
        Ok(true)
    }

    fn finish(&self, engine: &ReduxEngine, data: &ItemData) -> Result<std::result::Result<Value, String>> {
        let worn = match self.worn.as_ref().filter(|_| self.target.slot.is_some()) {
            Some(worn) => {
                let more = if engine.game() == Game::Poe1 { [&worn.scourge_lines, &worn.implicit_lines, &worn.crucible_lines] } else { [&Vec::new(), &worn.implicit_lines, &Vec::new()] };
                let lines = worn.explicit_lines.iter().chain(more.into_iter().flatten()).cloned().collect();
                self.score(engine, &self.with_lines(engine, data, lines)?)?
            }
            None => weighted(&self.weights, &self.base, &self.base) * 1000.0,
        };
        let least = (worn - self.blank_score) * 0.5;
        Ok(self.query_of(engine.game(), if least.is_finite() { least } else { 0.0 }))
    }

    fn filters(&self, game: Game) -> Vec<Value> {
        let mut own = self.found.clone();
        own.sort_by(|a, b| b.difference.total_cmp(&a.difference).then(b.weight.abs().total_cmp(&a.weight.abs())).then(a.id.cmp(&b.id)));
        let mut out: Vec<(String, f64)> = Vec::new();
        let mut summed: BTreeMap<&str, usize> = BTreeMap::new();
        let hybrids = if game == Game::Poe1 { hybrid_stats() } else { BTreeSet::new() };
        for own in own {
            let hash = capture(&own.id, "stat_(%d+)").unwrap_or_default();
            if game == Game::Poe1 && (hybrids.contains(hash) || WHOLE_SETS.contains(&hash)) {
                continue;
            }
            match SUMMED_STATS.iter().find(|(own, _)| game == Game::Poe1 && *own == hash) {
                Some((_, id)) => match summed.get(id) {
                    Some(&at) => out[at].1 = out[at].1.max(own.weight),
                    None => {
                        summed.insert(id, out.len());
                        out.push(((*id).into(), own.weight));
                    }
                },
                None => out.push((own.id, own.weight)),
            }
        }
        out.into_iter().map(|(id, weight)| json!({ "id": id, "value": { "weight": lua_number(weight) } })).collect()
    }

    fn query_of(&self, game: Game, least: f64) -> std::result::Result<Value, String> {
        let options = &self.options;
        let mut budget = COMPLEXITY;
        let mut query = Map::new();
        let mut filters = Map::new();
        let category = |kind: Option<&str>, rarity: &str| json!({ "filters": { "category": { "option": kind }, "rarity": { "option": rarity } } });
        match self.target.special.map(|own| own.name) {
            None => {
                filters.insert("type_filters".into(), category(self.site_category, "nonunique"));
            }
            Some(name) => {
                query.insert("name".into(), name.into());
                let base = match name {
                    "Watcher's Eye" => {
                        filters.insert("type_filters".into(), category(Some("jewel"), "unique"));
                        None
                    }
                    "Megalomaniac" if game == Game::Poe1 => Some("Medium Cluster Jewel"),
                    "Against the Darkness" => Some("Time-Lost Diamond"),
                    "Pearl of Tsoatha" => None,
                    _ => Some("Diamond"),
                };
                query.extend(base.map(|base| ("type".to_string(), base.into())));
                budget -= 2 * query.len() as i32;
            }
        }
        let group = |list: &[(String, Option<f64>)]| {
            let row = |(id, least): &(String, Option<f64>)| json!({ "id": id, "value": table(least.map(|own| ("min".to_string(), lua_number(own))).into_iter().collect()) });
            list.iter().map(row).collect::<Vec<Value>>()
        };
        budget -= 4 * (options.needed.len() + options.blocked.len()) as i32;
        let mut limit = |name: &str, own: Value| {
            budget -= 3;
            filters.insert(name.into(), own);
        };
        if !options.mirrored {
            limit("misc_filters", json!({ "disabled": false, "filters": { "mirrored": false } }));
        }
        let given = |own: Option<f64>| own.filter(|own| *own > 0.0).map(lua_number);
        if let Some(most) = given(options.max_price) {
            let mut price = json!({ "max": most });
            if let Some(own) = &options.price_in {
                price["option"] = own.as_str().into();
            }
            limit("trade_filters", json!({ "filters": { "price": price } }));
        }
        if let Some(most) = given(options.max_level) {
            limit("req_filters", json!({ "disabled": false, "filters": { "lvl": { "max": most } } }));
        }
        let (sockets, links) = (given(options.sockets), given(options.links));
        match (game, &sockets, &links) {
            (Game::Poe2, Some(own), _) => limit("equipment_filters", json!({ "disabled": false, "filters": { "rune_sockets": { "min": own } } })),
            (Game::Poe1, Some(_), _) | (Game::Poe1, _, Some(_)) => {
                let own = [("sockets", &sockets), ("links", &links)].into_iter().filter_map(|(name, own)| Some((name.to_string(), json!({ "min": own.as_ref()?, "max": own.as_ref()? }))));
                let own: Map<String, Value> = own.collect();
                if own.len() == 2 {
                    limit("socket_filters", Value::Null);
                }
                limit("socket_filters", json!({ "disabled": false, "filters": own }));
            }
            _ => {}
        }
        let mut stats = self.filters(game);
        stats.truncate(((budget - COMPLEXITY_KEPT).div_euclid(4) + 1).max(0) as usize);
        if stats.is_empty() {
            return Err(NOTHING_FOUND.into());
        }
        query.insert("filters".into(), table(filters));
        query.insert("status".into(), json!({ "option": options.status }));
        query.insert(
            "stats".into(),
            json!([
                { "type": "weight", "value": { "min": lua_number(least) }, "filters": stats },
                { "type": "and", "filters": group(&options.needed) },
                { "type": "not", "filters": group(&options.blocked) },
            ]),
        );
        Ok(json!({ "query": query, "sort": { "statgroup.0": "desc" } }))
    }
}

/// The stats of two resistances or two attributes at once, whose parts have weights of their own.
fn hybrid_stats() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut add = |own: String| {
        out.insert(stat_hash([own.as_str()]).to_string());
    };
    let elements = ["fire", "cold", "lightning", "chaos"];
    let attributes = ["dexterity", "strength", "intelligence"];
    for (a, b) in elements.iter().flat_map(|a| elements.map(|b| (a, b))) {
        add(format!("{a}_and_{b}_damage_resistance_%"));
    }
    for (a, b) in attributes.iter().flat_map(|a| attributes.map(|b| (a, b))) {
        add(format!("base_{a}_and_{b}"));
        add(format!("additional_{a}_and_{b}"));
    }
    out
}

pub(super) fn link_state(query: &Value) -> Result<String> {
    share_code::encode_gzip(&query.to_string())
}

impl Session {
    fn search_options(&self, params: &Value, target: &Target) -> Result<(Options, Adjust)> {
        let poe2 = self.game() == Game::Poe2;
        let name = target.slot_name();
        let is_true = |name: &str| params[name] == true;
        let (is_jewel, is_abyssal, is_special) = (name.contains("Jewel"), name.contains("Abyssal"), target.special.is_some());
        let mut own = Options {
            corrupted: is_true("includeCorrupted") && !target.is_corrupted(),
            mirrored: is_true("includeMirrored"),
            max_level: number(&params["maxLevel"]),
            max_price: number(&params["maxPrice"]),
            price_in: text(params, "maxPriceType").filter(|own| !own.is_empty()).map(str::to_string),
            needed: stat_filters(&params["requiredMods"]),
            blocked: stat_filters(&params["blockedMods"]),
            jewel: "Base".into(),
            every_eye_mod: is_special && is_true("includeAllWEMods"),
            // Only the amulet has a choice about talismans.
            talisman: true,
            ..Options::default()
        };
        if is_abyssal {
            own.jewel = "Abyss".into();
        } else if is_jewel && !is_special {
            own.jewel = text(params, "jewelType").unwrap_or("Base").into();
            if !jewel_types(self.game()).contains(&own.jewel.as_str()) {
                return Err(failed(format!("jewelType must be Base, {} or Any", if poe2 { "Radius" } else { "Abyss" })));
            }
        }
        let mut adjust = Adjust::default();
        let asked = |name: &str| text(params, name).map(str::to_string);
        let is_plain = target.slot.is_some() && !is_special && !is_jewel && !is_abyssal && !name.contains("Flask");
        let holds = |names: &[&str]| names.iter().any(|own| name.contains(own));
        let is_jewellery = holds(&["Belt", "Ring", "Amulet"]);
        if poe2 {
            own.sockets = number(&params["sockets"]).filter(|_| is_plain && !is_jewellery && !name.contains("Charm"));
            let behaviour = asked("runeBehaviour").filter(|_| !is_special && holds(&["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots"]));
            own.runes = behaviour.as_ref().map_or(is_true("includeRunes"), |own| own == "Keep");
            adjust.runes = behaviour;
            adjust.anoint = asked("anointBehaviour").filter(|_| !is_special && name.contains("Amulet"));
        } else {
            own.sockets = number(&params["sockets"]).filter(|_| is_plain);
            own.links = number(&params["links"]).filter(|_| is_plain && !is_jewellery);
            if !is_special {
                own.eldritch = asked("includeEldritch").filter(|_| ["Body Armour", "Helmet", "Gloves", "Boots", "Amulet"].contains(&name));
                adjust.eldritch.clone_from(&own.eldritch);
                adjust.enchant = asked("copyEnchantMode").filter(|_| ["Amulet", "Belt", "Weapon 1", "Weapon 2"].contains(&name));
                own.talisman = name != "Amulet" || is_true("includeTalisman");
                own.scourge = !is_jewel && !is_abyssal && is_true("includeScourge");
            }
        }
        let status = text(params, "status").unwrap_or("online");
        own.status = STATUSES.iter().find(|(id, _)| *id == status).ok_or_else(|| failed(format!("unknown trade status {status}")))?.0;
        Ok((own, adjust))
    }

    fn new_search(&self, target: Target, options: Options, weights: Vec<Weight>, worn: Option<Item>) -> Result<Search> {
        self.hand_over()?;
        let (engine, data, words, game) = (&self.engine, self.item_data()?, self.engine.words().trade()?, self.game());
        let (site_category, kind) = match target.special {
            Some(own) if own.needs == Needs::Ring => (None, Some("Ring".to_string())),
            Some(_) => (None, Some("AnyJewel".into())),
            None => {
                let own = category(game, target.slot_name(), worn.as_ref().and_then(|own| own.kind.as_deref()));
                let is_socket = own.is_some_and(|own| own.1 == Some("Jewel")) || game == Game::Poe1 && target.slot_name().contains("Jewel") && !target.slot_name().contains("Abyssal");
                let site = match own.map(|own| own.0) {
                    Some(_) if is_socket && game == Game::Poe1 => Some(match options.jewel.as_str() {
                        "Abyss" => "jewel.abyss",
                        "Base" => "jewel.base",
                        _ => "jewel",
                    }),
                    own => own,
                };
                (site, if is_socket { Some(format!("{}Jewel", options.jewel)) } else { own.and_then(|own| own.1).map(str::to_string) })
            }
        };
        let Some(kind) = kind else { return Err(failed("this slot's item type is not supported for trade search generation")) };
        let mut pool = Pool { game, words, category: kind, quality: self.options.affix_quality, talisman: options.talisman, seen: BTreeSet::new(), out: Vec::new() };
        match target.special.map(|own| own.name) {
            Some("Megalomaniac") => {}
            Some("Heart of the Well") => pool.add_all("HeartOfTheWell"),
            Some("Against the Darkness") => pool.add_all("AgainstTheDarkness"),
            Some("Pale Sovereign's Demand") => pool.add_all("PaleSovereignsDemand"),
            Some("Watcher's Eye") => pool.add_all("WatchersEye"),
            Some(_) => {}
            None => {
                let only_radius = game == Game::Poe2 && options.jewel == "Radius";
                pool.add("Explicit", |own| !only_radius || own.on.contains_key("RadiusJewel"));
                pool.add_all("Implicit");
            }
        }
        if options.corrupted {
            pool.add_all("Corrupted");
        }
        if target.special.is_none() {
            if options.runes {
                pool.add_all("Rune");
            }
            if game == Game::Poe1 && options.talisman && target.slot_name() == "Amulet" {
                pool.add_all("Enchant");
            }
            if options.scourge {
                pool.add_all("Scourge");
            }
            if let Some(own) = options.eldritch.as_deref().filter(|own| own.starts_with("Keep")) {
                let is_wanted = |key: &str| own != "Keep regular" || !key.ends_with("PinnaclePresence") && !key.ends_with("UniquePresence");
                for group in ["Eater", "Exarch"] {
                    pool.add(group, |own| is_wanted(&own.key));
                }
            }
        }
        let mut candidates = pool.out;
        if target.is("Megalomaniac") {
            candidates = self.passive_candidates(words)?;
        }
        if target.is("Pearl of Tsoatha") {
            candidates = pearl_candidates(words);
        }
        let blank = blank_item(data, game, worn.as_ref().and_then(|own| own.base_name.as_deref()), &options, &target);
        let now = Tally::new(engine, &engine.current_build()?)?;
        let sums_skills = now.full_dps().is_some();
        let base = values(&weights, &now, sums_skills);
        let mut out = Search { target, options, weights, site_category, blank, worn, base, sums_skills, blank_score: 0.0, candidates, tried: 0, found: Vec::new(), always: Vec::new(), query: None };
        out.blank_score = match out.target.slot {
            Some(_) => out.score(engine, &out.with_lines(engine, data, Vec::new())?)?,
            None => weighted(&out.weights, &out.base, &out.base) * 1000.0,
        };
        if out.options.every_eye_mod {
            out.always = self.aura_mods(words);
        }
        Ok(out)
    }

    /// The modifiers of Watcher's Eye for the auras of the build.
    fn aura_mods(&self, words: &TradeWords) -> Vec<String> {
        let groups = self.build.active_skill_set_ref().map(|own| own.groups.as_slice()).unwrap_or_default();
        let gems = groups.iter().flat_map(|own| own.gems.iter().map(|gem| (gem, own.source.is_some())));
        let mut out = BTreeSet::new();
        for (gem, from_item) in gems.filter(|own| own.0.enabled) {
            let name = gem.name_spec.as_str();
            let aura = if name.contains("Vaal") && gem.enable_global[1] {
                name.replace("Vaal ", "").replace("Impurity", "Purity")
            } else if from_item || self.info_of(gem).is_some_and(|own| own.tags.contains("aura")) {
                name.to_string()
            } else {
                continue;
            };
            let aura = aura.replace("of", "Of").replace(' ', "");
            out.extend(words.mods.get("WatchersEye").into_iter().flatten().filter(|own| own.key.contains(&aura)).map(|own| own.id.clone()));
        }
        out.into_iter().collect()
    }

    /// The passives that Megalomaniac can grant.
    fn passive_candidates(&self, words: &TradeWords) -> Result<Vec<Candidate>> {
        let poe2 = self.game() == Game::Poe2;
        let bench = self.bench()?;
        let tree = self.engine.tree_for_build(&self.build);
        let mut seen = BTreeSet::new();
        let mut out = Vec::new();
        for own in words.mods.get(if poe2 { "AllocatesXEnchant" } else { "PassiveNode" }).into_iter().flatten() {
            let name = capture(&own.text, "1 Added Passive Skill is (.*)").or_else(|| capture(&own.text, "Allocates (.*)"));
            let by_id = own.key.parse().ok().filter(|id| poe2 && tree.node_by_id(*id).is_some());
            let on_tree = by_id.or_else(|| tree.nodes().iter().find(|node| node.kind == NodeKind::Notable && name.is_some_and(|name| node.name.eq_ignore_ascii_case(name))).map(|node| node.id));
            let gives = match name.and_then(|name| bench.cluster_passives.get(&name.to_lowercase()).or_else(|| bench.cluster_passives.get(name))).filter(|_| !poe2) {
                Some(own) => Gives::Lines(own.stats.clone()),
                None => match on_tree {
                    Some(id) => Gives::Passive(id),
                    None => continue,
                },
            };
            if seen.insert(own.id.as_str()) {
                out.push(Candidate { id: own.id.clone(), gives, value: 1.0, inverted: false });
            }
        }
        Ok(out)
    }
}

fn pearl_candidates(words: &TradeWords) -> Vec<Candidate> {
    let rows = PEARL_SLOTS.iter().enumerate().flat_map(|(slot, name)| words.pearl_supports.iter().enumerate().map(move |(at, support)| (slot + 1, *name, at + 1, support)));
    rows.map(|(slot, name, at, support)| Candidate {
        id: format!("explicit.stat_{PEARL_STAT}|{slot}|{at}"),
        gives: Gives::Line(format!("Skills {name} are Supported by level 20 {}", support.replace(" Support", ""))),
        value: 1.0,
        inverted: false,
    })
    .collect()
}

fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.trader().search = None;
    session.hand_over()?;
    let bench = session.bench()?;
    let target = session.target(&bench, params)?;
    let (options, adjust) = session.search_options(params, &target)?;
    let weights = session.weights(&params["statWeights"])?;
    let worn = target.slot.as_deref().and_then(|slot| bench.item_in(slot)).cloned();
    let search = session.new_search(target, options, weights, worn)?;
    let trader = session.trader();
    trader.adjust = adjust;
    trader.search = Some(search);
    Ok(json!({ "started": true }))
}

fn step(session: &mut Session, params: &Value) -> Result<Value> {
    let mut search = session.trader().search.take().ok_or_else(|| failed("no trade search in progress"))?;
    let steps = number(&params["steps"]).unwrap_or(40.0).max(1.0) as usize;
    if search.query.is_none() {
        session.hand_over()?;
        search.advance(&session.engine, session.item_data()?, steps * CANDIDATES_PER_STEP)?;
    }
    let done = search.query.is_some();
    session.trader().search = Some(search);
    Ok(json!({ "done": done }))
}

fn result(session: &mut Session, _: &Value) -> Result<Value> {
    let own = session.trader().search.as_ref().and_then(|own| own.query.as_ref()).ok_or_else(|| failed("no finished trade search"))?;
    let query = own.as_ref().map_err(|e| failed(e.as_str()))?;
    Ok(json!({ "query": query.to_string(), "state": link_state(&query["query"])? }))
}

/// A name in a link, with every byte written out that is not a letter, a digit or one of `-._~`.
pub(super) fn in_link(text: &str) -> String {
    let plain = |byte: u8| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte);
    text.bytes().map(|byte| if plain(byte) { char::from(byte).to_string() } else { format!("%{byte:02X}") }).collect()
}

fn weighted_link(session: &mut Session, params: &Value) -> Result<Value> {
    session.hand_over()?;
    let game = session.game();
    let poe2 = game == Game::Poe2;
    let bench = session.bench()?;
    let slot = bench.resolve_slot(text(params, "slot").unwrap_or_default()).map_err(failed)?;
    let target = session.target(&bench, &json!({ "slotName": slot }))?;
    let data = session.item_data()?;
    let item = Item::from_raw(data, text(params, "item_text").unwrap_or_default());
    let Some(base) = item.base.clone() else { return Err(failed("could not parse item text (unrecognised base type or format)")) };
    if item.rarity != "RARE" || item.cluster.is_table() {
        return Err(failed("weighted search requires a supported rare item"));
    }
    if bench.slot(&slot).is_none_or(|own| own.inactive) || !bench.takes(data, &item, &slot) {
        return Err(failed(format!("{} does not fit active slot {slot}", item.name)));
    }
    let realm = text(params, "realm").unwrap_or(if poe2 { "poe2" } else { "pc" });
    if realm != super::realm(game, &params["realm"]) {
        return Err(failed("unsupported trade realm for this game"));
    }
    let league = text(params, "league").unwrap_or_default().trim();
    if matches!(league, "" | "." | "..") || league.contains(|own: char| own.is_control() || own == '/' || own == '\\') {
        return Err(failed("invalid trade league"));
    }
    let asked = &params["stat_weights"];
    if let Some(list) = asked.as_array() {
        let mut seen = BTreeSet::new();
        if list.is_empty() {
            return Err(failed("stat_weights needs at least one stat"));
        }
        for own in list {
            let stat = own["stat"].as_str().unwrap_or_default();
            if session.item_stat(stat)?.is_none() || !seen.insert(stat) {
                return Err(failed(format!("unknown or duplicate build stat {stat}")));
            }
        }
    }
    let currency = text(params, "currency").unwrap_or_default();
    let price_in = if currency == "equivalent" { "" } else { currency };
    if !currencies(game).iter().any(|(id, _)| *id == price_in) {
        return Err(failed(format!("unsupported trade currency: {currency}")));
    }
    let jewel = base.sub_type.as_deref().filter(|own| *own == if poe2 { "Radius" } else { "Abyss" });
    let own = json!({
        "status": params["status"], "maxPrice": params["max_price"], "maxPriceType": price_in, "maxLevel": params["max_level"],
        "sockets": params["sockets"], "links": params["links"], "jewelType": jewel,
    });
    let (options, _) = session.search_options(&own, &target)?;
    if !params["sockets"].is_null() && options.sockets.is_none() {
        return Err(failed("socket filter is unavailable for this slot"));
    }
    if !params["links"].is_null() && options.links.is_none() {
        return Err(failed("link filter is unavailable for this slot or game"));
    }
    let name = item.name.clone();
    let mut search = session.new_search(target, options, session.weights(asked)?, Some(item))?;
    let data = session.item_data()?;
    while !search.advance(&session.engine, data, usize::MAX / 2)? {}
    let query = match search.query {
        Some(Ok(own)) => own,
        _ => return Err(failed("no modifiers count for this item and what the build is after")),
    };
    let site = if poe2 { format!("{POE2_SITE}poe2/") } else if realm == "pc" { POE1_SITE.into() } else { format!("{POE1_SITE}{realm}/") };
    Ok(json!({
        "tradeUrl": format!("{site}{}/{}", in_link(league), link_state(&query["query"])?),
        "itemName": name, "slot": slot, "realm": realm, "league": league, "maxPrice": params["max_price"], "currency": params["currency"],
    }))
}
