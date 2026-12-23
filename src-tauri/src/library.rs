//! The game-knowledge library (`library/poe2/*.md` and `library/poe1/*.md`
//! at the repository root), compiled into the binary so the assistant can read a
//! topic on demand instead of carrying all of it in every prompt.

use crate::game::Game;

pub(crate) use pobredux_plugin_api::Topic;

macro_rules! topic {
    ($slug:literal, $covers:literal, $file:literal) => {
        Topic { slug: $slug, covers: $covers, text: include_str!(concat!("../../library/", $file)) }
    };
}

pub(crate) const TOPICS: &[Topic] = &[
    topic!("app", "Using this app: where each tab, setting and shortcut is", "app.md"),
    topic!("progression-and-points", "Levels, the passive point budget, quest rewards, spirit", "poe2/00-progression-and-points.md"),
    topic!("defences", "Armour, evasion, energy shield, block, resistances, the damage calculation order", "poe2/01-defences.md"),
    topic!("damage", "Damage types, conversion, crit, accuracy, penetration, skill speed, why PoB DPS differs from the in-game skill panel", "poe2/02-damage.md"),
    topic!("ailments", "Ignite, shock, freeze, chill, bleed, poison, stun, electrocute", "poe2/03-ailments.md"),
    topic!("skills-and-gems", "Gem tier to character level, support rules, meta gems, spirit costs", "poe2/04-skills-and-gems.md"),
    topic!("sustain-and-utility", "Leech, regeneration, recoup, flasks, charms, curses, marks", "poe2/05-sustain-and-utility.md"),
    topic!("tree-and-emotions", "Passive tree structure, attribute nodes, distilled emotion anoints", "poe2/06-tree-and-emotions.md"),
    topic!("advising-builds", "How to turn the library into a build recommendation; read first", "poe2/07-advising-builds.md"),
    topic!("keywords", "Short definitions: blind, exposure, withered, impale, rage, pin, primed, culling, corrupted blood, opening blow, decay, nightguard, darkness, stealth, valour, buffs, minions", "poe2/08-keywords.md"),
    topic!("buildcraft", "What 1.0 corpus builds do: progression, supports, buffs, keystones, uniques, SC/HC baselines", "poe2/09-buildcraft.md"),
    topic!("progression-curve", "Stage-by-stage targets: points, skills, supports, gear, uniques", "poe2/10-progression-curve.md"),
    topic!("gear-and-charms", "What goes in each gear slot, and why charms carry the unique budget", "poe2/11-gear-and-charms.md"),
    topic!("playstyle-and-buttons", "Button count as a design goal, automation via triggers, movement speed", "poe2/12-playstyle-and-buttons.md"),
    topic!("game-constants", "Hard numbers from PoB's engine: attribute bonuses, every cap, charges, thresholds", "poe2/13-game-constants.md"),
    topic!("keystones", "All 39 keystones with their downsides", "poe2/14-keystones.md"),
    topic!("runes-and-augments", "Runes, soul cores, augment sockets", "poe2/15-runes-and-augments.md"),
    topic!("evaluating-changes", "Guard rails for judging a change: requirements are a maximum not a sum, flat vs increased vs more damage, the sheet vs the build, dead stats, granted skills, a checklist", "poe2/16-evaluating-changes.md"),
    topic!("crafting", "Improving one item: currency orbs, essences, omens, desecration, routes without trading, craft or buy", "poe2/17-crafting.md"),
    topic!("archetypes", "Defensive shells, Chaos Inoculation exceptions, keystone/unique/ascendancy interactions, PoB blind spots", "poe2/18-archetypes.md"),
    topic!("building-from-scratch", "Step-by-step guide to designing a new build from an empty character: stage, skill, ascendancy, defensive shell, gear, tree", "poe2/19-building-from-scratch.md"),
];

