use redux_calc::CalcedBase;
use redux_core::Game;
use redux_mods::{EvalContext, ModFlags};

use super::{Character, Found};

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
    if base.game == Game::Poe2 && has_steady_area(c, base) {
        let area = ["AreaOfEffect", "AreaOfEffectPrimary"];
        out.push(("AreaOfEffectMod", area_scale(1.0 + c.inc(&area) / 100.0, c.more(&area))));
        out.push(("StepAreaIncreased", 1.0 + c.inc(&["AreaOfEffect"]) / 100.0));
        out.push(("StepAreaMore", c.more(&["AreaOfEffect"])));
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
        out.push(("ManaOnKill", if c.flag("CannotGainMana") { 0.0 } else { c.base("ManaOnKill").floor() }));
    }
}

/// Whether no use, combat state or repeat of the skill grows its area.
pub(super) fn has_steady_area(c: &Character, base: &CalcedBase) -> bool {
    let skill = &base.skill;
    let grows_with_use = skill.is_slam || skill.ancestors_copy || skill.is_strike || skill.is_channeled;
    let grows_in_combat = c.flag("SandsOfTime") || c.flag("AreaSeal") || base.combat.intensity_stacks.is_some();
    (skill.is_attack || skill.is_spell) && !grows_with_use && !grows_in_combat && c.base("RepeatCount") == 0.0
}

/// The game keeps each stage of the area as a whole percentage.
pub(super) fn area_scale(increased: f64, more: f64) -> f64 {
    let whole = |value: f64| (value * 100.0).round();
    (whole(increased) * whole(more.max(0.0)) / 100.0).trunc().max(0.0) / 100.0
}
