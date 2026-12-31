use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use pob_engine::{EngineConfig, EngineHandle, Error};
use redux_engine::reads::{ItemState, Session};
use redux_engine::ReduxEngine;
use redux_items::bench::{answer, answer_beside, answer_shared, body_rune_text, Answer, Bench, Calculation, Change, Facts, Outcome, Total, Trial, Passive, Slot, Socket, WeaponRules};
use redux_items::data::{Game, ItemData};
use redux_items::item::Item;
use redux_items::load::{SavedItem, SavedPart};
use serde_json::{json, Value};

pub struct Opts {
    pub index: PathBuf,
    pub ids: Vec<String>,
    pub limit: Option<usize>,
    pub compared: usize,
    pub changes: usize,
    pub jobs: usize,
    pub edits: usize,
    pub items: usize,
    pub seed: u64,
    pub lists: bool,
    pub native: Option<PathBuf>,
    pub shown: usize,
}

#[derive(Default)]
struct Tally {
    counts: BTreeMap<String, [usize; 5]>,
    differences: Vec<String>,
    seen: BTreeSet<String>,
    alike: usize,
    builds: usize,
}

struct Random(u64);

impl Random {
    fn of(text: &str, seed: u64) -> Self {
        Random(text.bytes().fold(0xcbf2_9ce4_8422_2325_u64 ^ seed, |h, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)))
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mixed = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        mixed ^ (mixed >> 31)
    }

    fn below(&mut self, most: usize) -> usize {
        (self.next() % most.max(1) as u64) as usize
    }

    fn pick<'a>(&mut self, list: &'a Value) -> Option<&'a Value> {
        let list = list.as_array().filter(|l| !l.is_empty())?;
        list.get(self.below(list.len()))
    }

    fn share(&mut self) -> f64 {
        self.below(101) as f64 / 100.0
    }
}

pub fn run(cfg: EngineConfig, o: Opts) -> Result<Value, Error> {
    let index = crate::read_json(&o.index)?;
    let corpus_dir = std::path::absolute(&o.index)?.parent().map(PathBuf::from).unwrap_or_default();
    let mut stages = crate::corpus_selection(&index, None);
    if !o.ids.is_empty() {
        stages.retain(|s| o.ids.iter().any(|id| s["id"].as_str().is_some_and(|own| own.starts_with(id.as_str()))));
    }
    if let Some(limit) = o.limit {
        let step = (stages.len() / limit.max(1)).max(1);
        stages = stages.into_iter().step_by(step).take(limit).collect();
    }
    if o.lists {
        stages.truncate(1);
    }
    let next = AtomicUsize::new(0);
    let tally: Mutex<Tally> = Mutex::default();
    std::thread::scope(|scope| {
        for _ in 0..o.jobs {
            let spawned = std::thread::Builder::new().stack_size(16 << 20).spawn_scoped(scope, || {
                let mut again: Option<&Value> = None;
                loop {
                    let engine = EngineHandle::spawn(cfg.clone());
                    let poe2 = engine.call("build_rev", Value::Null).is_ok_and(|r| r.result["game"] == "poe2");
                    let data = match ItemData::shipped(if poe2 { Game::Poe2 } else { Game::Poe1 }) {
                        Ok(data) => data,
                        Err(e) => return tally.lock().unwrap().differences.push(e),
                    };
                    engine.call("item_db_list", json!({ "limit": 1 })).ok();
                    let mut check = Check { engine: &engine, data: &data, tally: &tally, o: &o, tree: Tree::default(), wrong: 0, beside: None, spec: Value::Null, stonefist: false, native: None };
                    if let Some(files) = &o.native {
                        match ReduxEngine::boot_from_data_files(if data.is_poe2() { pob_engine::Game::Poe2 } else { pob_engine::Game::Poe1 }, files) {
                            Ok(native) => check.native = Some(native),
                            Err(e) => return tally.lock().unwrap().differences.push(e.to_string()),
                        }
                    }
                    let mut retried = again.is_some();
                    loop {
                        let Some(stage) = again.take().or_else(|| stages.get(next.fetch_add(1, Ordering::Relaxed))) else {
                            return;
                        };
                        let id = stage["id"].as_str().unwrap_or("?");
                        check.wrong = 0;
                        if let Err(e) = check.stage(id, stage, &corpus_dir) {
                            // After some of its own crashes, PoB cannot load another build.
                            if !retried {
                                again = Some(stage);
                                break;
                            }
                            tally.lock().unwrap().differences.push(format!("{id} {e}"));
                            check.wrong += 1;
                        }
                        retried = false;
                        let mut tally = tally.lock().unwrap();
                        tally.builds += 1;
                        tally.alike += usize::from(check.wrong == 0);
                        if tally.builds.is_multiple_of(100) {
                            eprintln!("{} of {} builds, {} alike", tally.builds, stages.len(), tally.alike);
                        }
                    }
                }
            });
            if let Err(e) = spawned {
                tally.lock().unwrap().differences.push(e.to_string());
            }
        }
    });
    let mut tally = tally.into_inner().unwrap();
    tally.differences.sort();
    tally.differences.truncate(o.shown);
    let counts: BTreeMap<&String, Value> =
        tally.counts.iter().map(|(k, [all, order, text, wrong, known])| (k, json!({ "asked": all, "order of ties": order, "error text": text, "known": known, "differ": wrong }))).collect();
    Ok(json!({ "builds": tally.builds, "builds alike": tally.alike, "commands": counts, "differences": tally.differences }))
}

#[derive(Default)]
struct Tree {
    version: Value,
    anoints: Vec<Passive>,
    names: BTreeMap<u32, String>,
    passives: BTreeMap<String, Vec<String>>,
    clusters: BTreeMap<String, Passive>,
    sinister: Vec<Vec<String>>,
}

struct Check<'a> {
    engine: &'a EngineHandle,
    data: &'a ItemData,
    tally: &'a Mutex<Tally>,
    o: &'a Opts,
    tree: Tree,
    wrong: usize,
    beside: Option<(PathBuf, Value, Bench)>,
    spec: Value,
    stonefist: bool,
    native: Option<ReduxEngine>,
}

fn texts(value: &Value) -> Vec<String> {
    value.as_array().into_iter().flatten().filter_map(|v| v.as_str().map(str::to_string)).collect()
}

fn index(value: &Value) -> Option<u32> {
    value.as_str().and_then(redux_items::number::to_number).map(|n| n as u32)
}

