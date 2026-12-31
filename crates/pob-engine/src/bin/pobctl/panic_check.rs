use std::cell::Cell;
use std::time::{Duration, Instant};

use pob_engine::hybrid::Hybrid;
use pob_engine::{EngineConfig, EngineHandle, Error, Game};
use redux_engine::bridge::Handler;
use serde_json::{json, Value};

fn in_the_handler() -> Handler {
    Handler::Asking(|engine, _, _| engine.with_base(|_| panic!("panic check: in the handler, with the build locked")))
}

fn in_a_worker() -> Handler {
    Handler::Asking(|engine, _, _| engine.with_calc_threads(|| panic!("panic check: in a calculation thread")))
}

struct Check<'a> {
    engine: &'a EngineHandle,
    steps: Vec<Value>,
    level: Cell<u64>,
}

impl Check<'_> {
    fn pob(&self, method: &str, params: &Value) -> Result<Value, Error> {
        self.engine.call(method, params.clone()).map(|r| r.result)
    }

    fn step(&mut self, name: &str, passed: bool) {
        self.steps.push(json!({ "step": name, "passed": passed }));
    }

    /// An edit first, so that the native engine has to follow the build again.
    fn sidebar(&self, native: &Hybrid, handler: Option<Handler>) -> Result<(Value, Value), Error> {
        self.level.set(self.level.get() + 1);
        native.call("set_level", &json!({ "level": self.level.get() }), |m, p| self.pob(m, p))?;
        let answer = match handler {
            Some(handler) => native.call_with(Some(handler), "get_sidebar", &Value::Null, |m, p| self.pob(m, p))?,
            None if native.is_ready() => native.call_strict("get_sidebar", &Value::Null, |m, p| self.pob(m, p))?,
            None => native.call("get_sidebar", &Value::Null, |m, p| self.pob(m, p))?,
        };
        Ok((answer, self.pob("get_sidebar", &Value::Null)?))
    }
}

fn is_native(sidebar: &Value) -> bool {
    sidebar["rows"].as_array().is_some_and(|rows| rows.iter().any(|row| row["native"] == true))
}

fn native_sidebar(app: &EngineHandle) -> bool {
    let answer = app.native().map(|native| native.call_strict("get_sidebar", &Value::Null, |m, p| app.call(m, p.clone()).map(|r| r.result)));
    answer.is_some_and(|answer| answer.is_ok_and(|sidebar| is_native(&sidebar)))
}

fn numbers(sidebar: &Value) -> Vec<(&Value, &Value)> {
    sidebar["rows"].as_array().into_iter().flatten().map(|row| (&row["stat"], &row["rhs"])).collect()
}

/// Panics on purpose at each place the native engine runs. Only a release build shows whether they reach PoB.
pub fn run(cfg: EngineConfig) -> Result<Value, Error> {
    let engine = EngineHandle::spawn(cfg.clone());
    engine.wait_ready()?;
    let game = if engine.call("build_rev", Value::Null)?.result["game"] == "poe2" { Game::Poe2 } else { Game::Poe1 };
    engine.call("new_build", json!({ "name": "Panic check", "level": 40 }))?;
    let mut check = Check { engine: &engine, steps: Vec::new(), level: Cell::new(40) };

    let broken = Hybrid::start_from(game, || panic!("panic check: while the native engine starts"));
    let ready = broken.wait_ready();
    let (answer, pob) = check.sidebar(&broken, None)?;
    check.step("a panic at start leaves PoB answering", !ready && !is_native(&answer) && numbers(&answer) == numbers(&pob));

    let native = Hybrid::start_with_data(game, &cfg.pob_root, cfg.data_dir.as_deref());
    check.step("the native engine starts", native.wait_ready());
    for (place, handler) in [("the handler", in_the_handler()), ("a calculation thread", in_a_worker())] {
        let (answer, pob) = check.sidebar(&native, Some(handler))?;
        check.step(&format!("a panic in {place} gives PoB's answer"), !is_native(&answer) && numbers(&answer) == numbers(&pob));
        let (answer, _) = check.sidebar(&native, None)?;
        check.step(&format!("the call after a panic in {place} is native"), is_native(&answer));
    }
    let (answer, pob) = check.sidebar(&native, Some(in_the_handler()))?;
    check.step("the third panic gives PoB's answer", numbers(&answer) == numbers(&pob));
    let (answer, pob) = check.sidebar(&native, None)?;
    check.step("PoB answers alone after the third panic", !native.is_ready() && !is_native(&answer) && numbers(&answer) == numbers(&pob));

    let app = EngineHandle::spawn_for_app(cfg, true);
    app.wait_ready()?;
    app.call("new_build", json!({ "name": "Panic check", "level": 40 }))?;
    let started = Instant::now();
    while !app.native().is_some_and(|native| native.wait_ready()) && started.elapsed() < Duration::from_secs(60) {
        std::thread::sleep(Duration::from_millis(20));
    }
    check.step("the app's engine is native", native_sidebar(&app));
    let failed = app.eval("error('panic check: a Lua error')").is_err() && app.call("no_such_method", Value::Null).is_err();
    check.step("a Lua error is an error, and the engine still answers", failed && native_sidebar(&app));
    app.set_native(false)?;
    check.step("turned off, PoB answers alone", app.native().is_none() && !native_sidebar(&app));
    app.set_native(true)?;
    check.step("turned on again", app.native().is_some_and(|native| native.wait_ready()) && native_sidebar(&app));

    if let Some(failed) = check.steps.iter().find(|step| step["passed"] == false) {
        return Err(Error::Other(format!("panic check failed: {}", failed["step"])));
    }
    Ok(json!({ "steps": check.steps }))
}
