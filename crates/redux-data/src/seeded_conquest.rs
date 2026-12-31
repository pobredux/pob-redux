use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::mod_cache::{LuaParser, LuaVal};

const MAT1: u32 = 0x8F70_11EE;
const MAT2: u32 = 0xFC78_FF1F;
const TMAT: u32 = 0x3793_FDFF;
const NOTABLE_KEY: u32 = 12345;

struct TinyMt([u32; 4]);

impl TinyMt {
    fn new(keys: &[u32]) -> Self {
        let mut s = [0, MAT1, MAT2, TMAT];
        for step in 0..12usize {
            let (i, a, b, c) = (step % 4, (step + 1) % 4, (step + 2) % 4, (step + 3) % 4);
            if step < 8 {
                let mixed = s[i] ^ s[a] ^ s[c];
                let r = (mixed ^ (mixed >> 27)).wrapping_mul(1_664_525);
                s[a] = s[a].wrapping_add(r);
                let key = match step {
                    0 => keys.len() as u32,
                    _ => keys.get(step - 1).copied().unwrap_or(0),
                };
                let r = r.wrapping_add(i as u32).wrapping_add(key);
                s[b] = s[b].wrapping_add(r);
                s[i] = r;
            } else {
                let mixed = s[i].wrapping_add(s[a]).wrapping_add(s[c]);
                let r = (mixed ^ (mixed >> 27)).wrapping_mul(1_566_083_941);
                s[a] ^= r;
                let r = r.wrapping_sub(i as u32);
                s[b] ^= r;
                s[i] = r;
            }
        }
        let mut out = Self(s);
        for _ in 0..8 {
            out.advance();
        }
        out
    }

    fn advance(&mut self) {
        let [s0, s1, s2, s3] = self.0;
        let y = s3 ^ (s3 << 1);
        let x = (s0 & 0x7FFF_FFFF) ^ s1 ^ s2;
        let x = x ^ (x >> 1) ^ y;
        self.0 = [s1, s2, y ^ (x << 10), x];
        if x & 1 == 1 {
            self.0[1] ^= MAT1;
            self.0[2] ^= MAT2;
        }
    }

