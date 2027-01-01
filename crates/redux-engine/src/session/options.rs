use redux_core::Result;
use serde_json::{json, Value};

use super::{failed, Method, Session};

pub(super) const METHODS: &[(&str, Method)] = &[("get_app_options", get), ("set_app_options", set)];

#[derive(Clone, Debug)]
pub(super) struct AppOptions {
    shows_thousands: bool,
    thousands: String,
    decimal: String,
    pub gem_quality: f64,
    pub level: f64,
    pub affix_quality: f64,
    pub campaign_rewards: Option<String>,
}

impl Default for AppOptions {
    fn default() -> Self {
        Self { shows_thousands: true, thousands: ",".into(), decimal: ".".into(), gem_quality: 0.0, level: 1.0, affix_quality: 0.5, campaign_rewards: None }
    }
}

fn get(session: &mut Session, _: &Value) -> Result<Value> {
    let own = &session.options;
    Ok(json!({ "options": {
        "showThousandsSeparators": own.shows_thousands,
        "thousandsSeparator": own.thousands,
        "decimalSeparator": own.decimal,
        "defaultGemQuality": own.gem_quality,
        "defaultCharLevel": own.level,
        "defaultItemAffixQuality": own.affix_quality,
        "campaignRewards": own.campaign_rewards,
    } }))
}

fn set(session: &mut Session, params: &Value) -> Result<Value> {
    fn asked<T>(params: &Value, name: &str, kind: &str, read: impl Fn(&Value) -> Option<T>) -> Result<Option<T>> {
        match &params[name] {
            Value::Null => Ok(None),
            value => read(value).map(Some).ok_or_else(|| failed(format!("{name} must be a {kind}"))),
        }
    }
    let text = |value: &Value| value.as_str().map(str::to_string);
    let mut own = session.options.clone();
    own.shows_thousands = asked(params, "showThousandsSeparators", "boolean", Value::as_bool)?.unwrap_or(own.shows_thousands);
    own.thousands = asked(params, "thousandsSeparator", "string", text)?.unwrap_or(own.thousands);
    own.decimal = asked(params, "decimalSeparator", "string", text)?.unwrap_or(own.decimal);
    own.gem_quality = asked(params, "defaultGemQuality", "number", Value::as_f64)?.unwrap_or(own.gem_quality);
    own.level = asked(params, "defaultCharLevel", "number", Value::as_f64)?.unwrap_or(own.level);
    own.affix_quality = asked(params, "defaultItemAffixQuality", "number", Value::as_f64)?.unwrap_or(own.affix_quality);
    own.campaign_rewards = asked(params, "campaignRewards", "string", text)?.or(own.campaign_rewards);
    session.options = own;
    get(session, params)
}
