//! The Trader: what it can search for, and the weights a search goes by.

pub(super) mod online;
pub(super) mod results;
pub(super) mod search;
pub(super) mod similar;

use redux_core::{Build, Game, NodeId, Result};
use redux_data::trade_words::TradeMod;
use redux_items::bench::{Bench, Slot};
use redux_items::data::ItemData;
use redux_items::item::Item;
use serde_json::{json, Map, Value};

use super::{failed, not_native, number, Method, Session};
use crate::bridge::power::Change;
use crate::reads::{ItemState, Tally};
use crate::ReduxEngine;

pub(super) const METHODS: &[(&str, Method)] = &[
    ("trade_status_options", |_, _| Ok(status_options())),
    ("trade_weights_get", |session, _| session.trade_weights()),
    ("trade_weights_set", |session, params| session.set_trade_weights(params)),
    ("trade_rows", |session, _| session.trade_rows()),
    ("trade_options", |session, _| Ok(options(session.game()))),
    ("trade_mods", |session, params| session.trade_mods(params)),
];

/// The site's filter of listings, in the order PoB lists it.
const STATUSES: [(&str, &str); 5] = [
    ("securable", "Instant buyout"),
    ("available", "Buyout or fixed price"),
    ("onlineleague", "Online in this league"),
    ("online", "Online anywhere"),
    ("any", "Any listing"),
];

const CURRENCIES_POE2: &[(&str, &str)] = &[
    ("", "Exalted Orb Equivalent"),
    ("exalted", "Exalted Orb"),
    ("chaos", "Chaos Orb"),
    ("divine", "Divine Orb"),
    ("aug", "Orb of Augmentation"),
    ("transmute", "Orb of Transmutation"),
    ("regal", "Regal Orb"),
    ("vaal", "Vaal Orb"),
    ("annul", "Orb of Annulment"),
    ("alch", "Orb of Alchemy"),
    ("mirror", "Mirror of Kalandra"),
];
const CURRENCIES_POE1: &[(&str, &str)] = &[
    ("", "Chaos Orb Equivalent"),
    ("chaos", "Chaos Orb"),
    ("divine", "Divine Orb"),
    ("alch", "Orb of Alchemy"),
    ("alt", "Orb of Alteration"),
    ("chrome", "Chromatic Orb"),
    ("exalted", "Exalted Orb"),
    ("blessed", "Blessed Orb"),
    ("chisel", "Cartographer's Chisel"),
    ("gcp", "Gemcutter's Prism"),
    ("jewellers", "Jeweller's Orb"),
    ("scour", "Orb of Scouring"),
    ("regret", "Orb of Regret"),
    ("fusing", "Orb of Fusing"),
    ("chance", "Orb of Chance"),
    ("regal", "Regal Orb"),
    ("vaal", "Vaal Orb"),
];

/// Pseudo stats of areas and league items, which no slot holds.
const PSEUDO_OF_OTHERS: [&str; 6] =
    ["pseudo.lake", "pseudo.pseudo_lake", "pseudo.pseudo_logbook", "pseudo.pseudo_temple", "pseudo.pseudo_map", "pseudo.pseudo_ritual"];

const MAX_RATIO: f64 = 2.0;
const MISC_STATS: [&str; 3] = ["TotalDPS", "TotalDotDPS", "CombinedDPS"];

#[derive(Clone, Copy, Debug, PartialEq)]
enum Needs {
    Nothing,
    Socket,
    Ring,
}

/// A unique that is searched by name and weighed by its own modifiers.
#[derive(Debug)]
struct Special {
    name: &'static str,
    needs: Needs,
    corrupted: bool,
}

const SPECIALS_POE2: &[Special] = &[
    Special { name: "Megalomaniac", needs: Needs::Socket, corrupted: true },
    Special { name: "Heart of the Well", needs: Needs::Socket, corrupted: false },
    Special { name: "Against the Darkness", needs: Needs::Socket, corrupted: false },
    Special { name: "Pale Sovereign's Demand", needs: Needs::Socket, corrupted: true },
];
const SPECIALS_POE1: &[Special] = &[
    Special { name: "Megalomaniac", needs: Needs::Nothing, corrupted: true },
    Special { name: "Watcher's Eye", needs: Needs::Socket, corrupted: false },
    Special { name: "Pearl of Tsoatha", needs: Needs::Ring, corrupted: false },
];

