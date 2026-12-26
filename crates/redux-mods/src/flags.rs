use bitflags::bitflags;
use serde::{Deserialize, Serialize};

bitflags! {
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
    pub struct ModFlags: u64 {
        const ATTACK       = 1 << 0;
        const SPELL        = 1 << 1;
        const HIT          = 1 << 2;
        const DOT          = 1 << 3;
        const CAST         = 1 << 4;
        const MELEE        = 1 << 5;
        const AREA         = 1 << 6;
        const PROJECTILE   = 1 << 7;
        const AILMENT      = 1 << 8;
        const MELEE_HIT    = 1 << 9;
        const WEAPON       = 1 << 10;
        const AXE          = 1 << 11;
        const BOW          = 1 << 12;
        const CLAW         = 1 << 13;
        const DAGGER       = 1 << 14;
        const MACE         = 1 << 15;
        const STAFF        = 1 << 16;
        const SWORD        = 1 << 17;
        const WAND         = 1 << 18;
        const UNARMED      = 1 << 19;
        const SHIELD       = 1 << 20;
        const DUAL_WIELD   = 1 << 21;
        const TWO_HAND     = 1 << 22;
        const ONE_HAND     = 1 << 23;
        const CROSSBOW     = 1 << 24;
        const FLAIL        = 1 << 25;
        const SPEAR        = 1 << 26;
        const QUARTERSTAFF = 1 << 27;
        const TRAP         = 1 << 28;
        const MINE         = 1 << 29;
        const TOTEM        = 1 << 30;
        const MINION       = 1 << 31;
    }

    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
    pub struct KeywordFlags: u64 {
        const AURA         = 1 << 0;
        const CURSE        = 1 << 1;
        const WARCRY       = 1 << 2;
        const MOVEMENT     = 1 << 3;
        const FIRE         = 1 << 4;
        const COLD         = 1 << 5;
        const LIGHTNING    = 1 << 6;
        const CHAOS        = 1 << 7;
        const PHYSICAL     = 1 << 8;
        const VAAL         = 1 << 9;
        const TOTEM        = 1 << 10;
        const TRAP         = 1 << 11;
        const MINE         = 1 << 12;
        const MINION       = 1 << 13;
        const BRAND        = 1 << 14;
        const HIT          = 1 << 15;
        const AILMENT      = 1 << 16;
        const BLEED        = 1 << 17;
        const IGNITE       = 1 << 18;
        const POISON       = 1 << 19;
        const SPELL        = 1 << 20;
        const ATTACK       = 1 << 21;
        const HERALD       = 1 << 22;
        const MARK         = 1 << 23;
        const TRIGGERED    = 1 << 24;
    }
}

impl ModFlags {
    #[inline(always)]
    pub fn matches(self, required: ModFlags) -> bool {
        (self & required) == required
    }
}

impl KeywordFlags {
    #[inline(always)]
    pub fn matches_any(self, filter: KeywordFlags) -> bool {
        filter.is_empty() || self.intersects(filter)
    }
}
