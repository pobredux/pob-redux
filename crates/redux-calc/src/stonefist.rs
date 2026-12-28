use std::borrow::Cow;

use redux_core::item::{parse_mod_line, resolve_mod_ranges};
use redux_core::{Build, Game, Item, ItemModLine, ItemRarity, PassiveTree};
use redux_data::{AffixLines, ItemBaseIndex};

const GRANT: &str = "gloves you equip have their base type transformed to fists of stone";

pub(crate) fn transform_gloves(build: &mut Cow<'_, Build>, tree: Option<&PassiveTree>, bases: Option<&ItemBaseIndex>) {
    let (Game::Poe2, Some(tree), Some(bases)) = (build.game, tree, bases) else {
        return;
    };
    let allocated = build.active_spec_ref().into_iter().flat_map(|spec| &spec.allocated);
    let granted = allocated
        .filter_map(|id| tree.node_by_id(*id))
        .any(|node| node.stats.iter().any(|line| line.to_ascii_lowercase().starts_with(GRANT)));
    if !granted {
        return;
    }
    let worn = build.active_item_set_ref().and_then(|set| set.slots.get("Gloves")).copied();
    let Some(item) = worn.and_then(|id| build.items.get(&id)) else {
        return;
    };
    let Some(fists) = as_fists(item, bases) else {
        return;
    };
    build.to_mut().items.insert(fists.id, fists);
}

fn as_fists(item: &Item, bases: &ItemBaseIndex) -> Option<Item> {
    let base = bases.for_item(item).filter(|base| base.item_class == "Gloves")?;
    if item.base_name.contains("Fists of Stone") {
        return None;
    }
    let runeforged = base.ward.unwrap_or(0.0) > 0.0;
    let mut fists = item.clone();
    fists.base_name = if runeforged { "Runeforged Fists of Stone" } else { "Fists of Stone" }.to_string();
    let base = bases.for_item(&fists)?;
    if !matches!(item.rarity, ItemRarity::Unique | ItemRarity::Relic) {
        let pool = bases.affix_tags.equipment_lines();
        fists.explicits = if item.crafted { from_affix_ids(item, pool) } else { from_wording(&item.explicits, pool) };
    }
    let implicits = base.implicits.iter().map(|line| parse_mod_line(line, true, None));
    fists.implicits.splice(0..0, implicits);
    Some(fists)
}

fn upgraded<'a>(pool: &'a AffixLines, id: &str) -> Option<&'a [String]> {
    let found = pool.get(&format!("HandWraps{id}"));
    found.or_else(|| pool.get(&format!("HandWraps{}", id.trim_end_matches('_')))).map(Vec::as_slice)
}

fn mid_roll(lines: &[String]) -> impl Iterator<Item = ItemModLine> + '_ {
    lines.iter().map(|line| parse_mod_line(line, false, Some(0.5)))
}

fn is_marked(line: &ItemModLine, mark: &str) -> bool {
    line.raw.contains(mark)
}

fn from_affix_ids(item: &Item, pool: &AffixLines) -> Vec<ItemModLine> {
    let affixes = item.raw.lines().filter_map(|line| {
        let line = line.trim();
        line.strip_prefix("Prefix:").or_else(|| line.strip_prefix("Suffix:"))
    });
    let mut out = Vec::new();
    for affix in affixes {
        let mut id = affix.trim();
        let mut range = 0.5;
        while let Some((mark, rest)) = id.strip_prefix('{').and_then(|open| open.split_once('}')) {
            if let Some(rolled) = mark.strip_prefix("range:") {
                range = rolled.parse().unwrap_or(range);
            }
            id = rest;
        }
        let Some(own) = pool.get(id) else { continue };
        let disabled = own.iter().all(|line| {
            let text = resolve_mod_ranges(line, range);
            item.explicits.iter().any(|worn| is_marked(worn, "{disabled}") && worn.text == text)
        });
        match upgraded(pool, id).filter(|_| !disabled) {
            Some(target) => out.extend(mid_roll(target)),
            None if disabled => {}
            None => out.extend(own.iter().map(|line| parse_mod_line(line, false, Some(range)))),
        }
    }
    out.extend(item.explicits.iter().filter(|line| is_marked(line, "{custom}")).cloned());
    out
}

struct Group<'a> {
    target: &'a [String],
    first: usize,
    ambiguous: bool,
}

fn from_wording(explicits: &[ItemModLine], pool: &AffixLines) -> Vec<ItemModLine> {
    let forms: Vec<Option<String>> = explicits
        .iter()
        .map(|line| {
            let kept = ["{desecrated}", "{disabled}", "{custom}"].iter().any(|mark| is_marked(line, mark));
            (!kept).then(|| form(&line.text))
        })
        .collect();
    let mut groups: Vec<Group> = Vec::new();
    let mut owner: Vec<Option<usize>> = vec![None; explicits.len()];
    for (id, lines) in pool.iter().filter(|(id, lines)| !id.starts_with("HandWraps") && !lines.is_empty()) {
        let Some(target) = upgraded(pool, id) else { continue };
        let Some(matched) = match_lines(explicits, &forms, lines) else { continue };
        let own = groups.len();
        groups.push(Group { target, first: matched.iter().copied().min().unwrap_or(0), ambiguous: false });
        for index in matched {
            match owner[index] {
                None => owner[index] = Some(own),
                Some(other) if !std::ptr::eq(groups[other].target, target) => {
                    groups[other].ambiguous = true;
                    groups[own].ambiguous = true;
                }
                Some(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    for (index, line) in explicits.iter().enumerate() {
        match owner[index].map(|own| &groups[own]).filter(|group| !group.ambiguous) {
            Some(group) if group.first == index => out.extend(mid_roll(group.target)),
            Some(_) => {}
            None => out.push(line.clone()),
        }
    }
    out
}

fn match_lines(explicits: &[ItemModLine], forms: &[Option<String>], lines: &[String]) -> Option<Vec<usize>> {
    let mut matched: Vec<usize> = Vec::new();
    for line in lines {
        let wanted = form(line);
        let found = (0..explicits.len()).find(|index| {
            !matched.contains(index)
                && forms[*index].as_ref() == Some(&wanted)
                && rolls_within(&explicits[*index].text, line)
        })?;
        matched.push(found);
    }
    Some(matched)
}

fn rolls_within(text: &str, line: &str) -> bool {
    let (rolled, low, high) =
        (numbers(text), numbers(&resolve_mod_ranges(line, 0.0)), numbers(&resolve_mod_ranges(line, 1.0)));
    rolled.len() == low.len()
        && low.len() == high.len()
        && rolled.iter().zip(low.iter().zip(&high)).all(|(value, (lo, hi))| *value >= lo.min(*hi) && *value <= lo.max(*hi))
}

fn numbers(text: &str) -> Vec<f64> {
    let digits = |c: char| c.is_ascii_digit() || c == '.';
    text.split(|c| !digits(c)).filter_map(|part| part.trim_matches('.').parse().ok()).collect()
}

fn form(text: &str) -> String {
    let flat = resolve_mod_ranges(text, 0.0);
    let mut out = String::with_capacity(flat.len());
    let mut in_number = false;
    for c in flat.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        let digit = c.is_ascii_digit() || in_number && c == '.';
        if digit && !in_number {
            out.push('#');
        } else if !digit {
            out.push(c.to_ascii_lowercase());
        }
        in_number = digit;
    }
    out
}
