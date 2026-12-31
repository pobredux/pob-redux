use redux_calc::Refit;
use redux_core::build::ITEM_GRANTED_SOCKETS;
use redux_core::{Game, Item, ItemSet, Node, NodeId, NodeKind, Result};
use redux_data::ItemBaseDef;
use serde_json::{json, Value};

use super::{failed, or_null, whole, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("list_slots", |s, _| Ok(s.slots())),
    ("equip_item", |s, p| s.equip(p, whole(&p["itemId"]).unwrap_or(0))),
    ("unequip_item", |s, p| s.equip(p, 0)),
    ("move_item", move_item),
    ("delete_item", delete_item),
    ("set_slot_active", set_slot_active),
    ("set_weapon_set", set_weapon_set),
];

const POE1_SLOTS: [&str; 18] = [
    "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Ring 3", "Belt", "Graft 1", "Graft 2", "Flask 1",
    "Flask 2", "Flask 3", "Flask 4", "Flask 5",
];
const POE1_WICKERMAN: [&str; 4] = ["Head", "Body", "Arm", "Leg"];
const POE1_HOLDS_JEWELS: [&str; 5] = ["Helmet", "Gloves", "Body Armour", "Boots", "Belt"];
const POE2_SLOTS: [&str; 25] = [
    "Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots", "Amulet", "Ring 1", "Ring 2", "Ring 3", "Belt", "Charm 1", "Charm 2", "Charm 3",
    "Charm 4", "Charm 5", "Charm 6", "Flask 1", "Flask 2", "Arm 1", "Arm 2", "Leg 1", "Leg 2", "Prospero's Coin 1", "Prospero's Coin 2",
];
const POE2_HOLDS_JEWELS: [&str; 8] = ["Helmet", "Gloves", "Body Armour", "Boots", "Belt", "Ring 1", "Ring 2", "Ring 3"];
const SYNONYMS: [(&str, &str); 20] = [
    ("weapon", "Weapon 1"),
    ("mainhand", "Weapon 1"),
    ("weapon1", "Weapon 1"),
    ("offhand", "Weapon 2"),
    ("shield", "Weapon 2"),
    ("weapon2", "Weapon 2"),
    ("helm", "Helmet"),
    ("head", "Helmet"),
    ("chest", "Body Armour"),
    ("body", "Body Armour"),
    ("armour", "Body Armour"),
    ("armor", "Body Armour"),
    ("bodyarmor", "Body Armour"),
    ("ring", "Ring 1"),
    ("ring1", "Ring 1"),
    ("ring2", "Ring 2"),
    ("neck", "Amulet"),
    ("flask", "Flask 1"),
    ("charm", "Charm 1"),
    ("bodyarmour", "Body Armour"),
];

/// The passive section that remembers the main skill of each weapon set: a group id and its set.
pub(super) const MAINS: &str = "weapon set mains";

struct Slot {
    name: String,
    label: String,
    node: Option<NodeId>,
    weapon_set: Option<u32>,
    /// The slot whose item has this socket, and the number of the socket.
    held_by: Option<(String, u32)>,
    group: Option<&'static str>,
}

impl Slot {
    fn plain(name: &str) -> Self {
        Self { name: name.into(), label: name.into(), node: None, weapon_set: None, held_by: None, group: None }
    }

    fn sockets(&self, kind: &str) -> impl Iterator<Item = Slot> + use<'_> {
        let (short, full) = if kind == "Abyssal" { ("Abyssal", "Abyssal Socket") } else { ("Jewel", "Jewel Socket") };
        (1..=6).map(move |index| Slot {
            name: format!("{} {full} {index}", self.name),
            label: format!("{short} #{index}"),
            weapon_set: self.weapon_set,
            held_by: Some((self.name.clone(), index)),
            ..Slot::plain("")
        })
    }
}

fn takes_activation(slot: &str) -> bool {
    slot.contains("Flask") || slot.contains("Charm")
}

const BODY_RUNES: [&str; 5] = ["Helmet Rune #1", "Body Armour Rune #1", "Body Armour Rune #2", "Gloves Rune #1", "Boots Rune #1"];

pub(super) fn empty_set(game: Game) -> ItemSet {
    let body_runes = if game == Game::Poe2 { BODY_RUNES.map(|slot| (slot.into(), "None".into())).into() } else { Vec::new() };
    ItemSet { weapon_set: 1, body_runes, ..Default::default() }
}

