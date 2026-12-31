use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::mod_cache::{LuaParser, LuaVal};
use crate::timeless_search::SeedPart;

pub(crate) const JEWEL_FILES: [(&str, u32, u32); 6] = [
    ("GloriousVanity", 100, 8000),
    ("LethalPride", 10000, 18000),
    ("BrutalRestraint", 500, 8000),
    ("MilitantFaith", 2000, 10000),
    ("ElegantHubris", 100, 8000),
    ("HeroicTragedy", 100, 8000),
];
const ABYSS_LORDS: [(&str, &str); 5] = [
    ("tecrod", "AbyssTecrod"),
    ("ulaman", "AbyssUlaman"),
    ("kurgal", "AbyssKurgal"),
    ("amanamu", "AbyssAmanamu"),
    ("zorath", "AbyssZorath"),
];
pub(crate) const FIRST_ABYSS_TYPE: usize = 7;
pub(crate) const ADDITION_COUNT: usize = 337;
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
pub struct AbyssJewel {
    lord: usize,
    seed: u32,
}

impl AbyssJewel {
    pub fn from_line(line: &str) -> Option<Self> {
        let line = line.trim().to_ascii_lowercase();
        let name = line.rsplit(' ').next()?;
        let lord = ABYSS_LORDS.iter().position(|(n, _)| *n == name)?;
        let seed = line.split_whitespace().find_map(|w| w.parse().ok())?;
        Some(Self { lord, seed })
    }

    pub fn follows_path(self) -> bool {
        ABYSS_LORDS[self.lord].0 == "zorath"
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
    /// The id of the passive this one becomes.
    pub becomes: Option<String>,
    /// How many of the lines that passive has itself. The others are added to it.
    pub own_lines: usize,
}

impl ConqueredNode {
    fn into_passive(passive: &LegionPassive, lines: Vec<String>) -> Self {
        Self { replaces: true, becomes: Some(passive.id.clone()), own_lines: lines.len(), lines }
    }

    fn with_added(lines: Vec<String>) -> Self {
        Self { lines, ..Self::default() }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LegionStat {
    pub index: usize,
    pub order: usize,
    pub min: f64,
    pub max: f64,
    pub is_decimal: bool,
    pub key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LegionPassive {
    pub id: String,
    pub name: String,
    pub lines: Vec<String>,
    pub stats: Vec<LegionStat>,
}

/// The passives that timeless jewels put on the tree, in the order the seed archives count them.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TimelessPassives {
    pub additions: Vec<LegionPassive>,
    pub nodes: Vec<LegionPassive>,
}

/// Where each passive and each jewel's own numbering sits in the seed archives.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SeedIndex {
    pub notable_count: usize,
    pub nodes: std::collections::BTreeMap<u32, (usize, usize)>,
    pub shared_ids: Vec<(usize, usize, usize)>,
    /// What the Abyss notables are called, by their first stat. The game only numbers them.
    pub abyss_names: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Default)]
pub struct TimelessData {
    pub seeded: crate::SeededConquest,
    dirs: Vec<PathBuf>,
    pub(crate) passives: TimelessPassives,
    keystones: FxHashMap<String, usize>,
    pub(crate) seed_index: SeedIndex,
    pub(crate) vaal_offsets: Vec<usize>,
    pub(crate) global_ids: FxHashMap<(usize, usize), usize>,
    seeds: [OnceLock<Vec<u8>>; 6],
    pub(crate) abyss: [RwLock<Option<Arc<AbyssTable>>>; 5],
    missing: AtomicU32,
}

#[derive(Debug)]
pub(crate) struct AbyssTable {
    pub(crate) bytes: Vec<u8>,
    pub(crate) seeds: std::ops::RangeInclusive<usize>,
    pub(crate) seed_step: usize,
    pub(crate) blocks: FxHashMap<u32, usize>,
    pub(crate) ascendancies: Vec<(String, usize)>,
}

pub(crate) type SkipRecord = fn(&[u8], usize) -> Option<usize>;

pub(crate) fn read_u16(bytes: &[u8], at: usize) -> Option<usize> {
    Some(usize::from(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?)))
}

pub(crate) fn skip_modification(bytes: &[u8], at: usize) -> Option<usize> {
    (0..*bytes.get(at)?).try_fold(at + 1, |at, _| Some(at + 3 + usize::from(*bytes.get(at + 2)?) * 2))
}

