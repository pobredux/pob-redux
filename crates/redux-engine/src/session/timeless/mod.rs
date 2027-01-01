mod kinds;
mod measure;
mod search;

use std::collections::BTreeMap;
use std::io::Write;

use base64::engine::general_purpose::URL_SAFE;
use base64::Engine;
use redux_core::{Game, Node, NodeId, NodeKind, Result};
use redux_data::{ConqueredKind, Conqueror, LegionPassive, TimelessData, TimelessJewel, TreeSeeds};
use rustc_hash::FxHashSet;
use serde_json::{json, Value};

use self::kinds::{extra_lines, kind_of, kinds, named_kind, Kind, DEVOTION, DEVOTION_IDS, FOLLOWS_PATH};
pub(super) use self::measure::MeasureRun;
pub(super) use self::search::Search;
use super::{failed, number, whole, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("timeless_info", info),
    ("timeless_setup", setup),
    ("timeless_setup_save", save_setup),
    ("timeless_search_start", search::start),
    ("timeless_search_step", search::step),
    ("timeless_search_result", search::result),
    ("timeless_seed", seed),
    ("timeless_find", search::find),
    ("timeless_add_seed", add_seed),
    ("timeless_trade_url", trade_url),
    ("timeless_measure_start", measure::start),
    ("timeless_measure_step", measure::step),
    ("timeless_measure_seeds", measure::seeds),
    ("reload_timeless_data", reload),
];

const POE1_RADIUS: f64 = 1800.0;
const POE2_RADIUS: f64 = 1260.0;
/// How large the tree draws the PoE2 radius.
const POE2_RING: f64 = 1500.0;
/// Passives that a search does not offer, because nobody looks for them.
const IGNORED: [&str; 9] = ["Might of the Vaal", "Legacy of the Vaal", "Strength", "Add Strength", "Dex", "Add Dexterity", "Devotion", "Price of Glory", "Ward"];
const CONQUERORS: [Conqueror; 6] = [Conqueror::Vaal, Conqueror::Karui, Conqueror::Maraketh, Conqueror::Templar, Conqueror::Eternal, Conqueror::Kalguur];
const NO_ARCHIVE: &str = "the timeless jewel data has not been downloaded yet";

/// A passive a seed can make.
struct Made {
    id: String,
    name: String,
    stats: Vec<String>,
    notable: bool,
    total: bool,
    second: bool,
}

/// What a seed does to one passive.
struct Change {
    id: NodeId,
    name: String,
    becomes: String,
    replaced: bool,
    stats: Vec<String>,
}

impl Change {
    fn shown(&self) -> Value {
        json!({ "id": self.id, "name": self.name, "becomes": self.becomes, "replaced": self.replaced, "stats": self.stats })
    }
}

fn is_attribute(node: &Node) -> bool {
    matches!(node.name.as_str(), "Strength" | "Dexterity" | "Intelligence")
}

fn is_notable(passive: &LegionPassive) -> bool {
    passive.id.contains("_notable") || passive.id.contains("_keystone")
}

fn full_name(data: &TimelessData, passive: &LegionPassive, game: Game) -> String {
    let name = data.shown_name(passive);
    let is_bonus = game == Game::Poe1 && passive.id.starts_with("abyss_") && !passive.id.contains("_ascendancy_") && passive.id.contains("_notable_");
    if is_bonus { format!("{name} (Notable)") } else { name.to_string() }
}

impl Session {
    fn timeless(&self) -> &TimelessData {
        &self.engine.bases().timeless
    }

    /// The seeds of the open tree, which only PoE2 has.
    fn tree_seeds(&self) -> Result<Option<&TreeSeeds>> {
        if self.timeless().is_empty() {
            return Err(failed("this tree has no legion data"));
        }
        if self.game() == Game::Poe1 {
            return Ok(None);
        }
        let version = self.spec()?.tree_version.as_deref().unwrap_or_default();
        self.timeless().seeded.tree(version).map(Some).ok_or_else(|| failed("this tree version has no timeless jewel data"))
    }

