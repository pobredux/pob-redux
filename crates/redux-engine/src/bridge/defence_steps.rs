use redux_calc::IncomingHits;
use redux_core::Game;
use redux_mods::ModType;

use super::breakdown::Lists;
use super::steps::{ends_at, general, times};

type Lines = Option<Vec<String>>;

pub(super) const DAMAGE_TYPES: [&str; 5] = ["Physical", "Lightning", "Cold", "Fire", "Chaos"];
const HIT_KINDS: [&str; 6] = ["Average", "Melee", "Projectile", "Spell", "SpellProjectile", "Untyped"];

pub(super) fn defence_steps(lists: &Lists, key: &str) -> Lines {
    if let Some((ty, number)) = DAMAGE_TYPES.iter().find_map(|ty| key.strip_prefix(ty).map(|number| (*ty, number))) {
        return match number {
            "DotEHP" => over_time_pool(lists, ty),
            "TotalPool" => total_pool(lists, ty),
            "TakenDotMult" => over_time_taken(lists, ty),
            "EnemyDamage" => enemy_damage(lists, ty),
            "TakenHitMult" => hit_taken(lists, ty),
            "DamageReduction" => reduction(lists, ty),
            _ => None,
        };
    }
    match key {
        "TotalNumberOfHits" => {
            let [mitigated, missed, hits] = known(lists, ["NumberOfMitigatedDamagingHits", "ConfiguredNotHitChance", "TotalNumberOfHits"])?;
            Some(vec![
                format!("{} ^8(Number of mitigated hits)", decimals(mitigated)),
                format!("/ {:.2} ^8(Chance to even be hit)", 1.0 - missed / 100.0),
                format!("= {} ^8(total average number of hits you can take)", decimals(hits)),
            ])
        }
        "TotalEHP" => {
            let [hits, damage, total] = known(lists, ["TotalNumberOfHits", "totalEnemyDamageIn", "TotalEHP"])?;
            Some(vec![
                format!("{} ^8(total average number of hits you can take)", decimals(hits)),
                format!("x {} ^8(total incoming damage)", whole(damage)),
                format!("= {} ^8(total damage you can take)", whole(total)),
            ])
        }
        "EHPSurvivalTime" => {
            let [hits, time, total] = known(lists, ["TotalNumberOfHits", "enemySkillTime", "EHPSurvivalTime"])?;
            Some(vec![
                format!("{} ^8(total average number of hits you can take)", decimals(hits)),
                format!("x {time:.2} ^8enemy attack/cast time"),
                format!("= {} seconds ^8(total time it would take to die)", decimals(total)),
            ])
        }
        "BlockChance" => block_chance(lists),
        "ConfiguredDamageChance" => damage_chance(lists),
        "ConfiguredNotHitChance" => hit_chance(lists),
        "EvadeChance" => versus_accuracy(lists, "EvadeChance", "evade"),
        "DeflectChance" => versus_accuracy(lists, "DeflectChance", "deflect"),
        "StunThreshold" if lists.base.game == Game::Poe2 => stun_threshold(lists),
        "AilmentThreshold" if lists.base.game == Game::Poe2 => ailment_threshold(lists),
        "SelfStunChance" => stun_chance(lists),
        "StunAvoidChance" => Some(vec![
            "^x5CF0BBNOTE: Having any energy shield when the hit occurs grants 50% chance to avoid stun.".into(),
            "^x5CF0BBPOB only applies this modifier when ES > Total incoming damage.".into(),
        ]),
        "MaxLifeLeechRate" if lists.base.game == Game::Poe1 => {
            let [life, percent] = known(lists, ["Life", "MaxLifeLeechRatePercent"])?;
            Some(vec![
                format!("{} ^8(maximum life)", whole(life)),
                format!("x {}% ^8(percentage of life to maximum leech rate)", whole(percent)),
                format!("= {:.1}", life * percent / 100.0),
            ])
        }
        "StunDuration" => stun_duration(lists, "StunDuration", "StepStunRecovery", "increased/reduced recovery"),
        "BlockDuration" => stun_duration(lists, "BlockDuration", "StepStunBlockRecovery", "increased/reduced block recovery"),
        "EnergyShieldRecharge" => recharge(lists),
        "EnergyShieldRechargeDelay" => recharge_delay(lists),
        "AreaOfEffectMod" => area(lists),
        "LifeRegenRecovery" => regeneration(lists, "Life", "Life"),
        "ManaRegenRecovery" => regeneration(lists, "Mana", "Mana"),
        "EnergyShieldRegenRecovery" => regeneration(lists, "EnergyShield", "Energy Shield"),
        "RageRegenRecovery" => regeneration(lists, "Rage", "Rage"),
        "WardRegenRecovery" => regeneration(lists, "Ward", "Ward"),
        _ => None,
    }
}

