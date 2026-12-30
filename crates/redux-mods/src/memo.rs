use std::cell::RefCell;
use std::sync::atomic::{AtomicU64, Ordering};

use rustc_hash::FxHashMap;
use smallvec::SmallVec;

use crate::id::StatId;
use crate::parser::ParseResult;

const MOST_LINES: usize = 20_000;

/// What a finished parser answered before on this thread, so that threads never wait for each other.
#[derive(Default)]
struct Known {
    parser: u64,
    stats: FxHashMap<Box<str>, SmallVec<[StatId; 3]>>,
    lines: FxHashMap<Box<str>, ParseResult>,
}

thread_local! {
    static KNOWN: RefCell<Known> = RefCell::default();
}

/// Names a parser that no longer changes. Zero stands for one that still does, whose answers are not kept.
pub(crate) fn next_parser() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

fn known<T>(parser: u64, read: impl FnOnce(&mut Known) -> T) -> T {
    KNOWN.with_borrow_mut(|known| {
        if known.parser != parser {
            *known = Known { parser, ..Known::default() };
        }
        read(known)
    })
}

pub(crate) fn stats(parser: u64, name: &str, resolve: impl FnOnce() -> SmallVec<[StatId; 3]>) -> SmallVec<[StatId; 3]> {
    if let Some(stats) = known(parser, |known| known.stats.get(name).cloned()) {
        return stats;
    }
    let stats = resolve();
    known(parser, |known| known.stats.insert(name.into(), stats.clone()));
    stats
}

pub(crate) fn line(parser: u64, raw: &str, source_id: u32, parse: impl FnOnce() -> ParseResult) -> ParseResult {
    if let Some(mut parsed) = known(parser, |known| known.lines.get(raw).cloned()) {
        parsed.mods.iter_mut().for_each(|m| m.source_id = source_id);
        return parsed;
    }
    let parsed = parse();
    if parsed.mods.iter().all(|m| m.source_id == source_id) {
        known(parser, |known| {
            if known.lines.len() >= MOST_LINES {
                known.lines.clear();
            }
            known.lines.insert(raw.into(), parsed.clone());
        });
    }
    parsed
}

#[cfg(test)]
mod tests {
    use crate::{ModParser, StatInterner};

    #[test]
    fn a_finished_parser_answers_as_an_unfinished_one() {
        let mut interner = StatInterner::new();
        let mut parser = ModParser::new(&mut interner);
        parser.ensure_cond("SkillName:arc");
        parser.ensure_cond("SkillName:arctic armour");
        let line = "+12% to Fire Resistance";
        let fresh = parser.parse_line(line, 3);
        let life = parser.resolve_pob_stat("Life", None);
        let named = |parser: &ModParser| {
            let mut found: Vec<_> = parser.conditions_starting_with("SkillName:arc").map(|(rest, id)| (rest.to_string(), id)).collect();
            found.sort_unstable();
            found
        };
        let conds = named(&parser);
        parser.finish();
        for source in [3, 7] {
            let known = parser.parse_line(line, source);
            assert_eq!(known.mods.len(), fresh.mods.len());
            assert!(known.mods.iter().all(|m| m.source_id == source));
        }
        assert_eq!(parser.resolve_pob_stat("Life", None), life);
        assert_eq!(parser.resolve_pob_stat("Life", None), life);
        assert_eq!(named(&parser), conds);
        assert_eq!(conds.len(), 2);
    }
}