fn saved(row: &Value) -> SavedItem {
    let mut out = SavedItem { id: row["id"].as_i64(), variant: index(&row["variants"][0]), ..Default::default() };
    for (at, slot) in out.alternates.iter_mut().enumerate() {
        *slot = index(&row["variants"][at + 1]);
    }
    for part in row["parts"].as_array().into_iter().flatten() {
        let number = |at: usize, or: f64| part[at].as_str().and_then(redux_items::number::to_number).unwrap_or(or);
        out.parts.push(match part.as_str() {
            Some(text) => SavedPart::Text(text.to_string()),
            None => SavedPart::Range { line: number(0, 0.0) as usize, range: number(1, 1.0) },
        });
    }
    out
}

/// PoB's own numbers for one item, so that only the text of a comparison is compared.
struct Seen(Value);

impl Calculation for Seen {
    fn total(&self, kind: Total, name: &str) -> f64 {
        let key = match kind {
            Total::Base => "base",
            Total::Increased => "inc",
            Total::More => "more",
        };
        self.0[key][name].as_f64().unwrap_or(f64::NAN)
    }

    fn flag(&self, name: &str) -> bool {
        self.0["flags"][name] == true
    }

    fn stat(&self, name: &str) -> f64 {
        self.0["stats"][name].as_f64().unwrap_or(f64::NAN)
    }

    fn always_full_life(&self) -> bool {
        self.0["fullLife"] == true
    }

    fn active(&self, _: &Item) -> bool {
        self.0["active"] == true
    }

    fn with(&self, change: Trial) -> Result<Outcome, String> {
        let row = match change {
            Trial::Worn { slot, .. } => &self.0["slots"][&slot.name],
            Trial::Switched(_) => &self.0["switched"],
        };
        if row.is_null() {
            return Err("PoB does not compare this slot".into());
        }
        let number = |key: &str| row[key].as_f64();
        let minion = row["minion"].is_array().then(|| texts(&row["minion"]));
        Ok(Outcome { full_dps: number("full"), combined_dps: number("combined"), effective_life: number("ehp"), minion, player: texts(&row["player"]) })
    }
}

/// Each field of a bench as text, with one row for each entry of a list.
fn fields(bench: &Bench) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut put = |kind: &str, key: String, own: String| drop(out.insert(format!("{kind}|{key}"), own));
    for slot in &bench.slots {
        put("slot", slot.name.clone(), format!("{slot:?}"));
    }
    let mut order: Vec<&str> = bench.slots.iter().map(|slot| slot.name.as_str()).collect();
    put("slots", String::new(), order.join(","));
    order.clear();
    bench.items.iter().for_each(|(id, item)| put("item", id.to_string(), format!("{} {:?}", item.name, item.raw)));
    bench.anoints.iter().for_each(|own| put("anoint", own.id.to_string(), format!("{own:?}")));
    bench.node_names.iter().for_each(|(id, own)| put("node", id.to_string(), own.clone()));
    bench.cluster_passives.iter().for_each(|(name, own)| put("cluster", name.clone(), format!("{own:?}")));
    bench.passive_stats.iter().for_each(|(name, own)| put("passive", name.clone(), format!("{own:?}")));
    bench.facts.affinity_items.iter().for_each(|(name, own)| put("affinity", name.clone(), own.to_string()));
    bench.facts.socket_effect.iter().for_each(|(name, own)| put("socket effect", name.to_string(), own.to_string()));
    bench.facts.radius_attributes.iter().for_each(|(name, own)| put("radius", format!("{name:?}"), format!("{own:?}")));
    bench.body_sockets.iter().for_each(|(name, own)| put("body", name.clone(), own.clone()));
    let mut sinister = bench.sinister_sockets.clone();
    sinister.sort();
    let mut charms = bench.facts.charm_empowerments.clone();
    charms.sort();
    charms.dedup();
    let facts = &bench.facts;
    put("sinister", String::new(), format!("{sinister:?}"));
    put("charms", String::new(), format!("{charms:?}"));
    put("order", String::new(), format!("{:?}", bench.order));
    put("allocated", String::new(), format!("{:?}", bench.allocated));
    put("sets", String::new(), format!("{} {} {} {:?} {:?}", bench.item_set, bench.weapon_set, bench.weapon_set_count, bench.other_sets, bench.squire_set));
    put("character", String::new(), format!("{} {} {:?}", bench.level, bench.class, bench.attributes));
    put("rules", String::new(), format!("{:?}", bench.weapon_rules));
    put("facts", String::new(), format!("{:?} {:?} {} {}", facts.omniscience, facts.used_weapon_set, facts.stonefist, facts.time_lost_radius));
    out
}

