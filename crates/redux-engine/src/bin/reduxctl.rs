#[path = "reduxctl/data.rs"]
mod data;
#[path = "reduxctl/item_models.rs"]
mod item_models;

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use rayon::prelude::*;
use redux_calc::{calculate, CalcedBase, SkillInput};
use redux_core::{parse_build_xml, EngineBackend, Game};
use redux_data::{compiler::compile_tree_into_pack, read_pack, write_pack, GameDataPack};
use redux_engine::ReduxEngine;
use redux_mods::{normalize_numbers, BreakdownSink, ModType, NoopBreakdown, StatId};
use rustc_hash::FxHashMap;
use serde_json::{json, Value};

#[global_allocator]
static GLOBAL: mimalloc::MiMalloc = mimalloc::MiMalloc;

#[derive(Parser)]
#[command(name = "reduxctl", about = "First-party zero-Lua Rust engine CLI, benchmarker, and parity checker")]
struct Cli {
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Pack {
        #[arg(long, default_value = "poe2")]
        game: String,
        #[arg(long)]
        tree: PathBuf,
        #[arg(long, default_value = "local")]
        tree_version: String,
        #[arg(long)]
        out: PathBuf,
    },
    Bench {
        #[arg(long, default_value = "poe2")]
        game: String,
        #[arg(long)]
        tree: PathBuf,
        #[arg(long)]
        build: Option<PathBuf>,
        #[arg(long, default_value_t = 1000)]
        iterations: u32,
    },
    Parity {
        #[arg(long, default_value = "poe2")]
        game: String,
        #[arg(long)]
        tree: PathBuf,
        #[arg(long)]
        bases: Option<PathBuf>,
        #[arg(long)]
        build: PathBuf,
        #[arg(long, default_value_t = false)]
        debug: bool,
    },
    ParityCorpus {
        #[arg(long, default_value = "poe2")]
        game: String,
        #[arg(long)]
        tree: PathBuf,
        #[arg(long)]
        bases: Option<PathBuf>,
        #[arg(long)]
        index: PathBuf,
        #[arg(long)]
        golden: PathBuf,
        #[arg(long, default_value_t = true, action = clap::ArgAction::Set)]
        core_only: bool,
        #[arg(long)]
        limit: Option<usize>,
        #[arg(long)]
        diagnose: Option<String>,
        #[arg(long)]
        dump: Option<PathBuf>,
    },
    /// Lists where the two item models read the items of the corpus builds differently.
    ItemModels {
        #[arg(long)]
        game: String,
        #[arg(long)]
        pob_root: PathBuf,
        #[arg(long)]
        index: PathBuf,
    },
    /// Writes every number the engine can name, per corpus build.
    Outputs {
        #[arg(long)]
        game: String,
        #[arg(long)]
        pob_root: PathBuf,
        #[arg(long)]
        index: PathBuf,
        #[arg(long)]
        out: PathBuf,
        #[arg(long)]
        core: bool,
        #[arg(long, value_delimiter = ',')]
        ids: Vec<String>,
        /// PoB modifier names whose own modifiers to list too.
        #[arg(long, value_delimiter = ',')]
        mods: Vec<String>,
    },
    /// Writes our own data files from a vendored PoB folder.
    DataWrite(data::Write),
    /// Writes the game files of a data folder again from a new export. Needs no PoB.
    DataRefresh(data::Refresh),
    /// Compares every number of the corpus builds between PoB's files and our own.
    DataCheck(data::Check),
    /// Starts an engine and reports how long it took.
    DataBoot(data::Boot),
}

#[derive(Default)]
struct QuerySink {
    query: usize,
    entries: Vec<(usize, StatId, ModType, f64, u32)>,
    minion: Option<Box<QuerySink>>,
}

impl BreakdownSink for QuerySink {
    fn begin(&mut self, _stat: StatId, _ty: ModType) {
        self.query += 1;
    }

    fn record(&mut self, stat: StatId, ty: ModType, effective_value: f64, source_id: u32) {
        self.entries.push((self.query, stat, ty, effective_value, source_id));
    }

    fn minion_sink(&mut self) -> Option<&mut Self> {
        Some(self.minion.get_or_insert_default())
    }
}

