//! Runs an [`Engine`] on a dedicated thread. PoB's Lua state is single-threaded
//! and a full recalculation can take tens of milliseconds, so callers talk to
//! it through a channel and the UI thread never blocks on Lua.

use std::sync::mpsc::{sync_channel, Receiver, RecvTimeoutError, Sender, SyncSender, TryRecvError};
use std::sync::{mpsc, Arc, Condvar, Mutex, RwLock};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use serde::Serialize;
use serde_json::Value;

use crate::hybrid::{self, Hybrid};
use crate::{Engine, EngineConfig, Error, Result};

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EngineState {
    Booting,
    Ready,
    Error,
    Stopped,
}

#[derive(Debug, Clone, Serialize)]
pub struct EngineStatus {
    pub state: EngineState,
    pub message: Option<String>,
    pub boot_ms: Option<u128>,
    pub pob_root: String,
    pub user_dir: String,
}

enum Job {
    Call {
        method: String,
        params: Value,
        reply: SyncSender<Result<CallOutcome>>,
    },
    Eval {
        code: String,
        reply: SyncSender<Result<Value>>,
    },
    Native {
        on: bool,
        reply: SyncSender<Result<()>>,
    },
    Shutdown,
}

#[derive(Debug, Clone, Serialize)]
pub struct CallOutcome {
    pub result: Value,
    /// Wall time spent inside Lua for this call.
    pub elapsed_ms: f64,
}

#[derive(Clone)]
pub struct EngineHandle {
    tx: Sender<Job>,
    status: Arc<(Mutex<EngineStatus>, Condvar)>,
    thread: Arc<Mutex<Option<JoinHandle<()>>>>,
    native: SharedNative,
}

type SharedNative = Arc<RwLock<Option<Arc<Hybrid>>>>;

/// What an engine thread does beside answering calls.
#[derive(Clone, Copy)]
struct Work {
    idle: bool,
    native: bool,
    fixed_routes: bool,
}

/// The queue must stay empty this long before background work runs, so it never sits between the calls of one burst.
const IDLE_AFTER: Duration = Duration::from_millis(200);

impl EngineHandle {
    /// Spawns the engine thread and starts booting PoB immediately.
    pub fn spawn(cfg: EngineConfig) -> Self {
        Self::spawn_worker(cfg, hybrid::enabled())
    }

    /// As `spawn`, for work beside an engine that is on the native engine or not: both must pick the same routes.
    pub fn spawn_worker(cfg: EngineConfig, fixed_routes: bool) -> Self {
        Self::start(cfg, Work { idle: false, native: false, fixed_routes })
    }

    /// As `spawn`, and the thread runs the bridge's background work (the item database parse) while no call is waiting.
    pub fn spawn_with_idle_work(cfg: EngineConfig) -> Self {
        Self::spawn_for_app(cfg, hybrid::enabled())
    }

    /// As `spawn_with_idle_work`, with the native engine on or off.
    pub fn spawn_for_app(cfg: EngineConfig, native: bool) -> Self {
        Self::start(cfg, Work { idle: true, native, fixed_routes: native })
    }

    fn start(cfg: EngineConfig, work: Work) -> Self {
        let (tx, rx) = mpsc::channel::<Job>();
        let status = Arc::new((
            Mutex::new(EngineStatus {
                state: EngineState::Booting,
                message: None,
                boot_ms: None,
                pob_root: cfg.pob_root.to_string_lossy().to_string(),
                user_dir: cfg.user_dir.to_string_lossy().to_string(),
            }),
            Condvar::new(),
        ));
        let status2 = status.clone();
        let native = SharedNative::default();
        let native2 = native.clone();
        let thread = std::thread::Builder::new()
            .name("pob-engine".into())
            // PoB's mod parser and calc code recurse deeply; give Lua headroom.
            .stack_size(64 * 1024 * 1024)
            .spawn(move || run(cfg, rx, status2, work, &native2))
            .expect("spawn pob-engine thread");
        Self { tx, status, thread: Arc::new(Mutex::new(Some(thread))), native }
    }