fn specials(game: Game) -> &'static [Special] {
    if game == Game::Poe2 { SPECIALS_POE2 } else { SPECIALS_POE1 }
}

fn currencies(game: Game) -> &'static [(&'static str, &'static str)] {
    if game == Game::Poe2 { CURRENCIES_POE2 } else { CURRENCIES_POE1 }
}

/// What the Trader keeps while a build is open.
#[derive(Default)]
pub(super) struct Trader {
    generation: u64,
    search: Option<search::Search>,
    live: Option<results::Live>,
    stored: std::collections::BTreeMap<String, results::Stored>,
    adjust: Adjust,
    /// The most weighted stats the site took, once it refused a search with more.
    limit: Option<results::Limit>,
    last_request: u64,
    rates: online::Rates,
    pub(super) fetch: Option<online::Fetch>,
}

/// What is done to found items before they are weighed.
#[derive(Clone, Debug, Default)]
struct Adjust {
    runes: Option<String>,
    anoint: Option<String>,
    eldritch: Option<String>,
    enchant: Option<String>,
}

#[derive(Clone, Debug)]
struct Weight {
    stat: String,
    label: String,
    by: f64,
}

impl Weight {
    fn is_better_lower(&self) -> bool {
        self.stat.ends_with("TakenHit")
    }

    fn signed(&self, ratio: f64) -> f64 {
        if self.is_better_lower() { -ratio } else { ratio }
    }

    /// The value of the stat with the damage of minions, in a build that sums its skills or in one that does not.
    fn value(&self, tally: &Tally, sums_skills: bool) -> f64 {
        let of_all = |name: &str| tally.number(false, name) + tally.number(true, name);
        match self.stat.as_str() {
            "FullDPS" if sums_skills => tally.full_dps().unwrap_or(0.0),
            "FullDPS" => MISC_STATS.iter().map(|name| of_all(name)).sum(),
            name => match name.strip_prefix("Minion") {
                Some(name) => tally.number(true, name),
                None if name == "AverageDamage" || name == "TotalDot" || name.contains("DPS") => of_all(name),
                None => tally.number(false, name),
            },
        }
    }
}

fn values(weights: &[Weight], tally: &Tally, sums_skills: bool) -> Vec<f64> {
    weights.iter().map(|own| own.value(tally, sums_skills)).collect()
}

fn weighted(weights: &[Weight], before: &[f64], after: &[f64]) -> f64 {
    let ratio = |before: f64, after: f64| match (before, after) {
        _ if before == f64::INFINITY => 0.0,
        _ if after == f64::INFINITY => MAX_RATIO,
        _ => (after / if before == 0.0 { 1.0 } else { before }).min(MAX_RATIO),
    };
    weights.iter().zip(before.iter().zip(after)).map(|(own, (&before, &after))| own.signed(ratio(before, after)) * own.by).sum()
}

/// The build with passives it has no way to. A build that is not settled yet would drop them again.
fn with_passives(engine: &ReduxEngine, build: &Build, add: Vec<NodeId>) -> Build {
    let settled = redux_calc::gear_state::with_settled_weapon_sets(build, Some(engine.tree_for_build(build)), Some(engine.bases()), engine.skills());
    Change { add, ..Change::default() }.apply(&settled)
}

/// The change of one stat in percent, at most double.
fn change(own: &Weight, before: f64, after: f64) -> f64 {
    let ratio = match (before, after) {
        _ if before == f64::INFINITY => if after == f64::INFINITY { 1.0 } else { 0.0 },
        _ if after == f64::INFINITY => MAX_RATIO,
        _ if before == 0.0 => if after == 0.0 { 1.0 } else if after > 0.0 { MAX_RATIO } else { 0.0 },
        _ => (after / before).min(MAX_RATIO),
    };
    (own.signed(ratio) - own.signed(1.0)) * 100.0
}

