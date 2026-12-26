use redux_calc::CalcOutput;
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    High,
    Medium,
    Low,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Finding {
    pub id: String,
    pub severity: Severity,
    pub area: String,
    pub summary: String,
    pub fix: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SanityReport {
    pub findings: Vec<Finding>,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
}

pub fn run_sanity_check(out: &CalcOutput, is_attack: bool) -> SanityReport {
    let mut findings = Vec::new();
    let mut push = |id: &str, severity: Severity, area: &str, summary: String, fix: &str| {
        findings.push(Finding {
            id: id.into(),
            severity,
            area: area.into(),
            summary,
            fix: fix.into(),
        });
    };

    for (name, val) in [
        ("Fire", out.fire_resist),
        ("Cold", out.cold_resist),
        ("Lightning", out.lightning_resist),
    ] {
        if val < 75.0 {
            let sev = if val < 50.0 { Severity::High } else { Severity::Medium };
            push(
                &format!("res.{name}"),
                sev,
                "defences",
                format!("{name} Resistance is {:.0}% (cap 75%)", val),
                "Add elemental resistance on gear, runes, or passives.",
            );
        }
    }

    if out.chaos_resist < 0.0 {
        push(
            "res.Chaos",
            Severity::Medium,
            "defences",
            format!("Chaos Resistance is {:.0}%", out.chaos_resist),
            "Raise Chaos Resistance toward 0% or higher for endgame.",
        );
    }

    if is_attack && out.hit_chance < 95.0 {
        push(
            "offence.accuracy",
            Severity::High,
            "offence",
            format!("Attack hit chance is {:.1}%", out.hit_chance),
            "Add Accuracy Rating, Dexterity, or Resolute Technique.",
        );
    }

    findings.sort_by(|a, b| a.severity.cmp(&b.severity).then_with(|| a.area.cmp(&b.area)));
    let high = findings.iter().filter(|f| f.severity == Severity::High).count();
    let medium = findings.iter().filter(|f| f.severity == Severity::Medium).count();
    let low = findings.iter().filter(|f| f.severity == Severity::Low).count();
    SanityReport {
        findings,
        high,
        medium,
        low,
    }
}