impl Check<'_> {
    fn same_state(&mut self, id: &str, theirs: &Bench) -> Result<(), Error> {
        let text = |e: &dyn std::fmt::Display| Error::Other(e.to_string());
        let xml = self.engine.call("save_build_xml", json!({ "native": true }))?.result;
        let build = redux_core::parse_build_xml(xml["xml"].as_str().unwrap_or_default()).map_err(|e| text(&e))?;
        let Some(native) = &self.native else { return Ok(()) };
        native.set_build(build).map_err(|e| text(&e))?;
        let state = ItemState::of(native, &Session::default()).map_err(|e| text(&e))?;
        let names: Vec<String> = ItemState::names().iter().map(|name| format!("{name:?}")).collect();
        let call = format!(
            "local env, out = launch.main.modes.BUILD.calcsTab.mainEnv, {{}} for _, name in ipairs({{ {} }}) do local db, own = env.modDB, name:find(\"Effect$\") and {{ actor = \"player\" }} or name:find(\"^Tincture\") and {{ actor = \"player\" }} or nil \
             out[name] = {{ db:Sum(\"BASE\", nil, name), db:Sum(\"INC\", own, name), db:More(own, name), db:Flag(nil, name) == true }} end return out",
            names.join(", ")
        );
        let totals = self.engine.eval(&call)?;
        let mut rows = vec![(fields(theirs), fields(&state.bench))];
        let number = |own: f64| format!("{own:.4}");
        let total = |name: &&str| {
            let own = state.totals(native, name);
            let pob = &totals[*name];
            let pob: Vec<String> = (0..4).map(|at| pob[at].as_f64().map_or_else(|| pob[at].to_string(), number)).collect();
            ((format!("total|{name}"), pob.join(" ")), (format!("total|{name}"), format!("{} {} {} {}", number(own.0), number(own.1), number(own.2), own.3)))
        };
        rows.push(ItemState::names().iter().map(total).unzip());
        let mut tally = self.tally.lock().unwrap();
        for (theirs, ours) in rows {
            let keys: BTreeSet<&String> = theirs.keys().chain(ours.keys()).collect();
            // PoB leaves the passives of jewels and the masteries out of its names.
            for key in keys.into_iter().filter(|key| !key.starts_with("node|") || theirs.contains_key(*key)) {
                let kind = key.split('|').next().unwrap_or_default();
                let count = tally.counts.entry(kind.to_string()).or_default();
                count[0] += 1;
                if theirs.get(key) != ours.get(key) {
                    count[3] += 1;
                    self.wrong += 1;
                    tally.differences.push(format!("{key} {id}: {:?} / {:?}", theirs.get(key), ours.get(key)));
                }
            }
        }
        Ok(())
    }

    /// Item tooltips with their comparison, in one slot and in every slot that takes the item.
    fn compared(&mut self, bench: &Bench, id: &str, slot: &Slot) -> Result<(), Error> {
        for only in [Some(&slot.name), None] {
            let name = only.map_or("nil".into(), |name| format!("{name:?}"));
            let call = format!("return (function(...)\n{}\nend)({}, {name})", include_str!("items_compare.lua"), slot.item);
            let mut calc = Seen(self.engine.eval(&call)?);
            let mut params = json!({ "itemId": slot.item, "statDifferences": true });
            if let Some(name) = only {
                params["slotName"] = name.as_str().into();
            }
            // PoB can give other numbers for the same change after it has calculated a different one.
            for _ in 0..2 {
                let theirs = self.engine.call("item_tooltip", params.clone())?.result;
                if bench.tooltip_row(self.data, &params, Some(&calc)).is_ok_and(|own| first_difference(&own, &theirs, String::new()).is_none()) {
                    break;
                }
                calc = Seen(self.engine.eval(&call)?);
            }
            let native = Some(bench.tooltip_row(self.data, &params, Some(&calc)).map(Answer::from));
            let name = if self.stonefist { "item_tooltip stonefist" } else { "item_tooltip compared" };
            self.settle(id, "item_tooltip", native, name, &params, &params);
        }
        Ok(())
    }

    fn bench(&mut self, path: &Path) -> Result<Bench, Error> {
        let data = self.data;
        let call = format!("return (function(...)\n{}\nend)({}, [==[{}]==])", include_str!("items_check.lua"), self.tree.version, path.to_string_lossy());
        let seen = self.engine.eval(&call.replace("(null,", "(nil,"))?;
        if seen["tree"] != self.tree.version {
            self.tree = Tree { version: seen["tree"].clone(), ..Default::default() };
            for row in seen["nodes"].as_array().into_iter().flatten() {
                let passive = Passive { id: row["id"].as_u64().unwrap_or(0) as u32, name: row["name"].as_str().unwrap_or("").into(), stats: texts(&row["stats"]), recipe: texts(&row["recipe"]) };
                self.tree.anoints.push(passive);
            }
            for row in seen["names"].as_array().into_iter().flatten() {
                self.tree.names.insert(row[0].as_u64().unwrap_or(0) as u32, row[1].as_str().unwrap_or("").into());
            }
        }
        if seen["passives"].as_array().is_some_and(|l| !l.is_empty()) {
            let rows = |key: &str| seen[key].as_array().cloned().unwrap_or_default();
            self.tree.passives = rows("passives").iter().map(|row| (row[0].as_str().unwrap_or("").into(), texts(&row[1]))).collect();
            self.tree.sinister = seen["sinister"].as_array().into_iter().flatten().map(texts).collect();
            let cluster = |row: &Value| (row[0].as_str().unwrap_or("").into(), Passive { name: row[1].as_str().unwrap_or("").into(), stats: texts(&row[2]), ..Default::default() });
            self.tree.clusters = rows("clusters").iter().map(cluster).collect();
        }
        let mut passive_stats = self.tree.passives.clone();
        passive_stats.extend(seen["changed"].as_array().into_iter().flatten().map(|row| (row[0].as_str().unwrap_or("").into(), texts(&row[1]))));
        let count = |v: &Value| v.as_f64().unwrap_or(0.0);
        let facts = Facts {
            omniscience: seen["omni"].as_array().map(|o| (count(&o[0]), count(&o[1]))),
            used_weapon_set: seen["used"].as_u64().map(|n| n as u32),
            stonefist: seen["stonefist"] == true,
            time_lost_radius: count(&seen["timeLost"]),
            affinity_items: seen["affinities"].as_object().into_iter().flatten().map(|(k, v)| (k.clone(), count(v))).collect(),
            charm_empowerments: texts(&seen["charms"]),
            socket_effect: seen["effects"].as_array().into_iter().flatten().map(|r| (count(&r[0]) as u32, count(&r[1]))).collect(),
            radius_attributes: seen["radius"].as_array().into_iter().flatten().map(|r| ((count(&r[0]) as i64, count(&r[1]) as u32), [count(&r[2]), count(&r[3]), count(&r[4])])).collect(),
        };
        self.stonefist = seen["stonefist"] == true;
        self.spec = seen["spec"].clone();
        let sockets: BTreeMap<u32, Socket> = seen["sockets"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|s| {
                let id = s["id"].as_u64().unwrap_or(0) as u32;
                let expansion = s["expansion"].as_u64().map(|n| n as u8);
                (id, Socket { id, charm: s["charm"] == true, sinister: s["sinister"] == true, contains_jewel: s["containsJewel"] == true, expansion })
            })
            .collect();
        let slot = |row: &Value| {
            let node_id = row["nodeId"].as_u64().map(|n| n as u32);
            Slot {
                name: row["slot"].as_str().unwrap_or("").into(),
                label: row["label"].as_str().map(str::to_string),
                node_id,
                socket: node_id.and_then(|n| sockets.get(&n).copied()),
                weapon_set: row["weaponSet"].as_u64().map(|n| n as u32),
                number: None,
                inactive: row["inactive"] == true,
                shown: row["shown"] == true,
                active: row["active"].as_bool(),
                group: row["group"].as_str().map(str::to_string),
                item: row["itemId"].as_i64().unwrap_or(0),
            }
        };
        let sets = seen["sets"].as_array().map_or(&[][..], Vec::as_slice);
        let rule = |at: usize| seen["rules"][at] == true;
        let three = |list: &Value| Some([list[0].as_f64()?, list[1].as_f64()?, list[2].as_f64()?]);
        Ok(Bench {
            items: seen["items"].as_array().into_iter().flatten().filter_map(|row| Some((row["id"].as_i64()?, Item::load(data, &saved(row))?))).collect(),
            order: seen["order"].as_array().into_iter().flatten().filter_map(Value::as_i64).collect(),
            item_set: seen["slots"]["activeItemSet"].as_i64().unwrap_or(1),
            weapon_set: seen["slots"]["weaponSet"].as_u64().unwrap_or(1) as u32,
            weapon_set_count: seen["slots"]["weaponSetCount"].as_u64().unwrap_or(2) as u32,
            slots: seen["slots"]["slots"].as_array().into_iter().flatten().map(slot).collect(),
            other_sets: sets
                .iter()
                .map(|s| s["items"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_i64()?))).collect())
                .collect(),
            squire_set: sets.iter().position(|s| s["id"] == seen["squire"]),
            level: seen["level"].as_f64().unwrap_or(1.0),
            attributes: three(&seen["attributes"]),
            weapon_rules: WeaponRules { giants_blood: rule(0), instruments_of_power: rule(1), lord_of_the_wilds: rule(2), arcane_archery: rule(3) },
            anoints: self.tree.anoints.clone(),
            node_names: self.tree.names.clone(),
            allocated: seen["allocated"].as_array().into_iter().flatten().filter_map(|n| n.as_u64().map(|n| n as u32)).collect(),
            class: seen["class"].as_str().unwrap_or("").into(),
            cluster_passives: self.tree.clusters.clone(),
            passive_stats,
            sinister_sockets: self.tree.sinister.clone(),
            body_sockets: seen["runes"].as_array().into_iter().flatten().filter_map(|r| Some((r[0].as_str()?.into(), r[1].as_str()?.into()))).collect(),
            facts,
        })
    }

    fn stage(&mut self, id: &str, stage: &Value, corpus_dir: &Path) -> Result<(), Error> {
        crate::load_stage(self.engine, stage, corpus_dir)?;
        let path = match stage["xml"].as_str() {
            Some(path) => corpus_dir.join(path),
            None => corpus_dir.join("xml").join(format!("{}.xml", stage["source"].as_str().unwrap_or_default())),
        };
        let bench = self.bench(&path)?;
        if self.native.is_some() {
            return self.same_state(id, &bench);
        }
        if self.o.lists {
            return self.lists(&bench);
        }
        self.ask(&bench, id, "list_slots", &json!({}));
        self.ask(&bench, id, "get_items", &json!({}));
        for slot in bench.slots.iter().filter(|s| bench.items.contains_key(&s.item)) {
            self.ask(&bench, id, "item_detail", &json!({ "slot": slot.name }));
            self.tooltip(&bench, id, &json!({ "itemId": slot.item, "slotName": slot.name }));
        }
        let worn: Vec<&Slot> = bench.slots.iter().filter(|s| bench.items.contains_key(&s.item)).collect();
        let first = id.bytes().map(usize::from).sum::<usize>();
        for at in 0..self.o.compared.min(worn.len()) {
            self.compared(&bench, id, worn[(first + at * worn.len() / self.o.compared) % worn.len()])?;
        }
        let theirs = self.beside(&bench, id)?;
        let mut count = 0;
        for item_id in bench.order.clone() {
            let Some(item) = bench.items.get(&item_id) else {
                continue;
            };
            let key = item.text(self.data).lines().filter(|l| !l.starts_with("Unique ID:")).collect::<Vec<_>>().join("\n");
            if count >= self.o.items || !self.tally.lock().unwrap().seen.insert(key.clone()) {
                continue;
            }
            count += 1;
            self.item(&bench, &format!("{id}#{item_id}"), item_id, &mut Random::of(&key, self.o.seed));
        }
        let mut random = Random::of(id, self.o.seed);
        for _ in 0..2 {
            let slot = &bench.slots[random.below(bench.slots.len())].name;
            self.ask(&bench, id, "item_regex_pool", &json!({ "slot": slot }));
        }
        self.changes(&bench, theirs.as_ref(), id, &mut random);
        self.engine.call("compare_clear", Value::Null)?;
        self.beside = Some((path, self.spec.take(), bench));
        Ok(())
    }

    /// The commands that change the build, each on an item of its own, because PoB keeps the change.
    fn changes(&mut self, bench: &Bench, theirs: Option<&Bench>, id: &str, random: &mut Random) {
        const EDITS: [(&str, &str); 10] = [
            ("rune", "set_item_rune"),
            ("props", "set_item_props"),
            ("base", "set_item_base_choice"),
            ("sanctify", "sanctify_item"),
            ("variant", "set_item_variant"),
            ("shape", "set_item_shape"),
            ("enchant", "set_item_enchant"),
            ("crucible", "set_item_crucible"),
            ("anoint", "set_item_anoint"),
            ("corruption", "corrupt_item"),
        ];
        for item_id in bench.order.iter().take(self.o.changes) {
            let Some(item) = bench.items.get(item_id) else {
                continue;
            };
            let raw = item.text(self.data);
            let native = |method: &str| answer(self.data, bench, method, &json!({ "raw": raw })).and_then(Result::ok).map(|a| a.value);
            let (Some(state), enchants) = (native("item_customization"), native("item_enchants")) else {
                continue;
            };
            let edits = (0..20).filter_map(|_| {
                let edit = self.edit(bench, &raw, &state, enchants.as_ref().filter(|_| state["enchantable"] == true), random)?;
                let method = EDITS.iter().find(|(operation, _)| edit["operation"] == *operation)?.1;
                Some((method, edit))
            });
            let Some((method, mut edit)) = edits.into_iter().next() else {
                continue;
            };
            edit["itemId"] = (*item_id).into();
            self.changed(bench, &format!("{id}#{item_id}"), method, &edit);
        }
        let Some(item) = bench.order.iter().rev().nth(random.below(bench.order.len().max(1))).and_then(|id| bench.items.get(id)) else {
            return;
        };
        let method = match random.below(7) {
            0 => "item_db_equip",
            1 => "equip_shared_item",
            2 if theirs.is_some() => "compare_copy_item",
            _ => "",
        };
        if !method.is_empty() {
            self.brought(bench, theirs, id, method, item, random);
            return;
        }
        let (method, params) = match random.below(4) {
            0 => ("item_edit", json!({ "text": item.text(self.data) })),
            1 => ("craft_item", json!({ "type": item.kind(), "baseName": item.base_name, "equip": true })),
            _ => ("equip_item_raw", json!({ "text": item.text(self.data) })),
        };
        self.changed(bench, id, method, &params);
    }

    fn changed(&mut self, bench: &Bench, id: &str, method: &str, params: &Value) {
        let native = answer(self.data, bench, method, params);
        self.left(id, method, native, params);
    }

    /// The commands that bring in an item from a list, from the shared items or from the comparison build.
    fn brought(&mut self, bench: &Bench, theirs: Option<&Bench>, id: &str, method: &str, item: &Item, random: &mut Random) {
        let mut slot = bench.slots[random.below(bench.slots.len())].name.clone();
        let native = match method {
            "item_db_equip" => {
                let listed = answer(self.data, bench, "item_db_list", &json!({ "db": "unique", "slot": slot, "limit": 1000 })).and_then(Result::ok);
                let listed = listed.map(|a| a.value["items"].clone()).unwrap_or_default();
                let Some(row) = random.pick(&listed) else {
                    return;
                };
                let params = json!({ "db": "unique", "name": row["name"], "slotName": slot, "strict": random.below(3) == 0 });
                return self.changed(bench, id, method, &params);
            }
            "equip_shared_item" => {
                if self.engine.call("add_shared_item", json!({ "raw": item.text(self.data) })).is_err() {
                    return;
                }
                let shared = [Item::from_raw(self.data, &item.text(self.data))];
                let params = json!({ "index": 1 });
                let native = answer_shared(self.data, bench, &shared, method, &params).map(|a| a.map(|a| a.0));
                self.left(id, method, native, &params);
                self.engine.call("remove_shared_item", params).ok();
                return;
            }
            _ => {
                let filled: Vec<&Slot> = theirs.iter().flat_map(|b| b.slots.iter().filter(|s| b.items.contains_key(&s.item))).collect();
                if !filled.is_empty() && random.below(5) > 0 {
                    slot.clone_from(&filled[random.below(filled.len())].name);
                }
                answer_beside(self.data, bench, theirs, method, &json!({ "slot": slot }))
            }
        };
        self.left(id, method, native, &json!({ "slot": slot }));
    }

    fn left(&mut self, id: &str, method: &str, native: Option<Result<Answer, String>>, params: &Value) {
        let (text, own_id) = match &native {
            Some(Ok(Answer { change: Change::Item(item) | Change::Equip { item, .. }, .. })) => (Some(item.text(self.data)), item.id),
            _ => (None, None),
        };
        let made = self.settle(id, method, native, method, params, params);
        let item_id = made.map(|made| [&made["itemId"], &params["itemId"]].into_iter().find(|v| !v.is_null()).cloned().unwrap_or(own_id.into()));
        if let (Some(text), Some(item_id)) = (text, item_id) {
            let native = Some(Ok(Answer::from(json!({ "raw": text }))));
            self.settle(id, "item_raw", native, &format!("{method} result"), params, &json!({ "itemId": item_id }));
        }
    }

    /// The commands that read a comparison build, the shared items and the body's rune sockets.
    fn beside(&mut self, bench: &Bench, id: &str) -> Result<Option<Bench>, Error> {
        self.ask(bench, id, "body_runes", &json!({}));
        for (slot, rune) in &bench.body_sockets {
            let params = json!({ "slot": slot, "name": rune });
            let native = body_rune_text(self.data, slot, rune).map(Answer::from).map(Ok);
            self.settle(id, "body_rune_tooltip", native, "body_rune_tooltip", &params, &params);
        }
        let mut shared = Vec::new();
        for item in bench.slots.iter().filter(|s| bench.items.contains_key(&s.item)).take(3) {
            let params = json!({ "itemId": item.item });
            let native = answer_shared(self.data, bench, &shared, "add_shared_item", &params);
            if let Some(Ok((_, redux_items::bench::SharedChange::Add(item)))) = &native {
                shared.push(Item::clone(item));
            }
            self.settle(id, "add_shared_item", native.map(|a| a.map(|a| a.0)), "add_shared_item", &params, &params);
        }
        let got = answer_shared(self.data, bench, &shared, "get_shared_items", &Value::Null).map(|a| a.map(|a| a.0));
        self.settle(id, "get_shared_items", got, "get_shared_items", &json!({}), &json!({}));
        while !shared.is_empty() {
            let params = json!({ "index": 1 });
            let native = answer_shared(self.data, bench, &shared, "remove_shared_item", &params).map(|a| a.map(|a| a.0));
            shared.remove(0);
            self.settle(id, "remove_shared_item", native, "remove_shared_item", &params, &params);
        }
        let Some((path, spec, theirs)) = self.beside.take() else {
            return Ok(None);
        };
        self.engine.call("compare_clear", Value::Null)?;
        self.engine.call("compare_add", json!({ "path": path }))?;
        self.engine.call("compare_set_loadout", json!({ "spec": spec, "itemSet": theirs.item_set }))?;
        for different in [false, true] {
            let params = json!({ "onlyDifferences": different });
            let native = answer_beside(self.data, bench, Some(&theirs), "compare_items", &params);
            self.settle(id, "compare_items", native, "compare_items", &params, &params);
        }
        for slot in bench.slots.iter().filter(|s| !s.name.starts_with("Jewel ")) {
            for side in ["mine", "theirs"] {
                let params = json!({ "slot": slot.name, "side": side });
                let native = answer_beside(self.data, bench, Some(&theirs), "compare_item_text", &params);
                self.settle(id, "compare_item_text", native, "compare_item_text", &params, &params);
            }
        }
        Ok(Some(theirs))
    }

    fn item(&mut self, bench: &Bench, id: &str, item_id: i64, random: &mut Random) {
        let own = json!({ "itemId": item_id });
        self.ask(bench, id, "item_raw", &own);
        self.tooltip(bench, id, &own);
        let raw = bench.items[&item_id].text(self.data);
        self.ask(bench, id, "parse_item", &json!({ "text": raw }));
        let draft = json!({ "raw": raw });
        self.tooltip(bench, id, &json!({ "raw": raw, "slotName": false, "dbMode": false }));
        self.ask(bench, id, "item_prepare_preview", &draft);
        let shown = Item::from_raw(self.data, &raw);
        let slots = bench.preview_slots(self.data, &shown);
        if let Ok(theirs) = self.engine.call("item_preview", draft.clone()) {
            self.record(id, "item_preview slots", first_difference(&slots, &theirs.result["slots"], String::new()).map_or((0, None), |d| (3, Some(d))), &draft);
        }
        let Some(state) = self.ask(bench, id, "item_customization", &json!({ "itemId": item_id, "withNodes": random.below(8) == 0 })) else {
            return;
        };
        let enchants = if state["enchantable"] == true { self.ask(bench, id, "item_enchants", &draft) } else { None };
        for method in ["item_affixes", "item_runes", "item_variants", "item_shape", "item_crucible", "catalyst_info", "item_anoints", "item_corruptions"] {
            self.ask(bench, id, method, &own);
        }
        let table = if random.below(2) == 0 { "prefixes" } else { "suffixes" };
        self.ask(bench, id, "item_affix_rolls", &json!({ "itemId": item_id, "table": table, "index": random.below(4) + 1 }));
        for (key, implicit) in [("modifierSources", false), ("implicitSources", true)] {
            if let Some(source) = random.pick(&state[key]) {
                self.ask(bench, id, "item_modifier_options", &json!({ "raw": raw, "source": source["id"], "implicit": implicit }));
            }
        }
        for _ in 0..self.o.edits {
            let Some(mut edit) = self.edit(bench, &raw, &state, enchants.as_ref(), random) else {
                continue;
            };
            edit["raw"] = raw.as_str().into();
            let operation = edit["operation"].as_str().unwrap_or("").to_string();
            let mut theirs = edit.clone();
            if !edit["label"].is_null() {
                let listed = self.engine.call("item_modifier_options", json!({ "raw": raw, "source": edit["source"], "implicit": edit["implicit"] }));
                let listed = listed.map(|r| r.result).unwrap_or_default();
                let same = listed["options"].as_array().into_iter().flatten().find(|o| o["label"] == edit["label"]);
                theirs["modId"] = same.map_or(Value::Null, |o| o["id"].clone());
            }
            self.compare(bench, id, "item_customize", &format!("item_customize {operation}"), &edit, &theirs);
        }
    }

    fn edit(&self, bench: &Bench, raw: &str, state: &Value, enchants: Option<&Value>, random: &mut Random) -> Option<Value> {
        let native = |method: &str, params: Value| answer(self.data, bench, method, &params)?.ok().map(|a| a.value);
        let number = |list: &Value| list.as_array().map_or(0, Vec::len);
        Some(match random.below(20) {
            0..=2 => {
                let table = if random.below(2) == 0 { "prefixes" } else { "suffixes" };
                let slot = random.pick(&state["affixes"][table])?;
                let series = random.pick(&slot["options"])?;
                let index = &slot["index"];
                match random.below(4) {
                    0 => json!({ "operation": "affix", "table": table, "index": index, "modId": "None" }),
                    1 => json!({ "operation": "affix", "table": table, "index": index, "modId": random.pick(&series["modIds"])?, "range": random.share() }),
                    _ => json!({ "operation": "affix", "table": table, "index": index, "seriesId": series["id"], "relativePosition": random.share() }),
                }
            }
            3 => match random.below(4) {
                0 => json!({ "operation": "props", "quality": random.below(31) }),
                1 => json!({ "operation": "props", "itemLevel": random.below(101) }),
                2 => json!({ "operation": "props", "corrupted": random.below(2) == 0 }),
                _ => json!({ "operation": "props", "catalyst": random.below(14), "catalystQuality": random.below(41) }),
            },
            4 | 5 => {
                let sockets = state["runes"]["socketCount"].as_u64().filter(|n| *n > 0)?;
                json!({ "operation": "rune", "index": random.below(sockets as usize) + 1, "name": random.pick(&state["runes"]["options"])?["name"] })
            }
            6 => {
                let picks = number(&state["variants"]["picks"]);
                let pick = random.below(picks);
                json!({ "operation": "variant", "pick": pick + 1, "value": random.pick(&state["variants"]["picks"][pick]["options"])? })
            }
            7 => json!({ "operation": "base", "value": random.below(number(&state["variants"]["bases"]["names"]).max(1)) + 1 }),
            8 => {
                let shape = &state["shape"];
                match random.below(3) {
                    0 if shape["canBeInfluenced"] == true => json!({ "operation": "shape", "influences": [random.pick(&shape["influences"])?["key"], random.pick(&shape["influences"])?["key"]] }),
                    1 if shape["cluster"].is_object() => json!({ "operation": "shape", "clusterSkill": random.pick(&shape["cluster"]["skills"])?["id"], "clusterNodeCount": random.below(13) }),
                    _ if shape["socketLimit"] != 0 => json!({ "operation": "shape", "sockets": [{ "colour": "R", "group": 0 }, { "colour": "b", "group": 0 }, { "colour": "X", "group": random.below(3) }] }),
                    _ => return None,
                }
            }
            9 => {
                let nodes = &state["crucible"]["nodes"];
                let picked: Vec<Value> = (0..number(nodes)).map(|at| random.pick(&nodes[at]).filter(|_| at < 3).map_or("".into(), |n| n["id"].clone())).collect();
                (state["crucible"]["available"] == true).then(|| json!({ "operation": "crucible", "selected": picked }))?
            }
            10 => {
                let enchants = enchants?;
                json!({ "operation": "enchant", "skill": enchants["skill"], "source": enchants["source"], "line": random.pick(&enchants["lines"])?, "slot": random.below(enchants["slots"].as_u64()? as usize) + 1 })
            }
            11 => {
                let nodes = native("item_anoints", json!({ "raw": raw, "withNodes": true }))?;
                json!({ "operation": "anoint", "nodeId": random.pick(&nodes["nodes"])?["id"], "slot": random.below(nodes["slots"].as_u64()? as usize) + 1 })
            }
            12 => {
                let info = &state["corruptions"];
                let mut ids: Vec<Value> = Vec::new();
                ids.extend((0..random.below(3)).filter_map(|_| random.pick(&info["mods"]).map(|m| m["id"].clone())));
                let ranges: Vec<Value> = random.pick(&info["ranges"]).map(|r| json!({ "index": r["index"], "value": 0.78 + random.share() * 0.44 })).into_iter().collect();
                json!({ "operation": "corruption", "modIds": ids, "ranges": ranges })
            }
            13 => {
                let line = random.pick(&state["sanctify"]["lines"])?;
                json!({ "operation": "sanctify", "rolls": [{ "section": line["section"], "index": line["index"], "value": 0.78 + random.share() * 0.44 }] })
            }
            14 => match random.below(4) {
                0 => json!({ "operation": "normalize" }),
                1 => json!({ "operation": "copy_anoints" }),
                2 => json!({ "operation": "copy_augments" }),
                _ => json!({ "operation": "rune_sockets", "count": random.below(4) }),
            },
            15 => {
                let options = native("item_modifier_options", json!({ "raw": raw, "source": "VAAL" }))?;
                (state["vaalModifiers"] == true).then(|| Some(json!({ "operation": "vaal_modifier", "modId": random.pick(&options["options"])?["id"], "replaces": 1 })))??
            }
            16 | 17 => {
                let implicit = random.below(3) == 0;
                let source = random.pick(&state[if implicit { "implicitSources" } else { "modifierSources" }])?;
                let options = native("item_modifier_options", json!({ "raw": raw, "source": source["id"], "implicit": implicit }))?;
                let option = random.pick(&options["options"])?;
                json!({ "operation": "add_modifier", "source": source["id"], "implicit": implicit, "modId": option["id"], "label": option["label"] })
            }
            18 => json!({ "operation": "add_modifier", "text": "+(20-40) to maximum Life" }),
            _ => {
                let line = random.pick(&state["modifiers"])?;
                let mut out = json!({ "operation": "modifier", "section": line["section"], "index": line["index"] });
                match random.below(4) {
                    0 => out["remove"] = true.into(),
                    1 => out["disabled"] = true.into(),
                    2 if !line["range"].is_null() => out["range"] = random.share().into(),
                    _ => out["text"] = "10% increased Movement Speed".into(),
                }
                out
            }
        })
    }

    fn lists(&mut self, bench: &Bench) -> Result<(), Error> {
        for db in ["unique", "rare", "viscera"] {
            let Some(all) = self.ask(bench, db, "item_db_list", &json!({ "db": db, "limit": 100_000 })) else {
                continue;
            };
            for item in all["items"].as_array().into_iter().flatten() {
                let id = format!("{db} {}", item["name"]);
                self.ask(bench, &id, "item_db_raw", &json!({ "db": db, "name": item["name"] }));
                self.tooltip(bench, &id, &json!({ "db": db, "name": item["name"] }));
            }
        }
        for slot in bench.slots.iter().map(|s| &s.name) {
            self.ask(bench, slot, "item_db_list", &json!({ "db": "unique", "slot": slot, "maxLevel": 60, "limit": 20, "offset": 5 }));
            self.ask(bench, slot, "craft_bases", &json!({ "slot": slot }));
            self.ask(bench, slot, "item_regex_pool", &json!({ "slot": slot }));
        }
        self.ask(bench, "query", "item_db_list", &json!({ "query": "of the", "type": "Amulet" }));
        self.ask(bench, "all", "craft_bases", &json!({}));
        let types = self.ask(bench, "all", "list_bases", &json!({})).unwrap_or_default();
        let mut random = Random(self.o.seed);
        for kind in texts(&types["types"]) {
            self.ask(bench, &kind, "list_bases", &json!({ "type": kind, "limit": 1000 }));
            self.ask(bench, &kind, "list_bases", &json!({ "type": kind.split(':').next(), "maxLevel": 40, "query": "a" }));
            let bases = answer(self.data, bench, "list_bases", &json!({ "type": kind, "limit": 1000 })).and_then(Result::ok).map(|a| a.value).unwrap_or_default();
            let rows = bases["bases"].as_array().cloned().unwrap_or_default();
            for (at, row) in rows.iter().enumerate() {
                let base = json!({ "type": kind, "baseName": row["name"] });
                let id = format!("{kind} {}", row["name"]);
                let pool = self.ask(bench, &id, "list_affixes", &base).unwrap_or_default();
                if at % 6 == 0 {
                    let sources = self.ask(bench, &id, "item_regex_pool", &base).unwrap_or_default();
                    let mut some = base.clone();
                    some["sources"] = sources["availableSources"].as_array().into_iter().flatten().map(|s| s["id"].clone()).collect();
                    self.ask(bench, &id, "item_regex_pool", &some);
                }
                let mut rare = base.clone();
                rare["equip"] = false.into();
                rare["range"] = random.share().into();
                rare["itemLevel"] = (random.below(60) + 40).into();
                for side in ["prefixes", "suffixes"] {
                    let count = random.below(4);
                    rare[side] = (0..count).filter_map(|_| random.pick(&pool[side]).map(|f| f[if random.below(2) == 0 { "group" } else { "modId" }].clone())).collect();
                }
                self.ask(bench, &id, "craft_rare", &rare);
            }
        }
        Ok(())
    }

    fn tooltip(&mut self, bench: &Bench, id: &str, params: &Value) {
        let mut params = params.clone();
        params["statDifferences"] = false.into();
        let name = if self.stonefist { "item_tooltip stonefist" } else { "item_tooltip" };
        self.compare(bench, id, "item_tooltip", name, &params, &params);
    }

    fn ask(&mut self, bench: &Bench, id: &str, method: &str, params: &Value) -> Option<Value> {
        self.compare(bench, id, method, method, params, params)
    }

    fn compare(&mut self, bench: &Bench, id: &str, method: &str, name: &str, params: &Value, theirs: &Value) -> Option<Value> {
        let native = answer(self.data, bench, method, params);
        self.settle(id, method, native, name, params, theirs)
    }

    fn settle(&mut self, id: &str, method: &str, native: Option<Result<Answer, String>>, name: &str, params: &Value, theirs: &Value) -> Option<Value> {
        let pob = self.engine.call(method, theirs.clone()).map(|r| r.result);
        if method == "craft_rare" {
            if let Ok(made) = &pob {
                self.engine.call("delete_item", json!({ "itemId": made["itemId"] })).ok();
            }
        }
        let (kind, found) = match (native, &pob) {
            (None, _) => (3, Some("no native answer".to_string())),
            (Some(Ok(own)), Ok(theirs)) => {
                let mut theirs = theirs.clone();
                for key in ["generation", "rev", "itemId", "requirementWarnings"].iter().filter(|_| method == "craft_rare") {
                    theirs.as_object_mut().map(|o| o.remove(*key));
                }
                let mut value = own.value;
                // The build session adds these after it calculates the change.
                if method.contains("equip") {
                    theirs.as_object_mut().map(|o| o.remove("requirementWarnings"));
                }
                if method == "craft_rare" {
                    value.as_object_mut().map(|o| o.remove("itemId"));
                }
                match first_difference(&value, &theirs, String::new()) {
                    None => (0, None),
                    Some(_) if first_difference(&sorted(&value), &sorted(&theirs), String::new()).is_none() => (1, None),
                    Some(found) if found.starts_with(".crucible.selected") || method == "set_item_crucible" && found.starts_with(".selected") || found.matches("\"^xAF6025").count() == 2 || equal_rolls(&found, params) => (4, None),
                    // The bridge drops the mark of a modifier from a list, so PoB answers for the item that keeps it.
                    _ if lost_custom(&value, &theirs) => {
                        let kept = self.engine.call("item_customization", json!({ "raw": value["raw"] })).map(|r| r.result).unwrap_or_default();
                        match first_difference(&sorted(&value), &sorted(&kept), String::new()) {
                            None => (4, None),
                            Some(found) if found.starts_with(".crucible.selected") || equal_rolls(&found, params) => (4, None),
                            found => (3, found),
                        }
                    }
                    found => (3, found),
                }
            }
            (Some(Err(own)), Err(theirs)) => {
                let same = theirs.to_string().contains(&own);
                (if same { 0 } else { 2 }, (!same).then(|| format!("error {own:?} / {theirs}")))
            }
            (Some(Ok(_)), Err(theirs)) if ["attempt to ", "ran out of sockets"].iter().any(|crash| theirs.to_string().contains(crash)) => (4, None),
            (Some(Ok(_)), Err(theirs)) => (3, Some(format!("PoB refuses: {theirs}"))),
            (Some(Err(own)), Ok(_)) => (3, Some(format!("native refuses: {own}"))),
        };
        self.record(id, name, (kind, found), params);
        pob.ok()
    }

    fn record(&mut self, id: &str, name: &str, (kind, found): (usize, Option<String>), params: &Value) {
        let mut tally = self.tally.lock().unwrap();
        let counts = tally.counts.entry(name.to_string()).or_default();
        counts[0] += 1;
        if kind > 0 {
            counts[kind] += 1;
        }
        self.wrong += usize::from(kind == 3);
        if let Some(found) = found {
            let shown = tally.counts[name][kind] <= 40;
            if shown {
                let mut params = params.clone();
                params.as_object_mut().map(|o| o.remove("raw"));
                let line = format!("{name} [{id}] {found} {params}");
                if kind == 3 {
                    eprintln!("DIFFERS {line}");
                }
                tally.differences.push(line);
            }
        }
    }
}

