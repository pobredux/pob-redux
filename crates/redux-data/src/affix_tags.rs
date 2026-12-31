use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use rustc_hash::{FxHashMap, FxHashSet};
use serde::{Deserialize, Serialize};

use crate::mod_cache::{LuaParser, LuaVal};

pub(crate) const EQUIPMENT_FILE: &str = "ModItem.lua";
pub(crate) const OTHER_FILES: [&str; 9] = [
    "ModFlask.lua",
    "ModCharm.lua",
    "ModAssassinCoin.lua",
    "ModIncursionLimb.lua",
    "ModJewel.lua",
    "ModCorrupted.lua",
    "ModItemExclusive.lua",
    "ModVeiled.lua",
    "ModBloodmarked.lua",
];

pub type AffixLines = FxHashMap<String, Vec<String>>;
type TagsByForm = FxHashMap<String, FxHashSet<String>>;

#[derive(Debug, Default)]
struct Forms {
    equipment: TagsByForm,
    all: TagsByForm,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Affix {
    pub id: String,
    pub lines: Vec<String>,
    pub tags: Vec<String>,
}

#[derive(Debug, Default)]
enum AffixSource {
    #[default]
    None,
    Pob(PathBuf),
    Files { equipment: Vec<PathBuf>, other: Vec<PathBuf> },
    Rows { equipment: Vec<Affix>, other: Vec<Affix> },
}

impl AffixSource {
    fn equipment(&self) -> Vec<Affix> {
        match self {
            Self::None => Vec::new(),
            Self::Pob(data_dir) => read_pob_file(data_dir, EQUIPMENT_FILE),
            Self::Files { equipment, .. } => read_files(equipment),
            Self::Rows { equipment, .. } => equipment.clone(),
        }
    }

    fn other(&self) -> Vec<Affix> {
        match self {
            Self::None => Vec::new(),
            Self::Pob(data_dir) => OTHER_FILES.iter().flat_map(|file| read_pob_file(data_dir, file)).collect(),
            Self::Files { other, .. } => read_files(other),
            Self::Rows { other, .. } => other.clone(),
        }
    }
}

#[derive(Debug, Default)]
pub struct AffixTags {
    source: AffixSource,
    forms: OnceLock<Forms>,
    equipment_lines: OnceLock<AffixLines>,
}

impl AffixTags {
    pub fn new(data_dir: &Path) -> Self {
        Self { source: AffixSource::Pob(data_dir.to_path_buf()), ..Self::default() }
    }

    pub fn from_files(equipment: Vec<PathBuf>, other: Vec<PathBuf>) -> Self {
        Self { source: AffixSource::Files { equipment, other }, ..Self::default() }
    }

    pub fn from_rows(equipment: Vec<Affix>, other: Vec<Affix>) -> Self {
        Self { source: AffixSource::Rows { equipment, other }, ..Self::default() }
    }

    pub fn equipment(&self) -> Vec<Affix> {
        self.source.equipment()
    }

    pub fn other(&self) -> Vec<Affix> {
        self.source.other()
    }

    pub fn equipment_lines(&self) -> &AffixLines {
        self.equipment_lines.get_or_init(|| {
            self.source.equipment().into_iter().map(|affix| (affix.id, affix.lines)).collect()
        })
    }

