//! Listings of the trade site for a search. The host sends each request and hands back the reply.

use std::collections::{BTreeMap, VecDeque};

use rayon::prelude::*;
use redux_calc::ItemChange;
use redux_core::{share_code, Build, Game, Result};
use redux_items::bench::{remove_runes, Bench};
use redux_items::data::ItemData;
use redux_items::item::Item;
use redux_items::pattern::{capture, gsub};
use serde_json::{json, Map, Value};

use super::search::{in_link, link_state, with_modifiers};
use super::{change, currencies, failed, lua_number, number, realm, text, values, weighted, Adjust, Method, Session, Target, Weight};
use crate::bridge::power::Change;
use crate::reads::Tally;
use crate::ReduxEngine;

pub(in crate::session) const METHODS: &[(&str, Method)] = &[
    ("trade_results_start", start),
    ("trade_results_reply", reply),
    ("trade_results", again),
    ("trade_results_stored", stored),
    ("trade_result_query", listing_query),
];

const NONE_FOUND: &str = "No Matching Results Found";
const INVALID_LINK: &str = "Invalid URL";
const MALFORMED_LINK: &str = "URL is malformed";
/// The site stops counting here, so the best listings may not be among those it names.
const MOST_COUNTED: f64 = 10_000.0;
const MOST_SEARCHES: u32 = 5;
const BLOCK: usize = 10;
const PRICE_SHARE: f64 = 0.1;
const SORTS: [&str; 4] = ["StatValue", "StatValuePrice", "Price", "Weight"];

const INFLUENCES: [(&str, &str); 8] = [
    ("shaper", "Shaper"),
    ("elder", "Elder"),
    ("warlord", "Warlord"),
    ("hunter", "Hunter"),
    ("crusader", "Crusader"),
    ("redeemer", "Redeemer"),
    ("searing", "Searing Exarch"),
    ("tangled", "Eater of Worlds"),
];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Limit {
    weights: usize,
    sign_in: bool,
}

#[derive(Clone, Debug, Default)]
struct Listing {
    id: String,
    text: String,
    amount: Option<f64>,
    currency: Option<String>,
    price_type: Option<String>,
    whisper: Option<String>,
    trader: Option<String>,
    sum: String,
}

pub(super) struct Stored {
    target: Target,
    listings: Vec<Listing>,
    query: Option<String>,
}

/// What a set of fetched listings is for.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Use {
    Results,
    /// The best listings, whose sum the next search starts from.
    Raise,
    /// The last search named too few, so the one before fills up the rest.
    Fill,
    FillMore,
}

#[derive(Clone, Debug)]
enum Request {
    Search { body: String },
    Fetch { path: String, block: usize },
}

struct Batch {
    purpose: Use,
    blocks: Vec<Option<Vec<Listing>>>,
}

struct Sent {
    request: Request,
    /// The search as it went out, which can have fewer stats.
    body: Option<String>,
}

/// One search on the site, from its first request to its listings.
pub(super) struct Live {
    key: String,
    target: Target,
    weights: Vec<Weight>,
    by_link: bool,
    sort: String,
    api: String,
    /// The realm and the league as the site's addresses have them.
    place: String,
    most: usize,
    query: String,
    searches: u32,
    before: Option<(Vec<String>, String, Vec<Listing>)>,
    named: (Vec<String>, String),
    batch: Option<Batch>,
    kept: Vec<Listing>,
    queue: VecDeque<Request>,
    pending: BTreeMap<u64, Sent>,
    outcome: Option<std::result::Result<Vec<Listing>, String>>,
    shown: Option<(Value, bool)>,
    query_id: Option<String>,
    refusal: Option<&'static str>,
    trimmed: Option<(usize, usize)>,
    sign_in: bool,
}

fn weight_group(search: &Value) -> Option<usize> {
    let is_weight = |own: &Value| matches!(own["type"].as_str(), Some("weight" | "weight2")) && own["filters"].is_array();
    search["query"]["stats"].as_array()?.iter().position(is_weight)
}

fn weight_count(body: &str) -> Option<usize> {
    let search: Value = serde_json::from_str(body).ok()?;
    search["query"]["stats"][weight_group(&search)?]["filters"].as_array().map(Vec::len)
}

/// A field as the site writes it, a text or a number.
fn shown(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(own) => Some(own.clone()),
        own => Some(own.to_string()),
    }
}

/// The site marks words that have a hint of their own.
fn unmarked(text: &str) -> String {
    let own = gsub(text, "<[^>]+>{([^}]+)}", "%1");
    let own = gsub(&own, "%[([^|%]]+)%]", "%1");
    gsub(&own, "%[[^|]+|([^|]+)%]", "%1").into_owned()
}

