use quick_xml::events::{BytesDecl, BytesEnd, BytesStart, BytesText, Event};
use quick_xml::{Reader, Writer, XmlVersion};
use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::item::{parse_item_text, Item};
use crate::spec::{AttributeChoice, NodeOverride, PassiveSpec};
use crate::{Error, Game, NodeId, Result};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ConfigValue {
    Bool(bool),
    Number(f64),
    String(String),
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct CustomModBlock {
    pub title: String,
    pub enabled: bool,
    pub text: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ConfigSet {
    pub id: u32,
    pub title: String,
    pub inputs: FxHashMap<String, ConfigValue>,
    pub placeholders: FxHashMap<String, ConfigValue>,
    pub custom_mods: Vec<CustomModBlock>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Gem {
    pub gem_id: String,
    pub skill_id: String,
    pub variant_id: Option<String>,
    pub name_spec: String,
    pub level: u32,
    pub corrupt_level: i32,
    pub corrupted: bool,
    pub quality: u32,
    pub count: u32,
    pub enabled: bool,
    pub enable_global: [bool; 2],
    pub skill_part: Option<u32>,
    pub skill_stage_count: Option<u32>,
    #[serde(default)]
    pub stat_sets: Vec<(String, u32)>,
    pub skill_minion: Option<String>,
    pub skill_minion_item_set: Option<u32>,
    pub skill_minion_skill: Option<u32>,
    pub skill_mine_count: Option<u32>,
    pub imbued: bool,
    #[serde(default)]
    pub borrowed_from: Option<BorrowedSocket>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BorrowedSocket {
    pub slot: String,
    pub place_in_slot: usize,
    pub place_in_group: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SocketGroup {
    pub id: u32,
    pub label: String,
    pub slot: Option<String>,
    pub source: Option<String>,
    pub enabled: bool,
    pub include_in_full_dps: bool,
    pub main_active_skill: u32,
    pub excluded_weapon_sets: [bool; 3],
    pub gems: Vec<Gem>,
}

impl SocketGroup {
    pub fn weapon_set(&self, active: u32) -> u32 {
        let allowed = |set: u32| {
            !self
                .excluded_weapon_sets
                .get(set.saturating_sub(1) as usize)
                .copied()
                .unwrap_or(false)
        };
        if allowed(active) {
            return active;
        }
        (1..=3).find(|&set| allowed(set)).unwrap_or(active)
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SkillSet {
    pub id: u32,
    pub title: Option<String>,
    pub groups: Vec<SocketGroup>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ItemSet {
    pub id: u32,
    pub title: String,
    pub weapon_set: u32,
    pub slots: FxHashMap<String, u32>,
    pub active_slots: FxHashMap<String, bool>,
    pub body_runes: Vec<(String, String)>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Build {
    pub game: Game,
    pub level: u32,
    pub class_name: String,
    pub ascend_class_name: String,
    pub main_socket_group: u32,
    pub target_version: String,
    pub bandit: Option<String>,
    pub pantheon_major: Option<String>,
    pub pantheon_minor: Option<String>,
    pub active_spec: usize,
    pub specs: Vec<PassiveSpec>,
    pub active_skill_set: u32,
    pub skill_sets: Vec<SkillSet>,
    pub active_item_set: u32,
    pub items: FxHashMap<u32, Item>,
    pub item_sets: Vec<ItemSet>,
    pub active_config_set: u32,
    pub config_sets: Vec<ConfigSet>,
    pub notes: String,
    pub player_stats: FxHashMap<String, f64>,
    pub party_auras: String,
    pub spectres: Vec<String>,
    pub beasts: Vec<String>,
}

impl Build {
    pub fn empty(game: Game) -> Self {
        Self {
            game,
            level: 1,
            class_name: String::new(),
            ascend_class_name: String::new(),
            main_socket_group: 1,
            target_version: match game {
                Game::Poe1 => "3_0".into(),
                Game::Poe2 => "0_1".into(),
            },
            bandit: None,
            pantheon_major: None,
            pantheon_minor: None,
            active_spec: 1,
            specs: Vec::new(),
            active_skill_set: 1,
            skill_sets: Vec::new(),
            active_item_set: 1,
            items: FxHashMap::default(),
            item_sets: Vec::new(),
            active_config_set: 1,
            config_sets: Vec::new(),
            notes: String::new(),
            player_stats: FxHashMap::default(),
            party_auras: String::new(),
            spectres: Vec::new(),
            beasts: Vec::new(),
        }
    }

    pub fn active_spec_ref(&self) -> Option<&PassiveSpec> {
        let idx = self.active_spec.saturating_sub(1);
        self.specs.get(idx).or_else(|| self.specs.first())
    }

    pub fn active_item_set_ref(&self) -> Option<&ItemSet> {
        self.item_sets
            .iter()
            .find(|s| s.id == self.active_item_set)
            .or_else(|| self.item_sets.first())
    }

    pub fn active_skill_set_ref(&self) -> Option<&SkillSet> {
        self.skill_sets
            .iter()
            .find(|s| s.id == self.active_skill_set)
            .or_else(|| self.skill_sets.first())
    }

    pub fn active_config_set_ref(&self) -> Option<&ConfigSet> {
        self.config_sets
            .iter()
            .find(|s| s.id == self.active_config_set)
            .or_else(|| self.config_sets.first())
    }

    pub fn main_group_index(&self) -> usize {
        let groups = self.active_skill_set_ref().map_or(0, |set| set.groups.len());
        (self.main_socket_group as usize).min(groups).saturating_sub(1)
    }

    pub fn main_group_ref(&self) -> Option<&SocketGroup> {
        self.active_skill_set_ref()?.groups.get(self.main_group_index())
    }

    pub fn active_weapon_set(&self) -> u32 {
        self.group_weapon_set(self.main_group_ref())
    }

    pub fn group_weapon_set(&self, group: Option<&SocketGroup>) -> u32 {
        let selected = self.active_item_set_ref().map_or(1, |set| set.weapon_set);
        group.map_or(selected, |g| g.weapon_set(selected))
    }

    pub fn select_loadout(
        &mut self,
        loadout: Option<&str>,
        level: Option<u32>,
        main_socket_group: Option<u32>,
    ) {
        if let Some(lvl) = level {
            if lvl > 0 {
                self.level = lvl;
            }
        }
        if let Some(msg) = main_socket_group {
            if msg > 0 {
                self.main_socket_group = msg;
            }
        }
        let Some(name) = loadout.map(str::trim).filter(|s| !s.is_empty()) else {
            return;
        };
        if name.eq_ignore_ascii_case("Default") {
            return;
        }
        let target_tags = extract_loadout_tags(name);
        let bare_target = strip_loadout_tags(name);

        let title_matches = |title: &str| -> bool {
            let trimmed = title.trim();
            if trimmed.eq_ignore_ascii_case(name) {
                return true;
            }
            if !target_tags.is_empty() {
                let tags = extract_loadout_tags(trimmed);
                if target_tags.iter().any(|t| tags.contains(t)) {
                    return true;
                }
            }
            let bare = strip_loadout_tags(trimmed);
            !bare.is_empty() && bare.eq_ignore_ascii_case(&bare_target)
        };

        // PoB resolves a shared {tag} to the last set that carries it, and a plain title to the first.
        let pick = |titles: Vec<&str>| -> Option<usize> {
            let tagged = |title: &&str| extract_loadout_tags(title).iter().any(|t| target_tags.contains(t));
            titles.iter().rposition(tagged).or_else(|| titles.iter().position(|t| title_matches(t)))
        };

        if let Some(idx) = pick(self.specs.iter().map(|s| s.title.as_deref().unwrap_or("")).collect()) {
            self.active_spec = idx + 1;
        }
        if let Some(idx) = pick(self.item_sets.iter().map(|s| s.title.as_str()).collect()) {
            self.active_item_set = self.item_sets[idx].id;
        }
        if let Some(idx) = pick(self.skill_sets.iter().map(|s| s.title.as_deref().unwrap_or("")).collect()) {
            self.active_skill_set = self.skill_sets[idx].id;
        }
        if let Some(idx) = pick(self.config_sets.iter().map(|s| s.title.as_str()).collect()) {
            self.active_config_set = self.config_sets[idx].id;
        }
    }

    pub fn equipped_items(&self) -> Vec<(&str, &Item)> {
        let mut out = Vec::new();
        let Some(set) = self.active_item_set_ref() else {
            return out;
        };
        let ws = self.active_weapon_set();
        let mageblood_flasks: usize = set
            .slots
            .get("Belt")
            .and_then(|id| self.items.get(id))
            .and_then(|belt| {
                for line in belt.all_mod_lines() {
                    let l = line.text.to_ascii_lowercase();
                    if l.contains("leftmost") && l.contains("magic utility flasks constantly apply") {
                        for tok in l.split_whitespace() {
                            if let Ok(n) = tok.parse::<usize>() {
                                return Some(n);
                            }
                        }
                        return Some(4);
                    }
                }
                None
            })
            .unwrap_or(0);
        let mut mageblood_used = 0usize;
        let mut mageblood_slots: [bool; 5] = [false; 5];
        if mageblood_flasks > 0 {
            for (idx, active_flag) in mageblood_slots.iter_mut().enumerate() {
                let sname = match idx {
                    0 => "Flask 1",
                    1 => "Flask 2",
                    2 => "Flask 3",
                    3 => "Flask 4",
                    _ => "Flask 5",
                };
                if let Some(&fid) = set.slots.get(sname) {
                    if let Some(flask) = self.items.get(&fid) {
                        let bn = flask.base_name.to_ascii_lowercase();
                        let is_utility = !bn.contains("life flask")
                            && !bn.contains("mana flask")
                            && !bn.contains("hybrid flask");
                        if flask.rarity == crate::ItemRarity::Magic && is_utility {
                            *active_flag = true;
                            mageblood_used += 1;
                            if mageblood_used >= mageblood_flasks {
                                break;
                            }
                        }
                    }
                }
            }
        }

        for (slot, &item_id) in &set.slots {
            if item_id == 0 {
                continue;
            }
            if !slot_active_for_weapon_set(slot, ws) || self.lacks_abyssal_socket(set, slot) {
                continue;
            }
            if slot.starts_with("Flask") || slot.starts_with("Charm") {
                let mb_active = match slot.as_str() {
                    "Flask 1" => mageblood_slots[0],
                    "Flask 2" => mageblood_slots[1],
                    "Flask 3" => mageblood_slots[2],
                    "Flask 4" => mageblood_slots[3],
                    "Flask 5" => mageblood_slots[4],
                    _ => false,
                };
                let constant = || {
                    self.items.get(&item_id).is_some_and(|item| {
                        item.all_mod_lines().any(|l| l.text.to_ascii_lowercase().contains("applies its effect constantly"))
                    })
                };
                if !mb_active && set.active_slots.get(slot) != Some(&true) && !constant() {
                    continue;
                }
            } else if let Some(&active) = set.active_slots.get(slot) {
                if !active {
                    continue;
                }
            }
            if let Some(item) = self.items.get(&item_id) {
                out.push((slot.as_str(), self.reflected_ring(set, slot, item)));
            }
        }
        out.extend(self.active_jewels().into_iter().map(|(_, item)| ("Jewel", item)));
        out
    }

    fn lacks_abyssal_socket(&self, set: &ItemSet, slot: &str) -> bool {
        let Some((parent, number)) = slot.split_once(" Abyssal Socket ") else {
            return false;
        };
        let sockets = |item: &Item| -> usize {
            item.all_mod_lines()
                .filter_map(|line| {
                    let lower = line.text.trim().to_ascii_lowercase();
                    lower.strip_prefix("has ")?.split_once(" abyssal socket")?.0.parse::<usize>().ok()
                })
                .sum()
        };
        let parent = set.slots.get(parent).and_then(|id| self.items.get(id));
        parent.map_or(0, sockets) < number.trim().parse().unwrap_or(1)
    }

    fn reflected_ring<'a>(&'a self, set: &ItemSet, slot: &str, item: &'a Item) -> &'a Item {
        let reflects = |item: &Item| item.name.contains("Kalandra's Touch");
        let opposite = match slot {
            "Ring 1" => "Ring 2",
            "Ring 2" => "Ring 1",
            _ => return item,
        };
        let other = set.slots.get(opposite).and_then(|id| self.items.get(id));
        other.filter(|other| reflects(item) && !reflects(other)).unwrap_or(item)
    }

    fn item_granted_sockets(&self, spec: &PassiveSpec) -> Vec<NodeId> {
        if self.game != Game::Poe2 || !spec.jewel_sockets.keys().any(|node| ITEM_GRANTED_SOCKETS.contains(node)) {
            return Vec::new();
        }
        let open = |node: &NodeId| {
            spec.allocated.contains(node) || spec.weapon_set_nodes.iter().any(|set| set.contains(node))
        };
        let jewels = spec.jewel_sockets.iter().filter(|(node, _)| open(node)).filter_map(|(_, id)| self.items.get(id));
        let equipped = self.active_item_set_ref().into_iter().flat_map(|set| {
            let weapon_set = self.active_weapon_set();
            let in_use = move |slot: &str| slot_active_for_weapon_set(slot, weapon_set);
            set.slots.iter().filter(move |(slot, _)| in_use(slot)).filter_map(|(_, id)| self.items.get(id))
        });
        let mut out = Vec::new();
        for line in equipped.chain(jewels).flat_map(Item::all_mod_lines) {
            let Some(grant) = line.text.strip_prefix("Allocates ") else { continue };
            if grant == "Zarokh's Gift" {
                out.push(ZAROKHS_GIFT);
            } else if let Some((count, rest)) = grant.split_once(' ') {
                if rest.to_ascii_lowercase().starts_with("sinister jewel socket") {
                    out.extend(VOICES_SOCKETS.iter().take(count.parse().unwrap_or(0)));
                }
            }
        }
        out
    }

    pub fn active_jewels(&self) -> Vec<(NodeId, &Item)> {
        let Some(spec) = self.active_spec_ref() else {
            return Vec::new();
        };
        let granted = self.item_granted_sockets(spec);
        let mut sockets: Vec<(NodeId, u32)> = spec
            .jewel_sockets
            .iter()
            .filter(|(node, _)| {
                granted.contains(node)
                    || spec.allocated.contains(node)
                    || spec.weapon_set_nodes.iter().any(|set| set.contains(node))
            })
            .map(|(&node, &item)| (node, item))
            .collect();
        sockets.sort_unstable();
        let mut used: FxHashMap<&str, u32> = FxHashMap::default();
        sockets
            .into_iter()
            .filter_map(|(node, id)| Some((node, self.items.get(&id)?)))
            .filter(|(_, item)| {
                let Some(limit) = item.limit else {
                    return true;
                };
                let key = if item.base_name.contains("Timeless") { "Historic" } else { item.name.as_str() };
                let count = used.entry(key).or_insert(0);
                *count += 1;
                *count <= limit
            })
            .collect()
    }
}

// Sinister sockets come from items, so the spec never lists them as allocated.
const ZAROKHS_GIFT: NodeId = 11184;
const VOICES_SOCKETS: [NodeId; 5] = [62152, 26178, 23960, 39087, 3367];
pub const ITEM_GRANTED_SOCKETS: [NodeId; 6] = [3367, 11184, 23960, 26178, 39087, 62152];

fn extract_loadout_tags(title: &str) -> Vec<String> {
    let mut tags = Vec::new();
    let mut rest = title;
    while let Some(open) = rest.find('{') {
        let after = &rest[open + 1..];
        let Some(close) = after.find('}') else {
            break;
        };
        for part in after[..close].split(',') {
            let tok = part.trim();
            if !tok.is_empty() {
                tags.push(tok.to_ascii_lowercase());
            }
        }
        rest = &after[close + 1..];
    }
    tags
}

fn strip_loadout_tags(title: &str) -> String {
    let mut out = String::with_capacity(title.len());
    let mut depth = 0usize;
    let mut bracket = 0usize;
    for ch in title.chars() {
        match ch {
            '{' => depth += 1,
            '}' => depth = depth.saturating_sub(1),
            '[' if out.trim().is_empty() => bracket += 1,
            ']' if bracket > 0 => bracket -= 1,
            _ if depth == 0 && bracket == 0 => out.push(ch),
            _ => {}
        }
    }
    out.trim().to_string()
}

fn slot_active_for_weapon_set(slot: &str, weapon_set: u32) -> bool {
    let slot_set = if slot.ends_with(" Set 3") {
        3
    } else if slot.ends_with(" Swap") {
        2
    } else if slot.starts_with("Weapon ") {
        1
    } else {
        return true;
    };
    slot_set == weapon_set
}

pub fn parse_build_xml(xml: &str) -> Result<Build> {
    let game = Game::of_build_xml(xml)
        .ok_or_else(|| Error::InvalidData("missing PathOfBuilding root element".into()))?;
    let mut build = Build::empty(game);
    let mut reader = Reader::from_str(xml);

    let mut in_spec = false;
    let mut in_removed_group = false;
    let mut in_notes = false;
    let mut in_custom_mod = false;
    let mut legacy_custom_mods: FxHashMap<u32, String> = FxHashMap::default();
    let mut in_party_auras = false;
    let mut current_item: Option<(u32, String, FxHashMap<u32, f64>)> = None;
    let mut current_override: Option<(u32, NodeOverride)> = None;

    loop {
        match reader.read_event()? {
            ev @ (Event::Start(_) | Event::Empty(_)) => {
                let is_empty = matches!(ev, Event::Empty(_));
                let e = match &ev {
                    Event::Start(e) | Event::Empty(e) => e,
                    _ => unreachable!(),
                };
                match e.name().as_ref() {
                    "Build" => {
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "level" => build.level = v.parse().unwrap_or(1),
                                "className" => build.class_name = v,
                                "ascendClassName" => build.ascend_class_name = v,
                                "mainSocketGroup" => build.main_socket_group = v.parse().unwrap_or(1),
                                "targetVersion" => build.target_version = v,
                                "bandit" => build.bandit = Some(v),
                                "pantheonMajorGod" => build.pantheon_major = Some(v),
                                "pantheonMinorGod" => build.pantheon_minor = Some(v),
                                _ => {}
                            }
                        }
                    }
                    kind @ ("Spectre" | "BeastCompanion") => {
                        let list = if kind == "Spectre" { &mut build.spectres } else { &mut build.beasts };
                        for attr in e.attributes().flatten().filter(|a| a.key.as_ref() == "id") {
                            list.push(attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned());
                        }
                    }
                    "PlayerStat" => {
                        let (mut k, mut val) = (None, None);
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                            match attr.key.as_ref() {
                                "stat" => k = Some(v.into_owned()),
                                "value" => val = v.parse::<f64>().ok(),
                                _ => {}
                            }
                        }
                        if let (Some(k), Some(val)) = (k, val) {
                            build.player_stats.insert(k, val);
                        }
                    }
                    "Tree" => {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == "activeSpec" {
                                build.active_spec = attr
                                    .normalized_value(XmlVersion::Explicit1_0)?
                                    .parse()
                                    .unwrap_or(1);
                            }
                        }
                    }
                    "Spec" => {
                        let mut spec = PassiveSpec::default();
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "title" => spec.title = Some(v),
                                "treeVersion" => spec.tree_version = Some(v),
                                "classId" => spec.class_id = v.parse().unwrap_or(0),
                                "ascendClassId" => spec.ascend_class_id = v.parse().unwrap_or(0),
                                "secondaryAscendClassId" => {
                                    spec.secondary_ascend_class_id = v.parse().ok();
                                }
                                "nodes" => {
                                    spec.allocated = v
                                        .split(',')
                                        .filter_map(|s| s.trim().parse::<NodeId>().ok())
                                        .collect();
                                }
                                "masteryEffects" => {
                                    for (n, eff) in parse_masteries(&v) {
                                        spec.mastery_effects.insert(n, eff);
                                    }
                                }
                                _ => {}
                            }
                        }
                        build.specs.push(spec);
                        if !is_empty {
                            in_spec = true;
                        }
                    }
                    "Socket" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            let (mut node, mut item) = (None, None);
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                match attr.key.as_ref() {
                                    "nodeId" => node = v.parse::<u32>().ok(),
                                    "itemId" => item = v.parse::<u32>().ok(),
                                    _ => {}
                                }
                            }
                            if let (Some(n), Some(i)) = (node, item) {
                                spec.jewel_sockets.insert(n, i);
                            }
                        }
                    }
                    "WeaponSet1" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            for attr in e.attributes().flatten() {
                                if attr.key.as_ref() == "nodes" {
                                    let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                    spec.weapon_set_nodes[0].extend(parse_u32_csv(&v));
                                }
                            }
                        }
                    }
                    "WeaponSet2" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            for attr in e.attributes().flatten() {
                                if attr.key.as_ref() == "nodes" {
                                    let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                    spec.weapon_set_nodes[1].extend(parse_u32_csv(&v));
                                }
                            }
                        }
                    }
                    "WeaponSet3" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            for attr in e.attributes().flatten() {
                                if attr.key.as_ref() == "nodes" {
                                    let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                    spec.weapon_set_nodes[2].extend(parse_u32_csv(&v));
                                }
                            }
                        }
                    }
                    "Override" if in_spec => {
                        let mut node = None;
                        let mut over = NodeOverride::default();
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                            match attr.key.as_ref() {
                                "nodeId" => node = v.parse::<u32>().ok(),
                                "dn" => over.name = v.into_owned(),
                                _ => {}
                            }
                        }
                        current_override = node.map(|n| (n, over));
                    }
                    "VariantOverride" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            let (mut node, mut eff) = (None, None);
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                match attr.key.as_ref() {
                                    "nodeId" => node = v.parse::<u32>().ok(),
                                    "effectId" => eff = v.parse::<u32>().ok(),
                                    _ => {}
                                }
                            }
                            if let (Some(n), Some(e_id)) = (node, eff) {
                                spec.variant_overrides.insert(n, e_id);
                            }
                        }
                    }
                    "AttributeOverride" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                let choice = match attr.key.as_ref() {
                                    "strNodes" => Some(AttributeChoice::Str),
                                    "dexNodes" => Some(AttributeChoice::Dex),
                                    "intNodes" => Some(AttributeChoice::Int),
                                    _ => None,
                                };
                                if let Some(ch) = choice {
                                    for nid in parse_u32_csv(&v) {
                                        spec.attribute_overrides.insert(nid, ch);
                                    }
                                }
                            }
                        }
                    }
                    "Items" => {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == "activeItemSet" {
                                build.active_item_set = attr
                                    .normalized_value(XmlVersion::Explicit1_0)?
                                    .parse()
                                    .unwrap_or(1);
                            }
                        }
                    }
                    "Item" => {
                        let mut id = 0u32;
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == "id" {
                                id = attr
                                    .normalized_value(XmlVersion::Explicit1_0)?
                                    .parse()
                                    .unwrap_or(0);
                            }
                        }
                        if !is_empty {
                            current_item = Some((id, String::new(), FxHashMap::default()));
                        }
                    }
                    "ModRange" => {
                        if let Some((_, _, ranges)) = current_item.as_mut() {
                            let (mut mid, mut r) = (None, None);
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                match attr.key.as_ref() {
                                    "id" => mid = v.parse::<u32>().ok(),
                                    "range" => r = v.parse::<f64>().ok(),
                                    _ => {}
                                }
                            }
                            if let (Some(mid), Some(r)) = (mid, r) {
                                ranges.insert(mid, r);
                            }
                        }
                    }
                    "ItemSet" => {
                        let mut set = ItemSet {
                            id: 1,
                            weapon_set: 1,
                            ..Default::default()
                        };
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "id" => set.id = v.parse().unwrap_or(1),
                                "title" => set.title = v,
                                "weaponSet" => set.weapon_set = v.parse().unwrap_or(1),
                                "useSecondWeaponSet" if v == "true" => set.weapon_set = 2,
                                _ => {}
                            }
                        }
                        build.item_sets.push(set);
                    }
                    "Slot" => {
                        if let Some(set) = build.item_sets.last_mut() {
                            let (mut name, mut item_id, mut active) = (None, 0u32, None);
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                match attr.key.as_ref() {
                                    "name" => name = Some(v.into_owned()),
                                    "itemId" => item_id = v.parse().unwrap_or(0),
                                    "active" => active = Some(v == "true"),
                                    _ => {}
                                }
                            }
                            if let Some(name) = name {
                                if let Some(a) = active {
                                    set.active_slots.insert(name.clone(), a);
                                }
                                set.slots.insert(name, item_id);
                            }
                        }
                    }
                    "RuneSlot" => {
                        if let Some(set) = build.item_sets.last_mut() {
                            let (mut slot, mut rune) = (String::new(), String::new());
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                                match attr.key.as_ref() {
                                    "slotName" => slot = v,
                                    "runeName" => rune = v,
                                    _ => {}
                                }
                            }
                            set.body_runes.push((slot, rune));
                        }
                    }
                    "Skills" => {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == "activeSkillSet" {
                                build.active_skill_set = attr
                                    .normalized_value(XmlVersion::Explicit1_0)?
                                    .parse()
                                    .unwrap_or(1);
                            }
                        }
                    }
                    "SkillSet" => {
                        let mut set = SkillSet {
                            id: 1,
                            ..Default::default()
                        };
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "id" => set.id = v.parse().unwrap_or(1),
                                "title" => set.title = Some(v),
                                _ => {}
                            }
                        }
                        build.skill_sets.push(set);
                    }
                    "Skill" => {
                        if build.skill_sets.is_empty() {
                            build.skill_sets.push(SkillSet {
                                id: 1,
                                ..Default::default()
                            });
                        }
                        in_removed_group = false;
                        let mut grp = SocketGroup {
                            enabled: true,
                            main_active_skill: 1,
                            ..Default::default()
                        };
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "id" => grp.id = v.parse().unwrap_or(0),
                                "label" => grp.label = v,
                                "slot" => grp.slot = Some(v),
                                "source" => grp.source = Some(v),
                                "enabled" => grp.enabled = v != "false",
                                "includeInFullDPS" => grp.include_in_full_dps = v == "true",
                                "set1" => grp.excluded_weapon_sets[0] = v == "false",
                                "set2" => grp.excluded_weapon_sets[1] = v == "false",
                                "set3" => grp.excluded_weapon_sets[2] = v == "false",
                                "removed" => in_removed_group = v == "true",
                                "mainActiveSkill" => grp.main_active_skill = v.parse().unwrap_or(1),
                                "imbuedSupport" if !v.is_empty() => grp.gems.push(Gem {
                                    name_spec: v,
                                    level: 1,
                                    count: 1,
                                    enabled: true,
                                    enable_global: [true, false],
                                    imbued: true,
                                    ..Default::default()
                                }),
                                _ => {}
                            }
                        }
                        if let Some(set) = build.skill_sets.last_mut().filter(|_| !in_removed_group) {
                            set.groups.push(grp);
                        }
                    }
                    "Gem" => {
                        if let Some(grp) = build
                            .skill_sets
                            .last_mut()
                            .filter(|_| !in_removed_group)
                            .and_then(|s| s.groups.last_mut())
                        {
                            let mut gem = Gem {
                                level: 1,
                                count: 1,
                                enabled: true,
                                enable_global: [true, false],
                                ..Default::default()
                            };
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                                match attr.key.as_ref() {
                                    "gemId" => gem.gem_id = v,
                                    "skillId" => gem.skill_id = v,
                                    "variantId" => gem.variant_id = Some(v),
                                    "nameSpec" => gem.name_spec = v,
                                    "level" => gem.level = v.parse().unwrap_or(1),
                                    "corruptLevel" => gem.corrupt_level = v.parse().unwrap_or(0),
                                    "corrupted" => gem.corrupted = v == "true",
                                    "quality" => gem.quality = v.parse().unwrap_or(0),
                                    "count" => gem.count = v.parse().unwrap_or(1),
                                    "enabled" => gem.enabled = v != "false",
                                    "enableGlobal1" => gem.enable_global[0] = v == "true",
                                    "enableGlobal2" => gem.enable_global[1] = v == "true",
                                    "skillPart" => gem.skill_part = v.parse().ok(),
                                    "skillStageCount" => gem.skill_stage_count = v.parse().ok(),
                                    "skillMinion" => gem.skill_minion = Some(v),
                                    "skillMinionSkill" => gem.skill_minion_skill = v.parse().ok(),
                                    "skillMineCount" => gem.skill_mine_count = v.parse().ok(),
                                    "skillMinionItemSet" => gem.skill_minion_item_set = v.parse().ok(),
                                    _ => {}
                                }
                            }
                            grp.gems.push(gem);
                        }
                    }
                    "StatSetIndex" => {
                        if let Some(gem) = build
                            .skill_sets
                            .last_mut()
                            .and_then(|s| s.groups.last_mut())
                            .and_then(|g| g.gems.last_mut())
                        {
                            let mut granted_effect = None;
                            let mut idx = None;
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                                match attr.key.as_ref() {
                                    "grantedEffect" => granted_effect = Some(v),
                                    "index" => idx = v.parse::<u32>().ok(),
                                    _ => {}
                                }
                            }
                            gem.stat_sets.extend(granted_effect.zip(idx));
                        }
                    }
                    "Config" => {
                        for attr in e.attributes().flatten() {
                            if attr.key.as_ref() == "activeConfigSet" {
                                build.active_config_set = attr
                                    .normalized_value(XmlVersion::Explicit1_0)?
                                    .parse()
                                    .unwrap_or(1);
                            }
                        }
                    }
                    "ConfigSet" => {
                        let mut cs = ConfigSet {
                            id: 1,
                            ..Default::default()
                        };
                        for attr in e.attributes().flatten() {
                            let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                            match attr.key.as_ref() {
                                "id" => cs.id = v.parse().unwrap_or(1),
                                "title" => cs.title = v,
                                _ => {}
                            }
                        }
                        build.config_sets.push(cs);
                    }
                    "Input" | "Placeholder" => {
                        if let Some(cs) = build.config_sets.last_mut() {
                            let (mut name, mut val) = (None, None);
                            let mut raw_text = String::new();
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?;
                                match attr.key.as_ref() {
                                    "name" => name = Some(v.into_owned()),
                                    "boolean" => val = Some(ConfigValue::Bool(v == "true")),
                                    "number" => {
                                        if let Ok(n) = v.parse::<f64>() {
                                            val = Some(ConfigValue::Number(n));
                                        }
                                    }
                                    "string" => {
                                        val = Some(ConfigValue::String(v.into_owned()));
                                        raw_text = attr.value.to_string();
                                    }
                                    _ => {}
                                }
                            }
                            if name.as_deref() == Some("customMods") {
                                legacy_custom_mods.insert(cs.id, quick_xml::escape::unescape(&raw_text).map_or(raw_text.clone(), |text| text.into_owned()));
                            } else if let (Some(name), Some(val)) = (name, val) {
                                if e.name().as_ref() == "Input" {
                                    cs.inputs.insert(name, val);
                                } else {
                                    cs.placeholders.insert(name, val);
                                }
                            }
                        }
                    }
                    "CustomModifierBlock" => {
                        if let Some(cs) = build.config_sets.last_mut() {
                            let mut blk = CustomModBlock {
                                enabled: true,
                                ..Default::default()
                            };
                            for attr in e.attributes().flatten() {
                                let v = attr.normalized_value(XmlVersion::Explicit1_0)?.into_owned();
                                match attr.key.as_ref() {
                                    "title" => blk.title = v,
                                    "enabled" => blk.enabled = v != "false",
                                    _ => {}
                                }
                            }
                            cs.custom_mods.push(blk);
                            if !is_empty {
                                in_custom_mod = true;
                            }
                        }
                    }
                    "ImportedBuffs" if !is_empty => {
                        in_party_auras = e
                            .attributes()
                            .flatten()
                            .any(|a| a.key.as_ref() == "name" && a.value.as_ref() == "Aura");
                    }
                    "Notes" if !is_empty => {
                        in_notes = true;
                    }
                    _ => {}
                }
            }
            Event::Text(e) => {
                let text = e.xml_content(XmlVersion::Explicit1_0).into_owned();
                if let Some((_, raw, _)) = current_item.as_mut() {
                    raw.push_str(&text);
                } else if let Some((_, over)) = current_override.as_mut() {
                    over.text.push_str(&text);
                } else if in_party_auras {
                    build.party_auras.push_str(&text);
                } else if in_notes {
                    build.notes.push_str(&text);
                } else if in_custom_mod {
                    if let Some(blk) = build
                        .config_sets
                        .last_mut()
                        .and_then(|cs| cs.custom_mods.last_mut())
                    {
                        blk.text.push_str(&text);
                    }
                }
            }
            Event::GeneralRef(e) => {
                let resolved: Option<String> = match e.as_ref() {
                    "apos" => Some("'".to_string()),
                    "quot" => Some("\"".to_string()),
                    "amp" => Some("&".to_string()),
                    "lt" => Some("<".to_string()),
                    "gt" => Some(">".to_string()),
                    _ => e
                        .resolve_char_ref()
                        .ok()
                        .flatten()
                        .map(|ch| ch.to_string()),
                };
                if let Some(s) = resolved {
                    if let Some((_, raw, _)) = current_item.as_mut() {
                        raw.push_str(&s);
                    } else if let Some((_, over)) = current_override.as_mut() {
                        over.text.push_str(&s);
                    } else if in_party_auras {
                        build.party_auras.push_str(&s);
                    } else if in_notes {
                        build.notes.push_str(&s);
                    } else if in_custom_mod {
                        if let Some(blk) = build
                            .config_sets
                            .last_mut()
                            .and_then(|cs| cs.custom_mods.last_mut())
                        {
                            blk.text.push_str(&s);
                        }
                    }
                }
            }
            Event::End(ref e) => match e.name().as_ref() {
                "Spec" => in_spec = false,
                "Override" => {
                    if let (Some((node, over)), Some(spec)) = (current_override.take(), build.specs.last_mut()) {
                        spec.node_overrides.insert(node, over);
                    }
                }
                "Notes" => in_notes = false,
                "ImportedBuffs" => in_party_auras = false,
                "CustomModifierBlock" => in_custom_mod = false,
                "Item" => {
                    if let Some((id, raw, ranges)) = current_item.take() {
                        build.items.insert(id, parse_item_text(id, &raw, ranges));
                    }
                }
                _ => {}
            },
            Event::Eof => break,
            _ => {}
        }
    }

    for cs in &mut build.config_sets {
        if let Some(text) = legacy_custom_mods.remove(&cs.id) {
            if cs.custom_mods.iter().all(|blk| blk.text.trim().is_empty()) {
                cs.custom_mods = vec![CustomModBlock { title: "Default".to_string(), enabled: true, text }];
            }
        }
    }
    Ok(build)
}

