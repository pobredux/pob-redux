use std::io::{BufRead, BufReader};

use redux_items::parser::Parser;
use redux_items::val::Val;

fn close(a: &Val, b: &Val) -> bool {
    match (a, b) {
        (Val::Num(x), Val::Num(y)) => (x - y).abs() <= 1e-9 * x.abs().max(1.0),
        (Val::Table(x), Val::Table(y)) => {
            x.list.len() == y.list.len()
                && x.map.len() == y.map.len()
                && x.list.iter().zip(&y.list).all(|(p, q)| close(p, q))
                && x.map.iter().zip(&y.map).all(|((k, p), (l, q))| k == l && close(p, q))
        }
        _ => a == b,
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (data, expected) = (args.next().ok_or("data")?, args.next().ok_or("expected")?);
    #[derive(serde::Deserialize)]
    struct Root {
        parser: Parser,
    }
    let root: Root = serde_json::from_reader(BufReader::new(std::fs::File::open(data)?))?;
    let (mut total, mut text, mut value) = (0, 0, 0);
    let start = std::time::Instant::now();
    for line in BufReader::new(std::fs::File::open(expected)?).lines() {
        let row: Val = serde_json::from_str(&line?)?;
        let [Val::Str(line), mods, extra] = row.items() else {
            continue;
        };
        if mods.as_str() == Some("error") {
            continue;
        }
        total += 1;
        let got = root.parser.parse(line);
        let known = got.mods.is_some() == !mods.is_nil() && got.extra.as_deref() == extra.as_str();
        if !known {
            text += 1;
            if text <= 40 {
                println!("TEXT {line}\n   native {:?} {:?}\n   pob    {} {:?}", got.mods.as_ref().map(Vec::len), got.extra, !mods.is_nil(), extra);
            }
            continue;
        }
        let ours: Vec<Val> = got.mods.iter().flatten().map(|m| m.to_val()).collect();
        let theirs = mods.items();
        if ours.len() != theirs.len() || !ours.iter().zip(theirs).all(|(a, b)| close(a, b)) {
            value += 1;
            if value <= 60 {
                println!("VALUE {line}\n   native {}\n   pob    {}", Val::list(ours), Val::list(theirs.to_vec()));
            }
        }
    }
    println!("lines {total}  text differs {text}  mods differ {value}  {:?}", start.elapsed());
    Ok(())
}
