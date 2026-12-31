use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use crate::data::{Base, ItemData};
use crate::item::{
    affix_limit_change, catalyst_scalar, catalysts, flag, sort_crafted_lines, spec_index, spec_number, AffixList, AffixSlot, Ids, Item, Magnitude, ModLine,
    Requirements, Socket, AFFIX_FLAGS, INFLUENCES,
};
use crate::number::{round_to, to_number};
use crate::pattern::{capture, find, gmatch, gsub, gsub_with, is_match};
use crate::range::{apply_range, roll_range, Range};
use crate::val::Val;

const ROLLED: &str = "(%-?%d+%.?%d*)%((%-?%d+%.?%d*%-%-?%d+%.?%d*)%)";
const SPLIT_ROLL: &str = "(%-?%d+%.?%d*)%-(%-?%d+%.?%d*)";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    FindImplicit,
    Implicit,
    FindExplicit,
    Explicit,
    Done,
}

pub fn sanitise(text: &str, poe2: bool) -> String {
    if text.bytes().all(|b| b < 128 && b != b'<') {
        return text.to_string();
    }
    let text = gsub(text, "%b<>", "");
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{2010}'..='\u{2015}' | '\u{2212}' => out.push('-'),
            '\u{200b}' if !poe2 => {}
            '\u{2022}' if poe2 => {
                chars.next_if_eq(&' ');
            }
            'ä' => out.push('a'),
            'ö' => out.push('o'),
            'í' if poe2 => out.push('i'),
            'ó' if poe2 => out.push('o'),
            c if c.is_ascii() => out.push(c),
            c => (0..c.len_utf8()).for_each(|_| out.push('?')),
        }
    }
    out
}

fn unescape(line: &str) -> String {
    let line = gsub(line, "<[^>]+>{([^}]+)}", "%1");
    let line = gsub(&line, "%[([^|%]]+)%]", "%1");
    gsub(&line, "%[[^|]+|([^|]+)%]", "%1").into_owned()
}

fn ids(spec: &str, positive_only: bool) -> Ids {
    gmatch(spec, "%d+").iter().filter_map(|m| spec[m.start..m.end].parse().ok()).filter(|id| !positive_only || *id > 0).collect()
}

fn item_spec(line: &str) -> Option<(String, String)> {
    if let Some(found) = find(line, "^([%a %(%)]+:?): (.+)$") {
        let name = if found.cap(0) == "Class:" { "Requires Class" } else { found.cap(0) };
        return Some((name.to_string(), found.cap(1).to_string()));
    }
    find(line, "^(Requires %a+) (.+)$").map(|m| (m.cap(0).to_string(), m.cap(1).to_string()))
}

fn number(text: &str) -> f64 {
    to_number(text).unwrap_or(0.0)
}

struct Reader<'a> {
    data: &'a ItemData,
    poe2: bool,
    item: &'a mut Item,
    lines: Vec<String>,
    at: usize,
    game_text: bool,
    stage: Stage,
    check_section: bool,
    found_explicit: bool,
    found_implicit: bool,
    prefix: String,
    postfix: &'static str,
    class: Option<String>,
    implicit_count: f64,
    skipped_runes: usize,
    imported_level: Option<f64>,
    buff_lines: Option<Vec<String>>,
    current: Option<(bool, usize)>,
    current_rolls: Vec<f64>,
    candidates: Vec<Arc<Base>>,
    reported_attributes: BTreeMap<String, f64>,
    reported_weapon: BTreeMap<&'static str, f64>,
    saved_base: Option<String>,
    variable_radius: bool,
    has_affixes: bool,
    has_headers: bool,
    in_granted: bool,
}

impl Item {
    pub fn new(data: &ItemData, raw: &str, rarity: Option<&str>, high_quality: bool) -> Self {
        let mut item = Item::default();
        item.read(data, &sanitise(raw, data.is_poe2()), rarity, high_quality, None);
        item
    }

    pub fn from_raw(data: &ItemData, raw: &str) -> Self {
        Self::new(data, raw, None, false)
    }

    pub fn reread(&mut self, data: &ItemData) {
        let raw = self.write(data);
        self.read(data, &raw, None, false, None);
    }

    pub(crate) fn read(&mut self, data: &ItemData, raw: &str, rarity: Option<&str>, high_quality: bool, forced_base: Option<&str>) {
        let lines: Vec<String> = raw.split('\n').map(str::trim_ascii).filter(|l| !l.is_empty()).map(unescape).collect();
        let poe2 = data.is_poe2();
        self.reset(raw, rarity, poe2);
        let mut reader = Reader {
            data,
            poe2,
            item: self,
            lines,
            at: 0,
            game_text: rarity.is_some(),
            stage: Stage::FindImplicit,
            check_section: false,
            found_explicit: false,
            found_implicit: false,
            prefix: String::new(),
            postfix: "",
            class: None,
            implicit_count: 0.0,
            skipped_runes: 0,
            imported_level: None,
            buff_lines: None,
            current: None,
            current_rolls: Vec::new(),
            candidates: Vec::new(),
            reported_attributes: BTreeMap::new(),
            reported_weapon: BTreeMap::new(),
            saved_base: forced_base.map(str::to_string),
            variable_radius: false,
            has_affixes: false,
            has_headers: false,
            in_granted: false,
        };
        reader.header();
        if poe2 {
            reader.selections();
        }
        reader.body();
        if poe2 {
            reader.finish_poe2(high_quality);
        } else {
            reader.finish_poe1(high_quality);
        }
    }

    fn reset(&mut self, raw: &str, rarity: Option<&str>, poe2: bool) {
        self.raw = raw.to_string();
        self.name = "?".into();
        self.name_prefix.clear();
        self.name_suffix.clear();
        self.base = None;
        self.rarity = rarity.unwrap_or("UNIQUE").to_string();
        self.quality = None;
        self.sockets.clear();
        self.class_lines.clear();
        self.buff_lines.clear();
        self.enchant_lines.clear();
        self.scourge_lines.clear();
        self.implicit_lines.clear();
        self.explicit_lines.clear();
        self.crucible_lines.clear();
        self.advanced_copy = false;
        self.magnitudes.clear();
        self.variants = None;
        self.versions = None;
        self.variant_groups.clear();
        self.prefixes = AffixList::default();
        self.suffixes = AffixList::default();
        self.requirements = Requirements::default();
        self.base_lines.clear();
        self.default_socket = 'S';
        if poe2 {
            self.charm_limit = None;
            self.spirit = None;
            self.runic = false;
            self.can_be_anointed = false;
            self.fractured = false;
            self.can_have_catalyst = false;
            self.runes.clear();
            self.socket_count = 0;
            self.inferred_socket_count = None;
            self.jewel_socket_count = 0;
            self.rune_lines.clear();
            self.augment_override = None;
            self.soul_core_types.clear();
            self.base_list = None;
            self.base_type_ids.clear();
        } else {
            self.allow_duplicate_variants = false;
            self.uses_groups = false;
            self.foulborn = false;
            self.vestigial = false;
            self.rare_like = None;
        }
    }

    fn add_affix_limit(&mut self, line: &str) {
        if let Some((suffix, change)) = affix_limit_change(line) {
            let list = self.affix_list_mut(suffix);
            list.limit = Some(list.limit.unwrap_or(0.0) + change);
        }
    }

    pub(crate) fn set_base_poe2(&mut self, data: &ItemData, base: &Arc<Base>) {
        self.kind = Some(base.kind.clone());
        self.charm_limit = base.raw.get("charmLimit").as_num();
        self.spirit = base.raw.get("spirit").as_num();
        self.affixes = data.affix_pool(base);
        self.corruptible = !self.sanctified && !matches!(base.kind.as_str(), "Flask" | "Charm" | "Transcendent Limb");
        self.requirements.str = base.str_req;
        self.requirements.dex = base.dex_req;
        self.requirements.int = base.int_req;
        self.default_socket = 'S';
        self.base = Some(base.clone());
    }

    fn set_base_poe1(&mut self, data: &ItemData, base: &Arc<Base>) {
        self.kind = Some(base.kind.clone());
        self.affixes = data.affix_pool(base);
        if let Some(title) = &self.title {
            self.rare_like = data.rare_like.get(&title.to_ascii_lowercase()).cloned();
            if let Some(rare) = &self.rare_like {
                self.affixes = Some(rare.affixes.clone());
            }
        }
        self.corruptible = !matches!(base.kind.as_str(), "Flask" | "Viscera");
        self.can_be_influenced = base.has("influenceTags");
        self.cluster = data.rest.get("clusterJewels").get("jewels").get(&base.name).clone();
        self.requirements.str = base.str_req;
        self.requirements.dex = base.dex_req;
        self.requirements.int = base.int_req;
        let most = base.str_req.max(base.dex_req).max(base.int_req);
        self.default_socket = if most == base.dex_req {
            'G'
        } else if most == base.int_req {
            'B'
        } else {
            'R'
        };
        self.base = Some(base.clone());
    }

    fn unique_natural_level(&self, data: &ItemData) -> Option<Option<f64>> {
        if !self.is_unique() || self.from_database {
            return None;
        }
        let list = data.uniques();
        let found = list.get(&self.name).or_else(|| {
            let (title, base) = (self.title.as_ref()?, self.base_name.as_ref()?);
            let original = runeforged_prefix(base).and_then(|p| base.get(p.len() + 1..)).unwrap_or(base);
            let title = data.rest.get("renamedUniques").get(title).as_str().unwrap_or(title);
            list.get(&format!("{title}, {original}"))
        })?;
        Some(found.requirements.natural_level.or(found.requirements.level))
    }
}

pub fn runeforged_prefix(base: &str) -> Option<&'static str> {
    ["Runeforged", "Runemastered", "Runefather's"].into_iter().find(|p| base.strip_prefix(p).is_some_and(|rest| rest.starts_with(' ')))
}

