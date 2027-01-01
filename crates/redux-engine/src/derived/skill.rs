use redux_calc::CalcedBase;
use redux_core::Game;
use redux_mods::{EvalContext, ModFlags};

use super::{Character, Found};

/// Seconds that a stun of the character lasts.
const USUAL_STUN: f64 = 0.35;

pub(super) const SHOWN: &[&str] = &[
    "AreaOfEffect",
    "AreaOfEffectPrimary",
    "CannotGainMana",
    "CastSpeedAppliesToProjectileSpeed",
    "DoubleEnemyStunDurationChance",
    "Duration",
    "EnemyStunDuration",
    "EnemyStunDurationOnCrit",
    "EnemyStunThreshold",
    "ManaOnKill",
    "MovementSpeedPenalty",
    "PrimaryDuration",
    "ProjectileSpeed",
    "SkillMovementSpeed",
];

pub(super) fn skill(c: &Character, base: &CalcedBase, out: &mut Found) {
    let speed = c.known("Speed");
    out.push(("Time", if speed > 0.0 { 1.0 / speed } else { 0.0 }));
    let boosted = c.flag("AncestralBoostOnHeavyStun") || c.base_with("AncestralBoostRate", ModFlags::all()) > 0.0;
    let empowered_alone = base.skill.is_slam || base.game == Game::Poe2 && (base.skill.is_strike || base.skill.ancestors_copy || boosted);
    if base.reservation.exerting_warcries.is_empty() && !empowered_alone {
        out.extend([("TheoreticalOffensiveWarcryEffect", 1.0), ("TheoreticalMaxOffensiveWarcryEffect", 1.0)]);
    }
    out.push(("GemLevel", f64::from(base.skill.gem_level)));
    out.push(("GemQuality", f64::from(base.skill.gem_quality)));
    if base.skill.flags.contains(ModFlags::AREA) {
        let (increased, more) = super::compared::area_growth(c, base);
        out.push(("AreaOfEffectMod", area_scale(increased, more)));
        if base.game == Game::Poe2 {
            out.extend([("StepAreaIncreased", increased), ("StepAreaMore", more)]);
        }
    }
    if base.game == Game::Poe1 {
        out.push(("EnemyStunDuration", stun_duration(c)));
    }
    let slowed = c.scale(&["SkillMovementSpeed"]);
    let penalty = c.fixed("MovementSpeedPenalty").unwrap_or_else(|| c.scale(&["MovementSpeedPenalty"])).max(0.0);
    out.extend([
        ("StepMovementWhileUsing", slowed),
        ("StepMovementPenaltyIncreased", 1.0 + c.inc(&["MovementSpeedPenalty"]) / 100.0),
        ("StepMovementPenaltyMore", c.more(&["MovementSpeedPenalty"])),
    ]);
    let is_type = |name: &str| c.names.skill_type_conds.get(name).is_some_and(|&id| c.context.condition(id));
    let moving = if is_type("UsableWhileMoving") { 1.0 - (1.0 - slowed) * penalty } else { 0.0 };
    out.push(("MovementSpeedWhileUsingSkillPercent", moving * 100.0));
    // A quiver's bonus is stored for every weapon skill, and PoB gives it to some only.
    let unarmed = EvalContext { flags: c.context.flags - ModFlags::WEAPON, ..c.context.clone() };
    let without_weapon = Character { context: unarmed, ..*c };
    let from_weapon = c.inc(&["ProjectileSpeed"]) != without_weapon.inc(&["ProjectileSpeed"]);
    if !from_weapon && !c.flag("CastSpeedAppliesToProjectileSpeed") {
        out.push(("ProjectileSpeedMod", c.scale(&["ProjectileSpeed"])));
    }
    out.push(("DurationMod", c.scale(&["Duration", "PrimaryDuration"]).max(0.0)));
    if base.off_weapon.is_none() {
        let used_through = base.skill.flags.intersects(match base.game {
            Game::Poe1 => ModFlags::TOTEM | ModFlags::MINE | ModFlags::TRAP,
            Game::Poe2 => ModFlags::TOTEM,
        });
        out.push(("ManaOnKill", if used_through || c.flag("CannotGainMana") { 0.0 } else { c.base("ManaOnKill").floor() }));
    }
}

fn stun_duration(c: &Character) -> f64 {
    let crit = c.known("CritChance") / 100.0;
    let increased = c.inc(&["EnemyStunDuration"]) + c.inc(&["EnemyStunDurationOnCrit"]) * crit;
    let doubled = c.base("DoubleEnemyStunDurationChance").min(100.0) / 100.0;
    USUAL_STUN * c.more(&["EnemyStunDuration"]) * (1.0 + increased / 100.0) * (1.0 + doubled)
}

/// The game keeps each stage of the area as a whole percentage.
pub(super) fn area_scale(increased: f64, more: f64) -> f64 {
    let whole = |value: f64| (value * 100.0).round();
    (whole(increased) * whole(more.max(0.0)) / 100.0).trunc().max(0.0) / 100.0
}
