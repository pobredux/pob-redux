use redux_mods::{EvalContext, LayeredModStore, ModType, NoopBreakdown, StatId, WellKnownStats};
use rustc_hash::FxHashMap;

const SERVER_TICK: f64 = 0.033;
const DEFAULT_DISTANCE: f64 = 40.0;

#[derive(Clone, Debug, Default, serde::Serialize)]
pub struct SkillRule {
    pub part: u32,
    pub data: FxHashMap<String, f64>,
    pub mods: FxHashMap<String, f64>,
}

pub struct RuleOutcome {
    pub hit_time: Option<f64>,
    pub hits: f64,
    pub more: f64,
}

pub struct RuleView<'a> {
    pub store: &'a LayeredModStore<'a, 'a>,
    pub stats: &'a WellKnownStats,
    pub ctx: &'a EvalContext,
    pub projectiles: f64,
    pub duration_mod: f64,
    pub base_cooldown: f64,
    pub throw_time: f64,
}

pub fn has_rule(id: &str) -> bool {
    const FAMILIES: [&str; 14] = [
        "BallLightning",
        "BladeFlurry",
        "Bodyswap",
        "ChargedDash",
        "DarkPact",
        "ExplosiveTrap",
        "EyeOfWinter",
        "FlamethrowerTrap",
        "FrostBombAltY",
        "LancingSteel",
        "LightningSpireTrap",
        "Manabond",
        "MoltenStrike",
        "SeismicTrap",
    ];
    FAMILIES.iter().any(|family| id.starts_with(family)) || matches!(id, "DeathWish" | "TornadoShot")
}

impl SkillRule {
    fn get(&self, key: &str) -> f64 {
        self.data.get(key).copied().unwrap_or(0.0)
    }

    fn own(&self, name: &str) -> f64 {
        self.mods.get(name).copied().unwrap_or(0.0)
    }

    pub fn added_base(&self, id: &str, life: f64, mana: f64) -> (usize, f64) {
        use crate::conversion::{CHAOS, FIRE, LIGHT};
        match (id, self.part) {
            ("Bodyswap" | "BodyswapAltX", 1) | ("DeathWish", 2) => {
                (FIRE, life * self.get("selfFireExplosionLifeMultiplier"))
            }
            ("DarkPact", part) => {
                let pool = if part == 1 { life } else { self.get("skeletonLife") };
                (CHAOS, pool * self.get("lifeDealtAsChaos") / 100.0)
            }
            ("DarkPactAltX", part) => {
                let sacrificed =
                    life * self.get("percentageLifeSacrificed") / 100.0 * self.get("percentageSacrificedDealtAsChaos") / 100.0;
                let casts_per_ruin = 7.0 / (1.0 + self.get("additionalRuinChance").min(100.0) / 100.0);
                (CHAOS, if part == 2 { sacrificed } else { sacrificed / casts_per_ruin }.floor())
            }
            ("Manabond", _) => {
                let missing = self.data.get("ManabondMissingUnreservedManaPercentage").copied().unwrap_or(100.0);
                (LIGHT, (self.get("ManabondMissingManaGainPercent") / 100.0 * missing / 100.0 * mana).floor())
            }
            _ => (FIRE, 0.0),
        }
    }

