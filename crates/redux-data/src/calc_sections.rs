use std::path::Path;

use rustc_hash::FxHashMap;
use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// The Calcs tab grid of PoB's `Modules/CalcSections.lua`: how each cell is written and where its number comes from.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcSections {
    pub sections: Vec<CalcSection>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CalcSection {
    pub id: String,
    #[serde(default)]
    pub group: Option<f64>,
    #[serde(default)]
    pub colour: Option<String>,
    pub parts: Vec<CalcPart>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcPart {
    pub label: String,
    pub col_width: Option<f64>,
    pub gate: CalcGate,
    pub extra: Option<String>,
    pub rows: Vec<CalcRow>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcRow {
    pub label: Option<String>,
    pub text_size: Option<f64>,
    pub gate: CalcGate,
    pub cells: Vec<CalcCell>,
}

/// When a section or a row shows, by the flags and the data of the skill and by a number that is not 0.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcGate {
    pub flags: Vec<String>,
    pub not_flags: Vec<String>,
    pub player_flag: Option<String>,
    pub skill_data: Option<String>,
    pub not_skill_data: Option<String>,
    pub output: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcCell {
    pub format: Option<String>,
    pub sources: Vec<CalcSource>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CalcSource {
    pub breakdown: Option<String>,
    pub mod_names: Vec<String>,
    pub mod_type: Option<String>,
    pub cfg: Option<String>,
    pub mod_source: Option<String>,
    pub actor: Option<String>,
    pub enemy: bool,
    pub label: Option<String>,
    pub gate: CalcGate,
    /// PoB writes the name of the modifier in each row when the cell gives a list of names.
    pub names_rows: bool,
    pub gear_only: bool,
    pub not_for_sidebar: bool,
}

impl CalcSections {
    pub fn load(pob_root: &Path) -> Result<Self> {
        let lua = std::fs::read_to_string(pob_root.join("Modules/CalcSections.lua"))?;
        let globals = std::fs::read_to_string(pob_root.join("Data/Global.lua"))?;
        Self::from_lua(&lua, &globals)
    }

    fn from_lua(lua: &str, globals: &str) -> Result<Self> {
        let mut reader = Reader { src: lua, at: 0, names: FxHashMap::default() };
        reader.names.insert("colorCodes".into(), colour_codes(globals));
        let grid = Self::read(&mut reader);
        let line = lua.get(..reader.at).map_or(0, |read| read.lines().count());
        grid.ok_or_else(|| Error::InvalidPack(format!("CalcSections.lua has a shape the reader does not know at line {line}")))
    }

    fn read(reader: &mut Reader) -> Option<Self> {
        while let Some(at) = reader.find_statement() {
            reader.at = at;
            if reader.word("return") {
                let Value::Table(sections) = reader.value()? else { return None };
                return Some(Self { sections: sections.items.iter().filter_map(section).collect() });
            }
            reader.word("local");
            if reader.word("function") {
                continue;
            }
            let name = reader.name()?.to_string();
            reader.symbol("=").then_some(())?;
            let value = reader.value()?;
            reader.names.insert(name, value);
        }
        None
    }
}

fn section(value: &Value) -> Option<CalcSection> {
    let table = value.table()?;
    let id = table.items.get(1)?.text()?.to_string();
    let parts = table.items.get(4)?.table()?.items.iter().map(|part| part_data(part.table()?)).collect::<Option<_>>()?;
    let group = table.items.get(2).and_then(Value::number);
    let colour = table.items.get(3).and_then(Value::text).map(str::to_string);
    Some(CalcSection { id, group, colour, parts })
}

fn part_data(part: &Table) -> Option<CalcPart> {
    let label = part.text("label").unwrap_or_default();
    let Some(table) = part.get("data")?.table() else { return Some(CalcPart { label, ..Default::default() }) };
    Some(CalcPart {
        label,
        col_width: table.get("colWidth").and_then(Value::number),
        gate: gate(table),
        extra: table.text("extra"),
        rows: table.items.iter().map(row).collect(),
    })
}

fn row(value: &Value) -> CalcRow {
    let Some(table) = value.table() else { return CalcRow::default() };
    CalcRow {
        label: table.text("label"),
        text_size: table.get("textSize").and_then(Value::number),
        gate: gate(table),
        cells: table.items.iter().map(cell).collect(),
    }
}

fn gate(table: &Table) -> CalcGate {
    let all = |one: &str, list: &str| {
        let listed = table.get(list).map_or(&[][..], Value::items).iter().filter_map(|name| name.text().map(str::to_string));
        table.text(one).into_iter().chain(listed).collect()
    };
    CalcGate {
        flags: all("flag", "flagList"),
        not_flags: all("notFlag", "notFlagList"),
        player_flag: table.text("playerFlag"),
        skill_data: table.text("skillData"),
        not_skill_data: table.text("notSkillData"),
        output: table.text("haveOutput"),
    }
}

fn cell(value: &Value) -> CalcCell {
    CalcCell {
        format: value.table().and_then(|t| t.text("format")),
        sources: value.items().iter().filter_map(Value::table).map(source).collect(),
    }
}

fn source(table: &Table) -> CalcSource {
    let mod_names = match table.get("modName") {
        Some(Value::Text(name)) => vec![name.clone()],
        Some(names) => names.items().iter().filter_map(|name| name.text().map(str::to_string)).collect(),
        None => Vec::new(),
    };
    CalcSource {
        breakdown: table.text("breakdown"),
        mod_names,
        mod_type: table.text("modType"),
        cfg: table.text("cfg"),
        mod_source: table.text("modSource"),
        actor: table.text("actor"),
        enemy: matches!(table.get("enemy"), Some(Value::True)),
        label: table.text("label"),
        gate: gate(table),
        names_rows: matches!(table.get("modName"), Some(Value::Table(_))),
        gear_only: matches!(table.get("gearOnly"), Some(Value::True)),
        not_for_sidebar: matches!(table.get("skipSideBarIndex"), Some(Value::True)),
    }
}

pub(crate) fn colour_texts(globals: &str) -> std::collections::BTreeMap<String, String> {
    let Value::Table(codes) = colour_codes(globals) else { return Default::default() };
    codes.keys.into_iter().filter_map(|(name, code)| Some((name, code.text()?.to_string()))).collect()
}

fn colour_codes(globals: &str) -> Value {
    let mut codes = Table::default();
    for line in globals.lines().map(str::trim) {
        let Some((name, value)) = line.trim_end_matches(',').split_once('=') else { continue };
        let (name, value) = (name.trim(), value.trim());
        let known = codes.get(value.trim_start_matches("colorCodes.")).cloned();
        let value = match value.strip_prefix('"').and_then(|v| v.strip_suffix('"')) {
            Some(code) if code.starts_with("^x") => Some(Value::Text(code.to_string())),
            _ => known,
        };
        if let Some(value) = value {
            codes.keys.push((name.trim_start_matches("colorCodes.").to_string(), value));
        }
    }
    Value::Table(codes)
}

#[derive(Clone, Debug)]
enum Value {
    Text(String),
    Number(f64),
    True,
    Nil,
    Table(Table),
}

#[derive(Clone, Debug, Default)]
struct Table {
    items: Vec<Value>,
    keys: Vec<(String, Value)>,
}

impl Table {
    fn get(&self, name: &str) -> Option<&Value> {
        self.keys.iter().rev().find(|(key, _)| key == name).map(|(_, value)| value)
    }

    fn text(&self, name: &str) -> Option<String> {
        self.get(name)?.text().map(str::to_string)
    }
}

impl Value {
    fn table(&self) -> Option<&Table> {
        match self {
            Value::Table(table) => Some(table),
            _ => None,
        }
    }

    fn number(&self) -> Option<f64> {
        match self {
            Value::Number(number) => Some(*number),
            _ => None,
        }
    }

    fn items(&self) -> &[Value] {
        self.table().map_or(&[], |table| &table.items)
    }

    fn text(&self) -> Option<&str> {
        match self {
            Value::Text(text) => Some(text),
            _ => None,
        }
    }
}

struct Reader<'a> {
    src: &'a str,
    at: usize,
    names: FxHashMap<String, Value>,
}

impl<'a> Reader<'a> {
    fn rest(&self) -> &'a str {
        self.src.get(self.at..).unwrap_or_default()
    }

    /// The next `local` or `return` at the start of a line, which skips the bodies of the helper functions.
    fn find_statement(&self) -> Option<usize> {
        let mut at = self.at;
        for line in self.rest().split_inclusive('\n') {
            let starts_line = at == 0 || self.src.as_bytes().get(at - 1) == Some(&b'\n');
            if starts_line && (line.starts_with("local ") || line.starts_with("return ")) {
                return Some(at);
            }
            at += line.len();
        }
        None
    }

    fn skip_space(&mut self) {
        loop {
            let rest = self.rest();
            let trimmed = rest.trim_start();
            self.at += rest.len() - trimmed.len();
            if let Some(comment) = trimmed.strip_prefix("--[[") {
                self.at += 4 + comment.find("]]").map_or(comment.len(), |end| end + 2);
            } else if trimmed.starts_with("--") {
                self.at += trimmed.find('\n').unwrap_or(trimmed.len());
            } else {
                return;
            }
        }
    }

    fn symbol(&mut self, symbol: &str) -> bool {
        self.skip_space();
        let found = self.rest().starts_with(symbol);
        self.at += if found { symbol.len() } else { 0 };
        found
    }

    fn name(&mut self) -> Option<&'a str> {
        self.skip_space();
        let rest = self.rest();
        let len = rest.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(rest.len());
        let name = rest.get(..len).filter(|name| name.starts_with(|c: char| !c.is_ascii_digit()))?;
        self.at += len;
        Some(name)
    }

    fn word(&mut self, word: &str) -> bool {
        let before = self.at;
        let found = self.name() == Some(word);
        if !found {
            self.at = before;
        }
        found
    }

    fn value(&mut self) -> Option<Value> {
        let mut value = self.operand()?;
        while self.symbol("..") {
            let next = self.operand()?;
            value = Value::Text(format!("{}{}", value.text()?, next.text()?));
        }
        Some(value)
    }

    fn operand(&mut self) -> Option<Value> {
        self.skip_space();
        match self.rest().bytes().next()? {
            b'{' => self.table().map(Value::Table),
            b'"' => self.quoted().map(Value::Text),
            b'0'..=b'9' | b'-' | b'.' => {
                let rest = self.rest();
                let len = rest.find(|c: char| !matches!(c, '0'..='9' | '-' | '.')).unwrap_or(rest.len());
                self.at += len;
                rest[..len].parse().ok().map(Value::Number)
            }
            _ => self.named(),
        }
    }

    fn quoted(&mut self) -> Option<String> {
        let rest = self.rest().strip_prefix('"')?;
        let mut text = String::new();
        let mut chars = rest.char_indices();
        while let Some((at, c)) = chars.next() {
            match c {
                '"' => {
                    self.at += at + 2;
                    return Some(text);
                }
                '\\' => text.push(match chars.next()?.1 {
                    'n' => '\n',
                    't' => '\t',
                    escaped => escaped,
                }),
                _ => text.push(c),
            }
        }
        None
    }

    fn named(&mut self) -> Option<Value> {
        let name = self.name()?;
        match name {
            "true" => return Some(Value::True),
            "false" | "nil" => return Some(Value::Nil),
            "fillConvert" | "fillLeechConvert" => {
                self.symbol("(").then_some(())?;
                let argument = self.quoted()?;
                self.symbol(")").then_some(())?;
                let names = if name == "fillConvert" { conversions(&argument) } else { leech_conversions(&argument) };
                return Some(Value::Table(Table { items: names.into_iter().map(Value::Text).collect(), keys: Vec::new() }));
            }
            _ => {}
        }
        if self.symbol(".") {
            let field = self.name()?;
            return Some(self.names.get(name)?.table()?.get(field).cloned().unwrap_or(Value::Nil));
        }
        self.names.get(name).cloned()
    }

    fn table(&mut self) -> Option<Table> {
        self.symbol("{").then_some(())?;
        let mut table = Table::default();
        while !self.symbol("}") {
            let before = self.at;
            let key = self.name().filter(|_| self.symbol("=") && !self.rest().starts_with('='));
            match key {
                Some(key) => {
                    let value = self.value()?;
                    table.keys.push((key.to_string(), value));
                }
                None => {
                    self.at = before;
                    let value = self.value()?;
                    table.items.push(value);
                }
            }
            if !self.symbol(",") {
                self.symbol(";");
            }
        }
        Some(table)
    }
}