/// A number the way Lua writes it, with up to 14 digits.
fn lua_number(value: f64) -> Value {
    let value: f64 = format!("{value:.13e}").parse().unwrap_or(value);
    if value.fract() == 0.0 && value.abs() < 1e15 { json!(value as i64) } else { json!(value) }
}

/// The site's searches write an empty table as a list.
fn table(own: Map<String, Value>) -> Value {
    if own.is_empty() { json!([]) } else { Value::Object(own) }
}

/// The place an item would go: a slot, or a row for a unique with the socket or ring it needs.
#[derive(Clone, Debug)]
struct Target {
    key: String,
    special: Option<&'static Special>,
    slot: Option<String>,
}

impl Target {
    fn slot_name(&self) -> &str {
        self.slot.as_deref().unwrap_or_default()
    }

    fn is_corrupted(&self) -> bool {
        self.special.is_some_and(|own| own.corrupted)
    }

    fn is(&self, name: &str) -> bool {
        self.special.is_some_and(|own| own.name == name)
    }
}

fn text<'a>(params: &'a Value, name: &str) -> Option<&'a str> {
    params[name].as_str()
}

fn realm(game: Game, asked: &Value) -> &str {
    match (game, asked.as_str()) {
        (Game::Poe2, _) => "poe2",
        (_, Some(own @ ("xbox" | "sony"))) => own,
        _ => "pc",
    }
}

fn status_options() -> Value {
    json!({ "options": STATUSES.iter().map(|(id, label)| json!({ "id": id, "label": label })).collect::<Vec<_>>() })
}

fn options(game: Game) -> Value {
    let poe2 = game == Game::Poe2;
    let list = |own: &[&str], shown: bool| if shown { json!(own) } else { Value::Null };
    let behaviours = ["Copy Current", "Keep", "Remove"];
    json!({
        "currencies": currencies(game).iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        "realms": if poe2 { json!(["poe2"]) } else { json!(["pc", "xbox", "sony"]) },
        "jewelTypes": jewel_types(game),
        "sorts": ["StatValue", "StatValuePrice", "Price", "Weight"],
        "runeBehaviours": list(&behaviours, poe2),
        "anointBehaviours": list(&behaviours, poe2),
        "eldritch": list(&["Copy Current", "Keep regular", "Keep regular+presence", "Remove"], !poe2),
        "enchantModes": list(&["Keep", "Copy Current", "Remove"], !poe2),
        "links": !poe2,
        "scourge": !poe2,
        "talisman": !poe2,
    })
}

fn jewel_types(game: Game) -> [&'static str; 3] {
    if game == Game::Poe2 { ["Base", "Radius", "Any"] } else { ["Base", "Abyss", "Any"] }
}

