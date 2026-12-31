use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Instant;

use redux_core::{parse_build_xml, Game};
pub use redux_engine::bridge::scores_stat;
use redux_engine::bridge::{self, guard, Handler};
use redux_engine::ReduxEngine;
use serde_json::{json, Value};

use crate::{Error, Result};

#[cfg(all(not(test), panic = "abort"))]
compile_error!("a panic in the native engine must unwind, so that PoB can answer instead");

/// `POB_REDUX_ENGINE` set to `native` or `pob` decides, whatever the app's setting says.
pub fn forced() -> Option<bool> {
    let value = std::env::var("POB_REDUX_ENGINE").ok()?;
    match value.trim().to_ascii_lowercase().as_str() {
        "native" => Some(true),
        "pob" => Some(false),
        _ => None,
    }
}

/// Tools compare with plain PoB unless the environment asks for the native engine.
pub fn enabled() -> bool {
    forced() == Some(true)
}

/// Native methods that PoB answers all the same. Add a name to hand a method back to PoB.
const POB_ANSWERS: &[&str] = &[
    "calc_cell_breakdown",
    "calc_sections",
    "get_sidebar",
    "get_stats",
    "item_tooltip",
    "preview_item",
    "sidebar_breakdown",
    "stat_breakdown",
];

/// The native engine stays off for the rest of the session after this many panics.
const MAX_PANICS: usize = 3;

enum Boot {
    Running,
    Ready(Arc<ReduxEngine>),
    Failed,
}

/// Edits that read nothing of PoB's Calcs pass or item calculator, so PoB may put those off.
const EDITS: &[&str] = &[
    "equip_item",
    "select_mastery",
    "select_node_option",
    "set_config",
    "set_gem",
    "set_level",
    "set_level_auto",
    "set_main_skill",
    "switch_attribute",
    "tree_click",
    "tree_redo",
    "tree_undo",
    "unequip_item",
];

/// Reads the app makes after each edit, which need nothing that was put off.
const READS: &[&str] = &["build_rev", "get_build", "get_sidebar", "get_skills", "get_stats", "get_tree_state", "list_classes", "list_specs", "ping", "version"];

/// Methods that need PoB's item calculator at most, and nothing else that was put off.
const COMPARES: &[&str] = &["item_outputs", "item_tooltip", "preview_item"];

/// The native engine beside PoB. PoB holds the build; this one follows it by revision.
pub struct Hybrid {
    game: Game,
    boot: Arc<(Mutex<Boot>, Condvar)>,
    synced: Mutex<Option<Value>>,
    put_off: AtomicBool,
    panics: AtomicUsize,
}

impl Hybrid {
    pub fn game(&self) -> Game {
        self.game
    }

    /// Boots in the background; PoB answers alone until it is ready.
    pub fn start(game: Game, pob_root: &Path) -> Self {
        Self::start_with_data(game, pob_root, None)
    }

    /// As `start`, with the folder of the data files that are downloaded instead of shipped.
    pub fn start_with_data(game: Game, pob_root: &Path, data_dir: Option<&Path>) -> Self {
        let (root, data) = (pob_root.to_path_buf(), data_dir.map(Path::to_path_buf));
        Self::start_from(game, move || {
            let engine = ReduxEngine::boot_from_pob_root(game, &root)?;
            Ok(match data {
                Some(dir) => engine.with_data_dir(&dir),
                None => engine,
            })
        })
    }