fn known<const N: usize>(lists: &Lists, names: [&str; N]) -> Option<[f64; N]> {
    let mut values = [0.0; N];
    for (value, name) in values.iter_mut().zip(names) {
        *value = lists.actor.get(name)?;
    }
    Some(values)
}

/// C's `%d` cuts the fraction off, and gives the lowest integer for an endless number.
pub(super) fn whole(value: f64) -> i64 {
    if value.is_finite() { value as i64 } else { i64::MIN }
}

fn decimals(value: f64) -> String {
    if value.is_infinite() { "inf".into() } else { format!("{value:.2}") }
}

fn over_time_pool(lists: &Lists, ty: &str) -> Lines {
    let [pool, taken, total] = ["TotalPool", "TakenDotMult", "DotEHP"].map(|name| lists.actor.get(&format!("{ty}{name}")));
    Some(vec![
        format!("Total Pool: {}", whole(pool?)),
        format!("Dot Damage Taken modifier: {:.2}", taken?),
        format!("Total Effective Dot Pool: {}", whole(total?)),
    ])
}

fn total_pool(lists: &Lists, ty: &str) -> Lines {
    let [with_mana, bypass, total] = ["ManaEffectiveLife", "EnergyShieldBypass", "TotalPool"].map(|name| lists.actor.get(&format!("{ty}{name}")));
    let (with_mana, bypass, total) = (with_mana?, bypass?, total?);
    let life = lists.actor.get("LifeRecoverable")?;
    let poe2 = lists.base.game == Game::Poe2;
    let shield_first = !poe2 && lists.flag("EnergyShieldProtectsMana");
    if poe2 && lists.flag("EternalLife") {
        return None;
    }
    let ward = if poe2 && lists.sum("WardBypass", ModType::Base)? == 0.0 { lists.actor.get("Ward")? } else { 0.0 };
    let mut lines = vec![format!("Life: {}", whole(life))];
    if with_mana != life {
        let from = if shield_first && bypass < 100.0 { "Mana and non-bypassed Energy Shield" } else { "Mana" };
        lines.push(format!("{from} through MoM: {}", whole(with_mana - life)));
    }
    if bypass < 100.0 && !shield_first {
        lines.push(format!("Non-bypassed Energy Shield: {}", whole(total - ward - with_mana + 1e-6)));
    }
    if ward > 0.0 {
        lines.push(format!("Runic Ward: {}", whole(ward)));
    }
    lines.push(format!("{}: {}", if poe2 { "Total Pool" } else { "TotalPool" }, whole(total)));
    Some(lines)
}

fn over_time_taken(lists: &Lists, ty: &str) -> Lines {
    let [resist, reduction, increased, more] =
        ["DotResist", "DotReduction", "DotIncreased", "DotMore"].map(|part| lists.actor.get(&format!("Step{ty}{part}")));
    let total = lists.actor.get(&format!("{ty}TakenDotMult"))?;
    let mut lines = vec!["DoT Multiplier:".to_string()];
    times(&mut lines, resist?, "resistance");
    times(&mut lines, reduction?, &format!("{} damage reduction", ty.to_lowercase()));
    times(&mut lines, increased?, "increased/reduced damage taken");
    times(&mut lines, more?, "more/less damage taken");
    lines.push(format!("= {total:.2}"));
    Some(lines)
}