/// The type a numbered slot takes, and its number.
fn slot_kind(slot: &str) -> (&str, Option<u32>) {
    match slot.rsplit_once(' ') {
        Some((kind, index)) if index.bytes().all(|b| b.is_ascii_digit()) => (kind, index.parse().ok()),
        _ => (slot, None),
    }
}

fn sockets_held(game: Game, item: &Item) -> u32 {
    if game == Game::Poe2 {
        return item.sockets.matches('J').count() as u32;
    }
    let count = |line: &str| line.trim().strip_prefix("Has ")?.split_once(" Abyssal Socket")?.0.parse::<u32>().ok();
    item.all_mod_lines().filter_map(|line| count(&line.text)).sum()
}

fn plain_name(name: &str) -> String {
    name.chars().filter(|c| !matches!(c, ' ' | '\t' | '_' | '-')).collect::<String>().to_ascii_lowercase()
}

const WEAPONS_WITHOUT_ATTACKS: [&str; 5] = ["Wand", "Staff", "Sceptre", "Trap", "Fishing Rod"];

impl Session {
    fn slot_list(&self) -> Vec<Slot> {
        let (game, mut out) = (self.game(), Vec::new());
        let (names, holders, kind) = match game {
            Game::Poe1 => (&POE1_SLOTS[..], &POE1_HOLDS_JEWELS[..], "Abyssal"),
            Game::Poe2 => (&POE2_SLOTS[..], &POE2_HOLDS_JEWELS[..], "Jewel"),
        };
        for name in names {
            if !name.starts_with("Weapon") {
                let slot = Slot::plain(name);
                let sockets: Vec<Slot> = if holders.contains(name) { slot.sockets(kind).collect() } else { Vec::new() };
                out.push(slot);
                out.extend(sockets);
                continue;
            }
            let hands: Vec<Slot> = if game == Game::Poe1 { vec![("", 1), (" Swap", 2)] } else { vec![("", 1), (" Swap", 2), (" Set 3", 3)] }
                .into_iter()
                .map(|(ending, set)| Slot { name: format!("{name}{ending}"), weapon_set: Some(set), ..Slot::plain(name) })
                .collect();
            let of = |hand: &Slot| hand.sockets(kind).collect::<Vec<_>>();
            let mut sockets: Vec<Slot> = hands.iter().flat_map(of).collect();
            if game == Game::Poe1 {
                sockets.rotate_left(6);
            }
            out.extend(hands);
            out.extend(sockets);
        }
        if game == Game::Poe1 {
            out.extend(POE1_WICKERMAN.map(|name| Slot { group: Some("wickerman"), ..Slot::plain(name) }));
        }
        let holds = |node: &&Node| node.kind == NodeKind::Socket || node.contains_jewel_socket;
        let mut sockets: Vec<NodeId> = self.tree().nodes().iter().filter(holds).map(|node| node.id).collect();
        sockets.sort_unstable();
        out.extend(sockets.into_iter().map(|id| Slot { name: format!("Jewel {id}"), label: "Socket".into(), node: Some(id), ..Slot::plain("") }));
        out
    }

    pub(super) fn held(&self, slot: &str) -> u32 {
        let id = match slot.strip_prefix("Jewel ").and_then(|node| node.parse::<NodeId>().ok()) {
            Some(node) => self.build.active_spec_ref().and_then(|spec| spec.jewel_sockets.get(&node)),
            None => self.build.active_item_set_ref().and_then(|set| set.slots.get(slot)),
        };
        id.copied().filter(|id| self.build.items.contains_key(id)).unwrap_or(0)
    }

    pub(super) fn is_worn(&self, item: u32) -> bool {
        self.slot_list().iter().any(|slot| self.held(&slot.name) == item)
    }

    pub(super) fn put(&mut self, slot: &str, item: u32) {
        if let Some(node) = slot.strip_prefix("Jewel ").and_then(|node| node.parse::<NodeId>().ok()) {
            let index = self.active_spec_index();
            if let Some(spec) = self.build.specs.get_mut(index) {
                if item == 0 { spec.jewel_sockets.remove(&node) } else { spec.jewel_sockets.insert(node, item) };
            }
            return;
        }
        let was_empty = self.held(slot) == 0;
        let own = self.build.active_item_set_ref().map(|set| set.id);
        let Some(set) = self.build.item_sets.iter_mut().find(|set| Some(set.id) == own) else { return };
        if item == 0 {
            set.slots.remove(slot);
        } else {
            set.slots.insert(slot.into(), item);
            if was_empty && takes_activation(slot) {
                set.active_slots.insert(slot.into(), true);
            }
        }
    }

