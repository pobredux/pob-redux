//! The open build written as .build files of the game: one set, one file for each set, or one that levels.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use redux_calc::Refit;
use redux_core::{NodeId, NodeKind, Result};
use redux_items::bench::mod_text;
use redux_items::data::ItemData;
use redux_items::item::{flag, Item};
use redux_items::pattern::{find, gsub, gsub_with, is_match};
use serde_json::{json, Map, Value};

use super::import_items::{list, text_of};
use super::import_planner::{plain, ATTRIBUTES, SLOTS};
use super::{failed, number, Method, Session};
use crate::reads::{bare_title, granted_passives, planned_groups, ItemState, PlannedGroup};

pub(super) const METHODS: &[(&str, Method)] = &[("export_game_build", export_game_build)];

const DEFAULT_ATTACK: &str = "Default Attack";
const LAST_LEVEL: i64 = 100;
/// The weapon attacks that guide sites leave out while nothing supports them. A thrown spear is not one.
const BASIC_ATTACKS: [&str; 6] = ["SkillGemParry", "SkillGemShieldBlock", "SkillGemShrapnelTrap", "SkillGemBearMaul", "SkillGemWolfShred", "SkillGemRend"];

fn is_basic_attack(id: &str) -> bool {
    let name = id.rsplit('/').next().unwrap_or_default();
    BASIC_ATTACKS.contains(&name) || name.starts_with("SkillGemPlayerDefault") && name != "SkillGemPlayerDefaultSpearThrow"
}

fn bold(text: &str) -> String {
    format!("<b>{{{}}}", text.replace(['{', '}'], ""))
}

fn item_text(data: &ItemData, item: &Item, with_name: bool) -> String {
    let base = item.base_name.as_deref().unwrap_or(&item.name);
    if item.is_unique() && !with_name {
        return base.to_string();
    }
    let mut lines = if item.is_unique() { vec![bold(item.title.as_deref().unwrap_or(&item.name)), base.to_string()] } else { vec![bold(base)] };
    let shown = item.explicit_lines.iter().filter(|line| !line.is(flag::DISABLED));
    lines.extend(shown.filter_map(|line| {
        let mut line = line.clone();
        line.extra = None;
        Some(plain(&mod_text(data, &line, false)?))
    }));
    lines.join("\n")
}

fn cells(line: &str) -> Vec<String> {
    let own = line.trim();
    let own = own.strip_prefix('|').unwrap_or(own);
    own.strip_suffix('|').unwrap_or(own).split('|').map(|cell| cell.trim().to_string()).collect()
}

fn inline(line: &str) -> String {
    let own = gsub_with(line, "!?%[([^%]\n]*)%]%((https?://[^%s%)]+)%)", |found| {
        let (label, link) = (found.cap(0), found.cap(1));
        Some(if label.is_empty() { link.to_string() } else { format!("{label} ({link})") })
    });
    let own = gsub_with(&own, "%*%*([^%*%s].-)%*%*", |found| is_match(found.cap(0), "[^%*%s]$").then(|| found.cap(0).to_string()));
    gsub(&own, "`([^`]+)`", "%1").into_owned()
}

/// Notes are markdown, and the game shows a description as it is written.
fn description(notes: &str) -> String {
    let text = plain(notes);
    let lines: Vec<&str> = text.split('\n').collect();
    let is_rule = |line: Option<&&str>| line.is_some_and(|line| line.contains('|') && line.contains('-') && !is_match(line, "[^%s|:%-]"));
    let row = |line: &str| inline(&cells(line).join(" | "));
    let (mut out, mut in_code, mut at) = (Vec::new(), false, 0);
    while let Some(line) = lines.get(at) {
        at += 1;
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            out.push(line.to_string());
            continue;
        }
        let title = find(line, "^(#+)%s+(.-)%s*$").filter(|own| own.cap(0).len() <= 6);
        if let Some(title) = title {
            out.push(inline(&gsub(title.cap(1), "%s+#+$", "")));
        } else if line.contains('|') && is_rule(lines.get(at)) && lines.get(at).is_some_and(|rule| cells(line).len() == cells(rule).len()) {
            out.push(row(line));
            at += 1;
            while let Some(next) = lines.get(at).filter(|own| own.contains('|')) {
                out.push(row(next));
                at += 1;
            }
        } else if is_match(line, "^[%s%*%-_]*$") {
            out.push(line.to_string());
        } else {
            let point = find(line, "^(%s*)[%*%+]%s+(.*)$").map(|own| format!("{}- {}", own.cap(0), own.cap(1)));
            out.push(inline(&point.unwrap_or_else(|| line.to_string())));
        }
    }
    out.join("\n")
}

