use redux_core::{ConfigSet, ConfigValue, Game, PassiveSpec, Result, SkillSet};
use rustc_hash::FxHashMap;
use serde_json::{json, Map, Value};

use super::gear::MAINS;
use super::tree::TreeHistory;
use super::{failed, or_null, place, whole, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("list_specs", |s, _| Ok(s.specs())),
    ("select_spec", |s, p| {
        let index = place(&p["index"], s.build.specs.len()).ok_or_else(|| failed("unknown spec index"))?;
        s.edit(|own| {
            own.open_tree(index);
            own.follow(None);
            Ok(())
        })?;
        Ok(s.specs())
    }),
    ("create_spec", |s, p| s.new_tree(p, "new", "New Tree".into())),
    ("copy_spec", |s, p| {
        let index = place(&p["index"], s.build.specs.len()).unwrap_or(s.active_spec_index());
        let name = format!("{} (Copy)", bare(s.build.specs.get(index).and_then(|spec| spec.title.as_deref())));
        s.new_tree(p, "copy", name)
    }),
    ("rename_spec", |s, p| {
        let title = p["title"].as_str().ok_or_else(|| failed("params.title is required"))?;
        s.manage(&[json!({ "op": "rename", "tree": p["index"], "name": title, "any": true })])?;
        Ok(s.specs())
    }),
    ("delete_spec", |s, p| {
        s.manage(&[json!({ "op": "drop", "kind": "tree", "tree": p["index"] })])?;
        Ok(s.specs())
    }),
    ("list_item_sets", |s, _| Ok(s.item_sets())),
    ("select_item_set", |s, p| s.set_edit(Kind::Items, "select", p)),
    ("create_item_set", |s, p| s.set_edit(Kind::Items, "create", p)),
    ("copy_item_set", |s, p| s.set_edit(Kind::Items, "copy", p)),
    ("rename_item_set", |s, p| s.set_edit(Kind::Items, "rename", p)),
    ("delete_item_set", |s, p| s.set_edit(Kind::Items, "delete", p)),
    ("select_skill_set", |s, p| s.set_edit(Kind::Skills, "select", p)),
    ("create_skill_set", |s, p| s.set_edit(Kind::Skills, "create", p)),
    ("copy_skill_set", |s, p| s.set_edit(Kind::Skills, "copy", p)),
    ("rename_skill_set", |s, p| s.set_edit(Kind::Skills, "rename", p)),
    ("delete_skill_set", |s, p| s.set_edit(Kind::Skills, "delete", p)),
    ("select_config_set", |s, p| s.set_edit(Kind::Config, "select", p)),
    ("create_config_set", |s, p| s.set_edit(Kind::Config, "create", p)),
    ("copy_config_set", |s, p| s.set_edit(Kind::Config, "copy", p)),
    ("rename_config_set", |s, p| s.set_edit(Kind::Config, "rename", p)),
    ("delete_config_set", |s, p| s.set_edit(Kind::Config, "delete", p)),
    ("get_loadouts", |s, _| Ok(s.loadouts())),
    ("select_loadout", |s, p| {
        let tree = s.loadout_tree(p, "name")?;
        s.edit(|own| {
            own.open_tree(tree);
            own.follow(None);
            Ok(())
        })?;
        Ok(s.loadouts())
    }),
    ("new_loadout", |s, p| {
        let name = s.new_loadout_name(p, "name")?;
        s.manage(&[json!({ "op": "new", "name": name, "sets": "own", "open": true })])?;
        Ok(s.loadouts())
    }),
    ("copy_loadout", |s, p| {
        let (tree, name) = (s.loadout_tree(p, "source")? + 1, s.new_loadout_name(p, "name")?);
        s.manage(&[json!({ "op": "copy", "tree": tree, "name": name, "sets": "own", "open": true })])?;
        Ok(s.loadouts())
    }),
    ("rename_loadout", |s, p| {
        let (tree, name) = (s.loadout_tree(p, "name")? + 1, s.new_loadout_name(p, "newName")?);
        s.manage(&[json!({ "op": "rename", "tree": tree, "name": name })])?;
        Ok(s.loadouts())
    }),
    ("delete_loadout", |s, p| {
        let tree = s.loadout_tree(p, "name")? + 1;
        if s.loadout_names().len() < 2 {
            return Err(failed("cannot delete the only loadout"));
        }
        s.manage(&[json!({ "op": "delete", "tree": tree })])?;
        Ok(s.loadouts())
    }),
    ("loadout_table", |s, _| Ok(s.loadout_table())),
    ("manage_loadouts", |s, p| {
        let ops = p["ops"].as_array().ok_or_else(|| failed("params.ops is required"))?;
        let moved = s.manage(ops)?;
        Ok(json!({ "loadouts": s.loadouts(), "table": s.loadout_table(), "trees": moved }))
    }),
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Kind {
    Items,
    Skills,
    Config,
}

const KINDS: [Kind; 3] = [Kind::Items, Kind::Skills, Kind::Config];

/// The sets a tree uses, by kind.
type Uses = [Option<u32>; 3];

impl Kind {
    fn key(self) -> &'static str {
        ["items", "skills", "config"][self as usize]
    }

    fn label(self) -> &'static str {
        ["item set", "skill set", "config set"][self as usize]
    }

    fn of(value: &Value) -> Result<Self> {
        KINDS.into_iter().find(|kind| value.as_str() == Some(kind.key())).ok_or_else(|| failed(format!("unknown set kind {value}")))
    }
}

