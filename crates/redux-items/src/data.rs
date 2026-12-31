use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::sync::{Arc, OnceLock};

use rustc_hash::FxHashMap;
use serde::Deserialize;

use crate::item::Item;
use crate::parser::{Parsed, Parser};
use crate::pattern;
use crate::val::Val;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Game {
    Poe1,
    Poe2,
}

#[derive(Debug)]
pub struct Base {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub sub_type: Option<String>,
    pub tags: BTreeSet<String>,
    pub implicit: Option<String>,
    pub level: Option<f64>,
    pub str_req: f64,
    pub dex_req: f64,
    pub int_req: f64,
    pub raw: Val,
}

impl Base {
    fn new(key: &str, raw: &Val) -> Self {
        let text = |k: &str| raw.get(k).as_str().map(str::to_string);
        let req = |k: &str| raw.get("req").get(k).as_num().unwrap_or(0.0);
        Base {
            id: text("baseId").unwrap_or_else(|| key.to_string()),
            name: text("name").unwrap_or_else(|| key.to_string()),
            kind: text("type").unwrap_or_default(),
            sub_type: text("subType"),
            tags: raw.get("tags").strings().into_iter().collect(),
            implicit: text("implicit"),
            level: raw.get("req").get("level").as_num(),
            str_req: req("str"),
            dex_req: req("dex"),
            int_req: req("int"),
            raw: raw.clone(),
        }
    }

    pub fn has(&self, key: &str) -> bool {
        self.raw.has(key)
    }

    pub fn tag(&self, tag: &str) -> bool {
        self.tags.contains(tag)
    }

    pub fn implicit_lines(&self) -> impl Iterator<Item = &str> {
        self.implicit.as_deref().unwrap_or("").split('\n').filter(|l| !l.is_empty())
    }

    pub fn num(&self, group: &str, key: &str) -> f64 {
        self.raw.get(group).get(key).as_num().unwrap_or(0.0)
    }

    pub fn is_caster_weapon(&self) -> bool {
        self.tag("wand") || self.tag("staff") || self.tag("sceptre")
    }
}

#[derive(Debug, Default)]
pub struct Affix {
    pub id: String,
    pub lines: Vec<String>,
    pub affix: String,
    pub group: String,
    pub kind: Option<String>,
    pub level: f64,
    pub mod_tags: Vec<String>,
    pub stat_order: Vec<f64>,
    pub weight_key: Vec<String>,
    pub weight_val: Vec<f64>,
    pub weight_multiplier_key: Vec<String>,
    pub weight_multiplier_val: Vec<f64>,
    pub unscalable: bool,
    pub raw: Val,
}

fn numbers(v: &Val) -> Vec<f64> {
    v.items().iter().map(|n| n.as_num().unwrap_or(0.0)).collect()
}

impl Affix {
    pub fn new(id: &str, raw: &Val) -> Self {
        let text = |k: &str| raw.get(k).as_str().unwrap_or("").to_string();
        Affix {
            id: id.to_string(),
            lines: raw.strings(),
            affix: text("affix"),
            group: text("group"),
            kind: raw.get("type").as_str().map(str::to_string),
            level: raw.get("level").as_num().unwrap_or(0.0),
            mod_tags: raw.get("modTags").strings(),
            stat_order: numbers(raw.get("statOrder")),
            weight_key: raw.get("weightKey").strings(),
            weight_val: numbers(raw.get("weightVal")),
            weight_multiplier_key: raw.get("weightMultiplierKey").strings(),
            weight_multiplier_val: numbers(raw.get("weightMultiplierVal")),
            unscalable: raw.get("unscalable").truthy(),
            raw: raw.clone(),
        }
    }

    pub fn is(&self, kind: &str) -> bool {
        self.kind.as_deref() == Some(kind)
    }
}

pub type Pool = BTreeMap<String, Arc<Affix>>;

#[derive(Debug)]
pub struct RuneMod {
    pub lines: Vec<String>,
    pub stat_order: Vec<f64>,
    pub kind: String,
    pub bonded: Option<(Vec<String>, Vec<f64>)>,
    pub level: f64,
    pub raw: Val,
}

#[derive(Debug)]
pub struct RareLike {
    pub affixes: Arc<Pool>,
    pub base_tags: Vec<BTreeSet<String>>,
    pub prefix_limit: f64,
    pub suffix_limit: f64,
    pub ignore_mod_type: bool,
    pub raw: Val,
}

