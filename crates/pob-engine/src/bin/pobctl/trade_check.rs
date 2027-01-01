use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use pob_engine::{EngineConfig, Error};
use serde_json::{json, Map, Value};

use crate::save_check::{chosen_stages, each_stage, failed, stage_file};
use crate::session_check::{answer_paths, boot, Pair};

pub struct Opts {
    pub stages: crate::save_check::Opts,
    /// How many rows of each build are searched. A search tries every modifier in both engines.
    pub searches: usize,
    pub data: Option<PathBuf>,
}

const WORN: &str = "local out = {}\nfor name, slot in pairs(build.itemsTab.slots) do\n\tlocal item = build.itemsTab.items[slot.selItemId]\n\tif item then out[name] = { raw = item:BuildRaw(), base = item.baseName, title = item.title or item.name, rarity = item.rarity } end\nend\nreturn out";
const WORN_START: &str = "local build = launch.main.modes.BUILD\n";
/// Two modifiers can share an id on the site, and PoB takes the one its hash table names first.
/// A line that changes the radius of the tested jewel also keeps it for every line PoB tries after it.
const SORTED_SEARCH: &str = "new(\"TradeQueryGenerator\")\nlocal class = common.classes.TradeQueryGenerator\nlocal weigh = class.GenerateModWeights\nclass.GenerateModWeights = function(self, mods)\n\tlocal keys = {}\n\tfor key in pairs(mods) do keys[#keys + 1] = key end\n\ttable.sort(keys, function(a, b) if type(a) == type(b) then return a < b end return tostring(a) < tostring(b) end)\n\tlocal item = self.calcContext.testItem\n\tself.ownRadius = self.ownRadius or setmetatable({}, { __mode = \"k\" })\n\tself.ownRadius[item] = self.ownRadius[item] or { item.jewelRadiusIndex }\n\tfor _, key in ipairs(keys) do item.jewelRadiusIndex = self.ownRadius[item][1] weigh(self, { [key] = mods[key] }) end\nend\nreturn true";
const PAGES: [(&str, &str); 4] = [
    ("/data/leagues", r#"{"result":[{"id":"Test","realm":"poe2","text":"Test"},{"id":"Test","realm":"pc","text":"Test"},{"id":"Old","realm":"sony","text":"Old"}]}"#),
    (
        "/data/static",
        r#"{"result":[{"id":"Currency","entries":[{"id":"sep","text":""},{"id":"exalted","text":"Exalted Orb"},{"id":"chaos","text":"Chaos Orb"},{"id":"divine","text":"Divine Orb"},{"id":"vaal","text":"Vaal Orb"},{"id":"regal","text":"Regal Orb"}]}]}"#,
    ),
    (
        "/currency-exchange",
        r#"{"markets":[
{"league":"Test","market_pair":["Metadata/Items/Currency/CurrencyModValues","Metadata/Items/Currency/CurrencyRerollRare"],"lowest_ratio":{"Metadata/Items/Currency/CurrencyModValues":1,"Metadata/Items/Currency/CurrencyRerollRare":40},"highest_stock":{"Metadata/Items/Currency/CurrencyModValues":9,"Metadata/Items/Currency/CurrencyRerollRare":500}},
{"league":"Test","market_pair":["Metadata/Items/Currency/CurrencyCorrupt","Metadata/Items/Currency/CurrencyRerollRare"],"lowest_ratio":{"Metadata/Items/Currency/CurrencyCorrupt":8,"Metadata/Items/Currency/CurrencyRerollRare":1},"highest_stock":{"Metadata/Items/Currency/CurrencyCorrupt":70,"Metadata/Items/Currency/CurrencyRerollRare":20}},
{"league":"Test","market_pair":["Metadata/Items/Currency/CurrencyAddModToRare","Metadata/Items/Currency/CurrencyModValues"],"lowest_ratio":{"Metadata/Items/Currency/CurrencyAddModToRare":300,"Metadata/Items/Currency/CurrencyModValues":1},"highest_stock":{"Metadata/Items/Currency/CurrencyAddModToRare":50,"Metadata/Items/Currency/CurrencyModValues":2}},
{"league":"Test","market_pair":["Metadata/Items/Currency/CurrencyAddModToRare","Metadata/Items/Currency/CurrencyRerollRare"],"lowest_ratio":{"Metadata/Items/Currency/CurrencyAddModToRare":7,"Metadata/Items/Currency/CurrencyRerollRare":1},"highest_stock":{"Metadata/Items/Currency/CurrencyAddModToRare":80,"Metadata/Items/Currency/CurrencyRerollRare":2}}]}"#,
    ),
    ("", ""),
];

