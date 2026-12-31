use std::collections::BTreeSet;

use redux_core::{PassiveSpec, Result};
use serde_json::{json, Value};

use crate::session::progress::{lines_in_use, points_of_line};
use super::tree_words::NodeType;
use super::{wrong, Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[
    ("get_build", get_build),
    ("list_classes", list_classes),
    ("list_specs", list_specs),
    ("spec_alloc", spec_alloc),
    ("get_notes", get_notes),
    ("get_skills_options", get_skills_options),
    ("jewel_radii", jewel_radii),
];

/// The first id of the passives a cluster jewel adds.
pub(super) const CLUSTER_NODES: u32 = 0x10000;

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct PointsUsed {
    pub used: u32,
    pub ascendancy: u32,
    pub secondary: u32,
    pub sockets: u32,
    pub weapon_sets: [u32; 3],
}

impl PointsUsed {
    pub fn spent(&self) -> i64 {
        i64::from(self.used) - self.shared(3)
    }

    /// Points that count more than once, because one point buys a passive in every weapon set.
    fn shared(&self, sets: usize) -> i64 {
        let most = self.weapon_sets.iter().max().copied().unwrap_or(0);
        self.weapon_sets.iter().take(sets).map(|&n| i64::from(n)).sum::<i64>() - i64::from(most)
    }
}

pub(super) fn taken(spec: &PassiveSpec) -> BTreeSet<u32> {
    spec.allocated.iter().chain(spec.weapon_set_nodes.iter().flatten()).copied().collect()
}

impl Read<'_> {
    pub(super) fn points_used(&self, spec: &PassiveSpec) -> Result<PointsUsed> {
        let words = self.words_of(spec)?;
        let mut out = PointsUsed::default();
        for id in taken(spec) {
            let Some(node) = words.nodes.get(&id) else {
                out.used += u32::from(id >= CLUSTER_NODES);
                continue;
            };
            if matches!(node.kind, NodeType::ClassStart | NodeType::AscendClassStart) || node.is_free_allocate {
                continue;
            }
            match node.ascendancy_name.as_deref() {
                Some(_) if node.is_multiple_choice_option => {}
                Some(name) => {
                    let secondary = words.is_alternate(name);
                    out.secondary += u32::from(secondary);
                    out.ascendancy += u32::from(!secondary || !self.is_poe2());
                }
                None => out.used += 1,
            }
            out.sockets += u32::from(node.kind == NodeType::Socket);
        }
        if self.is_poe2() {
            out.weapon_sets = [0, 1, 2].map(|set| spec.weapon_set_nodes[set].len() as u32);
        }
        Ok(out)
    }

    pub(super) fn weapon_set_count(&self, points: &PointsUsed) -> Result<u32> {
        let third = self.is_poe2()
            && (points.weapon_sets[2] > 0
                || self.build.active_item_set_ref().is_some_and(|set| set.weapon_set == 3)
                || self.has_flag("AdditionalWeaponSet")?);
        Ok(if third { 3 } else { 2 })
    }

    pub(super) fn class_names(&self, spec: &PassiveSpec) -> Result<(Option<String>, String)> {
        let words = self.words_of(spec)?;
        let class = words.class(spec.class_id);
        let ascendancy = class.and_then(|class| class.ascendancy(spec.ascend_class_id));
        Ok((class.map(|class| class.name.clone()), ascendancy.map_or_else(|| "None".into(), |own| own.name.clone())))
    }
}

pub(super) struct ExtraPoints {
    pub always: f64,
    pub optional: f64,
    pub to_weapon_sets: f64,
    /// Holds the PoE1 point for killing all bandits.
    pub for_bandits: bool,
}

impl Read<'_> {
    pub(super) fn extra_points(&self) -> Result<ExtraPoints> {
        let (mut always, mut to_weapon_sets) = (0.0, 0.0);
        for (count, for_sets) in lines_in_use(self.engine, self.build).iter().filter_map(|line| points_of_line(line)) {
            *if for_sets { &mut to_weapon_sets } else { &mut always } += count as f64;
        }
        if !self.is_poe2() {
            let kept_all_alive = matches!(self.config_text("bandit")?.as_deref(), Some("Alira" | "Kraityn" | "Oak"));
            return Ok(ExtraPoints { always: always + if kept_all_alive { 0.0 } else { 1.0 }, optional: 0.0, to_weapon_sets: 0.0, for_bandits: !kept_all_alive });
        }
        let on = |name: &str| Ok::<_, redux_core::Error>(if self.config_is_on(name)? { 1.0 } else { 0.0 });
        let logbook = on("logbookPassivePoint")?;
        Ok(ExtraPoints {
            always: always + logbook + on("fishPassivePoint")?,
            optional: on("martyrPassivePoint")?,
            to_weapon_sets: to_weapon_sets + logbook,
            for_bandits: false,
        })
    }
}

