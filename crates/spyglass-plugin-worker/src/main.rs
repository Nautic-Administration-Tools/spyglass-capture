//! Runs WebAssembly image effects for Spyglass Capture, apart from the main program.
//!
//! Spyglass starts this program on demand and talks to it over stdin and stdout. It exits after a
//! period without work, and at once when stdin closes because Spyglass stopped. It opens no files
//! and no network connections, and it gives effects only the functions in `host.rs`.
mod engine;
mod host;

use engine::Failure;
use spyglass_plugin_client::protocol::{
    collect, image_size, write_block, Check, Frame, Reason, Run, MAX_BLOCK, VERSION,
};
use std::{
    io::{self, Write},
    process::exit,
    sync::{
        atomic::{AtomicU32, Ordering},
        mpsc::{sync_channel, Receiver, RecvTimeoutError},
        Arc,
    },
    time::Duration,
};

const DEFAULT_IDLE: Duration = Duration::from_secs(60);
/// After a greeting or in the middle of a request the next frame is on its way. The idle limit does
/// not count then, so the worker never leaves just before a request arrives.
const EXPECTED: Duration = Duration::from_secs(60);
/// The parent broke the protocol, so nothing else it sends can be trusted.
const BROKEN: i32 = 2;

struct Worker {
    frames: Receiver<Frame>,
    /// The last request that the client cancelled.
    cancelled: Arc<AtomicU32>,
    idle: Duration,
}

fn main() {
    let (send, frames) = sync_channel(4);
    let cancelled = Arc::new(AtomicU32::new(0));
    let seen = cancelled.clone();
    // This thread also notices that the parent is gone while an effect runs.
    std::thread::spawn(move || {
        let mut input = io::stdin().lock();
        loop {
            match Frame::read(&mut input) {
                Ok(Some(frame)) => {
                    if let Frame::Cancel { id } = frame {
                        seen.store(id, Ordering::Relaxed);
                    }
                    if send.send(frame).is_err() {
                        exit(0);
                    }
                }
                Ok(None) => exit(0),
                Err(_) => exit(BROKEN),
            }
        }
    });
    let mut worker = Worker {
        frames,
        cancelled,
        idle: DEFAULT_IDLE,
    };
    // An error means that stdout is closed or that the parent broke the protocol.
    if worker.serve().is_err() {
        exit(BROKEN);
    }
}

impl Worker {
    fn next(&self, limit: Duration) -> io::Result<Frame> {
        match self.frames.recv_timeout(limit) {
            Ok(frame) => Ok(frame),
            Err(RecvTimeoutError::Timeout) => exit(0),
            Err(RecvTimeoutError::Disconnected) => Err(io::ErrorKind::BrokenPipe.into()),
        }
    }

    fn serve(&mut self) -> io::Result<()> {
        let mut limit = self.idle;
        loop {
            match self.next(limit)? {
                Frame::Hello { version, idle } => {
                    Frame::Hello {
                        version: VERSION,
                        idle,
                    }
                    .write(&mut io::stdout())?;
                    if version != VERSION {
                        exit(BROKEN);
                    }
                    self.idle = idle;
                    limit = EXPECTED;
                    continue;
                }
                Frame::Check(check) => self.check(check)?,
                Frame::Run(run) => self.run(run)?,
                // The request was already finished.
                Frame::Cancel { .. } => {}
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
            limit = self.idle;
        }
    }

    /// `None` when the client cancelled before everything arrived.
    fn receive(&self, total: usize) -> io::Result<Option<Vec<u8>>> {
        // Growing step by step would need up to three times this memory.
        let mut data = Vec::new();
        data.try_reserve_exact(total)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        loop {
            match self.next(EXPECTED)? {
                Frame::Block(block) => {
                    if collect(&mut data, &block, total)? {
                        return Ok(Some(data));
                    }
                }
                Frame::Cancel { .. } => return Ok(None),
                _ => return Err(io::ErrorKind::InvalidData.into()),
            }
        }
    }

    fn check(&self, check: Check) -> io::Result<()> {
        let Some(module) = self.receive(check.module as usize)? else {
            return fail(check.id, Failure::cancelled());
        };
        match engine::check(&module, &check.effects) {
            Ok(()) => Frame::Done { id: check.id }.write(&mut io::stdout()),
            Err(failure) => fail(check.id, failure),
        }
    }

    fn run(&self, run: Run) -> io::Result<()> {
        let size = image_size(run.width, run.height).ok_or(io::ErrorKind::InvalidData)?;
        let Some(module) = self.receive(run.module as usize)? else {
            return fail(run.id, Failure::cancelled());
        };
        let Some(input) = self.receive(size)? else {
            return fail(run.id, Failure::cancelled());
        };
        let cancelled = &*self.cancelled;
        let stop = || cancelled.load(Ordering::Relaxed) == run.id;
        let id = run.id;
        let result = engine::run(&run, &module, &input, &stop, |percent| {
            // The client is gone, so nobody needs the result.
            if (Frame::Progress { id, percent })
                .write(&mut io::stdout())
                .is_err()
            {
                exit(0);
            }
        });
        match result {
            Ok(output) => {
                let mut out = io::stdout().lock();
                Frame::Done { id }.write(&mut out)?;
                for block in output.chunks(MAX_BLOCK) {
                    write_block(&mut out, block)?;
                }
                out.flush()
            }
            Err(failure) => fail(id, failure),
        }
    }
}

fn fail(id: u32, failure: Failure) -> io::Result<()> {
    let Failure { reason, detail } = failure;
    Frame::Failed { id, reason, detail }.write(&mut io::stdout())
}

impl Failure {
    fn cancelled() -> Self {
        Self::new(Reason::Cancelled, "cancelled")
    }
}