fn enemy_damage(lists: &Lists, ty: &str) -> Lines {
    let [own, multiplier, unlucky] = ["EnemyIn", "EnemyMult", "Unlucky"].map(|part| lists.actor.get(&format!("Step{ty}{part}")));
    let (own, multiplier, unlucky) = (own?, multiplier?, unlucky?);
    let [crit, total] = known(lists, ["EnemyCritEffect", &format!("{ty}EnemyDamage")])?;
    let from = if lists.is_configured(&format!("enemy{ty}Damage")) { "Config" } else { "Default" };
    let mut lines = vec![
        format!("from {from}: {}", whole(own)),
        format!("* {multiplier:.2} (modifiers to enemy damage)"),
        format!("* {crit:.3} (enemy crit effect)"),
    ];
    let converted = total / unlucky - own * multiplier * crit;
    if converted.abs() > 1e-6 {
        lines.push(format!("{} {} (enemy damage conversion)", if converted > 0.0 { "+" } else { "-" }, whole(converted.abs())));
    }
    if unlucky != 1.0 {
        let chance = (1.0 - unlucky) * 3.0 / 0.2 * 100.0;
        lines.push(format!("* {unlucky:.3} ({}% chance for enemy damage to be Unlucky)", whole(chance + 1e-6)));
    }
    lines.push(format!("= {}", whole(total)));
    Some(lines)
}

struct HitTaken {
    resist: f64,
    penetration: f64,
    resist_mult: f64,
    reduction: f64,
    armour: f64,
    armour_share: f64,
    overwhelm: f64,
    kept: f64,
}

impl HitTaken {
    fn after_resistance(&self, poe2: bool, lines: &mut Vec<String>) {
        if self.resist != 0.0 {
            lines.push(format!("Resistance: {:.2}", 1.0 - self.resist / 100.0));
        }
        if self.penetration != 0.0 {
            lines.push(format!("+ Enemy Pen: {:.2}", self.penetration / 100.0));
        }
        let total = format!("= {:.2}", self.resist_mult);
        if !poe2 {
            if self.resist != 0.0 && self.penetration != 0.0 {
                lines.push(total);
            }
        } else if self.resist <= 0.0 && self.penetration != 0.0 {
            lines.push(format!("{total} ^8(Negative resistance unaffected by penetration)"));
        } else if self.resist - self.penetration < 0.0 {
            lines.push(format!("{total} ^8(Penetration cannot bring resistances below 0)"));
        } else if self.resist != 0.0 {
            lines.push(total);
        }
    }

    fn after_reduction(&self, poe2: bool, ty: &str, damage: f64, lines: &mut Vec<String>) {
        if self.reduction != 0.0 {
            lines.push(format!("Base {ty} Damage Taken: {:.2}", 1.0 - self.reduction));
        }
        if self.armour != 0.0 {
            let share = whole(self.armour_share * 100.0 + 1e-9);
            if poe2 {
                if self.armour_share > 0.0 && self.armour_share != f64::from(u8::from(ty == "Physical")) {
                    lines.push(format!("{share}% percent of Armour applies"));
                }
            } else {
                let after = if self.resist_mult == 1.0 { "" } else { " After Resistance" };
                lines.push(format!("Enemy Hit Damage{after}: {} ^8(total incoming damage)", whole(damage * self.resist_mult)));
                if self.armour_share < 1.0 {
                    lines.push(format!("{share}% percent of armour applies"));
                }
            }
            lines.push(format!("Reduction from Armour: {:.2}", 1.0 - self.armour));
        }
        if self.overwhelm != 0.0 {
            lines.push(format!("+ Enemy Overwhelm {ty} Damage: {:.2}", self.overwhelm));
        }
        if self.reduction != 0.0 || self.armour != 0.0 || self.overwhelm != 0.0 {
            lines.push(format!("= {:.2}", self.kept));
        }
    }
}

