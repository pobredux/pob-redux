//! What explains a number of the Calcs tab or of the sidebar: the lines that lead to it and the modifiers it reads.

use redux_core::{calcs_tab, Build, CalcsTab, Game, Result};
use redux_data::{CalcCell, CalcRow, CalcSource};
use redux_mods::{KeywordFlags, ModFlags, ModTag, ModType, Modifier};
use redux_items::val::Val;
use serde_json::{json, Map, Value};

use super::calcs::{shows, Tab};
use super::jewels::{names_of, rarity_of};
use super::nodes::ShownTree;
use super::{wrong, Answer, Read};
use crate::bridge::breakdown::{is_item, is_passive, is_skill, parts, Lists, Row, Shown, JEWEL_START};
use crate::outputs::CalcedView;

pub(super) const METHODS: &[(&str, Answer)] =
    &[("calc_cell_breakdown", calc_cell_breakdown), ("sidebar_breakdown", sidebar_breakdown), ("stat_breakdown", stat_breakdown)];

struct Page<'a> {
    read: &'a Read<'a>,
    build: &'a Build,
    lists: Lists<'a>,
    tree: ShownTree<'a>,
    view: &'a CalcedView,
    supports: Vec<String>,
}

struct Source {
    kind: &'static str,
    name: Option<String>,
    link: Option<Value>,
}

fn calc_cell_breakdown(read: &Read) -> Result<Value> {
    let grid = read.engine.calc_grid().ok_or_else(|| wrong("no Calcs tab layout was loaded"))?;
    let place = |name: &str| read.params[name].as_u64().and_then(|at| usize::try_from(at).ok());
    // The skill picker is the first section.
    let section = place("section").and_then(|at| grid.sections.get(at.checked_sub(2)?));
    let row = section.and_then(|own| own.parts.get(place("sub")?.checked_sub(1)?)).and_then(|own| own.rows.get(place("row")?.checked_sub(1)?));
    let cell = row.and_then(|own| own.cells.get(place("col")?.checked_sub(1)?)).ok_or_else(|| wrong("unknown calc cell"))?;
    let build = match calcs_tab(read.build) {
        CalcsTab::Own(own) => *own,
        _ => read.build.clone(),
    };
    let sources: Vec<CalcSource> = cell.sources.clone();
    let sections = sections_of(read, &build, read.param_text("actor") == Some("minion"), &sources)?;
    Ok(json!({ "sections": sections, "rev": read.session.rev }))
}

fn sidebar_breakdown(read: &Read) -> Result<Value> {
    let place = read.params["rowIndex"].as_u64().unwrap_or(0) as usize;
    let sidebar = super::sidebar::get_sidebar(read)?;
    let row = place.checked_sub(1).and_then(|at| sidebar["rows"].get(at)).ok_or_else(|| wrong(format!("unknown sidebar row {}", read.params["rowIndex"])))?;
    of_line(read, row["stat"].as_str(), row["actor"] == "minion", row["breakdown"].as_str(), row["label"].as_str().or(row["lhs"].as_str()))
}

fn stat_breakdown(read: &Read) -> Result<Value> {
    let is_minion = read.param_text("actor") == Some("minion");
    let sidebar = super::sidebar::get_sidebar(read)?;
    let wanted = |row: &&Value| row["stat"].as_str().is_some() && row["stat"] == read.params["stat"] && (row["actor"] == "minion") == is_minion && row["hasBreakdown"] == true;
    match sidebar["rows"].as_array().into_iter().flatten().find(wanted) {
        Some(row) => of_line(read, row["stat"].as_str(), is_minion, row["breakdown"].as_str(), row["lhs"].as_str()),
        None => Ok(json!({ "sections": [], "rev": read.session.rev })),
    }
}

