use std::collections::{BTreeMap, BTreeSet};

use redux_core::{Build, Result};
use serde_json::{json, Value};

use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("get_loadouts", get_loadouts), ("loadout_table", loadout_table)];

fn is_tag_letter(letter: char) -> bool {
    letter.is_ascii_alphanumeric() || letter == ','
}

/// The first `{1,2}` in a title: where it starts and ends, with the braces.
fn tag_group(title: &str) -> Option<(usize, usize)> {
    title.match_indices('{').find_map(|(open, _)| {
        let inner = &title[open + 1..];
        let length = inner.find(|letter| !is_tag_letter(letter))?;
        (length > 0 && inner[length..].starts_with('}')).then_some((open, open + length + 2))
    })
}

fn tags(title: &str) -> Vec<&str> {
    tag_group(title).map(|(open, end)| title[open + 1..end - 1].split(',').filter(|tag| !tag.is_empty()).collect()).unwrap_or_default()
}

/// A title without its tags.
pub(super) fn bare(title: &str) -> String {
    let (mut out, mut rest) = (String::new(), title);
    while let Some((open, end)) = tag_group(rest) {
        out.push_str(rest[..open].trim_end());
        rest = &rest[end..];
    }
    out.push_str(rest);
    out.trim().to_string()
}

struct Sets<'a> {
    key: &'static str,
    list: Vec<(u32, &'a str, usize)>,
    active: u32,
}

fn or_default(title: &str) -> &str {
    if title.is_empty() { "Default" } else { title }
}

impl Sets<'_> {
    fn only(&self) -> Option<u32> {
        match self.list[..] {
            [(id, ..)] => Some(id),
            _ => None,
        }
    }

    fn titled(&self, title: &str) -> Option<u32> {
        self.only().or_else(|| self.list.iter().find(|(_, own, _)| *own == title).map(|&(id, ..)| id))
    }

    fn has_untagged(&self, title: &str) -> bool {
        self.only().is_some() || self.list.iter().any(|(_, own, _)| tag_group(own).is_none() && *own == title)
    }

    fn has_tag(&self, tag: &str) -> bool {
        self.only().is_some() || self.list.iter().any(|(_, own, _)| tags(own).contains(&tag))
    }

    fn active_title(&self) -> &str {
        self.list.iter().find(|(id, ..)| *id == self.active).map_or("Default", |&(_, title, _)| title)
    }

    /// The set a tree uses: the only one, one with a tag they share, or one with the same title.
    fn linked(&self, title: &str) -> Option<u32> {
        let own = tags(title);
        self.only().or_else(|| match own.is_empty() {
            true => self.titled(title),
            false => self.list.iter().rev().find(|(_, set, _)| tags(set).iter().any(|tag| own.contains(tag))).map(|&(id, ..)| id),
        })
    }
}

fn kinds(build: &Build) -> [Sets<'_>; 3] {
    let items = build.item_sets.iter().map(|set| (set.id, or_default(&set.title), set.slots.values().filter(|&&item| item != 0).count()));
    let skills = build.skill_sets.iter().map(|set| (set.id, set.title.as_deref().unwrap_or("Default"), set.groups.len()));
    let configs = build.config_sets.iter().map(|set| (set.id, or_default(&set.title), 0));
    [
        Sets { key: "items", list: items.collect(), active: build.active_item_set },
        Sets { key: "skills", list: skills.collect(), active: build.active_skill_set },
        Sets { key: "config", list: configs.collect(), active: build.active_config_set },
    ]
}

/// A tree version as PoB writes it in a list.
fn shown_version(poe2: bool, version: &str) -> String {
    if poe2 {
        return version.to_string();
    }
    let mut parts = version.split('_');
    let number = format!("{}.{}", parts.next().unwrap_or_default(), parts.next().unwrap_or_default());
    let kind: Vec<&str> = parts.collect();
    if kind.is_empty() { number } else { format!("{number} ({})", kind.join(" ")) }
}

struct OlderLoadout<'a> {
    name: String,
    listed: bool,
    spec: usize,
    sets: [Option<u32>; 3],
    title: &'a str,
}