    /// The slot a caller means, with case and spaces ignored.
    fn slot_named(&self, wanted: &Value) -> Result<Slot> {
        let Some(raw) = wanted.as_str().map(str::to_string).or_else(|| wanted.as_u64().map(|n| n.to_string())) else {
            return Err(failed("unknown slot"));
        };
        let mut slots = self.slot_list();
        let plain = plain_name(&raw);
        let synonym = SYNONYMS.iter().find(|(own, _)| *own == plain).map(|&(_, name)| name);
        let node = raw.trim_end().rsplit(|c: char| !c.is_ascii_digit()).next().filter(|node| !node.is_empty()).map(|node| format!("Jewel {node}"));
        let exact = |slot: &Slot| slot.name == raw;
        let found = slots.iter().position(exact);
        let found = found.or_else(|| slots.iter().position(|slot| Some(slot.name.as_str()) == synonym));
        let found = found.or_else(|| slots.iter().position(|slot| plain_name(&slot.name) == plain));
        let found = found.or_else(|| slots.iter().position(|slot| Some(&slot.name) == node.as_ref()));
        match found {
            Some(index) => Ok(slots.swap_remove(index)),
            None => {
                let open: Vec<&str> = slots.iter().filter(|slot| !self.is_inactive(slot)).map(|slot| slot.name.as_str()).collect();
                Err(failed(format!("unknown slot {raw}; slots: {}", open.join(", "))))
            }
        }
    }

    pub(super) fn slot_name(&self, wanted: &Value) -> Result<String> {
        self.slot_named(wanted).map(|slot| slot.name)
    }

    fn is_inactive(&self, slot: &Slot) -> bool {
        match (&slot.held_by, slot.node) {
            (Some((holder, index)), _) => self.build.items.get(&self.held(holder)).is_none_or(|item| *index > sockets_held(self.game(), item)),
            (_, Some(node)) => self.build.active_spec_ref().is_none_or(|spec| !spec.allocated.contains(&node)),
            _ => false,
        }
    }

    /// Whether PoB offers this item for the slot.
    pub(super) fn fits(&self, item: &Item, slot: &str) -> bool {
        let Some(base) = self.engine.bases().for_item(item) else { return false };
        let class = base.item_class.as_str();
        let (kind, index) = slot_kind(slot);
        if kind == "Jewel" {
            return class == "Jewel" && index.is_some_and(|node| self.jewel_fits(item, base, node));
        }
        let poe2 = self.game() == Game::Poe2;
        if poe2 && class == "Flask" && kind == "Flask" {
            let (life, mana) = (base.flask_life > 0.0, base.flask_mana > 0.0);
            let own = index == Some(1) && life || index == Some(2) && mana;
            let either = |line: &str| line.eq_ignore_ascii_case("Life and Mana Flasks can be equipped in either slot");
            let belt = self.build.items.get(&self.held("Belt"));
            return own || (life || mana) && belt.is_some_and(|belt| belt.all_mod_lines().any(|line| either(line.text.trim())));
        }
        if class == kind || class == "Transcendent Limb" && base.name.ends_with(kind) {
            return true;
        }
        if let Some((holder, _)) = slot.split_once(" Jewel Socket ") {
            let holder = self.build.items.get(&self.held(holder));
            return class == "Jewel" && item.rarity != redux_core::ItemRarity::Unique && holder.is_some_and(|holder| {
                let mut limits = holder.all_mod_lines().filter_map(|line| line.text.trim().strip_prefix("You can only socket ")?.split_once(" Jewels in this item")).peekable();
                limits.peek().is_none() || limits.any(|(name, _)| name.eq_ignore_ascii_case(&base.name))
            });
        }
        if slot.contains("Abyssal Socket") {
            return class == "Jewel" && base.name.ends_with(" Eye Jewel");
        }
        if class == "Viscera" {
            return base.tags.iter().any(|tag| *tag == format!("viscera_{}", slot.to_ascii_lowercase()));
        }
        if class == "Tincture" {
            return kind == "Flask";
        }
        if slot.starts_with("Weapon 1") {
            return base.attack_rate.is_some() || poe2 && WEAPONS_WITHOUT_ATTACKS.contains(&class);
        }
        let Some(hand) = slot.strip_prefix("Weapon 2") else { return false };
        let main = format!("Weapon 1{hand}");
        let mut trial = self.build.clone();
        let own = trial.active_item_set_ref().map(|set| set.id);
        if let Some(set) = trial.item_sets.iter_mut().find(|set| Some(set.id) == own) {
            set.slots.insert(slot.into(), item.id);
        }
        let holder = self.build.items.get(&self.held(&main));
        !redux_calc::off_hands_that_leave(&trial, &main, holder, self.tree(), self.engine.bases()).iter().any(|lost| lost == slot)
    }

