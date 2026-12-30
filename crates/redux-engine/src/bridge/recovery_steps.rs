use redux_core::Game;
use serde_json::{json, Value};

use super::breakdown::Lists;
use super::defence_steps::{known, DAMAGE_TYPES};
use super::steps::{ends_at, times};

type Lines = Option<Vec<String>>;

pub(super) fn recovery_steps(lists: &Lists, key: &str) -> Lines {
    match key {
        "LifeRegenRecovery" => regeneration(lists, "Life", "Life"),
        "ManaRegenRecovery" => regeneration(lists, "Mana", "Mana"),
        "EnergyShieldRegenRecovery" => regeneration(lists, "EnergyShield", "Energy Shield"),
        "RageRegenRecovery" => regeneration(lists, "Rage", "Rage"),
        "WardRegenRecovery" => regeneration(lists, "Ward", "Ward"),
        "NetLifeRegen" => net_regeneration(lists, "Life", "life"),
        "NetManaRegen" => net_regeneration(lists, "Mana", "mana"),
        "NetEnergyShieldRegen" => net_regeneration(lists, "EnergyShield", "energy shield"),
        "TotalNetRegen" => total_net_regeneration(lists),
        _ => None,
    }
}

/// What the build does to itself, for each damage type it does.
pub(super) fn degen_rows(lists: &Lists, key: &str) -> Option<Vec<Value>> {
    let number = |name: String| lists.actor.get(&name);
    lists.actor.get("TotalBuildDegen")?;
    if let Some(resource) = key.strip_prefix("Net").and_then(|key| key.strip_suffix("Regen")) {
        let of_type = |ty: &&str| Some(json!({ "type": ty, "degen": format!("{:.2}", number(format!("Step{ty}{resource}Degen"))?) }));
        return Some(DAMAGE_TYPES.iter().filter_map(of_type).collect());
    }
    let wanted = key.strip_suffix("BuildDegen")?;
    let mut rows = Vec::new();
    for ty in DAMAGE_TYPES {
        let Some(base) = number(format!("Step{ty}DegenBase")) else { continue };
        for to in DAMAGE_TYPES.iter().filter(|to| wanted == "Total" || wanted == **to) {
            let share = number(format!("Step{ty}DegenAs{to}"))?;
            if share <= 0.0 {
                continue;
            }
            let taken = number(format!("{to}TakenDotMult"))?;
            let mut row = json!({
                "type": ty,
                "base": format!("{base:.1}"),
                "conv": format!("x {share:.2}%"),
                "mult": format!("x {taken:.2}"),
                "total": format!("{:.1}", base * share / 100.0 * taken),
            });
            if wanted == "Total" {
                row["type2"] = json!(to);
            }
            rows.push(row);
        }
    }
    Some(rows)
}

fn net_regeneration(lists: &Lists, resource: &str, label: &str) -> Lines {
    let [regained, net, lost] =
        [format!("{resource}RegenRecovery"), format!("Net{resource}Regen"), format!("StepTotal{resource}Degen")].map(|name| lists.actor.get(&name));
    Some(vec![
        format!("{:.1} ^8(total {label} regen)", regained?),
        format!("- {:.1} ^8(total {label} degen)", lost?),
        format!("= {:.1}", net?),
    ])
}

fn total_net_regeneration(lists: &Lists) -> Lines {
    let [life, mana, shield, total] = known(lists, ["NetLifeRegen", "NetManaRegen", "NetEnergyShieldRegen", "TotalNetRegen"])?;
    let mut lines = vec![
        format!("Net Life Regen: {life:.1}"),
        format!("+ Net Mana Regen: {mana:.1}"),
        format!("+ Net Energy Shield Regen: {shield:.1}"),
    ];
    if lists.base.game == Game::Poe2 {
        lines.push(format!("+ Net Runic Ward Regen: {:.1}", lists.actor.get("NetWardRegen")?));
    }
    lines.push(format!("= Total Net Regen: {total:.1}"));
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