    pub fn shared_by_wording(&self, line: &str) -> impl Iterator<Item = &str> {
        let forms = self.forms.get_or_init(|| Forms::load(&self.source));
        let form = line_form(line);
        let tags = forms.equipment.get(&form).or_else(|| forms.all.get(&form));
        tags.into_iter().flatten().map(String::as_str)
    }
}

impl Forms {
    fn load(source: &AffixSource) -> Self {
        let mut equipment = TagsByForm::default();
        add_forms(&mut equipment, &source.equipment());
        let mut all = equipment.clone();
        add_forms(&mut all, &source.other());
        Self { equipment, all }
    }
}

fn read_files(paths: &[PathBuf]) -> Vec<Affix> {
    paths.iter().flat_map(|path| crate::stored::read::<Vec<Affix>>(path).unwrap_or_default()).collect()
}

fn read_pob_file(data_dir: &Path, file: &str) -> Vec<Affix> {
    parse_affixes(&std::fs::read_to_string(data_dir.join(file)).unwrap_or_default())
}

fn parse_affixes(src: &str) -> Vec<Affix> {
    let table = src.split_once("return ").and_then(|(_, body)| LuaParser::new(body.as_bytes()).parse_val());
    table.map(affixes_in).unwrap_or_default()
}

pub(crate) fn affixes_in(table: LuaVal) -> Vec<Affix> {
    let affix = |(id, fields): (Option<String>, LuaFields)| Affix {
        id: id.unwrap_or_default(),
        lines: stat_lines(&fields).map(str::to_string).collect(),
        tags: mod_tags(&fields),
    };
    affix_entries(table).map(affix).collect()
}

type LuaFields = Vec<(Option<String>, LuaVal)>;

fn affix_entries(table: LuaVal) -> impl Iterator<Item = (Option<String>, LuaFields)> {
    let mods = match table {
        LuaVal::Table(mods) => mods,
        _ => Vec::new(),
    };
    mods.into_iter().filter_map(|(id, affix)| match affix {
        LuaVal::Table(fields) => Some((id, fields)),
        _ => None,
    })
}

fn stat_lines(fields: &LuaFields) -> impl Iterator<Item = &str> {
    let lines = fields.iter().filter_map(|(key, value)| match value {
        LuaVal::Str(text) if key.is_none() => Some(text),
        _ => None,
    });
    lines.flat_map(|text| text.lines()).filter(|line| !line.is_empty())
}

fn mod_tags(fields: &LuaFields) -> Vec<String> {
    let tags = fields.iter().find_map(|(key, value)| match value {
        LuaVal::Table(tags) if key.as_deref() == Some("modTags") => Some(tags),
        _ => None,
    });
    let names = tags.into_iter().flatten().filter_map(|(_, tag)| match tag {
        LuaVal::Str(tag) => Some(tag.clone()),
        _ => None,
    });
    names.collect()
}

fn add_forms(forms: &mut TagsByForm, affixes: &[Affix]) {
    for affix in affixes.iter().filter(|affix| !affix.tags.is_empty()) {
        let tags: FxHashSet<String> = affix.tags.iter().cloned().collect();
        for line in &affix.lines {
            forms
                .entry(line_form(line))
                .and_modify(|shared| shared.retain(|tag| tags.contains(tag)))
                .or_insert_with(|| tags.clone());
        }
    }
}

fn number_len(text: &str) -> usize {
    let digits = |s: &str| s.bytes().take_while(u8::is_ascii_digit).count();
    let whole = digits(text);
    if whole == 0 {
        return 0;
    }
    match text[whole..].strip_prefix('.') {
        Some(fraction) => whole + 1 + digits(fraction),
        None => whole,
    }
}

fn range_len(text: &str) -> Option<usize> {
    let signed = |s: &str| {
        let sign = usize::from(s.starts_with('-'));
        Some(sign + number_len(&s[sign..])).filter(|&len| len > sign)
    };
    let rest = text.strip_prefix('(')?;
    let low = signed(rest)?;
    let rest = rest[low..].strip_prefix('-')?;
    let high = signed(rest)?;
    rest[high..].starts_with(')').then_some(low + high + 3)
}

fn line_form(line: &str) -> String {
    let mut form = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(next) = rest.chars().next() {
        let len = range_len(rest).unwrap_or_else(|| number_len(rest));
        if len > 0 {
            if form.ends_with(['+', '-']) {
                form.pop();
            }
            form.push('#');
            rest = &rest[len..];
        } else {
            form.extend(next.to_lowercase());
            rest = &rest[next.len_utf8()..];
        }
    }
    form
}

#[cfg(test)]
mod tests {
    use super::{add_forms, line_form, parse_affixes, TagsByForm};

    #[test]
    fn rolled_and_ranged_lines_share_a_form() {
        assert_eq!(line_form("+(30-50) to Accuracy Rating"), "# to accuracy rating");
        assert_eq!(line_form("+42 to Accuracy Rating"), "# to accuracy rating");
        assert_eq!(line_form("(-5--2.5)% to Fire Resistance"), "#% to fire resistance");
    }

    #[test]
    fn a_form_keeps_only_tags_common_to_its_affixes() {
        let mut forms = TagsByForm::default();
        add_forms(
            &mut forms,
            &parse_affixes(r#"return { ["A"] = { "+(1-2) to Life", modTags = { "life", "attack" }, }, ["B"] = { "+5 to Life", modTags = { "life" }, }, }"#),
        );
        let tags: Vec<_> = forms["# to life"].iter().map(String::as_str).collect();
        assert_eq!(tags, ["life"]);
    }
}
