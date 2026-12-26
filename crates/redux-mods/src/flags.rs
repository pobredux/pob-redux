use bitflags::bitflags;
use serde::{Deserialize, Serialize};

bitflags! {
    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
    pub struct ModFlags: u64 {
        const ATTACK       = 0x0000_0000_0000_0001;
        const SPELL        = 0x0000_0000_0000_0002;
        const HIT          = 0x0000_0000_0000_0004;
        const DOT          = 0x0000_0000_0000_0008;
        const CAST         = 0x0000_0000_0000_0010;
        const THORNS       = 0x0000_0000_0000_0020;
        const MELEE        = 0x0000_0000_0000_0100;
        const AREA         = 0x0000_0000_0000_0200;
        const PROJECTILE   = 0x0000_0000_0000_0400;
        const AILMENT      = 0x0000_0000_0000_0800;
        const MELEE_HIT    = 0x0000_0000_0000_1000;
        const WEAPON       = 0x0000_0000_0000_2000;
        const AXE          = 0x0000_0000_0001_0000;
        const BOW          = 0x0000_0000_0002_0000;
        const CLAW         = 0x0000_0000_0004_0000;
        const DAGGER       = 0x0000_0000_0008_0000;
        const MACE         = 0x0000_0000_0010_0000;
        const STAFF        = 0x0000_0000_0020_0000;
        const SWORD        = 0x0000_0000_0040_0000;
        const WAND         = 0x0000_0000_0080_0000;
        const UNARMED      = 0x0000_0000_0100_0000;
        const CROSSBOW     = 0x0000_0000_0400_0000;
        const FLAIL        = 0x0000_0000_0800_0000;
        const SPEAR        = 0x0000_0000_1000_0000;
        const QUARTERSTAFF = 0x0000_0000_2000_0000;
        const TALISMAN     = 0x0000_0000_4000_0000;
        const TRAP         = 0x0000_0000_8000_0000;
        const WEAPON_MELEE = 0x0000_0001_0000_0000;
        const WEAPON_RANGED= 0x0000_0002_0000_0000;
        const ONE_HAND     = 0x0000_0004_0000_0000;
        const TWO_HAND     = 0x0000_0008_0000_0000;
        const SHIELD       = 0x0000_0100_0000_0000;
        const DUAL_WIELD   = 0x0000_0200_0000_0000;
        const MINE         = 0x0000_0400_0000_0000;
        const TOTEM        = 0x0000_0800_0000_0000;
        const MINION       = 0x0000_1000_0000_0000;
    }

    #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default, Serialize, Deserialize)]
    pub struct KeywordFlags: u64 {
        const AURA         = 0x0000_0001;
        const CURSE        = 0x0000_0002;
        const WARCRY       = 0x0000_0004;
        const MOVEMENT     = 0x0000_0008;
        const PHYSICAL     = 0x0000_0010;
        const FIRE         = 0x0000_0020;
        const COLD         = 0x0000_0040;
        const LIGHTNING    = 0x0000_0080;
        const CHAOS        = 0x0000_0100;
        const VAAL         = 0x0000_0200;
        const BOW          = 0x0000_0400;
        const ARROW        = 0x0000_0800;
        const TRAP         = 0x0000_1000;
        const MINE         = 0x0000_2000;
        const TOTEM        = 0x0000_4000;
        const MINION       = 0x0000_8000;
        const ATTACK       = 0x0001_0000;
        const SPELL        = 0x0002_0000;
        const HIT          = 0x0004_0000;
        const AILMENT      = 0x0008_0000;
        const BRAND        = 0x0010_0000;
        const POISON        = 0x0020_0000;
        const BLEED         = 0x0040_0000;
        const IGNITE        = 0x0080_0000;
        const PHYSICAL_DOT  = 0x0100_0000;
        const LIGHTNING_DOT = 0x0200_0000;
        const COLD_DOT      = 0x0400_0000;
        const FIRE_DOT      = 0x0800_0000;
        const CHAOS_DOT     = 0x1000_0000;
        const MATCH_ALL     = 0x4000_0000;
        const HERALD        = 0x0001_0000_0000;
        const MARK          = 0x0002_0000_0000;
        const TRIGGERED     = 0x0004_0000_0000;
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
        let masked = filter & !KeywordFlags::MATCH_ALL;
        if masked.is_empty() {
            return true;
        }
        if filter.contains(KeywordFlags::MATCH_ALL) {
            (self & masked) == masked
        } else {
            self.intersects(masked)
        }
    }
}