impl Reader<'_> {
    fn header(&mut self) {
        let Some(first) = self.lines.first() else {
            return;
        };
        if is_match(first, "^Item Class:") {
            let pattern = if self.poe2 { "^Item Class: %s*(.*)" } else { "^Item Class:%s*(.*)" };
            self.class = capture(first, pattern).map(str::to_string);
            self.at = 1;
        }
        let rarity = self.lines.get(self.at).and_then(|l| capture(l, "^Rarity: (%a+)")).map(str::to_ascii_uppercase);
        if !self.poe2 && rarity.is_none() && self.class.as_deref() == Some("Viscera") {
            self.item.rarity = "NORMAL".into();
            self.game_text = true;
        }
        if let Some(rarity) = rarity {
            self.game_text = true;
            if RARITY_WORDS.contains(&rarity.as_str()) {
                self.item.rarity = rarity;
            }
            if self.item.rarity == "UNIQUE" || (!self.poe2 && self.item.rarity == "RELIC") {
                if let Some(line) = self.lines.iter().find(|l| l.contains("Foil Unique")) {
                    self.item.rarity = "RELIC".into();
                    if !self.poe2 {
                        self.item.foil = Some(capture(line, "%((.-)%)").unwrap_or("Rainbow").to_string());
                    }
                }
            }
            self.at += 1;
        }
        let Some(line) = self.lines.get(self.at) else {
            return;
        };
        if line == "--------" {
            self.at += 1;
        }
        let Some(name) = self.lines.get(self.at).cloned() else {
            return;
        };
        let mut unidentified = self.lines.iter().any(|l| l == "Unidentified");
        let bare = (self.poe2 && self.item.rarity == "UNIQUE")
            .then(|| self.data.base_named(&name).cloned())
            .flatten()
            .filter(|_| self.lines.get(self.at + 1).and_then(|l| self.data.base_named(l)).is_none());
        match bare {
            Some(base) => {
                unidentified = true;
                self.item.name = "Unidentified item".into();
                self.item.base_name = Some(base.name.clone());
                self.item.base = Some(base);
            }
            None => self.item.name = name,
        }
        if !(self.item.is_plain() || unidentified) {
            self.at += 1;
        }
    }

    fn selections(&mut self) {
        let mut grouped = Vec::new();
        for line in &self.lines {
            let item = &mut *self.item;
            if let Some((name, value)) = item_spec(line) {
                match name.as_str() {
                    "Version" => item.versions.get_or_insert_default().push(value),
                    "Base Variant" => {
                        item.selected_base = item.selected_base.or(Some(1));
                        item.base_list.get_or_insert_default().push(value);
                    }
                    "Variant" => {
                        let name = find(&value, "{([%w_]+)}(.+)").map(|m| m.cap(1).to_string());
                        item.variants.get_or_insert_default().push(name.unwrap_or(value));
                    }
                    "Selected Version" => item.selected_version = spec_index(&value),
                    "Selected Variant Group" => {
                        if let Some((group, variant)) = group_choice(&value) {
                            item.group_selections.insert(group, variant);
                        }
                    }
                    "Selected Variant" => item.variant = spec_index(&value),
                    "Selected Base Variant" => item.selected_base = spec_index(&value),
                    _ => {}
                }
            }
            if let Some(groups) = capture(line, "{group:([^}]*)}") {
                let variants = capture(line, "{variant:([^}]*)}").map(|v| ids(v, false)).unwrap_or_default();
                let versions = capture(line, "{version:([^}]*)}").map(|v| ids(v, false));
                grouped.push((ids(groups, true), variants, versions));
            }
        }
        for (groups, variants, versions) in grouped {
            if !variants.is_empty() {
                self.add_group(&groups, &variants, versions.as_ref());
            }
        }
        if self.item.grouped(true) {
            self.item.normalise_variants(true);
        }
    }

    fn add_group(&mut self, groups: &Ids, variants: &Ids, versions: Option<&Ids>) {
        let item = &mut *self.item;
        let known = item.variants.as_ref().map_or(0, Vec::len) as u32;
        let version_count = item.versions.as_ref().map_or(0, Vec::len) as u32;
        for group in groups {
            let entry = item.variant_groups.entry(*group).or_default();
            for variant in variants.iter().filter(|v| **v >= 1 && **v <= known) {
                let allowed = entry.entry(*variant).or_default();
                match versions {
                    Some(list) => allowed.extend(list.iter().filter(|v| **v >= 1 && **v <= version_count)),
                    None => {
                        allowed.insert(0);
                    }
                }
            }
        }
    }

    fn body(&mut self) {
        while let Some(line) = self.lines.get(self.at).cloned() {
            self.body_line(line);
            self.at += 1;
        }
    }

    fn body_line(&mut self, line: String) {
        if !self.poe2 && (line == "Veiled Prefix" || line == "Veiled Suffix") {
            self.item.veiled = true;
        }
        if !self.poe2 && self.class.as_deref() == Some("Viscera") && VISCERA_LABELS.contains(&line.as_str()) {
            return;
        }
        if let Some(at) = self.buff_lines.as_ref().and_then(|b| b.iter().position(|l| *l == line)) {
            if let Some(buffs) = &mut self.buff_lines {
                buffs.remove(at);
            }
            return;
        }
        if line == "--------" {
            self.prefix.clear();
            self.postfix = "";
            self.current = None;
            self.check_section = true;
            self.in_granted = false;
            return;
        }
        if self.state_line(&line) {
            return;
        }
        let reminder = is_match(&line, "^%(%a+") || (!self.poe2 && is_match(&line, "^%(%d+%%? of "));
        if reminder {
            while self.lines.get(self.at).is_some_and(|l| !l.ends_with(')')) {
                self.at += 1;
            }
            return;
        }
        if self.item.base.as_ref().is_some_and(|b| b.has("flask")) && self.flask_state(&line) {
            return;
        }
        if line.starts_with("{ ") {
            self.modifier_header(&line);
            return;
        }
        self.content(line);
    }

    fn state_line(&mut self, line: &str) -> bool {
        let item = &mut *self.item;
        match line {
            "Mirrored" => item.mirrored = true,
            "Corrupted" => item.corrupted = true,
            "Requirements:" => {}
            "Sanctified" if self.poe2 => {
                item.sanctified = true;
                item.corruptible = false;
            }
            "Twice Corrupted" if self.poe2 => {
                item.corrupted = true;
                item.double_corrupted = true;
            }
            "Desecrated Prefix" | "Desecrated Suffix" if self.poe2 => item.desecrated = true,
            "Split" if !self.poe2 => item.split = true,
            "Fractured Item" if !self.poe2 => item.fractured = true,
            "Synthesised Item" if !self.poe2 => item.synthesised = true,
            _ if !self.poe2 && line.contains("Foil Unique") => {
                item.foil = Some(capture(line, "%((.-)%)").unwrap_or("Rainbow").to_string());
            }
            _ => {
                let influence = line.strip_suffix(" Item").and_then(|name| INFLUENCES.iter().position(|(_, shown)| *shown == name));
                match influence.filter(|_| !self.poe2) {
                    Some(at) => item.influences[at] = true,
                    None => return false,
                }
            }
        }
        true
    }

    fn flask_state(&self, line: &str) -> bool {
        let patterns: &[&str] = if self.poe2 {
            &["^Recovers .+ over .+ Seconds?$", "^Consumes %d+.- of %d+.- Charges on use$", "^Currently has %d+ Charges$"]
        } else {
            &["^Lasts .+ Seconds$", "^Consumes %d+ of %d+ Charges on use$", "^Currently has %d+ Charges$"]
        };
        patterns.iter().any(|p| is_match(line, p))
    }

    fn modifier_header(&mut self, line: &str) {
        self.item.advanced_copy = true;
        self.has_headers = true;
        self.prefix.clear();
        self.postfix = "";
        self.item.crafted = true;
        self.current = None;
        let found = find(line, "^{ (.-) %- (.-)  %- (%d*).*}$").or_else(|| find(line, "^{ (.-) %- (.-) }$"));
        let (full, tags) = match &found {
            Some(m) => (m.cap(0), m.cap(1)),
            None => match capture(line, "^{ (.-) }$") {
                Some(full) => (full, ""),
                None => return,
            },
        };
        let name = capture(full, "^.*Modifier \"(.*)\"").filter(|n| !n.is_empty());
        match (name, self.item.affixes.clone()) {
            (Some(name), Some(affixes)) => {
                let (mut pending, mut backup) = (Vec::new(), Vec::new());
                let ignore_type = self.item.rare_like.as_ref().is_some_and(|r| r.ignore_mod_type);
                for (id, affix) in affixes.iter().filter(|(_, a)| a.affix == name) {
                    if self.poe2 && id.starts_with("HandWraps") && !self.item.name.contains("Fists of Stone") {
                        continue;
                    }
                    let suffix = if affix.is("Prefix") || ignore_type {
                        false
                    } else if affix.is("Suffix") {
                        true
                    } else {
                        continue;
                    };
                    let list = if self.item.can_have(self.data, affix, &[]) { &mut pending } else { &mut backup };
                    list.push((id.clone(), suffix));
                }
                self.item.pending = if pending.is_empty() { backup } else { pending };
                if self.item.pending.is_empty() {
                    self.prefix = "{custom}".into();
                }
            }
            _ if full.contains("Enhancement") => self.postfix = " (enchant)",
            _ => {}
        }
        let renamed = if self.poe2 { full.replace("Vaal Unique", "Mutated") } else { full.replace("Foulborn", "Mutated") };
        if let Some(words) = capture(&renamed, "(.*)Modifier.*") {
            for word in gmatch(words, "%a+") {
                let word = words[word.start..word.end].to_ascii_lowercase();
                if flag::named(&word, self.poe2).is_some() {
                    self.prefix.push_str(&format!("{{{word}}}"));
                }
            }
        }
        if !self.poe2 && full.starts_with("Allocated Crucible Passive Skill") {
            self.prefix.push_str("{crucible}");
        }
        if !tags.is_empty() {
            let tags = tags.to_ascii_lowercase();
            let tags = if self.poe2 { gsub(&tags, "(%a) (%a)", "%1_%2") } else { gsub(&tags, "%s+", "") };
            self.prefix.push_str(&format!("{{tags:{tags}}}"));
        }
    }

    fn granted_section(&self) -> bool {
        let mut found = false;
        for line in self.lines[self.at..].iter().take_while(|l| *l != "--------") {
            let line = gsub(line, "%b{}", "");
            if line.is_empty() {
                continue;
            }
            if !line.starts_with("Grants Skill:") {
                return false;
            }
            found = true;
        }
        found
    }

    fn is_base_implicit(&self, line: &str) -> bool {
        let check = |base: &Arc<Base>| {
            base.implicit_lines().filter(|l| l.starts_with("Grants Skill:")).any(|implicit| {
                implicit == line || is_match(line, &format!("^{}$", gsub(implicit, "%(%d+%-%d+%)", "%%d+")))
            })
        };
        if self.candidates.is_empty() {
            self.item.base.iter().any(check)
        } else {
            self.candidates.iter().any(check)
        }
    }

    fn content(&mut self, line: String) {
        let line = format!("{}{line}{}", self.prefix, self.postfix);
        let base_implicit = self.poe2 && self.game_text && !self.item.crafted && self.is_base_implicit(&line);
        if self.check_section {
            self.next_section(&line, base_implicit);
        }
        if self.poe2 {
            if let Some(level) = capture(&line, "^Requires:? Level (%d+)") {
                self.item.requirements.level = to_number(level);
                for m in gmatch(&line, "(%d+) ?%(?%a*%)? (%a%a%a)") {
                    self.reported_attributes.insert(m.cap(1).to_ascii_lowercase(), number(m.cap(0)));
                }
                return;
            }
        }
        let spec = item_spec(&line);
        if let Some((name, value)) = &spec {
            if self.property(name, value, base_implicit) {
                return;
            }
        }
        if line == "Prefixes:" {
            self.found_explicit = true;
            self.stage = Stage::Explicit;
        }
        if spec.is_none() || self.found_explicit || self.found_implicit || base_implicit {
            self.mod_line(line, base_implicit);
        }
    }

    fn next_section(&mut self, line: &str, base_implicit: bool) {
        let granted = self.poe2 && self.game_text && !matches!(self.stage, Stage::Explicit | Stage::Done) && self.granted_section();
        match self.stage {
            _ if granted => {
                self.stage = Stage::Implicit;
                self.found_implicit = true;
                self.in_granted = true;
            }
            Stage::Implicit if self.found_implicit && !base_implicit => {
                self.stage = Stage::Explicit;
                self.found_explicit = true;
            }
            Stage::Implicit => self.stage = Stage::FindExplicit,
            Stage::Explicit => self.stage = Stage::Done,
            Stage::FindImplicit
                if self.item.item_level.is_some() && !line.contains(" (implicit)") && !line.contains(" (enchant)") && !line.contains("Talisman Tier") =>
            {
                self.stage = Stage::Explicit;
                self.found_explicit = true;
            }
            _ => {}
        }
        self.check_section = false;
    }

    fn property(&mut self, name: &str, value: &str, base_implicit: bool) -> bool {
        let is_jewel = self.item.kind() == "Jewel";
        let item = &mut *self.item;
        match name {
            "Unique ID" => {
                item.unique_id = Some(value.to_string());
                return self.poe2;
            }
            "Base Type Id" if self.poe2 => {
                match find(value, "^(%d+)=(.+)$").and_then(|m| Some((m.cap(0).parse().ok()?, m.cap(1).to_string()))) {
                    Some((index, id)) => {
                        item.base_type_ids.insert(index, id);
                    }
                    None => self.saved_base = self.saved_base.take().or_else(|| Some(value.to_string())),
                }
                return true;
            }
            "Base ID" if self.poe2 => {
                self.saved_base = self.saved_base.take().or_else(|| Some(value.to_string()));
                return true;
            }
            "UniqueID" | "Rare Name Word IDs" | "Explicit Mod" | "Implicit Mod" if self.poe2 => return true,
            "Item Level" => item.item_level = spec_number(value),
            "Memory Strands" if !self.poe2 => item.memory_strands = spec_number(value),
            "Intangibility" if !self.poe2 => item.intangibility = spec_number(value),
            "Requires Class" => item.class_restriction = Some(value.to_string()),
            "Charm Slots" if self.poe2 => item.charm_limit = spec_number(value),
            "Spirit" if self.poe2 => item.spirit = spec_number(value),
            "Quality" => item.quality = spec_number(value),
            "Sockets" => self.sockets(value),
            "Rune" if self.poe2 => item.runes.push(value.to_string()),
            "Radius" if is_jewel => {
                let label = capture(value, "^[%a ]+").map(str::to_string);
                let word = if self.poe2 { capture(value, "^%a+") } else { label.as_deref() };
                if word == Some("Variable") {
                    self.variable_radius = true;
                } else {
                    let radii = self.data.rest.get("jewelRadius").items();
                    if let Some(at) = radii.iter().position(|r| r.get("label").as_str() == label.as_deref()) {
                        item.jewel_radius_index = Some(at + 1);
                    }
                }
                item.jewel_radius_label = label;
            }
            "Limited to" if is_jewel => item.limit = spec_number(value),
            "Version" | "Variant" | "Base Variant" | "Selected Version" | "Selected Variant Group" | "Selected Variant" | "Selected Base Variant"
                if self.poe2 => {}
            "Version" => {
                item.versions.get_or_insert_default().push(value.to_string());
                item.uses_groups = true;
            }
            "Variant" => {
                let name = find(value, "{([%w_]+)}(.+)").map(|m| m.cap(1).to_string());
                item.variants.get_or_insert_default().push(name.unwrap_or_else(|| value.to_string()));
            }
            "Selected Version" => {
                item.selected_version = spec_index(value);
                item.uses_groups = true;
            }
            "Selected Variant Group" => {
                if let Some((group, variant)) = group_choice(value) {
                    item.group_selections.insert(group, variant);
                    item.uses_groups = true;
                }
            }
            "Selected Variant" => item.variant = spec_index(value),
            "Talisman Tier" => item.talisman_tier = spec_number(value),
            "Armour" | "Evasion Rating" | "Evasion" | "Energy Shield" | "Ward" => self.defence(name, value),
            "Runic Ward" if self.poe2 => self.defence(name, value),
            _ if !self.poe2 && name.contains("BasePercentile") => {
                item.armour.insert(name.to_string(), Val::Num(spec_number(value).unwrap_or(0.0)));
            }
            "Level" => self.imported_level = spec_number(value),
            "Requires Level" | "LevelReq" => item.requirements.level = spec_number(value),
            "Allow Duplicate Variants" => item.allow_duplicate_variants = value == "true",
            "Has Variants" | "Selected Variants" => self.at += 1,
            "League" => item.league = Some(value.to_string()),
            "Crafted" => item.crafted = true,
            "Scourge" if !self.poe2 => item.scourge = true,
            "Crucible" if !self.poe2 => item.crucible = true,
            "Implicit" => item.implicit = true,
            "Prefix" | "Suffix" => self.affix(name == "Suffix", value),
            "Implicits" => {
                self.implicit_count = spec_number(value).unwrap_or(0.0);
                self.stage = Stage::Explicit;
            }
            "Unreleased" => item.unreleased = value == "true",
            "Upgrade" => item.upgrade_paths.push(value.to_string()),
            "Source" => item.source = Some(value.to_string()),
            "Cluster Jewel Skill" => {
                if item.cluster.get("skills").has(value) {
                    item.cluster_skill = Some(value.to_string());
                }
            }
            "Cluster Jewel Node Count" => {
                if let (Some(least), Some(most)) = (item.cluster.get("minNodes").as_num(), item.cluster.get("maxNodes").as_num()) {
                    item.cluster_node_count = Some(spec_number(value).unwrap_or(most).max(least).min(most));
                }
            }
            "Catalyst" => {
                if let Some(at) = catalysts(self.poe2).iter().position(|(c, _, _)| *c == value) {
                    item.catalyst = Some(at + 1);
                }
            }
            "CatalystQuality" => item.catalyst_quality = spec_number(value),
            "Note" => item.note = Some(value.to_string()),
            "Str" | "Strength" if !self.poe2 => item.requirements.str = spec_number(value).unwrap_or(0.0),
            "Dex" | "Dexterity" if !self.poe2 => item.requirements.dex = spec_number(value).unwrap_or(0.0),
            "Int" | "Intelligence" if !self.poe2 => item.requirements.int = spec_number(value).unwrap_or(0.0),
            "Attacks per Second" | "Weapon Range" | "Physical Damage" | "Elemental Damage" | "Chaos Damage" | "Chance to Block" | "Block chance" => {
                self.weapon_report(name, value);
            }
            "Critical Hit Range" | "Critical Hit Chance" | "Fire Damage" | "Cold Damage" | "Lightning Damage" | "Reload Time" | "Requires" if self.poe2 => {
                self.weapon_report(name, value);
            }
            "Critical Strike Range" | "Critical Strike Chance" if !self.poe2 => {}
            _ => {
                let pattern = if self.poe2 { "Quality %((%a+) Modifiers%)" } else { "Quality %(([%a%s]+) Modifiers%)" };
                if let Some(kind) = capture(name, pattern) {
                    item.catalyst_quality = capture(value, "(%d+)%%").and_then(spec_number);
                    if let Some(at) = catalysts(self.poe2).iter().position(|(_, shown, _)| *shown == kind) {
                        item.catalyst = Some(at + 1);
                    }
                    return false;
                }
                if self.alt_variant(name, value) {
                    return false;
                }
                let own_name = is_match(&self.item.name, name) && is_match(&self.item.name, value);
                if !base_implicit && !self.in_granted && !own_name {
                    self.found_explicit = true;
                    self.stage = Stage::Explicit;
                }
            }
        }
        false
    }

    fn alt_variant(&mut self, name: &str, value: &str) -> bool {
        const NAMES: [&str; 5] = ["Alt Variant", "Alt Variant Two", "Alt Variant Three", "Alt Variant Four", "Alt Variant Five"];
        if let Some(at) = name.strip_prefix("Has ").and_then(|n| NAMES.iter().position(|a| *a == n)) {
            self.item.has_alt[at] = true;
            return true;
        }
        if let Some(at) = name.strip_prefix("Selected ").and_then(|n| NAMES.iter().position(|a| *a == n)) {
            self.item.alt[at] = spec_index(value);
            return true;
        }
        false
    }

    fn sockets(&mut self, value: &str) {
        let item = &mut *self.item;
        let mut group = 0;
        for c in value.chars() {
            match c {
                'S' if self.poe2 => {
                    item.sockets.push(Socket { color: 'S', group });
                    group += 1;
                }
                'J' if self.poe2 => item.jewel_socket_count += 1,
                'R' | 'G' | 'B' | 'W' | 'A' if !self.poe2 => item.sockets.push(Socket { color: c, group }),
                ' ' if !self.poe2 => group += 1,
                _ => {}
            }
        }
        if self.poe2 {
            item.socket_count = item.sockets.len();
        }
    }

    fn defence(&mut self, name: &str, value: &str) {
        let key = match name {
            "Evasion Rating" => "Evasion",
            "Energy Shield" => "EnergyShield",
            "Runic Ward" => "Ward",
            other => other,
        };
        if !self.poe2 {
            let swap = match (name, self.item.base_name.as_deref()) {
                ("Evasion Rating", Some("Two-Toned Boots (Armour/Energy Shield)")) => Some("Two-Toned Boots (Armour/Evasion)"),
                ("Energy Shield", Some("Two-Toned Boots (Armour/Evasion)")) => Some("Two-Toned Boots (Evasion/Energy Shield)"),
                _ => None,
            };
            if let Some(swap) = swap {
                self.item.base_name = Some(swap.into());
                self.item.base = self.data.bases.get(swap).cloned();
            }
        }
        if let Some(amount) = spec_number(value) {
            self.item.armour.insert(key.to_string(), Val::Num(amount));
        }
    }

    fn weapon_report(&mut self, name: &str, value: &str) {
        match name {
            "Attacks per Second" => {
                self.reported_weapon.extend(spec_number(value).map(|v| ("AttackRate", v)));
            }
            "Critical Hit Chance" => {
                self.reported_weapon.extend(spec_number(value).map(|v| ("CritChance", v)));
            }
            "Physical Damage" => {
                if let Some(m) = find(value, "^(%d+)%-(%d+)") {
                    self.reported_weapon.insert("PhysicalMin", number(m.cap(0)));
                    self.reported_weapon.insert("PhysicalMax", number(m.cap(1)));
                }
            }
            _ => {}
        }
    }

    fn affix(&mut self, suffix: bool, value: &str) {
        self.has_affixes = true;
        let mut slot = AffixSlot::default();
        let mut rest = value;
        while let Some(m) = find(rest, "^{(%a+)}(.*)") {
            let known = AFFIX_FLAGS.iter().find(|(name, _)| *name == m.cap(0)).filter(|(name, _)| self.poe2 || *name == "fractured");
            let Some((_, bit)) = known else {
                break;
            };
            slot.flags |= bit;
            rest = m.cap(1);
        }
        let found = find(rest, "{range:([^}]+)}(.+)");
        let (range, id) = match &found {
            Some(m) => (Some(m.cap(0)), m.cap(1)),
            None => (None, rest),
        };
        slot.range = match range {
            Some(list) if list.contains(',') => Some(Range::Many(list.split(',').filter_map(to_number).collect())),
            Some(one) => to_number(one).map(Range::One),
            None => None,
        };
        if slot.range.is_none() && id != "None" {
            slot.range = Some(Range::One(self.data.default_range));
        }
        slot.mod_id = id.to_string();
        self.item.affix_list_mut(suffix).slots.push(slot);
    }

    fn line_tags(&mut self, line: &str, out: &mut ModLine) -> String {
        let poe2 = self.poe2;
        let mut advanced = false;
        let stripped = gsub_with(line, "{(%a*):?([^}]*)}", |m| {
            let (key, value) = (m.cap(0), m.cap(1));
            let list = |slot: &mut Option<Ids>, positive: bool| {
                if !poe2 || slot.is_none() {
                    *slot = Some(ids(value, positive));
                }
            };
            match key {
                "variant" => list(&mut out.variants, false),
                "version" => list(&mut out.versions, false),
                "group" => list(&mut out.groups, true),
                "base" if poe2 => list(&mut out.bases, false),
                "tags" => out.mod_tags.extend(gmatch(value, "[%a_]+").iter().map(|t| value[t.start..t.end].to_string())),
                "modGroup" if !poe2 => out.mod_group = Some(value.to_string()),
                "range" => {
                    advanced = true;
                    out.range = to_number(value);
                }
                "corruptedRange" => out.corrupted_range = to_number(value),
                _ => out.flags |= flag::named(key, poe2).unwrap_or(0),
            }
            Some(String::new())
        })
        .into_owned();
        self.item.advanced_copy |= advanced;
        if !poe2 {
            self.item.uses_groups |= out.versions.is_some() || out.groups.is_some();
            if let (Some(groups), Some(variants)) = (&out.groups, &out.variants) {
                self.add_group(groups, variants, out.versions.as_ref());
            }
        }
        gsub_with(&stripped, " %((%l+)%)", |m| {
            out.flags |= flag::named(m.cap(0), poe2).unwrap_or(0);
            Some(String::new())
        })
        .into_owned()
    }

    fn mod_line(&mut self, line: String, base_implicit: bool) {
        let mut out = ModLine::default();
        let mut line = self.line_tags(&line, &mut out);
        if self.poe2 {
            if out.is(flag::RUNE) {
                out.set(flag::ENCHANT, true);
            }
            if out.is(flag::ENCHANT) || base_implicit || self.in_granted {
                out.set(flag::IMPLICIT, true);
            }
            self.item.desecrated |= out.is(flag::DESECRATED);
            self.item.mutated |= out.is(flag::MUTATED);
            self.item.fractured |= out.is(flag::FRACTURED);
        } else {
            if out.is(flag::ENCHANT) {
                out.set(flag::CRAFTED | flag::IMPLICIT, true);
            }
            self.item.vestigial |= out.is(flag::VESTIGIAL);
            self.item.advanced_copy |= is_match(&line, crate::range::RANGE);
        }
        out.line = line.clone();
        if self.base_named_by(&line, &out) {
            return;
        }
        if out.is(flag::IMPLICIT) {
            self.found_implicit = true;
            self.stage = Stage::Implicit;
        }
        if self.poe2 && out.is(flag::RUNE) && !out.is(flag::DISABLED) && is_match(&line, "^Bonded:%s+") {
            self.skipped_runes += 1;
            return;
        }
        let mut scalar = 1.0;
        if let Some(cut) = line.strip_suffix(" - Unscalable Value") {
            line = cut.to_string();
            out.set(flag::UNSCALABLE, true);
        } else {
            scalar = catalyst_scalar(self.poe2, self.item.catalyst, &out, self.item.catalyst_quality);
        }
        line = gsub(&line, "(%-?%d+%.?%d*)%((%-?%d+%.?%d*)%)", "%1").into_owned();
        if self.poe2 {
            line = line.replace("(...)", "");
            self.item.advanced_copy |= is_match(&line, "%d%(%-?%d+%.?%d*%-%-?%d+%.?%d*%)");
        }
        if self.item.pending.is_empty() {
            line = self.rolled_line(line, &mut out);
        } else {
            line = self.pending_affix(line, &mut out);
        }

        let one = Range::One(1.0);
        let mut ranged = apply_range(self.data, &line, &one, Some(scalar), out.corrupted_range);
        let mut parsed = self.data.parse(&ranged);
        if !parsed.understood() {
            let next = self.lines.get(self.at + 1);
            let next = next.filter(|n| self.poe2 || capture(n, "{modGroup:([^}]+)}") == out.mod_group.as_deref());
            if let Some(next) = next {
                let next = gsub(next, "%b{}", "");
                let next = gsub(&next, " ?%(%l+%)", "").into_owned();
                ranged = apply_range(self.data, &format!("{line} {next}"), &one, Some(scalar), out.corrupted_range);
                let joined = self.data.parse(&ranged);
                if joined.understood() {
                    line = format!("{line}\n{next}");
                    self.at += 1;
                }
                parsed = joined;
            }
        }
        out.line = line;
        self.special_line(&mut out);
        self.magnitude(&out, &ranged, scalar);
        self.store(out, parsed, scalar);
    }

    fn base_named_by(&mut self, line: &str, out: &ModLine) -> bool {
        let data = self.data;
        let mut name = None;
        if self.item.base.is_none() && self.item.is_plain() {
            if let Some(class) = self.class.as_ref().filter(|_| self.item.name.contains("Energy Blade")) {
                self.item.name = if class.contains("One Hand") { "Energy Blade One Handed" } else { "Energy Blade Two Handed" }.into();
            }
            let own = self.item.name.clone();
            if data.bases_by_name.contains_key(&own) {
                name = Some(own.clone());
            } else {
                let toned = || own.find("Two-Toned Boots").filter(|_| !self.poe2).map(|at| ("Two-Toned Boots", at));
                if let Some((base, at)) = data.base_within(&own).or_else(toned) {
                    self.item.name_prefix = own[..at].to_string();
                    self.item.name_suffix = own[at + base.len()..].to_string();
                    name = Some(base.to_string());
                }
            }
            self.item.name = gsub(&own, " %(.+%)", "").into_owned();
        }
        let mut name = name.unwrap_or_else(|| {
            let bare = line.strip_prefix("Superior ").unwrap_or(line);
            if self.poe2 {
                return bare.to_string();
            }
            let bare = bare.strip_prefix("Synthesised ").unwrap_or(bare);
            bare.strip_prefix("Vestigial ").unwrap_or(bare).to_string()
        });
        if self.poe2 && !data.bases_by_name.contains_key(&name) {
            name = gsub(&name, " %(.+%)$", "").into_owned();
        }
        if !self.poe2 && name == "Two-Toned Boots" {
            name = "Two-Toned Boots (Armour/Energy Shield)".into();
        }
        let Some(candidates) = data.bases_by_name.get(&name) else {
            return false;
        };
        let base = &candidates[0];
        let name = if self.poe2 { base.name.clone() } else { name };
        let entry = ModLine {
            line: name.clone(),
            variants: out.variants.clone(),
            versions: out.versions.clone(),
            groups: out.groups.clone(),
            bases: out.bases.clone(),
            ..Default::default()
        };
        match self.item.base_lines.iter_mut().find(|(n, _)| *n == name) {
            Some((_, slot)) => *slot = entry,
            None => self.item.base_lines.push((name.clone(), entry)),
        }
        if !self.poe2 && self.item.uses_groups && self.item.selected_version.is_none() {
            self.item.selected_version = self.item.versions.as_ref().map(|v| v.len() as u32);
        }
        let open = |list: &Option<Ids>, choice: Option<u32>| match (list, choice) {
            (Some(ids), Some(choice)) => ids.contains(&choice),
            _ => true,
        };
        let matches = if self.item.grouped(self.poe2) {
            self.item.line_active(self.poe2, out)
        } else {
            open(&out.variants, self.item.variant) && (!self.poe2 || open(&out.bases, self.item.selected_base))
        };
        if !matches {
            return true;
        }
        if !self.item.is_plain() {
            self.item.title = Some(self.item.name.clone());
        }
        self.item.base_name = Some(name);
        if self.poe2 {
            self.candidates = if candidates.len() > 1 { candidates.clone() } else { Vec::new() };
            self.item.set_base_poe2(data, base);
        } else {
            self.item.set_base_poe1(data, base);
        }
        if self.buff_lines.is_none() {
            let group = ["flask", "charm", "tincture"].into_iter().map(|g| base.raw.get(g).get("buff")).find(|b| b.is_table());
            if let Some(buffs) = group {
                let buffs = buffs.strings();
                self.item.buff_lines.extend(buffs.iter().map(|line| ModLine::from_text(data, line)));
                self.buff_lines = Some(buffs);
            }
        }
        true
    }

    fn roll(&self, value: &str, range: &str) -> Option<(f64, f64, String, String)> {
        let found = find(range, SPLIT_ROLL)?;
        let (mut min, mut max) = (found.cap(0), found.cap(1));
        if !self.poe2 && number(min) > number(max) {
            (min, max) = (max, min);
        }
        let delta = number(max) - number(min);
        Some((delta, roll_range(number(value), number(min), number(max)), min.to_string(), max.to_string()))
    }

    fn pending_affix(&mut self, mut line: String, out: &mut ModLine) -> String {
        let affixes = self.item.affixes.clone();
        let pending = std::mem::take(&mut self.item.pending);
        let lookup = |id: &str| affixes.as_ref().and_then(|a| a.get(id));
        let mut chosen = pending.first().cloned();
        if pending.len() > 1 {
            let range_line = gsub(&line, "%-?%d+%.?%d*%(", "(").into_owned();
            let bare = gsub(&range_line, "%-?%d+%.?%d*", "#").into_owned();
            let same = |wanted: &dyn Fn(&str) -> bool| pending.iter().find(|(id, _)| lookup(id).is_some_and(|a| a.lines.iter().any(|l| wanted(l)))).cloned();
            let exact = same(&|l: &str| l == line || l == range_line);
            let close = || same(&|l: &str| gsub(l, "%-?%d+%.?%d*", "#") == bare);
            chosen = exact.or_else(close).or(chosen);
        }
        let Some((id, suffix)) = chosen else {
            return line;
        };
        out.order = lookup(&id).and_then(|a| a.stat_order.first().copied());
        let (mut best_delta, mut best, mut rolls) = (-1.0, -1.0, Vec::new());
        let original = line.clone();
        for m in gmatch(&original, ROLLED) {
            let (value, range) = (m.cap(0), m.cap(1));
            let Some((delta, roll, min, _)) = self.roll(value, range) else {
                continue;
            };
            rolls.push(roll);
            line = replace_roll(&line, value, range, value);
            if delta > best_delta {
                best = round_to((number(value) - number(&min)) / delta, 3);
                best_delta = delta;
            }
        }
        let range = if rolls.len() > 1 {
            Range::Many(rolls.clone())
        } else if best_delta > 0.0 {
            Range::One(best)
        } else {
            Range::One(0.5)
        };
        let slot = AffixSlot { mod_id: id, range: Some(range), flags: out.flags & flag::FRACTURED };
        let list = self.item.affix_list_mut(suffix);
        list.slots.push(slot);
        self.current = Some((suffix, list.slots.len() - 1));
        self.current_rolls = rolls;
        line
    }

    fn rolled_line(&mut self, line: String, out: &mut ModLine) -> String {
        let original = gsub_with(&line, "(%s*)(%b())", |m| {
            let range = m.cap(1);
            if range.contains('-') && !range.bytes().any(|b| b.is_ascii_digit()) {
                return Some(String::new());
            }
            Some(format!("{}{range}", m.cap(0)))
        })
        .into_owned();
        let mut line = original.clone();
        let (mut best_delta, mut best) = (-1.0, -1.0);
        let mut first: Option<f64> = None;
        let mut independent = false;
        for m in gmatch(&original, ROLLED) {
            let (value, range) = (m.cap(0), m.cap(1));
            let Some((delta, roll, min, max)) = self.roll(value, range) else {
                continue;
            };
            if let (Some((suffix, at)), true) = (self.current, self.poe2) {
                self.current_rolls.push(roll);
                let shown = if self.current_rolls.len() > 1 { Range::Many(self.current_rolls.clone()) } else { Range::One(roll) };
                if let Some(slot) = self.item.affix_list_mut(suffix).slots.get_mut(at) {
                    slot.range = Some(shown);
                }
            }
            independent |= first.is_some_and(|f| f != roll);
            first = first.or(Some(roll));
            if delta > best_delta {
                best = roll;
                best_delta = delta;
            }
            line = if !(0.0..=1.0).contains(&best) {
                replace_roll(&line, value, range, value)
            } else {
                let sign = if number(value) < 0.0 { "+" } else { "" };
                replace_roll(&line, value, range, &format!("{sign}({min}-{max})"))
            };
        }
        if independent {
            return gsub(&original, "(%-?%d+%.?%d*)%(%-?%d+%.?%d*%-%-?%d+%.?%d*%)", "%1").into_owned();
        }
        if (0.0..=1.0).contains(&best) {
            out.range = Some(best);
            out.set(flag::RANGE_FROM_VALUE, true);
        }
        line
    }

    fn special_line(&mut self, out: &mut ModLine) {
        let lower = if out.is(flag::DISABLED) { String::new() } else { out.line.to_ascii_lowercase() };
        let item = &mut *self.item;
        if lower == "implicit modifiers cannot be changed" {
            item.implicits_locked = true;
        }
        if self.poe2 {
            match lower.as_str() {
                "this item can be anointed by cassia" | "raven-touched" => item.can_be_anointed = true,
                "catalysts can be applied to this item" => item.can_have_catalyst = true,
                "can have 1 additional instilled modifier" | "can have an additional instilled modifier" => item.extra_enchants = item.extra_enchants.max(1),
                "can have 2 additional instilled modifiers" => item.extra_enchants = item.extra_enchants.max(2),
                "can have 3 additional instilled modifiers" => item.extra_enchants = item.extra_enchants.max(3),
                _ => {}
            }
            if !out.is(flag::RUNE) {
                item.add_affix_limit(&lower);
            }
            let base = item.base.as_ref();
            out.augment_override = capture(&lower, "^this item gains bonuses from socketed items as though it was a? ?(.+)$").map(str::to_string);
            out.soul_core_type = capture(&lower, "^this item gains bonuses from socketed soul cores as though it was also a? ?(.+)$").map(str::to_string);
            if out.augment_override.as_deref() == Some("shield") {
                out.augment_override = (base.map(|b| b.kind.as_str()) != Some("Shield")).then(|| "tower shield".into());
            }
            if out.soul_core_type.as_deref() == Some("shield") {
                out.soul_core_type = (!base.is_some_and(|b| b.tag("shield"))).then(|| "tower shield".into());
            }
            return;
        }
        for (suffix, word) in [(false, "prefix"), (true, "suffix")] {
            if is_match(&lower, &format!(" {word} modifiers? allowed")) {
                let amount = |sign: &str| capture(&lower, &format!("%{sign}(%d+) {word} modifiers? allowed")).map_or(0.0, number);
                let change = amount("+") - amount("-");
                let list = item.affix_list_mut(suffix);
                list.limit = Some(list.limit.unwrap_or(0.0) + change);
                return;
            }
        }
        if lower.contains("can be anointed") {
            item.can_be_anointed = true;
        } else if lower.contains("if the eater of worlds is dominant") {
            item.eldritch = true;
        } else {
            match lower.as_str() {
                "can have a second enchantment modifier" | "can have 1 additional enchantment modifiers" => item.extra_enchants = item.extra_enchants.max(1),
                "can have 2 additional enchantment modifiers" => item.extra_enchants = item.extra_enchants.max(2),
                "can have 3 additional enchantment modifiers" => item.extra_enchants = item.extra_enchants.max(3),
                "has elder, shaper and all conqueror influences" => {
                    item.all_influences = true;
                    item.influences[..6].fill(true);
                }
                "has a crucible passive skill tree with only support passive skills" => item.crucible_tree = Some("support"),
                "has a crucible passive skill tree" => item.crucible_tree = item.crucible_tree.or(Some("shield")),
                "has a two handed sword crucible passive skill tree" => item.crucible_tree = item.crucible_tree.or(Some("sword")),
                "cannot roll caster modifiers" => item.no_caster = true,
                "cannot roll attack modifiers" => item.no_attack = true,
                _ => {
                    if let Some(kind) = capture(&lower, "^cannot roll modifiers of non%-(%a+) damage types$") {
                        if let Some(kind) = ["fire", "cold", "lightning", "chaos", "physical"].into_iter().find(|k| *k == kind) {
                            item.only_damage.insert(kind);
                        }
                    }
                }
            }
        }
    }

    fn magnitude(&mut self, out: &ModLine, ranged: &str, scalar: f64) {
        if out.is(flag::DISABLED) || !ranged.to_ascii_lowercase().contains("modifier magnitudes") && !ranged.to_ascii_lowercase().contains("effect of") {
            return;
        }
        const PATTERNS: [&str; 3] = [
            "(%d+)%% ([ir][ne][cd][ru][ec][ae][sd]e?d?) ?([%a%s]*) modifier magnitudes",
            "(%d+)%% ([ir][ne][cd][ru][ec][ae][sd]e?d?) effect of ([sp][ur][fe]fix)es",
            "([%a%s]*) modifier magnitudes are doubled",
        ];
        let lower = ranged.to_ascii_lowercase();
        for pattern in PATTERNS {
            if !is_match(&lower, pattern) {
                continue;
            }
            let range = Range::One(out.range.unwrap_or(self.data.default_range));
            let shown = apply_range(self.data, &out.line, &range, Some(scalar), out.corrupted_range).to_ascii_lowercase();
            let Some(m) = find(&shown, pattern) else {
                continue;
            };
            let (amount, direction, words, multiplier) = match m.caps.len() {
                1 => (100.0, "increased", m.cap(0), Some(2.0)),
                _ => (number(m.cap(0)), m.cap(1), m.cap(2), None),
            };
            if direction != "increased" && direction != "reduced" {
                continue;
            }
            let quality = if direction == "increased" { amount } else { -amount };
            let mut entry = Magnitude { tags: Vec::new(), any_tags: None, quality, multiplier, kind: None, source: out.clone() };
            if words == "explicit physical and chaos damage" {
                entry.tags.push("damage".into());
                entry.any_tags = Some(["physical", "chaos"]);
                entry.kind = Some("explicit".into());
                entry.multiplier = None;
            } else {
                for word in words.split_ascii_whitespace() {
                    match word {
                        "implicit" | "explicit" => entry.kind = Some(word.into()),
                        "enchant" | "enchantment" => entry.kind = Some("enchant".into()),
                        "defence" => entry.tags.push("defences".into()),
                        _ => entry.tags.push(word.into()),
                    }
                }
            }
            self.item.magnitudes.push(entry);
            return;
        }
    }

    fn store(&mut self, mut out: ModLine, parsed: Arc<crate::parser::Parsed>, scalar: f64) {
        let poe2 = self.poe2;
        if poe2 && self.item.line_active(true, &out) {
            if let Some(over) = &out.augment_override {
                self.item.augment_override = Some(over.clone());
            } else if let Some(kind) = &out.soul_core_type {
                self.item.soul_core_types.insert(kind.clone());
            }
        }
        let keep = if parsed.mods.is_some() {
            out.extra = parsed.extra.clone();
            out.parsed = Some(parsed);
            out.value_scalar = Some(scalar);
            out.range = out.range.or(Some(self.data.default_range));
            true
        } else if self.game_text {
            let base = self.item.base.as_ref();
            let kind_line = base.is_some_and(|b| {
                out.line == b.kind || b.sub_type.as_ref().is_some_and(|s| out.line.strip_prefix(s.as_str()).and_then(|r| r.strip_prefix(' ')) == Some(&b.kind))
            });
            let loose = !self.data.bases_by_name.contains_key(&out.line) && self.item.name != out.line && !out.line.contains("Two-Toned") && !kind_line;
            match self.stage {
                Stage::Implicit | Stage::Explicit => true,
                Stage::FindImplicit => loose,
                _ => false,
            }
        } else {
            self.found_explicit || self.stage == Stage::Explicit || (poe2 && self.item.base.is_some())
        };
        let understood = out.parsed.is_some();
        if !understood {
            if !keep {
                if self.game_text && self.stage == Stage::FindExplicit {
                    self.stage = Stage::Done;
                }
                return;
            }
            out.extra = Some(out.line.clone());
            if self.game_text && !poe2 {
                out.range = Some(self.data.default_range);
            }
        }
        let item = &mut *self.item;
        let placed = |lists: &[&Vec<ModLine>]| (lists.iter().map(|l| l.len()).sum::<usize>()) as f64;
        let list = if poe2 {
            let before = placed(&[&item.rune_lines, &item.enchant_lines, &item.implicit_lines]) + self.skipped_runes as f64;
            if out.is(flag::RUNE) {
                &mut item.rune_lines
            } else if out.is(flag::ENCHANT) {
                &mut item.enchant_lines
            } else if out.line.contains("Requires Class") {
                &mut item.class_lines
            } else if out.is(flag::IMPLICIT) || before < self.implicit_count {
                &mut item.implicit_lines
            } else {
                &mut item.explicit_lines
            }
        } else {
            let enchants = placed(&[&item.enchant_lines, &item.implicit_lines]);
            let before = enchants + item.scourge_lines.len() as f64;
            let crafted = out.is(flag::CRAFTED);
            if out.is(flag::ENCHANT) || (crafted && enchants < self.implicit_count) {
                &mut item.enchant_lines
            } else if out.is(flag::SCOURGE) {
                &mut item.scourge_lines
            } else if out.line.contains("Requires Class") {
                &mut item.class_lines
            } else if out.is(flag::IMPLICIT) || (!crafted && before < self.implicit_count) {
                &mut item.implicit_lines
            } else if out.is(flag::CRUCIBLE) {
                &mut item.crucible_lines
            } else {
                &mut item.explicit_lines
            }
        };
        list.push(out);
        if !understood {
            return;
        }
        if !self.game_text {
            self.found_explicit = true;
            return;
        }
        match self.stage {
            Stage::FindImplicit => self.stage = Stage::Implicit,
            Stage::FindExplicit => {
                self.found_explicit = true;
                self.stage = Stage::Explicit;
            }
            Stage::Explicit => self.found_explicit = true,
            _ => {}
        }
    }

    fn clamp_variants(&mut self) {
        let Some(count) = self.item.variants.as_ref().map(|v| v.len() as u32) else {
            return;
        };
        let clamp = |v: Option<u32>| Some(v.unwrap_or(count).min(count));
        self.item.variant = clamp(self.item.variant);
        for at in 0..5 {
            if self.item.has_alt[at] {
                self.item.alt[at] = clamp(self.item.alt[at]);
            }
        }
    }

    fn unique_line_orders(&mut self) {
        let orders = self.data.stat_orders();
        for line in &mut self.item.explicit_lines {
            let exact = line.line.to_ascii_lowercase().replace('\n', " ");
            line.order = orders.exact.get(&exact).or_else(|| orders.normalised.get(&crate::data::normalise_mod_line(&line.line))).copied();
        }
    }

    fn apply_magnitudes(&mut self) {
        if self.item.magnitudes.is_empty() || !(self.item.advanced_copy || self.item.crafted) {
            return;
        }
        let (data, poe2) = (self.data, self.poe2);
        let shell = self.item.clone();
        for magnitude in &shell.magnitudes {
            if poe2 && shell.grouped(true) && !shell.line_active(true, &magnitude.source) {
                continue;
            }
            let item = &mut *self.item;
            let lists: Vec<&mut Vec<ModLine>> = match magnitude.kind.as_deref() {
                Some("implicit") => vec![&mut item.implicit_lines],
                Some("explicit") => vec![&mut item.explicit_lines],
                Some(_) => vec![&mut item.enchant_lines],
                None => vec![&mut item.implicit_lines, &mut item.explicit_lines, &mut item.enchant_lines],
            };
            for line in lists.into_iter().flatten() {
                let hidden = (poe2 || line.variants.is_some()) && shell.line_count(poe2, line) == 0;
                if hidden || (poe2 && line.is(flag::UNSCALABLE)) {
                    continue;
                }
                let lower = line.line.to_ascii_lowercase();
                let skill = line.mods().iter().any(|m| &*m.name == "ExtraSkill")
                    || (line.extra.is_some()
                        && if poe2 { lower.starts_with("grants skill:") } else { is_match(&lower, "^grants level %d+ ") || is_match(&lower, "^grants %D+$") });
                let own = if poe2 { ("desecrated", flag::DESECRATED) } else { ("unveiled", flag::UNVEILED) };
                let has = |tag: &str| {
                    line.mod_tags.iter().any(|t| t == tag)
                        || [own, ("prefix", flag::PREFIX), ("suffix", flag::SUFFIX)].iter().any(|(name, bit)| *name == tag && line.is(*bit))
                };
                let matches = magnitude.tags.iter().all(|t| has(t)) && magnitude.any_tags.is_none_or(|any| any.iter().any(|t| has(t)));
                if matches && !skill && !line.is(flag::UNSCALABLE) {
                    let before = line.value_scalar.unwrap_or(1.0);
                    line.value_scalar = Some(match magnitude.multiplier {
                        Some(by) => before * by,
                        None => before + magnitude.quality / 100.0,
                    });
                }
                if line.value_scalar.is_some_and(|v| v != 1.0) {
                    let ranged = apply_range(data, &line.line, &Range::One(line.range.unwrap_or(1.0)), line.value_scalar, Some(1.0));
                    let parsed = data.parse(&ranged);
                    if parsed.mods.is_some() {
                        line.display_scalar = Some(1.0);
                        line.extra = parsed.extra.clone();
                        line.parsed = Some(parsed);
                    }
                }
            }
        }
    }

    fn limit_affixes(&mut self) -> (bool, bool) {
        let poe2 = self.poe2;
        let item = &mut *self.item;
        item.affix_limit = 0.0;
        let (mut trimmed, mut recraft) = (false, false);
        if !item.crafted {
            return (false, false);
        }
        let Some(affixes) = item.affixes.clone() else {
            item.crafted = false;
            return (false, false);
        };
        let limited = item.prefixes.limit.is_some() || item.suffixes.limit.is_some();
        let mut share = |half: f64, most: f64| {
            for list in [&mut item.prefixes, &mut item.suffixes] {
                list.limit = Some((list.limit.unwrap_or(0.0) + half).min(most).max(0.0));
            }
            item.prefixes.limit.unwrap_or(0.0) + item.suffixes.limit.unwrap_or(0.0)
        };
        match item.rarity.as_str() {
            "MAGIC" => item.affix_limit = if limited { share(1.0, 2.0) } else { 2.0 },
            "RARE" => {
                let abyss = item.base.as_ref().and_then(|b| b.sub_type.as_deref()) == Some("Abyss");
                let kind = item.kind.as_deref();
                let small = kind == Some("Jewel") && !(abyss && item.corrupted) || !poe2 && kind == Some("Graft");
                let most = if small { 4.0 } else { 6.0 };
                item.affix_limit = if limited { share(most / 2.0, most) } else { most };
            }
            _ => match &item.rare_like {
                Some(rare) => {
                    item.prefixes.limit = Some(rare.prefix_limit);
                    item.suffixes.limit = Some(rare.suffix_limit);
                    item.affix_limit = rare.prefix_limit + rare.suffix_limit;
                }
                None => {
                    item.crafted = false;
                    return (false, false);
                }
            },
        }
        let half = item.affix_limit / 2.0;
        for list in [&mut item.prefixes, &mut item.suffixes] {
            let limit = list.limit.unwrap_or(half) as usize;
            if poe2 && list.slots.len() > limit {
                recraft |= list.slots[limit..].iter().any(|s| !s.is_none());
                list.slots.truncate(limit);
                trimmed = true;
            }
            while list.slots.len() < limit {
                list.slots.push(AffixSlot::none());
            }
            for slot in list.slots.iter_mut().take(limit).filter(|s| !s.is_none()) {
                if !affixes.contains_key(&slot.mod_id) {
                    slot.mod_id = affixes.iter().find(|(_, a)| a.affix == slot.mod_id).map_or_else(|| "None".into(), |(id, _)| id.clone());
                }
            }
        }
        (trimmed, recraft)
    }

    fn finish_poe2(&mut self, high_quality: bool) {
        let data = self.data;
        if self.item.variants.is_some() && !self.item.has_groups() {
            self.clamp_variants();
        }
        if !self.candidates.is_empty() {
            let chosen = self.resolve_base();
            if self.item.base.as_ref().map(|b| &b.id) != Some(&chosen.id) {
                self.item.set_base_poe2(data, &chosen);
            }
        }
        if let Some(base) = self.item.base_name.clone() {
            self.item.runic |= runeforged_prefix(&base).is_some();
            if let Some(title) = &self.item.title {
                self.item.name = format!("{title}, {}", gsub(&base, " %(.+%)", ""));
            }
        }
        if let Some(base) = self.item.base.clone() {
            if base.has("weapon") || base.has("armour") || base.is_caster_weapon() || self.item.socket_count > 0 {
                self.item.read_runes(data, self.game_text);
            } else {
                self.item.sockets.clear();
                self.item.socket_count = 0;
                self.item.runes.clear();
            }
        }
        if self.item.advanced_copy && self.item.is_unique() && !self.item.grouped(true) {
            self.unique_line_orders();
        }
        if self.item.advanced_copy {
            sort_crafted_lines(&mut self.item.explicit_lines);
        }
        self.apply_magnitudes();
        let rune_level = self.item.runes.iter().filter_map(|r| data.runes.get(r)).flat_map(|slots| slots.values()).map(|m| m.level).fold(0.0, f64::max);
        self.item.requirements.rune_level = rune_level;
        self.levels();
        for line in self.item.rune_lines.clone() {
            if !line.is(flag::DISABLED | flag::BONDED) && self.item.line_active(true, &line) {
                self.item.add_affix_limit(&line.line.to_ascii_lowercase());
            }
        }
        let (trimmed, recraft) = self.limit_affixes();
        self.default_quality(high_quality);
        if self.has_affixes && recraft {
            self.item.craft(data);
            return;
        }
        self.item.build(data);
        if self.variable_radius {
            self.item.jewel_radius_index = self.item.jewel.get("radiusIndex").and_then(Val::as_num).map(|n| n as usize);
        }
        if let Some(index) = self.item.jewel.get("timeLostJewelRadiusOverride").and_then(Val::as_num) {
            self.item.jewel_radius_index = Some(index as usize);
        }
        if self.has_affixes && trimmed {
            self.item.raw = self.item.write(data);
        }
    }

    fn default_quality(&mut self, high_quality: bool) {
        if self.item.quality.is_none() {
            self.item.normalise_quality(self.data);
            if high_quality {
                self.item.normalise_quality(self.data);
            }
        }
    }

    fn levels(&mut self) {
        let Some(base) = self.item.base.clone() else {
            return;
        };
        let database = self.item.unique_natural_level(self.data);
        let versioned = self.item.base_line().is_some_and(|l| l.versions.is_some());
        let imported = self.imported_level.filter(|_| self.item.sockets.is_empty());
        let needs = &mut self.item.requirements;
        let mut natural = match database {
            Some(level) => Some(level.unwrap_or(0.0).max(base.level.unwrap_or(0.0))),
            None => {
                needs.level = needs.level.or(imported).or(base.level);
                needs.level
            }
        };
        if database.is_none() && versioned {
            natural = Some(natural.unwrap_or(0.0).max(base.level.unwrap_or(0.0)));
        }
        let natural = natural.unwrap_or(0.0);
        needs.natural_level = Some(natural);
        needs.level = Some(needs.level.unwrap_or(natural).max(natural).max(needs.rune_level));
    }

    fn resolve_base(&self) -> Arc<Base> {
        let wanted = self.saved_base.as_ref().or_else(|| self.item.base_type_ids.get(&self.item.selected_base?));
        if let Some(found) = self.candidates.iter().find(|b| Some(&b.id) == wanted) {
            return found.clone();
        }
        let key = |line: &str| crate::data::normalise_mod_line(&gsub(line, "{[^}]*}", ""));
        let present: BTreeSet<String> = self.item.implicit_lines.iter().filter(|l| self.item.line_active(true, l)).map(|l| key(&l.line)).collect();
        let level = self.item.requirements.level.or(self.imported_level);
        let score = |base: &Arc<Base>| {
            let mut score: i32 = base.implicit_lines().map(|l| if present.contains(&key(l)) { 1 } else { -1 }).sum();
            if let Some(level) = level {
                let own = base.level.unwrap_or(1.0);
                score += (own == level) as i32 - (own > level) as i32;
            }
            for (attribute, value) in &self.reported_attributes {
                let own = base.raw.get("req").get(attribute).as_num().unwrap_or(0.0);
                score += if own == *value { 1 } else { -1 };
            }
            score
        };
        let most = self.candidates.iter().map(score).max().unwrap_or(0);
        let best: Vec<&Arc<Base>> = self.candidates.iter().filter(|b| score(b) == most).collect();
        if best.len() == 1 || !best[0].has("weapon") || self.reported_weapon.is_empty() {
            return best[0].clone();
        }
        let weapon_score = |base: &Arc<Base>| {
            let mut copy = Item::default();
            copy.read(self.data, &self.item.raw, None, false, Some(&base.id));
            let stats = copy.weapon[0].take().unwrap_or_default();
            let stat = |name: &str| stats.get(name).and_then(Val::as_num).unwrap_or(0.0);
            self.reported_weapon.iter().map(|(name, value)| if (stat(name) - value).abs() < 0.01 { 1 } else { -1 }).sum::<i32>()
        };
        let mut chosen = (best[0], i32::MIN);
        for base in best {
            let score = weapon_score(base);
            if score > chosen.1 {
                chosen = (base, score);
            }
        }
        chosen.0.clone()
    }

    fn finish_poe1(&mut self, high_quality: bool) {
        let data = self.data;
        if self.has_headers && self.item.is_unique() {
            self.unique_line_orders();
        }
        if let Some(base) = self.item.base.clone() {
            if !self.item.sockets.is_empty() {
                self.item.requirements.str = base.str_req;
                self.item.requirements.dex = base.dex_req;
                self.item.requirements.int = base.int_req;
            }
            let imported = self.imported_level.filter(|_| self.item.sockets.is_empty());
            let needs = &mut self.item.requirements;
            needs.level = needs.level.or(imported).or(base.level);
        }
        let kulemak = self.item.title.as_ref().is_some_and(|t| t.eq_ignore_ascii_case("cane of kulemak"));
        if kulemak && self.item.is_unique() && self.item.advanced_copy {
            for line in self.item.explicit_lines.iter_mut().filter(|l| !l.line.contains("magnitude")) {
                line.set(flag::UNVEILED, true);
            }
        }
        self.apply_magnitudes();
        if self.has_headers {
            sort_crafted_lines(&mut self.item.explicit_lines);
        }
        self.limit_affixes();
        if let Some(limit) = self.item.base.as_ref().and_then(|b| b.raw.get("socketLimit").as_num()) {
            if self.item.sockets.is_empty() {
                let color = self.item.default_socket;
                self.item.sockets = vec![Socket { color, group: 0 }; limit.max(0.0) as usize];
            }
        }
        self.item.abyssal_socket_count = 0;
        if self.item.uses_groups {
            self.item.normalise_variants(false);
        } else {
            self.clamp_variants();
        }
        self.match_mutations();
        self.item.foulborn |= self.item.explicit_lines.iter().any(|l| l.is(flag::MUTATED));
        if let Some(title) = self.item.title.clone() {
            let named = title.to_ascii_lowercase().starts_with("foulborn ");
            if self.item.foulborn && !named {
                self.item.title = Some(format!("Foulborn {title}"));
            } else if !self.item.foulborn && named {
                self.item.title = Some(gsub(&title, "[Ff]oulborn ", "").into_owned());
            }
        }
        if let (Some(title), Some(base)) = (&self.item.title, &self.item.base_name) {
            self.item.name = format!("{title}, {}", gsub(base, " %(.+%)", ""));
        }
        self.default_quality(high_quality);
        self.base_enchants();
        if self.item.base.as_ref().and_then(|b| b.sub_type.as_deref()) == Some("Blightcore") {
            self.item.can_be_anointed = true;
            self.item.extra_enchants = 3;
        }
        self.item.build(data);
        if self.variable_radius {
            self.item.jewel_radius_index = self.item.jewel.get("radiusIndex").and_then(Val::as_num).map(|n| n as usize);
        }
    }

    fn match_mutations(&mut self) {
        let Some(title) = self.item.title.as_ref().filter(|_| self.item.rarity == "UNIQUE" && self.item.base.is_some()) else {
            return;
        };
        if title.to_ascii_lowercase().contains("might of the meek") {
            return;
        }
        let swaps = self.data.rest.get("foulbornMap").get(&gsub(title, "^[Ff]oulborn ", "")).clone();
        for (original, foul) in swaps.entries() {
            let Some(foul) = foul.as_str() else {
                continue;
            };
            self.match_mutation(original, foul, false);
            self.match_mutation(foul, original, true);
        }
    }

    fn match_mutation(&mut self, id: &str, other: &str, mutated: bool) {
        let own = if mutated { self.data.pool("Foulborn").and_then(|p| p.get(id)) } else { None };
        let Some(affix) = own.or_else(|| self.data.pool("ItemExclusive").and_then(|p| p.get(id))) else {
            return;
        };
        let find_lines = |lines: &[String]| {
            let mut found: Vec<usize> = Vec::new();
            for line in lines {
                let wanted = crate::data::normalise_mod_line(line);
                let at = self.item.explicit_lines.iter().enumerate().position(|(at, l)| {
                    !found.contains(&at) && crate::data::normalise_mod_line(&l.line) == wanted && self.item.line_active(false, l)
                })?;
                found.push(at);
            }
            Some(found)
        };
        let Some(found) = find_lines(&[affix.lines.join(" ")]).or_else(|| find_lines(&affix.lines)) else {
            return;
        };
        for at in found {
            let line = &mut self.item.explicit_lines[at];
            line.mod_id = Some(id.to_string());
            line.new_mod_id = Some(other.to_string());
            if mutated {
                line.set(flag::MUTATED, true);
            }
        }
    }

    fn base_enchants(&mut self) {
        let Some(base) = self.item.base.clone().filter(|b| b.has("enchant")) else {
            return;
        };
        if !self.item.enchant_lines.is_empty() {
            return;
        }
        let active: BTreeSet<String> = self.item.implicit_lines.iter().filter(|l| self.item.line_active(false, l)).map(|l| l.line.clone()).collect();
        let tags = base.raw.get("enchantModTypes").items();
        let lines = base.raw.get("enchant").as_str().unwrap_or("").split('\n').filter(|l| !l.is_empty());
        for (at, line) in lines.enumerate().filter(|(_, l)| !active.contains(*l)) {
            let mut out = ModLine::from_text(self.data, line);
            out.set(flag::CRAFTED | flag::IMPLICIT | flag::ENCHANT | flag::ADDED_FROM_BASE, true);
            out.mod_tags = tags.get(at).map(Val::strings).unwrap_or_default();
            self.item.enchant_lines.push(out);
        }
    }
}