    pub fn outcome(&self, id: &str, view: &RuleView) -> RuleOutcome {
        let mut out = RuleOutcome { hit_time: None, hits: 1.0, more: 1.0 };
        let part = self.part;
        match id {
            "BladeFlurry" | "BladeFlurryAltX" if part == 2 => {
                let stages = self.get("numStages");
                if stages > 0.0 {
                    let channelled: f64 = (1..=stages as u32).map(|stage| 0.8 + 0.2 * f64::from(stage)).sum();
                    out.hits = channelled / (0.8 + 0.2 * stages) / stages + 1.0;
                }
            }
            "BallLightning" if part == 2 => out.hits = self.passing_strikes(view),
            "BallLightningAltX" if part >= 2 => out.hits = self.strikes(),
            "BallLightningAltY" => out.hits = self.strikes(),
            "ChargedDash" | "ChargedDashAltX" if part == 3 => {
                out.more = 1.0 + self.own("chargedDashFinalDamageModifier") / 100.0;
            }
            "EyeOfWinter" | "EyeOfWinterAltX" | "EyeOfWinterAltY" => {
                let distance = view.ctx.stat_value_opt(view.stats.enemy_distance).unwrap_or(DEFAULT_DISTANCE);
                let reached = (distance / (60.0 * view.projectile_speed())).min(1.0);
                out.more = 1.0 + self.own("EyeOfWinterRamp") * reached / 100.0;
            }
            "LancingSteel" | "LancingSteelAltX" if part == 2 => {
                let subsequent = (view.projectiles - 1.0) / view.projectiles;
                out.hits = view.projectiles;
                out.more = 1.0 + self.own("LancingSteelSubsequentDamage") * subsequent / 100.0;
            }
            "TornadoShot" if part == 2 => {
                let chance = self
                    .data
                    .get("tornadoShotSecondaryHitChance")
                    .copied()
                    .unwrap_or(20.0 * self.own("tornadoShotSecondaryProjectiles"));
                out.hits = 1.0 + (chance / 100.0).min(1.0) * view.projectiles;
            }
            "MoltenStrike" | "MoltenStrikeAltX" if part >= 3 && part != 4 => {
                let overlap = self.molten_overlap(view);
                out.hits = overlap * view.projectiles;
                if part == 6 {
                    let fifth = (1.0 + self.get("FifthStrikeDamage") / 100.0)
                        * overlap
                        * (view.projectiles + self.get("FifthStrikeProjectiles"));
                    out.hits = 0.8 * out.hits + 0.2 * fifth;
                }
            }
            "ExplosiveTrap" | "ExplosiveTrapAltX" if part >= 2 => {
                let overlap = if part == 2 { self.explosion_overlap(view) } else { 1.0 };
                out.hits = 1.0 + self.own("SmallExplosions") * overlap;
            }
            "FlamethrowerTrap" | "FlamethrowerTrapAltX" => {
                let slow = id == "FlamethrowerTrap" && matches!(part, 2 | 4);
                out.hit_time = Some(if slow { 0.3 } else { 0.1 });
                if id == "FlamethrowerTrapAltX" || part >= 3 {
                    let duration = round_up_to_tick(self.get("duration") * view.duration_mod);
                    out.hits = duration / view.cooldown();
                }
            }
            "SeismicTrapAltX" => out.hits = self.waves(view, false),
            "SeismicTrap" | "LightningSpireTrap" | "LightningSpireTrapAltX" | "LightningSpireTrapAltY" => {
                let interval = self.get("repeatInterval");
                let pulse_rate = match id {
                    "SeismicTrap" | "LightningSpireTrap" => {
                        view.scaled(&[view.stats.trap_throwing_speed, view.stats.skill_cadence]) / interval
                    }
                    _ => 1.0 / interval,
                };
                out.hit_time = Some(1.0 / pulse_rate);
                let pulses = (self.get("duration") * view.duration_mod * pulse_rate).floor();
                let renewal = if id == "LightningSpireTrapAltX" { view.throw_time } else { view.cooldown() };
                let active_traps = if part >= 4 { pulses / pulse_rate / renewal } else { 1.0 };
                out.hits = active_traps * self.waves(view, id != "SeismicTrap");
            }
            _ => {}
        }
        out
    }

    fn strikes(&self) -> f64 {
        (self.get("duration") / self.get("strikeInterval")).floor()
    }

    fn passing_strikes(&self, view: &RuleView) -> f64 {
        const PROJECTILE_DISTANCE_CAP: f64 = 150.0;
        let per_strike = self.get("projectileSpeed") * view.projectile_speed() * self.get("strikeInterval");
        let base_radius = view.radius(self.get("radius") + self.get("radiusExtra") + view.added_radius());
        let reach = base_radius + self.get("enemyRadius");
        let cast_distance = view.ctx.stat_value_opt(view.stats.enemy_distance).unwrap_or(DEFAULT_DISTANCE);
        let first = ((cast_distance - reach) / per_strike).ceil().max(1.0);
        let last = ((cast_distance + reach).min(PROJECTILE_DISTANCE_CAP) / per_strike).floor();
        (last + 1.0 - first).min(self.strikes()).max(0.0)
    }