/// The site's category for a slot and the one the modifiers are listed under.
fn category(game: Game, slot: &str, kind: Option<&str>) -> Option<(&'static str, Option<&'static str>)> {
    let poe2 = game == Game::Poe2;
    if poe2 && slot.contains("Jewel") {
        return Some(("jewel", Some("Jewel")));
    }
    if slot.strip_prefix("Weapon ").is_some_and(|rest| rest.starts_with(|own: char| own.is_ascii_digit())) {
        let Some(kind) = kind else { return Some(("weapon.one", Some("1HWeapon"))) };
        let own = match kind.replace("Handed", "Hand").as_str() {
            "Shield" => ("armour.shield", "Shield"),
            "Targe" if poe2 => ("armour.focus", "Targe"),
            "Tower Shield" if poe2 => ("armour.towershield", "TowerShield"),
            "Crest Shield" if poe2 => ("armour.crestshield", "CrestShield"),
            "Buckler" if poe2 => ("armour.buckler", "Buckler"),
            "Focus" if poe2 => ("armour.focus", "Focus"),
            "Quiver" => ("armour.quiver", "Quiver"),
            "Bow" => ("weapon.bow", "Bow"),
            "Crossbow" if poe2 => ("weapon.crossbow", "Crossbow"),
            "Trap" if poe2 => ("weapon.trap", "Trap"),
            "Talisman" if poe2 => ("weapon.talisman", "Talisman"),
            "Quarterstaff" if poe2 => ("weapon.warstaff", "Quarterstaff"),
            "Spear" if poe2 => ("weapon.spear", "Spear"),
            "Flail" if poe2 => ("weapon.flail", "Flail"),
            "Staff" => ("weapon.staff", "Staff"),
            "Two Hand Sword" => ("weapon.twosword", "2HSword"),
            "Two Hand Axe" => ("weapon.twoaxe", "2HAxe"),
            "Two Hand Mace" => ("weapon.twomace", "2HMace"),
            "Fishing Rod" => ("weapon.rod", "FishingRod"),
            "One Hand Sword" => ("weapon.onesword", "1HSword"),
            "One Hand Axe" => ("weapon.oneaxe", "1HAxe"),
            "One Hand Mace" => ("weapon.onemace", "1HMace"),
            "Sceptre" => ("weapon.sceptre", "Sceptre"),
            "Wand" => ("weapon.wand", "Wand"),
            "Dagger" => ("weapon.dagger", "Dagger"),
            "Claw" => ("weapon.claw", "Claw"),
            own if own.contains("Two Hand") => ("weapon.twomelee", "2HWeapon"),
            own if own.contains("One Hand") => ("weapon.one", "1HWeapon"),
            _ if poe2 => return None,
            _ => ("weapon", "1HWeapon"),
        };
        return Some((own.0, Some(own.1)));
    }
    let own = match slot {
        "Body Armour" => ("armour.chest", "Chest"),
        "Helmet" => ("armour.helmet", "Helmet"),
        "Gloves" => ("armour.gloves", "Gloves"),
        "Boots" => ("armour.boots", "Boots"),
        "Amulet" => ("accessory.amulet", "Amulet"),
        "Ring 1" | "Ring 2" | "Ring 3" => ("accessory.ring", "Ring"),
        "Belt" => ("accessory.belt", "Belt"),
        _ if poe2 && slot.contains("Flask 1") => ("flask.life", "LifeFlask"),
        _ if poe2 && slot.contains("Flask 2") => ("flask.mana", "ManaFlask"),
        _ if poe2 && slot.contains("Charm") => return Some(("flask", None)),
        _ if !poe2 && slot.contains("Abyssal") => ("jewel.abyss", "AbyssJewel"),
        _ if !poe2 && slot.contains("Jewel") => ("jewel", "Jewel"),
        _ if !poe2 && slot.contains("Flask") => ("flask", "Flask"),
        _ => return None,
    };
    Some((own.0, Some(own.1)))
}

fn sockets(bench: &Bench) -> Vec<&Slot> {
    let open = |own: &&Slot| own.node_id.is_some() && !own.inactive && !own.socket.is_some_and(|own| own.contains_jewel);
    let mut out: Vec<&Slot> = bench.slots.iter().filter(open).collect();
    out.sort_by(|a, b| label(a).cmp(label(b)).then(a.node_id.cmp(&b.node_id)));
    out
}

fn label(slot: &Slot) -> &str {
    slot.label.as_deref().unwrap_or(&slot.name)
}

fn is_called(item: Option<&Item>, name: &str) -> bool {
    item.is_some_and(|item| item.title.as_deref().is_some_and(|own| own.eq_ignore_ascii_case(name)) || item.name.eq_ignore_ascii_case(name))
}

/// What the build keeps of an earlier search.
fn saved_weights(build: &Build) -> Vec<(String, f64)> {
    let Some(own) = build.unread.get("Items").and_then(|own| own.xml.iter().find(|own| own.starts_with("<TradeSearchWeights"))) else { return Vec::new() };
    let attr = |own: &str, name: &str| own.split_once(&format!("{name}=\"")).and_then(|(_, own)| own.split_once('"')).map(|(own, _)| own.to_string());
    own.split("<Stat").skip(1).filter_map(|own| Some((attr(own, " stat")?, attr(own, "weightMult")?.parse().ok()?))).collect()
}

impl Session {
    /// The Trader of the open build. Another build starts without the listings of the one before.
    fn trader(&mut self) -> &mut Trader {
        if self.trader.generation != self.generation {
            let old = std::mem::take(&mut self.trader);
            self.trader = Trader { generation: self.generation, last_request: old.last_request, limit: old.limit, rates: old.rates, fetch: old.fetch, ..Trader::default() };
        }
        &mut self.trader
    }