pub(super) fn listed<'a>(sets: impl Iterator<Item = (u32, Option<&'a str>)>, active: u32) -> (Value, u32) {
    let view = |(id, title): (u32, Option<&str>)| json!({ "id": id, "title": shown(title), "active": id == active });
    (sets.map(view).collect(), active)
}

fn tag_text(title: &str) -> Option<(usize, usize)> {
    let mut from = 0;
    while let Some(start) = title[from..].find('{').map(|at| at + from) {
        let end = start + title[start..].find('}')?;
        let inner = &title[start + 1..end];
        if !inner.is_empty() && inner.chars().all(|c| c.is_ascii_alphanumeric() || c == ',') {
            return Some((start, end + 1));
        }
        from = start + 1;
    }
    None
}

fn tags(title: &str) -> Vec<String> {
    let Some((start, end)) = tag_text(title) else { return Vec::new() };
    title[start + 1..end - 1].split(',').filter(|tag| !tag.is_empty()).map(str::to_string).collect()
}

fn with_tags(title: &str, list: &[String]) -> String {
    let group = if list.is_empty() { String::new() } else { format!("{{{}}}", list.join(",")) };
    match tag_text(title).filter(|_| !tags(title).is_empty()) {
        Some((start, end)) => format!("{}{group}{}", &title[..start], &title[end..]).trim().to_string(),
        None if group.is_empty() => title.to_string(),
        None => format!("{title} {group}"),
    }
}

/// The new name of a set, with the tag that joins it to its tree.
fn retitle(old: &str, name: &str) -> String {
    let Some((start, end)) = tag_text(old).filter(|_| tags(name).is_empty()) else { return name.to_string() };
    let tag = &old[start..end];
    if old.trim_start().starts_with('{') { format!("{tag} {name}") } else { format!("{name} {tag}") }
}

/// A title without its tags.
fn bare(title: Option<&str>) -> String {
    let mut text = shown(title).to_string();
    while let Some((start, end)) = tag_text(&text) {
        text = format!("{}{}", text[..start].trim_end(), &text[end..]);
    }
    text.trim().to_string()
}

fn shown(title: Option<&str>) -> &str {
    title.filter(|title| !title.is_empty()).unwrap_or("Default")
}

fn free_name(titles: impl Iterator<Item = String>, name: &str) -> String {
    let taken: Vec<String> = titles.map(|title| bare(Some(&title))).collect();
    let numbered = (2..).map(|n| format!("{name} {n}"));
    std::iter::once(name.to_string()).chain(numbered).find(|name| !taken.contains(name)).unwrap_or_default()
}

fn copy_of<T: Clone>(sets: &mut Vec<T>, from: Option<usize>, fresh: impl FnOnce() -> T, name: impl FnOnce(&mut T)) {
    let mut set = from.and_then(|from| sets.get(from)).cloned().unwrap_or_else(fresh);
    name(&mut set);
    sets.push(set);
}

/// A set as `manage` plans it, before anything changes.
struct PlannedSet {
    id: Option<u32>,
    title: String,
    from: Option<u32>,
    gone: bool,
    key: Option<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Gone {
    No,
    OnlyTree,
    WithSets,
}

struct PlannedTree {
    index: Option<usize>,
    from: Option<usize>,
    title: String,
    uses: [Option<usize>; 3],
    gone: Gone,
    named: bool,
}

struct Plan {
    trees: Vec<PlannedTree>,
    sets: [Vec<PlannedSet>; 3],
    open: usize,
    rebuild: bool,
    linked: bool,
}

impl Plan {
    fn live(&self) -> impl Iterator<Item = &PlannedTree> {
        self.trees.iter().filter(|tree| tree.gone == Gone::No)
    }

    fn live_sets(&self, kind: Kind) -> impl Iterator<Item = (usize, &PlannedSet)> {
        self.sets[kind as usize].iter().enumerate().filter(|(_, set)| !set.gone)
    }

    fn tree(&self, op: &Value) -> Result<usize> {
        let index = place(&op["tree"], self.trees.len()).filter(|&index| self.trees[index].gone == Gone::No);
        index.ok_or_else(|| failed(format!("unknown tree {}", op["tree"])))
    }

    fn set(&self, kind: Kind, value: &Value) -> Result<usize> {
        let mut live = self.live_sets(kind);
        let made = |set: &PlannedSet| value.as_str().is_some_and(|key| set.key.as_deref() == Some(key));
        let found = live.find(|(_, set)| made(set) || set.id.is_some() && set.id == whole(value));
        found.map(|(index, _)| index).ok_or_else(|| failed(format!("unknown {} {value}", kind.label())))
    }

    fn add_set(&mut self, kind: Kind, title: &str, from: Option<u32>, key: Option<String>) -> usize {
        let title = free_name(self.live_sets(kind).map(|(_, set)| set.title.clone()), title);
        self.sets[kind as usize].push(PlannedSet { id: None, title, from, gone: false, key });
        self.rebuild = true;
        self.sets[kind as usize].len() - 1
    }