struct Check<'a> {
    pair: &'a Pair,
    out: BTreeMap<String, String>,
}

fn unpacked(link: &str) -> Value {
    let (start, code) = link.rsplit_once('/').unwrap_or(("", link));
    let query = redux_core::share_code::decode(code).ok().and_then(|own| serde_json::from_str(&own).ok()).unwrap_or(Value::Null);
    json!({ "start": start, "query": query })
}

/// Weighted stats by their id, so that two with equal use can stand in either order.
fn sorted(mut query: Value) -> Value {
    if let Some(filters) = query["stats"][0]["filters"].as_array().filter(|_| query["stats"][0]["type"] == "weight") {
        let own: Map<String, Value> = filters.iter().map(|own| (own["id"].as_str().unwrap_or_default().to_string(), own["value"]["weight"].clone())).collect();
        query["stats"][0]["filters"] = Value::Object(own);
    }
    query
}

/// Rounds each number to nine digits, because the site's weights carry the last digits of two calculations.
fn rounded(own: &Value) -> Value {
    match own {
        Value::Number(own) => json!(own.as_f64().and_then(|own| format!("{own:.8e}").parse::<f64>().ok())),
        Value::Array(own) => own.iter().map(rounded).collect(),
        Value::Object(own) => own.iter().map(|(key, own)| (key.clone(), rounded(own))).collect(),
        own => own.clone(),
    }
}

/// PoB sorts listings of equal use in no fixed order.
fn by_index(mut own: Value) -> Value {
    for rows in ["/results", "/rows/0/results"] {
        if let Some(rows) = own.pointer_mut(rows).and_then(Value::as_array_mut) {
            let order: Vec<Value> = rows.iter().map(|own| own["weight"].clone()).collect();
            rows.sort_by_key(|own| own["index"].as_u64());
            rows.push(json!({ "order": order }));
        }
    }
    own
}

/// PoB lists modifiers with the same text in the order of its hash table.
fn by_text(own: &Value) -> Value {
    let mut own = own["mods"].as_array().cloned().unwrap_or_default();
    own.sort_by_key(|own| (own["text"].to_string(), own["tradeId"].to_string()));
    own.into()
}

/// The sources of each line without its numbers, because PoB keeps the numbers of the modifier it meets first.
fn by_line(own: &Value) -> Value {
    let without_numbers = |text: &str| {
        let mut out = String::new();
        for own in text.to_lowercase().chars() {
            match own {
                '0'..='9' | '.' if out.ends_with('#') => {}
                '0'..='9' => out.push('#'),
                own => out.push(own),
            }
        }
        out
    };
    own["mods"].as_array().into_iter().flatten().map(|own| (without_numbers(own["text"].as_str().unwrap_or_default()), own["sources"].clone())).collect::<Map<_, _>>().into()
}