pub(super) struct Act {
    pub level: i64,
    pub quest_points: i64,
}

const fn act(level: i64, quest_points: i64) -> Act {
    Act { level, quest_points }
}

pub(super) const POE1_ACTS: [Act; 11] =
    [act(1, 0), act(12, 2), act(22, 4), act(32, 6), act(40, 7), act(44, 9), act(50, 12), act(54, 15), act(60, 18), act(64, 20), act(67, 23)];
pub(super) const POE2_ACTS: [Act; 7] = [act(1, 0), act(16, 4), act(33, 8), act(46, 12), act(54, 16), act(61, 20), act(65, 24)];
pub(super) const POE2_WEAPON_SET_POINTS: f64 = 24.0;

fn lab_advice(level: i64) -> &'static str {
    match level {
        ..=32 => "",
        33..=54 => "\nLabyrinth: Normal Lab",
        55..=67 => "\nLabyrinth: Cruel Lab",
        68..=74 => "\nLabyrinth: Merciless Lab",
        75..=89 => "\nLabyrinth: Uber Lab",
        _ => "",
    }
}

/// How far a character with these points is, in words, and the act.
fn progress(poe2: bool, points: &PointsUsed, weapon_sets: u32, extra: i64, optional: i64) -> (String, String) {
    let acts: &[Act] = if poe2 { &POE2_ACTS } else { &POE1_ACTS };
    let used = i64::from(points.used) + 1 - points.shared(weapon_sets as usize);
    let mut found = (0, 1, 0);
    for (place, act) in acts.iter().enumerate() {
        let last = place + 1 == acts.len();
        let extra = match (poe2, last) {
            (true, true) => extra + optional,
            // The point for killing all bandits comes at the end of act 2.
            (false, _) if place < 2 => 0,
            _ => extra,
        };
        let level = (used - act.quest_points - extra).max(act.level).min(100);
        found = (place, level, extra);
        if acts.get(place + 1).is_none_or(|next| level <= next.level) {
            break;
        }
    }
    let (place, level, extra) = found;
    let advice = lab_advice(level);
    if poe2 {
        let name = if place + 1 == acts.len() { "Endgame".to_string() } else { format!("Act {}", place + 1) };
        (format!("Required Level: {level}\nEstimated Progress:\nAct: {name}\nExtra Skillpoints: {extra}{advice}"), name)
    } else {
        let playing = level < 90 && place < 10;
        let number = if playing { (place + 1).to_string() } else { "Endgame".to_string() };
        let name = if playing { format!("Act {number}") } else { number.clone() };
        let quests = acts[place].quest_points;
        (format!("Required Level: {level}\nEstimated Progress:\nAct: {number}\nQuestpoints: {quests}\nExtra Skillpoints: {extra}{advice}"), name)
    }
}

pub(super) fn get_build(read: &Read) -> Result<Value> {
    let (spec, poe2, session) = (read.spec()?, read.is_poe2(), read.session);
    let import = read.build.unread.get("").and_then(|root| root.xml.iter().find(|xml| xml.starts_with("<Import ")));
    let is_linked = import.and_then(|xml| super::path::attribute(xml, "lastCharacterHash")).is_some_and(|hash| !hash.is_empty());
    let points = read.points_used(spec)?;
    let ExtraPoints { always: extra, optional, to_weapon_sets, .. } = read.extra_points()?;
    let weapon_sets = read.weapon_set_count(&points)?;
    let (text, act) = progress(poe2, &points, weapon_sets, extra as i64, optional as i64);
    let own_points = if poe2 { POE2_WEAPON_SET_POINTS } else { 0.0 };
    let (class, ascendancy) = read.class_names(spec)?;
    let secondary = spec.secondary_ascend_class_id.unwrap_or(0);
    let words = read.words_of(spec)?;
    let secondary_name = words.alternates.iter().find(|own| own.place == secondary).map(|own| own.name.as_str());
    let mut shown = if spec.ascend_class_id == 0 { class.as_deref().unwrap_or_default() } else { &ascendancy }.to_string();
    if let Some(name) = secondary_name.filter(|_| !poe2) {
        shown.push_str(&format!(" + {name}"));
    }
    let app = if poe2 { "Path of Building (PoE2)" } else { "Path of Building" };
    Ok(json!({
        "points": {
            "used": points.spent(),
            "max": 99.0 + if poe2 { POE2_WEAPON_SET_POINTS } else { 23.0 } + extra + optional,
            "ascUsed": points.ascendancy,
            "ascMax": 8,
            "weaponSet1Used": points.weapon_sets[0],
            "weaponSet2Used": points.weapon_sets[1],
            "weaponSet3Used": points.weapon_sets[2],
            "weaponSetCount": weapon_sets,
            "weaponSetMax": own_points + to_weapon_sets,
            "socketsUsed": points.sockets,
            "requiredLevelText": text,
            "act": act,
        },
        "name": session.name,
        "file": session.file,
        "level": read.build.level,
        "levelAuto": read.unread_attr("Build", "characterLevelAutoMode") == Some("true"),
        "classId": spec.class_id,
        "className": class,
        "ascendClassId": spec.ascend_class_id,
        "ascendClassName": ascendancy,
        "secondaryAscendClassId": secondary,
        "secondaryAscendClassName": secondary_name.or_else(|| spec.secondary_ascend_class_id.map(|_| "None")),
        "mainSocketGroup": read.build.main_socket_group,
        "treeVersion": read.version_of(spec),
        "rev": session.rev,
        "generation": session.generation,
        "checkpointScope": session.checkpoint_scope,
        "unsaved": session.unsaved,
        "findingsRev": session.findings_rev,
        "title": format!("{} ({shown}) - {app}", session.name),
        "targetVersion": read.build.target_version,
        "characterLinked": is_linked,
    }))
}