    fn choose(&mut self, title: &str, kind: Kind, choice: &Value) -> Result<usize> {
        if !choice["set"].is_null() {
            return self.set(kind, &choice["set"]);
        }
        let from = if choice["from"].is_null() { None } else { self.sets[kind as usize][self.set(kind, &choice["from"])?].id };
        Ok(self.add_set(kind, &bare(Some(title)), from, None))
    }
}

fn name_in(op: &Value) -> Result<String> {
    let name = op["name"].as_str().map(str::trim).filter(|name| !name.is_empty());
    name.map(str::to_string).ok_or_else(|| failed("a name is required"))
}

impl Session {
    fn ids(&self, kind: Kind) -> Vec<u32> {
        match kind {
            Kind::Items => self.build.item_sets.iter().map(|set| set.id).collect(),
            Kind::Skills => self.build.skill_sets.iter().map(|set| set.id).collect(),
            Kind::Config => self.build.config_sets.iter().map(|set| set.id).collect(),
        }
    }

    fn title(&self, kind: Kind, id: u32) -> &str {
        shown(match kind {
            Kind::Items => self.build.item_sets.iter().find(|set| set.id == id).map(|set| set.title.as_str()),
            Kind::Skills => self.build.skill_sets.iter().find(|set| set.id == id).and_then(|set| set.title.as_deref()),
            Kind::Config => self.build.config_sets.iter().find(|set| set.id == id).map(|set| set.title.as_str()),
        })
    }

    fn tree_title(&self, index: usize) -> &str {
        shown(self.build.specs.get(index).and_then(|spec| spec.title.as_deref()))
    }

    fn active(&self, kind: Kind) -> u32 {
        match kind {
            Kind::Items => self.build.active_item_set,
            Kind::Skills => self.build.active_skill_set,
            Kind::Config => self.build.active_config_set,
        }
    }

    fn open_set(&mut self, kind: Kind, id: u32) {
        match kind {
            Kind::Items => self.build.active_item_set = id,
            Kind::Skills => self.build.active_skill_set = id,
            Kind::Config => self.build.active_config_set = id,
        }
    }

    fn open_tree(&mut self, index: usize) {
        self.build.active_spec = index + 1;
    }

    fn rename_set(&mut self, kind: Kind, id: u32, title: String) {
        match kind {
            Kind::Items => self.build.item_sets.iter_mut().filter(|set| set.id == id).for_each(|set| set.title.clone_from(&title)),
            Kind::Skills => self.build.skill_sets.iter_mut().filter(|set| set.id == id).for_each(|set| set.title = Some(title.clone())),
            Kind::Config => self.build.config_sets.iter_mut().filter(|set| set.id == id).for_each(|set| set.title.clone_from(&title)),
        }
    }

    fn delete_set(&mut self, kind: Kind, id: u32) {
        match kind {
            Kind::Items => self.build.item_sets.retain(|set| set.id != id),
            Kind::Skills => self.build.skill_sets.retain(|set| set.id != id),
            Kind::Config => self.build.config_sets.retain(|set| set.id != id),
        }
    }

    /// Adds an empty set or a copy. A copied skill set gives its groups new ids, which `groups` returns.
    fn add_set(&mut self, kind: Kind, from: Option<u32>, title: String, groups: &mut FxHashMap<u32, u32>) -> u32 {
        let ids = self.ids(kind);
        let free = (1..).find(|id| !ids.contains(id)).unwrap_or(1);
        let id = if from.is_some() { ids.iter().max().map_or(free, |last| last + 1) } else { free };
        let from = from.and_then(|from| ids.iter().position(|id| *id == from));
        let game = self.build.game;
        let build = &mut self.build;
        match kind {
            Kind::Items => copy_of(&mut build.item_sets, from, || super::gear::empty_set(game), |set| (set.id, set.title) = (id, title)),
            Kind::Skills => {
                let old = groups.clone();
                let mut next = build.skill_sets.iter().flat_map(|set| set.groups.iter().chain(&set.removed_groups)).map(|group| group.id).max().unwrap_or(0);
                copy_of(&mut build.skill_sets, from, SkillSet::default, |set| {
                    (set.id, set.title) = (id, Some(title));
                    for group in set.groups.iter_mut().chain(&mut set.removed_groups) {
                        next += 1;
                        groups.insert(group.id, next);
                        group.id = next;
                    }
                });
                if let Some(marks) = build.unread.get_mut(MAINS) {
                    let copies = marks.attrs.iter().filter_map(|(group, of)| Some((groups.get(&group.parse().ok()?)?.to_string(), of.clone())));
                    let copies: Vec<_> = copies.filter(|(group, _)| !old.values().any(|own| own.to_string() == *group)).collect();
                    marks.attrs.extend(copies);
                }
            }
            Kind::Config => copy_of(&mut build.config_sets, from, ConfigSet::default, |set| {
                (set.id, set.title) = (id, title);
                if let Some(ConfigValue::String(source)) = set.inputs.get_mut("impaleSource") {
                    let moved = source.split_once('|').and_then(|(group, rest)| Some(format!("{}|{rest}", groups.get(&group.parse().ok()?)?)));
                    *source = moved.unwrap_or_else(|| source.clone());
                }
            }),
        }
        id
    }

    /// PoB joins a tree to sets by title alone: the same title, a shared tag (the last set wins), or the only set of a kind.
    fn links(&self) -> Vec<Uses> {
        let sets = KINDS.map(|kind| self.ids(kind).into_iter().map(|id| (id, self.title(kind, id).to_string())).collect::<Vec<_>>());
        let row = |index: usize| {
            let title = self.tree_title(index);
            let own = tags(title);
            KINDS.map(|kind| {
                let sets = &sets[kind as usize];
                if let [(only, _)] = &sets[..] {
                    return Some(*only);
                }
                let found = if own.is_empty() {
                    sets.iter().find(|(_, other)| other == title)
                } else {
                    sets.iter().rfind(|(_, other)| tags(other).iter().any(|tag| own.contains(tag)))
                };
                found.map(|(id, _)| *id)
            })
        };
        (0..self.build.specs.len()).map(row).collect()
    }