    fn jewel_fits(&self, item: &Item, base: &ItemBaseDef, node: NodeId) -> bool {
        let Some(socket) = self.tree().node_by_id(node) else { return false };
        let special = item.rarity.is_unique();
        let (charm, for_charms) = (base.name.ends_with(" Charm"), socket.name == "Charm Socket");
        if self.game() == Game::Poe2 {
            return !(special && ITEM_GRANTED_SOCKETS.contains(&node)) && !(socket.contains_jewel_socket && (special || base.name.starts_with("Time")));
        }
        if charm || for_charms {
            return charm && for_charms;
        }
        let size = socket.expansion_jewel.map(|own| own.size);
        if base.name == "Mycelium Core" {
            return size == Some(2);
        }
        let cluster = ["Small", "Medium", "Large"].iter().position(|own| base.name == format!("{own} Cluster Jewel"));
        cluster.is_none_or(|own| size.is_some_and(|size| own <= usize::from(size)))
    }

    /// Takes off what a change of gear leaves no place for.
    pub(super) fn drop_misfits(&mut self) {
        for slot in self.slot_list() {
            let held = self.held(&slot.name);
            let Some(item) = self.build.items.get(&held) else { continue };
            let closed = self.game() == Game::Poe1 && slot.held_by.is_some() && self.is_inactive(&slot);
            if self.engine.bases().for_item(item).is_none() {
                continue;
            }
            if closed || !self.fits(item, &slot.name) {
                self.put(&slot.name, 0);
            }
        }
    }

    /// Charms leave when their set loses the slots. A set never opened before may plan with three.
    pub(super) fn drop_charms(&mut self) -> Result<()> {
        let Some(set) = self.build.active_item_set_ref().filter(|_| self.game() == Game::Poe2) else { return Ok(()) };
        let id = set.id;
        if !set.slots.iter().any(|(slot, item)| slot.starts_with("Charm ") && *item != 0) {
            self.charm_limits.remove(&id);
            return Ok(());
        }
        let limit = self.engine.charm_slots()? as u32;
        let known = self.charm_limits.insert(id, limit);
        let keep = if known.is_some_and(|known| limit < known) { limit } else { limit.max(3) };
        let lost: Vec<String> = (keep + 1..=6).map(|index| format!("Charm {index}")).filter(|slot| self.held(slot) != 0).collect();
        if lost.is_empty() {
            return Ok(());
        }
        for slot in &lost {
            self.put(slot, 0);
            self.build.item_sets.iter_mut().filter(|set| set.id == id).for_each(|set| set.active_slots.retain(|own, _| own != slot));
        }
        self.engine.set_build(self.build.clone())
    }

    fn equip(&mut self, params: &Value, id: u32) -> Result<Value> {
        let slot = self.slot_named(&params["slot"])?;
        if id != 0 {
            let item = self.build.items.get(&id).ok_or_else(|| failed("unknown item id"))?;
            if !self.fits(item, &slot.name) {
                return Err(failed(format!("{} does not fit {}", item.name, slot.name)));
            }
            if let Some(node) = slot.node.filter(|_| params["strict"] == true && self.is_inactive(&slot)) {
                return Err(failed(format!("{} is not allocated, so a jewel there would do nothing. Allocate node {node} first.", slot.name)));
            }
        }
        self.gear_edit(|own| own.put(&slot.name, id))
    }

    fn gear_edit(&mut self, change: impl FnOnce(&mut Self)) -> Result<Value> {
        self.edit(|own| {
            change(own);
            own.drop_misfits();
            own.refit = Refit::Every;
            Ok(())
        })?;
        Ok(self.slots())
    }