fn hit_taken(lists: &Lists, ty: &str) -> Lines {
    let poe2 = lists.base.game == Game::Poe2;
    let step = |part: &str| lists.actor.get(&format!("Step{ty}{part}"));
    let [damage, total, reduced] = known(lists, [&format!("{ty}TakenDamage"), &format!("{ty}TakenHitMult"), &format!("{ty}DamageReduction")])?;
    let [suppressed, deflected] = known(lists, ["StepSureSuppression", "StepSureDeflection"])?;
    let (penetration, resist_mult) = (step("Penetration")?, step("ResistMult")?);
    let shown = if ty == "Physical" || resist_mult == 1.0 && penetration == 0.0 { 0.0 } else { lists.actor.get(&format!("{ty}Resist"))? };
    let left = if poe2 && shown > 0.0 { (shown - penetration).max(0.0) } else if poe2 { shown } else { shown - penetration };
    ends_at(1.0 - left / 100.0, resist_mult)?;
    let [flat, taken, other_armour] = [step("FlatTaken")?, step("OwnTaken")?, step("OtherArmour")?];
    if other_armour.abs() > 1e-6 {
        return None;
    }
    let hit = HitTaken {
        resist: shown,
        penetration,
        resist_mult,
        reduction: step("Reduction")?,
        armour: step("ArmourReduction")?,
        armour_share: step("ArmourShare")?,
        overwhelm: step("Overwhelm")?,
        kept: 1.0 - reduced / 100.0,
    };
    let base = resist_mult * hit.kept;
    let after = taken * suppressed * deflected;
    if damage > 0.0 {
        ends_at((damage * base + flat).max(0.0) * after / damage, total)?;
    }
    let mut lines = Vec::new();
    if poe2 {
        hit.after_reduction(poe2, ty, damage, &mut lines);
        hit.after_resistance(poe2, &mut lines);
    } else {
        hit.after_resistance(poe2, &mut lines);
        hit.after_reduction(poe2, ty, damage, &mut lines);
    }
    if resist_mult != 1.0 && hit.kept != 1.0 {
        lines.push(format!("{resist_mult:.2} x {:.2} = {base:.3}", hit.kept));
    }
    if flat != 0.0 {
        lines.push(format!("+ Flat: {}", whole(flat)));
    }
    for (multiplier, text) in [(taken, "Taken"), (suppressed, "Spell Suppression"), (deflected, "Deflection")] {
        if multiplier != 1.0 {
            lines.push(format!("x {text}: {multiplier:.3}"));
        }
    }
    if flat != 0.0 || after != 1.0 {
        lines.push(format!("= {total:.3}"));
    }
    Some(lines)
}

fn block_chance(lists: &Lists) -> Lines {
    let [base, chance, over, max] = known(lists, ["StepBlockBase", "BlockChance", "BlockChanceOverCap", "BlockChanceMax"])?;
    if lists.flag("CannotBlockAttacks") {
        return None;
    }
    Some(vec![format!("Base: {}%", general(base)), format!("Max: {}%", general(max)), format!("Total: {}%", general(chance + over))])
}

