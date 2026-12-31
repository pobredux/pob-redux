use std::collections::BTreeMap;
use std::sync::{Arc, RwLock};

use rustc_hash::FxHashMap;
use serde::Deserialize;

use crate::number::to_number;
use crate::pattern;
use crate::val::{Table, Val};

#[derive(Clone, Copy, Default, Deserialize)]
struct Consts {
    attack: f64,
    spell: f64,
    thorns: f64,
    banner: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mod {
    pub name: Arc<str>,
    pub kind: Arc<str>,
    pub value: Val,
    pub flags: u64,
    pub keyword_flags: u64,
    pub tags: Vec<Val>,
    pub source: Option<Arc<str>>,
}

impl Mod {
    pub fn is_list(&self, name: &str) -> bool {
        &*self.name == name && &*self.kind == "LIST"
    }

    fn from_val(v: &Val) -> Self {
        let text = |key| match v.get(key) {
            Val::Str(s) => s.clone(),
            _ => Arc::from(""),
        };
        Mod {
            name: text("name"),
            kind: text("type"),
            value: v.get("value").clone(),
            flags: bits(v.get("flags")),
            keyword_flags: bits(v.get("keywordFlags")),
            tags: v.items().to_vec(),
            source: v.get("source").as_str().map(Arc::from),
        }
    }

    pub fn to_val(&self) -> Val {
        let mut table = Table { list: self.tags.clone(), map: BTreeMap::new() };
        table.map.insert("name".into(), Val::Str(self.name.clone()));
        table.map.insert("type".into(), Val::Str(self.kind.clone()));
        if !self.value.is_nil() {
            table.map.insert("value".into(), self.value.clone());
        }
        table.map.insert("flags".into(), Val::Num(self.flags as f64));
        table.map.insert("keywordFlags".into(), Val::Num(self.keyword_flags as f64));
        if let Some(source) = &self.source {
            table.map.insert("source".into(), Val::Str(source.clone()));
        }
        Val::Table(Box::new(table))
    }
}

fn bits(v: &Val) -> u64 {
    v.as_num().unwrap_or(0.0) as u64
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Parsed {
    pub mods: Option<Vec<Mod>>,
    pub extra: Option<String>,
}

impl Parsed {
    pub fn understood(&self) -> bool {
        self.mods.is_some() && self.extra.is_none()
    }
}

#[derive(Deserialize)]
struct RawEntry {
    p: String,
    #[serde(default)]
    v: Val,
    default: Option<Outcome>,
    #[serde(default)]
    by: FxHashMap<String, Outcome>,
    #[serde(default)]
    at: FxHashMap<String, Outcome>,
}

#[derive(Clone, Default, Deserialize)]
struct Outcome {
    #[serde(default)]
    r: Val,
    #[serde(default)]
    x: Val,
}

struct Entry {
    pattern: String,
    prefix: String,
    anchored: bool,
    value: Val,
    call: Option<Call>,
}

struct Call {
    default: Outcome,
    by_words: FxHashMap<String, Outcome>,
    /// Whole answers for captures that no straight line through the numbers gives.
    by_captures: FxHashMap<String, Outcome>,
}

#[derive(Default)]
struct List(Vec<Entry>);

impl<'de> Deserialize<'de> for List {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let raw = Vec::<RawEntry>::deserialize(d)?;
        Ok(List(
            raw.into_iter()
                .map(|e| {
                    let (anchored, prefix) = literal_prefix(&e.p);
                    Entry { prefix, anchored, pattern: e.p, value: e.v, call: e.default.map(|default| Call { default, by_words: e.by, by_captures: e.at }) }
                })
                .collect(),
        ))
    }
}

fn literal_prefix(pattern: &str) -> (bool, String) {
    let (anchored, rest) = match pattern.strip_prefix('^') {
        Some(rest) => (true, rest),
        None => (false, pattern),
    };
    let mut out = String::new();
    for c in rest.chars() {
        if "*?-".contains(c) {
            out.pop();
            break;
        }
        if "^$+.([%".contains(c) {
            break;
        }
        out.push(c);
    }
    (anchored, out)
}

#[derive(Deserialize)]
pub struct Parser {
    special: List,
    #[serde(rename = "preFlag")]
    pre_flag: List,
    tag: List,
    form: List,
    #[serde(rename = "preSkill")]
    pre_skill: List,
    skill: List,
    pen: List,
    name: List,
    #[serde(rename = "baseCost")]
    base_cost: List,
    cost: List,
    #[serde(rename = "flagType")]
    flag_type: List,
    flag: List,
    suffix: List,
    regen: Val,
    degen: Val,
    damage: Val,
    #[serde(default)]
    status: Val,
    unsupported: Val,
    jewel: BTreeMap<String, String>,
    #[serde(default)]
    cluster: Val,
    #[serde(default)]
    nearby: Vec<[String; 2]>,
    consts: Consts,
    #[serde(skip)]
    cache: RwLock<FxHashMap<String, Arc<Parsed>>>,
}

struct Hit<'a> {
    entry: &'a Entry,
    caps: Vec<String>,
}