    fn item_data(&self) -> Result<&ItemData> {
        self.engine.words().items(self.game())
    }

    fn bench(&self) -> Result<Bench> {
        Ok(ItemState::of(&self.engine, &self.known())?.bench)
    }

    /// The label of each stat that items are weighed by.
    fn item_stat(&self, stat: &str) -> Result<Option<&str>> {
        let known = &self.engine.words().sidebar()?.power_stats;
        Ok(known.iter().find(|own| own.stat.as_deref() == Some(stat)).map(|own| own.label.as_str()))
    }

    fn weights(&self, asked: &Value) -> Result<Vec<Weight>> {
        let list = asked.as_array().filter(|list| !list.is_empty());
        let mut own: Vec<(String, f64)> = match list {
            Some(list) => {
                let row = |own: &Value| (own["stat"].as_str().unwrap_or_default().to_string(), number(&own["weightMult"]).unwrap_or(1.0));
                list.iter().map(row).collect()
            }
            None => self.known_weights()?,
        };
        if own.is_empty() {
            own = vec![("FullDPS".into(), 1.0), ("TotalEHP".into(), 0.5)];
        }
        own.into_iter().map(|(stat, by)| Ok(Weight { label: self.item_stat(&stat)?.unwrap_or(&stat).to_string(), stat, by })).collect()
    }

    fn known_weights(&self) -> Result<Vec<(String, f64)>> {
        let mut out = Vec::new();
        for own in saved_weights(&self.build) {
            if self.item_stat(&own.0)?.is_some() {
                out.push(own);
            }
        }
        Ok(out)
    }

    fn trade_weights(&self) -> Result<Value> {
        let rows = self.known_weights()?.into_iter().map(|(stat, by)| json!({ "stat": stat, "weightMult": lua_number(by) }));
        Ok(json!({ "weights": rows.collect::<Vec<_>>() }))
    }

    fn set_trade_weights(&mut self, params: &Value) -> Result<Value> {
        if params["weights"].as_array().is_none_or(Vec::is_empty) {
            return Err(failed("params.weights needs at least one stat"));
        }
        let escaped = |text: &str| text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
        let rows = self.weights(&params["weights"])?.into_iter().filter(|own| own.by > 0.0);
        let rows: String = rows.map(|own| format!("<Stat label=\"{}\" stat=\"{}\" weightMult=\"{:.2}\"/>", escaped(&own.label), escaped(&own.stat), own.by)).collect();
        self.note(|build| {
            let xml = &mut build.unread.entry("Items".into()).or_default().xml;
            xml.retain(|own| !own.starts_with("<TradeSearchWeights"));
            xml.push(format!("<TradeSearchWeights>{rows}</TradeSearchWeights>"));
        })?;
        self.trade_weights()
    }

    fn trade_rows(&self) -> Result<Value> {
        let bench = self.bench()?;
        let mut rows = Vec::new();
        for slot in bench.slots.iter().filter(|own| own.shown && !own.inactive && own.group.as_deref() != Some("wickerman")) {
            let item = bench.items.get(&slot.item);
            rows.push(json!({
                "key": slot.name, "slot": slot.name, "label": label(slot),
                "itemName": item.map(|own| &own.name), "itemRarity": item.map(|own| &own.rarity), "special": null, "needs": null,
            }));
        }
        let sockets = sockets(&bench);
        let rings: Vec<&Slot> = (1..=3).filter_map(|at| bench.slot(&format!("Ring {at}"))).filter(|own| own.shown).collect();
        let first_fit = |slots: &[&Slot], name: &str| -> Option<usize> {
            let named = slots.iter().position(|own| is_called(bench.items.get(&own.item), name));
            named.or_else(|| slots.iter().position(|own| !bench.items.contains_key(&own.item)))
        };
        for own in specials(self.game()) {
            let socket = (own.needs == Needs::Socket).then(|| first_fit(&sockets, own.name)).flatten();
            let ring = (own.needs == Needs::Ring).then(|| first_fit(&rings, own.name)).flatten();
            rows.push(json!({
                "key": format!("special:{}", own.name), "slot": null, "label": own.name,
                "itemName": null, "itemRarity": "UNIQUE", "special": own.name,
                "needs": match own.needs { Needs::Nothing => Value::Null, Needs::Socket => json!("socket"), Needs::Ring => json!("ring") },
                "defaultNodeId": socket.and_then(|at| sockets[at].node_id), "defaultRingSlot": ring.map(|at| &rings[at].name),
            }));
        }
        Ok(json!({
            "rows": rows,
            "sockets": sockets.iter().map(|own| json!({ "nodeId": own.node_id, "label": label(own), "slot": own.name })).collect::<Vec<_>>(),
            "rings": rings.iter().map(|own| json!({ "slot": own.name, "label": label(own) })).collect::<Vec<_>>(),
        }))
    }

