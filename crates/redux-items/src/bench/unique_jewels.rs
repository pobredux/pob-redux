//! Which unique jewels a build can weigh up, and how the ones with choices are filled.

use std::collections::{BTreeMap, BTreeSet};

use super::variants::Pick;
use crate::data::ItemData;
use crate::item::Item;

/// What decides whether a choice of a jewel can matter to a build. Names and lines are in lower case.
#[derive(Clone, Debug, Default)]
pub struct JewelNeeds {
    pub skills: BTreeSet<String>,
    pub allocated: BTreeSet<String>,
    pub dead_pools: Vec<&'static str>,
    pub passive_lines: BTreeMap<String, String>,
    pub has_corrupted_magic_jewel: bool,
}

#[derive(Clone, Copy, Debug)]
struct Kind {
    name: &'static str,
    most: usize,
    /// Filled even when every option costs something.
    is_required: bool,
}

const ANY: Kind = Kind { name: "any", most: usize::MAX, is_required: false };
const LIVING_WORDS: [&str; 7] = ["full life", "minion", "allies", " ally", "before life", "energy shield", "mana"];
const TREE_WORDS: [&str; 3] = ["can be allocated without being connected", "sinister jewel socket", "can allocate passive skills from"];
const CORRUPTED_MAGIC: &str = "containing corrupted magic jewels";

/// A unique jewel that can be scored, with the choices worth a try.
#[derive(Clone, Debug)]
pub struct UniqueJewel {
    pub name: String,
    pub item: Item,
    pub options: Vec<u32>,
    pub has_radius: bool,
}

/// A unique jewel that no number describes.
#[derive(Clone, Debug)]
pub struct Unscored {
    pub name: String,
    pub reason: String,
    pub mods: Vec<String>,
}

fn names_dead_pool(text: &str, pool: &str) -> bool {
    !(pool == "life" && LIVING_WORDS.iter().any(|word| text.contains(word))) && text.contains(pool)
}

impl Item {
    fn lines_of_variant(&self, variant: u32) -> impl Iterator<Item = &str> {
        let own = self.explicit_lines.iter().filter(move |line| line.variants.as_ref().is_some_and(|ids| ids.contains(&variant)));
        own.filter(|line| line.versions.as_ref().is_none_or(|ids| self.selected_version.is_some_and(|version| ids.contains(&version)))).map(|line| line.line.as_str())
    }

    fn says(&self, words: &str) -> bool {
        self.explicit_lines.iter().any(|line| line.line.to_ascii_lowercase().contains(words))
    }
}

impl UniqueJewel {
    /// `skipped` counts the lines that name a pool the build does not have.
    pub fn new(data: &ItemData, listed: &Item, range: f64, needs: &JewelNeeds, skipped: &mut usize) -> Result<Self, Unscored> {
        let mut item = Item::from_raw(data, &listed.text(data));
        for line in &mut item.explicit_lines {
            line.range = Some(range);
        }
        item.reread(data);
        let poe2 = data.is_poe2();
        let name = listed.name.clone();
        let refuse = |reason: String| {
            let mods = item.active_lines(poe2, &item.explicit_lines).into_iter().map(str::to_string).collect();
            Unscored { name: name.clone(), reason, mods }
        };
        if item.base_name.as_deref() == Some("Timeless Jewel") || item.says("conquered by the") {
            let reason = if poe2 {
                "a Timeless Jewel changes the passives in its radius by seed; PoB needs the exact seed and socket, and a seed search is not available here"
            } else {
                "a Timeless Jewel changes the passives in its radius by seed; search_timeless_seeds finds seeds for one socket"
            };
            return Err(refuse(reason.into()));
        }
        if TREE_WORDS.iter().any(|words| item.says(words)) || item.says("can allocate passives from") {
            return Err(refuse("changes what the tree can allocate rather than a stat; plan the tree around it, PoB's numbers do not capture it".into()));
        }
        if item.active_lines(poe2, &item.explicit_lines).iter().any(|line| line.to_ascii_lowercase().contains(CORRUPTED_MAGIC)) && !needs.has_corrupted_magic_jewel {
            return Err(refuse("multiplies corrupted magic jewels and none is socketed".into()));
        }
        if !poe2 && item.says("per buff on you") {
            return Err(refuse("counts the buffs on you, which the engine does not count yet".into()));
        }
        let options = if item.variant_slots().is_empty() { Vec::new() } else { item.options_for(needs, skipped) };
        if options.is_empty() && !item.variant_slots().is_empty() {
            let count = item.variants.as_ref().map_or(0, Vec::len);
            return Err(refuse(format!("none of its {count} variants applies to this build (its skills or unallocated notables)")));
        }
        let has_radius = item.jewel_radius_index.is_some();
        Ok(Self { name, item, options, has_radius })
    }

    /// How many choices the jewel holds at once.
    pub fn places(&self) -> usize {
        self.item.variant_slots().len()
    }

    pub fn fills_every_place(&self) -> bool {
        self.item.has_groups()
    }