pub(crate) fn skip_socket_record(bytes: &[u8], at: usize) -> Option<usize> {
    (0..*bytes.get(at)?).try_fold(at + 1, |at, _| skip_modification(bytes, at + 2))
}

pub(crate) fn skip_ascendancy_record(bytes: &[u8], at: usize) -> Option<usize> {
    Some(at + 1 + usize::from(*bytes.get(at)?) * 2)
}

impl AbyssTable {
    fn parse(bytes: Vec<u8>) -> Option<Self> {
        let u16_at = |at: usize| read_u16(&bytes, at);
        let (first, last, seed_step) = (u16_at(6)?, u16_at(8)?, u16_at(10)?);
        let seed_count = last.checked_sub(first)?.checked_div(seed_step)? + 1;
        let skip_seeds = |at: usize, skip: SkipRecord| (0..seed_count).try_fold(at, |at, _| skip(&bytes, at));
        let by_node = bytes.starts_with(b"ABYN");
        let (key_count, mut at) =
            if by_node { (u16_at(12)?, 14) } else { (usize::from(*bytes.get(12)?), 14) };
        let keys: Vec<usize> = (0..key_count).map(|n| u16_at(at + n * 2)).collect::<Option<_>>()?;
        at += key_count * 2;
        let mut blocks = FxHashMap::default();
        for key in keys {
            blocks.insert(key as u32, at);
            at = skip_seeds(at, if by_node { skip_modification } else { skip_socket_record })?;
        }
        let mut ascendancies = Vec::new();
        if by_node {
            let count = u16_at(at + 4)?;
            at += 6;
            for _ in 0..count {
                let end = at + 1 + usize::from(*bytes.get(at)?);
                ascendancies.push((String::from_utf8_lossy(bytes.get(at + 1..end)?).into_owned(), end));
                at = end;
                at = skip_seeds(at, skip_ascendancy_record)?;
            }
        }
        Some(Self { seeds: first..=last, seed_step, blocks, ascendancies, bytes })
    }

    fn record(&self, block: usize, seed: u32, skip: SkipRecord) -> Option<usize> {
        let seed = seed as usize;
        let offset = self.seeds.contains(&seed).then(|| seed - self.seeds.start())?;
        (offset % self.seed_step == 0)
            .then(|| (0..offset / self.seed_step).try_fold(block, |at, _| skip(&self.bytes, at)))
            .flatten()
    }
}

impl TimelessData {
    pub fn load(data_dir: &Path) -> Self {
        let dir = data_dir.join("TimelessJewelData");
        let read = |name: &str| std::fs::read_to_string(dir.join(name)).unwrap_or_default();
        let seeded = crate::SeededConquest::load(data_dir);
        let mut dirs = vec![dir.clone()];
        if let Some(root) = data_dir.parent() {
            if let Some(name) = root.file_name().and_then(|n| n.to_str()) {
                dirs.push(root.with_file_name(format!("{name}-data")).join("Data/TimelessJewelData"));
            }
        }
        let source = read("LegionPassives.lua");
        let table = source.find("return").and_then(|at| LuaParser::new(&source.as_bytes()[at + 6..]).parse_val());
        let passives = table.map(passives_of).unwrap_or_default();
        let mut seed_index = read_seed_index(&read("NodeIndexMapping.lua"));
        let names = read("AbyssNotableNames.lua");
        seed_index.abyss_names = names.lines().filter_map(|line| line.trim().strip_prefix("[\"")?.strip_suffix("\",")?.split_once("\"] = \"")).map(|(stat, name)| (stat.to_string(), name.to_string())).collect();
        Self::from_parts(passives, seed_index, seeded, dirs)
    }

    pub fn from_parts(passives: TimelessPassives, seed_index: SeedIndex, seeded: crate::SeededConquest, dirs: Vec<PathBuf>) -> Self {
        let mut out = Self { seeded, dirs, passives, seed_index, ..Self::default() };
        for (index, node) in out.passives.nodes.iter().enumerate().filter(|(_, node)| node.id.contains("_keystone_")) {
            out.keystones.entry(node.name.to_ascii_lowercase()).or_insert(index);
        }
        out.global_ids = out.seed_index.shared_ids.iter().map(|&(jewel, local, global)| ((jewel, local), global)).collect();
        let mut sizes: Vec<(usize, usize)> = out.seed_index.nodes.values().copied().collect();
        sizes.sort_unstable();
        let mut offset = 0;
        for (_, size) in sizes {
            out.vaal_offsets.push(offset);
            offset += size;
        }
        out
    }

