use std::sync::OnceLock;

use serde_json::{json, Map, Value};

use crate::game::Game;

static POE2_RAW: &str = include_str!("../../library/poe2/corpus-meta.json");
static POE1_RAW: &str = include_str!("../../library/poe1/corpus-meta.json");

static POE2_DATA: OnceLock<Value> = OnceLock::new();
static POE1_DATA: OnceLock<Value> = OnceLock::new();

fn data(game: Game) -> &'static Value {
    match game {
        Game::Poe2 => POE2_DATA.get_or_init(|| serde_json::from_str(POE2_RAW).expect("valid poe2 corpus-meta.json")),
        Game::Poe1 => POE1_DATA.get_or_init(|| serde_json::from_str(POE1_RAW).expect("valid poe1 corpus-meta.json")),
    }
}

fn find_key<'a>(map: &'a Map<String, Value>, query: &str) -> Result<(&'a str, &'a Value), Vec<String>> {
    let want = query.trim().to_ascii_lowercase();
    if let Some((k, v)) = map.iter().find(|(k, _)| k.to_ascii_lowercase() == want) {
        return Ok((k.as_str(), v));
    }
    let mut prefix: Vec<(&str, &Value)> = map.iter().filter(|(k, _)| k.to_ascii_lowercase().starts_with(&want)).map(|(k, v)| (k.as_str(), v)).collect();
    prefix.sort_by_key(|(k, _)| k.len());
    if let Some(hit) = prefix.first() {
        return Ok(*hit);
    }
    let mut contains: Vec<(&str, &Value)> = map.iter().filter(|(k, _)| k.to_ascii_lowercase().contains(&want)).map(|(k, v)| (k.as_str(), v)).collect();
    contains.sort_by_key(|(k, _)| k.len());
    if let Some(hit) = contains.first() {
        return Ok(*hit);
    }
    let tokens: Vec<&str> = want.split_whitespace().filter(|t| t.len() >= 3).collect();
    let mut fuzzy: Vec<String> = map
        .keys()
        .filter(|k| {
            let low = k.to_ascii_lowercase();
            tokens.iter().any(|t| low.contains(t))
        })
        .take(8)
        .cloned()
        .collect();
    if fuzzy.is_empty() {
        fuzzy = map.keys().take(10).cloned().collect();
    }
    Err(fuzzy)
}

