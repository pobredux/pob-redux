use redux_calc::{CalcOutput, FullDps};
use redux_core::{Game, SavedDps, SavedNumbers};

pub(crate) fn saved_numbers(game: Game, out: &CalcOutput, full_dps: Option<&FullDps>) -> SavedNumbers {
    let mut player = vec![
        ("TotalDPS", out.hit_dps),
        ("Speed", out.speed),
        ("CritChance", out.crit_chance),
        ("CritMultiplier", out.crit_multiplier),
        ("HitChance", out.hit_chance),
        ("BleedDPS", out.bleed_dps),
        ("IgniteDPS", out.ignite_dps),
        ("TotalDotDPS", out.total_dot_dps),
        ("CombinedDPS", out.combined_dps),
        ("FullDPS", full_dps.map_or(0.0, |full| full.total)),
        ("FullDotDPS", full_dps.map_or(0.0, |full| full.dot)),
        ("ManaCost", out.mana_cost),
        ("LifeCost", out.life_cost),
        ("Str", out.str_stat),
        ("Dex", out.dex_stat),
        ("Int", out.int_stat),
        ("TotalEHP", out.total_ehp),
        ("PhysicalMaximumHitTaken", out.physical_max_hit),
        ("FireMaximumHitTaken", out.fire_max_hit),
        ("ColdMaximumHitTaken", out.cold_max_hit),
        ("LightningMaximumHitTaken", out.lightning_max_hit),
        ("ChaosMaximumHitTaken", out.chaos_max_hit),
        ("Life", out.life),
        ("LifeUnreserved", out.life_unreserved),
        ("LifeRegenRecovery", out.life_regen),
        ("Mana", out.mana),
        ("ManaUnreserved", out.mana_unreserved),
        ("ManaRegenRecovery", out.mana_regen),
        ("EnergyShield", out.energy_shield),
        ("EnergyShieldRegenRecovery", out.es_regen),
        ("Ward", out.ward),
        ("Evasion", out.evasion),
        ("Armour", out.armour),
        ("EffectiveMovementSpeedMod", out.effective_movement_speed_mod),
        ("FireResist", out.fire_resist),
        ("ColdResist", out.cold_resist),
        ("LightningResist", out.lightning_resist),
        ("ChaosResist", out.chaos_resist),
    ];
    match game {
        // PoE1 saves a different number under PoisonDPS and AverageHit.
        Game::Poe1 => player.push(("ImpaleDPS", out.impale_dps)),
        Game::Poe2 => {
            player.extend([("AverageHit", out.average_hit), ("PoisonDPS", out.poison_dps), ("Spirit", out.spirit)]);
        }
    }
    let minion = out.minion.as_deref().map(|minion| {
        vec![
            ("Speed", minion.speed),
            ("TotalDPS", minion.hit_dps),
            ("CombinedDPS", minion.combined_dps),
            ("Life", minion.life),
            ("EnergyShield", minion.energy_shield),
        ]
    });
    let lines = full_dps.into_iter().flat_map(|full| &full.lines).map(|line| SavedDps {
        name: if line.count == 1.0 { line.name.clone() } else { format!("{}x {}", line.count, line.name) },
        dps: line.dps * line.count,
        source: line.source.clone().unwrap_or_default(),
    });
    SavedNumbers { player: present(player), minion: present(minion.unwrap_or_default()), full_dps: lines.collect() }
}

fn present(mut stats: Vec<(&'static str, f64)>) -> Vec<(&'static str, f64)> {
    stats.retain(|(_, value)| value.is_finite());
    stats
}
