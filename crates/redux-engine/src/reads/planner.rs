use std::collections::BTreeSet;

use redux_core::Result;
use serde_json::{json, Value};

use super::loadouts::{bare, Loadouts};
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("planner_variants", planner_variants)];

#[derive(Clone, Debug)]
struct Named {
    id: u32,
    title: String,
    version: Option<String>,
}

impl Named {
    fn reference(&self) -> Value {
        json!({ "id": self.id, "title": self.title })
    }
}

fn words(title: &str) -> BTreeSet<String> {
    let own = bare(title).to_lowercase().replace("levell", "level");
    own.split(|letter: char| !letter.is_ascii_alphanumeric()).filter(|word| !word.is_empty()).map(str::to_string).collect()
}

/// The only set, the one with the same name, or the one that shares the most words with no equal.
fn closest<'s>(title: &str, list: &'s [Named]) -> Option<&'s Named> {
    if let [only] = list {
        return Some(only);
    }
    let wanted = bare(title).to_lowercase();
    if let Some(own) = list.iter().find(|own| bare(&own.title).to_lowercase() == wanted) {
        return Some(own);
    }
    let wanted = words(title);
    let scores: Vec<usize> = list.iter().map(|own| words(&own.title).intersection(&wanted).count()).collect();
    let best = scores.iter().copied().max().filter(|&best| best > 0)?;
    let mut leading = list.iter().zip(&scores).filter(|(_, score)| **score == best);
    leading.next().filter(|_| leading.next().is_none()).map(|(own, _)| own)
}

fn with_id(list: &[Named], id: u32) -> Option<&Named> {
    list.iter().find(|own| own.id == id)
}

/// Which tree, items and skills go together in an export: the loadouts, or what the titles suggest.
fn suggest(loadouts: &Loadouts, sets: &[Vec<Named>; 3], open: [u32; 3]) -> Vec<Value> {
    let opened = [0, 1, 2].map(|kind| with_id(&sets[kind], open[kind]).or(sets[kind].first()));
    let row = |name: &str, own: [Option<&Named>; 3]| {
        let own = own.map(|own| own.map(Named::reference));
        json!({ "name": bare(name), "tree": own[0], "items": own[1], "skills": own[2] })
    };
    let mut rows = Vec::new();
    for name in loadouts.names() {
        let linked = loadouts.named(&name);
        let pick = |kind: usize| linked[kind].and_then(|id| with_id(&sets[kind], id)).or_else(|| closest(&name, &sets[kind]));
        let Some(tree) = pick(0) else { continue };
        let label = tree.version.as_ref().map(|version| format!("[{version}] "));
        let shown = label.as_deref().and_then(|label| name.strip_prefix(label)).unwrap_or(&name);
        rows.push(row(shown, [Some(tree), pick(1).or(opened[1]), pick(2).or(opened[2])]));
    }
    if rows.len() >= 2 {
        return rows;
    }
    let current: Vec<Named> = sets[0].iter().filter(|own| own.version.is_none()).cloned().collect();
    let trees = if current.is_empty() { &sets[0] } else { &current };
    let lists = [trees, &sets[1], &sets[2]];
    let mut driver = 0;
    for kind in [0, 2, 1] {
        if lists[kind].len() > lists[driver].len() {
            driver = kind;
        }
    }
    if lists[driver].len() < 2 {
        return opened[0].map(|tree| row(&tree.title, opened)).into_iter().collect();
    }
    let of_driver = |(place, own): (usize, &Named)| {
        let picked = [0, 1, 2].map(|kind| {
            if kind == driver {
                return with_id(lists[kind], own.id);
            }
            let beside = lists[kind].get(place).filter(|_| lists[kind].len() == lists[driver].len());
            closest(&own.title, lists[kind]).or(beside).or(opened[kind])
        });
        row(&own.title, picked)
    };
    lists[driver].iter().enumerate().map(of_driver).collect()
}

fn planner_variants(read: &Read) -> Result<Value> {
    let build = read.build;
    let loadouts = Loadouts::new(read);
    let sets = loadouts.sets().map(|list| list.into_iter().map(|(id, title, version)| Named { id, title, version }).collect::<Vec<_>>());
    let mut skills = Vec::new();
    for (own, set) in sets[2].iter().zip(&build.skill_sets) {
        let mut unknown: Vec<&str> = Vec::new();
        for group in set.groups.iter().filter(|group| group.enabled) {
            if group.source.as_deref().is_some_and(|from| !from.starts_with("Tree:") && !from.starts_with("Item:") && from != "Default Attack") {
                continue;
            }
            for (place, gem) in group.gems.iter().filter(|gem| !gem.imbued).enumerate().filter(|(_, gem)| gem.enabled && !gem.name_spec.is_empty()) {
                if read.socketed(group, place, gem)?.listed.is_none() && !unknown.contains(&gem.name_spec.as_str()) {
                    unknown.push(&gem.name_spec);
                }
            }
        }
        skills.push(json!({ "id": own.id, "title": own.title, "unknownGems": unknown }));
    }
    let trees = sets[0].iter().map(|own| {
        let mut row = json!({ "id": own.id, "title": own.title, "path": read.has_steps(own.id as usize) });
        if let Some(version) = &own.version {
            row["version"] = json!(version);
        }
        row
    });
    let open = [build.active_spec as u32, build.active_item_set, build.active_skill_set];
    Ok(json!({
        "trees": trees.collect::<Vec<_>>(),
        "itemSets": sets[1].iter().map(Named::reference).collect::<Vec<_>>(),
        "skillSets": skills,
        "rows": suggest(&loadouts, &sets, open),
        "open": { "tree": open[0], "items": open[1], "skills": open[2] },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_closest_set_shares_the_most_words() {
        let list = ["Levelling act 1", "Maps {1}", "Boss maps"].map(|title| Named { id: 1, title: title.into(), version: None });
        assert_eq!(closest("maps", &list).unwrap().title, "Maps {1}");
        assert_eq!(closest("Leveling", &list).unwrap().title, "Levelling act 1");
        assert!(closest("Hideout", &list).is_none());
        assert!(closest("act maps", &list).is_none());
        assert_eq!(closest("Hideout", &list[..1]).unwrap().title, "Levelling act 1");
    }
}