fn conversions(from: &str) -> Vec<String> {
    ["Physical", "Lightning", "Cold", "Fire", "Chaos"]
        .into_iter()
        .flat_map(|to| {
            let mut names = vec![
                format!("Skill{from}DamageConvertTo{to}"),
                format!("SkillDamageGainAs{to}"),
                format!("Skill{from}DamageGainAs{to}"),
                format!("{from}DamageConvertTo{to}"),
                format!("DamageGainAs{to}"),
                format!("{from}DamageGainAs{to}"),
                format!("DamageGainIsOnly{to}"),
            ];
            if to != "Chaos" && to != "Physical" {
                names.extend([format!("ElementalDamageConvertTo{to}"), format!("ElementalDamageGainAs{to}")]);
            }
            names
        })
        .collect()
}

fn leech_conversions(pool: &str) -> Vec<String> {
    let types = ["Physical", "Cold", "Fire", "Lightning", "Elemental", "Chaos"];
    let based_on = types.into_iter().map(|kind| format!("{pool}LeechBasedOn{kind}Damage"));
    based_on.chain(types.into_iter().map(|kind| format!("Condition:No{pool}LeechFrom{kind}Damage"))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_rows_cells_and_sources() {
        let lua = r#"-- header
local fireConvert = fillConvert("Fire")
return {
{ 3, "Hit", 1, colorCodes.FIRE, {{ defaultCollapsed = false, label = "Hit", data = {
	extra = colorCodes.LIFE.."{0:output:Life}",
	flag = "hit",
	--[[{ label = "Hidden" },]]
	{ label = "Fire", haveOutput = "FireHit", notFlagList = { "attack", "totem" }, { }, { format = "{0:mod:1}%", -- comment
		{ modName = { "FireDamage", "Damage" }, modType = "INC", cfg = "weapon1" },
		{ label = "Conversions", modName = fireConvert, enemy = true }, }, },
} }, } },
}"#;
        let globals = "colorCodes = {\n\tMARAUDER = \"^xE05030\",\n}\ncolorCodes.LIFE = colorCodes.MARAUDER\n";
        let grid = CalcSections::from_lua(lua, globals).unwrap();
        let [section] = grid.sections.as_slice() else { panic!("{grid:?}") };
        assert_eq!((section.id.as_str(), section.parts[0].extra.as_deref()), ("Hit", Some("^xE05030{0:output:Life}")));
        let [row] = section.parts[0].rows.as_slice() else { panic!("{section:?}") };
        assert_eq!((section.group, section.colour.as_deref(), &section.parts[0].gate.flags[..]), (Some(1.0), None, &["hit".to_string()][..]));
        assert_eq!((row.label.as_deref(), row.gate.output.as_deref(), row.gate.not_flags.len()), (Some("Fire"), Some("FireHit"), 2));
        assert_eq!((row.cells.len(), row.cells[0].format.as_deref(), row.cells[1].format.as_deref()), (2, None, Some("{0:mod:1}%")));
        let [own, enemy] = row.cells[1].sources.as_slice() else { panic!("{row:?}") };
        assert_eq!((own.mod_names.len(), own.cfg.as_deref(), own.enemy), (2, Some("weapon1"), false));
        assert!(enemy.enemy && enemy.mod_names.contains(&"FireDamageGainAsCold".to_string()));
    }

    #[test]
    fn reads_the_grid_of_both_games() {
        let resources = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src-tauri/resources");
        for game in ["pob", "pob1"] {
            let root = resources.join(game);
            if !root.join("Modules/CalcSections.lua").is_file() {
                continue;
            }
            let grid = CalcSections::load(&root).unwrap();
            let life = grid.sections.iter().find(|section| section.id == "Life").unwrap();
            assert!(life.parts[0].extra.as_deref().is_some_and(|extra| extra.contains("{0:output:Life}")), "{game}");
            let cells = grid.sections.iter().flat_map(|s| &s.parts).flat_map(|p| &p.rows).map(|r| r.cells.len()).sum::<usize>();
            assert!(cells > 500, "{game}: {cells}");
        }
    }
}