#[derive(Clone, Debug, Default)]
pub struct Scaling {
    pub scalable: bool,
    pub precision: Option<f64>,
    pub display: Option<i32>,
    pub if_required: bool,
    pub formats: Vec<String>,
}

#[derive(Default)]
pub struct StatOrders {
    pub exact: FxHashMap<String, f64>,
    pub normalised: FxHashMap<String, f64>,
}

pub struct ItemData {
    pub game: Game,
    pub parser: Parser,
    pub bases: BTreeMap<String, Arc<Base>>,
    pub bases_by_name: BTreeMap<String, Vec<Arc<Base>>>,
    names_by_length: Vec<String>,
    pub pools: BTreeMap<String, Arc<Pool>>,
    pub runes: BTreeMap<String, BTreeMap<String, RuneMod>>,
    pub rare_like: BTreeMap<String, Arc<RareLike>>,
    pub scaling: FxHashMap<String, Vec<Scaling>>,
    pub rest: Val,
    pub default_quality: f64,
    pub default_range: f64,
    stat_orders: OnceLock<StatOrders>,
    uniques: OnceLock<BTreeMap<String, Item>>,
    rares: OnceLock<BTreeMap<String, Item>>,
    viscera: OnceLock<BTreeMap<String, Item>>,
    titles: OnceLock<BTreeMap<String, String>>,
    trade_templates: OnceLock<crate::trade::Templates>,
}

#[derive(Deserialize)]
struct RawData {
    parser: Parser,
    bases: BTreeMap<String, Val>,
    #[serde(default, rename = "basesByName")]
    bases_by_name: BTreeMap<String, Vec<String>>,
    pools: Val,
    #[serde(rename = "modScalability")]
    scaling: BTreeMap<String, Val>,
    #[serde(flatten)]
    rest: Val,
}

fn format_precision(format: &str) -> Option<(f64, Option<i32>, bool)> {
    Some(match format {
        "divide_by_two_0dp" => (2.0, Some(0), true),
        "divide_by_three" => (3.0, None, false),
        "divide_by_four" => (4.0, None, false),
        "divide_by_five" => (5.0, None, false),
        "divide_by_six" => (6.0, None, false),
        "divide_by_ten_0dp" | "divide_by_twenty_then_double_0dp" => (10.0, Some(0), false),
        "divide_by_ten_1dp" | "locations_to_metres" => (10.0, Some(1), false),
        "divide_by_ten_1dp_if_required" => (10.0, Some(1), true),
        "divide_by_twelve" => (12.0, None, false),
        "divide_by_fifteen_0dp" => (15.0, Some(0), false),
        "divide_by_twenty" => (20.0, None, false),
        "divide_by_one_hundred" | "divide_by_one_hundred_and_negate" => (100.0, None, false),
        "divide_by_one_hundred_0dp" => (100.0, Some(0), false),
        "divide_by_one_hundred_1dp" => (100.0, Some(1), false),
        "divide_by_one_hundred_2dp" => (100.0, Some(2), false),
        "divide_by_one_hundred_2dp_if_required" => (100.0, Some(2), true),
        "divide_by_one_thousand" | "milliseconds_to_seconds" | "milliseconds_to_seconds_halved" => (1000.0, None, false),
        "divide_by_ten_thousand_1dp" => (10000.0, Some(1), false),
        "per_minute_to_per_second" => (60.0, None, false),
        "per_minute_to_per_second_0dp" => (60.0, Some(0), false),
        "per_minute_to_per_second_1dp" => (60.0, Some(1), false),
        "per_minute_to_per_second_2dp" => (60.0, Some(2), false),
        "per_minute_to_per_second_2dp_if_required" => (60.0, Some(2), true),
        "milliseconds_to_seconds_0dp" => (1000.0, Some(0), false),
        "milliseconds_to_seconds_1dp" => (1000.0, Some(1), false),
        "milliseconds_to_seconds_2dp" => (1000.0, Some(2), false),
        "milliseconds_to_seconds_2dp_if_required" => (1000.0, Some(2), true),
        "deciseconds_to_seconds" => (10.0, None, false),
        _ => return None,
    })
}

fn scaling(raw: &Val) -> Scaling {
    let mut out = Scaling { scalable: raw.get("isScalable").truthy(), formats: raw.get("formats").strings(), ..Default::default() };
    for format in &out.formats {
        if let Some((precision, display, if_required)) = format_precision(format) {
            out.precision = Some(precision);
            out.display = display.or(out.display);
            out.if_required |= if_required;
        }
    }
    out
}