const RARITY_WORDS: [&str; 9] = ["NORMAL", "MAGIC", "RARE", "UNIQUE", "RELIC", "GEM", "CURRENCY", "PROPHECY", "MERCENARY"];

const VISCERA_LABELS: [&str; 5] = ["Head", "Torso", "Upper Limb", "Lower Limb", "Take this to the Wickerman in a town or hideout to attach it."];

fn group_choice(value: &str) -> Option<(u32, u32)> {
    let found = find(value, "^(%d+)%s*=%s*(%d+)$")?;
    Some((found.cap(0).parse().ok()?, found.cap(1).parse().ok()?))
}

fn replace_roll(line: &str, value: &str, range: &str, with: &str) -> String {
    gsub(line, &format!("{value}%({}%)", range.replace('-', "%-")), with).into_owned()
}

type RuneValues = Vec<f64>;

struct Grouped {
    name: String,
    kind: String,
    values: RuneValues,
    applied: bool,
}

fn rune_parts(line: &str) -> (String, RuneValues) {
    let mut values = Vec::new();
    let key = gsub_with(line, "(%d%.?%d*)", |m| {
        values.push(number(m.cap(0)));
        Some("#".into())
    })
    .into_owned();
    if values.is_empty() {
        values.push(1.0);
    }
    (key, values)
}

