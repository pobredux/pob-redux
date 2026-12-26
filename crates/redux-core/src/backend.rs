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

pub trait NativeHandler {
    fn handles(&self, method: &str) -> bool;
    fn handled_methods(&self) -> &[&'static str];
    fn call(&self, method: &str, params: &Value) -> Result<Value>;
}

pub struct HybridRouter<N, F> {
    native: N,
    fallback: F,
}

impl<N, F> HybridRouter<N, F> {
    pub fn new(native: N, fallback: F) -> Self {
        Self { native, fallback }
    }

    pub fn native(&self) -> &N {
        &self.native
    }

    pub fn fallback(&self) -> &F {
        &self.fallback
    }
}

impl<N: NativeHandler, F: EngineBackend> EngineBackend for HybridRouter<N, F> {
    fn game(&self) -> Game {
        self.fallback.game()
    }

    fn mode(&self) -> BackendMode {
        BackendMode::Hybrid
    }

    fn uptime_ms(&self) -> u128 {
        self.fallback.uptime_ms()
    }

    fn method_names(&self) -> Result<Vec<String>> {
        let mut names = self.fallback.method_names()?;
        for &m in self.native.handled_methods() {
            if !names.iter().any(|existing| existing == m) {
                names.push(m.to_string());
            }
        }
        names.sort();
        Ok(names)
    }

    fn call(&self, method: &str, params: &Value) -> Result<Value> {
        if self.native.handles(method) {
            return self.native.call(method, params);
        }
        self.fallback.call(method, params)
    }

    fn hold_idle_work(&self) -> bool {
        self.fallback.hold_idle_work()
    }

    fn idle_step(&self) -> bool {
        self.fallback.idle_step()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct DummyNative;
    impl NativeHandler for DummyNative {
        fn handles(&self, method: &str) -> bool {
            method == "ping_native"
        }
        fn handled_methods(&self) -> &[&'static str] {
            &["ping_native"]
        }
        fn call(&self, _method: &str, _params: &Value) -> Result<Value> {
            Ok(json!({ "source": "native" }))
        }
    }

    struct DummyFallback;
    impl EngineBackend for DummyFallback {
        fn game(&self) -> Game {
            Game::Poe2
        }
        fn mode(&self) -> BackendMode {
            BackendMode::Lua
        }
        fn uptime_ms(&self) -> u128 {
            42
        }
        fn method_names(&self) -> Result<Vec<String>> {
            Ok(vec!["ping_lua".into()])
        }
        fn call(&self, method: &str, _params: &Value) -> Result<Value> {
            Ok(json!({ "source": "lua", "method": method }))
        }
    }

    #[test]
    fn hybrid_router_prefers_native_then_falls_back() {
        let router = HybridRouter::new(DummyNative, DummyFallback);
        assert_eq!(router.mode(), BackendMode::Hybrid);
        assert_eq!(router.call("ping_native", &Value::Null).unwrap()["source"], "native");
        assert_eq!(router.call("ping_lua", &Value::Null).unwrap()["source"], "lua");
        assert_eq!(router.method_names().unwrap(), vec!["ping_lua", "ping_native"]);
    }
}
