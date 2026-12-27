use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rustc_hash::FxHashMap;

use crate::mod_cache::{LuaParser, LuaVal};

const JEWEL_FILES: [(&str, u32, u32); 6] = [
    ("GloriousVanity", 100, 8000),
    ("LethalPride", 10000, 18000),
    ("BrutalRestraint", 500, 8000),
    ("MilitantFaith", 2000, 10000),
    ("ElegantHubris", 100, 8000),
    ("HeroicTragedy", 100, 8000),
];
const ADDITION_COUNT: usize = 337;
const MIGHT_OF_THE_VAAL: usize = 76;
const LEGACY_OF_THE_VAAL: usize = 77;
const LAST_OFFENSIVE_ADDITION: usize = 21;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Conqueror {
    Vaal,
    Karui,
    Maraketh,
    Templar,
    Eternal,
    Kalguur,
}

const CONQUERORS: [(&str, Conqueror, &str); 24] = [
    ("xibaqua", Conqueror::Vaal, "vaal_keystone_1"),
    ("zerphi", Conqueror::Vaal, "vaal_keystone_2"),
    ("doryani", Conqueror::Vaal, "vaal_keystone_3"),
    ("ahuana", Conqueror::Vaal, "vaal_keystone_2_v2"),
    ("mazcotl", Conqueror::Vaal, "vaal_keystone_2_v2"),
    ("deshret", Conqueror::Maraketh, "maraketh_keystone_1"),
    ("asenath", Conqueror::Maraketh, "maraketh_keystone_2"),
    ("nasima", Conqueror::Maraketh, "maraketh_keystone_3"),
    ("balbala", Conqueror::Maraketh, "maraketh_keystone_1_v2"),
    ("cadiro", Conqueror::Eternal, "eternal_keystone_1"),
    ("victario", Conqueror::Eternal, "eternal_keystone_2"),
    ("chitus", Conqueror::Eternal, "eternal_keystone_3"),
    ("caspiro", Conqueror::Eternal, "eternal_keystone_3_v2"),
    ("kaom", Conqueror::Karui, "karui_keystone_1"),
    ("rakiata", Conqueror::Karui, "karui_keystone_2"),
    ("kiloava", Conqueror::Karui, "karui_keystone_3"),
    ("akoya", Conqueror::Karui, "karui_keystone_3_v2"),
    ("venarius", Conqueror::Templar, "templar_keystone_1"),
    ("dominus", Conqueror::Templar, "templar_keystone_2"),
    ("avarius", Conqueror::Templar, "templar_keystone_3"),
    ("maxarius", Conqueror::Templar, "templar_keystone_1_v2"),
    ("vorana", Conqueror::Kalguur, "kalguur_keystone_1"),
    ("uhtred", Conqueror::Kalguur, "kalguur_keystone_2"),
    ("medved", Conqueror::Kalguur, "kalguur_keystone_3"),
];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct TimelessJewel {
    pub conqueror: Conqueror,
    pub keystone: &'static str,
    pub seed: u32,
}