impl Check<'_> {
    fn compare(&mut self, label: &str, theirs: &Value, ours: &Value) {
        answer_paths(label, &rounded(theirs), &rounded(ours), &mut self.out);
    }

    fn call(&mut self, method: &str, params: &Value, label: &str) -> Option<(Value, Value)> {
        let theirs = self.pair.pob.call(method, params.clone());
        let ours = self.pair.session.borrow_mut().call(method, params);
        match (theirs, ours) {
            (Ok(theirs), Ok(ours)) => return Some((theirs.result, ours)),
            (Ok(_), Err(e)) => {
                self.out.insert(label.into(), format!("only the native engine refuses: {e}"));
            }
            (Err(e), Ok(_)) => {
                self.out.insert(label.into(), format!("only PoB refuses: {e}"));
            }
            _ => {}
        }
        None
    }

    fn both(&mut self, method: &str, params: &Value, label: &str) -> Option<Value> {
        let (theirs, ours) = self.call(method, params, label)?;
        self.compare(label, &by_index(theirs.clone()), &by_index(ours));
        Some(theirs)
    }

    fn similar(&mut self, slot: &str, item: &Value) {
        let of = json!({ "side": "mine", "slot": slot });
        let label = format!("similar {slot}");
        let Some(info) = self.both("buy_similar_info", &of, &label) else { return };
        let rows = |name: &str| -> Vec<Value> {
            let own = info[name].as_array().into_iter().flatten().enumerate();
            own.map(|(at, own)| json!({ "checked": true, "min": own["value"], "max": if at % 2 == 0 { json!("900") } else { json!("") } })).collect()
        };
        for (at, params) in [
            json!({ "side": "mine", "slot": slot, "league": "Test League", "listed": 2, "baseType": true, "ilvlMin": 60, "mods": rows("mods"), "defences": rows("defences") }),
            json!({ "raw": item["raw"], "slot": slot, "realm": info["realms"].as_array().and_then(|own| own.last()), "mods": rows("mods") }),
        ]
        .iter()
        .enumerate()
        {
            let label = format!("{label} link {at}");
            if let Some((theirs, ours)) = self.call("buy_similar_url", params, &label) {
                self.compare(&label, &unpacked(theirs["url"].as_str().unwrap_or_default()), &unpacked(ours["url"].as_str().unwrap_or_default()));
            }
        }
    }

    /// Runs a search in both engines and gives the query PoB wrote.
    fn search(&mut self, params: &Value, label: &str) -> Option<Value> {
        self.call("trade_search_start", params, label)?;
        while self.pair.pob.call("trade_search_step", json!({ "steps": 40 })).is_ok_and(|own| own.result["done"] != true) {}
        while self.pair.session.borrow_mut().call("trade_search_step", &json!({ "steps": 40 })).is_ok_and(|own| own["done"] != true) {}
        let (theirs, ours) = self.call("trade_search_result", &json!({}), label)?;
        let query = |own: &Value| serde_json::from_str::<Value>(own["query"].as_str().unwrap_or_default()).unwrap_or_default();
        let (theirs, ours) = (query(&theirs), query(&ours));
        self.compare(label, &sorted(theirs["query"].clone()), &sorted(ours["query"].clone()));
        self.compare(&format!("{label} sort"), &theirs["sort"], &ours["sort"]);
        Some(theirs)
    }

    /// Answers each request of both engines alike, with listings made from the worn item.
    fn listings(&mut self, params: &Value, item: &Value, scene: usize, label: &str) {
        let Some((mut theirs, mut ours)) = self.call("trade_results_start", params, label) else { return };
        let mut searches = 0;
        for step in 0..60 {
            let label = format!("{label} step {step}");
            let requests = |own: &Value| {
                let mut own: Vec<Value> = own["requests"].as_array().cloned().unwrap_or_default();
                own.sort_by_key(|own| own["url"].to_string());
                own
            };
            let (sent, own_sent) = (requests(&theirs), requests(&ours));
            let shown = |own: &[Value]| -> Vec<Value> {
                let body = |own: &Value| own["body"].as_str().and_then(|own| serde_json::from_str(own).ok()).unwrap_or(Value::Null);
                own.iter().map(|own| json!({ "kind": own["kind"], "url": own["url"], "body": body(own) })).collect()
            };
            self.compare(&format!("{label} requests"), &shown(&sent).into(), &shown(&own_sent).into());
            let state = |own: &Value| {
                let mut own = own.clone();
                own["requests"] = Value::Null;
                own
            };
            self.compare(&label, &by_index(state(&theirs)), &by_index(state(&ours)));
            if theirs["done"] == true || sent.is_empty() || sent.len() != own_sent.len() {
                return;
            }
            for (one, other) in sent.iter().zip(&own_sent) {
                let (status, body) = if one["kind"] == "search" {
                    searches += 1;
                    search_reply(scene, searches)
                } else {
                    (200, listings_reply(one["url"].as_str().unwrap_or_default(), item))
                };
                let answer = |id: &Value| json!({ "id": id, "status": status, "body": body.to_string() });
                let next = (self.pair.pob.call("trade_results_reply", answer(&one["id"])), self.pair.session.borrow_mut().call("trade_results_reply", &answer(&other["id"])));
                let (Ok(own), Ok(other)) = next else {
                    self.out.insert(label, "a reply is refused".into());
                    return;
                };
                (theirs, ours) = (own.result, other);
            }
        }
    }
}