fn list_classes(read: &Read) -> Result<Value> {
    let words = match read.param_text("version") {
        Some(version) => read.tree_words(version)?,
        None => read.words_of(read.spec()?)?,
    };
    let classes = words.classes.iter().map(|class| {
        let [strength, dexterity, intelligence] = class.attributes;
        let ascendancies: Vec<Value> =
            class.ascendancies.iter().zip(1..).map(|(own, id)| json!({ "id": id, "name": own.name, "internalId": own.internal_id })).collect();
        json!({ "id": class.id, "name": class.name, "ascendancies": ascendancies, "str": strength, "dex": dexterity, "int": intelligence })
    });
    let secondary: Vec<Value> = words.alternates.iter().map(|own| json!({ "id": own.place, "name": own.name })).collect();
    Ok(json!({ "classes": classes.collect::<Vec<_>>(), "secondaryAscendancies": secondary }))
}

fn list_specs(read: &Read) -> Result<Value> {
    let specs = read.build.specs.iter().zip(1..).map(|(spec, index)| {
        let (class, ascendancy) = read.class_names(spec)?;
        Ok(json!({
            "index": index,
            "title": spec.title.as_deref().unwrap_or("Default"),
            "className": class,
            "ascendClassName": (ascendancy != "None").then_some(ascendancy),
            "pointsUsed": read.points_used(spec)?.used,
            "treeVersion": read.version_of(spec),
            "active": index == read.build.active_spec,
        }))
    });
    Ok(json!({ "specs": specs.collect::<Result<Vec<_>>>()?, "activeSpec": read.build.active_spec }))
}

fn spec_alloc(read: &Read) -> Result<Value> {
    let index = read.param_number("index");
    let spec = index.and_then(|index| read.build.specs.get((index as usize).checked_sub(1)?));
    let (Some(index), Some(spec)) = (index, spec) else {
        let given = read.params.get("index").map_or_else(|| "nil".to_string(), |own| own.as_str().map_or_else(|| own.to_string(), str::to_string));
        return Err(wrong(format!("unknown spec index {given}")));
    };
    let mut ids = taken(spec);
    if index as usize == read.build.active_spec.max(1) {
        ids.extend(read.granted_sockets(read.engine.tree_for_build(read.build)));
    }
    let mut masteries: Vec<_> = spec.mastery_effects.iter().filter(|(id, _)| ids.contains(id)).collect();
    masteries.sort();
    let masteries: Vec<Value> = masteries.into_iter().map(|(id, effect)| json!({ "id": id, "effect": effect })).collect();
    Ok(json!({ "index": index, "allocatedNodes": ids, "masteries": masteries }))
}

fn get_notes(read: &Read) -> Result<Value> {
    Ok(json!({ "text": super::sets::shown_text(&read.build.notes) }))
}

fn get_skills_options(read: &Read) -> Result<Value> {
    let own = |name: &str| read.unread_attr("Skills", name);
    let quality = own("defaultGemQuality").and_then(|text| text.parse::<f64>().ok()).unwrap_or(0.0);
    let kinds: &[&str] = if read.is_poe2() { &["ALL", "LINEAGE", "NORMAL"] } else { &["ALL", "NORMAL", "EXCEPTIONAL"] };
    Ok(json!({
        "defaultGemLevel": own("defaultGemLevel").unwrap_or("normalMaximum"),
        "defaultGemQuality": quality.clamp(0.0, 23.0),
        "sortGemsByDPS": own("sortGemsByDPS") != Some("false"),
        "sortGemsByDPSField": own("sortGemsByDPSField").unwrap_or("CombinedDPS"),
        "showSupportGemTypes": own("showSupportGemTypes").unwrap_or("ALL"),
        "showLegacyGems": own("showLegacyGems") == Some("true"),
        "sortFields": ["FullDPS", "CombinedDPS", "TotalDPS", "AverageDamage", "TotalDot", "BleedDPS", "IgniteDPS", "TotalPoisonDPS", "TotalEHP"],
        "supportTypes": kinds,
    }))
}

