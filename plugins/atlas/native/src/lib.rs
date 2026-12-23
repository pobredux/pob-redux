use std::fs;
use std::path::PathBuf;
use std::time::UNIX_EPOCH;

use pobredux_plugin_api::{Dir, Game, Host, Plugin, ToolError, ToolOutput, ToolSpec};
use serde_json::{json, Map, Value};

pub struct Atlas;

pub static PLUGIN: Atlas = Atlas;

const MAX_FILE: usize = 256 * 1024;

const GUIDE: &str = "### Atlas planner (plugin)

Turn it on in Settings > Plugins; it then downloads the atlas tree for the open game and adds an Atlas sub-tab to Tools. It needs no build.

- Click a passive to take it and every passive on the way to it; click a taken passive to refund it and whatever only it connected.
- PoE1 plans have 150 points. PoE2 plans have no limit: the timeline slider shows the plan at any step, and milestones name steps.
- Passives with options (PoE1 choice notables, PoE2 keystones) get a picker in the side panel once taken.
- Optimize finds a shorter route that keeps notables, keystones, wormholes, end passives and locked passives. Shift+click locks or unlocks a passive; after a search, the lock icon locks every match in the plan.
- Plans save on their own. Share copies a code that starts with A1 (PoE1) or A2 (PoE2); Open code loads one.";

fn game_dir(game: Game) -> &'static str {
    match game {
        Game::Poe1 => "poe1",
        Game::Poe2 => "poe2",
    }
}

fn valid_id(id: &str) -> bool {
    (1..=40).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
}

fn plans_dir(host: &dyn Host) -> Result<PathBuf, String> {
    let dir = host.dir(Dir::Data)?.join("plans").join(game_dir(host.game()));
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    Ok(dir)
}

fn id_arg(args: &Value) -> Result<&str, String> {
    args.get("id").and_then(Value::as_str).filter(|id| valid_id(id)).ok_or_else(|| "a plan id is 1 to 40 lowercase letters, digits or dashes".to_string())
}

fn summaries(host: &dyn Host) -> Result<Vec<Value>, String> {
    let mut out = Vec::new();
    for entry in fs::read_dir(plans_dir(host)?).map_err(|e| e.to_string())?.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("json") {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()).filter(|s| valid_id(s)) else {
            continue;
        };
        let Some(file) = fs::read_to_string(&path).ok().and_then(|t| serde_json::from_str::<Value>(&t).ok()) else {
            continue;
        };
        let modified = entry
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
            .map_or(0, |d| u64::try_from(d.as_millis()).unwrap_or(u64::MAX));
        let plan = &file["plan"];
        out.push(json!({
            "id": id,
            "title": plan["title"].as_str().unwrap_or(""),
            "steps": plan["steps"].as_array().map_or(0, Vec::len),
            "milestones": plan["milestones"],
            "notes": plan["notes"].as_str().unwrap_or(""),
            "patch": file["patch"],
            "code": file["code"],
            "modified": modified,
        }));
    }
    out.sort_by_key(|p| std::cmp::Reverse(p["modified"].as_u64()));
    Ok(out)
}

fn save(host: &dyn Host, args: &Value) -> Result<Value, String> {
    let id = id_arg(args)?;
    let plan = args.get("plan").filter(|p| p.get("steps").is_some_and(Value::is_array)).ok_or("the plan has no steps list")?;
    let file = json!({
        "version": 1,
        "patch": args.get("patch").and_then(Value::as_str).unwrap_or(""),
        "code": args.get("code").and_then(Value::as_str).unwrap_or(""),
        "plan": plan,
    });
    let bytes = serde_json::to_vec_pretty(&file).map_err(|e| e.to_string())?;
    if bytes.len() > MAX_FILE {
        return Err("the plan is too large to save".into());
    }
    host.write_atomic(&plans_dir(host)?.join(format!("{id}.json")), &bytes)?;
    Ok(json!({ "id": id }))
}