struct Skill {
    id: String,
    supports: Vec<String>,
    granted: bool,
}

/// The skills of a group. A gem that holds others is the skill, and what it holds are its supports.
fn skills_of(group: &PlannedGroup, source: Option<&str>) -> Vec<Skill> {
    let is_default = source == Some(DEFAULT_ATTACK);
    let mut out = Vec::new();
    let mut add = |main: usize, with_skills: bool| {
        let id = &group.gems[main].id;
        let supports: Vec<String> = group.gems.iter().enumerate().filter(|(at, gem)| *at != main && (gem.support || with_skills)).map(|(_, gem)| gem.id.clone()).collect();
        let is_bare = supports.is_empty();
        let is_basic = is_basic_attack(id);
        if is_bare && is_default && is_basic {
            return;
        }
        out.push(Skill { id: id.clone(), supports, granted: source.is_some() });
        // The thrown spear of a weapon also stands alone beside its supported group.
        if !is_bare && is_default && !is_basic {
            out.push(Skill { id: id.clone(), supports: Vec::new(), granted: true });
        }
    };
    if let Some(meta) = group.gems.iter().position(|gem| gem.meta && !gem.support) {
        add(meta, true);
    } else {
        group.gems.iter().enumerate().filter(|(_, gem)| !gem.support).for_each(|(at, _)| add(at, false));
    }
    out
}

#[derive(Clone, Copy)]
struct Span {
    from: i64,
    to: i64,
    set: i64,
    order: usize,
}

struct Spans {
    id: Option<String>,
    all: Vec<Span>,
}

struct Passive {
    node: NodeId,
    entry: Value,
}

struct Skilled {
    key: String,
    entry: Value,
}

struct Snapshot {
    name: String,
    ascendancy: Option<String>,
    passives: Vec<Passive>,
    skills: Vec<Skilled>,
    gear: Vec<Value>,
    needed_level: i64,
    spans: Option<BTreeMap<NodeId, Spans>>,
    from: Option<i64>,
    level: i64,
}

impl Snapshot {
    fn last_span(&self, node: NodeId) -> Option<Span> {
        self.spans.as_ref()?.get(&node)?.all.last().copied()
    }

    /// The passives in the order of the path, with the levels each is held at.
    fn levelled(&self) -> Vec<Value> {
        let Some(spans) = &self.spans else { return self.passives.iter().map(|own| own.entry.clone()).collect() };
        let mut out: Vec<(usize, Value)> = Vec::new();
        for own in &self.passives {
            let mut entry = own.entry.clone();
            let last = self.last_span(own.node).filter(|last| last.to == LAST_LEVEL);
            if let Some(last) = last {
                entry["level_interval"] = json!([last.from, LAST_LEVEL]);
            }
            out.push((last.map_or(0, |last| last.order), entry));
        }
        for own in spans.values() {
            let Some(id) = &own.id else { continue };
            for span in own.all.iter().filter(|span| span.to < LAST_LEVEL) {
                let mut entry = json!({ "id": id, "level_interval": [span.from, span.to] });
                if span.set > 0 {
                    entry["weapon_set"] = span.set.into();
                }
                out.push((span.order, entry));
            }
        }
        out.sort_by(|a, b| (a.0, a.1["id"].as_str()).cmp(&(b.0, b.1["id"].as_str())));
        out.into_iter().map(|(_, entry)| entry).collect()
    }
}

