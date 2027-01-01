use crate::data::{Affix, ItemData};
use crate::item::Item;

/// A cluster jewel with the fewest passives its size takes, so each notable is as cheap as it gets.
#[derive(Clone, Copy, Debug)]
pub struct ClusterKind {
    pub base: &'static str,
    pub size: u8,
    pub notables: usize,
    passives: u8,
    sockets: Option<&'static str>,
}

pub const CLUSTER_KINDS: [ClusterKind; 3] = [
    ClusterKind { base: "Large Cluster Jewel", size: 2, notables: 3, passives: 8, sockets: Some("2 Added Passive Skills are Jewel Sockets") },
    ClusterKind { base: "Medium Cluster Jewel", size: 1, notables: 2, passives: 4, sockets: Some("1 Added Passive Skill is a Jewel Socket") },
    ClusterKind { base: "Small Cluster Jewel", size: 0, notables: 1, passives: 2, sockets: None },
];

const MOST_PREFIXES: usize = 2;

pub struct ClusterEnchant {
    pub id: String,
    pub name: String,
    pub lines: Vec<String>,
    tag: String,
}

impl ClusterKind {
    pub fn enchants(&self, data: &ItemData) -> Vec<ClusterEnchant> {
        let skills = data.rest.get("clusterJewels").get("jewels").get(self.base).get("skills");
        let text = |own: &crate::val::Val, key: &str| own.get(key).as_str().unwrap_or_default().to_string();
        let own = skills.entries().map(|(id, skill)| ClusterEnchant { id: id.to_string(), name: text(skill, "name"), lines: skill.get("enchant").strings(), tag: text(skill, "tag") });
        let mut out: Vec<_> = own.filter(|own| !own.tag.starts_with("old_do_not_use")).collect();
        out.sort_by(|a, b| a.id.cmp(&b.id));
        out
    }

    pub fn text(&self, enchant: &ClusterEnchant, notables: &[&str]) -> String {
        let added = std::iter::once(format!("Adds {} Passive Skills", self.passives)).chain(self.sockets.map(str::to_string)).chain(enchant.lines.iter().cloned());
        let added: Vec<String> = added.map(|line| format!("{{crafted}}{line}")).collect();
        let mut out: Vec<String> = ["Rarity: RARE", "Suggested Cluster", self.base, "Item Level: 84"].map(str::to_string).into();
        out.push(format!("Implicits: {}", added.len()));
        out.extend(added);
        out.extend(notables.iter().map(|name| format!("1 Added Passive Skill is {name}")));
        out.join("\n")
    }

    /// The best notables this enchant can roll together, by index, with the sum of their worth.
    pub fn choose(&self, data: &ItemData, enchant: &ClusterEnchant, notables: &[ClusterNotable], worth: &[f64]) -> (Vec<usize>, f64) {
        let item = Item::from_raw(data, &self.text(enchant, &[]));
        let mut open: Vec<usize> = (0..notables.len()).filter(|at| worth[*at] > 0.0 && item.can_have(data, notables[*at].affix, &[&enchant.tag])).collect();
        open.sort_by(|a, b| worth[*b].total_cmp(&worth[*a]));
        let (mut chosen, mut tags, mut prefixes, mut total) = (Vec::new(), vec![enchant.tag.clone()], 0, 0.0);
        for at in open {
            let own = notables[at].affix;
            let names: Vec<&str> = tags.iter().map(String::as_str).collect();
            if chosen.len() >= self.notables || own.is("Prefix") && prefixes >= MOST_PREFIXES || !item.can_have(data, own, &names) {
                continue;
            }
            chosen.push(at);
            prefixes += usize::from(own.is("Prefix"));
            total += worth[at];
            tags.extend(own.raw.get("tags").strings());
        }
        (chosen, total)
    }

    pub fn can_roll(&self, data: &ItemData, enchants: &[ClusterEnchant], notable: &ClusterNotable) -> bool {
        enchants.first().is_some_and(|first| {
            let item = Item::from_raw(data, &self.text(first, &[]));
            enchants.iter().any(|own| item.can_have(data, notable.affix, &[&own.tag]))
        })
    }
}

pub struct ClusterNotable<'a> {
    pub name: &'a str,
    affix: &'a Affix,
}

pub fn cluster_notables(data: &ItemData) -> Vec<ClusterNotable<'_>> {
    let pool = data.pool("JewelCluster").into_iter().flat_map(|pool| pool.values());
    let named = pool.filter_map(|affix| Some(ClusterNotable { name: affix.lines.first()?.strip_prefix("1 Added Passive Skill is ")?, affix }));
    let mut out: Vec<_> = named.collect();
    out.sort_by(|a, b| a.name.cmp(b.name));
    out
}
