use std::collections::BTreeSet;

use redux_core::Result;
use serde_json::{json, Value};

use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("overview_stat_catalog", overview_stat_catalog)];

fn overview_stat_catalog(read: &Read) -> Result<Value> {
    let words = read.engine.words().sidebar()?;
    let mut seen = BTreeSet::new();
    let of_player = words.player.iter().map(|own| (own.stat.clone(), own, false));
    let of_minion = words.minion.iter().map(|own| (format!("Minion.{}", own.stat), own, true));
    let mut rows = Vec::new();
    for (key, own, minion) in of_player.chain(of_minion) {
        if seen.insert(key.clone()) {
            let format = own.format.as_deref().unwrap_or("d");
            rows.push(json!({ "key": key, "label": own.label, "fmt": format, "pc": own.is_percent, "mod": own.is_multiplier, "minion": minion }));
        }
    }
    Ok(json!({ "stats": rows }))
}