    /// The first and last seed, and how far apart seeds are.
    fn seed_range(&self, kind: &Kind) -> Result<(u32, u32, u32)> {
        if let Some(own) = self.tree_seeds()? {
            let (first, last) = own.seeds(kind.name).ok_or_else(|| failed("this tree version has no timeless jewel data"))?;
            return Ok((first, last, 1));
        }
        let step = if kind.name == "eternal" { 20 } else { 1 };
        let (first, last) = TimelessData::archive_seeds(kind.id).unwrap_or((100, 8000));
        Ok((first * step, last * step, step))
    }

    fn near_socket(&self, socket: NodeId) -> Vec<&Node> {
        let radius = if self.game() == Game::Poe2 { POE2_RADIUS } else { POE1_RADIUS };
        let tree = self.tree();
        let plain = |node: &Node| self.game() == Game::Poe2 || !matches!(node.kind, NodeKind::Mastery | NodeKind::OnlyImage);
        let counts = |node: &&Node| node.id != socket && node.ascendancy.is_none() && plain(node);
        tree.nodes().iter().filter(counts).filter(|node| tree.node_distance(node.id, socket).is_some_and(|apart| apart <= radius)).collect()
    }

    fn is_jewel_socket(&self, socket: NodeId) -> bool {
        self.tree().node_by_id(socket).is_some_and(|node| node.kind == NodeKind::Socket)
    }

    fn path_from(&self, kind: &Kind, socket: NodeId) -> Vec<NodeId> {
        let own = self.build.active_spec_ref().filter(|_| kind.id == FOLLOWS_PATH && self.game() == Game::Poe1);
        own.map(|spec| spec.path_to_class_start(self.tree(), socket, &Default::default())).unwrap_or_default()
    }

    fn checked_path(&self, kind: &Kind, socket: NodeId) -> Result<Vec<NodeId>> {
        let path = self.path_from(kind, socket);
        if self.game() == Game::Poe1 && kind.id == FOLLOWS_PATH && path.is_empty() {
            return Err(failed(format!("{} changes the allocated path to the class start: allocate the socket first", kind.label)));
        }
        Ok(path)
    }

    /// The passives that at least one seed changes from this socket.
    fn reach(&self, kind: &Kind, socket: NodeId) -> FxHashSet<NodeId> {
        if !kind.is_abyss() {
            return self.near_socket(socket).into_iter().map(|node| node.id).collect();
        }
        self.free_archives(kind);
        let path = self.path_from(kind, socket);
        if kind.id == FOLLOWS_PATH && path.is_empty() {
            return FxHashSet::default();
        }
        self.timeless().abyss_rows(kind.id, socket, &path, &self.build.ascend_class_name).map(|rows| rows.reached()).unwrap_or_default()
    }

    /// Only the searched and the socketed Abyss jewels keep their archive in memory.
    fn free_archives(&self, kind: &Kind) {
        let sockets = self.build.active_spec_ref().into_iter().flat_map(|spec| spec.jewel_sockets.keys());
        let mut keep: Vec<usize> = sockets.filter_map(|socket| Some(self.timeless_in(*socket)?.0.id)).collect();
        keep.push(kind.id);
        self.timeless().free_abyss_archives(&keep);
    }

    fn timeless_in(&self, socket: NodeId) -> Option<(&'static Kind, u32, usize, Vec<String>)> {
        let item = self.build.items.get(self.build.active_spec_ref()?.jewel_sockets.get(&socket)?)?;
        let lines = || item.all_mod_lines().map(|line| line.text.trim());
        let conquers = lines().any(|line| line.contains(" are Conquered by the "));
        kinds(self.game()).iter().filter(|_| conquers).find_map(|kind| {
            let (seed, conqueror) = lines().find_map(|line| kind.seed_on(line))?;
            let extra = lines().filter(|line| line.starts_with("Conquered ") || line.starts_with("One Conquered ")).map(str::to_string).collect();
            Some((kind, seed, kind.conquerors.iter().position(|own| *own == conqueror)? + 1, extra))
        })
    }

    fn cost_of(&self, routes: Option<&redux_core::Routes>, id: NodeId) -> Value {
        if self.has(id) {
            return json!(0);
        }
        json!(routes.and_then(|routes| if self.game() == Game::Poe2 { routes.allocation(id, 0) } else { routes.path(id) }).map_or(0, |path| path.len()))
    }