fn of_line(read: &Read, stat: Option<&str>, is_minion: bool, key: Option<&str>, label: Option<&str>) -> Result<Value> {
    let words = read.engine.words().sidebar()?;
    let rows = if is_minion { &words.minion_rows } else { &words.player_rows };
    let label = label.map(super::without_colours).unwrap_or_default();
    let same_label = |own: &str| label.trim_end_matches(':') == own;
    let of_stat = || rows.iter().filter(|row| stat.is_some() && row.stat.as_deref() == stat);
    let row = of_stat().find(|row| same_label(&row.label)).or_else(|| of_stat().next());
    let mod_names = row.and_then(|row| row.mod_names.as_ref());
    if key.is_none() && mod_names.is_none() {
        return Ok(json!({ "sections": [], "rev": read.session.rev }));
    }
    let ignored = row.map_or(&[][..], |row| &row.ignored_sections);
    let sources = sidebar_sources(read, key, mod_names.map(Vec::as_slice), ignored)?;
    let sections = sections_of(read, read.build, is_minion, &sources)?;
    Ok(json!({ "sections": sections, "actor": if is_minion { "minion" } else { "player" }, "rev": read.session.rev }))
}

/// The lists of the Calcs tab cell that explains the same number, with those for `mod_names` from the same part of the tab.
fn sidebar_sources(read: &Read, key: Option<&str>, mod_names: Option<&[String]>, ignored: &[String]) -> Result<Vec<CalcSource>> {
    let grid = read.engine.calc_grid().ok_or_else(|| wrong("no Calcs tab layout was loaded"))?;
    let explains = |cell: &CalcCell| cell.sources.iter().any(|own| !own.not_for_sidebar && own.breakdown.is_some() && own.breakdown.as_deref() == key);
    let parts = grid.sections.iter().flat_map(|section| &section.parts);
    let found = parts.filter_map(|part| Some((part, part.rows.iter().flat_map(|row| &row.cells).find(|cell| explains(cell))?))).next();
    let only_key = || CalcSource { breakdown: key.map(str::to_string), ..Default::default() };
    let Some((part, cell)) = found else {
        let names = mod_names.map(|names| CalcSource { mod_names: names.to_vec(), names_rows: true, ..Default::default() });
        return Ok([only_key()].into_iter().chain(names).collect());
    };
    let mut sources = cell.sources.clone();
    let with_row = |row: &CalcRow, own: &CalcSource| {
        let mut own = own.clone();
        own.label = own.label.or_else(|| row.label.clone());
        if own.gate.flags.is_empty() {
            own.gate.flags = row.gate.flags.clone();
        }
        if own.gate.not_flags.is_empty() {
            own.gate.not_flags = row.gate.not_flags.clone();
        }
        own.gate.output = own.gate.output.or_else(|| row.gate.output.clone());
        own
    };
    for name in mod_names.into_iter().flatten() {
        for row in &part.rows {
            let own = row.cells.iter().flat_map(|cell| &cell.sources).filter(|own| own.mod_names.contains(name));
            sources.extend(own.map(|own| with_row(row, own)));
        }
    }
    let mut seen: Vec<String> = Vec::new();
    let mut kept: Vec<CalcSource> = Vec::new();
    for own in sources.into_iter().rev() {
        if let Some(label) = &own.label {
            let is_out = seen.contains(label) || ignored.contains(label);
            seen.push(label.clone());
            if is_out {
                continue;
            }
        }
        kept.push(own);
    }
    kept.reverse();
    Ok(if kept.is_empty() { vec![only_key()] } else { kept })
}

fn sections_of(read: &Read, build: &Build, asks_for_minion: bool, sources: &[CalcSource]) -> Result<Vec<Value>> {
    let tab = Tab::of(read, build.clone())?;
    let view: &CalcedView = tab.view();
    let Some(shown) = Shown::of(read.engine, build, view, asks_for_minion) else { return Ok(Vec::new()) };
    let page = Page { read, build, lists: shown.lists(read.engine, build, view), tree: read.shown_tree()?, view, supports: tab.supports(read) };
    let flags = tab.flags();
    let number = |name: &str| page.lists.actor.get(name).or_else(|| tab.number(name));
    let open = sources.iter().filter(|own| shows(&own.gate, &flags, &number));
    let first = sources.first().and_then(|own| own.breakdown.as_deref());
    Ok(open.flat_map(|own| match &own.breakdown {
        Some(key) => page.explained(key, own),
        None => page.modifiers(own, first).into_iter().collect(),
    }).collect())
}

