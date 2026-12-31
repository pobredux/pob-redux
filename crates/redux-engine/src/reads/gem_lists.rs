use std::cmp::Ordering;

use redux_calc::group_skills::GroupSkill;
use redux_core::{Result, SocketGroup};
use redux_data::skills::{type_expression_matches, GrantedEffectDef};
use serde_json::{json, Value};

use super::gems::ListedGem;
use super::skills::{DEXTERITY, INTELLIGENCE, STRENGTH};
use super::{Answer, Read};

pub(super) const METHODS: &[(&str, Answer)] = &[("gem_names", gem_names), ("gem_search", gem_search), ("list_gems", list_gems), ("list_valid_supports", list_valid_supports)];

const POE1_TOGGLED: [&str; 6] = ["Righteous Fire", "Righteous Fire of Arcane Devotion", "Blood Rage", "Arctic Armour", "Tempest Shield", "Petrified Blood"];

const TAG_ALIASES: [(&str, &str); 5] = [("active", "grants_active_skill"), ("int", "intelligence"), ("str", "strength"), ("dex", "dexterity"), ("aoe", "area")];

fn full_tag(tag: &str) -> &str {
    TAG_ALIASES.iter().find(|(short, _)| *short == tag).map_or(tag, |(_, full)| full)
}

/// A gem search as typed: a term, then tags to keep or, with a minus, to leave out.
struct GemQuery {
    term: String,
    tags: Vec<(String, bool)>,
}

impl GemQuery {
    fn new(query: &str) -> Self {
        let query = query.to_lowercase();
        let mut parts = query.split(':');
        let term = parts.next().unwrap_or_default().trim().to_string();
        let tags = parts.filter_map(|part| {
            let tag: String = part.split_whitespace().collect();
            let (tag, keep) = tag.strip_prefix('-').map_or((tag.as_str(), true), |tag| (tag, false));
            (!tag.is_empty()).then(|| (full_tag(tag).to_string(), keep))
        });
        Self { tags: tags.collect(), term }
    }

    fn matches(&self, gem: &ListedGem) -> bool {
        let has = |tag: &str| gem.row.tags.iter().any(|own| own == tag);
        self.tags.iter().all(|(tag, keep)| has(tag) == *keep)
            && (self.term.is_empty()
                || gem.row.name.to_lowercase().contains(&self.term)
                || gem.row.tag_text.as_deref().is_some_and(|text| text.to_lowercase().contains(&self.term))
                || has(full_tag(&self.term)))
    }
}

impl ListedGem {
    /// How the player uses the skill: by a press, once, or not at all.
    fn use_kind(&self, read: &Read) -> &'static str {
        if read.is_poe2() {
            let has = |tag: &str| self.row.tags.iter().any(|own| own == tag);
            return ["warcry", "meta", "trigger", "persistent"].into_iter().find(|tag| has(tag)).filter(|tag| *tag != "warcry").unwrap_or("active");
        }
        if POE1_TOGGLED.contains(&self.row.name.as_str()) {
            return "persistent";
        }
        let Some(effect) = self.effect(read) else { return "active" };
        if effect.has_skill_type("Triggered") {
            "trigger"
        } else if effect.has_skill_type("HasReservation") || effect.has_skill_type("Stance") {
            "persistent"
        } else {
            "active"
        }
    }

    pub(super) fn effect<'a>(&self, read: &Read<'a>) -> Option<&'a GrantedEffectDef> {
        read.engine.skills().effects.get(&self.row.effect)
    }

    pub(super) fn is_exceptional(&self) -> bool {
        self.row.tag_text.as_deref().is_some_and(|text| text.contains("Exceptional"))
    }

    fn attribute(&self) -> Option<&'static str> {
        [None, Some("Str"), Some("Dex"), Some("Int")].get(self.color as usize).copied().flatten()
    }

    fn base_sockets(&self, read: &Read) -> Option<u32> {
        let tier = self.row.tier.filter(|_| read.is_poe2())?;
        match tier {
            ..=0 => None,
            1..10 => Some(2),
            10..15 => Some(3),
            15..20 => Some(4),
            _ => Some(5),
        }
    }

    fn highest_usable_level(&self, read: &Read, character: u32) -> u32 {
        let usable = |level: &u32| self.level_requirement(read, *level).is_some_and(|needed| needed <= character);
        (1..=self.max_level.max(1)).rev().find(usable).unwrap_or(1)
    }
}

