use redux_core::{Build, Game, Gem, ItemSet};

use super::sets::Kind;
use super::Session;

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