impl Hit<'_> {
    fn cap(&self, index: usize) -> &str {
        self.caps.get(index).map_or("", String::as_str)
    }

    fn value(&self) -> Val {
        match &self.entry.call {
            Some(_) => self.call().0,
            None => self.entry.value.clone(),
        }
    }

    fn call(&self) -> (Val, Val) {
        let Some(call) = &self.entry.call else {
            return (self.entry.value.clone(), Val::Nil);
        };
        if let Some(whole) = call.by_captures.get(&self.caps.join("\u{1}")) {
            return (whole.r.clone(), whole.x.clone());
        }
        let mut key = String::new();
        for cap in self.caps.iter().filter(|c| to_number(c).is_none()) {
            if !key.is_empty() {
                key.push('\u{1}');
            }
            key.push_str(cap);
        }
        let outcome = if key.is_empty() { &call.default } else { call.by_words.get(&key).unwrap_or(&call.default) };
        (fill(&outcome.r, &self.caps), fill(&outcome.x, &self.caps))
    }
}

fn fill(v: &Val, caps: &[String]) -> Val {
    let Val::Table(table) = v else {
        return v.clone();
    };
    if let Some(terms) = table.map.get("$n") {
        let mut sum = table.map.get("$b").and_then(Val::as_num).unwrap_or(0.0);
        for term in terms.items() {
            if let [Val::Num(index), Val::Num(slope)] = term.items() {
                sum += slope * caps.get(*index as usize - 1).and_then(|c| to_number(c)).unwrap_or(0.0);
            }
        }
        return Val::Num(sum);
    }
    if let Some(terms) = table.map.get("$q") {
        let mut product = table.map.get("$k").and_then(Val::as_num).unwrap_or(0.0);
        for term in terms.items() {
            if let [Val::Num(index), Val::Num(power)] = term.items() {
                let value = caps.get(*index as usize - 1).and_then(|c| to_number(c)).unwrap_or(0.0);
                product *= value.powf(*power);
            }
        }
        return Val::Num(product);
    }
    if let Some(Val::Str(text)) = table.map.get("$s") {
        let mut parts = text.split('\u{1}');
        let mut out = parts.next().unwrap_or("").to_string();
        while let (Some(slot), after) = (parts.next(), parts.next()) {
            let (index, form) = slot.split_at(slot.len().min(1));
            let cap = index.parse::<usize>().ok().and_then(|i| caps.get(i.wrapping_sub(1))).map_or("", String::as_str);
            match form {
                "t" => out.push_str(&title_case(cap)),
                "n" => out.push_str(&title_case(cap).replace(' ', "")),
                "u" => out.push_str(&first_upper(cap)),
                _ => out.push_str(cap),
            }
            out.push_str(after.unwrap_or(""));
        }
        return Val::str(out);
    }
    Val::Table(Box::new(Table {
        list: table.list.iter().map(|x| fill(x, caps)).collect(),
        map: table.map.iter().map(|(k, x)| (k.clone(), fill(x, caps))).collect(),
    }))
}

pub fn first_upper(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |c| c.to_ascii_uppercase().to_string() + chars.as_str())
}

pub fn title_case(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut inside = false;
    for c in text.chars() {
        out.push(if inside { c } else { c.to_ascii_uppercase() });
        inside = c.is_ascii_alphanumeric() || c == '\'';
    }
    out
}