fn gem_names(read: &Read) -> Result<Value> {
    let book = read.gem_book()?;
    let shown = book.gems.values().filter(|gem| !gem.row.name.is_empty() && gem.effect(read).is_some_and(|effect| !effect.hidden));
    let mut rows: Vec<(&str, Value)> = shown
        .map(|gem| {
            let kind = match gem.use_kind(read) {
                _ if gem.is_support => "support",
                "persistent" | "meta" if read.is_poe2() => "spirit",
                _ => "skill",
            };
            (gem.row.name.as_str(), json!({ "name": gem.row.name, "gemId": gem.id, "kind": kind }))
        })
        .collect();
    rows.sort_by_key(|(name, _)| *name);
    Ok(json!({ "gems": rows.into_iter().map(|(_, row)| row).collect::<Vec<_>>() }))
}

/// What the gem picker knows about the group it adds a gem to.
struct Picker<'a> {
    group: Option<&'a SocketGroup>,
    skill: Option<GroupSkill>,
    /// The supports through which a meta skill holds the other skills of its group.
    holders: Vec<&'a GrantedEffectDef>,
}

impl<'a> Read<'a> {
    fn picker(&self, build: &'a redux_core::Build) -> Result<Picker<'a>> {
        let index = self.params.get("groupIndex").and_then(Value::as_u64);
        let own = build.active_skill_set_ref().and_then(|set| set.groups.get((index? as usize).checked_sub(1)?));
        let Some(group) = own else { return Ok(Picker { group: None, skill: None, holders: Vec::new() }) };
        let skills = self.engine.skills();
        let mut holders = Vec::new();
        for (place, gem) in group.gems.iter().filter(|gem| !gem.imbued).enumerate() {
            let own = self.socketed(group, place, gem)?;
            if own.effect.is_some_and(|effect| effect.has_skill_type("Meta")) {
                let extra = own.listed.into_iter().flat_map(|gem| &gem.effects).filter(|id| own.effect.is_some_and(|effect| effect.id != **id));
                holders.extend(extra.filter_map(|id| skills.effects.get(id)).filter(|effect| effect.support));
            }
        }
        let at = index.unwrap_or(1) as usize - 1;
        let shown = self.shown_skills(build, at, group);
        let chosen = group.main_active_skill.max(1) as usize - 1;
        let chosen = if at == build.main_group_index() { chosen.min(shown.len().saturating_sub(1)) } else { chosen };
        let skill = shown.into_iter().nth(chosen);
        Ok(Picker { group: Some(group), skill, holders })
    }

    fn holds(&self, holders: &[&GrantedEffectDef], effect: &GrantedEffectDef) -> bool {
        let has = |ty: &str| effect.has_skill_type(ty);
        !effect.cannot_be_supported
            && holders.iter().any(|holder| {
                let has_or_minion = |ty: &str| has(ty) || !holder.ignore_minion_types && effect.minion_skill_types.iter().any(|own| own == ty);
                !type_expression_matches(&holder.exclude_skill_types, has)
                    && (holder.require_skill_types.is_empty() || type_expression_matches(&holder.require_skill_types, has_or_minion))
            })
    }

    /// True when the options of the Skills tab let the picker show the gem.
    fn passes_options(&self, gem: &ListedGem, legacy_only: bool) -> Result<bool> {
        if gem.is_legacy && self.unread_attr("Skills", "showLegacyGems") != Some("true") {
            return Ok(false);
        }
        let shown = self.unread_attr("Skills", "showSupportGemTypes").unwrap_or("ALL");
        if legacy_only || !gem.is_support || shown == "ALL" {
            return Ok(true);
        }
        let words = self.gem_book()?.skills.get(&gem.row.effect);
        let special = if self.is_poe2() {
            words.is_some_and(|own| own.is_lineage)
        } else {
            gem.is_legacy && words.is_some_and(|own| own.plus_version_of.is_some()) || gem.is_exceptional()
        };
        Ok(special != (shown == "NORMAL"))
    }

    fn can_imbue(&self, gem: &ListedGem) -> Result<bool> {
        let own = self.gem_book()?.skills.get(&gem.row.effect);
        let is_plus = gem.is_legacy && own.is_some_and(|own| own.plus_version_of.is_some());
        let second = gem.row.second_effect.as_ref().and_then(|id| self.engine.skills().effects.get(id));
        Ok(gem.is_support && !own.is_some_and(|own| own.is_unlisted) && !gem.is_exceptional() && !is_plus && second.is_none_or(|effect| effect.support))
    }
}

/// Gains from high to low, and what has none after them.
fn most_first(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => b.total_cmp(&a),
        _ => b.is_some().cmp(&a.is_some()),
    }
}