impl TimelessJewel {
    pub fn from_line(line: &str) -> Option<Self> {
        let line = line.trim().to_ascii_lowercase();
        let name = line.rsplit(' ').next()?;
        let &(_, conqueror, keystone) = CONQUERORS.iter().find(|(n, _, _)| *n == name)?;
        let seed = line.split_whitespace().find_map(|w| w.parse().ok())?;
        Some(Self { conqueror, keystone, seed })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ConqueredKind {
    Attribute,
    Small,
    Notable,
    Keystone,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ConqueredNode {
    pub replaces: bool,
    pub lines: Vec<String>,
}

#[derive(Clone, Debug, Default)]
struct LegionStat {
    index: usize,
    min: f64,
    max: f64,
    is_decimal: bool,
    key: String,
}

#[derive(Clone, Debug, Default)]
struct LegionPassive {
    id: String,
    name: String,
    lines: Vec<String>,
    stats: Vec<LegionStat>,
}

#[derive(Debug, Default)]
pub struct TimelessData {
    dirs: Vec<PathBuf>,
    additions: Vec<LegionPassive>,
    nodes: Vec<LegionPassive>,
    node_index: FxHashMap<u32, (usize, usize)>,
    vaal_offsets: Vec<usize>,
    notable_count: usize,
    global_ids: FxHashMap<(usize, usize), usize>,
    seeds: [OnceLock<Vec<u8>>; 6],
}

impl TimelessData {
    pub fn load(data_dir: &Path) -> Self {
        let dir = data_dir.join("TimelessJewelData");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let mut out = Self { dirs: vec![dir.clone()], ..Self::default() };
        if let Some(root) = data_dir.parent() {
            if let Some(name) = root.file_name().and_then(|n| n.to_str()) {
                out.dirs.push(root.with_file_name(format!("{name}-data")).join("Data/TimelessJewelData"));
            }
        }
        let passives = read("LegionPassives.lua");
        let table = passives.find("return").and_then(|at| LuaParser::new(&passives.as_bytes()[at + 6..]).parse_val());
        if let Some(LuaVal::Table(sections)) = table {
            for (key, section) in sections {
                let entries = passives_in(section);
                match key.as_deref() {
                    Some("additions") => out.additions = entries,
                    Some("nodes") => out.nodes = entries,
                    _ => {}
                }
            }
        }
        out.read_node_index(&read("NodeIndexMapping.lua"));
        out
    }

    fn read_node_index(&mut self, src: &str) {
        let mut sizes: Vec<(usize, usize)> = Vec::new();
        for line in src.lines() {
            let Some((left, right)) = line.split_once(" = ") else {
                continue;
            };
            let keys: Vec<&str> = left.split('[').skip(1).map(|k| k.trim_end_matches(']').trim_matches('"')).collect();
            match keys[..] {
                ["sizeNotable"] => self.notable_count = right.trim().parse().unwrap_or(0),
                ["localIdToGlobalId", jewel, local] => {
                    if let (Ok(jewel), Ok(local), Ok(global)) = (jewel.parse(), local.parse(), right.trim().parse()) {
                        self.global_ids.insert((jewel, local), global);
                    }
                }
                [node] => {
                    let field = |name: &str| -> Option<usize> {
                        let rest = right.split_once(name)?.1;
                        rest.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty())?.parse().ok()
                    };
                    if let (Ok(node), Some(index), Some(size)) = (node.parse(), field("index"), field("size")) {
                        self.node_index.insert(node, (index, size));
                        sizes.push((index, size));
                    }
                }
                _ => {}
            }
        }
        sizes.sort_unstable();
        let mut offset = 0;
        for (_, size) in sizes {
            self.vaal_offsets.push(offset);
            offset += size;
        }
    }

    pub fn keystone_lines(&self, name: &str) -> Option<&[String]> {
        self.nodes
            .iter()
            .find(|n| n.id.contains("_keystone_") && n.name.eq_ignore_ascii_case(name.trim()))
            .map(|n| n.lines.as_slice())
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn seed_table(&self, jewel: usize) -> &[u8] {
        self.seeds[jewel].get_or_init(|| {
            let name = JEWEL_FILES[jewel].0;
            for dir in &self.dirs {
                let mut packed = std::fs::read(dir.join(format!("{name}.zip"))).unwrap_or_default();
                if packed.is_empty() {
                    let parts = (0..).map_while(|n| std::fs::read(dir.join(format!("{name}.zip.part{n}"))).ok());
                    packed = parts.flatten().collect();
                }
                let mut table = Vec::new();
                if !packed.is_empty() && flate2::read::ZlibDecoder::new(&packed[..]).read_to_end(&mut table).is_ok() {
                    return table;
                }
            }
            Vec::new()
        })
    }

    fn seed_bytes(&self, jewel: TimelessJewel, node: u32) -> Option<Vec<usize>> {
        let kind = jewel.conqueror as usize;
        let (_, min, max) = JEWEL_FILES[kind];
        let seed = if jewel.conqueror == Conqueror::Eternal { jewel.seed / 20 } else { jewel.seed };
        if !(min..=max).contains(&seed) {
            return None;
        }
        let offset = (seed - min) as usize;
        let seed_count = (max - min) as usize + 1;
        let &(index, _) = self.node_index.get(&node)?;
        let table = self.seed_table(kind);
        let global = |local: usize| self.global_ids.get(&(kind + 1, local)).copied().unwrap_or(local);
        if jewel.conqueror != Conqueror::Vaal {
            return (index <= self.notable_count)
                .then(|| table.get(index * seed_count + offset))
                .flatten()
                .map(|&id| vec![global(usize::from(id))]);
        }
        let sizes = table.get(index * seed_count..index * seed_count + offset + 1)?;
        let (&len, before) = sizes.split_last()?;
        let start = self.vaal_offsets.len() * seed_count
            + self.vaal_offsets.get(index)?
            + before.iter().map(|&n| usize::from(n)).sum::<usize>();
        let mut row: Vec<usize> = table.get(start..start + usize::from(len))?.iter().map(|&b| usize::from(b)).collect();
        let ids = match row.len() {
            2 | 3 => 1,
            n => n / 2,
        };
        for id in &mut row[..ids] {
            *id = global(*id);
        }
        Some(row)
    }

    fn replacement(&self, global_id: usize) -> Option<&LegionPassive> {
        self.nodes.get(global_id.checked_sub(ADDITION_COUNT)?)
    }

    pub fn conquer(&self, jewel: TimelessJewel, node: u32, kind: ConqueredKind) -> Option<ConqueredNode> {
        let added = |line: &str| Some(ConqueredNode { replaces: false, lines: vec![line.to_string()] });
        let replaced = |lines: Vec<String>| Some(ConqueredNode { replaces: true, lines });
        let is_attribute = kind == ConqueredKind::Attribute;
        match (kind, jewel.conqueror) {
            (ConqueredKind::Keystone, _) => {
                let keystone = self.nodes.iter().find(|n| n.id == jewel.keystone)?;
                replaced(keystone.lines.clone())
            }
            (ConqueredKind::Notable, Conqueror::Vaal) => self.vaal_notable(&self.seed_bytes(jewel, node)?),
            (ConqueredKind::Notable, _) => {
                let id = *self.seed_bytes(jewel, node)?.first()?;
                if id >= ADDITION_COUNT {
                    replaced(self.replacement(id)?.lines.clone())
                } else {
                    Some(ConqueredNode { replaces: false, lines: self.additions.get(id)?.lines.clone() })
                }
            }
            (_, Conqueror::Vaal) => {
                let row = self.seed_bytes(jewel, node)?;
                let roll = *row.get(1)? as f64;
                replaced(self.replacement(row[0])?.with_rolls(|_| Some(roll)))
            }
            (_, Conqueror::Karui) => added(if is_attribute { "+2 to Strength" } else { "+4 to Strength" }),
            (_, Conqueror::Maraketh) => added(if is_attribute { "+2 to Dexterity" } else { "+4 to Dexterity" }),
            (_, Conqueror::Kalguur) => added(if is_attribute { "1% increased Ward" } else { "2% increased Ward" }),
            (_, Conqueror::Templar) if is_attribute => replaced(vec!["+10 to Devotion".to_string()]),
            (_, Conqueror::Templar) => added("+5 to Devotion"),
            (_, Conqueror::Eternal) => replaced(Vec::new()),
        }
    }

    fn vaal_notable(&self, row: &[usize]) -> Option<ConqueredNode> {
        if matches!(row.len(), 2 | 3) {
            let lines = self.replacement(row[0])?.with_rolls(|stat| row.get(stat.index).map(|&v| v as f64));
            return Some(ConqueredNode { replaces: true, lines });
        }
        if !matches!(row.len(), 6 | 8) {
            return None;
        }
        let (ids, rolls) = row.split_at(row.len() / 2);
        let offensive = ids.iter().filter(|&&id| id <= LAST_OFFENSIVE_ADDITION).count();
        let base = if offensive * 2 >= ids.len() { MIGHT_OF_THE_VAAL } else { LEGACY_OF_THE_VAAL };
        let mut lines = self.nodes.get(base)?.lines.clone();
        let mut totals: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
        for (&id, &roll) in ids.iter().zip(rolls) {
            *totals.entry(id).or_default() += roll;
        }
        for (id, total) in totals {
            lines.extend(self.additions.get(id)?.with_rolls(|_| Some(total as f64)));
        }
        Some(ConqueredNode { replaces: true, lines })
    }
}

impl LegionPassive {
    fn with_rolls(&self, roll: impl Fn(&LegionStat) -> Option<f64>) -> Vec<String> {
        let mut lines = self.lines.clone();
        for stat in &self.stats {
            let Some(mut value) = roll(stat) else {
                continue;
            };
            if stat.is_decimal {
                if stat.key.contains("per_minute") {
                    value = (value / 6.0).round() / 10.0;
                } else if stat.key.contains("permyriad") {
                    value /= 100.0;
                } else if stat.key.contains("_ms") {
                    value /= 1000.0;
                }
            }
            let shown = if stat.min == stat.max {
                if stat.min == value {
                    continue;
                }
                stat.min.to_string()
            } else {
                format!("({}-{})", stat.min, stat.max)
            };
            for line in &mut lines {
                *line = line.replace(&shown, &value.to_string());
            }
        }
        lines
    }
}

fn passives_in(section: LuaVal) -> Vec<LegionPassive> {
    let LuaVal::Table(entries) = section else {
        return Vec::new();
    };
    entries
        .into_iter()
        .map(|(_, entry)| {
            let mut passive = LegionPassive::default();
            let LuaVal::Table(fields) = entry else {
                return passive;
            };
            for (key, value) in fields {
                match (key.as_deref(), value) {
                    (Some("id"), LuaVal::Str(id)) => passive.id = id,
                    (Some("dn"), LuaVal::Str(name)) => passive.name = name,
                    (Some("sd"), LuaVal::Table(lines)) => {
                        passive.lines = lines
                            .into_iter()
                            .filter_map(|(_, line)| if let LuaVal::Str(line) = line { Some(line) } else { None })
                            .flat_map(|text| text.lines().map(str::to_string).collect::<Vec<_>>())
                            .collect();
                    }
                    (Some("stats"), LuaVal::Table(stats)) => {
                        passive.stats = stats.into_iter().filter_map(|(key, stat)| legion_stat(key?, stat)).collect();
                    }
                    _ => {}
                }
            }
            passive
        })
        .collect()
}

fn legion_stat(key: String, stat: LuaVal) -> Option<LegionStat> {
    let LuaVal::Table(fields) = stat else {
        return None;
    };
    let mut out = LegionStat { key, ..LegionStat::default() };
    for (name, value) in fields {
        match (name.as_deref(), value) {
            (Some("index"), LuaVal::Num(n)) => out.index = n as usize,
            (Some("min"), LuaVal::Num(n)) => out.min = n,
            (Some("max"), LuaVal::Num(n)) => out.max = n,
            (Some("fmt"), LuaVal::Str(fmt)) => out.is_decimal = fmt == "g",
            _ => {}
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_seed_and_conqueror_from_a_jewel_line() {
        let jewel = TimelessJewel::from_line("Commanded leadership over 14500 warriors under Rakiata").unwrap();
        assert_eq!(
            jewel,
            TimelessJewel { conqueror: Conqueror::Karui, keystone: "karui_keystone_2", seed: 14500 }
        );
        assert_eq!(TimelessJewel::from_line("Passives in radius are Conquered by the Karui"), None);
    }

    #[test]
    fn karui_jewels_add_strength_without_seed_data() {
        let jewel = TimelessJewel { conqueror: Conqueror::Karui, keystone: "karui_keystone_2", seed: 14500 };
        let small = TimelessData::default().conquer(jewel, 1, ConqueredKind::Small).unwrap();
        assert!(!small.replaces);
        assert_eq!(small.lines, ["+4 to Strength"]);
    }
}