fn list<'a>(item: &'a Value, name: &str) -> &'a [Value] {
    item[name].as_array().map(Vec::as_slice).unwrap_or_default()
}

fn mod_lines(item: &Value, name: &str, mark: &str) -> Vec<String> {
    let line = |own: &Value| {
        let flags = own["flags"].as_object().into_iter().flatten().filter(|(_, on)| **on != false && !on.is_null());
        let flags: String = flags.map(|(name, _)| format!("{{{name}}}")).collect();
        format!("{mark}{flags}{}", unmarked(own["description"].as_str().or(own.as_str()).unwrap_or_default()))
    };
    list(item, name).iter().map(line).collect()
}

/// A listing's item as text that the item reader takes.
fn item_text(game: Game, item: &Value) -> String {
    let poe2 = game == Game::Poe2;
    let mut out = vec![format!("Rarity: {}", item["rarity"].as_str().unwrap_or_default())];
    out.extend(item["name"].as_str().filter(|own| !own.is_empty()).map(str::to_string));
    out.extend(item["typeLine"].as_str().map(str::to_string));
    let properties = list(item, "properties").iter().map(|own| (unmarked(own["name"].as_str().unwrap_or_default()), shown(&own["values"][0][0])));
    let properties: Vec<(String, Option<String>)> = properties.collect();
    let property = |name: &str| properties.iter().rfind(|own| own.0 == name).and_then(|own| own.1.as_deref());
    let mut put = |name: &str, value: Option<String>| out.extend(value.map(|value| format!("{name}: {value}")));
    let level = shown(&item["ilvl"]);
    if poe2 {
        for (name, own) in [("Charm Slots", "Charm Slots"), ("Spirit", "Spirit"), ("Armour", "Armour"), ("Evasion", "Evasion Rating"), ("Energy Shield", "Energy Shield")] {
            put(name, property(own).map(str::to_string));
        }
        put("Item Level", level);
        put("Quality", property("Quality").map(|own| own.trim_start_matches('+').trim_end_matches('%').to_string()));
        put("Sockets", item["sockets"].as_array().map(|own| vec!["S"; own.len()].join(" ")));
        for own in list(item, "requirements").iter().filter(|own| own["name"] == "Level") {
            put("LevelReq", shown(&own["values"][0][0]));
        }
        put("Radius", property("Radius").map(str::to_string));
        put("Limited to", property("Limited to").map(str::to_string));
    } else {
        out.extend(properties.iter().map(|(name, value)| value.as_ref().map_or_else(|| name.clone(), |value| format!("{name}: {value}"))));
        out.extend(level.map(|level| format!("Item Level: {level}")));
        let colours = item["sockets"].as_array().map(|own| own.iter().filter_map(|own| own["sColour"].as_str()).collect::<Vec<_>>().join("-"));
        out.extend(colours.map(|own| format!("Sockets: {own}")));
    }
    let middle = if poe2 { ("runeMods", "{enchant}{rune}") } else { ("scourgeMods", "{scourge}") };
    let implicit: Vec<String> = [("enchantMods", "{enchant}"), middle, ("implicitMods", "")].iter().flat_map(|(name, mark)| mod_lines(item, name, mark)).collect();
    out.push(format!("Implicits: {}", implicit.len()));
    out.extend(implicit);
    out.extend(mod_lines(item, "explicitMods", ""));
    let is = |name: &str| !item[name].is_null() && item[name] != false;
    if poe2 {
        out.extend(is("mirrored").then(|| "Mirrored".into()));
        out.extend(if is("doubleCorrupted") { Some("Twice Corrupted".into()) } else { is("corrupted").then(|| "Corrupted".into()) });
        out.extend(is("sanctified").then(|| "Sanctified".into()));
    } else {
        let influenced = |key: &str| is(key) || !item["influences"][key].is_null() && item["influences"][key] != false;
        out.extend(INFLUENCES.iter().filter(|(key, _)| influenced(key)).map(|(_, name)| format!("{name} Item")));
        out.extend(is("duplicated").then(|| "Mirrored".into()));
        out.extend(is("corrupted").then(|| "Corrupted".into()));
    }
    out.join("\n")
}

fn listing(game: Game, own: &Value) -> Option<Listing> {
    let (item, offer) = (own.get("item").filter(|item| item.is_object())?, &own["listing"]);
    let pseudo = &item["pseudoMods"][0];
    let sum = pseudo["description"].as_str().or(pseudo.as_str()).and_then(|own| capture(own, "Sum: (.+)"));
    Some(Listing {
        id: own["id"].as_str().unwrap_or_default().into(),
        text: item_text(game, item),
        amount: number(&offer["price"]["amount"]),
        currency: shown(&offer["price"]["currency"]),
        price_type: shown(&offer["price"]["type"]),
        whisper: shown(&offer["whisper"]),
        trader: shown(&offer["account"]["name"]),
        sum: sum.unwrap_or("0").into(),
    })
}