fn gem_search(read: &Read) -> Result<Value> {
    let on = |name: &str| read.params.get(name).and_then(Value::as_bool);
    let limit = read.params.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
    let query = GemQuery::new(read.params.get("query").and_then(Value::as_str).unwrap_or_default());
    let build = read.settled();
    let picker = read.picker(&build)?;
    let ranking = match picker.group {
        Some(_) if on("sortByDps") == Some(true) => Some(read.ranking(&build, read.group_place(&build)?, read.unread_attr("Skills", "sortGemsByDPSField").unwrap_or("CombinedDPS"))?),
        _ => None,
    };
    let imbued = on("imbued") == Some(true);
    let skills = read.engine.skills();
    let effect = picker.skill.as_ref().and_then(|skill| skills.effects.get(&skill.effect));
    let mercenary = picker.group.is_some_and(|group| group.mercenary);
    let granted = picker.group.is_some_and(|group| group.source.is_some());
    let is_gem = read.is_poe2() || !granted || picker.skill.as_ref().is_some_and(|skill| skill.gem > 0);
    let holds_skills = !picker.holders.is_empty();
    let mut rows = Vec::new();
    for gem in read.gem_book()?.gems.values() {
        let Some(own) = gem.effect(read) else { continue };
        let offered = if mercenary {
            gem.is_mercenary && (!gem.is_support || effect.is_some_and(|effect| effect.mercenary_supports.contains(&own.id)))
        } else {
            !own.hidden
                && (gem.is_support || !(own.from_item || own.from_tree || granted && !holds_skills))
                && read.passes_options(gem, imbued && !read.is_poe2())?
        };
        if !offered || !query.matches(gem) || on("onlySupports").is_some_and(|only| only != gem.is_support) || imbued && !read.can_imbue(gem)? {
            continue;
        }
        let valid = match &picker.skill {
            Some(skill) if gem.is_support => (is_gem || !own.support_gems_only) && skill.accepts(read.game(), skills, own, imbued),
            _ if !gem.is_support && holds_skills => read.holds(&picker.holders, own),
            _ => true,
        };
        if !valid && on("validOnly") == Some(true) {
            continue;
        }
        let uncut = gem.uncut().filter(|_| read.is_poe2());
        let rank = match (&picker.skill, gem.is_support) {
            (None, support) => 1 + u8::from(support),
            (Some(_), support) if support || holds_skills => if valid { 1 } else { 3 },
            _ => 2,
        };
        let needed = gem.needed_level(read).filter(|_| on("sortByUncut") == Some(true) && uncut.is_some()).unwrap_or(u32::MAX);
        let color = match gem.color {
            1 => STRENGTH,
            2 => DEXTERITY,
            3 => INTELLIGENCE,
            _ => "^7",
        };
        let mut row = json!({
            "gemId": gem.id,
            "name": gem.row.name,
            "support": gem.is_support,
            "valid": valid,
            "color": color,
            "tags": gem.row.tag_text,
            "family": gem.row.family,
            "gemType": gem.row.kind,
            "maxLevel": gem.max_level,
            "tier": gem.row.tier,
            "uncut": uncut,
            "lineage": gem.is_lineage(read),
            "legacy": gem.is_legacy,
        });
        let gain = ranking.as_ref().and_then(|own| own.gain(&gem.id));
        if let (Some(ranking), Some(gain)) = (&ranking, gain) {
            row["dps"] = json!(gain + ranking.base);
            row["dpsDiff"] = json!(gain);
        }
        rows.push((rank, gain, needed, gem.row.name.as_str(), row));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| most_first(a.1, b.1)).then_with(|| (a.2, a.3).cmp(&(b.2, b.3))));
    let total = rows.len();
    let gems: Vec<Value> = rows.into_iter().take(limit).map(|(_, _, _, _, row)| row).collect();
    Ok(json!({ "truncated": total > gems.len(), "gems": gems, "total": total, "baseDps": ranking.map(|own| own.base) }))
}