fn reduction(lists: &Lists, ty: &str) -> Lines {
    let poe2 = lists.base.game == Game::Poe2;
    let step = |part: &str| lists.actor.get(&format!("Step{ty}{part}"));
    let percent = |part: &str| Some(step(part)? * 100.0);
    let [damage, total] = known(lists, [&format!("{ty}TakenDamage"), &format!("{ty}DamageReduction")])?;
    let (armour, share, base, overwhelm) = (percent("ArmourReduction")?, percent("ArmourShare")?, percent("Reduction")?, percent("Overwhelm")?);
    if step("OtherArmour")?.abs() > 1e-6 {
        return None;
    }
    let mut lines = Vec::new();
    if armour != 0.0 {
        let from_armour = format!("Reduction from Armour: {}%", whole(armour + 1e-9));
        let resist = step("ResistMult")?;
        let after = if resist == 1.0 { "" } else { " After Resistance" };
        let hit = format!("Enemy Hit Damage{after}: {} ^8(total incoming damage)", whole(damage * resist));
        let applies = whole(share + 1e-9);
        if poe2 {
            if share > 0.0 && share != if ty == "Physical" { 100.0 } else { 0.0 } {
                lines.push(format!("{applies}% percent of Armour applies"));
                lines.push(format!("Armour contributing to reduction: {}", whole(step("ArmourUsed")? + 1e-6)));
            }
            lines.extend([from_armour, hit]);
        } else {
            lines.push(hit);
            if share != 100.0 {
                lines.push(format!("{applies}% percent of armour applies"));
            }
            lines.push(from_armour);
        }
    }
    if base != 0.0 {
        lines.push(format!("Base {ty} Damage Reduction: {}%", whole(base + 1e-9)));
    }
    if overwhelm != 0.0 {
        lines.push(format!("Enemy Overwhelm {ty} Damage: {}%", whole(overwhelm + 1e-9)));
    }
    if [armour, base, overwhelm].iter().filter(|part| **part != 0.0).count() >= 2 {
        // PoB turns the percentage into a multiplier and back, which can lose the last whole percent.
        let kept = 1.0 - (total * 1e9).round() / 1e9 / 100.0;
        lines.push(format!("Total {ty} Damage Reduction: {}%", whole(100.0 - kept * 100.0)));
    }
    Some(lines)
}

fn hit_kind(lists: &Lists) -> Option<&'static str> {
    let hits = lists.base.combat.incoming_hits;
    HIT_KINDS.into_iter().find(|kind| IncomingHits::from_option(kind) == hits)
}

fn with_article(kind: &str) -> String {
    let article = if matches!(kind, "Average" | "Untyped") { "an" } else { "a" };
    format!("{article} {kind} hit")
}

fn damage_chance(lists: &Lists) -> Lines {
    let [blocked, stops, suppression, deflection, avoided, total] =
        known(lists, ["StepBlocked", "StepBlockStops", "StepSuppression", "StepDeflection", "StepAvoided", "ConfiguredDamageChance"])?;
    let mut lines = vec![format!("{:.2} ^8(chance for block to fail)", 1.0 - blocked)];
    if stops != 0.0 {
        lines.push(format!("x {stops:.2} ^8(block effect)"));
    }
    if suppression != 1.0 {
        lines.push(format!("x {suppression:.3} ^8(suppression effect)"));
    }
    if deflection != 1.0 {
        lines.push(format!("x {deflection:.3} ^8(deflect effect)"));
    }
    if avoided > 0.0 {
        lines.push(format!("x {:.2} ^8(chance for avoidance to fail)", 1.0 - avoided / 100.0));
    }
    lines.push(format!("= {total:.1}% ^8(of damage taken from {})", with_article(hit_kind(lists)?)));
    Some(lines)
}

