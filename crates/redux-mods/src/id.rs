use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord, Serialize, Deserialize)]
pub struct StatId(pub u32);

const MINION_BIT: u32 = 1 << 31;
const AURA_GRANT_BIT: u32 = 1 << 30;
const CONDITION_BIT: u32 = 1 << 29;
const MERCENARY_BIT: u32 = 1 << 28;

impl StatId {
    pub fn on_minion(self) -> Self {
        Self(self.0 | MINION_BIT)
    }

    pub fn minion_stat(self) -> Option<Self> {
        (self.0 & MINION_BIT != 0).then_some(Self(self.0 & !MINION_BIT))
    }

    pub fn on_mercenary(self) -> Self {
        Self(self.0 | MERCENARY_BIT)
    }

    pub fn mercenary_stat(self) -> Option<Self> {
        (self.0 & MERCENARY_BIT != 0).then_some(Self(self.0 & !MERCENARY_BIT))
    }

    pub fn grants_condition(id: CondId) -> Self {
        Self(id.0 | CONDITION_BIT)
    }

    pub fn granted_condition(self) -> Option<CondId> {
        (self.0 & CONDITION_BIT != 0).then_some(CondId(self.0 & !CONDITION_BIT))
    }

    pub fn granted_by_auras(self) -> Self {
        Self(self.0 | AURA_GRANT_BIT)
    }

    pub fn aura_grant_stat(self) -> Option<Self> {
        (self.0 & AURA_GRANT_BIT != 0).then_some(Self(self.0 & !AURA_GRANT_BIT))
    }
}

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

    pub fn intern_from_hits(&mut self, stat: StatId) -> StatId {
        let name = format!("FromHits:{}", self.name(stat).unwrap_or_default());
        self.intern(&name)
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
