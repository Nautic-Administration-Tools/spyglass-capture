//! Cancellable background work with progress. Dropping a `Job` cancels it.
use std::sync::{
    atomic::{AtomicBool, AtomicU8, Ordering},
    mpsc, Arc,
};
use std::time::{Duration, Instant};

/// Handed to the work itself. Check `cancelled` often.
#[derive(Clone, Default)]
pub struct JobContext {
    stop: Arc<AtomicBool>,
    percent: Arc<AtomicU8>,
    deadline: Option<Instant>,
}

impl JobContext {
    pub fn with_timeout(limit: Duration) -> Self {
        Self {
            deadline: Some(Instant::now() + limit),
            ..Self::default()
        }
    }
    pub fn cancelled(&self) -> bool {
        self.stop.load(Ordering::Relaxed) || self.deadline.is_some_and(|d| Instant::now() >= d)
    }
    pub fn cancel(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
    pub fn progress(&self, percent: u8) {
        self.percent.store(percent.min(100), Ordering::Relaxed);
    }
}

pub struct Job<T> {
    context: JobContext,
    result: mpsc::Receiver<T>,
}

impl<T: Send + 'static> Job<T> {
    /// Runs `work` on its own thread. `wake` runs after the result is ready, to repaint the UI. It
    /// also runs after a panic and when no thread could start, once `poll` can tell.
    pub fn start(
        context: JobContext,
        wake: impl FnOnce() + Send + 'static,
        work: impl FnOnce(&JobContext) -> T + Send + 'static,
    ) -> Self {
        let (send, result) = mpsc::channel();
        let inner = context.clone();
        let end = End {
            send: Some(send),
            wake: Some(wake),
        };
        // Without a thread, for example when memory is short, `poll` reports work that stopped.
        let started = std::thread::Builder::new().spawn(move || {
            let result = work(&inner);
            if let Some(send) = &end.send {
                let _ = send.send(result);
            }
        });
        if let Err(e) = started {
            crate::log::failed("Starting a thread", e);
        }
        Self { context, result }
    }
}

/// Dropped when the work ends in any way.
struct End<T, W: FnOnce()> {
    send: Option<mpsc::Sender<T>>,
    wake: Option<W>,
}

impl<T, W: FnOnce()> Drop for End<T, W> {
    fn drop(&mut self) {
        // In this order: whoever wakes up must already see that nothing more comes.
        self.send = None;
        if let Some(wake) = self.wake.take() {
            wake();
        }
    }
}

impl<T> Job<T> {
    /// `Ok(None)` while running. `Err` when the work ended without a result (it panicked).
    pub fn poll(&self) -> Result<Option<T>, &'static str> {
        match self.result.try_recv() {
            Ok(value) => Ok(Some(value)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err("The work stopped unexpectedly"),
        }
    }
    pub fn percent(&self) -> u8 {
        self.context.percent.load(Ordering::Relaxed)
    }
    pub fn cancel(&self) {
        self.context.cancel();
    }
}

impl<T> Drop for Job<T> {
    fn drop(&mut self) {
        self.context.cancel();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that sleeps until the call looks only once.
    #[test]
    fn the_wake_call_comes_when_the_end_can_be_seen() {
        for panics in [false, true] {
            let (called, calls) = mpsc::channel();
            let job = Job::start(
                JobContext::default(),
                move || called.send(()).unwrap(),
                move |_| assert!(!panics, "on purpose"),
            );
            calls.recv_timeout(Duration::from_secs(10)).unwrap();
            let seen = match job.poll() {
                Ok(Some(())) => !panics,
                Ok(None) => false,
                Err(_) => panics,
            };
            assert!(seen, "{panics}");
            assert!(calls.recv().is_err(), "one call");
        }
    }
}