    fn slots(&self) -> Value {
        let build = &self.build;
        let set = build.active_item_set_ref();
        let open_set = set.map_or(1, |set| set.weapon_set);
        let third_ring = self.engine.modifiers_named("AdditionalRingSlot").is_ok_and(|found| !found.is_empty());
        let coins = self.granting_lines().iter().any(|line| line.trim().eq_ignore_ascii_case("You can equip up to 2 Prospero's Coins"));
        let player = self.engine.numbers().map(|numbers| numbers.player).unwrap_or_default();
        let charms = player.iter().find(|(name, _)| *name == "CharmLimit").map_or(0, |(_, limit)| *limit as u32);
        let version = build.active_spec_ref().and_then(|spec| spec.tree_version.as_deref()).unwrap_or_default();
        let mut sockets = 0;
        let mut answer = Vec::new();
        for slot in self.slot_list() {
            let id = self.held(&slot.name);
            let item = build.items.get(&id);
            let inactive = self.is_inactive(&slot);
            let (kind, index) = slot_kind(&slot.name);
            let holder = slot.held_by.as_ref().map(|(holder, _)| holder.as_str());
            let shown = !inactive
                && slot.weapon_set.is_none_or(|set| set == open_set)
                && match kind {
                    "Charm" => index.is_none_or(|index| index <= 3 || index <= charms),
                    "Graft" => version.contains("3_27"),
                    "Prospero's Coin" => coins,
                    _ => slot.group.is_none() || version.contains("3_30"),
                }
                && (slot.name != "Ring 3" && holder != Some("Ring 3") || third_ring);
            let mut label = slot.label;
            if slot.node.is_some() && !inactive {
                sockets += 1;
                label = format!("Socket #{sockets}");
            }
            let active = takes_activation(&slot.name).then(|| set.and_then(|set| set.active_slots.get(&slot.name)).copied().unwrap_or(false));
            answer.push(json!({
                "slot": slot.name,
                "label": label,
                "itemId": id,
                "itemName": item.map(redux_calc::shown_name),
                "itemRarity": item.map(|item| format!("{:?}", item.rarity).to_uppercase()),
                "nodeId": slot.node,
                "weaponSet": slot.weapon_set,
                "group": slot.group,
                "shown": shown,
                "inactive": inactive,
                "active": or_null(active),
            }));
        }
        json!({ "slots": answer, "activeItemSet": build.active_item_set, "weaponSet": open_set, "weaponSetCount": self.weapon_set_count() })
    }

    pub(super) fn set_of_slot(slot: Option<&str>) -> Option<u32> {
        let own = slot?.strip_prefix("Weapon ")?;
        Some(if own.contains("Set 3") { 3 } else if own.contains("Swap") { 2 } else { 1 })
    }

    pub(super) fn usable_in(&self, group: usize, set: u32) -> bool {
        let Some(group) = self.skill_set().ok().and_then(|own| own.groups.get(group)) else { return false };
        Self::set_of_slot(group.slot.as_deref()).is_none_or(|own| own == set) && (self.game() == Game::Poe1 || !group.excluded_weapon_sets[(set.clamp(1, 3) - 1) as usize])
    }

    fn marked(&self, group: u32, set: u32) -> bool {
        let marks = self.build.unread.get(MAINS).map_or(&[][..], |own| &own.attrs);
        marks.iter().any(|(own, of)| *own == group.to_string() && *of == set.to_string())
    }

    pub(super) fn remember_main(&mut self) {
        let main = self.build.main_group_index();
        let set = self.build.active_item_set_ref().map_or(1, |set| set.weapon_set);
        let set = if self.usable_in(main, set) { set } else { (1..3).find(|&set| self.usable_in(main, set)).unwrap_or(3) };
        let Ok(groups) = self.skill_set().map(|own| own.groups.iter().map(|group| group.id.to_string()).collect::<Vec<_>>()) else { return };
        let Some(own) = groups.get(main).cloned() else { return };
        let marks = &mut self.build.unread.entry(MAINS.into()).or_default().attrs;
        marks.retain(|(group, of)| *of != set.to_string() || !groups.contains(group));
        marks.push((own, set.to_string()));
    }

