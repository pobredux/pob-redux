use std::path::{Path, PathBuf};

use redux_core::{parse_build_xml, share_code, write_build_xml, Build, ConfigSet, Game, ItemSet, PassiveSpec, Result, SavedNumbers, SkillSet};
use serde_json::{json, Value};

use redux_calc::Refit;

use super::gear::MAINS;
use super::tree::TreeHistory;
use super::{failed, whole, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("new_build", new_build),
    ("load_build_xml", load_xml),
    ("load_build_code", |s, p| s.open(&share_code::decode(text(p, "code")?)?, p["name"].as_str().unwrap_or("Imported build"), None)),
    ("load_build_file", |s, p| {
        let path = Path::new(text(p, "path")?);
        s.open(&std::fs::read_to_string(path)?, &name_of(path), Some(path.into()))
    }),
    ("save_build_xml", |s, _| Ok(json!({ "xml": s.saved_xml()?, "fileModified": s.file_stamp, "unsaved": s.unsaved }))),
    ("save_build_code", |s, _| Ok(json!({ "code": share_code::encode(&s.saved_xml()?)? }))),
    ("save_build_file", save_file),
    ("set_build_name", set_name),
    ("set_build_file", |s, p| {
        let path = absolute(&p["path"])?;
        (s.name, s.file) = (name_of(&path), Some(path));
        s.answer("get_build")
    }),
    ("set_notes", |s, p| {
        let notes = p["text"].as_str().unwrap_or_default().to_string();
        s.note(|build| build.notes = notes)?;
        Ok(json!({ "ok": true }))
    }),
];

const MAINS_SECTION: &str = "<WeaponSetSkills";
const TREE_LINK: &str = "https://www.pathofexile.com/passive-skill-tree/";

fn text<'a>(params: &'a Value, name: &str) -> Result<&'a str> {
    params[name].as_str().filter(|text| !text.is_empty()).ok_or_else(|| failed(format!("params.{name} is required")))
}

fn name_of(path: &Path) -> String {
    path.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default()
}

fn absolute(path: &Value) -> Result<PathBuf> {
    let path = path.as_str().map(PathBuf::from).filter(|path| path.is_absolute());
    path.ok_or_else(|| failed("params.path must be an absolute path"))
}

fn modified(path: &Path) -> Option<u64> {
    let time = std::fs::metadata(path).ok()?.modified().ok()?;
    u64::try_from(time.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis()).ok()
}

/// Writes beside the file first, so a failed write leaves the old build.
fn write_file(path: &Path, xml: &str) -> Result<()> {
    let mut beside = path.as_os_str().to_owned();
    beside.push(".saving");
    let beside = PathBuf::from(beside);
    let written = std::fs::write(&beside, xml).and_then(|()| std::fs::rename(&beside, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&beside);
    }
    Ok(written?)
}

/// Takes the main skill of each weapon set out of the save's own section, by group id.
fn take_mains(build: &mut Build) {
    let sections = &mut build.unread.entry(String::new()).or_default().xml;
    let Some(at) = sections.iter().position(|section| section.starts_with(MAINS_SECTION)) else { return };
    let section = sections.remove(at);
    let number = |entry: &str, name: &str| entry.split_once(&format!(" {name}=\""))?.1.split('"').next()?.parse::<u32>().ok();
    let mut mains = Vec::new();
    for entry in section.split("<Main").skip(1) {
        let Some(((set, group), of)) = number(entry, "skillSet").zip(number(entry, "group")).zip(number(entry, "set")) else { continue };
        let set = build.skill_sets.iter().find(|own| own.id == set);
        if let Some(group) = set.and_then(|own| own.groups.get((group as usize).checked_sub(1)?)) {
            mains.push((group.id.to_string(), of.to_string()));
        }
    }
    build.unread.entry(MAINS.into()).or_default().attrs = mains;
}

pub(super) fn put_mains(build: &mut Build) {
    let Some(mut mains) = build.unread.remove(MAINS).filter(|mains| !mains.attrs.is_empty()) else { return };
    mains.attrs.sort_by(|(_, one), (_, other)| one.cmp(other));
    let mut section = format!("{MAINS_SECTION}>");
    for set in &build.skill_sets {
        for (index, group) in set.groups.iter().enumerate() {
            for (_, of) in mains.attrs.iter().filter(|(own, _)| *own == group.id.to_string()) {
                section.push_str(&format!("<Main skillSet=\"{}\" group=\"{}\" set=\"{of}\"/>", set.id, index + 1));
            }
        }
    }
    section.push_str("</WeaponSetSkills>");
    build.unread.entry(String::new()).or_default().xml.push(section);
}

