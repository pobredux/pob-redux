use redux_core::Game;

#[derive(Clone, Copy, Debug)]
pub struct GameRules {
    pub game: Game,
    pub life_per_level: f64,
    pub life_base: f64,
    pub mana_per_level: f64,
    pub mana_base: f64,
    pub spirit_base: f64,
    pub life_per_str: f64,
    pub melee_phys_inc_per_str: f64,
    pub acc_per_dex: f64,
    pub evasion_inc_per_dex: f64,
    pub mana_per_int: f64,
    pub es_inc_per_int: f64,
    pub base_crit_multiplier_pct: f64,
    pub armour_hit_factor: f64,
    pub default_resist_cap: f64,
    pub hard_resist_cap: f64,
    pub default_resist_penalty: f64,
}

impl GameRules {
    pub const fn for_game(game: Game) -> Self {
        match game {
            Game::Poe1 => Self {
                game,
                life_per_level: 12.0,
                life_base: 38.0,
                mana_per_level: 6.0,
                mana_base: 34.0,
                spirit_base: 0.0,
                life_per_str: 0.5,
                melee_phys_inc_per_str: 0.2,
                acc_per_dex: 2.0,
                evasion_inc_per_dex: 0.2,
                mana_per_int: 0.5,
                es_inc_per_int: 0.2,
                base_crit_multiplier_pct: 150.0,
                armour_hit_factor: 5.0,
                default_resist_cap: 75.0,
                hard_resist_cap: 90.0,
                default_resist_penalty: -60.0,
            },
            Game::Poe2 => Self {
                game,
                life_per_level: 12.0,
                life_base: 28.0,
                mana_per_level: 4.0,
                mana_base: 30.0,
                spirit_base: 100.0,
                life_per_str: 2.0,
                melee_phys_inc_per_str: 0.0,
                acc_per_dex: 5.0,
                evasion_inc_per_dex: 0.0,
                mana_per_int: 2.0,
                es_inc_per_int: 0.0,
                base_crit_multiplier_pct: 200.0,
                armour_hit_factor: 10.0,
                default_resist_cap: 75.0,
                hard_resist_cap: 90.0,
                default_resist_penalty: -60.0,
            },
        }
    }

    #[inline]
    pub fn armour_mitigation(&self, armour: f64, hit_damage: f64) -> f64 {
        if armour <= 0.0 || hit_damage <= 0.0 {
            return 0.0;
        }
        (armour / (armour + self.armour_hit_factor * hit_damage)).clamp(0.0, 0.90)
    }

    #[inline]
    pub fn evade_chance(&self, evasion: f64, enemy_accuracy: f64) -> f64 {
        if evasion <= 0.0 || enemy_accuracy <= 0.0 {
            return 0.0;
        }
        let div = match self.game {
            Game::Poe1 => 5.0,
            Game::Poe2 => 4.0,
        };
        let hit = (1.25 * enemy_accuracy) / (enemy_accuracy + (evasion / div).powf(0.9));
        (1.0 - hit).clamp(0.05, 0.95)
    }

    #[inline]
    pub fn hit_chance(&self, accuracy: f64, enemy_evasion: f64) -> f64 {
        if accuracy <= 0.0 {
            return 0.05;
        }
        if enemy_evasion <= 0.0 {
            return 1.0;
        }
        let hit = (1.25 * accuracy) / (accuracy + (enemy_evasion / 5.0).powf(0.9));
        hit.clamp(0.05, 1.0)
    }
}
