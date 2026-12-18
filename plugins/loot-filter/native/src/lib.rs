//! Edits pinned NeverSink MIT filters by $type/$tier tags, preserving other lines.

mod manifest;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{LazyLock, OnceLock};

use pobredux_plugin_api::{Dir, Game, Host, Plugin, ToolError, ToolOutput, ToolSpec, Topic};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha1::Sha1;
use sha2::{Digest, Sha256};

pub const SOURCE_COMMIT: &str = "8d52bb0f8c2134739cc06bf99bd8d16dda0f1941";
pub const SOURCE_TAG: &str = "1.0.1a";
const REPO: &str = "NeverSinkDev/NeverSink-Filter-for-PoE2";
pub const STYLES: &[&str] = &["default", "darkmode", "vaal", "aura", "cobalt", "mythic", "zen", "nebula", "sunprism"];
pub const COLOURS: &[&str] = &[
    "Red", "Green", "Blue", "Brown", "White", "Yellow", "Cyan", "Grey", "Orange", "Pink", "Purple",
];
pub const SHAPES: &[&str] = &[
    "Circle", "Diamond", "Hexagon", "Square", "Star", "Triangle", "Cross", "Moon", "Raindrop", "Kite", "Pentagon", "UpsideDownHouse",
];
pub const WEAPONS: &[&str] = &[
    "bows", "crossbows", "wands", "foci", "shieldsar", "shieldsarev", "shieldsares", "sceptres", "staves", "spears", "bucklers",
    "onehandmaces", "twohandmaces", "talismans", "quarterstaves", "quivers", "daggers", "onehandswords", "twohandswords", "traps",
];
pub const ARMOURS: &[&str] = &["ar", "ev", "es", "arev", "ares", "eves"];
pub const CLASSES: &[&str] = &[
    "Warrior", "Ranger", "Huntress", "Mercenary", "Witch", "Sorceress", "Monk", "Druid", "Duelist", "Shadow",
];

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct BuildFit {
    pub enabled: bool,
    pub weapons: Vec<String>,
    pub armours: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(untagged)]