/// Some exported builds list one set twice; the last one counts.
fn drop_repeats<T>(sets: &mut Vec<T>, id: impl Fn(&T) -> u32) {
    let ids: Vec<u32> = sets.iter().map(id).collect();
    let mut index = 0;
    sets.retain(|_| {
        index += 1;
        !ids[index..].contains(&ids[index - 1])
    });
}

pub(super) fn fill_gaps(build: &mut Build, version: Option<&str>) {
    drop_repeats(&mut build.item_sets, |set| set.id);
    drop_repeats(&mut build.skill_sets, |set| set.id);
    drop_repeats(&mut build.config_sets, |set| set.id);
    if build.item_sets.is_empty() {
        let saved = |name: &str| build.unread.get("Items")?.attrs.iter().find(|(own, _)| own == name).map(|(_, value)| value.as_str());
        let second = if saved("useSecondWeaponSet") == Some("true") { 2 } else { 1 };
        let weapon_set = saved("weaponSet").and_then(|set| set.parse().ok()).unwrap_or(second);
        build.item_sets.push(ItemSet { id: 1, weapon_set, ..Default::default() });
    }
    if build.skill_sets.is_empty() {
        build.skill_sets.push(SkillSet { id: 1, ..Default::default() });
    }
    if build.config_sets.is_empty() {
        build.config_sets.push(ConfigSet { id: 1, ..Default::default() });
    }
    if build.specs.is_empty() {
        build.specs.push(PassiveSpec { tree_version: version.map(str::to_string), ..Default::default() });
    }
    for spec in &mut build.specs {
        let link = spec.unread.xml.iter().find(|xml| xml.starts_with("<URL")).and_then(|xml| xml.split_once('>')?.1.split('<').next());
        if let Some(linked) = link.filter(|_| spec.allocated.is_empty()).and_then(|link| PassiveSpec::decode_poe1_url(link).ok()) {
            (spec.class_id, spec.ascend_class_id) = (linked.class_id, linked.ascend_class_id);
            (spec.allocated, spec.mastery_effects) = (linked.allocated, linked.mastery_effects);
        }
    }
    let first = |known: bool, first: Option<u32>, own: u32| if known { own } else { first.unwrap_or(1) };
    build.active_item_set = first(build.item_sets.iter().any(|set| set.id == build.active_item_set), build.item_sets.first().map(|set| set.id), build.active_item_set);
    build.active_skill_set = first(build.skill_sets.iter().any(|set| set.id == build.active_skill_set), build.skill_sets.first().map(|set| set.id), build.active_skill_set);
    build.active_config_set = first(build.config_sets.iter().any(|set| set.id == build.active_config_set), build.config_sets.first().map(|set| set.id), build.active_config_set);
    build.active_spec = build.active_spec.clamp(1, build.specs.len());
}

impl Session {
    pub(super) fn start_empty(&mut self) -> Result<()> {
        let mut build = Build::empty(self.engine.game());
        build.player_stats.clear();
        fill_gaps(&mut build, self.engine.latest_tree_version());
        if self.options.gem_quality != 0.0 {
            let skills = build.unread.entry("Skills".into()).or_default();
            skills.attrs.push(("defaultGemQuality".into(), self.options.gem_quality.to_string()));
        }
        let tree = self.engine.tree();
        let class = tree.classes.first().map_or(0, |class| class.id);
        if let Some(spec) = build.specs.first_mut() {
            spec.class_id = class;
            spec.allocated.extend(tree.class_start(class).map(|start| tree.node(start).id));
        }
        self.hold(build, "Unnamed build", None)
    }

    pub(super) fn open(&mut self, xml: &str, name: &str, file: Option<PathBuf>) -> Result<Value> {
        let build = self.parsed(xml)?;
        self.hold(build, name, file)?;
        self.answer("get_build")
    }

    fn parsed(&self, xml: &str) -> Result<Build> {
        let mut build = parse_build_xml(xml)?;
        if build.game != self.engine.game() {
            return Err(failed("that build is for the other game"));
        }
        build.player_stats.clear();
        fill_gaps(&mut build, self.engine.latest_tree_version());
        Ok(build)
    }

