//! Loads a module and runs one effect on one image, within limits.
use crate::host::{linker, Picture, Shared, State, NAMESPACE};
use spyglass_plugin_client::protocol::{Reason, Run, Setting, MAX_MEMORY};
use std::{
    sync::{mpsc, Mutex},
    time::{Duration, Instant},
};
use wasmi::{
    errors::{ErrorKind, InstantiationError, MemoryError},
    Config, EnforcedLimits, Engine, Error, Linker, Module, Store, TrapCode, TypedFunc,
    TypedResumableCall,
};

/// Rows per call for an effect that allows parallel work. It is fixed, and each call gets a fresh
/// instance, so the result does not depend on the number of processors.
const BAND: usize = 64;
const MAX_THREADS: usize = 8;
/// About 1 to 5 ms of work between two looks at the clock and at Cancel.
const FUEL: u64 = 2_000_000;
const TICK: Duration = Duration::from_millis(50);

/// Why an effect did not finish. `detail` is for the log.
#[derive(Clone, Debug)]
pub struct Failure {
    pub reason: Reason,
    pub detail: String,
}

impl Failure {
    pub fn new(reason: Reason, detail: impl Into<String>) -> Self {
        Self {
            reason,
            detail: detail.into(),
        }
    }
}
impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.detail)
    }
}
impl std::error::Error for Failure {}
impl wasmi::errors::HostError for Failure {}

impl From<Error> for Failure {
    fn from(error: Error) -> Self {
        Self::from(&error)
    }
}
impl From<&Error> for Failure {
    fn from(error: &Error) -> Self {
        if let Some(own) = error.downcast_ref::<Self>() {
            return own.clone();
        }
        let memory = matches!(
            error.as_trap_code(),
            Some(TrapCode::GrowthOperationLimited | TrapCode::OutOfSystemMemory)
        ) || matches!(
            error.kind(),
            ErrorKind::Instantiation(InstantiationError::FailedToInstantiateMemory(
                MemoryError::ResourceLimiterDeniedAllocation | MemoryError::OutOfSystemMemory
            ))
        );
        let reason = if memory {
            Reason::Memory
        } else {
            Reason::Crashed
        };
        Self::new(reason, error.to_string())
    }
}

fn refused(error: impl std::fmt::Display) -> Failure {
    Failure::new(Reason::Refused, error.to_string())
}

fn load(bytes: &[u8]) -> Result<Module, Failure> {
    let mut config = Config::default();
    config
        .consume_fuel(true)
        .allow_start_fn(false)
        .ignore_custom_sections(true)
        .wasm_multi_memory(false)
        .enforced_limits(EnforcedLimits::strict());
    let module = Module::new(&Engine::new(&config), bytes).map_err(refused)?;
    for import in module.imports() {
        let name = import.module();
        if name != NAMESPACE {
            let reason = match name.starts_with("spyglass-") {
                true => Reason::NeedsNewer,
                false => Reason::Refused,
            };
            let what = format!("import {}.{} is not offered", name, import.name());
            return Err(Failure::new(reason, what));
        }
    }
    Ok(module)
}

type Effect = TypedFunc<(i32, i32), ()>;

/// A fresh instance: no data moves from one image to the next.
fn start<'a>(
    module: &Module,
    linker: &Linker<State<'a>>,
    state: State<'a>,
    effect: &str,
) -> Result<(Store<State<'a>>, Effect), Failure> {
    let mut store = Store::new(module.engine(), state);
    store.limiter(|state| &mut state.limits);
    // No code of the plugin runs here: start functions are not allowed.
    store.set_fuel(u64::MAX / 2)?;
    let instance = linker
        .instantiate_and_start(&mut store, module)
        .map_err(|error| {
            let failure = Failure::from(error);
            match failure.reason {
                Reason::Crashed => refused(failure),
                _ => failure,
            }
        })?;
    let memory = instance
        .get_memory(&store, "memory")
        .ok_or_else(|| refused("the module exports no memory"))?;
    store.data_mut().memory = Some(memory);
    let effect = instance
        .get_typed_func(&store, &format!("effect_{effect}"))
        .map_err(|_| refused(format!("effect_{effect} is missing or has another type")))?;
    Ok((store, effect))
}