impl List {
    fn scan(&self, line: &mut String, plain: bool) -> Option<Hit<'_>> {
        let lower = line.to_ascii_lowercase();
        let mut best: Option<(usize, usize, Hit)> = None;
        for entry in &self.0 {
            let found = if plain {
                lower.find(&entry.pattern).map(|at| (at, at + entry.pattern.len(), Vec::new()))
            } else {
                if entry.anchored {
                    if !lower.starts_with(&entry.prefix) {
                        continue;
                    }
                } else if !entry.prefix.is_empty() && !lower.contains(&entry.prefix) {
                    continue;
                }
                pattern::find(&lower, &entry.pattern).map(|m| (m.start, m.end, m.caps.iter().map(|c| c.to_string()).collect()))
            };
            let Some((start, end, caps)) = found else {
                continue;
            };
            let better = best.as_ref().is_none_or(|(s, e, hit)| {
                start < *s || (start == *s && (end > *e || (end == *e && entry.pattern.len() > hit.entry.pattern.len())))
            });
            if better {
                best = Some((start, end, Hit { entry, caps }));
            }
        }
        let (start, end, hit) = best?;
        if let (Some(before), Some(after)) = (line.get(..start), line.get(end..)) {
            *line = format!("{before}{after}");
        }
        Some(hit)
    }
}

fn mod_list(v: &Val) -> Option<Vec<Mod>> {
    match v {
        Val::Nil => None,
        Val::Table(t) if t.list.is_empty() && t.map.contains_key("name") => Some(vec![Mod::from_val(v)]),
        _ => Some(v.items().iter().map(Mod::from_val).collect()),
    }
}

fn made(name: &str, value: Val, tags: Vec<Val>) -> Mod {
    Mod { name: name.into(), kind: "LIST".into(), value, flags: 0, keyword_flags: 0, tags, source: None }
}

fn nested(inner: &Mod) -> Val {
    Val::table([("mod", inner.to_val())])
}

fn words(text: &str) -> usize {
    text.split_ascii_whitespace().count()
}

enum Names {
    None,
    Many(Vec<String>),
}

impl Names {
    fn from(v: &Val) -> Self {
        match v {
            Val::Str(s) => Names::Many(vec![s.to_string()]),
            Val::Table(_) => Names::Many(v.strings()),
            _ => Names::None,
        }
    }
}

const AILMENT_WORDS: [&str; 1] = ["used manually"];

impl Parser {
    pub fn parse(&self, line: &str) -> Arc<Parsed> {
        if let Some(found) = self.cache.read().ok().and_then(|c| c.get(line).cloned()) {
            return found;
        }
        let parsed = Arc::new(self.parse_fresh(line));
        if let Ok(mut cache) = self.cache.write() {
            if cache.len() > 200_000 {
                cache.clear();
            }
            cache.insert(line.to_string(), parsed.clone());
        }
        parsed
    }

    fn is_poe1(&self) -> bool {
        !self.nearby.is_empty()
    }

    fn parse_fresh(&self, line: &str) -> Parsed {
        let mut parsed = self.ordered(line);
        if self.is_poe1() {
            if !parsed.understood() {
                let mut near = line.to_ascii_lowercase();
                if pattern::is_match(&near, "within [%d%.]+ metre") {
                    for [from, to] in &self.nearby {
                        near = pattern::gsub(&near, from, to).into_owned();
                    }
                    let retried = self.ordered(&near);
                    if retried.understood() {
                        parsed = retried;
                    }
                }
            }
            return parsed;
        }
        if !parsed.understood() && pattern::is_match(line, "^%d+%%? to ") {
            let signed = self.pass(&format!("+{line}"), 1);
            if signed.understood() {
                parsed = signed;
            }
        }
        if !parsed.understood() {
            if let Some(mods) = self.tribute(line) {
                parsed = Parsed { mods: Some(mods), extra: None };
            }
        }
        parsed
    }

    fn ordered(&self, line: &str) -> Parsed {
        let first = self.pass(line, 1);
        if first.mods.is_some() && first.extra.is_some() {
            return self.pass(line, 2);
        }
        first
    }