    /// What players call a socket: its nearest keystone.
    fn landmark(&self, socket: NodeId) -> String {
        let fixed = match (self.game(), socket) {
            (Game::Poe1, 26725) => Some("Marauder"),
            (Game::Poe1, 54127) => Some("Duelist"),
            (Game::Poe1, 7960) => Some("Templar/Witch"),
            _ => None,
        };
        let far = |node: &Node| (self.tree().node_distance(node.id, socket).map_or(f64::MAX, |far| (far * 100.0).round()), std::cmp::Reverse(node.id));
        let near = self.near_socket(socket);
        let nearest = |kind: NodeKind| near.iter().copied().filter(|node| node.kind == kind).min_by(|a, b| far(a).partial_cmp(&far(b)).unwrap_or(std::cmp::Ordering::Equal));
        let found = || nearest(NodeKind::Keystone).or_else(|| nearest(NodeKind::Notable).filter(|_| self.game() == Game::Poe2));
        fixed.or_else(|| found().map(|node| node.name.as_str())).unwrap_or("Unknown").to_string()
    }

    fn timeless_sockets(&self) -> Result<Vec<Value>> {
        let seeds = self.tree_seeds()?;
        let routes = self.routes();
        let usable = |node: &&Node| node.kind == NodeKind::Socket && node.name != "Charm Socket" && node.expansion_jewel.as_ref().is_none_or(|own| own.size == 2) && seeds.is_none_or(|own| own.has_socket(node.id));
        let mut out: Vec<(String, NodeId, Value)> = self.tree().nodes().iter().filter(usable).map(|node| {
            let keystone = self.landmark(node.id);
            let label = format!("{keystone}: {}", node.id);
            let jewel = self.timeless_in(node.id).map(|(kind, seed, conqueror, extra)| json!({ "jewelType": kind.id, "seed": seed, "conqueror": conqueror, "extra": extra }));
            let own = json!({ "id": node.id, "keystone": keystone, "label": label, "allocated": self.has(node.id), "cost": self.cost_of(routes.as_ref(), node.id), "jewel": jewel });
            (label, node.id, own)
        }).collect();
        out.sort_by(|a, b| (&a.0, a.1).cmp(&(&b.0, b.1)));
        Ok(out.into_iter().map(|(_, _, own)| own).collect())
    }

    fn made_by(&self, kind: &Kind) -> Result<Vec<Made>> {
        let data = self.timeless();
        let passives = data.passives();
        let mut out = Vec::new();
        if let Some(total) = kind.total {
            let stats = vec![format!("Every addition to {total} around the socket, counted together")];
            out.push(Made { id: format!("total_{}", total.to_lowercase()), name: format!("Total {total}"), stats, notable: false, total: true, second: false });
        }
        let made = |passive: &LegionPassive, notable: bool| Made {
            id: passive.id.clone(),
            name: full_name(data, passive, self.game()),
            stats: passive.lines.clone(),
            notable,
            total: false,
            second: kind.is_abyss() && passive.stats.iter().any(|stat| stat.index == 2),
        };
        if let Some(seeds) = self.tree_seeds()? {
            let own = seeds.made_by(kind.name).filter_map(|id| passives.nodes.iter().find(|passive| passive.id == id));
            out.extend(own.map(|passive| made(passive, true)));
            out.sort_by(|a, b| a.name.cmp(&b.name));
            return Ok(out);
        }
        let prefix = format!("{}_", kind.name);
        let own = |passive: &&LegionPassive| passive.id.starts_with(&prefix) && (kind.is_abyss() || !IGNORED.contains(&passive.name.as_str()));
        let nodes = passives.nodes.iter().filter(own).filter(|passive| kind.is_abyss() || !passive.id.contains("_keystone"));
        out.extend(nodes.map(|passive| made(passive, is_notable(passive))));
        if kind.name != "vaal" {
            out.extend(passives.additions.iter().filter(own).map(|passive| made(passive, kind.is_abyss())));
        }
        out.sort_by(|a, b| (!a.total, !a.notable, &a.name).cmp(&(!b.total, !b.notable, &b.name)));
        Ok(out)
    }