    /// The sets each tree uses. A build's only tree uses the open sets when no title joins it.
    pub(super) fn wanted(&self) -> Vec<Uses> {
        let mut links = self.links();
        if let [only] = &mut links[..] {
            for kind in KINDS {
                only[kind as usize] = only[kind as usize].or(Some(self.active(kind)));
            }
        }
        links
    }

    /// Adds tags where a title would no longer join a tree to its sets, and to every tree that shares those sets.
    pub(super) fn keep(&mut self, want: &[Uses], even_alone: bool) {
        let count = self.build.specs.len();
        if count < 2 && !even_alone {
            return;
        }
        let links = self.links();
        let ids = KINDS.map(|kind| self.ids(kind));
        let only = KINDS.map(|kind| <[u32; 1]>::try_from(&ids[kind as usize][..]).ok().map(|[id]| id));
        let mut uses: Vec<Uses> = Vec::new();
        let mut queue: Vec<usize> = Vec::new();
        for (index, linked) in links.iter().enumerate() {
            let own = KINDS.map(|kind| {
                let at = kind as usize;
                let wanted = want.get(index).and_then(|row| row[at]).map(|id| if ids[at].contains(&id) { id } else { self.active(kind) });
                only[at].or(wanted).or(linked[at])
            });
            if own != *linked {
                queue.push(index);
            }
            uses.push(own);
        }
        if queue.is_empty() {
            return;
        }
        let shares = |a: usize, b: usize| (0..3).any(|at| only[at].is_none() && uses[a][at].is_some() && uses[a][at] == uses[b][at]);
        let mut head = 0;
        while let Some(&own) = queue.get(head) {
            for other in 0..count {
                if !queue.contains(&other) && shares(own, other) {
                    queue.push(other);
                }
            }
            head += 1;
        }
        queue.sort_unstable();
        let mut owner: FxHashMap<String, usize> = FxHashMap::default();
        let mut taken: Vec<String> = Vec::new();
        for index in 0..count {
            let own = tags(self.tree_title(index));
            taken.extend(own.iter().cloned());
            if !queue.contains(&index) {
                owner.extend(own.into_iter().map(|tag| (tag, index)));
            }
        }
        for kind in KINDS {
            taken.extend(ids[kind as usize].iter().flat_map(|&id| tags(self.title(kind, id))));
        }
        let mut given: FxHashMap<usize, Vec<String>> = FxHashMap::default();
        for &index in &queue {
            let mut list: Vec<String> = Vec::new();
            for tag in tags(self.tree_title(index)) {
                if !owner.contains_key(&tag) {
                    owner.insert(tag.clone(), index);
                    list.push(tag);
                }
            }
            if list.is_empty() {
                let tag = (1..).map(|n: u32| n.to_string()).find(|tag| !taken.contains(tag)).unwrap_or_default();
                taken.push(tag.clone());
                owner.insert(tag.clone(), index);
                list.push(tag);
            }
            let title = with_tags(self.tree_title(index), &list);
            self.build.specs[index].title = Some(title);
            given.insert(index, list);
        }
        for kind in KINDS.into_iter().filter(|kind| only[*kind as usize].is_none()) {
            for &id in &ids[kind as usize] {
                let title = self.title(kind, id).to_string();
                let kept = tags(&title).into_iter().filter(|tag| owner.get(tag).is_none_or(|index| !queue.contains(index)));
                let users = (0..count).filter(|&index| uses[index][kind as usize] == Some(id));
                let mut list: Vec<String> = Vec::new();
                for tag in kept.chain(users.filter_map(|index| given.get(&index)).flatten().cloned()) {
                    if !list.contains(&tag) {
                        list.push(tag);
                    }
                }
                let full = with_tags(&title, &list);
                if full != title {
                    self.rename_set(kind, id, full);
                }
            }
        }
    }

    /// Opening the set of another loadout opens that loadout. `None` starts from the open tree.
    fn follow(&mut self, from: Option<Kind>) {
        let links = self.links();
        if let Some(from) = from {
            let id = Some(self.active(from));
            if links.get(self.active_spec_index()).is_none_or(|row| row[from as usize] == id) {
                return;
            }
            let Some(index) = links.iter().position(|row| row[from as usize] == id) else { return };
            self.open_tree(index);
        }
        let row = links.get(self.active_spec_index()).copied().unwrap_or_default();
        for kind in KINDS {
            if let Some(id) = row[kind as usize] {
                self.open_set(kind, id);
            }
        }
    }

    fn set_edit(&mut self, kind: Kind, op: &str, params: &Value) -> Result<Value> {
        self.edit(|own| own.change_set(kind, op, params))?;
        match kind {
            Kind::Items => Ok(self.item_sets()),
            Kind::Skills => self.call("get_skills", &Value::Null),
            Kind::Config => self.call("get_config", &Value::Null),
        }
    }