    pub(super) fn main_for(&self, set: u32) -> Option<usize> {
        let groups = &self.skill_set().ok()?.groups;
        let marked = groups.iter().enumerate().find(|(index, group)| self.marked(group.id, set) && group.enabled && self.usable_in(*index, set));
        if let Some((index, _)) = marked {
            return Some(index);
        }
        let main = self.build.main_group_index();
        if self.usable_in(main, set) {
            return Some(main);
        }
        Self::set_of_slot(groups.get(main)?.slot.as_deref())?;
        groups.iter().position(|group| Self::set_of_slot(group.slot.as_deref()) == Some(set))
    }
}

fn move_item(session: &mut Session, params: &Value) -> Result<Value> {
    let id = whole(&params["itemId"]).unwrap_or(0);
    let item = session.build.items.get(&id).ok_or_else(|| failed("unknown item id"))?.clone();
    let to = session.slot_named(&params["to"])?.name;
    if !session.fits(&item, &to) {
        return Err(failed(format!("{} does not fit {to}", item.name)));
    }
    let from = if params["from"].is_string() { Some(session.slot_named(&params["from"])?.name) } else { None };
    session.gear_edit(|own| {
        if params["copy"] == true {
            let copy = own.build.items.keys().max().map_or(1, |last| last + 1);
            own.build.items.insert(copy, Item { id: copy, ..item });
            own.build.item_order.push(copy);
            return own.put(&to, copy);
        }
        let held = own.held(&to);
        own.put(&to, id);
        if let Some(from) = from.filter(|from| *from != to && own.held(from) == id) {
            let back = own.build.items.get(&held).filter(|_| held != id).is_some_and(|held| own.fits(held, &from));
            own.put(&from, if back { held } else { 0 });
        }
    })
}

impl Session {
    pub(super) fn lose_item(&mut self, id: u32) {
        self.build.item_sets.iter_mut().for_each(|set| set.slots.retain(|_, held| *held != id));
        let active = self.active_spec_index();
        for (index, spec) in self.build.specs.iter_mut().enumerate() {
            // PoB gives the socket's own passive back with the jewel in the trees that are not shown.
            let sockets: Vec<u32> = spec.jewel_sockets.iter().filter(|(_, held)| **held == id && index != active).map(|(socket, _)| *socket).collect();
            spec.allocated.retain(|passive| !sockets.contains(passive));
            spec.jewel_sockets.retain(|_, held| *held != id);
        }
        self.build.item_order.retain(|held| *held != id);
        self.build.items.remove(&id);
    }
}

fn delete_item(session: &mut Session, params: &Value) -> Result<Value> {
    let id = whole(&params["itemId"]).filter(|id| session.build.items.contains_key(id)).ok_or_else(|| failed("unknown item id"))?;
    session.gear_edit(|own| own.lose_item(id))?;
    Ok(session.answer("get_items"))
}

fn set_slot_active(session: &mut Session, params: &Value) -> Result<Value> {
    let slot = session.slot_named(&params["slot"])?.name;
    if !takes_activation(&slot) {
        return Err(failed(format!("{slot} is not a flask or charm slot")));
    }
    let active = params["active"].as_bool().ok_or_else(|| failed("params.active (true or false) is required"))?;
    if session.held(&slot) == 0 {
        return Err(failed(format!("{slot} is empty")));
    }
    session.edit(|own| {
        let set = own.build.active_item_set_ref().map(|set| set.id);
        for set in own.build.item_sets.iter_mut().filter(|own| Some(own.id) == set) {
            set.active_slots.insert(slot.clone(), active);
        }
        Ok(())
    })?;
    Ok(session.slots())
}

fn set_weapon_set(session: &mut Session, params: &Value) -> Result<Value> {
    let to = whole(&params["set"]).filter(|&set| set == 2 || set == 3 && session.weapon_set_count() == 3).unwrap_or(1);
    let set = session.build.active_item_set_ref().map(|set| (set.id, set.weapon_set));
    let Some((id, _)) = set.filter(|&(_, own)| own != to) else { return Ok(session.slots()) };
    session.edit(|own| {
        own.remember_main();
        own.build.item_sets.iter_mut().filter(|set| set.id == id).for_each(|set| set.weapon_set = to);
        if let Some(main) = own.main_for(to) {
            own.set_main_group(main);
        }
        Ok(())
    })?;
    Ok(session.slots())
}