fn pool(raw: &Val) -> Pool {
    raw.entries().map(|(id, m)| (id.to_string(), Arc::new(Affix::new(id, m)))).collect()
}

const POE1_ITEM_POOLS: [&str; 8] = ["Explicit", "ItemExclusive", "Corrupted", "Delve", "Synthesis", "Scourge", "Eldritch", "Mercenary"];

pub fn normalise_mod_line(line: &str) -> String {
    let text = pattern::gsub(line, "%d+%.?%d*", "#");
    let text = pattern::gsub(&text, "%(%-?#%-#%)", "#");
    text.to_ascii_lowercase().replace('\n', " ")
}

impl ItemData {
    pub fn from_json(text: &[u8]) -> Result<Self, String> {
        let raw: RawData = serde_json::from_slice(text).map_err(|e| e.to_string())?;
        let game = if raw.bases_by_name.is_empty() { Game::Poe1 } else { Game::Poe2 };
        let bases: BTreeMap<String, Arc<Base>> = raw.bases.iter().map(|(k, v)| (k.clone(), Arc::new(Base::new(k, v)))).collect();
        let bases_by_name: BTreeMap<String, Vec<Arc<Base>>> = match game {
            Game::Poe1 => bases.iter().map(|(k, b)| (k.clone(), vec![b.clone()])).collect(),
            Game::Poe2 => raw
                .bases_by_name
                .iter()
                .map(|(name, ids)| (name.clone(), ids.iter().filter_map(|id| bases.get(id).cloned()).collect::<Vec<_>>()))
                .filter(|(_, list)| !list.is_empty())
                .collect(),
        };
        let mut names_by_length: Vec<String> = bases_by_name.keys().cloned().collect();
        names_by_length.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));

        let mut pools: BTreeMap<String, Arc<Pool>> = BTreeMap::new();
        let mut runes = BTreeMap::new();
        for (name, mods) in raw.pools.entries() {
            if name == "Runes" {
                runes = rune_table(mods);
            } else {
                pools.insert(name.to_string(), Arc::new(pool(mods)));
            }
        }
        if game == Game::Poe1 {
            let mut item = Pool::new();
            for name in POE1_ITEM_POOLS {
                if let Some(part) = pools.get(name) {
                    item.extend(part.iter().map(|(k, v)| (k.clone(), v.clone())));
                }
            }
            pools.insert("Item".into(), Arc::new(item));
            let vestigial: Pool = pools
                .get("ItemExclusive")
                .into_iter()
                .flat_map(|p| p.iter())
                .filter(|(id, _)| id.starts_with("Divergent"))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();
            pools.insert("Vestigial".into(), Arc::new(vestigial));
        }
        let rare_like = rare_like(&raw.rest, &pools);
        Ok(ItemData {
            game,
            parser: raw.parser,
            bases,
            bases_by_name,
            names_by_length,
            pools,
            runes,
            rare_like,
            scaling: raw.scaling.iter().map(|(k, v)| (k.clone(), v.items().iter().map(scaling).collect())).collect(),
            rest: raw.rest,
            default_quality: 20.0,
            default_range: 0.5,
            stat_orders: OnceLock::new(),
            uniques: OnceLock::new(),
            rares: OnceLock::new(),
            viscera: OnceLock::new(),
            titles: OnceLock::new(),
            trade_templates: OnceLock::new(),
        })
    }

    pub fn from_compressed(bytes: &[u8]) -> Result<Self, String> {
        let mut text = Vec::new();
        zstd::Decoder::new(bytes).and_then(|mut d| d.read_to_end(&mut text)).map_err(|e| e.to_string())?;
        Self::from_json(&text)
    }

    /// The item data this crate carries, made from the game export and PoB's tables by tools/dump.lua.
    pub fn shipped(game: Game) -> Result<Self, String> {
        Self::from_compressed(match game {
            Game::Poe1 => include_bytes!("../data/poe1.json.zst"),
            Game::Poe2 => include_bytes!("../data/poe2.json.zst"),
        })
    }

    pub fn is_poe2(&self) -> bool {
        self.game == Game::Poe2
    }

    pub fn parse(&self, line: &str) -> Arc<Parsed> {
        self.parser.parse(line)
    }

    pub fn base_named(&self, name: &str) -> Option<&Arc<Base>> {
        let list = self.bases_by_name.get(name).or_else(|| self.bases_by_name.get(&*pattern::gsub(name, " %(.+%)$", "")))?;
        list.first()
    }

    pub fn base_within(&self, name: &str) -> Option<(&str, usize)> {
        self.names_by_length.iter().find_map(|base| name.find(base.as_str()).map(|at| (base.as_str(), at)))
    }

    pub fn pool(&self, name: &str) -> Option<&Arc<Pool>> {
        self.pools.get(name)
    }

    pub fn affix_pool(&self, base: &Base) -> Option<Arc<Pool>> {
        if self.game == Game::Poe1 {
            if let Some(found) = base.sub_type.as_ref().and_then(|sub| self.pools.get(&format!("{}{sub}", base.kind))) {
                return Some(found.clone());
            }
        }
        self.pools.get(&base.kind).or_else(|| self.pools.get("Item")).cloned()
    }

    pub fn stat_orders(&self) -> &StatOrders {
        self.stat_orders.get_or_init(|| {
            let mut out = StatOrders::default();
            let name = if self.is_poe2() { "Exclusive" } else { "ItemExclusive" };
            for affix in self.pools.get(name).into_iter().flat_map(|p| p.values()) {
                for (line, order) in affix.lines.iter().zip(&affix.stat_order) {
                    let exact = line.to_ascii_lowercase().replace('\n', " ");
                    let least = |slot: &mut f64| *slot = slot.min(*order);
                    least(out.exact.entry(exact).or_insert(f64::INFINITY));
                    least(out.normalised.entry(normalise_mod_line(line)).or_insert(f64::INFINITY));
                }
            }
            out
        })
    }

    pub fn trade_templates(&self) -> &crate::trade::Templates {
        self.trade_templates.get_or_init(|| crate::trade::Templates::new(self))
    }

    pub fn uniques(&self) -> &BTreeMap<String, Item> {
        self.uniques.get_or_init(|| crate::db::load_uniques(self))
    }

    pub fn rares(&self) -> &BTreeMap<String, Item> {
        self.rares.get_or_init(|| crate::db::load_rares(self))
    }

    pub fn viscera(&self) -> &BTreeMap<String, Item> {
        self.viscera.get_or_init(|| crate::db::load_viscera(self))
    }

    pub fn unique_titled(&self, title: &str) -> Option<&Item> {
        let titles = self.titles.get_or_init(|| {
            let titled = |(name, item): (&String, &Item)| Some((item.title.as_ref()?.to_ascii_lowercase(), name.clone()));
            self.uniques().iter().filter_map(titled).collect()
        });
        self.uniques().get(titles.get(title)?)
    }
}