fn search_reply(scene: usize, at: usize) -> (u16, Value) {
    let ids = |count: usize| -> Vec<String> { (1..=count).map(|own| format!("s{at}n{own}")).collect() };
    let found = |count: usize, total: usize| (200, json!({ "id": format!("Q{at}"), "result": ids(count), "total": total }));
    match (scene % 6, at) {
        (1, 1 | 2) => (200, json!({ "id": format!("Q{at}"), "result": [], "total": 0 })),
        (2, 1) => found(100, 10_000),
        (3, 1) => (400, json!({ "error": { "code": 2, "message": "Query is too complex. Logging in will increase this limit." } })),
        (4, _) => found(4, 4),
        (5, 1) => found(100, 10_000),
        (5, _) => found(3, 3),
        _ => found(25, 25),
    }
}

/// Listings of the worn item, each without another of its lines.
fn listings_reply(url: &str, item: &Value) -> Value {
    let raw = item["raw"].as_str().unwrap_or_default();
    let poe2 = url.contains("/trade2/");
    let after = raw.split_once("Implicits: ").map_or("", |own| own.1);
    let mut lines = after.lines();
    let implicit: usize = lines.next().and_then(|own| own.trim().parse().ok()).unwrap_or(0);
    let clean = |line: &str| line.rsplit('}').next().unwrap_or(line).to_string();
    let lines: Vec<String> = lines.map(clean).filter(|line| !line.contains('(') && !["Corrupted", "Mirrored", "Sanctified", "Twice Corrupted"].contains(&line.as_str())).collect();
    let (first, rest) = lines.split_at(implicit.min(lines.len()));
    let marked = |own: &[String]| -> Vec<Value> { own.iter().map(|own| json!({ "description": own.replace("maximum Life", "maximum [Life|Life]") })).collect() };
    let ids = url.rsplit_once('/').map_or("", |own| own.1).split('?').next().unwrap_or_default();
    let row = |(at, id): (usize, &str)| {
        let number: usize = id.rsplit('n').next().and_then(|own| own.parse().ok()).unwrap_or(1);
        let kept: Vec<String> = rest.iter().enumerate().filter(|(own, _)| rest.is_empty() || *own != number % (rest.len() + 1)).map(|own| own.1.clone()).collect();
        json!({
            "id": id,
            "listing": { "price": { "amount": number, "currency": if number.is_multiple_of(3) { "divine" } else { "chaos" }, "type": "~price" }, "whisper": "@Seller hi", "account": { "name": "Seller" } },
            "item": {
                "rarity": if item["rarity"] == "UNIQUE" { "Unique" } else { "Rare" }, "name": item["title"], "typeLine": item["base"], "ilvl": 60 + at,
                "properties": [{ "name": "[Quality]", "values": [["+20%", 1]] }],
                "implicitMods": marked(first), "explicitMods": marked(&kept), "corrupted": number.is_multiple_of(4),
                "sockets": if poe2 { json!([{ "group": 0 }]) } else { json!([{ "group": 0, "sColour": "R" }, { "group": 0, "sColour": "B" }]) },
                "pseudoMods": [if poe2 { json!({ "description": format!("Sum: {}", 500 - number) }) } else { json!(format!("Sum: {}", 500 - number)) }],
            },
        })
    };
    json!({ "result": ids.split(',').enumerate().map(row).collect::<Vec<_>>() })
}

