use std::path::Path;
use std::sync::Mutex;
use std::time::Instant;

use redux_calc::{calculate, CalcOutput, CalcedBase, SkillInput};
use redux_core::{
    parse_build_xml, share_code, write_build_xml, BackendMode, Build, EngineBackend, Error, Game,
    PassiveSpec, PassiveTree, Result,
};
use redux_data::{ClassDef, GameDataPack};
use redux_mods::{ModParser, NoopBreakdown, RecordingBreakdown, StatInterner};
use redux_opt::{plan_points, run_sanity_check, scan_node_power, PowerStat};
use serde_json::{json, Value};

struct EngineState {
    build: Build,
    base: Option<CalcedBase>,
    output: Option<CalcOutput>,
}

pub struct ReduxEngine {
    game: Game,
    tree: PassiveTree,
    classes: Vec<ClassDef>,
    interner: StatInterner,
    parser: ModParser,
    state: Mutex<EngineState>,
    started: Instant,
    pub boot_ms: u128,
}

impl ReduxEngine {
    pub fn boot_from_tree_json(game: Game, tree_json_path: &Path) -> Result<Self> {
        let t0 = Instant::now();
        let tree = PassiveTree::from_json_file(tree_json_path)?;
        let mut pack = GameDataPack::empty(game);
        let _ = redux_data::compiler::compile_tree_into_pack(&mut pack, "local", tree_json_path);
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);
        let build = default_build(game, &tree);
        let boot_ms = t0.elapsed().as_millis();
        Ok(Self {
            game,
            tree,
            classes: pack.classes,
            interner,
            parser,
            state: Mutex::new(EngineState {
                build,
                base: None,
                output: None,
            }),
            started: t0,
            boot_ms,
        })
    }

    pub fn boot_from_pack(pack: GameDataPack) -> Result<Self> {
        let t0 = Instant::now();
        let tree_json = pack_nodes_to_tree_json(&pack);
        let tree = PassiveTree::from_json_str(&tree_json)?;
        let mut interner = StatInterner::new();
        let parser = ModParser::new(&mut interner);
        let build = default_build(pack.game, &tree);
        let boot_ms = t0.elapsed().as_millis();
        Ok(Self {
            game: pack.game,
            tree,
            classes: pack.classes,
            interner,
            parser,
            state: Mutex::new(EngineState {
                build,
                base: None,
                output: None,
            }),
            started: t0,
            boot_ms,
        })
    }

    pub fn tree(&self) -> &PassiveTree {
        &self.tree
    }

    pub fn parser(&self) -> &ModParser {
        &self.parser
    }

    fn base_attrs_for(&self, build: &Build) -> (u32, u32, u32) {
        if let Some(cls) = self
            .classes
            .iter()
            .find(|c| c.name.eq_ignore_ascii_case(&build.class_name))
        {
            return (cls.base_str, cls.base_dex, cls.base_int);
        }
        if let Some(spec) = build.active_spec_ref() {
            if let Some(cls) = self.classes.iter().find(|c| c.index == spec.class_id) {
                return (cls.base_str, cls.base_dex, cls.base_int);
            }
        }
        (20, 20, 20)
    }

    fn ensure_calced<'a>(&self, st: &'a mut EngineState) -> (&'a CalcedBase, &'a CalcOutput) {
        if st.base.is_none() || st.output.is_none() {
            let attrs = self.base_attrs_for(&st.build);
            let base = CalcedBase::compile(
                &st.build,
                Some(&self.tree),
                &self.parser,
                self.interner.len(),
                attrs,
                SkillInput::default(),
            );
            let out = calculate(&base, &[], &mut NoopBreakdown);
            st.base = Some(base);
            st.output = Some(out);
        }
        (
            st.base.as_ref().expect("compiled base"),
            st.output.as_ref().expect("calculated output"),
        )
    }

    pub fn load_xml(&self, xml: &str) -> Result<CalcOutput> {
        let build = parse_build_xml(xml)?;
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        st.build = build;
        st.base = None;
        st.output = None;
        let (_, out) = self.ensure_calced(&mut st);
        Ok(out.clone())
    }

    pub fn current_output(&self) -> Result<CalcOutput> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        let (_, out) = self.ensure_calced(&mut st);
        Ok(out.clone())
    }

    pub fn current_base(&self) -> Result<CalcedBase> {
        let mut st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        let (base, _) = self.ensure_calced(&mut st);
        Ok(base.clone())
    }

    pub fn current_build(&self) -> Result<Build> {
        let st = self
            .state
            .lock()
            .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
        Ok(st.build.clone())
    }
}

fn default_build(game: Game, tree: &PassiveTree) -> Build {
    let mut b = Build::empty(game);
    b.level = 1;
    let start_id = tree
        .class_start(0)
        .or_else(|| tree.class_start(1))
        .or_else(|| tree.class_start(2))
        .map(|idx| tree.node(idx).id);
    let mut spec = PassiveSpec::default();
    if let Some(id) = start_id {
        spec.allocated.insert(id);
    }
    b.specs.push(spec);
    b
}