    pub fn start_from(game: Game, boot_engine: impl FnOnce() -> redux_core::Result<ReduxEngine> + Send + 'static) -> Self {
        let boot = Arc::new((Mutex::new(Boot::Running), Condvar::new()));
        let shared = boot.clone();
        let spawned = std::thread::Builder::new().name("redux-engine-boot".into()).stack_size(16 * 1024 * 1024).spawn(move || {
            let t0 = Instant::now();
            let booted = std::panic::catch_unwind(std::panic::AssertUnwindSafe(boot_engine));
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
        Self { game, boot, synced: Mutex::new(None), put_off: AtomicBool::new(false), panics: AtomicUsize::new(0) }
    }

    /// Blocks until the boot ends; true when the engine can answer.
    pub fn wait_ready(&self) -> bool {
        let mut boot = self.boot.0.lock().unwrap();
        while matches!(*boot, Boot::Running) {
            boot = self.boot.1.wait(boot).unwrap();
        }
        matches!(*boot, Boot::Ready(_))
    }

    pub fn state(&self) -> &'static str {
        match &*self.boot.0.lock().unwrap() {
            Boot::Running => "starting",
            Boot::Ready(_) => "on",
            Boot::Failed => "failed",
        }
    }

    pub fn is_ready(&self) -> bool {
        self.engine().is_some()
    }

    pub fn engine(&self) -> Option<Arc<ReduxEngine>> {
        match &*self.boot.0.lock().unwrap() {
            Boot::Ready(engine) => Some(engine.clone()),
            _ => None,
        }
    }

    /// Answers a method, using PoB (`pob`) for what the native engine does not have or fails at.
    pub fn call(&self, method: &str, params: &Value, pob: impl Fn(&str, &Value) -> Result<Value>) -> Result<Value> {
        let handler = bridge::handler(method).filter(|_| !POB_ANSWERS.contains(&method));
        self.call_with(handler, method, params, pob)
    }

    pub fn call_with(&self, handler: Option<Handler>, method: &str, params: &Value, pob: impl Fn(&str, &Value) -> Result<Value>) -> Result<Value> {
        let engine = self.engine();
        if engine.is_some() && EDITS.contains(&method) {
            self.put_off.store(true, Ordering::Release);
            return Ok(pob("edit_sidebar_first", &json!({ "method": method, "params": params }))?["result"].take());
        }
        let waits = engine.is_some() && COMPARES.contains(&method);
        if waits && handler.is_none() && self.has_put_off() {
            return pob("compare_before_finish", &json!({ "method": method, "params": params }));
        }
        if !READS.contains(&method) && !waits {
            self.finish_calculation(&pob);
        }
        if method == "get_sidebar" && engine.is_some() {
            self.put_off.store(true, Ordering::Release);
        }
        let waiting = engine.is_some();
        let (Some(handler), Some(engine)) = (handler, engine) else {
            let answer = if waiting { pob(method, &for_overlay(method, params)) } else { pob(method, params) };
            if method == "reload_timeless_data" {
                self.look_for_data_again();
            }
            return answer;
        };
        match handler {
            Handler::Native(_) | Handler::Asking(_) => self.native(&engine, handler, params, None, &pob).or_else(|e| {
                log::warn!("native {method} failed, PoB answers: {e}");
                self.stop_after_panics();
                self.finish_calculation(&pob);
                pob(method, params)
            }),
            Handler::Overlay(_) => {
                let answer = pob(method, &for_overlay(method, params))?;
                let native = self.native(&engine, handler, params, Some(answer.clone()), &pob);
                let shown = native.and_then(|native| {
                    let settle = std::panic::AssertUnwindSafe(|| settled(method, answer.clone(), &native));
                    std::panic::catch_unwind(settle).map_err(|_| Error::Other("the comparison panicked".into()))
                });
                shown.or_else(|e| {
                    log::warn!("native {method} failed, PoB answers: {e}");
                    self.stop_after_panics();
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
            Handler::Overlay(_) => Some(pob(method, &for_overlay(method, params))?),
        };
        self.native(&engine, handler, params, answer, &pob)
    }

    /// True while PoB has a part of its calculation to finish.
    pub fn has_put_off(&self) -> bool {
        self.put_off.load(Ordering::Acquire)
    }

    pub fn finish_calculation(&self, pob: impl Fn(&str, &Value) -> Result<Value>) {
        if !self.put_off.swap(false, Ordering::AcqRel) {
            return;
        }
        match pob("finish_calculation", &Value::Null) {
            // The Calcs pass can correct a choice in the build without a new revision.
            Ok(finished) if finished["changed"] == true => self.forget_build(),
            Ok(_) => {}
            Err(e) => log::warn!("PoB could not finish its calculation: {e}"),
        }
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
        std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| {
            self.panics.fetch_add(1, Ordering::AcqRel);
            engine.recover();
            self.forget_build();
            Err(Error::Other("the native engine panicked".into()))
        })
    }

    fn forget_build(&self) {
        *self.synced.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    fn look_for_data_again(&self) {
        if let Some(engine) = self.engine() {
            engine.look_for_data_again();
            self.forget_build();
        }
    }

    fn stop_after_panics(&self) {
        if self.panics.load(Ordering::Acquire) < MAX_PANICS {
            return;
        }
        let mut boot = self.boot.0.lock().unwrap();
        if matches!(*boot, Boot::Ready(_)) {
            log::error!("native engine turned off after {MAX_PANICS} panics; PoB answers until the app restarts");
            *boot = Boot::Failed;
        }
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
            let saved = pob("save_build_xml", &json!({ "native": true }))?;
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

/// PoB has calculated these answers already, so its number is shown wherever the two differ.
fn settled(method: &str, pob: Value, native: &Value) -> Value {
    let (shown, found) = guard::settle(pob, native);
    if !found.is_empty() {
        log::info!("PoB's numbers shown for {method}, {}", guard::summary(&found));
    }
    shown
}

fn for_overlay(method: &str, params: &Value) -> Value {
    if method == "get_sidebar" { json!({ "native": true }) } else { params.clone() }
}
