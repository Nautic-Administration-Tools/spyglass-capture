//! Starts the worker program and exchanges one request at a time with it.
use crate::{
    confine::{budget, Confined},
    protocol::{
        collect, write_block, Check, Frame, Run, MAX_BLOCK, MAX_MEMORY, MAX_MODULE, VERSION,
    },
    Failure, FailureKind, LoadedPlugin, Plugin, WasmSource,
};
use spyglass_core::job::JobContext;
use std::{
    io::{self, BufReader},
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc, Arc, Mutex, MutexGuard, PoisonError, TryLockError,
    },
    time::{Duration, Instant},
};

const POLL: Duration = Duration::from_millis(10);
/// A running worker answers a greeting at once. If it does not, a new one takes over.
const GREETING: Duration = Duration::from_secs(2);

#[derive(Clone, Debug)]
pub struct WorkerConfig {
    pub program: PathBuf,
    /// The worker ends itself after this time without work.
    pub idle: Duration,
    /// For one effect on one image.
    pub time_limit: Duration,
    /// In bytes, at most 256 MB. It does not include the image itself.
    pub memory_limit: u32,
    /// A virus scanner can make the first start slow.
    pub start_limit: Duration,
    /// For moving the image to or from the worker.
    pub transfer_limit: Duration,
    /// How long the worker may take to obey a limit or Cancel before it is ended by force.
    pub grace: Duration,
}

impl WorkerConfig {
    pub fn new(program: PathBuf) -> Self {
        Self {
            program,
            idle: Duration::from_secs(60),
            time_limit: Duration::from_secs(15),
            memory_limit: MAX_MEMORY,
            start_limit: Duration::from_secs(20),
            transfer_limit: Duration::from_secs(30),
            grace: Duration::from_secs(1),
        }
    }

    /// The worker that is installed next to the running program.
    pub fn beside_this_program() -> io::Result<Self> {
        let name = format!("spyglass-plugin-worker{}", std::env::consts::EXE_SUFFIX);
        Ok(Self::new(std::env::current_exe()?.with_file_name(name)))
    }
}

/// Owns at most one worker. Clones share it. Dropping the last clone ends the worker.
#[derive(Clone)]
pub struct PluginHost(Arc<Host>);

struct Host {
    config: WorkerConfig,
    worker: Mutex<Option<Worker>>,
    last_id: AtomicU32,
    /// The process of the current request, or 0.
    busy: AtomicU32,
}

pub(crate) enum Order<'a> {
    Run(Run, &'a [u8]),
    Check(Check),
}

impl PluginHost {
    /// Starts nothing yet.
    pub fn new(config: WorkerConfig) -> Self {
        Self(Arc::new(Host {
            config,
            worker: Mutex::new(None),
            last_id: AtomicU32::new(0),
            busy: AtomicU32::new(0),
        }))
    }

    pub fn config(&self) -> &WorkerConfig {
        &self.0.config
    }

    pub fn load(&self, plugin: Plugin) -> LoadedPlugin {
        LoadedPlugin::new(self.clone(), plugin)
    }

    /// For installation: refuses a module that imports anything but the Spyglass functions, or
    /// that lacks one of the effects. No code of the plugin runs.
    pub fn check(&self, wasm: &WasmSource, effects: &[String]) -> Result<(), Failure> {
        let order = Order::Check(Check {
            id: 0,
            module: 0,
            effects: effects.to_vec(),
        });
        self.request(order, wasm, &JobContext::default())?;
        Ok(())
    }

    /// The process number while a worker exists. Never waits, so the UI thread may call it.
    pub fn worker_id(&self) -> Option<u32> {
        let mut slot = match self.0.worker.try_lock() {
            Ok(slot) => slot,
            Err(TryLockError::Poisoned(broken)) => broken.into_inner(),
            // Busy with a request.
            Err(TryLockError::WouldBlock) => {
                let id = self.0.busy.load(Ordering::Relaxed);
                return (id != 0).then_some(id);
            }
        };
        if slot.as_mut().is_some_and(|worker| !worker.is_running()) {
            *slot = None;
        }
        slot.as_ref().map(Worker::id)
    }