struct Words {
    author: Option<String>,
    link: Option<String>,
    description: Option<String>,
}

fn given(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|own| !own.is_empty()).map(str::to_string)
}

impl Words {
    fn file(&self, name: &str, ascendancy: &Option<String>, passives: Vec<Value>, skills: Vec<Value>, gear: Vec<Value>) -> Value {
        let mut out = Map::new();
        out.insert("name".into(), name.into());
        for (key, own) in [("author", &self.author), ("link", &self.link), ("description", &self.description), ("ascendancy", ascendancy)] {
            if let Some(own) = own {
                out.insert(key.into(), own.as_str().into());
            }
        }
        for (key, own) in [("passives", passives), ("skills", skills), ("inventory_slots", gear)] {
            out.insert(key.into(), own.into());
        }
        out.into()
    }

    fn single(&self, name: &str, own: &Snapshot) -> Value {
        self.file(name, &own.ascendancy, own.levelled(), own.skills.iter().map(|own| own.entry.clone()).collect(), own.gear.clone())
    }
}

fn answer(files: &[Value], unknown: BTreeSet<String>, dropped: &[String]) -> Value {
    let count = |file: &Value, name: &str| list(file, name).len();
    let row = |file: &Value| {
        json!({ "name": file["name"], "json": file.to_string(), "passives": count(file, "passives"), "skills": count(file, "skills"), "gear": count(file, "inventory_slots") })
    };
    json!({ "files": files.iter().map(row).collect::<Vec<_>>(), "unknownGems": unknown, "droppedRows": dropped })
}

/// One entry for each unbroken run of stages that a key appears in, as `(key, first stage, last stage, entry)`.
fn runs<'s>(stages: &'s [Snapshot], entries: impl Fn(&'s Snapshot) -> Vec<(String, &'s Value)>) -> Vec<(String, usize, usize, Value)> {
    let mut order: Vec<String> = Vec::new();
    let mut held: HashMap<String, BTreeMap<usize, &Value>> = HashMap::new();
    for (at, stage) in stages.iter().enumerate() {
        for (key, entry) in entries(stage) {
            let own = held.entry(key.clone()).or_insert_with(|| {
                order.push(key);
                BTreeMap::new()
            });
            own.insert(at, entry);
        }
    }
    let mut out = Vec::new();
    for key in order {
        let own = &held[&key];
        let mut first = None;
        for (&at, entry) in own {
            let start = *first.get_or_insert(at);
            if !own.contains_key(&(at + 1)) {
                out.push((key.clone(), start, at, (*entry).clone()));
                first = None;
            }
        }
    }
    out
}

fn levels_of(stages: &[Snapshot], first: usize, last: usize) -> [i64; 2] {
    let end = stages.get(last + 1).map_or(LAST_LEVEL, |next| stages[last].level.max(next.level - 1));
    [stages[first].level, end]
}

