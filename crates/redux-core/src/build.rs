use std::collections::BTreeMap;
use std::fmt::Display;

use quick_xml::events::attributes::Attribute;
use quick_xml::events::Event;
use quick_xml::{Reader, XmlVersion};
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
pub struct Unread {
    pub attrs: Vec<(String, String)>,
    pub xml: Vec<String>,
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
    #[serde(default)]
    pub unread: Unread,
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
    #[serde(default)]
    pub unread: Unread,
    /// The place in the order the gems are picked up.
    #[serde(default)]
    pub pickup: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct BorrowedSocket {
    pub slot: String,
    pub place_in_slot: usize,
    pub place_in_group: usize,
}

const CALL_MERCENARY: &str = "CallMercenary";

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SocketGroup {
    pub id: u32,
    pub label: String,
    pub slot: Option<String>,
    pub source: Option<String>,
    pub enabled: bool,
    pub include_in_full_dps: bool,
    pub group_count: Option<u32>,
    pub main_active_skill: u32,
    pub excluded_weapon_sets: [bool; 3],
    pub keeps_own_level: bool,
    #[serde(default)]
    pub mercenary: bool,
    pub gems: Vec<Gem>,
    #[serde(default)]
    pub unread: Unread,
}

#[derive(Clone, Debug, Default)]
pub struct MercenaryGroups {
    pub groups: Vec<SocketGroup>,
    pub chosen: Option<usize>,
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
    #[serde(default)]
    pub removed_groups: Vec<SocketGroup>,
    #[serde(default)]
    pub unread: Unread,
    /// The level the order of the gems starts at.
    #[serde(default)]
    pub stage_level: Option<u32>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ItemSet {
    pub id: u32,
    pub title: String,
    pub weapon_set: u32,
    pub slots: FxHashMap<String, u32>,
    pub active_slots: FxHashMap<String, bool>,
    pub body_runes: Vec<(String, String)>,
    #[serde(default)]
    pub slot_unread: FxHashMap<String, Vec<(String, String)>>,
    #[serde(default)]
    pub unread: Unread,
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
    #[serde(skip)]
    pub mercenary_groups: Option<MercenaryGroups>,
    #[serde(skip)]
    pub weapon_sets_settled: bool,
    /// Set for trial changes: the passives stay as listed, and each filled socket keeps these steps to the class start.
    #[serde(skip)]
    pub settled_distances: Option<FxHashMap<NodeId, u32>>,
    #[serde(default)]
    pub item_order: Vec<u32>,
    #[serde(default)]
    pub unread: BTreeMap<String, Unread>,
}

fn only_calls_mercenary(group: &SocketGroup) -> bool {
    group.gems.iter().any(|gem| gem.skill_id == CALL_MERCENARY) && group.gems.iter().all(|gem| gem.skill_id == CALL_MERCENARY || gem.skill_id.starts_with("Support"))
}

impl Build {
    fn unread_attr(&mut self, section: &str, attr: &Attribute) {
        let unread = self.unread.entry(section.to_string()).or_default();
        unread.attrs.push((attr.key.as_ref().to_string(), attr_text(attr)));
    }

    fn unread_mut(&mut self, owner: Owner, removed_group: bool) -> Option<&mut Unread> {
        match owner {
            Owner::Root => Some(self.unread.entry(String::new()).or_default()),
            Owner::Section(name) => Some(self.unread.entry(name.to_string()).or_default()),
            Owner::Spec => self.specs.last_mut().map(|s| &mut s.unread),
            Owner::ItemSet => self.item_sets.last_mut().map(|s| &mut s.unread),
            Owner::SkillSet => self.skill_sets.last_mut().map(|s| &mut s.unread),
            Owner::Group => last_group(self, removed_group).map(|g| &mut g.unread),
            Owner::Gem => last_group(self, removed_group)?.gems.last_mut().map(|g| &mut g.unread),
            Owner::ConfigSet => self.config_sets.last_mut().map(|s| &mut s.unread),
            Owner::Item | Owner::Other => None,
        }
    }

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
            mercenary_groups: None,
            weapon_sets_settled: false,
            settled_distances: None,
            item_order: Vec::new(),
            unread: BTreeMap::new(),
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

    /// True when a hired mercenary uses skills of its own.
    pub fn mercenary_fights(&self) -> bool {
        let groups = self.active_skill_set_ref().map_or(&[][..], |set| &set.groups);
        let calls = |gem: &Gem| gem.enabled && gem.skill_id == CALL_MERCENARY;
        (groups.iter().any(|group| group.mercenary && group.enabled) || self.mercenary_leader().is_some())
            && groups.iter().any(|group| !group.mercenary && group.enabled && group.gems.iter().any(calls))
    }

    /// The mercenary's group that is the main skill, which counts even when it is turned off.
    pub fn mercenary_leader(&self) -> Option<usize> {
        let (main, groups) = (self.main_group_index(), &self.active_skill_set_ref()?.groups);
        let own = groups.get(main).filter(|_| self.mercenary_groups.is_none())?;
        if own.mercenary { Some(main) } else { groups.iter().position(|group| group.mercenary).filter(|_| only_calls_mercenary(own)) }
    }

    /// The build with the mercenary's socket groups set apart from the player's.
    pub fn without_mercenary_skills(&self) -> std::borrow::Cow<'_, Self> {
        let calls = only_calls_mercenary;
        let hired = self.active_skill_set_ref().is_some_and(|set| set.groups.iter().any(|group| group.mercenary));
        if self.mercenary_groups.is_some() || !hired && !self.main_group_ref().is_some_and(calls) {
            return std::borrow::Cow::Borrowed(self);
        }
        let mut own = self.clone();
        let main = self.main_group_index();
        let set = own.skill_sets.iter().position(|set| set.id == self.active_skill_set).unwrap_or(0);
        let groups = &mut own.skill_sets[set].groups;
        let mut fighting = self.mercenary_fights().then(MercenaryGroups::default);
        if groups[main].mercenary || calls(&groups[main]) {
            match (&mut fighting, self.mercenary_leader()) {
                (Some(fighting), Some(leader)) => fighting.chosen = Some(leader),
                _ => {
                    let usable = groups.iter().position(|group| !group.mercenary && !calls(group));
                    own.main_socket_group = usable.unwrap_or(main) as u32 + 1;
                }
            }
        }
        if let Some(fighting) = &mut fighting {
            fighting.groups = groups.iter().map(|group| if group.mercenary { group.clone() } else { SocketGroup::default() }).collect();
            if let Some(leader) = fighting.chosen.and_then(|leader| fighting.groups.get_mut(leader)) {
                leader.enabled = true;
            }
        }
        for group in groups.iter_mut().filter(|group| group.mercenary) {
            group.enabled = false;
            group.include_in_full_dps = false;
            group.gems.clear();
        }
        let chosen = fighting.as_ref().and_then(|fighting| fighting.chosen);
        own.mercenary_groups = fighting;
        std::borrow::Cow::Owned(match chosen {
            Some(leader) => own.led_by_mercenary(leader, None),
            None => own,
        })
    }