/// The search in a link of the trade site, with its realm and its league.
fn search_in_link(game: Game, link: &str) -> std::result::Result<(String, String), &'static str> {
    let starts: &[&str] = if game == Game::Poe2 { &["pathofexile2.com/trade/search/", "www.pathofexile.com/trade2/search/"] } else { &["pathofexile.com/trade/search/"] };
    let rest = starts.iter().find_map(|start| link.split_once(start)).ok_or(INVALID_LINK)?.1;
    let parts: Vec<&str> = rest.split('/').filter(|own| !own.is_empty()).collect();
    let (realm, league, code) = match parts[..] {
        [league, code] => (None, league, code),
        [realm, league, code] => (Some(realm), league, code),
        _ => return Err(INVALID_LINK),
    };
    let mut query: Value = share_code::decode(&from_link(code)).ok().and_then(|own| serde_json::from_str(&own).ok()).ok_or(MALFORMED_LINK)?;
    let groups = query.get_mut("stats").and_then(Value::as_array_mut).filter(|own| !own.is_empty() && own.iter().all(|own| own["type"].is_string())).ok_or(MALFORMED_LINK)?;
    let weights = groups.iter().position(|own| own["type"] == "weight");
    if let Some(at) = weights {
        groups.swap(0, at);
    }
    let mut out = json!({ "query": query, "sort": if weights.is_some() { json!({ "statgroup.0": "desc" }) } else { json!({ "price": "asc" }) } });
    if game == Game::Poe1 {
        out["engine"] = "new".into();
    }
    Ok((place(realm, &from_link(league)), out.to_string()))
}