fn filter_baselines(baselines: &Value, league_type: Option<&str>) -> Value {
    let Some(map) = baselines.as_object() else { return Value::Null };
    let mut out = Map::new();
    match league_type.map(|s| s.trim().to_ascii_uppercase()) {
        Some(lt) if matches!(lt.as_str(), "SC" | "HC" | "SSF") => {
            let prefix = format!("{lt}|");
            for (k, v) in map {
                if k.starts_with(&prefix) {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
        _ => {
            for (k, v) in map {
                if k.starts_with("all|") || k.ends_with("|90-94") || k.ends_with("|95-100") {
                    out.insert(k.clone(), v.clone());
                }
            }
        }
    }
    Value::Object(out)
}

pub(crate) fn query(game: Game, skill: Option<&str>, ascendancy: Option<&str>, unique: Option<&str>, league_type: Option<&str>) -> Result<Value, String> {
    let root = data(game);
    let meta = root.get("meta").cloned().unwrap_or(Value::Null);
    let skill = skill.map(str::trim).filter(|s| !s.is_empty());
    let ascendancy = ascendancy.map(str::trim).filter(|s| !s.is_empty());
    let unique = unique.map(str::trim).filter(|s| !s.is_empty());

    if skill.is_none() && ascendancy.is_none() && unique.is_none() {
        let top_skills: Vec<Value> = root["skills"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.iter())
            .take(15)
            .map(|(k, v)| json!([k, v.get("n").and_then(Value::as_u64).unwrap_or(0)]))
            .collect();
        let asc_list: Vec<Value> = root["ascendancies"]
            .as_object()
            .into_iter()
            .flat_map(|m| m.iter())
            .map(|(k, v)| json!([k, v.get("n").and_then(Value::as_u64).unwrap_or(0)]))
            .collect();
        return Ok(json!({
            "meta": meta,
            "baselines": filter_baselines(&root["baselines"], league_type),
            "progression": root.get("progression").cloned().unwrap_or(Value::Null),
            "topSkills": top_skills,
            "ascendancies": asc_list,
        }));
    }

    let mut out = Map::new();
    out.insert(
        "meta".into(),
        json!({
            "league": meta.get("league").cloned().unwrap_or(Value::Null),
            "latestSnapshot": meta.get("latestSnapshot").cloned().unwrap_or(Value::Null),
            "builds": meta.get("builds").cloned().unwrap_or(Value::Null),
            "note": meta.get("note").cloned().unwrap_or(Value::Null),
        }),
    );

    let matched_skill = match skill {
        Some(q) => {
            let map = root["skills"].as_object().ok_or_else(|| "corpus skills missing".to_string())?;
            match find_key(map, q) {
                Ok((k, v)) => Some((k, v)),
                Err(hints) => return Err(format!("no corpus data for skill {q:?}; try one of: {}", hints.join(", "))),
            }
        }
        None => None,
    };

    let matched_asc = match ascendancy {
        Some(q) => {
            let map = root["ascendancies"].as_object().ok_or_else(|| "corpus ascendancies missing".to_string())?;
            match find_key(map, q) {
                Ok((k, v)) => Some((k, v)),
                Err(hints) => return Err(format!("no corpus data for ascendancy {q:?}; try one of: {}", hints.join(", "))),
            }
        }
        None => None,
    };

    let matched_unique = match unique {
        Some(q) => {
            let map = root["uniques"].as_object().ok_or_else(|| "corpus uniques missing".to_string())?;
            match find_key(map, q) {
                Ok((k, v)) => Some((k, v)),
                Err(hints) => return Err(format!("no corpus data for unique {q:?}; try one of: {}", hints.join(", "))),
            }
        }
        None => None,
    };

    if let (Some((sk, sv)), Some((ak, av))) = (matched_skill, matched_asc) {
        let pair_key = format!("{sk} | {ak}");
        if let Some(pair) = root["pairs"].as_object().and_then(|m| m.get(&pair_key)) {
            out.insert("pair".into(), json!({ "skill": sk, "ascendancy": ak, "data": pair }));
        } else {
            out.insert("note".into(), json!(format!("fewer than 3 builds pair {sk} with {ak}; showing separate skill and ascendancy profiles")));
            out.insert("skill".into(), json!({ "name": sk, "data": sv }));
            out.insert("ascendancy".into(), json!({ "name": ak, "data": av }));
        }
    } else {
        if let Some((sk, sv)) = matched_skill {
            out.insert("skill".into(), json!({ "name": sk, "data": sv }));
        }
        if let Some((ak, av)) = matched_asc {
            out.insert("ascendancy".into(), json!({ "name": ak, "data": av }));
        }
    }

    if let Some((uk, uv)) = matched_unique {
        out.insert("unique".into(), json!({ "name": uk, "data": uv }));
    }

    if let Some(lt) = league_type {
        out.insert("baselines".into(), filter_baselines(&root["baselines"], Some(lt)));
    }

    Ok(Value::Object(out))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overview_loads_for_both_games() {
        for game in [Game::Poe2, Game::Poe1] {
            let v = query(game, None, None, None, None).unwrap();
            assert!(v["meta"]["builds"].as_u64().unwrap_or(0) > 100);
            assert!(v["topSkills"].as_array().unwrap().len() >= 10);
            assert!(v["ascendancies"].as_array().unwrap().len() >= 15);
            assert!(v["progression"].as_array().unwrap().len() >= 2);
        }
    }

    #[test]
    fn pair_and_entity_lookups_stay_compact() {
        let pair = query(Game::Poe2, Some("ice shot"), Some("deadeye"), None, None).unwrap();
        assert_eq!(pair["pair"]["skill"], "Ice Shot");
        assert_eq!(pair["pair"]["ascendancy"], "Deadeye");
        assert!(serde_json::to_string(&pair).unwrap().len() < 4000);

        let uniq = query(Game::Poe2, None, None, Some("headhunter"), None).unwrap();
        assert_eq!(uniq["unique"]["name"], "Headhunter");

        let poe1 = query(Game::Poe1, Some("earthshatter"), None, None, Some("HC")).unwrap();
        assert_eq!(poe1["skill"]["name"], "Earthshatter");
        assert!(poe1["baselines"].as_object().unwrap().keys().all(|k| k.starts_with("HC|")));
    }

    #[test]
    fn miss_returns_suggestions() {
        let err = query(Game::Poe2, Some("Nonexistent Skill XYZ"), None, None, None).unwrap_err();
        assert!(err.contains("try one of:"));
    }
}
