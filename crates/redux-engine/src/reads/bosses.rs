use redux_core::Result;
use redux_data::boss_library::bosses;
use serde_json::{json, Value};

use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("list_bosses", list_bosses)];

const MOST_RESISTANCE: f64 = 75.0;

pub(super) fn list_bosses(read: &Read) -> Result<Value> {
    let library = bosses(read.game());
    let rules = redux_calc::GameRules::for_game(read.game());
    let rows = library.bosses.iter().map(|own| {
        let scaled = |base: f64, percent: f64| (base * (1.0 + percent / 100.0) + 0.5).floor();
        json!({
            "id": own.id,
            "name": own.name,
            "area": own.area,
            "act": own.act,
            "level": own.level,
            "pinnacle": own.pinnacle,
            "content": own.content,
            "armour": scaled(rules.monster_armour(own.level), own.armour),
            "evasion": scaled(rules.monster_evasion(own.level), own.evasion),
            "fire": own.fire.min(MOST_RESISTANCE),
            "cold": own.cold.min(MOST_RESISTANCE),
            "lightning": own.lightning.min(MOST_RESISTANCE),
            "chaos": own.chaos.min(MOST_RESISTANCE),
        })
    });
    Ok(json!({ "version": library.version, "bosses": rows.collect::<Vec<_>>() }))
}