fn rune_table(raw: &Val) -> BTreeMap<String, BTreeMap<String, RuneMod>> {
    raw.entries()
        .map(|(name, slots)| {
            let slots = slots
                .entries()
                .map(|(slot, m)| {
                    let bonded = m.get("bonded");
                    let rune = RuneMod {
                        lines: m.strings(),
                        stat_order: numbers(m.get("statOrder")),
                        kind: m.get("type").as_str().unwrap_or("").to_string(),
                        bonded: bonded.is_table().then(|| (bonded.strings(), numbers(bonded.get("statOrder")))),
                        level: m.get("levelReq").as_num().unwrap_or(0.0),
                        raw: m.clone(),
                    };
                    (slot.to_string(), rune)
                })
                .collect();
            (name.to_string(), slots)
        })
        .collect()
}

fn rare_like(rest: &Val, pools: &BTreeMap<String, Arc<Pool>>) -> BTreeMap<String, Arc<RareLike>> {
    let veiled = pool(rest.get("veiledMods"));
    rest.get("rareLikeUniques")
        .entries()
        .map(|(title, raw)| {
            let mut affixes = Pool::new();
            for id in raw.get("ids").strings() {
                let found = veiled.get(&id).or_else(|| pools.values().find_map(|p| p.get(&id)));
                if let Some(found) = found {
                    affixes.insert(id, found.clone());
                }
            }
            let entry = RareLike {
                affixes: Arc::new(affixes),
                base_tags: raw.get("baseTags").items().iter().map(|t| t.strings().into_iter().collect()).collect(),
                prefix_limit: raw.get("prefixLimit").as_num().unwrap_or(0.0),
                suffix_limit: raw.get("suffixLimit").as_num().unwrap_or(0.0),
                ignore_mod_type: raw.get("ignoreModType").truthy(),
                raw: raw.clone(),
            };
            (title.to_string(), Arc::new(entry))
        })
        .collect()
}
