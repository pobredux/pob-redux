use std::path::Path;

use rustc_hash::FxHashSet;
use serde::de::DeserializeOwned;
use serde::{Serialize, Serializer};
use serde_json::Value;

use crate::Result;

pub fn read<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = std::fs::read(path)?;
    serde_json::from_slice(&bytes).map_err(|e| crate::Error::InvalidPack(format!("{}: {e}", path.display())))
}

/// The fields of `value` that differ from an empty `T`, which reading fills in again.
pub fn lean<T: Serialize + Default>(value: &T) -> Result<Value> {
    let mut own = serde_json::to_value(value)?;
    let blank = serde_json::to_value(T::default())?;
    if let (Value::Object(own), Value::Object(blank)) = (&mut own, &blank) {
        own.retain(|key, value| blank.get(key) != Some(value));
    }
    Ok(own)
}

pub(crate) fn sorted<S: Serializer>(set: &FxHashSet<String>, serializer: S) -> std::result::Result<S::Ok, S::Error> {
    let mut names: Vec<&String> = set.iter().collect();
    names.sort_unstable();
    serializer.collect_seq(names)
}

/// JSON has no infinity, so it is written as null.
pub(crate) mod endless {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    pub fn serialize<S: Serializer>(value: &f64, serializer: S) -> Result<S::Ok, S::Error> {
        Some(*value).filter(|value| *value != f64::INFINITY).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<f64, D::Error> {
        Ok(Option::deserialize(deserializer)?.unwrap_or(f64::INFINITY))
    }
}

/// JSON has no infinity, so an open end is written as null.
pub(crate) mod open_range {
    use serde::{Deserialize, Deserializer, Serialize, Serializer};

    type Ends = Option<(Option<f64>, Option<f64>)>;

    pub fn serialize<S: Serializer>(range: &Option<(f64, f64)>, serializer: S) -> Result<S::Ok, S::Error> {
        let end = |value: f64| Some(value).filter(|value| value.is_finite());
        range.map(|(low, high)| (end(low), end(high))).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<(f64, f64)>, D::Error> {
        let ends = Ends::deserialize(deserializer)?;
        Ok(ends.map(|(low, high)| (low.unwrap_or(f64::NEG_INFINITY), high.unwrap_or(f64::INFINITY))))
    }
}