fn levelling_file(words: &Words, name: &str, stages: &[Snapshot]) -> Value {
    let passives = runs(stages, |stage| stage.passives.iter().map(|own| (format!("{}|{}|{}", own.entry["id"], own.entry["weapon_set"], ""), &own.entry)).collect());
    let node_of = |stage: &Snapshot, entry: &Value| stage.passives.iter().find(|own| own.entry["id"] == entry["id"] && own.entry["weapon_set"] == entry["weapon_set"]).map(|own| own.node);
    let passives = passives.into_iter().map(|(_, first, last, mut entry)| {
        let [mut from, to] = levels_of(stages, first, last);
        if let Some(span) = node_of(&stages[last], &entry).and_then(|node| stages[first].last_span(node)) {
            from = from.max(span.from.min(to));
        }
        entry["level_interval"] = json!([from, to]);
        entry
    });
    let skills = runs(stages, |stage| stage.skills.iter().map(|own| (own.key.clone(), &own.entry)).collect());
    let skills = skills.into_iter().map(|(key, first, last, mut entry)| {
        entry["level_interval"] = json!(levels_of(stages, first, last));
        let of_skill = |stage: &Snapshot| stage.skills.iter().position(|own| own.key == key);
        let supports = runs(&stages[first..=last], |stage| {
            let own = of_skill(stage).map_or(&[][..], |at| list(&stage.skills[at].entry, "support_skills"));
            own.iter().map(|own| (text_of(&own["id"]), own)).collect()
        });
        let supports: Vec<Value> = supports.into_iter().map(|(_, from, to, mut own)| {
            own["level_interval"] = json!(levels_of(stages, first + from, first + to));
            own
        }).collect();
        if let Some(own) = entry.as_object_mut() {
            own.remove("support_skills");
        }
        if !supports.is_empty() {
            entry["support_skills"] = supports.into();
        }
        entry
    });
    let gear_key = |own: &Value| {
        let text = own["unique_name"].as_str().or(own["additional_text"].as_str()).unwrap_or_default();
        format!("{}|{}|{text}", own["inventory_id"], own["slot_x"])
    };
    let gear = runs(stages, |stage| stage.gear.iter().map(|own| (gear_key(own), own)).collect());
    let gear = gear.into_iter().map(|(_, first, last, mut entry)| {
        entry["level_interval"] = json!(levels_of(stages, first, last));
        entry
    });
    let ascendancy = stages.last().and_then(|stage| stage.ascendancy.clone());
    words.file(name, &ascendancy, passives.collect(), skills.collect(), gear.collect())
}

/// The set a caller means. Its title wins over an id that may be out of date.
fn resolve<'s>(sets: &'s [Value], wanted: &Value) -> Option<&'s Value> {
    if !wanted.is_object() {
        return None;
    }
    let id = number(&wanted["id"]);
    let hit = sets.iter().find(|own| id.is_some() && own["id"].as_f64() == id);
    let Some(title) = wanted["title"].as_str() else { return hit };
    if let Some(own) = hit.filter(|own| own["title"] == title).or_else(|| sets.iter().find(|own| own["title"] == title)) {
        return Some(own);
    }
    let is_near = |own: &&Value| bare_title(own["title"].as_str().unwrap_or_default()) == bare_title(title);
    hit.filter(is_near).or_else(|| sets.iter().find(is_near)).or(hit)
}

type OpenSpan = (i64, Option<i64>, i64, usize);

impl Session {
    fn planner_spans(&self) -> Result<Option<BTreeMap<NodeId, Spans>>> {
        let path = self.answer("get_levelling_path")?["path"].take();
        let steps = list(&path, "steps");
        if steps.is_empty() {
            return Ok(None);
        }
        let mut open: BTreeMap<NodeId, Vec<OpenSpan>> = BTreeMap::new();
        for (at, step) in steps.iter().enumerate() {
            let Some(id) = step["id"].as_u64().and_then(|id| NodeId::try_from(id).ok()) else { continue };
            let level = step["level"].as_i64().unwrap_or(1);
            let own = open.entry(id).or_default();
            if let Some(last) = own.last_mut().filter(|last| last.1.is_none()) {
                last.1 = Some(level - 1);
            }
            if step["remove"] != true {
                own.push((level, None, step["set"].as_i64().unwrap_or(0), at + 1));
            }
        }
        let closed = |(from, to, set, order): OpenSpan| Span { from, to: to.unwrap_or(LAST_LEVEL), set, order };
        let kept = |(id, all): (NodeId, Vec<_>)| (id, Spans { id: self.game_id_of(id), all: all.into_iter().map(closed).filter(|span| span.to >= span.from).collect() });
        Ok(Some(open.into_iter().map(kept).collect()))
    }

    /// The game's id of a passive. Trees before 0.4 carry none, and a passive keeps its number across versions.
    fn game_id_of(&self, id: NodeId) -> Option<String> {
        let own = |tree: &redux_core::PassiveTree| tree.node_by_id(id)?.string_id.clone();
        own(self.tree()).or_else(|| own(self.engine.tree_of_version(self.engine.latest_tree_version())))
    }