fn hit_chance(lists: &Lists) -> Lines {
    let [evade, projectiles, everything, attacks, spells, total] =
        known(lists, ["StepEvade", "StepAvoidProjectiles", "StepAvoidAll", "AttackDodgeChance", "SpellDodgeChance", "ConfiguredNotHitChance"])?;
    let kind = hit_kind(lists)?;
    let hits = lists.base.combat.incoming_hits;
    let poe2 = lists.base.game == Game::Poe2;
    let average = kind == "Average";
    let worst_of = lists.base.combat.ehp_worst_of.max(1.0);
    if average && poe2 && (spells > 0.0 || projectiles > 0.0) {
        return None;
    }
    let mut lines = Vec::new();
    let evades = if poe2 { kind != "Untyped" } else { hits.attacks() > 0.0 };
    if evade > 0.0 && evades {
        let only = if average && !poe2 { ", only applies to the attack portion" } else { "" };
        lines.push(format!("{:.2} ^8(chance for evasion to fail{only})", 1.0 - evade));
    }
    let (dodge, before) = match kind {
        "Average" => ((attacks + spells) / 2.0, "x"),
        _ if hits.attacks() > 0.0 => (attacks, "x "),
        _ if hits.spells() > 0.0 => (spells, ""),
        _ => (0.0, ""),
    };
    if dodge > 0.0 {
        lines.push(format!("{before}{:.2} ^8(chance for dodge to fail)", 1.0 - dodge / 100.0));
    }
    let avoided = projectiles * hits.projectiles();
    if avoided > 0.0 {
        lines.push(format!("x {:.2} ^8(chance for avoidance to fail)", 1.0 - avoided));
    }
    if everything > 0.0 {
        lines.push(format!("x {:.2} ^8(chance for damage avoidance to fail)", 1.0 - everything));
    }
    if worst_of > 1.0 {
        lines.push(format!("unlucky worst of {}", whole(worst_of)));
    }
    lines.push(format!("= {}% ^8(chance to be hit by {})", whole(100.0 - total), with_article(kind)));
    Some(lines)
}

fn versus_accuracy(lists: &Lists, name: &str, does: &str) -> Lines {
    let [accuracy, chance] = known(lists, ["StepEnemyAccuracy", name])?;
    if name == "EvadeChance" && (lists.flag("CannotEvade") || lists.flag("AlwaysEvade") || lists.base.enemy.unevadable) {
        return None;
    }
    let from = if lists.is_configured("enemyLevel") { "overridden from" } else { "can be overridden in" };
    Some(vec![
        format!("Enemy level: {} ^8({from} the Configuration tab)", lists.base.enemy.level),
        format!("Average enemy accuracy: {}", whole(accuracy)),
        format!("Approximate {does} chance: {}%", whole(chance + 1e-9)),
    ])
}

fn from_second_pool(lists: &Lists, name: &str) -> Option<Option<String>> {
    let percent = lists.sum(name, ModType::Base)?;
    if percent == 0.0 {
        return Some(None);
    }
    let (pool, label) = if lists.flag("IndomitableWill") { ("Mana", "Mana") } else { ("EnergyShield", "Energy Shield") };
    let pool = lists.actor.get(pool)?;
    let added = whole((pool * percent / 100.0).floor());
    Some(Some(format!("+ {added} ^8({}% of {} {label}, rounded down)", general(percent), general(pool))))
}

fn stun_threshold(lists: &Lists) -> Lines {
    let [base, total] = known(lists, ["StepStunThresholdBase", "StunThreshold"])?;
    let from = if lists.flag("StunThresholdBasedOnEnergyShieldInsteadOfLife") {
        format!("{}% of Energy Shield", general(lists.sum("StunThresholdEnergyShieldPercent", ModType::Base)?))
    } else if lists.flag("StunThresholdBasedOnManaInsteadOfLife") {
        format!("{}% of Mana", general(lists.sum("StunThresholdManaPercent", ModType::Base)?))
    } else if lists.flag("ChaosInoculation") {
        "Life before Chaos Inoculation".into()
    } else {
        "Life".into()
    };
    let mut lines = vec![format!("{} ^8(base from {from})", whole(base))];
    for (value, source) in lists.base_by_source("StunThreshold")?.into_iter().zip(["Tree", "Item", "Skill"]) {
        if value > 0.0 {
            lines.push(format!("+ {} ^8(base from {source})", whole(value)));
        }
    }
    lines.extend(from_second_pool(lists, "StunThresholdFromEnergyShield")?);
    let increased = 1.0 + lists.sum("StunThreshold", ModType::Inc)? / 100.0;
    let more = lists.more("StunThreshold")?;
    if increased != 1.0 {
        lines.push(format!("* {increased:.2} ^8(increased threshold)"));
    }
    if more != 1.0 {
        lines.push(format!("* {more:.2} ^8(more threshold)"));
    }
    if increased != 1.0 || more != 1.0 {
        lines.push(format!("= {}", whole(total)));
    }
    Some(lines)
}

