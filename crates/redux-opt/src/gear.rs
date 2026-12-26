use std::time::Instant;

use bumpalo::Bump;
use rayon::prelude::*;
use redux_calc::{calculate, CalcedBase};
use redux_mods::{Modifier, NoopBreakdown};
use rustc_hash::FxHashSet;
use serde::{Deserialize, Serialize};

use crate::score::{score_candidate, ScoreWeights};

#[derive(Clone, Debug)]
pub struct AffixCandidate {
    pub family: String,
    pub shared_families: Vec<String>,
    pub is_prefix: bool,
    pub line: String,
    pub mods: Vec<Modifier>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GearProposal {
    pub chosen_lines: Vec<String>,
    pub score_gain: f64,
    pub evaluated_candidates: usize,
    pub elapsed_ms: f64,
}

pub fn optimise_affixes_greedy(
    base: &CalcedBase,
    candidates: &[AffixCandidate],
    weights: ScoreWeights,
    max_prefixes: usize,
    max_suffixes: usize,
    chaos_target: f64,
) -> GearProposal {
    let t0 = Instant::now();
    let base_out = calculate(base, &[], &mut NoopBreakdown);
    let mut chosen_lines = Vec::new();
    let mut chosen_mods: Vec<Modifier> = Vec::new();
    let mut used_families: FxHashSet<String> = FxHashSet::default();
    let mut prefixes = 0usize;
    let mut suffixes = 0usize;
    let mut best_score = 0.0f64;
    let mut evaluated = 0usize;

    let steps = max_prefixes + max_suffixes;
    for _ in 0..steps {
        let eligible: Vec<&AffixCandidate> = candidates
            .iter()
            .filter(|c| {
                if c.is_prefix && prefixes >= max_prefixes {
                    return false;
                }
                if !c.is_prefix && suffixes >= max_suffixes {
                    return false;
                }
                if used_families.contains(&c.family) {
                    return false;
                }
                !c.shared_families.iter().any(|f| used_families.contains(f))
            })
            .collect();
        if eligible.is_empty() {
            break;
        }
        evaluated += eligible.len();

        let best = eligible
            .par_iter()
            .map_init(Bump::new, |arena, cand| {
                arena.reset();
                let mut combined =
                    bumpalo::collections::Vec::with_capacity_in(chosen_mods.len() + cand.mods.len(), arena);
                combined.extend_from_slice(&chosen_mods);
                combined.extend_from_slice(&cand.mods);
                let out = calculate(base, &combined, &mut NoopBreakdown);
                let sc = score_candidate(&base_out, &out, weights, chaos_target);
                (sc, *cand)
            })
            .reduce_with(|a, b| if a.0 >= b.0 { a } else { b });

        let Some((sc, winner)) = best else {
            break;
        };
        if sc <= best_score + 1e-9 {
            break;
        }
        best_score = sc;
        if winner.is_prefix {
            prefixes += 1;
        } else {
            suffixes += 1;
        }
        used_families.insert(winner.family.clone());
        for f in &winner.shared_families {
            used_families.insert(f.clone());
        }
        chosen_mods.extend_from_slice(&winner.mods);
        chosen_lines.push(winner.line.clone());
    }

    GearProposal {
        chosen_lines,
        score_gain: best_score,
        evaluated_candidates: evaluated,
        elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use redux_calc::SkillInput;
    use redux_core::parse_build_xml;
    use redux_mods::{ModParser, StatInterner};

    #[test]
    fn picks_best_affixes_respecting_slot_limits_and_shared_families() {
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);
        let build = parse_build_xml(r#"<PathOfBuilding2><Build level="85"/></PathOfBuilding2>"#).unwrap();
        let base = CalcedBase::compile(&build, None, &parser, interner.len(), (20, 20, 20), SkillInput::default());

        let mk = |fam: &str, shared: &[&str], pre: bool, line: &str| AffixCandidate {
            family: fam.into(),
            shared_families: shared.iter().map(|s| (*s).to_string()).collect(),
            is_prefix: pre,
            line: line.into(),
            mods: parser.parse_line(line, 500).mods.into_vec(),
        };
        let pool = vec![
            mk("Life", &[], true, "+100 to maximum Life"),
            mk("PhysFlat", &[], true, "Adds 20 to 40 Physical Damage to Attacks"),
            mk("FireRes", &[], false, "+45% to Fire Resistance"),
            mk("ColdRes", &[], false, "+45% to Cold Resistance"),
            mk("LightRes", &[], false, "+45% to Lightning Resistance"),
            mk("LightResAlt", &["LightRes"], false, "+15% to Lightning Resistance"),
        ];

        let prop = optimise_affixes_greedy(&base, &pool, ScoreWeights::BALANCED, 2, 3, 0.0);
        assert_eq!(prop.chosen_lines.len(), 5);
        assert!(prop.score_gain > 0.0);
        assert!(!prop.chosen_lines.iter().any(|l| l.contains("+15% to Lightning")));
    }
}
