//! The leagues of the trade site and the prices of its currencies.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{SystemTime, UNIX_EPOCH};

use redux_core::{Game, Result};
use serde_json::{json, Map, Value};

use super::{failed, lua_number, realm, text, Method, Session};

pub(in crate::session) const METHODS: &[(&str, Method)] = &[("trade_leagues", leagues), ("trade_rates", rates)];

const DIVINE: &str = "Metadata/Items/Currency/CurrencyModValues";
const CHAOS: &str = "Metadata/Items/Currency/CurrencyRerollRare";
const HOUR: u64 = 60 * 60;
const RATES_LAST: u64 = 61 * 60;

/// Reads the page at an address for the session.
pub type Fetch = Box<dyn Fn(&str) -> std::result::Result<String, String> + Send + Sync>;

/// The price of each currency in divines, by league.
type Prices = BTreeMap<String, BTreeMap<String, f64>>;

#[derive(Default)]
pub(super) struct Rates {
    known: BTreeMap<String, (u64, Prices)>,
    /// The realm and league that prices are read in.
    pub(super) of: (String, String),
}

impl Rates {
    fn league(&self) -> Option<&BTreeMap<String, f64>> {
        self.known.get(&self.of.0)?.1.get(&self.of.1)
    }

    pub(super) fn in_divines(&self, currency: &str, amount: f64) -> Option<f64> {
        Some(amount * self.league()?.get(currency)?)
    }
}

impl Session {
    /// Gives the session a way to read pages. Without one, leagues and rates cannot be read.
    pub fn set_fetch(&mut self, fetch: Fetch) {
        self.trader.fetch = Some(fetch);
    }

    fn fetched(&self, url: &str) -> std::result::Result<String, String> {
        self.trader.fetch.as_ref().map_or_else(|| Err("download failed".into()), |fetch| fetch(url))
    }

    fn site_api(&self) -> &'static str {
        if self.game() == Game::Poe2 { "https://www.pathofexile.com/api/trade2" } else { "https://www.pathofexile.com/api/trade" }
    }
}

fn leagues(session: &mut Session, params: &Value) -> Result<Value> {
    let page = session.fetched(&format!("{}/data/leagues", session.site_api())).map_err(failed)?;
    let page: Value = serde_json::from_str(&page).unwrap_or_default();
    let wanted = (!params["realm"].is_null()).then(|| realm(session.game(), &params["realm"]));
    let mut seen = BTreeSet::new();
    let rows = page["result"].as_array().into_iter().flatten().filter_map(|own| {
        let id = own["id"].as_str().filter(|_| wanted.is_none_or(|wanted| own["realm"] == wanted))?;
        seen.insert(id.to_string()).then(|| json!({ "id": id, "text": own["text"].as_str().unwrap_or(id), "realm": own["realm"] }))
    });
    let rows: Vec<Value> = rows.collect();
    if rows.is_empty() { Err(failed("league list unavailable")) } else { Ok(json!({ "leagues": rows })) }
}

/// Prices from the last whole hour of the game's currency exchange.
fn prices(short: &BTreeMap<&str, &str>, page: &Value) -> Option<Prices> {
    let mut best: BTreeMap<String, BTreeMap<&str, (bool, f64, f64)>> = BTreeMap::new();
    for own in page["markets"].as_array()? {
        let league = best.entry(own["league"].as_str()?.to_string()).or_default();
        let (mut from, mut to) = (own["market_pair"][0].as_str()?, own["market_pair"][1].as_str()?);
        if [DIVINE, CHAOS].contains(&from) && to != DIVINE {
            std::mem::swap(&mut from, &mut to);
        }
        let Some(name) = short.get(from).filter(|_| [DIVINE, CHAOS].contains(&to)) else { continue };
        let ratio = |of: &str| own["lowest_ratio"][of].as_f64();
        let (from_ratio, to_ratio) = (ratio(from)?, ratio(to)?);
        if from_ratio == 0.0 {
            continue;
        }
        let stock = own["highest_stock"][from].as_f64()?;
        if league.get(name).is_none_or(|own| own.2 < stock) {
            league.insert(name, (to == DIVINE, to_ratio / from_ratio, stock));
        }
    }
    let chaos = short.get(CHAOS).copied().unwrap_or_default();
    let in_divines = |league: BTreeMap<&str, (bool, f64, f64)>| {
        let of_chaos = league.get(chaos).filter(|own| own.0).map(|own| own.1);
        let priced = league.iter().filter_map(|(name, own)| Some((name.to_string(), if own.0 { own.1 } else { own.1 * of_chaos? })));
        let mut out: BTreeMap<String, f64> = priced.collect();
        if !out.is_empty() {
            out.insert("divine".into(), 1.0);
        }
        out
    };
    Some(best.into_iter().map(|(name, league)| (name, in_divines(league))).filter(|own| !own.1.is_empty()).collect())
}

impl Session {
    fn read_prices(&self, realm: &str, now: u64) -> std::result::Result<Prices, String> {
        let page = self.fetched(&format!("{}/data/static", self.site_api())).map_err(|e| format!("Error: {e}"))?;
        let names: Value = serde_json::from_str(&page).map_err(|_| "Could not decode static trade data")?;
        let part = if realm == "pc" { String::new() } else { format!("/{realm}") };
        let hour = (now / HOUR).saturating_sub(1) * HOUR;
        let page = self.fetched(&format!("https://web.poecdn.com/api/currency-exchange{part}/{hour}")).map_err(|e| format!("Error: {e}"))?;
        let page: Value = serde_json::from_str(&page).map_err(|_| "Malformed CX API response")?;
        if !page["error"].is_null() {
            return Err(format!("CX error: {}", page["error"]["message"].as_str().unwrap_or_default()));
        }
        let unreadable = || "Failed to process CX response".to_string();
        let words = self.engine.words().trade().map_err(|_| unreadable())?;
        let by_name: BTreeMap<&str, &str> = words.currencies.iter().map(|(id, name)| (name.as_str(), id.as_str())).collect();
        let entries = names["result"][0]["entries"].as_array().ok_or_else(unreadable)?;
        let short = entries.iter().filter_map(|own| Some((*by_name.get(own["text"].as_str()?)?, own["id"].as_str().filter(|id| *id != "sep")?)));
        prices(&short.collect(), &page).ok_or_else(unreadable)
    }
}

fn rates(session: &mut Session, params: &Value) -> Result<Value> {
    let league = text(params, "league").ok_or_else(|| failed("params.league is required"))?;
    let realm = realm(session.game(), &params["realm"]).to_string();
    session.trader().rates.of = (realm.clone(), league.into());
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |own| own.as_secs());
    let mut notice = None;
    if session.trader.rates.known.get(&realm).is_none_or(|own| now.saturating_sub(own.0) >= RATES_LAST) {
        match session.read_prices(&realm, now) {
            Ok(own) => {
                session.trader.rates.known.insert(realm, (now, own));
            }
            Err(e) => notice = Some(e),
        }
    }
    let known: Map<String, Value> = session.trader.rates.league().into_iter().flatten().filter(|own| own.1.is_finite()).map(|(name, own)| (name.clone(), lua_number(*own))).collect();
    Ok(json!({ "rates": (!known.is_empty()).then_some(known), "notice": notice }))
}