pub(super) struct Loadouts<'a> {
    read: &'a Read<'a>,
    kinds: [Sets<'a>; 3],
    trees: Vec<(&'a str, Option<String>)>,
}

impl<'a> Loadouts<'a> {
    pub(super) fn new(read: &'a Read<'a>) -> Self {
        let trees = read.build.specs.iter().map(|spec| {
            let version = read.version_of(spec);
            let old = (version != read.engine.newest_tree()).then(|| shown_version(read.is_poe2(), version));
            (spec.title.as_deref().unwrap_or("Default"), old)
        });
        Self { read, kinds: kinds(read.build), trees: trees.collect() }
    }

    /// The trees, item sets and skill sets: id, title, and the version of an older tree.
    pub(super) fn sets(&self) -> [Vec<(u32, String, Option<String>)>; 3] {
        let of_kind = |kind: usize| self.kinds[kind].list.iter().map(|&(id, title, _)| (id, title.to_string(), None)).collect();
        [self.trees.iter().zip(1..).map(|((title, old), id)| (id, title.to_string(), old.clone())).collect(), of_kind(0), of_kind(1)]
    }

    pub(super) fn names(&self) -> Vec<String> {
        let mut names = self.listed();
        names.extend(self.older().into_iter().filter(|own| !own.listed).map(|own| own.name));
        names
    }

    /// The tree, item set and skill set that PoB opens for the name of a loadout.
    pub(super) fn named(&self, name: &str) -> [Option<u32>; 3] {
        let tag = tags(name).first().copied().filter(|tag| !tag.is_empty());
        let shown = |(title, old): &(&str, Option<String>)| old.as_ref().map_or_else(|| title.to_string(), |version| format!("[{version}] {title}"));
        let tagged = |title: &str| tag.is_some_and(|tag| tags(title).contains(&tag));
        let tree = self.trees.iter().position(|own| shown(own) == name).or_else(|| self.trees.iter().rposition(|(title, _)| tagged(title)));
        let of_kind = |kind: &Sets| kind.titled(name).or_else(|| kind.list.iter().rev().find(|(_, title, _)| tagged(title)).map(|&(id, ..)| id));
        [tree.map(|place| place as u32 + 1), of_kind(&self.kinds[0]), of_kind(&self.kinds[1])]
    }

    /// PoB's own list: trees and sets with equal titles, then those with a shared tag.
    fn listed(&self) -> Vec<String> {
        let mut out = Vec::new();
        for (title, old) in self.trees.iter().filter(|(title, _)| tag_group(title).is_none()) {
            let shown = old.as_ref().map_or_else(|| title.to_string(), |version| format!("[{version}] {title}"));
            if self.kinds.iter().all(|kind| kind.has_untagged(&shown)) {
                out.push(shown);
            }
        }
        for (title, _) in &self.trees {
            let Some((open, end)) = tag_group(title) else { continue };
            let name = title.replace(&title[open..end], "");
            let name = or_default(name.trim());
            for tag in tags(title) {
                if self.kinds.iter().all(|kind| kind.has_tag(tag)) {
                    out.push(format!("{name} {{{tag}}}"));
                }
            }
        }
        out
    }

    /// Loadouts on an older tree, which PoB's list leaves out because it shows the version in the title.
    fn older(&self) -> Vec<OlderLoadout<'a>> {
        let (mut current, mut seen, mut found) = (BTreeSet::new(), BTreeSet::new(), Vec::new());
        for (spec, (title, old)) in self.trees.iter().enumerate() {
            let sets = [0, 1, 2].map(|kind| self.kinds[kind].titled(title));
            if tag_group(title).is_some() || sets.iter().any(Option::is_none) {
                continue;
            }
            let Some(version) = old else {
                current.insert(*title);
                continue;
            };
            let label = format!("[{version}] {title}");
            if self.kinds.iter().all(|kind| kind.titled(&label).is_some()) {
                found.push(OlderLoadout { name: label, listed: true, spec: spec + 1, sets, title });
            } else if seen.insert(*title) {
                found.push(OlderLoadout { name: title.to_string(), listed: false, spec: spec + 1, sets, title });
            }
        }
        found.retain(|own| own.listed || !current.contains(own.title));
        found
    }

    fn active_title(&self) -> &'a str {
        self.read.build.active_spec.checked_sub(1).and_then(|place| self.trees.get(place)).map_or("Default", |&(title, _)| title)
    }

    fn open(&self, listed: &[String], older: &[OlderLoadout], names: &[String]) -> Option<String> {
        let title = self.active_title();
        let build = self.read.build;
        if listed.iter().any(|name| name == title) {
            let single = tags(title).first().copied().filter(|tag| tag_group(title).is_some_and(|(open, end)| end - open == tag.len() + 2));
            let wanted = single.unwrap_or(title);
            if self.kinds.iter().all(|kind| kind.only().is_some() || kind.active_title().contains(wanted)) {
                return Some(title.to_string());
            }
        }
        let active = [Some(build.active_item_set), Some(build.active_skill_set), Some(build.active_config_set)];
        if let Some(own) = older.iter().find(|own| own.spec == build.active_spec && own.sets == active) {
            return Some(own.name.clone());
        }
        let whole = self.kinds.iter().all(|kind| kind.linked(title) == Some(kind.active));
        let name = bare(title);
        let name = or_default(&name);
        tags(title).into_iter().filter(|_| whole).map(|tag| format!("{name} {{{tag}}}")).find(|own| names.contains(own))
    }
}

