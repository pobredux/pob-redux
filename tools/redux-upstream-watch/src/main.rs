use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use clap::{Parser, Subcommand};
use redux_core::Game;
use redux_upstream_watch::{
    classify_path, extract_mod_parser_patterns, extract_skill_stat_map_keys, CommitReport,
    PatternInventory, UpstreamBucket,
};
use serde::Deserialize;

#[derive(Parser)]
#[command(name = "redux-upstream-watch")]
struct Cli {
    #[arg(long, default_value = "pob-sync.toml")]
    pins: PathBuf,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    Diff {
        #[arg(long, default_value = "poe2")]
        game: String,
    },
    Inventory {
        #[arg(long)]
        pob_root: PathBuf,
    },
}

#[derive(Deserialize, Default)]
struct PinEntry {
    source_path: String,
    commit: String,
}

#[derive(Deserialize, Default)]
struct PinsToml {
    poe1: Option<PinEntry>,
    poe2: Option<PinEntry>,
}

fn main() -> Result<()> {
    let cli = Cli::parse();
    match cli.cmd {
        Cmd::Diff { game } => {
            let game = Game::from_id(&game).context("game must be poe1 or poe2")?;
            let pins: PinsToml = toml::from_str(&std::fs::read_to_string(&cli.pins)?)?;
            let entry = match game {
                Game::Poe1 => pins.poe1,
                Game::Poe2 => pins.poe2,
            }
            .context("missing game section in pins file")?;
            let base = cli.pins.parent().unwrap_or_else(|| Path::new("."));
            let repo = base.join(&entry.source_path);
            let commits = git_diff_commits(&repo, &entry.commit)?;
            let mut summary: BTreeMap<UpstreamBucket, usize> = BTreeMap::new();
            for c in &commits {
                for &b in &c.buckets {
                    *summary.entry(b).or_insert(0) += 1;
                }
            }
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "game": game.id(),
                    "pinned": entry.commit,
                    "commits": commits.len(),
                    "buckets": summary,
                    "queue": commits,
                }))?
            );
        }
        Cmd::Inventory { pob_root } => {
            let mp = std::fs::read_to_string(pob_root.join("Modules/ModParser.lua"))?;
            let ssm = std::fs::read_to_string(pob_root.join("Data/SkillStatMap.lua"))?;
            let inv = PatternInventory {
                mod_patterns: extract_mod_parser_patterns(&mp),
                skill_stat_keys: extract_skill_stat_map_keys(&ssm),
            };
            println!(
                "{}",
                serde_json::to_string_pretty(&serde_json::json!({
                    "mod_patterns": inv.mod_patterns.len(),
                    "skill_stat_keys": inv.skill_stat_keys.len(),
                }))?
            );
        }
    }
    Ok(())
}

fn git_diff_commits(repo: &Path, pinned: &str) -> Result<Vec<CommitReport>> {
    let range = format!("{pinned}..HEAD");
    let out = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["log", "--reverse", "--pretty=format:__COMMIT__%H\t%s", "--name-only", &range])
        .output()
        .with_context(|| format!("git log in {}", repo.display()))?;
    if !out.status.success() {
        anyhow::bail!("{}", String::from_utf8_lossy(&out.stderr));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut reports = Vec::new();
    let mut current: Option<CommitReport> = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("__COMMIT__") {
            if let Some(mut c) = current.take() {
                c.buckets.sort();
                c.buckets.dedup();
                reports.push(c);
            }
            let (hash, subject) = rest.split_once('\t').unwrap_or((rest, ""));
            current = Some(CommitReport {
                hash: hash.to_string(),
                subject: subject.to_string(),
                buckets: Vec::new(),
                files: Vec::new(),
            });
        } else if !line.trim().is_empty() {
            if let Some(c) = current.as_mut() {
                let f = line.trim().to_string();
                c.buckets.push(classify_path(&f));
                c.files.push(f);
            }
        }
    }
    if let Some(mut c) = current {
        c.buckets.sort();
        c.buckets.dedup();
        reports.push(c);
    }
    Ok(reports)
}
