//! Builds held beside the open one to compare it with. Each is a session of its own on the same game data.

use redux_calc::Refit;
use redux_core::{share_code, ConfigValue, Game, PassiveSpec, Result};
use redux_items::bench::{answer_beside, Change};
use serde_json::{json, Value};

use super::tree::TreeHistory;
use super::{failed, place, whole, Method, Session};
use crate::reads::compare::{self, Side};
use crate::reads::ItemState;

pub(super) const METHODS: &[(&str, Method)] = &[
    ("compare_list", |s, _| s.compared()),
    ("compare_add", |s, p| {
        let entry = s.beside(p)?;
        s.compares.list.push(entry);
        s.compares.active = s.compares.list.len();
        s.compared()
    }),
    ("compare_select", |s, p| {
        s.compares.active = s.compares.known(p)?;
        s.compared()
    }),
    ("compare_remove", |s, p| {
        let index = if whole(&p["index"]).is_some() { s.compares.known(p)? } else { s.compares.known(&json!({ "index": s.compares.active }))? };
        s.compares.list.remove(index - 1);
        s.compares.active = s.compares.active.min(s.compares.list.len());
        s.compared()
    }),
    ("compare_clear", |s, _| {
        s.compares = Compares::default();
        s.compared()
    }),
    ("compare_summary", |s, p| s.both("compare_summary", p)),
    ("compare_loadouts", |s, p| s.both("compare_loadouts", p)),
    ("compare_config", |s, p| s.both("compare_config", p)),
    ("compare_items", |s, p| s.both("compare_items", p)),
    ("compare_item_text", |s, p| s.both("compare_item_text", p)),
    ("compare_skills", |s, p| s.both("compare_skills", p)),
    ("compare_tree", |s, p| s.both("compare_tree", p)),
    ("compare_set_loadout", |s, p| {
        s.compares.open()?.session.open_loadout(p)?;
        s.both("compare_loadouts", p)
    }),
    ("compare_report", |s, p| {
        compare::check_sections(p)?;
        s.with_source(p, |own| own.both("compare_report", p))
    }),
    ("compare_copy_config", |s, _| Ok(json!({ "changed": s.copy_options()? }))),
    ("copy_config", |s, p| {
        s.with_source(p, |own| {
            let rows = own.both("compare_config", &Value::Null)?;
            let plain = |row: &Value| crate::reads::without_colours(row["label"].as_str().unwrap_or_default());
            let changes = rows["rows"].as_array().into_iter().flatten().map(|row| json!({ "var": row["var"], "label": plain(row), "from": row["mine"], "to": row["theirs"] }));
            let changes: Vec<Value> = changes.collect();
            own.copy_options()?;
            Ok(json!({ "changes": changes }))
        })
    }),
    ("compare_copy_item", copy_item),
    ("compare_copy_tree", copy_tree),
];

struct Entry {
    label: String,
    session: Box<Session>,
}

#[derive(Default)]
pub(super) struct Compares {
    list: Vec<Entry>,
    /// Counted from 1. None is 0.
    active: usize,
}

impl Compares {
    fn known(&self, params: &Value) -> Result<usize> {
        let index = &params["index"];
        place(index, self.list.len()).map(|at| at + 1).ok_or_else(|| failed(format!("no comparison build at {}", whole(index).unwrap_or(0))))
    }

    fn current(&self) -> Result<&Entry> {
        let entry = self.active.checked_sub(1).and_then(|at| self.list.get(at));
        entry.ok_or_else(|| failed("no comparison build is loaded; call compare_add first"))
    }

    fn open(&mut self) -> Result<&mut Entry> {
        let entry = self.active.checked_sub(1).and_then(|at| self.list.get_mut(at));
        entry.ok_or_else(|| failed("no comparison build is loaded; call compare_add first"))
    }
}

fn source_of(params: &Value) -> Result<String> {
    let given = |name: &str| params[name].as_str().filter(|text| !text.is_empty());
    match (given("xml"), given("code"), given("path")) {
        (Some(xml), ..) => Ok(xml.into()),
        (_, Some(code), _) => share_code::decode(code),
        (.., Some(path)) => std::fs::read_to_string(path).map_err(|_| failed(format!("could not read {path}"))),
        _ => Err(failed("params.xml, params.code or params.path is required")),
    }
}