    fn change_set(&mut self, kind: Kind, op: &str, params: &Value) -> Result<()> {
        let ids = self.ids(kind);
        let title = params["title"].as_str();
        let asked = whole(&params["id"]).or_else(|| (op == "copy").then(|| self.active(kind)));
        let known = asked.filter(|id| ids.contains(id));
        if op != "create" && known.is_none() {
            return Err(failed(format!("unknown {} id {}", kind.label(), params["id"])));
        }
        let mut id = known.unwrap_or_default();
        if op == "select" {
            self.open_set(kind, id);
            self.follow(Some(kind));
            return Ok(());
        }
        let mut want = self.wanted();
        let titles: Vec<String> = ids.iter().map(|&id| self.title(kind, id).to_string()).collect();
        let index = ids.iter().position(|own| *own == id).unwrap_or(0);
        let mut groups = FxHashMap::default();
        match op {
            "create" | "copy" => {
                let from = (op == "copy").then_some(id);
                let own_name = from.map_or_else(|| "New Set".into(), |_| format!("{} (Copy)", bare(Some(&titles[index]))));
                let title = title.map_or_else(|| free_name(titles.into_iter(), &own_name), str::to_string);
                id = self.add_set(kind, from, title, &mut groups);
                self.open_set(kind, id);
            }
            "rename" => {
                let title = title.ok_or_else(|| failed("params.title is required"))?;
                self.rename_set(kind, id, retitle(&titles[index], title));
            }
            _ => {
                if ids.len() <= 1 {
                    return Err(failed(format!("cannot delete the only {}", kind.label())));
                }
                if self.active(kind) == id {
                    let own = want.get(self.active_spec_index()).and_then(|row| row[kind as usize]).filter(|own| *own != id);
                    self.open_set(kind, own.unwrap_or(ids[if index > 0 { index - 1 } else { 1 }]));
                }
                self.delete_set(kind, id);
            }
        }
        // A tag in the given title joins the set to the trees that have it.
        let given = title.filter(|_| op != "delete").map(tags).unwrap_or_default();
        for (index, row) in want.iter_mut().enumerate() {
            if tags(self.tree_title(index)).iter().any(|tag| given.contains(tag)) {
                row[kind as usize] = Some(id);
            }
        }
        self.keep(&want, false);
        Ok(())
    }

    /// Item sets that a summoned guardian, weapon or mercenary wears.
    fn worn_by_minions(&self) -> FxHashMap<u32, String> {
        let gems = self.build.skill_sets.iter().flat_map(|set| &set.groups).flat_map(|group| &group.gems);
        gems.filter_map(|gem| Some((gem.skill_minion_item_set?, gem.name_spec.clone()))).collect()
    }

    /// Adds, copies, renames, joins and deletes trees and sets. Every step is checked before the first change.
    fn manage(&mut self, ops: &[Value]) -> Result<Value> {
        self.edit(|own| {
            let plan = own.plan(ops)?;
            own.carry_out(plan)
        })
    }

    fn plan(&self, ops: &[Value]) -> Result<Plan> {
        let want = self.wanted();
        let sets = KINDS.map(|kind| {
            let set = |id| PlannedSet { id: Some(id), title: self.title(kind, id).into(), from: None, gone: false, key: None };
            self.ids(kind).into_iter().map(set).collect::<Vec<_>>()
        });
        let used = |row: &Uses| KINDS.map(|kind| sets[kind as usize].iter().position(|set| set.id == row[kind as usize]));
        let tree = |index: usize| PlannedTree {
            index: Some(index),
            from: None,
            title: self.tree_title(index).into(),
            uses: used(&want[index]),
            gone: Gone::No,
            named: false,
        };
        let trees = (0..self.build.specs.len()).map(tree).collect();
        let mut plan = Plan { trees, sets, open: self.active_spec_index(), rebuild: false, linked: false };
        for op in ops {
            self.plan_step(&mut plan, op)?;
        }
        self.check_plan(&mut plan)?;
        Ok(plan)
    }