    /// The passives a seed can change, the keystones first.
    fn in_range(&self, kind: &Kind, socket: NodeId) -> Vec<&Node> {
        if !self.is_jewel_socket(socket) {
            return Vec::new();
        }
        let own = self.reach(kind, socket).into_iter().filter_map(|id| self.tree().node_by_id(id));
        let mut out: Vec<&Node> = own.filter(|node| !matches!(node.kind, NodeKind::ClassStart | NodeKind::Socket)).collect();
        out.sort_by(|a, b| {
            let rank = |node: &Node| (node.kind != NodeKind::Keystone, node.kind != NodeKind::Notable);
            (rank(a), &a.name, a.id).cmp(&(rank(b), &b.name, b.id))
        });
        out
    }

    fn range_shown(&self, kind: &Kind, socket: NodeId) -> Vec<Value> {
        let routes = self.routes();
        self.in_range(kind, socket).into_iter().map(|node| json!({
            "id": node.id, "name": node.name, "notable": node.kind == NodeKind::Notable, "keystone": node.kind == NodeKind::Keystone,
            "allocated": self.has(node.id), "cost": self.cost_of(routes.as_ref(), node.id),
        })).collect()
    }

    fn range_size(&self, kind: &Kind, socket: Option<NodeId>) -> f64 {
        let usual = if self.game() == Game::Poe2 { POE2_RING } else { POE1_RADIUS };
        let Some(from) = socket.filter(|_| kind.is_abyss()).filter(|socket| self.is_jewel_socket(*socket)) else { return usual };
        let Some(start) = self.tree().node_by_id(from).and_then(|node| node.pos) else { return usual };
        let taken = self.reach(kind, from).into_iter().filter(|id| self.has(*id)).filter_map(|id| self.tree().node_by_id(id));
        let far = taken.filter(|node| node.ascendancy.is_none()).filter_map(|node| node.pos).map(|at| (at.0 - start.0).hypot(at.1 - start.1));
        far.fold(usual, f64::max)
    }

    /// The other lines a jewel of this kind can have.
    fn extra_options(&self, kind: &Kind) -> Result<Vec<Value>> {
        let Some(seeds) = self.tree_seeds()?.filter(|_| kind.name == "abyss") else { return Ok(Vec::new()) };
        let mut notables: Vec<_> = seeds.desecrated().collect();
        notables.sort_by_key(|own| own.name);
        let notables = notables.into_iter().map(|own| json!({ "line": format!("One Conquered Notable Passive Skill becomes {}", own.name), "name": own.name, "stats": own.lines, "notable": true }));
        Ok(notables.chain(seeds.grants().iter().map(|line| json!({ "line": line, "name": line, "stats": [], "notable": false }))).collect())
    }

    /// What a seed does to these passives.
    fn changes(&self, kind: &Kind, socket: NodeId, seed: u32, extra: &[String], targets: &[NodeId]) -> Result<Vec<Change>> {
        let (tree, data) = (self.tree(), self.timeless());
        let name = |id: NodeId| tree.node_by_id(id).map(|node| node.name.clone()).unwrap_or_default();
        let known = |id: &str| data.passives().nodes.iter().find(|own| own.id == id);
        if self.game() == Game::Poe2 {
            let version = self.spec()?.tree_version.as_deref().unwrap_or_default();
            let notables = data.seeded.notables(version, kind.name, seed, socket, &desecrated_names(extra));
            let seeds = self.tree_seeds()?;
            return Ok(targets.iter().filter_map(|id| {
                let (becomes, stats) = match notables.get(id)? {
                    redux_data::SeededNotable::Legion(own) => known(own).map(|own| (own.name.clone(), own.lines.clone()))?,
                    redux_data::SeededNotable::Desecrated(own, lines) => {
                        let label = seeds?.desecrated().find(|known| known.name.eq_ignore_ascii_case(own)).map(|known| known.name.to_string());
                        (label.unwrap_or_else(|| own.clone()), lines.clone())
                    }
                };
                Some(Change { id: *id, name: name(*id), becomes, replaced: true, stats })
            }).collect());
        }
        if kind.is_abyss() {
            let path = self.path_from(kind, socket);
            let rows = data.abyss_rows(kind.id, socket, &path, &self.build.ascend_class_name).ok_or_else(|| failed(NO_ARCHIVE))?;
            let mut parts: BTreeMap<NodeId, _> = rows.parts(seed).into_iter().collect();
            return Ok(targets.iter().filter_map(|id| {
                let own = parts.remove(id)?;
                let into = own.iter().rfind(|part| part.replaces).map(|part| data.shown_name(part.passive).to_string());
                let stats: Vec<String> = own.iter().flat_map(|part| part.passive.with_rolls(|stat| part.roll(stat.index))).collect();
                (!stats.is_empty()).then(|| Change { id: *id, name: name(*id), replaced: into.is_some(), becomes: into.unwrap_or_else(|| name(*id)), stats })
            }).collect());
        }
        let jewel = TimelessJewel { conqueror: CONQUERORS[kind.id - 1], keystone: "", seed };
        let notables = targets.iter().filter(|id| tree.node_by_id(**id).is_some_and(|node| node.kind == NodeKind::Notable));
        Ok(notables.filter_map(|id| {
            let own = data.conquer(jewel, *id, ConqueredKind::Notable)?;
            let into = own.becomes.as_deref().and_then(known).map(|own| own.name.clone());
            Some(Change { id: *id, name: name(*id), replaced: own.replaces, becomes: into.unwrap_or_else(|| name(*id)), stats: own.lines })
        }).collect())
    }

