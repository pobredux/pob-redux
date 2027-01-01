//! What a unique jewel has to bring to matter to a build.

use std::collections::BTreeSet;

use redux_core::{Build, Result};
use redux_items::bench::{Bench, JewelNeeds};
use serde_json::Value;

use super::gear_goals::{GearGoals, Measured};
use super::{Read, Session};
use crate::ReduxEngine;

impl Read<'_> {
    fn jewel_needs(&self, build: &Build, bench: &Bench, now: &Measured, goals: &GearGoals) -> Result<JewelNeeds> {
        let groups = self.groups(build)?;
        let gems = groups.list.iter().flat_map(|group| &group.gems).filter_map(|(_, _, gem)| gem.listed).filter(|gem| !gem.is_support);
        let effects = &self.engine.skills().effects;
        let skills = gems.flat_map(|gem| [Some(&gem.row.name), effects.get(&gem.row.effect).map(|effect| &effect.name)]).flatten();
        let taken = build.active_spec_ref().map(super::build_info::taken).unwrap_or_default();
        let names = taken.into_iter().filter_map(|id| groups.on.node(id)).map(|node| node.name.to_lowercase());
        let mut dead_pools = Vec::new();
        if now.get("Mana") <= 0.0 {
            dead_pools.push("mana");
        }
        if now.get("EnergyShield") <= 0.0 && !goals.pays_mana_with_es() {
            dead_pools.push("energy shield");
        }
        if goals.is_chaos_immune() {
            dead_pools.push("life");
        }
        let sockets = bench.slots.iter().filter(|slot| slot.node_id.is_some() && !slot.inactive);
        Ok(JewelNeeds {
            skills: skills.map(|name| name.to_lowercase()).collect::<BTreeSet<_>>(),
            allocated: names.collect(),
            dead_pools,
            passive_lines: bench.passive_stats.iter().map(|(name, lines)| (name.clone(), lines.join(" ").to_lowercase())).collect(),
            has_corrupted_magic_jewel: sockets.filter_map(|slot| bench.items.get(&slot.item)).any(|item| item.rarity == "MAGIC" && item.corrupted),
        })
    }
}

pub(crate) fn jewel_needs(engine: &ReduxEngine, session: &Session, build: &Build, bench: &Bench, now: &Measured, goals: &GearGoals) -> Result<JewelNeeds> {
    Read { engine, build, session, method: "suggest_unique_jewels", params: &Value::Null }.jewel_needs(build, bench, now, goals)
}