    fn plan_step(&self, plan: &mut Plan, op: &Value) -> Result<()> {
        match op["op"].as_str().unwrap_or_default() {
            step @ ("new" | "copy") => {
                let from = if step == "copy" { Some(plan.tree(op)?) } else { None };
                let title = name_in(op)?;
                let mut uses = [None; 3];
                for kind in KINDS {
                    let own = from.and_then(|from| plan.trees[from].uses[kind as usize]);
                    let first = plan.live_sets(kind).next().map(|(index, _)| index);
                    let only = first.filter(|_| plan.live_sets(kind).count() == 1);
                    uses[kind as usize] = if op[kind.key()].is_object() {
                        Some(plan.choose(&title, kind, &op[kind.key()])?)
                    } else if op["sets"] == "open" {
                        let named = plan.live_sets(kind).find(|(_, set)| set.title == title).map(|(index, _)| index);
                        named.or_else(|| plan.sets[kind as usize].iter().position(|set| set.id == Some(self.active(kind))))
                    } else if op["sets"] != "own" && only.is_some() {
                        only
                    } else if from.is_none() || own.is_some() {
                        let source = own.and_then(|own| plan.sets[kind as usize][own].id);
                        Some(plan.add_set(kind, &title, source, None))
                    } else {
                        None
                    };
                }
                plan.trees.push(PlannedTree { index: None, from, title, uses, gone: Gone::No, named: op["any"] != true });
                plan.rebuild = true;
                if op["open"] == true {
                    plan.open = plan.trees.len() - 1;
                }
            }
            "rename" => {
                let (tree, name) = (plan.tree(op)?, name_in(op)?);
                let with_sets = op["only"] != true && (plan.live().count() > 1 || op["any"] != true);
                let old = bare(Some(&plan.trees[tree].title));
                for kind in KINDS.into_iter().filter(|_| with_sets) {
                    let Some(own) = plan.trees[tree].uses[kind as usize] else { continue };
                    let users = plan.live().filter(|other| other.uses[kind as usize] == Some(own)).count();
                    let several = plan.live_sets(kind).count() > 1;
                    let set = &mut plan.sets[kind as usize][own];
                    if users == 1 && several && bare(Some(&set.title)) == old {
                        set.title = retitle(&set.title, &name);
                    }
                }
                let tree = &mut plan.trees[tree];
                (tree.title, tree.named) = (retitle(&tree.title, &name), op["any"] != true);
            }
            "link" => {
                let (tree, kind) = (plan.tree(op)?, Kind::of(&op["kind"])?);
                let title = plan.trees[tree].title.clone();
                plan.trees[tree].uses[kind as usize] = Some(plan.choose(&title, kind, op)?);
                plan.linked = true;
            }
            step @ ("delete" | "drop") if step == "delete" || op["kind"] == "tree" => {
                let tree = plan.tree(op)?;
                plan.trees[tree].gone = if step == "delete" { Gone::WithSets } else { Gone::OnlyTree };
                plan.rebuild = true;
            }
            "drop" => {
                let kind = Kind::of(&op["kind"])?;
                let set = plan.set(kind, &op["set"])?;
                plan.sets[kind as usize][set].gone = true;
                plan.rebuild = true;
            }
            "add" => {
                let kind = Kind::of(&op["kind"])?;
                let name = name_in(op)?;
                let from = if op["from"].is_null() { None } else { plan.sets[kind as usize][plan.set(kind, &op["from"])?].id };
                plan.add_set(kind, &name, from, op["key"].as_str().map(str::to_string));
            }
            "renameSet" => {
                let kind = Kind::of(&op["kind"])?;
                let set = plan.set(kind, &op["set"])?;
                let set = &mut plan.sets[kind as usize][set];
                set.title = retitle(&set.title, &name_in(op)?);
            }
            other => return Err(failed(format!("unknown op {other}"))),
        }
        Ok(())
    }

    fn check_plan(&self, plan: &mut Plan) -> Result<()> {
        if plan.live().next().is_none() {
            return Err(failed("a build needs at least one tree"));
        }
        let worn = self.worn_by_minions();
        for kind in KINDS {
            let at = kind as usize;
            let used: Vec<usize> = plan.live().filter_map(|tree| tree.uses[at]).collect();
            if used.iter().any(|&set| plan.sets[at][set].gone) {
                return Err(failed(format!("that {} is in a loadout", kind.label())));
            }
            let left: Vec<usize> = plan.trees.iter().filter(|tree| tree.gone == Gone::WithSets).filter_map(|tree| tree.uses[at]).collect();
            for set in left {
                let worn = plan.sets[at][set].id.is_some_and(|id| worn.contains_key(&id));
                if !used.contains(&set) && !worn && plan.live_sets(kind).count() > 1 {
                    plan.sets[at][set].gone = true;
                }
            }
            if plan.live_sets(kind).next().is_none() {
                return Err(failed(format!("a build needs at least one {}", kind.label())));
            }
        }
        let names: Vec<(String, bool)> = plan.live().map(|tree| (bare(Some(&tree.title)), tree.named)).collect();
        if let Some((name, _)) = names.iter().find(|(name, named)| *named && names.iter().filter(|(other, _)| other == name).count() > 1) {
            return Err(failed(format!("a tree named {name} already exists")));
        }
        Ok(())
    }