impl Session {
    fn compared(&self) -> Result<Value> {
        let rows = self.compares.list.iter().zip(1..).map(|(entry, index)| {
            let known = entry.session.known();
            let mut row = entry.side(&known).meta()?;
            row["index"] = json!(index);
            row["active"] = json!(index == self.compares.active);
            Ok(row)
        });
        Ok(json!({ "entries": rows.collect::<Result<Vec<_>>>()?, "active": self.compares.active }))
    }

    fn beside(&self, params: &Value) -> Result<Entry> {
        let xml = source_of(params)?;
        let (root, name) = match self.game() {
            Game::Poe1 => ("<PathOfBuilding", "Path of Exile 1"),
            Game::Poe2 => ("<PathOfBuilding2", "Path of Exile 2"),
        };
        if !xml.match_indices(root).any(|(at, _)| xml[at + root.len()..].starts_with(|next: char| next == '>' || next.is_ascii_whitespace())) {
            return Err(failed(format!("that build is not a {name} build")));
        }
        let label = params["label"].as_str().unwrap_or("Comparison").to_string();
        let mut session = Self::blank(self.engine.beside());
        session.open_alone(&xml, &label).map_err(|e| failed(format!("could not load that build for comparison: {e}")))?;
        Ok(Entry { label, session: Box::new(session) })
    }

    /// Runs with the build of `params`, or with the one of the Compare tab, which stays as it is.
    fn with_source(&mut self, params: &Value, run: impl FnOnce(&mut Self) -> Result<Value>) -> Result<Value> {
        let picks = ["tree", "itemSet", "skillSet", "mainGroup"];
        if params["xml"].is_null() && params["code"].is_null() {
            self.compares.current().map_err(|_| failed("no build is open in the Compare tab; pass a source"))?;
            if picks.iter().any(|name| !params[*name].is_null()) {
                return Err(failed("tree, item_set, skill_set and main_group need a source; the Compare tab's build keeps the sets picked there"));
            }
            return run(self);
        }
        let mut entry = self.beside(&json!({ "xml": params["xml"], "code": params["code"], "label": params["label"] }))?;
        let sets = json!({ "spec": params["tree"], "itemSet": params["itemSet"], "skillSet": params["skillSet"] });
        entry.session.open_loadout(&sets)?;
        entry.session.open_loadout(&json!({ "socketGroup": params["mainGroup"] }))?;
        let kept = std::mem::replace(&mut self.compares, Compares { list: vec![entry], active: 1 });
        let answer = run(self);
        self.compares = kept;
        answer
    }

    /// Opens sets of a comparison build, each on its own.
    fn open_loadout(&mut self, params: &Value) -> Result<()> {
        let unknown = |what: &str, value: &Value| failed(format!("that build has no {what} {}", value.as_str().map_or_else(|| value.to_string(), str::to_string)));
        let asked = |name: &str| Some(&params[name]).filter(|value| !value.is_null());
        let pick = |name: &str, what: &str, is_known: &dyn Fn(u32) -> bool| match asked(name) {
            Some(value) => whole(value).filter(|id| is_known(*id)).map(Some).ok_or_else(|| unknown(what, value)),
            None => Ok(None),
        };
        let build = &self.build;
        let spec = pick("spec", "tree", &|index| (1..=build.specs.len()).contains(&(index as usize)))?;
        let items = pick("itemSet", "item set", &|id| build.item_sets.iter().any(|set| set.id == id))?;
        let skills = pick("skillSet", "skill set", &|id| build.skill_sets.iter().any(|set| set.id == id))?;
        let of_set = |set: &redux_core::SkillSet| set.id == skills.unwrap_or(build.active_skill_set);
        let groups = build.skill_sets.iter().find(|set| of_set(set)).map_or(0, |set| set.groups.len());
        let group = pick("socketGroup", "socket group", &|index| (1..=groups).contains(&(index as usize)))?;
        if [spec, items, skills, group].iter().all(Option::is_none) {
            return Ok(());
        }
        self.edit(|own| {
            own.build.active_spec = spec.map_or(own.build.active_spec, |index| index as usize);
            own.build.active_item_set = items.unwrap_or(own.build.active_item_set);
            own.build.active_skill_set = skills.unwrap_or(own.build.active_skill_set);
            if let Some(group) = group {
                own.set_main_group(group as usize - 1);
            }
            Ok(())
        })?;
        self.undo.clear();
        Ok(())
    }

