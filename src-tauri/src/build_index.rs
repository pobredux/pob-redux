use serde::{Deserialize, Serialize};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

const MAX_BUILD_BYTES: u64 = 16 * 1024 * 1024;
const MAX_THREADS: usize = 4;

#[derive(Serialize, Clone, Default, Debug, PartialEq)]
pub(crate) struct BuildDetail {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) main_skill: Option<String>,
    pub(crate) skills: Vec<String>,
    pub(crate) uniques: Vec<String>,
    pub(crate) notables: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) character: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) realm: Option<String>,
}

pub(crate) enum Event<'a> {
    Open { name: &'a str, attrs: &'a str, empty: bool },
    Close(&'a str),
    Text(&'a str),
}

pub(crate) struct Events<'a> {
    rest: &'a str,
}

pub(crate) fn events(xml: &str) -> Events<'_> {
    Events { rest: xml }
}

fn tag_end(tag: &str) -> usize {
    let mut quote = None;
    for (i, b) in tag.bytes().enumerate() {
        match quote {
            Some(q) if b == q => quote = None,
            Some(_) => {}
            None if b == b'"' || b == b'\'' => quote = Some(b),
            None if b == b'>' => return i,
            None => {}
        }
    }
    tag.len()
}

impl<'a> Iterator for Events<'a> {
    type Item = Event<'a>;

    fn next(&mut self) -> Option<Event<'a>> {
        loop {
            let rest = self.rest;
            if rest.is_empty() {
                return None;
            }
            if !rest.starts_with('<') {
                let end = rest.find('<').unwrap_or(rest.len());
                self.rest = &rest[end..];
                return Some(Event::Text(&rest[..end]));
            }
            let skipped = [("<!--", "-->"), ("<?", "?>"), ("<![CDATA[", "]]>")].iter().find(|(open, _)| rest.starts_with(open));
            if let Some((_, close)) = skipped {
                let end = rest.find(close).map_or(rest.len(), |i| i + close.len());
                self.rest = &rest[end..];
                continue;
            }
            let end = tag_end(rest);
            self.rest = &rest[(end + 1).min(rest.len())..];
            let inner = &rest[1..end];
            if let Some(name) = inner.strip_prefix('/') {
                return Some(Event::Close(name.trim()));
            }
            let (inner, empty) = match inner.strip_suffix('/') {
                Some(i) => (i, true),
                None => (inner, false),
            };
            let split = inner.find(char::is_whitespace).unwrap_or(inner.len());
            return Some(Event::Open { name: &inner[..split], attrs: &inner[split..], empty });
        }
    }
}

pub(crate) fn unescape(text: &str) -> Cow<'_, str> {
    if !text.contains('&') {
        return Cow::Borrowed(text);
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        let entity = rest.find(';').filter(|end| *end <= 10).map(|end| &rest[1..end]);
        let ch = entity.and_then(|e| match e {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            _ => {
                let code = e.strip_prefix('#')?;
                let n = match code.strip_prefix(['x', 'X']) {
                    Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                    None => code.parse().ok()?,
                };
                char::from_u32(n)
            }
        });
        match (ch, entity) {
            (Some(c), Some(e)) => {
                out.push(c);
                rest = &rest[e.len() + 2..];
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    Cow::Owned(out)
}

pub(crate) fn attr<'a>(attrs: &'a str, name: &str) -> Option<Cow<'a, str>> {
    let mut rest = attrs;
    loop {
        let eq = rest.find('=')?;
        let key = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let quote = after.chars().next().filter(|c| *c == '"' || *c == '\'')?;
        let body = &after[1..];
        let end = body.find(quote)?;
        if key == name {
            return Some(unescape(&body[..end]));
        }
        rest = &body[end + 1..];
    }
}

fn number<T: std::str::FromStr>(attrs: &str, name: &str) -> Option<T> {
    attr(attrs, name)?.trim().parse().ok()
}

fn enabled(attrs: &str) -> bool {
    attr(attrs, "enabled").is_none_or(|v| v != "false")
}

struct Gem {
    name: String,
    support: bool,
    enabled: bool,
}

