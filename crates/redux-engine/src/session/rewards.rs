//! The passives a PoE2 campaign gives, and the set of them that a new build or tree starts with.

use redux_core::{NodeId, PassiveSpec, Result};
use rustc_hash::FxHashMap;
use serde_json::Value;

use super::tree::{remove, TreeHistory};
use super::{failed, Method, Session};
use crate::reads::rewards::{rewards_of, Reward};

pub(super) const METHODS: &[(&str, Method)] = &[("set_campaign_rewards", set_campaign_rewards)];

/// Which rewards a text asks for, with the wanted option of each, and whether it asks for all.
fn wanted(text: &str) -> Result<(FxHashMap<NodeId, u32>, bool)> {
    let (mut want, mut all) = (FxHashMap::default(), false);
    for token in text.split_whitespace() {
        if token == "all" {
            all = true;
            continue;
        }
        let (id, effect) = token.split_once(':').unwrap_or((token, ""));
        let digits = |own: &str| own.bytes().all(|own| own.is_ascii_digit());
        let id = id.parse().ok().filter(|_| digits(id) && digits(effect));
        want.insert(id.ok_or_else(|| failed(format!("unknown campaign reward {token}")))?, effect.parse().unwrap_or(0));
    }
    Ok((want, all))
}

fn take(spec: &mut PassiveSpec, rewards: &[Reward], text: &str) -> Result<()> {
    let (want, all) = wanted(text)?;
    for reward in rewards {
        let Some(effect) = want.get(&reward.id).copied().or(all.then_some(0)) else {
            remove(Some(&mut *spec), reward.id);
            continue;
        };
        if let Some(first) = reward.options.first() {
            let held = spec.variant_overrides.get(&reward.id).copied().filter(|_| spec.allocated.contains(&reward.id));
            let effect = if effect == 0 { held } else { Some(effect) };
            let known = effect.filter(|effect| reward.options.iter().any(|own| own.effect == *effect));
            spec.variant_overrides.insert(reward.id, known.unwrap_or(first.effect));
        }
        spec.weapon_set_nodes.iter_mut().for_each(|set| {
            set.remove(&reward.id);
        });
        spec.allocated.insert(reward.id);
    }
    Ok(())
}

impl Session {
    fn rewards_in(&self, spec: &PassiveSpec) -> Result<Vec<Reward>> {
        rewards_of(&self.engine, spec.tree_version.as_deref().unwrap_or_else(|| self.engine.newest_tree()))
    }

    /// Gives a new tree the rewards that the app options name.
    pub(super) fn start_with_rewards(&self, spec: &mut PassiveSpec) -> Result<()> {
        let Some(text) = self.options.campaign_rewards.as_deref().filter(|text| !text.is_empty()) else { return Ok(()) };
        take(spec, &self.rewards_in(spec)?, text)
    }

    /// The same for the open tree of a new build, which counts as unchanged.
    pub(super) fn start_build_with_rewards(&mut self) -> Result<()> {
        let mut spec = self.spec()?.clone();
        self.start_with_rewards(&mut spec)?;
        if spec.allocated == self.spec()?.allocated {
            return Ok(());
        }
        let unsaved = self.unsaved;
        self.edit(|own| {
            *own.spec_mut()? = spec;
            Ok(())
        })?;
        self.unsaved = unsaved;
        let index = self.active_spec_index();
        if let Some(history) = self.trees.get_mut(index) {
            *history = TreeHistory::new(&self.build.specs[index]);
        }
        Ok(())
    }
}

fn set_campaign_rewards(session: &mut Session, params: &Value) -> Result<Value> {
    let text = params["taken"].as_str().ok_or_else(|| failed("params.taken is required"))?;
    let rewards = session.rewards_in(session.spec()?)?;
    if rewards.is_empty() {
        return Err(failed("this tree has no campaign rewards; convert it to the latest version first"));
    }
    session.edit(|own| take(own.spec_mut()?, &rewards, text))?;
    session.add_tree_step();
    session.answer("get_campaign_rewards")
}