pub fn write_build_xml(build: &Build) -> Result<String> {
    let mut writer = Writer::new_with_indent(Vec::new(), b'\t', 1);
    writer.write_event(Event::Decl(BytesDecl::new("1.0", Some("UTF-8"), None)))?;
    let root = build.game.xml_root();
    writer.write_event(Event::Start(BytesStart::new(root)))?;

    let mut b_tag = BytesStart::new("Build");
    let level_s = build.level.to_string();
    let msg_s = build.main_socket_group.to_string();
    b_tag.push_attribute(("level", level_s.as_str()));
    b_tag.push_attribute(("targetVersion", build.target_version.as_str()));
    b_tag.push_attribute(("className", build.class_name.as_str()));
    b_tag.push_attribute(("ascendClassName", build.ascend_class_name.as_str()));
    b_tag.push_attribute(("mainSocketGroup", msg_s.as_str()));
    if let Some(bandit) = &build.bandit {
        b_tag.push_attribute(("bandit", bandit.as_str()));
    }
    if let Some(maj) = &build.pantheon_major {
        b_tag.push_attribute(("pantheonMajorGod", maj.as_str()));
    }
    if let Some(min) = &build.pantheon_minor {
        b_tag.push_attribute(("pantheonMinorGod", min.as_str()));
    }
    if build.spectres.is_empty() && build.beasts.is_empty() {
        writer.write_event(Event::Empty(b_tag))?;
    } else {
        writer.write_event(Event::Start(b_tag))?;
        for (kind, ids) in [("Spectre", &build.spectres), ("BeastCompanion", &build.beasts)] {
            for id in ids {
                let mut summon = BytesStart::new(kind);
                summon.push_attribute(("id", id.as_str()));
                writer.write_event(Event::Empty(summon))?;
            }
        }
        writer.write_event(Event::End(BytesEnd::new("Build")))?;
    }

    let mut tree_tag = BytesStart::new("Tree");
    let active_spec_s = build.active_spec.to_string();
    tree_tag.push_attribute(("activeSpec", active_spec_s.as_str()));
    writer.write_event(Event::Start(tree_tag))?;
    for spec in &build.specs {
        let mut s_tag = BytesStart::new("Spec");
        if let Some(t) = &spec.title {
            s_tag.push_attribute(("title", t.as_str()));
        }
        if let Some(v) = &spec.tree_version {
            s_tag.push_attribute(("treeVersion", v.as_str()));
        }
        let cid = spec.class_id.to_string();
        let aid = spec.ascend_class_id.to_string();
        s_tag.push_attribute(("classId", cid.as_str()));
        s_tag.push_attribute(("ascendClassId", aid.as_str()));
        let mut nodes: Vec<u32> = spec.allocated.iter().copied().collect();
        nodes.sort_unstable();
        let nodes_s = nodes
            .iter()
            .map(u32::to_string)
            .collect::<Vec<_>>()
            .join(",");
        s_tag.push_attribute(("nodes", nodes_s.as_str()));
        let mut masteries: Vec<(u32, u32)> = spec.mastery_effects.iter().map(|(&n, &e)| (n, e)).collect();
        masteries.sort_unstable();
        let m_s = masteries
            .iter()
            .map(|(n, e)| format!("{{{n},{e}}}"))
            .collect::<Vec<_>>()
            .join(",");
        if !m_s.is_empty() {
            s_tag.push_attribute(("masteryEffects", m_s.as_str()));
        }
        writer.write_event(Event::Start(s_tag))?;
        if !spec.jewel_sockets.is_empty() {
            writer.write_event(Event::Start(BytesStart::new("Sockets")))?;
            let mut sockets: Vec<(u32, u32)> = spec.jewel_sockets.iter().map(|(&n, &i)| (n, i)).collect();
            sockets.sort_unstable();
            for (n, i) in sockets {
                let mut sock = BytesStart::new("Socket");
                let ns = n.to_string();
                let is = i.to_string();
                sock.push_attribute(("nodeId", ns.as_str()));
                sock.push_attribute(("itemId", is.as_str()));
                writer.write_event(Event::Empty(sock))?;
            }
            writer.write_event(Event::End(BytesEnd::new("Sockets")))?;
        }
        if !spec.node_overrides.is_empty() {
            writer.write_event(Event::Start(BytesStart::new("Overrides")))?;
            let mut overrides: Vec<_> = spec.node_overrides.iter().collect();
            overrides.sort_unstable_by_key(|(id, _)| **id);
            for (id, over) in overrides {
                let mut tag = BytesStart::new("Override");
                tag.push_attribute(("nodeId", id.to_string().as_str()));
                tag.push_attribute(("dn", over.name.as_str()));
                writer.write_event(Event::Start(tag))?;
                writer.write_event(Event::Text(BytesText::new(&over.text)))?;
                writer.write_event(Event::End(BytesEnd::new("Override")))?;
            }
            writer.write_event(Event::End(BytesEnd::new("Overrides")))?;
        }
        writer.write_event(Event::End(BytesEnd::new("Spec")))?;
    }
    writer.write_event(Event::End(BytesEnd::new("Tree")))?;

    let mut items_tag = BytesStart::new("Items");
    let ais = build.active_item_set.to_string();
    items_tag.push_attribute(("activeItemSet", ais.as_str()));
    writer.write_event(Event::Start(items_tag))?;
    let mut item_ids: Vec<u32> = build.items.keys().copied().collect();
    item_ids.sort_unstable();
    for id in item_ids {
        let item = &build.items[&id];
        let mut it = BytesStart::new("Item");
        let ids = id.to_string();
        it.push_attribute(("id", ids.as_str()));
        writer.write_event(Event::Start(it))?;
        writer.write_event(Event::Text(BytesText::new(&item.raw)))?;
        writer.write_event(Event::End(BytesEnd::new("Item")))?;
    }
    for set in &build.item_sets {
        let mut iset = BytesStart::new("ItemSet");
        let sid = set.id.to_string();
        let ws = set.weapon_set.to_string();
        iset.push_attribute(("id", sid.as_str()));
        iset.push_attribute(("title", set.title.as_str()));
        iset.push_attribute(("weaponSet", ws.as_str()));
        writer.write_event(Event::Start(iset))?;
        let mut slots: Vec<(&String, &u32)> = set.slots.iter().collect();
        slots.sort_by_key(|(k, _)| *k);
        for (name, &item_id) in slots {
            let mut s = BytesStart::new("Slot");
            let iid = item_id.to_string();
            s.push_attribute(("name", name.as_str()));
            s.push_attribute(("itemId", iid.as_str()));
            if let Some(&active) = set.active_slots.get(name) {
                s.push_attribute(("active", if active { "true" } else { "false" }));
            }
            writer.write_event(Event::Empty(s))?;
        }
        writer.write_event(Event::End(BytesEnd::new("ItemSet")))?;
    }
    writer.write_event(Event::End(BytesEnd::new("Items")))?;

    let mut skills_tag = BytesStart::new("Skills");
    let ass = build.active_skill_set.to_string();
    skills_tag.push_attribute(("activeSkillSet", ass.as_str()));
    writer.write_event(Event::Start(skills_tag))?;
    for set in &build.skill_sets {
        let mut ss = BytesStart::new("SkillSet");
        let sid = set.id.to_string();
        ss.push_attribute(("id", sid.as_str()));
        if let Some(t) = &set.title {
            ss.push_attribute(("title", t.as_str()));
        }
        writer.write_event(Event::Start(ss))?;
        for grp in &set.groups {
            let mut sg = BytesStart::new("Skill");
            let gid = grp.id.to_string();
            let mas = grp.main_active_skill.to_string();
            sg.push_attribute(("id", gid.as_str()));
            sg.push_attribute(("label", grp.label.as_str()));
            sg.push_attribute(("enabled", if grp.enabled { "true" } else { "false" }));
            sg.push_attribute((
                "includeInFullDPS",
                if grp.include_in_full_dps { "true" } else { "false" },
            ));
            sg.push_attribute(("mainActiveSkill", mas.as_str()));
            for (name, excluded) in ["set1", "set2", "set3"].into_iter().zip(grp.excluded_weapon_sets) {
                if excluded {
                    sg.push_attribute((name, "false"));
                }
            }
            if let Some(slot) = &grp.slot {
                sg.push_attribute(("slot", slot.as_str()));
            }
            if let Some(src) = &grp.source {
                sg.push_attribute(("source", src.as_str()));
            }
            if let Some(gem) = grp.gems.iter().find(|g| g.imbued) {
                sg.push_attribute(("imbuedSupport", gem.name_spec.as_str()));
            }
            writer.write_event(Event::Start(sg))?;
            for gem in grp.gems.iter().filter(|g| !g.imbued) {
                let mut g = BytesStart::new("Gem");
                let lvl = gem.level.to_string();
                let qual = gem.quality.to_string();
                let cnt = gem.count.to_string();
                g.push_attribute(("gemId", gem.gem_id.as_str()));
                g.push_attribute(("skillId", gem.skill_id.as_str()));
                g.push_attribute(("nameSpec", gem.name_spec.as_str()));
                g.push_attribute(("level", lvl.as_str()));
                g.push_attribute(("quality", qual.as_str()));
                g.push_attribute(("count", cnt.as_str()));
                g.push_attribute(("enabled", if gem.enabled { "true" } else { "false" }));
                writer.write_event(Event::Empty(g))?;
            }
            writer.write_event(Event::End(BytesEnd::new("Skill")))?;
        }
        writer.write_event(Event::End(BytesEnd::new("SkillSet")))?;
    }
    writer.write_event(Event::End(BytesEnd::new("Skills")))?;

    let mut cfg_tag = BytesStart::new("Config");
    let acs = build.active_config_set.to_string();
    cfg_tag.push_attribute(("activeConfigSet", acs.as_str()));
    writer.write_event(Event::Start(cfg_tag))?;
    for cs in &build.config_sets {
        let mut cset = BytesStart::new("ConfigSet");
        let cid = cs.id.to_string();
        cset.push_attribute(("id", cid.as_str()));
        cset.push_attribute(("title", cs.title.as_str()));
        writer.write_event(Event::Start(cset))?;
        let mut keys: Vec<&String> = cs.inputs.keys().collect();
        keys.sort();
        for k in keys {
            let mut inp = BytesStart::new("Input");
            inp.push_attribute(("name", k.as_str()));
            match &cs.inputs[k] {
                ConfigValue::Bool(b) => {
                    inp.push_attribute(("boolean", if *b { "true" } else { "false" }));
                }
                ConfigValue::Number(n) => {
                    let ns = n.to_string();
                    inp.push_attribute(("number", ns.as_str()));
                }
                ConfigValue::String(s) => {
                    inp.push_attribute(("string", s.as_str()));
                }
            }
            writer.write_event(Event::Empty(inp))?;
        }
        writer.write_event(Event::End(BytesEnd::new("ConfigSet")))?;
    }
    writer.write_event(Event::End(BytesEnd::new("Config")))?;

    if !build.party_auras.is_empty() {
        writer.write_event(Event::Start(BytesStart::new("Party")))?;
        let mut auras = BytesStart::new("ImportedBuffs");
        auras.push_attribute(("name", "Aura"));
        writer.write_event(Event::Start(auras))?;
        writer.write_event(Event::Text(BytesText::new(&build.party_auras)))?;
        writer.write_event(Event::End(BytesEnd::new("ImportedBuffs")))?;
        writer.write_event(Event::End(BytesEnd::new("Party")))?;
    }

    writer.write_event(Event::Start(BytesStart::new("Notes")))?;
    if !build.notes.is_empty() {
        writer.write_event(Event::Text(BytesText::new(&build.notes)))?;
    }
    writer.write_event(Event::End(BytesEnd::new("Notes")))?;

    writer.write_event(Event::End(BytesEnd::new(root)))?;
    Ok(String::from_utf8(writer.into_inner())?)
}