pub enum Effect<T> {
    Value(T),
    None(String),
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Beam {
    pub colour: String,
    pub temporary: bool,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Icon {
    pub size: u8,
    pub colour: String,
    pub shape: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Sound {
    pub id: u8,
    pub volume: u16,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Look {
    pub text: Option<[u8; 4]>,
    pub border: Option<[u8; 4]>,
    pub background: Option<[u8; 4]>,
    pub font_size: Option<u8>,
    pub beam: Option<Effect<Beam>>,
    pub icon: Option<Effect<Icon>>,
    pub sound: Option<Effect<Sound>>,
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct TierOverride {
    pub show: Option<bool>,
    #[serde(flatten)]
    pub look: Look,
}

impl<'de> Deserialize<'de> for TierOverride {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        use serde::de::Error;
        let mut value = Value::deserialize(deserializer)?;
        let fields = value.as_object_mut().ok_or_else(|| D::Error::custom("Expected a tier override object"))?;
        let show = serde_json::from_value(fields.remove("show").unwrap_or(Value::Null)).map_err(D::Error::custom)?;
        let look = serde_json::from_value(value).map_err(D::Error::custom)?;
        Ok(Self { show, look })
    }
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Rule {
    pub name: String,
    pub action: String,
    #[serde(default)]
    pub base_types: Vec<String>,
    #[serde(default)]
    pub classes: Vec<String>,
    pub rarity: Option<String>,
    pub min_item_level: Option<u8>,
    #[serde(default)]
    pub look: Look,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct Settings {
    pub strictness: u8,
    pub style: String,
    pub build_fit: BuildFit,
    pub tiers: BTreeMap<String, TierOverride>,
    pub rules: Vec<Rule>,
    pub folder: Option<String>,
    pub file_name: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            strictness: 2,
            style: "default".into(),
            build_fit: BuildFit::default(),
            tiers: BTreeMap::new(),
            rules: Vec::new(),
            folder: None,
            file_name: "PoB Redux.filter".into(),
        }
    }
}

fn valid_text(s: &str) -> bool {
    !s.trim().is_empty() && s.len() <= 200 && !s.chars().any(char::is_control)
}

fn valid_filter_text(s: &str) -> bool {
    valid_text(s) && !s.contains(['"', '\\'])
}

fn validate_effect<T>(effect: &Option<Effect<T>>, check: impl Fn(&T) -> bool) -> bool {
    match effect {
        None => true,
        Some(Effect::None(s)) => s == "none",
        Some(Effect::Value(v)) => check(v),
    }
}

impl Look {
    fn validate(&self) -> Result<(), String> {
        let valid_icon = |icon: &Icon| {
            icon.size <= 2 && COLOURS.contains(&icon.colour.as_str()) && SHAPES.contains(&icon.shape.as_str())
        };
        if self.font_size.is_some_and(|n| !(18..=45).contains(&n))
            || !validate_effect(&self.beam, |b| COLOURS.contains(&b.colour.as_str()))
            || !validate_effect(&self.icon, valid_icon)
            || !validate_effect(&self.sound, |s| (1..=16).contains(&s.id) && s.volume <= 300)
        {
            return Err("Invalid look: font 18–45, sound 1–16 / volume 0–300, icon size 0–2; use a listed colour and shape, or none".into());
        }
        Ok(())
    }
}

impl Settings {
    pub fn validate(&self) -> Result<(), String> {
        if self.strictness > 6 || !STYLES.contains(&self.style.as_str()) {
            return Err("Choose strictness 0–6 and a supported style".into());
        }
        if self.build_fit.weapons.iter().any(|s| !WEAPONS.contains(&s.as_str()))
            || self.build_fit.armours.iter().any(|s| !ARMOURS.contains(&s.as_str()))
        {
            return Err("Unknown build-fit type".into());
        }
        if !valid_text(&self.file_name)
            || self.file_name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|'])
            || !self.file_name.ends_with(".filter")
            || self.file_name.starts_with('.')
        {
            return Err("Use a file name ending in .filter without a directory".into());
        }
        if let Some(folder) = &self.folder {
            let path = Path::new(folder);
            let online = path.components().any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case("OnlineFilters"));
            if !path.is_absolute() || online {
                return Err("Choose an absolute local filter folder outside OnlineFilters".into());
            }
        }
        if self.tiers.len() > 2000 || self.rules.len() > 200 {
            return Err("Too many filter overrides".into());
        }
        for (key, tier) in &self.tiers {
            if !valid_text(key) || key.split('|').count() != 2 || key.split('|').any(|s| !valid_text(s)) {
                return Err("Tier keys must be type|tier from get_loot_filter".into());
            }
            tier.look.validate()?;
        }
        let mut names = BTreeSet::new();
        for rule in &self.rules {
            if !valid_filter_text(&rule.name) || rule.base_types.iter().chain(&rule.classes).any(|s| !valid_filter_text(s)) {
                return Err("Rule names, BaseType and Class must be nonempty single-line text without quotes or backslashes".into());
            }
            if !names.insert(&rule.name) || !["show", "hide", "highlight"].contains(&rule.action.as_str()) {
                return Err("Rules need unique names and action show, hide or highlight".into());
            }
            if rule.base_types.len() + rule.classes.len() > 200 {
                return Err("Too many BaseType or Class values".into());
            }
            if rule.base_types.is_empty() && rule.classes.is_empty() && rule.rarity.is_none() && rule.min_item_level.is_none() {
                return Err("Each rule needs at least one item condition".into());
            }
            if rule.rarity.as_ref().is_some_and(|s| !["Normal", "Magic", "Rare", "Unique"].contains(&s.as_str())) {
                return Err("Rarity must be Normal, Magic, Rare or Unique".into());
            }
            rule.look.validate()?;
        }
        Ok(())
    }
}

#[derive(Debug)]
struct Block {
    start: usize,
    end: usize,
    group: String,
    tier: String,
}

fn action(line: &str) -> Option<&str> {
    let head = line.trim_start().split('#').next()?.trim();
    ["Show", "Hide", "Minimal"].into_iter().find(|s| head == *s)
}

fn tag(line: &str, name: &str) -> String {
    line.split_once('#')
        .and_then(|(_, comment)| comment.split_whitespace().find_map(|s| s.strip_prefix(name)))
        .unwrap_or("")
        .to_string()
}

fn blocks(lines: &[&str]) -> Vec<Block> {
    let mut out: Vec<Block> = Vec::new();
    let mut active = false;
    for (i, line) in lines.iter().enumerate() {
        if action(line).is_some() {
            if active {
                out.last_mut().unwrap().end = i;
            }
            out.push(Block {
                start: i,
                end: lines.len(),
                group: tag(line, "$type->"),
                tier: tag(line, "$tier->"),
            });
            active = true;
        } else if active && line.trim_start().starts_with('#') && i > 0 && lines[i - 1].trim().is_empty() {
            out.last_mut().unwrap().end = i;
            active = false;
        }
    }
    out
}

fn directive(line: &str) -> &str {
    line.split_whitespace().next().unwrap_or("")
}

fn set_line(lines: &mut Vec<String>, names: &[&str], value: String, newline: &str) {
    let first = lines.iter().position(|l| names.contains(&directive(l)));
    let indentation = first.map(|i| {
        lines[i].chars().take_while(|c| c.is_whitespace() && *c != '\r' && *c != '\n').collect::<String>()
    }).unwrap_or_else(|| "\t".into());
    let at = first.unwrap_or_else(|| {
        lines.iter().rposition(|l| !l.trim().is_empty()).map(|i| i + 1).unwrap_or(lines.len())
    });
    lines.retain(|l| !names.contains(&directive(l)));
    let at = at.min(lines.len());
    if at > 0 && !lines[at - 1].ends_with('\n') {
        lines[at - 1].push_str(newline);
    }
    lines.insert(at, format!("{indentation}{value}{newline}"));
}

fn apply_look(lines: &mut Vec<String>, look: &Look, newline: &str) {
    let colours = [("SetTextColor", look.text), ("SetBorderColor", look.border), ("SetBackgroundColor", look.background)];
    for (name, colour) in colours {
        if let Some(c) = colour {
            set_line(lines, &[name], format!("{name} {} {} {} {}", c[0], c[1], c[2], c[3]), newline);
        }
    }
    if let Some(size) = look.font_size {
        set_line(lines, &["SetFontSize"], format!("SetFontSize {size}"), newline);
    }
    if let Some(effect) = &look.beam {
        let line = match effect {
            Effect::None(_) => "PlayEffect None".into(),
            Effect::Value(beam) => {
                let temporary = if beam.temporary {
                    " Temp"
                } else {
                    ""
                };
                format!("PlayEffect {}{temporary}", beam.colour)
            }
        };
        set_line(lines, &["PlayEffect"], line, newline);
    }
    if let Some(effect) = &look.icon {
        let line = match effect {
            Effect::None(_) => "MinimapIcon -1".into(),
            Effect::Value(icon) => format!("MinimapIcon {} {} {}", icon.size, icon.colour, icon.shape),
        };
        set_line(lines, &["MinimapIcon"], line, newline);
    }
    if let Some(effect) = &look.sound {
        let line = match effect {
            Effect::None(_) => "PlayAlertSound None".into(),
            Effect::Value(sound) => format!("PlayAlertSound {} {}", sound.id, sound.volume),
        };
        let names = ["PlayAlertSound", "PlayAlertSoundPositional", "CustomAlertSound", "CustomAlertSoundOptional"];
        set_line(lines, &names, line, newline);
    }
}

fn rule_block(rule: &Rule, newline: &str) -> String {
    let action = if rule.action == "hide" {
        "Hide"
    } else {
        "Show"
    };
    let mut lines = vec![format!("{action} # PoB Redux: {}{newline}", rule.name)];
    for (name, values) in [("BaseType", &rule.base_types), ("Class", &rule.classes)] {
        if !values.is_empty() {
            let quoted = values.iter().map(|s| format!("\"{s}\"")).collect::<Vec<_>>().join(" ");
            lines.push(format!("\t{name} == {quoted}{newline}"));
        }
    }
    if let Some(rarity) = &rule.rarity {
        lines.push(format!("\tRarity == {rarity}{newline}"));
    }
    if let Some(level) = rule.min_item_level {
        lines.push(format!("\tItemLevel >= {level}{newline}"));
    }
    if rule.action == "highlight" {
        let highlight = Look {
            font_size: Some(45),
            border: Some([255, 255, 255, 255]),
            beam: Some(Effect::Value(Beam { colour: "White".into(), temporary: false })),
            icon: Some(Effect::Value(Icon { size: 0, colour: "White".into(), shape: "Star".into() })),
            ..Look::default()
        };
        apply_look(&mut lines, &highlight, newline);
    }
    apply_look(&mut lines, &rule.look, newline);
    lines.push(newline.into());
    lines.concat()
}

pub fn apply(source: &str, settings: &Settings) -> String {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let newline = if source.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut changes = BTreeMap::new();
    for block in blocks(&lines) {
        let mut body: Vec<String> = lines[block.start..block.end].iter().map(|s| s.to_string()).collect();
        let mut shown = None;
        if settings.build_fit.enabled {
            let weapon_group = ["leveling->rare->weapons", "leveling->normalmagic->weapons"].contains(&block.group.as_str());
            let armour_group = ["leveling->rare->armours", "leveling->normalmagic->armours"].contains(&block.group.as_str());
            let selected = if weapon_group && WEAPONS.contains(&block.tier.as_str()) {
                Some(settings.build_fit.weapons.contains(&block.tier))
            } else if armour_group && ARMOURS.contains(&block.tier.as_str()) {
                Some(settings.build_fit.armours.contains(&block.tier))
            } else {
                None
            };
            match selected {
                Some(true) => {
                    let size = read_look(&body.iter().map(String::as_str).collect::<Vec<_>>()).font_size.unwrap_or(32);
                    let look = Look { font_size: Some((size + 4).min(45)), ..Look::default() };
                    apply_look(&mut body, &look, newline);
                }
                Some(false) => shown = Some(false),
                None => {}
            }
        }
        if let Some(tier) = settings.tiers.get(&format!("{}|{}", block.group, block.tier)) {
            if tier.show.is_some() {
                shown = tier.show;
            }
            apply_look(&mut body, &tier.look, newline);
        }
        if let Some(shown) = shown {
            let old = action(&body[0]).unwrap();
            let action = if shown {
                "Show"
            } else {
                "Hide"
            };
            body[0] = body[0].replacen(old, action, 1);
        }
        changes.insert(block.start, (block.end, body.concat()));
    }
    let insert = lines.iter().position(|line| line.contains("OVERRIDE AREA")).map(|i| {
        if lines.get(i + 1).is_some_and(|line| line.starts_with("#====")) {
            i + 2
        } else {
            i + 1
        }
    }).unwrap_or(0);
    let custom = settings.rules.iter().map(|r| rule_block(r, newline)).collect::<String>();
    let mut out = String::new();
    let mut i = 0;
    while i < lines.len() {
        if i == insert && !custom.is_empty() {
            out.push_str(newline);
            out.push_str(&custom);
        }
        if let Some((end, text)) = changes.get(&i) {
            out.push_str(text);
            i = *end;
        } else {
            out.push_str(lines[i]);
            i += 1;
        }
    }
    if lines.is_empty() {
        out.push_str(&custom);
    }
    out
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Condition {
    pub key: String,
    pub op: String,
    pub values: Vec<String>,
}

struct Checks {
    conditions: Vec<Condition>,
    bases: Option<Condition>,
    classes: Option<Condition>,
    rule: Option<String>,
    continues: bool,
}

static TOKEN: LazyLock<regex::Regex> = LazyLock::new(|| regex::Regex::new(r#""([^"]*)"|(\S+)"#).unwrap());

fn checks(lines: &[&str]) -> Checks {
    let mut conditions: Vec<Condition> = Vec::new();
    let mut continues = false;
    for line in lines.iter().skip(1) {
        let mut tokens = TOKEN
            .captures_iter(line.split('#').next().unwrap_or(""))
            .map(|found| found.get(1).or(found.get(2)).map_or("", |text| text.as_str()).to_string());
        let Some(key) = tokens.next() else { continue };
        if key == "Continue" {
            continues = true;
        }
        if key == "Continue" || ["Set", "Play", "Custom", "Disable", "Enable", "Minimap"].iter().any(|action| key.starts_with(action)) {
            continue;
        }
        let mut values: Vec<String> = tokens.collect();
        let op = match values.first().map(String::as_str) {
            Some("==" | "=" | "!=" | "!" | "<=" | ">=" | "<" | ">") => values.remove(0),
            _ => String::new(),
        };
        conditions.push(Condition { key, op, values });
    }
    let bases = conditions.iter().position(|c| c.key == "BaseType").map(|at| conditions.remove(at));
    let classes = conditions.iter().find(|c| c.key == "Class").cloned();
    if bases.is_some() {
        conditions.retain(|c| c.key != "Class");
    }
    let rule = lines.first().and_then(|line| line.split_once("# PoB Redux: ")).map(|(_, name)| name.trim().to_string());
    Checks { conditions, bases, classes, rule, continues }
}

fn lists(condition: &Condition, name: &str) -> bool {
    let name = name.to_lowercase();
    condition.values.iter().any(|value| {
        let value = value.to_lowercase();
        match condition.op.as_str() {
            "==" | "=" => value == name,
            "!=" | "!" => false,
            _ => name.contains(&value),
        }
    })
}

fn read_look(lines: &[&str]) -> Look {
    let mut look = Look::default();
    for line in lines {
        let parts: Vec<&str> = line.split('#').next().unwrap_or("").split_whitespace().collect();
        let colour = || -> Option<[u8; 4]> {
            Some([
                parts.get(1)?.parse().ok()?,
                parts.get(2)?.parse().ok()?,
                parts.get(3)?.parse().ok()?,
                parts.get(4).and_then(|s| s.parse().ok()).unwrap_or(255),
            ])
        };
        match parts.first().copied().unwrap_or("") {
            "SetTextColor" => look.text = colour(),
            "SetBorderColor" => look.border = colour(),
            "SetBackgroundColor" => look.background = colour(),
            "SetFontSize" => look.font_size = parts.get(1).and_then(|s| s.parse().ok()),
            "PlayEffect" if parts.len() >= 2 => {
                look.beam = Some(match parts[1] {
                    "None" => Effect::None("none".into()),
                    colour => Effect::Value(Beam { colour: colour.into(), temporary: parts.get(2) == Some(&"Temp") }),
                });
            }
            "MinimapIcon" if parts.len() >= 2 => {
                look.icon = if parts[1] == "-1" {
                    Some(Effect::None("none".into()))
                } else if parts.len() >= 4 {
                    Some(Effect::Value(Icon {
                        size: parts[1].parse().unwrap_or(0),
                        colour: parts[2].into(),
                        shape: parts[3].into(),
                    }))
                } else {
                    None
                };
            }
            "PlayAlertSound" | "PlayAlertSoundPositional" if parts.len() >= 2 => {
                look.sound = Some(match parts[1] {
                    "None" => Effect::None("none".into()),
                    id => Effect::Value(Sound {
                        id: id.parse().unwrap_or(1),
                        volume: parts.get(2).and_then(|s| s.parse().ok()).unwrap_or(50),
                    }),
                });
            }
            _ => {}
        }
    }
    look
}

pub fn tidy(tag: &str) -> String {
    match tag {
        "s" | "a" | "b" | "c" | "d" | "e" => tag.to_uppercase(),
        "supplymagic" => "Magic supplies".into(),
        "supplieslow" => "Scrolls and shards".into(),
        "ar" => "Armour".into(),
        "ev" => "Evasion".into(),
        "es" => "Energy shield".into(),
        "arev" => "Armour / Evasion".into(),
        "ares" => "Armour / Energy shield".into(),
        "eves" => "Evasion / Energy shield".into(),
        _ => tag.replace("->", " / ").replace(['_', '-'], " "),
    }
}

fn section_id(group: &str) -> &'static str {
    if group.starts_with("fragments") || group.starts_with("relics") || group.starts_with("splinter")
        || group == "currency->splinter" || group.starts_with("currency->splinter->")
    {
        "fragments"
    } else if group == "currency" || group.starts_with("currency->") {
        "currency"
    } else if group.starts_with("unique") {
        "uniques"
    } else if group.starts_with("waystone") || group.starts_with("maplike") || group.starts_with("miscmapitems") {
        "waystones"
    } else if group == "gems" || group.starts_with("gems->") {
        "gems"
    } else if group == "sockets" || group.starts_with("sockets->") {
        "socketables"
    } else if group.starts_with("jewels") {
        "jewels"
    } else if ["endgame->flasks", "endgame->charms", "leveling->flasks", "leveling->charms"]
        .iter().any(|family| group == *family || group.starts_with(&format!("{family}->")))
    {
        "flasks"
    } else if group == "gold" {
        "gold"
    } else if group == "leveling" || group.starts_with("leveling->") || group.starts_with("decorators->leveling") {
        "campaign"
    } else if group == "hidelayer" || group.starts_with("hidelayer->") {
        "hiding"
    } else if ["rr", "ut", "exotic", "exoticbases", "exoticmods", "chancing", "endgame", "decorators", "rare"]
        .iter().any(|family| group == *family || group.starts_with(&format!("{family}->")))
    {
        "endgame"
    } else {
        "league"
    }
}

#[derive(Serialize)]
pub struct Tier {
    pub section: &'static str,
    pub r#type: String,
    pub tier: String,
    pub label: String,
    pub shown: bool,
    pub look: Look,
    pub item_count: usize,
    pub base_types: Vec<String>,
    pub conditions: Vec<Condition>,
}

pub fn groups(source: &str) -> Vec<Tier> {
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let mut tiers: BTreeMap<String, Tier> = BTreeMap::new();
    let quoted = regex::Regex::new(r#""([^"\r\n]*)""#).unwrap();
    for block in blocks(&lines) {
        if block.group.is_empty() || block.tier.is_empty() {
            continue;
        }
        let entry = tiers.entry(format!("{}|{}", block.group, block.tier)).or_insert_with(|| Tier {
            section: section_id(&block.group),
            label: tidy(&block.tier),
            r#type: block.group.clone(),
            tier: block.tier.clone(),
            shown: action(lines[block.start]) != Some("Hide"),
            look: read_look(&lines[block.start..block.end]),
            item_count: 0,
            base_types: Vec::new(),
            conditions: checks(&lines[block.start..block.end]).conditions,
        });
        for line in &lines[block.start..block.end] {
            if directive(line) == "BaseType" {
                for capture in quoted.captures_iter(line.split('#').next().unwrap_or("")) {
                    let name = capture[1].to_string();
                    if !entry.base_types.contains(&name) {
                        entry.base_types.push(name);
                    }
                }
            }
        }
    }
    for tier in tiers.values_mut() {
        tier.item_count = tier.base_types.len();
    }
    tiers.into_values().collect()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Base {
    pub class: String,
    pub armour: bool,
    pub evasion: bool,
    pub energy_shield: bool,
}

pub type Bases = BTreeMap<String, Base>;

const ITEM_CLASSES: &[(&str, &str)] = &[
    ("Amulet", "Amulets"), ("Belt", "Belts"), ("Body Armour", "Body Armours"), ("Boots", "Boots"), ("Gloves", "Gloves"), ("Helmet", "Helmets"),
    ("Bow", "Bows"), ("Charm", "Charms"), ("Crossbow", "Crossbows"), ("Dagger", "Daggers"), ("Fishing Rod", "Fishing Rods"),
    ("Flask: Life", "Life Flasks"), ("Flask: Mana", "Mana Flasks"), ("Focus", "Foci"), ("Jewel", "Jewels"), ("One Hand Mace", "One Hand Maces"),
    ("One Hand Sword", "One Hand Swords"), ("Prospero's Coin", "Coin"), ("Quiver", "Quivers"), ("Ring", "Rings"), ("Sceptre", "Sceptres"),
    ("Shield: Armour", "Tower Shields"), ("Shield: Armour/Energy Shield", "Crest Shields"), ("Shield: Armour/Evasion", "Targes"),
    ("Shield: Evasion", "Bucklers"), ("Spear", "Spears"), ("Staff", "Staves"), ("Staff: Warstaff", "Quarterstaves"), ("Talisman", "Talismans"),
    ("Trap", "Traps"), ("Two Hand Mace", "Two Hand Maces"), ("Two Hand Sword", "Two Hand Swords"), ("Wand", "Wands"),
];

pub fn read_bases(list: &Value) -> Bases {
    let mut out = Bases::new();
    for (kind, items) in list["bases"].as_object().into_iter().flatten() {
        let (family, defences) = kind.split_once(": ").unwrap_or((kind, ""));
        let class = |name: &str| ITEM_CLASSES.iter().find(|(kind, _)| *kind == name).map(|(_, class)| class.to_string());
        let Some(class) = class(kind).or_else(|| class(family)) else { continue };
        let has = |name: &str| defences.split('/').any(|part| part == name);
        for name in items.as_array().into_iter().flatten().filter_map(|item| item["name"].as_str()) {
            out.insert(name.to_string(), Base { class: class.clone(), armour: has("Armour"), evasion: has("Evasion"), energy_shield: has("Energy Shield") });
        }
    }
    out
}

fn item_bases(host: &dyn Host) -> &'static Bases {
    static CACHE: OnceLock<Bases> = OnceLock::new();
    static EMPTY: Bases = Bases::new();
    if let Some(bases) = CACHE.get() {
        return bases;
    }
    match host.engine("craft_bases", json!({})).map(|list| read_bases(&list)) {
        Ok(bases) if !bases.is_empty() => CACHE.get_or_init(|| bases),
        _ => &EMPTY,
    }
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Step {
    pub rule: Option<String>,
    pub r#type: String,
    pub tier: String,
    pub shown: bool,
    pub normal: bool,
    pub conditions: Vec<Condition>,
}

#[derive(Debug, PartialEq, Serialize)]
pub struct Found {
    pub name: String,
    pub class: String,
    pub is_class: bool,
    /// The class has items with tiers of their own, so this is what happens to the others.
    pub is_rest: bool,
    pub by_rarity: bool,
    pub by_area: bool,
    pub steps: Vec<Step>,
}

pub struct Loot<'a> {
    pub rarity: &'a str,
    pub maps: bool,
}

const RARITIES: &[&str] = &["Normal", "Magic", "Rare", "Unique"];

enum Fits {
    Yes,
    No,
    Special,
}

fn compare(op: &str, left: i64, right: i64) -> bool {
    match op {
        ">=" => left >= right,
        "<=" => left <= right,
        ">" => left > right,
        "<" => left < right,
        "!=" | "!" => left != right,
        _ => left == right,
    }
}

fn fits(condition: &Condition, drop: &Loot, base: Option<&Base>) -> Fits {
    let yes = |met: bool| if met { Fits::Yes } else { Fits::No };
    let usual = |met: bool| if met { Fits::Yes } else { Fits::Special };
    let Condition { key, op, values } = condition;
    let number = values.last().and_then(|value| value.parse::<i64>().ok());
    let rank = |name: &str| RARITIES.iter().position(|rarity| *rarity == name).map_or(-1, |at| at as i64);
    match (key.as_str(), number, base) {
        ("Rarity", ..) => yes(values.iter().any(|value| compare(op, rank(drop.rarity), rank(value)))),
        ("AlwaysShow", ..) => yes(values.iter().any(|value| value == "False")),
        ("Corrupted" | "Mirrored" | "Identified" | "TwiceCorrupted" | "AnyEnchantment" | "HasVaalUniqueMod" | "IsVaalUnique", ..) => {
            usual(values.iter().any(|value| value == "False"))
        }
        ("Quality" | "Sockets", Some(number), _) => usual(compare(op, 0, number)),
        ("StackSize" | "UnidentifiedItemTier", Some(number), _) => usual(compare(op, 1, number)),
        ("BaseArmour", Some(number), Some(base)) => yes(compare(op, base.armour.into(), number)),
        ("BaseEvasion", Some(number), Some(base)) => yes(compare(op, base.evasion.into(), number)),
        ("BaseEnergyShield", Some(number), Some(base)) => yes(compare(op, base.energy_shield.into(), number)),
        _ => Fits::Special,
    }
}

struct Wanted<'a> {
    name: &'a str,
    is_class: bool,
    is_rest: bool,
    class: &'a str,
    base: Option<&'a Base>,
    gear: bool,
}

fn trace(lines: &[&str], blocks: &[(Block, Checks)], item: &Wanted, drop: &Loot) -> Option<Found> {
    let (first, last) = if drop.maps { (65, 100) } else { (1, 64) };
    let mut left: BTreeSet<i64> = (first..=last).collect();
    let mut out: Vec<Step> = Vec::new();
    let mut special: Vec<(BTreeSet<i64>, Vec<Condition>)> = Vec::new();
    let (mut by_rarity, mut by_area) = (false, false);
    let mut own = !item.is_class;
    for (block, checks) in blocks {
        let by_class = checks.classes.as_ref().is_none_or(|classes| if item.class.is_empty() { checks.bases.is_some() } else { lists(classes, item.class) });
        let by_base = checks.bases.as_ref().is_none_or(|bases| !item.is_class && lists(bases, item.name));
        let broad = checks.bases.is_none() && checks.classes.is_none() && !checks.conditions.is_empty();
        if checks.continues || !by_class || !by_base || (broad && !item.gear) {
            continue;
        }
        let is_level = |c: &&Condition| c.key == "ItemLevel" || c.key == "AreaLevel";
        by_rarity |= checks.conditions.iter().any(|c| c.key == "Rarity");
        by_area |= checks.conditions.iter().any(|c| is_level(&c));
        let levels: Vec<(&Condition, i64)> = checks.conditions.iter().filter(is_level)
            .filter_map(|c| Some((c, c.values.last()?.parse().ok()?)))
            .collect();
        let open: BTreeSet<i64> = (first..=last).filter(|level| levels.iter().all(|(c, n)| compare(&c.op, *level, *n))).collect();
        let caught: BTreeSet<i64> = open.intersection(&left).copied().collect();
        let mut unusual = Vec::new();
        let mut possible = !caught.is_empty();
        for condition in checks.conditions.iter().filter(|c| !is_level(c) && c.key != "Class") {
            match fits(condition, drop, item.base) {
                Fits::Yes => {}
                Fits::No => possible = false,
                Fits::Special => unusual.push(condition.clone()),
            }
        }
        let covered = !unusual.is_empty()
            && special.iter().any(|(levels, earlier)| open.is_subset(levels) && earlier.iter().all(|c| unusual.contains(c)));
        if !possible || covered {
            continue;
        }
        let normal = unusual.is_empty();
        own |= normal && checks.classes.is_some();
        let shown_levels = if normal { &caught } else { &open };
        let mut conditions = unusual.clone();
        let key = if levels.iter().any(|(c, _)| c.key == "ItemLevel") { "ItemLevel" } else { "AreaLevel" };
        for (op, level, edge) in [(">=", shown_levels.first(), first), ("<=", shown_levels.last(), last)] {
            if let Some(level) = level.filter(|level| **level != edge) {
                conditions.push(Condition { key: key.into(), op: op.into(), values: vec![level.to_string()] });
            }
        }
        out.push(Step {
            rule: checks.rule.clone(),
            r#type: block.group.clone(),
            tier: block.tier.clone(),
            shown: action(lines[block.start]) != Some("Hide"),
            normal,
            conditions,
        });
        if normal {
            left.retain(|level| !caught.contains(level));
            if left.is_empty() {
                break;
            }
        } else {
            special.push((open, unusual));
        }
    }
    own.then(|| Found {
        name: item.name.into(),
        class: item.class.into(),
        is_class: item.is_class,
        is_rest: item.is_rest,
        by_rarity,
        by_area,
        steps: out,
    })
}

pub fn find(source: &str, query: &str, bases: &Bases, drop: &Loot, limit: usize) -> Vec<Found> {
    let query = query.trim().to_lowercase();
    if query.chars().count() < 2 {
        return Vec::new();
    }
    let lines: Vec<&str> = source.split_inclusive('\n').collect();
    let blocks: Vec<(Block, Checks)> = blocks(&lines)
        .into_iter()
        .map(|block| {
            let checks = checks(&lines[block.start..block.end]);
            (block, checks)
        })
        .filter(|(block, checks)| checks.rule.is_some() || !block.group.is_empty())
        .collect();
    let mut class_of: BTreeMap<&str, &str> = BTreeMap::new();
    let mut names: BTreeSet<&str> = BTreeSet::new();
    let mut classes: BTreeSet<&str> = BTreeSet::new();
    let mut gear: BTreeSet<&str> = BTreeSet::new();
    let mut named: BTreeSet<&str> = BTreeSet::new();
    for (_, checks) in blocks.iter().filter(|(_, checks)| checks.rule.is_none()) {
        let own = checks.classes.as_ref().filter(|c| c.op == "==").map_or(&[][..], |c| &c.values);
        classes.extend(own.iter().map(String::as_str));
        if checks.conditions.iter().any(|c| c.key == "Rarity") {
            gear.extend(own.iter().map(String::as_str));
        }
        if let Some(list) = checks.bases.as_ref().filter(|c| c.op == "==") {
            named.extend(own.iter().map(String::as_str));
            names.extend(list.values.iter().map(String::as_str));
            if let [class] = own {
                class_of.extend(list.values.iter().map(|base| (base.as_str(), class.as_str())));
            }
        }
    }
    for (name, base) in bases.iter().filter(|(_, base)| classes.contains(base.class.as_str())) {
        names.insert(name);
        named.insert(&base.class);
        class_of.insert(name, &base.class);
    }
    let rank = |name: &str| {
        let name = name.to_lowercase();
        if name == query { 0 } else if name.starts_with(&query) { 1 } else if name.contains(&query) { 2 } else { 3 }
    };
    let class_of = |name: &str| class_of.get(name).copied().unwrap_or_default();
    let mut items: Vec<(usize, usize, &str)> = names
        .iter()
        .filter(|name| rank(name) < 3 || rank(class_of(name)) < 3)
        .map(|name| (rank(name), name.len(), *name))
        .collect();
    items.sort();
    let items = items.into_iter().take(limit).map(|(_, _, name)| {
        let class = class_of(name);
        Wanted { name, is_class: false, is_rest: false, class, base: bases.get(name), gear: gear.contains(class) }
    });
    let rest = classes.iter().filter(|name| rank(name) < 3).map(|name| {
        Wanted { name, is_class: true, is_rest: named.contains(name), class: name, base: None, gear: gear.contains(name) }
    });
    items.chain(rest).filter_map(|item| trace(&lines, &blocks, &item, drop)).collect()
}

pub fn class_fit(class: &str) -> BuildFit {
    let (weapons, armours): (&[&str], &[&str]) = match class {
        "Warrior" => (&["onehandmaces", "twohandmaces", "shieldsar"], &["ar"]),
        "Ranger" => (&["bows", "quivers"], &["ev"]),
        "Huntress" => (&["spears", "bucklers"], &["ev"]),
        "Mercenary" => (&["crossbows"], &["arev"]),
        "Witch" => (&["wands", "sceptres", "foci"], &["es"]),
        "Monk" => (&["quarterstaves"], &["eves"]),
        "Druid" => (&["talismans", "staves"], &["ares"]),
        "Duelist" => (&["onehandmaces", "twohandmaces", "spears", "shieldsarev"], &["arev"]),
        "Shadow" => (&["wands", "quarterstaves", "foci"], &["eves"]),
        _ => (&["wands", "staves", "foci"], &["es"]),
    };
    BuildFit {
        enabled: false,
        weapons: weapons.iter().map(|s| s.to_string()).collect(),
        armours: armours.iter().map(|s| s.to_string()).collect(),
    }
}

fn detected(class: Option<&str>, fit: BuildFit) -> Value {
    json!({ "class": class, "build_fit": fit, "classes": CLASSES, "weapons": WEAPONS, "armours": ARMOURS })
}

pub fn detect(call: impl Fn(&str, Value) -> Result<Value, String>) -> Value {
    let status = call("ping", Value::Null).unwrap_or(Value::Null);
    if status.get("buildLoaded").and_then(Value::as_bool) != Some(true) {
        return detected(None, BuildFit::default());
    }
    let Ok(build) = call("get_build", Value::Null) else {
        return detected(None, BuildFit::default());
    };
    let class = build.get("className").or_else(|| build.get("class")).and_then(Value::as_str);
    let mut fit = class.map(class_fit).unwrap_or_default();
    let mut weapons = BTreeSet::new();
    let slots = call("list_slots", Value::Null).unwrap_or(Value::Null);
    let items = call("get_items", Value::Null).unwrap_or(Value::Null);
    for item in items.get("items").and_then(Value::as_array).into_iter().flatten() {
        let equipped = slots.get("slots").and_then(Value::as_array).into_iter().flatten().find(|slot| {
            slot.get("itemId") == item.get("id")
                && slot.get("inactive").and_then(Value::as_bool) != Some(true)
                && slot.get("shown").and_then(Value::as_bool) != Some(false)
        });
        let slot = equipped.and_then(|s| s.get("slot")).and_then(Value::as_str).unwrap_or("");
        let weapon = ["Weapon 1", "Weapon 2", "Weapon 1 Swap", "Weapon 2 Swap"].contains(&slot);
        let item_type = item.get("type").and_then(Value::as_str).unwrap_or("");
        if weapon {
            add_weapon(&mut weapons, item_type);
        }
        let family = if slot == "Body Armour" {
            Some("Body Armour")
        } else if weapon && item_type == "Shield" {
            Some("Shield")
        } else {
            None
        };
        if let Some(family) = family {
            let bases = call("list_bases", json!({ "type": family, "query": item.get("baseName"), "limit": 100 }))
                .unwrap_or(Value::Null);
            let base = bases.get("bases").and_then(Value::as_array).into_iter().flatten()
                .find(|base| base.get("name") == item.get("baseName"));
            if let Some(base) = base {
                let armour = base.get("armour").unwrap_or(&Value::Null);
                let has = |key| armour.get(key).and_then(Value::as_f64).is_some_and(|v| v > 0.0);
                let tier = match (has("armour"), has("evasion"), has("energyShield")) {
                    (true, true, false) => "arev",
                    (true, false, true) => "ares",
                    (false, true, true) => "eves",
                    (true, false, false) => "ar",
                    (false, true, false) => "ev",
                    (false, false, true) => "es",
                    _ => "",
                };
                if family == "Body Armour" && !tier.is_empty() {
                    fit.armours = vec![tier.into()];
                }
                if family == "Shield" && ["ar", "arev", "ares"].contains(&tier) {
                    weapons.remove("shieldsar");
                    weapons.insert(format!("shields{tier}"));
                }
            }
        }
    }
    let summary = call("build_summary", Value::Null).unwrap_or(Value::Null);
    if let Some(main) = summary.get("mainSkill").and_then(Value::as_str) {
        let gems = call("list_gems", json!({ "query": main, "limit": 100, "maxLevel": 0 })).unwrap_or(Value::Null);
        let matching = gems.get("gems").and_then(Value::as_array).into_iter().flatten()
            .filter(|gem| gem.get("name").and_then(Value::as_str) == Some(main));
        for gem in matching {
            for weapon in gem.get("weapon").and_then(Value::as_str).unwrap_or("").split(',') {
                add_weapon(&mut weapons, weapon);
            }
        }
    }
    if !weapons.is_empty() {
        fit.weapons = weapons.into_iter().collect();
    }
    detected(class, fit)
}

fn add_weapon(out: &mut BTreeSet<String>, weapon: &str) {
    let name = weapon.split(':').next().unwrap_or(weapon).to_lowercase().replace([' ', '-'], "");
    let tier = match name.trim_end_matches('s') {
        "bow" => "bows",
        "crossbow" => "crossbows",
        "wand" => "wands",
        "focu" | "foci" => "foci",
        "sceptre" => "sceptres",
        "staff" | "stave" => "staves",
        "spear" => "spears",
        "buckler" => "bucklers",
        "onehandmace" => "onehandmaces",
        "twohandmace" => "twohandmaces",
        "talisman" | "idol" => "talismans",
        "quarterstaff" | "quarterstave" => "quarterstaves",
        "quiver" => "quivers",
        "dagger" => "daggers",
        "onehandsword" => "onehandswords",
        "twohandsword" => "twohandswords",
        "trap" => "traps",
        "shield" | "towershield" => "shieldsar",
        "crestshield" => "shieldsares",
        "targe" => "shieldsarev",
        _ => return,
    };
    out.insert(tier.into());
}

static SETTINGS_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
static DOWNLOAD_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn settings_path(host: &dyn Host) -> Result<PathBuf, String> {
    Ok(host.dir(Dir::Config)?.join("settings.json"))
}

pub fn load(host: &dyn Host) -> Result<Settings, String> {
    let _lock = SETTINGS_LOCK.lock().map_err(|e| e.to_string())?;
    read_settings(host)
}

fn read_settings(host: &dyn Host) -> Result<Settings, String> {
    let path = settings_path(host)?;
    match std::fs::read_to_string(&path) {
        Ok(text) => {
            let settings: Settings = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
            settings.validate()?;
            Ok(settings)
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Settings::default()),
        Err(e) => Err(e.to_string()),
    }
}

fn merge(target: &mut Value, patch: &Value) {
    if let (Some(target), Some(patch)) = (target.as_object_mut(), patch.as_object()) {
        for (key, value) in patch {
            if value.is_null() {
                target.remove(key);
            } else if let Some(old) = target.get_mut(key) {
                merge(old, value);
            } else {
                target.insert(key.clone(), value.clone());
            }
        }
    } else {
        *target = patch.clone();
    }
}

pub fn patch_settings(settings: Settings, mut patch: Value) -> Result<Settings, String> {
    if !patch.is_object() {
        return Err("Expected a settings object".into());
    }
    let mut value = serde_json::to_value(settings).map_err(|e| e.to_string())?;
    if patch.get("rules").is_some_and(Value::is_object) {
        let operations = patch.as_object_mut().unwrap().remove("rules").unwrap();
        if operations.as_object().unwrap().keys().any(|k| !["add", "replace", "remove"].contains(&k.as_str())) {
            return Err("Use rules.add, rules.replace or rules.remove".into());
        }
        let mut rules: Vec<Rule> = serde_json::from_value(value["rules"].clone()).map_err(|e| e.to_string())?;
        for (operation, entries) in operations.as_object().unwrap() {
            let entries = entries.as_array().ok_or("Rule operations take arrays")?;
            for entry in entries {
                if operation == "remove" {
                    let name = entry.as_str().ok_or("Remove rules by name")?;
                    rules.retain(|r| r.name != name);
                } else {
                    let rule: Rule = serde_json::from_value(entry.clone()).map_err(|e| e.to_string())?;
                    let at = rules.iter().position(|r| r.name == rule.name);
                    match (operation.as_str(), at) {
                        ("replace", Some(i)) => rules[i] = rule,
                        ("replace", None) => return Err(format!("No rule named {}", rule.name)),
                        ("add", Some(_)) => return Err(format!("Rule {} already exists", rule.name)),
                        _ => rules.push(rule),
                    }
                }
            }
        }
        value["rules"] = serde_json::to_value(rules).map_err(|e| e.to_string())?;
    }
    merge(&mut value, &patch);
    let settings: Settings = serde_json::from_value(value).map_err(|e| e.to_string())?;
    settings.validate()?;
    Ok(settings)
}

pub fn update(host: &dyn Host, patch: Value) -> Result<Settings, String> {
    let _lock = SETTINGS_LOCK.lock().map_err(|e| e.to_string())?;
    let settings = patch_settings(read_settings(host)?, patch)?;
    let path = settings_path(host)?;
    std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
    let text = serde_json::to_string_pretty(&settings).map_err(|e| e.to_string())?;
    host.write_atomic(&path, text.as_bytes())?;
    host.emit("changed", Value::Null);
    Ok(settings)
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ReleaseFile {
    pub path: String,
    pub bytes: u64,
    pub sha1: String,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Release {
    pub tag: String,
    pub commit: String,
    pub files: Vec<ReleaseFile>,
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn valid_tag(tag: &str) -> bool {
    !tag.is_empty() && tag.len() <= 32 && tag.chars().all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
}

fn valid_sha(sha: &str) -> bool {
    sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit())
}

impl Release {
    fn validate(&self) -> Result<(), String> {
        let safe = |path: &str| {
            path.ends_with(".filter")
                && !path.contains(['\\', ':', '\0'])
                && path.split('/').all(|part| !part.is_empty() && part != "." && part != "..")
        };
        if !valid_tag(&self.tag)
            || !valid_sha(&self.commit)
            || self.files.len() != manifest::FILES.len()
            || self.files.iter().any(|file| !safe(&file.path) || !valid_sha(&file.sha1))
        {
            return Err("The downloaded NeverSink release record is invalid".into());
        }
        Ok(())
    }
}

pub fn version_key(tag: &str) -> (Vec<u64>, String) {
    let tag = tag.strip_prefix('v').unwrap_or(tag);
    let end = tag.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(tag.len());
    let numbers = tag[..end].split('.').filter(|s| !s.is_empty()).map(|s| s.parse().unwrap_or(0)).collect();
    (numbers, tag[end..].to_lowercase())
}

pub fn newer(tag: &str, than: &str) -> bool {
    version_key(tag) > version_key(than)
}

fn release_path(host: &dyn Host) -> Result<PathBuf, String> {
    Ok(host.dir(Dir::Config)?.join("release.json"))
}

fn active_release(host: &dyn Host) -> Option<Release> {
    let text = std::fs::read_to_string(release_path(host).ok()?).ok()?;
    let release: Release = serde_json::from_str(&text).ok()?;
    (release.validate().is_ok() && newer(&release.tag, SOURCE_TAG)).then_some(release)
}

fn active_tag(host: &dyn Host) -> String {
    active_release(host).map_or_else(|| SOURCE_TAG.to_string(), |release| release.tag)
}

#[derive(Clone, Debug)]
pub struct Origin {
    pub tag: String,
    pub commit: String,
    pub built_in: bool,
}

enum Hash<'a> {
    Sha256(&'a str),
    Git(&'a str),
}

fn matches(data: &[u8], bytes: u64, hash: &Hash) -> bool {
    data.len() as u64 == bytes
        && match hash {
            Hash::Sha256(expected) => hex(&Sha256::digest(data)) == *expected,
            Hash::Git(expected) => {
                let mut digest = Sha1::new();
                digest.update(format!("blob {}\0", data.len()).as_bytes());
                digest.update(data);
                hex(&digest.finalize()) == *expected
            }
        }
}

fn file_index(settings: &Settings) -> usize {
    STYLES.iter().position(|s| *s == settings.style).unwrap() * 7 + settings.strictness as usize
}

fn cached_file(host: &dyn Host, commit: &str, name: &str, bytes: u64, hash: &Hash) -> Result<String, String> {
    let path = host.dir(Dir::Cache)?.join(commit).join(name);
    let cached = std::fs::read(&path).ok().is_some_and(|data| matches(&data, bytes, hash));
    if !cached {
        if path.exists() {
            std::fs::remove_file(&path).map_err(|e| e.to_string())?;
        }
        let url = format!("https://raw.githubusercontent.com/{REPO}/{commit}/{name}");
        match hash {
            Hash::Sha256(sha256) => host.download(&url, &path, bytes, sha256)?,
            Hash::Git(_) => {
                let data = host.fetch(&url, bytes)?;
                if !matches(&data, bytes, hash) {
                    return Err("The download does not match NeverSink's published file. Try again.".into());
                }
                std::fs::create_dir_all(path.parent().unwrap()).map_err(|e| e.to_string())?;
                host.write_atomic(&path, &data)?;
            }
        }
    }
    std::fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))
}

fn release_source(host: &dyn Host, release: &Release, settings: &Settings) -> Result<String, String> {
    let file = &release.files[file_index(settings)];
    cached_file(host, &release.commit, &file.path, file.bytes, &Hash::Git(&file.sha1))
}

fn source(host: &dyn Host, settings: &Settings) -> Result<(String, Origin), String> {
    settings.validate()?;
    let _lock = DOWNLOAD_LOCK.lock().map_err(|e| e.to_string())?;
    if let Some(release) = active_release(host) {
        let text = release_source(host, &release, settings)?;
        return Ok((text, Origin { tag: release.tag, commit: release.commit, built_in: false }));
    }
    let (name, bytes, sha256) = manifest::FILES[file_index(settings)];
    let text = cached_file(host, SOURCE_COMMIT, name, bytes, &Hash::Sha256(sha256))?;
    Ok((text, Origin { tag: SOURCE_TAG.into(), commit: SOURCE_COMMIT.into(), built_in: true }))
}

fn github(host: &dyn Host, path: &str) -> Result<Value, String> {
    let body = host
        .fetch(&format!("https://api.github.com/repos/{REPO}/{path}"), 4 << 20)
        .map_err(|e| format!("Could not reach GitHub: {e}"))?;
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

fn latest_tag(host: &dyn Host) -> Result<String, String> {
    github(host, "releases/latest")?["tag_name"]
        .as_str()
        .filter(|tag| valid_tag(tag))
        .map(str::to_string)
        .ok_or_else(|| "NeverSink's latest release has no usable version".into())
}

pub fn check(host: &dyn Host) -> Result<Value, String> {
    let latest = latest_tag(host)?;
    let current = active_tag(host);
    Ok(json!({ "current": current, "latest": latest, "newer": newer(&latest, &current) }))
}

fn tag_commit(host: &dyn Host, tag: &str) -> Result<String, String> {
    let mut object = github(host, &format!("git/ref/tags/{tag}"))?["object"].clone();
    if object["type"] == "tag" {
        let sha = object["sha"].as_str().filter(|sha| valid_sha(sha)).ok_or("GitHub sent an invalid tag")?.to_string();
        object = github(host, &format!("git/tags/{sha}"))?["object"].clone();
    }
    object["sha"]
        .as_str()
        .filter(|sha| valid_sha(sha) && object["type"] == "commit")
        .map(str::to_string)
        .ok_or_else(|| "GitHub sent an invalid tag".into())
}

pub fn release_files(tree: &Value) -> Result<Vec<ReleaseFile>, String> {
    if tree["truncated"].as_bool() == Some(true) {
        return Err("GitHub listed only part of the release".into());
    }
    let entries = tree["tree"].as_array().ok_or("GitHub sent no file list")?;
    let mut files = Vec::new();
    for style in STYLES {
        let folder = if *style == "default" { String::new() } else { format!("(STYLE) {}/", style.to_uppercase()) };
        let mut found: Vec<ReleaseFile> = entries
            .iter()
            .filter_map(|entry| {
                let path = entry["path"].as_str()?;
                let name = path.strip_prefix(folder.as_str())?;
                (entry["type"] == "blob" && name.ends_with(".filter") && !name.contains('/')).then(|| ReleaseFile {
                    path: path.to_string(),
                    bytes: entry["size"].as_u64().unwrap_or(0),
                    sha1: entry["sha"].as_str().unwrap_or("").to_string(),
                })
            })
            .collect();
        found.sort_by(|a, b| a.path.cmp(&b.path));
        if found.len() != 7 {
            return Err(format!("This NeverSink release changed its {style} files; wait for a PoB Redux update"));
        }
        files.extend(found);
    }
    Ok(files)
}

pub fn install_latest(host: &dyn Host) -> Result<Value, String> {
    let tag = latest_tag(host)?;
    if !newer(&tag, &active_tag(host)) {
        return Ok(json!({ "tag": active_tag(host), "updated": false }));
    }
    let commit = tag_commit(host, &tag)?;
    let tree = github(host, &format!("git/trees/{commit}?recursive=1"))?;
    let release = Release { tag: tag.clone(), commit, files: release_files(&tree)? };
    release.validate()?;
    let settings = load(host)?;
    {
        let _lock = DOWNLOAD_LOCK.lock().map_err(|e| e.to_string())?;
        release_source(host, &release, &settings)?;
    }
    let text = serde_json::to_string_pretty(&release).map_err(|e| e.to_string())?;
    host.write_atomic(&release_path(host)?, text.as_bytes())?;
    host.emit("changed", Value::Null);
    Ok(json!({ "tag": tag, "updated": true }))
}

pub struct GameFiles {
    pub folder: &'static str,
    pub steam_app: u32,
    pub config: &'static str,
}

pub fn game_files(game: Game) -> GameFiles {
    match game {
        Game::Poe1 => GameFiles { folder: "Path of Exile", steam_app: 238960, config: "production_Config.ini" },
        Game::Poe2 => GameFiles { folder: "Path of Exile 2", steam_app: 2694490, config: "poe2_production_Config.ini" },
    }
}

fn steam_libraries(root: &Path, vdf: &str) -> Vec<PathBuf> {
    let mut libraries = vec![root.to_path_buf()];
    let paths = regex::Regex::new(r#""(?:path|[0-9]+)"\s*"((?:\\.|[^"\\])*)""#).unwrap();
    for capture in paths.captures_iter(vdf) {
        let path = PathBuf::from(capture[1].replace("\\\\", "\\").replace("\\\"", "\""));
        if path.is_absolute() && !libraries.contains(&path) {
            libraries.push(path);
        }
    }
    libraries
}

fn my_games(documents: &Path, files: &GameFiles) -> PathBuf {
    documents.join("My Games").join(files.folder)
}

fn proton_folders(libraries: &[PathBuf], files: &GameFiles) -> Vec<PathBuf> {
    let user = format!("steamapps/compatdata/{}/pfx/drive_c/users/steamuser", files.steam_app);
    libraries
        .iter()
        .flat_map(|library| ["Documents", "My Documents"].map(|documents| my_games(&library.join(&user).join(documents), files)))
        .collect()
}

pub fn windows_candidates(documents: Option<PathBuf>, home: Option<PathBuf>, onedrive: &[PathBuf], files: &GameFiles) -> Vec<PathBuf> {
    documents
        .into_iter()
        .chain(home.map(|home| home.join("Documents")))
        .chain(onedrive.iter().map(|root| root.join("Documents")))
        .map(|documents| my_games(&documents, files))
        .collect()
}

pub fn linux_candidates(home: &Path, files: &GameFiles) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for root in [".steam/steam", ".local/share/Steam", ".var/app/com.valvesoftware.Steam/.local/share/Steam", "snap/steam/common/.local/share/Steam"] {
        let root = home.join(root);
        let vdf = std::fs::read_to_string(root.join("steamapps/libraryfolders.vdf")).unwrap_or_default();
        out.extend(proton_folders(&steam_libraries(&root, &vdf), files));
    }
    let mut prefixes = vec![home.join(".wine")];
    if let Ok(games) = std::fs::read_dir(home.join("Games")) {
        prefixes.extend(games.flatten().map(|entry| entry.path()));
    }
    for prefix in prefixes {
        let Ok(users) = std::fs::read_dir(prefix.join("drive_c/users")) else { continue };
        for user in users.flatten() {
            for documents in ["Documents", "My Documents"] {
                out.push(my_games(&user.path().join(documents), files));
            }
        }
    }
    out
}

fn allowed_folder(path: &Path) -> Result<(), String> {
    let resolved = path.canonicalize().map_err(|e| format!("{}: {e}", path.display()))?;
    if path.components().chain(resolved.components()).any(|c| c.as_os_str().to_string_lossy().eq_ignore_ascii_case("OnlineFilters")) {
        return Err("Choose the local filter folder, outside OnlineFilters".into());
    }
    if !resolved.is_dir() {
        return Err("Choose an existing folder".into());
    }
    Ok(())
}

pub fn rank(chosen: Option<PathBuf>, mut detected: Vec<PathBuf>, files: &GameFiles) -> Vec<PathBuf> {
    let played = |folder: &Path| std::fs::metadata(folder.join(files.config)).and_then(|m| m.modified()).ok();
    detected.sort_by_key(|folder| std::cmp::Reverse(played(folder)));
    let mut found: Vec<PathBuf> = Vec::new();
    let mut seen: Vec<PathBuf> = Vec::new();
    for path in chosen.into_iter().chain(detected) {
        if allowed_folder(&path).is_err() {
            continue;
        }
        let Ok(resolved) = path.canonicalize() else { continue };
        if !seen.contains(&resolved) {
            seen.push(resolved);
            found.push(path);
        }
    }
    found
}

pub fn folders(host: &dyn Host, settings: &Settings) -> Vec<PathBuf> {
    let files = game_files(host.game());
    let home = host.dir(Dir::Home).ok();
    let detected = if cfg!(target_os = "windows") {
        let onedrive: Vec<PathBuf> = ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"]
            .iter()
            .filter_map(std::env::var_os)
            .map(PathBuf::from)
            .collect();
        windows_candidates(host.dir(Dir::Documents).ok(), home, &onedrive, &files)
    } else if cfg!(target_os = "macos") {
        home.map(|home| vec![home.join("Library/Application Support").join(files.folder)]).unwrap_or_default()
    } else {
        home.map(|home| linux_candidates(&home, &files)).unwrap_or_default()
    };
    rank(settings.folder.as_ref().map(PathBuf::from), detected, &files)
}

pub fn class_names(source: &str) -> Vec<String> {
    let quoted = regex::Regex::new(r#""([^"\r\n]*)""#).unwrap();
    let mut names = BTreeSet::new();
    for line in source.lines().filter(|line| directive(line) == "Class") {
        for capture in quoted.captures_iter(line.split('#').next().unwrap_or("")) {
            names.insert(capture[1].to_string());
        }
    }
    names.into_iter().collect()
}

fn render(effective: &str, origin: &Origin, settings: &Settings) -> String {
    let license = include_str!("LICENSE").lines().map(|line| format!("# {line}\n")).collect::<String>();
    format!(
        "# NeverSink's filter (MIT)\n# Customised with PoB Redux (https://pobredux.com)\n# Strictness: {} / Style: {}\n# Source: NeverSink {} ({})\n{license}\n{effective}",
        settings.strictness, settings.style, origin.tag, origin.commit
    )
}

fn saved_record(host: &dyn Host) -> Result<PathBuf, String> {
    Ok(host.dir(Dir::Data)?.join("saved.json"))
}

fn last_saved(host: &dyn Host) -> Option<String> {
    let text = std::fs::read_to_string(saved_record(host).ok()?).ok()?;
    serde_json::from_str::<Value>(&text).ok()?["path"].as_str().map(str::to_string)
}

pub fn inspect(host: &dyn Host, build_loaded: Option<bool>) -> Result<Value, String> {
    inspect_items(host, build_loaded, 5)
}

fn limit_items(tiers: &mut [Tier], limit: usize) {
    for tier in tiers {
        tier.base_types.truncate(limit);
    }
}

fn inspect_items(host: &dyn Host, build_loaded: Option<bool>, limit: usize) -> Result<Value, String> {
    let settings = load(host)?;
    let detected = if build_loaded == Some(false) {
        detected(None, BuildFit::default())
    } else {
        detect(|method, params| host.engine(method, params))
    };
    let (source, origin) = source(host, &settings)?;
    let effective = apply(&source, &settings);
    let mut tiers = groups(&effective);
    let mut previews = groups(&source);
    let keys: BTreeSet<String> = tiers.iter().map(|tier| format!("{}|{}", tier.r#type, tier.tier)).collect();
    let orphans: Vec<&String> = settings.tiers.keys().filter(|key| !keys.contains(*key)).collect();
    let output = render(&effective, &origin, &settings);
    let saved = last_saved(host).map(|path| {
        let current = std::fs::read(&path).is_ok_and(|data| data == output.as_bytes());
        json!({ "path": path, "current": current })
    });
    limit_items(&mut tiers, limit);
    limit_items(&mut previews, limit);
    let version = source.lines().find_map(|line| line.strip_prefix("# VERSION:")).map(str::trim).unwrap_or(&origin.tag);
    Ok(json!({
        "settings": settings,
        "detected": detected,
        "groups": tiers,
        "previews": previews,
        "classes": class_names(&source),
        "orphans": orphans,
        "source_version": version,
        "source": { "tag": origin.tag, "built_in": origin.built_in },
        "saved": saved,
        "folders": folders(host, &settings),
        "colours": COLOURS,
        "shapes": SHAPES,
    }))
}

pub fn save(host: &dyn Host, path: Option<String>) -> Result<String, String> {
    let settings = load(host)?;
    let target = match path {
        Some(path) => PathBuf::from(path),
        None => {
            let folders = folders(host, &settings);
            let folder = folders.first()
                .ok_or("No game folder found; choose a folder in Tools > Loot filter, or supply an absolute path")?;
            folder.join(&settings.file_name)
        }
    };
    if !target.is_absolute() || target.extension().and_then(|s| s.to_str()) != Some("filter") {
        return Err("Choose an absolute .filter path".into());
    }
    allowed_folder(target.parent().ok_or("Missing parent folder")?)?;
    if target.is_symlink() {
        return Err("Choose a file that is not a symbolic link".into());
    }
    let (source, origin) = source(host, &settings)?;
    let output = render(&apply(&source, &settings), &origin, &settings);
    host.write_atomic(&target, output.as_bytes())?;
    let path = target.to_string_lossy().into_owned();
    let record = serde_json::to_string(&json!({ "path": path })).map_err(|e| e.to_string())?;
    host.write_atomic(&saved_record(host)?, record.as_bytes())?;
    Ok(path)
}

fn obj(props: Value, required: &[&str]) -> Value {
    let mut m = Map::new();
    m.insert("type".into(), json!("object"));
    m.insert("properties".into(), props);
    if !required.is_empty() {
        m.insert("required".into(), json!(required));
    }
    Value::Object(m)
}

fn prop(ty: &str, desc: &str) -> Value {
    json!({ "type": ty, "description": desc })
}

fn none() -> Value {
    json!({ "type": "object", "properties": {}, "additionalProperties": false })
}

fn loot_filter_schema() -> Value {
    let colour = json!({ "type": ["array", "null"], "items": { "type": "integer", "minimum": 0, "maximum": 255 }, "minItems": 4, "maxItems": 4 });
    let effect = |properties: Value, required: &[&str]| json!({ "anyOf": [{ "type": "string", "enum": ["none"] }, { "type": "null" }, { "type": "object", "properties": properties, "required": required, "additionalProperties": false }] });
    let look = json!({
        "text": colour, "border": colour, "background": colour,
        "font_size": { "type": ["integer", "null"], "minimum": 18, "maximum": 45 },
        "beam": effect(json!({ "colour": { "enum": COLOURS }, "temporary": { "type": "boolean" } }), &["colour", "temporary"]),
        "icon": effect(json!({ "size": { "type": "integer", "minimum": 0, "maximum": 2 }, "colour": { "enum": COLOURS }, "shape": { "enum": SHAPES } }), &["size", "colour", "shape"]),
        "sound": effect(json!({ "id": { "type": "integer", "minimum": 1, "maximum": 16 }, "volume": { "type": "integer", "minimum": 0, "maximum": 300 } }), &["id", "volume"]),
    });
    let strings = json!({ "type": "array", "items": { "type": "string" } });
    let rule = json!({ "type": "object", "properties": {
        "name": { "type": "string" }, "action": { "enum": ["show", "hide", "highlight"] }, "base_types": strings, "classes": strings,
        "rarity": { "enum": ["Normal", "Magic", "Rare", "Unique", null] }, "min_item_level": { "type": ["integer", "null"], "minimum": 0, "maximum": 255 },
        "look": { "type": "object", "properties": look, "additionalProperties": false },
    }, "required": ["name", "action"], "additionalProperties": false });
    let rules = json!({ "type": "array", "items": { "$ref": "#/$defs/rule" } });
    let mut tier = look;
    tier["show"] = json!({ "type": ["boolean", "null"] });
    let mut schema = obj(json!({
        "strictness": { "type": "integer", "minimum": 0, "maximum": 6 },
        "style": { "enum": STYLES },
        "build_fit": { "type": "object", "properties": { "enabled": { "type": "boolean" }, "weapons": { "type": "array", "items": { "enum": WEAPONS } }, "armours": { "type": "array", "items": { "enum": ARMOURS } } }, "additionalProperties": false },
        "tiers": { "type": "object", "additionalProperties": { "type": ["object", "null"], "properties": tier, "additionalProperties": false } },
        "rules": { "anyOf": [rules, { "type": "object", "properties": { "add": rules, "replace": rules, "remove": strings }, "additionalProperties": false }] },
        "folder": prop("string", "Remember this existing local filter folder"),
        "file_name": prop("string", "File name ending in .filter (default PoB Redux.filter)"),
    }), &[]);
    schema["$defs"] = json!({ "rule": rule });
    schema
}

pub struct LootFilter;

pub static PLUGIN: LootFilter = LootFilter;

static TOPICS: &[Topic] = &[Topic {
    slug: "loot-filters",
    covers: "PoE2 loot filter: strictness, style, hide and highlight rules, sounds, fit to build, saving to game",
    text: include_str!("../library/17-loot-filters.md"),
}];

fn poe2(host: &dyn Host) -> Result<(), String> {
    if host.game() != Game::Poe2 {
        return Err("Loot filters are available for Path of Exile 2".into());
    }
    Ok(())
}

fn optional_path(args: &Value) -> Result<Option<String>, String> {
    match args.get("path") {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(path)) => Ok(Some(path.clone())),
        _ => Err("path must be a string".into()),
    }
}

impl Plugin for LootFilter {
    fn id(&self) -> &'static str {
        "loot-filter"
    }

    fn games(&self) -> &'static [Game] {
        &[Game::Poe2]
    }

    fn command(&self, host: &dyn Host, name: &str, args: Value) -> Result<Value, String> {
        poe2(host)?;
        match name {
            "loot_filter_get" => {
                let build_loaded = args.get("buildLoaded").map(|v| v.as_bool().ok_or("buildLoaded must be a boolean")).transpose()?;
                let mut state = inspect_items(host, build_loaded, usize::MAX)?;
                state["items"] = json!(item_bases(host).keys().collect::<Vec<_>>());
                Ok(state)
            }
            "loot_filter_set" => {
                let settings = update(host, args.get("patch").cloned().ok_or("patch is required")?)?;
                serde_json::to_value(settings).map_err(|e| e.to_string())
            }
            "loot_filter_save" => save(host, optional_path(&args)?).map(Value::String),
            "loot_filter_find" => {
                let query = args.get("query").and_then(Value::as_str).ok_or("query is required")?;
                let rarity = args.get("rarity").and_then(Value::as_str).filter(|rarity| RARITIES.contains(rarity)).ok_or("Unknown rarity")?;
                let maps = args.get("maps").and_then(Value::as_bool).ok_or("maps must be a boolean")?;
                let settings = load(host)?;
                let (source, _) = source(host, &settings)?;
                Ok(json!(find(&apply(&source, &settings), query, item_bases(host), &Loot { rarity, maps }, 30)))
            }
            "loot_filter_check" => check(host),
            "loot_filter_update" => install_latest(host),
            "loot_filter_class" => {
                let class = args.get("class").and_then(Value::as_str).filter(|class| CLASSES.contains(class)).ok_or("Unknown class")?;
                serde_json::to_value(class_fit(class)).map_err(|e| e.to_string())
            }
            _ => Err(format!("loot-filter has no command {name}")),
        }
    }

    fn tools(&self, game: Game) -> Vec<ToolSpec> {
        if game != Game::Poe2 {
            return Vec::new();
        }
        let ro = |name, description: &str, schema| ToolSpec {
            name, description: description.into(), schema,
            read_only: true, idempotent: false, open_world: false, assistant: true,
        };
        let rw = |name, description: &str, schema| ToolSpec {
            read_only: false, idempotent: true, ..ro(name, description, schema)
        };
        let mut tools = vec![
            ro("get_loot_filter", "Read the PoE2 loot filter: global settings, detected build fit and groups/tiers with section id, type, tier, label, shown, real look, item count and first five BaseTypes. Use section and BaseTypes to find items such as exalts. Downloads the NeverSink source on first use (built in, or the newer release the player updated to in the tab), then works offline. Read library topic loot-filters for examples.", none()),
            rw("set_loot_filter", "Partially update the PoE2 loot filter's global settings. Tier keys are type|tier from get_loot_filter; null resets a tier or look field. Rules can be an ordered replacement array, or {add:[rules], replace:[rules by name], remove:[names]}. First matching rule wins. Does not change the build or use its Undo. Use for hide magic rings, louder exalts, or show only my weapon type.", loot_filter_schema()),
            rw("save_loot_filter", "Write the customised PoE2 loot filter to the detected or remembered game folder, or an absolute .filter path. If no folder is found, ask the player to choose one in Tools > Loot filter. Returns the path; select it in Options → Game → Item Filter and reload. Never writes into OnlineFilters.", obj(json!({ "path": prop("string", "Optional absolute .filter file path") }), &[])),
        ];
        tools[0].open_world = true;
        tools
    }

    fn call_tool(&self, host: &dyn Host, name: &str, args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        poe2(host).map_err(ToolError::Failed)?;
        let (value, changed) = match name {
            "get_loot_filter" => {
                let mut value = inspect(host, None).map_err(ToolError::Failed)?;
                if let Some(fields) = value.as_object_mut() {
                    fields.remove("previews");
                    for tier in fields.get_mut("groups").and_then(Value::as_array_mut).into_iter().flatten().filter_map(Value::as_object_mut) {
                        tier.remove("conditions");
                    }
                }
                (value, false)
            }
            "set_loot_filter" => {
                let settings = update(host, Value::Object(args)).map_err(ToolError::Invalid)?;
                (serde_json::to_value(settings).map_err(|e| ToolError::Failed(e.to_string()))?, true)
            }
            "save_loot_filter" => {
                let path = match args.get("path") {
                    None => None,
                    Some(Value::String(path)) => Some(path.clone()),
                    _ => return Err(ToolError::Invalid("path must be a string".into())),
                };
                (json!({ "path": save(host, path).map_err(ToolError::Failed)? }), true)
            }
            _ => return Err(ToolError::Failed(format!("loot-filter has no tool {name}"))),
        };
        Ok(ToolOutput { value, changed })
    }

    fn instructions(&self, game: Game) -> Option<&'static str> {
        (game == Game::Poe2).then_some("For PoE2 loot filters, get_loot_filter reads settings and build-fit choices, set_loot_filter edits global settings, and save_loot_filter writes to disk. Read library topic loot-filters for player wording.")
    }

    fn topics(&self, game: Game) -> &'static [Topic] {
        if game == Game::Poe2 { TOPICS } else { &[] }
    }

    fn guide(&self, game: Game) -> Option<&'static str> {
        (game == Game::Poe2).then_some(include_str!("../library/guide.md"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = include_str!("sample.filter");

    const PATH: &str = concat!(
        "Show # PoB Redux: My rings\n\tBaseType == \"Sapphire Ring\"\n\tRarity == Unique\n\n",
        "Show # $type->exotic->exceptional $tier->s3\n\tClass == \"Staves\"\n\tBaseType == \"Ruby Ring\" \"Voltaic Staff\"\n\n",
        "Show # $type->exotic->state $tier->rare\n\tTwiceCorrupted True\n\tRarity Rare\n\n",
        "Show # $type->decorators->rareeg $tier->ilvl82\n\tRarity Rare\n\tItemLevel >= 82\n\tContinue\n\n",
        "Show # $type->ut->rare $tier->j5a\n\tUnidentifiedItemTier >= 5\n\tRarity Rare\n\tBaseType == \"Sapphire Ring\"\n\tAreaLevel >= 65\n\n",
        "Show # $type->ut->rare $tier->anyremaining5j\n\tUnidentifiedItemTier >= 5\n\tRarity Rare\n\tClass == \"Rings\"\n\tAreaLevel >= 65\n\n",
        "Show # $type->rr->jewelleryeg $tier->t1\n\tItemLevel >= 82\n\tRarity Rare\n\tBaseType == \"Sapphire Ring\"\n\n",
        "Show # $type->rr->jewellery $tier->t1\n\tCorrupted False\n\tItemLevel >= 65\n\tRarity Rare\n\tBaseType == \"Sapphire Ring\"\n\n",
        "Hide # $type->hidelayer $tier->raresendgame\n\tClass == \"Rings\" \"Boots\" \"Staves\"\n\tRarity Rare\n\tAreaLevel >= 65\n\n",
        "Show # $type->leveling->rare->armours $tier->ar\n\tBaseEvasion 0\n\tBaseArmour > 0\n\tRarity Rare\n\tClass == \"Boots\"\n\tAreaLevel <= 64\n\n",
        "Show # $type->leveling->rare->armours $tier->ev\n\tBaseEvasion > 0\n\tBaseArmour 0\n\tRarity Rare\n\tClass == \"Boots\"\n\tAreaLevel <= 64\n\n",
        "Show # $type->leveling->rare->remaining $tier->act1\n\tRarity Rare\n\tAreaLevel <= 16\n\n",
        "Show # $type->leveling->rare->remaining $tier->any\n\tRarity Rare\n\tAreaLevel <= 64\n\n",
        "Show # $type->currency $tier->c\n\tClass == \"Stackable Currency\"\n\tBaseType == \"Exalted Orb\"\n\n",
        "Hide # $type->currency $tier->exhide\n\tClass == \"Stackable Currency\"\n\tBaseType == \"Exalted Orb\"\n",
    );

    fn path(query: &str, rarity: &str, maps: bool) -> Vec<String> {
        let bases = read_bases(&json!({ "bases": {
            "Ring": [{ "name": "Sapphire Ring" }, { "name": "Ruby Ring" }],
            "Boots: Evasion": [{ "name": "Rawhide Boots" }],
            "Claw": [{ "name": "Sapphire Claw" }],
        } }));
        find(PATH, query, &bases, &Loot { rarity, maps }, 8).remove(0).steps.iter().map(|step| {
            let name = step.rule.clone().unwrap_or(format!("{} {}", step.r#type, step.tier));
            let when: Vec<String> = step.conditions.iter().map(|c| format!("{}{}{}", c.key, c.op, c.values.join("/"))).collect();
            format!("{}{}{name} {}", if step.shown { "" } else { "hide " }, if step.normal { "" } else { "special " }, when.join(" ")).trim().to_string()
        }).collect()
    }

    fn condition(key: &str, op: &str, values: &[&str]) -> Condition {
        Condition { key: key.into(), op: op.into(), values: values.iter().map(|v| v.to_string()).collect() }
    }

    #[test]
    fn find_reports_where_a_drop_lands() {
        assert_eq!(path("sapphire ring", "Rare", true), [
            "special exotic->state rare TwiceCorruptedTrue",
            "special ut->rare j5a UnidentifiedItemTier>=5",
            "rr->jewelleryeg t1 ItemLevel>=82",
            "rr->jewellery t1 ItemLevel<=81",
        ]);
        assert_eq!(path("sapphire ring", "Unique", true), ["My rings"]);
        assert_eq!(path("ruby", "Rare", true)[1..], ["special ut->rare anyremaining5j UnidentifiedItemTier>=5", "hide hidelayer raresendgame"]);
        assert_eq!(path("rawhide", "Rare", false)[1..], ["leveling->rare->armours ev"]);
        assert_eq!(path("ruby", "Rare", false)[1..], ["leveling->rare->remaining act1 AreaLevel<=16", "leveling->rare->remaining any AreaLevel>=17"]);
        assert_eq!(path("EXALTED", "Rare", true), ["currency c"]);
    }

    #[test]
    fn find_names_items_and_classes() {
        let found = |query: &str| find(PATH, query, &Bases::new(), &Loot { rarity: "Rare", maps: true }, 8);
        let rings = found("ring");
        assert_eq!(rings.iter().map(|item| item.name.as_str()).collect::<Vec<_>>(), ["Ruby Ring", "Sapphire Ring", "Rings"]);
        assert!(rings[2].is_class && !rings[2].is_rest && rings[2].by_rarity && rings[2].by_area);
        assert_eq!(found("currency").iter().map(|item| item.name.as_str()).collect::<Vec<_>>(), ["Exalted Orb"]);
        let orb = &found("exalted orb")[0];
        assert_eq!((orb.class.as_str(), orb.by_rarity, orb.by_area), ("Stackable Currency", false, false));
        assert!(found("claw").is_empty() && found(" ").is_empty() && found("no such item").is_empty());
    }

    #[test]
    fn tiers_carry_their_conditions() {
        let tiers = groups(PATH);
        let tier = |kind: &str| tiers.iter().find(|tier| tier.r#type == kind).unwrap();
        assert_eq!(tier("rr->jewelleryeg").conditions, vec![condition("ItemLevel", ">=", &["82"]), condition("Rarity", "", &["Rare"])]);
        assert_eq!(tier("hidelayer").conditions[0], condition("Class", "==", &["Rings", "Boots", "Staves"]));
    }

    #[test]
    fn sections_group_player_items_before_advanced_rules() {
        let cases = [
            ("currency", "currency"),
            ("currency->catalysts", "currency"),
            ("currency->splinter", "fragments"),
            ("uniques", "uniques"),
            ("unique->future", "uniques"),
            ("waystone->hiders", "waystones"),
            ("maplike->special", "waystones"),
            ("miscmapitemsextra", "waystones"),
            ("fragments->generic", "fragments"),
            ("relics->generic", "fragments"),
            ("gems->lineage", "gems"),
            ("sockets->general", "socketables"),
            ("jewels->generic", "jewels"),
            ("endgame->flasks", "flasks"),
            ("leveling->flasks->life", "flasks"),
            ("leveling->charms", "flasks"),
            ("gold", "gold"),
            ("leveling->rare->weapons", "campaign"),
            ("decorators->leveling->magic", "campaign"),
            ("ut->magic", "endgame"),
            ("rr->jewellery", "endgame"),
            ("endgame->normalcraft->economy", "endgame"),
            ("rare->salvagable", "endgame"),
            ("hidelayer", "hiding"),
            ("xenotiering", "league"),
            ("future->unknown", "league"),
        ];
        for (group, section) in cases {
            let source = format!("Show # $type->{group} $tier->s\n\tBaseType == \"Example\"\n");
            let tiers = groups(&source);
            assert_eq!(tiers[0].section, section, "{group}");
            assert_eq!(tiers[0].base_types, vec!["Example"]);
        }
    }

    #[test]
    fn tags_and_round_trip() {
        let tiers = groups(SAMPLE);
        assert!(tiers.iter().any(|tier| tier.r#type == "leveling->rare->weapons" && tier.tier == "bows"));
        assert_eq!(apply(SAMPLE, &Settings::default()), SAMPLE);
        let crlf = SAMPLE.replace('\n', "\r\n");
        assert_eq!(apply(&crlf, &Settings::default()), crlf);
        assert_eq!(apply(SAMPLE.trim_end(), &Settings::default()), SAMPLE.trim_end());
        let settings: Settings = serde_json::from_value(json!({
            "tiers": { "currency|s": { "show": false, "font_size": 40 } },
        })).unwrap();
        settings.validate().unwrap();
    }

    #[test]
    fn class_defaults_validate_and_known_types_exist_in_the_source() {
        for class in CLASSES {
            let settings = Settings { build_fit: class_fit(class), ..Settings::default() };
            settings.validate().unwrap_or_else(|error| panic!("{class}: {error}"));
        }
        let tiers = groups(SAMPLE);
        for (family, ids) in [("weapons", WEAPONS), ("armours", ARMOURS)] {
            let group = format!("leveling->rare->{family}");
            for id in ids {
                assert!(tiers.iter().any(|tier| tier.r#type == group && tier.tier == *id), "missing {family}/{id}");
            }
        }
    }

    #[test]
    fn tier_visibility_and_look_only_change_matching_blocks() {
        let mut settings = Settings::default();
        let look = Look { font_size: Some(45), text: Some([1, 2, 3, 4]), ..Look::default() };
        settings.tiers.insert("leveling->rare->weapons|bows".into(), TierOverride { show: Some(false), look });
        let out = apply(SAMPLE, &settings);
        assert!(out.contains("Hide # %D4 $type->leveling->rare->weapons $tier->bows"));
        assert!(out.contains("Show # %D4 $type->leveling->rare->weapons $tier->wands"));
        let tier = groups(&out).into_iter().find(|tier| tier.tier == "bows").unwrap();
        assert_eq!(tier.look.font_size, Some(45));
        assert_eq!(tier.look.text, Some([1, 2, 3, 4]));
        assert_eq!(out.matches("SetFontSize 45").count(), SAMPLE.matches("SetFontSize 45").count() + 1);
        assert!(out.ends_with("\tClass \"Future Weapon\"\n"));
    }

    fn highlight_rule() -> Rule {
        Rule {
            name: "My items".into(),
            action: "highlight".into(),
            base_types: vec!["Hinekora's Lock".into()],
            classes: vec!["Stackable Currency".into()],
            rarity: Some("Normal".into()),
            min_item_level: Some(20),
            look: Look::default(),
        }
    }

    #[test]
    fn custom_rules_win_and_quote_values_as_is() {
        let settings = Settings { rules: vec![highlight_rule()], ..Settings::default() };
        settings.validate().unwrap();
        let out = apply(SAMPLE, &settings);
        let header = out.find("OVERRIDE AREA").unwrap();
        let custom = out.find("Show # PoB Redux").unwrap();
        assert!(header < custom && custom < out.find("$type->").unwrap());
        assert!(out.contains("BaseType == \"Hinekora's Lock\""));
        assert!(out.contains("Class == \"Stackable Currency\""));
        assert!(out.contains("Rarity == Normal\n\tItemLevel >= 20"));
        assert!(out.contains("PlayEffect White"));
        assert!(out.contains("MinimapIcon 0 White Star"));
    }

    #[test]
    fn custom_rules_precede_file_comments_when_override_header_is_missing() {
        let source = "# A file without an override area\n\nShow # $type->currency $tier->s\n";
        let settings = Settings { rules: vec![highlight_rule()], ..Settings::default() };
        let out = apply(source, &settings);
        assert!(out.starts_with("\nShow # PoB Redux: My items\n"));
        assert!(out.find("Show # PoB Redux").unwrap() < out.find("# A file").unwrap());
        assert!(out.ends_with(source));
    }

    #[test]
    fn quotes_and_backslashes_are_rejected_in_rule_text() {
        for text in ["A \"quoted\" name", "A \\ name"] {
            for field in ["name", "base_types", "classes"] {
                let mut rule = serde_json::to_value(highlight_rule()).unwrap();
                rule[field] = if field == "name" {
                    json!(text)
                } else {
                    json!([text])
                };
                let settings: Settings = serde_json::from_value(json!({ "rules": [rule] })).unwrap();
                assert!(settings.validate().unwrap_err().contains("without quotes or backslashes"));
            }
        }
    }

    #[test]
    fn fit_preserves_strictness_hides_unused_types_and_leaves_unknown_alone() {
        let mut fit = class_fit("Ranger");
        fit.enabled = true;
        let settings = Settings { build_fit: fit, ..Settings::default() };
        let source = SAMPLE.replace(
            "Show # %D4 $type->leveling->rare->weapons $tier->bows",
            "Hide # %D4 $type->leveling->rare->weapons $tier->bows",
        );
        let out = apply(&source, &settings);
        assert!(out.contains("Hide # %D4 $type->leveling->rare->weapons $tier->wands"));
        assert!(out.contains("Hide # %D4 $type->leveling->rare->weapons $tier->bows"));
        assert!(out.contains("Show # %D4 $type->leveling->rare->weapons $tier->quivers"));
        assert!(out.contains("Show # $type->leveling->rare->weapons $tier->futureweapon"));
        let bow = groups(&out).into_iter().find(|tier| tier.tier == "bows").unwrap();
        assert!(!bow.shown);
        assert_eq!(bow.look.font_size, Some(44));
    }

    #[test]
    fn section_comments_stay_outside_blocks() {
        let source = "Show # $type->currency $tier->s\n\tSetFontSize 40\n\n# Section\n# Keep me\n\nHide # $type->currency $tier->e\n";
        let parsed = blocks(&source.split_inclusive('\n').collect::<Vec<_>>());
        assert_eq!(parsed[0].end, 3);
        let mut settings = Settings::default();
        let look = Look { border: Some([1, 2, 3, 255]), ..Look::default() };
        settings.tiers.insert("currency|s".into(), TierOverride { look, ..TierOverride::default() });
        let out = apply(source, &settings);
        assert!(out.find("SetBorderColor").unwrap() < out.find("# Section").unwrap());
    }

    #[test]
    fn rejects_invalid_settings_and_injected_lines() {
        let invalid = [
            json!({ "strictness": 7 }),
            json!({ "style": "customsounds" }),
            json!({ "tiers": { "currency|s": { "typo": true } } }),
            json!({ "tiers": { "currency|s": { "font_size": 46 } } }),
            json!({ "tiers": { "currency|s": { "sound": { "id": 17, "volume": 100 } } } }),
            json!({ "rules": [{ "name": "bad\nShow", "action": "hide", "classes": ["Rings"] }] }),
        ];
        for value in invalid {
            assert!(serde_json::from_value::<Settings>(value).map(|s| s.validate().is_err()).unwrap_or(true));
        }
    }

    fn git_blob(data: &[u8]) -> String {
        let mut digest = Sha1::new();
        digest.update(format!("blob {}\0", data.len()).as_bytes());
        digest.update(data);
        hex(&digest.finalize())
    }

    fn publish(host: &TestHost, tag: &str, commit: &str) {
        let github = format!("https://api.github.com/repos/{REPO}");
        let mut entries = vec![
            json!({ "path": "README.md", "type": "blob", "size": 3, "sha": "a".repeat(40) }),
            json!({ "path": "(STYLE) DARKMODE", "type": "tree", "sha": "b".repeat(40) }),
        ];
        for (name, _, _) in manifest::FILES {
            entries.push(json!({ "path": name, "type": "blob", "size": SAMPLE.len(), "sha": git_blob(SAMPLE.as_bytes()) }));
            host.respond(format!("https://raw.githubusercontent.com/{REPO}/{commit}/{name}"), SAMPLE);
        }
        host.respond(format!("{github}/releases/latest"), json!({ "tag_name": tag }).to_string());
        host.respond(format!("{github}/git/ref/tags/{tag}"), json!({ "object": { "type": "commit", "sha": commit } }).to_string());
        host.respond(format!("{github}/git/trees/{commit}?recursive=1"), json!({ "truncated": false, "tree": entries }).to_string());
    }

    #[test]
    fn versions_order_numbers_then_letters() {
        assert!(newer("1.0.2", "1.0.1a"));
        assert!(newer("1.0.1a", "1.0.1"));
        assert!(newer("1.0.10", "1.0.9"));
        assert!(newer("v1.1.0", "1.0.9b"));
        assert!(!newer("1.0.1a", "1.0.1a"));
        assert!(!newer("1.0.0c", SOURCE_TAG));
    }

    #[test]
    fn updates_to_the_latest_release_and_then_works_offline() {
        let host = TestHost::new();
        let commit = "c".repeat(40);
        publish(&host, "9.9.9", &commit);
        assert_eq!(check(&host).unwrap(), json!({ "current": SOURCE_TAG, "latest": "9.9.9", "newer": true }));
        assert_eq!(install_latest(&host).unwrap(), json!({ "tag": "9.9.9", "updated": true }));
        assert_eq!(*host.calls.lock().unwrap(), ["changed"]);
        host.responses.lock().unwrap().retain(|url, _| url.contains("api.github.com"));
        let state = inspect(&host, Some(false)).unwrap();
        assert_eq!(state["source"], json!({ "tag": "9.9.9", "built_in": false }));
        assert!(state["groups"].as_array().unwrap().len() > 5);
        assert_eq!(check(&host).unwrap()["newer"], false);
        assert_eq!(install_latest(&host).unwrap(), json!({ "tag": "9.9.9", "updated": false }));
        let folder = host.root.join("game");
        std::fs::create_dir_all(&folder).unwrap();
        update(&host, json!({ "folder": folder })).unwrap();
        let text = std::fs::read_to_string(save(&host, None).unwrap()).unwrap();
        assert!(text.contains(&format!("# Source: NeverSink 9.9.9 ({commit})")));
    }

    #[test]
    fn built_in_source_wins_over_an_older_or_broken_release_record() {
        let host = TestHost::new();
        let record = host.dir(Dir::Config).unwrap().join("release.json");
        let mut release = Release { tag: "1.0.0".into(), commit: "d".repeat(40), files: Vec::new() };
        for (name, bytes, _) in manifest::FILES {
            release.files.push(ReleaseFile { path: name.to_string(), bytes: *bytes, sha1: "e".repeat(40) });
        }
        std::fs::write(&record, serde_json::to_string(&release).unwrap()).unwrap();
        assert!(active_release(&host).is_none());
        release.tag = "9.0.0".into();
        assert!(release.validate().is_ok());
        release.files[3].path = "../escape.filter".into();
        std::fs::write(&record, serde_json::to_string(&release).unwrap()).unwrap();
        assert!(release.validate().is_err() && active_release(&host).is_none());
        assert_eq!(inspect(&host, Some(false)).unwrap()["source"]["built_in"], true);
    }

    #[test]
    fn release_files_need_seven_filters_per_style() {
        let entries: Vec<Value> = manifest::FILES.iter().skip(1).map(|(name, _, _)| json!({ "path": name, "type": "blob", "size": 1, "sha": "f".repeat(40) })).collect();
        assert!(release_files(&json!({ "tree": entries })).unwrap_err().contains("default"));
        assert!(release_files(&json!({ "truncated": true, "tree": [] })).is_err());
    }

    #[test]
    fn saved_state_and_orphans_follow_the_file_and_the_source() {
        let host = TestHost::new();
        let folder = host.root.join("game");
        std::fs::create_dir_all(&folder).unwrap();
        update(&host, json!({ "folder": folder, "tiers": { "gone|tier": { "show": false } } })).unwrap();
        let state = inspect(&host, Some(false)).unwrap();
        assert!(state["saved"].is_null());
        assert_eq!(state["orphans"], json!(["gone|tier"]));
        assert!(state["classes"].as_array().unwrap().contains(&json!("Wands")));
        let path = save(&host, None).unwrap();
        assert_eq!(inspect(&host, Some(false)).unwrap()["saved"], json!({ "path": path, "current": true }));
        update(&host, json!({ "tiers": { "currency|s": { "show": false } } })).unwrap();
        assert_eq!(inspect(&host, Some(false)).unwrap()["saved"]["current"], false);
    }

    #[test]
    fn folders_prefer_the_choice_then_the_most_recently_played_install() {
        let host = TestHost::new();
        let files = game_files(Game::Poe2);
        let [chosen, old, new, unplayed] = ["chosen", "old", "new", "unplayed"].map(|name| {
            let folder = host.root.join(name).join("My Games/Path of Exile 2");
            std::fs::create_dir_all(&folder).unwrap();
            folder
        });
        std::fs::write(new.join(files.config), "").unwrap();
        std::fs::write(old.join(files.config), "").unwrap();
        let hour_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
        std::fs::File::options().write(true).open(old.join(files.config)).unwrap().set_modified(hour_ago).unwrap();
        let online = host.root.join("OnlineFilters");
        std::fs::create_dir_all(&online).unwrap();
        let detected = vec![unplayed.clone(), old.clone(), new.clone(), new.clone(), online, host.root.join("missing")];
        assert_eq!(rank(Some(chosen.clone()), detected, &files), [chosen, new, old, unplayed]);
    }

    #[test]
    fn candidate_folders_cover_onedrive_wine_and_both_games() {
        let poe2 = game_files(Game::Poe2);
        let docs = |root: &str| PathBuf::from(root).join("My Games").join("Path of Exile 2");
        let paths = windows_candidates(Some("D:/Docs".into()), Some("C:/Users/p".into()), &["C:/Users/p/OneDrive".into()], &poe2);
        assert_eq!(paths, [docs("D:/Docs"), docs("C:/Users/p/Documents"), docs("C:/Users/p/OneDrive/Documents")]);
        let host = TestHost::new();
        let home = host.root.join("home");
        for prefix in [".wine/drive_c/users/bob", "Games/path-of-exile-2/drive_c/users/alice"] {
            std::fs::create_dir_all(home.join(prefix)).unwrap();
        }
        let linux = linux_candidates(&home, &poe2);
        assert!(linux.contains(&home.join(".wine/drive_c/users/bob").join("Documents").join("My Games").join("Path of Exile 2")));
        assert!(linux.contains(&home.join("Games/path-of-exile-2/drive_c/users/alice").join("My Documents").join("My Games").join("Path of Exile 2")));
        assert!(linux.iter().any(|path| path.to_string_lossy().contains("compatdata/2694490")));
        let poe1 = linux_candidates(&home, &game_files(Game::Poe1));
        assert!(poe1.iter().any(|path| path.to_string_lossy().contains("compatdata/238960") && path.ends_with("My Games/Path of Exile")));
    }

    #[test]
    #[cfg(unix)]
    fn detects_all_proton_libraries_from_vdf() {
        let vdf = r#""libraryfolders" { "0" { "path" "/home/player/.steam/steam" } "1" { "path" "/mnt/Steam Library" } "2" "/games/steam" }"#;
        let libraries = steam_libraries(Path::new("/home/player/.steam/steam"), vdf);
        assert_eq!(libraries.len(), 3);
        let paths = proton_folders(&libraries, &game_files(Game::Poe2));
        assert_eq!(paths.len(), 6);
        let documents = PathBuf::from(
            "/mnt/Steam Library/steamapps/compatdata/2694490/pfx/drive_c/users/steamuser/Documents/My Games/Path of Exile 2",
        );
        assert!(paths.contains(&documents));
        assert!(paths.iter().any(|path| path.to_string_lossy().contains("My Documents")));
    }

    #[test]
    fn partial_updates_keep_other_fields_and_support_rule_operations() {
        let settings = patch_settings(Settings::default(), json!({
            "tiers": { "currency|s": { "show": false, "font_size": 40 } },
        })).unwrap();
        let settings = patch_settings(settings, json!({ "tiers": { "currency|s": { "text": [1, 2, 3, 255] } } })).unwrap();
        assert_eq!(settings.tiers["currency|s"].show, Some(false));
        assert_eq!(settings.tiers["currency|s"].look.font_size, Some(40));
        let settings = patch_settings(settings, json!({
            "tiers": { "currency|s": null },
            "rules": { "add": [{ "name": "Rings", "action": "hide", "classes": ["Rings"] }] },
        })).unwrap();
        assert!(settings.tiers.is_empty());
        let replacement = json!({ "rules": { "replace": [{ "name": "Rings", "action": "show", "classes": ["Rings"] }] } });
        let settings = patch_settings(settings, replacement).unwrap();
        assert_eq!(settings.rules[0].action, "show");
        let duplicate = json!({ "rules": { "add": [{ "name": "Rings", "action": "hide", "classes": ["Rings"] }] } });
        assert!(patch_settings(settings.clone(), duplicate).is_err());
        let settings = patch_settings(settings, json!({ "rules": { "remove": ["Rings"] } })).unwrap();
        assert!(settings.rules.is_empty());
    }

    #[test]
    fn no_build_returns_no_class_and_never_reads_build_data() {
        let detected = detect(|method, _| {
            assert_eq!(method, "ping");
            Ok(json!({ "buildLoaded": false }))
        });
        assert!(detected["class"].is_null());
        assert_eq!(detected["build_fit"], serde_json::to_value(BuildFit::default()).unwrap());
    }

    #[test]
    fn fits_equipped_weapons_main_skill_and_body_base() {
        let detected = detect(|method, params| {
            Ok(match method {
                "ping" => json!({ "buildLoaded": true }),
                "get_build" => json!({ "className": "Warrior" }),
                "list_slots" => json!({ "slots": [
                    { "slot": "Weapon 1", "itemId": 1, "inactive": false, "shown": true },
                    { "slot": "Weapon 1 Swap", "itemId": 2, "inactive": true },
                    { "slot": "Body Armour", "itemId": 3, "inactive": false, "shown": true },
                    { "slot": "Weapon 2", "itemId": 4, "inactive": false, "shown": true },
                ] }),
                "get_items" => json!({ "items": [
                    { "id": 1, "type": "Bow" },
                    { "id": 2, "type": "Crossbow" },
                    { "id": 3, "baseName": "Test Body" },
                    { "id": 4, "type": "Shield", "baseName": "Test Shield" },
                ] }),
                "list_bases" if params["type"] == "Shield" => json!({ "bases": [
                    { "name": "Test Shield", "armour": { "armour": 10, "energyShield": 5 } },
                ] }),
                "list_bases" => json!({ "bases": [
                    { "name": "Test Body", "armour": { "armour": 10, "evasion": 5, "energyShield": null } },
                ] }),
                "build_summary" => json!({ "mainSkill": "Test Skill" }),
                "list_gems" => json!({ "gems": [
                    { "name": "Test Skill", "weapon": "Spear, Quarterstaff" },
                    { "name": "Test Skill Support", "weapon": "Wand" },
                ] }),
                _ => Value::Null,
            })
        });
        assert_eq!(detected["class"], "Warrior");
        assert_eq!(detected["build_fit"]["weapons"], json!(["bows", "quarterstaves", "shieldsares", "spears"]));
        assert_eq!(detected["build_fit"]["armours"], json!(["arev"]));
    }

    #[test]
    fn manifest_has_every_style_and_strictness() {
        assert_eq!(SOURCE_COMMIT.len(), 40);
        assert!(SOURCE_COMMIT.chars().all(|c| c.is_ascii_hexdigit()));
        let files = manifest::FILES;
        assert_eq!(files.len(), STYLES.len() * 7);
        for (style, names) in STYLES.iter().zip(files.chunks(7)) {
            for (level, (name, bytes, hash)) in names.iter().enumerate() {
                assert!(name.contains(&format!(" - {level}-")));
                assert!(*bytes > 100_000 && hash.len() == 64);
                if *style != "default" {
                    assert!(name.starts_with(&format!("(STYLE) {}/", style.to_uppercase())));
                }
            }
        }
    }

    #[test]
    fn previews_read_the_real_colours_and_effects() {
        let tiers = groups(SAMPLE);
        let currency = tiers.iter().find(|tier| tier.r#type == "currency" && tier.tier == "s").unwrap();
        assert_eq!(currency.look.text, Some([255, 0, 0, 255]));
        assert_eq!(currency.look.background, Some([255, 255, 255, 255]));
        assert_eq!(currency.look.font_size, Some(45));
        assert!(matches!(&currency.look.sound, Some(Effect::Value(Sound { id: 6, volume: 300 }))));
        assert_eq!(currency.item_count, currency.base_types.len());
        assert!(currency.base_types.len() > 5);
        let mut compact = groups(SAMPLE);
        limit_items(&mut compact, 5);
        let currency = compact.iter().find(|tier| tier.r#type == "currency" && tier.tier == "s").unwrap();
        assert_eq!(currency.base_types.len(), 5);
        assert!(currency.item_count > currency.base_types.len());
    }

    #[test]
    fn shared_tiers_replace_all_effect_directives() {
        let source = "Show # $type->currency $tier->s\n\tBaseType == \"A\"\n\tPlayAlertSoundPositional 6 300\n\tCustomAlertSound \"a.mp3\"\n\tPlayEffect Red\n\tMinimapIcon 0 Red Star\n\nShow # $type->currency $tier->s\n\tBaseType == \"B\"\n\tPlayAlertSound 6 300\n";
        let settings: Settings = serde_json::from_value(json!({ "tiers": { "currency|s": {
            "show": false, "sound": { "id": 2, "volume": 200 }, "beam": "none", "icon": "none",
        } } })).unwrap();
        let out = apply(source, &settings);
        assert_eq!(out.matches("Hide #").count(), 2);
        assert_eq!(out.matches("PlayAlertSound 2 200").count(), 2);
        assert!(!out.contains("Positional") && !out.contains("CustomAlertSound"));
        assert_eq!(out.matches("PlayEffect None").count(), 2);
        assert_eq!(out.matches("MinimapIcon -1").count(), 2);
        let tiers = groups(&out);
        assert_eq!(tiers.len(), 1);
        assert_eq!(tiers[0].item_count, 2);
        assert_eq!(tiers[0].base_types, vec!["A", "B"]);
    }

    #[test]
    fn online_filters_and_redirects_cannot_be_install_targets() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
            .join("target").join(format!("loot-filter-paths-{}", std::process::id()));
        let online = root.join("OnlineFilters");
        std::fs::create_dir_all(&online).unwrap();
        assert!(allowed_folder(&root).is_ok());
        assert!(allowed_folder(&online).is_err());
        #[cfg(unix)]
        {
            let alias = root.join("alias");
            std::os::unix::fs::symlink(&online, &alias).unwrap();
            assert!(allowed_folder(&alias).is_err());
        }
        std::fs::remove_dir_all(root).unwrap();
    }

    struct TestHost {
        root: PathBuf,
        game: Game,
        calls: std::sync::Mutex<Vec<String>>,
        writes: std::sync::Mutex<Vec<PathBuf>>,
        responses: std::sync::Mutex<BTreeMap<String, Vec<u8>>>,
        fail_write: bool,
    }

    impl TestHost {
        fn new() -> Self {
            static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
            let root = std::env::temp_dir().join(format!("pobredux-loot-filter-{}-{}", std::process::id(), NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
            std::fs::create_dir_all(&root).unwrap();
            Self { root, game: Game::Poe2, calls: Default::default(), writes: Default::default(), responses: Default::default(), fail_write: false }
        }

        fn respond(&self, url: String, body: impl Into<Vec<u8>>) {
            self.responses.lock().unwrap().insert(url, body.into());
        }
    }

    impl Drop for TestHost {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    impl Host for TestHost {
        fn game(&self) -> Game {
            self.game
        }

        fn engine(&self, method: &str, _: Value) -> Result<Value, String> {
            if method == "craft_bases" {
                return Ok(json!({ "bases": { "Boots: Evasion": [{ "name": "Rawhide Boots" }] } }));
            }
            self.calls.lock().unwrap().push(method.into());
            assert_eq!(method, "ping");
            Ok(json!({ "buildLoaded": false }))
        }

        fn dir(&self, dir: Dir) -> Result<PathBuf, String> {
            let path = self.root.join(match dir {
                Dir::Config => "config",
                Dir::Data => "data",
                Dir::Cache => "cache",
                Dir::Documents => "documents",
                Dir::Home => "home",
            });
            std::fs::create_dir_all(&path).map_err(|e| e.to_string())?;
            Ok(path)
        }

        fn download(&self, url: &str, dest: &Path, bytes: u64, sha256: &str) -> Result<(), String> {
            let (name, size, hash) = manifest::FILES.iter().find(|(name, _, _)| url.ends_with(name)).unwrap();
            assert_eq!((bytes, sha256), (*size, *hash));
            assert_eq!(url, format!("https://raw.githubusercontent.com/NeverSinkDev/NeverSink-Filter-for-PoE2/{SOURCE_COMMIT}/{name}"));
            assert_eq!(dest, self.dir(Dir::Cache)?.join(SOURCE_COMMIT).join(name));
            assert!(!dest.exists(), "discard corrupt cache entries before downloading");
            self.calls.lock().unwrap().push("download".into());
            std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
            std::fs::write(dest, SAMPLE).map_err(|e| e.to_string())
        }

        fn fetch(&self, url: &str, max_bytes: u64) -> Result<Vec<u8>, String> {
            let body = self.responses.lock().unwrap().get(url).cloned().ok_or("offline")?;
            assert!(body.len() as u64 <= max_bytes);
            Ok(body)
        }

        fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
            if self.fail_write {
                return Err("write failed".into());
            }
            self.writes.lock().unwrap().push(path.to_path_buf());
            let tmp = path.with_extension("tmp");
            std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
            std::fs::rename(tmp, path).map_err(|e| e.to_string())
        }

        fn emit(&self, event: &str, payload: Value) {
            assert_eq!(event, "changed");
            assert!(payload.is_null());
            self.calls.lock().unwrap().push(event.into());
        }
    }

    #[test]
    fn commands_use_plugin_settings_host_downloads_and_full_item_lists() {
        let host = TestHost::new();
        let patch = json!({ "tiers": { "currency|s": { "sound": { "id": 2, "volume": 200 } } } });
        let saved = PLUGIN.command(&host, "loot_filter_set", json!({ "patch": patch })).unwrap();
        assert_eq!(saved["tiers"]["currency|s"]["sound"]["id"], 2);
        let config = host.dir(Dir::Config).unwrap().join("settings.json");
        assert_eq!(serde_json::from_str::<Value>(&std::fs::read_to_string(&config).unwrap()).unwrap(), saved);
        assert_eq!(*host.calls.lock().unwrap(), ["changed"]);
        assert_eq!(*host.writes.lock().unwrap(), [config]);
        let state = PLUGIN.command(&host, "loot_filter_get", json!({ "buildLoaded": false })).unwrap();
        assert_eq!(state["items"], json!(["Rawhide Boots"]));
        let currency = state["groups"].as_array().unwrap().iter().find(|g| g["type"] == "currency" && g["tier"] == "s").unwrap();
        assert!(currency["base_types"].as_array().unwrap().len() > 5);
        assert_eq!(currency["look"]["sound"]["id"], 2);
        assert!(state["detected"]["class"].is_null());
        assert_eq!(*host.calls.lock().unwrap(), ["changed", "download"]);
        assert!(PLUGIN.command(&host, "loot_filter_class", json!({ "class": "Ranger" })).unwrap()["weapons"].as_array().unwrap().contains(&json!("bows")));
        assert!(PLUGIN.command(&host, "loot_filter_class", json!({ "class": "Unknown" })).is_err());
        assert!(PLUGIN.command(&host, "loot_filter_set", Value::Null).is_err());
        assert!(PLUGIN.command(&host, "loot_filter_get", json!({ "buildLoaded": "false" })).is_err());
        assert!(PLUGIN.command(&host, "unknown", Value::Null).is_err());
    }

    #[test]
    fn tools_keep_their_schemas_compact_reads_and_change_flags() {
        let host = TestHost::new();
        let defs = PLUGIN.tools(Game::Poe2);
        assert_eq!(defs.iter().map(|t| t.name).collect::<Vec<_>>(), ["get_loot_filter", "set_loot_filter", "save_loot_filter"]);
        assert!(defs.iter().all(|t| t.assistant));
        assert!(defs[0].read_only && defs[0].open_world && !defs[0].idempotent);
        assert!(defs[1..].iter().all(|t| !t.read_only && t.idempotent));
        assert_eq!(defs[1].schema["properties"]["strictness"]["maximum"], 6);
        assert_eq!(defs[1].schema["$defs"]["rule"]["required"], json!(["name", "action"]));
        let read = PLUGIN.call_tool(&host, "get_loot_filter", Map::new()).unwrap_or_else(|_| panic!("read failed"));
        assert!(!read.changed && read.value.get("previews").is_none());
        assert!(read.value["groups"].as_array().unwrap().iter().all(|g| g["base_types"].as_array().unwrap().len() <= 5));
        let patch = json!({ "strictness": 3 }).as_object().unwrap().clone();
        let out = PLUGIN.call_tool(&host, "set_loot_filter", patch).unwrap_or_else(|_| panic!("update failed"));
        assert!(out.changed);
        assert_eq!(out.value["strictness"], 3);
        let args = json!({ "path": 42 }).as_object().unwrap().clone();
        assert!(matches!(PLUGIN.call_tool(&host, "save_loot_filter", args), Err(ToolError::Invalid(_))));
        let args = json!({ "strictness": 7 }).as_object().unwrap().clone();
        assert!(matches!(PLUGIN.call_tool(&host, "set_loot_filter", args), Err(ToolError::Invalid(_))));
        assert!(matches!(PLUGIN.call_tool(&host, "unknown", Map::new()), Err(ToolError::Failed(_))));
    }

    #[test]
    fn saving_uses_atomic_writes_and_keeps_the_license_and_credit() {
        let host = TestHost::new();
        let folder = host.root.join("game");
        std::fs::create_dir_all(&folder).unwrap();
        let patch = json!({ "folder": folder, "file_name": "My filter.filter", "rules": [highlight_rule()] });
        PLUGIN.command(&host, "loot_filter_set", json!({ "patch": patch })).unwrap();
        let path = PLUGIN.command(&host, "loot_filter_save", json!({ "path": null })).unwrap();
        assert_eq!(path, json!(folder.join("My filter.filter")));
        let text = std::fs::read_to_string(path.as_str().unwrap()).unwrap();
        assert!(text.contains("# NeverSink's filter (MIT)"));
        assert!(text.contains("# Customised with PoB Redux (https://pobredux.com)"));
        assert!(text.contains(&format!("# Source: NeverSink {SOURCE_TAG} ({SOURCE_COMMIT})")));
        for line in include_str!("LICENSE").lines() {
            assert!(text.contains(&format!("# {line}\n")));
        }
        assert!(text.contains("Show # PoB Redux: My items"));
        assert!(host.writes.lock().unwrap().contains(&folder.join("My filter.filter")));
        let target = folder.join("another.filter");
        let args = json!({ "path": target }).as_object().unwrap().clone();
        let out = PLUGIN.call_tool(&host, "save_loot_filter", args).unwrap_or_else(|_| panic!("save failed"));
        assert!(out.changed);
        assert_eq!(out.value["path"], json!(target));
    }

    #[test]
    fn save_rejects_online_filters_symlinks_and_invalid_paths_before_downloading() {
        let host = TestHost::new();
        let online = host.root.join("oNlInEfIlTeRs");
        std::fs::create_dir_all(&online).unwrap();
        for path in [online.join("a.filter"), PathBuf::from("relative.filter"), host.root.join("a.txt")] {
            assert!(PLUGIN.command(&host, "loot_filter_save", json!({ "path": path })).is_err());
        }
        #[cfg(unix)]
        {
            let link = host.root.join("link.filter");
            std::os::unix::fs::symlink(host.root.join("absent.filter"), &link).unwrap();
            assert!(PLUGIN.command(&host, "loot_filter_save", json!({ "path": link })).is_err());
            let alias = host.root.join("alias");
            std::os::unix::fs::symlink(online, &alias).unwrap();
            assert!(PLUGIN.command(&host, "loot_filter_save", json!({ "path": alias.join("a.filter") })).is_err());
        }
        assert!(host.calls.lock().unwrap().is_empty());
        assert!(host.writes.lock().unwrap().is_empty());
    }

    #[test]
    fn failed_writes_leave_settings_unchanged_and_emit_nothing() {
        let mut host = TestHost::new();
        PLUGIN.command(&host, "loot_filter_set", json!({ "patch": { "strictness": 3 } })).unwrap();
        host.fail_write = true;
        host.calls.lock().unwrap().clear();
        assert!(PLUGIN.command(&host, "loot_filter_set", json!({ "patch": { "strictness": 4 } })).unwrap_err().contains("write failed"));
        assert_eq!(load(&host).unwrap().strictness, 3);
        assert!(host.calls.lock().unwrap().is_empty());
    }

    #[test]
    fn every_plugin_surface_is_poe2_only() {
        let mut host = TestHost::new();
        host.game = Game::Poe1;
        assert_eq!(PLUGIN.games(), [Game::Poe2]);
        assert!(PLUGIN.tools(Game::Poe1).is_empty());
        assert!(PLUGIN.topics(Game::Poe1).is_empty());
        assert!(PLUGIN.guide(Game::Poe1).is_none());
        assert!(PLUGIN.instructions(Game::Poe1).is_none());
        for name in ["loot_filter_get", "loot_filter_set", "loot_filter_save", "loot_filter_class", "loot_filter_find", "loot_filter_check", "loot_filter_update"] {
            assert!(PLUGIN.command(&host, name, Value::Null).unwrap_err().contains("Path of Exile 2"));
        }
        for name in ["get_loot_filter", "set_loot_filter", "save_loot_filter"] {
            assert!(matches!(PLUGIN.call_tool(&host, name, Map::new()), Err(ToolError::Failed(_))));
        }
        assert_eq!(PLUGIN.topics(Game::Poe2)[0].slug, "loot-filters");
        assert!(PLUGIN.topics(Game::Poe2)[0].text.contains("OnlineFilters"));
        assert!(PLUGIN.guide(Game::Poe2).unwrap().contains("Settings > Plugins"));
        assert!(PLUGIN.instructions(Game::Poe2).unwrap().contains("save_loot_filter"));
    }
}