    fn waves(&self, view: &RuleView, fixed_spread: bool) -> f64 {
        let most = self.own("MaximumWaves");
        match self.part {
            2 | 5 => {
                let wave = view.radius(self.get("radiusSecondary") + self.get("radiusExtra"));
                let full = if fixed_spread {
                    self.get("radius")
                } else {
                    view.radius(self.get("radius") + self.get("radiusExtra") + view.added_radius())
                };
                most * landing_chance(self.get("enemyRadius"), wave, full)
            }
            3 | 6 => most,
            _ => 1.0,
        }
    }

    fn molten_overlap(&self, view: &RuleView) -> f64 {
        let ball = view.radius(self.get("radius") + self.get("radiusExtra") + view.added_radius());
        let deadzone = self.get("radiusSecondary");
        let inner = view.radius(deadzone + self.get("radiusExtra"));
        let base_outer = self.get("radiusTertiary") + self.get("radiusExtra");
        let outer = if self.get("projectileSpeedAppliesToMSAreaOfEffect") > 0.0 {
            let area = view.area();
            let speed = (view.projectile_speed() * 100.0).round() / 100.0;
            let reach = (base_outer * base_outer * area - deadzone * deadzone * (area - 1.0)).max(0.0).sqrt();
            ((reach - deadzone) * speed + deadzone).floor()
        } else {
            view.radius(base_outer)
        };
        ((self.get("enemyRadius") + ball - inner) / (outer - inner)).min(1.0)
    }

    fn explosion_overlap(&self, view: &RuleView) -> f64 {
        let full = view.radius(self.get("radiusSecondary") + self.get("radiusExtra"));
        let small = self.get("radiusTertiary") + self.get("radiusExtra");
        let margin = self.get("radiusTertiaryBaseMargin");
        let deviations = (margin * 2.0) as i32 + 1;
        let total: f64 = (0..deviations)
            .map(|step| {
                let scale = (100.0 - margin + f64::from(step)) / 100.0;
                landing_chance(self.get("enemyRadius"), view.radius((small * scale).floor()), full)
            })
            .sum();
        total / f64::from(deviations)
    }
}

impl RuleView<'_> {
    fn scaled(&self, stats: &[StatId]) -> f64 {
        let inc: f64 =
            stats.iter().map(|&stat| self.store.sum(ModType::Inc, stat, self.ctx, &mut NoopBreakdown)).sum();
        let more: f64 = stats.iter().map(|&stat| self.store.more(stat, self.ctx, &mut NoopBreakdown)).product();
        (1.0 + inc / 100.0).max(0.0) * more
    }

    fn cooldown(&self) -> f64 {
        round_up_to_tick(self.base_cooldown / self.scaled(&[self.stats.cooldown_recovery]).max(0.05))
    }

    fn projectile_speed(&self) -> f64 {
        self.scaled(&[self.stats.projectile_speed]).max(0.01)
    }

    fn area(&self) -> f64 {
        (self.scaled(&[self.stats.area_of_effect]) * 100.0).round() / 100.0
    }

    fn added_radius(&self) -> f64 {
        self.store.sum(ModType::Base, self.stats.area_of_effect, self.ctx, &mut NoopBreakdown)
    }

    fn radius(&self, base: f64) -> f64 {
        (base * (100.0 * self.area().sqrt()).floor() / 100.0).floor()
    }
}

fn landing_chance(enemy_radius: f64, hit_radius: f64, spread_radius: f64) -> f64 {
    let landing = hit_radius + enemy_radius - 1.0;
    (landing * landing / (spread_radius * spread_radius)).min(1.0)
}

fn round_up_to_tick(seconds: f64) -> f64 {
    (seconds / SERVER_TICK).ceil() * SERVER_TICK
}