impl Page<'_> {
    fn explained(&self, key: &str, source: &CalcSource) -> Vec<Value> {
        let (lines, mut rows, radius) = parts(&self.lists, key);
        let mut links = Vec::new();
        if let Some(attribute) = key.strip_prefix("Req") {
            let numbers = super::items::Numbers::new(self.read.engine, self.view, self.build);
            rows = self.read.need_rows(self.build, &numbers, attribute).ok();
        } else if DEFENCES.contains(&key) {
            let own = self.defence_rows(key, source.gear_only);
            (rows, links) = own.map_or((None, Vec::new()), |(rows, links)| (Some(rows), links));
        }
        let mut out = Vec::new();
        if let Some(lines) = lines.filter(|lines| !lines.is_empty()) {
            out.push(json!({ "type": "text", "size": 16, "lines": lines, "breakdown": key }));
        }
        if let Some(radius) = radius {
            out.push(json!({ "type": "radius", "radius": radius, "breakdown": key }));
        }
        if let Some(rows) = rows.filter(|rows| !rows.is_empty()) {
            let (label, own) = layout(key, self.lists.base.game, source.gear_only);
            let cols: Vec<Value> = own.iter().map(|(name, label, right)| json!({ "key": name, "label": label, "right": right })).collect();
            out.push(json!({ "type": "table", "label": label, "footer": null, "cols": cols, "rows": rows, "links": links, "breakdown": key }));
        }
        out
    }

    fn modifiers(&self, source: &CalcSource, _first: Option<&str>) -> Option<Value> {
        let mut rows = self.lists.rows(source)?;
        self.join_elements(&mut rows, source);
        if rows.is_empty() {
            return None;
        }
        let typed = source.mod_type.is_some();
        let kind = |row: &Row| if typed { "" } else { type_name(row.ty) };
        rows.sort_by(|a, b| kind(a).cmp(kind(b)).then_with(|| b.name.cmp(&a.name)).then_with(|| b.value.total_cmp(&a.value)));
        let mut out = Vec::new();
        let mut links = Vec::new();
        for (at, row) in rows.iter().enumerate() {
            let from = self.source_of(row.source, row, source);
            let mut shown = Map::new();
            shown.insert("displayValue".into(), if typed { plain((row.value * 100.0 + 0.5).floor() / 100.0) } else { worded(row) }.into());
            if source.names_rows {
                shown.insert("name".into(), spaced(&row.name).into());
            }
            shown.insert("source".into(), from.kind.into());
            if let Some(name) = from.name {
                shown.insert("sourceName".into(), name.into());
            }
            if let Some(own) = row.own.as_deref() {
                let flags = flag_names(own, self.lists.base.game);
                if !flags.is_empty() {
                    shown.insert("flags".into(), flags.join(", ").into());
                }
                let notes = self.notes(own);
                if !notes.is_empty() {
                    shown.insert("tags".into(), notes.join(", ").into());
                }
            }
            if let Some(mut link) = from.link {
                link["row"] = json!(at);
                link["col"] = json!("sourceName");
                links.push(link);
            }
            out.push(Value::Object(shown));
        }
        let columns = [("displayValue", "Value"), ("name", "Stat"), ("flags", "Skill types"), ("tags", "Notes"), ("source", "Source"), ("sourceName", "Source Name")];
        let cols: Vec<Value> = columns.iter().enumerate().map(|(at, (key, label))| json!({ "key": key, "label": label, "right": at == 0 && typed })).collect();
        Some(json!({ "type": "table", "label": source.label, "footer": null, "cols": cols, "rows": out, "links": links }))
    }

    /// The engine keeps a bonus to all elements under each element.
    fn join_elements(&self, rows: &mut [Row], source: &CalcSource) {
        const ELEMENTS: [&str; 3] = ["Fire", "Cold", "Lightning"];
        for end in ["Resist", "ResistMax"] {
            let shared = format!("Elemental{end}");
            if source.enemy || !source.mod_names.contains(&shared) {
                continue;
            }
            let all: Vec<Vec<Row>> = ELEMENTS.iter().filter_map(|element| {
                let own = CalcSource { mod_names: vec![format!("{element}{end}")], names_rows: false, ..source.clone() };
                self.lists.rows(&own)
            }).collect();
            let everywhere = |row: &Row| all.len() == 3 && all.iter().all(|own| own.iter().any(|other| other.source == row.source && other.value == row.value && other.ty == row.ty));
            for row in rows.iter_mut().filter(|row| row.source != 0 && ELEMENTS.iter().any(|element| row.name == format!("{element}{end}"))) {
                if everywhere(row) {
                    row.name = shared.clone();
                }
            }
        }
    }

    fn defence_rows(&self, key: &str, gear_only: bool) -> Option<(Vec<Value>, Vec<Value>)> {
        let engine = self.read.engine;
        let numbers = super::items::Numbers::new(engine, self.view, self.build);
        let names: &[&str] = match key {
            "Armour" | "Evasion" => &[key, "ArmourAndEvasion", "Defences"],
            _ => &[key, "Defences"],
        };
        let mut pieces: Vec<(f64, String, Option<(u32, String)>)> = Vec::new();
        for (slot, item) in self.build.equipped_items() {
            let slot = slot.trim_end_matches(" Swap").to_string();
            let Some(own) = self.read.read_item(item).ok().flatten() else { continue };
            let amount = own.armour.get(key).and_then(Val::as_num).unwrap_or(0.0);
            if amount > 0.0 {
                let name = format!("{}{}", self.colour(rarity_of(item)), names_of(item).0);
                pieces.push((amount, slot, Some((item.id, name))));
            }
        }
        if !gear_only {
            let own = CalcSource { mod_names: names.iter().map(|name| name.to_string()).collect(), mod_type: Some("BASE".into()), ..Default::default() };
            let global: f64 = self.lists.rows(&own)?.iter().map(|row| row.value).sum();
            if global > 0.0 {
                pieces.push((global, "Global".into(), None));
            }
        }
        pieces.sort_by(|a, b| b.0.total_cmp(&a.0));
        let scale = numbers.scaled(names);
        let total: f64 = pieces.iter().map(|piece| piece.0 * scale).sum();
        // A bonus to one slot or a conversion makes other rows than these.
        if !gear_only && (total - self.lists.actor.get(key)?).abs() > 1.0 {
            return None;
        }
        let kinds = |ty: &str| self.lists.rows(&CalcSource { mod_names: names.iter().map(|name| name.to_string()).collect(), mod_type: Some(ty.into()), ..Default::default() });
        let increased: f64 = kinds("INC")?.iter().map(|row| row.value).sum();
        let more = scale / (1.0 + increased / 100.0);
        let mut rows = Vec::new();
        let mut links = Vec::new();
        for (at, (base, slot, item)) in pieces.into_iter().enumerate() {
            let mut row = json!({ "base": plain(base), "source": slot });
            if !gear_only {
                row["total"] = format!("{:.2}", base * scale).into();
                if increased != 0.0 {
                    row["inc"] = format!(" x {:.2}", 1.0 + increased / 100.0).into();
                }
                if (more - 1.0).abs() > 1e-9 {
                    row["more"] = format!(" x {more:.2}").into();
                }
            }
            if let Some((id, name)) = item {
                row["sourceLabel"] = name.into();
                links.push(json!({ "row": at, "col": "sourceLabel", "itemId": id, "slot": slot }));
            }
            rows.push(row);
        }
        Some((rows, links))
    }

    fn source_of(&self, id: u32, row: &Row, asked: &CalcSource) -> Source {
        let other = |kind| Source { kind, name: None, link: None };
        if let Some(cause) = row.cause {
            return other(cause);
        }
        let skill = |name: Option<String>| Source { kind: "Skill", name, link: None };
        if is_item(id) || (JEWEL_START..300_000).contains(&id) && self.build.items.contains_key(&(id - JEWEL_START)) && self.passive(id).is_none() {
            let id = if is_item(id) { id % 50_000 } else { id - JEWEL_START };
            let Some(item) = self.build.items.get(&id) else { return other("Item") };
            let colour = self.colour(rarity_of(item));
            return Source { kind: "Item", name: Some(format!("{colour}{}", names_of(item).0)), link: Some(json!({ "itemId": id, "slot": self.slot_of(id) })) };
        }
        if is_passive(id) {
            return match self.passive(id) {
                Some((id, name)) => Source { kind: "Tree", name: Some(name), link: Some(json!({ "nodeId": id })) },
                None => other("Tree"),
            };
        }
        if is_skill(id) || (500_000..550_000).contains(&id) {
            let effects = &self.read.engine.skills().effects;
            let name = match id {
                300_000..350_000 => {
                    let (group, gem) = ((id - 300_000) / 100, (id - 300_000) % 100);
                    let group = self.build.active_skill_set_ref().and_then(|set| set.groups.get(group as usize));
                    group.and_then(|group| group.gems.get(gem as usize)).map(|gem| gem.skill_id.clone())
                }
                400_000 => Some(self.lists.base.skill.skill_id.clone()),
                410_000..430_000 => self.supports.get(id as usize - 410_000).cloned(),
                _ => None,
            };
            return skill(name.and_then(|id| effects.get(&id)).map(|own| own.name.clone()));
        }
        let from_config = asked.enemy || row.own.as_deref().is_some_and(|own| own.source_id != 0 || !own.tags.is_empty());
        other(if from_config { "Config" } else { "Base" })
    }

    fn passive(&self, id: u32) -> Option<(u32, String)> {
        let starts = [0, 200_000, 205_000, 210_000];
        starts.iter().filter_map(|start| id.checked_sub(*start)).filter(|id| *id > 0).find_map(|id| Some((id, self.tree.node(id)?.name)))
    }

    fn slot_of(&self, id: u32) -> Option<String> {
        let set = self.build.active_item_set_ref()?;
        let (slot, _) = set.slots.iter().find(|(_, own)| **own == id)?;
        // PoB names the slot only for what is worn on the body.
        let is_inside = ["Jewel", "Charm", "Coin", "Abyssal"].iter().any(|kind| slot.contains(kind));
        (!is_inside).then(|| slot.trim_end_matches(" Swap").to_string())
    }

    fn colour(&self, name: &str) -> String {
        self.read.engine.words().sidebar().ok().and_then(|words| words.colours.get(name).cloned()).unwrap_or_default()
    }

    fn notes(&self, own: &Modifier) -> Vec<String> {
        let engine = self.read.engine;
        let name = |stat| {
            let own: &str = engine.stat_name(stat);
            spaced(own.trim_start_matches("Multiplier:"))
        };
        let amount = |value: f64| if own.ty == ModType::Base { format!("{:+}", value.abs()) } else { format!("{}%", plain(value.abs())) };
        let mut base = Some(format!("{} ", amount(own.value)));
        own.tags.iter().filter_map(|tag| match *tag {
            ModTag::Condition { id, neg } => {
                let own = engine.parser().condition_name(id)?;
                Some(format!("Condition: {}{}", if neg { "Not " } else { "" }, spaced(own)))
            }
            ModTag::Multiplier { stat, div, .. } => {
                let each = if div == 1.0 { String::new() } else { format!("{} ", plain(div)) };
                Some(format!("{}per {each}{}", base.take().unwrap_or_default(), name(stat)))
            }
            ModTag::PercentStat { stat, percent } | ModTag::UnroundedPercentStat { stat, percent } => {
                base = None;
                Some(format!("{}% of {}", amount(own.value * percent), name(stat)))
            }
            ModTag::StatThreshold { stat, threshold, upper } => Some(format!("If {} {} {}", name(stat), if upper { "<=" } else { ">=" }, plain(threshold))),
            ModTag::TotalLimit(limit) => Some(format!("Limited to {}", amount(limit))),
            _ => None,
        }).collect()
    }
}