struct Radius {
    inner: f64,
    outer: f64,
    colour: &'static str,
    label: &'static str,
}

const fn radius(inner: f64, outer: f64, colour: &'static str, label: &'static str) -> Radius {
    Radius { inner, outer, colour, label }
}

const POE2_DISTANCE_SCALE: f64 = 0.84;

const POE2_RADII: [Radius; 16] = [
    radius(0.0, 1000.0, "^xBB6600", "Small"),
    radius(0.0, 1150.0, "^x66FFCC", "Medium"),
    radius(0.0, 1300.0, "^x2222CC", "Large"),
    radius(0.0, 1500.0, "^xC100FF", "Very Large"),
    radius(650.0, 950.0, "^xD35400", "Variable"),
    radius(800.0, 1100.0, "^x66FFCC", "Variable"),
    radius(950.0, 1250.0, "^x2222CC", "Variable"),
    radius(1100.0, 1400.0, "^xC100FF", "Variable"),
    radius(1250.0, 1550.0, "^x0B9300", "Variable"),
    radius(1400.0, 1700.0, "^xFFCC00", "Variable"),
    radius(1650.0, 1950.0, "^xFF6600", "Variable"),
    radius(1800.0, 2100.0, "^x0099FF", "Variable"),
    radius(0.0, 1400.0, "^xBB6600", "Increased Small"),
    radius(0.0, 1610.0, "^x66FFCC", "Increased Medium"),
    radius(0.0, 1820.0, "^x2222CC", "Increased Large"),
    radius(0.0, 2100.0, "^xC100FF", "Increased Very Large"),
];

const POE1_RADII: [Radius; 10] = [
    radius(0.0, 960.0, "^xBB6600", "Small"),
    radius(0.0, 1440.0, "^x66FFCC", "Medium"),
    radius(0.0, 1800.0, "^x2222CC", "Large"),
    radius(0.0, 2400.0, "^xC100FF", "Very Large"),
    radius(0.0, 2880.0, "^x0B9300", "Massive"),
    radius(960.0, 1320.0, "^xD35400", "Variable"),
    radius(1320.0, 1680.0, "^x66FFCC", "Variable"),
    radius(1680.0, 2040.0, "^x2222CC", "Variable"),
    radius(2040.0, 2400.0, "^xC100FF", "Variable"),
    radius(2400.0, 2880.0, "^x0B9300", "Variable"),
];

const POE1_OLD_RADII: [Radius; 8] = [
    radius(0.0, 800.0, "^xBB6600", "Small"),
    radius(0.0, 1200.0, "^x66FFCC", "Medium"),
    radius(0.0, 1500.0, "^x2222CC", "Large"),
    radius(850.0, 1100.0, "^xD35400", "Variable"),
    radius(1150.0, 1400.0, "^x66FFCC", "Variable"),
    radius(1450.0, 1700.0, "^x2222CC", "Variable"),
    radius(1750.0, 2000.0, "^xC100FF", "Variable"),
    radius(1750.0, 2000.0, "^xC100FF", "Variable"),
];

fn radii_of(poe2: bool, version: &str) -> (&'static [Radius], f64) {
    let mut parts = version.split('_').map(|part| part.parse::<u32>().unwrap_or(0));
    let before_3_16 = (parts.next().unwrap_or(0), parts.next().unwrap_or(0)) < (3, 16);
    match (poe2, before_3_16) {
        (true, _) => (&POE2_RADII, POE2_DISTANCE_SCALE),
        (false, true) => (&POE1_OLD_RADII, 1.0),
        (false, false) => (&POE1_RADII, 1.0),
    }
}

impl Read<'_> {
    /// The nearest and farthest distance of a jewel radius, counted from 1.
    pub(super) fn radius_at(&self, index: usize) -> Option<(f64, f64)> {
        let (radii, scale) = radii_of(self.is_poe2(), self.version_of(self.build.active_spec_ref()?));
        radii.get(index.checked_sub(1)?).map(|own| (own.inner * scale, own.outer * scale))
    }
}

fn jewel_radii(read: &Read) -> Result<Value> {
    let (radii, scale) = radii_of(read.is_poe2(), read.version_of(read.spec()?));
    let rows: Vec<Value> =
        radii.iter().map(|own| json!({ "inner": own.inner * scale, "outer": own.outer * scale, "color": own.colour, "label": own.label })).collect();
    Ok(json!({ "radii": rows }))
}