fn sorted(value: &Value) -> Value {
    match value {
        Value::Array(list) => {
            let mut list: Vec<Value> = list.iter().map(sorted).collect();
            list.sort_by_cached_key(Value::to_string);
            list.into()
        }
        Value::String(text) if text.contains('\n') => {
            let mut lines: Vec<&str> = text.lines().collect();
            for run in lines.chunk_by_mut(|a, b| base_line(a) && base_line(b)) {
                run.sort_unstable();
            }
            lines.join("\n").into()
        }
        Value::Object(map) => map.iter().filter(|(k, v)| *k != "id" || v.as_str().is_none_or(|v| v.parse::<u32>().is_err())).map(|(k, v)| (k.clone(), sorted(v))).collect::<serde_json::Map<_, _>>().into(),
        other => other.clone(),
    }
}

fn base_line(line: &str) -> bool {
    line.starts_with("{base:") || line.starts_with("{variant:") || line.starts_with("{version:")
}

/// bridge.lua loses the custom mark of a line it adds from a list, so a crafted item drops that line at the next edit.
fn lost_custom(own: &Value, theirs: &Value) -> bool {
    let (Some(a), Some(b)) = (own["raw"].as_str(), theirs["raw"].as_str()) else {
        return false;
    };
    let bare = |text: &str| {
        let text = text.replace("{custom}", "");
        let mut lines: Vec<String> = text.lines().map(str::to_string).collect();
        lines.sort_unstable();
        lines
    };
    a != b && bare(a) == bare(b)
}