fn type_name(ty: ModType) -> &'static str {
    match ty {
        ModType::Base => "BASE",
        ModType::Flag => "FLAG",
        ModType::Inc => "INC",
        ModType::Max | ModType::Min => "MAX",
        ModType::More => "MORE",
        ModType::Override => "OVERRIDE",
    }
}

fn plain(value: f64) -> String {
    let digits = value.abs().max(1.0).log10().floor() as usize + 1;
    let text = format!("{value:.*}", 14 - digits.min(14));
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

/// C's `%+g`.
fn general_signed(value: f64) -> String {
    let digits = if value == 0.0 { 0 } else { value.abs().log10().floor() as i32 };
    if !(-4..6).contains(&digits) {
        let text = format!("{value:+.5e}");
        let (number, power) = text.split_once('e').unwrap_or((&text, "0"));
        let number = if number.contains('.') { number.trim_end_matches('0').trim_end_matches('.') } else { number };
        let power: i32 = power.parse().unwrap_or(0);
        return format!("{number}e{}{:02}", if power < 0 { '-' } else { '+' }, power.abs());
    }
    let text = format!("{value:+.*}", (5 - digits).max(0) as usize);
    if text.contains('.') { text.trim_end_matches('0').trim_end_matches('.').to_string() } else { text }
}

fn worded(row: &Row) -> String {
    let value = row.value;
    let either = |more: &str, less: &str| if value >= 0.0 { format!("{}% {more}", plain(value)) } else { format!("{}% {less}", plain(-value)) };
    match row.ty {
        ModType::Base => format!("{} base", general_signed(value)),
        ModType::Inc => either("increased", "reduced"),
        ModType::More => either("more", "less"),
        ModType::Flag => "True".into(),
        ModType::Override => format!("Override: {}", plain(value)),
        ModType::Min | ModType::Max => plain(value),
    }
}

/// PoB puts a space before a capital or a digit that follows a small letter.
fn spaced(name: &str) -> String {
    let mut out = String::with_capacity(name.len() + 8);
    let chars: Vec<char> = name.chars().collect();
    let small = |c: char| c.is_ascii_lowercase();
    for (at, &c) in chars.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| chars[at]);
        let earlier = at.checked_sub(2).map(|at| chars[at]);
        let starts = c.is_ascii_uppercase() && before.is_some_and(|own| small(own) || own.is_ascii_digit() || own == ':' && earlier.is_some_and(|own| small(own) || own.is_ascii_digit()));
        if starts || c.is_ascii_digit() && before.is_some_and(small) {
            out.push(' ');
        }
        out.push(c);
    }
    out
}

