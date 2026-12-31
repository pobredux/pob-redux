use redux_core::{Build, Game, Gem, Item, ItemSet, Result};
use serde_json::Value;

use super::sets::Kind;
use super::{failed, whole, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[("set_squire_item", set_squire_item)];

const SQUIRE_SLOTS: [&str; 6] = ["Weapon 1", "Weapon 2", "Helmet", "Body Armour", "Gloves", "Boots"];

const MELEE: [&str; 12] = [
    "Claw", "Dagger", "Spear", "Flail", "Quarterstaff", "One Hand Axe", "One Hand Mace", "One Hand Sword", "Thrusting One Hand Sword", "Two Hand Axe",
    "Two Hand Mace", "Two Hand Sword",
];

fn squire_key(set: &ItemSet, slot: &str) -> String {
    let ending = match set.weapon_set {
        2 => " Swap",
        3 => " Set 3",
        _ => "",
    };
    if slot.starts_with("Weapon") { format!("{slot}{ending}") } else { slot.into() }
}

fn set_squire_item(session: &mut Session, params: &Value) -> Result<Value> {
    let slot = SQUIRE_SLOTS.into_iter().find(|slot| params["slot"] == *slot);
    let slot = slot.ok_or_else(|| failed(format!("unknown Squire slot; slots: {}", SQUIRE_SLOTS.join(", "))))?;
    let id = whole(&params["itemId"]).unwrap_or(0);
    if id != 0 {
        let item = session.build.items.get(&id).ok_or_else(|| failed("unknown item id"))?;
        if !session.squire_takes(item, slot) {
            return Err(failed(format!("{} does not fit the Squire's {slot}", item.name)));
        }
        if session.is_worn(id) {
            return Err(failed(format!("{} is equipped on the character; unequip it first", item.name)));
        }
    }
    session.edit(|own| {
        let used = own.character_sets();
        let known = own.companion.set.filter(|id| own.build.item_sets.iter().any(|set| set.id == *id));
        let named = || own.build.item_sets.iter().find(|set| !used.contains(&set.id) && set.title.starts_with("Squire")).map(|set| set.id);
        let set = match known.or_else(named) {
            Some(set) => set,
            None if id == 0 => return Ok(()),
            None => own.companion_set(&used),
        };
        own.companion.set = Some(set);
        let Some(set) = own.build.item_sets.iter_mut().find(|own| own.id == set) else { return Ok(()) };
        if id != 0 {
            for name in SQUIRE_SLOTS {
                let key = squire_key(set, name);
                if set.slots.get(&key) == Some(&id) {
                    set.slots.remove(&key);
                }
            }
        }
        let key = squire_key(set, slot);
        if id == 0 { set.slots.remove(&key) } else { set.slots.insert(key, id) };
        Ok(())
    })?;
    Ok(session.answer("get_squire"))
}

/// What a session knows of the item set that a hired Mercenary or a Squire wears.
#[derive(Clone, Default)]
pub(super) struct Companion {
    set: Option<u32>,
    made: Option<u32>,
    known: bool,
}

fn summons(game: Game, gem: &Gem) -> bool {
    gem.skill_id == if game == Game::Poe1 { "CallMercenary" } else { "SquireCompanionPlayer" }
}

fn calls(build: &mut Build) -> impl Iterator<Item = &mut Gem> {
    let (game, active) = (build.game, build.active_skill_set);
    let groups = build.skill_sets.iter_mut().filter(move |set| set.id == active).flat_map(|set| &mut set.groups);
    groups.flat_map(|group| &mut group.gems).filter(move |gem| summons(game, gem))
}

impl Session {
    fn squire_takes(&self, item: &Item, slot: &str) -> bool {
        let Some(base) = self.engine.bases().for_item(item) else { return false };
        match slot {
            "Weapon 2" if base.tags.iter().any(|tag| tag == "shield") => true,
            "Weapon 1" | "Weapon 2" => MELEE.contains(&base.item_class.as_str()),
            _ => base.item_class == slot,
        }
    }

    /// The sets that a character wears, now or in another loadout.
    fn character_sets(&self) -> Vec<u32> {
        let mut used = vec![self.build.active_item_set];
        if self.build.specs.len() > 1 {
            used.extend(self.wanted().iter().filter_map(|uses| uses[Kind::Items as usize]));
        }
        used
    }

    /// PoB dresses a companion in the first item set, which is the character's own. The app gives it a set of its own.
    pub(super) fn dress_companion(&mut self) {
        let chosen: Vec<Option<u32>> = calls(&mut self.build).map(|gem| gem.skill_minion_item_set).collect();
        let used = self.character_sets();
        let known = std::mem::replace(&mut self.companion.known, true);
        if chosen.is_empty() {
            self.drop_companion_set(&used);
            return;
        }
        let ids: Vec<u32> = self.build.item_sets.iter().map(|set| set.id).collect();
        let first = ids.first().copied();
        let mut stale = Vec::new();
        for id in chosen {
            match id.filter(|id| ids.contains(id)) {
                Some(id) if Some(id) != first || Some(id) == self.companion.set || !known && !used.contains(&id) => self.companion.set = Some(id),
                _ => stale.push(id),
            }
        }
        if stale.is_empty() {
            return;
        }
        let set = self.companion.set.filter(|id| ids.contains(id)).unwrap_or_else(|| self.companion_set(&used));
        self.companion.set = Some(set);
        calls(&mut self.build).filter(|gem| stale.contains(&gem.skill_minion_item_set)).for_each(|gem| gem.skill_minion_item_set = Some(set));
    }

    fn companion_set(&mut self, used: &[u32]) -> u32 {
        let title = if self.game() == Game::Poe1 { "Mercenary" } else { "Squire" };
        let own = self.build.item_sets.iter().find(|set| !used.contains(&set.id) && set.title.starts_with(title)).map(|set| set.id);
        if let Some(own) = own {
            return own;
        }
        let want = self.wanted();
        let id = (1..).find(|id| self.build.item_sets.iter().all(|set| set.id != *id)).unwrap_or(1);
        self.build.item_sets.push(ItemSet { id, title: title.into(), ..super::gear::empty_set(self.build.game) });
        self.companion.made = Some(id);
        self.keep(&want, false);
        id
    }

    /// An empty set that was made for a companion goes when nobody calls one.
    fn drop_companion_set(&mut self, used: &[u32]) {
        let Some(made) = self.companion.made.filter(|made| !used.contains(made)) else { return };
        let worn = |gem: &Gem| gem.skill_minion_item_set == Some(made);
        let in_use = self.build.skill_sets.iter().flat_map(|set| &set.groups).flat_map(|group| &group.gems).any(worn);
        let empty = self.build.item_sets.iter().any(|set| set.id == made && set.slots.values().all(|item| *item == 0));
        if empty && !in_use && self.build.item_sets.len() > 1 {
            self.build.item_sets.retain(|set| set.id != made);
            (self.companion.set, self.companion.made) = (None, None);
        }
    }
}
