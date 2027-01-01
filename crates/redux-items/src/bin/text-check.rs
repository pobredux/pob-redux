use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};

use redux_items::data::ItemData;
use redux_items::item::{Item, ModLine, Stats};
use redux_items::load::{SavedItem, SavedPart};
use redux_items::number::to_number;
use redux_items::val::Val;

fn index(value: &Val) -> Option<u32> {
    value.as_str().and_then(to_number).map(|n| n as u32)
}

fn saved(input: &Val) -> SavedItem {
    let [variants, parts] = input.items() else {
        return SavedItem::default();
    };
    let mut out = SavedItem { variant: variants.items().first().and_then(index), ..Default::default() };
    for (slot, value) in out.alternates.iter_mut().zip(variants.items().iter().skip(1)) {
        *slot = index(value);
    }
    for part in parts.items() {
        out.parts.push(match part {
            Val::Str(text) => SavedPart::Text(text.to_string()),
            other => {
                let number = |i: usize, or: f64| other.items().get(i).and_then(Val::as_str).and_then(to_number).unwrap_or(or);
                SavedPart::Range { line: number(0, 0.0) as usize, range: number(1, 1.0) }
            }
        });
    }
    out
}

fn names(lines: &[ModLine]) -> Val {
    let one = |line: &ModLine| {
        let mods: Vec<String> = line
            .mods()
            .iter()
            .map(|m| match &m.value {
                Val::Num(n) => format!("{}={}", m.name, redux_items::number::text(format!("{n:.7e}").parse().unwrap_or(*n))),
                Val::Bool(_) => format!("{}=boolean", m.name),
                Val::Str(_) => format!("{}=string", m.name),
                Val::Nil => format!("{}=nil", m.name),
                Val::Table(_) => format!("{}=table", m.name),
            })
            .collect();
        Val::str(mods.join("|"))
    };
    Val::list(lines.iter().map(one).collect())
}

fn table(stats: &Stats) -> Val {
    let mut out = Val::table([("?", Val::Bool(true))]);
    for (key, value) in stats.iter().filter(|(_, v)| !v.is_table()) {
        out.set(key, value.clone());
    }
    out
}

fn state(item: &Item) -> Vec<(&'static str, Val)> {
    let number = |v: Option<f64>| v.map_or(Val::Bool(false), Val::Num);
    let needs = &item.requirements;
    let known = item.base.is_some();
    let weapon = |at: usize| item.weapon[at].as_ref().map_or_else(|| table(&Stats::new()), table);
    vec![
        ("name", Val::str(&item.name)),
        ("base", Val::str(item.base.as_ref().map_or("", |b| b.id.as_str()))),
        ("quality", number(item.quality)),
        ("crafted", Val::Bool(item.crafted)),
        ("level", number(needs.level)),
        ("natural", number(needs.natural_level)),
        ("str", number(known.then_some(needs.str_mod))),
        ("dex", number(known.then_some(needs.dex_mod))),
        ("int", number(known.then_some(needs.int_mod))),
        ("weapon1", weapon(0)),
        ("weapon2", weapon(1)),
        ("armour", table(&item.armour)),
        ("flask", table(&item.flask)),
        ("charm", table(&item.charm)),
        ("tincture", table(&item.tincture)),
        ("jewel", table(&item.jewel)),
        ("socketed", number(known.then_some(item.socketed_jewel_effect))),
        ("spirit", number(item.spirit)),
        ("charms", number(item.charm_limit)),
        ("radius", number(item.jewel_radius_index.map(|n| n as f64))),
        ("sockets", Val::Num(item.sockets.len() as f64)),
        ("affixLimit", number(Some(item.affix_limit))),
        ("prefixLimit", number(item.prefixes.limit)),
        ("suffixLimit", number(item.suffixes.limit)),
        ("anoint", Val::Bool(item.can_be_anointed)),
        ("corruptible", Val::Bool(item.corruptible)),
        ("explicit", names(&item.explicit_lines)),
        ("implicit", names(&item.implicit_lines)),
        ("enchant", names(&item.enchant_lines)),
        ("rune", names(&item.rune_lines)),
    ]
}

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

fn ordered(data: &ItemData, text: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let is_base = |line: &str| line.starts_with('{') && data.bases_by_name.contains_key(line.rsplit('}').next().unwrap_or(line));
    let mut from = 0;
    for line in text.lines() {
        if !is_base(line) {
            from = out.len() + 1;
        }
        out.push(line.to_string());
        if from < out.len() {
            out[from..].sort();
        }
    }
    out
}