fn flag_names(own: &Modifier, game: Game) -> Vec<String> {
    let title = |name: &str| name.split('_').map(|word| word[..1].to_string() + &word[1..].to_lowercase()).collect::<String>();
    let mut names: Vec<String> = own.flags.iter_names().map(|(name, _)| match name {
        "ONE_HAND" => "Weapon1H".into(),
        "TWO_HAND" => "Weapon2H".into(),
        "WEAPON_RANGED" => "WeaponRanged".into(),
        _ => title(name),
    }).collect();
    if game == Game::Poe2 && own.flags.contains(ModFlags::AREA | ModFlags::PROJECTILE) {
        names.push("SourceMask".into());
    }
    names.extend(own.keyword_flags.iter_names().filter(|(name, _)| *name != "HERALD").map(|(name, _)| title(name)));
    if own.keyword_flags.contains(KeywordFlags::HERALD) {
        names.push("Herald".into());
    }
    names.sort();
    names
}

const DEFENCES: [&str; 4] = ["Armour", "Evasion", "EnergyShield", "Ward"];

type Column = (&'static str, &'static str, bool);

const RESERVED: &[Column] = &[("skillName", "Skill", false), ("base", "Base", false), ("mult", "MCM", false), ("more", "More/less", false), ("inc", "Inc/red", false), ("efficiency", "Efficiency", false), ("efficiencyMore", "Efficiency More/less", false), ("count", "Count", false), ("total", "Reservation", false)];
const EFFICIENCY: &[Column] = &[("skillName", "Skill", false), ("inc", "Inc/red", false), ("more", "More/less", false), ("total", "Efficiency", false)];
const HIT: &[Column] = &[("source", "From", true), ("base", "Base", false), ("inc", "Inc/red", false), ("more", "More/less", false), ("convSrc", "Converted Damage", false), ("total", "Total", false), ("convDst", "Conversion", false), ("gainDst", "Gain", false)];
const SLOTS: &[Column] = &[("base", "Base", true), ("inc", "Inc/red", false), ("more", "More/less", false), ("total", "Total", true), ("source", "Source", false), ("sourceLabel", "Name", false)];
const GEAR: &[Column] = &[("base", "Value", true), ("source", "Source", false), ("sourceLabel", "Name", false)];
const LEECH: &[Column] = &[("type", "Damage Type", false), ("hitDmg", "Hit Dmg", false), ("share", "Hit Share", false), ("dmg", "Leechable Dmg", false), ("pct", "Leech %", false), ("baseLeech", "Base Leech", false)];
const LEECH_CRIT: &[Column] = &[("type", "Damage Type", false), ("hitDmg", "Crit Dmg", false), ("share", "Hit Share", false), ("dmg", "Leechable Dmg", false), ("pct", "Leech %", false), ("baseLeech", "Base Leech", false)];
const MOST_TAKEN: &[Column] = &[("type", "Type", false), ("pool", "Pool", false), ("incoming", "Incoming", false), ("multi", "Multi", false), ("taken", "Taken", false)];
const FROM_ENEMY: &[Column] = &[("type", "Type", false), ("value", "Value", false), ("mult", "Mult", false), ("crit", "Crit", false), ("convMult", "Conversion", false), ("final", "Final", false), ("from", "From", false)];
const AFTER: &[Column] = &[("type", "Type", false), ("incoming", "Incoming", false), ("mult", "Mult", false), ("value", "Value", false)];
const VALUES: &[Column] = &[("type", "Type", false), ("value", "Value", false)];
const DEGEN: &[Column] = &[("type", "Type", false), ("degen", "Degen", false)];
const DEGEN_TYPE: &[Column] = &[("type", "Base Type", false), ("base", "Base", false), ("conv", "Taken As Percent", false), ("mult", "Multiplier", false), ("total", "Total", false)];
const DEGEN_ALL: &[Column] = &[("type", "Base Type", false), ("type2", "Final Type", false), ("base", "Base", false), ("conv", "Taken As Percent", false), ("mult", "Multiplier", false), ("total", "Total", false)];

