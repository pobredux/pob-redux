use redux_items::bench::{answer, Bench};
use redux_items::data::{Game, ItemData};

/// Answers one item command for an item text, with no build and no PoB: items-one poe2 item_tooltip '{"raw": "...", "statDifferences": false}'.
fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let game = if args.next().ok_or("poe1 or poe2")? == "poe1" { Game::Poe1 } else { Game::Poe2 };
    let method = args.next().ok_or("command")?;
    let params = match args.next() {
        Some(text) => serde_json::from_str(&text)?,
        None => serde_json::json!({}),
    };
    let bench = Bench { level: 100.0, ..Default::default() };
    let done = answer(&ItemData::shipped(game)?, &bench, &method, &params).ok_or("not an item command")??;
    println!("{}", serde_json::to_string_pretty(&done.value)?);
    Ok(())
}