    pub fn with_passives(self, passives: TimelessPassives) -> Self {
        Self::from_parts(passives, self.seed_index, self.seeded, self.dirs)
    }

    pub fn passives(&self) -> &TimelessPassives {
        &self.passives
    }

    /// The name a passive shows, because the game only numbers the Abyss ones.
    pub fn shown_name<'a>(&'a self, passive: &'a LegionPassive) -> &'a str {
        let is_numbered = passive.name.strip_prefix("Notable ").is_some_and(|own| own.parse::<u32>().is_ok());
        if !is_numbered || !passive.id.starts_with("abyss_") || !self.passives.additions.iter().any(|own| own.id == passive.id) {
            return passive.name.trim_end();
        }
        let first = passive.stats.iter().min_by_key(|stat| stat.order);
        let own = first.and_then(|stat| self.seed_index.abyss_names.get(&stat.key));
        own.or(passive.lines.first()).map_or(passive.name.as_str(), String::as_str).trim_end()
    }

    pub fn seed_index(&self) -> &SeedIndex {
        &self.seed_index
    }

    pub fn archive_names() -> impl Iterator<Item = &'static str> {
        JEWEL_FILES.iter().map(|file| file.0).chain(ABYSS_LORDS.iter().map(|lord| lord.1))
    }

    pub fn archive_folders(&self) -> &[PathBuf] {
        &self.dirs
    }

    pub fn keystone_lines(&self, name: &str) -> Option<&[String]> {
        let index = *self.keystones.get(&name.trim().to_ascii_lowercase())?;
        self.passives.nodes.get(index).map(|n| n.lines.as_slice())
    }

    /// A passive that turns into the one with this id.
    pub fn turned_into(&self, id: &str) -> Option<ConqueredNode> {
        self.passives.nodes.iter().find(|n| n.id == id).map(|n| ConqueredNode::into_passive(n, n.lines.clone()))
    }

    pub fn is_empty(&self) -> bool {
        self.passives.nodes.is_empty()
    }

    /// The app keeps the archives it downloads outside the PoB folder, laid out by their PoB path.
    pub fn also_read_from(&mut self, data_root: &Path) {
        self.dirs.push(data_root.join("Data/TimelessJewelData"));
    }

    /// Looks again for the archives that were not there before.
    pub fn look_again(&self) {
        self.missing.store(0, Ordering::Release);
    }

    fn found(&self, archive: usize, name: &str) -> Option<Vec<u8>> {
        let bit = 1 << archive;
        if self.missing.load(Ordering::Acquire) & bit != 0 {
            return None;
        }
        let table = Some(self.unpack(name)).filter(|table| !table.is_empty());
        if table.is_none() {
            self.missing.fetch_or(bit, Ordering::AcqRel);
        }
        table
    }

    pub(crate) fn seed_table(&self, jewel: usize) -> &[u8] {
        if self.seeds[jewel].get().is_none() {
            if let Some(table) = self.found(jewel, JEWEL_FILES[jewel].0) {
                let _ = self.seeds[jewel].set(table);
            }
        }
        self.seeds[jewel].get().map_or(&[], Vec::as_slice)
    }

    fn unpack(&self, name: &str) -> Vec<u8> {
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
        let &(index, _) = self.seed_index.nodes.get(&node)?;
        let table = self.seed_table(kind);
        let global = |local: usize| self.global_ids.get(&(kind + 1, local)).copied().unwrap_or(local);
        if jewel.conqueror != Conqueror::Vaal {
            return (index <= self.seed_index.notable_count)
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

    pub(crate) fn abyss_table(&self, lord: usize) -> Option<Arc<AbyssTable>> {
        let own = self.abyss.get(lord)?;
        if let Some(table) = own.read().ok()?.as_ref() {
            return Some(table.clone());
        }
        let mut own = own.write().ok()?;
        if own.is_none() {
            *own = AbyssTable::parse(self.found(JEWEL_FILES.len() + lord, ABYSS_LORDS[lord].1)?).map(Arc::new);
        }
        own.clone()
    }

    pub(crate) fn abyss_parts(&self, lord: usize, bytes: &[u8], mut at: usize) -> Option<Vec<SeedPart<'_>>> {
        let mut out = Vec::new();
        let parts = *bytes.get(at)?;
        at += 1;
        for _ in 0..parts {
            let (is_replacement, local) = (*bytes.get(at)? == 1, usize::from(*bytes.get(at + 1)?));
            let count = usize::from(*bytes.get(at + 2)?);
            let mut rolls: Vec<f64> = (0..count)
                .map(|n| Some(f64::from(read_u16(bytes, at + 3 + n * 2)? as u16 as i16)))
                .collect::<Option<_>>()?;
            at += 3 + count * 2;
            let id = self.global_ids.get(&(FIRST_ABYSS_TYPE + lord, local)).copied().unwrap_or(local);
            let passive = if is_replacement { self.replacement(id)? } else { self.passives.additions.get(id)? };
            // The archives store what a "reduced" line shows as a negative number.
            for stat in passive.stats.iter().filter(|stat| stat.min >= 0.0) {
                if let Some(roll) = stat.index.checked_sub(1).and_then(|at| rolls.get_mut(at)) {
                    *roll = roll.abs();
                }
            }
            out.push(SeedPart { passive, replaces: is_replacement, rolls });
        }
        Some(out)
    }

    fn abyss_change(&self, lord: usize, bytes: &[u8], at: usize) -> Option<ConqueredNode> {
        let mut change = ConqueredNode::default();
        for part in self.abyss_parts(lord, bytes, at)? {
            let lines = part.passive.with_rolls(|stat| part.roll(stat.index));
            if part.replaces {
                change = ConqueredNode::into_passive(part.passive, lines);
            } else {
                change.lines.extend(lines);
            }
        }
        Some(change)
    }

    pub fn abyss_changes(&self, jewel: AbyssJewel, socket: u32, path: &[u32]) -> Vec<(u32, ConqueredNode)> {
        let Some(table) = self.abyss_table(jewel.lord) else {
            return Vec::new();
        };
        let bytes = table.bytes.as_slice();
        let mut changes = Vec::new();
        if !jewel.follows_path() {
            let record = table.blocks.get(&socket).and_then(|&b| table.record(b, jewel.seed, skip_socket_record));
            let Some(mut at) = record else {
                return changes;
            };
            let count = bytes[at];
            at += 1;
            for _ in 0..count {
                let (Some(node), Some(next)) = (read_u16(bytes, at), skip_modification(bytes, at + 2)) else {
                    break;
                };
                changes.extend(self.abyss_change(jewel.lord, bytes, at + 2).map(|change| (node as u32, change)));
                at = next;
            }
            return changes;
        }
        let mut nodes = path.to_vec();
        for &(_, block) in &table.ascendancies {
            let Some(at) = table.record(block, jewel.seed, skip_ascendancy_record) else {
                continue;
            };
            let count = usize::from(bytes[at]);
            nodes.extend((0..count).filter_map(|n| read_u16(bytes, at + 1 + n * 2)).map(|node| node as u32));
        }
        for node in nodes {
            let record = table.blocks.get(&node).and_then(|&b| table.record(b, jewel.seed, skip_modification));
            let change = record.and_then(|at| self.abyss_change(jewel.lord, bytes, at));
            changes.extend(change.filter(|c| c.replaces || !c.lines.is_empty()).map(|change| (node, change)));
        }
        changes
    }

    pub(crate) fn replacement(&self, global_id: usize) -> Option<&LegionPassive> {
        self.passives.nodes.get(global_id.checked_sub(ADDITION_COUNT)?)
    }

    pub fn conquer(&self, jewel: TimelessJewel, node: u32, kind: ConqueredKind) -> Option<ConqueredNode> {
        let added = |line: &str| Some(ConqueredNode::with_added(vec![line.to_string()]));
        let becomes = |passive: &LegionPassive| Some(ConqueredNode::into_passive(passive, passive.lines.clone()));
        let named = |id: &str| self.passives.nodes.iter().find(|n| n.id == id);
        let is_attribute = kind == ConqueredKind::Attribute;
        match (kind, jewel.conqueror) {
            (ConqueredKind::Keystone, _) => {
                becomes(named(jewel.keystone)?)
            }
            (ConqueredKind::Notable, Conqueror::Vaal) => self.vaal_notable(&self.seed_bytes(jewel, node)?),
            (ConqueredKind::Notable, _) => {
                let id = *self.seed_bytes(jewel, node)?.first()?;
                if id >= ADDITION_COUNT {
                    becomes(self.replacement(id)?)
                } else {
                    Some(ConqueredNode::with_added(self.passives.additions.get(id)?.lines.clone()))
                }
            }
            (_, Conqueror::Vaal) => {
                let row = self.seed_bytes(jewel, node)?;
                let roll = *row.get(1)? as f64;
                let passive = self.replacement(row[0])?;
                Some(ConqueredNode::into_passive(passive, passive.with_rolls(|_| Some(roll))))
            }
            (_, Conqueror::Karui) => added(if is_attribute { "+2 to Strength" } else { "+4 to Strength" }),
            (_, Conqueror::Maraketh) => added(if is_attribute { "+2 to Dexterity" } else { "+4 to Dexterity" }),
            (_, Conqueror::Kalguur) => added(if is_attribute { "1% increased Ward" } else { "2% increased Ward" }),
            (_, Conqueror::Templar) if is_attribute => becomes(named("templar_devotion_node")?),
            (_, Conqueror::Templar) => added("+5 to Devotion"),
            (_, Conqueror::Eternal) => becomes(named("eternal_small_blank")?),
        }
    }

    fn vaal_notable(&self, row: &[usize]) -> Option<ConqueredNode> {
        if matches!(row.len(), 2 | 3) {
            let passive = self.replacement(row[0])?;
            return Some(ConqueredNode::into_passive(passive, passive.with_rolls(|stat| row.get(stat.index).map(|&v| v as f64))));
        }
        if !matches!(row.len(), 6 | 8) {
            return None;
        }
        let (ids, rolls) = row.split_at(row.len() / 2);
        let offensive = ids.iter().filter(|&&id| id <= LAST_OFFENSIVE_ADDITION).count();
        let base = if offensive * 2 >= ids.len() { MIGHT_OF_THE_VAAL } else { LEGACY_OF_THE_VAAL };
        let base = self.passives.nodes.get(base)?;
        let mut lines = base.lines.clone();
        let mut totals: std::collections::BTreeMap<usize, usize> = std::collections::BTreeMap::new();
        for (&id, &roll) in ids.iter().zip(rolls) {
            *totals.entry(id).or_default() += roll;
        }
        for (id, total) in totals {
            lines.extend(self.passives.additions.get(id)?.with_rolls(|_| Some(total as f64)));
        }
        Some(ConqueredNode::into_passive(base, lines))
    }
}