    pub fn led_by_mercenary(&self, group: usize, skill: Option<u32>) -> Self {
        let mut led = self.clone();
        let Some(hired) = &mut led.mercenary_groups else { return led };
        hired.chosen = Some(group);
        if let (Some(group), Some(skill)) = (hired.groups.get_mut(group), skill) {
            group.main_active_skill = skill;
        }
        let set = led.skill_sets.iter().position(|set| set.id == self.active_skill_set).unwrap_or(0);
        let Some(set) = led.skill_sets.get_mut(set) else { return led };
        let summons = |gem: &&Gem| gem.enabled && gem.skill_id == CALL_MERCENARY;
        if let Some((index, own)) = set.groups.iter_mut().enumerate().find(|(_, own)| own.enabled && own.gems.iter().any(|gem| summons(&gem))) {
            let skills = own.gems.iter().filter(|gem| gem.enabled && !gem.skill_id.starts_with("Support"));
            own.main_active_skill = skills.take_while(|gem| !summons(gem)).count() as u32 + 1;
            led.main_socket_group = index as u32 + 1;
        }
        led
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
                for line in belt.all_mod_lines().filter(|line| contains_ignoring_case(&line.text, "leftmost")) {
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
            if !self.is_worn(set, ws, slot, item_id, mageblood_slots) {
                continue;
            }
            if let Some(item) = self.items.get(&item_id) {
                out.push((slot.as_str(), self.reflected_ring(set, slot, item)));
            }
        }
        out.extend(self.active_jewels().into_iter().map(|(_, item)| ("Jewel", item)));
        out
    }

    fn is_worn(&self, set: &ItemSet, weapon_set: u32, slot: &str, item_id: u32, mageblood: [bool; 5]) -> bool {
        if item_id == 0 || !slot_active_for_weapon_set(slot, weapon_set) || self.lacks_socket(set, slot) {
            return false;
        }
        if !slot.starts_with("Flask") && !slot.starts_with("Charm") {
            return set.active_slots.get(slot) != Some(&false);
        }
        let held = match slot {
            "Flask 1" => mageblood[0],
            "Flask 2" => mageblood[1],
            "Flask 3" => mageblood[2],
            "Flask 4" => mageblood[3],
            "Flask 5" => mageblood[4],
            _ => false,
        };
        let constant = |item: &Item| item.all_mod_lines().any(|l| contains_ignoring_case(&l.text, "applies its effect constantly"));
        held || set.active_slots.get(slot) == Some(&true) || self.items.get(&item_id).is_some_and(constant)
    }

    /// The item `equipped_items` has for a slot, whatever the case of its name.
    pub fn equipped_in(&self, slot: &str) -> Option<&Item> {
        let kind = slot.get(..5).unwrap_or_default();
        if ["Flask", "Charm", "Jewel"].iter().any(|own| own.eq_ignore_ascii_case(kind)) {
            return self.equipped_items().into_iter().find(|(own, _)| own.eq_ignore_ascii_case(slot)).map(|(_, item)| item);
        }
        let set = self.active_item_set_ref()?;
        let weapon_set = self.active_weapon_set();
        let mut named = set.slots.iter().filter(|(own, _)| own.eq_ignore_ascii_case(slot));
        named.find_map(|(own, &id)| {
            let item = self.items.get(&id).filter(|_| self.is_worn(set, weapon_set, own, id, [false; 5]))?;
            Some(self.reflected_ring(set, own, item))
        })
    }

    fn lacks_socket(&self, set: &ItemSet, slot: &str) -> bool {
        if self.game == Game::Poe1 && matches!(slot, "Head" | "Body" | "Arm" | "Leg") {
            return self.active_spec_ref().and_then(|spec| spec.tree_version.as_deref()).is_some_and(|version| !version.contains("3_30"));
        }
        if let Some((parent, number)) = slot.split_once(" Jewel Socket ") {
            let parent = set.slots.get(parent).and_then(|id| self.items.get(id));
            let sockets = parent.map_or(0, |item| item.sockets.matches('J').count());
            return sockets < number.trim().parse().unwrap_or(1);
        }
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
        let mut used: FxHashMap<&str, u32> = FxHashMap::default();
        let mut jewels = self.socketed_jewels();
        jewels.retain(|(_, item)| {
            let Some(limit) = item.limit else {
                return true;
            };
            let key = if item.base_name.contains("Timeless") { "Historic" } else { item.name.as_str() };
            let count = used.entry(key).or_insert(0);
            *count += 1;
            *count <= limit
        });
        jewels
    }