    fn planner_passives(&self, state: &ItemState, data: &ItemData) -> Result<Vec<Passive>> {
        let (spec, tree) = (self.spec()?, self.tree());
        let granted = granted_passives(&self.engine, &self.build)?;
        let all: BTreeSet<NodeId> = spec.allocated.iter().copied().chain(granted.iter().copied()).collect();
        let mut out = Vec::new();
        for id in all {
            let Some((node, own)) = tree.node_by_id(id).zip(self.game_id_of(id)) else { continue };
            // A socket that a jewel adds is not listed by guide sites.
            let is_added = granted.contains(&id) && node.kind == NodeKind::Socket && !own.starts_with("DeliriumAnoint");
            if node.kind == NodeKind::ClassStart || is_added {
                continue;
            }
            let mut entry = json!({ "id": own });
            if let Some(set) = spec.weapon_set_nodes.iter().position(|set| set.contains(&id)).filter(|_| spec.allocated.contains(&id)) {
                entry["weapon_set"] = (set + 1).into();
            }
            let chosen = spec.attribute_overrides.get(&id).and_then(|own| ATTRIBUTES.iter().find(|(_, choice)| choice == own));
            let mut told: Vec<String> = chosen.map(|(name, _)| bold(name)).into_iter().collect();
            let jewel = spec.jewel_sockets.get(&id).and_then(|item| state.bench.items.get(&i64::from(*item)));
            told.extend(jewel.map(|jewel| item_text(data, jewel, true)));
            if !told.is_empty() {
                entry["additional_text"] = told.join("\n").into();
            }
            out.push(Passive { node: id, entry });
        }
        let key = |own: &Passive| (text_of(&own.entry["id"]), own.entry["weapon_set"].as_u64().unwrap_or(0));
        out.sort_by_cached_key(key);
        Ok(out)
    }

    fn planner_skills(&self, unknown: &mut BTreeSet<String>) -> Result<Vec<Skilled>> {
        let mut all = Vec::new();
        for (own, group) in planned_groups(&self.engine, &self.build)?.into_iter().zip(&self.skill_set()?.groups) {
            let source = group.source.as_deref();
            let is_known = source.is_none_or(|own| own.starts_with("Tree:") || own.starts_with("Item:") || own == DEFAULT_ATTACK);
            if group.enabled && is_known {
                all.extend(skills_of(&own, source));
                unknown.extend(own.unknown);
            }
        }
        let socketed: HashSet<String> = all.iter().filter(|own| !own.granted).map(|own| own.id.clone()).collect();
        let mut times: HashMap<String, usize> = HashMap::new();
        // A skill that an item grants is listed only once when it is also socketed.
        all.retain(|own| !(own.granted && own.supports.is_empty() && socketed.contains(&own.id)));
        let entry = |own: Skill| {
            let time = times.entry(own.id.clone()).or_default();
            *time += 1;
            let key = format!("{}#{time}", own.id);
            let mut entry = json!({ "id": own.id });
            if !own.supports.is_empty() {
                entry["support_skills"] = own.supports.iter().map(|id| json!({ "id": id })).collect();
            }
            Skilled { key, entry }
        };
        Ok(all.into_iter().map(entry).collect())
    }

