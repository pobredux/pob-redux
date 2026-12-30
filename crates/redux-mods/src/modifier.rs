use serde::{Deserialize, Serialize};
use smallvec::SmallVec;

use crate::{CondId, KeywordFlags, ModFlags, StatId};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Serialize, Deserialize)]
#[repr(u8)]
pub enum ModType {
    Base,
    Inc,
    More,
    Flag,
    Override,
    Min,
    Max,
}

#[derive(Clone, Copy, PartialEq, Debug, Serialize, Deserialize)]
pub enum ModTag {
    Condition { id: CondId, neg: bool },
    Multiplier { stat: StatId, div: f64, limit: Option<f64> },
    PercentStat { stat: StatId, percent: f64 },
    UnroundedPercentStat { stat: StatId, percent: f64 },
    TotalLimit(f64),
    SharedLimit { limit: f64, key: u32 },
    CountLimit(StatId),
    TotalLimitStat(StatId),
    StatThreshold { stat: StatId, threshold: f64, upper: bool },
    StatCompare { stat: StatId, other: StatId, upper: bool },
    Ramp { stat: StatId, from: (f32, f32), to: (f32, f32) },
    // Tags before this one are about the player, tags after it are about the minion.
    MinionSide,
    AllySide,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Modifier {
    pub stat: StatId,
    pub ty: ModType,
    pub value: f64,
    pub flags: ModFlags,
    pub keyword_flags: KeywordFlags,
    pub source_id: u32,
    pub tags: SmallVec<[ModTag; 2]>,
}

impl Modifier {
    pub fn new(stat: StatId, ty: ModType, value: f64) -> Self {
        Self {
            stat,
            ty,
            value,
            flags: ModFlags::empty(),
            keyword_flags: KeywordFlags::empty(),
            source_id: 0,
            tags: SmallVec::new(),
        }
    }

    pub fn with_flags(mut self, flags: ModFlags, keyword_flags: KeywordFlags) -> Self {
        self.flags = flags;
        self.keyword_flags = keyword_flags;
        self
    }

    pub fn with_source(mut self, source_id: u32) -> Self {
        self.source_id = source_id;
        self
    }

    pub fn with_tag(mut self, tag: ModTag) -> Self {
        self.tags.push(tag);
        self
    }
}