    fn granted_passives(&self) -> Result<FxHashSet<NodeId>> {
        Ok(crate::reads::gear_goals::granted_passives(&self.engine, &self.known(), &self.build)?.into_iter().collect())
    }

    pub(super) fn free_item_id(&self) -> u32 {
        (1..).find(|id| !self.build.items.contains_key(id)).unwrap_or(1)
    }

    fn saved_setup(&self) -> BTreeMap<String, String> {
        let own = self.build.unread.get("Build").and_then(|root| root.xml.iter().find(|xml| xml.starts_with("<TimelessData")));
        let mut out = BTreeMap::new();
        let Some(mut rest) = own.and_then(|xml| xml.split_once("<TimelessData")).map(|(_, rest)| rest) else { return out };
        while let Some((name, (value, after))) = rest.split_once("=\"").and_then(|(name, own)| Some((name, own.split_once('"')?))) {
            out.insert(name.trim().to_string(), unescaped(value));
            rest = after;
        }
        out
    }
}

fn unescaped(text: &str) -> String {
    let pairs = [("&#10;", "\n"), ("&#xA;", "\n"), ("&#13;", "\r"), ("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")];
    pairs.iter().fold(text.to_string(), |text, (from, to)| text.replace(from, to))
}

fn escaped(text: &str) -> String {
    [("&", "&amp;"), ("<", "&lt;"), (">", "&gt;"), ("\"", "&quot;"), ("\n", "&#10;")].iter().fold(text.to_string(), |text, (from, to)| text.replace(from, to))
}

fn desecrated_names(extra: &[String]) -> Vec<String> {
    extra.iter().filter_map(|line| line.strip_prefix("One Conquered Notable Passive Skill becomes ")).map(str::to_lowercase).collect()
}

fn info(session: &mut Session, params: &Value) -> Result<Value> {
    session.tree_seeds()?;
    let game = session.game();
    let kind = named_kind(game, if params["jewel"].is_null() { &params["jewelType"] } else { &params["jewel"] })?;
    let socket = whole(&params["socket"]);
    let jewels: Vec<Value> = kinds(game).iter().map(|own| {
        let (first, last, step) = session.seed_range(own)?;
        let conquerors: Vec<Value> = own.conquerors.iter().zip(1..).map(|(label, id)| json!({ "id": id, "label": label })).collect();
        Ok(json!({ "id": own.id, "label": own.label, "name": own.name, "seedMin": first, "seedMax": last, "step": step, "conquerors": conquerors, "total": own.total }))
    }).collect::<Result<_>>()?;
    let nodes = session.made_by(kind)?.into_iter().map(|own| {
        let mut out = json!({ "id": own.id, "name": own.name, "stats": own.stats, "notable": own.notable, "total": own.total });
        if own.second {
            out["second"] = true.into();
        }
        out
    });
    Ok(json!({
        "available": true,
        "jewelType": kind.id,
        "jewels": jewels,
        "sockets": session.timeless_sockets()?,
        "nodes": nodes.collect::<Vec<_>>(),
        "radius": socket.map(|socket| session.range_shown(kind, socket)).unwrap_or_default(),
        "radiusSize": session.range_size(kind, socket),
        "ring": !kind.is_abyss(),
        "devotion": DEVOTION.iter().zip(1..).map(|(label, id)| json!({ "id": id, "label": label })).collect::<Vec<_>>(),
        "extra": session.extra_options(kind)?,
    }))
}