fn at(values: &[f64], index: usize) -> f64 {
    values.get(index).copied().unwrap_or(0.0)
}

fn add(a: &[f64], b: &[f64]) -> RuneValues {
    (0..a.len().max(b.len())).map(|i| at(a, i) + at(b, i)).collect()
}

struct Search<'a> {
    runes: &'a [Grouped],
    target: &'a [f64],
    most: usize,
    caps: Option<&'a HashMap<String, usize>>,
    counts: Vec<usize>,
    best: Option<(usize, Vec<usize>)>,
}

impl Search<'_> {
    fn run(&mut self, start: usize, count: usize, sum: &[f64]) {
        let size = sum.len().max(self.target.len());
        if (0..size).all(|i| (at(sum, i) - at(self.target, i)).abs() <= 1e-9) {
            if self.best.as_ref().is_none_or(|(best, _)| count < *best) {
                self.best = Some((count, self.counts.clone()));
            }
            return;
        }
        if count >= self.most || self.best.as_ref().is_some_and(|(best, _)| count >= *best) {
            return;
        }
        for index in start..self.runes.len() {
            let rune = &self.runes[index];
            if self.caps.is_some_and(|caps| self.counts[index] >= caps.get(&rune.name).copied().unwrap_or(0)) {
                continue;
            }
            let next = add(sum, &rune.values);
            let size = next.len().max(self.target.len());
            if (0..size).any(|i| at(&next, i) > at(self.target, i) + 1e-9) {
                continue;
            }
            self.counts[index] += 1;
            self.run(index, count + 1, &next);
            self.counts[index] -= 1;
        }
    }
}

