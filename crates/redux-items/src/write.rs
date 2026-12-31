use crate::data::ItemData;
use crate::item::{catalysts, flag, Ids, Item, ModLine, AFFIX_FLAGS, INFLUENCES};
use crate::number::{round_to, text};
use crate::pattern::is_match;
use crate::range::{apply_range, Range};
use crate::val::Val;

const POE2_FLAGS: [(&str, u32); 11] = [
    ("rune", flag::RUNE),
    ("enchant", flag::ENCHANT),
    ("custom", flag::CUSTOM),
    ("fractured", flag::FRACTURED),
    ("desecrated", flag::DESECRATED),
    ("mutated", flag::MUTATED),
    ("disabled", flag::DISABLED),
    ("crafted", flag::CRAFTED),
    ("prefix", flag::PREFIX),
    ("suffix", flag::SUFFIX),
    ("unscalable", flag::UNSCALABLE),
];

const POE1_FLAGS_FIRST: [(&str, u32); 7] = [
    ("disabled", flag::DISABLED),
    ("crafted", flag::CRAFTED),
    ("enchant", flag::ENCHANT),
    ("custom", flag::CUSTOM),
    ("scourge", flag::SCOURGE),
    ("crucible", flag::CRUCIBLE),
    ("mutated", flag::MUTATED),
];

const POE1_FLAGS_LAST: [(&str, u32); 8] = [
    ("fractured", flag::FRACTURED),
    ("prefix", flag::PREFIX),
    ("suffix", flag::SUFFIX),
    ("exarch", flag::EXARCH),
    ("eater", flag::EATER),
    ("synthesis", flag::SYNTHESIS),
    ("unscalable", flag::UNSCALABLE),
    ("vestigial", flag::VESTIGIAL),
];

fn prepend_all(line: &str, prefix: &str) -> String {
    format!("{prefix}{}", line.replace('\n', &format!("\n{prefix}")))
}

fn id_list(ids: &Ids) -> String {
    ids.iter().map(u32::to_string).collect::<Vec<_>>().join(",")
}

fn mod_line(data: &ItemData, entry: &ModLine) -> String {
    let poe2 = data.is_poe2();
    let mut line = entry.line.clone();
    if poe2 && (entry.augment_type.is_some() || entry.is(flag::RUNE)) {
        if let Some(display) = entry.display_scalar {
            let range = Range::One(entry.range.unwrap_or(data.default_range));
            line = apply_range(data, &line, &range, Some(entry.value_scalar.unwrap_or(1.0) * display), entry.corrupted_range);
        }
    }
    if let Some(range) = entry.range {
        if is_match(&line, "%(%-?[%d%.]+%-%-?[%d%.]+%)") {
            line = format!("{{range:{}}}{line}", text(round_to(range, 6)));
        }
    }
    if let Some(range) = entry.corrupted_range {
        line = format!("{{corruptedRange:{}}}{line}", text(round_to(range, 2)));
    }
    let flags = |line: &mut String, list: &[(&str, u32)]| {
        for (name, _) in list.iter().filter(|(_, bit)| entry.is(*bit)) {
            line.insert_str(0, &format!("{{{name}}}"));
        }
    };
    if poe2 {
        flags(&mut line, &POE2_FLAGS);
    } else {
        flags(&mut line, &POE1_FLAGS_FIRST);
        if let Some(group) = &entry.mod_group {
            line = prepend_all(&line, &format!("{{modGroup:{group}}}"));
        }
        flags(&mut line, &POE1_FLAGS_LAST);
    }
    let tags = (!entry.mod_tags.is_empty()).then(|| format!("{{tags:{}}}", entry.mod_tags.join(",")));
    let selected = entry.versions.is_some() || entry.groups.is_some();
    if let Some(tags) = tags.as_ref().filter(|_| selected) {
        line.insert_str(0, tags);
    }
    for (name, ids) in [("group", &entry.groups), ("variant", &entry.variants), ("version", &entry.versions), ("base", &entry.bases)] {
        if let Some(ids) = ids {
            line = prepend_all(&line, &format!("{{{name}:{}}}", id_list(ids)));
        }
    }
    if let Some(tags) = tags.filter(|_| !selected) {
        line.insert_str(0, &tags);
    }
    line
}

fn yes(out: &mut Vec<String>, on: bool, line: &str) {
    if on {
        out.push(line.to_string());
    }
}

