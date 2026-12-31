use redux_items::data::ItemData;
use redux_items::item::Item;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut args = std::env::args().skip(1);
    let data = ItemData::from_json(&std::fs::read(args.next().ok_or("data")?)?)?;
    let what = args.next().ok_or("name or file")?;
    let mut item = match data.uniques().get(&what).or_else(|| data.rares().get(&what)) {
        Some(item) => item.clone(),
        None => Item::from_raw(&data, &std::fs::read_to_string(what)?),
    };
    println!("{}", item.write(&data));
    Ok(())
}
