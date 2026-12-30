use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{Game, Result};

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackendMode {
    Lua,
    Hybrid,
    Native,
}

pub trait EngineBackend {
    fn game(&self) -> Game;
    fn mode(&self) -> BackendMode;
    fn uptime_ms(&self) -> u128;
    fn method_names(&self) -> Result<Vec<String>>;
    fn call(&self, method: &str, params: &Value) -> Result<Value>;

    fn hold_idle_work(&self) -> bool {
        false
    }

    fn idle_step(&self) -> bool {
        false
    }
}