/// The item sets that the character of a loadout wears.
pub(super) fn character_item_sets(build: &Build) -> Vec<u32> {
    let [items, ..] = kinds(build);
    let linked = build.specs.iter().filter(|_| build.specs.len() > 1).filter_map(|spec| items.linked(spec.title.as_deref().unwrap_or("Default")));
    linked.chain([build.active_item_set]).collect()
}

fn get_loadouts(read: &Read) -> Result<Value> {
    let loadouts = Loadouts::new(read);
    let (listed, older, names) = (loadouts.listed(), loadouts.older(), loadouts.names());
    let open = loadouts.open(&listed, &older, &names);
    Ok(json!({ "loadouts": names, "active": open, "tree": bare(loadouts.active_title()) }))
}

fn loadout_table(read: &Read) -> Result<Value> {
    let loadouts = Loadouts::new(read);
    let build = read.build;
    let mut users: BTreeMap<(&str, u32), u32> = BTreeMap::new();
    let mut trees = Vec::new();
    for ((spec, (title, old)), index) in build.specs.iter().zip(&loadouts.trees).zip(1..) {
        let (class, ascendancy) = read.class_names(spec)?;
        let mut row = json!({
            "index": index,
            "title": title,
            "name": bare(title),
            "version": old,
            "className": class,
            "ascendancy": (ascendancy != "None").then_some(ascendancy),
            "points": read.points_used(spec)?.used,
            "active": index == build.active_spec,
        });
        for kind in &loadouts.kinds {
            let used = kind.linked(title).or_else(|| (build.specs.len() == 1).then_some(kind.active));
            row[kind.key] = json!(used);
            if let Some(id) = used {
                *users.entry((kind.key, id)).or_default() += 1;
            }
        }
        trees.push(row);
    }
    let mut worn = BTreeMap::new();
    for gem in build.skill_sets.iter().flat_map(|set| &set.groups).flat_map(|group| &group.gems) {
        if let Some(set) = gem.skill_minion_item_set {
            worn.insert(set, gem.name_spec.as_str());
        }
    }
    let mut out = json!({ "trees": trees });
    for kind in &loadouts.kinds {
        let rows = kind.list.iter().map(|&(id, title, size)| {
            json!({
                "id": id,
                "title": title,
                "name": bare(title),
                "size": size,
                "users": users.get(&(kind.key, id)).copied().unwrap_or(0),
                "active": id == kind.active,
                "wornBy": worn.get(&id).filter(|_| kind.key == "items"),
            })
        });
        out[kind.key] = rows.collect();
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles_and_their_tags() {
        assert_eq!(tags("Maps {1,b}"), ["1", "b"]);
        assert_eq!(tags("Maps { } {2}"), ["2"]);
        assert!(tags("Maps {a b}").is_empty() && tags("Maps {").is_empty());
        assert_eq!(bare("  {1} Maps  {2} late "), "Maps late");
        assert_eq!(shown_version(false, "3_30_ruthless"), "3.30 (ruthless)");
    }
}