fn setup(session: &mut Session, _: &Value) -> Result<Value> {
    session.tree_seeds()?;
    let own = session.saved_setup();
    let num = |name: &str| own.get(name).and_then(|text| text.trim().parse::<f64>().ok());
    let kind = num("jewelTypeId").filter(|id| kinds(session.game()).iter().any(|kind| kind.id as f64 == *id));
    let text = own.get("searchList").filter(|_| kind.is_some()).map(String::as_str).unwrap_or_default();
    let wanted = text.lines().filter_map(|line| {
        let mut columns = line.split(|c: char| c == ',' || c.is_whitespace()).filter(|column| !column.is_empty());
        let id = columns.next()?;
        let columns: Vec<&str> = columns.collect();
        let num = |at: usize| columns.get(at).and_then(|column| column.parse::<f64>().ok());
        let least = if columns.get(2) == Some(&"required") { Some(0.001) } else { num(2) };
        Some(json!({ "id": id, "weight": num(0).unwrap_or(1.0), "weight2": num(1).filter(|own| *own != 0.0), "minWeight": least.filter(|own| *own > 0.0) }))
    });
    Ok(json!({
        "jewelType": kind,
        "conqueror": num("conquerorTypeId").filter(|_| kind.is_some()),
        "socket": num("jewelSocketId"),
        "socketFilter": own.get("socketFilter").is_some_and(|own| own == "true"),
        "socketFilterDistance": num("socketFilterDistance").unwrap_or(0.0),
        "socketAllocate": own.get("socketAllocate").is_some_and(|own| own == "true"),
        "wanted": wanted.collect::<Vec<_>>(),
    }))
}

fn save_setup(session: &mut Session, params: &Value) -> Result<Value> {
    session.tree_seeds()?;
    let mut own = session.saved_setup();
    let before = own.clone();
    let rows = params["wanted"].as_array().into_iter().flatten().map(|row| {
        let num = |name: &str, usual: f64| number(&row[name]).unwrap_or(usual);
        format!("{}, {}, {}, {}", row["id"].as_str().unwrap_or_default(), num("weight", 1.0), num("weight2", 0.0), num("minWeight", 0.0))
    });
    let rows = rows.collect::<Vec<_>>().join("\n");
    for (name, value) in [("jewelTypeId", &params["jewelType"]), ("conquerorTypeId", &params["conqueror"]), ("jewelSocketId", &params["socket"])] {
        if let Some(value) = number(value) {
            own.insert(name.into(), value.to_string());
        }
    }
    for (name, value) in [("socketFilter", &params["socketFilter"]), ("socketAllocate", &params["socketAllocate"])] {
        own.remove(name);
        if value == true {
            own.insert(name.into(), "true".into());
        }
    }
    own.insert("socketFilterDistance".into(), number(&params["socketFilterDistance"]).unwrap_or(0.0).to_string());
    own.insert("searchList".into(), rows);
    for name in ["devotionVariant1", "devotionVariant2"] {
        own.entry(name.into()).or_insert_with(|| "1".into());
    }
    let meaning = |own: &BTreeMap<String, String>| own.iter().filter(|(name, value)| !name.starts_with("devotion") && !value.is_empty() && value.as_str() != "0").map(|(name, value)| (name.clone(), value.clone())).collect::<Vec<_>>();
    let changed = meaning(&before) != meaning(&own);
    if changed {
        let attributes: String = own.iter().map(|(name, value)| format!(" {name}=\"{}\"", escaped(value))).collect();
        session.note(|build| {
            let xml = &mut build.unread.entry("Build".into()).or_default().xml;
            xml.retain(|own| !own.starts_with("<TimelessData"));
            xml.push(format!("<TimelessData{attributes}/>"));
        })?;
    }
    Ok(json!({ "changed": changed }))
}