    /// Opens a build at the level it has, with no help from a party.
    pub(super) fn open_alone(&mut self, xml: &str, name: &str) -> Result<()> {
        let mut build = self.parsed(xml)?;
        super::party::empty(&mut build);
        if let Some(own) = build.unread.get_mut("Build") {
            own.attrs.retain(|(name, _)| name != super::progress::AUTO_LEVEL);
        }
        self.hold(build, name, None)
    }

    fn hold(&mut self, build: Build, name: &str, file: Option<PathBuf>) -> Result<()> {
        self.build = build;
        redux_calc::number_groups(&mut self.build);
        self.charm_limits.clear();
        self.companion = Default::default();
        self.party_is_off = false;
        take_mains(&mut self.build);
        super::path::take_paths(&mut self.build);
        self.undo.clear();
        self.redo.clear();
        self.name_gems();
        self.renew_clusters();
        super::calcs::take_gods(&mut self.build);
        super::calcs::start_on_main_skill(&mut self.build);
        let before = self.build.clone();
        self.refit = Refit::Opened;
        let settled = self.settle(&before);
        self.refit = Refit::InUse;
        settled?;
        self.trees = self.build.specs.iter().map(TreeHistory::new).collect();
        self.file_stamp = file.as_deref().and_then(modified);
        (self.name, self.file) = (name.into(), file);
        self.attribute = redux_core::spec::AttributeChoice::Str;
        self.unsaved = false;
        self.revision += 1;
        self.generation += 1;
        self.root = self.generation;
        Ok(())
    }

    fn renew_clusters(&mut self) {
        if self.game() != Game::Poe1 {
            return;
        }
        let shown = self.build.active_spec;
        for index in 0..self.build.specs.len() {
            let version = self.build.specs[index].tree_version.clone();
            self.build.active_spec = index + 1;
            redux_calc::move_old_cluster_sockets(&mut self.build, self.engine.tree_of_version(version.as_deref()), Some(self.engine.bases()));
        }
        self.build.active_spec = shown;
    }

    pub fn saved_xml(&self) -> Result<String> {
        // A build with a hired mercenary has no native numbers yet, and saves without them.
        let numbers = self.engine.numbers().unwrap_or_else(|_| SavedNumbers::default());
        let mut build = self.build.clone();
        for spec in &mut build.specs {
            spec.unread.xml.retain(|xml| !xml.starts_with("<URL"));
            spec.unread.xml.push(format!("<URL>{TREE_LINK}{}</URL>", spec.encode_poe1_url_payload()));
        }
        super::config::without_defaults(&mut build, self.engine.words().config()?);
        redux_calc::order_removed_groups(&mut build);
        put_mains(&mut build);
        write_build_xml(&build, &numbers)
    }
}

/// Unsaved work wins over the file; a saved copy gives way to a file that changed after it.
fn load_xml(session: &mut Session, params: &Value) -> Result<Value> {
    let path = params["path"].as_str().map(PathBuf::from);
    let (stamp, unsaved) = (params["fileModified"].as_u64(), params["unsaved"].as_bool());
    if let Some(path) = path.as_deref().filter(|own| unsaved != Some(true) && stamp.is_some() && modified(own).is_some_and(|own| Some(own) != stamp)) {
        let newer = std::fs::read_to_string(path).map_err(Into::into).and_then(|xml| session.open(&xml, &name_of(path), Some(path.into())));
        if newer.is_ok() {
            return newer;
        }
    }
    let is_file = path.is_some();
    let answer = session.open(text(params, "xml")?, params["name"].as_str().unwrap_or("Imported build"), path)?;
    if unsaved != Some(true) {
        return Ok(answer);
    }
    session.unsaved = true;
    if is_file && stamp.is_some() {
        session.file_stamp = stamp;
    }
    session.answer("get_build")
}