/// Everything about a module that can be known without running it.
pub fn check(bytes: &[u8], effects: &[String]) -> Result<(), Failure> {
    let module = load(bytes)?;
    let shared = Shared::new(&[], &|| false, Instant::now(), 1);
    let linker = linker(module.engine())?;
    let picture = Picture {
        input: &[],
        width: 0,
        height: 0,
    };
    for effect in effects {
        let state = State::new(picture, &shared, 0, &mut [], MAX_MEMORY as usize);
        start(&module, &linker, state, effect)?;
    }
    Ok(())
}

fn call<'a>(
    module: &Module,
    linker: &Linker<State<'a>>,
    state: State<'a>,
    effect: &str,
    rows: (usize, usize),
) -> Result<(), Failure> {
    let shared = state.shared;
    let (mut store, effect) = start(module, linker, state, effect)?;
    store.set_fuel(FUEL)?;
    let mut call = effect.call_resumable(&mut store, (rows.0 as i32, rows.1 as i32))?;
    loop {
        shared.check()?;
        call = match call {
            TypedResumableCall::Finished(()) => return store.data().complete(),
            TypedResumableCall::HostTrap(trap) => return Err(trap.host_error().into()),
            TypedResumableCall::OutOfFuel(pause) => {
                store.set_fuel(pause.required_fuel().max(FUEL))?;
                pause.resume(&mut store)?
            }
        };
    }
}

pub fn run(
    run: &Run,
    module: &[u8],
    input: &[u8],
    cancelled: &(dyn Fn() -> bool + Sync),
    mut progress: impl FnMut(u8),
) -> Result<Vec<u8>, Failure> {
    let deadline = Instant::now() + run.time_limit;
    let settings: &[(String, Setting)] = &run.settings;
    let height = run.height as usize;
    let shared = Shared::new(settings, cancelled, deadline, height);
    let picture = Picture {
        input,
        width: run.width as usize,
        height,
    };
    let module = load(module)?;
    let mut output = vec![0; input.len()];
    let linker = linker(module.engine())?;
    let band = if run.parallel { BAND } else { height };
    let processors = std::thread::available_parallelism().map_or(1, |n| n.get());
    let threads = height.div_ceil(band).min(processors).min(MAX_THREADS);
    // The same share on every computer, so that an effect fails everywhere or nowhere.
    let memory = run.memory_limit as usize / if run.parallel { MAX_THREADS } else { 1 };

    let bands = Mutex::new(output.chunks_mut(band * picture.stride()).enumerate());
    let (send, results) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..threads {
            let (send, bands, shared) = (send.clone(), &bands, &shared);
            let (module, linker) = (&module, &linker);
            scope.spawn(move || {
                let work = || loop {
                    let next = bands.lock().map_or(None, |mut bands| bands.next());
                    let Some((index, part)) = next else {
                        return Ok(());
                    };
                    let rows = (index * band, part.len() / picture.stride());
                    let state = State::new(picture, shared, rows.0, part, memory);
                    call(module, linker, state, &run.effect, rows)?;
                };
                let result = work();
                let failed = result.is_err();
                // In this order, so that the cause arrives before the failures that follow from it.
                let _ = send.send(result);
                if failed {
                    shared.abort();
                }
            });
        }
        drop(send);
        let mut shown = 0;
        let mut outcome = Ok(());
        let mut finished = 0;
        loop {
            match results.recv_timeout(TICK) {
                // The first failure is the cause. The others stop because of it.
                Ok(result) => {
                    finished += 1;
                    outcome = outcome.and(result);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
            let percent = shared.percent();
            if percent > shown {
                shown = percent;
                progress(percent);
            }
        }
        match finished == threads {
            true => outcome,
            false => Err(Failure::new(Reason::Crashed, "a worker thread stopped")),
        }
    })?;
    // Its type borrows `output`.
    drop(linker);
    Ok(output)
}