fn seed(session: &mut Session, params: &Value) -> Result<Value> {
    session.tree_seeds()?;
    let kind = kind_of(session.game(), &params["jewelType"])?;
    let socket = whole(&params["socket"]).filter(|own| session.is_jewel_socket(*own)).ok_or_else(|| failed("params.socket is not a jewel socket"))?;
    let (first, last, step) = session.seed_range(kind)?;
    let seed = whole(&params["seed"]).filter(|seed| (first..=last).contains(seed) && seed % step == 0).ok_or_else(|| {
        let steps = if step > 1 { format!(" in steps of {step}") } else { String::new() };
        failed(format!("the seed of {} runs from {first} to {last}{steps}", kind.label))
    })?;
    session.checked_path(kind, socket)?;
    let extra = extra_lines(params);
    let range = session.in_range(kind, socket);
    let targets: Vec<NodeId> = range.iter().filter(|node| kind.is_abyss() || node.kind != NodeKind::Keystone).map(|node| node.id).collect();
    if targets.is_empty() {
        return Err(failed("no passives this jewel can change match the filter"));
    }
    let mut changes: BTreeMap<NodeId, Change> = session.changes(kind, socket, seed, &extra, &targets)?.into_iter().map(|own| (own.id, own)).collect();
    let label = kind.conqueror(number(&params["conqueror"]).unwrap_or(1.0) as usize);
    let keystone = label.split_once(" (").and_then(|(_, own)| own.strip_suffix(')'));
    let desecrated: Vec<&str> = session.tree_seeds()?.into_iter().flat_map(TreeSeeds::desecrated).map(|own| own.name).collect();
    let routes = session.routes();
    let nodes = range.iter().filter_map(|node| {
        let (is_keystone, taken) = (node.kind == NodeKind::Keystone, session.has(node.id));
        let small = !is_keystone && node.kind != NodeKind::Notable;
        let change = if is_keystone && !kind.is_abyss() {
            let becomes = keystone?;
            let prefix = format!("{}_keystone", kind.name);
            let own = session.timeless().passives().nodes.iter().find(|own| own.name == becomes && own.id.starts_with(&prefix));
            Change { id: node.id, name: node.name.clone(), becomes: becomes.into(), replaced: true, stats: own.map(|own| own.lines.clone()).unwrap_or_default() }
        } else {
            changes.remove(&node.id)?
        };
        (!small || kind.is_abyss() && taken).then(|| json!({
            "id": node.id, "name": node.name, "keystone": is_keystone, "small": small, "allocated": taken, "cost": session.cost_of(routes.as_ref(), node.id),
            "becomes": change.becomes, "replaced": change.replaced, "stats": change.stats, "desecrated": desecrated.contains(&change.becomes.as_str()),
        }))
    });
    Ok(json!({ "seed": seed, "jewelType": kind.id, "socket": socket, "nodes": nodes.collect::<Vec<_>>() }))
}