fn from_link(text: &str) -> String {
    let hex = |own: &[u8]| std::str::from_utf8(own).ok().and_then(|own| u8::from_str_radix(own, 16).ok());
    let (bytes, mut out, mut at) = (text.as_bytes(), Vec::new(), 0);
    while let Some(&byte) = bytes.get(at) {
        let own = (byte == b'%').then(|| bytes.get(at + 1..at + 3).and_then(hex)).flatten();
        out.push(own.unwrap_or(byte));
        at += if own.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn place(realm: Option<&str>, league: &str) -> String {
    match realm.filter(|own| *own != "pc") {
        Some(realm) => format!("{}/{}", in_link(realm), in_link(league)),
        None => in_link(league),
    }
}

impl Live {
    fn search(&mut self) {
        self.queue.push_back(Request::Search { body: self.query.clone() });
    }

    fn end(&mut self, own: std::result::Result<Vec<Listing>, String>) {
        self.outcome.get_or_insert(own);
        self.queue.clear();
        self.pending.clear();
    }

    fn fetch(&mut self, ids: &[String], search: &str, purpose: Use) {
        let blocks: Vec<&[String]> = ids[..ids.len().min(self.most)].chunks(BLOCK).collect();
        for (block, ids) in blocks.iter().enumerate() {
            self.queue.push_back(Request::Fetch { path: format!("{}/fetch/{}?query={search}", self.api, ids.join(",")), block });
        }
        self.batch = Some(Batch { purpose, blocks: vec![None; blocks.len()] });
        if blocks.is_empty() {
            self.fetched();
        }
    }

    /// Asks again from another least sum.
    fn search_from(&mut self, least: impl Fn(f64) -> f64) {
        let mut search: Value = serde_json::from_str(&self.query).unwrap_or_default();
        let Some(group) = search.pointer_mut("/query/stats/0").filter(|own| own.is_object()) else {
            return self.end(Err("the search has no stats".into()));
        };
        let own = least(number(&group["value"]["min"]).unwrap_or(0.0));
        if !group["value"].is_object() {
            group["value"] = json!({});
        }
        group["value"]["min"] = lua_number(own);
        self.query = search.to_string();
        self.search();
    }

    fn searched(&mut self, game: Game, body: &str) {
        let answer: Value = serde_json::from_str(body).unwrap_or_default();
        if !answer.is_object() {
            return self.end(Err("Failed to Get Trade response".into()));
        }
        self.searches += 1;
        let ids: Vec<String> = list(&answer, "result").iter().filter_map(|own| own.as_str().map(str::to_string)).collect();
        let search = answer["id"].as_str().unwrap_or_default().to_string();
        if !search.is_empty() && !self.by_link {
            self.query_id = Some(search.clone());
        }
        let is_last = self.by_link || self.searches >= MOST_SEARCHES;
        if ids.is_empty() {
            let problem = match (&answer["error"], shown(&answer["error"]["code"]), answer["error"]["message"].as_str()) {
                (Value::Null, ..) => NONE_FOUND.to_string(),
                (_, Some(_), Some(own)) if own.contains("Logging in will increase this limit") => "Authorization is invalid. Please Re-Log and reset".into(),
                (_, Some(code), Some(own)) => format!("[ {code}: {own} ]"),
                _ => "Encountered unknown error, check console for details.".into(),
            };
            if problem != NONE_FOUND || is_last {
                return self.end(Err(problem));
            }
        }
        let (total, most) = (number(&answer["total"]).unwrap_or(0.0), self.most as f64);
        let is_enough = if game == Game::Poe2 { total > most } else { total >= most };
        if self.by_link || is_enough && total < MOST_COUNTED || is_last {
            let purpose = if self.before.is_some() && most > total { Use::Fill } else { Use::Results };
            self.fetch(&ids, &search, purpose);
        } else if total < most {
            self.search_from(|least| least / 2.0);
        } else {
            self.fetch(&ids[..ids.len().min(BLOCK)], &search, Use::Raise);
            self.named = (ids, search);
        }
    }

    fn fetched_block(&mut self, game: Game, block: usize, body: &str) {
        let answer: std::result::Result<Value, _> = serde_json::from_str(body);
        let found = match &answer {
            Err(_) => return self.end(Err("JSON Parse Error: ".into())),
            Ok(own) if !own["result"].is_array() => return self.end(Err("Failed to Get Trade Items: ".into())),
            Ok(own) => list(own, "result").iter().filter_map(|own| listing(game, own)).collect(),
        };
        if let Some(own) = self.batch.as_mut().and_then(|own| own.blocks.get_mut(block)) {
            *own = Some(found);
        }
        if self.batch.as_ref().is_some_and(|own| own.blocks.iter().all(Option::is_some)) {
            self.fetched();
        }
    }

    /// Goes on once every listing that was asked for is here.
    fn fetched(&mut self) {
        let Some(batch) = self.batch.take() else { return };
        let mut found: Vec<Listing> = batch.blocks.into_iter().flatten().flatten().collect();
        match batch.purpose {
            Use::Results => self.end(Ok(found)),
            Use::Raise => {
                let best = found.first().and_then(|own| own.sum.parse::<f64>().ok()).unwrap_or(0.0);
                let (ids, search) = std::mem::take(&mut self.named);
                self.before = Some((ids, search, found));
                self.search_from(|least| (best + least) / 2.0);
            }
            Use::Fill => {
                let (ids, search, before) = self.before.take().unwrap_or_default();
                for own in before {
                    if found.len() < self.most && !found.iter().any(|known| known.id == own.id) {
                        found.push(own);
                    }
                }
                let more = ids.into_iter().filter(|id| !found.iter().any(|own| own.id == *id)).take(self.most - found.len().min(self.most));
                let more: Vec<String> = more.collect();
                self.kept = found;
                self.fetch(&more, &search, Use::FillMore);
            }
            Use::FillMore => {
                let mut out = std::mem::take(&mut self.kept);
                out.append(&mut found);
                self.end(Ok(out));
            }
        }
    }

    /// The search as it goes out. The most useful stats come first, so one over the site's limit loses its last ones.
    fn trim(&mut self, limit: Option<Limit>, body: &str) -> String {
        let trimmed = limit.and_then(|limit| {
            let mut search: Value = serde_json::from_str(body).ok()?;
            let at = weight_group(&search)?;
            let group = search["query"]["stats"][at].as_object_mut()?;
            let filters = group.get_mut("filters")?.as_array_mut()?;
            let total = filters.len();
            if total <= limit.weights {
                return None;
            }
            filters.truncate(limit.weights);
            // The least sum is a share of the sum over every stat, which the kept ones cannot reach.
            group.remove("value");
            Some(((limit.weights, total), search.to_string()))
        });
        match trimmed {
            Some((sizes, own)) => {
                self.trimmed = Some(sizes);
                own
            }
            None => body.into(),
        }
    }

    /// The first answer to a trimmed search is the one to use, because it has no least sum to change.
    fn settle(&mut self, body: &str) -> Option<String> {
        let mut answer: Value = serde_json::from_str(body).ok()?;
        let count = answer["result"].as_array()?.len();
        if count == 0 {
            self.end(Err(NONE_FOUND.into()));
            return None;
        }
        let total = number(&answer["total"]).unwrap_or(0.0).min(MOST_COUNTED - 1.0).max(self.most as f64 + 1.0);
        answer["total"] = lua_number(total);
        Some(answer.to_string())
    }
}

/// What a listing does for the build, in one or in several ways to use it.
struct Judged {
    order: f64,
    weight: f64,
    stats: Vec<f64>,
}

struct Judge<'a> {
    engine: &'a ReduxEngine,
    data: &'a ItemData,
    bench: &'a Bench,
    build: Build,
    base: Vec<f64>,
    sums_skills: bool,
    weights: &'a [Weight],
}

impl<'a> Judge<'a> {
    fn new(engine: &'a ReduxEngine, data: &'a ItemData, bench: &'a Bench, weights: &'a [Weight]) -> Result<Self> {
        let build = engine.current_build()?;
        let now = Tally::new(engine, &build)?;
        let sums_skills = now.full_dps().is_some();
        Ok(Self { engine, data, bench, base: values(weights, &now, sums_skills), build, sums_skills, weights })
    }

    fn values_of(&self, build: &Build) -> Option<Vec<f64>> {
        Some(values(self.weights, &Tally::new(self.engine, build).ok()?, self.sums_skills))
    }

    fn judged(&self, after: Vec<f64>, share: f64) -> Judged {
        let weight = weighted(self.weights, &self.base, &after) / share;
        let stats = self.weights.iter().zip(self.base.iter().zip(&after)).map(|(own, (&before, &after))| change(own, before, after)).collect();
        Judged { order: weight, weight, stats }
    }

    /// The passives of a jewel are weighed by the point, with one for the socket and one for the way there.
    fn passives(&self, text: &str) -> Option<Judged> {
        if self.engine.game() == Game::Poe2 {
            let tree = self.engine.tree_for_build(&self.build);
            let names: Vec<String> = text.lines().filter_map(|line| line.split_once("Allocates ")).map(|own| own.1.trim_end().to_lowercase()).collect();
            let add = tree.nodes().iter().filter(|node| node.kind == redux_core::NodeKind::Notable && names.contains(&node.name.to_lowercase())).map(|node| node.id);
            let build = Change { add: add.collect(), ..Change::default() }.apply(&self.build);
            return Some(self.judged(self.values_of(&build)?, 1.0));
        }
        let names = text.lines().filter_map(|line| line.split_once("1 Added Passive Skill is ")).map(|own| own.1.trim_end());
        let lines: Vec<&Vec<String>> = names.filter_map(|name| self.bench.cluster_passives.get(name)).map(|own| &own.stats).collect();
        let ways: &[&[usize]] = match lines.len() {
            0 => return None,
            1 => &[&[0]],
            2 => &[&[0, 1]],
            _ => &[&[0, 1], &[0, 2], &[1, 2], &[0, 1, 2]],
        };
        let judged = ways.iter().filter_map(|way| {
            let own: Vec<String> = way.iter().flat_map(|at| lines[*at].iter().cloned()).collect();
            Some(self.judged(self.values_of(&with_modifiers(&self.build, "Megalomaniac", &own)?)?, way.len() as f64 + 2.0))
        });
        let mut judged: Vec<Judged> = judged.collect();
        let order = judged.iter().map(|own| own.weight).sum();
        judged.sort_by(|a, b| b.weight.total_cmp(&a.weight));
        judged.into_iter().next().map(|own| Judged { order, ..own })
    }

    fn judge(&self, target: &Target, listing: &Listing) -> Option<Judged> {
        if target.is("Megalomaniac") {
            return self.passives(&listing.text);
        }
        let item = Item::from_raw(self.data, &listing.text).text(self.data);
        let build = self.engine.changed(ItemChange::Replace { slot: target.slot_name(), item: Some(&item), edits: false }).ok()?;
        Some(self.judged(self.values_of(&build)?, 1.0))
    }
}

impl Session {
    /// The listings of a row in one of four orders, and whether prices were missing for that order.
    fn listings(&mut self, key: &str, sort: &str, weights: &[Weight]) -> Result<(Vec<Value>, bool)> {
        self.hand_over()?;
        self.trader();
        let stored = self.trader.stored.get(key).ok_or_else(|| failed("this row has no trade results"))?;
        let (data, bench) = (self.item_data()?, self.bench()?);
        let judge = Judge::new(&self.engine, data, &bench, weights)?;
        let judged: Vec<Option<Judged>> = self.engine.with_calc_threads(|| stored.listings.par_iter().map(|own| judge.judge(&stored.target, own)).collect())?;
        let price = |own: &Listing| self.trader.rates.in_divines(own.currency.as_deref()?, own.amount?);
        let prices: Option<Vec<f64>> = stored.listings.iter().map(price).collect();
        let needs_prices = matches!(sort, "StatValuePrice" | "Price");
        let mut rows: Vec<(usize, &Listing, Judged)> = stored.listings.iter().zip(judged).enumerate().filter_map(|(at, (own, judged))| Some((at, own, judged?))).collect();
        match (&prices, sort) {
            (_, "Weight") => {}
            (Some(prices), "Price") => rows.sort_by(|a, b| prices[a.0].total_cmp(&prices[b.0])),
            (Some(prices), "StatValuePrice") => {
                let worth = |own: &(usize, &Listing, Judged)| own.2.order - PRICE_SHARE * prices[own.0].log10();
                rows.sort_by(|a, b| worth(b).total_cmp(&worth(a)));
            }
            _ => rows.sort_by(|a, b| b.2.order.total_cmp(&a.2.order)),
        }
        let whole: f64 = weights.iter().map(|own| own.by).sum();
        let row = |(at, own, judged): (usize, &Listing, Judged)| {
            let item = Item::from_raw(data, &own.text);
            let kept = |own: f64, most: f64| if own.is_nan() { 0.0 } else { own.clamp(-most, most) };
            let changes: Vec<f64> = judged.stats.iter().map(|own| kept(*own, 99_999.0)).collect();
            let score: f64 = changes.iter().zip(weights).map(|(own, weight)| own * weight.by).sum();
            let stats = changes.iter().zip(weights).map(|(own, weight)| json!({ "label": weight.label, "stat": weight.stat, "change": lua_number(*own), "weight": lua_number(weight.by) }));
            json!({
                "index": at + 1,
                "name": item.name,
                "rarity": item.rarity,
                "raw": own.text,
                "amount": lua_number(own.amount.unwrap_or(0.0)),
                "currency": own.currency.as_deref().unwrap_or_default(),
                "priceType": own.price_type,
                "whisper": own.whisper,
                "trader": own.trader,
                "weight": lua_number(kept(judged.weight, 1e9)),
                "score": (whole > 0.0).then(|| lua_number(score / whole)),
                "stats": stats.collect::<Vec<_>>(),
            })
        };
        Ok((rows.into_iter().map(row).collect(), needs_prices && prices.is_none()))
    }

    /// Keeps the listings that fit the slot and lists them.
    fn finish_live(&mut self, live: &mut Live, found: Vec<Listing>) -> Result<()> {
        let bench = self.bench()?;
        let data = self.item_data()?;
        let slot = live.target.slot.as_deref();
        let fits = |own: &Listing| {
            let item = Item::from_raw(data, &own.text);
            item.base.is_some() && slot.is_none_or(|slot| bench.takes(data, &item, slot))
        };
        let mut listings: Vec<Listing> = found.into_iter().filter(fits).collect();
        if !live.by_link {
            for own in &mut listings {
                if let Some(text) = adjusted(&bench, data, &self.trader.adjust, live.target.slot_name(), &own.text) {
                    own.text = text;
                }
            }
        }
        let own = Stored { target: live.target.clone(), listings, query: Some(live.query.clone()) };
        self.trader().stored.insert(live.key.clone(), own);
        let (rows, unpriced) = self.listings(&live.key, &live.sort, &live.weights)?;
        live.shown = Some((rows.into(), unpriced));
        Ok(())
    }

    fn live_state(&mut self, mut live: Live) -> Result<Value> {
        let mut requests = Vec::new();
        let limit = self.trader.limit;
        while let Some(request) = live.queue.pop_front() {
            self.trader.last_request += 1;
            let id = self.trader.last_request;
            let (kind, url, body) = match &request {
                Request::Search { body } => ("search", format!("{}/search/{}", live.api, live.place), Some(live.trim(limit, body))),
                Request::Fetch { path, .. } => ("fetch", path.clone(), None),
            };
            requests.push(json!({ "id": id, "kind": kind, "url": url, "body": body }));
            live.pending.insert(id, Sent { request, body });
        }
        if let (Some(Ok(found)), None) = (&live.outcome, &live.shown) {
            let found = found.clone();
            self.finish_live(&mut live, found)?;
        }
        let (results, unpriced) = live.shown.clone().unwrap_or((Value::Null, false));
        let out = json!({
            "requests": requests,
            "done": live.outcome.is_some(),
            "error": live.outcome.as_ref().and_then(|own| own.as_ref().err()),
            "results": results,
            "unpriced": unpriced,
            "queryId": live.query_id,
            "refusal": live.refusal,
            "trimmed": live.trimmed.map(|(used, total)| json!({ "used": used, "total": total })),
            "signInHelps": live.sign_in || live.trimmed.is_some() && limit.is_some_and(|own| own.sign_in),
            "equipSlot": live.target.slot,
        });
        self.trader.live = Some(live);
        Ok(out)
    }
}

/// What the player chose to do with the runes, anoints and enchantments of found items.
fn adjusted(bench: &Bench, data: &ItemData, adjust: &Adjust, slot: &str, text: &str) -> Option<String> {
    let mut item = Item::from_raw(data, text);
    item.base.as_ref()?;
    let is = |own: &Option<String>, wanted: &str| own.as_deref() == Some(wanted);
    let (copy, remove) = ("Copy Current", "Remove");
    if data.is_poe2() {
        if is(&adjust.runes, copy) || is(&adjust.anoint, copy) {
            bench.copy_worn(data, &mut item, true, true, slot);
        } else if is(&adjust.runes, remove) {
            remove_runes(data, &mut item);
        } else if is(&adjust.anoint, remove) {
            item.enchant_lines.clear();
        } else {
            return None;
        }
        return Some(item.text(data));
    }
    item.normalise_quality(data);
    if is(&adjust.eldritch, copy) || is(&adjust.enchant, copy) {
        bench.copy_worn(data, &mut item, true, true, slot);
    } else if is(&adjust.eldritch, remove) {
        if item.influences[6..].iter().any(|own| *own) {
            item.implicit_lines.clear();
        }
    } else if is(&adjust.enchant, remove) {
        item.enchant_lines.clear();
    }
    Some(item.text(data))
}

fn start(session: &mut Session, params: &Value) -> Result<Value> {
    session.hand_over()?;
    let game = session.game();
    let target = session.target(&session.bench()?, params)?;
    let league = text(params, "league").filter(|own| !own.is_empty()).ok_or_else(|| failed("params.league is required"))?;
    let link = text(params, "url").filter(|own| !own.is_empty());
    let query = text(params, "query");
    if link.is_none() && query.is_none() {
        return Err(failed("params.query or params.url is required"));
    }
    let weights = session.weights(&params["statWeights"])?;
    let realm = realm(game, &params["realm"]).to_string();
    let trader = session.trader();
    if params["fullSize"] == true {
        trader.limit = None;
    }
    trader.rates.of = (realm.clone(), league.into());
    let mut live = Live {
        key: if params["similar"] == true { "similar".into() } else { target.key.clone() },
        target,
        weights,
        by_link: link.is_some(),
        sort: text(params, "sort").unwrap_or("StatValue").into(),
        api: format!("https://www.pathofexile.com/api/{}", if game == Game::Poe2 { "trade2" } else { "trade" }),
        place: place(Some(&realm), league),
        most: BLOCK * number(&params["pages"]).unwrap_or(2.0).floor().clamp(1.0, 10.0) as usize,
        query: query.unwrap_or_default().into(),
        searches: 0,
        before: None,
        named: Default::default(),
        batch: None,
        kept: Vec::new(),
        queue: VecDeque::new(),
        pending: BTreeMap::new(),
        outcome: None,
        shown: None,
        query_id: None,
        refusal: None,
        trimmed: None,
        sign_in: false,
    };
    match link.map(|link| search_in_link(game, link)) {
        Some(Err(e)) => live.end(Err(e.into())),
        Some(Ok((place, query))) => {
            (live.place, live.query) = (place, query);
            live.search();
        }
        None => live.search(),
    }
    session.live_state(live)
}

fn reply(session: &mut Session, params: &Value) -> Result<Value> {
    let unwanted = || failed("that trade request is no longer wanted");
    let game = session.game();
    let id = number(&params["id"]).ok_or_else(unwanted)? as u64;
    let trader = session.trader();
    let sent = trader.live.as_mut().and_then(|own| own.pending.remove(&id)).ok_or_else(unwanted)?;
    let mut live = trader.live.take().ok_or_else(unwanted)?;
    let status = number(&params["status"]).unwrap_or(0.0) as i64;
    let mut body = text(params, "body").unwrap_or_default().to_string();
    match &sent.request {
        Request::Search { body: whole } => {
            let out = sent.body.as_deref().unwrap_or(whole);
            if status == 400 && body.contains("Query is too complex") {
                live.sign_in = body.contains("Logging in will increase this limit");
                let size = weight_count(out).unwrap_or(0);
                if size > 2 {
                    trader.limit = Some(Limit { weights: if size <= 4 { size - 1 } else { size / 2 }, sign_in: live.sign_in });
                    live.queue.push_front(sent.request);
                    return session.live_state(live);
                }
                live.refusal = Some("complex");
            }
            if status == 200 && out != whole {
                match live.settle(&body) {
                    Some(own) => body = own,
                    None if live.outcome.is_some() => return session.live_state(live),
                    None => {}
                }
            }
            if status == 200 || status == 400 {
                live.searched(game, &body);
            } else {
                live.end(Err(format!("Response code: {status}")));
            }
        }
        Request::Fetch { .. } if status != 200 => live.end(Err(format!("Response code: {status}"))),
        Request::Fetch { block, .. } => live.fetched_block(game, *block, &body),
    }
    session.live_state(live)
}

fn again(session: &mut Session, params: &Value) -> Result<Value> {
    let weights = session.weights(&params["statWeights"])?;
    let (rows, unpriced) = session.listings(text(params, "key").unwrap_or_default(), text(params, "sort").unwrap_or("StatValue"), &weights)?;
    Ok(json!({ "results": rows, "unpriced": unpriced }))
}

/// The listings the Trader has, without the names of their sellers.
fn stored(session: &mut Session, params: &Value) -> Result<Value> {
    let sort = match &params["sort"] {
        Value::Null => "StatValue",
        own => own.as_str().filter(|own| SORTS.contains(own)).ok_or_else(|| failed("sort must be StatValue, StatValuePrice, Price or Weight"))?,
    };
    let limit = number(&params["limit"]).unwrap_or(5.0).floor().clamp(1.0, 20.0) as usize;
    let wanted = text(params, "slot");
    let is_wanted = |key: &str| key != "similar" && wanted.is_none_or(|own| key == own || key.strip_prefix("special:") == Some(own));
    let keys: Vec<String> = session.trader().stored.keys().filter(|key| is_wanted(key)).cloned().collect();
    let weights = session.weights(&Value::Null)?;
    let mut rows = Vec::new();
    for key in keys {
        let (mut results, unpriced) = session.listings(&key, sort, &weights)?;
        let total = results.len();
        results.truncate(limit);
        for own in results.iter_mut().filter_map(Value::as_object_mut) {
            own.remove("whisper");
            own.remove("trader");
        }
        let slot = session.trader.stored.get(&key).and_then(|own| own.target.slot.clone());
        rows.push(json!({ "key": key, "special": key.strip_prefix("special:"), "slot": slot, "total": total, "unpriced": unpriced, "results": results }));
    }
    let used = weights.iter().map(|own| json!({ "stat": own.stat, "weight": lua_number(own.by) }));
    Ok(json!({ "rows": rows, "weights": used.collect::<Vec<_>>() }))
}

fn object<'a>(own: &'a mut Map<String, Value>, name: &str) -> Result<&'a mut Map<String, Value>> {
    let entry = own.entry(name).or_insert(Value::Null);
    if !entry.is_object() {
        *entry = json!({});
    }
    entry.as_object_mut().ok_or_else(|| failed("no such trade result"))
}