impl Plugin for Atlas {
    fn id(&self) -> &'static str {
        "atlas"
    }

    fn command(&self, host: &dyn Host, name: &str, args: Value) -> Result<Value, String> {
        match name {
            "list" => Ok(Value::Array(summaries(host)?)),
            "load" => {
                let id = id_arg(&args)?;
                let text = fs::read_to_string(plans_dir(host)?.join(format!("{id}.json"))).map_err(|e| e.to_string())?;
                serde_json::from_str(&text).map_err(|e| e.to_string())
            }
            "save" => save(host, &args),
            "delete" => {
                let path = plans_dir(host)?.join(format!("{}.json", id_arg(&args)?));
                match fs::remove_file(path) {
                    Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e.to_string()),
                    _ => Ok(Value::Null),
                }
            }
            _ => Err(format!("atlas has no command {name}")),
        }
    }

    fn tools(&self, _game: Game) -> Vec<ToolSpec> {
        vec![ToolSpec {
            name: "atlas_plans",
            description: "Lists the atlas passive tree plans the user saved in the Atlas planner for the open game: title, number of passives, milestones, notes and share code, newest first.".into(),
            schema: json!({ "type": "object", "properties": {}, "additionalProperties": false }),
            read_only: true,
            idempotent: true,
            open_world: false,
            assistant: true,
        }]
    }

    fn call_tool(&self, host: &dyn Host, name: &str, _args: Map<String, Value>) -> Result<ToolOutput, ToolError> {
        if name != "atlas_plans" {
            return Err(ToolError::Failed(format!("atlas has no tool {name}")));
        }
        let plans = summaries(host).map_err(ToolError::Failed)?;
        Ok(ToolOutput { value: json!({ "plans": plans }), changed: false })
    }

    fn guide(&self, _game: Game) -> Option<&'static str> {
        Some(GUIDE)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    struct TestHost(PathBuf);

    impl Host for TestHost {
        fn game(&self) -> Game {
            Game::Poe2
        }
        fn engine(&self, _: &str, _: Value) -> Result<Value, String> {
            Err("no engine".into())
        }
        fn dir(&self, _: Dir) -> Result<PathBuf, String> {
            Ok(self.0.clone())
        }
        fn download(&self, _: &str, _: &Path, _: u64, _: &str) -> Result<(), String> {
            Err("offline".into())
        }
        fn fetch(&self, _: &str, _: u64) -> Result<Vec<u8>, String> {
            Err("offline".into())
        }
        fn write_atomic(&self, path: &Path, bytes: &[u8]) -> Result<(), String> {
            fs::write(path, bytes).map_err(|e| e.to_string())
        }
        fn emit(&self, _: &str, _: Value) {}
    }

    #[test]
    fn plans_round_trip() {
        let root = std::env::temp_dir().join(format!("pobredux-atlas-test-{}", std::process::id()));
        let host = TestHost(root.clone());
        let plan = json!({ "steps": [1, 2, 3], "choices": {}, "milestones": [{ "at": 2, "label": "Maps" }], "title": "Rush", "notes": "" });
        PLUGIN.command(&host, "save", json!({ "id": "p1", "patch": "0.5", "code": "A2xyz", "plan": plan })).unwrap();
        let list = PLUGIN.command(&host, "list", Value::Null).unwrap();
        assert_eq!(list[0]["id"], "p1");
        assert_eq!(list[0]["steps"], 3);
        assert_eq!(PLUGIN.command(&host, "load", json!({ "id": "p1" })).unwrap()["plan"], plan);
        assert!(PLUGIN.command(&host, "load", json!({ "id": "../p1" })).is_err());
        PLUGIN.command(&host, "delete", json!({ "id": "p1" })).unwrap();
        assert_eq!(PLUGIN.command(&host, "list", Value::Null).unwrap(), json!([]));
        let _ = fs::remove_dir_all(root);
    }
}