fn parse_u32_csv(raw: &str) -> impl Iterator<Item = u32> + '_ {
    raw.split(',').filter_map(|s| s.trim().parse::<u32>().ok())
}

fn parse_masteries(raw: &str) -> Vec<(NodeId, u32)> {
    let mut out = Vec::new();
    let mut rest = raw;
    while let Some(open) = rest.find('{') {
        rest = &rest[open + 1..];
        let Some(close) = rest.find('}') else {
            break;
        };
        if let Some((a, b)) = rest[..close].split_once(',') {
            if let (Ok(n), Ok(e)) = (a.trim().parse::<u32>(), b.trim().parse::<u32>()) {
                out.push((n, e));
            }
        }
        rest = &rest[close + 1..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_full_poe2_and_poe1_build_xml() {
        let xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<PathOfBuilding2>
	<Build level="98" targetVersion="0_1" className="Huntress" ascendClassName="Spirit Walker" mainSocketGroup="2"/>
	<Tree activeSpec="1">
		<Spec treeVersion="1_0" classId="2" ascendClassId="1" nodes="4,16,30" masteryEffects="{100,200}">
			<Sockets>
				<Socket nodeId="6230" itemId="1"/>
			</Sockets>
		</Spec>
	</Tree>
	<Items activeItemSet="1">
		<Item id="1">
Rarity: RARE
Pain Loop
Amethyst Ring
Implicits: 1
{range:0.5}+(7-13)% to Chaos Resistance
{range:1}+(35-40)% to Fire Resistance
		</Item>
		<ItemSet id="1" title="Default" weaponSet="1">
			<Slot name="Ring 1" itemId="1"/>
		</ItemSet>
	</Items>
	<Skills activeSkillSet="1">
		<SkillSet id="1">
			<Skill id="1" label="Main" enabled="true" includeInFullDPS="true" mainActiveSkill="1">
				<Gem gemId="SkillGemArc" skillId="ArcPlayer" nameSpec="Arc" level="20" quality="20" count="1" enabled="true"/>
			</Skill>
		</SkillSet>
	</Skills>
	<Config activeConfigSet="1">
		<ConfigSet id="1" title="Default">
			<Input name="conditionCritRecently" boolean="true"/>
			<Input name="enemyLevel" number="82"/>
		</ConfigSet>
	</Config>
	<Notes>Test build notes</Notes>
</PathOfBuilding2>"#;

        let parsed = parse_build_xml(xml).unwrap();
        assert_eq!(parsed.game, Game::Poe2);
        assert_eq!(parsed.level, 98);
        assert_eq!(parsed.specs[0].allocated.len(), 3);
        assert_eq!(parsed.items[&1].explicits[0].text, "+40% to Fire Resistance");
        assert_eq!(parsed.skill_sets[0].groups[0].gems[0].name_spec, "Arc");
        assert_eq!(parsed.notes.trim(), "Test build notes");

        let written = write_build_xml(&parsed).unwrap();
        let reparsed = parse_build_xml(&written).unwrap();
        assert_eq!(reparsed.game, parsed.game);
        assert_eq!(reparsed.level, parsed.level);
        assert_eq!(reparsed.specs[0].allocated, parsed.specs[0].allocated);
        assert_eq!(reparsed.specs[0].mastery_effects, parsed.specs[0].mastery_effects);
        assert_eq!(reparsed.items[&1].explicits[0].text, "+40% to Fire Resistance");
        assert_eq!(reparsed.skill_sets[0].groups[0].gems[0].level, 20);
        assert_eq!(reparsed.notes, parsed.notes);
    }
}
