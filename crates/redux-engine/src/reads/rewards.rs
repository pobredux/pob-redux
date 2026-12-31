use redux_core::{NodeId, PassiveSpec, Result};
use serde_json::{json, Value};

use super::nodes::{lines_in, split, text_in};
use super::{Answer, Read};
use crate::ReduxEngine;

pub(super) const METHODS: &[(&str, Answer)] = &[("get_campaign_rewards", get_campaign_rewards)];

const NO_ACT: u32 = 99;

/// A passive that the campaign gives for free.
pub(crate) struct Reward {
    pub id: NodeId,
    name: String,
    lines: Vec<String>,
    source: Vec<String>,
    pub options: Vec<RewardOption>,
}

pub(crate) struct RewardOption {
    pub effect: u32,
    name: Option<String>,
    lines: Vec<String>,
}

fn act_of(source: &[String]) -> u32 {
    let text = source.join(" ");
    let number = text.split_once("Unlocked in Act ").map(|(_, rest)| rest.chars().take_while(char::is_ascii_digit).collect::<String>());
    number.and_then(|own| own.parse().ok()).unwrap_or(NO_ACT)
}

fn option_of(own: &Value) -> Option<RewardOption> {
    let effect = own.get("effectId")?.as_u64()? as u32;
    Some(RewardOption { effect, name: text_in(own, "name"), lines: lines_in(own, "stats").unwrap_or_default() })
}

/// The campaign rewards of a tree, in the order a character meets them.
pub(crate) fn rewards_of(engine: &ReduxEngine, version: &str) -> Result<Vec<Reward>> {
    let path = engine.tree_file(version).ok_or_else(|| super::wrong(format!("unknown tree version {version}")))?;
    let words = engine.words().tree(version, path)?;
    let mut out: Vec<Reward> = words
        .nodes
        .iter()
        .filter(|(_, own)| own.is_campaign_reward)
        .map(|(&id, own)| {
            let options: Vec<RewardOption> = own.options.as_array().into_iter().flatten().filter_map(option_of).collect();
            let lines = if options.is_empty() { split(own.stats.iter().map(String::as_str)) } else { Vec::new() };
            Reward { id, name: own.name.clone(), lines, source: own.reminder_text.clone().unwrap_or_default(), options }
        })
        .collect();
    out.sort_by_cached_key(|own| (act_of(&own.source), own.name.clone(), own.id));
    Ok(out)
}

/// The taken rewards as `id` or `id:option`. A leading `all` also takes rewards that a later tree adds.
fn taken_text(rewards: &[Reward], spec: &PassiveSpec) -> String {
    let taken = rewards.iter().filter(|own| spec.allocated.contains(&own.id));
    let mut parts: Vec<String> = taken.map(|own| spec.variant_overrides.get(&own.id).map_or_else(|| own.id.to_string(), |effect| format!("{}:{effect}", own.id))).collect();
    if !rewards.is_empty() && parts.len() == rewards.len() {
        parts.insert(0, "all".into());
    }
    parts.join(" ")
}

fn get_campaign_rewards(read: &Read) -> Result<Value> {
    let spec = read.spec()?;
    let rewards = rewards_of(read.engine, read.version_of(spec))?;
    let row = |own: &Reward| {
        let taken = spec.allocated.contains(&own.id);
        json!({
            "id": own.id,
            "name": own.name,
            "stats": own.lines,
            "source": own.source,
            "options": own.options.iter().map(|option| json!({ "effect": option.effect, "name": option.name, "stats": option.lines })).collect::<Vec<_>>(),
            "taken": taken,
            "effect": spec.variant_overrides.get(&own.id).filter(|_| taken),
        })
    };
    Ok(json!({ "rewards": rewards.iter().map(row).collect::<Vec<_>>(), "taken": taken_text(&rewards, spec) }))
}