/// Makes the file `ItemData::shipped` reads from the output of tools/dump.lua.
fn pack(from: &str, to: &str) -> Result<(), Box<dyn std::error::Error>> {
    let mut data: serde_json::Value = serde_json::from_slice(&std::fs::read(from)?)?;
    strip(&mut data);
    std::fs::write(to, zstd::encode_all(&*serde_json::to_vec(&data)?, 19)?)?;
    Ok(())
}

/// What the trade site calls a modifier, where the modifier's own lines say something else.
fn other_wording(hashes: &serde_json::Value, own: Option<&serde_json::Value>) -> Vec<String> {
    let texts = |value: &serde_json::Value| value.as_array().into_iter().flatten().filter_map(|text| text.as_str().map(str::to_string)).collect::<Vec<_>>();
    let own = own.map(texts).unwrap_or_default();
    let hashes = hashes.as_object().into_iter().flat_map(|hashes| hashes.values()).chain(hashes.as_array().into_iter().flatten());
    let mut worded: Vec<String> = hashes.map(|hash| texts(hash).join(" ")).filter(|text| !text.is_empty() && !own.contains(text)).collect();
    worded.sort();
    worded.dedup();
    worded
}

fn strip(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            let worded = map.remove("tradeHashes").map(|hashes| other_wording(&hashes, map.get("#"))).unwrap_or_default();
            map.values_mut().for_each(strip);
            if !worded.is_empty() {
                map.insert("tradeWording".into(), worded.into());
            }
        }
        serde_json::Value::Array(list) => list.iter_mut().for_each(strip),
        _ => {}
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let (data, expected) = (args.next().ok_or("data")?, args.next().ok_or("expected")?);
    if data == "pack" {
        return pack(&expected, &args.next().ok_or("packed file")?);
    }
    let most: usize = args.next().and_then(|n| n.parse().ok()).unwrap_or(20);
    let start = std::time::Instant::now();
    let data = ItemData::from_json(&std::fs::read(data)?)?;
    println!("data {:?}", start.elapsed());
    let (mut total, mut texts) = (0, 0);
    let mut fields: BTreeMap<String, (usize, Vec<String>)> = BTreeMap::new();
    let start = std::time::Instant::now();
    for line in BufReader::new(std::fs::File::open(expected)?).lines() {
        let row: Val = serde_json::from_str(&line?)?;
        let [Val::Str(source), input, Val::Str(text), known] = row.items() else {
            continue;
        };
        if text.starts_with("error: ") {
            println!("PoB error {source}: {text}");
            continue;
        }
        total += 1;
        let item = match input.items() {
            [] => source.split_once(':').and_then(|(list, name)| (if list == "uniqueDB" { data.uniques() } else { data.rares() }).get(name).cloned()),
            [Val::Str(raw)] => Some(Item::from_text(&data, raw)).filter(|i| i.base.is_some()),
            _ => Item::load(&data, &saved(input)),
        };
        let mut item = item.unwrap_or_default();
        let got = if item.base.is_some() { item.write(&data) } else { String::new() };
        if ordered(&data, &got) != ordered(&data, text) {
            texts += 1;
            if texts <= most {
                println!("TEXT {source}");
                let (ours, theirs): (Vec<_>, Vec<_>) = (got.lines().collect(), text.lines().collect());
                for line in ours.iter().filter(|l| !theirs.contains(l)).take(6) {
                    println!("   native {line}");
                }
                for line in theirs.iter().filter(|l| !ours.contains(l)).take(6) {
                    println!("   pob    {line}");
                }
            }
        }
        if item.base.is_none() {
            continue;
        }
        for (name, value) in state(&item) {
            let theirs = known.get(name);
            let list = matches!(theirs, Val::Table(t) if t.list.is_empty() && t.map.is_empty());
            let same = close(&value, theirs) || list && !value.truthy();
            if same || list && value.items().is_empty() {
                continue;
            }
            let shown = if value.entries().next().is_none() {
                format!("native {value}  pob {theirs}")
            } else {
                let keys: std::collections::BTreeSet<&str> = value.entries().chain(theirs.entries()).map(|(k, _)| k).collect();
                let parts: Vec<String> =
                    keys.into_iter().filter(|k| !close(value.get(k), theirs.get(k))).map(|k| format!("{k}: {} pob {}", value.get(k), theirs.get(k))).collect();
                parts.join(", ")
            };
            let entry = fields.entry(name.to_string()).or_default();
            entry.0 += 1;
            if entry.1.len() < most / 4 {
                entry.1.push(format!("{source} {shown}"));
            }
        }
    }
    for (name, (count, shown)) in &fields {
        println!("FIELD {name} {count}");
        shown.iter().for_each(|s| println!("   {}", s.chars().take(500).collect::<String>()));
    }
    println!("items {total}  text differs {texts}  {:?}", start.elapsed());
    Ok(())
}