/// The search that finds one listing again. The weights leave the site's page empty, so they are not in it.
fn listing_query(session: &mut Session, params: &Value) -> Result<Value> {
    let game = session.game();
    let missing = || failed("no such trade result");
    session.trader();
    let own = session.trader.stored.get(text(params, "key").unwrap_or_default()).ok_or_else(missing)?;
    let listing = number(&params["index"]).filter(|at| *at >= 1.0).and_then(|at| own.listings.get(at as usize - 1)).ok_or_else(missing)?;
    let search: Value = own.query.as_deref().and_then(|own| serde_json::from_str(own).ok()).ok_or_else(missing)?;
    let Value::Object(mut query) = search["query"].clone() else { return Err(missing()) };
    let mut stats: Vec<Value> = list(&search["query"], "stats").iter().filter(|own| !matches!(own["type"].as_str(), Some("weight" | "weight2"))).cloned().collect();
    if stats.is_empty() {
        stats.push(json!({ "type": "and", "filters": [] }));
    }
    query.insert("stats".into(), stats.into());
    let filters = object(&mut query, "filters")?;
    let trade = object(filters, "trade_filters")?;
    trade.insert("disabled".into(), false.into());
    let trade = object(trade, "filters")?;
    trade.insert("account".into(), json!({ "input": listing.trader }));
    let priced = currencies(game).iter().find(|(id, _)| !id.is_empty() && listing.currency.as_deref() == Some(id));
    if let Some(((id, _), amount)) = priced.zip(listing.amount.map(lua_number)) {
        trade.insert("price".into(), json!({ "option": id, "min": amount, "max": amount }));
    }
    let item = Item::from_raw(session.item_data()?, &listing.text);
    if let Some(level) = item.item_level.map(lua_number) {
        let group = if game == Game::Poe2 { "type_filters" } else { "misc_filters" };
        let group = object(filters, group)?;
        group.insert("disabled".into(), false.into());
        object(group, "filters")?.insert("ilvl".into(), json!({ "min": level, "max": level }));
    }
    if let Some(base) = item.base_name.filter(|_| query.get("type").is_none_or(Value::is_null)) {
        // The variants of a base differ by a suffix in brackets that the site does not know.
        query.insert("type".into(), gsub(&base, "%s+%b()$", "").into());
    }
    Ok(json!({ "state": link_state(&Value::Object(query))? }))
}