    fn carry_out(&mut self, mut plan: Plan) -> Result<Value> {
        let first = self.active_spec_index();
        let old_uses = plan.trees[first].uses;
        let open = self.build.active_spec_ref();
        let class = open.map_or_else(PassiveSpec::default, |spec| PassiveSpec {
            tree_version: spec.tree_version.clone(),
            ..PassiveSpec::from_node_ids(spec.class_id, spec.ascend_class_id, [])
        });
        let starts = self.starts_of(&class);
        let mut groups = FxHashMap::default();
        for kind in KINDS {
            for at in 0..plan.sets[kind as usize].len() {
                let set = &plan.sets[kind as usize][at];
                let (id, from, title) = (set.id, set.from, set.title.clone());
                match id {
                    _ if set.gone => {}
                    None => plan.sets[kind as usize][at].id = Some(self.add_set(kind, from, title, &mut groups)),
                    Some(id) if title != self.title(kind, id) => self.rename_set(kind, id, title),
                    Some(_) => {}
                }
            }
        }
        let (mut specs, mut histories, mut places) = (Vec::new(), Vec::new(), Vec::new());
        for tree in &plan.trees {
            if tree.gone != Gone::No {
                places.push(None);
                continue;
            }
            let old = tree.index.or(tree.from).and_then(|index| self.build.specs.get(index)).cloned();
            let mut spec = old.unwrap_or_else(|| PassiveSpec { allocated: starts.iter().copied().collect(), ..class.clone() });
            if tree.title != shown(spec.title.as_deref()) {
                spec.title = Some(tree.title.clone());
            }
            histories.push(tree.index.and_then(|index| self.trees.get(index)).cloned().unwrap_or_else(|| TreeHistory::new(&spec)));
            specs.push(spec);
            places.push(Some(specs.len() - 1));
        }
        (self.build.specs, self.trees) = (specs, histories);
        for kind in KINDS {
            for id in plan.sets[kind as usize].iter().filter(|set| set.gone).filter_map(|set| set.id).collect::<Vec<_>>() {
                self.delete_set(kind, id);
            }
        }
        let mut target = plan.open;
        if plan.trees[target].gone != Gone::No {
            let live = || (0..plan.trees.len()).filter(|&at| places[at].is_some());
            target = live().rfind(|&at| at < plan.open).or_else(|| live().next()).unwrap_or(0);
        }
        let id_of = |tree: &PlannedTree, kind: Kind| tree.uses[kind as usize].and_then(|set| plan.sets[kind as usize][set].id);
        self.open_tree(places[target].unwrap_or(0));
        if plan.rebuild || plan.trees[target].uses != old_uses {
            for kind in KINDS {
                let (wanted, now) = (plan.trees[target].uses[kind as usize], self.active(kind));
                let before = old_uses[kind as usize];
                // A set open beside the loadout stays open until the loadout itself gets another one.
                let beside = target == first && wanted == before && before.is_some() && id_of(&plan.trees[target], kind) != Some(now) && self.ids(kind).contains(&now);
                if let Some(id) = id_of(&plan.trees[target], kind).filter(|_| !beside) {
                    self.open_set(kind, id);
                }
            }
        }
        for kind in KINDS {
            let ids = self.ids(kind);
            if !ids.contains(&self.active(kind)) {
                self.open_set(kind, ids.first().copied().unwrap_or(1));
            }
        }
        let want: Vec<Uses> = plan.live().map(|tree| KINDS.map(|kind| id_of(tree, kind))).collect();
        self.keep(&want, plan.linked);
        let moved = plan.trees.iter().zip(&places).filter_map(|(tree, to)| {
            let title = to.map_or(tree.title.as_str(), |to| self.tree_title(to));
            Some(json!({ "from": tree.index? + 1, "to": to.map(|to| to + 1), "title": title }))
        });
        Ok(moved.collect())
    }

    fn new_tree(&mut self, params: &Value, op: &str, name: String) -> Result<Value> {
        let titles = (0..self.build.specs.len()).map(|index| self.tree_title(index).to_string());
        let name = params["title"].as_str().map_or_else(|| free_name(titles, &name), str::to_string);
        let tree = if params["index"].is_null() { json!(self.active_spec_index() + 1) } else { params["index"].clone() };
        self.manage(&[json!({ "op": op, "tree": tree, "name": name, "sets": "open", "open": true, "any": true })])?;
        Ok(self.specs())
    }

    fn specs(&self) -> Value {
        let active = self.active_spec_index();
        let spec = |(index, spec): (usize, &PassiveSpec)| {
            let class = self.class_names(index);
            json!({
                "index": index + 1,
                "title": self.tree_title(index),
                "className": class.name,
                "ascendClassName": or_null(Some(class.ascendancy).filter(|name| name != "None" && !name.is_empty())),
                "pointsUsed": self.points(index).used,
                "treeVersion": spec.tree_version,
                "active": index == active,
            })
        };
        json!({ "specs": self.build.specs.iter().enumerate().map(spec).collect::<Vec<_>>(), "activeSpec": active + 1 })
    }

    fn item_sets(&self) -> Value {
        let active = self.active(Kind::Items);
        let set = |id: u32| json!({ "id": id, "title": self.title(Kind::Items, id), "active": id == active });
        json!({ "itemSets": self.ids(Kind::Items).into_iter().map(set).collect::<Vec<_>>(), "activeItemSet": active })
    }

    /// The loadouts by name, each with its tree: titles first, then one for each tag.
    fn loadout_names(&self) -> Vec<(String, usize)> {
        let links = self.links();
        let whole = |index: usize| links[index].iter().all(Option::is_some);
        let mut names: Vec<(String, usize)> = Vec::new();
        let (mut tagged, mut older) = (Vec::new(), Vec::new());
        let latest = self.engine.latest_tree_version();
        let current = |index: usize| self.build.specs[index].tree_version.as_deref().is_none_or(|version| Some(version) == latest);
        for index in 0..self.build.specs.len() {
            let title = self.tree_title(index);
            let own = tags(title);
            if own.is_empty() && whole(index) {
                let named = |title: &str| KINDS.into_iter().all(|kind| self.ids(kind).len() == 1 || self.ids(kind).iter().any(|&id| self.title(kind, id) == title));
                let label = self.build.specs[index].tree_version.as_deref().map(|version| format!("[{}] {title}", self.version_label(version)));
                let listed = if current(index) { Some(title.to_string()) } else { label.filter(|label| named(label)) };
                let list = if listed.is_some() { &mut names } else { &mut older };
                let name = listed.unwrap_or_else(|| title.to_string());
                if !list.iter().any(|(own, _)| *own == name) {
                    list.push((name, index));
                }
            }
            let name = Some(bare(Some(title))).filter(|name| !name.is_empty()).unwrap_or_else(|| "Default".into());
            for tag in own {
                let has = |kind: Kind| {
                    let ids = self.ids(kind);
                    ids.len() == 1 || ids.iter().any(|&id| tags(self.title(kind, id)).contains(&tag))
                };
                if KINDS.into_iter().all(has) {
                    tagged.push((format!("{name} {{{tag}}}"), index));
                }
            }
        }
        older.retain(|(name, _)| !names.iter().any(|(own, index)| own == name && current(*index)));
        names.extend(tagged);
        names.extend(older);
        names
    }