fn pack_nodes_to_tree_json(pack: &GameDataPack) -> String {
    let mut nodes_map = serde_json::Map::with_capacity(pack.tree_nodes.len());
    for n in &pack.tree_nodes {
        let conns: Vec<Value> = n.neighbors.iter().map(|&id| json!({ "id": id })).collect();
        let mut obj = serde_json::Map::new();
        obj.insert("skill".into(), json!(n.id));
        obj.insert("name".into(), json!(n.name));
        obj.insert("stats".into(), json!(n.stats));
        obj.insert("connections".into(), Value::Array(conns));
        if let Some(sid) = &n.string_id {
            obj.insert("stringId".into(), json!(sid));
        }
        if let Some(asc) = &n.ascendancy {
            obj.insert("ascendancyName".into(), json!(asc));
        }
        if let Some(cs) = n.class_start_index {
            obj.insert("classStartIndex".into(), json!(cs));
        }
        match n.kind {
            1 => {
                obj.insert("isNotable".into(), json!(true));
            }
            2 => {
                obj.insert("isKeystone".into(), json!(true));
            }
            3 => {
                obj.insert("isJewelSocket".into(), json!(true));
            }
            4 => {
                obj.insert("isMastery".into(), json!(true));
            }
            6 => {
                obj.insert("isAscendancyStart".into(), json!(true));
            }
            7 => {
                obj.insert("isOnlyImage".into(), json!(true));
            }
            _ => {}
        }
        nodes_map.insert(n.id.to_string(), Value::Object(obj));
    }
    let classes: Vec<Value> = pack
        .classes
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "integerId": c.index,
                "base_str": c.base_str,
                "base_dex": c.base_dex,
                "base_int": c.base_int,
            })
        })
        .collect();
    json!({ "nodes": nodes_map, "classes": classes }).to_string()
}

fn parse_power_stat(name: Option<&str>) -> PowerStat {
    match name.unwrap_or("CombinedDPS") {
        "Life" => PowerStat::Life,
        "EnergyShield" => PowerStat::EnergyShield,
        "Mana" => PowerStat::Mana,
        "Armour" => PowerStat::Armour,
        "Evasion" => PowerStat::Evasion,
        "TotalEHP" => PowerStat::TotalEhp,
        _ => PowerStat::CombinedDps,
    }
}

const NATIVE_METHODS: &[&str] = &[
    "export_build_code",
    "get_breakdown",
    "get_build",
    "get_notes",
    "get_stats",
    "get_tree_state",
    "load_build_code",
    "load_build_xml",
    "ping",
    "plan_points",
    "sanity_check",
    "save_build_xml",
    "set_notes",
    "tree_alloc",
    "tree_dealloc",
    "tree_power",
];

impl EngineBackend for ReduxEngine {
    fn game(&self) -> Game {
        self.game
    }

    fn mode(&self) -> BackendMode {
        BackendMode::Native
    }

    fn uptime_ms(&self) -> u128 {
        self.started.elapsed().as_millis()
    }

