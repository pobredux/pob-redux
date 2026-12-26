use std::path::PathBuf;
use std::time::Instant;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use redux_calc::calculate;
use redux_core::{EngineBackend, Game};
use redux_data::{compiler::compile_tree_into_pack, read_pack, write_pack, GameDataPack};
use redux_engine::ReduxEngine;
use redux_mods::NoopBreakdown;
use redux_opt::{scan_node_power, PowerStat};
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
        #[arg(long, default_value_t = 10)]
        depth: u32,
    },
    Parity {
        #[arg(long, default_value = "poe2")]
        game: String,
        #[arg(long)]
        tree: PathBuf,
        #[arg(long)]
        build: PathBuf,
    },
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
            depth,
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

            let b = eng.current_build()?;
            let spec = b.active_spec_ref().cloned().unwrap_or_default();
            let scan = scan_node_power(
                eng.tree(),
                &spec,
                &base,
                eng.parser(),
                PowerStat::CombinedDps,
                depth,
            );

            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "game": game.id(),
                    "bootMs": eng.boot_ms,
                    "treeNodes": eng.tree().len(),
                    "iterations": iterations,
                    "singleCalcUs": calc_us,
                    "powerScanDepth": depth,
                    "powerEvaluatedNodes": scan.evaluated_nodes,
                    "powerScanMs": scan.elapsed_ms,
                    "checksum": acc,
                }))?
            );
        }
        Cmd::Parity { game, tree, build } => {
            let game = Game::from_id(&game).context("game must be poe1 or poe2")?;
            let eng = ReduxEngine::boot_from_tree_json(game, &tree)?;
            let xml = std::fs::read_to_string(&build)?;
            eng.load_xml(&xml)?;
            let native = eng.current_output()?;
            let parsed = eng.current_build()?;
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
                ("TotalEHP", native.total_ehp),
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
            println!(
                "{}",
                serde_json::to_string_pretty(&json!({
                    "game": game.id(),
                    "backend": eng.call("ping", &Value::Null)?,
                    "stats": rows,
                }))?
            );
        }
    }
    Ok(())
}