    fn roll(&mut self, count: u32) -> u32 {
        if count <= 1 {
            return 0;
        }
        let limit = (1u64 << 32) - (1u64 << 32) % u64::from(count);
        loop {
            self.advance();
            let t = self.0[0].wrapping_add(self.0[2] >> 8);
            let value = self.0[3] ^ t ^ if t & 1 == 1 { TMAT } else { 0 };
            if u64::from(value) < limit {
                return value % count;
            }
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Jewel {
    version: u32,
    revision: u32,
    seeds: (u32, u32),
    pool: Vec<(String, u32)>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Socket {
    slot: u32,
    hash: u32,
    key: u32,
    candidates: Vec<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Override {
    id: String,
    label: String,
    name: String,
    hash: u32,
    stats: Vec<(String, f64)>,
    lines: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TreeSeeds {
    jewels: FxHashMap<String, Jewel>,
    sockets: FxHashMap<u32, Socket>,
    overrides: Vec<Override>,
    /// The other lines such a jewel can have, at their highest roll.
    grants: Vec<String>,
}

/// A notable that a line on the jewel puts among the conquered ones.
pub struct Desecrated<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub lines: &'a [String],
}

impl TreeSeeds {
    pub fn seeds(&self, kind: &str) -> Option<(u32, u32)> {
        self.jewels.get(kind).map(|jewel| jewel.seeds)
    }

    pub fn made_by(&self, kind: &str) -> impl Iterator<Item = &str> {
        self.jewels.get(kind).into_iter().flat_map(|jewel| jewel.pool.iter().map(|(id, _)| id.as_str()))
    }

    pub fn has_socket(&self, socket: u32) -> bool {
        self.sockets.contains_key(&socket)
    }

    pub fn desecrated(&self) -> impl Iterator<Item = Desecrated<'_>> {
        self.overrides.iter().map(|own| Desecrated { id: &own.id, name: &own.label, lines: &own.lines })
    }

    pub fn grants(&self) -> &[String] {
        &self.grants
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SeededNotable {
    Legion(String),
    Desecrated(String, Vec<String>),
}

#[derive(Debug, Default)]
pub struct SeededConquest {
    trees: FxHashMap<String, SeedSource>,
}

#[derive(Debug)]
struct SeedSource {
    path: PathBuf,
    pob_descriptions: Option<PathBuf>,
    seeds: OnceLock<TreeSeeds>,
}

impl SeedSource {
    fn seeds(&self) -> &TreeSeeds {
        self.seeds.get_or_init(|| match &self.pob_descriptions {
            Some(descriptions) => TreeSeeds::read_pob(&self.path, descriptions),
            None => crate::stored::read(&self.path).unwrap_or_default(),
        })
    }
}

fn fields(value: LuaVal) -> Vec<(Option<String>, LuaVal)> {
    match value {
        LuaVal::Table(entries) => entries,
        _ => Vec::new(),
    }
}

fn number(value: &LuaVal) -> Option<f64> {
    match value {
        LuaVal::Num(n) => Some(*n),
        _ => None,
    }
}

fn read_jewel(value: LuaVal) -> Jewel {
    let mut jewel = Jewel::default();
    for (key, value) in fields(value) {
        let whole = number(&value).map_or(0, |n| n as u32);
        match key.as_deref() {
            Some("version") => jewel.version = whole,
            Some("revision") => jewel.revision = whole,
            Some("seedMin") => jewel.seeds.0 = whole,
            Some("seedMax") => jewel.seeds.1 = whole,
            Some("pool") => {
                jewel.pool.extend(fields(value).into_iter().map(|(_, entry)| {
                    let mut out = (String::new(), 0);
                    for (key, value) in fields(entry) {
                        match (key.as_deref(), value) {
                            (Some("id"), LuaVal::Str(id)) => out.0 = id,
                            (Some("weight"), LuaVal::Num(weight)) => out.1 = weight as u32,
                            _ => {}
                        }
                    }
                    out
                }));
            }
            _ => {}
        }
    }
    jewel
}

fn read_socket(line: &str) -> Option<(u32, Socket)> {
    let (id, table) = line.trim().strip_prefix('[')?.split_once("] = ")?;
    let mut socket = Socket::default();
    for (key, value) in fields(LuaParser::new(table.as_bytes()).parse_val()?) {
        let whole = number(&value).map_or(0, |n| n as u32);
        match key.as_deref() {
            Some("slot") => socket.slot = whole,
            Some("hash") => socket.hash = whole,
            Some("key") => socket.key = whole,
            Some("candidates") => {
                socket.candidates = fields(value).iter().filter_map(|(_, node)| number(node)).map(|n| n as u32).collect();
            }
            _ => {}
        }
    }
    Some((id.parse().ok()?, socket))
}

fn read_override(value: LuaVal) -> Override {
    let mut out = Override::default();
    for (key, value) in fields(value) {
        match (key.as_deref(), value) {
            (Some("id"), LuaVal::Str(id)) => out.id = id,
            (Some("dn"), LuaVal::Str(name)) => (out.name, out.label) = (name.to_ascii_lowercase(), name),
            (Some("hash"), LuaVal::Num(hash)) => out.hash = hash as u32,
            (Some("stats"), stats) => {
                out.stats = fields(stats).into_iter().filter_map(|(key, value)| Some((key?, number(&value)?))).collect();
            }
            _ => {}
        }
    }
    out
}

impl TreeSeeds {
    fn read_pob(path: &Path, descriptions: &Path) -> Self {
        let source = std::fs::read_to_string(path).unwrap_or_default();
        let (mut out, mut rolls) = (Self::default(), Vec::new());
        let table = source.find("return").and_then(|at| LuaParser::new(&source.as_bytes()[at + 6..]).parse_val());
        for (key, section) in table.map(fields).unwrap_or_default() {
            match key.as_deref() {
                Some("jewels") => {
                    let jewels = fields(section).into_iter();
                    out.jewels = jewels.filter_map(|(kind, jewel)| Some((kind?, read_jewel(jewel)))).collect();
                }
                Some("rolls") => rolls.extend(fields(section).into_iter().map(|(_, entry)| fields(entry))),
                Some("overrides") => out.overrides = fields(section).into_iter().map(|(_, entry)| read_override(entry)).collect(),
                _ => {}
            }
        }
        out.sockets = source.lines().filter_map(read_socket).collect();
        let descriptions = std::fs::read_to_string(descriptions).unwrap_or_default();
        let described = rolls.into_iter().filter_map(|roll| {
            let field = |name: &str| roll.iter().find(|(key, _)| key.as_deref() == Some(name)).map(|(_, value)| value);
            match (field("stat")?, field("max")?) {
                (LuaVal::Str(stat), LuaVal::Num(most)) => describe(&descriptions, stat, *most),
                _ => None,
            }
        });
        out.grants = described.filter_map(|text| text.lines().next().map(str::to_string)).collect();
        for entry in &mut out.overrides {
            let described = entry.stats.iter().filter_map(|(stat, value)| describe(&descriptions, stat, *value));
            entry.lines = described.flat_map(|text| text.lines().map(str::to_string).collect::<Vec<_>>()).collect();
        }
        out
    }
}

fn notable(jewel: &Jewel, hidden: u32, node: u32) -> Option<&str> {
    let mut rng = TinyMt::new(&[node, hidden, NOTABLE_KEY]);
    rng.roll(101);
    let mut total = 0;
    let mut picked = None;
    for (id, weight) in &jewel.pool {
        total += weight;
        if rng.roll(total) < *weight {
            picked = Some(id.as_str());
        }
    }
    picked
}

fn place_overrides(socket: &Socket, hidden: u32, first: &Override, second: Option<&Override>) -> (Option<u32>, Option<u32>) {
    let count = socket.candidates.len();
    if count == 0 {
        return (None, None);
    }
    let hash = first.hash.wrapping_add(socket.hash);
    let index = TinyMt::new(&[hash, hidden, socket.key]).roll(count as u32) as usize;
    let other = second.filter(|_| count > 1).map(|second| {
        let offset = if count == 2 { 1 } else { second.hash.wrapping_add(hash) as usize % (count - 2) + 1 };
        socket.candidates[(index + offset) % count]
    });
    (Some(socket.candidates[index]), other)
}

fn describe(source: &str, stat: &str, value: f64) -> Option<String> {
    let order = source.split_once(&format!("[\"{stat}\"]="))?.1;
    let order = order.split(|c: char| !c.is_ascii_digit()).next()?;
    let block = source.split_once(&format!("\n\t[{order}]="))?.1;
    let forms = fields(LuaParser::new(block.as_bytes()).parse_val()?).into_iter().next()?.1;
    for (_, form) in fields(forms) {
        let (mut text, mut special, mut fits) = (String::new(), None, true);
        for (key, part) in fields(form) {
            match (key.as_deref(), part) {
                (Some("text"), LuaVal::Str(line)) => text = line,
                (Some("limit"), limits) => {
                    let first = fields(limits).into_iter().next().map(|(_, limit)| fields(limit)).unwrap_or_default();
                    let bound = |at: usize| first.get(at).and_then(|(_, bound)| number(bound));
                    let is_not = matches!(first.first(), Some((_, LuaVal::Str(kind))) if kind == "!");
                    fits = if is_not {
                        bound(1) != Some(value)
                    } else {
                        bound(0).is_none_or(|min| value >= min) && bound(1).is_none_or(|max| value <= max)
                    };
                }
                (None, function) => {
                    special = fields(function).into_iter().find_map(|(key, value)| match (key.as_deref(), value) {
                        (Some("k"), LuaVal::Str(name)) => Some(name),
                        _ => None,
                    });
                }
                _ => {}
            }
        }
        if !fits {
            continue;
        }
        let shown = match special.as_deref() {
            Some("per_minute_to_per_second" | "per_minute_to_per_second_2dp_if_required" | "per_minute_to_per_second_2dp") => {
                (value / 60.0 * 100.0).round() / 100.0
            }
            Some("divide_by_one_hundred" | "divide_by_one_hundred_2dp_if_required" | "divide_by_one_hundred_2dp") => value / 100.0,
            Some("negate") => -value,
            _ => value,
        };
        let signed = if shown < 0.0 { shown.to_string() } else { format!("+{shown}") };
        return Some(text.replace("{0:+d}", &signed).replace("{:+d}", &signed).replace("{0}", &shown.to_string()).replace("%%", "%"));
    }
    None
}

impl SeededConquest {
    pub(crate) fn load(data_dir: &Path) -> Self {
        let trees = data_dir.parent().map(|root| root.join("TreeData"));
        let versions = trees.and_then(|dir| std::fs::read_dir(dir).ok()).into_iter().flatten().flatten();
        let files = versions.map(|entry| (entry.file_name().to_string_lossy().into_owned(), entry.path().join("timeless.lua")));
        Self::from_files(files, Some(&data_dir.join("StatDescriptions/stat_descriptions.lua")))
    }

    pub fn from_files(files: impl Iterator<Item = (String, PathBuf)>, pob_descriptions: Option<&Path>) -> Self {
        let source = |path| SeedSource { path, pob_descriptions: pob_descriptions.map(Path::to_path_buf), seeds: OnceLock::new() };
        Self { trees: files.filter(|(_, path)| path.is_file()).map(|(version, path)| (version, source(path))).collect() }
    }

    pub fn trees(&self) -> impl Iterator<Item = (&str, &TreeSeeds)> {
        self.trees.iter().map(|(version, source)| (version.as_str(), source.seeds()))
    }

    pub fn tree(&self, version: &str) -> Option<&TreeSeeds> {
        self.trees.get(version).map(SeedSource::seeds)
    }

    pub fn notables(&self, version: &str, kind: &str, seed: u32, socket_id: u32, desecrated: &[String]) -> FxHashMap<u32, SeededNotable> {
        let mut out = FxHashMap::default();
        let Some(tree) = self.trees.get(version).map(SeedSource::seeds) else {
            return out;
        };
        let (Some(jewel), Some(socket)) = (tree.jewels.get(kind), tree.sockets.get(&socket_id)) else {
            return out;
        };
        if seed < jewel.seeds.0 || seed > jewel.seeds.1 {
            return out;
        }
        let hidden = TinyMt::new(&[seed, jewel.version, jewel.revision, socket.slot, 0]).roll(65536) ^ 0x8000;
        for &node in &socket.candidates {
            out.extend(notable(jewel, hidden, node).map(|id| (node, SeededNotable::Legion(id.to_string()))));
        }
        let named = |at: usize| desecrated.get(at).and_then(|name| tree.overrides.iter().find(|entry| entry.name == *name));
        if let Some(first) = named(0) {
            let second = named(1);
            let (first_node, second_node) = place_overrides(socket, hidden, first, second);
            for (node, entry) in [(first_node, Some(first)), (second_node, second)] {
                if let (Some(node), Some(entry)) = (node, entry) {
                    out.insert(node, SeededNotable::Desecrated(entry.name.clone(), entry.lines.clone()));
                }
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_desecrated_notable_has_text() {
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources/pob/Data");
        let seeded = SeededConquest::load(&data);
        for (_, tree) in seeded.trees() {
            for entry in &tree.overrides {
                let lines = &entry.lines;
                assert_eq!(lines.len(), entry.stats.len(), "{}", entry.name);
                assert!(lines.iter().all(|line| !line.contains('{') && line.contains("Tribute")), "{lines:?}");
            }
        }
    }
}