fn read_seed_index(src: &str) -> SeedIndex {
    let mut out = SeedIndex::default();
    for line in src.lines() {
        let Some((left, right)) = line.split_once(" = ") else {
            continue;
        };
        let keys: Vec<&str> = left.split('[').skip(1).map(|k| k.trim_end_matches(']').trim_matches('"')).collect();
        match keys[..] {
            ["sizeNotable"] => out.notable_count = right.trim().parse().unwrap_or(0),
            ["localIdToGlobalId", jewel, local] => {
                if let (Ok(jewel), Ok(local), Ok(global)) = (jewel.parse(), local.parse(), right.trim().parse()) {
                    out.shared_ids.push((jewel, local, global));
                }
            }
            [node] => {
                let field = |name: &str| -> Option<usize> {
                    let rest = right.split_once(name)?.1;
                    rest.split(|c: char| !c.is_ascii_digit()).find(|s| !s.is_empty())?.parse().ok()
                };
                if let (Ok(node), Some(index), Some(size)) = (node.parse(), field("index"), field("size")) {
                    out.nodes.insert(node, (index, size));
                }
            }
            _ => {}
        }
    }
    out
}

impl LegionPassive {
    pub fn with_rolls(&self, roll: impl Fn(&LegionStat) -> Option<f64>) -> Vec<String> {
        let mut lines = self.lines.clone();
        let one_each = lines.len() == self.stats.len();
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
            let place = self.stats.iter().filter(|other| other.order < stat.order).count();
            for (_, line) in lines.iter_mut().enumerate().filter(|(at, _)| !one_each || *at == place) {
                *line = line.replace(&shown, &value.to_string());
            }
        }
        lines
    }
}

