use redux_core::Result;
use redux_data::monster_words::Monster;
use serde_json::{json, Value};

use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("minion_library", minion_library)];

fn row_of(id: &str, own: &Monster) -> Value {
    json!({ "id": id, "name": own.name, "category": own.category, "recommended": own.recommended })
}

fn minion_library(read: &Read) -> Result<Value> {
    let monsters = &read.engine.words().monsters()?.0;
    let is_beast = read.param_text("kind") == Some("beast");
    let owned = if is_beast { &read.build.beasts } else { &read.build.spectres };
    let mut available: Vec<(&String, &Monster)> =
        monsters.iter().filter(|(_, own)| own.is_spectre && (!is_beast || own.category.as_deref() == Some("Beast"))).collect();
    available.sort_by_key(|(id, own)| (&own.name, *id));
    let mut categories: Vec<&str> = available.iter().filter_map(|(_, own)| own.category.as_deref()).collect();
    categories.sort_unstable();
    categories.dedup();
    Ok(json!({
        "kind": if is_beast { "beast" } else { "spectre" },
        "owned": owned.iter().filter_map(|id| Some(row_of(id, monsters.get(id)?))).collect::<Vec<_>>(),
        "available": available.iter().map(|(id, own)| row_of(id, own)).collect::<Vec<_>>(),
        "categories": categories,
        "hasBeasts": read.is_poe2(),
    }))
}