/// The rolls of a coin affix have one level, so PoB lists them in no fixed order.
fn equal_rolls(found: &str, params: &Value) -> bool {
    let coin = "AssassinCoin";
    found.matches(coin).count() == 2 || params["seriesId"].as_str().is_some_and(|id| id.starts_with(coin))
}

fn short(value: &Value) -> String {
    let text = value.to_string();
    text.chars().take(160).collect()
}

fn first_difference(own: &Value, theirs: &Value, path: String) -> Option<String> {
    match (own, theirs) {
        (Value::Number(a), Value::Number(b)) => {
            let (a, b) = (a.as_f64().unwrap_or(0.0), b.as_f64().unwrap_or(0.0));
            ((a - b).abs() > 1e-9 * a.abs().max(1.0)).then(|| format!("{path}: {a} / {b}"))
        }
        (Value::Array(a), Value::Array(b)) => {
            let inner = a.iter().zip(b).enumerate().find_map(|(at, (a, b))| first_difference(a, b, format!("{path}[{at}]")));
            if a.len() == b.len() {
                return inner;
            }
            let extra = if a.len() > b.len() { short(&a[b.len()]) } else { short(&b[a.len()]) };
            Some(format!("{path}: {} rows / {} rows, extra {extra}; {}", a.len(), b.len(), inner.unwrap_or_default()))
        }
        (Value::Object(a), Value::Object(b)) => {
            let keys: BTreeSet<&String> = a.keys().chain(b.keys()).collect();
            keys.into_iter().find_map(|key| match (a.get(key), b.get(key)) {
                (Some(a), Some(b)) => first_difference(a, b, format!("{path}.{key}")),
                (a, b) => Some(format!("{path}.{key}: {} / {}", a.map_or("absent".into(), short), b.map_or("absent".into(), short))),
            })
        }
        (Value::String(a), Value::String(b)) if a != b && (a.contains('\n') || b.contains('\n')) => {
            let (mut a, mut b) = (a.lines(), b.lines());
            loop {
                match (a.next(), b.next()) {
                    (None, None) => return Some(format!("{path}: line ends")),
                    (a, b) if a != b => return Some(format!("{path}: {a:?} / {b:?}")),
                    _ => {}
                }
            }
        }
        _ => (own != theirs).then(|| format!("{path}: {} / {}", short(own), short(theirs))),
    }
}