    fn method_names(&self) -> Result<Vec<String>> {
        Ok(NATIVE_METHODS.iter().map(|s| (*s).to_string()).collect())
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value> {
        match method {
            "ping" => Ok(json!({
                "ok": true,
                "backend": "redux-native",
                "game": self.game.id(),
                "bootMs": self.boot_ms,
                "uptimeMs": self.uptime_ms(),
            })),
            "load_build_xml" => {
                let xml = params
                    .get("xml")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::InvalidData("missing xml param".into()))?;
                let out = self.load_xml(xml)?;
                Ok(serde_json::to_value(out)?)
            }
            "save_build_xml" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let xml = write_build_xml(&st.build)?;
                Ok(json!({ "xml": xml }))
            }
            "load_build_code" => {
                let code = params
                    .get("code")
                    .and_then(Value::as_str)
                    .ok_or_else(|| Error::InvalidData("missing code param".into()))?;
                let xml = share_code::decode(code)?;
                let out = self.load_xml(&xml)?;
                Ok(serde_json::to_value(out)?)
            }
            "export_build_code" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let xml = write_build_xml(&st.build)?;
                let code = share_code::encode(&xml)?;
                Ok(json!({ "code": code }))
            }
            "get_build" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                Ok(json!({
                    "game": st.build.game.id(),
                    "level": st.build.level,
                    "className": st.build.class_name,
                    "ascendClassName": st.build.ascend_class_name,
                    "mainSocketGroup": st.build.main_socket_group,
                    "activeSpec": st.build.active_spec,
                }))
            }
            "get_stats" => {
                let out = self.current_output()?;
                Ok(serde_json::to_value(out)?)
            }
            "get_breakdown" => {
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let (base, _) = self.ensure_calced(&mut st);
                let mut sink = RecordingBreakdown::default();
                let out = calculate(base, &[], &mut sink);
                let rows: Vec<Value> = sink
                    .entries
                    .into_iter()
                    .map(|e| {
                        json!({
                            "stat": self.interner.name(e.stat).unwrap_or("?"),
                            "type": format!("{:?}", e.ty),
                            "value": e.effective_value,
                            "sourceId": e.source_id,
                        })
                    })
                    .collect();
                Ok(json!({ "output": out, "entries": rows }))
            }
            "get_tree_state" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let mut nodes: Vec<u32> = st
                    .build
                    .active_spec_ref()
                    .map(|s| s.allocated.iter().copied().collect())
                    .unwrap_or_default();
                nodes.sort_unstable();
                Ok(json!({
                    "activeSpec": st.build.active_spec,
                    "allocated": nodes,
                    "treeNodes": self.tree.len(),
                }))
            }
            "tree_alloc" => {
                let id = params
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Error::InvalidData("missing node id".into()))? as u32;
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let idx = st.build.active_spec.saturating_sub(1);
                let added = st
                    .build
                    .specs
                    .get_mut(idx)
                    .and_then(|s| s.allocate_path(&self.tree, id))
                    .unwrap_or_default();
                st.base = None;
                st.output = None;
                let (_, out) = self.ensure_calced(&mut st);
                Ok(json!({ "added": added, "stats": out }))
            }
            "tree_dealloc" => {
                let id = params
                    .get("id")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| Error::InvalidData("missing node id".into()))? as u32;
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let idx = st.build.active_spec.saturating_sub(1);
                let dropped = st
                    .build
                    .specs
                    .get_mut(idx)
                    .map(|s| s.deallocate_with_dependents(&self.tree, id))
                    .unwrap_or_default();
                st.base = None;
                st.output = None;
                let (_, out) = self.ensure_calced(&mut st);
                Ok(json!({ "removed": dropped, "stats": out }))
            }
            "tree_power" => {
                let stat = parse_power_stat(params.get("stat").and_then(Value::as_str));
                let max_depth = params.get("maxDepth").and_then(Value::as_u64).unwrap_or(10) as u32;
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let (base, _) = self.ensure_calced(&mut st);
                let base_owned = base.clone();
                let spec = st
                    .build
                    .active_spec_ref()
                    .cloned()
                    .unwrap_or_default();
                drop(st);
                let res = scan_node_power(&self.tree, &spec, &base_owned, &self.parser, stat, max_depth);
                Ok(serde_json::to_value(res)?)
            }
            "plan_points" => {
                let stat = parse_power_stat(params.get("stat").and_then(Value::as_str));
                let budget = params.get("budget").and_then(Value::as_u64).unwrap_or(10) as u32;
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let (base, _) = self.ensure_calced(&mut st);
                let base_owned = base.clone();
                let spec = st
                    .build
                    .active_spec_ref()
                    .cloned()
                    .unwrap_or_default();
                drop(st);
                let res = plan_points(&self.tree, &spec, &base_owned, &self.parser, stat, budget);
                Ok(serde_json::to_value(res)?)
            }
            "sanity_check" => {
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                let (base, out) = self.ensure_calced(&mut st);
                let report = run_sanity_check(out, base.skill.is_attack);
                Ok(serde_json::to_value(report)?)
            }
            "get_notes" => {
                let st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                Ok(json!({ "notes": st.build.notes }))
            }
            "set_notes" => {
                let notes = params
                    .get("notes")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let mut st = self
                    .state
                    .lock()
                    .map_err(|_| Error::Backend("engine state lock poisoned".into()))?;
                st.build.notes = notes;
                Ok(json!({ "ok": true }))
            }
            other => Err(Error::Backend(format!("unknown native method '{other}'"))),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boots_and_drives_native_backend_end_to_end_for_both_games() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let poe2_tree = root.join("trees/poe2/1_0/tree.json");
        if poe2_tree.is_file() {
            let eng = ReduxEngine::boot_from_tree_json(Game::Poe2, &poe2_tree).unwrap();
            assert_eq!(eng.mode(), BackendMode::Native);
            assert_eq!(eng.game(), Game::Poe2);
            let ping = eng.call("ping", &Value::Null).unwrap();
            assert_eq!(ping["backend"], "redux-native");
            let code = eng.call("export_build_code", &Value::Null).unwrap();
            let loaded = eng.call("load_build_code", &code).unwrap();
            assert!(loaded["life"].as_f64().unwrap() > 0.0);
            let sanity = eng.call("sanity_check", &Value::Null).unwrap();
            assert!(sanity["findings"].is_array());
            let power = eng
                .call("tree_power", &json!({ "stat": "CombinedDPS", "maxDepth": 8 }))
                .unwrap();
            assert!(power["evaluated_nodes"].as_u64().unwrap() > 10);
        }

        let poe1_tree = root.join("src-tauri/resources/pob1/TreeData/3_30/tree.json");
        if poe1_tree.is_file() {
            let eng = ReduxEngine::boot_from_tree_json(Game::Poe1, &poe1_tree).unwrap();
            assert_eq!(eng.game(), Game::Poe1);
            let stats = eng.call("get_stats", &Value::Null).unwrap();
            assert!(stats["life"].as_f64().unwrap() > 0.0);
            let bd = eng.call("get_breakdown", &Value::Null).unwrap();
            assert!(bd["entries"].is_array());
        }
    }
}