    /// The jewel with these choices and no others.
    pub fn with(&self, data: &ItemData, picks: &[u32]) -> Option<Item> {
        let mut item = self.item.clone();
        if !item.set_picks(data.is_poe2(), picks) {
            return None;
        }
        item.reread(data);
        if item.has_groups() {
            item.group_selections.retain(|_, own| picks.contains(own));
        }
        Some(item)
    }

    pub fn option_names(&self, picks: &[u32]) -> Vec<&str> {
        let all = self.item.variants.as_deref().unwrap_or(&[]);
        picks.iter().filter_map(|own| all.get((*own as usize).checked_sub(1)?)).map(String::as_str).collect()
    }

    fn kind(&self, option: u32) -> Kind {
        let name = self.option_names(&[option]).first().copied().unwrap_or("");
        match self.item.title.as_deref() {
            Some("Flesh Crucible") if !name.starts_with('(') => Kind { name: "keystone", most: 1, is_required: false },
            Some("Flesh Crucible") => Kind { name: "price", most: 1, is_required: true },
            Some("Heart of the Well") if name.starts_with("Prefix ") => Kind { name: "prefix", most: 2, is_required: false },
            Some("Heart of the Well") if name.starts_with("Suffix ") => Kind { name: "suffix", most: 2, is_required: false },
            Some("Heart of the Well") => Kind { name: "other", ..ANY },
            _ => ANY,
        }
    }

    pub fn is_same_kind(&self, a: u32, b: u32) -> bool {
        self.kind(a).name == self.kind(b).name
    }

    pub fn is_required(&self, option: u32) -> bool {
        self.kind(option).is_required
    }

    /// Whether there is room for one more choice beside the chosen ones.
    pub fn allows(&self, chosen: &[u32], option: u32) -> bool {
        let kind = self.kind(option);
        !chosen.contains(&option) && chosen.iter().filter(|own| self.kind(**own).name == kind.name).count() < kind.most
    }

    /// Whether a required choice is still open.
    pub fn owes(&self, chosen: &[u32]) -> bool {
        self.item.title.as_deref() == Some("Flesh Crucible") && !chosen.iter().any(|own| self.is_required(*own))
    }
}

impl Item {
    /// An old version is not what drops, and a line for a skill or pool the build lacks changes nothing.
    fn options_for(&self, needs: &JewelNeeds, skipped: &mut usize) -> Vec<u32> {
        let names = self.variants.as_deref().unwrap_or(&[]);
        let has_current = names.iter().any(|name| name == "Current");
        let groups: Vec<u32> = self.variant_slots().iter().filter_map(|slot| if let Pick::Group(group) = slot.pick { Some(group) } else { None }).collect();
        let offered: BTreeSet<u32> = groups.iter().flat_map(|group| self.group_options(*group, false)).collect();
        let mut out = Vec::new();
        for (option, name) in (1u32..).zip(names) {
            let mut keep = !(has_current && name.starts_with("Pre ")) && (!self.has_groups() || offered.contains(&option));
            for line in self.lines_of_variant(option) {
                let skill = line.split_once("to Level of all ").and_then(|(_, rest)| rest.strip_suffix(" Skills"));
                keep &= skill.is_none_or(|skill| needs.skills.contains(&skill.to_lowercase()));
                let notable = line.strip_prefix("Allocates ").map(str::to_lowercase);
                keep &= !notable.as_ref().is_some_and(|name| needs.allocated.contains(name));
                let text = notable.and_then(|name| needs.passive_lines.get(&name).cloned()).unwrap_or_else(|| line.to_lowercase());
                if needs.dead_pools.iter().any(|pool| names_dead_pool(&text, pool)) {
                    keep = false;
                    *skipped += 1;
                }
            }
            if keep {
                out.push(option);
            }
        }
        out
    }

    /// The item as a text with only the lines it has now, for a reader that knows no choices.
    pub fn settled_text(&self, data: &ItemData) -> String {
        let poe2 = data.is_poe2();
        let mut own = self.clone();
        for list in [&mut own.implicit_lines, &mut own.explicit_lines, &mut own.enchant_lines] {
            let lines = std::mem::take(list);
            let kept = lines.into_iter().flat_map(|line| std::iter::repeat_n(line.clone(), self.line_count(poe2, &line)));
            *list = kept.map(|mut line| { (line.variants, line.versions, line.groups, line.bases) = (None, None, None, None); line }).collect();
        }
        own.variants = None;
        own.versions = None;
        own.base_list = None;
        own.base_lines.clear();
        own.text(data)
    }

    pub fn shown_lines(&self, data: &ItemData) -> Vec<&str> {
        self.active_lines(data.is_poe2(), &self.explicit_lines)
    }
}

/// The unique jewels whose name holds one of the words, or all of them.
pub fn unique_jewels<'a>(data: &'a ItemData, words: &[String]) -> Vec<&'a Item> {
    let named = |item: &&Item| words.is_empty() || words.iter().any(|word| item.name.to_ascii_lowercase().contains(word));
    data.uniques().values().filter(|item| item.kind.as_deref() == Some("Jewel")).filter(named).collect()
}
