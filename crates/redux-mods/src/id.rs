use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StatId(pub u32);

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CondId(pub u32);

#[derive(Default, Clone, Debug)]
pub struct StatInterner {
    to_id: FxHashMap<String, StatId>,
    names: Vec<String>,
}

impl StatInterner {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn intern(&mut self, name: &str) -> StatId {
        if let Some(&id) = self.to_id.get(name) {
            return id;
        }
        let id = StatId(self.names.len() as u32);
        self.names.push(name.to_string());
        self.to_id.insert(name.to_string(), id);
        id
    }

    pub fn get(&self, name: &str) -> Option<StatId> {
        self.to_id.get(name).copied()
    }

    pub fn name(&self, id: StatId) -> Option<&str> {
        self.names.get(id.0 as usize).map(String::as_str)
    }

    pub fn len(&self) -> usize {
        self.names.len()
    }

    pub fn is_empty(&self) -> bool {
        self.names.is_empty()
    }
}