    /// Ends the worker now. Waits for a running request, so cancel that first.
    pub fn stop(&self) {
        *lock(&self.0.worker) = None;
    }

    /// Requests wait for each other. Cancel also works while waiting.
    fn slot(&self, job: &JobContext) -> Result<MutexGuard<'_, Option<Worker>>, Failure> {
        loop {
            if job.cancelled() {
                return Err(stopped());
            }
            match self.0.worker.try_lock() {
                Ok(slot) => return Ok(slot),
                Err(TryLockError::Poisoned(broken)) => return Ok(broken.into_inner()),
                Err(TryLockError::WouldBlock) => std::thread::sleep(POLL),
            }
        }
    }

    pub(crate) fn request(
        &self,
        mut order: Order,
        wasm: &WasmSource,
        job: &JobContext,
    ) -> Result<Vec<u8>, Failure> {
        // The error could name a folder of the user, so only its kind goes to the log.
        let wasm = wasm().map_err(|e| {
            let what = format!("plugin.wasm could not be read: {}", e.kind());
            Failure::new(FailureKind::Damaged, what)
        })?;
        if wasm.is_empty() || wasm.len() > MAX_MODULE {
            let what = format!("plugin.wasm has {} bytes", wasm.len());
            return Err(Failure::new(FailureKind::Refused, what));
        }
        let mut slot = self.slot(job)?;
        let config = &self.0.config;
        // Zero means "no request" in the worker.
        let next = self.0.last_id.fetch_add(1, Ordering::Relaxed);
        let id = next.wrapping_add(1).max(1);
        match &mut order {
            Order::Run(run, _) => {
                run.id = id;
                run.module = wasm.len() as u32;
                run.memory_limit = config.memory_limit.min(MAX_MEMORY);
            }
            Order::Check(check) => {
                check.id = id;
                check.module = wasm.len() as u32;
            }
        }
        // Taken out of the slot: a worker that fails in any way is dropped, which ends it. Nothing
        // is sent twice, because the greeting comes before the request.
        let running = slot.take().and_then(|mut worker| {
            let greeted = worker.greet(config, GREETING, job);
            greeted.is_ok().then_some(worker)
        });
        let mut worker = match running {
            Some(worker) => worker,
            None => {
                if job.cancelled() {
                    return Err(stopped());
                }
                let mut worker = Worker::start(config)?;
                worker.greet(config, config.start_limit, job)?;
                worker
            }
        };
        self.0.busy.store(worker.id(), Ordering::Relaxed);
        let (healthy, result) = worker.exchange(config, id, &order, &wasm, job);
        self.0.busy.store(0, Ordering::Relaxed);
        if healthy {
            *slot = Some(worker);
        }
        result
    }
}