    fn tribute(&self, line: &str) -> Option<Vec<Mod>> {
        let (base, tag) = if let Some(m) = pattern::find(line, "^(.+) if you have at least (%d+) Tribute$") {
            let tag = [("type", Val::str("StatThreshold")), ("stat", Val::str("Tribute")), ("threshold", Val::Num(to_number(m.cap(1))?))];
            (m.cap(0), Val::table(tag))
        } else {
            let m = pattern::find(line, "^(.+) per (%d+) Tribute$")?;
            let tag = [
                ("type", Val::str("PerStat")),
                ("stat", Val::str("Tribute")),
                ("actor", Val::str("parent")),
                ("div", Val::Num(to_number(m.cap(1))?)),
            ];
            (m.cap(0), Val::table(tag))
        };
        let parsed = self.pass(&pattern::gsub(base, "^%d+ to ", "+%0"), 1);
        let mut mods = parsed.understood().then_some(parsed.mods)??;
        if mods.is_empty() {
            return None;
        }
        for m in &mut mods {
            m.tags.push(tag.clone());
        }
        Some(mods)
    }

    fn special(&self, line: &str) -> Option<Parsed> {
        let mut rest = line.to_string();
        let hit = self.special.scan(&mut rest, false)?;
        if !rest.is_empty() {
            return None;
        }
        let (result, extra) = hit.call();
        Some(Parsed { mods: mod_list(&result), extra: extra.as_str().map(str::to_string) })
    }

    fn pass(&self, input: &str, order: u8) -> Parsed {
        let lower = input.to_ascii_lowercase();
        for (text, kind) in &self.jewel {
            if text.contains('(') && pattern::find(&lower, text).is_some_and(|m| !m.caps.is_empty()) || *text == lower {
                let value = Val::table([("type", Val::str(kind))]);
                return Parsed { mods: Some(vec![made("JewelFunc", value, Vec::new())]), extra: None };
            }
        }
        let known = |mods: &Val| Parsed { mods: mod_list(mods), extra: None };
        if self.cluster.has(&lower) {
            return known(self.cluster.get(&lower));
        }
        if self.unsupported.has(&lower) {
            return Parsed { mods: Some(Vec::new()), extra: Some(input.to_string()) };
        }
        if let Some(found) = self.special(input) {
            return found;
        }
        if self.is_poe1() {
            if let Some(m) = pattern::find(&lower, "^while a (%l+ ?%l* ?%l*) is in your presence, (.+)$") {
                let var = match m.cap(0) {
                    "unique enemy" => Some("RareOrUnique"),
                    "pinnacle atlas boss" => Some("PinnacleBoss"),
                    _ => None,
                };
                if let Some((var, mut found)) = var.zip(self.special(m.cap(1))) {
                    let tag = Val::table([("type", Val::str("ActorCondition")), ("actor", Val::str("enemy")), ("var", Val::str(var))]);
                    for m in found.mods.iter_mut().flatten() {
                        m.tags.push(tag.clone());
                    }
                    return found;
                }
            }
        }
        if let Some(m) = pattern::find(input, "^Added Small Passive Skills also grant: (.+)$") {
            return Parsed { mods: Some(vec![made("AddToClusterJewelNode", Val::str(m.cap(0)), Vec::new())]), extra: None };
        }
        self.general(format!("{input} "), order)
    }

    fn tag(&self, line: &mut String) -> Val {
        self.tag.scan(line, false).map_or(Val::Nil, |hit| hit.value())
    }