fn list_gems(read: &Read) -> Result<Value> {
    let query = read.params.get("query").and_then(Value::as_str).unwrap_or_default().to_lowercase();
    let limit = read.params.get("limit").and_then(Value::as_u64).unwrap_or(100) as usize;
    let only_supports = read.params.get("onlySupports").and_then(Value::as_bool);
    let cap = read.params.get("maxLevel").and_then(Value::as_u64).map_or(read.build.level, |level| level as u32);
    let cap = (cap != 0).then_some(cap);
    let shows_legacy = read.unread_attr("Skills", "showLegacyGems") == Some("true");
    let mut hidden = 0;
    let mut found = Vec::new();
    for gem in read.gem_book()?.gems.values() {
        let named = query.is_empty() || gem.row.name.to_lowercase().contains(&query) || gem.id.to_lowercase().contains(&query);
        if gem.is_mercenary || !named || only_supports.is_some_and(|only| only != gem.is_support) || gem.is_legacy && !shows_legacy {
            continue;
        }
        let needed = gem.needed_level(read);
        if needed.zip(cap).is_some_and(|(needed, cap)| needed > cap) {
            hidden += 1;
            continue;
        }
        let tier = gem.row.tier.filter(|tier| *tier > 0);
        let rank = if read.is_poe2() { tier.unwrap_or(999) } else { needed.map_or(999, i64::from) };
        found.push((rank, gem, tier, needed));
    }
    found.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.row.name.cmp(&b.1.row.name)).then(Ordering::Equal));
    let outputs = read.engine.outputs()?;
    let held = ["Str", "Dex", "Int"].map(|name| outputs.player.get(name).unwrap_or(0.0));
    let rows: Vec<Value> = found
        .iter()
        .take(limit)
        .map(|(_, gem, tier, needed)| {
            let level = gem.highest_usable_level(read, cap.unwrap_or(read.build.level));
            let needs = gem.needed_attributes(read, level).map(|need| (need > 0.0).then_some(need));
            let short: Vec<String> = ["Str", "Dex", "Int"]
                .iter()
                .zip(needs)
                .zip(held)
                .filter_map(|((name, need), held)| need.filter(|need| held < *need).map(|need| format!("{name} {held:.0}/{need:.0}")))
                .collect();
            let mut row = json!({
                "gemId": gem.id,
                "name": gem.row.name,
                "support": gem.is_support,
                "tags": gem.row.tag_text,
                "color": null,
                "tier": tier,
                "req_level": needed,
                "granted": gem.granted_note(),
                "base_sockets": gem.base_sockets(read),
                "weapon": gem.row.weapons,
                "attr": gem.attribute(),
                "gem_level": level,
                "req_str": needs[0],
                "req_dex": needs[1],
                "req_int": needs[2],
                "short_by": (!short.is_empty()).then(|| short.join(", ")),
            });
            if gem.is_lineage(read) {
                row["lineage"] = true.into();
            }
            row
        })
        .collect();
    let mut answer = json!({ "truncated": found.len() > rows.len(), "gems": rows, "total": found.len(), "levelCap": cap, "hiddenByLevel": hidden });
    if read.is_poe2() {
        answer["supportAttributeCost"] = 5.into();
    }
    Ok(answer)
}