    /// The jewels in allocated sockets, past their own limit too.
    pub fn socketed_jewels(&self) -> Vec<(NodeId, &Item)> {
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
        sockets.into_iter().filter_map(|(node, id)| Some((node, self.items.get(&id)?))).collect()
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

/// `lower` has to be ASCII in lower case.
pub fn contains_ignoring_case(text: &str, lower: &str) -> bool {
    let (text, lower) = (text.as_bytes(), lower.as_bytes());
    let Some((first, last_start)) = lower.first().zip(text.len().checked_sub(lower.len())) else { return lower.is_empty() };
    let starts = text[..=last_start].iter().enumerate().filter(|(_, byte)| byte.eq_ignore_ascii_case(first));
    starts.map(|(at, _)| &text[at..at + lower.len()]).any(|part| part.eq_ignore_ascii_case(lower))
}

fn slot_active_for_weapon_set(slot: &str, weapon_set: u32) -> bool {
    let slot = slot.split_once(" Jewel Socket ").map_or(slot, |(parent, _)| parent);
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

#[derive(Clone, Copy, PartialEq)]
enum Owner {
    Root,
    Section(&'static str),
    Spec,
    Item,
    ItemSet,
    SkillSet,
    Group,
    Gem,
    ConfigSet,
    Other,
}

impl Owner {
    fn of(tag: &str, parent: Option<Owner>) -> Owner {
        match (tag, parent) {
            (_, None) => Owner::Root,
            ("Sockets" | "Overrides", Some(parent)) => parent,
            ("Spec", _) => Owner::Spec,
            ("Item", _) => Owner::Item,
            ("ItemSet", _) => Owner::ItemSet,
            ("SkillSet", _) => Owner::SkillSet,
            ("Skill", _) => Owner::Group,
            ("Gem", _) => Owner::Gem,
            ("ConfigSet", _) => Owner::ConfigSet,
            ("Build", _) => Owner::Section("Build"),
            ("Tree", _) => Owner::Section("Tree"),
            ("Items", _) => Owner::Section("Items"),
            ("Skills", _) => Owner::Section("Skills"),
            ("Config", _) => Owner::Section("Config"),
            ("Party", _) => Owner::Section("Party"),
            _ => Owner::Other,
        }
    }
}

pub(crate) fn attr_text(attr: &Attribute) -> String {
    let raw = attr.value.as_ref();
    quick_xml::escape::unescape(raw).map_or_else(|_| raw.to_string(), |text| text.into_owned())
}

fn last_group(build: &mut Build, removed: bool) -> Option<&mut SocketGroup> {
    let set = build.skill_sets.last_mut()?;
    if removed { set.removed_groups.last_mut() } else { set.groups.last_mut() }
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
    let mut current_item: Option<(u32, String, FxHashMap<u32, f64>, Unread)> = None;
    let mut owners: Vec<Owner> = Vec::new();
    let mut current_override: Option<(u32, NodeOverride)> = None;

    loop {
        let element_start = reader.buffer_position() as usize;
        match reader.read_event()? {
            ev @ (Event::Start(_) | Event::Empty(_)) => {
                let is_empty = matches!(ev, Event::Empty(_));
                let e = match &ev {
                    Event::Start(e) | Event::Empty(e) => e,
                    _ => unreachable!(),
                };
                let parent = owners.last().copied();
                let owner = Owner::of(e.name().as_ref(), parent);
                match e.name().as_ref() {
                    "Build" => {
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "level" => build.level = v.parse().unwrap_or(1),
                                "className" => build.class_name = v,
                                "ascendClassName" => build.ascend_class_name = v,
                                "mainSocketGroup" => build.main_socket_group = v.parse().unwrap_or(1),
                                "targetVersion" => build.target_version = v,
                                "bandit" => build.bandit = Some(v),
                                "pantheonMajorGod" => build.pantheon_major = Some(v),
                                "pantheonMinorGod" => build.pantheon_minor = Some(v),
                                _ => build.unread_attr("Build", &attr),
                            }
                        }
                    }
                    kind @ ("Spectre" | "BeastCompanion") => {
                        let list = if kind == "Spectre" { &mut build.spectres } else { &mut build.beasts };
                        for attr in e.attributes().flatten().filter(|a| a.key.as_ref() == "id") {
                            list.push(attr_text(&attr));
                        }
                    }
                    "PlayerStat" => {
                        let (mut k, mut val) = (None, None);
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "stat" => k = Some(v),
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
                                build.active_spec = attr_text(&attr)
                                    .parse()
                                    .unwrap_or(1);
                            } else {
                                build.unread_attr("Tree", &attr);
                            }
                        }
                    }
                    "Spec" => {
                        let mut spec = PassiveSpec::default();
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "title" => spec.title = Some(v),
                                "treeVersion" => spec.tree_version = Some(v),
                                "classId" => spec.class_id = v.parse().unwrap_or(0),
                                "ascendClassId" => spec.ascend_class_id = v.parse().unwrap_or(0),
                                "secondaryAscendClassId" => spec.secondary_ascend_class_id = v.parse().ok(),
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
                                _ => spec.unread.attrs.push((attr.key.as_ref().to_string(), v)),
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
                                let v = attr_text(&attr);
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
                                    let v = attr_text(&attr);
                                    spec.weapon_set_nodes[0].extend(parse_u32_csv(&v));
                                }
                            }
                        }
                    }
                    "WeaponSet2" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            for attr in e.attributes().flatten() {
                                if attr.key.as_ref() == "nodes" {
                                    let v = attr_text(&attr);
                                    spec.weapon_set_nodes[1].extend(parse_u32_csv(&v));
                                }
                            }
                        }
                    }
                    "WeaponSet3" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            for attr in e.attributes().flatten() {
                                if attr.key.as_ref() == "nodes" {
                                    let v = attr_text(&attr);
                                    spec.weapon_set_nodes[2].extend(parse_u32_csv(&v));
                                }
                            }
                        }
                    }
                    "Override" if in_spec => {
                        let mut node = None;
                        let mut over = NodeOverride::default();
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "nodeId" => node = v.parse::<u32>().ok(),
                                "dn" => over.name = v,
                                key => over.unread.push((key.to_string(), v)),
                            }
                        }
                        current_override = node.map(|n| (n, over));
                    }
                    "VariantOverride" if in_spec => {
                        if let Some(spec) = build.specs.last_mut() {
                            let (mut node, mut eff) = (None, None);
                            for attr in e.attributes().flatten() {
                                let v = attr_text(&attr);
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
                                let v = attr_text(&attr);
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
                                build.active_item_set = attr_text(&attr)
                                    .parse()
                                    .unwrap_or(1);
                            } else {
                                build.unread_attr("Items", &attr);
                            }
                        }
                    }
                    "Item" => {
                        let mut id = 0u32;
                        let mut unread = Unread::default();
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "id" => id = v.parse().unwrap_or(0),
                                key => unread.attrs.push((key.to_string(), v)),
                            }
                        }
                        if !is_empty {
                            current_item = Some((id, String::new(), FxHashMap::default(), unread));
                        }
                    }
                    "ModRange" => {
                        if let Some((_, _, ranges, _)) = current_item.as_mut() {
                            let (mut mid, mut r) = (None, None);
                            for attr in e.attributes().flatten() {
                                let v = attr_text(&attr);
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
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "id" => set.id = v.parse().unwrap_or(1),
                                "title" => set.title = v,
                                "weaponSet" => set.weapon_set = v.parse().unwrap_or(1),
                                "useSecondWeaponSet" => set.weapon_set = if v == "true" { 2 } else { 1 },
                                _ => set.unread.attrs.push((attr.key.as_ref().to_string(), v)),
                            }
                        }
                        build.item_sets.push(set);
                    }
                    "Slot" => {
                        if build.item_sets.is_empty() {
                            build.item_sets.push(ItemSet { id: 1, title: "Default".into(), weapon_set: 1, ..Default::default() });
                        }
                        if let Some(set) = build.item_sets.last_mut() {
                            let (mut name, mut item_id, mut active) = (None, 0u32, None);
                            let mut unread = Vec::new();
                            for attr in e.attributes().flatten() {
                                let v = attr_text(&attr);
                                match attr.key.as_ref() {
                                    "name" => name = Some(v),
                                    "itemId" => item_id = v.parse().unwrap_or(0),
                                    "active" => active = Some(v == "true"),
                                    key if !v.is_empty() => unread.push((key.to_string(), v)),
                                    _ => {}
                                }
                            }
                            if let Some(name) = name {
                                if !unread.is_empty() {
                                    set.slot_unread.insert(name.clone(), unread);
                                }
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
                                let v = attr_text(&attr);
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
                                build.active_skill_set = attr_text(&attr)
                                    .parse()
                                    .unwrap_or(1);
                            } else {
                                build.unread_attr("Skills", &attr);
                            }
                        }
                    }
                    "SkillSet" => {
                        let mut set = SkillSet {
                            id: 1,
                            ..Default::default()
                        };
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "id" => set.id = v.parse().unwrap_or(1),
                                "title" => set.title = Some(v),
                                _ => set.unread.attrs.push((attr.key.as_ref().to_string(), v)),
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
                        let mut third_set = None;
                        let mut grp = SocketGroup {
                            enabled: true,
                            main_active_skill: 1,
                            ..Default::default()
                        };
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "id" => grp.id = v.parse().unwrap_or(0),
                                "label" => grp.label = v,
                                "slot" => grp.slot = Some(v),
                                "source" => grp.source = Some(v),
                                "enabled" => grp.enabled = v != "false",
                                "includeInFullDPS" => grp.include_in_full_dps = v == "true",
                                "groupCount" => grp.group_count = v.parse().ok(),
                                "set1" => grp.excluded_weapon_sets[0] = v == "false",
                                "set2" => grp.excluded_weapon_sets[1] = v == "false",
                                "set3" => third_set = Some(v == "true"),
                                "removed" => in_removed_group = v == "true",
                                "mercenary" => grp.mercenary = v == "true",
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
                                "imbuedSupport" => {}
                                key => grp.unread.attrs.push((key.to_string(), v)),
                            }
                        }
                        // Files from before weapon set 3 omit it, and PoB then allows it only for groups in both other sets.
                        grp.excluded_weapon_sets[2] =
                            !third_set.unwrap_or(!grp.excluded_weapon_sets[0] && !grp.excluded_weapon_sets[1]);
                        if let Some(set) = build.skill_sets.last_mut() {
                            if in_removed_group { &mut set.removed_groups } else { &mut set.groups }.push(grp);
                        }
                    }
                    "Gem" => {
                        if let Some(grp) = last_group(&mut build, in_removed_group) {
                            let mut gem = Gem {
                                level: 1,
                                count: 1,
                                enabled: true,
                                enable_global: [true, false],
                                ..Default::default()
                            };
                            for attr in e.attributes().flatten() {
                                let v = attr_text(&attr);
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
                                    key => gem.unread.attrs.push((key.to_string(), v)),
                                }
                            }
                            grp.gems.push(gem);
                        }
                    }
                    "StatSetIndex" => {
                        if let Some(gem) = last_group(&mut build, in_removed_group).and_then(|g| g.gems.last_mut()) {
                            let mut granted_effect = None;
                            let mut idx = None;
                            for attr in e.attributes().flatten() {
                                let v = attr_text(&attr);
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
                                build.active_config_set = attr_text(&attr)
                                    .parse()
                                    .unwrap_or(1);
                            } else {
                                build.unread_attr("Config", &attr);
                            }
                        }
                    }
                    "ConfigSet" => {
                        let mut cs = ConfigSet {
                            id: 1,
                            ..Default::default()
                        };
                        for attr in e.attributes().flatten() {
                            let v = attr_text(&attr);
                            match attr.key.as_ref() {
                                "id" => cs.id = v.parse().unwrap_or(1),
                                "title" => cs.title = v,
                                _ => cs.unread.attrs.push((attr.key.as_ref().to_string(), v)),
                            }
                        }
                        build.config_sets.push(cs);
                    }
                    "Input" | "Placeholder" => {
                        if build.config_sets.is_empty() {
                            build.config_sets.push(ConfigSet { id: 1, title: "Default".into(), ..Default::default() });
                        }
                        if let Some(cs) = build.config_sets.last_mut() {
                            let (mut name, mut val) = (None, None);
                            for attr in e.attributes().flatten() {
                                let v = attr_text(&attr);
                                match attr.key.as_ref() {
                                    "name" => name = Some(v),
                                    "boolean" => val = Some(ConfigValue::Bool(v == "true")),
                                    "number" => {
                                        if let Ok(n) = v.parse::<f64>() {
                                            val = Some(ConfigValue::Number(n));
                                        }
                                    }
                                    "string" => {
                                        val = Some(ConfigValue::String(v));
                                    }
                                    _ => {}
                                }
                            }
                            if name.as_deref() == Some("customMods") {
                                if let Some(ConfigValue::String(text)) = val {
                                    legacy_custom_mods.insert(cs.id, text);
                                }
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
                                let v = attr_text(&attr);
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
                    "ImportedBuffs"
                        if !is_empty
                            && e.attributes()
                                .flatten()
                                .any(|a| a.key.as_ref() == "name" && a.value.as_ref() == "Aura") =>
                    {
                        in_party_auras = true;
                    }
                    "Party" => {
                        for attr in e.attributes().flatten() {
                            build.unread_attr("Party", &attr);
                        }
                    }
                    "Notes" if parent == Some(Owner::Root) => in_notes = !is_empty,
                    "Sockets" | "Overrides" => {}
                    // PoB prefers `nodes` over the URL, which goes stale when the passives change.
                    "URL" if build.specs.last().is_some_and(|spec| !spec.allocated.is_empty()) => {}
                    // Results PoB recalculates on every load.
                    "MinionStat" | "FullDPSSkill" | "Buffs" if parent == Some(Owner::Section("Build")) => {}
                    _ => {
                        if let Some(parent) = parent.filter(|&p| p != Owner::Other) {
                            if !is_empty {
                                reader.read_to_end(e.name())?;
                            }
                            let raw = xml.get(element_start..reader.buffer_position() as usize);
                            let unread = match (parent, current_item.as_mut()) {
                                (Owner::Item, Some((_, _, _, unread))) => Some(unread),
                                _ => build.unread_mut(parent, in_removed_group),
                            };
                            if let (Some(raw), Some(unread)) = (raw, unread) {
                                unread.xml.push(raw.to_string());
                            }
                            continue;
                        }
                    }
                }
                if !is_empty {
                    owners.push(owner);
                }
            }
            Event::Text(e) => {
                let text = e.xml_content(XmlVersion::Explicit1_0).into_owned();
                if let Some((_, raw, _, _)) = current_item.as_mut() {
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
                    if let Some((_, raw, _, _)) = current_item.as_mut() {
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
            Event::End(ref e) => {
                owners.pop();
                match e.name().as_ref() {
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
                        if let Some((id, raw, ranges, unread)) = current_item.take() {
                            let item = Item { unread, ..parse_item_text(id, &raw, ranges) };
                            if build.items.insert(id, item).is_none() {
                                build.item_order.push(id);
                            }
                        }
                    }
                    _ => {}
                }
            }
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

#[derive(Default)]
struct XmlOut {
    out: String,
    depth: usize,
}

impl XmlOut {
    fn indent(&mut self) {
        self.out.extend(std::iter::repeat_n('\t', self.depth));
    }

    // PoB's XML reader drops every entity except these five, so newlines must stay literal.
    fn escaped(&mut self, text: &str) {
        for c in text.chars() {
            match c {
                '<' => self.out.push_str("&lt;"),
                '>' => self.out.push_str("&gt;"),
                '&' => self.out.push_str("&amp;"),
                '\'' => self.out.push_str("&apos;"),
                '"' => self.out.push_str("&quot;"),
                c => self.out.push(c),
            }
        }
    }

    fn tag(&mut self, name: &str) {
        self.indent();
        self.out.push('<');
        self.out.push_str(name);
    }

    fn attr(&mut self, key: &str, value: impl Display) {
        self.out.push(' ');
        self.out.push_str(key);
        self.out.push_str("=\"");
        self.escaped(&value.to_string());
        self.out.push('"');
    }

    fn some(&mut self, key: &str, value: Option<impl Display>) {
        if let Some(value) = value {
            self.attr(key, value);
        }
    }

    fn attrs(&mut self, attrs: &[(String, String)]) {
        for (key, value) in attrs {
            self.attr(key, value);
        }
    }

    fn empty(&mut self) {
        self.out.push_str("/>\n");
    }

    fn enter(&mut self) {
        self.out.push_str(">\n");
        self.depth += 1;
    }

    fn leave(&mut self, name: &str) {
        self.depth -= 1;
        self.indent();
        self.close(name);
    }

    fn close(&mut self, name: &str) {
        self.out.push_str("</");
        self.out.push_str(name);
        self.out.push_str(">\n");
    }

    fn text(&mut self, name: &str, text: &str) {
        if text.is_empty() {
            return self.empty();
        }
        self.out.push('>');
        self.escaped(text);
        self.close(name);
    }

    fn raw(&mut self, xml: &[String]) {
        for element in xml {
            self.indent();
            self.out.push_str(element);
            self.out.push('\n');
        }
    }
}

fn sorted<K: Ord + Copy, V: Copy>(map: &FxHashMap<K, V>) -> Vec<(K, V)> {
    let mut entries: Vec<(K, V)> = map.iter().map(|(&k, &v)| (k, v)).collect();
    entries.sort_unstable_by_key(|&(k, _)| k);
    entries
}

fn csv(nodes: impl IntoIterator<Item = NodeId>) -> String {
    let mut nodes: Vec<NodeId> = nodes.into_iter().collect();
    nodes.sort_unstable();
    nodes.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

fn write_spec(w: &mut XmlOut, spec: &PassiveSpec) {
    w.tag("Spec");
    w.some("title", spec.title.as_ref());
    w.some("treeVersion", spec.tree_version.as_ref());
    w.attr("classId", spec.class_id);
    w.attr("ascendClassId", spec.ascend_class_id);
    w.some("secondaryAscendClassId", spec.secondary_ascend_class_id);
    let only_url = spec.allocated.is_empty() && spec.unread.xml.iter().any(|x| x.starts_with("<URL"));
    if !only_url {
        w.attr("nodes", csv(spec.allocated.iter().copied()));
    }
    let masteries: Vec<String> = sorted(&spec.mastery_effects).iter().map(|(n, e)| format!("{{{n},{e}}}")).collect();
    w.attr("masteryEffects", masteries.join(","));
    w.attrs(&spec.unread.attrs);
    w.enter();
    for (i, nodes) in spec.weapon_set_nodes.iter().enumerate().filter(|(_, nodes)| !nodes.is_empty()) {
        w.tag(&format!("WeaponSet{}", i + 1));
        w.attr("nodes", csv(nodes.iter().copied()));
        w.empty();
    }
    if !spec.jewel_sockets.is_empty() {
        w.tag("Sockets");
        w.enter();
        for (node, item) in sorted(&spec.jewel_sockets) {
            w.tag("Socket");
            w.attr("nodeId", node);
            w.attr("itemId", item);
            w.empty();
        }
        w.leave("Sockets");
    }
    if !(spec.node_overrides.is_empty() && spec.variant_overrides.is_empty() && spec.attribute_overrides.is_empty()) {
        w.tag("Overrides");
        w.enter();
        let mut overrides: Vec<_> = spec.node_overrides.iter().collect();
        overrides.sort_unstable_by_key(|(id, _)| **id);
        for (id, over) in overrides {
            w.tag("Override");
            w.attr("nodeId", id);
            w.attr("dn", &over.name);
            w.attrs(&over.unread);
            w.text("Override", &over.text);
        }
        for (node, effect) in sorted(&spec.variant_overrides) {
            w.tag("VariantOverride");
            w.attr("nodeId", node);
            w.attr("effectId", effect);
            w.empty();
        }
        if !spec.attribute_overrides.is_empty() {
            w.tag("AttributeOverride");
            for (key, wanted) in
                [("strNodes", AttributeChoice::Str), ("dexNodes", AttributeChoice::Dex), ("intNodes", AttributeChoice::Int)]
            {
                let chosen = spec.attribute_overrides.iter().filter(|(_, &choice)| choice == wanted);
                w.attr(key, csv(chosen.map(|(&node, _)| node)));
            }
            w.empty();
        }
        w.leave("Overrides");
    }
    w.raw(&spec.unread.xml);
    w.leave("Spec");
}

fn write_item_set(w: &mut XmlOut, set: &ItemSet, game: Game) {
    w.tag("ItemSet");
    w.attr("id", set.id);
    w.some("title", (!set.title.is_empty()).then_some(&set.title));
    match game {
        Game::Poe1 => w.attr("useSecondWeaponSet", set.weapon_set == 2),
        Game::Poe2 => w.attr("weaponSet", set.weapon_set),
    }
    w.attrs(&set.unread.attrs);
    w.enter();
    let mut slots: Vec<(&String, &u32)> = set.slots.iter().collect();
    slots.sort_unstable();
    for (name, item_id) in slots {
        w.tag("Slot");
        w.attr("name", name);
        w.attr("itemId", item_id);
        w.some("active", set.active_slots.get(name));
        w.attrs(set.slot_unread.get(name).map_or(&[], Vec::as_slice));
        w.empty();
    }
    for (slot, rune) in &set.body_runes {
        w.tag("RuneSlot");
        w.attr("slotName", slot);
        w.attr("runeName", rune);
        w.empty();
    }
    w.raw(&set.unread.xml);
    w.leave("ItemSet");
}

fn write_group(w: &mut XmlOut, group: &SocketGroup, removed: bool) {
    w.tag("Skill");
    w.some("removed", removed.then_some(true));
    w.some("id", (group.id != 0).then_some(group.id));
    w.attr("label", &group.label);
    w.attr("enabled", group.enabled);
    w.attr("includeInFullDPS", group.include_in_full_dps);
    w.some("groupCount", group.group_count);
    w.attr("mainActiveSkill", group.main_active_skill);
    for (name, excluded) in ["set1", "set2", "set3"].into_iter().zip(group.excluded_weapon_sets) {
        w.some(name, group.excluded_weapon_sets.contains(&true).then_some(!excluded));
    }
    w.some("slot", group.slot.as_ref());
    w.some("source", group.source.as_ref());
    w.some("imbuedSupport", group.gems.iter().find(|g| g.imbued).map(|g| &g.name_spec));
    w.some("mercenary", group.mercenary.then_some(true));
    w.attrs(&group.unread.attrs);
    w.enter();
    for gem in group.gems.iter().filter(|g| !g.imbued) {
        write_gem(w, gem);
    }
    w.raw(&group.unread.xml);
    w.leave("Skill");
}

fn write_gem(w: &mut XmlOut, gem: &Gem) {
    w.tag("Gem");
    w.some("gemId", (!gem.gem_id.is_empty()).then_some(&gem.gem_id));
    w.some("skillId", (!gem.skill_id.is_empty()).then_some(&gem.skill_id));
    w.some("variantId", gem.variant_id.as_ref());
    w.attr("nameSpec", &gem.name_spec);
    w.attr("level", gem.level);
    w.attr("quality", gem.quality);
    w.some("corruptLevel", (gem.corrupt_level != 0).then_some(gem.corrupt_level));
    w.some("corrupted", gem.corrupted.then_some(true));
    w.attr("count", gem.count);
    w.attr("enabled", gem.enabled);
    w.attr("enableGlobal1", gem.enable_global[0]);
    w.attr("enableGlobal2", gem.enable_global[1]);
    w.some("skillPart", gem.skill_part);
    w.some("skillStageCount", gem.skill_stage_count);
    w.some("skillMineCount", gem.skill_mine_count);
    w.some("skillMinion", gem.skill_minion.as_ref());
    w.some("skillMinionItemSet", gem.skill_minion_item_set);
    w.some("skillMinionSkill", gem.skill_minion_skill);
    w.attrs(&gem.unread.attrs);
    if gem.stat_sets.is_empty() && gem.unread.xml.is_empty() {
        return w.empty();
    }
    w.enter();
    for (effect, index) in &gem.stat_sets {
        w.tag("StatSetIndex");
        w.attr("grantedEffect", effect);
        w.attr("index", index);
        w.empty();
    }
    w.raw(&gem.unread.xml);
    w.leave("Gem");
}

fn write_config_set(w: &mut XmlOut, set: &ConfigSet) {
    w.tag("ConfigSet");
    w.attr("id", set.id);
    w.some("title", (!set.title.is_empty()).then_some(&set.title));
    w.attrs(&set.unread.attrs);
    w.enter();
    for (kind, values) in [("Input", &set.inputs), ("Placeholder", &set.placeholders)] {
        let mut values: Vec<_> = values.iter().collect();
        values.sort_unstable_by_key(|(name, _)| *name);
        for (name, value) in values {
            w.tag(kind);
            w.attr("name", name);
            match value {
                ConfigValue::Bool(b) => w.attr("boolean", b),
                ConfigValue::Number(n) => w.attr("number", n),
                ConfigValue::String(s) => w.attr("string", s),
            }
            w.empty();
        }
    }
    for block in &set.custom_mods {
        w.tag("CustomModifierBlock");
        w.attr("title", &block.title);
        w.attr("enabled", block.enabled);
        w.text("CustomModifierBlock", &block.text);
    }
    w.raw(&set.unread.xml);
    w.leave("ConfigSet");
}

#[derive(Clone, Debug, Default)]
pub struct SavedNumbers {
    pub player: Vec<(&'static str, f64)>,
    pub minion: Vec<(&'static str, f64)>,
    pub full_dps: Vec<SavedDps>,
}

#[derive(Clone, Debug, Default)]
pub struct SavedDps {
    pub name: String,
    pub dps: f64,
    pub source: String,
}

pub fn write_build_xml(build: &Build, numbers: &SavedNumbers) -> Result<String> {
    let nothing = Unread::default();
    let unread = |section: &str| build.unread.get(section).unwrap_or(&nothing);
    let root = build.game.xml_root();
    let mut w = XmlOut::default();
    w.out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    w.tag(root);
    w.enter();

    w.tag("Build");
    w.attr("level", build.level);
    w.attr("targetVersion", &build.target_version);
    w.attr("className", &build.class_name);
    w.attr("ascendClassName", &build.ascend_class_name);
    w.attr("mainSocketGroup", build.main_socket_group);
    w.some("bandit", build.bandit.as_ref());
    w.some("pantheonMajorGod", build.pantheon_major.as_ref());
    w.some("pantheonMinorGod", build.pantheon_minor.as_ref());
    w.attrs(&unread("Build").attrs);
    w.enter();
    for (kind, ids) in [("Spectre", &build.spectres), ("BeastCompanion", &build.beasts)] {
        for id in ids {
            w.tag(kind);
            w.attr("id", id);
            w.empty();
        }
    }
    for line in &numbers.full_dps {
        w.tag("FullDPSSkill");
        w.attr("stat", &line.name);
        w.attr("value", line.dps);
        w.attr("skillPart", "");
        w.attr("source", &line.source);
        w.empty();
    }
    for (kind, stats) in [("PlayerStat", &numbers.player), ("MinionStat", &numbers.minion)] {
        for (stat, value) in stats {
            w.tag(kind);
            w.attr("stat", stat);
            w.attr("value", value);
            w.empty();
        }
    }
    w.raw(&unread("Build").xml);
    w.leave("Build");

    w.tag("Tree");
    w.attr("activeSpec", build.active_spec);
    w.attrs(&unread("Tree").attrs);
    w.enter();
    for spec in &build.specs {
        write_spec(&mut w, spec);
    }
    w.raw(&unread("Tree").xml);
    w.leave("Tree");

    w.tag("Items");
    w.attr("activeItemSet", build.active_item_set);
    match (build.game, build.active_item_set_ref()) {
        (Game::Poe1, Some(set)) => w.attr("useSecondWeaponSet", set.weapon_set == 2),
        (Game::Poe2, Some(set)) => w.attr("weaponSet", set.weapon_set),
        _ => {}
    }
    let of_set = |name: &str| matches!(name, "weaponSet" | "useSecondWeaponSet");
    unread("Items").attrs.iter().filter(|(name, _)| !of_set(name)).for_each(|(name, value)| w.attr(name, value));
    w.enter();
    let mut unordered: Vec<u32> = build.items.keys().copied().filter(|id| !build.item_order.contains(id)).collect();
    unordered.sort_unstable();
    for item in build.item_order.iter().chain(&unordered).filter_map(|id| build.items.get(id)) {
        w.tag("Item");
        w.attr("id", item.id);
        w.attrs(&item.unread.attrs);
        w.out.push('>');
        w.escaped(item.raw.trim_end());
        w.out.push('\n');
        w.depth += 1;
        for (id, range) in sorted(&item.mod_ranges) {
            w.tag("ModRange");
            w.attr("id", id);
            w.attr("range", range);
            w.empty();
        }
        w.raw(&item.unread.xml);
        w.leave("Item");
    }
    for set in &build.item_sets {
        write_item_set(&mut w, set, build.game);
    }
    w.raw(&unread("Items").xml);
    w.leave("Items");

    w.tag("Skills");
    w.attr("activeSkillSet", build.active_skill_set);
    w.attrs(&unread("Skills").attrs);
    w.enter();
    for set in &build.skill_sets {
        w.tag("SkillSet");
        w.attr("id", set.id);
        w.some("title", set.title.as_ref());
        w.attrs(&set.unread.attrs);
        w.enter();
        for group in &set.groups {
            write_group(&mut w, group, false);
        }
        for group in &set.removed_groups {
            write_group(&mut w, group, true);
        }
        w.raw(&set.unread.xml);
        w.leave("SkillSet");
    }
    w.raw(&unread("Skills").xml);
    w.leave("Skills");

    w.tag("Config");
    w.attr("activeConfigSet", build.active_config_set);
    w.attrs(&unread("Config").attrs);
    w.enter();
    for set in &build.config_sets {
        write_config_set(&mut w, set);
    }
    w.raw(&unread("Config").xml);
    w.leave("Config");

    w.tag("Party");
    w.attrs(&unread("Party").attrs);
    w.enter();
    if !build.party_auras.is_empty() {
        w.tag("ImportedBuffs");
        w.attr("name", "Aura");
        w.text("ImportedBuffs", &build.party_auras);
    }
    w.raw(&unread("Party").xml);
    w.leave("Party");

    w.tag("Notes");
    w.text("Notes", &build.notes);

    w.raw(&unread("").xml);
    w.leave(root);
    Ok(w.out)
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
    fn a_jewel_follows_the_weapon_set_of_the_weapon_it_is_in() {
        assert!(slot_active_for_weapon_set("Weapon 1 Swap Jewel Socket 1", 2));
        assert!(!slot_active_for_weapon_set("Weapon 1 Swap Jewel Socket 1", 1));
        assert!(!slot_active_for_weapon_set("Weapon 1 Set 3 Jewel Socket 1", 1));
        assert!(slot_active_for_weapon_set("Weapon 1 Jewel Socket 1", 1));
    }

    #[test]
    fn finds_the_same_item_by_slot_as_in_the_whole_list() {
        let mut build = Build::empty(Game::Poe1);
        let item = |id: u32, raw: &str| (id, crate::parse_item_text(id, raw, FxHashMap::default()));
        build.items = FxHashMap::from_iter([
            item(1, "Rarity: RARE\nGale Band\nGold Ring"),
            item(2, "Rarity: MAGIC\nQuicksilver Flask\nImplicits: 0\nApplies its Effect Constantly"),
            item(3, "Rarity: MAGIC\nJade Flask"),
        ]);
        let worn = [("Ring 1", 1), ("Flask 1", 2), ("Flask 2", 3), ("Weapon 1 Swap", 1)];
        let slots = worn.map(|(slot, id)| (slot.to_string(), id)).into_iter().collect();
        build.item_sets = vec![ItemSet { id: 1, slots, ..Default::default() }];
        build.active_item_set = 1;
        let all = build.equipped_items();
        assert_eq!(all.len(), 2);
        for slot in ["Ring 1", "ring 1", "Ring 2", "Flask 1", "flask 1", "Flask 2", "Weapon 1 Swap", "Jewel"] {
            let listed = all.iter().find(|(own, _)| own.eq_ignore_ascii_case(slot)).map(|(_, item)| item.id);
            assert_eq!(build.equipped_in(slot).map(|item| item.id), listed, "{slot}");
        }
    }

    #[test]
    fn keeps_mercenary_skills_apart_from_the_players() {
        let xml = r#"<PathOfBuilding><Build level="90" mainSocketGroup="1"/><Skills activeSkillSet="1"><SkillSet id="1">
<Skill enabled="true" mercenary="true"><Gem skillId="MercenaryCleave" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="CallMercenary" enabled="true"/></Skill>
<Skill enabled="true"><Gem skillId="Cleave" enabled="true"/></Skill>
</SkillSet></Skills></PathOfBuilding>"#;
        let build = parse_build_xml(xml).unwrap();
        assert!(build.mercenary_fights());
        let own = build.without_mercenary_skills();
        assert!(!own.mercenary_fights());
        assert_eq!(own.main_group_index(), 1);
        let hired = own.mercenary_groups.as_ref().unwrap();
        assert_eq!(hired.chosen, Some(0));
        assert_eq!(hired.groups[0].gems[0].skill_id, "MercenaryCleave");
        assert!(hired.groups[2].gems.is_empty());
        let saved = write_build_xml(&build, &SavedNumbers::default()).unwrap();
        assert!(parse_build_xml(&saved).unwrap().mercenary_fights());
    }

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

        let numbers = SavedNumbers {
            player: vec![("Life", 5420.0)],
            minion: vec![("Life", 310.5)],
            full_dps: vec![SavedDps { name: "2x Arc".to_string(), dps: 1234.5, source: String::new() }],
        };
        let written = write_build_xml(&parsed, &numbers).unwrap();
        assert!(written.contains(r#"<PlayerStat stat="Life" value="5420"/>"#));
        assert!(written.contains(r#"<MinionStat stat="Life" value="310.5"/>"#));
        assert!(written.contains(r#"<FullDPSSkill stat="2x Arc" value="1234.5" skillPart="" source=""/>"#));
        let reparsed = parse_build_xml(&written).unwrap();
        assert_eq!(reparsed.game, parsed.game);
        assert_eq!(reparsed.player_stats.get("Life"), Some(&5420.0));
        assert_eq!(reparsed.level, parsed.level);
        assert_eq!(reparsed.specs[0].allocated, parsed.specs[0].allocated);
        assert_eq!(reparsed.specs[0].mastery_effects, parsed.specs[0].mastery_effects);
        assert_eq!(reparsed.items[&1].explicits[0].text, "+40% to Fire Resistance");
        assert_eq!(reparsed.skill_sets[0].groups[0].gems[0].level, 20);
        assert_eq!(reparsed.notes, parsed.notes);
    }

    #[test]
    fn saving_keeps_what_the_engine_does_not_read() {
        let xml = r#"<PathOfBuilding2>
	<Build level="98" viewMode="TREE"/>
	<Tree activeSpec="1">
		<Spec classId="2" ascendClassId="1" nodes="4,16,30" classInternalId="7">
			<WeaponSet1 nodes="16"/>
			<Notes><Note nodeId="4">Take first</Note></Notes>
			<Overrides>
				<AttributeOverride strNodes="4" dexNodes="" intNodes="30"/>
			</Overrides>
		</Spec>
	</Tree>
	<Items activeItemSet="1">
		<Item id="9" variant="2">Rarity: RARE
Pain Loop
Amethyst Ring
			<ModRange id="1" range="0.25"/>
		</Item>
		<Item id="1">Rarity: NORMAL
Amethyst Ring</Item>
		<ItemSet id="1" weaponSet="3">
			<Slot name="Ring 1" itemId="9" note="Upgrade"/>
			<RuneSlot slotName="Helmet Rune #1" runeName="Perfect Body Rune"/>
		</ItemSet>
	</Items>
	<Skills activeSkillSet="1">
		<SkillSet id="1">
			<Skill id="1" enabled="true" set1="true" set2="false">
				<Gem skillId="ArcPlayer" nameSpec="Arc" level="20" corruptLevel="1" corrupted="true" skillPartCalcs="2"/>
			</Skill>
			<Skill id="2" enabled="true" removed="true" removedSource="Item:8:Wand" removedSlot="Weapon 1" removedSkillId="Spark">
				<Gem skillId="SparkPlayer" nameSpec="Spark" level="5">
					<StatSetIndex grantedEffect="SparkPlayer" index="2"/>
				</Gem>
			</Skill>
		</SkillSet>
	</Skills>
	<Config>
		<ConfigSet id="1">
			<CustomModifierBlock title="Mine" enabled="false">+5 to Strength
+6 to Dexterity</CustomModifierBlock>
			<Placeholder name="ChillStacks" number="3"/>
		</ConfigSet>
	</Config>
	<Calcs><Input name="skill_number" number="4"/></Calcs>
	<Notes>Line one
"Line" &lt;two&gt;</Notes>
</PathOfBuilding2>"#;
        let build = parse_build_xml(xml).unwrap();
        let set = &build.skill_sets[0];
        assert_eq!((set.groups.len(), set.removed_groups.len()), (1, 1));
        assert!(set.groups[0].gems[0].stat_sets.is_empty());
        assert_eq!(set.groups[0].excluded_weapon_sets, [false, true, true]);
        assert_eq!(build.notes, "Line one\n\"Line\" <two>");
        assert!(build.config_sets[0].inputs.is_empty());

        let saved = write_build_xml(&build, &SavedNumbers::default()).unwrap();
        for kept in [
            r#"viewMode="TREE""#,
            r#"classInternalId="7""#,
            r#"<WeaponSet1 nodes="16"/>"#,
            r#"<Note nodeId="4">Take first</Note>"#,
            r#"strNodes="4" dexNodes="" intNodes="30""#,
            r#"<Item id="9" variant="2">"#,
            r#"<ModRange id="1" range="0.25"/>"#,
            r#"weaponSet="3""#,
            r#"note="Upgrade""#,
            r#"runeName="Perfect Body Rune""#,
            r#"corruptLevel="1" corrupted="true""#,
            r#"skillPartCalcs="2""#,
            r#"removed="true""#,
            r#"removedSource="Item:8:Wand" removedSlot="Weapon 1" removedSkillId="Spark""#,
            r#"<StatSetIndex grantedEffect="SparkPlayer" index="2"/>"#,
            r#"title="Mine" enabled="false""#,
            r#"<Placeholder name="ChillStacks" number="3"/>"#,
            r#"<Calcs><Input name="skill_number" number="4"/></Calcs>"#,
        ] {
            assert!(saved.contains(kept), "{kept} is missing from\n{saved}");
        }
        assert!(saved.find("<Item id=\"9\"") < saved.find("<Item id=\"1\""));
        assert_eq!(write_build_xml(&parse_build_xml(&saved).unwrap(), &SavedNumbers::default()).unwrap(), saved);
    }
}