    fn version_label(&self, version: &str) -> String {
        if self.game() == Game::Poe2 {
            return version.into();
        }
        let mut parts = version.splitn(3, '_');
        let number = format!("{}.{}", parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
        parts.next().map_or(number.clone(), |kind| format!("{number} ({})", kind.replace('_', " ")))
    }

    fn loadouts(&self) -> Value {
        let (names, active) = (self.loadout_names(), self.active_spec_index());
        let open = KINDS.map(|kind| Some(self.active(kind)));
        let is_open = self.links().get(active) == Some(&open);
        let name = names.iter().find(|(_, index)| is_open && *index == active).map(|(name, _)| name);
        json!({
            "loadouts": names.iter().map(|(name, _)| name).collect::<Vec<_>>(),
            "active": name,
            "tree": bare(Some(self.tree_title(active))),
        })
    }

    fn loadout_tree(&self, params: &Value, key: &str) -> Result<usize> {
        let name = params[key].as_str().filter(|name| !name.trim().is_empty()).ok_or_else(|| failed(format!("params.{key} is required")))?;
        let names = self.loadout_names();
        if let Some((_, index)) = names.iter().find(|(own, _)| own == name) {
            // PoB keeps one tree for a tag: the last in the list, unless the first tree has the whole name.
            let shared = tags(name).into_iter().next().filter(|_| self.tree_title(0) != name);
            let last = shared.and_then(|tag| (0..self.build.specs.len()).rev().find(|&index| tags(self.tree_title(index)).contains(&tag)));
            return Ok(last.unwrap_or(*index));
        }
        let mut close = names.iter().filter(|(own, _)| bare(Some(own)) == name);
        match (close.next(), close.next()) {
            (Some((_, index)), None) => Ok(*index),
            _ => Err(failed(format!("unknown loadout {name}"))),
        }
    }

    fn new_loadout_name(&self, params: &Value, key: &str) -> Result<String> {
        let name = params[key].as_str().filter(|name| !name.trim().is_empty()).ok_or_else(|| failed(format!("params.{key} is required")))?;
        if self.loadout_names().iter().any(|(own, _)| own == name) {
            return Err(failed(format!("a loadout named {name} already exists")));
        }
        Ok(name.into())
    }

    fn loadout_table(&self) -> Value {
        let (want, worn, active) = (self.wanted(), self.worn_by_minions(), self.active_spec_index());
        let latest = self.engine.latest_tree_version();
        let tree = |index: usize| {
            let class = self.class_names(index);
            let version = self.build.specs[index].tree_version.as_deref().filter(|version| Some(*version) != latest);
            let [items, skills, config] = want[index];
            json!({
                "index": index + 1,
                "title": self.tree_title(index),
                "name": bare(Some(self.tree_title(index))),
                "version": version,
                "className": class.name,
                "ascendancy": or_null(Some(class.ascendancy).filter(|name| name != "None" && !name.is_empty())),
                "points": self.points(index).used,
                "active": index == active,
                "items": items,
                "skills": skills,
                "config": config,
            })
        };
        let mut out = Map::new();
        out.insert("trees".into(), (0..self.build.specs.len()).map(tree).collect());
        for kind in KINDS {
            let set = |id: u32| {
                let size = match kind {
                    Kind::Items => self.build.item_sets.iter().find(|set| set.id == id).map_or(0, |set| set.slots.values().filter(|item| **item != 0).count()),
                    Kind::Skills => self.build.skill_sets.iter().find(|set| set.id == id).map_or(0, |set| set.groups.len()),
                    Kind::Config => 0,
                };
                json!({
                    "id": id,
                    "title": self.title(kind, id),
                    "name": bare(Some(self.title(kind, id))),
                    "size": size,
                    "users": want.iter().filter(|row| row[kind as usize] == Some(id)).count(),
                    "active": id == self.active(kind),
                    "wornBy": worn.get(&id).filter(|_| kind == Kind::Items),
                })
            };
            out.insert(kind.key().into(), self.ids(kind).into_iter().map(set).collect());
        }
        out.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tag_keeps_its_place_when_a_set_gets_another_name() {
        assert_eq!(retitle("Early {1}", "Late"), "Late {1}");
        assert_eq!(retitle("{1} Early", "Late"), "{1} Late");
        assert_eq!(retitle("Early {1}", "Late {2}"), "Late {2}");
        assert_eq!(retitle("Early", "Late"), "Late");
        assert_eq!(with_tags("Early {1}", &["2".into(), "3".into()]), "Early {2,3}");
        assert_eq!(with_tags("Early {1}", &[]), "Early");
        assert_eq!((bare(Some("Early {1}")), bare(None), tags("{not a tag} x {a,b}")), ("Early".into(), "Default".into(), vec!["a".into(), "b".into()]));
    }

    #[test]
    fn a_new_name_gets_a_number_when_it_is_taken() {
        let titles = || ["New Set {1}", "New Set 2"].into_iter().map(str::to_string);
        assert_eq!(free_name(titles(), "New Set"), "New Set 3");
        assert_eq!(free_name(titles(), "Other"), "Other");
    }
}