fn number(out: &mut Vec<String>, name: &str, value: Option<f64>) {
    if let Some(value) = value {
        out.push(format!("{name}: {}", text(value)));
    }
}

fn named(out: &mut Vec<String>, name: &str, value: &Option<String>) {
    if let Some(value) = value {
        out.push(format!("{name}: {value}"));
    }
}

impl Item {
    pub fn write(&mut self, data: &ItemData) -> String {
        let poe2 = data.is_poe2();
        if poe2 && !self.rune_lines.is_empty() {
            self.rune_display_scalars();
        }
        self.text(data)
    }

    pub fn text(&self, data: &ItemData) -> String {
        let poe2 = data.is_poe2();
        let mut out = vec![format!("Rarity: {}", self.rarity)];
        let base_name = self.base_name.as_deref().unwrap_or("");
        match &self.title {
            Some(title) => out.extend([title.clone(), base_name.to_string()]),
            None => out.push(format!("{}{base_name}{}", self.name_prefix, self.name_suffix)),
        }
        if poe2 {
            let shared = |name: &str| data.bases_by_name.get(name).map_or(0, Vec::len) > 1;
            if let Some(base) = self.base.as_ref().filter(|_| self.base_list.is_none() && shared(base_name)) {
                out.push(format!("Base Type Id: {}", base.id));
            }
            number(&mut out, "Charm Slots", self.charm_limit);
            number(&mut out, "Spirit", self.spirit);
        }
        for (key, shown) in [("Armour", "Armour"), ("Evasion", "Evasion"), ("EnergyShield", "Energy Shield"), ("Ward", if poe2 { "Runic Ward" } else { "Ward" })] {
            let amount = self.armour.get(key).and_then(Val::as_num).filter(|v| *v > 0.0);
            if let Some(amount) = amount {
                out.push(format!("{shown}: {}", text(amount)));
                if !poe2 {
                    let key = format!("{key}BasePercentile");
                    number(&mut out, &key, self.armour.get(&key).and_then(Val::as_num));
                }
            }
        }
        if let Some(share) = self.intangibility {
            out.push(format!("Intangibility: {}%", share.trunc()));
        }
        named(&mut out, "Unique ID", &self.unique_id);
        named(&mut out, "League", &self.league);
        yes(&mut out, self.unreleased, "Unreleased: true");
        for ((_, shown), on) in INFLUENCES.iter().zip(&self.influences) {
            yes(&mut out, *on, &format!("{shown} Item"));
        }
        if self.crafted {
            out.push("Crafted: true".into());
            for (kind, list) in [("Prefix", &self.prefixes), ("Suffix", &self.suffixes)] {
                for slot in &list.slots {
                    let flags: String = AFFIX_FLAGS.iter().filter(|(_, bit)| slot.flags & bit != 0).map(|(name, _)| format!("{{{name}}}")).collect();
                    let range = slot.range.as_ref().map_or(String::new(), |r| format!("{{range:{}}}", r.text()));
                    out.push(format!("{kind}: {flags}{range}{}", slot.mod_id));
                }
            }
        }
        if let Some((name, _, _)) = self.catalyst.and_then(|c| catalysts(poe2).get(c.checked_sub(1)?)) {
            out.push(format!("Catalyst: {name}"));
        }
        number(&mut out, "CatalystQuality", self.catalyst_quality);
        if self.cluster.is_table() {
            named(&mut out, "Cluster Jewel Skill", &self.cluster_skill);
            number(&mut out, "Cluster Jewel Node Count", self.cluster_node_count);
        }
        number(&mut out, "Talisman Tier", self.talisman_tier);
        number(&mut out, "Item Level", self.item_level);
        number(&mut out, "Memory Strands", self.memory_strands);
        self.selection_text(data, &mut out);
        number(&mut out, "Quality", self.quality);
        self.socket_text(poe2, &mut out);
        self.level_text(poe2, &mut out);
        named(&mut out, "Radius", &self.jewel_radius_label);
        number(&mut out, "Limited to", self.limit);
        if let Some(class) = &self.class_restriction {
            out.push(format!("Requires Class {class}"));
        }
        out.push(format!("Implicits: {}", self.rune_lines.len() + self.enchant_lines.len() + self.implicit_lines.len() + self.scourge_lines.len()));
        out.extend(self.all_lines().map(|l| mod_line(data, l)));
        yes(&mut out, self.split, "Split");
        yes(&mut out, self.mirrored, "Mirrored");
        yes(&mut out, self.sanctified, "Sanctified");
        yes(&mut out, !poe2 && self.fractured, "Fractured Item");
        yes(&mut out, self.double_corrupted, "Twice Corrupted");
        yes(&mut out, !self.double_corrupted && (self.corrupted || self.scourge), "Corrupted");
        if let Some(foil) = &self.foil {
            out.push(format!("Foil Unique ({foil})"));
        }
        out.join("\n")
    }