pub(crate) fn passives_of(table: LuaVal) -> TimelessPassives {
    let mut passives = TimelessPassives::default();
    let LuaVal::Table(sections) = table else {
        return passives;
    };
    for (key, section) in sections {
        match key.as_deref() {
            Some("additions") => passives.additions = passives_in(section),
            Some("nodes") => passives.nodes = passives_in(section),
            _ => {}
        }
    }
    passives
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
            (Some("statOrder"), LuaVal::Num(n)) => out.order = n as usize,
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
    fn two_lines_with_one_range_each_take_their_own_roll() {
        let stat = |index, key: &str| LegionStat { index, order: index, min: 8.0, max: 10.0, key: key.to_string(), ..LegionStat::default() };
        let passive = LegionPassive {
            lines: vec!["(8-10)% chance to Avoid Elemental Ailments".to_string(), "(8-10)% chance to Avoid being Stunned".to_string()],
            stats: vec![stat(2, "stun"), stat(1, "ailments")],
            ..LegionPassive::default()
        };
        let lines = passive.with_rolls(|stat| Some(if stat.index == 1 { 9.0 } else { 8.0 }));
        assert_eq!(lines, ["9% chance to Avoid Elemental Ailments", "8% chance to Avoid being Stunned"]);
    }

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
    fn each_line_takes_the_roll_of_its_own_stat() {
        let stat = |index, order, min, max| LegionStat { index, order, min, max, ..LegionStat::default() };
        let passive = |lines: [&str; 2], stats: [LegionStat; 2]| LegionPassive {
            lines: lines.map(str::to_string).to_vec(),
            stats: stats.to_vec(),
            ..LegionPassive::default()
        };
        let alike = passive(["(8-10)% to avoid Ailments", "(8-10)% to avoid Stun"], [stat(1, 5, 8.0, 10.0), stat(2, 9, 8.0, 10.0)]);
        let rolls = [0.0, 8.0, 10.0];
        assert_eq!(alike.with_rolls(|stat| rolls.get(stat.index).copied()), ["8% to avoid Ailments", "10% to avoid Stun"]);
        let turned = passive(["+1% to maximum", "+(20-30)% to Cold"], [stat(1, 1304, 20.0, 30.0), stat(2, 1302, 1.0, 1.0)]);
        let rolls = [0.0, 26.0, 1.0];
        assert_eq!(turned.with_rolls(|stat| rolls.get(stat.index).copied()), ["+1% to maximum", "+26% to Cold"]);
    }

    #[test]
    fn abyss_tables_find_the_record_for_a_seed() {
        let mut bytes = b"ABYS\x01\x07".to_vec();
        for word in [100u16, 101, 1] {
            bytes.extend(word.to_le_bytes());
        }
        bytes.extend([1, 0, 9, 0]);
        bytes.push(0);
        bytes.extend([1, 5, 0, 1, 2, 3, 1, 254, 255]);
        let table = AbyssTable::parse(bytes).unwrap();
        let at = table.record(table.blocks[&9], 101, skip_socket_record).unwrap();
        assert_eq!(table.bytes[at..at + 3], [1, 5, 0]);
        assert_eq!(table.record(table.blocks[&9], 102, skip_socket_record), None);
    }

    #[test]
    fn an_archive_downloaded_later_is_read_from_the_apps_folder() {
        let folder = std::env::temp_dir().join(format!("redux-timeless-{}", std::process::id()));
        let archives = folder.join("Data/TimelessJewelData");
        let _ = std::fs::remove_dir_all(&folder);
        let mut data = TimelessData::load(&folder.join("pob1/Data"));
        data.also_read_from(&folder);
        assert!(data.seed_table(1).is_empty());
        std::fs::create_dir_all(&archives).unwrap();
        let mut packed = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        std::io::Write::write_all(&mut packed, b"seeds").unwrap();
        std::fs::write(archives.join(format!("{}.zip", JEWEL_FILES[1].0)), packed.finish().unwrap()).unwrap();
        assert!(data.seed_table(1).is_empty());
        data.look_again();
        assert_eq!(data.seed_table(1), b"seeds");
        std::fs::remove_dir_all(&folder).unwrap();
    }

    #[test]
    fn karui_jewels_add_strength_without_seed_data() {
        let jewel = TimelessJewel { conqueror: Conqueror::Karui, keystone: "karui_keystone_2", seed: 14500 };
        let small = TimelessData::default().conquer(jewel, 1, ConqueredKind::Small).unwrap();
        assert!(!small.replaces);
        assert_eq!(small.lines, ["+4 to Strength"]);
    }
}
