//! What the build holds beside the character: party buffs, summoned monsters and ignored findings.

use redux_core::{share_code, Build, Game, Result};
use serde_json::Value;

use super::{failed, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[
    ("set_party_text", |s, p| {
        let name = KINDS.iter().find(|(kind, _)| Some(*kind) == p["kind"].as_str()).map(|(_, name)| *name);
        let name = name.ok_or_else(|| failed(format!("unknown party kind {}", p["kind"].as_str().unwrap_or("nil"))))?;
        let text = p["text"].as_str().unwrap_or_default().to_string();
        s.party_edit(|build| set_text(build, name, text))
    }),
    ("party_clear", |s, _| s.party_edit(empty)),
    ("party_disable", |s, _| {
        s.party_is_off = true;
        s.hand_over()?;
        s.revision += 1;
        s.answer("get_party")
    }),
    ("party_set_export", |s, p| {
        s.exports_buffs = p["enabled"] == true;
        s.answer("get_party")
    }),
    ("party_rebuild", |s, _| s.party_edit(|_| {})),
    ("party_import", party_import),
    ("set_minion_library", set_minion_library),
    ("ignore_finding", |s, p| {
        let severity = p["severity"].as_str().filter(|own| ["high", "medium", "low"].contains(own));
        let severity = severity.ok_or_else(|| failed("severity must be high, medium or low"))?.to_string();
        s.judge_finding(p, Some(severity))
    }),
    ("restore_finding", |s, p| s.judge_finding(p, None)),
];

const KINDS: [(&str, &str); 7] = [
    ("partyMemberStats", "PartyMemberStats"),
    ("auras", "Aura"),
    ("curses", "Curse"),
    ("warcries", "Warcry Skills"),
    ("links", "Link Skills"),
    ("enemyConditions", "EnemyConditions"),
    ("enemyMods", "EnemyMods"),
];

impl crate::reads::Party {
    pub fn of(build: &Build) -> Self {
        Self { texts: KINDS.iter().map(|(kind, name)| (*kind, text_of(build, name).trim().to_string())).collect(), ..Self::default() }
    }
}

const FINDINGS: &str = "<IgnoredFindings";
const ESCAPES: [(&str, &str); 5] = [("&lt;", "<"), ("&gt;", ">"), ("&quot;", "\""), ("&apos;", "'"), ("&amp;", "&")];

fn plain(text: &str) -> String {
    ESCAPES.iter().fold(text.to_string(), |text, (escaped, own)| text.replace(escaped, own))
}

fn escaped(text: &str) -> String {
    ESCAPES.iter().rev().fold(text.to_string(), |text, (escaped, own)| text.replace(own, escaped))
}

fn attribute(element: &str, name: &str) -> Option<String> {
    let head = element.split('>').next()?;
    Some(plain(head.split_once(&format!(" {name}=\""))?.1.split('"').next()?))
}

fn content(element: &str) -> String {
    let inside = element.split_once('>').and_then(|(_, rest)| rest.rsplit_once("</")).map_or("", |(inside, _)| inside);
    plain(inside)
}

fn is_import(xml: &str, name: &str) -> bool {
    xml.starts_with("<ImportedBuffs") && attribute(xml, "name").as_deref() == Some(name)
}

pub(super) fn empty(build: &mut Build) {
    KINDS.iter().for_each(|(_, name)| set_text(build, name, String::new()));
}

fn text_of(build: &Build, name: &str) -> String {
    if name == "Aura" {
        return build.party_auras.clone();
    }
    let saved = build.unread.get("Party").and_then(|own| own.xml.iter().find(|xml| is_import(xml, name)));
    saved.map(|xml| content(xml)).unwrap_or_default()
}

fn set_text(build: &mut Build, name: &str, text: String) {
    if name == "Aura" {
        build.party_auras = text;
        return;
    }
    let own = build.unread.entry("Party".into()).or_default();
    own.xml.retain(|xml| !is_import(xml, name));
    if !text.is_empty() {
        own.xml.push(format!("<ImportedBuffs name=\"{name}\">{}</ImportedBuffs>", escaped(&text)));
    }
}

const LIMIT_HEAD: &str = "--- Curse Limit ---\n";

fn without_limit(text: &str) -> Option<(u32, &str)> {
    let rest = text.strip_prefix(LIMIT_HEAD)?;
    let end = rest.find(|c: char| !c.is_ascii_digit()).unwrap_or(rest.len());
    let after = &rest[end..];
    Some((rest[..end].parse().unwrap_or(0), after.strip_prefix('\n').unwrap_or(after)))
}

/// Adds the text of one more player. Of two curse limits the higher one counts.
fn joined(own: &str, more: &str) -> String {
    if own.is_empty() {
        return more.to_string();
    }
    match without_limit(own).zip(without_limit(more)) {
        Some(((mine, own), (theirs, more))) => format!("{LIMIT_HEAD}{}\n{own}\n{more}", mine.max(theirs)),
        None => format!("{own}\n{more}"),
    }
}

fn party_import(session: &mut Session, params: &Value) -> Result<Value> {
    let xml = match (params["xml"].as_str(), params["code"].as_str()) {
        (Some(xml), _) => xml.to_string(),
        (None, Some(code)) => share_code::decode(code).map_err(|_| failed("could not decode the build code"))?,
        _ => return Err(failed("params.code or params.xml is required")),
    };
    let other = redux_core::parse_build_xml(&xml).map_err(|e| failed(format!("could not parse build XML: {e}")))?;
    if other.game != session.game() {
        let root = if session.game() == Game::Poe2 { "PathOfBuilding2" } else { "PathOfBuilding" };
        return Err(failed(format!("'{root}' root element missing")));
    }
    let only = params["only"].as_str().filter(|only| !matches!(*only, "" | "all"));
    let wanted = |name: &str| only.is_none_or(|only| CONTROLS.iter().any(|(own, control)| *own == name && *control == only));
    let exports = other.unread.get("Party").map_or(&[][..], |own| &own.xml);
    let named = |xml: &String| KINDS.iter().map(|(_, name)| *name).find(|name| attribute(xml, "name").as_deref() == Some(name));
    let found: Vec<(&str, String)> = exports.iter().filter(|xml| xml.starts_with("<ExportedBuffs")).filter_map(|xml| Some((named(xml)?, content(xml)))).filter(|(name, _)| wanted(name)).collect();
    if found.is_empty() {
        return Err(failed("that build has no exported support buffs (export it with \"Export support\" enabled)"));
    }
    let append = params["append"] == true;
    session.party_edit(|build| {
        if !append {
            empty(build);
        }
        for (name, text) in found {
            let text = if append { joined(&text_of(build, name), &text) } else { text };
            set_text(build, name, text);
        }
    })
}

/// The names that `only` uses.
const CONTROLS: [(&str, &str); 7] = [
    ("PartyMemberStats", "editPartyMemberStats"),
    ("Aura", "editAuras"),
    ("Curse", "editCurses"),
    ("Warcry Skills", "editWarcries"),
    ("Link Skills", "editLinks"),
    ("EnemyConditions", "enemyCond"),
    ("EnemyMods", "enemyMods"),
];

fn set_minion_library(session: &mut Session, params: &Value) -> Result<Value> {
    let ids = params["ids"].as_array().ok_or_else(|| failed("params.ids is required"))?;
    let beasts = params["kind"] == "beast";
    if beasts && session.game() == Game::Poe1 {
        return Err(failed("this game has no beast library"));
    }
    let mut library: Vec<String> = Vec::new();
    for id in ids.iter().filter_map(Value::as_str) {
        if session.engine.skills().minions.contains_key(id) && !library.iter().any(|own| own == id) {
            library.push(id.to_string());
        }
    }
    session.edit(|own| {
        *if beasts { &mut own.build.beasts } else { &mut own.build.spectres } = library;
        Ok(())
    })?;
    session.answer_with("minion_library", params)
}

impl Session {
    fn party_edit(&mut self, change: impl FnOnce(&mut Build)) -> Result<Value> {
        self.party_is_off = false;
        self.edit(|own| {
            change(&mut own.build);
            Ok(())
        })?;
        self.answer("get_party")
    }

    pub(super) fn party_texts(&self) -> crate::reads::Party {
        crate::reads::Party { is_off: self.party_is_off, exports_buffs: self.exports_buffs, ..crate::reads::Party::of(&self.build) }
    }

    fn judge_finding(&mut self, params: &Value, severity: Option<String>) -> Result<Value> {
        let id = params["id"].as_str().filter(|id| !id.is_empty()).ok_or_else(|| failed("finding id required"))?;
        self.note(|build| {
            let own = build.unread.entry(String::new()).or_default();
            let saved: Vec<&str> = own.xml.iter().filter(|xml| xml.starts_with(FINDINGS)).flat_map(|xml| xml.split("<Finding ").skip(1)).collect();
            let read = |element: &str| attribute(&format!(" {element}"), "id").zip(attribute(&format!(" {element}"), "severity"));
            let mut findings: std::collections::BTreeMap<String, String> = saved.into_iter().filter_map(read).collect();
            match severity {
                Some(severity) => drop(findings.insert(id.to_string(), severity)),
                None => drop(findings.remove(id)),
            }
            own.xml.retain(|xml| !xml.starts_with(FINDINGS));
            if !findings.is_empty() {
                let each: String = findings.iter().map(|(id, severity)| format!("<Finding id=\"{}\" severity=\"{severity}\"/>", escaped(id))).collect();
                own.xml.push(format!("{FINDINGS}>{each}</IgnoredFindings>"));
            }
        })?;
        self.findings_rev += 1;
        self.answer("sanity_check")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_second_player_adds_to_the_party_and_keeps_the_higher_curse_limit() {
        let mut build = Build::empty(Game::Poe2);
        set_text(&mut build, "Curse", format!("{LIMIT_HEAD}1\nDespair\n<b> & c"));
        assert_eq!(text_of(&build, "Curse"), format!("{LIMIT_HEAD}1\nDespair\n<b> & c"));
        assert_eq!(joined(&text_of(&build, "Curse"), &format!("{LIMIT_HEAD}3\nEnfeeble")), format!("{LIMIT_HEAD}3\nDespair\n<b> & c\nEnfeeble"));
        set_text(&mut build, "Curse", String::new());
        assert!(build.unread["Party"].xml.is_empty());
    }
}
