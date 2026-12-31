use std::collections::BTreeMap;

use serde_json::{json, Value};

/// A place where the native engine and PoB have another number.
#[derive(Debug, PartialEq)]
pub struct Difference {
    pub path: String,
    pub pob: Value,
    pub native: Value,
}

/// PoB's answer, with `native` on each part where the native engine has the same numbers.
pub fn settle(mut pob: Value, native: &Value) -> (Value, Vec<Difference>) {
    let mut found = Vec::new();
    compare(&mut pob, native, "", &mut found);
    (pob, found)
}

fn compare(pob: &mut Value, native: &Value, path: &str, found: &mut Vec<Difference>) {
    let differs = |pob: &Value| Difference { path: path.to_string(), pob: pob.clone(), native: native.clone() };
    match (pob, native) {
        (pob @ Value::Object(_), Value::Object(own)) if own.get("native") == Some(&Value::Bool(true)) => {
            if agrees(pob, native) {
                pob["native"] = json!(true);
            } else {
                found.push(differs(pob));
            }
        }
        (Value::Object(fields), Value::Object(own)) => {
            for (name, value) in fields {
                compare(value, own.get(name).unwrap_or(&Value::Null), &format!("{path}.{name}"), found);
            }
        }
        (Value::Array(items), Value::Array(own)) if items.len() == own.len() => {
            for (at, (item, own)) in items.iter_mut().zip(own).enumerate() {
                compare(item, own, &format!("{path}[{at}]"), found);
            }
        }
        (pob, _) if agrees(pob, native) => {}
        (pob, _) => found.push(differs(pob)),
    }
}

fn agrees(pob: &Value, native: &Value) -> bool {
    match (pob, native) {
        (Value::Number(a), Value::Number(b)) => a.as_f64().zip(b.as_f64()).is_some_and(|(a, b)| near(a, b, 0.01)),
        (Value::String(a), Value::String(b)) => a == b || same_text(a, b),
        (Value::Array(a), Value::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| agrees(a, b)),
        (Value::Object(a), Value::Object(b)) => {
            let own = |fields: &serde_json::Map<String, Value>| fields.keys().filter(|name| *name != "native").count();
            own(a) == own(b) && a.iter().filter(|(name, _)| *name != "native").all(|(name, a)| b.get(name).is_some_and(|b| agrees(a, b)))
        }
        _ => pob == native,
    }
}

fn near(a: f64, b: f64, least: f64) -> bool {
    a == b || (a - b).abs() <= (1e-3 * a.abs().max(b.abs())).max(least)
}

/// Texts that differ only by the rounding of their numbers.
fn same_text(a: &str, b: &str) -> bool {
    let ((words_a, a), (words_b, b)) = (read(a), read(b));
    words_a == words_b && a.len() == b.len() && a.iter().zip(&b).all(|(&a, &b)| near(a, b, 0.11))
}

fn read(text: &str) -> (String, Vec<f64>) {
    let (mut words, mut numbers) = (String::new(), Vec::new());
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        let colour = if rest.starts_with("^x") { 8 } else { 2 };
        if let Some((code, after)) = rest.strip_prefix('^').and_then(|_| rest.split_at_checked(colour)) {
            words.push_str(code);
            rest = after;
            continue;
        }
        let end = rest.find(|c: char| !(c.is_ascii_digit() || c == '.' || c == ',')).unwrap_or(rest.len());
        match rest[..end].replace(',', "").parse() {
            Ok(number) => {
                words.push('#');
                numbers.push(number);
                rest = &rest[end..];
            }
            Err(_) => {
                words.push(first);
                rest = &rest[first.len_utf8()..];
            }
        }
    }
    (words, numbers)
}

/// What to log of the differences: how many, and the first few.
pub fn summary(found: &[Difference]) -> String {
    let short = |value: &Value| {
        let fields = ["stat", "value", "text", "lines", "rows"].iter().filter_map(|&name| Some((name, value.get(name)?))).collect::<BTreeMap<_, _>>();
        let text = if value.is_object() { json!(fields).to_string() } else { value.to_string() };
        text.chars().take(120).collect::<String>()
    };
    let first: Vec<String> = found.iter().take(5).map(|d| format!("{} PoB {} native {}", d.path, short(&d.pob), short(&d.native))).collect();
    format!("{} differ: {}", found.len(), first.join("; "))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pob_answers_where_the_numbers_differ() {
        let row = |stat: &str, text: &str, value: f64| json!({ "stat": stat, "rhs": text, "value": value });
        let mark = |mut row: Value| {
            row["native"] = json!(true);
            row
        };
        let pob = json!({ "rows": [row("Life", "^71,234", 1234.0), row("Speed", "^72.35", 2.345), row("DPS", "^7900.0", 900.0)], "rev": 4 });
        let native = json!({ "rows": [mark(row("Life", "^71,234", 1234.0)), mark(row("Speed", "^72.34", 2.344)), mark(row("DPS", "^7950.0", 950.0))], "rev": 4 });
        let (shown, found) = settle(pob.clone(), &native);
        assert_eq!(shown["rows"], json!([mark(pob["rows"][0].clone()), mark(pob["rows"][1].clone()), pob["rows"][2]]));
        assert_eq!(found, [Difference { path: ".rows[2]".into(), pob: pob["rows"][2].clone(), native: native["rows"][2].clone() }]);
    }

    #[test]
    fn numbers_without_a_mark_are_compared_too() {
        let pob = json!({ "stats": { "Life": 100, "Mana": 50, "FullDPS": 10.0 } });
        let (shown, found) = settle(pob.clone(), &json!({ "stats": { "Life": 100.0, "Mana": 60.0 } }));
        assert_eq!(shown, pob);
        assert_eq!(found.iter().map(|d| d.path.as_str()).collect::<Vec<_>>(), [".stats.FullDPS", ".stats.Mana"]);
    }

    #[test]
    fn a_part_with_more_or_fewer_lines_stays_with_pob() {
        let part = |lines: Value| json!({ "sections": [{ "type": "text", "lines": lines, "native": true }] });
        let pob = json!({ "sections": [{ "type": "text", "lines": ["10 (base)", "= 12"] }] });
        for lines in [json!(["10 (base)"]), json!(["10 (base)", "= 15"]), json!(["10 (from items)", "= 12"])] {
            let (shown, found) = settle(pob.clone(), &part(lines));
            assert_eq!((shown, found.len()), (pob.clone(), 1));
        }
        assert_eq!(settle(pob.clone(), &part(json!(["10 (base)", "= 12"]))).0, part(json!(["10 (base)", "= 12"])));
    }

    #[test]
    fn a_colour_is_no_number() {
        assert!(same_text("^71,234.5 (^xE0503010%^7)", "^71,234.4 (^xE0503010%^7)"));
        assert!(!same_text("^712", "^x3F6DB312"));
        assert!(!same_text("^712%", "^714%"));
        assert!(!same_text("^", "1"));
    }
}