    /// The native engine beside this one, for long work that must not hold the engine thread.
    pub fn native(&self) -> Option<Arc<Hybrid>> {
        self.native.read().unwrap_or_else(|e| e.into_inner()).clone()
    }

    /// Turns the native engine on or off; the open build stays as it is.
    pub fn set_native(&self, on: bool) -> Result<()> {
        let (reply, rx) = sync_channel(1);
        self.tx.send(Job::Native { on, reply }).map_err(|_| self.stopped_err("engine thread is gone"))?;
        rx.recv().map_err(|_| self.stopped_err("engine thread dropped the request"))?
    }

    pub fn status(&self) -> EngineStatus {
        self.status.0.lock().unwrap().clone()
    }

    /// Blocks until the engine has finished booting (or failed).
    pub fn wait_ready(&self) -> Result<()> {
        let mut st = self.status.0.lock().unwrap();
        while st.state == EngineState::Booting {
            st = self.status.1.wait(st).unwrap();
        }
        match st.state {
            EngineState::Ready => Ok(()),
            EngineState::Error | EngineState::Stopped | EngineState::Booting => {
                Err(Error::NotRunning(st.message.clone().unwrap_or_default()))
            }
        }
    }

    fn stopped_err(&self, fallback: &str) -> Error {
        let st = self.status.0.lock().unwrap();
        Error::NotRunning(st.message.clone().unwrap_or_else(|| fallback.into()))
    }

    /// Blocking call; safe to invoke from any thread. Use inside `spawn_blocking`
    /// from async contexts.
    pub fn call(&self, method: &str, params: Value) -> Result<CallOutcome> {
        let (reply, rx) = sync_channel(1);
        self.tx
            .send(Job::Call { method: method.to_string(), params, reply })
            .map_err(|_| self.stopped_err("engine thread is gone"))?;
        rx.recv()
            .map_err(|_| self.stopped_err("engine thread dropped the request"))?
    }

    pub fn eval(&self, code: &str) -> Result<Value> {
        let (reply, rx) = sync_channel(1);
        self.tx
            .send(Job::Eval { code: code.to_string(), reply })
            .map_err(|_| self.stopped_err("engine thread is gone"))?;
        rx.recv()
            .map_err(|_| self.stopped_err("engine thread dropped the request"))?
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(Job::Shutdown);
    }

    pub fn shutdown_and_join(&self) {
        let _ = self.tx.send(Job::Shutdown);
        if let Some(handle) = self.thread.lock().unwrap().take() {
            if handle.thread().id() != std::thread::current().id() {
                let _ = handle.join();
            }
        }
    }
}

enum Next {
    Job(Job),
    Idle,
    Closed,
}

fn next(rx: &Receiver<Job>, work_left: bool, quiet: bool) -> Next {
    if !work_left {
        return rx.recv().map_or(Next::Closed, Next::Job);
    }
    if quiet {
        return match rx.try_recv() {
            Ok(job) => Next::Job(job),
            Err(TryRecvError::Empty) => Next::Idle,
            Err(TryRecvError::Disconnected) => Next::Closed,
        };
    }
    match rx.recv_timeout(IDLE_AFTER) {
        Ok(job) => Next::Job(job),
        Err(RecvTimeoutError::Timeout) => Next::Idle,
        Err(RecvTimeoutError::Disconnected) => Next::Closed,
    }
}

/// A panic fails the call; the engine thread must outlive it to answer the next one.
fn answered(run: impl FnOnce() -> Result<Value>) -> Result<Value> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(run)).unwrap_or_else(|_| Err(Error::Other("the engine panicked".into())))
}