/// The title and the columns of the table for `key`.
fn layout(key: &str, game: Game, gear_only: bool) -> (Option<String>, Vec<Column>) {
    let own = key.split_once('.').map_or(key, |(_, own)| own);
    let titled = |title: &str, columns: &[Column]| (Some(title.to_string()), columns.to_vec());
    let of_status = |name: &'static str| (Some("Resulting ailment effect".to_string()), vec![("thresh", "Ailment Threshold", false), ("effect", name, false)]);
    let without = |columns: &[Column], out: &str| (None, columns.iter().filter(|own| own.0 != out).copied().collect());
    match own {
        "ReqStr" => (None, vec![("req", "Str", false), ("source", "Source", false), ("sourceName", "Source Name", false)]),
        "ReqDex" => (None, vec![("req", "Dex", false), ("source", "Source", false), ("sourceName", "Source Name", false)]),
        "ReqInt" => (None, vec![("req", "Int", false), ("source", "Source", false), ("sourceName", "Source Name", false)]),
        _ if DEFENCES.contains(&own) => (None, if gear_only { GEAR } else { SLOTS }.to_vec()),
        "LifeReserved" | "ManaReserved" | "SpiritReserved" => if game == Game::Poe1 { without(RESERVED, "count") } else { (None, RESERVED.to_vec()) },
        "LifeReservationEfficiency" | "ManaReservationEfficiency" => (None, EFFICIENCY.to_vec()),
        "totalEnemyDamage" => titled("Total damage from the enemy", FROM_ENEMY),
        "totalTakenDamage" => titled("Total damage taken from the enemy after taken as", VALUES),
        "totalTakenHit" => titled("Total damage taken after mitigation", AFTER),
        "NetLifeRegen" => titled("Total Life Degen", DEGEN),
        "NetManaRegen" => titled("Total Mana Degen", DEGEN),
        "NetEnergyShieldRegen" => titled("Total Energy Shield Degen", DEGEN),
        "TotalBuildDegen" => (None, DEGEN_ALL.to_vec()),
        "ChillDPS" => of_status("Chill Effect"),
        "ShockDPS" => of_status("Shock Effect"),
        "ScorchDPS" => of_status("Scorch Effect"),
        "BrittleDPS" => of_status("Brittle Effect"),
        "SapDPS" => of_status("Sap Effect"),
        _ if own.ends_with("BuildDegen") => (None, DEGEN_TYPE.to_vec()),
        _ if own.ends_with("MaximumHitTaken") => titled("Maximum hit damage breakdown", MOST_TAKEN),
        _ if own.ends_with("TakenDamage") => titled("Taken", VALUES),
        _ if own.ends_with("LeechBaseCrit") => titled("Critical Hits", LEECH_CRIT),
        _ if own.ends_with("LeechBase") => titled("Non-Crit Hits", LEECH),
        _ => if game == Game::Poe2 { without(HIT, "gainDst") } else { (None, HIT.to_vec()) },
    }
}