pub(crate) const TOPICS_POE1: &[Topic] = &[
    topic!("app", "Using this app: where each tab, setting and shortcut is", "app.md"),
    topic!("progression-and-points", "Levels, the passive point budget, quest rewards, the bandit choice, ascendancy points", "poe1/00-progression-and-points.md"),
    topic!("defences", "Life, energy shield, armour, evasion, block, spell suppression, resistances, the damage order", "poe1/01-defences.md"),
    topic!("damage", "Damage types, conversion, crit, accuracy, penetration and exposure, skill speed", "poe1/02-damage.md"),
    topic!("ailments", "Ignite, bleed, poison, shock, chill, freeze, scorch, brittle, sap, avoidance", "poe1/03-ailments.md"),
    topic!("skills-and-gems", "Sockets and links, gem levels and quality, awakened, transfigured and Vaal gems, reservation", "poe1/04-skills-and-gems.md"),
    topic!("sustain-and-utility", "Leech, regeneration, recoup, flasks, curses, marks, guard skills, warcries", "poe1/05-sustain-and-utility.md"),
    topic!("tree-and-masteries", "Passive tree structure, masteries, cluster and timeless jewels, anointments, bloodlines", "poe1/06-tree-and-masteries.md"),
    topic!("advising-builds", "How to turn the library into a build recommendation; read first", "poe1/07-advising-builds.md"),
    topic!("keywords", "Short definitions: blind, maim, hinder, intimidate, withered, impale, exposure, onslaught", "poe1/08-keywords.md"),
    topic!("buildcraft", "What the builds in our PoE1 corpus do: skills, links, keystones, reservation, defences", "poe1/09-buildcraft.md"),
    topic!("progression-curve", "Stage-by-stage targets from the campaign to the endgame", "poe1/10-progression-curve.md"),
    topic!("gear-and-flasks", "What goes in each gear slot, sockets and links by slot, influence, flasks", "poe1/11-gear-and-flasks.md"),
    topic!("playstyle-and-buttons", "Button count as a design goal, automation through triggers and auras, movement speed", "poe1/12-playstyle-and-buttons.md"),
    topic!("game-constants", "Hard numbers from PoB's engine: attribute bonuses, every cap, charges, thresholds", "poe1/13-game-constants.md"),
    topic!("keystones", "Every keystone with its downside", "poe1/14-keystones.md"),
    topic!("pantheon-and-bandits", "Pantheon gods and their souls, the bandit choice", "poe1/15-pantheon-and-bandits.md"),
    topic!("evaluating-changes", "Guard rails for judging a change: requirements are a maximum not a sum, flat vs increased vs more damage, the sheet vs the build, reservation, dead stats, a checklist", "poe1/16-evaluating-changes.md"),
    topic!("archetypes", "Defensive shells, keystone/unique/ascendancy/bloodline interactions, PoB blind spots", "poe1/17-archetypes.md"),
    topic!("building-from-scratch", "Step-by-step guide to designing a new build from an empty character: stage, skill, ascendancy, defensive shell, links, gear, tree", "poe1/18-building-from-scratch.md"),
];

pub(crate) fn topics(game: Game) -> Vec<&'static Topic> {
    let own = match game {
        Game::Poe1 => TOPICS_POE1,
        Game::Poe2 => TOPICS,
    };
    own.iter().chain(crate::plugins::topics(game)).collect()
}

pub(crate) fn find(game: Game, slug: &str) -> Option<&'static Topic> {
    let want = slug.trim().to_ascii_lowercase();
    let all = topics(game);
    all.iter()
        .copied()
        .find(|t| t.slug == want)
        .or_else(|| all.iter().copied().find(|t| t.slug.contains(&want) || t.covers.to_ascii_lowercase().contains(&want)))
}