fn list_valid_supports(read: &Read) -> Result<Value> {
    let on = |name: &str| read.params.get(name).and_then(Value::as_bool) == Some(true);
    let build = read.settled();
    let place = read.group_place(&build)?;
    let group = &build.active_skill_set_ref().ok_or_else(|| super::wrong("the build has no skill set"))?.groups[place];
    let Some(skill) = read.picker(&build)?.skill else { return Ok(json!({ "supports": [] })) };
    let imbued = on("imbued");
    if imbued && read.is_poe2() {
        return Err(super::wrong("imbued supports are a PoE1 mechanic"));
    }
    if imbued && on("sortByDps") {
        return Err(super::wrong("sort_by_dps scores socketed supports; try an imbued support with set_imbued_support and read its delta"));
    }
    let as_main = redux_core::Build { main_socket_group: place as u32 + 1, ..build.clone() };
    let ranking = if on("sortByDps") { Some(read.ranking(&as_main, place, "CombinedDPS")?) } else { None };
    let skills = read.engine.skills();
    let mercenary_supports = skills.effects.get(&skill.effect).map_or(&[][..], |own| &own.mercenary_supports);
    let shows_legacy = read.unread_attr("Skills", "showLegacyGems") == Some("true");
    let is_gem = read.is_poe2() || group.source.is_none() || skill.gem > 0;
    let mut held = Vec::new();
    for (at, gem) in group.gems.iter().filter(|gem| !gem.imbued).enumerate() {
        held.extend(read.socketed(group, at, gem)?.listed.map(|own| own.id.as_str()));
    }
    let mut rows = Vec::new();
    for gem in read.gem_book()?.gems.values().filter(|gem| gem.is_support && gem.is_mercenary == group.mercenary && (shows_legacy || !gem.is_legacy)) {
        let Some(own) = gem.effect(read) else { continue };
        let needed = gem.needed_level(read);
        if group.mercenary && !mercenary_supports.contains(&own.id) || imbued && !read.can_imbue(gem)? || needed.is_some_and(|needed| needed > build.level) {
            continue;
        }
        if (is_gem || !own.support_gems_only) && skill.accepts(read.game(), skills, own, imbued) {
            let mut row = json!({
                "gemId": gem.id,
                "name": gem.row.name,
                "tier": gem.row.tier.filter(|tier| *tier > 0),
                "req_level": needed,
                "attr": gem.attribute(),
                "socketed": held.contains(&gem.id.as_str()),
            });
            if let Some(gain) = ranking.as_ref().and_then(|own| own.gain(&gem.id)) {
                row["dps_delta"] = json!(gain);
            }
            rows.push(row);
        }
    }
    let gain = |row: &Value| row.get("dps_delta").and_then(Value::as_f64);
    rows.sort_by(|a, b| most_first(gain(a), gain(b)).then_with(|| a["name"].as_str().cmp(&b["name"].as_str())));
    if let Some(limit) = read.param_number("limit").filter(|limit| *limit > 0.0) {
        rows.truncate(limit as usize);
    }
    let mut answer = json!({ "supports": rows, "characterLevel": build.level, "requirements": read.requirement_summary(&build, &super::sidebar::Panel::new(read, &build)?)?, "dpsField": ranking.as_ref().map(|_| "CombinedDPS"), "baseDps": ranking.as_ref().map(|own| own.base) });
    if read.is_poe2() {
        answer["attributeCostPerSupport"] = 5.into();
    }
    Ok(answer)
}