    fn target(&self, bench: &Bench, params: &Value) -> Result<Target> {
        let Some(name) = params["special"].as_str() else {
            let name = text(params, "slotName").unwrap_or("nil");
            let slot = bench.slot(name).ok_or_else(|| failed(format!("unknown slot {name}")))?;
            return Ok(Target { key: slot.name.clone(), special: None, slot: Some(slot.name.clone()) });
        };
        let own = specials(self.game()).iter().find(|own| own.name == name).ok_or_else(|| failed(format!("unknown trade row {name}")))?;
        let slot = match own.needs {
            Needs::Nothing => None,
            Needs::Ring => {
                let slot = bench.slot(text(params, "ringSlot").unwrap_or("Ring 1")).filter(|own| own.name.starts_with("Ring "));
                Some(slot.ok_or_else(|| failed(format!("choose a ring slot for {name}")))?)
            }
            Needs::Socket => {
                let node = number(&params["nodeId"]).map(|own| own as u32).or_else(|| sockets(bench).first()?.node_id);
                let slot = bench.slots.iter().find(|own| node.is_some() && own.node_id == node && !own.inactive);
                Some(slot.ok_or_else(|| failed(format!("{name} needs an allocated jewel socket")))?)
            }
        };
        Ok(Target { key: format!("special:{name}"), special: Some(own), slot: slot.map(|own| own.name.clone()) })
    }

    fn trade_mods(&self, params: &Value) -> Result<Value> {
        let bench = self.bench()?;
        let name = text(params, "slotName").unwrap_or("nil");
        let slot = bench.slot(name).ok_or_else(|| failed(format!("unknown slot {name}")))?;
        let kind = category(self.game(), &slot.name, bench.items.get(&slot.item).and_then(|own| own.kind.as_deref())).and_then(|own| own.1);
        let kind = kind.map(|own| if own == "Jewel" { format!("{}Jewel", text(params, "jewelType").unwrap_or("Base")) } else { own.into() });
        let words = self.engine.words().trade()?;
        let mut seen = std::collections::BTreeSet::new();
        let mut mods: Vec<(&TradeMod, &str)> = Vec::new();
        for group in ["Explicit", "Implicit", "Corrupted"] {
            let of_kind = |own: &&TradeMod| kind.as_ref().is_some_and(|kind| own.on.contains_key(kind));
            mods.extend(words.mods.get(group).into_iter().flatten().filter(of_kind).filter(|own| seen.insert(own.id.as_str())).map(|own| (own, group)));
        }
        mods.sort_by(|(a, _), (b, _)| (&a.text, &a.id).cmp(&(&b.text, &b.id)));
        let row = |id: &str, text: &str, kind: &str| json!({ "tradeId": id, "text": text, "type": kind });
        let mut out: Vec<Value> = mods.iter().map(|(own, group)| row(&own.id, &own.text, group)).collect();
        let pseudo = words.groups.iter().filter(|own| own.id == "pseudo").flat_map(|own| &own.entries);
        out.extend(pseudo.filter(|own| !PSEUDO_OF_OTHERS.iter().any(|start| own.id.starts_with(start))).map(|own| row(&own.id, &own.text, "Pseudo")));
        Ok(json!({ "mods": out }))
    }
}
