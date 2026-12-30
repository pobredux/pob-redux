use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use redux_core::{parse_build_xml, Game};
pub use redux_engine::bridge::scores_stat;
use redux_engine::bridge::{self, Handler};
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

use crate::{Error, Result};

/// Developer switch: `POB_REDUX_ENGINE=native` lets the native engine answer the methods it has.
pub fn enabled() -> bool {
    std::env::var("POB_REDUX_ENGINE").is_ok_and(|v| v.eq_ignore_ascii_case("native"))
}

enum Boot {
    Running,
    Ready(Arc<ReduxEngine>),
    Failed,
}

/// The native engine beside PoB. PoB holds the build; this one follows it by revision.
pub struct Hybrid {
    game: Game,
    boot: Arc<(Mutex<Boot>, Condvar)>,
    synced: Mutex<Option<Value>>,
}

impl Hybrid {
    pub fn game(&self) -> Game {
        self.game
    }

    /// Boots in the background; PoB answers alone until it is ready.
    pub fn start(game: Game, pob_root: &Path) -> Self {
        let boot = Arc::new((Mutex::new(Boot::Running), Condvar::new()));
        let (shared, root) = (boot.clone(), pob_root.to_path_buf());
        let spawned = std::thread::Builder::new().name("redux-engine-boot".into()).stack_size(16 * 1024 * 1024).spawn(move || {
            let t0 = Instant::now();
            let booted = std::panic::catch_unwind(|| ReduxEngine::boot_from_pob_root(game, &root));
            let outcome = match booted {
                Ok(Ok(engine)) => {
                    log::info!("native engine booted in {} ms", t0.elapsed().as_millis());
                    Boot::Ready(Arc::new(engine))
                }
                Ok(Err(e)) => {
                    log::error!("native engine boot failed: {e}");
                    Boot::Failed
                }
                Err(_) => {
                    log::error!("native engine boot panicked");
                    Boot::Failed
                }
            };
            *shared.0.lock().unwrap() = outcome;
            shared.1.notify_all();
        });
        if let Err(e) = spawned {
            log::error!("native engine boot thread: {e}");
            *boot.0.lock().unwrap() = Boot::Failed;
        }
        Self { game, boot, synced: Mutex::new(None) }
    }

    /// Blocks until the boot ends; true when the engine can answer.
    pub fn wait_ready(&self) -> bool {
        let mut boot = self.boot.0.lock().unwrap();
        while matches!(*boot, Boot::Running) {
            boot = self.boot.1.wait(boot).unwrap();
        }
        matches!(*boot, Boot::Ready(_))
    }

    pub fn is_ready(&self) -> bool {
        self.engine().is_some()
    }

    fn engine(&self) -> Option<Arc<ReduxEngine>> {
        match &*self.boot.0.lock().unwrap() {
            Boot::Ready(engine) => Some(engine.clone()),
            _ => None,
        }
    }

    /// Answers a method, using PoB (`pob`) for what the native engine does not have or fails at.
    pub fn call(&self, method: &str, params: &Value, pob: impl Fn(&str, &Value) -> Result<Value>) -> Result<Value> {
        let (Some(handler), Some(engine)) = (bridge::handler(method), self.engine()) else { return pob(method, params) };
        match handler {
            Handler::Native(_) | Handler::Asking(_) => self.native(&engine, handler, params, None, &pob).or_else(|e| {
                log::warn!("native {method} failed, PoB answers: {e}");
                pob(method, params)
            }),
            Handler::Overlay(_) => {
                let answer = pob(method, params)?;
                self.native(&engine, handler, params, Some(answer.clone()), &pob).or_else(|e| {
                    log::warn!("native {method} failed, PoB answers: {e}");
                    Ok(answer)
                })
            }
        }
    }

    /// As `call`, with a native failure returned instead of hidden behind PoB's answer.
    pub fn call_strict(&self, method: &str, params: &Value, pob: impl Fn(&str, &Value) -> Result<Value>) -> Result<Value> {
        let handler = bridge::handler(method).ok_or_else(|| Error::Other(format!("the native engine has no {method}")))?;
        let engine = self.engine().ok_or_else(|| Error::Other("the native engine is not ready".into()))?;
        let answer = match handler {
            Handler::Native(_) | Handler::Asking(_) => None,
            Handler::Overlay(_) => Some(pob(method, params)?),
        };
        self.native(&engine, handler, params, answer, &pob)
    }

    fn native(
        &self,
        engine: &ReduxEngine,
        handler: Handler,
        params: &Value,
        answer: Option<Value>,
        pob: &impl Fn(&str, &Value) -> Result<Value>,
    ) -> Result<Value> {
        let run = || -> Result<Value> {
            self.follow(engine, pob)?;
            match handler {
                Handler::Native(f) => f(engine, params),
                Handler::Overlay(f) => f(engine, params, answer.unwrap_or_default()),
                Handler::Asking(f) => f(engine, params, &|method, params| {
                    let answer = if method == bridge::RESYNC { self.follow(engine, pob).map(|()| Value::Null) } else { pob(method, params) };
                    answer.map_err(|e| redux_core::Error::Backend(e.to_string()))
                }),
            }
            .map_err(|e| Error::Other(e.to_string()))
        };
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err(Error::Other("the native engine panicked".into())))
    }

    fn follow(&self, engine: &ReduxEngine, pob: &impl Fn(&str, &Value) -> Result<Value>) -> Result<()> {
        // PoB's own thread can wait for this lock, so it is never held while PoB is asked.
        let synced = || self.synced.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let held = synced().clone();
            let rev = pob("build_rev", &Value::Null)?;
            if held.as_ref() == Some(&rev) {
                return Ok(());
            }
            let saved = pob("save_build_xml", &json!({ "reuseItems": true }))?;
            let xml = saved["xml"].as_str().ok_or_else(|| Error::Other("PoB returned no build XML".into()))?;
            let build = parse_build_xml(xml).map_err(|e| Error::Other(e.to_string()))?;
            let mut now = synced();
            if *now == held {
                engine.set_build(build).map_err(|e| Error::Other(e.to_string()))?;
                *now = Some(rev);
                return Ok(());
            }
        }
    }
}