fn corpus_build(engine: &ReduxEngine, dir: &std::path::Path, stage: &Value) -> Result<redux_core::Build> {
    let xml = std::fs::read_to_string(dir.join(stage["xml"].as_str().context("stage without xml")?))?;
    let mut build = parse_build_xml(&xml)?;
    let fixed = stage["mainSkillFixed"] == true;
    let number = |key: &str| stage[key].as_u64().map(|v| v as u32);
    build.select_loadout(stage["loadout"].as_str(), number("level"), number("mainSocketGroup").filter(|_| fixed));
    if let Some(group) = stage["mainSkill"].as_str().filter(|_| fixed).and_then(|name| engine.group_with_skill(&build, name)) {
        build.main_socket_group = group;
    }
    Ok(build)
}

fn outputs_mods(engine: &ReduxEngine, name: &str) -> Vec<String> {
    engine.modifiers_named(name).unwrap_or_default()
}

fn write_outputs(game: Game, pob_root: &std::path::Path, index: &std::path::Path, out: &std::path::Path, core: bool, ids: &[String], mods: &[String]) -> Result<()> {
    let stages: Value = serde_json::from_str(&std::fs::read_to_string(index)?)?;
    let dir = index.parent().context("index without a folder")?;
    let wanted: Vec<&Value> = stages["stages"]
        .as_array()
        .context("missing stages")?
        .iter()
        .filter(|s| !core || s["core"] == true)
        .filter(|s| ids.is_empty() || ids.iter().any(|id| s["id"].as_str().is_some_and(|stage| stage.starts_with(id.as_str()))))
        .collect();
    let named = |actor: &redux_engine::ActorOutputs| -> Value {
        actor.iter().map(|(name, value)| (name, if value.is_finite() { json!(value) } else { json!(value.to_string()) })).collect()
    };
    let rows: Result<Vec<(String, Value)>> = wanted
        .par_iter()
        .map_init(
            || ReduxEngine::boot_from_pob_root(game, pob_root),
            |engine, stage| {
                let engine = engine.as_ref().map_err(|e| anyhow::anyhow!("{e}"))?;
                engine.set_build(corpus_build(engine, dir, stage)?)?;
                let outputs = engine.outputs()?;
                let stats = mods.iter().map(|name| (name.clone(), json!(outputs_mods(engine, name)))).collect::<serde_json::Map<_, _>>();
                let conds: serde_json::Map<_, _> = engine.parser().conditions_starting_with("").map(|(name, id)| (id.0.to_string(), json!(name))).collect();
                let names: Vec<&str> = if mods.is_empty() { Vec::new() } else { (0..).map_while(|id| Some(engine.stat_name(redux_mods::StatId(id))).filter(|name| !name.is_empty())).collect() };
                let row = json!({ "conditions": conds, "stats": names, "mods": stats, "player": named(&outputs.player), "minion": outputs.minion.as_ref().map(named) });
                Ok((stage["id"].as_str().unwrap_or_default().to_string(), row))
            },
        )
        .collect();
    let rows: serde_json::Map<String, Value> = rows?.into_iter().collect();
    std::fs::write(out, serde_json::to_string(&rows)?)?;
    println!("{} builds", rows.len());
    Ok(())
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Pack {
            game,
            tree,
            tree_version,
            out,
        } => {
            let game = Game::from_id(&game).context("game must be poe1 or poe2")?;
            let t0 = Instant::now();
            let mut pack = GameDataPack::empty(game);
            compile_tree_into_pack(&mut pack, &tree_version, &tree)?;
            write_pack(&out, &pack)?;
            let compile_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let t1 = Instant::now();
            let loaded = read_pack(&out)?;
            let load_ms = t1.elapsed().as_secs_f64() * 1000.0;
            let bytes = std::fs::metadata(&out)?.len();
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "game": game.id(),
                    "nodes": loaded.tree_nodes.len(),
                    "classes": loaded.classes.len(),
                    "packBytes": bytes,
                    "compileMs": compile_ms,
                    "loadMs": load_ms,
                }))?
            );
        }
        Cmd::Bench {
            game,
            tree,
            build,
            iterations,
        } => {
            let game = Game::from_id(&game).context("game must be poe1 or poe2")?;
            let eng = ReduxEngine::boot_from_tree_json(game, &tree)?;
            if let Some(build_path) = build {
                let xml = std::fs::read_to_string(&build_path)?;
                eng.load_xml(&xml)?;
            }
            let base = eng.current_base()?;
            let t0 = Instant::now();
            let mut acc = 0.0f64;
            for _ in 0..iterations {
                let out = calculate(&base, &[], &mut NoopBreakdown);
                acc += out.life + out.combined_dps;
            }
            let calc_total_ms = t0.elapsed().as_secs_f64() * 1000.0;
            let calc_us = (calc_total_ms * 1000.0) / iterations.max(1) as f64;

            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "game": game.id(),
                    "bootMs": eng.boot_ms,
                    "treeNodes": eng.tree().len(),
                    "iterations": iterations,
                    "singleCalcUs": calc_us,
                    "checksum": acc,
                }))?
            );
        }
        Cmd::Parity {
            game,
            tree,
            bases,
            build,
            debug,
        } => {
            let game = Game::from_id(&game).context("game must be poe1 or poe2")?;
            let eng = ReduxEngine::boot_from_tree_and_bases(game, &tree, bases.as_deref())?;
            let xml = std::fs::read_to_string(&build)?;
            eng.load_xml(&xml)?;
            let native = eng.current_output()?;
            let parsed = eng.current_build()?;
            let base = eng.current_base()?;
            let compare = [
                ("Str", native.str_stat),
                ("Dex", native.dex_stat),
                ("Int", native.int_stat),
                ("Life", native.life),
                ("Mana", native.mana),
                ("EnergyShield", native.energy_shield),
                ("Armour", native.armour),
                ("Evasion", native.evasion),
                ("FireResist", native.fire_resist),
                ("ColdResist", native.cold_resist),
                ("LightningResist", native.lightning_resist),
                ("ChaosResist", native.chaos_resist),
                ("PhysicalMaximumHitTaken", native.physical_max_hit),
                ("TotalEHP", native.total_ehp),
                ("Speed", native.speed),
                ("CritChance", native.crit_chance),
                ("CritMultiplier", native.crit_multiplier),
                ("HitChance", native.hit_chance),
                ("AverageDamage", native.average_hit),
                ("TotalDPS", native.hit_dps),
                ("TotalDotDPS", native.total_dot_dps),
                ("CombinedDPS", native.combined_dps),
            ];
            let mut rows = Vec::new();
            for (stat, got) in compare {
                let expected = parsed.player_stats.get(stat).copied();
                let rel_diff = expected.map(|e| {
                    if e.abs() < 1e-9 {
                        (got - e).abs()
                    } else {
                        ((got - e) / e).abs()
                    }
                });
                rows.push(json!({
                    "stat": stat,
                    "native": got,
                    "pobXml": expected,
                    "relDiff": rel_diff,
                }));
            }
            let debug_info = if debug {
                let s = base.stats;
                let st = base.mod_db.overlay(&[]);
                let c = &base.ctx;
                let mut miss = Vec::new();
                if let Some(spec) = parsed.active_spec_ref() {
                    let active_tree = eng.tree_for_build(&parsed);
                    for (_, line) in spec.resolved_stat_lines(
                        active_tree,
                        parsed.active_weapon_set(),
                        &parsed.class_name,
                        &parsed.ascend_class_name,
                    ) {
                        if !eng.parser().parse_line(&line, 0).recognized {
                            miss.push(format!("T: {line}"));
                        }
                    }
                }
                for (slot, item) in parsed.equipped_items() {
                    for line in item.all_mod_lines() {
                        if !eng.parser().parse_line(&line.text, 0).recognized {
                            miss.push(format!("I[{slot}]: {}", line.text));
                        }
                    }
                }
                Some(json!({
                    "skill": {
                        "isAttack": base.skill.is_attack,
                        "isSpell": base.skill.is_spell,
                        "flags": format!("{:?}", base.skill.flags),
                        "kw": format!("{:?}", base.skill.keyword_flags),
                        "phys": [base.skill.base_phys_min, base.skill.base_phys_max],
                        "fire": [base.skill.base_fire_min, base.skill.base_fire_max],
                        "cold": [base.skill.base_cold_min, base.skill.base_cold_max],
                        "light": [base.skill.base_lightning_min, base.skill.base_lightning_max],
                        "chaos": [base.skill.base_chaos_min, base.skill.base_chaos_max],
                        "dmgEff": base.skill.damage_effectiveness,
                        "baseCrit": base.skill.base_crit_chance,
                        "baseSpeed": base.skill.base_speed,
                    },
                    "mods": {
                        "dmgInc": st.sum(redux_mods::ModType::Inc, s.damage, c, &mut NoopBreakdown),
                        "dmgMore": st.more(s.damage, c, &mut NoopBreakdown),
                        "eleInc": st.sum(redux_mods::ModType::Inc, s.elemental_damage, c, &mut NoopBreakdown),
                        "eleMore": st.more(s.elemental_damage, c, &mut NoopBreakdown),
                        "lightInc": st.sum(redux_mods::ModType::Inc, s.lightning_damage, c, &mut NoopBreakdown),
                        "lightMore": st.more(s.lightning_damage, c, &mut NoopBreakdown),
                        "lightAdd": [
                            st.sum(redux_mods::ModType::Base, s.lightning_min, c, &mut NoopBreakdown),
                            st.sum(redux_mods::ModType::Base, s.lightning_max, c, &mut NoopBreakdown),
                        ],
                        "physAdd": [
                            st.sum(redux_mods::ModType::Base, s.phys_min, c, &mut NoopBreakdown),
                            st.sum(redux_mods::ModType::Base, s.phys_max, c, &mut NoopBreakdown),
                        ],
                        "speedInc": st.sum(redux_mods::ModType::Inc, s.speed, c, &mut NoopBreakdown),
                        "speedMore": st.more(s.speed, c, &mut NoopBreakdown),
                        "enemyRes": [base.enemy.fire_resist, base.enemy.cold_resist, base.enemy.lightning_resist, base.enemy.chaos_resist],
                        "esInc": st.sum(redux_mods::ModType::Inc, s.energy_shield, c, &mut NoopBreakdown),
                        "evaInc": st.sum(redux_mods::ModType::Inc, s.evasion, c, &mut NoopBreakdown),
                        "evaMore": st.more(s.evasion, c, &mut NoopBreakdown),
                    },
                    "unparsed": miss,
                }))
            } else {
                None
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "game": game.id(),
                    "backend": eng.call("ping", &Value::Null)?,
                    "stats": rows,
                    "debug": debug_info,
                }))?
            );
        }
        Cmd::DataWrite(args) => data::write(args)?,
        Cmd::DataRefresh(args) => data::refresh(args)?,
        Cmd::DataCheck(args) => data::check(args)?,
        Cmd::DataBoot(args) => data::boot(args)?,
        Cmd::ItemModels { game, pob_root, index } => item_models::run(Game::from_id(&game).context("game must be poe1 or poe2")?, &pob_root, &index)?,
        Cmd::Outputs { game, pob_root, index, out, core, ids, mods } => {
            let game = Game::from_id(&game).context("game must be poe1 or poe2")?;
            write_outputs(game, &pob_root, &index, &out, core, &ids, &mods)?;
        }
        Cmd::ParityCorpus {
            game,
            tree,
            bases,
            index,
            golden,
            core_only,
            limit,
            diagnose,
            dump,
        } => {
            let game = Game::from_id(&game).context("game must be poe1 or poe2")?;
            let t0 = Instant::now();
            let eng = ReduxEngine::boot_from_tree_and_bases(game, &tree, bases.as_deref())?;
            let idx_val: Value = serde_json::from_str(&std::fs::read_to_string(&index)?)?;
            let gld_val: Value = serde_json::from_str(&std::fs::read_to_string(&golden)?)?;
            let corpus_dir = index.parent().unwrap_or_else(|| std::path::Path::new("."));
            let golden_builds = gld_val["builds"].as_object().context("missing golden builds")?;
            struct StageRow<'a> {
                id: &'a str,
                xml: &'a str,
                loadout: Option<&'a str>,
                level: Option<u32>,
                main_socket_group: Option<u32>,
                main_skill: Option<&'a str>,
            }
            let mut stages: Vec<StageRow<'_>> = idx_val["stages"]
                .as_array()
                .context("missing stages")?
                .iter()
                .filter(|s| !core_only || s["core"].as_bool() == Some(true))
                .filter_map(|s| {
                    Some(StageRow {
                        id: s["id"].as_str()?,
                        xml: s["xml"].as_str()?,
                        loadout: s["loadout"].as_str(),
                        level: s["level"].as_u64().map(|v| v as u32),
                        main_socket_group: s["mainSocketGroup"].as_u64().filter(|_| s["mainSkillFixed"] == true).map(|v| v as u32),
                        main_skill: s["mainSkill"].as_str().filter(|_| s["mainSkillFixed"] == true),
                    })
                })
                .filter(|st| golden_builds.contains_key(st.id))
                .collect();
            if let Some(lim) = limit {
                stages.truncate(lim);
            }

            let stat_names = [
                "Str",
                "Dex",
                "Int",
                "Life",
                "Mana",
                "EnergyShield",
                "LifeUnreserved",
                "ManaUnreserved",
                "Spirit",
                "Armour",
                "Evasion",
                "FireResist",
                "ColdResist",
                "LightningResist",
                "ChaosResist",
                "MovementSpeedMod",
                "BlockChance",
                "SpellSuppressionChance",
                "PhysicalMaximumHitTaken",
                "TotalEHP",
                "CombinedDPS",
            ];

            let unparsed: Mutex<FxHashMap<String, usize>> = Mutex::new(FxHashMap::default());
            let dump_rows: Mutex<Vec<String>> = Mutex::new(Vec::new());
            let diag_rows: Mutex<Vec<Value>> = Mutex::new(Vec::new());
            let skill_ratios: Mutex<FxHashMap<String, Vec<(f64, String)>>> =
                Mutex::new(FxHashMap::default());
            let dps_ratios: Mutex<Vec<f64>> = Mutex::new(Vec::new());
            let ehp_ratios: Mutex<Vec<f64>> = Mutex::new(Vec::new());
            let mut per_stat: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
            for &name in &stat_names {
                per_stat.insert(name, Vec::new());
            }

            let results: Vec<Option<Vec<(&str, f64)>>> = stages
                .par_iter()
                .map(|st| {
                    let id = st.id;
                    let rel_xml = st.xml;
                    let xml_path = corpus_dir.join(rel_xml);
                    let xml = std::fs::read_to_string(&xml_path).ok()?;
                    let mut build = parse_build_xml(&xml).ok()?;
                    build.select_loadout(st.loadout, st.level, st.main_socket_group);
                    if let Some(group) = st.main_skill.and_then(|name| eng.group_with_skill(&build, name)) {
                        build.main_socket_group = group;
                    }
                    let attrs = eng.base_attrs(&build);
                    let active_tree = eng.tree_for_build(&build);
                    let base = CalcedBase::compile_full(
                        &build,
                        Some(active_tree),
                        if eng.bases().is_empty() { None } else { Some(eng.bases()) },
                        if eng.skills().is_empty() { None } else { Some(eng.skills()) },
                        eng.parser(),
                        eng.stat_count(),
                        attrs,
                        SkillInput::default(),
                    );
                    let out = if dump.is_some() {
                        let mut sink = QuerySink::default();
                        let out = calculate(&base, &[], &mut sink);
                        let rows = |sink: &QuerySink| -> Vec<Value> {
                            sink.entries
                                .iter()
                                .map(|&(query, stat, ty, value, source)| {
                                    json!([eng.stat_name(stat), format!("{ty:?}"), value, source, query])
                                })
                                .collect()
                        };
                        let mods = rows(&sink);
                        let minion = base.minion_skill().map(|(level, skill)| {
                            json!({ "level": level, "skill": skill, "mods": sink.minion.as_deref().map(rows) })
                        });
                        let row = json!({
                            "id": id,
                            "xml": rel_xml,
                            "skill": base.skill,
                            "enemy": base.enemy,
                            "out": out,
                            "fullDps": eng.full_dps(&build),
                            "mods": mods,
                            "minion": minion,
                        });
                        if let Ok(mut d) = dump_rows.lock() {
                            d.push(row.to_string());
                        }
                        out
                    } else {
                        calculate(&base, &[], &mut NoopBreakdown)
                    };

                    let mut local_miss: FxHashMap<String, usize> = FxHashMap::default();
                    if let Some(spec) = build.active_spec_ref() {
                        for (_, line) in spec.resolved_stat_lines(
                            active_tree,
                            build.active_weapon_set(),
                            &build.class_name,
                            &build.ascend_class_name,
                        ) {
                            if !eng.parser().parse_line(&line, 0).recognized {
                                let (norm, _) = normalize_numbers(&line.to_ascii_lowercase());
                                *local_miss.entry(norm).or_insert(0) += 1;
                            }
                        }
                    }
                    for (_, item) in build.equipped_items() {
                        for line in item.all_mod_lines() {
                            if !eng.parser().parse_line(&line.text, 0).recognized {
                                let (norm, _) = normalize_numbers(&line.text.to_ascii_lowercase());
                                *local_miss.entry(norm).or_insert(0) += 1;
                            }
                        }
                    }
                    if let Ok(mut g) = unparsed.lock() {
                        for (k, c) in local_miss {
                            *g.entry(k).or_insert(0) += c;
                        }
                    }

                    let expected = &golden_builds[id]["stats"];
                    let pairs = [
                        ("Str", out.str_stat),
                        ("Dex", out.dex_stat),
                        ("Int", out.int_stat),
                        ("Life", out.life),
                        ("Mana", out.mana),
                        ("EnergyShield", out.energy_shield),
                        ("LifeUnreserved", out.life_unreserved),
                        ("ManaUnreserved", out.mana_unreserved),
                        ("Spirit", out.spirit),
                        ("Armour", out.armour),
                        ("Evasion", out.evasion),
                        ("FireResist", out.fire_resist),
                        ("ColdResist", out.cold_resist),
                        ("LightningResist", out.lightning_resist),
                        ("ChaosResist", out.chaos_resist),
                        ("MovementSpeedMod", out.movement_speed_mod),
                        ("BlockChance", out.block_chance),
                        ("SpellSuppressionChance", out.spell_suppression),
                        ("PhysicalMaximumHitTaken", out.physical_max_hit),
                        ("TotalEHP", out.total_ehp),
                        ("CombinedDPS", out.combined_dps),
                    ];
                    if let Some(exp_dps) = expected.get("CombinedDPS").and_then(Value::as_f64) {
                        if exp_dps > 1.0 {
                            let ratio = out.combined_dps / exp_dps;
                            if let Ok(mut dr) = dps_ratios.lock() {
                                dr.push(ratio);
                            }
                            if ((out.combined_dps - exp_dps) / exp_dps).abs() > 0.15 {
                                let sk_key = if base.skill.skill_id.is_empty() {
                                    "Unresolved".to_string()
                                } else {
                                    base.skill.skill_id.clone()
                                };
                                if let Ok(mut sr) = skill_ratios.lock() {
                                    sr.entry(sk_key)
                                        .or_default()
                                        .push((ratio, rel_xml.to_string()));
                                }
                            }
                        }
                    }
                    if let Some(exp_ehp) = expected.get("TotalEHP").and_then(Value::as_f64) {
                        if exp_ehp > 1.0 {
                            if let Ok(mut er) = ehp_ratios.lock() {
                                er.push(out.total_ehp / exp_ehp);
                            }
                        }
                    }
                    let mut errs = Vec::with_capacity(pairs.len());
                    for (name, got) in pairs {
                        if let Some(exp) = expected.get(name).and_then(Value::as_f64) {
                            let rel = if exp.abs() < 1e-6 {
                                if got.abs() < 1e-6 { 0.0 } else { 1.0 }
                            } else {
                                ((got - exp) / exp).abs()
                            };
                            errs.push((name, rel));
                            if diagnose.as_deref() == Some(name) && rel > 0.01 {
                                if let Ok(mut d) = diag_rows.lock() {
                                    d.push(json!({
                                        "id": id,
                                        "xml": rel_xml,
                                        "level": build.level,
                                        "class": build.class_name,
                                        "asc": build.ascend_class_name,
                                        "got": got,
                                        "expected": exp,
                                        "diff": got - exp,
                                        "rel": (rel * 1000.0).round() / 1000.0,
                                    }));
                                }
                            }
                        }
                    }
                    Some(errs)
                })
                .collect();

            if let Some(path) = &dump {
                std::fs::write(path, dump_rows.into_inner().unwrap_or_default().join("\n"))?;
            }

            let mut evaluated = 0usize;
            for r in results.into_iter().flatten() {
                evaluated += 1;
                for (name, rel) in r {
                    if let Some(v) = per_stat.get_mut(name) {
                        v.push(rel);
                    }
                }
            }

            let mut stat_report = Vec::new();
            for (name, mut errs) in per_stat {
                if errs.is_empty() {
                    continue;
                }
                errs.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                let n = errs.len();
                let exact_1pct = errs.iter().filter(|&&e| e <= 0.01).count();
                let within_5pct = errs.iter().filter(|&&e| e <= 0.05).count();
                let within_15pct = errs.iter().filter(|&&e| e <= 0.15).count();
                let median = errs[n / 2];
                stat_report.push(json!({
                    "stat": name,
                    "n": n,
                    "within1Pct": format!("{:.1}%", exact_1pct as f64 * 100.0 / n as f64),
                    "within5Pct": format!("{:.1}%", within_5pct as f64 * 100.0 / n as f64),
                    "within15Pct": format!("{:.1}%", within_15pct as f64 * 100.0 / n as f64),
                    "medianRelErr": (median * 1000.0).round() / 1000.0,
                }));
            }

            let mut top_unparsed: Vec<(String, usize)> =
                unparsed.into_inner().unwrap_or_default().into_iter().collect();
            top_unparsed.sort_by_key(|a| std::cmp::Reverse(a.1));
            top_unparsed.truncate(25);

            let mut diag_out = diag_rows.into_inner().unwrap_or_default();
            diag_out.sort_by(|a, b| {
                b["rel"]
                    .as_f64()
                    .unwrap_or(0.0)
                    .partial_cmp(&a["rel"].as_f64().unwrap_or(0.0))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            diag_out.truncate(15);

            let bucket_counts = |vals: &[f64]| -> Value {
                let mut z = 0usize;
                let mut b0 = 0usize;
                let mut b1 = 0usize;
                let mut b2 = 0usize;
                let mut ok = 0usize;
                let mut hi1 = 0usize;
                let mut hi2 = 0usize;
                for &v in vals {
                    if v <= 1e-6 {
                        z += 1;
                    } else if v < 0.25 {
                        b0 += 1;
                    } else if v < 0.50 {
                        b1 += 1;
                    } else if v < 0.85 {
                        b2 += 1;
                    } else if v <= 1.15 {
                        ok += 1;
                    } else if v <= 2.0 {
                        hi1 += 1;
                    } else {
                        hi2 += 1;
                    }
                }
                json!({
                    "zero": z,
                    "<0.25x": b0,
                    "0.25-0.5x": b1,
                    "0.5-0.85x": b2,
                    "0.85-1.15x": ok,
                    "1.15-2x": hi1,
                    ">2x": hi2,
                })
            };
            let dr_vec = dps_ratios.into_inner().unwrap_or_default();
            let er_vec = ehp_ratios.into_inner().unwrap_or_default();
            let mut fail_skills: Vec<(String, Vec<(f64, String)>)> =
                skill_ratios.into_inner().unwrap_or_default().into_iter().collect();
            fail_skills.sort_by_key(|a| std::cmp::Reverse(a.1.len()));
            fail_skills.truncate(20);
            let top_failing_skills: Vec<Value> = fail_skills
                .into_iter()
                .map(|(sk, mut rows)| {
                    rows.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal));
                    let n = rows.len();
                    let med = rows[n / 2].0;
                    let sample = rows[n / 2].1.clone();
                    json!({
                        "skill": sk,
                        "count": n,
                        "medianRatio": (med * 1000.0).round() / 1000.0,
                        "sampleXml": sample,
                    })
                })
                .collect();

            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "game": game.id(),
                    "evaluatedBuilds": evaluated,
                    "elapsedMs": t0.elapsed().as_secs_f64() * 1000.0,
                    "stats": stat_report,
                    "dpsRatioBuckets": bucket_counts(&dr_vec),
                    "ehpRatioBuckets": bucket_counts(&er_vec),
                    "topFailingSkills": top_failing_skills,
                    "topUnparsedMods": top_unparsed,
                    "diagnose": diag_out,
                }))?
            );
        }
    }
    Ok(())
}