    fn both(&self, method: &str, params: &Value) -> Result<Value> {
        self.sides(|mine, theirs| compare::answer(mine, theirs, method, params).unwrap_or_else(|| Err(super::not_native(method))))
    }

    fn sides<T>(&self, run: impl FnOnce(&Side, &Side) -> Result<T>) -> Result<T> {
        let entry = self.compares.current()?;
        let (known, theirs) = (self.known(), entry.session.known());
        let label = if self.name.is_empty() { "This build" } else { &self.name };
        run(&Side { engine: &self.engine, session: &known, build: &self.build, label }, &entry.side(&theirs))
    }

    fn copy_options(&mut self) -> Result<usize> {
        let changes = self.sides(compare::config_to_copy)?;
        if changes.is_empty() {
            return Ok(0);
        }
        let count = changes.len();
        self.edit(|own| {
            for (name, value) in changes {
                let god = value.as_ref().and_then(Value::as_str).unwrap_or("None").to_string();
                match name.as_str() {
                    "pantheonMajorGod" => own.build.pantheon_major = Some(god),
                    "pantheonMinorGod" => own.build.pantheon_minor = Some(god),
                    _ => {}
                }
                let value = match value {
                    Some(Value::Bool(on)) => Some(ConfigValue::Bool(on)),
                    Some(Value::Number(n)) => n.as_f64().map(ConfigValue::Number),
                    Some(Value::String(text)) => Some(ConfigValue::String(text)),
                    _ => None,
                };
                let inputs = &mut own.config_set_mut()?.inputs;
                match value {
                    Some(value) => inputs.insert(name, value),
                    None => inputs.remove(&name),
                };
            }
            Ok(())
        })?;
        Ok(count)
    }
}

impl Entry {
    fn side<'a>(&'a self, known: &'a crate::reads::Session) -> Side<'a> {
        Side { engine: &self.session.engine, session: known, build: &self.session.build, label: &self.label }
    }
}

fn copy_item(session: &mut Session, params: &Value) -> Result<Value> {
    let entry = session.compares.current()?;
    let data = session.engine.words().items(session.game())?;
    let (own, theirs) = (ItemState::of(&session.engine, &session.known())?, ItemState::of(&entry.session.engine, &entry.session.known())?);
    let answer = answer_beside(data, &own.bench, Some(&theirs.bench), "compare_copy_item", params).ok_or_else(|| super::not_native("compare_copy_item"))?.map_err(failed)?;
    if let Change::Equip { item, slot } = answer.change {
        session.keep_item(super::items::saved(&item, data)?, Some(slot), Refit::Every)?;
    }
    Ok(answer.value)
}

/// A copied tree is what a link to it says: passives and masteries, without jewels, weapon sets and attribute choices.
fn copy_tree(session: &mut Session, _: &Value) -> Result<Value> {
    let entry = session.compares.current()?;
    let from = entry.session.spec()?;
    let linked = PassiveSpec::decode_poe1_url(&from.encode_poe1_url_payload())?;
    let title = format!("{} tree", entry.label);
    let version = from.tree_version.clone().or_else(|| session.spec().ok()?.tree_version.clone());
    let mut spec = PassiveSpec { title: Some(title), tree_version: version, ..linked };
    let tree = session.engine.tree_for_spec(&spec);
    super::tree_version::settle_starts(&mut spec, tree);
    if session.game() == Game::Poe2 {
        super::tree_version::name_class_ids(&mut spec, tree);
    } else {
        spec.unread.attrs.push(("clusterHashFormatVersion".into(), "2".into()));
    }
    session.edit(|own| {
        own.trees.push(TreeHistory::new(&spec));
        own.build.specs.push(spec);
        own.build.active_spec = own.build.specs.len();
        let tree = own.engine.tree_for_build(&own.build);
        redux_calc::drop_orphans(&mut own.build, tree, Some(own.engine.bases()));
        Ok(())
    })?;
    session.trees.pop();
    let last = session.build.specs.last().map(TreeHistory::new);
    session.trees.extend(last);
    let title = session.build.specs.last().and_then(|spec| spec.title.as_deref());
    Ok(json!({ "ok": true, "index": session.build.specs.len(), "title": title }))
}
