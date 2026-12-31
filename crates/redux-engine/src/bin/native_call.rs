//! Calls bridge methods on a native session, with no PoB and no Lua.

use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;
use redux_core::Game;
use redux_engine::session::Session;
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

#[derive(Parser)]
struct Args {
    #[arg(long)]
    game: String,
    /// A folder of our own data files.
    #[arg(long, conflicts_with = "pob_root")]
    data: Option<PathBuf>,
    #[arg(long)]
    pob_root: Option<PathBuf>,
    /// The build file to open first.
    #[arg(long)]
    build: Option<PathBuf>,
    /// Lists every method a session answers.
    #[arg(long)]
    methods: bool,
    /// Methods, each followed by its parameters as JSON if it takes any.
    calls: Vec<String>,
}

fn main() -> Result<()> {
    let args = Args::parse();
    if args.methods {
        let names: std::collections::BTreeSet<&str> = Session::methods().collect();
        names.into_iter().for_each(|name| println!("{name}"));
        return Ok(());
    }
    let game = Game::from_id(&args.game).context("game must be poe1 or poe2")?;
    let engine = match (&args.data, &args.pob_root) {
        (Some(data), _) => ReduxEngine::boot_from_data_files(game, data)?,
        (None, Some(root)) => ReduxEngine::boot_from_pob_root(game, root)?,
        (None, None) => anyhow::bail!("pass --data or --pob-root"),
    };
    let mut session = Session::new(engine)?;
    if let Some(path) = &args.build {
        session.call("load_build_xml", &json!({ "xml": std::fs::read_to_string(path)? }))?;
    }
    let mut calls = args.calls.iter().peekable();
    while let Some(method) = calls.next() {
        let given = calls.next_if(|next| next.trim_start().starts_with('{'));
        let params: Value = given.map(|text| serde_json::from_str(text)).transpose()?.unwrap_or(Value::Null);
        match session.call(method, &params) {
            Ok(answer) => println!("{method}: {answer}"),
            Err(e) => println!("{method} failed: {e}"),
        }
    }
    Ok(())
}
