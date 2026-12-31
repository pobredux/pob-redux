use redux_calc::{skill_reservations, Pool, SkillReservation};
use redux_core::{Build, Game};
use serde_json::{json, Value};

use super::breakdown::Lists;
use super::steps::lua_number;
use crate::outputs::CalcedView;
use crate::ReduxEngine;

const NEUTRAL: &str = "false";

fn pool(key: &str) -> Option<Pool> {
    [("Life", Pool::Life), ("Mana", Pool::Mana), ("Spirit", Pool::Spirit)]
        .into_iter()
        .find_map(|(name, pool)| key.starts_with(name).then_some(pool))
}

fn reserved_of(lists: &Lists, key: &str) -> Option<Vec<SkillReservation>> {
    let pool = pool(key)?;
    let all = match lists.base.game {
        Game::Poe1 => lists.base.reservation.by_skill.clone(),
        Game::Poe2 => {
            let engine = lists.engine;
            let tree = engine.tree_for_build(lists.build);
            skill_reservations(lists.build, Some(tree), engine.skills(), engine.item_bases(), engine.parser(), lists.base, lists.actor.character_context.as_ref()?)?
        }
    };
    Some(all.into_iter().filter(|share| share.pool == pool).collect())
}

pub(super) fn reserved_spirit(engine: &ReduxEngine, build: &Build, view: &CalcedView) -> Option<f64> {
    let context = view.outputs.player.character_context.as_ref()?;
    let tree = engine.tree_for_build(build);
    let shares = skill_reservations(build, Some(tree), engine.skills(), engine.item_bases(), engine.parser(), &view.base, context)?;
    let of_spirit = |is_percent: bool| {
        let shares = shares.iter().filter(|share| share.pool == Pool::Spirit && share.is_percent == is_percent);
        shares.map(|share| share.reserved).sum::<f64>()
    };
    Some(of_spirit(false) + (view.out.spirit * of_spirit(true) / 100.0).ceil())
}

fn times(factor: f64, neutral: f64) -> String {
    if factor == neutral { NEUTRAL.into() } else { format!("x {}", lua_number(factor)) }
}

fn four_places(value: f64) -> f64 {
    (value * 10_000.0 + 0.5).floor() / 10_000.0
}

pub(super) fn reservation_rows(lists: &Lists, key: &str) -> Option<Vec<Value>> {
    let row = |share: SkillReservation| {
        let unit = if share.is_percent { "%" } else { "" };
        let mut row = json!({
            "skillName": share.skill,
            "base": format!("{}{unit}", lua_number(share.base)),
            "mult": times(share.multiplier, 1.0),
            "more": times(share.more, 1.0),
            "inc": times(1.0 + share.increased / 100.0, 1.0),
            "efficiency": times(if share.efficiency == 0.0 { 1.0 } else { four_places(100.0 / (100.0 + share.efficiency)) }, 1.0),
            "efficiencyMore": times(share.efficiency_more, 1.0),
            "total": format!("{}{unit}", lua_number(share.reserved)),
            "links": [],
        });
        if let Some(count) = share.count {
            row["count"] = json!(format!("x {}", lua_number(count)));
        }
        row
    };
    Some(reserved_of(lists, key)?.into_iter().map(row).collect())
}

pub(super) fn efficiency_rows(lists: &Lists, key: &str) -> Option<Vec<Value>> {
    if lists.base.game != Game::Poe1 {
        return None;
    }
    let mut shares = reserved_of(lists, key)?;
    shares.dedup_by(|later, earlier| later.skill == earlier.skill && later.is_percent && !earlier.is_percent);
    let row = |share: SkillReservation| {
        let effect = 1.0 / ((1.0 + share.efficiency / 100.0) * share.efficiency_more);
        json!({
            "skillName": share.skill,
            "inc": format!("{:+}%", share.efficiency.trunc()),
            "more": times(share.efficiency_more, 1.0),
            "total": format!("x {}", lua_number(four_places(effect))),
            "links": [],
        })
    };
    Some(shares.into_iter().map(row).collect())
}