fn stopped() -> Failure {
    Failure::new(FailureKind::Stopped, "cancelled")
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// The end of the stream is never expected here.
fn next(output: &mut BufReader<ChildStdout>) -> io::Result<Frame> {
    Frame::read(output)?.ok_or_else(|| io::ErrorKind::UnexpectedEof.into())
}

struct Worker {
    child: Child,
    confined: Confined,
    input: Mutex<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// How a conversation ended when it did not reach its regular end.
enum Broken {
    Io(io::Error),
    Unexpected,
}
impl From<io::Error> for Broken {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
impl Broken {
    fn detail(&self) -> String {
        match self {
            Self::Io(error) if error.kind() == io::ErrorKind::InvalidData => error.to_string(),
            Self::Io(error) => format!("the worker ended: {}", error.kind()),
            Self::Unexpected => "the worker sent an unexpected frame".into(),
        }
    }
}

impl Worker {
    fn start(config: &WorkerConfig) -> Result<Self, Failure> {
        let mut command = Command::new(&config.program);
        command
            // Tokens and paths from the environment are none of its business.
            .env_clear()
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(folder) = config.program.parent().filter(|f| f.is_absolute()) {
            command.current_dir(folder);
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        let unavailable = |what: String| Failure::new(FailureKind::Unavailable, what);
        let mut child = command
            .spawn()
            .map_err(|e| unavailable(format!("the worker did not start: {}", e.kind())))?;
        // No limits, no worker. It has not received anything yet.
        let confined = match Confined::new(&child) {
            Ok(confined) => confined,
            Err(e) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(unavailable(format!(
                    "the worker got no limits: {}",
                    e.kind()
                )));
            }
        };
        match (child.stdin.take(), child.stdout.take()) {
            (Some(input), Some(output)) => Ok(Self {
                child,
                confined,
                input: Mutex::new(input),
                output: BufReader::with_capacity(64 << 10, output),
            }),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                Err(unavailable("the worker has no pipes".into()))
            }
        }
    }

    fn id(&self) -> u32 {
        self.child.id()
    }

    fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn greet(
        &mut self,
        config: &WorkerConfig,
        limit: Duration,
        job: &JobContext,
    ) -> Result<(), Failure> {
        let hello = Frame::Hello {
            version: VERSION,
            idle: config.idle,
        };
        let clock = Clock::new(limit);
        let talk = |input: &Mutex<ChildStdin>, output: &mut BufReader<ChildStdout>| {
            hello.write(&mut *lock(input))?;
            Ok(Frame::read(output)? == Some(hello.clone()))
        };
        let cancel = |_: &Mutex<ChildStdin>| {};
        let end = self.supervise(
            &clock,
            Duration::ZERO,
            job,
            &AtomicBool::new(false),
            cancel,
            talk,
        );
        match end {
            (Ok(true), _) => Ok(()),
            (_, Some(Ended::Cancelled)) => Err(stopped()),
            (Ok(false), _) => Err(Failure::new(
                FailureKind::Unavailable,
                "the worker has another version",
            )),
            (Err(broken), _) => Err(Failure::new(FailureKind::Unavailable, broken.detail())),
        }
    }

    /// Also tells whether the worker can take another request.
    fn exchange(
        &mut self,
        config: &WorkerConfig,
        id: u32,
        order: &Order,
        wasm: &[u8],
        job: &JobContext,
    ) -> (bool, Result<Vec<u8>, Failure>) {
        let (image, effect) = match order {
            Order::Run(run, pixels) => (pixels.len(), run.memory_limit),
            Order::Check(_) => (0, MAX_MEMORY),
        };
        if let Err(e) = self.confined.allow(budget(image, wasm.len(), effect)) {
            let what = format!("the memory limit was not set: {}", e.kind());
            return (false, Err(Failure::new(FailureKind::Unavailable, what)));
        }
        let clock = Clock::new(config.transfer_limit);
        let stop = AtomicBool::new(false);
        let talk = |input: &Mutex<ChildStdin>, output: &mut BufReader<ChildStdout>| {
            let (frame, pixels, limit) = match order {
                Order::Run(run, pixels) => (Frame::Run(run.clone()), *pixels, run.time_limit),
                Order::Check(check) => (Frame::Check(check.clone()), &[][..], config.time_limit),
            };
            {
                let mut input = lock(input);
                if stop.load(Ordering::SeqCst) {
                    return Ok(Err(stopped()));
                }
                frame.write(&mut *input)?;
            }
            for block in wasm.chunks(MAX_BLOCK).chain(pixels.chunks(MAX_BLOCK)) {
                // Cancel is written under the same lock, so no block follows it.
                let mut input = lock(input);
                if stop.load(Ordering::SeqCst) {
                    break;
                }
                write_block(&mut *input, block)?;
            }
            clock.allow(limit.saturating_add(config.grace));
            loop {
                match next(output)? {
                    Frame::Progress { id: i, percent } if i == id => job.progress(percent),
                    Frame::Done { id: i } if i == id => break,
                    Frame::Failed {
                        id: i,
                        reason,
                        detail,
                    } if i == id => return Ok(Err(Failure::from_worker(reason, detail))),
                    _ => return Err(Broken::Unexpected),
                }
            }
            clock.allow(config.transfer_limit);
            let mut data = Vec::with_capacity(pixels.len());
            while data.len() < pixels.len() {
                match next(output)? {
                    Frame::Block(block) => collect(&mut data, &block, pixels.len())?,
                    _ => return Err(Broken::Unexpected),
                };
            }
            Ok(Ok(data))
        };
        let cancel = |input: &Mutex<ChildStdin>| {
            // An error means that the worker is gone, and the other thread notices that too.
            let _ = Frame::Cancel { id }.write(&mut *lock(input));
        };
        match self.supervise(&clock, config.grace, job, &stop, cancel, talk) {
            (Ok(_), Some(Ended::Cancelled)) => (true, Err(stopped())),
            (_, Some(Ended::Cancelled)) => (false, Err(stopped())),
            (Ok(result), _) => (true, result),
            (Err(_), Some(Ended::TimeLimit)) => (
                false,
                Err(Failure::new(
                    FailureKind::TookTooLong,
                    "ended by force after the time limit",
                )),
            ),
            (Err(broken), None) => (
                false,
                Err(Failure::new(FailureKind::Crashed, broken.detail())),
            ),
        }
    }

    /// Runs `talk` on another thread, because reading and writing can block for ever. Ending the
    /// process unblocks them. The second result says why this function intervened, if it did.
    fn supervise<T: Send>(
        &mut self,
        clock: &Clock,
        grace: Duration,
        job: &JobContext,
        stop: &AtomicBool,
        cancel: impl Fn(&Mutex<ChildStdin>) + Sync,
        talk: impl FnOnce(&Mutex<ChildStdin>, &mut BufReader<ChildStdout>) -> Result<T, Broken> + Send,
    ) -> (Result<T, Broken>, Option<Ended>) {
        let Self {
            child,
            input,
            output,
            ..
        } = self;
        let (input, cancel) = (&*input, &cancel);
        std::thread::scope(|scope| {
            let (send, done) = mpsc::channel::<()>();
            let work = scope.spawn(move || {
                // Dropped at the end, also after a panic.
                let _send = send;
                talk(input, output)
            });
            let mut ended = None;
            let mut force_at = None;
            while let Err(mpsc::RecvTimeoutError::Timeout) = done.recv_timeout(POLL) {
                let now = Instant::now();
                if ended.is_none() && job.cancelled() {
                    ended = Some(Ended::Cancelled);
                    force_at = Some(now + grace);
                    stop.store(true, Ordering::SeqCst);
                    // On its own thread, because a stuck worker would block this write as well.
                    scope.spawn(move || cancel(input));
                } else if ended.is_none() && clock.is_over() {
                    ended = Some(Ended::TimeLimit);
                    force_at = Some(now);
                }
                if force_at.is_some_and(|at| now >= at) {
                    let _ = child.kill();
                }
            }
            let result = work.join().unwrap_or(Err(Broken::Unexpected));
            (result, ended)
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Ended {
    Cancelled,
    TimeLimit,
}

/// The moment at which the current phase has taken too long.
struct Clock(Mutex<Option<Instant>>);

impl Clock {
    fn new(limit: Duration) -> Self {
        Self(Mutex::new(Instant::now().checked_add(limit)))
    }
    fn allow(&self, limit: Duration) {
        *lock(&self.0) = Instant::now().checked_add(limit);
    }
    fn is_over(&self) -> bool {
        lock(&self.0).is_some_and(|end| Instant::now() >= end)
    }
}
