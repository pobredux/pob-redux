#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ally {
    Minion,
    Mercenary,
    RadianceSentinel,
    Spectres,
    Totems,
    VaalRejuvenationTotem,
    VoidSpawn,
    StoneGolem,
    Companion,
    FrostShield,
}

// PoB drains the pools in this order.
pub const ALLIES: [Ally; 10] = [
    Ally::Minion,
    Ally::Mercenary,
    Ally::RadianceSentinel,
    Ally::Spectres,
    Ally::Totems,
    Ally::VaalRejuvenationTotem,
    Ally::VoidSpawn,
    Ally::StoneGolem,
    Ally::Companion,
    Ally::FrostShield,
];

impl Ally {
    pub fn redirect_stat(self) -> &'static str {
        match self {
            Self::Minion => "takenFromMinionBeforeYou",
            Self::Mercenary => "takenFromMercenaryBeforeYou",
            Self::RadianceSentinel => "takenFromRadianceSentinelBeforeYou",
            Self::Spectres => "takenFromSpectresBeforeYou",
            Self::Totems => "takenFromTotemsBeforeYou",
            Self::VaalRejuvenationTotem => "takenFromVaalRejuvenationTotemsBeforeYou",
            Self::VoidSpawn => "takenFromVoidSpawnBeforeYou",
            Self::StoneGolem => "takenFromStoneGolemBeforeYou",
            Self::Companion => "takenFromCompanionBeforeYou",
            Self::FrostShield => "FrostGlobeDamageMitigation",
        }
    }

    pub fn life_option(self) -> &'static str {
        match self {
            Self::Minion => "TotalMinionLife",
            Self::Mercenary => "TotalMercenaryLife",
            Self::RadianceSentinel => "TotalRadianceSentinelLife",
            Self::Spectres => "TotalSpectreLife",
            Self::Totems => "TotalTotemLife",
            Self::VaalRejuvenationTotem => "TotalVaalRejuvenationTotemLife",
            Self::VoidSpawn => "TotalVoidSpawnLife",
            Self::StoneGolem => "TotalStoneGolemLife",
            Self::Companion => "TotalCompanionLife",
            Self::FrostShield => "FrostGlobeHealth",
        }
    }

    pub fn limit(self) -> Option<&'static str> {
        match self {
            Self::Spectres => Some("ActiveSpectreLimit"),
            Self::VoidSpawn => Some("ActiveVoidSpawnLimit"),
            _ => None,
        }
    }

    // Only melee hits reach the golem, and PoB's default "Average" hit counts as a quarter melee.
    pub fn hit_share(self) -> f64 {
        if self == Self::StoneGolem { 0.25 } else { 1.0 }
    }

    pub fn from_redirect(stat: &str) -> Option<Self> {
        ALLIES.into_iter().find(|ally| ally.redirect_stat().eq_ignore_ascii_case(stat))
    }
}