fn new_build(session: &mut Session, params: &Value) -> Result<Value> {
    let tree = session.engine.tree();
    let asked = |names: [&str; 2]| names.iter().map(|name| &params[*name]).find(|value| !value.is_null() && value.as_str() != Some("")).cloned();
    let is = |value: &Value, id: u32, name: &str| whole(value).map_or_else(|| value.as_str().is_some_and(|own| own.eq_ignore_ascii_case(name)), |own| own == id);
    let mut class = None;
    if let Some(wanted) = asked(["classId", "class"]) {
        let own = tree.classes.iter().find(|class| is(&wanted, class.id, &class.name));
        class = Some(own.ok_or_else(|| failed(format!("Unknown class {wanted}; list_classes gives the valid names and ids.")))?);
    }
    let mut ascendancy = None;
    if let Some(wanted) = asked(["ascendClassId", "ascendancy"]) {
        let classes = tree.classes.iter().filter(|own| class.is_none_or(|class| class.id == own.id));
        let mut found = classes.filter_map(|class| Some((class, class.ascendancies.iter().find(|own| is(&wanted, own.id, &own.name))?)));
        if is(&wanted, 0, "none") {
            ascendancy = Some(0);
        } else {
            let (own_class, own) = found.next().ok_or_else(|| failed(format!("Unknown ascendancy {wanted}; list_classes gives the valid names and ids.")))?;
            (class, ascendancy) = (Some(own_class), Some(own.id));
        }
    }
    let mut secondary = None;
    if let Some(wanted) = asked(["secondaryAscendClassId", "bloodline"]) {
        let own = tree.secondary_ascendancies.iter().find(|own| is(&wanted, own.id, &own.name)).map(|own| own.id);
        let own = own.or_else(|| is(&wanted, 0, "none").then_some(0));
        secondary = Some(own.ok_or_else(|| failed(format!("Unknown bloodline {wanted}; list_classes gives secondaryAscendancies.")))?);
    }
    let class = class.map(|class| class.id);
    session.start_empty()?;
    session.name = params["name"].as_str().filter(|name| !name.is_empty()).unwrap_or("Unnamed build").into();
    if class.is_some() || ascendancy.is_some() || secondary.is_some() {
        session.call("select_class", &json!({ "classId": class, "ascendClassId": ascendancy, "secondaryAscendClassId": secondary, "resetTree": true }))?;
    }
    if matches!(params["withoutRewards"], Value::Null | Value::Bool(false)) {
        session.start_build_with_rewards()?;
    }
    let usual = session.options.level.clamp(1.0, 100.0);
    if !params["level"].is_null() {
        session.call("set_level", params)?;
    } else if usual != 1.0 {
        session.call("set_level", &json!({ "level": usual }))?;
        session.unsaved = false;
    }
    session.answer("get_build")
}

fn save_file(session: &mut Session, params: &Value) -> Result<Value> {
    let asked = if params["path"].is_null() { None } else { Some(absolute(&params["path"])?) };
    let path = asked.clone().or_else(|| session.file.clone()).ok_or_else(|| failed("build has no file name; pass params.path"))?;
    if params["auto"] == true && (params["generation"].as_u64() != Some(session.generation) || !session.unsaved) {
        return Ok(json!({ "skipped": "current" }));
    }
    if params["auto"] == true && modified(&path) != session.file_stamp {
        return Ok(json!({ "skipped": "changed" }));
    }
    let xml = session.saved_xml()?;
    write_file(&path, &xml)?;
    if asked.is_some() {
        (session.name, session.file) = (name_of(&path), Some(path.clone()));
    }
    session.unsaved = false;
    session.file_stamp = modified(&path);
    session.saves += 1;
    let mut answer = json!({ "ok": true, "path": session.file.as_ref().map(|path| path.to_string_lossy()), "unsaved": false });
    if params["snapshot"] == true {
        answer["snapshot"] = json!({ "xml": xml, "fileModified": session.file_stamp, "unsaved": false });
        answer["generation"] = json!(session.generation);
        answer["rev"] = json!(session.revision);
    }
    Ok(answer)
}

fn set_name(session: &mut Session, params: &Value) -> Result<Value> {
    let name = params["name"].as_str().map(str::trim).filter(|name| !name.is_empty()).ok_or_else(|| failed("params.name is required"))?;
    if name.contains(|c: char| "\\/:*?\"<>|".contains(c) || c.is_control()) {
        return Err(failed("a build name cannot contain \\ / : * ? \" < > |"));
    }
    if let Some(old) = &session.file {
        let new = old.with_file_name(format!("{name}.xml"));
        if new != *old {
            if new.exists() {
                return Err(failed(format!("a build named {name} already exists in that folder")));
            }
            if old.exists() {
                std::fs::rename(old, &new)?;
            }
            session.file = Some(new);
        }
    }
    session.name = name.into();
    session.answer("get_build")
}