    fn planner_gear(&self, state: &ItemState, data: &ItemData) -> Vec<Value> {
        let place_of = |name: &str| {
            let numbered = |kind: &str| name.strip_prefix(kind)?.parse::<u64>().ok()?.checked_sub(1);
            let known = SLOTS.iter().find(|(_, slot)| *slot == name).map(|(id, _)| (*id, 0));
            known.or_else(|| Some(("Flask1", numbered("Flask ")?))).or_else(|| Some(("Charm1", numbered("Charm ")?)))
        };
        let mut out = Vec::new();
        for slot in state.bench.slots.iter().filter(|slot| slot.node_id.is_none() && !slot.inactive && (slot.weapon_set.is_some() || slot.shown)) {
            let Some(((id, column), item)) = place_of(&slot.name).zip(state.bench.items.get(&slot.item)) else { continue };
            let mut entry = json!({ "inventory_id": id, "slot_x": column, "slot_y": 0, "additional_text": item_text(data, item, false) });
            if item.is_unique() {
                entry["unique_name"] = item.title.as_deref().unwrap_or(&item.name).into();
            }
            out.push(entry);
        }
        out.sort_by_cached_key(|own| (text_of(&own["inventory_id"]), own["slot_x"].as_u64()));
        out
    }

    fn planner_snapshot(&self, name: &str, with_levels: bool, unknown: &mut BTreeSet<String>) -> Result<Snapshot> {
        let data = self.engine.words().items(self.game())?;
        let state = ItemState::of(&self.engine, &self.known())?;
        let spec = self.spec()?;
        let class = self.tree().classes.iter().find(|class| class.id == spec.class_id);
        let ascendancy = class.and_then(|class| class.ascendancies.iter().find(|own| own.id == spec.ascend_class_id && own.id > 0));
        Ok(Snapshot {
            name: name.into(),
            // The game's own files carry the internal id, such as "Warrior1".
            ascendancy: ascendancy.map(|own| own.internal_id.clone().unwrap_or_else(|| own.name.clone())),
            passives: self.planner_passives(&state, data)?,
            skills: self.planner_skills(unknown)?,
            gear: self.planner_gear(&state, data),
            needed_level: self.progress(self.extra_points()).1.into(),
            spans: if with_levels { self.planner_spans()? } else { None },
            from: self.skill_set()?.stage_level.filter(|_| with_levels).map(i64::from),
            level: 1,
        })
    }

    /// Opens each row of sets in turn, and then puts the build back as it was.
    fn planner_stages(&mut self, rows: &[(String, [u32; 3])], with_levels: bool, unknown: &mut BTreeSet<String>) -> Result<Vec<Snapshot>> {
        let (was, companion, refit) = (self.build.clone(), self.companion.clone(), self.refit);
        let mut out = Vec::new();
        let mut visit = |own: &mut Self| -> Result<()> {
            for (name, [tree, items, skills]) in rows {
                let before = own.build.clone();
                (own.build.active_spec, own.build.active_item_set, own.build.active_skill_set) = (*tree as usize, *items, *skills);
                own.refit = Refit::InUse;
                own.follow_from(&before);
                own.hand_over()?;
                out.push(own.planner_snapshot(name, with_levels, unknown)?);
            }
            Ok(())
        };
        let visited = visit(self);
        (self.build, self.companion, self.refit) = (was, companion, refit);
        self.hand_over()?;
        visited.map(|()| out)
    }
}