fn combination(runes: &[Grouped], target: &[f64], most: usize, caps: Option<&HashMap<String, usize>>) -> Option<(usize, Vec<usize>)> {
    let mut search = Search { runes, target, most, caps, counts: vec![0; runes.len()], best: None };
    search.run(0, 0, &[]);
    search.best
}

impl Item {
    fn read_runes(&mut self, data: &ItemData, game_text: bool) {
        let infer = self.runes.is_empty();
        let unknown = self.runes.iter().any(|r| r != "None" && !data.runes.contains_key(r));
        if !infer && !unknown {
            let mut disabled: HashMap<String, usize> = HashMap::new();
            for line in self.rune_lines.iter().filter(|l| l.is(flag::DISABLED)) {
                *disabled.entry(rune_parts(&line.line).0).or_default() += 1;
            }
            self.update_runes(data);
            for line in &mut self.rune_lines {
                if let Some(left) = disabled.get_mut(&rune_parts(&line.line).0).filter(|n| **n > 0) {
                    line.set(flag::DISABLED, true);
                    *left -= 1;
                }
            }
        }
        let effects = if game_text && infer { self.rune_effects(data) } else { [0.0; 3] };
        let grouped = self.grouped_runes(data, effects);
        let most = self.socket_count;
        let mut left = most as i64;
        let mut inferred: HashMap<String, usize> = HashMap::new();
        let mut added = Vec::new();
        for line in self.rune_lines.iter_mut().filter(|l| !l.is(flag::BONDED)) {
            let (key, target) = rune_parts(&line.line);
            let Some(runes) = grouped.get(&key) else {
                continue;
            };
            let Some((_, counts)) = combination(runes, &target, most, None) else {
                continue;
            };
            let known = |name: &String| inferred.get(name).copied().unwrap_or(0);
            let extra: i64 = runes.iter().zip(&counts).map(|(r, n)| (*n as i64 - known(&r.name) as i64).max(0)).sum();
            if extra > left {
                continue;
            }
            left -= extra;
            let mut applied = false;
            for (rune, count) in runes.iter().zip(&counts).filter(|(_, n)| **n > 0) {
                line.augment_type = Some(rune.kind.clone());
                applied |= rune.applied;
                let before = inferred.get(&rune.name).copied().unwrap_or(0);
                if infer {
                    added.extend((before..*count).map(|_| rune.name.clone()));
                }
                inferred.insert(rune.name.clone(), before.max(*count));
            }
            line.set(flag::RUNE_EFFECT_APPLIED, applied);
        }
        self.runes.extend(added);
        for line in self.rune_lines.iter_mut().filter(|l| l.is(flag::BONDED)) {
            let (key, target) = rune_parts(&line.line);
            let Some(runes) = grouped.get(&key) else {
                continue;
            };
            let Some((_, counts)) = combination(runes, &target, most, Some(&inferred)) else {
                continue;
            };
            for (rune, _) in runes.iter().zip(&counts).filter(|(_, n)| **n > 0) {
                line.augment_type = Some(rune.kind.clone());
                if rune.applied {
                    line.set(flag::RUNE_EFFECT_APPLIED, true);
                }
            }
        }
        if unknown {
            for line in self.rune_lines.iter_mut().filter(|l| l.augment_type.is_none()) {
                line.set(flag::RUNE_EFFECT_APPLIED, true);
            }
        }
        if infer && !self.runes.is_empty() {
            self.update_runes(data);
        }
    }