fn run(cfg: EngineConfig, rx: Receiver<Job>, status: Arc<(Mutex<EngineStatus>, Condvar)>, work: Work, shared: &SharedNative) {
    let (pob_root, data_dir) = (cfg.pob_root.clone(), cfg.data_dir.clone());
    let engine = match Engine::boot(cfg) {
        Ok(e) => {
            let mut st = status.0.lock().unwrap();
            st.state = EngineState::Ready;
            st.boot_ms = Some(e.boot_ms);
            status.1.notify_all();
            drop(st);
            e
        }
        Err(e) => {
            let msg = e.to_string();
            log::error!("pob-engine boot failed: {msg}");
            let mut st = status.0.lock().unwrap();
            st.state = EngineState::Error;
            st.message = Some(msg.clone());
            status.1.notify_all();
            drop(st);
            while let Ok(job) = rx.try_recv() {
                match job {
                    Job::Call { reply, .. } => {
                        let _ = reply.send(Err(Error::NotRunning(msg.clone())));
                    }
                    Job::Eval { reply, .. } => {
                        let _ = reply.send(Err(Error::NotRunning(msg.clone())));
                    }
                    Job::Native { reply, .. } => {
                        let _ = reply.send(Err(Error::NotRunning(msg.clone())));
                    }
                    Job::Shutdown => break,
                }
            }
            return;
        }
    };

    let set_routes = |fixed: bool| {
        if let Err(e) = engine.call("fixed_routes", &serde_json::json!({ "on": fixed })) {
            log::warn!("PoB keeps its own choice between equal routes: {e}");
        }
    };
    if work.fixed_routes {
        set_routes(true);
    }
    let start_native = || {
        let native = Arc::new(Hybrid::start_with_data(engine.game(), &pob_root, data_dir.as_deref()));
        *shared.write().unwrap_or_else(|e| e.into_inner()) = Some(native.clone());
        native
    };
    let mut native = work.native.then(&start_native);

    let held = engine.hold_idle_work();
    let mut work_left = work.idle && held;
    let mut quiet = false;
    let mut spent = Duration::ZERO;
    loop {
        let put_off = native.as_ref().is_some_and(|native| native.has_put_off());
        let job = match next(&rx, work_left || put_off, quiet) {
            Next::Job(job) => job,
            Next::Idle => {
                quiet = true;
                if let Some(native) = native.as_ref().filter(|_| put_off) {
                    native.finish_calculation(|m, p| engine.call(m, p));
                    continue;
                }
                let t0 = Instant::now();
                work_left = engine.idle_step();
                spent += t0.elapsed();
                if !work_left {
                    log::info!("pob-engine finished its background work in {} ms", spent.as_millis());
                }
                continue;
            }
            Next::Closed => break,
        };
        quiet = false;
        match job {
            Job::Call { method, params, reply } => {
                let t0 = Instant::now();
                let answer = answered(|| match &native {
                    Some(native) => native.call(&method, &params, |m, p| engine.call(m, p)),
                    None => engine.call(&method, &params),
                });
                let res = answer.map(|result| CallOutcome {
                    result,
                    elapsed_ms: t0.elapsed().as_secs_f64() * 1000.0,
                });
                if let Err(e) = &res {
                    log::warn!("engine.{method} failed: {e}");
                }
                let _ = reply.send(res);
            }
            Job::Eval { code, reply } => {
                if let Some(native) = &native {
                    native.finish_calculation(|m, p| engine.call(m, p));
                }
                let _ = reply.send(answered(|| engine.eval(&code)));
            }
            Job::Native { on, reply } => {
                if on != native.is_some() {
                    if let Some(native) = native.take() {
                        native.finish_calculation(|m, p| engine.call(m, p));
                        *shared.write().unwrap_or_else(|e| e.into_inner()) = None;
                    }
                    set_routes(on);
                    native = on.then(&start_native);
                }
                let _ = reply.send(Ok(()));
            }
            Job::Shutdown => break,
        }
    }
    status.0.lock().unwrap().state = EngineState::Stopped;
    status.1.notify_all();
}