    fn general(&self, mut line: String, order: u8) -> Parsed {
        let pre_flag = self.pre_flag.scan(&mut line, false).map_or(Val::Nil, |h| h.value());
        let mut skill = self.pre_skill.scan(&mut line, false).map_or(Val::Nil, |h| h.value());
        let Some(form_hit) = self.form.scan(&mut line, false) else {
            return Parsed { mods: None, extra: Some(line) };
        };
        let form = form_hit.entry.value.as_str().unwrap_or("");
        let nothing = |line: String| Parsed { mods: Some(Vec::new()), extra: Some(line) };

        let tag = self.tag(&mut line);
        let tag2 = if tag.truthy() { self.tag(&mut line) } else { Val::Nil };
        if order == 2 && skill.is_nil() {
            skill = self.skill.scan(&mut line, false).map_or(Val::Nil, |h| h.value());
        }

        let mut flag_type = Val::Nil;
        let mut name = Val::Nil;
        let single = match form {
            "PEN" => Some(&self.pen),
            "BASECOST" => Some(&self.base_cost),
            "TOTALCOST" => Some(&self.cost),
            _ => None,
        };
        if let Some(list) = single {
            match list.scan(&mut line, true) {
                Some(hit) => name = hit.value(),
                None => return nothing(line),
            }
            self.name.scan(&mut line, true);
        } else {
            if form == "FLAG" {
                match self.flag_type.scan(&mut line, false) {
                    Some(hit) => flag_type = hit.value(),
                    None => return Parsed { mods: None, extra: Some(line) },
                }
            }
            if let Some(hit) = self.name.scan(&mut line, true) {
                name = hit.value();
            }
        }
        if order == 1 && skill.is_nil() {
            skill = self.skill.scan(&mut line, false).map_or(Val::Nil, |h| h.value());
        }
        let mut flag = self.flag.scan(&mut line, true).map_or(Val::Nil, |h| h.value());

        let first = form_hit.cap(0);
        let number = to_number(first);
        let base_value = number.map_or_else(|| Val::str(first), Val::Num);
        let negative = number.map_or(Val::Nil, |n| Val::Num(-n));
        let mut names = Names::from(&name);
        let mut kinds = vec!["BASE".to_string()];
        let mut values = vec![base_value.clone()];
        let mut suffix = Val::Nil;
        let mut extra_tags = Val::Nil;
        let mut each_tags: Vec<Vec<Val>> = Vec::new();
        let mut thorns = false;
        let hand_tag = || Val::table([("tag", Val::table([("type", Val::str("Condition")), ("var", Val::str("{Hand}Attack"))]))]);
        let resource = |table: &Val, index: usize| Names::from(table.get(form_hit.cap(index)));
        match form {
            "INC" => kinds = vec!["INC".into()],
            "RED" => {
                values = vec![negative];
                kinds = vec!["INC".into()];
            }
            "MORE" => kinds = vec!["MORE".into()],
            "LESS" => {
                values = vec![negative];
                kinds = vec!["MORE".into()];
            }
            "BASE" | "GAIN" | "LOSE" | "GRANTS" | "GRANTS_GLOBAL" | "REMOVES" => {
                if matches!(form, "LOSE" | "REMOVES") {
                    values = vec![negative];
                }
                if matches!(form, "GRANTS" | "REMOVES") {
                    extra_tags = hand_tag();
                }
                suffix = self.suffix.scan(&mut line, true).map_or(Val::Nil, |h| h.value());
            }
            "REGENPERCENT" | "DEGENPERCENT" | "REGENFLAT" | "DEGENFLAT" => {
                names = resource(if form.starts_with('R') { &self.regen } else { &self.degen }, 1);
                if form.ends_with("PERCENT") {
                    suffix = Val::str("Percent");
                }
            }
            "DEGEN" => {
                let Some(kind) = self.damage.get(form_hit.cap(1)).as_str() else {
                    return nothing(line);
                };
                names = Names::Many(vec![format!("{kind}Degen")]);
                suffix = Val::str("");
            }
            "DMG" | "DMGATTACKS" | "DMGSPELLS" | "DMGBOTH" | "DMGTHORNS" | "DMGTHORNSBASE" | "DMGTHORNS_LIFE" => {
                let whole = matches!(form, "DMGTHORNSBASE" | "DMGTHORNS_LIFE");
                let Some(kind) = self.damage.get(form_hit.cap(if whole { 0 } else { 2 })).as_str() else {
                    return nothing(line);
                };
                names = Names::Many(vec![format!("{kind}Min"), format!("{kind}Max")]);
                let read = |i| to_number(form_hit.cap(i)).map_or(Val::Nil, Val::Num);
                values = if whole { vec![Val::Num(1.0), Val::Num(1.0)] } else { vec![read(0), read(1)] };
                let keywords = match form {
                    "DMGATTACKS" => self.consts.attack as u64,
                    "DMGSPELLS" => self.consts.spell as u64,
                    "DMGBOTH" => self.consts.attack as u64 | self.consts.spell as u64,
                    _ => 0,
                };
                if keywords != 0 && flag.is_nil() {
                    flag = Val::table([("keywordFlags", Val::Num(keywords as f64))]);
                }
                thorns = whole || form == "DMGTHORNS" && flag.is_nil();
                if form == "DMGTHORNS_LIFE" {
                    for i in [1, 2] {
                        let tag = [("type", Val::str("PercentStat")), ("stat", Val::str("Life")), ("percent", read(i))];
                        each_tags.push(vec![Val::table(tag)]);
                    }
                }
            }
            "FLAG" => {
                names = Names::from(if flag_type.is_table() { flag_type.get("name") } else { &flag_type });
                kinds = vec![flag_type.get("type").as_str().unwrap_or("FLAG").to_string()];
                values = vec![if flag_type.has("value") { flag_type.get("value").clone() } else { Val::Bool(true) }];
            }
            "IMMUNE" => {
                let effect = line.trim_end().to_ascii_lowercase();
                let pair = pattern::find(&effect, "^(.-) and (.*)");
                let count = words(&effect);
                match &pair {
                    Some(m) => {
                        if count > 3 && (words(m.cap(0)) > 2 || words(m.cap(1)) > 2) {
                            return nothing(line);
                        }
                    }
                    None => {
                        if !(1..=2).contains(&count) || AILMENT_WORDS.contains(&&*effect) {
                            return nothing(line);
                        }
                    }
                }
                let name_of = |status: &str| {
                    let known = self.status.get(status).as_str().unwrap_or(status);
                    known.split_ascii_whitespace().map(first_upper).collect::<String>() + "Immune"
                };
                names = Names::Many(match &pair {
                    Some(m) => vec![name_of(m.cap(0)), name_of(m.cap(1))],
                    None => vec![name_of(&effect)],
                });
                kinds = vec!["FLAG".into()];
                values = vec![Val::Bool(true)];
                line.clear();
            }
            "OVERRIDE" => kinds = vec!["OVERRIDE".into()],
            "DOUBLED" => {
                if let Names::Many(list) = &names {
                    if let Some(first) = list.first().cloned() {
                        names = Names::Many(vec![first.clone(), format!("Multiplier:{first}Doubled")]);
                        kinds = vec!["MORE".into(), "OVERRIDE".into()];
                        values = vec![Val::Num(100.0), Val::Num(1.0)];
                        let tag = [
                            ("type", Val::str("Multiplier")),
                            ("var", Val::str(format!("{first}Doubled"))),
                            ("globalLimit", Val::Num(100.0)),
                            ("globalLimitKey", Val::str(format!("{first}DoubledLimit"))),
                        ];
                        each_tags.push(vec![Val::table(tag)]);
                    }
                }
            }
            _ => {}
        }
        let Names::Many(names) = names else {
            return nothing(line);
        };

        let (mut flags, mut keyword_flags) = (0, 0);
        let mut tags: Vec<Val> = Vec::new();
        let mut misc: BTreeMap<&str, &Val> = BTreeMap::new();
        if thorns {
            flags |= self.consts.thorns as u64;
        }
        if form.starts_with("DMG") || form.contains("DEGEN") || form.contains("REGEN") || matches!(form, "FLAG" | "IMMUNE") {
            name = Val::Nil;
        }
        for data in [&name, &pre_flag, &flag, &tag, &tag2, &skill, &extra_tags] {
            if !data.is_table() {
                continue;
            }
            flags |= bits(data.get("flags"));
            keyword_flags |= bits(data.get("keywordFlags"));
            if data.has("tag") {
                let own: Vec<&Val> = data.items().iter().map(|e| e.get("tag")).collect();
                if own.first().is_some_and(|t| !t.is_nil()) {
                    each_tags = own.into_iter().map(|t| if t.is_nil() { Vec::new() } else { vec![t.clone()] }).collect();
                } else {
                    tags.push(data.get("tag").clone());
                }
            } else if data.has("tagList") {
                if data.items().first().is_some_and(|e| e.has("tagList")) {
                    each_tags = data.items().iter().map(|e| e.get("tagList").items().to_vec()).collect();
                } else {
                    tags.extend(data.get("tagList").items().iter().cloned());
                }
            }
            misc.extend(data.entries());
        }
        let has = |key: &str| misc.get(key).is_some_and(|v| v.truthy());
        let suffix = suffix.as_str().or_else(|| misc.get("modSuffix").and_then(|v| v.as_str())).unwrap_or("").to_string();
        let pick = |list: &[Val], i: usize| if list.len() > 1 { list.get(i).cloned().unwrap_or_default() } else { list.first().cloned().unwrap_or_default() };
        let mut mods: Vec<Mod> = names
            .iter()
            .enumerate()
            .map(|(i, name)| {
                let mut tags = tags.clone();
                tags.extend(each_tags.get(i).into_iter().flatten().cloned());
                Mod {
                    name: format!("{name}{suffix}").into(),
                    kind: kinds.get(i).or(kinds.first()).map_or("", String::as_str).into(),
                    value: pick(&values, i),
                    flags,
                    keyword_flags,
                    tags,
                    source: None,
                }
            })
            .collect();
        let player_tags = |own: &[&str]| {
            let mut tags: Vec<Val> = own.iter().filter_map(|k| misc.get(k)).filter(|v| v.truthy()).map(|v| (*v).clone()).collect();
            tags.extend(misc.get("playerTagList").into_iter().flat_map(|v| v.items()).cloned());
            tags
        };
        if has("addToAura") {
            let mut tags = Vec::new();
            if has("onlyAddToBanners") {
                if !self.is_poe1() {
                    tags.push(Val::table([("type", Val::str("Condition")), ("var", Val::str("BannerPlanted"))]));
                }
                tags.push(Val::table([("type", Val::str("SkillType")), ("skillType", Val::Num(self.consts.banner))]));
            }
            mods = mods.iter().map(|m| made("ExtraAuraEffect", nested(m), tags.clone())).collect();
        } else if has("newAura") {
            for m in &mut mods {
                let tags = std::mem::take(&mut m.tags);
                let mut value = nested(m);
                if let Some(only) = misc.get("newAuraOnlyAllies") {
                    value.set("onlyAllies", (*only).clone());
                }
                *m = made("ExtraAura", value, tags);
            }
        } else if has("addToMinion") {
            let tags = player_tags(&["playerTag", "addToMinionTag"]);
            let name = misc.get("minionModifier").and_then(|v| v.as_str()).unwrap_or("MinionModifier").to_string();
            let mut hired = Vec::new();
            for m in &mut mods {
                if has("addToMercenaryMinions") {
                    let mut minion = m.clone();
                    for tag in &mut minion.tags {
                        if tag.get("type").as_str() == Some("Multiplier") && !tag.has("actor") {
                            tag.set("actor", Val::str("parent"));
                        }
                    }
                    let inner = made("MinionModifier", nested(&minion), Vec::new());
                    hired.push(made("MercenaryModifier", nested(&inner), tags.clone()));
                }
                *m = made(&name, nested(m), tags.clone());
            }
            mods.extend(hired);
        } else if has("addToSkill") {
            let tag = misc.get("addToSkill").map(|v| (*v).clone()).unwrap_or_default();
            mods = mods.iter().map(|m| made("ExtraSkillMod", nested(m), vec![tag.clone()])).collect();
        } else if has("applyToEnemy") {
            let tags = player_tags(&["playerTag"]);
            for m in &mut mods {
                let mut inner = m.clone();
                if has("actorEnemy") {
                    if let Some(first) = inner.tags.first_mut() {
                        first.set("actor", Val::str("enemy"));
                    }
                }
                if has("tagsAskPlayer") {
                    inner = m.clone();
                    for tag in &mut inner.tags {
                        match tag.get("type").as_str() {
                            Some("Condition") => {
                                tag.set("type", Val::str("ActorCondition"));
                                tag.set("actor", Val::str("enemy"));
                            }
                            Some("Multiplier" | "MultiplierThreshold" | "PerStat" | "StatThreshold") if !tag.has("actor") => {
                                tag.set("actor", Val::str("enemy"));
                            }
                            _ => {}
                        }
                    }
                }
                *m = made("EnemyModifier", nested(&inner), tags.clone());
            }
        }
        let extra = line.contains(|c: char| !c.is_ascii_whitespace()).then_some(line);
        Parsed { mods: Some(mods), extra }
    }
}