fn add_seed(session: &mut Session, params: &Value) -> Result<Value> {
    session.tree_seeds()?;
    let kind = kind_of(session.game(), &params["jewelType"])?;
    let seed = whole(&params["seed"]).ok_or_else(|| failed("params.seed is required"))?;
    let conqueror = number(&params["conqueror"]).unwrap_or(1.0) as usize;
    let socket = whole(&params["socket"]);
    let line = kind.seed_line(conqueror, seed);
    let known = whole(&params["itemId"]).filter(|id| session.build.items.contains_key(id));
    let mut same: Vec<u32> = session.build.items.values().filter(|item| item.all_mod_lines().any(|own| own.text.trim() == line)).map(|item| item.id).collect();
    same.sort_unstable();
    let known = known.or_else(|| same.first().copied());
    let id = known.unwrap_or_else(|| session.free_item_id());
    let added = known.is_none();
    let item = match session.build.items.get(&id) {
        Some(item) => item.clone(),
        None => {
            let weight = (number(&params["weight"]).unwrap_or(0.0) * 100.0 + 0.5).floor() / 100.0;
            let keystone = socket.filter(|own| session.is_jewel_socket(*own)).map_or_else(|| "Unknown".into(), |own| session.landmark(own));
            let title = format!("{} {seed}; {weight}; {keystone}", kind.label);
            redux_core::parse_item_text(id, &kind.item_text(session.game(), &title, conqueror, seed, &extra_lines(params)), Default::default())
        }
    };
    let name = crate::reads::jewels::names_of(&item).0;
    let allocated = socket.is_some_and(|own| session.has(own));
    let slot = socket.filter(|own| params["equip"] == true && allocated && session.is_jewel_socket(*own)).map(|own| format!("Jewel {own}"));
    let slot = slot.filter(|slot| session.fits(&item, slot));
    if added || slot.is_some() {
        session.edit(|own| {
            if added {
                own.build.items.insert(id, item);
                own.build.item_order.push(id);
            }
            if let Some(slot) = &slot {
                own.put(slot, id);
            }
            Ok(())
        })?;
    }
    Ok(json!({ "itemId": id, "name": name, "added": added, "socketed": slot.is_some(), "allocated": allocated }))
}

/// A search on the trade site for any of these seeds. This only builds the link.
fn trade_link(game: Game, params: &Value, kind: &Kind) -> Result<Value> {
    let conqueror = number(&params["conqueror"]).unwrap_or(1.0) as usize;
    let ids = if conqueror > 1 { kind.keystone_ids.get(conqueror - 2..conqueror - 1).unwrap_or_default() } else { kind.keystone_ids };
    let seeds = params["seeds"].as_array().map(Vec::as_slice).unwrap_or_default();
    let filters: Vec<Value> = seeds.iter().filter_map(whole).flat_map(|seed| ids.iter().map(move |id| json!({ "id": id, "value": { "min": seed, "max": seed } }))).collect();
    if filters.is_empty() {
        return Err(failed("params.seeds needs at least one seed"));
    }
    let mut stats = vec![json!({ "filters": filters, "type": "count", "value": { "min": 1 } })];
    if kind.name == "templar" {
        let chosen = params["devotion"].as_array().into_iter().flatten().filter_map(whole).filter_map(|own| DEVOTION_IDS.get(own.checked_sub(2)? as usize));
        let chosen: Vec<Value> = chosen.map(|id| json!({ "id": id })).collect();
        if !chosen.is_empty() {
            stats.push(json!({ "filters": chosen, "type": "and" }));
        }
    }
    let search = json!({ "status": { "option": params["status"].as_str().unwrap_or("securable") }, "stats": stats });
    let mut packed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::best());
    let packed = packed.write_all(search.to_string().as_bytes()).and_then(|()| packed.finish()).map_err(|why| failed(why.to_string()))?;
    let realm = params["realm"].as_str().unwrap_or("pc").to_lowercase();
    let site = match (game, realm.as_str()) {
        (Game::Poe2, _) => "https://pathofexile2.com/trade/search/poe2/".to_string(),
        (Game::Poe1, "pc") => "https://www.pathofexile.com/trade/search/".to_string(),
        (Game::Poe1, realm) => format!("https://www.pathofexile.com/trade/search/{realm}/"),
    };
    let league = params["league"].as_str().unwrap_or("Standard").bytes();
    let league: String = league.map(|own| if own.is_ascii_alphanumeric() { char::from(own).to_string() } else { format!("%{own:02X}") }).collect();
    Ok(json!({ "url": format!("{site}{league}/{}", URL_SAFE.encode(packed)), "seeds": seeds.len(), "jewelType": kind.id }))
}

fn trade_url(session: &mut Session, params: &Value) -> Result<Value> {
    session.tree_seeds()?;
    let last = session.timeless_search.as_ref().map_or(1, |own| own.kind.id);
    let wanted = if params["jewelType"].is_null() { json!(last) } else { params["jewelType"].clone() };
    trade_link(session.game(), params, kind_of(session.game(), &wanted)?)
}

fn reload(session: &mut Session, _: &Value) -> Result<Value> {
    session.timeless().look_again();
    session.hand_over()?;
    Ok(json!(true))
}