fn check(pair: &Pair, stage: &Value, corpus_dir: &Path, o: &Opts) -> Result<Vec<String>, Error> {
    pair.open(&std::fs::read_to_string(stage_file(stage, corpus_dir))?)?;
    let turn = stage["id"].as_str().unwrap_or_default().bytes().fold(0usize, |own, byte| own.wrapping_mul(31).wrapping_add(byte.into()));
    let mut own = Check { pair, out: BTreeMap::new() };
    for (method, params) in [
        ("trade_status_options", json!({})),
        ("trade_options", json!({})),
        ("trade_weights_get", json!({})),
        ("trade_leagues", json!({})),
        ("trade_leagues", json!({ "realm": "sony" })),
        ("trade_rates", json!({ "league": "Test" })),
        ("trade_weights_set", json!({ "weights": [{ "stat": "Life", "weightMult": 1.25 }, { "stat": "ColdTakenHit", "weightMult": 0.5 }, { "stat": "FullDPS", "weightMult": 1 }] })),
    ] {
        own.both(method, &params, &format!("{method} {params}"));
    }
    if let Some((theirs, ours)) = own.call("custom_mod_browser", &json!({}), "custom_mod_browser") {
        // PoB skips a modifier whose group it has met, so the native list may hold more.
        let (theirs, ours) = (by_line(&theirs), by_line(&ours));
        for (line, sources) in theirs.as_object().into_iter().flatten() {
            let missing: Vec<&Value> = sources.as_array().into_iter().flatten().filter(|own| ours[line].as_array().is_none_or(|known| !known.contains(own))).collect();
            if !missing.is_empty() {
                own.out.insert(format!("custom_mod_browser {line}"), format!("only PoB has {missing:?}"));
            }
        }
    }
    let Some(rows) = own.both("trade_rows", &json!({}), "trade_rows") else { return Ok(vec!["no rows".into()]) };
    let worn = pair.pob.eval(&format!("{WORN_START}{WORN}"))?;
    let rows: Vec<Value> = rows["rows"].as_array().cloned().unwrap_or_default();
    let slots: Vec<&str> = rows.iter().filter_map(|row| row["slot"].as_str()).collect();
    for slot in &slots {
        let params = json!({ "slotName": slot, "jewelType": (["Base", "Radius", "Abyss", "Any"][turn % 4]) });
        if let Some((theirs, ours)) = own.call("trade_mods", &params, &format!("mods {slot}")) {
            own.compare(&format!("mods {slot}"), &by_text(&theirs), &by_text(&ours));
        }
        if worn[slot].is_object() {
            own.similar(slot, &worn[slot]);
        }
    }
    for at in 0..o.searches {
        let Some(row) = rows.get((turn / 7 + at * 5) % rows.len()) else { break };
        let key = row["key"].as_str().unwrap_or_default();
        let place = if row["special"].is_null() { json!({ "slotName": row["slot"] }) } else { json!({ "special": row["special"], "nodeId": row["defaultNodeId"], "ringSlot": row["defaultRingSlot"] }) };
        let mut params = place;
        let more = json!({
            "includeCorrupted": turn % 2 == 0, "includeMirrored": turn % 3 == 0, "maxPrice": 5, "maxPriceType": "divine", "maxLevel": 90, "includeTalisman": turn % 2 == 0,
            "includeScourge": turn % 5 == 0, "includeEldritch": (["Keep regular", "Copy Current", "Remove"][turn % 3]), "runeBehaviour": (["Copy Current", "Keep", "Remove"][turn % 3]),
            "anointBehaviour": (["Copy Current", "Remove"][turn % 2]), "copyEnchantMode": (["Copy Current", "Keep", "Remove"][turn % 3]), "includeAllWEMods": true,
            "jewelType": "Any", "sockets": 1, "requiredMods": [{ "tradeId": "explicit.stat_3299347043", "value": 20 }], "status": "securable", "league": "Test",
        });
        params.as_object_mut().into_iter().for_each(|own| own.extend(more.as_object().cloned().unwrap_or_default()));
        let Some(query) = own.search(&params, &format!("search {key}")) else { continue };
        let slot = row["slot"].as_str().map(str::to_string).or_else(|| row["defaultNodeId"].as_u64().map(|own| format!("Jewel {own}")));
        let Some(item) = slot.map(|slot| worn[slot].clone()).filter(Value::is_object) else { continue };
        params["query"] = query.to_string().into();
        params["sort"] = ["StatValue", "StatValuePrice", "Price", "Weight"][(turn + at) % 4].into();
        own.listings(&params, &item, turn + at, &format!("listings {key}"));
        own.both("trade_results", &json!({ "key": key, "sort": "Price", "statWeights": [{ "stat": "TotalEHP" }, { "stat": "FireTakenHit", "weightMult": 2 }] }), &format!("again {key}"));
        own.both("trade_results_stored", &json!({ "slot": key, "limit": 20 }), &format!("stored {key}"));
        if let Some((theirs, ours)) = own.call("trade_result_query", &json!({ "key": key, "index": 2 }), &format!("one {key}")) {
            let query = |own: &Value| unpacked(own["state"].as_str().unwrap_or_default());
            own.compare(&format!("one {key}"), &query(&theirs), &query(&ours));
        }
        if let Some(code) = redux_core::share_code::encode_gzip(&query["query"].to_string()).ok().filter(|_| row["special"].is_null()) {
            let site = if slots.is_empty() { "" } else if query["query"]["filters"]["socket_filters"].is_null() && pair.pob.call("build_rev", Value::Null)?.result["game"] == "poe2" { "https://pathofexile2.com/trade/search/poe2" } else { "https://www.pathofexile.com/trade/search" };
            let params = json!({ "slotName": row["slot"], "league": "Test", "url": format!("{site}/Test%20League/{code}"), "similar": true, "pages": 1 });
            own.listings(&params, &item, 0, &format!("link {key}"));
        }
    }
    if let Some((slot, item)) = slots.iter().map(|slot| (*slot, &worn[*slot])).filter(|own| own.1["rarity"] == "RARE").nth(turn % 4) {
        let params = json!({ "slot": slot, "item_text": item["raw"], "league": "Test League", "status": "online", "stat_weights": [{ "stat": "Life" }, { "stat": "TotalEHP", "weightMult": 0.5 }], "currency": "chaos", "max_price": 9 });
        if let Some((theirs, ours)) = own.call("weighted_trade_link", &params, &format!("weighted {slot}")) {
            let link = |own: &Value| {
                let link = unpacked(own["tradeUrl"].as_str().unwrap_or_default());
                json!({ "start": link["start"], "query": sorted(link["query"].clone()), "name": own["itemName"], "slot": own["slot"] })
            };
            own.compare(&format!("weighted {slot}"), &link(&theirs), &link(&ours));
        }
    }
    Ok(own.out.into_iter().map(|(at, values)| format!("{at}: {values}")).collect())
}

/// Boots both engines on made-up pages, so no check asks the trade site.
fn offline(cfg: &EngineConfig, data: Option<&Path>) -> Result<Pair, Error> {
    let pair = boot(cfg, data, None)?;
    let pages: String = PAGES.iter().filter(|own| !own.0.is_empty()).map(|(part, body)| format!("\tif url:find({part:?}, 1, true) then return [==[{body}]==] end\n")).collect();
    pair.pob.eval(SORTED_SEARCH)?;
    pair.pob.call("mention_names", json!({}))?;
    pair.pob.eval(&format!("__native.http_get = function(url)\n{pages}\treturn nil, 'no page'\nend\nreturn true"))?;
    pair.session.borrow_mut().set_fetch(Box::new(|url| PAGES.iter().find(|own| !own.0.is_empty() && url.contains(own.0)).map(|own| own.1.to_string()).ok_or_else(|| "no page".to_string())));
    Ok(pair)
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let (stages, corpus_dir) = chosen_stages(&o.stages)?;
    each_stage(&stages, o.stages.jobs, || offline(&cfg, o.data.as_deref()), |pair, stage| check(pair, stage, &corpus_dir, &o).map_err(|e| failed(redux_core::Error::Backend(e.to_string()))))
}