    fn rune_effects(&self, data: &ItemData) -> [f64; 3] {
        let mut out = [0.0; 3];
        const NAMES: [&str; 3] = ["SocketedAugmentItemEffect", "SocketedRuneEffect", "SocketedSoulCoreEffect"];
        for line in self.enchant_lines.iter().chain(&self.implicit_lines).chain(&self.explicit_lines) {
            let relevant = |m: &&crate::parser::Mod| &*m.kind == "INC" && NAMES.contains(&&*m.name);
            if !line.mods().iter().any(|m| relevant(&m)) {
                continue;
            }
            let ranged = crate::build::ranged_mods(data, line);
            let mods = ranged.as_ref().map_or(line.mods(), |r| r.as_ref().map_or(&[][..], |p| p.mods.as_deref().unwrap_or(&[])));
            for m in mods.iter().filter(relevant) {
                if let Some(slot) = NAMES.iter().position(|n| *n == &*m.name) {
                    out[slot] += m.value.as_num().unwrap_or(0.0) / 100.0;
                }
            }
        }
        out
    }

    fn grouped_runes(&self, data: &ItemData, effects: [f64; 3]) -> HashMap<String, Vec<Grouped>> {
        let mut out: HashMap<String, Vec<Grouped>> = HashMap::new();
        if self.rune_lines.is_empty() {
            return out;
        }
        let (broad, specific) = self.augment_types();
        for (name, slots) in &data.runes {
            for (slot, rune) in slots {
                let direct = *slot == broad || *slot == specific;
                if !direct && !(rune.kind == "SoulCore" && self.soul_core_types.contains(slot)) {
                    continue;
                }
                let own = match rune.kind.as_str() {
                    "Rune" => effects[1],
                    "SoulCore" => effects[2],
                    _ => 0.0,
                };
                let effect = effects[0] + own;
                let bonded = rune.bonded.iter().flat_map(|(lines, _)| lines).map(|l| format!("Bonded: {l}"));
                for line in rune.lines.iter().cloned().chain(bonded) {
                    let line = if effect == 0.0 {
                        line
                    } else {
                        let (head, rest) = line.strip_prefix("Bonded: ").map_or(("", line.as_str()), |rest| ("Bonded: ", rest));
                        format!("{head}{}", apply_range(data, rest, &Range::One(1.0), Some(1.0 + effect), None))
                    };
                    let (key, values) = rune_parts(&line);
                    let group = out.entry(key).or_default();
                    match group.iter_mut().find(|r| r.name == *name) {
                        Some(existing) => existing.values = add(&existing.values, &values),
                        None => group.push(Grouped { name: name.clone(), kind: rune.kind.clone(), values, applied: effect != 0.0 }),
                    }
                }
            }
        }
        for group in out.values_mut() {
            group.sort_by(|a, b| {
                let size = a.values.len().max(b.values.len());
                (0..size).map(|i| at(&b.values, i).total_cmp(&at(&a.values, i))).find(|o| o.is_ne()).unwrap_or(std::cmp::Ordering::Equal)
            });
        }
        out
    }