fn ailment_threshold(lists: &Lists) -> Lines {
    let [from_life, other, total] = known(lists, ["StepAilmentThresholdFromLife", "StepAilmentThresholdOther", "AilmentThreshold"])?;
    let from = if lists.flag("ChaosInoculation") { "Life before Chaos Inoculation" } else { "Life" };
    let mut lines = vec![format!("{} ^8(base from {from})", general(from_life))];
    if other != 0.0 {
        lines.push(format!("{}{} ^8(from other modifiers)", if other > 0.0 { "+" } else { "" }, general(other)));
    }
    lines.extend(from_second_pool(lists, "AilmentThresholdFromEnergyShield")?);
    times(&mut lines, 1.0 + lists.sum("AilmentThreshold", ModType::Inc)? / 100.0, "increased/reduced");
    times(&mut lines, lists.more("AilmentThreshold")?, "more/less");
    lines.push(format!("= {total:.2}"));
    Some(lines)
}

fn stun_chance(lists: &Lists) -> Lines {
    let [damage, threshold, avoided, total] = known(lists, ["StepStunDamage", "StunThreshold", "StunAvoidChance", "SelfStunChance"])?;
    let mut lines = vec![
        "200% ^8(stun multiplier)".into(),
        format!("* {damage:.1} ^8(effective enemy stun damage)"),
        format!("/ {} ^8(stun threshold)", whole(threshold)),
    ];
    let chance = (200.0 * damage / threshold).min(100.0);
    let (least, needs) = if lists.base.game == Game::Poe2 { (15.0, "at least") } else { (20.0, "more than") };
    if chance < least {
        lines.push(format!("= {chance:.2}%"));
        lines.push(format!("Stun Chance has to be {needs} {least}% to stun."));
        return Some(lines);
    }
    if avoided != 0.0 {
        lines.push(format!("* {:.2} ^8(1 - chance to avoid stun)", (100.0 - avoided) / 100.0));
    }
    lines.push(format!("= {total:.2}%"));
    Some(lines)
}

fn stun_duration(lists: &Lists, name: &str, recovery: &str, text: &str) -> Lines {
    if lists.actor.get("StunAvoidChance")? >= 100.0 {
        return Some(vec!["Cannot be Stunned".into()]);
    }
    let [increased, recovery, total] = known(lists, ["StepStunIncreased", recovery, name])?;
    let mut lines = vec![format!("{:.2}s ^8(base)", if lists.base.game == Game::Poe2 { 0.5 } else { 0.35 })];
    if increased != 1.0 {
        lines.push(format!("* {increased:.2} ^8(increased duration)"));
    }
    if recovery != 1.0 {
        lines.push(format!("/ {recovery:.2} ^8({text})"));
    }
    lines.push("rounded up to nearest server tick".into());
    lines.push(format!("= {total:.2}s"));
    Some(lines)
}

fn recharge_delay(lists: &Lists) -> Lines {
    let base = if lists.base.game == Game::Poe2 { 4.0 } else { 2.0 };
    let faster = 1.0 + lists.sum("EnergyShieldRechargeFaster", ModType::Inc)? / 100.0;
    let delay = lists.actor.get("EnergyShieldRechargeDelay")?;
    ends_at(base / faster, delay)?;
    Some(vec![format!("{base:.2}s ^8(base)"), format!("/ {faster:.2} ^8(faster start)"), format!("= {delay:.2}s")])
}

