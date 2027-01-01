//! Compares the timeless jewel commands of a native session with PoB's.

use std::collections::BTreeMap;
use std::io::Read;
use std::sync::Mutex;
use std::time::Instant;

use base64::Engine;
use pob_engine::{EngineHandle, Error};
use redux_engine::session::Session;
use serde_json::{json, Value};

use super::{all_differences, turn};

/// Seconds for PoB and for the native session, and calls, for each command.
static TIMES: Mutex<BTreeMap<String, (f64, f64, usize)>> = Mutex::new(BTreeMap::new());

pub fn times() -> Value {
    let times = TIMES.lock().unwrap_or_else(|e| e.into_inner());
    times.iter().map(|(name, (pob, own, calls))| (name.clone(), json!({ "pob": pob / *calls as f64, "native": own / *calls as f64, "calls": calls }))).collect::<serde_json::Map<_, _>>().into()
}

struct Two<'a> {
    pob: &'a EngineHandle,
    session: &'a mut Session,
    found: Vec<String>,
}

impl Two<'_> {
    fn both(&mut self, method: &str, params: &Value) -> Result<Option<(Value, Value)>, Error> {
        let started = Instant::now();
        let theirs = self.pob.call(method, params.clone()).map(|own| own.result);
        let pob_s = started.elapsed().as_secs_f64();
        let started = Instant::now();
        let ours = self.session.call(method, params);
        let own_s = started.elapsed().as_secs_f64();
        let mut times = TIMES.lock().unwrap_or_else(|e| e.into_inner());
        let time = times.entry(method.to_string()).or_default();
        *time = (time.0 + pob_s, time.1 + own_s, time.2 + 1);
        match (theirs, ours) {
            (Ok(theirs), Ok(ours)) => Ok(Some((theirs, ours))),
            (Err(theirs), Err(ours)) if theirs.to_string().contains(&ours.to_string()) => Ok(None),
            (theirs, ours) => {
                self.found.push(format!("{method} {params}: {:?} / {:?}", theirs.err().map(|own| own.to_string()), ours.err().map(|own| own.to_string())));
                Ok(None)
            }
        }
    }

    /// The changes PoB shows when it really wears the jewel of each seed.
    fn worn(&mut self, asked: &Value, ours: &Value) -> Result<String, Error> {
        let mut out = String::new();
        for row in ours["results"].as_array().into_iter().flatten() {
            let mut own = asked.clone();
            own["seed"] = row["seed"].clone();
            let code = format!(
                "local B=__bridge; local b=launch.main.modes.BUILD; local p={}; local function read() local o=b.calcsTab.mainOutput; return {{math.max(o.CombinedDPS or 0, o.Minion and o.Minion.CombinedDPS or 0), o.TotalEHP or 0, o.Tribute or 0}} end; local held; local name='Jewel '..p.socket; held=b.itemsTab.slots[name].selItemId; local x=read(); local r=B.timeless_add_seed(p); if held==0 or true then B.equip_item({{slot=name,itemId=r.itemId}}) end; local y=read(); B.equip_item({{slot=name,itemId=held}}); return {{dps=(y[1]/x[1]-1)*100, ehp=(y[2]/x[2]-1)*100, tribute=y[3]}}",
                super::lua_table(&own)
            );
            let shown = match self.pob.eval(&code) {
                Ok(worn) => ["dps", "ehp", "tribute"].map(|name| format!("{name} {:.3}/{:.3}", worn[name].as_f64().unwrap_or(0.0), row[name].as_f64().unwrap_or(0.0))).join(" "),
                Err(why) => why.to_string().lines().next().unwrap_or_default().to_string(),
            };
            out += &format!("[{} {shown}] ", row["seed"]);
        }
        Ok(out)
    }

    fn compare(&mut self, method: &str, params: &Value, settle: impl Fn(&mut Value)) -> Result<Option<Value>, Error> {
        let Some((mut theirs, mut ours)) = self.both(method, params)? else { return Ok(None) };
        settle(&mut theirs);
        settle(&mut ours);
        let rows = |own: &Value| -> Vec<String> { ["effects", "loss"].iter().flat_map(|name| own[*name].as_array().cloned().unwrap_or_default()).map(|own| own["id"].to_string()).collect() };
        let ids = rows(&ours);
        let named = |own: String| {
            let at = own.split(['[', ']']).nth(1).and_then(|at| at.parse::<usize>().ok());
            let skip = if own.contains("loss[") { ours["effects"].as_array().map_or(0, Vec::len) } else { 0 };
            let id = at.and_then(|at| ids.get(at + skip)).map(String::as_str).unwrap_or_default();
            format!("{method}{own} {params} {id}")
        };
        self.found.extend(all_differences(&theirs, &ours).into_iter().map(named));
        Ok(Some(ours))
    }
}