/// The app guide gains a section for each plugin that is on.
pub(crate) fn text(game: Game, topic: &Topic) -> String {
    if topic.slug != "app" {
        return topic.text.to_string();
    }
    std::iter::once(topic.text).chain(crate::plugins::guides(game)).collect::<Vec<_>>().join("

")
}

/// One line per topic, for the tool description and the no-argument call.
pub(crate) fn index(game: Game) -> String {
    topics(game).iter().map(|t| format!("{}: {}", t.slug, t.covers)).collect::<Vec<_>>().join("; ")
}

pub(crate) fn slugs(game: Game) -> String {
    topics(game).iter().map(|t| t.slug).collect::<Vec<_>>().join(", ")
}

pub(crate) fn slugify_heading(heading: &str) -> String {
    let mut out = String::new();
    let mut last_dash = false;
    for ch in heading.trim().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
            last_dash = false;
        } else if !last_dash && !out.is_empty() {
            out.push('-');
            last_dash = true;
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Extract one markdown heading (`##` / `###`) section from a chapter, or return available headings on miss.
pub(crate) fn extract_section(text: &str, query: &str) -> Result<(String, String), Vec<String>> {
    let want_raw = query.trim().to_ascii_lowercase();
    let want_slug = slugify_heading(query);
    let lines: Vec<&str> = text.lines().collect();
    let mut headings: Vec<(usize, usize, String, String)> = Vec::new();
    for (idx, line) in lines.iter().enumerate() {
        let hashes = line.bytes().take_while(|&b| b == b'#').count();
        if (2..=4).contains(&hashes) && line.as_bytes().get(hashes) == Some(&b' ') {
            let title = line[hashes + 1..].trim().to_string();
            let slug = slugify_heading(&title);
            headings.push((idx, hashes, title, slug));
        }
    }
    let matched = headings
        .iter()
        .position(|(_, _, _, slug)| *slug == want_slug)
        .or_else(|| headings.iter().position(|(_, _, title, slug)| slug.contains(&want_slug) || title.to_ascii_lowercase().contains(&want_raw)));
    match matched {
        Some(pos) => {
            let (start, level, ref title, _) = headings[pos];
            let end = headings[pos + 1..]
                .iter()
                .find(|(_, lvl, _, _)| *lvl <= level)
                .map(|(idx, _, _, _)| *idx)
                .unwrap_or(lines.len());
            let body = lines[start..end].join("\n").trim_end().to_string();
            Ok((title.clone(), body))
        }
        None => Err(headings.into_iter().map(|(_, _, title, slug)| format!("{slug} ({title})")).collect()),
    }
}

#[cfg(test)]
mod tests {
    use super::{extract_section, TOPICS, TOPICS_POE1};

    #[test]
    fn poe1_topics_state_their_version_and_sources() {
        for t in TOPICS_POE1.iter().filter(|t| t.slug != "app") {
            assert!(t.text.starts_with("# "), "{} has no title", t.slug);
            assert!(
                t.text.contains("Written against 3.29") || t.text.contains("Written against 3.30"),
                "{} does not say which patch it was written against",
                t.slug
            );
            assert!(t.text.contains("## Sources"), "{} has no Sources section", t.slug);
        }
    }

    #[test]
    fn poe2_new_topics_have_structure_and_sections_extract() {
        for slug in ["archetypes", "building-from-scratch", "keystones"] {
            let topic = TOPICS.iter().find(|t| t.slug == slug).expect("poe2 topic exists");
            assert!(topic.text.starts_with("# "));
            assert!(topic.text.contains("## Sources"));
        }
        let arch = TOPICS.iter().find(|t| t.slug == "archetypes").unwrap();
        let (title, body) = extract_section(arch.text, "chaos-inoculation").expect("CI section found");
        assert!(title.to_ascii_lowercase().contains("chaos inoculation"));
        assert!(body.contains("Ghostwrithe"));
        for list in [TOPICS, TOPICS_POE1] {
            let bfs = list.iter().find(|t| t.slug == "building-from-scratch").unwrap();
            let (_, uniq) = extract_section(bfs.text, "building-around-a-unique").expect("unique section found");
            assert!(uniq.contains("search_item_db") && uniq.contains("notCounted"));
        }
        assert!(extract_section(arch.text, "no-such-heading-xyz").is_err());
    }
}
