use redux_core::Game;

use crate::lua_literal::{LuaLiteral, LuaTable};

const SOURCE: &str = include_str!("../../pob-engine/lua/bosses.lua");

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Boss {
    pub id: String,
    pub name: String,
    pub area: String,
    pub act: u32,
    pub level: u32,
    pub pinnacle: bool,
    pub content: Option<String>,
    pub armour: f64,
    pub evasion: f64,
    pub fire: f64,
    pub cold: f64,
    pub lightning: f64,
    pub chaos: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct BossLibrary {
    pub version: Option<String>,
    pub bosses: Vec<Boss>,
    /// The resistance penalty from an area level on.
    pub penalties: Vec<(u32, f64)>,
}

fn boss(row: &LuaTable) -> Option<Boss> {
    let text = |name: &str| row.text(name).map(str::to_string);
    let number = |name: &str| row.number(name).unwrap_or(0.0);
    Some(Boss {
        id: text("id")?,
        name: text("name")?,
        area: text("area").unwrap_or_default(),
        act: number("act") as u32,
        level: number("level") as u32,
        pinnacle: row.is_true("pinnacle"),
        content: text("content"),
        armour: number("armour"),
        evasion: number("evasion"),
        fire: number("fire"),
        cold: number("cold"),
        lightning: number("lightning"),
        chaos: number("chaos"),
    })
}

/// The bosses of a game, from the list that `scripts/bosses.ts` makes from the game's own tables.
pub fn bosses(game: Game) -> BossLibrary {
    let Some(own) = LuaLiteral::table_after(SOURCE, if game == Game::Poe2 { "poe2 = " } else { "poe1 = " }) else { return BossLibrary::default() };
    let rows = own.table("bosses").map_or(&[][..], |table| &table.list);
    let list = rows.iter().filter_map(LuaLiteral::as_table).filter_map(boss).collect();
    let steps = own.table("penalties").map_or(&[][..], |table| &table.list);
    let penalties = steps.iter().filter_map(|step| match step.as_table()?.list[..] {
        [LuaLiteral::Number(level), LuaLiteral::Number(penalty)] => Some((level as u32, penalty)),
        _ => None,
    });
    BossLibrary { version: own.text("version").map(str::to_string), bosses: list, penalties: penalties.collect() }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn poe2_has_bosses_and_poe1_has_no_list() {
        let own = bosses(Game::Poe2);
        assert!(own.version.is_some() && own.bosses.len() > 50);
        assert!(own.bosses.iter().all(|boss| boss.level > 0 && !boss.id.is_empty()));
        assert_eq!(own.penalties.last(), Some(&(65, -60.0)));
        assert_eq!(bosses(Game::Poe1), BossLibrary::default());
    }
}