fn sort_by(list: &mut Value, names: &[&str]) {
    let key = |own: &Value| names.iter().map(|name| own[*name].to_string()).collect::<Vec<_>>();
    if let Some(list) = list.as_array_mut() {
        list.sort_by_key(key);
    }
}

fn sort_texts(list: &mut Value) {
    if let Some(list) = list.as_array_mut() {
        list.sort_by_key(Value::to_string);
    }
}

/// PoB's file leaves the plus out of three of these lines, and lists the lines of one notable in another order.
fn settle_extra(own: &mut Value) {
    for stats in own.as_array_mut().into_iter().flatten().map(|own| &mut own["stats"]) {
        for line in stats.as_array_mut().into_iter().flatten() {
            if let Some(text) = line.as_str().filter(|text| text.starts_with("1 to Maximum")) {
                *line = format!("+{text}").into();
            }
        }
        sort_texts(stats);
    }
    sort_by(own, &["line"]);
}

/// PoB finds no name for two notables whose first two stats have the same place.
fn settle_names(own: &mut Value) {
    match own {
        Value::Array(own) => own.iter_mut().for_each(settle_names),
        Value::Object(own) => own.iter_mut().for_each(|(name, own)| match own.as_str() {
            Some(text) if name == "name" || name == "becomes" => {
                let ends = ["Fire Damage (Notable)", "Cold Damage (Notable)", "Lightning Damage (Notable)"].into_iter().find(|end| text.ends_with(end));
                if let Some(end) = ends.filter(|_| text.contains("Minion")) {
                    *own = end.into();
                }
            }
            _ => settle_names(own),
        }),
        _ => {}
    }
}

fn settle_info(own: &mut Value) {
    ["sockets", "nodes", "radius"].iter().for_each(|name| sort_by(&mut own[*name], &["id"]));
    settle_extra(&mut own["extra"]);
    settle_names(own);
}

fn settle_results(own: &mut Value) {
    for row in own["results"].as_array_mut().into_iter().flatten() {
        for node in row["nodes"].as_array_mut().into_iter().flatten() {
            sort_texts(&mut node["targets"]);
        }
        for change in row["changes"].as_array_mut().into_iter().flatten() {
            sort_texts(&mut change["stats"]);
        }
    }
    sort_by(&mut own["radius"], &["id"]);
    settle_names(own);
    settle_link(own, "tradeUrl");
}

fn settle_link(own: &mut Value, name: &str) {
    let Some((site, packed)) = own[name].as_str().and_then(|url| url.rsplit_once('/')) else { return };
    let packed = base64::engine::general_purpose::URL_SAFE.decode(packed).unwrap_or_default();
    let mut text = String::new();
    let _ = flate2::read::GzDecoder::new(&packed[..]).read_to_string(&mut text);
    own[name] = json!([site, serde_json::from_str::<Value>(&text).unwrap_or_default()]);
}

fn settle_nodes(own: &mut Value) {
    sort_by(&mut own["nodes"], &["id"]);
    for node in own["nodes"].as_array_mut().into_iter().flatten() {
        sort_texts(&mut node["stats"]);
    }
}

fn settle_measure(own: &mut Value) {
    sort_by(&mut own["effects"], &["id", "second"]);
    sort_by(&mut own["loss"], &["id"]);
}

fn settle_nothing(_: &mut Value) {}