    pub fn update_runes(&mut self, data: &ItemData) {
        if self.requirements.natural_level.is_some() {
            self.requirements.level = self.requirements.natural_level;
        }
        self.rune_lines.clear();
        let mut placed: Vec<(String, ModLine)> = Vec::new();
        let mut add_line = |kind: &str, line: &str, order: f64, bonded: bool, from_idol: bool| -> Vec<String> {
            let shown = if bonded { format!("Bonded: {line}") } else { line.to_string() };
            let key = format!("{kind}:{}{}{order}", if bonded { "Bonded:" } else { "" }, if from_idol { "IdolUnlockSource:" } else { "" });
            let index = match placed.iter().position(|(k, _)| *k == key) {
                Some(index) => {
                    let entry = &mut placed[index].1;
                    let others = gmatch(&shown, "(%d%.?%d*)");
                    let mut next = others.iter();
                    let sum = gsub_with(&entry.line, "(%d%.?%d*)", |m| {
                        let other = next.next().map_or(0.0, |o| number(o.cap(0)));
                        Some(crate::number::text(number(m.cap(0)) + other))
                    })
                    .into_owned();
                    let parsed = data.parse(&gsub(&sum, "^Bonded:%s*", ""));
                    entry.line = sum;
                    entry.extra = parsed.extra.clone();
                    entry.parsed = Some(parsed);
                    index
                }
                None => {
                    let mut entry = ModLine::from_text(data, line);
                    entry.line = shown;
                    entry.order = Some(order);
                    entry.augment_type = Some(kind.to_string());
                    entry.set(flag::RUNE | flag::ENCHANT, true);
                    entry.set(flag::BONDED, bonded);
                    entry.set(flag::FROM_IDOL_UNLOCK, bonded && from_idol);
                    let index = placed.iter().position(|(_, l)| l.order.unwrap_or(0.0) > order).unwrap_or(placed.len());
                    placed.insert(index, (key, entry));
                    index
                }
            };
            placed[index].1.mods().iter().map(|m| m.name.to_string()).collect()
        };
        let (broad, specific) = self.augment_types();
        for name in self.runes.iter().take(self.socket_count).filter(|n| *n != "None") {
            let Some(slots) = data.runes.get(name) else {
                continue;
            };
            let extra = self.soul_core_types.iter().filter(|t| **t != broad && **t != specific).filter_map(|t| slots.get(t)).filter(|r| r.kind == "SoulCore");
            for rune in slots.get(&broad).into_iter().chain(slots.get(&specific)).chain(extra) {
                let mut unlocks = false;
                for (i, line) in rune.lines.iter().enumerate() {
                    let names = add_line(&rune.kind, line, at(&rune.stat_order, i), false, false);
                    unlocks |= names.iter().any(|n| n == "SocketedIdolsUseBondedModifiers");
                }
                if let Some((lines, orders)) = &rune.bonded {
                    for (i, line) in lines.iter().enumerate() {
                        add_line(&rune.kind, line, at(orders, i), true, unlocks);
                    }
                }
            }
        }
        self.rune_lines = placed.into_iter().map(|(_, l)| l).collect();
    }
}