    fn selection_text(&self, data: &ItemData, out: &mut Vec<String>) {
        let poe2 = data.is_poe2();
        if let Some(versions) = &self.versions {
            out.extend(versions.iter().map(|v| format!("Version: {v}")));
            out.extend(self.selected_version.map(|v| format!("Selected Version: {v}")));
        }
        if let Some(bases) = &self.base_list {
            out.extend(bases.iter().map(|b| format!("Base Variant: {b}")));
            for index in 1..=bases.len() as u32 {
                let id = self.base_type_ids.get(&index);
                let shared = id.and_then(|id| data.bases.get(id)).and_then(|b| data.bases_by_name.get(&b.name)).map_or(0, Vec::len) > 1;
                if let Some(id) = id.filter(|_| shared) {
                    out.push(format!("Base Type Id: {index}={id}"));
                }
            }
            out.extend(self.selected_base.map(|v| format!("Selected Base Variant: {v}")));
        }
        let base_lines = |out: &mut Vec<String>, with_variants: bool| {
            for (_, line) in &self.base_lines {
                if (with_variants && line.variants.is_some()) || line.versions.is_some() || line.groups.is_some() || line.bases.is_some() {
                    out.push(mod_line(data, line));
                }
            }
        };
        let Some(variants) = &self.variants else {
            base_lines(out, false);
            return;
        };
        out.extend(variants.iter().map(|v| format!("Variant: {v}")));
        let grouped = self.grouped(poe2);
        if grouped && !(poe2 && self.independent_variants()) {
            let chosen = self.variant_groups.keys().filter_map(|g| Some((g, self.group_selections.get(g)?)));
            out.extend(chosen.map(|(group, variant)| format!("Selected Variant Group: {group}={variant}")));
        } else {
            out.extend(self.variant.map(|v| format!("Selected Variant: {v}")));
        }
        base_lines(out, true);
        let alternates = if poe2 { !self.has_groups() } else { !self.uses_groups };
        for (at, suffix) in ["", " Two", " Three", " Four", " Five"].iter().enumerate() {
            if alternates && self.has_alt[at] {
                out.push(format!("Has Alt Variant{suffix}: true"));
                out.extend(self.alt[at].map(|v| format!("Selected Alt Variant{suffix}: {v}")));
            }
        }
        yes(out, self.allow_duplicate_variants, "Allow Duplicate Variants: true");
    }

    fn socket_text(&self, poe2: bool, out: &mut Vec<String>) {
        if !poe2 {
            if self.sockets.is_empty() {
                return;
            }
            let mut line = String::from("Sockets: ");
            for (at, socket) in self.sockets.iter().enumerate() {
                line.push(socket.color);
                if let Some(next) = self.sockets.get(at + 1) {
                    line.push(if next.group == socket.group { '-' } else { ' ' });
                }
            }
            out.push(line);
            return;
        }
        if self.socket_count > 0 && (Some(self.socket_count) != self.inferred_socket_count || !self.runes.is_empty()) {
            out.push(format!("Sockets: {}", vec!["S"; self.socket_count].join(" ")));
            for at in 0..self.socket_count {
                out.push(format!("Rune: {}", self.runes.get(at).map_or("None", String::as_str)));
            }
        }
        if self.jewel_socket_count > 0 {
            out.push(format!("Sockets: {}", vec!["J"; self.jewel_socket_count].join(" ")));
        }
    }

    fn level_text(&self, poe2: bool, out: &mut Vec<String>) {
        let switching = poe2
            && self.base_line().and_then(|l| l.versions.as_ref()).is_some_and(|v| !self.selected_version.is_some_and(|s| v.contains(&s)));
        if switching && self.requirements.level == self.base.as_ref().and_then(|b| b.level) {
            return;
        }
        number(out, "LevelReq", self.requirements.level);
    }
}