struct Group {
    enabled: bool,
    main_active: usize,
    gems: Vec<Gem>,
}

impl Group {
    fn actives(&self) -> Vec<&str> {
        let mut list = Vec::new();
        for gem in self.gems.iter().filter(|gem| gem.enabled && !gem.support) {
            list.push(gem.name.as_str());
            // A PoE1 Vaal gem grants the Vaal skill and then the skill it is based on.
            list.extend(gem.name.strip_prefix("Vaal "));
        }
        list
    }
}

fn gem(attrs: &str) -> Option<Gem> {
    let name = attr(attrs, "nameSpec").map(|n| n.trim().to_string()).filter(|n| !n.is_empty())?;
    let support = match attr(attrs, "gemId").filter(|id| !id.is_empty()) {
        Some(id) => id.rsplit('/').next().is_some_and(|last| last.starts_with("Support")),
        None => attr(attrs, "skillId").is_some_and(|id| id.starts_with("Support")),
    };
    Some(Gem { name, support, enabled: enabled(attrs) })
}

fn unique_name(text: &str) -> Option<String> {
    let mut lines = text.lines().map(str::trim).filter(|l| !l.is_empty());
    let rarity = lines.find_map(|l| l.strip_prefix("Rarity:"))?.trim();
    if !rarity.eq_ignore_ascii_case("UNIQUE") && !rarity.eq_ignore_ascii_case("RELIC") {
        return None;
    }
    lines.next().map(|name| unescape(name).into_owned())
}

fn push_new(list: &mut Vec<String>, name: &str) {
    if !list.iter().any(|n| n == name) {
        list.push(name.to_string());
    }
}

pub(crate) type NodeNames = HashMap<u32, String>;