pub fn differences(pob: &EngineHandle, session: &mut Session, id: &str, only: Option<u64>, reload: &dyn Fn() -> Result<(), Error>) -> Result<Vec<String>, Error> {
    let mut two = Two { pob, session, found: Vec::new() };
    let seed = turn(id);
    let Some((first, _)) = two.both("timeless_info", &Value::Null)? else { return Ok(two.found) };
    let count = first["jewels"].as_array().map_or(1, Vec::len);
    let kind = only.unwrap_or((seed % count) as u64 + 1);
    two.compare("timeless_setup", &Value::Null, settle_nothing)?;
    let Some(info) = two.compare("timeless_info", &json!({ "jewelType": kind }), settle_info)? else { return Ok(two.found) };
    let sockets: Vec<&Value> = info["sockets"].as_array().into_iter().flatten().collect();
    let taken: Vec<&Value> = sockets.iter().copied().filter(|own| own["allocated"] == true && own["keystone"] != "Unknown").collect();
    let worn: Vec<&Value> = taken.iter().copied().filter(|own| !own["jewel"].is_null()).collect();
    let from = [worn, taken].into_iter().find(|own| !own.is_empty()).unwrap_or(sockets.clone());
    let Some(socket) = from.get(seed % from.len().max(1)).map(|own| own["id"].clone()) else { return Ok(two.found) };
    let known = two.compare("timeless_info", &json!({ "jewelType": kind, "socket": socket }), settle_info)?.unwrap_or_default();
    let nodes: Vec<&Value> = known["nodes"].as_array().into_iter().flatten().collect();
    let desired: Vec<Value> = nodes.iter().skip(seed % 5).step_by(nodes.len() / 5 + 1).zip(1..).map(|(own, weight)| json!({ "id": own["id"], "weight": weight, "weight2": 0.5 })).collect();
    let mut search = json!({ "jewelType": kind, "socket": socket, "desired": desired });
    match seed % 4 {
        1 => search["socketFilter"] = true.into(),
        2 => (search["socketFilter"], search["socketFilterDistance"]) = (true.into(), 4.into()),
        3 => search["totalMinWeight"] = 3.into(),
        _ => {}
    }
    if two.compare("timeless_search_start", &search, settle_nothing)?.is_some() {
        two.compare("timeless_search_step", &json!({ "budgetMs": 100_000 }), settle_nothing)?;
        two.compare("timeless_search_result", &json!({ "limit": 50 }), settle_results)?;
    }
    let mut nodes = nodes.clone();
    nodes.sort_by_key(|own| own["id"].to_string());
    nodes.retain(|own| !own["name"].as_str().is_some_and(|name| ["Fire Damage", "Cold Damage", "Lightning Damage"].iter().any(|own| name.starts_with(own))));
    let named: Vec<Value> = nodes.iter().skip(seed % 3).step_by(nodes.len() / 3 + 1).map(|own| json!({ "node": own["name"] })).collect();
    let jewel = known["jewels"].as_array().and_then(|own| own.iter().find(|own| own["id"] == kind)).cloned().unwrap_or_default();
    let found = two.compare("timeless_find", &json!({ "jewel": jewel["label"], "socket": socket, "wanted": named, "league": "Standard", "limit": 5 }), settle_results)?;
    let (first, step) = (jewel["seedMin"].as_u64().unwrap_or(100), jewel["step"].as_u64().unwrap_or(1));
    let best = found.as_ref().and_then(|own| own["results"][0]["seed"].as_u64()).unwrap_or(first);
    let seeds = [best, first + step * (seed as u64 % 700), first + step * 1234];
    let extra: Vec<&Value> = known["extra"].as_array().into_iter().flatten().filter(|own| own["notable"] == true).skip(seed % 7).take(2).map(|own| &own["line"]).collect();
    let asked = |more: Value| {
        let mut out = json!({ "jewelType": kind, "socket": socket, "conqueror": seed % 3 + 1, "extra": extra });
        out.as_object_mut().into_iter().for_each(|out| out.extend(more.as_object().cloned().unwrap_or_default()));
        out
    };
    for own in seeds {
        two.compare("timeless_seed", &asked(json!({ "seed": own })), settle_nodes)?;
    }
    two.compare("timeless_trade_url", &json!({ "jewelType": kind, "seeds": seeds, "conqueror": 1, "devotion": [3, 15], "league": "Hardcore Test" }), |own| settle_link(own, "url"))?;
    let measured = asked(json!({ "seeds": seeds }));
    let before = two.found.len();
    if let Some(ours) = two.compare("timeless_measure_seeds", &measured, settle_nothing)? {
        if two.found.len() > before {
            let worn = two.worn(&measured, &ours)?;
            two.found.push(format!("worn: {worn}"));
            reload()?;
        }
    }
    if two.compare("timeless_measure_start", &asked(json!({})), settle_measure)?.is_some() {
        two.compare("timeless_measure_step", &json!({ "budgetMs": 100_000 }), settle_measure)?;
    }
    let setup = json!({ "jewelType": kind, "conqueror": 1, "socket": socket, "socketFilter": true, "socketFilterDistance": 3, "wanted": desired });
    two.compare("timeless_setup_save", &setup, settle_nothing)?;
    two.compare("timeless_setup_save", &setup, settle_nothing)?;
    two.compare("timeless_setup", &Value::Null, settle_nothing)?;
    let add = asked(json!({ "seed": best, "weight": 2.345, "equip": true }));
    two.compare("timeless_add_seed", &add, settle_nothing)?;
    two.compare("timeless_add_seed", &add, settle_nothing)?;
    two.compare("timeless_info", &json!({ "jewelType": kind, "socket": socket }), settle_info)?;
    Ok(two.found)
}