fn export_game_build(session: &mut Session, params: &Value) -> Result<Value> {
    let mode = if params["mode"].is_null() { "current" } else { params["mode"].as_str().unwrap_or_default() };
    if !["current", "each", "levelling"].contains(&mode) {
        return Err(failed("mode must be current, each or levelling"));
    }
    let with_levels = params["levels"] == true;
    let from_notes = || {
        let notes = session.answer("get_notes").ok()?;
        given(&description(notes["text"].as_str().unwrap_or_default()).into())
    };
    let told = given(&params["description"]).or_else(|| if params["notes"] == true { from_notes() } else { None });
    let words = Words { author: given(&params["author"]), link: given(&params["link"]), description: told };
    let name = if session.name.is_empty() { "PoB Redux build".to_string() } else { session.name.clone() };
    let mut unknown = BTreeSet::new();
    if mode == "current" {
        let own = session.planner_snapshot(&name, with_levels, &mut unknown)?;
        return Ok(answer(&[words.single(&name, &own)], unknown, &[]));
    }
    let sets = session.answer("planner_variants")?;
    let wanted = if params["rows"].is_array() { list(params, "rows") } else { list(&sets, "rows") };
    let (mut rows, mut dropped, mut used) = (Vec::new(), Vec::new(), HashSet::new());
    for row in wanted {
        let own = [("trees", "tree"), ("itemSets", "items"), ("skillSets", "skills")].map(|(all, one)| resolve(list(&sets, all), &row[one]));
        let title = own[0].and_then(|tree| tree["title"].as_str()).map(bare_title);
        let base = given(&row["name"]).or(title).unwrap_or_else(|| "Default".into());
        let ids = own.map(|own| own.and_then(|own| own["id"].as_u64()).and_then(|id| u32::try_from(id).ok()));
        let [Some(tree), Some(items), Some(skills)] = ids else {
            dropped.push(base);
            continue;
        };
        let mut unique = base.clone();
        for number in 2.. {
            if used.insert(unique.clone()) {
                break;
            }
            unique = format!("{base} {number}");
        }
        rows.push((unique, [tree, items, skills]));
    }
    if rows.is_empty() {
        let own = session.planner_snapshot(&name, with_levels, &mut unknown)?;
        return Ok(answer(&[words.single(&name, &own)], unknown, &dropped));
    }
    let mut stages = session.planner_stages(&rows, with_levels, &mut unknown)?;
    if let [own] = &stages[..] {
        return Ok(answer(&[words.single(&name, own)], unknown, &dropped));
    }
    if mode == "each" {
        let files: Vec<Value> = stages.iter().map(|own| words.single(&format!("{name} - {}", own.name), own)).collect();
        return Ok(answer(&files, unknown, &dropped));
    }
    // Rows for the endgame often spend the same points, so each stage stays above the one before.
    let mut before = 0;
    for stage in stages.iter_mut().skip(1) {
        before = if before == 0 { 1 } else { before };
        stage.level = stage.from.unwrap_or(stage.needed_level).max(before + 1).min(LAST_LEVEL);
        before = stage.level;
    }
    Ok(answer(&[levelling_file(&words, &name, &stages)], unknown, &dropped))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notes_lose_their_markdown() {
        let notes = "## Boss **setup** ##\n* [Guide](https://example.com/a)\n\n| Slot | Item |\n|---|---|\n| Helmet | `Crown` |\n```\n* code\n```\n---";
        assert_eq!(description(notes), "Boss setup\n- Guide (https://example.com/a)\n\nSlot | Item\nHelmet | Crown\n* code\n---");
    }

    #[test]
    fn a_title_wins_over_an_old_id() {
        let sets = [json!({ "id": 1, "title": "Maps {1}" }), json!({ "id": 2, "title": "Boss" })];
        let id = |wanted: Value| resolve(&sets, &wanted).map(|own| own["id"].clone());
        assert_eq!(id(json!({ "id": 1, "title": "Boss" })), Some(json!(2)));
        assert_eq!(id(json!({ "id": 9, "title": "Maps" })), Some(json!(1)));
        assert_eq!(id(json!({ "id": 9 })), None);
    }

    #[test]
    fn a_plain_weapon_attack_is_left_out() {
        let gem = |id: &str, support: bool, meta: bool| crate::reads::PlannedGem { id: id.into(), support, meta };
        let own = |gems| PlannedGroup { gems, unknown: Vec::new() };
        assert!(skills_of(&own(vec![gem("Metadata/Items/Gem/SkillGemPlayerDefaultBow", false, false)]), Some(DEFAULT_ATTACK)).is_empty());
        let thrown = own(vec![gem("Metadata/Items/Gem/SkillGemPlayerDefaultSpearThrow", false, false), gem("a", true, false)]);
        assert_eq!(skills_of(&thrown, Some(DEFAULT_ATTACK)).len(), 2);
        let meta = own(vec![gem("one", false, false), gem("holder", false, true)]);
        assert_eq!(skills_of(&meta, None).iter().map(|own| own.supports.clone()).collect::<Vec<_>>(), [vec!["one".to_string()]]);
    }
}