pub(crate) fn parse(xml: &str, node_names: impl FnOnce(&str) -> Option<Arc<NodeNames>>) -> BuildDetail {
    let mut main_group = 1usize;

    let mut active_skill_set = 1u32;
    let mut skill_set: Option<u32> = None;
    let mut in_group = false;
    let mut groups: Vec<Group> = Vec::new();

    let mut active_spec = 1usize;
    let mut spec = 0usize;
    let mut in_active_spec = false;
    let mut nodes = String::new();
    let mut tree_version: Option<String> = None;

    let mut active_item_set = 1u32;
    let mut item_set: Option<u32> = None;
    let mut saw_item_set = false;
    let mut pending_item: Option<u32> = None;
    let mut unique_items: Vec<(u32, String)> = Vec::new();
    let mut set_slots: Vec<u32> = Vec::new();
    let mut loose_slots: Vec<u32> = Vec::new();
    let mut socketed: Vec<u32> = Vec::new();

    let mut detail = BuildDetail::default();

    for event in events(xml) {
        match event {
            Event::Open { name, attrs, empty } => match name {
                "Import" => {
                    let text = |name| attr(attrs, name).map(Cow::into_owned).filter(|v| !v.is_empty());
                    detail.character = text("lastCharacterHash");
                    detail.realm = text("lastRealm");
                }
                "Build" => main_group = number(attrs, "mainSocketGroup").unwrap_or(1),
                "Skills" => active_skill_set = number(attrs, "activeSkillSet").unwrap_or(1),
                "SkillSet" if !empty => skill_set = Some(number(attrs, "id").unwrap_or(1)),
                "Skill" if skill_set.is_none_or(|id| id == active_skill_set) => {
                    in_group = !empty;
                    groups.push(Group { enabled: enabled(attrs), main_active: number(attrs, "mainActiveSkill").unwrap_or(1), gems: Vec::new() });
                }
                "Gem" if in_group => {
                    if let (Some(g), Some(group)) = (gem(attrs), groups.last_mut()) {
                        group.gems.push(g);
                    }
                }
                "Tree" => active_spec = number(attrs, "activeSpec").unwrap_or(1),
                "Spec" => {
                    spec += 1;
                    in_active_spec = spec == active_spec;
                    if in_active_spec {
                        nodes = attr(attrs, "nodes").map(Cow::into_owned).unwrap_or_default();
                        tree_version = attr(attrs, "treeVersion").map(Cow::into_owned);
                        in_active_spec = !empty;
                    }
                }
                "Socket" if in_active_spec => socketed.extend(number::<u32>(attrs, "itemId")),
                "Items" => active_item_set = number(attrs, "activeItemSet").unwrap_or(1),
                "Item" if !empty => pending_item = number(attrs, "id"),
                "ItemSet" => {
                    saw_item_set = true;
                    item_set = (!empty).then(|| number(attrs, "id").unwrap_or(1));
                }
                "Slot" => {
                    let id = number::<u32>(attrs, "itemId").filter(|id| *id > 0);
                    match item_set {
                        Some(set) if set == active_item_set => set_slots.extend(id),
                        Some(_) => {}
                        None => loose_slots.extend(id),
                    }
                }
                _ => {}
            },
            Event::Close(name) => match name {
                "SkillSet" => skill_set = None,
                "Skill" => in_group = false,
                "Spec" => in_active_spec = false,
                "ItemSet" => item_set = None,
                "Item" => pending_item = None,
                _ => {}
            },
            Event::Text(text) => {
                if let Some(id) = pending_item.take() {
                    unique_items.extend(unique_name(text).map(|name| (id, name)));
                }
            }
        }
    }

    if let Some(group) = groups.get(main_group.clamp(1, groups.len().max(1)) - 1) {
        let list = group.actives();
        detail.main_skill = list.get(group.main_active.clamp(1, list.len().max(1)) - 1).map(|s| s.to_string());
    }
    for group in groups.iter().filter(|g| g.enabled) {
        for name in group.actives() {
            push_new(&mut detail.skills, name);
        }
    }

    let worn: HashSet<u32> = if saw_item_set { set_slots } else { loose_slots }.into_iter().chain(socketed).collect();
    for (id, name) in &unique_items {
        if worn.contains(id) {
            push_new(&mut detail.uniques, name);
        }
    }

    let version = tree_version.filter(|v| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'));
    if let Some(names) = version.and_then(|v| node_names(&v)) {
        for id in nodes.split(',').filter_map(|n| n.trim().parse::<u32>().ok()) {
            if let Some(name) = names.get(&id) {
                push_new(&mut detail.notables, name);
            }
        }
    }

    detail
}

#[derive(Deserialize)]
struct TreeFile {
    nodes: HashMap<String, TreeNode>,
}

#[derive(Deserialize)]
struct TreeNode {
    #[serde(default)]
    name: Option<String>,
    #[serde(default, rename = "isNotable")]
    notable: bool,
    #[serde(default, rename = "isKeystone")]
    keystone: bool,
}

fn read_node_names(tree_json: &Path) -> Option<NodeNames> {
    let file: TreeFile = serde_json::from_slice(&std::fs::read(tree_json).ok()?).ok()?;
    Some(
        file.nodes
            .into_iter()
            .filter(|(_, n)| n.notable || n.keystone)
            .filter_map(|(id, n)| Some((id.parse().ok()?, n.name?)))
            .collect(),
    )
}

#[derive(Clone, Copy, PartialEq)]
struct Stamp {
    modified: Option<SystemTime>,
    len: u64,
}

type TreeSlot = Arc<std::sync::OnceLock<Option<Arc<NodeNames>>>>;

#[derive(Default)]
pub(crate) struct BuildIndex {
    files: Mutex<HashMap<PathBuf, (Stamp, BuildDetail)>>,
    trees: Mutex<HashMap<PathBuf, TreeSlot>>,
}

impl BuildIndex {
    fn node_names(&self, pob_root: &Path, version: &str) -> Option<Arc<NodeNames>> {
        let path = pob_root.join("TreeData").join(version).join("tree.json");
        let cell = {
            let mut map = self.trees.lock().unwrap();
            map.entry(path.clone()).or_insert_with(|| Arc::new(std::sync::OnceLock::new())).clone()
        };
        cell.get_or_init(|| read_node_names(&path).map(Arc::new)).clone()
    }

    fn read(&self, path: &Path, pob_root: &Path) -> BuildDetail {
        match std::fs::read(path) {
            Ok(bytes) => parse(&String::from_utf8_lossy(&bytes), |version| self.node_names(pob_root, version)),
            Err(_) => BuildDetail::default(),
        }
    }

    pub(crate) fn scan(&self, root: &Path, pob_root: &Path) -> HashMap<String, BuildDetail> {
        let mut found: Vec<(PathBuf, Stamp)> = Vec::new();
        if root.is_dir() {
            for entry in walkdir::WalkDir::new(root).into_iter().flatten() {
                if !entry.file_type().is_file() || entry.path().extension().and_then(|e| e.to_str()) != Some("xml") {
                    continue;
                }
                let Ok(md) = entry.metadata() else { continue };
                found.push((entry.into_path(), Stamp { modified: md.modified().ok(), len: md.len() }));
            }
        }

        let misses: Vec<(PathBuf, Stamp)> = {
            let files = self.files.lock().unwrap();
            found.iter().filter(|(path, stamp)| files.get(path).is_none_or(|(cached, _)| cached != stamp)).cloned().collect()
        };

        let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).min(MAX_THREADS);
        let chunk = misses.len().div_ceil(threads).max(8);
        let parsed: Vec<(PathBuf, Stamp, BuildDetail)> = std::thread::scope(|scope| {
            let workers: Vec<_> = misses
                .chunks(chunk)
                .map(|part| {
                    scope.spawn(move || {
                        part.iter()
                            .map(|(path, stamp)| {
                                let detail = if stamp.len > MAX_BUILD_BYTES { BuildDetail::default() } else { self.read(path, pob_root) };
                                (path.clone(), *stamp, detail)
                            })
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            workers.into_iter().flat_map(|w| w.join().unwrap_or_default()).collect()
        });

        let mut files = self.files.lock().unwrap();
        for (path, stamp, detail) in parsed {
            files.insert(path, (stamp, detail));
        }
        let seen: HashSet<&PathBuf> = found.iter().map(|(path, _)| path).collect();
        files.retain(|path, _| seen.contains(path) || !path.starts_with(root));
        found
            .iter()
            .filter_map(|(path, _)| Some((path.to_string_lossy().to_string(), files.get(path)?.1.clone())))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const POE2: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
	<Build level="92" mainSocketGroup="2" className="Warrior" ascendClassName="Titan">
		<PlayerStat value="1234.5" stat="Life"/>
	</Build>
	<Tree activeSpec="2">
		<Spec treeVersion="0_5" nodes="1,2"><Sockets><Socket itemId="9" nodeId="7"/></Sockets></Spec>
		<Spec nodes="10,20,30,40" treeVersion="0_5">
			<Sockets><Socket itemId="3" nodeId="77"/></Sockets>
		</Spec>
	</Tree>
	<Skills activeSkillSet="2">
		<SkillSet id="1">
			<Skill mainActiveSkill="1" enabled="true"><Gem nameSpec="Wrong Set" gemId="Metadata/Items/Gems/SkillGemWrong" enabled="true"/></Skill>
		</SkillSet>
		<SkillSet id="2">
			<Skill mainActiveSkill="1" enabled="true">
				<Gem gemId="Metadata/Items/Gems/SkillGemLeapSlam" skillId="LeapSlamPlayer" nameSpec="Leap Slam" enabled="true"/>
			</Skill>
			<Skill enabled="true" mainActiveSkill="2">
				<Gem gemId="Metadata/Items/Gems/SupportGemFistOfWarTwo" skillId="FistOfWarSupportPlayerTwo" nameSpec="Fist of War II" enabled="true"/>
				<Gem gemId="Metadata/Items/Gems/SkillGemOff" skillId="OffPlayer" nameSpec="Switched Off" enabled="false"/>
				<Gem gemId="Metadata/Items/Gems/SkillGemAscendancySupportingFire" skillId="SupportingFirePlayer" nameSpec="Supporting Fire" enabled="true"/>
				<Gem enabled="true" nameSpec="Dominus&apos; Grasp" skillId="GraspPlayer" gemId="Metadata/Items/Gem/SkillGemGrasp"/>
				<Gem skillId="ThornsPlayer" enabled="true"/>
			</Skill>
			<Skill enabled="false" mainActiveSkill="1">
				<Gem gemId="Metadata/Items/Gems/SkillGemIdle" nameSpec="Idle Skill" enabled="true"/>
			</Skill>
		</SkillSet>
	</Skills>
	<Items activeItemSet="2">
		<Item id="1">
			Rarity: UNIQUE
Unworn Unique
Some Base
		</Item>
		<Item variant="2" id="2">
			Rarity: UNIQUE
Atziri&apos;s Disdain
Gold Circlet
			<ModRange range="0.5" id="1"/>
		</Item>
		<Item id="3">
			Rarity: UNIQUE
Socketed Jewel
Ruby
		</Item>
		<Item id="4">
			Rarity: RARE
Rare Thing
Base
		</Item>
		<ItemSet id="1"><Slot name="Helmet" itemId="1"/></ItemSet>
		<ItemSet id="2">
			<Slot itemId="2" name="Helmet"/>
			<Slot itemId="4" name="Gloves"/>
			<Slot itemId="0" name="Boots"/>
		</ItemSet>
	</Items>
</PathOfBuilding2>"#;

    fn names(version: &str) -> Option<Arc<NodeNames>> {
        assert_eq!(version, "0_5");
        Some(Arc::new(HashMap::from([(20, "Polymathy".to_string()), (40, "Zealot's Oath".to_string()), (2, "Other Spec".to_string())])))
    }

    #[test]
    fn reads_the_active_sets_of_a_build() {
        let d = parse(POE2, names);
        assert_eq!(d.main_skill.as_deref(), Some("Dominus' Grasp"));
        assert_eq!(d.skills, ["Leap Slam", "Supporting Fire", "Dominus' Grasp"]);
        assert_eq!(d.uniques, ["Atziri's Disdain", "Socketed Jewel"]);
        assert_eq!(d.notables, ["Polymathy", "Zealot's Oath"]);
    }

    #[test]
    fn reads_a_build_without_sets() {
        let xml = r#"<PathOfBuilding><Build mainSocketGroup="1"/>
<Skills><Skill mainActiveSkill="2"><Gem nameSpec="Vaal Reap" skillId="VaalReap"/><Gem nameSpec="Efficacy" skillId="SupportEfficacy"/><Gem nameSpec="Vortex" skillId="Vortex"/></Skill></Skills>
<Tree activeSpec="1"><Spec treeVersion="../x" nodes="1"/></Tree>
<Items><Item id="5">Rarity: RELIC
Headhunter
Leather Belt</Item><Slot name="Belt" itemId="5"/></Items></PathOfBuilding>"#;
        let d = parse(xml, |_| panic!("an unsafe tree version must not be looked up"));
        assert_eq!(d.main_skill.as_deref(), Some("Reap"));
        assert_eq!(d.skills, ["Vaal Reap", "Reap", "Vortex"]);
        assert_eq!(d.uniques, ["Headhunter"]);
        assert!(d.notables.is_empty());
    }

    #[test]
    fn reads_the_character_a_build_came_from() {
        let d = parse(r#"<PathOfBuilding2><Import lastRealm="PoE2" lastCharacterHash="ab12" exportParty="false"/></PathOfBuilding2>"#, |_| None);
        assert_eq!((d.character.as_deref(), d.realm.as_deref()), (Some("ab12"), Some("PoE2")));
        let d = parse(r#"<PathOfBuilding2><Import lastCharacterHash="" exportParty="false"/></PathOfBuilding2>"#, |_| None);
        assert_eq!((d.character, d.realm), (None, None));
    }

    #[test]
    fn survives_broken_input() {
        for xml in ["", "<", "<Build", "<Build mainSocketGroup=\"9\"><Skills><Skill><Gem nameSpec=\"A\"", "&#xZZ; <Item id=\"1\">Rarity: UNIQUE", "<Spec nodes='1,2' treeVersion='0_5'>"] {
            parse(xml, |_| None);
        }
        assert_eq!(unescape("a &amp; b &#65;&#x42; &bogus; &"), "a & b AB &bogus; &");
        assert_eq!(attr(" a='1' b = \"x>y\" ", "b").as_deref(), Some("x>y"));
    }
}