fn area(lists: &Lists) -> Lines {
    let [increased, more, total] = known(lists, ["StepAreaIncreased", "StepAreaMore", "AreaOfEffectMod"])?;
    let mut lines = Vec::new();
    times(&mut lines, increased, "increased/reduced");
    times(&mut lines, more, "more/less");
    lines.push(format!("= {total:.2}"));
    Some(lines)
}

fn recharge(lists: &Lists) -> Lines {
    let [shield, increased, more, rate, total] =
        known(lists, ["EnergyShield", "StepRechargeIncreased", "StepRechargeMore", "StepRechargeRate", "EnergyShieldRecharge"])?;
    let poe2 = lists.base.game == Game::Poe2;
    let base = if poe2 { 750.0 / 60.0 / 100.0 } else { 2000.0 / 60.0 / 100.0 };
    let percent = if poe2 { format!("{:.1}", base * 100.0) } else { whole(base * 100.0).to_string() };
    let mut lines = vec!["Recharge rate:".into(), format!("{:.1} ^8({percent}% per second)", shield * base)];
    let recharge = shield * base * increased * more;
    if shield != 0.0 {
        times(&mut lines, increased, "increased/reduced");
        times(&mut lines, more, "more/less");
    }
    lines.push(format!("= {recharge:.1} ^8per second"));
    lines.push("Effective Recharge rate:".into());
    lines.push(format!("{recharge:.1}"));
    if recharge != 0.0 {
        times(&mut lines, rate, "recovery rate modifier");
    }
    lines.push(format!("= {total:.1} ^8per second"));
    Some(lines)
}

fn regeneration(lists: &Lists, resource: &str, label: &str) -> Lines {
    let step = |part: &str| lists.actor.get(&format!("Step{resource}{part}"));
    let named = |part: &str| lists.actor.get(&format!("{resource}{part}"));
    let [base, increased, more, recovers] = ["RegenBase", "RegenIncreased", "RegenMore", "RegenRecoveryRate"].map(step);
    let [rate, kept, overflow] = ["RegenRate", "RegenKept", "Overflow"].map(step);
    let [total, degen, recovery] = ["RegenRecovery", "Degen", "Recovery"].map(named);
    let (base, rate, kept, overflow) = (base?, rate?, kept?, overflow?);
    let (total, degen, recovery) = (total?, degen?, recovery?);
    let poe2 = lists.base.game == Game::Poe2;
    let to_energy_shield = poe2 && resource == "Life" && lists.flag("ZealotsOath");
    if !(to_energy_shield && total == 0.0) {
        ends_at(kept - degen + recovery + overflow, total)?;
    }
    let mut lines = vec![format!("{label} Regeneration:"), format!("{base:.1} ^8(base)")];
    if base != 0.0 {
        times(&mut lines, increased?, "increased/reduced");
        times(&mut lines, more?, "more/less");
        if !poe2 {
            times(&mut lines, recovers?, "recovery rate modifier");
        }
    }
    let per_second = |value: f64| format!("= {value:.1} ^8per second");
    lines.push(per_second(rate));
    if lists.flag(&format!("UnaffectedBy{resource}Regen")) {
        lines.push(format!("Unaffected by {label} Regen"));
    }
    if degen != 0.0 {
        lines.extend([format!("- {degen:.1} ^8(degen)"), per_second(kept - degen)]);
    }
    if recovery != 0.0 {
        lines.extend([format!("+ {recovery:.1} ^8(recovery)"), per_second(total - overflow)]);
    }
    if overflow != 0.0 {
        lines.extend([format!("+ {overflow:.1} ^8(overflow recovery)"), per_second(total)]);
    }
    if to_energy_shield {
        lines.push("Excess recovery applied to Energy Shield".into());
    }
    Some(lines)
}
